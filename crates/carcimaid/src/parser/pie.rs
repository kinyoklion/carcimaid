//! Pie chart parser: a port of mermaid 11.15's Langium `pie` grammar
//! (`@mermaid-js/parser`) and of `pieDb`'s `addSection` and `setShowData`.
//!
//! The lexer is Chevrotain's as Langium builds it: at each position the
//! first token type that matches wins, the keywords (`pie` and `showData`,
//! each only before whitespace, `%%` or the end) first, then the pie's
//! `NUMBER_PIE` and the common terminals.

use super::config;
use super::treemap::{common, Common};
use crate::ir::{PieChart, PieSection, Theme};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    AccDescr(String),
    AccTitle(String),
    Title(String),
    Pie,
    ShowData,
    Colon,
    Number(f64),
    /// A `STRING`, as Langium's converter reads it.
    Str(String),
    Newline,
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::AccDescr(_) => "accDescr".into(),
        Tok::AccTitle(_) => "accTitle".into(),
        Tok::Title(_) => "title".into(),
        Tok::Pie => "`pie`".into(),
        Tok::ShowData => "`showData`".into(),
        Tok::Colon => "`:`".into(),
        Tok::Number(_) => "a number".into(),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Newline => "a line break".into(),
        Tok::Eof => "the end of the input".into(),
    }
}

/// `NUMBER_PIE`: `FLOAT_PIE | INT_PIE`, that is
/// `/-?[0-9]+\.[0-9]+(?!\.)|-?(0|[1-9][0-9]*)(?!\.)/`, with the regex's
/// backtracking.
fn number_len(s: &str) -> usize {
    let b = s.as_bytes();
    let sign = usize::from(b.first() == Some(&b'-'));
    let digits = |from: usize| {
        b.get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let int = digits(sign);
    if int == 0 {
        return 0;
    }
    // `FLOAT_PIE`: the fraction gives back digits until no `.` follows.
    if b.get(sign + int) == Some(&b'.') {
        let frac = digits(sign + int + 1);
        if frac > 0 {
            if b.get(sign + int + 1 + frac) != Some(&b'.') {
                return sign + int + 1 + frac;
            }
            if frac > 1 {
                return sign + int + frac;
            }
        }
    }
    // `INT_PIE`: `0`, or the longest run of digits that no `.` follows.
    if b[sign] == b'0' {
        return if b.get(sign + 1) == Some(&b'.') {
            0
        } else {
            sign + 1
        };
    }
    if b.get(sign + int) != Some(&b'.') {
        sign + int
    } else if int > 1 {
        sign + int - 1
    } else {
        0
    }
}

/// `STRING`: `/"([^"\\]|\\.)*"|'([^'\\]|\\.)*'/`, converted the way
/// Langium's `convertString` does (the quotes dropped, `\x` escapes read).
pub(super) fn string(s: &str) -> Option<(String, usize)> {
    let q = s.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let mut out = String::new();
    let mut chars = s.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        if c == q {
            return Some((out, i + 1));
        }
        if c == '\\' {
            let (_, e) = chars.next()?;
            if e == '\n' || e == '\r' {
                return None;
            }
            out.push(match e {
                'b' => '\u{8}',
                'f' => '\u{c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'v' => '\u{b}',
                '0' => '\0',
                other => other,
            });
        } else {
            out.push(c);
        }
    }
    None
}

/// A keyword the token builder restricts to `(?:(?=%%)|(?!\S))` after it.
pub(super) fn keyword(s: &str, kw: &str) -> bool {
    s.strip_prefix(kw)
        .is_some_and(|r| r.is_empty() || r.starts_with("%%") || r.starts_with(char::is_whitespace))
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let s = &src[pos..];
        let (tok, len) = lex_one(s).ok_or_else(|| lex_error(src, pos))?;
        if let Some(t) = tok {
            toks.push(t);
        }
        pos += len;
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

/// The token at the start of `s` (`None` for a hidden one) and its length.
fn lex_one(s: &str) -> Option<(Option<Tok>, usize)> {
    let ws = s.len() - s.trim_start_matches([' ', '\t']).len();
    if ws > 0 {
        return Some((None, ws));
    }
    if keyword(s, "pie") {
        return Some((Some(Tok::Pie), 3));
    }
    if keyword(s, "showData") {
        return Some((Some(Tok::ShowData), 8));
    }
    if s.starts_with(':') {
        return Some((Some(Tok::Colon), 1));
    }
    let n = number_len(s);
    if n > 0 {
        return Some((Some(Tok::Number(s[..n].parse().unwrap_or(f64::NAN))), n));
    }
    if let Some((c, len)) = common(s) {
        let t = match c {
            Common::AccDescr(v) => Tok::AccDescr(v),
            Common::AccTitle(v) => Tok::AccTitle(v),
            Common::Title(v) => Tok::Title(v),
        };
        return Some((Some(t), len));
    }
    if let Some((v, len)) = string(s) {
        return Some((Some(Tok::Str(v)), len));
    }
    if s.starts_with('\n') {
        return Some((Some(Tok::Newline), 1));
    }
    if s.starts_with("\r\n") {
        return Some((Some(Tok::Newline), 2));
    }
    if s.starts_with("%%") {
        return Some((None, s.find(['\n', '\r']).unwrap_or(s.len())));
    }
    None
}

fn lex_error(src: &str, pos: usize) -> Error {
    let line = src[..pos].matches('\n').count() + 1;
    let ch = src[pos..].chars().next().unwrap_or(' ');
    Error::Parse(format!("pie: unexpected character `{ch}` on line {line}"))
}

#[derive(Default)]
struct Ast {
    show_data: bool,
    acc_descr: Option<String>,
    acc_title: Option<String>,
    title: Option<String>,
    sections: Vec<(String, f64)>,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.at).unwrap_or(&Tok::Eof)
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.at < self.toks.len() {
            self.at += 1;
        }
        t
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }

    fn err<T>(&self, expected: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "pie: expected {expected} but found {}",
            describe(self.peek())
        )))
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<()> {
        if *self.peek() == Tok::Eof {
            return Ok(());
        }
        if !self.eat(&Tok::Newline) {
            return self.err("a line break");
        }
        while self.eat(&Tok::Newline) {}
        Ok(())
    }

    fn document(&mut self) -> Result<Ast> {
        while self.eat(&Tok::Newline) {}
        if !self.eat(&Tok::Pie) {
            return self.err("`pie`");
        }
        let mut ast = Ast {
            show_data: self.eat(&Tok::ShowData),
            ..Ast::default()
        };
        loop {
            match self.bump() {
                Tok::AccDescr(v) => {
                    ast.acc_descr = Some(v);
                    self.eol()?;
                }
                Tok::AccTitle(v) => {
                    ast.acc_title = Some(v);
                    self.eol()?;
                }
                Tok::Title(v) => {
                    ast.title = Some(v);
                    self.eol()?;
                }
                // `PieSection: label=STRING ":" value=NUMBER_PIE EOL`.
                Tok::Str(label) => {
                    if !self.eat(&Tok::Colon) {
                        return self.err("`:`");
                    }
                    let Tok::Number(value) = self.bump() else {
                        self.at -= 1;
                        return self.err("a number");
                    };
                    ast.sections.push((label, value));
                    self.eol()?;
                }
                Tok::Newline => {}
                Tok::Eof => return Ok(ast),
                _ => {
                    self.at -= 1;
                    return self.err("a statement");
                }
            }
        }
    }
}

/// Parse a pie chart. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram
/// text with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<PieChart> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n").replace('\r', "\n"));
    let toks = lex(&text)?;
    let ast = Parser { toks, at: 0 }.document()?;

    let mut d = PieChart {
        show_data: ast.show_data,
        text_position: 0.75,
        ..PieChart::default()
    };
    // `addSection`: negative values are rejected, and a label keeps the
    // first value it was given.
    for (label, value) in ast.sections {
        if value < 0.0 {
            return Err(Error::Parse(format!(
                "\"{label}\" has invalid value: {}. Negative values are not allowed in pie \
                 charts. All slice values must be >= 0.",
                crate::layout::xychart::js_num(value)
            )));
        }
        if !d.sections.iter().any(|s| s.label == label) {
            d.sections.push(PieSection { label, value });
        }
    }

    let sanitize = super::xychart::sanitize;
    // The frontmatter title is set before the parse; a non-empty `title`
    // statement replaces it.
    d.title = super::frontmatter_title(original)
        .map(|t| sanitize(&t))
        .unwrap_or_default();
    if let Some(t) = ast.title.filter(|t| !t.is_empty()) {
        d.title = sanitize(&t);
    }
    d.acc_title = ast
        .acc_title
        .filter(|t| !t.is_empty())
        .map(|t| sanitize(&t).trim_start().to_string());
    d.acc_descr = ast
        .acc_descr
        .filter(|t| !t.is_empty())
        .map(|t| super::treemap::acc_descr(&t));

    let entries = config::entries(original);
    let pie = |k: &str| config::get(&entries, &format!("pie.{k}")).map(str::trim);
    if let Some(v) = pie("textPosition").and_then(|v| v.parse::<f64>().ok()) {
        d.text_position = v;
    }
    if let Some(v) = pie("useMaxWidth") {
        d.use_max_width = v == "true";
    }
    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    d.theme_explicit = theme.is_some();
    d.theme = theme.unwrap_or(Theme::Default);
    for (k, v) in &entries {
        if let Some(key) = k.strip_prefix("themeVariables.") {
            if key.starts_with("pie") || key.starts_with("cScale") {
                d.theme_overrides.push((key.to_string(), v.clone()));
            }
        }
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Result<PieChart> {
        parse(src, src)
    }

    #[test]
    fn sections_titles_and_show_data() {
        let d = p("pie showData title Pets\n  \"Dogs\": 386\n  'Cats' : 85.5\n  \"Dogs\": 1\n  accTitle: T\n").unwrap();
        assert!(d.show_data);
        assert_eq!(d.title, "Pets");
        assert_eq!(d.acc_title.as_deref(), Some("T"));
        let s: Vec<_> = d
            .sections
            .iter()
            .map(|s| (s.label.as_str(), s.value))
            .collect();
        assert_eq!(s, [("Dogs", 386.0), ("Cats", 85.5)]);
    }

    #[test]
    fn headers() {
        assert!(p("\n\npie").is_ok());
        assert!(p("pie %% c\n\"a\": 1").is_ok());
        assert!(!p("pie\n\"a\": 1").unwrap().show_data);
        assert!(p("pie:\n\"a\": 1").is_err());
        assert!(p("pies\n\"a\": 1").is_err());
        assert!(p("pie showDatax\n\"a\": 1").is_err());
    }

    #[test]
    fn lexes_numbers_like_chevrotain() {
        assert_eq!(number_len("12"), 2);
        assert_eq!(number_len("-1.25"), 5);
        assert_eq!(number_len("1.25."), 3);
        assert_eq!(number_len("12."), 1);
        assert_eq!(number_len("1."), 0);
        assert_eq!(number_len("05"), 1);
        assert_eq!(number_len("0."), 0);
        assert_eq!(number_len("-0"), 2);
        assert_eq!(number_len("-"), 0);
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for src in [
            "pie\n\"a\": -1",
            "pie\n\"a\" 1",
            "pie\n\"a\": 1 \"b\": 2",
            "pie\na: 1",
            "pie\n\"a\": 1.",
        ] {
            assert!(p(src).is_err(), "{src:?} should not parse");
        }
        assert_eq!(p("pie\n\"a\": -0").unwrap().sections[0].value, 0.0);
    }
}
