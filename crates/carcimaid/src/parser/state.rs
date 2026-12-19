//! Parser for mermaid state diagrams (`stateDiagram` / `stateDiagram-v2`).
//!
//! A hand-written port of mermaid 11's `stateDiagram.jison` lexer and grammar,
//! followed by the bookkeeping `StateDB` does once a diagram is parsed: the
//! `[*]` start/end ids, concurrency regions (`--`), the root-level state table
//! that `class` / `style` / `classDef` statements write to, and the
//! `dataFetcher` walk that turns the statement tree into the flat node / edge
//! lists mermaid's unified renderer lays out. Ids, DOM ids and the order of
//! nodes and edges follow mermaid exactly, since they decide both the DOM and
//! the dagre layout.

use std::collections::HashMap;

use crate::ir::{Direction, StateDiagram, StateEdge, StateNode, StateShape};
use crate::{Error, Result};

/// Parse a state diagram body (frontmatter already stripped).
pub fn parse(source: &str) -> Result<StateDiagram> {
    let source = preprocess(source);
    let tokens = Lexer::new(&source).tokens()?;
    let mut p = Parser {
        toks: tokens,
        pos: 0,
        divider_count: 0,
        acc_title: None,
        acc_descr: None,
    };
    p.start()?;
    let doc = p.document(false)?;
    if !matches!(p.peek(), Tok::Eof) {
        return Err(Error::Parse(format!(
            "unexpected token {:?} in state diagram",
            p.peek()
        )));
    }
    let mut d = build(doc)?;
    d.acc_title = p.acc_title;
    d.acc_descr = p.acc_descr;
    Ok(d)
}

/// mermaid's text preprocessing before the parser sees the source: init
/// directives and `%%` comment lines are removed (`cleanupComments`), and
/// `#name;` entity escapes are encoded (`encodeEntities`) so their `;` does
/// not end a description.
pub(crate) fn preprocess(source: &str) -> String {
    // Drop `%%{ … }%%` directives.
    let mut s = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(i) = rest.find("%%{") {
        s.push_str(&rest[..i]);
        match rest[i..].find("}%%") {
            Some(j) => rest = &rest[i + j + 3..],
            None => {
                rest = "";
            }
        }
    }
    s.push_str(rest);
    // `cleanupComments`: whole `%%` comment lines go (with their newline).
    let mut out = String::with_capacity(s.len());
    for line in s.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("%%") && !t.starts_with("%%{") && t.trim_end().len() > 2 {
            continue;
        }
        out.push_str(line);
    }
    let out = out.trim_start().to_string();
    encode_entities(&out)
}

/// mermaid `encodeEntities`: a trailing `;` after a `#` colour in `style` /
/// `classDef` lines is dropped, and `#name;` / `#123;` become placeholders
/// that survive the parser (decoded again by [`decode_placeholders`]).
fn encode_entities(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let mut l = line.to_string();
        for kw in ["style", "classDef"] {
            // /style.*:\S*#.*;/ — trim the last `;` of such a match.
            if let Some(k) = l.find(kw) {
                let after = &l[k..];
                if let Some(c) = after.find(':') {
                    let tail = &after[c + 1..];
                    let sharp = tail
                        .char_indices()
                        .take_while(|(_, ch)| !ch.is_whitespace())
                        .any(|(_, ch)| ch == '#')
                        || tail.contains('#');
                    if sharp {
                        if let Some(semi) = l.rfind(';') {
                            if semi > k + c {
                                l.remove(semi);
                            }
                        }
                    }
                }
            }
        }
        lines.push(l);
    }
    let text = lines.join("\n");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(i) = rest.find('#') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let name_len = after
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map(|(j, _)| j)
            .unwrap_or(after.len());
        if name_len > 0 && after[name_len..].starts_with(';') {
            let name = &after[..name_len];
            let digits = name.trim_start_matches('+');
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                out.push_str("\u{fb02}\u{b0}\u{b0}");
            } else {
                out.push_str("\u{fb02}\u{b0}");
            }
            out.push_str(name);
            out.push_str("\u{b6}\u{df}");
            rest = &after[name_len + 1..];
        } else {
            out.push('#');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Undo [`encode_entities`]' placeholders the way mermaid's label code
/// (`decodeEntities`) does: `#name;` comes back as the literal text
/// `&name;`, which SVG text labels then show as is.
pub(crate) fn decode_placeholders(s: &str) -> String {
    if !s.contains('\u{fb02}') {
        return s.to_string();
    }
    s.replace("\u{fb02}\u{b0}\u{b0}", "&#")
        .replace("\u{fb02}\u{b0}", "&")
        .replace("\u{b6}\u{df}", ";")
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Nl,
    Sd,
    HideEmpty,
    Scale,
    Width,
    CompositState(String),
    StructStart,
    StructStop,
    StateDescr(String),
    As,
    Id(String),
    Fork(String),
    Join(String),
    Choice(String),
    Concurrent,
    Note,
    LeftOf,
    RightOf,
    NoteText(String),
    Dir(Direction),
    AccTitle,
    AccTitleValue(String),
    AccDescr,
    AccDescrValue(String),
    AccDescrMultiline(String),
    Click,
    Str(String),
    Href,
    ClassDef,
    ClassDefId(String),
    DefaultClassDefId,
    ClassDefStyleOpts(String),
    Style,
    StyleIds(String),
    StyleDefStyleOpts(String),
    Class,
    ClassEntityIds(String),
    StyleClass(String),
    Arrow,
    EdgeState,
    StyleSep,
    Descr(String),
    Default,
    Invalid(char),
    Eof,
}

/// The jison lexer's start conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cond {
    Initial,
    Struct,
    State,
    StateString,
    StateId,
    Note,
    NoteId,
    NoteText,
    FloatingNote,
    FloatingNoteId,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    ClassDef,
    ClassDefId,
    Class,
    ClassStyle,
    Style,
    StyleDefStyles,
    Scale,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    stack: Vec<Cond>,
}

fn is_ws(c: char) -> bool {
    c.is_whitespace()
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Length of the longest prefix of `s` whose chars satisfy `f`.
fn span(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.char_indices()
        .find(|&(_, c)| !f(c))
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

/// Case-insensitive `kw` at the start of `s`, returning its length.
fn ci(s: &str, kw: &str) -> Option<usize> {
    let n = kw.len();
    (s.len() >= n && s.is_char_boundary(n) && s[..n].eq_ignore_ascii_case(kw)).then_some(n)
}

/// `kw\s+`: the keyword followed by at least one whitespace char.
fn kw_ws(s: &str, kw: &str) -> Option<usize> {
    let n = ci(s, kw)?;
    let w = span(&s[n..], is_ws);
    (w > 0).then_some(n + w)
}

/// `kw\b`.
fn kw_b(s: &str, kw: &str) -> Option<usize> {
    let n = ci(s, kw)?;
    match s[n..].chars().next() {
        Some(c) if is_word(c) => None,
        _ => Some(n),
    }
}

/// The rest of the current line.
fn line(s: &str) -> &str {
    &s[..s.find('\n').unwrap_or(s.len())]
}

/// mermaid's `.*direction\s+XX[^\n]*` rules: the direction named anywhere on
/// the rest of the line (rules tried in TB, BT, RL, LR order).
fn direction_rule(s: &str) -> Option<(usize, Direction)> {
    let l = line(s);
    let lower = l.to_ascii_lowercase();
    for (code, dir) in [
        ("tb", Direction::TopBottom),
        ("bt", Direction::BottomTop),
        ("rl", Direction::RightLeft),
        ("lr", Direction::LeftRight),
    ] {
        let mut from = 0;
        while let Some(i) = lower[from..].find("direction") {
            let at = from + i + "direction".len();
            let w = span(&lower[at..], is_ws);
            if w > 0 && lower[at + w..].starts_with(code) {
                return Some((l.len(), dir));
            }
            from = from + i + 1;
        }
    }
    None
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Lexer {
            src,
            pos: 0,
            stack: vec![Cond::Initial],
        }
    }

    fn cond(&self) -> Cond {
        *self.stack.last().unwrap()
    }

    fn push(&mut self, c: Cond) {
        self.stack.push(c);
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    fn tokens(mut self) -> Result<Vec<Tok>> {
        let mut out = Vec::new();
        loop {
            if self.pos >= self.src.len() {
                // jison still tries its rules once on empty input: INITIAL's
                // `$` rule yields a final NL.
                if self.cond() == Cond::Initial {
                    out.push(Tok::Nl);
                }
                out.push(Tok::Eof);
                return Ok(out);
            }
            if let Some(t) = self.next()? {
                out.push(t);
            }
        }
    }

    /// One lexer step: consume a match and maybe return a token.
    fn next(&mut self) -> Result<Option<Tok>> {
        let s = &self.src[self.pos..];
        let (len, tok) = match self.cond() {
            Cond::Initial => self.initial(s),
            Cond::Struct => self.structure(s),
            Cond::State => self.state(s),
            Cond::StateString => {
                if s.starts_with('"') {
                    self.pop();
                    (1, None)
                } else {
                    let n = s.find('"').unwrap_or(s.len());
                    (n, Some(Tok::StateDescr(s[..n].to_string())))
                }
            }
            Cond::StateId => {
                let n = span(s, |c| c != '\n' && c != '{');
                let (n, text) = process_id(&s[..n]);
                match text {
                    Some(t) => {
                        self.pop();
                        (n, Some(Tok::Id(t)))
                    }
                    None => (n, None),
                }
            }
            Cond::Note => {
                if let Some(n) = kw_b(s, "left of") {
                    self.pop();
                    self.push(Cond::NoteId);
                    (n, Some(Tok::LeftOf))
                } else if let Some(n) = kw_b(s, "right of") {
                    self.pop();
                    self.push(Cond::NoteId);
                    (n, Some(Tok::RightOf))
                } else if s.starts_with('"') {
                    self.pop();
                    self.push(Cond::FloatingNote);
                    (1, None)
                } else {
                    return Err(lex_error(s));
                }
            }
            Cond::FloatingNote => {
                let w = span(s, is_ws);
                if let Some(n) = ci(&s[w..], "as") {
                    let n2 = span(&s[w + n..], is_ws);
                    self.pop();
                    self.push(Cond::FloatingNoteId);
                    (w + n + n2, Some(Tok::As))
                } else if s.starts_with('"') {
                    (1, None)
                } else {
                    let n = s.find('"').unwrap_or(s.len());
                    (n, Some(Tok::NoteText(s[..n].to_string())))
                }
            }
            Cond::FloatingNoteId => {
                let n = line(s).len();
                let (n, text) = process_id(&s[..n]);
                match text {
                    Some(t) => {
                        self.pop();
                        (n, Some(Tok::Id(t)))
                    }
                    None => (n, None),
                }
            }
            Cond::NoteId => {
                // \s*[^:\n\s\-]+
                let w = span(s, is_ws);
                let n = span(&s[w..], |c| c != ':' && c != '-' && !is_ws(c));
                if n == 0 {
                    return Err(lex_error(s));
                }
                let (len, text) = process_id(&s[..w + n]);
                match text {
                    Some(t) => {
                        self.pop();
                        self.push(Cond::NoteText);
                        (len, Some(Tok::Id(t)))
                    }
                    None => (len, None),
                }
            }
            Cond::NoteText => {
                // \s*:[^:\n;]+ (one line), else everything up to `end note`.
                let w = span(s, is_ws);
                let single = s[w..].strip_prefix(':').map(|r| {
                    let n = span(r, |c| c != ':' && c != '\n' && c != ';');
                    (n, w + 1 + n)
                });
                match single {
                    Some((n, len)) if n > 0 => {
                        self.pop();
                        // yytext.substr(2).trim()
                        let text: String = s[..len].chars().skip(2).collect();
                        (len, Some(Tok::NoteText(text.trim().to_string())))
                    }
                    _ => {
                        let Some(end) = find_end_note(s) else {
                            return Err(lex_error(s));
                        };
                        self.pop();
                        let text = &s[..end - "end note".len()];
                        (end, Some(Tok::NoteText(text.trim().to_string())))
                    }
                }
            }
            Cond::AccTitle => {
                self.pop();
                let n = line(s).len();
                (n, Some(Tok::AccTitleValue(s[..n].to_string())))
            }
            Cond::AccDescr => {
                self.pop();
                let n = line(s).len();
                (n, Some(Tok::AccDescrValue(s[..n].to_string())))
            }
            Cond::AccDescrMultiline => {
                if s.starts_with('}') {
                    self.pop();
                    (1, None)
                } else {
                    let n = s.find('}').unwrap_or(s.len());
                    (n, Some(Tok::AccDescrMultiline(s[..n].to_string())))
                }
            }
            Cond::ClassDef => {
                if let Some(n) = kw_ws(s, "default") {
                    self.pop();
                    self.push(Cond::ClassDefId);
                    (n, Some(Tok::DefaultClassDefId))
                } else {
                    let n = span(s, is_word);
                    let w = span(&s[n..], is_ws);
                    if n == 0 || w == 0 {
                        return Err(lex_error(s));
                    }
                    self.pop();
                    self.push(Cond::ClassDefId);
                    (n + w, Some(Tok::ClassDefId(s[..n + w].to_string())))
                }
            }
            Cond::ClassDefId => {
                self.pop();
                let n = line(s).len();
                (n, Some(Tok::ClassDefStyleOpts(s[..n].to_string())))
            }
            Cond::Class => {
                // (\w+)+((,\s*\w+)*)
                let mut n = span(s, is_word);
                if n == 0 {
                    return Err(lex_error(s));
                }
                loop {
                    let r = &s[n..];
                    if !r.starts_with(',') {
                        break;
                    }
                    let w = span(&r[1..], is_ws);
                    let m = span(&r[1 + w..], is_word);
                    if m == 0 {
                        break;
                    }
                    n += 1 + w + m;
                }
                self.pop();
                self.push(Cond::ClassStyle);
                (n, Some(Tok::ClassEntityIds(s[..n].to_string())))
            }
            Cond::ClassStyle => {
                self.pop();
                let n = line(s).len();
                (n, Some(Tok::StyleClass(s[..n].to_string())))
            }
            Cond::Style => {
                // [\w,]+\s+
                let n = span(s, |c| is_word(c) || c == ',');
                let w = span(&s[n..], is_ws);
                if n == 0 || w == 0 {
                    return Err(lex_error(s));
                }
                self.pop();
                self.push(Cond::StyleDefStyles);
                (n + w, Some(Tok::StyleIds(s[..n + w].to_string())))
            }
            Cond::StyleDefStyles => {
                self.pop();
                let n = line(s).len();
                (n, Some(Tok::StyleDefStyleOpts(s[..n].to_string())))
            }
            Cond::Scale => {
                let d = span(s, |c| c.is_ascii_digit());
                if d > 0 {
                    (d, Some(Tok::Width))
                } else {
                    let w = span(s, is_ws);
                    match kw_b(&s[w..], "width") {
                        Some(n) if w > 0 => {
                            self.pop();
                            (w + n, None)
                        }
                        _ => return Err(lex_error(s)),
                    }
                }
            }
        };
        if len == 0 && tok.is_none() {
            return Err(lex_error(s));
        }
        self.pos += len;
        Ok(tok)
    }

    fn initial(&mut self, s: &str) -> (usize, Option<Tok>) {
        if let Some(n) = kw_b(s, "click") {
            return (n, Some(Tok::Click));
        }
        if let Some(n) = kw_b(s, "href") {
            return (n, Some(Tok::Href));
        }
        if let Some(r) = s.strip_prefix('"') {
            if let Some(e) = r.find('"') {
                return (e + 2, Some(Tok::Str(s[..e + 2].to_string())));
            }
        }
        if let Some(n) = kw_b(s, "default") {
            return (n, Some(Tok::Default));
        }
        if let Some((n, d)) = direction_rule(s) {
            return (n, Some(Tok::Dir(d)));
        }
        let nl = span(s, |c| c == '\n');
        if nl > 0 {
            return (nl, Some(Tok::Nl));
        }
        let w = span(s, is_ws);
        if w > 0 {
            return (w, None);
        }
        if s.starts_with('#') {
            return (line(s).len(), None);
        }
        if s.starts_with("%%") && !s.starts_with("%%{") {
            return (line(s).len(), None);
        }
        if let Some(n) = kw_ws(s, "scale") {
            self.push(Cond::Scale);
            return (n, Some(Tok::Scale));
        }
        if let Some(t) = self.acc(s) {
            return t;
        }
        if let Some(t) = self.keywords(s) {
            return t;
        }
        if s.starts_with('{') {
            self.pop();
            self.push(Cond::Struct);
            return (1, Some(Tok::StructStart));
        }
        if let Some(n) = kw_ws(s, "note") {
            self.push(Cond::Note);
            return (n, Some(Tok::Note));
        }
        if let Some(n) = kw_ws(s, "stateDiagram") {
            return (n, Some(Tok::Sd));
        }
        if let Some(n) = kw_ws(s, "stateDiagram-v2") {
            return (n, Some(Tok::Sd));
        }
        if let Some(n) = kw_b(s, "hide empty description") {
            return (n, Some(Tok::HideEmpty));
        }
        self.edges(s)
            .unwrap_or_else(|| (s.chars().next().map(char::len_utf8).unwrap_or(1), None))
    }

    /// `accTitle` / `accDescr` (INITIAL only).
    fn acc(&mut self, s: &str) -> Option<(usize, Option<Tok>)> {
        if let Some(n) = ci(s, "accTitle") {
            let w = span(&s[n..], is_ws);
            if s[n + w..].starts_with(':') {
                let w2 = span(&s[n + w + 1..], is_ws);
                self.push(Cond::AccTitle);
                return Some((n + w + 1 + w2, Some(Tok::AccTitle)));
            }
        }
        if let Some(n) = ci(s, "accDescr") {
            let w = span(&s[n..], is_ws);
            if s[n + w..].starts_with(':') {
                let w2 = span(&s[n + w + 1..], is_ws);
                self.push(Cond::AccDescr);
                return Some((n + w + 1 + w2, Some(Tok::AccDescr)));
            }
            if s[n + w..].starts_with('{') {
                let w2 = span(&s[n + w + 1..], is_ws);
                self.push(Cond::AccDescrMultiline);
                return Some((n + w + 1 + w2, None));
            }
        }
        None
    }

    /// `classDef` / `class` / `style` / `state` (INITIAL and struct).
    fn keywords(&mut self, s: &str) -> Option<(usize, Option<Tok>)> {
        if let Some(n) = kw_ws(s, "classDef") {
            self.push(Cond::ClassDef);
            return Some((n, Some(Tok::ClassDef)));
        }
        if let Some(n) = kw_ws(s, "class") {
            self.push(Cond::Class);
            return Some((n, Some(Tok::Class)));
        }
        if let Some(n) = kw_ws(s, "style") {
            self.push(Cond::Style);
            return Some((n, Some(Tok::Style)));
        }
        if let Some(n) = kw_ws(s, "state") {
            self.push(Cond::State);
            return Some((n, None));
        }
        None
    }

    /// `[*]`, ids, descriptions, `-->` and `:::` (INITIAL and struct).
    fn edges(&mut self, s: &str) -> Option<(usize, Option<Tok>)> {
        if s.starts_with("[*]") {
            return Some((3, Some(Tok::EdgeState)));
        }
        let n = span(s, |c| c != ':' && c != '-' && c != '{' && !is_ws(c));
        if n > 0 {
            let (len, text) = process_id(&s[..n]);
            return Some((len, text.map(Tok::Id)));
        }
        // \s*:(?:[^:\n;]|:[^:\n;])+
        let w = span(s, is_ws);
        if let Some(r) = s[w..].strip_prefix(':') {
            let mut i = 0;
            let b = r.as_bytes();
            loop {
                if i < b.len() && b[i] != b':' && b[i] != b'\n' && b[i] != b';' {
                    i += r[i..].chars().next().unwrap().len_utf8();
                } else if i + 1 < b.len()
                    && b[i] == b':'
                    && b[i + 1] != b':'
                    && b[i + 1] != b'\n'
                    && b[i + 1] != b';'
                {
                    i += 1 + r[i + 1..].chars().next().unwrap().len_utf8();
                } else {
                    break;
                }
            }
            if i > 0 {
                let len = w + 1 + i;
                return Some((len, Some(Tok::Descr(s[..len].trim().to_string()))));
            }
        }
        if s.starts_with("-->") {
            return Some((3, Some(Tok::Arrow)));
        }
        if self.cond() == Cond::Struct && s.starts_with("--") {
            return Some((2, Some(Tok::Concurrent)));
        }
        if s.starts_with(":::") {
            return Some((3, Some(Tok::StyleSep)));
        }
        let c = s.chars().next()?;
        Some((c.len_utf8(), Some(Tok::Invalid(c))))
    }

    fn structure(&mut self, s: &str) -> (usize, Option<Tok>) {
        let w = span(s, |c| is_ws(c) && c != '\n');
        if w > 0 {
            return (w, None);
        }
        if s.starts_with('#') || (s.starts_with("%%") && !s.starts_with("%%{")) {
            return (line(s).len(), None);
        }
        if let Some(t) = self.keywords(s) {
            return t;
        }
        if let Some((n, d)) = direction_rule(s) {
            return (n, Some(Tok::Dir(d)));
        }
        if s.starts_with('}') {
            self.pop();
            return (1, Some(Tok::StructStop));
        }
        if s.starts_with('\n') {
            return (1, None);
        }
        if let Some(n) = kw_ws(s, "note") {
            self.push(Cond::Note);
            return (n, Some(Tok::Note));
        }
        self.edges(s).unwrap_or((1, None))
    }

    fn state(&mut self, s: &str) -> (usize, Option<Tok>) {
        let w = span(s, |c| is_ws(c) && c != '\n');
        if w > 0 {
            return (w, None);
        }
        if s.starts_with('#') || (s.starts_with("%%") && !s.starts_with("%%{")) {
            return (line(s).len(), None);
        }
        let l = line(s);
        for (marker, kind) in [
            ("<<fork>>", 0),
            ("<<join>>", 1),
            ("<<choice>>", 2),
            ("[[fork]]", 0),
            ("[[join]]", 1),
            ("[[choice]]", 2),
        ] {
            let lower = l.to_ascii_lowercase();
            if let Some(i) = lower.rfind(marker) {
                let end = i + marker.len();
                self.pop();
                let id = l[..i].trim().to_string();
                let tok = match kind {
                    0 => Tok::Fork(id),
                    1 => Tok::Join(id),
                    _ => Tok::Choice(id),
                };
                return (end, Some(tok));
            }
        }
        if s.starts_with('"') {
            self.push(Cond::StateString);
            return (1, None);
        }
        {
            let w = span(s, is_ws);
            if let Some(n) = ci(&s[w..], "as") {
                let w2 = span(&s[w + n..], is_ws);
                if w2 > 0 {
                    self.push(Cond::StateId);
                    return (w + n + w2, Some(Tok::As));
                }
            }
        }
        let n = span(s, |c| !is_ws(c) && c != '{');
        if n > 0 {
            return (n, Some(Tok::CompositState(s[..n].to_string())));
        }
        if s.starts_with('\n') {
            self.pop();
            return (1, None);
        }
        if s.starts_with('{') {
            self.pop();
            self.push(Cond::Struct);
            return (1, Some(Tok::StructStart));
        }
        (s.chars().next().map(char::len_utf8).unwrap_or(1), None)
    }
}

/// mermaid's `processId`: an id running into a `%%` comment stops there.
/// Returns the consumed length and the id (`None` when the match starts
/// with `%%` and yields no token).
fn process_id(text: &str) -> (usize, Option<String>) {
    match text.find("%%") {
        Some(0) => (text.len(), None),
        Some(i) => (i, Some(text[..i].to_string())),
        None => (text.len(), Some(text.to_string())),
    }
}

/// `[\s\S]*?\n\s*end note\b`: the end of a multi-line note's text.
fn find_end_note(s: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find('\n') {
        let at = from + i + 1;
        let w = span(&s[at..], is_ws);
        if let Some(n) = kw_b(&s[at + w..], "end note") {
            return Some(at + w + n);
        }
        from = at;
    }
    None
}

fn lex_error(s: &str) -> Error {
    Error::Parse(format!(
        "lexical error in state diagram near `{}`",
        line(s).chars().take(30).collect::<String>()
    ))
}

// ---------------------------------------------------------------------------
// Grammar
// ---------------------------------------------------------------------------

/// A parsed statement (mermaid's `Stmt`).
#[derive(Debug, Clone)]
enum Stmt {
    State(StateStmt),
    Relation {
        state1: StateStmt,
        state2: StateStmt,
        description: Option<String>,
    },
    ClassDef {
        id: String,
        classes: String,
    },
    Style {
        id: String,
        style_class: String,
    },
    ApplyClass {
        id: String,
        style_class: String,
    },
    Dir(Direction),
    Click {
        id: String,
        url: String,
        tooltip: String,
    },
}

/// A state's description: a single string, or the `[title, description]`
/// pair `state "title" as id: description` produces.
#[derive(Debug, Clone, PartialEq)]
enum Desc {
    Str(String),
    Arr(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StateType {
    Default,
    Fork,
    Join,
    Choice,
    Divider,
    /// A note statement's state, which carries no type.
    None,
}

#[derive(Debug, Clone)]
struct StateStmt {
    id: String,
    ty: StateType,
    description: Option<Desc>,
    doc: Option<Vec<Stmt>>,
    note: Option<(String, String)>,
    start: Option<bool>,
    classes: Vec<String>,
}

impl StateStmt {
    fn new(id: String, ty: StateType) -> Self {
        StateStmt {
            id,
            ty,
            description: None,
            doc: None,
            note: None,
            start: None,
            classes: Vec::new(),
        }
    }
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    divider_count: usize,
    acc_title: Option<String>,
    acc_descr: Option<String>,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn unexpected(&self) -> Error {
        Error::Parse(format!(
            "parse error in state diagram: unexpected {:?}",
            self.peek()
        ))
    }

    /// `start: NL start | SD document`.
    fn start(&mut self) -> Result<()> {
        loop {
            match self.bump() {
                Tok::Nl => continue,
                Tok::Sd => return Ok(()),
                _ => {
                    self.pos -= 1;
                    return Err(self.unexpected());
                }
            }
        }
    }

    fn document(&mut self, nested: bool) -> Result<Vec<Stmt>> {
        let mut doc = Vec::new();
        loop {
            match self.peek() {
                Tok::Eof => {
                    if nested {
                        return Err(self.unexpected());
                    }
                    return Ok(doc);
                }
                Tok::StructStop if nested => return Ok(doc),
                Tok::Nl => {
                    self.bump();
                }
                _ => {
                    if let Some(s) = self.statement()? {
                        doc.push(s);
                    }
                }
            }
        }
    }

    fn expect_id(&mut self) -> Result<String> {
        match self.bump() {
            Tok::Id(s) => Ok(s),
            _ => {
                self.pos -= 1;
                Err(self.unexpected())
            }
        }
    }

    /// `idStatement`: `ID`, `[*]`, optionally `:::class`.
    fn id_statement(&mut self) -> Result<StateStmt> {
        let id = match self.bump() {
            Tok::Id(s) => s.trim().to_string(),
            Tok::EdgeState => "[*]".to_string(),
            _ => {
                self.pos -= 1;
                return Err(self.unexpected());
            }
        };
        let mut st = StateStmt::new(id, StateType::Default);
        st.description = Some(Desc::Str(String::new()));
        if matches!(self.peek(), Tok::StyleSep) {
            self.bump();
            let class = self.expect_id()?;
            st.classes = vec![class.trim().to_string()];
        }
        Ok(st)
    }

    fn statement(&mut self) -> Result<Option<Stmt>> {
        let t = self.bump();
        let stmt = match t {
            Tok::ClassDef => {
                let id = match self.bump() {
                    Tok::ClassDefId(s) => s,
                    _ => {
                        self.pos -= 1;
                        return Err(self.unexpected());
                    }
                };
                let classes = match self.bump() {
                    Tok::ClassDefStyleOpts(s) => s,
                    _ => {
                        self.pos -= 1;
                        return Err(self.unexpected());
                    }
                };
                Some(Stmt::ClassDef {
                    id: id.trim().to_string(),
                    classes: classes.trim().to_string(),
                })
            }
            Tok::Style => {
                let (Tok::StyleIds(id), Tok::StyleDefStyleOpts(s)) = (self.bump(), self.bump())
                else {
                    return Err(self.unexpected());
                };
                Some(Stmt::Style {
                    id: id.trim().to_string(),
                    style_class: s.trim().to_string(),
                })
            }
            Tok::Class => {
                let (Tok::ClassEntityIds(id), Tok::StyleClass(s)) = (self.bump(), self.bump())
                else {
                    return Err(self.unexpected());
                };
                Some(Stmt::ApplyClass {
                    id: id.trim().to_string(),
                    style_class: s.trim().to_string(),
                })
            }
            Tok::Id(_) | Tok::EdgeState => {
                self.pos -= 1;
                let mut s1 = self.id_statement()?;
                match self.peek() {
                    Tok::Arrow => {
                        self.bump();
                        let s2 = self.id_statement()?;
                        let description = match self.peek() {
                            Tok::Descr(d) => {
                                let d = trim_colon(d);
                                self.bump();
                                Some(d)
                            }
                            _ => None,
                        };
                        Some(Stmt::Relation {
                            state1: s1,
                            state2: s2,
                            description,
                        })
                    }
                    Tok::Descr(d) => {
                        s1.description = Some(Desc::Str(trim_colon(d)));
                        self.bump();
                        Some(Stmt::State(s1))
                    }
                    _ => Some(Stmt::State(s1)),
                }
            }
            Tok::HideEmpty => None,
            Tok::Scale => {
                if !matches!(self.bump(), Tok::Width) {
                    self.pos -= 1;
                    return Err(self.unexpected());
                }
                None
            }
            Tok::CompositState(id) => {
                if matches!(self.peek(), Tok::StructStart) {
                    self.bump();
                    let doc = self.document(true)?;
                    self.bump(); // }
                    let mut st = StateStmt::new(id, StateType::Default);
                    st.description = Some(Desc::Str(String::new()));
                    st.doc = Some(doc);
                    Some(Stmt::State(st))
                } else {
                    // A bare `state X` declares nothing (the statement is the
                    // token text, which mermaid ignores).
                    None
                }
            }
            Tok::StateDescr(descr) => {
                if !matches!(self.bump(), Tok::As) {
                    self.pos -= 1;
                    return Err(self.unexpected());
                }
                let id = self.expect_id()?;
                if matches!(self.peek(), Tok::StructStart) {
                    self.bump();
                    let doc = self.document(true)?;
                    self.bump();
                    let mut st = StateStmt::new(id, StateType::Default);
                    st.description = Some(Desc::Str(descr));
                    st.doc = Some(doc);
                    Some(Stmt::State(st))
                } else {
                    let description = descr.trim().to_string();
                    let (id, desc) = match id.find(':') {
                        Some(_) => {
                            let parts: Vec<&str> = id.split(':').collect();
                            (
                                parts[0].to_string(),
                                Desc::Arr(vec![description, parts[1].to_string()]),
                            )
                        }
                        None => (id, Desc::Str(description)),
                    };
                    let mut st = StateStmt::new(id, StateType::Default);
                    st.description = Some(desc);
                    Some(Stmt::State(st))
                }
            }
            Tok::Fork(id) => Some(Stmt::State(StateStmt::new(id, StateType::Fork))),
            Tok::Join(id) => Some(Stmt::State(StateStmt::new(id, StateType::Join))),
            Tok::Choice(id) => Some(Stmt::State(StateStmt::new(id, StateType::Choice))),
            Tok::Concurrent => {
                self.divider_count += 1;
                Some(Stmt::State(StateStmt::new(
                    format!("divider-id-{}", self.divider_count),
                    StateType::Divider,
                )))
            }
            Tok::Note => match self.bump() {
                pos @ (Tok::LeftOf | Tok::RightOf) => {
                    let id = self.expect_id()?;
                    let Tok::NoteText(text) = self.bump() else {
                        self.pos -= 1;
                        return Err(self.unexpected());
                    };
                    let position = if pos == Tok::LeftOf {
                        "left of"
                    } else {
                        "right of"
                    };
                    let mut st = StateStmt::new(id.trim().to_string(), StateType::None);
                    st.note = Some((position.to_string(), text.trim().to_string()));
                    Some(Stmt::State(st))
                }
                Tok::NoteText(_) => {
                    // A floating note (`note "text" as N`) draws nothing.
                    if !matches!(self.bump(), Tok::As) {
                        self.pos -= 1;
                        return Err(self.unexpected());
                    }
                    self.expect_id()?;
                    None
                }
                _ => {
                    self.pos -= 1;
                    return Err(self.unexpected());
                }
            },
            Tok::Dir(d) => Some(Stmt::Dir(d)),
            Tok::AccTitle => {
                let Tok::AccTitleValue(v) = self.bump() else {
                    self.pos -= 1;
                    return Err(self.unexpected());
                };
                self.acc_title = Some(v.trim().to_string());
                None
            }
            Tok::AccDescr => {
                let Tok::AccDescrValue(v) = self.bump() else {
                    self.pos -= 1;
                    return Err(self.unexpected());
                };
                self.acc_descr = Some(v.trim().to_string());
                None
            }
            Tok::AccDescrMultiline(v) => {
                self.acc_descr = Some(v.trim().to_string());
                None
            }
            Tok::Click => {
                let id = self.expect_id()?;
                let (url, tooltip) = match self.bump() {
                    Tok::Str(a) => match self.bump() {
                        Tok::Str(b) => (a, b),
                        _ => {
                            self.pos -= 1;
                            return Err(self.unexpected());
                        }
                    },
                    Tok::Href => match self.bump() {
                        Tok::Str(a) => (a, String::new()),
                        _ => {
                            self.pos -= 1;
                            return Err(self.unexpected());
                        }
                    },
                    _ => {
                        self.pos -= 1;
                        return Err(self.unexpected());
                    }
                };
                if !matches!(self.bump(), Tok::Nl) {
                    self.pos -= 1;
                    return Err(self.unexpected());
                }
                Some(Stmt::Click { id, url, tooltip })
            }
            _ => {
                self.pos -= 1;
                return Err(self.unexpected());
            }
        };
        Ok(stmt)
    }
}

/// `trimColon`.
fn trim_colon(s: &str) -> String {
    match s.strip_prefix(':') {
        Some(r) => r.trim().to_string(),
        None => s.trim().to_string(),
    }
}

// ---------------------------------------------------------------------------
// StateDB
// ---------------------------------------------------------------------------

/// What the root-level state table records per state.
#[derive(Default, Clone)]
struct DbState {
    classes: Vec<String>,
    styles: Vec<String>,
}

/// A `classDef`.
#[derive(Default, Clone)]
struct StyleClass {
    styles: Vec<String>,
}

#[derive(Default)]
struct Db {
    states: HashMap<String, DbState>,
    classes: HashMap<String, StyleClass>,
    /// `classDef` names in definition order.
    class_order: Vec<String>,
    links: Vec<(String, String, String)>,
}

impl Db {
    fn add_state(&mut self, id: &str) {
        self.states.entry(id.trim().to_string()).or_default();
    }

    fn set_css_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            let key = if self.states.contains_key(id) {
                id.to_string()
            } else {
                self.add_state(id);
                id.trim().to_string()
            };
            if let Some(st) = self.states.get_mut(&key) {
                st.classes.push(class.to_string());
            }
        }
    }

    fn handle_style_def(&mut self, id: &str, style_class: &str) {
        let styles: Vec<String> = style_class
            .split(',')
            .map(|s| s.replace(';', "").trim().to_string())
            .collect();
        for id in id.trim().split(',') {
            let key = if self.states.contains_key(id) {
                id.to_string()
            } else {
                self.add_state(id);
                id.trim().to_string()
            };
            if let Some(st) = self.states.get_mut(&key) {
                st.styles = styles.clone();
            }
        }
    }

    fn add_style_class(&mut self, id: &str, attrs: &str) {
        if !self.classes.contains_key(id) {
            self.class_order.push(id.to_string());
        }
        let class = self.classes.entry(id.to_string()).or_default();
        if attrs.is_empty() {
            return;
        }
        for attrib in attrs.split(',') {
            // attrib.replace(/([^;]*);/, '$1'): drop the first `;`.
            let fixed = match attrib.find(';') {
                Some(i) => format!("{}{}", &attrib[..i], &attrib[i + 1..]),
                None => attrib.to_string(),
            };
            class.styles.push(fixed.trim().to_string());
        }
    }

    /// `extract`: record the root document's states, classes and styles.
    fn extract(&mut self, doc: &[Stmt]) {
        for item in doc {
            match item {
                Stmt::State(s) => self.add_state(&s.id),
                Stmt::Relation { state1, state2, .. } => {
                    for st in [state1, state2] {
                        self.add_state(&st.id);
                        for c in &st.classes {
                            self.set_css_class(st.id.trim(), c.trim());
                        }
                    }
                }
                Stmt::ClassDef { id, classes } => self.add_style_class(id.trim(), classes),
                Stmt::Style { id, style_class } => self.handle_style_def(id, style_class),
                Stmt::ApplyClass { id, style_class } => self.set_css_class(id.trim(), style_class),
                Stmt::Click { id, url, tooltip } => {
                    self.links.retain(|(k, _, _)| k != id);
                    self.links.push((id.clone(), url.clone(), tooltip.clone()));
                }
                Stmt::Dir(_) => {}
            }
        }
    }
}

/// `docTranslator`: give `[*]` its `<parent>_start` / `<parent>_end` id and
/// split a document at its `--` dividers into concurrency regions.
fn doc_translator(parent_id: &str, node: &mut Stmt, first: bool, counter: &mut usize) {
    match node {
        Stmt::Relation { state1, state2, .. } => {
            translate_state(parent_id, state1, true, counter);
            translate_state(parent_id, state2, false, counter);
        }
        Stmt::State(s) => translate_state(parent_id, s, first, counter),
        _ => {}
    }
}

fn translate_state(parent_id: &str, s: &mut StateStmt, first: bool, counter: &mut usize) {
    if s.id == "[*]" {
        s.id = format!("{parent_id}{}", if first { "_start" } else { "_end" });
        s.start = Some(first);
    } else {
        s.id = s.id.trim().to_string();
    }
    let Some(doc) = s.doc.take() else {
        return;
    };
    let id = s.id.clone();
    s.doc = Some(translate_doc(&id, doc, counter));
}

fn translate_doc(id: &str, doc: Vec<Stmt>, counter: &mut usize) -> Vec<Stmt> {
    let mut regions = Vec::new();
    let mut current = Vec::new();
    for stmt in doc.iter() {
        match stmt {
            Stmt::State(s) if s.ty == StateType::Divider => {
                let mut region = s.clone();
                region.doc = Some(std::mem::take(&mut current));
                regions.push(Stmt::State(region));
            }
            other => current.push(other.clone()),
        }
    }
    let mut doc = if !regions.is_empty() && !current.is_empty() {
        // The last region gets a generated id (mermaid's random `generateId`).
        *counter += 1;
        let mut last = StateStmt::new(format!("id-region-{counter}"), StateType::Divider);
        last.doc = Some(current);
        regions.push(Stmt::State(last));
        regions
    } else {
        doc
    };
    for item in doc.iter_mut() {
        doc_translator(id, item, true, counter);
    }
    doc
}

/// Build the layout data from the parsed root document.
fn build(root: Vec<Stmt>) -> Result<StateDiagram> {
    let mut counter = 0;
    let root = translate_doc("root", root, &mut counter);
    let mut db = Db::default();
    db.extract(&root);

    let mut f = Fetcher {
        db: &db,
        node_db: HashMap::new(),
        nodes: Vec::new(),
        edges: Vec::new(),
        count: 0,
    };
    f.setup_doc(None, &root, false);

    let mut d = StateDiagram {
        direction: root
            .iter()
            .rev()
            .find_map(|s| match s {
                Stmt::Dir(d) => Some(*d),
                _ => None,
            })
            .unwrap_or_default(),
        links: db.links.clone(),
        class_defs: db
            .class_order
            .iter()
            .map(|c| (c.clone(), db.classes[c].styles.clone()))
            .collect(),
        ..Default::default()
    };
    for n in f.nodes {
        let (label, description) = match n.label {
            Desc::Arr(v) => {
                let mut it = v.into_iter();
                let first = it.next().unwrap_or_default();
                (first, it.collect::<Vec<_>>())
            }
            Desc::Str(s) => (s, Vec::new()),
        };
        if n.is_group && !description.is_empty() {
            return Err(Error::Parse(format!(
                "Group nodes can only have label. Remove the additional description for node [{}]",
                n.id
            )));
        }
        d.nodes.push(StateNode {
            id: n.id,
            shape: n.shape,
            label: decode_placeholders(&label),
            description: description.iter().map(|s| decode_placeholders(s)).collect(),
            css_classes: n.css_classes,
            css_styles: n.css_styles,
            css_compiled_styles: n.css_compiled_styles,
            dom_id: n.dom_id,
            parent: n.parent,
            dir: n.dir,
            padding: n.padding,
        });
    }
    d.edges = f.edges;
    for e in &mut d.edges {
        e.label = decode_placeholders(&e.label);
    }
    check_containment(&d)?;
    Ok(d)
}

/// Reject a state nested inside itself (`state A { A }`, or through other
/// composites), as graphlib's `setParent` does: everything downstream walks
/// the containment tree and would never finish.
fn check_containment(d: &StateDiagram) -> Result<()> {
    let parent: HashMap<&str, &str> = d
        .nodes
        .iter()
        .filter_map(|n| Some((n.id.as_str(), n.parent.as_deref()?)))
        .collect();
    for n in &d.nodes {
        let Some(&first) = parent.get(n.id.as_str()) else {
            continue;
        };
        let mut cur = first;
        // A chain longer than the node count must have looped.
        for _ in 0..=d.nodes.len() {
            if cur == n.id {
                return Err(Error::Parse(format!(
                    "Setting {first} as parent of {} would create a cycle",
                    n.id
                )));
            }
            match parent.get(cur) {
                Some(&p) => cur = p,
                None => break,
            }
        }
    }
    Ok(())
}

/// The persistent per-id record `dataFetcher` keeps (`nodeDb`).
struct DbNode {
    shape: Option<StateShape>,
    description: Desc,
    css_classes: String,
    css_styles: Vec<String>,
    is_group: bool,
    dir: Option<Direction>,
}

/// A node as it is being assembled.
#[derive(Clone)]
struct FetchedNode {
    id: String,
    shape: StateShape,
    label: Desc,
    css_classes: String,
    css_styles: Vec<String>,
    css_compiled_styles: Vec<String>,
    dom_id: String,
    parent: Option<String>,
    dir: Option<Direction>,
    is_group: bool,
    padding: f64,
}

struct Fetcher<'a> {
    db: &'a Db,
    node_db: HashMap<String, DbNode>,
    nodes: Vec<FetchedNode>,
    edges: Vec<StateEdge>,
    count: usize,
}

/// mermaid `stateDomId`.
fn state_dom_id(id: &str, counter: usize, ty: &str) -> String {
    if ty.is_empty() {
        format!("state-{id}-{counter}")
    } else {
        format!("state-{id}----{ty}-{counter}")
    }
}

/// `getDir`: the last `direction` statement of a document (default TB).
fn get_dir(doc: &[Stmt]) -> Direction {
    doc.iter()
        .rev()
        .find_map(|s| match s {
            Stmt::Dir(d) => Some(*d),
            _ => None,
        })
        .unwrap_or_default()
}

impl Fetcher<'_> {
    fn setup_doc(&mut self, parent: Option<&str>, doc: &[Stmt], alt: bool) {
        for item in doc {
            match item {
                Stmt::State(s) => self.fetch(parent, s, alt),
                Stmt::Relation {
                    state1,
                    state2,
                    description,
                } => {
                    self.fetch(parent, state1, alt);
                    self.fetch(parent, state2, alt);
                    self.edges.push(StateEdge {
                        id: format!("edge{}", self.count),
                        start: state1.id.clone(),
                        end: state2.id.clone(),
                        label: description.clone().unwrap_or_default(),
                        note: false,
                    });
                    self.count += 1;
                }
                _ => {}
            }
        }
    }

    fn insert_or_update(&mut self, mut node: FetchedNode) {
        if node.id.is_empty() || node.id == "</join></fork>" || node.id == "</choice>" {
            return;
        }
        for class in node.css_classes.split(' ') {
            if let Some(c) = self.db.classes.get(class) {
                node.css_compiled_styles.extend(c.styles.iter().cloned());
            }
        }
        if let Some(existing) = self.nodes.iter_mut().find(|n| n.id == node.id) {
            // Object.assign: every field is overwritten except an absent
            // parentId.
            let parent = node.parent.clone().or(existing.parent.clone());
            *existing = node;
            existing.parent = parent;
        } else {
            self.nodes.push(node);
        }
    }

    /// `dataFetcher`.
    fn fetch(&mut self, parent: Option<&str>, item: &StateStmt, alt: bool) {
        let id = item.id.clone();
        let db_state = self.db.states.get(&id).cloned().unwrap_or_default();
        let class_str = db_state.classes.join(" ");

        let mut shape = match item.start {
            Some(true) => Some(StateShape::Start),
            Some(false) => Some(StateShape::End),
            None => Some(StateShape::Rect),
        };
        match item.ty {
            StateType::Default => {}
            StateType::Fork | StateType::Join => shape = Some(StateShape::ForkJoin),
            StateType::Choice => shape = Some(StateShape::Choice),
            StateType::Divider => shape = Some(StateShape::Divider),
            StateType::None => shape = None,
        }
        let entry = self.node_db.entry(id.clone()).or_insert_with(|| DbNode {
            shape,
            description: Desc::Str(id.clone()),
            css_classes: format!("{class_str} statediagram-state"),
            css_styles: db_state.styles.clone(),
            is_group: false,
            dir: None,
        });

        // The description: a second one turns the state into a title +
        // description box.
        let truthy = match &item.description {
            Some(Desc::Str(s)) => !s.is_empty(),
            Some(Desc::Arr(_)) => true,
            None => false,
        };
        if truthy {
            let pd = item.description.clone().unwrap();
            let flat = |d: Desc| match d {
                Desc::Str(s) => vec![s],
                Desc::Arr(v) => v,
            };
            match &mut entry.description {
                Desc::Arr(v) => {
                    entry.shape = Some(StateShape::RectWithTitle);
                    v.extend(flat(pd));
                }
                Desc::Str(s) => {
                    if !s.is_empty() {
                        entry.shape = Some(StateShape::RectWithTitle);
                        let mut v = if *s == id {
                            Vec::new()
                        } else {
                            vec![s.clone()]
                        };
                        v.extend(flat(pd));
                        entry.description = Desc::Arr(v);
                    } else {
                        entry.shape = Some(StateShape::Rect);
                        entry.description = pd;
                    }
                }
            }
        }
        if let Desc::Arr(v) = &entry.description {
            if v.len() == 1 && entry.shape == Some(StateShape::RectWithTitle) {
                entry.shape = Some(if entry.is_group {
                    StateShape::Group
                } else {
                    StateShape::Rect
                });
            }
        }
        if let Desc::Str(s) = &entry.description {
            if s.chars().count() == 1 && entry.shape == Some(StateShape::RectWithTitle) {
                entry.shape = Some(if entry.is_group {
                    StateShape::Group
                } else {
                    StateShape::Rect
                });
            }
        }

        if !entry.is_group {
            if let Some(doc) = &item.doc {
                entry.is_group = true;
                entry.dir = Some(get_dir(doc));
                entry.shape = Some(if item.ty == StateType::Divider {
                    StateShape::Divider
                } else {
                    StateShape::Group
                });
                entry.css_classes = format!(
                    "{} statediagram-cluster {}",
                    entry.css_classes,
                    if alt { "statediagram-cluster-alt" } else { "" }
                );
            }
        }

        let mut node = FetchedNode {
            id: id.clone(),
            shape: entry.shape.unwrap_or(StateShape::Rect),
            label: entry.description.clone(),
            css_classes: entry.css_classes.clone(),
            css_styles: entry.css_styles.clone(),
            css_compiled_styles: Vec::new(),
            dom_id: state_dom_id(&id, self.count, ""),
            parent: parent.filter(|p| *p != "root").map(str::to_string),
            dir: entry.dir,
            is_group: entry.is_group,
            padding: 8.0,
        };
        if node.shape == StateShape::Divider {
            node.label = Desc::Str(String::new());
        }

        if let Some((position, text)) = &item.note {
            let note_id = format!("{id}----note-{}", self.count);
            let parent_id = format!("{id}----parent");
            let group = FetchedNode {
                id: parent_id.clone(),
                shape: StateShape::NoteGroup,
                label: Desc::Str(text.clone()),
                css_classes: node.css_classes.clone(),
                css_styles: Vec::new(),
                css_compiled_styles: Vec::new(),
                dom_id: state_dom_id(&id, self.count, "parent"),
                parent: None,
                dir: None,
                is_group: true,
                padding: 16.0,
            };
            let note = FetchedNode {
                id: note_id.clone(),
                shape: StateShape::Note,
                label: Desc::Str(text.clone()),
                css_classes: "statediagram-note".into(),
                css_styles: Vec::new(),
                css_compiled_styles: Vec::new(),
                dom_id: state_dom_id(&id, self.count, "note"),
                parent: Some(parent_id),
                dir: None,
                is_group: node.is_group,
                padding: 15.0,
            };
            self.count += 1;
            self.insert_or_update(group);
            self.insert_or_update(note);
            self.insert_or_update(node);
            let (from, to) = if position == "left of" {
                (note_id, id.clone())
            } else {
                (id.clone(), note_id)
            };
            self.edges.push(StateEdge {
                id: format!("{from}-{to}"),
                start: from,
                end: to,
                label: String::new(),
                note: true,
            });
        } else {
            self.insert_or_update(node);
        }

        if let Some(doc) = &item.doc {
            self.setup_doc(Some(&id), doc, !alt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(d: &StateDiagram) -> Vec<&str> {
        d.nodes.iter().map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn rejects_a_state_nested_in_itself() {
        for src in [
            "stateDiagram-v2\nstate A {\n  A\n}",
            "stateDiagram-v2\nstate A {\n state B {\n  A\n }\n}",
            "stateDiagram-v2\nstate A {\n state B {\n  b\n }\n}\nstate B {\n A\n}",
        ] {
            let err = parse(src).unwrap_err().to_string();
            assert!(err.contains("would create a cycle"), "{src:?}: {err}");
        }
        // Reopening a composite without a cycle is fine.
        assert!(parse("stateDiagram-v2\nstate A {\n b\n}\nstate A {\n c\n}").is_ok());
    }

    #[test]
    fn start_and_end_states() {
        let d = parse("stateDiagram-v2\n[*] --> A\nA --> [*]\n").unwrap();
        assert_eq!(ids(&d), ["root_start", "A", "root_end"]);
        assert_eq!(d.nodes[0].shape, StateShape::Start);
        assert_eq!(d.nodes[2].shape, StateShape::End);
        assert_eq!(d.edges.len(), 2);
        assert_eq!(d.nodes[2].dom_id, "state-root_end-1");
    }

    #[test]
    fn descriptions_make_title_boxes() {
        let d = parse("stateDiagram-v2\nS: one\nS: two\nT: only\n").unwrap();
        assert_eq!(d.nodes[0].shape, StateShape::RectWithTitle);
        assert_eq!(d.nodes[0].label, "one");
        assert_eq!(d.nodes[0].description, ["two"]);
        assert_eq!(d.nodes[1].shape, StateShape::Rect);
        assert_eq!(d.nodes[1].label, "only");
    }

    #[test]
    fn composite_with_regions() {
        let d = parse("stateDiagram-v2\nstate A {\n  a --> b\n  --\n  c\n}\n").unwrap();
        let a = &d.nodes[0];
        assert_eq!(a.shape, StateShape::Group);
        let regions: Vec<&StateNode> = d
            .nodes
            .iter()
            .filter(|n| n.shape == StateShape::Divider)
            .collect();
        assert_eq!(regions.len(), 2);
        assert!(regions.iter().all(|r| r.parent.as_deref() == Some("A")));
    }

    #[test]
    fn notes_get_a_group() {
        let d = parse("stateDiagram-v2\nA\nnote right of A : hi\n").unwrap();
        assert_eq!(ids(&d), ["A", "A----parent", "A----note-0"]);
        assert_eq!(d.edges[0].id, "A-A----note-0");
    }

    #[test]
    fn fork_and_choice() {
        let d = parse("stateDiagram-v2\nstate f <<fork>>\nstate c <<choice>>\n").unwrap();
        assert_eq!(d.nodes[0].shape, StateShape::ForkJoin);
        assert_eq!(d.nodes[1].shape, StateShape::Choice);
    }
}
