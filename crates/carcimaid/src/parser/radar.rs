//! Radar chart parser: a port of mermaid 11.15's Langium `radar` grammar
//! (`@mermaid-js/parser`) and of the radar `db`'s `setAxes`, `setCurves` and
//! `setOptions`.
//!
//! The lexer is Chevrotain's as Langium builds it: the hidden whitespace
//! first, then the keywords (longest first; a keyword that an `ID` could also
//! spell gives way to a longer `ID`), then the terminals in grammar order.
//! At each position the first token type that matches wins, so `circle`,
//! `polygon`, `true` and `false` are never names, and `title`, `accTitle`
//! and `accDescr` start their statements anywhere.

use super::config;
use super::treemap::{common, Common};
use crate::ir::{Radar, RadarAxis, RadarConfig, RadarCurve, Theme};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    AccDescr(String),
    AccTitle(String),
    Title(String),
    /// `radar-beta` (only before whitespace, `%%` or the end).
    Header,
    /// `radar-beta:`.
    HeaderColon,
    Axis,
    Curve,
    /// `showLegend`, `ticks`, `max`, `min` or `graticule`.
    OptionName(&'static str),
    Colon,
    Comma,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    /// `circle` (`false`) or `polygon` (`true`).
    Graticule(bool),
    Boolean(bool),
    Number(f64),
    /// A `STRING`, as Langium's converter reads it.
    Str(String),
    Id(String),
    Newline,
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::AccDescr(_) => "accDescr".into(),
        Tok::AccTitle(_) => "accTitle".into(),
        Tok::Title(_) => "title".into(),
        Tok::Header => "`radar-beta`".into(),
        Tok::HeaderColon => "`radar-beta:`".into(),
        Tok::Axis => "`axis`".into(),
        Tok::Curve => "`curve`".into(),
        Tok::OptionName(n) => format!("`{n}`"),
        Tok::Colon => "`:`".into(),
        Tok::Comma => "`,`".into(),
        Tok::LBracket => "`[`".into(),
        Tok::RBracket => "`]`".into(),
        Tok::LBrace => "`{`".into(),
        Tok::RBrace => "`}`".into(),
        Tok::Graticule(p) => if *p { "`polygon`" } else { "`circle`" }.into(),
        Tok::Boolean(b) => format!("`{b}`"),
        Tok::Number(_) => "a number".into(),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Id(s) => format!("`{s}`"),
        Tok::Newline => "a line break".into(),
        Tok::Eof => "the end of the input".into(),
    }
}

/// The keywords that read like an `ID`, longest first.
const WORD_KEYWORDS: [&str; 8] = [
    "radar-beta",
    "showLegend",
    "graticule",
    "ticks",
    "curve",
    "axis",
    "max",
    "min",
];

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `ID`: `/[\w]([-\w]*\w)?/`.
fn id_len(s: &str) -> usize {
    let b = s.as_bytes();
    if !b.first().is_some_and(|&c| is_word(c)) {
        return 0;
    }
    let mut end = 1;
    let mut i = 1;
    while i < b.len() && (is_word(b[i]) || b[i] == b'-') {
        i += 1;
        if is_word(b[i - 1]) {
            end = i;
        }
    }
    end
}

/// `NUMBER`: `/(?:[0-9]+\.[0-9]+(?!\.))|(?:0|[1-9][0-9]*(?!\.))/`, with the
/// regex's backtracking.
fn number_len(s: &str) -> usize {
    let b = s.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int = digits(0);
    if int == 0 {
        return 0;
    }
    if b.get(int) == Some(&b'.') {
        let frac = digits(int + 1);
        if frac > 0 {
            if b.get(int + 1 + frac) != Some(&b'.') {
                return int + 1 + frac;
            }
            if frac > 1 {
                return int + frac;
            }
        }
    }
    if b[0] == b'0' {
        return 1;
    }
    if b.get(int) != Some(&b'.') {
        int
    } else {
        int - 1
    }
}

/// `STRING`: `/"([^"\\]|\\.)*"|'([^'\\]|\\.)*'/`, converted the way
/// Langium's `convertString` does (the quotes dropped, `\x` escapes read).
fn string(s: &str) -> Option<(String, usize)> {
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
    // Keywords.
    if s.starts_with("radar-beta:") {
        return Some((Some(Tok::HeaderColon), 11));
    }
    let id = id_len(s);
    for kw in WORD_KEYWORDS {
        if !s.starts_with(kw) {
            continue;
        }
        if kw == "radar-beta" {
            let rest = &s[kw.len()..];
            if !(rest.is_empty() || rest.starts_with("%%") || rest.starts_with(char::is_whitespace))
            {
                continue;
            }
        }
        if id > kw.len() {
            break; // the longer `ID` wins
        }
        let t = match kw {
            "radar-beta" => Tok::Header,
            "axis" => Tok::Axis,
            "curve" => Tok::Curve,
            "showLegend" => Tok::OptionName("showLegend"),
            "graticule" => Tok::OptionName("graticule"),
            "ticks" => Tok::OptionName("ticks"),
            "max" => Tok::OptionName("max"),
            _ => Tok::OptionName("min"),
        };
        return Some((Some(t), kw.len()));
    }
    let punct = match s.as_bytes()[0] {
        b':' => Some(Tok::Colon),
        b',' => Some(Tok::Comma),
        b'[' => Some(Tok::LBracket),
        b']' => Some(Tok::RBracket),
        b'{' => Some(Tok::LBrace),
        b'}' => Some(Tok::RBrace),
        _ => None,
    };
    if let Some(t) = punct {
        return Some((Some(t), 1));
    }
    // Terminals, in grammar order.
    for (word, tok) in [
        ("circle", Tok::Graticule(false)),
        ("polygon", Tok::Graticule(true)),
        ("true", Tok::Boolean(true)),
        ("false", Tok::Boolean(false)),
    ] {
        if s.starts_with(word) {
            return Some((Some(tok), word.len()));
        }
    }
    if let Some((c, len)) = common(s) {
        let t = match c {
            Common::AccDescr(v) => Tok::AccDescr(v),
            Common::AccTitle(v) => Tok::AccTitle(v),
            Common::Title(v) => Tok::Title(v),
        };
        return Some((Some(t), len));
    }
    let n = number_len(s);
    if n > 0 {
        return Some((Some(Tok::Number(s[..n].parse().unwrap_or(f64::NAN))), n));
    }
    if let Some((v, len)) = string(s) {
        return Some((Some(Tok::Str(v)), len));
    }
    if id > 0 {
        return Some((Some(Tok::Id(s[..id].to_string())), id));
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
    Error::Parse(format!("radar: unexpected character `{ch}` on line {line}"))
}

/// A curve entry: `value`, or `axis value` (with an optional `:`).
struct Entry {
    axis: Option<String>,
    value: f64,
}

struct CurveAst {
    name: String,
    label: Option<String>,
    entries: Vec<Entry>,
}

#[derive(Default)]
struct Ast {
    acc_descr: Option<String>,
    acc_title: Option<String>,
    title: Option<String>,
    axes: Vec<(String, Option<String>)>,
    curves: Vec<CurveAst>,
    /// `(name, value)` in source order.
    options: Vec<(&'static str, Tok)>,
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

    fn skip_newlines(&mut self) {
        while self.eat(&Tok::Newline) {}
    }

    fn err<T>(&self, expected: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "radar: expected {expected} but found {}",
            describe(self.peek())
        )))
    }

    fn expect(&mut self, t: &Tok) -> Result<()> {
        if self.eat(t) {
            Ok(())
        } else {
            self.err(&describe(t))
        }
    }

    fn id(&mut self) -> Result<String> {
        match self.bump() {
            Tok::Id(s) => Ok(s),
            _ => {
                self.at -= 1;
                self.err("a name")
            }
        }
    }

    fn number(&mut self) -> Result<f64> {
        match self.bump() {
            Tok::Number(v) => Ok(v),
            _ => {
                self.at -= 1;
                self.err("a number")
            }
        }
    }

    fn document(&mut self) -> Result<Ast> {
        self.skip_newlines();
        match self.bump() {
            Tok::HeaderColon => {}
            Tok::Header => {
                self.eat(&Tok::Colon);
            }
            _ => {
                self.at -= 1;
                return self.err("`radar-beta`");
            }
        }
        let mut ast = Ast::default();
        loop {
            match self.peek().clone() {
                Tok::AccDescr(v) => {
                    self.bump();
                    ast.acc_descr = Some(v);
                    self.eol()?;
                }
                Tok::AccTitle(v) => {
                    self.bump();
                    ast.acc_title = Some(v);
                    self.eol()?;
                }
                Tok::Title(v) => {
                    self.bump();
                    ast.title = Some(v);
                    self.eol()?;
                }
                Tok::Axis => {
                    self.bump();
                    loop {
                        let name = self.id()?;
                        let label = self.label()?;
                        ast.axes.push((name, label));
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                }
                Tok::Curve => {
                    self.bump();
                    loop {
                        let c = self.curve()?;
                        ast.curves.push(c);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                }
                Tok::OptionName(_) => loop {
                    let o = self.option()?;
                    ast.options.push(o);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                },
                Tok::Newline => {
                    self.bump();
                }
                Tok::Eof => return Ok(ast),
                _ => return self.err("a statement"),
            }
        }
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<()> {
        if *self.peek() == Tok::Eof {
            return Ok(());
        }
        self.expect(&Tok::Newline)?;
        self.skip_newlines();
        Ok(())
    }

    /// `('[' STRING ']')?`.
    fn label(&mut self) -> Result<Option<String>> {
        if !self.eat(&Tok::LBracket) {
            return Ok(None);
        }
        let label = match self.bump() {
            Tok::Str(s) => s,
            _ => {
                self.at -= 1;
                return self.err("a quoted label");
            }
        };
        self.expect(&Tok::RBracket)?;
        Ok(Some(label))
    }

    /// `Curve: name=ID Label? '{' Entries '}'`.
    fn curve(&mut self) -> Result<CurveAst> {
        let name = self.id()?;
        let label = self.label()?;
        self.expect(&Tok::LBrace)?;
        self.skip_newlines();
        let detailed = matches!(self.peek(), Tok::Id(_));
        let mut entries = Vec::new();
        loop {
            let axis = if detailed {
                let a = self.id()?;
                self.eat(&Tok::Colon);
                Some(a)
            } else {
                None
            };
            let value = self.number()?;
            entries.push(Entry { axis, value });
            if !self.eat(&Tok::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.skip_newlines();
        self.expect(&Tok::RBrace)?;
        Ok(CurveAst {
            name,
            label,
            entries,
        })
    }

    fn option(&mut self) -> Result<(&'static str, Tok)> {
        let Tok::OptionName(name) = self.bump() else {
            unreachable!("only called on an option name")
        };
        let ok = matches!(
            (name, self.peek()),
            ("showLegend", Tok::Boolean(_))
                | ("graticule", Tok::Graticule(_))
                | ("ticks" | "max" | "min", Tok::Number(_))
        );
        if !ok {
            return self.err(match name {
                "showLegend" => "`true` or `false`",
                "graticule" => "`circle` or `polygon`",
                _ => "a number",
            });
        }
        Ok((name, self.bump()))
    }
}

/// Parse a radar chart. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram
/// text with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<Radar> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n").replace('\r', "\n"));
    let toks = lex(&text)?;
    let ast = Parser { toks, at: 0 }.document()?;

    let mut d = Radar {
        show_legend: true,
        ticks: 5.0,
        ..Radar::default()
    };
    d.axes = ast
        .axes
        .into_iter()
        .map(|(name, label)| RadarAxis {
            label: label.unwrap_or_else(|| name.clone()),
            name,
        })
        .collect();
    for c in ast.curves {
        // `computeCurveEntries`: entries naming their axes are put in the
        // axes' order.
        let entries = if c.entries[0].axis.is_none() {
            c.entries.iter().map(|e| e.value).collect()
        } else {
            if d.axes.is_empty() {
                return Err(Error::Parse(
                    "radar: Axes must be populated before curves for reference entries".into(),
                ));
            }
            let mut v = Vec::with_capacity(d.axes.len());
            for axis in &d.axes {
                match c
                    .entries
                    .iter()
                    .find(|e| e.axis.as_deref() == Some(axis.name.as_str()))
                {
                    Some(e) => v.push(e.value),
                    None => {
                        return Err(Error::Parse(format!(
                            "radar: Missing entry for axis {}",
                            axis.label
                        )))
                    }
                }
            }
            v
        };
        d.curves.push(RadarCurve {
            label: c.label.unwrap_or_else(|| c.name.clone()),
            name: c.name,
            entries,
        });
    }
    // `setOptions`: the last setting of each option wins.
    for (name, value) in ast.options {
        match (name, value) {
            ("showLegend", Tok::Boolean(b)) => d.show_legend = b,
            ("graticule", Tok::Graticule(p)) => d.polygon = p,
            ("ticks", Tok::Number(v)) => d.ticks = v,
            ("max", Tok::Number(v)) => d.max = Some(v),
            ("min", Tok::Number(v)) => d.min = v,
            _ => {}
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
    d.config = read_config(&entries);
    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    d.theme_explicit = theme.is_some();
    d.theme = theme.unwrap_or(Theme::Default);
    for (k, v) in &entries {
        if let Some(key) = k.strip_prefix("themeVariables.") {
            let wanted = matches!(key, "titleColor" | "fontSize" | "lineColor")
                || key.starts_with("radar.")
                || key
                    .strip_prefix("cScale")
                    .is_some_and(|n| n.parse::<u8>().is_ok_and(|n| n < 12));
            if wanted {
                d.theme_overrides.push((key.to_string(), v.clone()));
            }
        }
    }
    Ok(d)
}

/// `config.radar` (frontmatter or init directive) over mermaid's defaults.
fn read_config(e: &[(String, String)]) -> RadarConfig {
    let mut c = RadarConfig::default();
    let get = |k: &str| config::get(e, &format!("radar.{k}")).map(str::trim);
    let num = |k: &str, slot: &mut f64| {
        if let Some(v) = get(k).and_then(|v| v.parse::<f64>().ok()) {
            *slot = v;
        }
    };
    num("width", &mut c.width);
    num("height", &mut c.height);
    num("marginTop", &mut c.margin_top);
    num("marginRight", &mut c.margin_right);
    num("marginBottom", &mut c.margin_bottom);
    num("marginLeft", &mut c.margin_left);
    num("axisScaleFactor", &mut c.axis_scale_factor);
    num("axisLabelFactor", &mut c.axis_label_factor);
    num("curveTension", &mut c.curve_tension);
    if let Some(v) = get("useMaxWidth") {
        c.use_max_width = v == "true";
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Result<Radar> {
        parse(src, src)
    }

    #[test]
    fn axes_curves_and_options() {
        let r = p("radar-beta\n  title T\n  axis A, B[\"Bee\"]\n  axis C\n  curve x{1, 2.5, 3}, y[\"Why\"]{\n C: 3, A 1,\n\n B 2\n }\n  showLegend false, ticks 3\n  max 8\n  min 1\n  graticule polygon\n").unwrap();
        assert_eq!(r.title, "T");
        let labels: Vec<_> = r.axes.iter().map(|a| a.label.as_str()).collect();
        assert_eq!(labels, ["A", "Bee", "C"]);
        assert_eq!(r.curves[0].entries, [1.0, 2.5, 3.0]);
        assert_eq!(r.curves[1].label, "Why");
        assert_eq!(r.curves[1].entries, [1.0, 2.0, 3.0]);
        assert!(!r.show_legend);
        assert_eq!((r.ticks, r.max, r.min), (3.0, Some(8.0), 1.0));
        assert!(r.polygon);
    }

    #[test]
    fn headers_and_strings() {
        assert!(p("radar-beta:\naxis A").is_ok());
        assert!(p("radar-beta :\naxis A").is_ok());
        assert!(p("radar-beta %% c\naxis A").is_ok());
        let r = p("radar-beta\naxis A[\"say \\\"hi\\\"\"], B['it\\'s']").unwrap();
        assert_eq!(r.axes[0].label, "say \"hi\"");
        assert_eq!(r.axes[1].label, "it's");
    }

    #[test]
    fn lexes_like_chevrotain() {
        assert_eq!(number_len("12"), 2);
        assert_eq!(number_len("1.25"), 4);
        assert_eq!(number_len("1.25."), 3);
        assert_eq!(number_len("12."), 1);
        assert_eq!(number_len("05"), 1);
        assert_eq!(id_len("a-b-"), 3);
        assert_eq!(id_len("-a"), 0);
        // A keyword an `ID` continues is a name.
        assert!(p("radar-beta\naxis axis1, maxi").is_ok());
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for src in [
            "radar-betax\naxis A",
            "radar-beta\naxis A\ncurve c{1, A 2}",
            "radar-beta\ncurve c{A 1}",
            "radar-beta\naxis A, B\ncurve c{A 1}",
            "radar-beta\naxis A\ncurve c{-1}",
            "radar-beta\naxis A\ncurve c{1,}",
            "radar-beta\nticks many",
        ] {
            assert!(p(src).is_err(), "{src:?} should not parse");
        }
    }
}
