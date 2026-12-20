//! Parser for mermaid block diagrams (`block` / `block-beta`).
//!
//! A hand-written port of mermaid 11's `block.jison` lexer and grammar and of
//! the bookkeeping `blockDB` does with the statement tree (`setHierarchy` /
//! `populateBlockDatabase`).
//!
//! The lexer follows jison's semantics: rules are tried in order and the
//! first one that matches wins (not the longest), every start condition but
//! `INITIAL` is exclusive, and a rule whose pattern ends in a word character
//! only matches at a word boundary (jison appends `\b` to it). That is why a
//! node named `o` comes out of `C o--o F`: the node-id rule is tried before
//! the link rules.
//!
//! Anonymous blocks (`block … end`, `space`) are named the way `generateId`
//! names them: `id-<12 base-36 digits of Math.random()>-<counter>`. The
//! oracle seeds V8's generator, and [`V8Random`] replays it, so composite ids
//! (which reach the SVG) match.

use std::collections::HashMap;

use super::git::V8Random;
use crate::ir::{BlockArrowType, BlockClassDef, BlockDiagram, BlockEdge, BlockKind, BlockNode};
use crate::{Error, Result};

/// The seed the oracle passes V8 (`--random-seed=1`).
const RANDOM_SEED: u64 = 1;
/// `Math.random` calls mermaid makes before the block diagram's first
/// generated id.
const RANDOM_CALLS_BEFORE_PARSE: usize = 1;

/// The most blocks (spaces included) a diagram may hold: far beyond any real
/// diagram, small enough that measuring and placing them all stays quick.
const MAX_BLOCKS: usize = 10_000;

/// Parse a block diagram. `source` is the full text (frontmatter included);
/// `body` the diagram after the frontmatter.
pub fn parse(source: &str, body: &str) -> Result<BlockDiagram> {
    let body = strip_comments(body);
    let toks = lex(&body)?;
    let mut rng = V8Random::new(RANDOM_SEED);
    for _ in 0..RANDOM_CALLS_BEFORE_PARSE {
        rng.next_f64();
    }
    let mut p = Parser {
        toks,
        pos: 0,
        rng,
        counter: 0,
    };
    let doc = p.diagram()?;
    let mut db = Db::default();
    db.blocks.push(BlockNode {
        id: "root".into(),
        kind: BlockKind::Composite,
        columns: Some(-1),
        ..BlockNode::default()
    });
    db.index.insert("root".into(), 0);
    db.populate(doc, 0)?;
    let mut d = BlockDiagram {
        blocks: db.blocks,
        edges: db.edges,
        class_defs: db.classes,
        ..BlockDiagram::default()
    };
    if let Some(th) = super::frontmatter_theme(source) {
        d.theme = th;
    }
    Ok(d)
}

/// mermaid drops `%%` comment lines (and `%%{…}%%` directives) before the
/// diagram's own parser sees the text.
fn strip_comments(body: &str) -> String {
    body.lines()
        .filter(|l| !l.trim_start().starts_with("%%"))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    /// `block` / `block-beta`.
    Key,
    /// `block:`.
    IdBlock,
    Columns(i64),
    /// `space` / `space:n`.
    Space(String),
    End,
    NodeId(String),
    NodeStart(String),
    NodeEnd(String),
    ArrowStart,
    ArrowEnd,
    Dir(String),
    Str(String),
    Link(String),
    StartLink,
    LinkLabel,
    Size(String),
    ClassDef,
    ClassDefId(String),
    StyleOpts(String),
    Class,
    ClassIds(String),
    StyleClass(String),
    Style,
    StyleIds(String),
    StyleData(String),
    /// Tokens the grammar has no place for (`default`, `linkStyle`,
    /// markdown strings, accessibility statements, …).
    Other(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Initial,
    Str,
    MdStr,
    Node,
    BlockArrow,
    ArrowDir,
    LLabel,
    Class,
    ClassStyle,
    ClassDef,
    ClassDefId,
    StyleStmnt,
    StyleDefinition,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// jison's implicit `\b` after a literal ending in a word character.
fn lit_word(s: &str, lit: &str) -> bool {
    s.starts_with(lit) && !s[lit.len()..].starts_with(is_word)
}

fn ws_len(s: &str) -> usize {
    s.len() - s.trim_start().len()
}

/// `\w+` at the start of `s`.
fn word_len(s: &str) -> usize {
    s.find(|c: char| !is_word(c)).unwrap_or(s.len())
}

/// `(\w+)+((","\s*\w+)*)`: a comma-separated id list.
fn id_list_len(s: &str) -> usize {
    let mut n = word_len(s);
    if n == 0 {
        return 0;
    }
    loop {
        let rest = &s[n..];
        let Some(after) = rest.strip_prefix(',') else {
            break;
        };
        let w = ws_len(after);
        let k = word_len(&after[w..]);
        if k == 0 {
            break;
        }
        n += 1 + w + k;
    }
    n
}

/// The link patterns, as `(length, is_start_link)`:
///
/// ```text
/// \s*[xo<]?\-\-+[-xo>]\s*     LINK
/// \s*[xo<]?\=\=+[=xo>]\s*     LINK
/// \s*[xo<]?\-?\.+\-[xo>]?\s*  LINK
/// \s*\~\~[\~]+\s*             LINK   (not in LLABEL)
/// \s*[xo<]?\-\-\s*            START_LINK (only when `start`)
/// \s*[xo<]?\=\=\s*            START_LINK
/// \s*[xo<]?\-\.\s*            START_LINK
/// ```
fn match_link(s: &str, tilde: bool, start: bool) -> Option<(usize, bool)> {
    let b = s.as_bytes();
    let lead = ws_len(s);
    let trail = |i: usize| i + ws_len(&s[i..]);
    let head = |i: usize| -> usize {
        if i < b.len() && matches!(b[i], b'x' | b'o' | b'<') {
            i + 1
        } else {
            i
        }
    };
    // Repeated character `c` (at least `min`) followed by one of `end`, with
    // the regex engine's backtracking into the run.
    let run_then = |i: usize, c: u8, min: usize, end: &[u8]| -> Option<usize> {
        let mut j = i;
        while j < b.len() && b[j] == c {
            j += 1;
        }
        let mut k = j;
        while k >= i + min {
            if k < b.len() && end.contains(&b[k]) {
                return Some(k + 1);
            }
            if k == 0 {
                break;
            }
            k -= 1;
        }
        None
    };
    // The `[xo<]?` is itself optional: a regex tries with it first, then
    // without (which only matters when the run would not otherwise match).
    let heads = |i: usize| {
        let h = head(i);
        if h != i {
            vec![h, i]
        } else {
            vec![i]
        }
    };
    for h in heads(lead) {
        if let Some(e) = run_then(h, b'-', 2, b"-xo>") {
            return Some((trail(e), false));
        }
    }
    for h in heads(lead) {
        if let Some(e) = run_then(h, b'=', 2, b"=xo>") {
            return Some((trail(e), false));
        }
    }
    for h in heads(lead) {
        for dash in [true, false] {
            let mut i = h;
            if dash {
                if i < b.len() && b[i] == b'-' {
                    i += 1;
                } else {
                    continue;
                }
            }
            if let Some(mut e) = run_then(i, b'.', 1, b"-") {
                if e < b.len() && matches!(b[e], b'x' | b'o' | b'>') {
                    e += 1;
                }
                return Some((trail(e), false));
            }
        }
    }
    if tilde && s[lead..].starts_with("~~~") {
        let mut e = lead + 2;
        while e < b.len() && b[e] == b'~' {
            e += 1;
        }
        return Some((trail(e), false));
    }
    if start {
        for pat in ["--", "==", "-."] {
            for h in heads(lead) {
                if s[h..].starts_with(pat) {
                    return Some((trail(h + 2), true));
                }
            }
        }
    }
    None
}

/// The characters a node id may not contain:
/// `[^\(\[\n\-\)\{\}\s\<\>:=]`.
fn is_node_id_char(c: char) -> bool {
    !matches!(
        c,
        '(' | '[' | '\n' | '-' | ')' | '{' | '}' | '<' | '>' | ':' | '='
    ) && !c.is_whitespace()
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut stack = vec![State::Initial];
    let mut i = 0;
    let err = |i: usize, src: &str| {
        let line = src[..i].matches('\n').count() + 1;
        Error::Parse(format!(
            "block: lexical error on line {line}: unrecognized text {:?}",
            src[i..].chars().take(10).collect::<String>()
        ))
    };
    loop {
        let s = &src[i..];
        let state = *stack.last().unwrap_or(&State::Initial);
        if s.is_empty() {
            if state == State::Initial {
                return Ok(toks);
            }
            return Err(Error::Parse("block: unexpected end of input".into()));
        }
        // (length consumed, token)
        let (n, tok): (usize, Option<Tok>) = match state {
            State::Initial => {
                if lit_word(s, "block-beta") {
                    (10, Some(Tok::Key))
                } else if s.starts_with("block:") {
                    (6, Some(Tok::IdBlock))
                } else if lit_word(s, "block") {
                    (5, Some(Tok::Key))
                } else if ws_len(s) > 0 {
                    (ws_len(s), None)
                } else if let Some(t) = columns(s) {
                    t
                } else if s.starts_with("\"`") {
                    stack.push(State::MdStr);
                    (2, None)
                } else if s.starts_with('"') {
                    stack.push(State::Str);
                    (1, None)
                } else if let Some(n) = space_num(s) {
                    (n, Some(Tok::Space(s[6..n].to_string())))
                } else if lit_word(s, "space") {
                    (5, Some(Tok::Space("1".into())))
                } else if lit_word(s, "default") {
                    (7, Some(Tok::Other("DEFAULT")))
                } else if lit_word(s, "linkStyle") {
                    (9, Some(Tok::Other("LINKSTYLE")))
                } else if lit_word(s, "interpolate") {
                    (11, Some(Tok::Other("INTERPOLATE")))
                } else if let Some(n) = kw_ws(s, "classDef") {
                    stack.push(State::ClassDef);
                    (n, Some(Tok::ClassDef))
                } else if let Some(n) = kw_ws(s, "class") {
                    stack.push(State::Class);
                    (n, Some(Tok::Class))
                } else if let Some(n) = kw_ws(s, "style") {
                    stack.push(State::StyleStmnt);
                    (n, Some(Tok::Style))
                } else if let Some(n) = acc(s, "accTitle", ':') {
                    stack.push(State::AccTitle);
                    (n, Some(Tok::Other("acc_title")))
                } else if let Some(n) = acc(s, "accDescr", ':') {
                    stack.push(State::AccDescr);
                    (n, Some(Tok::Other("acc_descr")))
                } else if let Some(n) = acc(s, "accDescr", '{') {
                    stack.push(State::AccDescrMultiline);
                    (n, None)
                } else if lit_word(s, "end") {
                    (3 + ws_len(&s[3..]), Some(Tok::End))
                } else if let Some(open) = [
                    "-)", "(-", "))", ")", "(((", "((", "{{", "{", ">", "([", "(", "[[", "[|",
                    "[(", ")))", "[\\", "[/", "[",
                ]
                .into_iter()
                .find(|o| s.starts_with(o))
                {
                    stack.push(State::Node);
                    (open.len(), Some(Tok::NodeStart(open.to_string())))
                } else if s.starts_with("<[") {
                    stack.push(State::BlockArrow);
                    (2, Some(Tok::ArrowStart))
                } else if s.starts_with(is_node_id_char) {
                    let n = s.find(|c| !is_node_id_char(c)).unwrap_or(s.len());
                    (n, Some(Tok::NodeId(s[..n].to_string())))
                } else if let Some((n, start)) = match_link(s, true, true) {
                    if start {
                        stack.push(State::LLabel);
                        (n, Some(Tok::StartLink))
                    } else {
                        (n, Some(Tok::Link(s[..n].to_string())))
                    }
                } else if let Some(n) = size(s) {
                    (n, Some(Tok::Size(s[1..n].to_string())))
                } else {
                    return Err(err(i, src));
                }
            }
            State::Node => {
                if let Some(close) = [
                    "(((", ")))", "))", "}}", "}", "(-", "-)", "((", "]]", "(", "])", "\\]", "/]",
                    ")]", ")", "]>", "]",
                ]
                .into_iter()
                .find(|c| s.starts_with(c))
                {
                    stack.pop();
                    (close.len(), Some(Tok::NodeEnd(close.to_string())))
                } else if s.starts_with("\"`") {
                    stack.push(State::MdStr);
                    (2, None)
                } else if s.starts_with('"') {
                    stack.push(State::Str);
                    (1, None)
                } else {
                    return Err(err(i, src));
                }
            }
            State::BlockArrow => {
                if s.starts_with("\"`") {
                    stack.push(State::MdStr);
                    (2, None)
                } else if s.starts_with('"') {
                    stack.push(State::Str);
                    (1, None)
                } else if let Some(rest) = s.strip_prefix("]>") {
                    let w = ws_len(rest);
                    if rest[w..].starts_with('(') {
                        stack.push(State::ArrowDir);
                        (2 + w + 1, None)
                    } else {
                        return Err(err(i, src));
                    }
                } else {
                    return Err(err(i, src));
                }
            }
            State::ArrowDir => {
                if let Some(n) = ["right", "left", "x", "y", "up", "down"]
                    .into_iter()
                    .find_map(|d| dir(s, d))
                {
                    let text = &s[..n];
                    let text = match text.strip_prefix(',') {
                        Some(r) => r.trim_start(),
                        None => text,
                    };
                    (n, Some(Tok::Dir(text.to_string())))
                } else if let Some(rest) = s.strip_prefix(')') {
                    stack.pop();
                    stack.pop();
                    (1 + ws_len(rest), Some(Tok::ArrowEnd))
                } else {
                    return Err(err(i, src));
                }
            }
            State::Str => {
                if s.starts_with('"') {
                    stack.pop();
                    (1, None)
                } else {
                    let n = s.find('"').unwrap_or(s.len());
                    (n, Some(Tok::Str(s[..n].to_string())))
                }
            }
            State::MdStr => {
                // `[^`"]+` (MD_STR), then `` `" `` (pop).
                let n = s.find(['`', '"']).unwrap_or(s.len());
                if n > 0 {
                    (n, Some(Tok::Other("MD_STR")))
                } else if s.starts_with("`\"") {
                    stack.pop();
                    (2, None)
                } else {
                    return Err(err(i, src));
                }
            }
            State::LLabel => {
                if s.starts_with("\"`") {
                    stack.push(State::MdStr);
                    (2, None)
                } else if s.starts_with('"') {
                    stack.push(State::Str);
                    (1, Some(Tok::LinkLabel))
                } else if let Some((n, false)) = match_link(s, false, false) {
                    stack.pop();
                    (n, Some(Tok::Link(s[..n].to_string())))
                } else {
                    return Err(err(i, src));
                }
            }
            State::ClassDef => {
                let w = word_len(s);
                if s.starts_with("DEFAULT") && ws_len(&s[7..]) > 0 {
                    stack.pop();
                    stack.push(State::ClassDefId);
                    (7 + ws_len(&s[7..]), Some(Tok::Other("DEFAULT_CLASSDEF_ID")))
                } else if w > 0 && ws_len(&s[w..]) > 0 {
                    stack.pop();
                    stack.push(State::ClassDefId);
                    let n = w + ws_len(&s[w..]);
                    (n, Some(Tok::ClassDefId(s[..n].to_string())))
                } else {
                    return Err(err(i, src));
                }
            }
            State::ClassDefId => {
                stack.pop();
                let n = s.find('\n').unwrap_or(s.len());
                (n, Some(Tok::StyleOpts(s[..n].to_string())))
            }
            State::Class | State::StyleStmnt => {
                let n = id_list_len(s);
                if n == 0 {
                    return Err(err(i, src));
                }
                stack.pop();
                if state == State::Class {
                    stack.push(State::ClassStyle);
                    (n, Some(Tok::ClassIds(s[..n].to_string())))
                } else {
                    stack.push(State::StyleDefinition);
                    (n, Some(Tok::StyleIds(s[..n].to_string())))
                }
            }
            State::ClassStyle | State::StyleDefinition => {
                stack.pop();
                let n = s.find('\n').unwrap_or(s.len());
                let t = s[..n].to_string();
                (
                    n,
                    Some(if state == State::ClassStyle {
                        Tok::StyleClass(t)
                    } else {
                        Tok::StyleData(t)
                    }),
                )
            }
            State::AccTitle | State::AccDescr => {
                stack.pop();
                let n = s.find('\n').unwrap_or(s.len());
                (n, Some(Tok::Other("acc_value")))
            }
            State::AccDescrMultiline => {
                if s.starts_with('}') {
                    stack.pop();
                    (1, None)
                } else {
                    let n = s.find('}').unwrap_or(s.len());
                    (n, Some(Tok::Other("acc_descr_multiline_value")))
                }
            }
        };
        if n == 0 {
            return Err(err(i, src));
        }
        if let Some(t) = tok {
            toks.push(t);
        }
        i += n;
    }
}

/// `"columns"\s+"auto"` (→ -1) and `"columns"\s+[\d]+`.
fn columns(s: &str) -> Option<(usize, Option<Tok>)> {
    let rest = s.strip_prefix("columns")?;
    let w = ws_len(rest);
    if w == 0 {
        return None;
    }
    let after = &rest[w..];
    if lit_word(after, "auto") {
        return Some((7 + w + 4, Some(Tok::Columns(-1))));
    }
    let d = after
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after.len());
    if d == 0 {
        return None;
    }
    let v = js_parse_int(&after[..d]);
    Some((7 + w + d, Some(Tok::Columns(v))))
}

/// `parseInt` of a run of digits (saturating instead of losing precision).
fn js_parse_int(digits: &str) -> i64 {
    digits.parse().unwrap_or(i64::MAX)
}

/// `space[:]\d+`.
fn space_num(s: &str) -> Option<usize> {
    let rest = s.strip_prefix("space:")?;
    let d = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    (d > 0).then_some(6 + d)
}

/// `':'\d+`.
fn size(s: &str) -> Option<usize> {
    let rest = s.strip_prefix(':')?;
    let d = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    (d > 0).then_some(1 + d)
}

/// A keyword followed by at least one whitespace character (`"class"\s+`).
fn kw_ws(s: &str, kw: &str) -> Option<usize> {
    let rest = s.strip_prefix(kw)?;
    let w = ws_len(rest);
    (w > 0).then_some(kw.len() + w)
}

/// `accTitle\s*":"\s*` and friends.
fn acc(s: &str, kw: &str, sep: char) -> Option<usize> {
    let rest = s.strip_prefix(kw)?;
    let w = ws_len(rest);
    let after = rest[w..].strip_prefix(sep)?;
    Some(kw.len() + w + 1 + ws_len(after))
}

/// `","?\s*<dir>\s*`.
fn dir(s: &str, d: &str) -> Option<usize> {
    let mut i = 0;
    if s.starts_with(',') {
        i = 1;
    }
    i += ws_len(&s[i..]);
    if !s[i..].starts_with(d) {
        return None;
    }
    i += d.len();
    Some(i + ws_len(&s[i..]))
}

// ---------------------------------------------------------------------------
// Grammar
// ---------------------------------------------------------------------------

/// A parsed node reference: `$$` of the grammar's `node` rule.
#[derive(Debug, Clone, Default)]
struct NodeRef {
    id: String,
    label: Option<String>,
    type_str: Option<String>,
    directions: Vec<String>,
}

/// One element of the statement list `setHierarchy` receives.
#[derive(Debug, Clone)]
enum Stmt {
    Block {
        id: String,
        label: Option<String>,
        kind: BlockKind,
        directions: Vec<String>,
        width_in_columns: Option<f64>,
        /// `Some` for composites and spaces (`children: []`).
        children: Option<Vec<Stmt>>,
        /// A space's `width` (how many columns it fills).
        space_width: Option<f64>,
    },
    Edge {
        id: String,
        start: String,
        end: String,
        label: String,
        type_str: String,
    },
    Columns(i64),
    ClassDef {
        id: String,
        css: String,
    },
    ApplyClass {
        ids: String,
        class: String,
    },
    ApplyStyles {
        ids: String,
        styles: String,
    },
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    rng: V8Random,
    counter: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn unexpected(&self) -> Error {
        match self.peek() {
            Some(t) => Error::Parse(format!("block: unexpected token {t:?}")),
            None => Error::Parse("block: unexpected end of input".into()),
        }
    }

    /// `generateId`: `'id-' + Math.random().toString(36).substr(2, 12) + '-' + cnt`.
    fn generate_id(&mut self) -> String {
        self.counter += 1;
        let r = js_radix36(self.rng.next_f64());
        let digits: String = r.chars().skip(2).take(12).collect();
        format!("id-{digits}-{}", self.counter)
    }

    /// `start: BLOCK_DIAGRAM_KEY document EOF`.
    fn diagram(&mut self) -> Result<Vec<Stmt>> {
        if self.next() != Some(Tok::Key) {
            return Err(Error::Parse("block: expected `block`".into()));
        }
        let doc = self.document()?;
        if self.peek().is_some() {
            return Err(self.unexpected());
        }
        Ok(doc)
    }

    /// `document: statement | statement document` — at least one statement,
    /// up to `end` or the end of input.
    fn document(&mut self) -> Result<Vec<Stmt>> {
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None | Some(Tok::End) if !out.is_empty() => return Ok(out),
                _ => {}
            }
            self.statement(&mut out)?;
        }
    }

    fn statement(&mut self, out: &mut Vec<Stmt>) -> Result<()> {
        match self.next() {
            Some(Tok::Space(n)) => {
                let id = self.generate_id();
                out.push(Stmt::Block {
                    id,
                    label: None,
                    kind: BlockKind::Space,
                    directions: Vec::new(),
                    width_in_columns: None,
                    children: Some(Vec::new()),
                    space_width: Some(n.parse::<f64>().unwrap_or(f64::NAN)),
                });
            }
            Some(Tok::Columns(c)) => out.push(Stmt::Columns(c)),
            Some(Tok::ClassDef) => {
                let id = match self.next() {
                    Some(Tok::ClassDefId(id)) => id,
                    _ => return Err(self.unexpected()),
                };
                let Some(Tok::StyleOpts(css)) = self.next() else {
                    return Err(self.unexpected());
                };
                out.push(Stmt::ClassDef {
                    id: id.trim().to_string(),
                    css: css.trim().to_string(),
                });
            }
            Some(Tok::Class) => {
                let Some(Tok::ClassIds(ids)) = self.next() else {
                    return Err(self.unexpected());
                };
                let Some(Tok::StyleClass(class)) = self.next() else {
                    return Err(self.unexpected());
                };
                out.push(Stmt::ApplyClass {
                    ids: ids.trim().to_string(),
                    class: class.trim().to_string(),
                });
            }
            Some(Tok::Style) => {
                let Some(Tok::StyleIds(ids)) = self.next() else {
                    return Err(self.unexpected());
                };
                let Some(Tok::StyleData(styles)) = self.next() else {
                    return Err(self.unexpected());
                };
                out.push(Stmt::ApplyStyles {
                    ids: ids.trim().to_string(),
                    styles: styles.trim().to_string(),
                });
            }
            Some(Tok::IdBlock) => {
                // `id-block nodeStatement document end`: the node statement
                // names the composite (and may give it a label and a width).
                let mut head = Vec::new();
                self.node_statement(&mut head)?;
                let [Stmt::Block {
                    id,
                    label,
                    directions,
                    width_in_columns,
                    ..
                }] = <[Stmt; 1]>::try_from(head)
                    .map_err(|_| Error::Parse("block: a `block:` id cannot be an edge".into()))?
                else {
                    unreachable!("node_statement yields blocks")
                };
                let children = self.document()?;
                if self.next() != Some(Tok::End) {
                    return Err(self.unexpected());
                }
                // `const id2 = yy.generateId()`: drawn and discarded.
                self.generate_id();
                out.push(Stmt::Block {
                    id,
                    label,
                    kind: BlockKind::Composite,
                    directions,
                    width_in_columns,
                    children: Some(children),
                    space_width: None,
                });
            }
            Some(Tok::Key) => {
                let children = self.document()?;
                if self.next() != Some(Tok::End) {
                    return Err(self.unexpected());
                }
                let id = self.generate_id();
                out.push(Stmt::Block {
                    id,
                    label: Some(String::new()),
                    kind: BlockKind::Composite,
                    directions: Vec::new(),
                    width_in_columns: None,
                    children: Some(children),
                    space_width: None,
                });
            }
            Some(Tok::NodeId(_)) => {
                self.pos -= 1;
                self.node_statement(out)?;
            }
            _ => {
                self.pos = self.pos.saturating_sub(1);
                return Err(self.unexpected());
            }
        }
        Ok(())
    }

    /// `nodeStatement: node SIZE | node | nodeStatement link node`.
    fn node_statement(&mut self, out: &mut Vec<Stmt>) -> Result<()> {
        let first = self.node()?;
        let mut wic = Some(1.0);
        if let Some(Tok::Size(n)) = self.peek() {
            wic = Some(n.parse::<f64>().unwrap_or(f64::NAN));
            self.pos += 1;
        }
        if !matches!(self.peek(), Some(Tok::Link(_) | Tok::StartLink)) {
            out.push(Stmt::Block {
                id: first.id,
                label: first.label,
                kind: type_str_to_kind(first.type_str.as_deref()),
                directions: first.directions,
                width_in_columns: wic,
                children: None,
                space_width: None,
            });
            return Ok(());
        }
        let (type_str, label) = self.link()?;
        let target = self.node()?;
        if matches!(self.peek(), Some(Tok::Link(_) | Tok::StartLink)) {
            return Err(Error::Parse(
                "block: chained edges (`A --> B --> C`) are not supported".into(),
            ));
        }
        // `[ {id, label, type, directions}, edge, {id, label, type, directions} ]`:
        // the source loses its width (the reduced node statement is rebuilt).
        out.push(Stmt::Block {
            id: first.id.clone(),
            label: first.label.clone(),
            kind: type_str_to_kind(first.type_str.as_deref()),
            directions: first.directions.clone(),
            width_in_columns: None,
            children: None,
            space_width: None,
        });
        out.push(Stmt::Edge {
            id: format!("{}-{}", first.id, target.id),
            start: first.id,
            end: target.id.clone(),
            label,
            type_str,
        });
        out.push(Stmt::Block {
            id: target.id,
            label: target.label,
            kind: type_str_to_kind(target.type_str.as_deref()),
            directions: target.directions,
            width_in_columns: None,
            children: None,
            space_width: None,
        });
        Ok(())
    }

    /// `link: LINK | START_LINK LINK_LABEL STR LINK`, as `(type, label)`.
    fn link(&mut self) -> Result<(String, String)> {
        match self.next() {
            Some(Tok::Link(t)) => Ok((t, String::new())),
            Some(Tok::StartLink) => {
                if self.next() != Some(Tok::LinkLabel) {
                    return Err(self.unexpected());
                }
                let Some(Tok::Str(label)) = self.next() else {
                    return Err(self.unexpected());
                };
                let Some(Tok::Link(t)) = self.next() else {
                    return Err(self.unexpected());
                };
                Ok((t, label))
            }
            _ => Err(self.unexpected()),
        }
    }

    /// `node: NODE_ID | NODE_ID nodeShapeNLabel`.
    fn node(&mut self) -> Result<NodeRef> {
        let Some(Tok::NodeId(id)) = self.next() else {
            self.pos -= 1;
            return Err(self.unexpected());
        };
        let mut node = NodeRef {
            id,
            ..NodeRef::default()
        };
        match self.peek() {
            Some(Tok::NodeStart(open)) => {
                let open = open.clone();
                self.pos += 1;
                let Some(Tok::Str(label)) = self.next() else {
                    return Err(self.unexpected());
                };
                let Some(Tok::NodeEnd(close)) = self.next() else {
                    return Err(self.unexpected());
                };
                node.label = Some(label);
                node.type_str = Some(open + &close);
            }
            Some(Tok::ArrowStart) => {
                self.pos += 1;
                let Some(Tok::Str(label)) = self.next() else {
                    return Err(self.unexpected());
                };
                let mut dirs = Vec::new();
                while let Some(Tok::Dir(d)) = self.peek() {
                    dirs.push(d.clone());
                    self.pos += 1;
                }
                if dirs.is_empty() || self.next() != Some(Tok::ArrowEnd) {
                    return Err(self.unexpected());
                }
                node.label = Some(label);
                node.type_str = Some("<[]>".into());
                node.directions = dirs;
            }
            _ => {}
        }
        Ok(node)
    }
}

/// `typeStr2Type`.
fn type_str_to_kind(t: Option<&str>) -> BlockKind {
    match t.unwrap_or("") {
        "[]" => BlockKind::Square,
        "()" => BlockKind::Round,
        "(())" => BlockKind::Circle,
        ">]" => BlockKind::RectLeftInvArrow,
        "{}" => BlockKind::Diamond,
        "{{}}" => BlockKind::Hexagon,
        "([])" => BlockKind::Stadium,
        "[[]]" => BlockKind::Subroutine,
        "[()]" => BlockKind::Cylinder,
        "((()))" => BlockKind::DoubleCircle,
        "[//]" => BlockKind::LeanRight,
        "[\\\\]" => BlockKind::LeanLeft,
        "[/\\]" => BlockKind::Trapezoid,
        "[\\/]" => BlockKind::InvTrapezoid,
        "<[]>" => BlockKind::BlockArrow,
        _ => BlockKind::Na,
    }
}

/// `edgeStrToEdgeData` (the end) and `edgeStrToEdgeStartData` (the start).
fn arrow_types(type_str: &str) -> (BlockArrowType, BlockArrowType) {
    let t = type_str.trim();
    let end = match t.chars().last() {
        Some('x') => BlockArrowType::Cross,
        Some('o') => BlockArrowType::Circle,
        Some('>') => BlockArrowType::Point,
        _ => BlockArrowType::None,
    };
    let start = match t.chars().next() {
        Some('x') => BlockArrowType::Cross,
        Some('o') => BlockArrowType::Circle,
        Some('<') => BlockArrowType::Point,
        _ => BlockArrowType::Open,
    };
    (start, end)
}

// ---------------------------------------------------------------------------
// The database (`blockDB.ts`)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Db {
    /// Every block object created, in creation order. Index 0 is the root.
    blocks: Vec<BlockNode>,
    /// `blockDatabase`: id → the block object stored under it.
    index: HashMap<String, usize>,
    edges: Vec<BlockEdge>,
    edge_count: HashMap<String, usize>,
    classes: Vec<BlockClassDef>,
}

impl Db {
    /// `populateBlockDatabase`.
    fn populate(&mut self, list: Vec<Stmt>, parent: usize) -> Result<()> {
        let mut children = Vec::new();
        for st in list {
            match st {
                Stmt::ClassDef { id, css } => self.add_style_class(&id, &css),
                Stmt::ApplyClass { ids, class } => self.set_css_class(&ids, &class),
                Stmt::ApplyStyles { ids, styles } => {
                    if !styles.is_empty() {
                        self.add_style(&ids, &styles)?;
                    }
                }
                Stmt::Columns(c) => self.blocks[parent].columns = Some(c),
                Stmt::Edge {
                    id,
                    start,
                    end,
                    label,
                    type_str,
                } => {
                    let count = self.edge_count.entry(id.clone()).or_insert(0);
                    *count += 1;
                    let (arrow_start, arrow_end) = arrow_types(&type_str);
                    self.edges.push(BlockEdge {
                        id: format!("{count}-{id}"),
                        start,
                        end,
                        label,
                        thick: type_str.contains("=="),
                        dotted: type_str.contains(".-"),
                        arrow_start,
                        arrow_end,
                    });
                }
                Stmt::Block {
                    id,
                    label,
                    kind,
                    directions,
                    width_in_columns,
                    children: kids,
                    space_width,
                } => {
                    let label = match label {
                        Some(l) if !l.is_empty() => l,
                        _ if kind == BlockKind::Composite => String::new(),
                        _ => id.clone(),
                    };
                    let me = self.blocks.len();
                    self.blocks.push(BlockNode {
                        id: id.clone(),
                        label: label.clone(),
                        kind,
                        directions,
                        width_in_columns: width_in_columns.unwrap_or(1.0),
                        ..BlockNode::default()
                    });
                    let existing = self.index.get(&id).copied();
                    match existing {
                        None => {
                            self.index.insert(id.clone(), me);
                        }
                        Some(e) => {
                            if kind != BlockKind::Na {
                                self.blocks[e].kind = kind;
                            }
                            if label != id {
                                self.blocks[e].label = label;
                            }
                        }
                    }
                    if let Some(kids) = kids {
                        self.populate(kids, me)?;
                    }
                    if kind == BlockKind::Space {
                        let w = space_width.unwrap_or(1.0);
                        // mermaid makes one block per column of `space:n`;
                        // cap it so a short input cannot ask for billions.
                        if self.blocks.len() as f64 + w > MAX_BLOCKS as f64 {
                            return Err(Error::Parse(format!(
                                "block: `space:{w}` would make more than {MAX_BLOCKS} blocks"
                            )));
                        }
                        let mut j = 0.0;
                        while j < w {
                            let mut clone = self.blocks[me].clone();
                            clone.id = format!("{id}-{j}");
                            let c = self.blocks.len();
                            self.index.insert(clone.id.clone(), c);
                            self.blocks.push(clone);
                            children.push(c);
                            j += 1.0;
                        }
                    } else if existing.is_none() {
                        children.push(me);
                    }
                }
            }
        }
        self.blocks[parent].children = children;
        Ok(())
    }

    /// `addStyleClass`.
    fn add_style_class(&mut self, id: &str, attrs: &str) {
        let i = match self.classes.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                self.classes.push(BlockClassDef {
                    id: id.to_string(),
                    styles: Vec::new(),
                    text_styles: Vec::new(),
                });
                self.classes.len() - 1
            }
        };
        let class = &mut self.classes[i];
        for attrib in attrs.split(',') {
            // `attrib.replace(/([^;]*);/, '$1')`: drop the first `;`.
            let fixed = match attrib.find(';') {
                Some(k) => format!("{}{}", &attrib[..k], &attrib[k + 1..]),
                None => attrib.to_string(),
            };
            let fixed = fixed.trim().to_string();
            if attrib.contains("color") {
                let s = fixed.replacen("fill", "bgFill", 1);
                class.text_styles.push(s.replacen("color", "fill", 1));
            }
            class.styles.push(fixed);
        }
    }

    /// `setCssClass`. A block the class names that does not exist yet is
    /// created on the side (it is not part of the hierarchy, so it is not
    /// drawn).
    fn set_css_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            let id = id.trim();
            let i = match self.index.get(id) {
                Some(&i) => i,
                None => {
                    self.blocks.push(BlockNode {
                        id: id.to_string(),
                        ..BlockNode::default()
                    });
                    let i = self.blocks.len() - 1;
                    self.index.insert(id.to_string(), i);
                    i
                }
            };
            self.blocks[i].classes.push(class.to_string());
        }
    }

    /// `addStyle2Node`: mermaid throws when the block is not known yet.
    fn add_style(&mut self, id: &str, styles: &str) -> Result<()> {
        let Some(&i) = self.index.get(id) else {
            return Err(Error::Parse(format!(
                "block: `style` names an unknown block `{id}`"
            )));
        };
        self.blocks[i].styles = styles.split(',').map(str::to_string).collect();
        Ok(())
    }
}

/// JavaScript's `Number.prototype.toString(36)` for a value in `[0, 1)`:
/// V8's `DoubleToRadixCString`, which emits digits until the value is
/// uniquely identified and rounds the last one half-to-even.
pub(crate) fn js_radix36(value: f64) -> String {
    const CHARS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    const RADIX: f64 = 36.0;
    let mut integer = value.floor();
    let mut fraction = value - integer;
    let next_up = f64::from_bits(value.to_bits() + 1);
    let mut delta = (0.5 * (next_up - value)).max(f64::from_bits(1));
    let mut digits: Vec<u8> = Vec::new();
    if fraction >= delta {
        loop {
            fraction *= RADIX;
            delta *= RADIX;
            let digit = fraction as usize;
            digits.push(CHARS[digit]);
            fraction -= digit as f64;
            if (fraction > 0.5 || (fraction == 0.5 && digit & 1 == 1)) && fraction + delta > 1.0 {
                // Round up, carrying into earlier digits.
                loop {
                    match digits.pop() {
                        None => {
                            integer += 1.0;
                            break;
                        }
                        Some(c) => {
                            let d = CHARS.iter().position(|&x| x == c).unwrap_or(0);
                            if d + 1 < 36 {
                                digits.push(CHARS[d + 1]);
                                break;
                            }
                        }
                    }
                }
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    let mut out = format!("{}", integer as u64);
    if !digits.is_empty() {
        out.push('.');
        out.push_str(std::str::from_utf8(&digits).unwrap_or(""));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_spaces_are_refused() {
        for src in ["block\n space:100000000", "block\n space:99999999999"] {
            let err = parse(src, src).unwrap_err();
            assert!(err.to_string().contains("more than 10000 blocks"), "{err}");
        }
        // Many modest runs add up to the same cap.
        let many = format!("block\n{}", " space:5000\n".repeat(3));
        assert!(parse(&many, &many).is_err());
        let ok = "block\n space:9000\n a";
        assert!(parse(ok, ok).is_ok());
    }

    #[test]
    fn generated_ids_replay_the_oracle() {
        let mut p = Parser {
            toks: Vec::new(),
            pos: 0,
            rng: V8Random::new(RANDOM_SEED),
            counter: 0,
        };
        p.rng.next_f64();
        assert_eq!(p.generate_id(), "id-9v9zs7l38v7-1");
        assert_eq!(p.generate_id(), "id-vy97nubbuq-2");
    }

    #[test]
    fn lexes_shapes_links_and_arrows() {
        let d = parse("", "block\n  A[\\\"x\"\\] C o--o F\n  b<[\"L\"]>(x, down)").unwrap();
        let ids: Vec<&str> = d.blocks[0]
            .children
            .iter()
            .map(|&c| d.blocks[c].id.as_str())
            .collect();
        assert_eq!(ids, ["A", "C", "o", "F", "b"]);
        assert_eq!(d.blocks[d.blocks[0].children[0]].kind, BlockKind::LeanLeft);
        assert_eq!(d.edges[0].id, "1-o-F");
        assert_eq!(d.edges[0].arrow_end, BlockArrowType::Circle);
        assert_eq!(d.blocks[d.blocks[0].children[4]].directions, ["x", "down"]);
    }

    #[test]
    fn spaces_and_composites_take_ids_in_reduction_order() {
        let d = parse("", "block\n columns 3\n B space\n block BL\n D\n end").unwrap();
        let root = &d.blocks[0];
        assert_eq!(root.columns, Some(3));
        let ids: Vec<&str> = root
            .children
            .iter()
            .map(|&c| d.blocks[c].id.as_str())
            .collect();
        assert_eq!(ids, ["B", "id-9v9zs7l38v7-1-0", "id-vy97nubbuq-2"]);
    }

    #[test]
    fn a_repeated_block_updates_the_first() {
        let d = parse("", "block\n a b:2 a[\"A\"]:3").unwrap();
        assert_eq!(d.blocks[0].children.len(), 2);
        let a = &d.blocks[d.blocks[0].children[0]];
        assert_eq!(
            (a.label.as_str(), a.kind, a.width_in_columns),
            ("A", BlockKind::Square, 1.0)
        );
    }
}
