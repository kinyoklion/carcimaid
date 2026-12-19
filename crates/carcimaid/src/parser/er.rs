//! Parser for mermaid entity relationship diagrams (`erDiagram`).
//!
//! A hand-written port of mermaid 11's `erDiagram.jison` lexer and grammar,
//! with the bookkeeping `ErDB` does as statements are reduced: entity ids
//! (`entity-<name>-<n>`), aliases, attributes, relationships, `classDef` /
//! `class` / `:::` / `style`, and the direction.
//!
//! The lexer follows jison's semantics: rules are tried in order and the
//! first one that matches wins (not the longest), the whole lexer is
//! case-insensitive, the `block` / `style` / `acc_*` start conditions are
//! exclusive, and a rule whose pattern ends in a word character only
//! matches at a word boundary (jison appends `\b` to it).

use crate::ir::{
    Cardinality, Direction, ErAttribute, ErClass, ErDiagram, ErEntity, ErRelationship,
};
use crate::{Error, Result};

/// Parse an ER diagram body (frontmatter already stripped).
pub fn parse(source: &str) -> Result<ErDiagram> {
    let source = super::state::preprocess(source);
    let toks = Lexer::new(&source).tokens()?;
    let mut p = Parser {
        toks,
        pos: 0,
        d: ErDiagram::default(),
    };
    p.start()?;
    let mut d = p.d;
    for e in &mut d.entities {
        e.name = super::state::decode_placeholders(&e.name);
        e.alias = super::state::decode_placeholders(&e.alias);
        for a in &mut e.attributes {
            a.ty = super::state::decode_placeholders(&a.ty);
            a.name = super::state::decode_placeholders(&a.name);
            a.comment = super::state::decode_placeholders(&a.comment);
        }
    }
    for r in &mut d.relationships {
        r.role = super::state::decode_placeholders(&r.role);
    }
    Ok(d)
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Newline,
    EntityName(String),
    Word(String),
    ErDiagram,
    BlockStart,
    BlockStop,
    Brkt,
    Comma,
    StyleSeparator,
    Colon,
    Sqs,
    Sqe,
    Style,
    ClassDef,
    Class,
    Card(Cardinality),
    DecimalNum(String),
    EntityOne(String),
    Num(String),
    /// `--` / `to` (true) or `..` / `.-` / `-.` / `optionally to` (false).
    Rel(bool),
    UnicodeText(String),
    StyleText(String),
    Semi,
    AttributeKey(String),
    AttributeWord(String),
    Comment(String),
    AccTitle(String),
    AccDescr(String),
    AccDescrMultiline(String),
    Direction(Direction),
    /// A character no other rule takes (jison's `.` → `yytext[0]`).
    Char(char),
    Eof,
}

/// The lexer's start conditions (all exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cond {
    Initial,
    Block,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Style,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    stack: Vec<Cond>,
}

/// JavaScript `\w`.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// JavaScript `\s` (the characters that matter here).
fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// The byte length of the run of `s`'s leading characters satisfying `f`.
fn span(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.char_indices()
        .find(|&(_, c)| !f(c))
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

/// A word boundary at byte `i` of `s` (`prev` is the character before `s`).
fn boundary(prev: Option<char>, s: &str, i: usize) -> bool {
    let before = if i == 0 {
        prev
    } else {
        s[..i].chars().next_back()
    };
    let after = s[i..].chars().next();
    before.is_some_and(is_word) != after.is_some_and(is_word)
}

/// Case-insensitive literal `kw` at the start of `s`; when `kw` ends in a
/// word character it must also end at a word boundary (jison's implicit
/// `\b`).
fn lit(s: &str, kw: &str) -> Option<usize> {
    let n = kw.len();
    if s.len() < n || !s.is_char_boundary(n) || !s[..n].eq_ignore_ascii_case(kw) {
        return None;
    }
    if kw.ends_with(is_word) && s[n..].starts_with(is_word) {
        return None;
    }
    Some(n)
}

/// `.*direction\s+<dir>[^\n]*`: the rest of the line, when it mentions the
/// direction.
fn direction_rule(s: &str, dir: &str) -> Option<usize> {
    let line_len = s.find('\n').unwrap_or(s.len());
    let line = &s[..line_len];
    let lower = line.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("direction") {
        let at = from + i + "direction".len();
        let ws = span(&line[at..], |c| is_space(c) && c != '\n');
        if ws > 0 && lower[at + ws..].starts_with(&dir.to_ascii_lowercase()) {
            return Some(line_len);
        }
        from = from + i + 1;
    }
    None
}

/// A `\s*` run within the current line or beyond (JS `\s` spans newlines).
fn ws(s: &str) -> usize {
    span(s, is_space)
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
        *self.stack.last().unwrap_or(&Cond::Initial)
    }

    fn prev(&self) -> Option<char> {
        self.src[..self.pos].chars().next_back()
    }

    fn tokens(mut self) -> Result<Vec<Tok>> {
        let mut out = Vec::new();
        loop {
            let t = self.next()?;
            let eof = t == Tok::Eof;
            out.push(t);
            if eof {
                return Ok(out);
            }
        }
    }

    fn next(&mut self) -> Result<Tok> {
        loop {
            if self.pos >= self.src.len() {
                return Ok(Tok::Eof);
            }
            let s = &self.src[self.pos..];
            let r = match self.cond() {
                Cond::Initial => self.initial(s),
                Cond::Block => self.block(s),
                Cond::AccTitle => {
                    let n = s.find('\n').unwrap_or(s.len());
                    self.stack.pop();
                    Some((n, Some(Tok::AccTitle(s[..n].trim().to_string()))))
                }
                Cond::AccDescr => {
                    let n = s.find('\n').unwrap_or(s.len());
                    self.stack.pop();
                    Some((n, Some(Tok::AccDescr(s[..n].trim().to_string()))))
                }
                Cond::AccDescrMultiline => {
                    if s.starts_with('}') {
                        self.stack.pop();
                        Some((1, None))
                    } else {
                        let n = s.find('}').unwrap_or(s.len());
                        Some((n, Some(Tok::AccDescrMultiline(s[..n].trim().to_string()))))
                    }
                }
                Cond::Style => self.style(s),
            };
            match r {
                Some((n, tok)) => {
                    self.pos += n;
                    if let Some(t) = tok {
                        return Ok(t);
                    }
                }
                None => {
                    let line = s.lines().next().unwrap_or("");
                    return Err(Error::Parse(format!(
                        "ER diagram: unrecognised text `{line}`"
                    )));
                }
            }
        }
    }

    /// The `INITIAL` rules, in order.
    fn initial(&mut self, s: &str) -> Option<(usize, Option<Tok>)> {
        // accTitle / accDescr.
        if let Some(n) = lit(s, "accTitle") {
            let a = n + ws(&s[n..]);
            if s[a..].starts_with(':') {
                self.stack.push(Cond::AccTitle);
                let b = a + 1 + ws(&s[a + 1..]);
                return Some((b, None));
            }
        }
        if let Some(n) = lit(s, "accDescr") {
            let a = n + ws(&s[n..]);
            if s[a..].starts_with(':') {
                self.stack.push(Cond::AccDescr);
                let b = a + 1 + ws(&s[a + 1..]);
                return Some((b, None));
            }
            if s[a..].starts_with('{') {
                self.stack.push(Cond::AccDescrMultiline);
                let b = a + 1 + ws(&s[a + 1..]);
                return Some((b, None));
            }
        }
        for (name, dir) in [
            ("TB", Direction::TopBottom),
            ("BT", Direction::BottomTop),
            ("RL", Direction::RightLeft),
            ("LR", Direction::LeftRight),
        ] {
            if let Some(n) = direction_rule(s, name) {
                return Some((n, Some(Tok::Direction(dir))));
            }
        }
        if s.starts_with('\n') {
            return Some((span(s, |c| c == '\n'), Some(Tok::Newline)));
        }
        if s.starts_with(is_space) {
            return Some((ws(s), None));
        }
        if let Some(rest) = s.strip_prefix('"') {
            // "[^"%\r\n\v\b\\]+"
            let n = span(rest, |c| {
                !matches!(c, '"' | '%' | '\r' | '\n' | '\u{b}' | '\u{8}' | '\\')
            });
            if n > 0 && rest[n..].starts_with('"') {
                return Some((n + 2, Some(Tok::EntityName(s[..n + 2].to_string()))));
            }
            // "[^"]*"
            if let Some(end) = rest.find('"') {
                return Some((end + 2, Some(Tok::Word(s[..end + 2].to_string()))));
            }
        }
        if let Some(n) = lit(s, "erDiagram") {
            return Some((n, Some(Tok::ErDiagram)));
        }
        if s.starts_with('{') {
            self.stack.push(Cond::Block);
            return Some((1, Some(Tok::BlockStart)));
        }
        if s.starts_with('#') {
            return Some((1, Some(Tok::Brkt)));
        }
        if s.starts_with(',') {
            return Some((1, Some(Tok::Comma)));
        }
        if s.starts_with(":::") {
            return Some((3, Some(Tok::StyleSeparator)));
        }
        if s.starts_with(':') {
            return Some((1, Some(Tok::Colon)));
        }
        if s.starts_with('[') {
            return Some((1, Some(Tok::Sqs)));
        }
        if s.starts_with(']') {
            return Some((1, Some(Tok::Sqe)));
        }
        if let Some(n) = lit(s, "style") {
            self.stack.push(Cond::Style);
            return Some((n, Some(Tok::Style)));
        }
        if let Some(n) = lit(s, "classDef") {
            self.stack.push(Cond::Style);
            return Some((n, Some(Tok::ClassDef)));
        }
        if let Some(n) = lit(s, "class") {
            return Some((n, Some(Tok::Class)));
        }
        use Cardinality::*;
        let card = |n: usize, c: Cardinality| Some((n, Some(Tok::Card(c))));
        if let Some(n) = lit(s, "one or zero") {
            return card(n, ZeroOrOne);
        }
        if let Some(n) = lit(s, "one or more").or_else(|| lit(s, "one or many")) {
            return card(n, OneOrMore);
        }
        if s.starts_with("1+") {
            return card(2, OneOrMore);
        }
        if let Some(n) = lit(s, "|o") {
            return card(n, ZeroOrOne);
        }
        if let Some(n) = lit(s, "zero or one") {
            return card(n, ZeroOrOne);
        }
        if let Some(n) = lit(s, "zero or more").or_else(|| lit(s, "zero or many")) {
            return card(n, ZeroOrMore);
        }
        if s.starts_with("0+") {
            return card(2, ZeroOrMore);
        }
        if let Some(n) = lit(s, "}o") {
            return card(n, ZeroOrMore);
        }
        if let Some(n) = lit(s, "many(0)") {
            return card(n, ZeroOrMore);
        }
        if let Some(n) = lit(s, "many(1)") {
            return card(n, OneOrMore);
        }
        if let Some(n) = lit(s, "many") {
            return card(n, ZeroOrMore);
        }
        if s.starts_with("}|") {
            return card(2, OneOrMore);
        }
        if let Some(n) = lit(s, "one") {
            return card(n, OnlyOne);
        }
        if let Some(n) = lit(s, "only one") {
            return card(n, OnlyOne);
        }
        let digits = span(s, |c| c.is_ascii_digit());
        if digits > 0 && s[digits..].starts_with('.') {
            let frac = span(&s[digits + 1..], |c| c.is_ascii_digit());
            if frac > 0 {
                let n = digits + 1 + frac;
                return Some((n, Some(Tok::DecimalNum(s[..n].to_string()))));
            }
        }
        if let Some(rest) = s.strip_prefix('1') {
            let sp = span(rest, is_space);
            let after = rest[sp..].chars().next();
            if sp > 0
                && after.is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '_' | '"' | '\''))
            {
                return card(1, OnlyOne);
            }
            if sp > 0 && after.is_some_and(|c| c.is_ascii_digit()) {
                return card(1, OnlyOne);
            }
            if ["--", "..", ".-", "-."].iter().any(|p| rest.starts_with(p)) {
                return card(1, OnlyOne);
            }
            if !rest.starts_with(is_word) {
                return Some((1, Some(Tok::EntityOne("1".into()))));
            }
        }
        if digits > 0 {
            return Some((digits, Some(Tok::Num(s[..digits].to_string()))));
        }
        if s.starts_with("||") {
            return card(2, OnlyOne);
        }
        let b = s.as_bytes();
        if b.len() >= 2 && b[0].eq_ignore_ascii_case(&b'o') {
            match b[1] {
                b'|' => return card(2, ZeroOrOne),
                b'{' => return card(2, ZeroOrMore),
                _ => {}
            }
        }
        if s.starts_with("|{") {
            return card(2, OneOrMore);
        }
        if b.len() >= 2 && b[0].eq_ignore_ascii_case(&b'u') && matches!(b[1], b'.' | b'-' | b'|') {
            return card(1, MdParent);
        }
        if s.starts_with("..") {
            return Some((2, Some(Tok::Rel(false))));
        }
        if s.starts_with("--") {
            return Some((2, Some(Tok::Rel(true))));
        }
        if let Some(n) = lit(s, "to") {
            return Some((n, Some(Tok::Rel(true))));
        }
        if let Some(n) = lit(s, "optionally to") {
            return Some((n, Some(Tok::Rel(false))));
        }
        if s.starts_with(".-") || s.starts_with("-.") {
            return Some((2, Some(Tok::Rel(false))));
        }
        let n = span(s, |c| {
            !c.is_ascii() || is_word(c) || matches!(c, '-' | '*' | '.')
        });
        if n > 0 {
            return Some((n, Some(Tok::UnicodeText(s[..n].to_string()))));
        }
        let c = s.chars().next()?;
        Some((c.len_utf8(), Some(Tok::Char(c))))
    }

    /// The `block` rules (inside an entity's `{ … }`), in order.
    fn block(&mut self, s: &str) -> Option<(usize, Option<Tok>)> {
        if s.starts_with(is_space) {
            return Some((ws(s), None));
        }
        // \b((?:PK)|(?:FK)|(?:UK))\b
        if s.len() >= 2
            && ["PK", "FK", "UK"]
                .iter()
                .any(|k| s.is_char_boundary(2) && s[..2].eq_ignore_ascii_case(k))
            && boundary(self.prev(), s, 0)
            && boundary(self.prev(), s, 2)
        {
            return Some((2, Some(Tok::AttributeKey(s[..2].to_string()))));
        }
        // ([^\s]*)[~].*[~]([^\s]*)
        let run = span(s, |c| !is_space(c));
        if let Some(first) = s[..run].find('~') {
            let line_end = s.find('\n').unwrap_or(s.len());
            if let Some(last) = s[..line_end].rfind('~').filter(|&l| l > first) {
                let end = last + 1 + span(&s[last + 1..], |c| !is_space(c));
                return Some((end, Some(Tok::AttributeWord(s[..end].to_string()))));
            }
        }
        // ([\*A-Za-z_\u00C0-\uFFFF][A-Za-z0-9\-\_\[\]\(\)\u00C0-\uFFFF\*]*)
        let wide = |c: char| c as u32 >= 0xC0;
        if s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '*' || c == '_' || wide(c)) {
            let first = s.chars().next().map(char::len_utf8).unwrap_or(1);
            let n = first
                + span(&s[first..], |c| {
                    c.is_ascii_alphanumeric()
                        || matches!(c, '-' | '_' | '[' | ']' | '(' | ')' | '*')
                        || wide(c)
                });
            return Some((n, Some(Tok::AttributeWord(s[..n].to_string()))));
        }
        if let Some(rest) = s.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                return Some((end + 2, Some(Tok::Comment(rest[..end].to_string()))));
            }
        }
        if s.starts_with('}') {
            self.stack.pop();
            return Some((1, Some(Tok::BlockStop)));
        }
        let c = s.chars().next()?;
        Some((c.len_utf8(), Some(Tok::Char(c))))
    }

    /// The `style` rules (after `style` / `classDef`), in order.
    fn style(&mut self, s: &str) -> Option<(usize, Option<Tok>)> {
        if s.starts_with('\n') {
            self.stack.pop();
            return Some((span(s, |c| c == '\n'), Some(Tok::Newline)));
        }
        if s.starts_with(is_space) {
            return Some((ws(s), None));
        }
        match s.as_bytes()[0] {
            b':' => return Some((1, Some(Tok::Colon))),
            b',' => return Some((1, Some(Tok::Comma))),
            b'#' => return Some((1, Some(Tok::Brkt))),
            _ => {}
        }
        let n = span(s, |c| !c.is_ascii() || is_word(c) || matches!(c, '-' | '*'));
        if n > 0 {
            return Some((n, Some(Tok::StyleText(s[..n].to_string()))));
        }
        if s.starts_with(';') {
            return Some((1, Some(Tok::Semi)));
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    d: ErDiagram,
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.pos).unwrap_or(&Tok::Eof)
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn error<T>(&self, what: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "ER diagram: expected {what}, found {:?}",
            self.peek()
        )))
    }

    fn start(&mut self) -> Result<()> {
        if self.bump() != Tok::ErDiagram {
            return Err(Error::Parse("ER diagram: expected `erDiagram`".into()));
        }
        loop {
            match self.peek().clone() {
                Tok::Eof => return Ok(()),
                Tok::Newline => {
                    self.bump();
                }
                _ => self.statement()?,
            }
        }
    }

    fn statement(&mut self) -> Result<()> {
        match self.peek().clone() {
            Tok::AccTitle(v) => {
                self.bump();
                self.d.acc_title = Some(v);
            }
            Tok::AccDescr(v) | Tok::AccDescrMultiline(v) => {
                self.bump();
                self.d.acc_descr = Some(acc_description(&v));
            }
            Tok::Direction(dir) => {
                self.bump();
                self.d.direction = dir;
            }
            Tok::ClassDef => {
                self.bump();
                let ids = self.id_list()?;
                let styles = self.styles()?;
                self.separator()?;
                self.add_class(&ids, &styles);
            }
            Tok::Class => {
                self.bump();
                let ids = self.id_list()?;
                let classes = self.id_list()?;
                self.set_class(&ids, &classes);
            }
            Tok::Style => {
                self.bump();
                let ids = self.id_list()?;
                let styles = self.styles()?;
                self.separator()?;
                self.add_css_styles(&ids, &styles);
            }
            _ => self.entity_statement()?,
        }
        Ok(())
    }

    fn entity_name(&mut self) -> Result<String> {
        match self.peek().clone() {
            Tok::EntityName(s) => {
                self.bump();
                Ok(s.replace('"', ""))
            }
            Tok::UnicodeText(s) | Tok::Num(s) | Tok::DecimalNum(s) | Tok::EntityOne(s) => {
                self.bump();
                Ok(s)
            }
            _ => self.error("an entity name"),
        }
    }

    fn entity_statement(&mut self) -> Result<()> {
        let name = self.entity_name()?;
        let mut alias = None;
        if *self.peek() == Tok::Sqs {
            self.bump();
            alias = Some(self.entity_name()?);
            if self.bump() != Tok::Sqe {
                return Err(Error::Parse("ER diagram: expected `]`".into()));
            }
        }
        let mut classes = None;
        if *self.peek() == Tok::StyleSeparator {
            self.bump();
            classes = Some(self.id_list()?);
        }
        match self.peek().clone() {
            Tok::Card(_) if alias.is_none() => {
                let (card_a, identifying, card_b) = self.rel_spec()?;
                let other = self.entity_name()?;
                let mut other_classes = None;
                if *self.peek() == Tok::StyleSeparator {
                    self.bump();
                    other_classes = Some(self.id_list()?);
                }
                if self.bump() != Tok::Colon {
                    return Err(Error::Parse(
                        "ER diagram: expected `:` and a relationship label".into(),
                    ));
                }
                let role = match self.bump() {
                    Tok::Word(s) | Tok::EntityName(s) => s.replace('"', ""),
                    Tok::UnicodeText(s) => s,
                    t => {
                        return Err(Error::Parse(format!(
                            "ER diagram: expected a relationship label, found {t:?}"
                        )))
                    }
                };
                self.add_entity(&name, None);
                self.add_entity(&other, None);
                self.add_relationship(&name, &role, &other, card_a, identifying, card_b);
                if let Some(c) = classes {
                    self.set_class(std::slice::from_ref(&name), &c);
                }
                if let Some(c) = other_classes {
                    self.set_class(std::slice::from_ref(&other), &c);
                }
            }
            Tok::BlockStart => {
                self.bump();
                let mut attributes = Vec::new();
                while *self.peek() != Tok::BlockStop {
                    attributes.push(self.attribute()?);
                }
                self.bump();
                self.add_entity(&name, alias.as_deref());
                let e = self.entity_mut(&name);
                e.attributes.extend(attributes);
                if let Some(c) = classes {
                    self.set_class(std::slice::from_ref(&name), &c);
                }
            }
            _ => {
                self.add_entity(&name, alias.as_deref());
                if let Some(c) = classes {
                    self.set_class(std::slice::from_ref(&name), &c);
                }
            }
        }
        Ok(())
    }

    fn rel_spec(&mut self) -> Result<(Cardinality, bool, Cardinality)> {
        let Tok::Card(a) = self.bump() else {
            return self.error("a cardinality");
        };
        let Tok::Rel(identifying) = self.bump() else {
            return self.error("`--` or `..`");
        };
        let Tok::Card(b) = self.bump() else {
            return self.error("a cardinality");
        };
        Ok((a, identifying, b))
    }

    fn attribute(&mut self) -> Result<ErAttribute> {
        let Tok::AttributeWord(ty) = self.bump() else {
            return self.error("an attribute type");
        };
        let Tok::AttributeWord(name) = self.bump() else {
            return self.error("an attribute name");
        };
        let mut keys = Vec::new();
        if let Tok::AttributeKey(k) = self.peek().clone() {
            self.bump();
            keys.push(k);
            while *self.peek() == Tok::Char(',') {
                self.bump();
                let Tok::AttributeKey(k) = self.bump() else {
                    return self.error("an attribute key");
                };
                keys.push(k);
            }
        }
        let mut comment = String::new();
        if let Tok::Comment(c) = self.peek().clone() {
            self.bump();
            comment = c.replace('"', "");
        }
        Ok(ErAttribute {
            ty,
            name,
            keys,
            comment,
        })
    }

    fn id_list(&mut self) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        loop {
            match self.bump() {
                Tok::UnicodeText(s) | Tok::StyleText(s) => ids.push(s),
                t => {
                    return Err(Error::Parse(format!(
                        "ER diagram: expected an id, found {t:?}"
                    )))
                }
            }
            if *self.peek() != Tok::Comma {
                return Ok(ids);
            }
            self.bump();
        }
    }

    /// `stylesOpt`: comma-separated declarations, each the concatenation of
    /// its components.
    fn styles(&mut self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        loop {
            let mut style = String::new();
            loop {
                match self.peek().clone() {
                    Tok::StyleText(s) | Tok::Num(s) => style.push_str(&s),
                    Tok::Colon => style.push(':'),
                    Tok::Brkt => style.push('#'),
                    _ => break,
                }
                self.bump();
            }
            if style.is_empty() {
                return self.error("a style");
            }
            out.push(style);
            if *self.peek() != Tok::Comma {
                return Ok(out);
            }
            self.bump();
        }
    }

    fn separator(&mut self) -> Result<()> {
        match self.peek() {
            Tok::Semi | Tok::Newline => {
                self.bump();
                Ok(())
            }
            Tok::Eof => Ok(()),
            _ => self.error("the end of the statement"),
        }
    }

    // ----- ErDB -----

    fn entity_mut(&mut self, name: &str) -> &mut ErEntity {
        let i = self
            .d
            .entities
            .iter()
            .position(|e| e.name == name)
            .expect("entity added");
        &mut self.d.entities[i]
    }

    fn add_entity(&mut self, name: &str, alias: Option<&str>) {
        let alias = alias.unwrap_or("");
        match self.d.entities.iter_mut().find(|e| e.name == name) {
            Some(e) => {
                if e.alias.is_empty() && !alias.is_empty() {
                    e.alias = alias.to_string();
                }
            }
            None => {
                let id = format!("entity-{name}-{}", self.d.entities.len());
                self.d.entities.push(ErEntity {
                    name: name.to_string(),
                    id,
                    alias: alias.to_string(),
                    css_classes: "default".into(),
                    ..Default::default()
                });
            }
        }
    }

    fn add_relationship(
        &mut self,
        a: &str,
        role: &str,
        b: &str,
        card_a: Cardinality,
        identifying: bool,
        card_b: Cardinality,
    ) {
        let id = |n: &str| {
            self.d
                .entities
                .iter()
                .find(|e| e.name == n)
                .map(|e| e.id.clone())
        };
        let (Some(entity_a), Some(entity_b)) = (id(a), id(b)) else {
            return;
        };
        self.d.relationships.push(ErRelationship {
            entity_a,
            entity_b,
            role: role.to_string(),
            card_a,
            card_b,
            identifying,
        });
    }

    fn set_class(&mut self, ids: &[String], classes: &[String]) {
        for id in ids {
            if let Some(e) = self.d.entities.iter_mut().find(|e| &e.name == id) {
                for c in classes {
                    e.css_classes.push(' ');
                    e.css_classes.push_str(c);
                }
            }
        }
    }

    fn add_css_styles(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            // mermaid stops at the first id that names no entity.
            let Some(e) = self.d.entities.iter_mut().find(|e| &e.name == id) else {
                return;
            };
            e.css_styles.extend(styles.iter().cloned());
        }
    }

    fn add_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let i = match self.d.classes.iter().position(|c| &c.id == id) {
                Some(i) => i,
                None => {
                    self.d.classes.push(ErClass {
                        id: id.clone(),
                        ..Default::default()
                    });
                    self.d.classes.len() - 1
                }
            };
            let c = &mut self.d.classes[i];
            for s in styles {
                if s.contains("color") {
                    c.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                c.styles.push(s.clone());
            }
        }
    }
}

/// mermaid's `setAccDescription`: whitespace after a newline is dropped
/// (`/\n\s+/g` → `\n`), so continuation lines lose their indentation and
/// blank lines go.
fn acc_description(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            while chars.peek().is_some_and(|c| c.is_whitespace()) {
                chars.next();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relationships_and_entities() {
        let d = parse("erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER ||..|{ LINE-ITEM : \"has many\"\n").unwrap();
        let ids: Vec<&str> = d.entities.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            ["entity-CUSTOMER-0", "entity-ORDER-1", "entity-LINE-ITEM-2"]
        );
        let r = &d.relationships[0];
        assert_eq!(
            (r.card_a, r.card_b),
            (Cardinality::OnlyOne, Cardinality::ZeroOrMore)
        );
        assert!(r.identifying);
        assert!(!d.relationships[1].identifying);
        assert_eq!(d.relationships[1].role, "has many");
    }

    #[test]
    fn attributes_aliases_and_keys() {
        let d = parse(
            "erDiagram\n  p[Person] {\n    string name PK, FK \"the name\"\n    type~T~ kind\n  }\n",
        )
        .unwrap();
        let e = &d.entities[0];
        assert_eq!(e.label(), "Person");
        assert_eq!(e.attributes[0].keys, ["PK", "FK"]);
        assert_eq!(e.attributes[0].comment, "the name");
        assert_eq!(e.attributes[1].ty, "type~T~");
    }

    #[test]
    fn word_cardinalities_and_numbers() {
        let d = parse("erDiagram\n  T1 one or zero to one or more T2 : test\n  1 ||--|| 2.5 : x\n  A 1--1 B : y\n").unwrap();
        assert_eq!(d.relationships.len(), 3);
        assert_eq!(d.relationships[0].card_a, Cardinality::ZeroOrOne);
        assert_eq!(d.relationships[0].card_b, Cardinality::OneOrMore);
        assert_eq!(d.entities[2].name, "1");
        assert_eq!(d.entities[3].name, "2.5");
        assert_eq!(d.relationships[2].card_a, Cardinality::OnlyOne);
    }

    #[test]
    fn styles_and_classes() {
        let d = parse(
            "erDiagram\n  c[CUSTOMER]\n  p[PERSON]:::blue\n  classDef blue stroke:lightblue, color: #0000FF\n  style c fill:#f9f\n  class c blue\n",
        )
        .unwrap();
        assert_eq!(d.entities[1].css_classes, "default blue");
        assert_eq!(d.entities[0].css_classes, "default blue");
        assert_eq!(d.entities[0].css_styles, ["fill:#f9f"]);
        assert_eq!(d.classes[0].styles, ["stroke:lightblue", "color:#0000FF"]);
        assert_eq!(d.classes[0].text_styles, ["color:#0000FF"]);
    }

    #[test]
    fn direction() {
        let d = parse("erDiagram\ndirection LR\nA ||--|| B : r\n").unwrap();
        assert_eq!(d.direction, Direction::LeftRight);
    }

    #[test]
    fn multiline_acc_descr_drops_indentation() {
        let d = parse("erDiagram\n  accDescr {\n    multi line\n\n    description\n  }\n  A\n")
            .unwrap();
        assert_eq!(d.acc_descr.as_deref(), Some("multi line\ndescription"));
    }
}
