//! Venn diagram parser: a port of mermaid 11.15's `venn.jison` and of the
//! bookkeeping in `vennDB.ts`.
//!
//! The lexer is jison's: at each position the first rule that matches wins,
//! and keywords are matched in any case. After a line break it is in its
//! `bol` state, where an indented `text` after a `set` or `union` belongs to
//! that set; any other statement ends that (see [`Lexer::next`]).

use super::config;
use crate::ir::{Look, Theme, VennDiagram, VennStyle, VennSubset, VennText};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Newline,
    /// The text after `title` and the blank that follows it.
    Title(String),
    Venn,
    Set,
    Union,
    Text,
    /// The indentation before a `text` that belongs to the last set.
    IndentText,
    Style,
    /// `["…"]` or `[…]`, without the brackets.
    Label(String),
    Numeric(String),
    /// `#hex`, `rgb(…)` or `rgba(…)`.
    Color(String),
    Ident(String),
    /// A quoted string, quotes included.
    Str(String),
    Comma,
    Colon,
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Newline => "a line break".into(),
        Tok::Title(_) => "`title`".into(),
        Tok::Venn => "`venn-beta`".into(),
        Tok::Set => "`set`".into(),
        Tok::Union => "`union`".into(),
        Tok::Text | Tok::IndentText => "`text`".into(),
        Tok::Style => "`style`".into(),
        Tok::Label(l) => format!("the label `[{l}]`"),
        Tok::Numeric(v) | Tok::Color(v) | Tok::Ident(v) | Tok::Str(v) => format!("`{v}`"),
        Tok::Comma => "`,`".into(),
        Tok::Colon => "`:`".into(),
        Tok::Eof => "the end of the input".into(),
    }
}

/// What JavaScript's `\s` and `trim` take for white space.
fn is_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// The length of the keyword `kw` (in any case) at the start of `s`, where a
/// word ends after it.
fn keyword(s: &str, kw: &str) -> Option<usize> {
    let head = s.get(..kw.len())?;
    let boundary = |c: Option<char>| !c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    (head.eq_ignore_ascii_case(kw) && boundary(s[kw.len()..].chars().next())).then_some(kw.len())
}

/// `[+-]?(\d+(\.\d+)?|\.\d+)`
fn number_len(s: &str) -> Option<usize> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let sign = usize::from(s.starts_with(['+', '-']));
    let whole = digits(&s[sign..]);
    let at = sign + whole;
    let fraction = s[at..].strip_prefix('.').map_or(0, digits);
    match (whole, fraction) {
        (0, 0) => None,
        (_, 0) => Some(at),
        (_, f) => Some(at + 1 + f),
    }
}

/// `#[0-9a-f]{3,8}`, `rgba(n, n, n, n)` or `rgb(n, n, n)`.
fn color_len(s: &str) -> Option<usize> {
    if let Some(hex) = s.strip_prefix('#') {
        let n = hex.bytes().take_while(u8::is_ascii_hexdigit).count();
        return (n >= 3).then_some(1 + n.min(8));
    }
    for (name, parts) in [("rgba(", 4), ("rgb(", 3)] {
        if !s
            .get(..name.len())
            .is_some_and(|h| h.eq_ignore_ascii_case(name))
        {
            continue;
        }
        let args = &s[name.len()..];
        let end = args.find(')')?;
        let list: Vec<&str> = args[..end].split(',').collect();
        let number = |p: &&str| {
            let p = p.trim_matches(is_space);
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        };
        return (list.len() == parts && list.iter().all(number)).then_some(name.len() + end + 1);
    }
    None
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    /// At the beginning of a line.
    bol: bool,
    /// `text` lines may still belong to the last set or union.
    indent_mode: bool,
    /// The next `text` is the one [`Tok::IndentText`] announced.
    consume_text: bool,
}

impl Lexer<'_> {
    fn next(&mut self) -> Result<Tok> {
        let line_len = |s: &str| s.find('\n').unwrap_or(s.len());
        loop {
            let s = &self.src[self.pos..];
            let Some(first) = s.chars().next() else {
                return Ok(Tok::Eof);
            };
            // `%%…`, and one character with a `%%…` after it.
            if s.starts_with("%%") && !s.starts_with("%%{") {
                self.pos += line_len(s);
                continue;
            }
            let after = &s[first.len_utf8()..];
            if first != '}' && after.starts_with("%%") {
                self.pos += first.len_utf8() + line_len(after);
                continue;
            }
            let blank = s.len() - s.trim_start_matches([' ', '\t']).len();
            if self.bol {
                if blank > 0 {
                    self.pos += blank;
                    if self.indent_mode && keyword(&s[blank..], "text").is_some() {
                        self.consume_text = true;
                        self.bol = false;
                        return Ok(Tok::IndentText);
                    }
                    continue;
                }
                if !matches!(first, '\n' | '\r') {
                    self.indent_mode = false;
                    self.bol = false;
                }
            }
            if matches!(first, '\n' | '\r') {
                self.pos += s.len() - s.trim_start_matches(['\n', '\r']).len();
                self.bol = true;
                return Ok(Tok::Newline);
            }
            if s.starts_with("%%") {
                self.pos += line_len(s);
                continue;
            }
            if blank > 0 {
                self.pos += blank;
                continue;
            }
            let (tok, len) = lex_token(s).ok_or_else(|| self.error(first))?;
            self.pos += len;
            if tok == Tok::Text && self.consume_text {
                self.consume_text = false;
                continue;
            }
            return Ok(tok);
        }
    }

    fn error(&self, c: char) -> Error {
        let line = self.src[..self.pos].matches('\n').count() + 1;
        Error::Parse(format!("venn: unexpected character `{c}` on line {line}"))
    }
}

/// The token at the start of `s`, which is not blank, and its length.
fn lex_token(s: &str) -> Option<(Tok, usize)> {
    // `title\s[^#\n;]+`
    if s.get(..5).is_some_and(|h| h.eq_ignore_ascii_case("title")) {
        if let Some(c) = s[5..].chars().next().filter(|&c| is_space(c)) {
            let text = &s[5 + c.len_utf8()..];
            let len = text.find(['#', '\n', ';']).unwrap_or(text.len());
            if len > 0 {
                let title = text[..len].to_string();
                return Some((Tok::Title(title), 5 + c.len_utf8() + len));
            }
        }
    }
    for (kw, tok) in [
        ("venn-beta", Tok::Venn),
        ("set", Tok::Set),
        ("union", Tok::Union),
        ("text", Tok::Text),
        ("style", Tok::Style),
    ] {
        if let Some(len) = keyword(s, kw) {
            return Some((tok, len));
        }
    }
    if let Some(inner) = s.strip_prefix("[\"") {
        if let Some(end) = inner.find('"') {
            if inner[end + 1..].starts_with(']') {
                return Some((Tok::Label(inner[..end].to_string()), end + 4));
            }
        }
    }
    if let Some(inner) = s.strip_prefix('[') {
        let end = inner.find([']', '"'])?;
        return (end > 0 && inner[end..].starts_with(']')).then(|| {
            let label = inner[..end].trim_matches(is_space).to_string();
            (Tok::Label(label), end + 2)
        });
    }
    if let Some(len) = number_len(s) {
        return Some((Tok::Numeric(s[..len].to_string()), len));
    }
    if let Some(len) = color_len(s) {
        return Some((Tok::Color(s[..len].to_string()), len));
    }
    if s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        let part = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        let len = s.bytes().take_while(part).count();
        return Some((Tok::Ident(s[..len].to_string()), len));
    }
    if let Some(inner) = s.strip_prefix('"') {
        let len = inner.find('"')? + 2;
        return Some((Tok::Str(s[..len].to_string()), len));
    }
    match s.as_bytes()[0] {
        b',' => Some((Tok::Comma, 1)),
        b':' => Some((Tok::Colon, 1)),
        _ => None,
    }
}

/// `vennDB.ts`'s `normalizeText`: trimmed, and without its quotes.
fn normalize(text: &str) -> String {
    let t = text.trim_matches(is_space);
    t.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(t)
        .to_string()
}

/// The normalized names in JavaScript's default sort order (by UTF-16 units).
fn sorted_names(names: &[String]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|n| normalize(n)).collect();
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    /// The lookahead. Only a line break is ever lexed ahead of the end of a
    /// statement, so a `set` turns [`Lexer::indent_mode`] on in time for the
    /// line after it.
    peeked: Option<Tok>,
    title: Option<String>,
    /// The sets of the last `set` or `union`.
    current: Vec<String>,
    d: VennDiagram,
}

impl Parser<'_> {
    fn peek(&mut self) -> Result<&Tok> {
        if self.peeked.is_none() {
            self.peeked = Some(self.lexer.next()?);
        }
        Ok(self.peeked.as_ref().unwrap_or(&Tok::Eof))
    }

    fn bump(&mut self) -> Result<Tok> {
        match self.peeked.take() {
            Some(t) => Ok(t),
            None => self.lexer.next(),
        }
    }

    fn eat(&mut self, t: &Tok) -> Result<bool> {
        let found = self.peek()? == t;
        if found {
            self.peeked = None;
        }
        Ok(found)
    }

    fn unexpected<T>(&self, expected: &str, found: &Tok) -> Result<T> {
        let line = self.lexer.src[..self.lexer.pos].matches('\n').count() + 1;
        Err(Error::Parse(format!(
            "venn: expected {expected} but found {} (line {line})",
            describe(found)
        )))
    }

    fn document(&mut self) -> Result<()> {
        while self.eat(&Tok::Newline)? {}
        match self.bump()? {
            Tok::Venn => {}
            t => return self.unexpected("`venn-beta`", &t),
        }
        loop {
            match self.bump()? {
                Tok::Eof => return Ok(()),
                Tok::Newline => {}
                Tok::Title(t) => self.title = Some(t),
                Tok::Set => {
                    let names = vec![self.identifier()?];
                    self.subset(names, false)?;
                }
                Tok::Union => {
                    let names = self.identifiers()?;
                    self.subset(names, true)?;
                }
                Tok::Text => {
                    let names = self.identifiers()?;
                    self.text(sorted_names(&names))?;
                }
                Tok::IndentText => self.text(self.current.clone())?,
                Tok::Style => {
                    let names = self.identifiers()?;
                    let entries = self.styles()?;
                    self.d.styles.push(VennStyle {
                        targets: sorted_names(&names),
                        entries,
                    });
                }
                t => return self.unexpected("a statement", &t),
            }
        }
    }

    fn identifier(&mut self) -> Result<String> {
        match self.bump()? {
            Tok::Ident(v) | Tok::Str(v) => Ok(v),
            t => self.unexpected("a name", &t),
        }
    }

    fn identifiers(&mut self) -> Result<Vec<String>> {
        let mut names = vec![self.identifier()?];
        while self.eat(&Tok::Comma)? {
            names.push(self.identifier()?);
        }
        Ok(names)
    }

    fn label(&mut self) -> Result<Option<String>> {
        let Tok::Label(l) = self.peek()? else {
            return Ok(None);
        };
        // An empty label is none at all.
        let label = Some(normalize(l)).filter(|l| !l.is_empty());
        self.peeked = None;
        Ok(label)
    }

    /// The rest of a `set` (one name) or `union`: `[label]? (: size)?`.
    fn subset(&mut self, names: Vec<String>, union: bool) -> Result<()> {
        let label = self.label()?;
        let mut size = 10.0 / (names.len() as f64).powi(2);
        if self.eat(&Tok::Colon)? {
            size = match self.bump()? {
                Tok::Numeric(v) => v.parse().unwrap_or(f64::NAN),
                t => return self.unexpected("a size", &t),
            };
        }
        // The end of the statement: whatever follows it is looked at first.
        self.peek()?;
        let sets = sorted_names(&names);
        if union {
            if names.len() < 2 {
                return Err(Error::Parse(
                    "venn: union requires multiple identifiers".into(),
                ));
            }
            let known = |n: &String| self.d.subsets.iter().any(|s| s.sets == [n.as_str()]);
            let unknown: Vec<String> = names
                .iter()
                .map(|n| normalize(n))
                .filter(|n| !known(n))
                .collect();
            if !unknown.is_empty() {
                return Err(Error::Parse(format!(
                    "venn: unknown set identifier: {}",
                    unknown.join(", ")
                )));
            }
        }
        self.current = sets.clone();
        self.d.subsets.push(VennSubset { sets, size, label });
        self.lexer.indent_mode = true;
        Ok(())
    }

    /// The rest of a `text` statement: `id [label]?`.
    fn text(&mut self, sets: Vec<String>) -> Result<()> {
        let (id, label) = match self.bump()? {
            Tok::Numeric(v) => (v, None),
            Tok::Ident(v) | Tok::Str(v) => (normalize(&v), self.text_label()?),
            t => return self.unexpected("a text", &t),
        };
        self.d.texts.push(VennText {
            sets,
            label: label.unwrap_or_else(|| id.clone()),
            id,
        });
        Ok(())
    }

    /// Like [`Self::label`], but a label of blanks is kept: it is only
    /// dropped when it is empty before it is trimmed.
    fn text_label(&mut self) -> Result<Option<String>> {
        let Tok::Label(l) = self.peek()? else {
            return Ok(None);
        };
        let label = (!l.is_empty()).then(|| normalize(l));
        self.peeked = None;
        Ok(label)
    }

    /// `key: value, key: value, …`
    fn styles(&mut self) -> Result<Vec<(String, String)>> {
        let mut out = Vec::new();
        loop {
            let key = match self.bump()? {
                Tok::Ident(k) => k,
                t => return self.unexpected("a style property", &t),
            };
            match self.bump()? {
                Tok::Colon => {}
                t => return self.unexpected("`:`", &t),
            }
            let value = match self.bump()? {
                Tok::Str(v) => v,
                Tok::Ident(v) | Tok::Numeric(v) | Tok::Color(v) => {
                    // Several tokens are joined with spaces (`4px` is two).
                    let mut value = v;
                    while let Tok::Ident(v) | Tok::Numeric(v) | Tok::Color(v) = self.peek()? {
                        value.push(' ');
                        value.push_str(v);
                        self.peeked = None;
                    }
                    value
                }
                t => return self.unexpected("a style value", &t),
            };
            out.push((key, normalize(&value)));
            if !self.eat(&Tok::Comma)? {
                return Ok(out);
            }
        }
    }
}

/// Parse a venn diagram. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram text
/// with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<VennDiagram> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n").replace('\r', "\n"));
    let entries = config::entries(original);
    let venn = |k: &str| config::get(&entries, &format!("venn.{k}")).map(str::trim);
    let num = |k: &str, default: f64| {
        venn(k)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    };
    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    let look = config::get(&entries, "look").and_then(super::look_from_str);
    let seed = config::get(&entries, "handDrawnSeed").and_then(|v| v.trim().parse().ok());
    let mut p = Parser {
        lexer: Lexer {
            src: &text,
            pos: 0,
            bol: false,
            indent_mode: false,
            consume_text: false,
        },
        peeked: None,
        title: None,
        current: Vec::new(),
        d: VennDiagram {
            theme: theme.unwrap_or(Theme::Default),
            theme_explicit: theme.is_some(),
            theme_variables: config::theme_variables(&entries),
            look: look.unwrap_or(Look::Classic),
            // rough.js draws a random sketch for the seed 0.
            hand_drawn_seed: seed.filter(|&s| s != 0).unwrap_or(1),
            width: num("width", 800.0),
            height: num("height", 450.0),
            padding: num("padding", 8.0),
            use_max_width: venn("useMaxWidth") != Some("false"),
            use_debug_layout: venn("useDebugLayout") == Some("true"),
            ..VennDiagram::default()
        },
    };
    p.document()?;
    let (title, mut d) = (p.title, p.d);
    d.title = title
        .or_else(|| super::frontmatter_title(original))
        .map(|t| super::xychart::sanitize(&t))
        .unwrap_or_default();
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> VennDiagram {
        parse(s, s).unwrap()
    }

    fn fails(s: &str) -> String {
        parse(s, s).unwrap_err().to_string()
    }

    fn sets(d: &VennDiagram) -> Vec<(String, f64, Option<&str>)> {
        d.subsets
            .iter()
            .map(|s| (s.sets.join("|"), s.size, s.label.as_deref()))
            .collect()
    }

    #[test]
    fn reads_sets_and_unions() {
        let d = p("venn-beta\n  set B[\"Beta\"]:20\n  set A\n  UNION B , A[ both ] : .5\n");
        assert_eq!(
            sets(&d),
            [
                ("B".to_string(), 20.0, Some("Beta")),
                ("A".to_string(), 10.0, None),
                ("A|B".to_string(), 0.5, Some("both")),
            ]
        );
        let d = p("venn-beta\nset A set \"b c\"\nset D\nunion A,\"b c\",D");
        assert_eq!(d.subsets[1].sets, ["b c"]);
        assert_eq!(d.subsets[3].size, 10.0 / 9.0);
    }

    #[test]
    fn a_union_names_earlier_sets() {
        assert!(fails("venn-beta\nset A\nunion A,B,C\nset B").contains("identifier: B, C"));
        assert!(fails("venn-beta\nset A\nunion A").contains("multiple identifiers"));
    }

    #[test]
    fn indented_text_belongs_to_the_last_set() {
        let d = p(concat!(
            "venn-beta\n  set A\n    text one\n\n   \n    text two[\"2\"]\n",
            "  set B\n  union B,A\n    text 3\ntext B four\n  text A \"five\"\n"
        ));
        let texts: Vec<_> = d
            .texts
            .iter()
            .map(|t| (t.sets.join("|"), t.id.as_str(), t.label.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                ("A".to_string(), "one", "one"),
                ("A".to_string(), "two", "2"),
                ("A|B".to_string(), "3", "3"),
                ("B".to_string(), "four", "four"),
                ("A".to_string(), "five", "five"),
            ]
        );
        // Still in the set's block, so this `text` takes no set names.
        assert!(parse("", "venn-beta\nset A\n  text A one").is_err());
    }

    #[test]
    fn reads_styles() {
        let d = p(concat!(
            "venn-beta\nset A\n",
            "style B,A fill:#ff0000, stroke : rgb(1, 2,3), stroke-width:4px, color:\" red \"\n"
        ));
        assert_eq!(d.styles[0].targets, ["A", "B"]);
        let entries: Vec<_> = d.styles[0]
            .entries
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            entries,
            [
                ("fill", "#ff0000"),
                ("stroke", "rgb(1, 2,3)"),
                ("stroke-width", "4 px"),
                ("color", " red "),
            ]
        );
    }

    #[test]
    fn skips_comments() {
        let d = p("%% first\nvenn-beta %% header\n  %% line\n  set A %% end\n%%\n    text t\n");
        assert_eq!(d.subsets.len(), 1);
        assert_eq!(d.texts.len(), 1);
        // Mermaid's comment takes the character before it along.
        assert!(parse("venn-beta\nset A%% end", "venn-beta\nset A%% end").is_err());
    }

    #[test]
    fn reads_the_title_and_configuration() {
        let s = "---\ntitle: Front\nconfig:\n  look: handDrawn\n  venn:\n    width: 300\n---\n";
        let d = parse(&format!("{s}venn-beta\nset A"), "venn-beta\nset A").unwrap();
        assert_eq!(
            (d.title.as_str(), d.width, d.height),
            ("Front", 300.0, 450.0)
        );
        assert_eq!(d.look, Look::HandDrawn);
        assert_eq!(p("venn-beta\ntitle My sets\nset A").title, "My sets");
    }

    #[test]
    fn rejects_what_the_grammar_does() {
        for s in [
            "venn\nset A",
            "venn-betas\nset A",
            "venn-beta\nset",
            "venn-beta\nset A:",
            "venn-beta\nset A[",
            "venn-beta\nset A\nstyle A",
            "venn-beta\naccTitle: x\nset A",
            "venn-beta\nset A;",
            "venn-beta\nset é",
        ] {
            assert!(parse(s, s).is_err(), "{s}");
        }
    }
}
