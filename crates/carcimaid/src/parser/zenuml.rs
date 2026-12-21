//! ZenUML parser: a port of the ANTLR grammar `@zenuml/core` 3.48 parses
//! with (`sequenceLexer.g4` / `sequenceParser.g4`).
//!
//! The lexer is ANTLR's: at each position the longest match wins, the rule
//! listed first breaking ties, with three modes (after `:` the rest of the
//! line is a message payload, after a leading `title` the rest of the line
//! is the title).
//!
//! The parser is ALL(*): wherever the grammar leaves a choice it takes the
//! lowest-numbered alternative that still lets the whole input parse. That is
//! what [`Interp`] computes, by memoised backtracking over the grammar, which
//! is written out as data below. For input the grammar accepts this builds
//! the same tree ANTLR does. ANTLR also recovers from syntax errors and
//! renders whatever it managed to parse; carcimaid reports them instead.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::zenuml_chars::{ID_DIGIT, ID_START};
use crate::ir::{ZenChild, ZenNode, ZenRule, ZenToken, ZenumlDiagram};
use crate::{Error, Result};

// Token types, numbered as in the generated lexer (`EOF` is -1 there).
pub(crate) const EOF: u8 = 0;
pub(crate) const WS: u8 = 1;
pub(crate) const CONSTANT: u8 = 2;
pub(crate) const READONLY: u8 = 3;
pub(crate) const STATIC: u8 = 4;
pub(crate) const AWAIT: u8 = 5;
pub(crate) const TITLE: u8 = 6;
pub(crate) const COL: u8 = 7;
pub(crate) const SOPEN: u8 = 8;
pub(crate) const SCLOSE: u8 = 9;
pub(crate) const RETURN_ARROW: u8 = 10;
pub(crate) const ARROW: u8 = 11;
pub(crate) const COLOR: u8 = 12;
pub(crate) const EMOJI_SHORTCODE: u8 = 13;
pub(crate) const LBRACKET: u8 = 14;
pub(crate) const RBRACKET: u8 = 15;
pub(crate) const OR: u8 = 16;
pub(crate) const AND: u8 = 17;
pub(crate) const EQ: u8 = 18;
pub(crate) const NEQ: u8 = 19;
pub(crate) const GT: u8 = 20;
pub(crate) const LT: u8 = 21;
pub(crate) const GTEQ: u8 = 22;
pub(crate) const LTEQ: u8 = 23;
pub(crate) const PLUS: u8 = 24;
pub(crate) const MINUS: u8 = 25;
pub(crate) const MULT: u8 = 26;
pub(crate) const DIV: u8 = 27;
pub(crate) const MOD: u8 = 28;
pub(crate) const POW: u8 = 29;
pub(crate) const NOT: u8 = 30;
pub(crate) const SCOL: u8 = 31;
pub(crate) const COMMA: u8 = 32;
pub(crate) const ASSIGN: u8 = 33;
pub(crate) const OPAR: u8 = 34;
pub(crate) const CPAR: u8 = 35;
pub(crate) const OBRACE: u8 = 36;
pub(crate) const CBRACE: u8 = 37;
pub(crate) const TRUE: u8 = 38;
pub(crate) const FALSE: u8 = 39;
pub(crate) const NIL: u8 = 40;
pub(crate) const IF: u8 = 41;
pub(crate) const ELSE: u8 = 42;
pub(crate) const WHILE: u8 = 43;
pub(crate) const RETURN: u8 = 44;
pub(crate) const NEW: u8 = 45;
pub(crate) const PAR: u8 = 46;
pub(crate) const GROUP: u8 = 47;
pub(crate) const OPT: u8 = 48;
pub(crate) const CRITICAL: u8 = 49;
pub(crate) const SECTION: u8 = 50;
pub(crate) const REF: u8 = 51;
pub(crate) const AS: u8 = 52;
pub(crate) const TRY: u8 = 53;
pub(crate) const CATCH: u8 = 54;
pub(crate) const FINALLY: u8 = 55;
pub(crate) const IN: u8 = 56;
pub(crate) const STARTER_LXR: u8 = 57;
pub(crate) const ANNOTATION_RET: u8 = 58;
pub(crate) const ANNOTATION: u8 = 59;
pub(crate) const DOT: u8 = 60;
pub(crate) const ID: u8 = 61;
pub(crate) const INT: u8 = 62;
pub(crate) const FLOAT: u8 = 63;
pub(crate) const MONEY: u8 = 64;
pub(crate) const NUMBER_UNIT: u8 = 65;
pub(crate) const CSTRING: u8 = 66;
pub(crate) const USTRING: u8 = 67;
pub(crate) const CR: u8 = 68;
pub(crate) const COMMENT: u8 = 69;
pub(crate) const OTHER: u8 = 70;
pub(crate) const DIVIDER: u8 = 71;
pub(crate) const EVENT_PAYLOAD_LXR: u8 = 72;
pub(crate) const EVENT_END: u8 = 73;
pub(crate) const TITLE_CONTENT: u8 = 74;
pub(crate) const TITLE_END: u8 = 75;

/// The token channels.
pub(crate) const DEFAULT_CHANNEL: u8 = 0;
const HIDDEN: u8 = 1;
pub(crate) const COMMENT_CHANNEL: u8 = 2;
const MODIFIER_CHANNEL: u8 = 3;

/// Parse a ZenUML diagram. `source` is the whole diagram text, frontmatter
/// included.
pub fn parse(original: &str, source: &str) -> Result<ZenumlDiagram> {
    let code = zenuml_code(source);
    let chars: Vec<char> = code.chars().collect();
    let tokens = lex(&chars);
    let nodes = build_tree(&tokens)?;
    let entries = super::config::entries(original);
    let use_max_width = matches!(
        super::config::get(&entries, "sequence.useMaxWidth"),
        Some("true")
    );
    Ok(ZenumlDiagram {
        code: chars,
        tokens,
        nodes,
        use_max_width,
    })
}

/// The text ZenUML's renderer is handed: mermaid's preprocessing (CRLFs,
/// directives, `%%` comment lines, `#entity;` escapes, a trailing newline),
/// then `draw`'s `text.replace(/^\s*zenuml/, "")`.
fn zenuml_code(source: &str) -> String {
    let text = super::state::preprocess(&cleanup_text(source)) + "\n";
    let trimmed = text.trim_start_matches(js_space);
    match trimmed.strip_prefix("zenuml") {
        Some(rest) => rest.to_string(),
        None => text,
    }
}

/// mermaid's `cleanupText`: CRLF and lone CR become LF, and the double
/// quotes around attribute values in `<tag …>` text become single quotes.
fn cleanup_text(source: &str) -> String {
    let s = source.replace("\r\n", "\n").replace('\r', "\n");
    // /<(\w+)([^>]*)>/g, with /="([^"]*)"/g → ='$1' inside the attributes.
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' {
            let mut j = i + 1;
            while j < chars.len() && is_word(chars[j]) {
                j += 1;
            }
            if j > i + 1 {
                if let Some(close) = chars[j..].iter().position(|&c| c == '>') {
                    let attrs: String = chars[j..j + close].iter().collect();
                    out.extend(&chars[i..j]);
                    out.push_str(&requote(&attrs));
                    out.push('>');
                    i = j + close + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `attrs.replace(/="([^"]*)"/g, "='$1'")`.
fn requote(attrs: &str) -> String {
    let mut out = String::new();
    let mut rest = attrs;
    while let Some(i) = rest.find("=\"") {
        let after = &rest[i + 2..];
        match after.find('"') {
            Some(j) => {
                out.push_str(&rest[..i]);
                out.push_str("='");
                out.push_str(&after[..j]);
                out.push('\'');
                rest = &after[j + 1..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// JavaScript's `\s` (and what `trim` removes).
pub(crate) fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Default,
    Event,
    Title,
}

/// The literal tokens, as the lexer's rules spell them.
const LITERALS: &[(&str, u8)] = &[
    ("const", CONSTANT),
    ("readonly", READONLY),
    ("static", STATIC),
    ("await", AWAIT),
    ("title", TITLE),
    (":", COL),
    ("<<", SOPEN),
    (">>", SCLOSE),
    ("-->", RETURN_ARROW),
    ("->", ARROW),
    ("[", LBRACKET),
    ("]", RBRACKET),
    ("||", OR),
    ("&&", AND),
    ("==", EQ),
    ("!=", NEQ),
    (">", GT),
    ("<", LT),
    (">=", GTEQ),
    ("<=", LTEQ),
    ("+", PLUS),
    ("-", MINUS),
    ("*", MULT),
    ("/", DIV),
    ("%", MOD),
    ("^", POW),
    ("!", NOT),
    (";", SCOL),
    (",", COMMA),
    ("=", ASSIGN),
    ("(", OPAR),
    (")", CPAR),
    ("{", OBRACE),
    ("}", CBRACE),
    ("true", TRUE),
    ("false", FALSE),
    ("nil", NIL),
    ("null", NIL),
    ("if", IF),
    ("else", ELSE),
    ("while", WHILE),
    ("for", WHILE),
    ("foreach", WHILE),
    ("forEach", WHILE),
    ("loop", WHILE),
    ("return", RETURN),
    ("new", NEW),
    ("par", PAR),
    ("group", GROUP),
    ("opt", OPT),
    ("critical", CRITICAL),
    ("section", SECTION),
    ("frame", SECTION),
    ("ref", REF),
    ("as", AS),
    ("try", TRY),
    ("catch", CATCH),
    ("finally", FINALLY),
    ("in", IN),
    ("@Starter", STARTER_LXR),
    ("@starter", STARTER_LXR),
    ("@Return", ANNOTATION_RET),
    ("@return", ANNOTATION_RET),
    ("@Reply", ANNOTATION_RET),
    ("@reply", ANNOTATION_RET),
    (".", DOT),
];

fn in_ranges(c: char, ranges: &[(u16, u16)]) -> bool {
    let v = c as u32;
    if v > 0xffff {
        return false;
    }
    let v = v as u16;
    ranges
        .binary_search_by(|&(a, b)| {
            if b < v {
                std::cmp::Ordering::Less
            } else if a > v {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn id_start(c: char) -> bool {
    in_ranges(c, ID_START)
}

fn id_part(c: char) -> bool {
    id_start(c) || in_ranges(c, ID_DIGIT)
}

fn lex(c: &[char]) -> Vec<ZenToken> {
    let mut tokens = Vec::new();
    let mut modes = vec![Mode::Default];
    let mut i = 0;
    let mut column = 0usize;
    while i < c.len() {
        let mode = *modes.last().unwrap_or(&Mode::Default);
        let (len, ty) = match mode {
            Mode::Default => lex_default(c, i, column),
            Mode::Event | Mode::Title => {
                let newline = c[i] == '\n' || c[i] == '\r';
                let n = if newline {
                    1
                } else {
                    c[i..]
                        .iter()
                        .take_while(|&&ch| ch != '\n' && ch != '\r')
                        .count()
                };
                let ty = match (mode, newline) {
                    (Mode::Event, false) => EVENT_PAYLOAD_LXR,
                    (Mode::Event, true) => EVENT_END,
                    (_, false) => TITLE_CONTENT,
                    (_, true) => TITLE_END,
                };
                (n, ty)
            }
        };
        match ty {
            COL => modes.push(Mode::Event),
            TITLE => modes.push(Mode::Title),
            EVENT_END | TITLE_END if modes.len() > 1 => {
                modes.pop();
            }
            _ => {}
        }
        let channel = match ty {
            WS | CR => HIDDEN,
            COMMENT => COMMENT_CHANNEL,
            CONSTANT | READONLY | STATIC | AWAIT => MODIFIER_CHANNEL,
            _ => DEFAULT_CHANNEL,
        };
        let text: String = c[i..i + len].iter().collect();
        for &ch in &c[i..i + len] {
            if ch == '\n' {
                column = 0;
            } else {
                column += 1;
            }
        }
        tokens.push(ZenToken {
            ty,
            channel,
            start: i,
            stop: i + len - 1,
            text,
        });
        i += len;
    }
    tokens.push(ZenToken {
        ty: EOF,
        channel: DEFAULT_CHANNEL,
        start: c.len(),
        stop: c.len().wrapping_sub(1),
        text: "<EOF>".into(),
    });
    tokens
}

/// The longest token at `i` in the default mode, as `(length, type)`; the
/// lower type wins a tie, as the rule listed first does in ANTLR.
fn lex_default(c: &[char], i: usize, column: usize) -> (usize, u8) {
    let at = |j: usize| c.get(j).copied();
    let mut best = (1usize, OTHER);
    let mut offer = |len: usize, ty: u8| {
        if len > best.0 || (len == best.0 && ty < best.1) {
            best = (len, ty);
        }
    };
    // WS: [ \t]+
    let ws = c[i..]
        .iter()
        .take_while(|&&ch| ch == ' ' || ch == '\t')
        .count();
    if ws > 0 {
        offer(ws, WS);
    }
    for &(lit, ty) in LITERALS {
        let n = lit.chars().count();
        if c.len() - i >= n && lit.chars().zip(&c[i..]).all(|(a, &b)| a == b) {
            if ty == TITLE && !is_title(c, i) {
                continue;
            }
            offer(n, ty);
        }
    }
    // COLOR: '#' HEX+
    if at(i) == Some('#') {
        let n = c[i + 1..]
            .iter()
            .take_while(|ch| ch.is_ascii_hexdigit())
            .count();
        if n > 0 {
            offer(1 + n, COLOR);
        }
    }
    // EMOJI_SHORTCODE: '[:' ~[\r\n:\]]+ ':]'
    if at(i) == Some('[') && at(i + 1) == Some(':') {
        let n = c[i + 2..]
            .iter()
            .take_while(|&&ch| !matches!(ch, '\r' | '\n' | ':' | ']'))
            .count();
        if n > 0 && at(i + 2 + n) == Some(':') && at(i + 3 + n) == Some(']') {
            offer(n + 4, EMOJI_SHORTCODE);
        }
    }
    // ANNOTATION: '@' [a-zA-Z_0-9]*
    if at(i) == Some('@') {
        let n = c[i + 1..].iter().take_while(|&&ch| is_word(ch)).count();
        offer(1 + n, ANNOTATION);
    }
    // ID: letter (letter | digit)*
    if id_start(c[i]) {
        let n = c[i + 1..].iter().take_while(|&&ch| id_part(ch)).count();
        offer(1 + n, ID);
    }
    // INT, FLOAT, MONEY, NUMBER_UNIT
    let digits = |j: usize| {
        c.get(j..)
            .map_or(0, |s| s.iter().take_while(|ch| ch.is_ascii_digit()).count())
    };
    let letters = |j: usize| {
        c.get(j..).map_or(0, |s| {
            s.iter().take_while(|ch| ch.is_ascii_alphabetic()).count()
        })
    };
    // The longest INT and FLOAT starting at j.
    let number = |j: usize| -> (usize, usize) {
        let int = digits(j);
        let float = if int > 0 && at(j + int) == Some('.') {
            int + 1 + digits(j + int + 1)
        } else if int == 0 && at(j) == Some('.') && digits(j + 1) > 0 {
            1 + digits(j + 1)
        } else {
            0
        };
        (int, float)
    };
    let (int, float) = number(i);
    if int > 0 {
        offer(int, INT);
        let u = letters(i + int);
        if u > 0 {
            offer(int + u, NUMBER_UNIT);
        }
    }
    if float > 0 {
        offer(float, FLOAT);
        let u = letters(i + float);
        if u > 0 {
            offer(float + u, NUMBER_UNIT);
        }
    }
    if at(i) == Some('$') {
        let (int, float) = number(i + 1);
        let n = int.max(float);
        if n > 0 {
            offer(1 + n, MONEY);
        }
    }
    // CSTRING: '"' ('""' | ~[\r\n"])* '"' and USTRING, the same unclosed.
    if at(i) == Some('"') {
        let mut p = i + 1;
        let mut closed = None;
        while let Some(ch) = at(p) {
            if ch == '"' {
                closed = Some(p + 1 - i);
                if at(p + 1) == Some('"') {
                    p += 2;
                    continue;
                }
                break;
            }
            if ch == '\n' || ch == '\r' {
                break;
            }
            p += 1;
        }
        if let Some(n) = closed {
            offer(n, CSTRING);
        }
        offer(p - i, USTRING);
    }
    if c[i] == '\n' || c[i] == '\r' {
        offer(1, CR);
    }
    // COMMENT: '//' ~[\r\n]*
    if at(i) == Some('/') && at(i + 1) == Some('/') {
        let n = c[i..]
            .iter()
            .take_while(|&&ch| ch != '\n' && ch != '\r')
            .count();
        offer(n, COMMENT);
    }
    // DIVIDER: {column === 0}? [ \t]* '==' ~[\r\n]*
    if column == 0 && at(i + ws) == Some('=') && at(i + ws + 1) == Some('=') {
        let n = c[i..]
            .iter()
            .take_while(|&&ch| ch != '\n' && ch != '\r')
            .count();
        offer(n, DIVIDER);
    }
    best
}

/// The `TITLE` rule's predicate: `title` counts only at the very start
/// (comments aside) and when no `.`, `=` or `(` follows it.
fn is_title(c: &[char], i: usize) -> bool {
    let before: String = c[..i].iter().collect();
    // .replace(/\/\/[^\n]*(?:\n|$)/g, '')
    let mut stripped = String::new();
    let mut rest = before.as_str();
    while let Some(k) = rest.find("//") {
        stripped.push_str(&rest[..k]);
        rest = match rest[k..].find('\n') {
            Some(n) => &rest[k + n + 1..],
            None => "",
        };
    }
    stripped.push_str(rest);
    if !stripped.trim_matches(js_space).is_empty() {
        return false;
    }
    let mut j = i + 5;
    while matches!(c.get(j), Some(' ' | '\t')) {
        j += 1;
    }
    !matches!(c.get(j), Some('.' | '=' | '('))
}

// ---------------------------------------------------------------------------
// Grammar
// ---------------------------------------------------------------------------

/// What a grammar rule produces: a parse-tree rule, one level of the
/// left-recursive `expr` (by its minimum precedence), or one of `expr`'s
/// operator suffixes (by alternative).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Rule {
    R(ZenRule),
    Expr(u8),
    Tail(u8),
}

#[derive(Debug, Clone)]
enum G {
    Tok(u8),
    Set(&'static [u8]),
    Rule(Rule),
    Seq(Vec<usize>),
    Alt(Vec<usize>),
    Opt(usize),
    Star(usize),
}

struct Grammar {
    g: Vec<G>,
    rules: HashMap<Rule, usize>,
    /// The `prog` rule reference parsing starts from.
    start: usize,
}

impl Grammar {
    fn add(&mut self, g: G) -> usize {
        self.g.push(g);
        self.g.len() - 1
    }
    fn t(&mut self, t: u8) -> usize {
        self.add(G::Tok(t))
    }
    fn set(&mut self, s: &'static [u8]) -> usize {
        self.add(G::Set(s))
    }
    fn r(&mut self, r: ZenRule) -> usize {
        self.add(G::Rule(Rule::R(r)))
    }
    fn expr(&mut self, p: u8) -> usize {
        self.add(G::Rule(Rule::Expr(p)))
    }
    fn seq(&mut self, v: Vec<usize>) -> usize {
        self.add(G::Seq(v))
    }
    fn alt(&mut self, v: Vec<usize>) -> usize {
        self.add(G::Alt(v))
    }
    fn opt(&mut self, x: usize) -> usize {
        self.add(G::Opt(x))
    }
    fn star(&mut self, x: usize) -> usize {
        self.add(G::Star(x))
    }
    fn plus(&mut self, x: usize) -> usize {
        let s = self.star(x);
        self.seq(vec![x, s])
    }
    fn define(&mut self, r: ZenRule, body: usize) {
        self.rules.insert(Rule::R(r), body);
    }
}

fn grammar() -> &'static Grammar {
    static G: std::sync::OnceLock<Grammar> = std::sync::OnceLock::new();
    G.get_or_init(build_grammar)
}

fn build_grammar() -> Grammar {
    use ZenRule as Z;
    let mut g = Grammar {
        g: Vec::new(),
        rules: HashMap::new(),
        start: 0,
    };
    g.start = g.r(Z::Prog);
    let name_set: &'static [u8] = &[ID, CSTRING, USTRING];

    // prog: title? EOF | title? head EOF | title? head? block EOF
    let (title, head, block, eof) = (g.r(Z::Title), g.r(Z::Head), g.r(Z::Block), g.t(EOF));
    let otitle = g.opt(title);
    let ohead = g.opt(head);
    let a1 = g.seq(vec![otitle, eof]);
    let a2 = g.seq(vec![otitle, head, eof]);
    let a3 = g.seq(vec![otitle, ohead, block, eof]);
    let body = g.alt(vec![a1, a2, a3]);
    g.define(Z::Prog, body);

    // title: TITLE TITLE_CONTENT? TITLE_END?
    let (t, c, e) = (g.t(TITLE), g.t(TITLE_CONTENT), g.t(TITLE_END));
    let (oc, oe) = (g.opt(c), g.opt(e));
    let body = g.seq(vec![t, oc, oe]);
    g.define(Z::Title, body);

    // head: (group | participant)+ | (group | participant)* starterExp
    let (group, participant, starter_exp) =
        (g.r(Z::Group), g.r(Z::Participant), g.r(Z::StarterExp));
    let gp = g.alt(vec![group, participant]);
    let plus = g.plus(gp);
    let star = g.star(gp);
    let a2 = g.seq(vec![star, starter_exp]);
    let body = g.alt(vec![plus, a2]);
    g.define(Z::Head, body);

    // group: GROUP name? (OBRACE participant* CBRACE?)?
    let (kw, name) = (g.t(GROUP), g.r(Z::Name));
    let oname = g.opt(name);
    let (ob, cb) = (g.t(OBRACE), g.t(CBRACE));
    let ps = g.star(participant);
    let ocb = g.opt(cb);
    let inner = g.seq(vec![ob, ps, ocb]);
    let oinner = g.opt(inner);
    let body = g.seq(vec![kw, oname, oinner]);
    g.define(Z::Group, body);

    // starterExp: STARTER_LXR (OPAR starter? CPAR)? | ANNOTATION
    let (st, op, cp, starter, ann) = (
        g.t(STARTER_LXR),
        g.t(OPAR),
        g.t(CPAR),
        g.r(Z::Starter),
        g.t(ANNOTATION),
    );
    let ostarter = g.opt(starter);
    let paren = g.seq(vec![op, ostarter, cp]);
    let oparen = g.opt(paren);
    let a1 = g.seq(vec![st, oparen]);
    let body = g.alt(vec![a1, ann]);
    g.define(Z::StarterExp, body);

    // starter: name
    g.define(Z::Starter, name);

    // participant: participantType? stereotype? emoji? name width? label? COLOR?
    //            | stereotype | participantType
    let (ptype, stereo, emoji, width, label, color) = (
        g.r(Z::ParticipantType),
        g.r(Z::Stereotype),
        g.r(Z::Emoji),
        g.r(Z::Width),
        g.r(Z::Label),
        g.t(COLOR),
    );
    let parts = [ptype, stereo, emoji];
    let mut v: Vec<usize> = parts.iter().map(|&x| g.opt(x)).collect();
    v.push(name);
    for x in [width, label, color] {
        v.push(g.opt(x));
    }
    let a1 = g.seq(v);
    let body = g.alt(vec![a1, stereo, ptype]);
    g.define(Z::Participant, body);

    // stereotype: SOPEN name SCLOSE | SOPEN name GT? | (SOPEN | LT) (SCLOSE | GT)?
    let (so, sc, gt) = (g.t(SOPEN), g.t(SCLOSE), g.t(GT));
    let a1 = g.seq(vec![so, name, sc]);
    let ogt = g.opt(gt);
    let a2 = g.seq(vec![so, name, ogt]);
    let open = g.set(&[SOPEN, LT]);
    let close = g.set(&[SCLOSE, GT]);
    let oclose = g.opt(close);
    let a3 = g.seq(vec![open, oclose]);
    let body = g.alt(vec![a1, a2, a3]);
    g.define(Z::Stereotype, body);

    // label: AS name | AS
    let as_ = g.t(AS);
    let a1 = g.seq(vec![as_, name]);
    let body = g.alt(vec![a1, as_]);
    g.define(Z::Label, body);

    // participantType: ANNOTATION
    g.define(Z::ParticipantType, ann);
    // name: ID | CSTRING | USTRING
    let body = g.set(name_set);
    g.define(Z::Name, body);
    // width: INT
    let body = g.t(INT);
    g.define(Z::Width, body);
    // emoji: LBRACKET name RBRACKET | EMOJI_SHORTCODE
    let (lb, rb, es) = (g.t(LBRACKET), g.t(RBRACKET), g.t(EMOJI_SHORTCODE));
    let a1 = g.seq(vec![lb, name, rb]);
    let body = g.alt(vec![a1, es]);
    g.define(Z::Emoji, body);

    // block: stat+
    let stat = g.r(Z::Stat);
    let body = g.plus(stat);
    g.define(Z::Block, body);

    // ret: RETURN expr? SCOL? | ANNOTATION_RET asyncMessage EVENT_END?
    //    | returnAsyncMessage EVENT_END?
    let (ret_kw, expr0, scol, ann_ret, async_msg, ev_end, ret_async) = (
        g.t(RETURN),
        g.expr(0),
        g.t(SCOL),
        g.t(ANNOTATION_RET),
        g.r(Z::AsyncMessage),
        g.t(EVENT_END),
        g.r(Z::ReturnAsyncMessage),
    );
    let (oexpr, oscol, oend) = (g.opt(expr0), g.opt(scol), g.opt(ev_end));
    let a1 = g.seq(vec![ret_kw, oexpr, oscol]);
    let a2 = g.seq(vec![ann_ret, async_msg, oend]);
    let a3 = g.seq(vec![ret_async, oend]);
    let body = g.alt(vec![a1, a2, a3]);
    g.define(Z::Ret, body);

    // returnAsyncMessage: from RETURN_ARROW to COL content? | from RETURN_ARROW to?
    let (from, ra, to, col, content) = (
        g.r(Z::From),
        g.t(RETURN_ARROW),
        g.r(Z::To),
        g.t(COL),
        g.r(Z::Content),
    );
    let (ocontent, oto) = (g.opt(content), g.opt(to));
    let a1 = g.seq(vec![from, ra, to, col, ocontent]);
    let a2 = g.seq(vec![from, ra, oto]);
    let body = g.alt(vec![a1, a2]);
    g.define(Z::ReturnAsyncMessage, body);

    // divider: dividerNote; dividerNote: DIVIDER
    let note = g.r(Z::DividerNote);
    g.define(Z::Divider, note);
    let body = g.t(DIVIDER);
    g.define(Z::DividerNote, body);

    // stat
    let alts = [
        Z::Alt,
        Z::Par,
        Z::Opt,
        Z::Critical,
        Z::Section,
        Z::Ref,
        Z::Loop,
        Z::Creation,
        Z::Message,
    ];
    let mut v: Vec<usize> = alts.iter().map(|&r| g.r(r)).collect();
    v.push(g.seq(vec![async_msg, oend]));
    v.push(g.r(Z::Ret));
    v.push(g.r(Z::Divider));
    v.push(g.r(Z::Tcf));
    let body = g.alt(v);
    g.define(Z::Stat, body);

    // par / opt / critical: KW parExpr? braceBlock | KW
    let (par_expr, brace) = (g.r(Z::ParExpr), g.r(Z::BraceBlock));
    let opar_expr = g.opt(par_expr);
    for (rule, kw) in [(Z::Par, PAR), (Z::Opt, OPT), (Z::Critical, CRITICAL)] {
        let k = g.t(kw);
        let a1 = g.seq(vec![k, opar_expr, brace]);
        let body = g.alt(vec![a1, k]);
        g.define(rule, body);
    }

    // section: SECTION (OPAR atom? CPAR)? braceBlock | braceBlock | SECTION
    let (sec, atom) = (g.t(SECTION), g.r(Z::Atom));
    let oatom = g.opt(atom);
    let paren = g.seq(vec![op, oatom, cp]);
    let oparen = g.opt(paren);
    let a1 = g.seq(vec![sec, oparen, brace]);
    let body = g.alt(vec![a1, brace, sec]);
    g.define(Z::Section, body);

    // creation: creationBody (SCOL | braceBlock)?
    let cbody = g.r(Z::CreationBody);
    let tail = g.alt(vec![scol, brace]);
    let otail = g.opt(tail);
    let body = g.seq(vec![cbody, otail]);
    g.define(Z::Creation, body);

    // ref: REF OPAR name (COMMA name*)* CPAR SCOL?
    let (refk, comma) = (g.t(REF), g.t(COMMA));
    let names = g.star(name);
    let more = g.seq(vec![comma, names]);
    let mores = g.star(more);
    let body = g.seq(vec![refk, op, name, mores, cp, oscol]);
    g.define(Z::Ref, body);

    // creationBody: assignment? NEW construct (OPAR parameters? CPAR)? | assignment? NEW
    let (assignment, new, construct, params) = (
        g.r(Z::Assignment),
        g.t(NEW),
        g.r(Z::Construct),
        g.r(Z::Parameters),
    );
    let oassign = g.opt(assignment);
    let oparams = g.opt(params);
    let call = g.seq(vec![op, oparams, cp]);
    let ocall = g.opt(call);
    let a1 = g.seq(vec![oassign, new, construct, ocall]);
    let a2 = g.seq(vec![oassign, new]);
    let body = g.alt(vec![a1, a2]);
    g.define(Z::CreationBody, body);

    // message: messageBody (SCOL | braceBlock)?
    let mbody = g.r(Z::MessageBody);
    let body = g.seq(vec![mbody, otail]);
    g.define(Z::Message, body);

    // messageBody: assignment (fromTo func? | func)? | fromTo func? | func
    let (from_to, func) = (g.r(Z::FromTo), g.r(Z::Func));
    let ofunc = g.opt(func);
    let ft = g.seq(vec![from_to, ofunc]);
    let either = g.alt(vec![ft, func]);
    let oeither = g.opt(either);
    let a1 = g.seq(vec![assignment, oeither]);
    let body = g.alt(vec![a1, ft, func]);
    g.define(Z::MessageBody, body);

    // fromTo: (from ARROW)? to DOT
    let (arrow, dot) = (g.t(ARROW), g.t(DOT));
    let fa = g.seq(vec![from, arrow]);
    let ofa = g.opt(fa);
    let body = g.seq(vec![ofa, to, dot]);
    g.define(Z::FromTo, body);

    // func: signature (DOT signature)*
    let sig = g.r(Z::Signature);
    let more = g.seq(vec![dot, sig]);
    let mores = g.star(more);
    let body = g.seq(vec![sig, mores]);
    g.define(Z::Func, body);

    // from / to: emoji? name
    let oemoji = g.opt(emoji);
    let body = g.seq(vec![oemoji, name]);
    g.define(Z::From, body);
    g.define(Z::To, body);

    // signature: methodName invocation?
    let (mname, invocation) = (g.r(Z::MethodName), g.r(Z::Invocation));
    let oinv = g.opt(invocation);
    let body = g.seq(vec![mname, oinv]);
    g.define(Z::Signature, body);

    // invocation: OPAR parameters? CPAR
    let body = g.seq(vec![op, oparams, cp]);
    g.define(Z::Invocation, body);

    // assignment: type? assignee ASSIGN
    let (ty, assignee, assign) = (g.r(Z::Type), g.r(Z::Assignee), g.t(ASSIGN));
    let oty = g.opt(ty);
    let body = g.seq(vec![oty, assignee, assign]);
    g.define(Z::Assignment, body);

    // asyncMessage: (from ARROW)? to COL content? | from (ARROW | MINUS) to?
    let a1 = g.seq(vec![ofa, to, col, ocontent]);
    let am = g.set(&[ARROW, MINUS]);
    let a2 = g.seq(vec![from, am, oto]);
    let body = g.alt(vec![a1, a2]);
    g.define(Z::AsyncMessage, body);

    // content: EVENT_PAYLOAD_LXR; construct, type: name
    let body = g.t(EVENT_PAYLOAD_LXR);
    g.define(Z::Content, body);
    g.define(Z::Construct, name);
    g.define(Z::Type, name);

    // assignee: atom | ID (COMMA ID)* | CSTRING | USTRING | NEW
    let id = g.t(ID);
    let more = g.seq(vec![comma, id]);
    let mores = g.star(more);
    let a2 = g.seq(vec![id, mores]);
    let (cs, us) = (g.t(CSTRING), g.t(USTRING));
    let body = g.alt(vec![atom, a2, cs, us, new]);
    g.define(Z::Assignee, body);

    // methodName: emoji? name
    let body = g.seq(vec![oemoji, name]);
    g.define(Z::MethodName, body);

    // parameters: parameter (COMMA parameter)* COMMA?
    let param = g.r(Z::Parameter);
    let more = g.seq(vec![comma, param]);
    let mores = g.star(more);
    let ocomma = g.opt(comma);
    let body = g.seq(vec![param, mores, ocomma]);
    g.define(Z::Parameters, body);

    // parameter: namedParameter | declaration | expr
    let (named, decl) = (g.r(Z::NamedParameter), g.r(Z::Declaration));
    let body = g.alt(vec![named, decl, expr0]);
    g.define(Z::Parameter, body);

    // namedParameter: ID ASSIGN expr?
    let body = g.seq(vec![id, assign, oexpr]);
    g.define(Z::NamedParameter, body);

    // declaration: type ID
    let body = g.seq(vec![ty, id]);
    g.define(Z::Declaration, body);

    // tcf: tryBlock catchBlock* finallyBlock?
    let (try_b, catch_b, finally_b) = (g.r(Z::TryBlock), g.r(Z::CatchBlock), g.r(Z::FinallyBlock));
    let catches = g.star(catch_b);
    let ofinally = g.opt(finally_b);
    let body = g.seq(vec![try_b, catches, ofinally]);
    g.define(Z::Tcf, body);
    let k = g.t(TRY);
    let body = g.seq(vec![k, brace]);
    g.define(Z::TryBlock, body);
    let k = g.t(CATCH);
    let body = g.seq(vec![k, oinv, brace]);
    g.define(Z::CatchBlock, body);
    let k = g.t(FINALLY);
    let body = g.seq(vec![k, brace]);
    g.define(Z::FinallyBlock, body);

    // alt: ifBlock elseIfBlock* elseBlock?
    let (if_b, elif_b, else_b) = (g.r(Z::IfBlock), g.r(Z::ElseIfBlock), g.r(Z::ElseBlock));
    let elifs = g.star(elif_b);
    let oelse = g.opt(else_b);
    let body = g.seq(vec![if_b, elifs, oelse]);
    g.define(Z::Alt, body);
    let (ifk, elsek) = (g.t(IF), g.t(ELSE));
    let body = g.seq(vec![ifk, par_expr, brace]);
    g.define(Z::IfBlock, body);
    let body = g.seq(vec![elsek, ifk, par_expr, brace]);
    g.define(Z::ElseIfBlock, body);
    let body = g.seq(vec![elsek, brace]);
    g.define(Z::ElseBlock, body);

    // braceBlock: OBRACE block? CBRACE
    let oblock = g.opt(block);
    let body = g.seq(vec![ob, oblock, cb]);
    g.define(Z::BraceBlock, body);

    // loop: WHILE parExpr? braceBlock?
    let k = g.t(WHILE);
    let obrace = g.opt(brace);
    let body = g.seq(vec![k, opar_expr, obrace]);
    g.define(Z::Loop, body);

    // atom: (INT | FLOAT) | NUMBER_UNIT | MONEY | (TRUE | FALSE) | ID
    //     | (CSTRING | USTRING) | NIL
    let a = [
        g.set(&[INT, FLOAT]),
        g.t(NUMBER_UNIT),
        g.t(MONEY),
        g.set(&[TRUE, FALSE]),
        id,
        g.set(&[CSTRING, USTRING]),
        g.t(NIL),
    ];
    let body = g.alt(a.to_vec());
    g.define(Z::Atom, body);

    // parExpr: OPAR condition? CPAR?
    let cond = g.r(Z::Condition);
    let (ocond, ocp) = (g.opt(cond), g.opt(cp));
    let body = g.seq(vec![op, ocond, ocp]);
    g.define(Z::ParExpr, body);

    // condition: atom | expr | inExpr | textExpr
    let (in_expr, text_expr) = (g.r(Z::InExpr), g.r(Z::TextExpr));
    let body = g.alt(vec![atom, expr0, in_expr, text_expr]);
    g.define(Z::Condition, body);
    // inExpr: ID IN ID
    let ink = g.t(IN);
    let body = g.seq(vec![id, ink, id]);
    g.define(Z::InExpr, body);
    // textExpr: ID+
    let body = g.plus(id);
    g.define(Z::TextExpr, body);

    // expr, left-recursive, as ANTLR rewrites it: a primary, then operator
    // suffixes whose precedence is at least the level's.
    //   primary: atom | MINUS expr(13) | NOT expr(12) | (to DOT)? func
    //          | creation | OPAR expr(0) CPAR | assignment expr(1)
    let minus = g.t(MINUS);
    let not = g.t(NOT);
    let (e13, e12, e1) = (g.expr(13), g.expr(12), g.expr(1));
    let creation = g.r(Z::Creation);
    let p2 = g.seq(vec![minus, e13]);
    let p3 = g.seq(vec![not, e12]);
    let td = g.seq(vec![to, dot]);
    let otd = g.opt(td);
    let p4 = g.seq(vec![otd, func]);
    let p6 = g.seq(vec![op, expr0, cp]);
    let p7 = g.seq(vec![assignment, e1]);
    let primary = g.alt(vec![atom, p2, p3, p4, creation, p6, p7]);
    //   suffixes, by alternative: (precedence, operators, right operand level)
    let tails: [(u8, &'static [u8], u8); 7] = [
        (11, &[MULT, DIV, MOD], 12),
        (10, &[PLUS, MINUS], 11),
        (9, &[LTEQ, GTEQ, LT, GT], 10),
        (8, &[EQ, NEQ], 9),
        (7, &[AND], 8),
        (6, &[OR], 7),
        (5, &[PLUS], 6),
    ];
    for (k, &(_, ops, rhs)) in tails.iter().enumerate() {
        let o = g.set(ops);
        let r = g.expr(rhs);
        let body = g.seq(vec![o, r]);
        g.rules.insert(Rule::Tail(k as u8), body);
    }
    for level in 0..=13u8 {
        let allowed: Vec<usize> = tails
            .iter()
            .enumerate()
            .filter(|(_, t)| t.0 >= level)
            .map(|(k, _)| g.add(G::Rule(Rule::Tail(k as u8))))
            .collect();
        let body = if allowed.is_empty() {
            primary
        } else {
            let a = g.alt(allowed);
            let s = g.star(a);
            g.seq(vec![primary, s])
        };
        g.rules.insert(Rule::Expr(level), body);
    }
    g
}

// ---------------------------------------------------------------------------
// Interpreter
// ---------------------------------------------------------------------------

/// A child of a node under construction: a parser token or a rule node.
#[derive(Debug)]
enum PChild {
    Tok(usize),
    Node(Rc<PNode>),
}

#[derive(Debug)]
struct PNode {
    rule: Rule,
    kids: Rc<Kids>,
}

/// A rope of children, so sequences concatenate without copying.
#[derive(Debug)]
enum Kids {
    Nil,
    One(PChild),
    Cat(Rc<Kids>, Rc<Kids>),
}

impl Kids {
    fn flatten<'a>(&'a self, out: &mut Vec<&'a PChild>) {
        let mut stack = vec![self];
        while let Some(k) = stack.pop() {
            match k {
                Kids::Nil => {}
                Kids::One(c) => out.push(c),
                Kids::Cat(a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
            }
        }
    }
}

fn cat(a: &Rc<Kids>, b: &Rc<Kids>) -> Rc<Kids> {
    match (&**a, &**b) {
        (Kids::Nil, _) => b.clone(),
        (_, Kids::Nil) => a.clone(),
        _ => Rc::new(Kids::Cat(a.clone(), b.clone())),
    }
}

/// The ways a grammar element can match from a position, in order of
/// preference, each with its children. The same end position may come up
/// more than once; the first time is the one that counts (see [`Ends::each`]).
enum Ends {
    List(Vec<(usize, Rc<Kids>)>),
    /// A loop from `pos`: each way through the loop body once, followed by
    /// the loop's ways from where it ended, then stopping at `pos`. Held
    /// lazily, so a loop over n statements costs O(n), not O(n²).
    Star(Vec<(Rc<Kids>, Rc<Ends>)>, usize),
}

impl Ends {
    fn empty() -> Rc<Ends> {
        Rc::new(Ends::List(Vec::new()))
    }

    /// Call `f` with each distinct end position and the children of the
    /// first derivation that reaches it, in order of preference.
    ///
    /// Loops share their tails (`A.m()` can end after `A.`, and `m()` is a
    /// statement too, so both ways reach the same loop), and a tail walked
    /// once can only offer ends already seen, so it is walked only once.
    fn each(self: &Rc<Self>, nil: &Rc<Kids>, f: &mut dyn FnMut(usize, Rc<Kids>)) {
        if let Ends::List(v) = &**self {
            // Lists are built without repeats.
            for (e, k) in v {
                f(*e, k.clone());
            }
            return;
        }
        let mut seen: HashSet<usize, BuildFx> = HashSet::default();
        let mut walked: HashSet<*const Ends, BuildFx> = HashSet::default();
        // (children so far, the ends being walked, the next item in them)
        let mut stack: Vec<(Rc<Kids>, Rc<Ends>, usize)> = vec![(nil.clone(), self.clone(), 0)];
        while let Some(top) = stack.last_mut() {
            let (prefix, node, i) = (top.0.clone(), top.1.clone(), top.2);
            top.2 += 1;
            match &*node {
                Ends::List(v) => match v.get(i) {
                    Some((e, k)) => {
                        if seen.insert(*e) {
                            f(*e, cat(&prefix, k));
                        }
                    }
                    None => {
                        stack.pop();
                    }
                },
                Ends::Star(parts, pos) => {
                    if let Some((k, rest)) = parts.get(i) {
                        if walked.insert(Rc::as_ptr(rest)) {
                            stack.push((cat(&prefix, k), rest.clone(), 0));
                        }
                    } else if i == parts.len() {
                        if seen.insert(*pos) {
                            f(*pos, prefix);
                        }
                    } else {
                        stack.pop();
                    }
                }
            }
        }
    }

    /// The distinct end positions, in order of preference.
    fn collect(self: &Rc<Self>, nil: &Rc<Kids>) -> Vec<(usize, Rc<Kids>)> {
        let mut v = Vec::new();
        self.each(nil, &mut |e, k| v.push((e, k)));
        v
    }
}

/// End positions under construction: the first derivation to reach one wins it.
struct EndsBuilder {
    ends: Vec<(usize, Rc<Kids>)>,
    /// The ends so far, once there are too many to scan.
    seen: Option<HashSet<usize, BuildFx>>,
}

impl EndsBuilder {
    fn new() -> Self {
        EndsBuilder {
            ends: Vec::new(),
            seen: None,
        }
    }
    fn push(&mut self, end: usize, kids: Rc<Kids>) {
        let new = match &mut self.seen {
            Some(seen) => seen.insert(end),
            None => {
                let new = !self.ends.iter().any(|(e, _)| *e == end);
                if new && self.ends.len() >= 16 {
                    let mut seen: HashSet<usize, BuildFx> =
                        self.ends.iter().map(|(e, _)| *e).collect();
                    seen.insert(end);
                    self.seen = Some(seen);
                }
                new
            }
        };
        if new {
            self.ends.push((end, kids));
        }
    }
}

/// FxHash: positions and grammar ids need no DoS-resistant hashing.
#[derive(Default, Clone, Copy)]
struct Fx(u64);

impl std::hash::Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
}

type BuildFx = std::hash::BuildHasherDefault<Fx>;

struct Interp<'a> {
    g: &'a Grammar,
    types: &'a [u8],
    /// Loop results, by loop and position.
    memo: HashMap<(usize, usize), Rc<Ends>, BuildFx>,
    /// Rule results, by rule and position.
    rule_memo: HashMap<(Rule, usize), Rc<Ends>, BuildFx>,
    /// The furthest token any rule got to.
    furthest: usize,
    nil: Rc<Kids>,
}

impl Interp<'_> {
    fn run(&mut self, id: usize, pos: usize) -> Rc<Ends> {
        let g = self.g;
        let nil = self.nil.clone();
        match &g.g[id] {
            G::Tok(t) => self.token(pos, |ty| ty == *t),
            G::Set(s) => self.token(pos, |ty| s.contains(&ty)),
            G::Rule(r) => {
                if let Some(m) = self.rule_memo.get(&(*r, pos)) {
                    return m.clone();
                }
                let body = g.rules[r];
                let inner = self.run(body, pos);
                let mut out = Vec::new();
                inner.each(&nil, &mut |e, k| {
                    let node = PNode { rule: *r, kids: k };
                    out.push((e, Rc::new(Kids::One(PChild::Node(Rc::new(node))))));
                });
                if let Some(&(e, _)) = out.first() {
                    self.furthest = self.furthest.max(e);
                }
                let out = Rc::new(Ends::List(out));
                self.rule_memo.insert((*r, pos), out.clone());
                out
            }
            G::Seq(parts) => {
                let mut cur: Vec<(usize, Rc<Kids>)> = vec![(pos, nil.clone())];
                for &p in parts {
                    let mut next = EndsBuilder::new();
                    for (e, k) in &cur {
                        let more = self.run(p, *e);
                        more.each(&nil, &mut |e2, k2| next.push(e2, cat(k, &k2)));
                    }
                    if next.ends.is_empty() {
                        return Ends::empty();
                    }
                    cur = next.ends;
                }
                Rc::new(Ends::List(cur))
            }
            G::Alt(alts) => {
                let mut out = EndsBuilder::new();
                for &a in alts {
                    self.run(a, pos).each(&nil, &mut |e, k| out.push(e, k));
                }
                Rc::new(Ends::List(out.ends))
            }
            G::Opt(x) => {
                let mut out = EndsBuilder::new();
                self.run(*x, pos).each(&nil, &mut |e, k| out.push(e, k));
                out.push(pos, nil.clone());
                Rc::new(Ends::List(out.ends))
            }
            G::Star(x) => {
                if let Some(m) = self.memo.get(&(id, pos)) {
                    return m.clone();
                }
                let first = self.run(*x, pos).collect(&nil);
                let mut parts = Vec::new();
                for (e, k) in first {
                    if e == pos {
                        continue;
                    }
                    let rest = self.run(id, e);
                    parts.push((k, rest));
                }
                let out = Rc::new(Ends::Star(parts, pos));
                self.memo.insert((id, pos), out.clone());
                out
            }
        }
    }

    fn token(&self, pos: usize, ok: impl Fn(u8) -> bool) -> Rc<Ends> {
        match self.types.get(pos) {
            Some(&ty) if ok(ty) => Rc::new(Ends::List(vec![(
                pos + 1,
                Rc::new(Kids::One(PChild::Tok(pos))),
            )])),
            _ => Ends::empty(),
        }
    }
}

/// Parse the default-channel tokens into the arena of rule nodes.
fn build_tree(tokens: &[ZenToken]) -> Result<Vec<ZenNode>> {
    let visible: Vec<usize> = (0..tokens.len())
        .filter(|&i| tokens[i].channel == DEFAULT_CHANNEL)
        .collect();
    let types: Vec<u8> = visible.iter().map(|&i| tokens[i].ty).collect();
    let g = grammar();
    let mut interp = Interp {
        g,
        types: &types,
        memo: HashMap::default(),
        rule_memo: HashMap::default(),
        furthest: 0,
        nil: Rc::new(Kids::Nil),
    };
    let ends = interp.run(g.start, 0);
    let mut parsed = None;
    ends.each(&interp.nil, &mut |e, k| {
        if e == types.len() && parsed.is_none() {
            parsed = Some(k);
        }
    });
    let Some(kids) = parsed else {
        // Report the furthest any rule got, roughly where ANTLR would.
        return Err(Error::Parse(
            match visible.get(interp.furthest).map(|&i| &tokens[i]) {
                Some(t) if t.ty != EOF => format!("zenuml: unexpected `{}`", t.text),
                _ => "zenuml: unexpected end of input".into(),
            },
        ));
    };
    let mut flat = Vec::new();
    kids.flatten(&mut flat);
    let Some(PChild::Node(root)) = flat.first() else {
        return Err(Error::Parse("zenuml: empty parse".into()));
    };
    let mut nodes = Vec::new();
    convert(root, None, &visible, &mut nodes);
    Ok(nodes)
}

/// Turn a parsed node into arena nodes, folding `expr`'s suffixes into the
/// nested contexts ANTLR builds (`a + b` is `expr(expr(a) + expr(b))`).
fn convert(p: &PNode, parent: Option<usize>, visible: &[usize], nodes: &mut Vec<ZenNode>) -> usize {
    let mut flat = Vec::new();
    p.kids.flatten(&mut flat);
    let rule = match p.rule {
        Rule::R(r) => r,
        Rule::Expr(_) | Rule::Tail(_) => ZenRule::Expr,
    };
    if matches!(p.rule, Rule::Expr(_)) {
        // Split off the suffixes: they are the trailing Tail nodes.
        let n_primary = flat
            .iter()
            .position(|c| matches!(c, PChild::Node(n) if matches!(n.rule, Rule::Tail(_))))
            .unwrap_or(flat.len());
        let (primary, tails) = flat.split_at(n_primary);
        return convert_expr(primary, tails, parent, visible, nodes);
    }
    let id = nodes.len();
    nodes.push(ZenNode {
        rule,
        parent,
        children: Vec::new(),
        start: 0,
        stop: 0,
    });
    let children = convert_children(&flat, id, visible, nodes);
    finish(id, children, nodes);
    id
}

fn convert_children(
    flat: &[&PChild],
    id: usize,
    visible: &[usize],
    nodes: &mut Vec<ZenNode>,
) -> Vec<ZenChild> {
    flat.iter()
        .map(|c| match c {
            PChild::Tok(t) => ZenChild::Token(visible[*t]),
            PChild::Node(n) => ZenChild::Node(convert(n, Some(id), visible, nodes)),
        })
        .collect()
}

fn convert_expr(
    primary: &[&PChild],
    tails: &[&PChild],
    parent: Option<usize>,
    visible: &[usize],
    nodes: &mut Vec<ZenNode>,
) -> usize {
    let id = nodes.len();
    nodes.push(ZenNode {
        rule: ZenRule::Expr,
        parent,
        children: Vec::new(),
        start: 0,
        stop: 0,
    });
    let children = match tails.split_last() {
        None => convert_children(primary, id, visible, nodes),
        Some((last, before)) => {
            let inner = convert_expr(primary, before, Some(id), visible, nodes);
            let PChild::Node(t) = last else {
                unreachable!("expr suffixes are nodes")
            };
            let mut tflat = Vec::new();
            t.kids.flatten(&mut tflat);
            let mut v = vec![ZenChild::Node(inner)];
            v.extend(convert_children(&tflat, id, visible, nodes));
            v
        }
    };
    finish(id, children, nodes);
    id
}

fn finish(id: usize, children: Vec<ZenChild>, nodes: &mut [ZenNode]) {
    let first = |c: &ZenChild, nodes: &[ZenNode]| match *c {
        ZenChild::Token(t) => t,
        ZenChild::Node(n) => nodes[n].start,
    };
    let last = |c: &ZenChild, nodes: &[ZenNode]| match *c {
        ZenChild::Token(t) => t,
        ZenChild::Node(n) => nodes[n].stop,
    };
    let start = children.first().map_or(0, |c| first(c, nodes));
    let stop = children.last().map_or(0, |c| last(c, nodes));
    let n = &mut nodes[id];
    n.children = children;
    n.start = start;
    n.stop = stop;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types(src: &str) -> Vec<u8> {
        let c: Vec<char> = src.chars().collect();
        lex(&c)
            .into_iter()
            .filter(|t| t.channel == DEFAULT_CHANNEL)
            .map(|t| t.ty)
            .collect()
    }

    #[test]
    fn lexes_like_antlr() {
        assert_eq!(
            types("A->B: hi\n"),
            vec![ID, ARROW, ID, COL, EVENT_PAYLOAD_LXR, EVENT_END, EOF]
        );
        assert_eq!(
            types("title x\nA.m()"),
            vec![
                TITLE,
                TITLE_CONTENT,
                TITLE_END,
                ID,
                DOT,
                ID,
                OPAR,
                CPAR,
                EOF
            ]
        );
        assert_eq!(types("A.title()"), vec![ID, DOT, ID, OPAR, CPAR, EOF]);
        assert_eq!(
            types("forEach(x) {}"),
            vec![WHILE, OPAR, ID, CPAR, OBRACE, CBRACE, EOF]
        );
        assert_eq!(types("== hi ==\n  == x"), vec![DIVIDER, DIVIDER, EOF]);
        assert_eq!(types("a == b"), vec![ID, EQ, ID, EOF]);
        assert_eq!(
            types("\"a b\" 12ms 1.5 $3"),
            vec![CSTRING, NUMBER_UNIT, FLOAT, MONEY, EOF]
        );
    }

    #[test]
    fn parses_nested_messages() {
        let d = parse("zenuml\nA.m() { B.n() }", "zenuml\nA.m() { B.n() }").unwrap();
        let stats = d.nodes.iter().filter(|n| n.rule == ZenRule::Stat).count();
        assert_eq!(stats, 2);
        assert_eq!(d.nodes[0].rule, ZenRule::Prog);
    }
}
