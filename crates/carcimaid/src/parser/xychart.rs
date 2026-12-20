//! Parser for mermaid xycharts (`xychart` / `xychart-beta`).
//!
//! A hand-written port of mermaid 11's `xychart.jison` lexer and grammar,
//! with the bookkeeping `xychartDb` does as statements are reduced: axis
//! titles, categories and ranges, and the plots, whose x values come from the
//! x axis as it stands when the plot is read (a plot with no x axis yet
//! widens an automatic `1 --> n` range, and one with no y axis widens the y
//! range to its values).
//!
//! The lexer follows jison's semantics: rules are tried in order and the
//! first one that matches wins (not the longest), the whole lexer is
//! case-insensitive, the `string` / `acc_*` start conditions are exclusive
//! while `axis_data` / `axis_band_data` / `data` / `data_inner` are
//! inclusive, and a rule whose pattern ends in a word character only matches
//! at a word boundary (jison appends `\b` to it). mermaid's backtick
//! markdown-string rule is malformed in the grammar and never matches, so
//! markdown strings are not supported (as in mermaid).

use super::config;
use crate::ir::{XyAxisConfig, XyAxisData, XyChart, XyChartConfig, XyPlot, XyX};
use crate::{Error, Result};

/// Parse an xychart. `source` is the full text (frontmatter and directives
/// included, for the configuration); `body` is the diagram after the
/// frontmatter.
pub fn parse(source: &str, body: &str) -> Result<XyChart> {
    let entries = config::entries(source);
    let mut chart = XyChart {
        config: read_config(&entries),
        // `getChartDefaultData`: an empty band x axis and an empty linear y
        // axis.
        y_axis: XyAxisData::Linear {
            title: String::new(),
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        },
        // A frontmatter `title:` is the diagram title until a `title`
        // statement replaces it.
        title: super::frontmatter_title(source)
            .map(|t| sanitize(&t))
            .unwrap_or_default(),
        ..XyChart::default()
    };
    if let Some(th) = config::get(&entries, "theme").and_then(super::theme_from_str) {
        chart.theme = th;
    }
    for (k, v) in &entries {
        if let Some(key) = k.strip_prefix("themeVariables.xyChart.") {
            chart.theme_overrides.push((key.to_string(), v.clone()));
        }
    }
    let body = preprocess(body);
    let toks = Lexer::new(&body).tokens()?;
    let mut p = Parser {
        toks,
        pos: 0,
        db: Db {
            chart,
            has_set_x: false,
            has_set_y: false,
        },
    };
    p.start()?;
    let chart = p.db.chart;
    if chart.plots.is_empty() {
        return Err(Error::Parse(
            "xychart: no plot to render, please provide a plot with some data".into(),
        ));
    }
    Ok(chart)
}

/// `config.xyChart` (frontmatter or init directive) over mermaid's defaults.
fn read_config(e: &[(String, String)]) -> XyChartConfig {
    let mut c = XyChartConfig::default();
    let num = |key: &str, slot: &mut f64| {
        if let Some(v) = config::get(e, &format!("xyChart.{key}")).and_then(js_number) {
            *slot = v;
        }
    };
    let flag = |key: &str, slot: &mut bool| match config::get(e, &format!("xyChart.{key}")) {
        Some("true") => *slot = true,
        Some("false") => *slot = false,
        _ => {}
    };
    num("width", &mut c.width);
    num("height", &mut c.height);
    num("titleFontSize", &mut c.title_font_size);
    num("titlePadding", &mut c.title_padding);
    num(
        "plotReservedSpacePercent",
        &mut c.plot_reserved_space_percent,
    );
    flag("showTitle", &mut c.show_title);
    flag("showDataLabel", &mut c.show_data_label);
    flag(
        "showDataLabelOutsideBar",
        &mut c.show_data_label_outside_bar,
    );
    if let Some(o) = config::get(e, "xyChart.chartOrientation") {
        c.horizontal = o == "horizontal";
    }
    for (name, axis) in [("xAxis", &mut c.x_axis), ("yAxis", &mut c.y_axis)] {
        let a: &mut XyAxisConfig = axis;
        let key = |k: &str| format!("xyChart.{name}.{k}");
        let n = |k: &str, slot: &mut f64| {
            if let Some(v) = config::get(e, &key(k)).and_then(js_number) {
                *slot = v;
            }
        };
        n("labelFontSize", &mut a.label_font_size);
        n("labelPadding", &mut a.label_padding);
        n("titleFontSize", &mut a.title_font_size);
        n("titlePadding", &mut a.title_padding);
        n("tickLength", &mut a.tick_length);
        n("tickWidth", &mut a.tick_width);
        n("axisLineWidth", &mut a.axis_line_width);
        let f = |k: &str, slot: &mut bool| match config::get(e, &key(k)) {
            Some("true") => *slot = true,
            Some("false") => *slot = false,
            _ => {}
        };
        f("showLabel", &mut a.show_label);
        f("showTitle", &mut a.show_title);
        f("showTick", &mut a.show_tick);
        f("showAxisLine", &mut a.show_axis_line);
    }
    c
}

/// JavaScript's `Number(s)` for the plain decimal spellings the grammar and
/// configs use.
fn js_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse().ok()
}

/// mermaid's `sanitizeText`, which runs text through DOMPurify. Text without
/// a `<` comes back as written; otherwise DOMPurify returns the serialised
/// HTML: character references are decoded and `&`, `<`, `>`
/// and no-break spaces in text written back as references. Tags are kept as
/// written (DOMPurify would also normalise them, closing unclosed ones).
pub(crate) fn sanitize(text: &str) -> String {
    sanitize_with(text, crate::text::decode_html_entities)
}

/// [`sanitize`], decoding character references with `decode`.
pub(crate) fn sanitize_with(text: &str, decode: fn(&str) -> String) -> String {
    // DOMPurify hands back text without a `<` untouched.
    if !text.contains('<') {
        return text.to_string();
    }
    let escape = |t: &str| {
        decode(t)
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\u{a0}', "&nbsp;")
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let tag_len = rest[i + 1..]
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
            .then(|| rest[i..].find('>'))
            .flatten();
        match tag_len {
            Some(n) => {
                out.push_str(&escape(&rest[..i]));
                out.push_str(&rest[i..=i + n]);
                rest = &rest[i + n + 1..];
            }
            None => {
                out.push_str(&escape(&rest[..=i]));
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(&escape(rest));
    out
}

/// mermaid's preprocessing: `%%{ … }%%` directives and whole `%%` comment
/// lines are removed.
pub(crate) fn preprocess(source: &str) -> String {
    let mut s = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(i) = rest.find("%%{") {
        s.push_str(&rest[..i]);
        match rest[i..].find("}%%") {
            Some(j) => rest = &rest[i + j + 3..],
            None => rest = "",
        }
    }
    s.push_str(rest);
    let mut out = String::with_capacity(s.len());
    for line in s.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("%%") && !t.starts_with("%%{") && t.trim_end().len() > 2 {
            continue;
        }
        out.push_str(line);
    }
    out.trim_start().replace("\r\n", "\n")
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Newline,
    Semi,
    Eof,
    Title,
    AccTitle(String),
    AccDescr(String),
    AccDescrMultiline(String),
    XyChart,
    Orientation(String),
    XAxis,
    YAxis,
    SqStart,
    SqEnd,
    Arrow,
    Line,
    Bar,
    Number(String),
    Str(String),
    /// An `alphaNumToken` (`ALPHA`, `NUM`, `+`, `=`, `*`, `#`, `_`, `.`,
    /// `&`, `-`), with its text.
    AlphaNum(String),
    Colon,
    Comma,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cond {
    Initial,
    AxisData,
    AxisBandData,
    Data,
    DataInner,
    Str,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    stack: Vec<Cond>,
    done: bool,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A case-insensitive literal that ends at a word boundary when it ends in a
/// word character.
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

/// JavaScript's `\s`.
fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn span(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.find(|c| !f(c)).unwrap_or(s.len())
}

/// `[+-]?(?:\d+(?:\.\d+)?|\.\d+)`
fn number(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i = 1;
    }
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let d = digits(i);
    if d > 0 {
        i += d;
        if b.get(i) == Some(&b'.') {
            let f = digits(i + 1);
            if f > 0 {
                i += 1 + f;
            }
        }
        return Some(i);
    }
    if b.get(i) == Some(&b'.') {
        let f = digits(i + 1);
        if f > 0 {
            return Some(i + 1 + f);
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
            done: false,
        }
    }

    fn cond(&self) -> Cond {
        *self.stack.last().unwrap_or(&Cond::Initial)
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    fn tokens(mut self) -> Result<Vec<Tok>> {
        let mut out = Vec::new();
        while let Some(t) = self.next_token()? {
            out.push(t);
        }
        Ok(out)
    }

    /// The next token; `None` once the input is exhausted (after `EOF`).
    fn next_token(&mut self) -> Result<Option<Tok>> {
        loop {
            if self.done {
                return Ok(None);
            }
            let s = &self.src[self.pos..];
            if s.is_empty() {
                self.done = true;
            }
            let (n, tok) = match self.cond() {
                Cond::Str => {
                    if s.starts_with('"') {
                        self.pop();
                        (1, None)
                    } else {
                        let n = s.find('"').unwrap_or(s.len());
                        if n == 0 {
                            // `[^"]*` matches empty at the end of the input.
                            self.done = true;
                            return Ok(Some(Tok::Eof));
                        }
                        (n, Some(Tok::Str(s[..n].to_string())))
                    }
                }
                Cond::AccTitle | Cond::AccDescr => {
                    let n = s.find('\n').unwrap_or(s.len());
                    let v = s[..n].to_string();
                    let t = if self.cond() == Cond::AccTitle {
                        Tok::AccTitle(v)
                    } else {
                        Tok::AccDescr(v)
                    };
                    self.pop();
                    (n, Some(t))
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
                c => match self.inclusive(c, s) {
                    Some(r) => r,
                    None => {
                        let line = s.lines().next().unwrap_or("");
                        return Err(Error::Parse(format!("xychart: unrecognised text `{line}`")));
                    }
                },
            };
            self.pos += n;
            if let Some(t) = tok {
                if t == Tok::Eof {
                    self.done = true;
                }
                return Ok(Some(t));
            }
            if n == 0 && !self.done {
                // A zero-length skip would loop forever; jison would too.
                return Err(Error::Parse("xychart: lexer made no progress".into()));
            }
        }
    }

    /// The rules of `INITIAL` and the inclusive start conditions, in order.
    fn inclusive(&mut self, c: Cond, s: &str) -> Option<(usize, Option<Tok>)> {
        let line_rest = |from: usize| from + s[from..].find('\n').unwrap_or(s.len() - from);
        // 0: %%(?!\{)[^\n]*
        if s.starts_with("%%") && !s[2..].starts_with('{') {
            return Some((line_rest(0), None));
        }
        // 1: [^\}]%%[^\n]*
        if let Some(ch) = s.chars().next() {
            let l = ch.len_utf8();
            if ch != '}' && s[l..].starts_with("%%") {
                return Some((line_rest(l + 2), None));
            }
        }
        // 2 / 3: (\r?\n) in axis_data / data pops.
        if matches!(c, Cond::AxisData | Cond::Data) {
            let n = if s.starts_with("\r\n") {
                2
            } else if s.starts_with('\n') {
                1
            } else {
                0
            };
            if n > 0 {
                self.pop();
                return Some((n, Some(Tok::Newline)));
            }
        }
        // 4: [\n\r]+
        let n = span(s, |ch| ch == '\n' || ch == '\r');
        if n > 0 {
            return Some((n, Some(Tok::Newline)));
        }
        // 5: %%[^\n]*
        if s.starts_with("%%") {
            return Some((line_rest(0), None));
        }
        // 6: title
        if let Some(n) = lit(s, "title") {
            return Some((n, Some(Tok::Title)));
        }
        // 7, 9, 11: accTitle / accDescr
        if let Some(n) = lit(s, "accTitle") {
            let a = n + span(&s[n..], is_js_space);
            if s[a..].starts_with(':') {
                self.stack.push(Cond::AccTitle);
                return Some((a + 1 + span(&s[a + 1..], is_js_space), None));
            }
        }
        if let Some(n) = lit(s, "accDescr") {
            let a = n + span(&s[n..], is_js_space);
            if s[a..].starts_with(':') {
                self.stack.push(Cond::AccDescr);
                return Some((a + 1 + span(&s[a + 1..], is_js_space), None));
            }
            if s[a..].starts_with('{') {
                self.stack.push(Cond::AccDescrMultiline);
                return Some((a + 1 + span(&s[a + 1..], is_js_space), None));
            }
        }
        // 14, 15: xychart-beta / xychart
        if let Some(n) = lit(s, "xychart-beta").or_else(|| lit(s, "xychart")) {
            return Some((n, Some(Tok::XyChart)));
        }
        // 16: (?:vertical|horizontal) — no word boundary.
        for o in ["vertical", "horizontal"] {
            if s.len() >= o.len()
                && s.is_char_boundary(o.len())
                && s[..o.len()].eq_ignore_ascii_case(o)
            {
                return Some((o.len(), Some(Tok::Orientation(o.to_string()))));
            }
        }
        // 17, 18: x-axis / y-axis
        if let Some(n) = lit(s, "x-axis") {
            self.stack.push(Cond::AxisData);
            return Some((n, Some(Tok::XAxis)));
        }
        if let Some(n) = lit(s, "y-axis") {
            self.stack.push(Cond::AxisData);
            return Some((n, Some(Tok::YAxis)));
        }
        if c == Cond::AxisData {
            // 19: <axis_data>"["
            if s.starts_with('[') {
                self.stack.push(Cond::AxisBandData);
                return Some((1, Some(Tok::SqStart)));
            }
            // 20: <axis_data>"-->"
            if s.starts_with("-->") {
                return Some((3, Some(Tok::Arrow)));
            }
        }
        // 21, 22: line / bar
        if let Some(n) = lit(s, "line") {
            self.stack.push(Cond::Data);
            return Some((n, Some(Tok::Line)));
        }
        if let Some(n) = lit(s, "bar") {
            self.stack.push(Cond::Data);
            return Some((n, Some(Tok::Bar)));
        }
        // 23: <data>"["
        if c == Cond::Data && s.starts_with('[') {
            self.stack.push(Cond::DataInner);
            return Some((1, Some(Tok::SqStart)));
        }
        // 24: <axis_data,data_inner> number
        if matches!(c, Cond::AxisData | Cond::DataInner) {
            if let Some(n) = number(s) {
                return Some((n, Some(Tok::Number(s[..n].to_string()))));
            }
        }
        // 25: <data_inner,axis_band_data>"]"
        if matches!(c, Cond::DataInner | Cond::AxisBandData) && s.starts_with(']') {
            self.pop();
            return Some((1, Some(Tok::SqEnd)));
        }
        // 27: ["]
        if s.starts_with('"') {
            self.stack.push(Cond::Str);
            return Some((1, None));
        }
        // 30, 31
        if s.starts_with('[') {
            return Some((1, Some(Tok::SqStart)));
        }
        if s.starts_with(']') {
            return Some((1, Some(Tok::SqEnd)));
        }
        // 32: [A-Za-z]+
        let n = span(s, |ch| ch.is_ascii_alphabetic());
        if n > 0 {
            return Some((n, Some(Tok::AlphaNum(s[..n].to_string()))));
        }
        let first = s.chars().next();
        match first {
            Some(':') => return Some((1, Some(Tok::Colon))),
            Some(',') => return Some((1, Some(Tok::Comma))),
            Some(ch @ ('+' | '=' | '*' | '#' | '_' | '.' | '&' | '-')) => {
                return Some((1, Some(Tok::AlphaNum(ch.to_string()))));
            }
            _ => {}
        }
        // 43: [0-9]+
        let n = span(s, |ch| ch.is_ascii_digit());
        if n > 0 {
            return Some((n, Some(Tok::AlphaNum(s[..n].to_string()))));
        }
        // 44: \s+
        let n = span(s, is_js_space);
        if n > 0 {
            return Some((n, None));
        }
        // 45: ;
        if s.starts_with(';') {
            return Some((1, Some(Tok::Semi)));
        }
        // 46: $
        if s.is_empty() {
            return Some((0, Some(Tok::Eof)));
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Grammar
// ---------------------------------------------------------------------------

/// `xychartDb`'s state while statements are reduced.
struct Db {
    chart: XyChart,
    has_set_x: bool,
    has_set_y: bool,
}

impl Db {
    fn set_x_range(&mut self, min: f64, max: f64) {
        let title = self.chart.x_axis.title().to_string();
        self.chart.x_axis = XyAxisData::Linear { title, min, max };
        self.has_set_x = true;
    }

    fn set_y_range(&mut self, min: f64, max: f64) {
        let title = self.chart.y_axis.title().to_string();
        self.chart.y_axis = XyAxisData::Linear { title, min, max };
        self.has_set_y = true;
    }

    /// `setYAxisRangeFromPlotData`: widens the y range without marking the
    /// axis as set.
    fn widen_y(&mut self, data: &[f64]) {
        let min = data.iter().copied().fold(f64::INFINITY, js_min);
        let max = data.iter().copied().fold(f64::NEG_INFINITY, js_max);
        let (pmin, pmax) = match self.chart.y_axis {
            XyAxisData::Linear { min, max, .. } => (min, max),
            XyAxisData::Band { .. } => (f64::INFINITY, f64::NEG_INFINITY),
        };
        let title = self.chart.y_axis.title().to_string();
        self.chart.y_axis = XyAxisData::Linear {
            title,
            min: js_min(pmin, min),
            max: js_max(pmax, max),
        };
    }

    /// `transformDataWithoutCategory`.
    fn transform(&mut self, data: &[f64]) -> Vec<(XyX, f64)> {
        if data.is_empty() {
            return Vec::new();
        }
        if !self.has_set_x {
            let (pmin, pmax) = match self.chart.x_axis {
                XyAxisData::Linear { min, max, .. } => (min, max),
                XyAxisData::Band { .. } => (f64::INFINITY, f64::NEG_INFINITY),
            };
            self.set_x_range(js_min(pmin, 1.0), js_max(pmax, data.len() as f64));
        }
        if !self.has_set_y {
            self.widen_y(data);
        }
        let y = |i: usize| data.get(i).copied().unwrap_or(f64::NAN);
        match &self.chart.x_axis {
            XyAxisData::Band { categories, .. } => categories
                .iter()
                .enumerate()
                .map(|(i, c)| (XyX::Category(c.clone()), y(i)))
                .collect(),
            XyAxisData::Linear { min, max, .. } => {
                let step = (max - min) / (data.len() as f64 - 1.0);
                let mut out = Vec::new();
                let mut i = *min;
                while i <= *max {
                    out.push((XyX::Number(i), y(out.len())));
                    i += step;
                    if out.len() > 100_000 {
                        break;
                    }
                }
                out
            }
        }
    }

    fn add_plot(&mut self, bar: bool, data: &[f64]) {
        let data = self.transform(data);
        self.chart.plots.push(XyPlot { bar, data });
    }
}

/// `Math.min` of two numbers (NaN-propagating).
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    db: Db,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn err<T>(&self, what: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "xychart: expected {what}, found {:?}",
            self.peek()
        )))
    }

    fn is_eol(t: Option<&Tok>) -> bool {
        matches!(t, Some(Tok::Newline | Tok::Semi | Tok::Eof))
    }

    /// `start: eol start | XYCHART chartConfig start | XYCHART start | document`
    fn start(&mut self) -> Result<()> {
        loop {
            match self.peek() {
                t if Self::is_eol(t) => {
                    self.pos += 1;
                }
                Some(Tok::XyChart) => {
                    self.pos += 1;
                    if let Some(Tok::Orientation(o)) = self.peek() {
                        self.db.chart.config.horizontal = o.eq_ignore_ascii_case("horizontal");
                        self.pos += 1;
                    }
                }
                _ => break,
            }
        }
        // document: a sequence of statements, each optionally followed by eols.
        while self.peek().is_some() {
            self.statement()?;
            while Self::is_eol(self.peek()) {
                self.pos += 1;
            }
        }
        Ok(())
    }

    fn statement(&mut self) -> Result<()> {
        match self.bump() {
            Some(Tok::Title) => {
                let t = self.text()?;
                self.db.chart.title = sanitize(t.trim());
            }
            Some(Tok::XAxis) => {
                let had_text = self.at_text();
                let title = if had_text {
                    self.text()?
                } else {
                    String::new()
                };
                match self.peek() {
                    Some(Tok::SqStart) => {
                        let cats = self.band_data()?;
                        let title = self.db.chart.x_axis.title().to_string();
                        self.db.chart.x_axis = XyAxisData::Band {
                            title,
                            categories: cats.iter().map(|c| sanitize(c.trim())).collect(),
                        };
                        self.db.has_set_x = true;
                    }
                    Some(Tok::Number(_)) => {
                        let (a, b) = self.range()?;
                        self.db.set_x_range(a, b);
                    }
                    _ if had_text => {}
                    _ => return self.err("x-axis data"),
                }
                self.db.chart.x_axis.set_title(sanitize(title.trim()));
            }
            Some(Tok::YAxis) => {
                let had_text = self.at_text();
                let title = if had_text {
                    self.text()?
                } else {
                    String::new()
                };
                if let Some(Tok::Number(_)) = self.peek() {
                    let (a, b) = self.range()?;
                    self.db.set_y_range(a, b);
                } else if !had_text {
                    return self.err("y-axis data");
                }
                self.db.chart.y_axis.set_title(sanitize(title.trim()));
            }
            Some(t @ (Tok::Line | Tok::Bar)) => {
                if self.at_text() {
                    self.text()?;
                }
                let data = self.plot_data()?;
                self.db.add_plot(t == Tok::Bar, &data);
            }
            Some(Tok::AccTitle(v)) => {
                self.db.chart.acc_title = Some(sanitize(v.trim()).trim_start().to_string())
            }
            Some(Tok::AccDescr(v)) | Some(Tok::AccDescrMultiline(v)) => {
                // `setAccDescription` drops the indentation of continued lines.
                let d = sanitize(v.trim());
                let mut out = String::with_capacity(d.len());
                let mut chars = d.chars().peekable();
                while let Some(c) = chars.next() {
                    out.push(c);
                    if c == '\n' {
                        while chars.peek().is_some_and(|c| c.is_whitespace()) {
                            chars.next();
                        }
                    }
                }
                self.db.chart.acc_descr = Some(out)
            }
            _ => {
                self.pos -= 1;
                return self.err("a statement");
            }
        }
        Ok(())
    }

    fn at_text(&self) -> bool {
        matches!(self.peek(), Some(Tok::Str(_) | Tok::AlphaNum(_)))
    }

    /// `text: alphaNum | STR`
    fn text(&mut self) -> Result<String> {
        match self.peek() {
            Some(Tok::Str(s)) => {
                let s = s.clone();
                self.pos += 1;
                Ok(s)
            }
            Some(Tok::AlphaNum(_)) => {
                let mut out = String::new();
                while let Some(Tok::AlphaNum(s)) = self.peek() {
                    out.push_str(s);
                    self.pos += 1;
                }
                Ok(out)
            }
            _ => self.err("text"),
        }
    }

    /// `bandData: [ text (, text)* ]`
    fn band_data(&mut self) -> Result<Vec<String>> {
        self.expect_sq_start()?;
        let mut out = vec![self.text()?];
        while let Some(Tok::Comma) = self.peek() {
            self.pos += 1;
            out.push(self.text()?);
        }
        match self.bump() {
            Some(Tok::SqEnd) => Ok(out),
            _ => {
                self.pos -= 1;
                self.err("`]`")
            }
        }
    }

    /// `NUMBER --> NUMBER`
    fn range(&mut self) -> Result<(f64, f64)> {
        let a = self.number()?;
        match self.bump() {
            Some(Tok::Arrow) => {}
            _ => {
                self.pos -= 1;
                return self.err("`-->`");
            }
        }
        let b = self.number()?;
        Ok((a, b))
    }

    fn number(&mut self) -> Result<f64> {
        match self.peek() {
            Some(Tok::Number(n)) => {
                let v = js_number(n).unwrap_or(f64::NAN);
                self.pos += 1;
                Ok(v)
            }
            _ => self.err("a number"),
        }
    }

    fn expect_sq_start(&mut self) -> Result<()> {
        match self.bump() {
            Some(Tok::SqStart) => Ok(()),
            _ => {
                self.pos -= 1;
                self.err("`[`")
            }
        }
    }

    /// `plotData: [ NUMBER (, NUMBER)* ]`
    fn plot_data(&mut self) -> Result<Vec<f64>> {
        self.expect_sq_start()?;
        let mut out = vec![self.number()?];
        while let Some(Tok::Comma) = self.peek() {
            self.pos += 1;
            out.push(self.number()?);
        }
        match self.bump() {
            Some(Tok::SqEnd) => Ok(out),
            _ => {
                self.pos -= 1;
                self.err("`]`")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> XyChart {
        parse(src, src).unwrap()
    }

    #[test]
    fn parses_axes_and_plots() {
        let c = p("xychart\n  title \"Sales\"\n  x-axis Months [jan, \"feb x\", mar]\n  y-axis \"Revenue\" 4000 --> 11000\n  bar [5000, 6000, 7500]\n  line [+1.3, .6, -.34]\n");
        assert_eq!(c.title, "Sales");
        assert_eq!(
            c.x_axis,
            XyAxisData::Band {
                title: "Months".into(),
                categories: vec!["jan".into(), "feb x".into(), "mar".into()],
            }
        );
        assert_eq!(
            c.y_axis,
            XyAxisData::Linear {
                title: "Revenue".into(),
                min: 4000.0,
                max: 11000.0,
            }
        );
        assert_eq!(c.plots.len(), 2);
        assert!(c.plots[0].bar);
        assert_eq!(c.plots[1].data[2], (XyX::Category("mar".into()), -0.34));
    }

    #[test]
    fn plots_without_axes_get_automatic_ranges() {
        let c = p("xychart-beta horizontal\n  line [10, 30, 20]\n");
        assert!(c.config.horizontal);
        assert_eq!(
            c.x_axis,
            XyAxisData::Linear {
                title: String::new(),
                min: 1.0,
                max: 3.0,
            }
        );
        assert_eq!(
            c.y_axis,
            XyAxisData::Linear {
                title: String::new(),
                min: 10.0,
                max: 30.0,
            }
        );
        assert_eq!(c.plots[0].data[1], (XyX::Number(2.0), 30.0));
    }

    #[test]
    fn unquoted_words_are_concatenated() {
        // jison's `alphaNum` joins tokens without the whitespace between them.
        let c = p("xychart\n  title Sales Revenue\n  x-axis [category1, b]\n  bar [1, 2]\n");
        assert_eq!(c.title, "SalesRevenue");
        assert_eq!(
            c.x_axis,
            XyAxisData::Band {
                title: String::new(),
                categories: vec!["category1".into(), "b".into()],
            }
        );
    }

    #[test]
    fn sanitizes_only_text_with_tags() {
        assert_eq!(sanitize("R & D &amp; > 100"), "R & D &amp; > 100");
        assert_eq!(sanitize("A & B <i>x</i>"), "A &amp; B <i>x</i>");
        assert_eq!(sanitize("1 &lt; 2 <b>"), "1 &lt; 2 <b>");
        let c = p("xychart\n  x-axis \"R & D\" [a, \"b & c\"]\n  bar [1, 2]\n");
        assert_eq!(
            c.x_axis,
            XyAxisData::Band {
                title: "R & D".into(),
                categories: vec!["a".into(), "b & c".into()],
            }
        );
    }

    #[test]
    fn a_chart_without_plots_is_an_error() {
        assert!(parse("xychart\n  title a\n", "xychart\n  title a\n").is_err());
    }
}
