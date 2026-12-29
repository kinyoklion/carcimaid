//! Requirement diagram parser.
//!
//! A port of mermaid's `requirementDiagram.jison` and of the `RequirementDB`
//! bookkeeping its actions call. The lexer reproduces jison's behaviour: rules
//! are tried in order and the first that matches wins (not the longest),
//! patterns are case-insensitive, rules for words get the implicit `\b` jison
//! appends to a pattern that ends in a word character, and `string`, `style`
//! and the accessibility rules run in exclusive start states.
//!
//! Some consequences mermaid users meet, kept here:
//!
//! - A value that starts with a keyword (`text: test plan`, `type: high
//!   voltage`) lexes as that keyword and fails to parse; quote it.
//! - An unquoted name or value ends at `:`, `,`, `{`, `<`, `>`, `-` or `=`.
//! - Whitespace before a line break swallows the break (`\s+` comes after the
//!   newline rule but matches newlines too), so `{   ` at the end of a line
//!   is an error.
//! - `style`, `classDef` and `class` statements run to the end of their line;
//!   the line break that ends them is not a statement separator.
//! - The fields of a requirement or element body are applied innermost first
//!   (the body rule is right-recursive), so the first `id:` of a body wins.

use crate::ir::{
    Direction, Requirement, RequirementDiagram, RequirementElement, RequirementRelation,
};
use std::collections::HashMap;

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Title,
    AccTitle,
    AccTitleValue(String),
    AccDescr,
    AccDescrValue(String),
    AccDescrMultilineValue(String),
    Direction(Direction),
    Newline,
    Eof,
    Rd,
    StructStart,
    StructStop,
    StyleSeparator,
    ColonSep,
    Id,
    Text,
    Risk,
    VerifyMethod,
    /// A requirement kind, as drawn.
    ReqType(&'static str),
    RiskLevel(&'static str),
    VerifyType(&'static str),
    Element,
    Relationship(&'static str),
    Type,
    DocRef,
    Style,
    ClassDef,
    Class,
    EndArrowL,
    EndArrowR,
    Line,
    QString(String),
    UnqString(String),
    Alpha(String),
    Num(String),
    Comma,
    Colon,
    Semicolon,
    Percent,
    Minus,
    Brkt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    String,
    Style,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

/// Keyword rules after the punctuation ones, in the grammar's order.
fn keyword_rules() -> Vec<(&'static str, Tok)> {
    vec![
        ("id", Tok::Id),
        ("text", Tok::Text),
        ("risk", Tok::Risk),
        ("verifyMethod", Tok::VerifyMethod),
        ("requirement", Tok::ReqType("Requirement")),
        (
            "functionalRequirement",
            Tok::ReqType("Functional Requirement"),
        ),
        (
            "interfaceRequirement",
            Tok::ReqType("Interface Requirement"),
        ),
        (
            "performanceRequirement",
            Tok::ReqType("Performance Requirement"),
        ),
        ("physicalRequirement", Tok::ReqType("Physical Requirement")),
        ("designConstraint", Tok::ReqType("Design Constraint")),
        ("low", Tok::RiskLevel("Low")),
        ("medium", Tok::RiskLevel("Medium")),
        ("high", Tok::RiskLevel("High")),
        ("analysis", Tok::VerifyType("Analysis")),
        ("demonstration", Tok::VerifyType("Demonstration")),
        ("inspection", Tok::VerifyType("Inspection")),
        ("test", Tok::VerifyType("Test")),
        ("element", Tok::Element),
        ("contains", Tok::Relationship("contains")),
        ("copies", Tok::Relationship("copies")),
        ("derives", Tok::Relationship("derives")),
        ("satisfies", Tok::Relationship("satisfies")),
        ("verifies", Tok::Relationship("verifies")),
        ("refines", Tok::Relationship("refines")),
        ("traces", Tok::Relationship("traces")),
        ("type", Tok::Type),
        ("docref", Tok::DocRef),
    ]
}

/// A JavaScript regex `\w` character.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A JavaScript regex `.` character (anything but a line terminator).
fn is_dot(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

struct Lexer<'a> {
    src: &'a str,
    /// `src` in ASCII lowercase (same byte offsets), for the
    /// case-insensitive `direction` rules.
    lower: String,
    /// Caches for the `direction` rules (`usize::MAX`: not computed, or
    /// none left).
    line_end: usize,
    next_dir: Option<usize>,
    pos: usize,
    states: Vec<State>,
    keywords: Vec<(&'static str, Tok)>,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn state(&self) -> State {
        *self.states.last().unwrap_or(&State::Initial)
    }

    fn pop(&mut self) {
        if self.states.len() > 1 {
            self.states.pop();
        }
    }

    /// Length of `lit` at the start of the input (case-insensitive), with
    /// jison's implicit `\b` after it.
    fn keyword(&self, lit: &str) -> Option<usize> {
        let r = self.rest();
        let head = r.get(..lit.len())?;
        if !head.eq_ignore_ascii_case(lit) {
            return None;
        }
        match r[lit.len()..].chars().next() {
            Some(c) if is_word(c) => None,
            _ => Some(lit.len()),
        }
    }

    /// Length of a run of characters matching `f` at the start of `s`.
    fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
        s.char_indices()
            .find(|&(_, c)| !f(c))
            .map(|(i, _)| i)
            .unwrap_or(s.len())
    }

    /// `name\s*<sep>\s*` (case-insensitive).
    fn acc_rule(&self, name: &str, sep: char) -> Option<usize> {
        let r = self.rest();
        let head = r.get(..name.len())?;
        if !head.eq_ignore_ascii_case(name) {
            return None;
        }
        let mut n = name.len();
        n += Self::run(&r[n..], char::is_whitespace);
        if !r[n..].starts_with(sep) {
            return None;
        }
        n += 1;
        n += Self::run(&r[n..], char::is_whitespace);
        Some(n)
    }

    /// The end of the current line (where `.` stops matching), cached:
    /// every position up to it shares it.
    fn line_end(&mut self) -> usize {
        if self.line_end < self.pos || self.line_end == usize::MAX {
            self.line_end = self.pos + Self::run(self.rest(), is_dot);
        }
        self.line_end
    }

    /// The next `direction` (case-insensitive) at or after the current
    /// position, cached the same way.
    fn next_direction(&mut self) -> Option<usize> {
        if self.next_dir.is_none_or(|d| d < self.pos) {
            self.next_dir = Some(
                self.lower[self.pos..]
                    .find("direction")
                    .map_or(usize::MAX, |i| self.pos + i),
            );
        }
        self.next_dir.filter(|&d| d != usize::MAX)
    }

    /// The four `.*direction\s+<dir>[^\n]*` rules (case-insensitive), in
    /// the grammar's order: the direction and the match's length.
    ///
    /// Most lines hold no `direction`, so this only looks past the cached
    /// next occurrence when it is on the current line.
    fn direction_rule(&mut self) -> Option<(Direction, usize)> {
        let line = self.line_end();
        let first = self.next_direction()?;
        if first >= line {
            return None;
        }
        let starts: Vec<usize> = self.lower[first..line]
            .match_indices("direction")
            .map(|(i, _)| first + i)
            .collect();
        for (dir, d) in [
            ("tb", Direction::TopBottom),
            ("bt", Direction::BottomTop),
            ("rl", Direction::RightLeft),
            ("lr", Direction::LeftRight),
        ] {
            // `.*` is greedy: the last workable `direction` on the line wins.
            for &i in starts.iter().rev() {
                let j = i + "direction".len();
                let ws = Self::run(&self.src[j..], char::is_whitespace);
                if ws == 0 {
                    continue;
                }
                let k = j + ws;
                if self.lower[k..].starts_with(dir) {
                    let end = k + dir.len();
                    let end = end + Self::run(&self.src[end..], |c| c != '\n');
                    return Some((d, end - self.pos));
                }
            }
        }
        None
    }

    /// The `<*>` rules every state shares.
    fn shared(&mut self) -> Option<Tok> {
        let r = self.rest();
        let w = Self::run(r, is_word);
        if w > 0 {
            self.pos += w;
            return Some(Tok::Alpha(r[..w].to_string()));
        }
        if r.starts_with(',') {
            self.pos += 1;
            return Some(Tok::Comma);
        }
        None
    }

    fn error(&self) -> Error {
        let line = self.src[..self.pos].matches('\n').count() + 1;
        let near: String = self.rest().chars().take(20).collect();
        Error::Parse(format!(
            "requirement diagram: unexpected input on line {line} near `{near}`"
        ))
    }

    fn next(&mut self) -> Result<Tok> {
        loop {
            let r = self.rest();
            match self.state() {
                State::AccTitle | State::AccDescr => {
                    let n = Self::run(r, |c| c != '\n');
                    let v = r[..n].to_string();
                    self.pos += n;
                    let acc_title = self.state() == State::AccTitle;
                    self.pop();
                    return Ok(if acc_title {
                        Tok::AccTitleValue(v)
                    } else {
                        Tok::AccDescrValue(v)
                    });
                }
                State::AccDescrMultiline => {
                    if r.starts_with('}') {
                        self.pos += 1;
                        self.pop();
                        continue;
                    }
                    // jison returns EOF at the end of the input in any state.
                    if r.is_empty() {
                        return Ok(Tok::Eof);
                    }
                    let n = Self::run(r, |c| c != '}');
                    self.pos += n;
                    return Ok(Tok::AccDescrMultilineValue(r[..n].to_string()));
                }
                State::String => {
                    if r.starts_with('"') {
                        self.pos += 1;
                        self.pop();
                        continue;
                    }
                    if r.is_empty() {
                        return Ok(Tok::Eof);
                    }
                    let n = Self::run(r, |c| c != '"');
                    self.pos += n;
                    return Ok(Tok::QString(r[..n].to_string()));
                }
                State::Style => {
                    if r.is_empty() {
                        return Ok(Tok::Eof);
                    }
                    let w = Self::run(r, is_word);
                    if w > 0 {
                        self.pos += w;
                        return Ok(Tok::Alpha(r[..w].to_string()));
                    }
                    let c = r.chars().next().unwrap();
                    let tok = match c {
                        ':' => Some(Tok::Colon),
                        ';' => Some(Tok::Semicolon),
                        '%' => Some(Tok::Percent),
                        '-' => Some(Tok::Minus),
                        '#' => Some(Tok::Brkt),
                        _ => None,
                    };
                    if let Some(t) = tok {
                        self.pos += 1;
                        return Ok(t);
                    }
                    match c {
                        ' ' => {
                            self.pos += 1;
                            continue;
                        }
                        '"' => {
                            self.pos += 1;
                            self.states.push(State::String);
                            continue;
                        }
                        '\n' => {
                            self.pos += 1;
                            self.pop();
                            continue;
                        }
                        _ => {}
                    }
                    return self.shared().ok_or_else(|| self.error());
                }
                State::Initial => {}
            }

            // INITIAL, in the grammar's rule order.
            if r.get(..5).is_some_and(|h| h.eq_ignore_ascii_case("title")) {
                let ws = r[5..].chars().next().is_some_and(char::is_whitespace);
                if ws {
                    let after = 5 + r[5..].chars().next().unwrap().len_utf8();
                    let n = Self::run(&r[after..], |c| !matches!(c, '#' | '\n' | ';'));
                    if n > 0 {
                        self.pos += after + n;
                        return Ok(Tok::Title);
                    }
                }
            }
            if let Some(n) = self.acc_rule("accTitle", ':') {
                self.pos += n;
                self.states.push(State::AccTitle);
                return Ok(Tok::AccTitle);
            }
            if let Some(n) = self.acc_rule("accDescr", ':') {
                self.pos += n;
                self.states.push(State::AccDescr);
                return Ok(Tok::AccDescr);
            }
            if let Some(n) = self.acc_rule("accDescr", '{') {
                self.pos += n;
                self.states.push(State::AccDescrMultiline);
                continue;
            }
            if let Some((d, n)) = self.direction_rule() {
                self.pos += n;
                return Ok(Tok::Direction(d));
            }
            let nl = {
                let mut n = 0;
                loop {
                    let t = &r[n..];
                    if t.starts_with("\r\n") {
                        n += 2;
                    } else if t.starts_with('\n') {
                        n += 1;
                    } else {
                        break n;
                    }
                }
            };
            if nl > 0 {
                self.pos += nl;
                return Ok(Tok::Newline);
            }
            let ws = Self::run(r, char::is_whitespace);
            if ws > 0 {
                self.pos += ws;
                continue;
            }
            if r.starts_with('#') || r.starts_with("%%") {
                self.pos += Self::run(r, |c| c != '\n');
                continue;
            }
            if r.is_empty() {
                return Ok(Tok::Eof);
            }
            if let Some(n) = self.keyword("requirementDiagram") {
                self.pos += n;
                return Ok(Tok::Rd);
            }
            if r.starts_with('{') {
                self.pos += 1;
                return Ok(Tok::StructStart);
            }
            if r.starts_with('}') {
                self.pos += 1;
                return Ok(Tok::StructStop);
            }
            if r.starts_with(":::") {
                self.pos += 3;
                return Ok(Tok::StyleSeparator);
            }
            if r.starts_with(':') {
                self.pos += 1;
                return Ok(Tok::ColonSep);
            }
            if let Some((lit, tok)) = self
                .keywords
                .iter()
                .find(|(lit, _)| self.keyword(lit).is_some())
                .cloned()
            {
                self.pos += lit.len();
                return Ok(tok);
            }
            for (lit, tok) in [
                ("style", Tok::Style),
                ("classDef", Tok::ClassDef),
                ("class", Tok::Class),
            ] {
                if self.keyword(lit).is_some() {
                    self.pos += lit.len();
                    self.states.push(State::Style);
                    return Ok(tok);
                }
            }
            for (lit, tok) in [
                ("<-", Tok::EndArrowL),
                ("->", Tok::EndArrowR),
                ("-", Tok::Line),
            ] {
                if r.starts_with(lit) {
                    self.pos += lit.len();
                    return Ok(tok);
                }
            }
            if r.starts_with('"') {
                self.pos += 1;
                self.states.push(State::String);
                continue;
            }
            if r.chars().next().is_some_and(is_word) {
                let n = 1 + Self::run(&r[1..], |c| {
                    !matches!(c, ':' | ',' | '\r' | '\n' | '{' | '<' | '>' | '-' | '=')
                });
                self.pos += n;
                return Ok(Tok::UnqString(r[..n].trim().to_string()));
            }
            if let Some(t) = self.shared() {
                return Ok(t);
            }
            let d = Self::run(r, |c| c.is_ascii_digit());
            if d > 0 {
                self.pos += d;
                return Ok(Tok::Num(r[..d].to_string()));
            }
            return Err(self.error());
        }
    }
}

fn tokenize(src: &str) -> Result<Vec<Tok>> {
    let mut lx = Lexer {
        src,
        lower: src.to_ascii_lowercase(),
        line_end: usize::MAX,
        next_dir: None,
        pos: 0,
        states: vec![State::Initial],
        keywords: keyword_rules(),
    };
    let mut out = Vec::new();
    loop {
        let before = (lx.pos, lx.states.len());
        let t = lx.next()?;
        let eof = t == Tok::Eof;
        // Every token but EOF consumes input or changes state; one that does
        // neither would repeat forever.
        if !eof && before == (lx.pos, lx.states.len()) {
            return Err(lx.error());
        }
        out.push(t);
        if eof {
            return Ok(out);
        }
    }
}

/// The requirement or element being defined (mermaid's `latestRequirement` /
/// `latestElement`).
#[derive(Default)]
struct Body {
    id: Option<String>,
    text: Option<String>,
    risk: Option<String>,
    verify_method: Option<String>,
    kind: Option<String>,
    doc_ref: Option<String>,
}

/// A `classDef`.
struct StyleClass {
    id: String,
    styles: Vec<String>,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    d: RequirementDiagram,
    classes: Vec<StyleClass>,
    /// Index of each requirement and element by name.
    req_at: HashMap<String, usize>,
    elem_at: HashMap<String, usize>,
}

fn unexpected(t: &Tok) -> Error {
    Error::Parse(format!("requirement diagram: unexpected token {t:?}"))
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.at).unwrap_or(&Tok::Eof)
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        self.at += 1;
        t
    }

    fn expect(&mut self, want: &Tok) -> Result<()> {
        let t = self.bump();
        if &t == want {
            Ok(())
        } else {
            Err(unexpected(&t))
        }
    }

    /// `unqString | qString`.
    fn string(&mut self) -> Result<String> {
        match self.bump() {
            Tok::UnqString(s) | Tok::QString(s) => Ok(s),
            t => Err(unexpected(&t)),
        }
    }

    fn directive(&mut self) -> Result<bool> {
        match self.peek().clone() {
            Tok::AccTitle => {
                self.at += 1;
                match self.bump() {
                    Tok::AccTitleValue(v) => self.d.acc_title = Some(v.trim().to_string()),
                    t => return Err(unexpected(&t)),
                }
            }
            Tok::AccDescr => {
                self.at += 1;
                match self.bump() {
                    Tok::AccDescrValue(v) => self.d.acc_descr = Some(v.trim().to_string()),
                    t => return Err(unexpected(&t)),
                }
            }
            Tok::AccDescrMultilineValue(v) => {
                self.at += 1;
                self.d.acc_descr = Some(v.trim().to_string());
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn parse(&mut self) -> Result<()> {
        // Comments and `%%{init}%%` directives before the header are gone, line
        // break and all, by the time mermaid parses.
        while self.peek() == &Tok::Newline {
            self.at += 1;
        }
        // start: directive NEWLINE? start | RD NEWLINE diagram EOF
        loop {
            if self.directive()? {
                if self.peek() == &Tok::Newline {
                    self.at += 1;
                }
                continue;
            }
            break;
        }
        self.expect(&Tok::Rd)?;
        self.expect(&Tok::Newline)?;
        loop {
            if self.directive()? {
                continue;
            }
            match self.peek().clone() {
                Tok::Eof => return Ok(()),
                Tok::Newline => self.at += 1,
                Tok::Direction(d) => {
                    self.at += 1;
                    self.d.direction = d;
                }
                Tok::ReqType(kind) => {
                    self.at += 1;
                    self.requirement(kind)?;
                }
                Tok::Element => {
                    self.at += 1;
                    self.element()?;
                }
                Tok::Style => {
                    self.at += 1;
                    let ids = self.id_list()?;
                    let styles = self.styles()?;
                    self.set_css_style(&ids, &styles);
                }
                Tok::ClassDef => {
                    self.at += 1;
                    let ids = self.id_list()?;
                    let styles = self.styles()?;
                    self.define_class(&ids, &styles);
                }
                Tok::Class => {
                    self.at += 1;
                    let ids = self.id_list()?;
                    let classes = self.id_list()?;
                    self.set_class(&ids, &classes);
                }
                Tok::UnqString(_) | Tok::QString(_) => {
                    let first = self.string()?;
                    match self.bump() {
                        Tok::EndArrowL => {
                            let kind = self.relationship()?;
                            self.expect(&Tok::Line)?;
                            let src = self.string()?;
                            self.add_relationship(kind, src, first);
                        }
                        Tok::Line => {
                            let kind = self.relationship()?;
                            self.expect(&Tok::EndArrowR)?;
                            let dst = self.string()?;
                            self.add_relationship(kind, first, dst);
                        }
                        Tok::StyleSeparator => {
                            let classes = self.id_list()?;
                            self.set_class(&[first], &classes);
                        }
                        t => return Err(unexpected(&t)),
                    }
                }
                t => return Err(unexpected(&t)),
            }
        }
    }

    fn relationship(&mut self) -> Result<&'static str> {
        match self.bump() {
            Tok::Relationship(k) => Ok(k),
            t => Err(unexpected(&t)),
        }
    }

    /// `idList`: `ALPHA | id` items separated by commas.
    fn id_list(&mut self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        loop {
            match self.bump() {
                Tok::Alpha(s) | Tok::UnqString(s) | Tok::QString(s) => out.push(s),
                t => return Err(unexpected(&t)),
            }
            if self.peek() != &Tok::Comma {
                return Ok(out);
            }
            self.at += 1;
        }
    }

    /// `stylesOpt`: comma-separated styles, each its components joined.
    fn styles(&mut self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        loop {
            let mut style = String::new();
            loop {
                let part = match self.peek() {
                    Tok::Alpha(s) | Tok::Num(s) => s.clone(),
                    Tok::Colon => ":".into(),
                    Tok::Semicolon => ";".into(),
                    Tok::Minus => "-".into(),
                    Tok::Brkt => "#".into(),
                    _ => break,
                };
                self.at += 1;
                style.push_str(&part);
            }
            if style.is_empty() {
                return Err(unexpected(&self.peek().clone()));
            }
            out.push(style);
            if self.peek() != &Tok::Comma {
                return Ok(out);
            }
            self.at += 1;
        }
    }

    /// `requirementType requirementName (::: idList)? { NEWLINE body`.
    fn requirement(&mut self, kind: &'static str) -> Result<()> {
        let name = self.string()?;
        let classes = self.class_shorthand()?;
        self.expect(&Tok::StructStart)?;
        self.expect(&Tok::Newline)?;
        let mut fields: Vec<(Tok, String)> = Vec::new();
        loop {
            match self.bump() {
                Tok::StructStop => break,
                Tok::Newline => {}
                key @ (Tok::Id | Tok::Text) => {
                    self.expect(&Tok::ColonSep)?;
                    let v = self.string()?;
                    self.expect(&Tok::Newline)?;
                    fields.push((key, v));
                }
                Tok::Risk => {
                    self.expect(&Tok::ColonSep)?;
                    let v = match self.bump() {
                        Tok::RiskLevel(l) => l.to_string(),
                        t => return Err(unexpected(&t)),
                    };
                    self.expect(&Tok::Newline)?;
                    fields.push((Tok::Risk, v));
                }
                Tok::VerifyMethod => {
                    self.expect(&Tok::ColonSep)?;
                    let v = match self.bump() {
                        Tok::VerifyType(l) => l.to_string(),
                        t => return Err(unexpected(&t)),
                    };
                    self.expect(&Tok::Newline)?;
                    fields.push((Tok::VerifyMethod, v));
                }
                t => return Err(unexpected(&t)),
            }
        }
        // The body's actions run innermost (last) first.
        let mut body = Body::default();
        for (key, v) in fields.into_iter().rev() {
            match key {
                Tok::Id => body.id = Some(v),
                Tok::Text => body.text = Some(v),
                Tok::Risk => body.risk = Some(v),
                _ => body.verify_method = Some(v),
            }
        }
        if !self.req_at.contains_key(&name) {
            self.req_at.insert(name.clone(), self.d.requirements.len());
            self.d.requirements.push(Requirement {
                name: name.clone(),
                kind: kind.to_string(),
                id: body.id.unwrap_or_default(),
                text: body.text.unwrap_or_default(),
                risk: body.risk.unwrap_or_default(),
                verify_method: body.verify_method.unwrap_or_default(),
                css_styles: Vec::new(),
                classes: vec!["default".into()],
            });
        }
        if let Some(classes) = classes {
            self.set_class(&[name], &classes);
        }
        Ok(())
    }

    /// `element elementName (::: idList)? { NEWLINE body`.
    fn element(&mut self) -> Result<()> {
        let name = self.string()?;
        let classes = self.class_shorthand()?;
        self.expect(&Tok::StructStart)?;
        self.expect(&Tok::Newline)?;
        let mut fields: Vec<(Tok, String)> = Vec::new();
        loop {
            match self.bump() {
                Tok::StructStop => break,
                Tok::Newline => {}
                key @ (Tok::Type | Tok::DocRef) => {
                    self.expect(&Tok::ColonSep)?;
                    let v = self.string()?;
                    self.expect(&Tok::Newline)?;
                    fields.push((key, v));
                }
                t => return Err(unexpected(&t)),
            }
        }
        let mut body = Body::default();
        for (key, v) in fields.into_iter().rev() {
            match key {
                Tok::Type => body.kind = Some(v),
                _ => body.doc_ref = Some(v),
            }
        }
        if !self.elem_at.contains_key(&name) {
            self.elem_at.insert(name.clone(), self.d.elements.len());
            self.d.elements.push(RequirementElement {
                name: name.clone(),
                kind: body.kind.unwrap_or_default(),
                doc_ref: body.doc_ref.unwrap_or_default(),
                css_styles: Vec::new(),
                classes: vec!["default".into()],
            });
        }
        if let Some(classes) = classes {
            self.set_class(&[name], &classes);
        }
        Ok(())
    }

    fn class_shorthand(&mut self) -> Result<Option<Vec<String>>> {
        if self.peek() == &Tok::StyleSeparator {
            self.at += 1;
            return Ok(Some(self.id_list()?));
        }
        Ok(None)
    }

    fn add_relationship(&mut self, kind: &str, src: String, dst: String) {
        self.d.relations.push(RequirementRelation {
            kind: kind.to_string(),
            src,
            dst,
        });
    }

    /// The node `id` names: a requirement, else an element.
    fn node(&mut self, id: &str) -> Option<(&mut Vec<String>, &mut Vec<String>)> {
        if let Some(&i) = self.req_at.get(id) {
            let r = &mut self.d.requirements[i];
            return Some((&mut r.css_styles, &mut r.classes));
        }
        let &i = self.elem_at.get(id)?;
        let e = &mut self.d.elements[i];
        Some((&mut e.css_styles, &mut e.classes))
    }

    /// `setCssStyle`: stops at the first id that names nothing.
    fn set_css_style(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let Some((css, _)) = self.node(id) else {
                return;
            };
            for s in styles {
                css.extend(s.split(',').map(str::to_string));
            }
        }
    }

    fn set_class(&mut self, ids: &[String], class_names: &[String]) {
        for id in ids {
            let defined: Vec<Option<Vec<String>>> = class_names
                .iter()
                .map(|c| {
                    self.classes
                        .iter()
                        .find(|k| &k.id == c)
                        .map(|k| k.styles.clone())
                })
                .collect();
            let Some((css, classes)) = self.node(id) else {
                continue;
            };
            for (c, styles) in class_names.iter().zip(defined) {
                classes.push(c.clone());
                if let Some(styles) = styles {
                    css.extend(styles);
                }
            }
        }
    }

    fn define_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            match self.classes.iter_mut().find(|k| &k.id == id) {
                Some(k) => k.styles.extend(styles.iter().cloned()),
                None => self.classes.push(StyleClass {
                    id: id.clone(),
                    styles: styles.to_vec(),
                }),
            }
            let split: Vec<String> = styles
                .iter()
                .flat_map(|s| s.split(',').map(str::to_string))
                .collect();
            for r in &mut self.d.requirements {
                if r.classes.contains(id) {
                    r.css_styles.extend(split.iter().cloned());
                }
            }
            for e in &mut self.d.elements {
                if e.classes.contains(id) {
                    e.css_styles.extend(split.iter().cloned());
                }
            }
        }
    }
}

/// Parse a requirement diagram. `original` is the full source (for the
/// frontmatter configuration); `source` is the diagram text without it.
pub fn parse(original: &str, source: &str) -> Result<RequirementDiagram> {
    // mermaid's `Diagram` appends a line break before parsing, so a bare
    // header (`requirementDiagram`) is a valid, empty diagram.
    let toks = tokenize(&format!("{source}\n"))?;
    let mut p = Parser {
        toks,
        at: 0,
        d: RequirementDiagram::default(),
        classes: Vec::new(),
        req_at: HashMap::new(),
        elem_at: HashMap::new(),
    };
    p.parse()?;
    let (req_at, elem_at) = (p.req_at, p.elem_at);
    let mut d = p.d;
    let entries = super::config::entries(original);
    let num = |k: &str| super::config::get(&entries, k).and_then(|v| v.parse::<f64>().ok());
    d.node_spacing = num("state.nodeSpacing");
    d.rank_spacing = num("state.rankSpacing");
    d.title = super::frontmatter_title(original);
    for r in &d.relations {
        for end in [&r.src, &r.dst] {
            let known = req_at.contains_key(end) || elem_at.contains_key(end);
            if !known {
                return Err(Error::Parse(format!(
                    "requirement diagram: relationship names `{end}`, which is neither a requirement nor an element"
                )));
            }
        }
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_src(src: &str) -> Result<RequirementDiagram> {
        parse(src, src)
    }

    #[test]
    fn parses_requirements_elements_and_relationships() {
        let d = parse_src(
            "requirementDiagram\n\nrequirement test_req {\nid: 1\ntext: the test text.\nrisk: high\nverifymethod: test\n}\n\nelement test_entity {\ntype: \"test suite\"\ndocRef: reqs/test_entity\n}\n\ntest_entity - satisfies -> test_req\ntest_req <- copies - test_entity\n",
        )
        .unwrap();
        let r = &d.requirements[0];
        assert_eq!(r.name, "test_req");
        assert_eq!(r.kind, "Requirement");
        assert_eq!(r.id, "1");
        assert_eq!(r.text, "the test text.");
        assert_eq!(r.risk, "High");
        assert_eq!(r.verify_method, "Test");
        let e = &d.elements[0];
        assert_eq!(e.kind, "test suite");
        assert_eq!(e.doc_ref, "reqs/test_entity");
        assert_eq!(d.relations[0].src, "test_entity");
        assert_eq!(d.relations[0].dst, "test_req");
        assert_eq!(d.relations[1].kind, "copies");
        assert_eq!(d.relations[1].src, "test_entity");
        assert_eq!(d.relations[1].dst, "test_req");
    }

    #[test]
    fn the_first_field_of_a_body_wins() {
        let d = parse_src("requirementDiagram\nrequirement a {\nid: 1\nid: 2\n}\n").unwrap();
        assert_eq!(d.requirements[0].id, "1");
    }

    #[test]
    fn names_with_spaces_and_directions() {
        let d = parse_src(
            "requirementDiagram\ndirection LR\nrequirement An Example {\n}\nelement \"b c\" {\n}\nAn Example - traces -> b c\n",
        )
        .unwrap();
        assert_eq!(d.direction, Direction::LeftRight);
        assert_eq!(d.requirements[0].name, "An Example");
        assert_eq!(d.relations[0].dst, "b c");
    }

    #[test]
    fn styles_and_classes() {
        let d = parse_src(
            "requirementDiagram\nrequirement a:::blue {\n}\nelement b {\n}\nclassDef blue stroke:lightblue, color: #0000FF\nclassDef default fill:pink\nb:::blue\nstyle a,b fill:#f9f,stroke:blue\n",
        )
        .unwrap();
        let a = &d.requirements[0];
        assert_eq!(a.classes, ["default", "blue"]);
        assert_eq!(
            a.css_styles,
            [
                "stroke:lightblue",
                "color:#0000FF",
                "fill:pink",
                "fill:#f9f",
                "stroke:blue"
            ]
        );
        let b = &d.elements[0];
        assert_eq!(b.classes, ["default", "blue"]);
        assert_eq!(b.css_styles[0], "fill:pink");
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        // A value starting with a keyword.
        assert!(parse_src("requirementDiagram\nrequirement a {\ntext: test plan\n}\n").is_err());
        // The body must start on a new line.
        assert!(parse_src("requirementDiagram\nrequirement a { }\n").is_err());
        // A relationship to nothing.
        assert!(parse_src("requirementDiagram\nelement a {\n}\na - traces -> b\n").is_err());
    }

    #[test]
    fn non_ascii_names_and_fields() {
        let d = parse_src(
            "requirementDiagram\nrequirement \"日本語\" {\ntext: \"日本語\"\n}\nrequirement café {\ntext: 日本語 テキスト\n}\nelement é {\n}\n",
        );
        // `é` is not a JavaScript `\w`, so nothing lexes it, as in mermaid.
        assert!(d.is_err());
        let d = parse_src(
            "requirementDiagram\nrequirement \"日本語\" {\ntext: \"日本語\"\n}\nrequirement café {\ntext: x日本語 テキスト\n}\n",
        )
        .unwrap();
        assert_eq!(d.requirements[0].name, "日本語");
        assert_eq!(d.requirements[0].text, "日本語");
        assert_eq!(d.requirements[1].name, "café");
        assert_eq!(d.requirements[1].text, "x日本語 テキスト");
        assert!(crate::render_to_svg("requirementDiagram\nrequirement \"日本語\" {\n}\n").is_ok());
    }

    #[test]
    fn unterminated_states_end_at_the_input() {
        let d = parse_src("requirementDiagram\naccDescr {x").unwrap();
        assert_eq!(d.acc_descr.as_deref(), Some("x"));
        for src in [
            "requirementDiagram\naccDescr {",
            "requirementDiagram\naccTitle:",
            "requirementDiagram\naccDescr:",
            "requirementDiagram\nrequirement \"abc",
            "requirementDiagram\nstyle a fill:red",
            "requirementDiagram\nclassDef a \"x",
        ] {
            // Terminates, with or without a diagram.
            let _ = parse_src(src);
        }
    }

    #[test]
    fn a_bare_header_is_an_empty_diagram() {
        let d = parse_src("requirementDiagram").unwrap();
        assert!(d.requirements.is_empty());
    }

    #[test]
    fn directions_anywhere_on_a_line() {
        let d = parse_src("requirementDiagram\n  Direction  rl\nelement a {\n}\n").unwrap();
        assert_eq!(d.direction, Direction::RightLeft);
        // TB is tried first, whichever comes first on the line.
        let d = parse_src("requirementDiagram\ndirection LR direction TB\n").unwrap();
        assert_eq!(d.direction, Direction::TopBottom);
    }

    #[test]
    fn lexing_is_linear() {
        let mut src = String::from("requirementDiagram\n");
        for i in 0..5000 {
            src.push_str(&format!(
                "requirement r{i} {{\nid: {i}\ntext: the text.\nrisk: high\nverifymethod: test\n}}\n"
            ));
        }
        let t = std::time::Instant::now();
        let d = parse_src(&src).unwrap();
        assert_eq!(d.requirements.len(), 5000);
        assert!(t.elapsed().as_secs_f64() < 5.0);
    }

    #[test]
    fn accessibility() {
        let d = parse_src(
            "requirementDiagram\n  accTitle: The title\n\taccDescr: The description\nelement a {\n}\n",
        )
        .unwrap();
        assert_eq!(d.acc_title.as_deref(), Some("The title"));
        assert_eq!(d.acc_descr.as_deref(), Some("The description"));
    }
}
