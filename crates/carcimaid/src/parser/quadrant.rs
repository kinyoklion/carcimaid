//! Quadrant chart parser: a port of mermaid 11.15's jison `quadrant`
//! grammar and of `quadrantDb`.
//!
//! The lexer follows jison's semantics: in the current start condition the
//! rules are tried in order and the first that matches wins (not the
//! longest), every rule is case-insensitive, every start condition is
//! exclusive, and a rule whose pattern ends in a word character only matches
//! at a word boundary (`title`, `classDef`). Each statement ends at a
//! newline, a `;` or the end of the input.

use super::config;
use crate::ir::{QuadrantChart, QuadrantConfig, QuadrantPoint, QuadrantStyles, Theme};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    /// A newline run, a `;` or the end of the input.
    Eol,
    Header,
    /// `title` and the rest of its line.
    Title(String),
    AccTitle(String),
    AccDescr(String),
    AccDescrMultiline(String),
    XAxis,
    YAxis,
    /// `-->`.
    Delimiter,
    /// `quadrant-1` … `quadrant-4`.
    Quadrant(usize),
    ClassDef,
    Str(String),
    MdStr(String),
    /// `:::name`'s name.
    ClassName(String),
    PointStart,
    PointX(String),
    PointY(String),
    /// Any other token, with its kind and text.
    Word(Kind, String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Alpha,
    Unicode,
    Colon,
    Plus,
    Comma,
    Equals,
    Mult,
    Brkt,
    Underscore,
    Dot,
    Amp,
    Minus,
    Num,
    Space,
    Punctuation,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Str,
    MdStr,
    ClassName,
    PointStart,
    PointX,
    PointY,
    AccDescrMultiline,
}

/// JavaScript's `\s`.
fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// JavaScript's `\w`.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The byte length of the longest prefix of `s` whose chars satisfy `f`.
fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.char_indices()
        .find(|&(_, c)| !f(c))
        .map_or(s.len(), |(i, _)| i)
}

/// Whether `s` starts with the ASCII keyword `kw`, ignoring case.
fn starts_with_ci(s: &str, kw: &str) -> bool {
    s.len() >= kw.len() && s.is_char_boundary(kw.len()) && s[..kw.len()].eq_ignore_ascii_case(kw)
}

/// ` *kw *`: the token's length.
fn spaced_keyword(s: &str, kw: &str) -> Option<usize> {
    let at = run(s, |c| c == ' ');
    starts_with_ci(&s[at..], kw).then(|| {
        let end = at + kw.len();
        end + run(&s[end..], |c| c == ' ')
    })
}

/// `kw\s*<punct>\s*` (`accTitle\s*":"\s*`): the token's length.
fn keyword_then(s: &str, kw: &str, punct: char) -> Option<usize> {
    if !starts_with_ci(s, kw) {
        return None;
    }
    let mut at = kw.len();
    at += run(&s[at..], is_space);
    if !s[at..].starts_with(punct) {
        return None;
    }
    at += 1;
    Some(at + run(&s[at..], is_space))
}

/// `kw\b`: whether `s` starts with the keyword as a whole word.
fn word_keyword(s: &str, kw: &str) -> bool {
    starts_with_ci(s, kw) && !s[kw.len()..].starts_with(is_word)
}

/// ` *--+> *`: the delimiter's length.
fn delimiter(s: &str) -> Option<usize> {
    let mut at = run(s, |c| c == ' ');
    let dashes = run(&s[at..], |c| c == '-');
    if dashes < 2 || !s[at + dashes..].starts_with('>') {
        return None;
    }
    at += dashes + 1;
    Some(at + run(&s[at..], |c| c == ' '))
}

/// `\s*:\s*\[\s*`: the point opener's length.
fn point_start(s: &str) -> Option<usize> {
    let mut at = run(s, is_space);
    if !s[at..].starts_with(':') {
        return None;
    }
    at += 1;
    at += run(&s[at..], is_space);
    if !s[at..].starts_with('[') {
        return None;
    }
    at += 1;
    Some(at + run(&s[at..], is_space))
}

/// `(1)|(0(.\d+)?)`: a coordinate's length. `.` is any character but a line
/// terminator.
fn coordinate(s: &str) -> Option<usize> {
    if s.starts_with('1') {
        return Some(1);
    }
    if !s.starts_with('0') {
        return None;
    }
    let mut chars = s[1..].chars();
    match chars.next() {
        Some(c) if !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') => {
            let at = 1 + c.len_utf8();
            let digits = run(&s[at..], |c| c.is_ascii_digit());
            Some(if digits > 0 { at + digits } else { 1 })
        }
        _ => Some(1),
    }
}

fn lex_error(s: &str) -> Error {
    Error::Parse(format!(
        "quadrantChart: lexical error at {:?}",
        s.chars().take(10).collect::<String>()
    ))
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut stack: Vec<State> = Vec::new();
    let mut at = 0;
    while at < src.len() {
        let s = &src[at..];
        let first = s.chars().next().unwrap_or('\0');
        let (len, tok) = match stack.last().copied() {
            Some(State::Str) => {
                if first == '"' {
                    stack.pop();
                    (1, None)
                } else {
                    let n = run(s, |c| c != '"');
                    (n, Some(Tok::Str(s[..n].to_string())))
                }
            }
            Some(State::MdStr) => {
                let n = run(s, |c| c != '`' && c != '"');
                if n > 0 {
                    (n, Some(Tok::MdStr(s[..n].to_string())))
                } else if s.starts_with("`\"") {
                    stack.pop();
                    (2, None)
                } else {
                    return Err(lex_error(s));
                }
            }
            Some(State::ClassName) => {
                let n = run(s, is_word);
                if n == 0 {
                    return Err(lex_error(s));
                }
                stack.pop();
                (n, Some(Tok::ClassName(s[..n].to_string())))
            }
            Some(State::PointStart) => {
                if let Some(n) = coordinate(s) {
                    stack.push(State::PointX);
                    (n, Some(Tok::PointX(s[..n].to_string())))
                } else {
                    let sp = run(s, is_space);
                    if !s[sp..].starts_with(']') {
                        return Err(lex_error(s));
                    }
                    stack.pop();
                    let n = sp + 1;
                    (n + run(&s[n..], |c| c == ' '), None)
                }
            }
            Some(State::PointX) => {
                let sp = run(s, is_space);
                if !s[sp..].starts_with(',') {
                    return Err(lex_error(s));
                }
                stack.pop();
                stack.push(State::PointY);
                (sp + 1 + run(&s[sp + 1..], is_space), None)
            }
            Some(State::PointY) => {
                let n = coordinate(s).ok_or_else(|| lex_error(s))?;
                stack.pop();
                (n, Some(Tok::PointY(s[..n].to_string())))
            }
            Some(State::AccDescrMultiline) => {
                if first == '}' {
                    stack.pop();
                    (1, None)
                } else {
                    let n = run(s, |c| c != '}');
                    (n, Some(Tok::AccDescrMultiline(s[..n].to_string())))
                }
            }
            None => initial(s, first, &mut stack)?,
        };
        if let Some(t) = tok {
            toks.push(t);
        }
        at += len;
    }
    if !stack.is_empty() && stack != [State::AccDescrMultiline] {
        return Err(Error::Parse(
            "quadrantChart: unexpected end of input".into(),
        ));
    }
    toks.push(Tok::Eol);
    Ok(toks)
}

/// The rules of the initial start condition, in order.
fn initial(s: &str, first: char, stack: &mut Vec<State>) -> Result<(usize, Option<Tok>)> {
    let line = |from: usize| from + run(&s[from..], |c| c != '\n');
    let rest = &s[first.len_utf8()..];
    let word = |kind: Kind, n: usize| Ok((n, Some(Tok::Word(kind, s[..n].to_string()))));
    if s.starts_with("%%") && !s[2..].starts_with('{') {
        return Ok((line(2), None));
    }
    if first != '}' && rest.starts_with("%%") {
        return Ok((line(first.len_utf8() + 2), None));
    }
    if first == '\n' || first == '\r' {
        let n = run(s, |c| c == '\n' || c == '\r');
        return Ok((n, Some(Tok::Eol)));
    }
    if s.starts_with("%%") {
        return Ok((line(2), None));
    }
    if word_keyword(s, "title") {
        let end = line(5);
        return Ok((end, Some(Tok::Title(s[5..end].to_string()))));
    }
    if let Some(n) = keyword_then(s, "accTitle", ':') {
        let end = line(n);
        return Ok((end, Some(Tok::AccTitle(s[n..end].to_string()))));
    }
    if let Some(n) = keyword_then(s, "accDescr", ':') {
        let end = line(n);
        return Ok((end, Some(Tok::AccDescr(s[n..end].to_string()))));
    }
    if let Some(n) = keyword_then(s, "accDescr", '{') {
        stack.push(State::AccDescrMultiline);
        return Ok((n, None));
    }
    if let Some(n) = spaced_keyword(s, "x-axis") {
        return Ok((n, Some(Tok::XAxis)));
    }
    if let Some(n) = spaced_keyword(s, "y-axis") {
        return Ok((n, Some(Tok::YAxis)));
    }
    if let Some(n) = delimiter(s) {
        return Ok((n, Some(Tok::Delimiter)));
    }
    for q in 1..=4 {
        if let Some(n) = spaced_keyword(s, &format!("quadrant-{q}")) {
            return Ok((n, Some(Tok::Quadrant(q))));
        }
    }
    if word_keyword(s, "classDef") {
        return Ok((8, Some(Tok::ClassDef)));
    }
    if s.starts_with("\"`") {
        stack.push(State::MdStr);
        return Ok((2, None));
    }
    if first == '"' {
        stack.push(State::Str);
        return Ok((1, None));
    }
    if s.starts_with(":::") {
        stack.push(State::ClassName);
        return Ok((3, None));
    }
    if let Some(n) = point_start(s) {
        stack.push(State::PointStart);
        return Ok((n, Some(Tok::PointStart)));
    }
    if let Some(n) = spaced_keyword(s, "quadrantChart") {
        return Ok((n, Some(Tok::Header)));
    }
    if first.is_ascii_alphabetic() {
        return word(Kind::Alpha, run(s, |c| c.is_ascii_alphabetic()));
    }
    if !first.is_ascii() {
        return word(Kind::Unicode, run(s, |c| !c.is_ascii()));
    }
    let kind = match first {
        ':' => Kind::Colon,
        '+' => Kind::Plus,
        ',' => Kind::Comma,
        '=' => Kind::Equals,
        '*' => Kind::Mult,
        '#' => Kind::Brkt,
        '_' => Kind::Underscore,
        '.' => Kind::Dot,
        '&' => Kind::Amp,
        '-' => Kind::Minus,
        '0'..='9' => return word(Kind::Num, run(s, |c| c.is_ascii_digit())),
        c if is_space(c) => Kind::Space,
        ';' => return Ok((1, Some(Tok::Eol))),
        '!' | '$' | '%' | '\'' | '`' | '?' | '\\' | '/' => Kind::Punctuation,
        _ => return Err(lex_error(s)),
    };
    word(kind, first.len_utf8())
}

/// The grammar's `alphaNumToken`s.
fn is_alpha_num(k: Kind) -> bool {
    matches!(
        k,
        Kind::Punctuation
            | Kind::Amp
            | Kind::Num
            | Kind::Alpha
            | Kind::Comma
            | Kind::Plus
            | Kind::Equals
            | Kind::Mult
            | Kind::Dot
            | Kind::Brkt
            | Kind::Underscore
            | Kind::Unicode
    )
}

struct Line<'a> {
    toks: &'a [Tok],
    pos: usize,
}

impl Line<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn error(&self, what: &str) -> Error {
        Error::Parse(format!(
            "quadrantChart: expected {what}, found {:?}",
            self.peek()
        ))
    }

    fn end(&self) -> Result<()> {
        match self.peek() {
            None => Ok(()),
            Some(_) => Err(self.error("the end of the statement")),
        }
    }

    /// `text`.
    fn text(&mut self) -> Result<String> {
        let mut out = match self.peek() {
            Some(Tok::Word(k, t)) if is_alpha_num(*k) => t.clone(),
            Some(Tok::Str(t) | Tok::MdStr(t)) => t.clone(),
            _ => return Err(self.error("text")),
        };
        self.pos += 1;
        while let Some(Tok::Word(k, t)) = self.peek() {
            if !(is_alpha_num(*k) || matches!(k, Kind::Space | Kind::Minus)) {
                break;
            }
            out.push_str(t);
            self.pos += 1;
        }
        Ok(out)
    }

    /// `stylesOpt`: the comma-separated styles, each trimmed.
    fn styles(&mut self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        loop {
            let mut style = String::new();
            while let Some(Tok::Word(k, t)) = self.peek() {
                if !matches!(
                    k,
                    Kind::Alpha | Kind::Num | Kind::Colon | Kind::Space | Kind::Brkt | Kind::Minus
                ) {
                    break;
                }
                style.push_str(t);
                self.pos += 1;
            }
            if style.is_empty() {
                return Err(self.error("a style"));
            }
            out.push(style.trim().to_string());
            match self.peek() {
                Some(Tok::Word(Kind::Comma, _)) => self.pos += 1,
                _ => return Ok(out),
            }
        }
    }
}

/// `quadrantDb.parseStyles`.
fn parse_styles(styles: &[String]) -> Result<QuadrantStyles> {
    let mut out = QuadrantStyles::default();
    let hex = |v: &str| {
        let h = v.strip_prefix('#').unwrap_or(v);
        (h.len() == 6 || h.len() == 3) && h.bytes().all(|b| b.is_ascii_hexdigit())
    };
    for style in styles {
        let mut parts = split_colon(style.trim());
        let key = parts.next().unwrap_or_default();
        let value = parts.next();
        let invalid = |kind: &str| {
            Error::Parse(format!(
                "quadrantChart: value for {key} {} is invalid, please use a valid {kind}",
                value.unwrap_or("undefined")
            ))
        };
        match key {
            "radius" => {
                match value.filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())) {
                    Some(v) => out.radius = v.parse().ok(),
                    None => return Err(invalid("number")),
                }
            }
            "color" => match value.filter(|v| hex(v)) {
                Some(v) => out.color = Some(v.to_string()),
                None => return Err(invalid("hex code")),
            },
            "stroke-color" => match value.filter(|v| hex(v)) {
                Some(v) => out.stroke_color = Some(v.to_string()),
                None => return Err(invalid("hex code")),
            },
            "stroke-width" => match value.filter(|v| {
                v.strip_suffix("px")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            }) {
                Some(v) => out.stroke_width = Some(v.to_string()),
                None => return Err(invalid("number of pixels (eg. 10px)")),
            },
            _ => {
                return Err(Error::Parse(format!(
                    "quadrantChart: style named {key} is not supported."
                )))
            }
        }
    }
    Ok(out)
}

/// `s.split(/\s*:\s*/)`.
fn split_colon(s: &str) -> impl Iterator<Item = &str> {
    s.split(':').map(str::trim)
}

/// JavaScript's `Number(s)` for the spellings the coordinate rule lets
/// through (`0.5`, `0e5`, `0x1`, …).
fn js_number(s: &str) -> f64 {
    let radix = |p: &str, r: u32| {
        s.get(2..)
            .filter(|_| s.len() > 2 && s[..2].eq_ignore_ascii_case(p))
            .map(|d| i64::from_str_radix(d, r).map_or(f64::NAN, |v| v as f64))
    };
    radix("0x", 16)
        .or_else(|| radix("0o", 8))
        .or_else(|| radix("0b", 2))
        .unwrap_or_else(|| {
            if s.ends_with(|c: char| c.is_ascii_digit() || c == '.') {
                s.parse().unwrap_or(f64::NAN)
            } else {
                f64::NAN
            }
        })
}

/// `textSanitizer`: trimmed, then mermaid's `sanitizeText`.
fn clean(t: &str) -> String {
    super::xychart::sanitize(t.trim())
}

/// Parse a quadrant chart. `original` is the full source (for its
/// configuration), `source` the diagram text after the frontmatter.
pub fn parse(original: &str, source: &str) -> Result<QuadrantChart> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n"));
    let toks = lex(&text)?;
    let mut lines = toks.split(|t| *t == Tok::Eol);
    let mut q = QuadrantChart {
        title: super::frontmatter_title(original)
            .map(|t| clean(&t))
            .unwrap_or_default(),
        ..QuadrantChart::default()
    };

    // `start: eol start | SPACE start | QUADRANT document`.
    let mut found = false;
    let mut first_line: &[Tok] = &[];
    for l in lines.by_ref() {
        let rest = &l[l
            .iter()
            .position(|t| !matches!(t, Tok::Word(Kind::Space, _)))
            .unwrap_or(l.len())..];
        match rest.first() {
            None => continue,
            Some(Tok::Header) => {
                found = true;
                first_line = &rest[1..];
                break;
            }
            Some(t) => {
                return Err(Error::Parse(format!(
                    "quadrantChart: expected the `quadrantChart` header, found {t:?}"
                )))
            }
        }
    }
    if !found {
        return Err(Error::Parse(
            "quadrantChart: missing the `quadrantChart` header".into(),
        ));
    }
    for l in std::iter::once(first_line).chain(lines) {
        statement(&mut q, l)?;
    }

    let entries = config::entries(original);
    q.config = read_config(&entries);
    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    q.theme_explicit = theme.is_some();
    q.theme = theme.unwrap_or(Theme::Default);
    for (k, v) in &entries {
        if let Some(key) = k.strip_prefix("themeVariables.") {
            if key.starts_with("quadrant") {
                q.theme_overrides.push((key.to_string(), v.clone()));
            }
        }
    }
    Ok(q)
}

fn statement(q: &mut QuadrantChart, toks: &[Tok]) -> Result<()> {
    let start = toks
        .iter()
        .position(|t| !matches!(t, Tok::Word(Kind::Space, _)))
        .unwrap_or(toks.len());
    let mut l = Line {
        toks,
        pos: start + 1,
    };
    let Some(first) = toks.get(start) else {
        return Ok(());
    };
    match first {
        Tok::Title(v) => q.title = clean(v),
        Tok::AccTitle(v) => {
            let t = clean(v).trim_start().to_string();
            q.acc_title = (!t.is_empty()).then_some(t);
        }
        Tok::AccDescr(v) | Tok::AccDescrMultiline(v) => {
            let t = collapse_indents(&clean(v));
            q.acc_descr = (!t.is_empty()).then_some(t);
        }
        Tok::XAxis | Tok::YAxis => {
            let x = *first == Tok::XAxis;
            let mut low = l.text()?;
            let mut high = None;
            if l.peek() == Some(&Tok::Delimiter) {
                l.pos += 1;
                if l.peek().is_some() {
                    high = Some(l.text()?);
                } else {
                    low.push_str(" ⟶ ");
                }
            }
            let (lo, hi) = if x {
                (&mut q.x_axis_left, &mut q.x_axis_right)
            } else {
                (&mut q.y_axis_bottom, &mut q.y_axis_top)
            };
            *lo = clean(&low);
            if let Some(h) = high {
                *hi = clean(&h);
            }
        }
        Tok::Quadrant(n) => {
            let t = l.text()?;
            q.quadrants[n - 1] = clean(&t);
        }
        Tok::ClassDef => {
            if !matches!(l.peek(), Some(Tok::Word(Kind::Space, _))) {
                return Err(l.error("a space"));
            }
            l.pos += 1;
            let mut name = String::new();
            while let Some(Tok::Word(k, t)) = l.peek() {
                if !matches!(
                    k,
                    Kind::Alpha
                        | Kind::Num
                        | Kind::Minus
                        | Kind::Comma
                        | Kind::Colon
                        | Kind::Amp
                        | Kind::Brkt
                        | Kind::Mult
                        | Kind::Unicode
                ) {
                    break;
                }
                name.push_str(t);
                l.pos += 1;
            }
            if name.is_empty() || !matches!(l.peek(), Some(Tok::Word(Kind::Space, _))) {
                return Err(l.error("a class name and a space"));
            }
            l.pos += 1;
            let styles = parse_styles(&l.styles()?)?;
            match q.classes.iter_mut().find(|(n, _)| *n == name) {
                Some(c) => c.1 = styles,
                None => q.classes.push((name, styles)),
            }
        }
        _ => {
            l.pos = start;
            let text = l.text()?;
            let class_name = match l.peek() {
                Some(Tok::ClassName(c)) => {
                    let c = c.clone();
                    l.pos += 1;
                    c
                }
                _ => String::new(),
            };
            if l.peek() != Some(&Tok::PointStart) {
                return Err(l.error("a point"));
            }
            l.pos += 1;
            let Some(Tok::PointX(x)) = l.peek().cloned() else {
                return Err(l.error("an x coordinate"));
            };
            l.pos += 1;
            let Some(Tok::PointY(y)) = l.peek().cloned() else {
                return Err(l.error("a y coordinate"));
            };
            l.pos += 1;
            let styles = if l.peek().is_some() {
                l.styles()?
            } else {
                Vec::new()
            };
            q.points.push(QuadrantPoint {
                text: clean(&text),
                class_name,
                x: js_number(&x),
                y: js_number(&y),
                styles: parse_styles(&styles)?,
            });
        }
    }
    l.end()
}

/// `.replace(/\n\s+/g, '\n')`.
fn collapse_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek().is_some_and(|&c| is_space(c)) {
            while chars.peek().is_some_and(|&c| is_space(c)) {
                chars.next();
            }
        }
    }
    out
}

/// `config.quadrantChart` (frontmatter or init directive) over mermaid's
/// defaults.
fn read_config(e: &[(String, String)]) -> QuadrantConfig {
    let mut c = QuadrantConfig::default();
    let get = |k: &str| config::get(e, &format!("quadrantChart.{k}")).map(str::trim);
    let num = |k: &str, slot: &mut f64| {
        if let Some(v) = get(k).and_then(|v| v.parse::<f64>().ok()) {
            *slot = v;
        }
    };
    num("chartWidth", &mut c.chart_width);
    num("chartHeight", &mut c.chart_height);
    num("titleFontSize", &mut c.title_font_size);
    num("titlePadding", &mut c.title_padding);
    num("quadrantPadding", &mut c.quadrant_padding);
    num("xAxisLabelPadding", &mut c.x_axis_label_padding);
    num("yAxisLabelPadding", &mut c.y_axis_label_padding);
    num("xAxisLabelFontSize", &mut c.x_axis_label_font_size);
    num("yAxisLabelFontSize", &mut c.y_axis_label_font_size);
    num("quadrantLabelFontSize", &mut c.quadrant_label_font_size);
    num("quadrantTextTopPadding", &mut c.quadrant_text_top_padding);
    num("pointTextPadding", &mut c.point_text_padding);
    num("pointLabelFontSize", &mut c.point_label_font_size);
    num("pointRadius", &mut c.point_radius);
    num(
        "quadrantInternalBorderStrokeWidth",
        &mut c.quadrant_internal_border_stroke_width,
    );
    num(
        "quadrantExternalBorderStrokeWidth",
        &mut c.quadrant_external_border_stroke_width,
    );
    if let Some(v) = get("xAxisPosition") {
        c.x_axis_bottom = v == "bottom";
    }
    if let Some(v) = get("yAxisPosition") {
        c.y_axis_right = v == "right";
    }
    if let Some(v) = get("useMaxWidth") {
        c.use_max_width = v == "true";
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> QuadrantChart {
        parse(src, src).unwrap()
    }

    #[test]
    fn axes_quadrants_and_points() {
        let q = p("quadrantChart\n  title Reach\n  x-axis Low Reach --> High Reach\n  y-axis Engagement -->\n  quadrant-1 We should expand\n  Campaign A: [0.3, 0.6]\n  B:::c: [1, 0] radius: 20, color: #ff0000\n");
        assert_eq!(q.title, "Reach");
        assert_eq!(q.x_axis_left, "Low Reach");
        assert_eq!(q.x_axis_right, "High Reach");
        assert_eq!(q.y_axis_bottom, "Engagement ⟶");
        assert_eq!(q.y_axis_top, "");
        assert_eq!(q.quadrants[0], "We should expand");
        assert_eq!(q.points.len(), 2);
        assert_eq!(q.points[0].text, "Campaign A");
        assert_eq!((q.points[0].x, q.points[0].y), (0.3, 0.6));
        assert_eq!(q.points[1].class_name, "c");
        assert_eq!(q.points[1].styles.radius, Some(20.0));
        assert_eq!(q.points[1].styles.color.as_deref(), Some("#ff0000"));
    }

    #[test]
    fn statements_end_at_semicolons_but_titles_do_not() {
        let q = p("quadrantChart;quadrant-2 Two;title A;B\n");
        assert_eq!(q.quadrants[1], "Two");
        assert_eq!(q.title, "A;B");
    }

    #[test]
    fn class_definitions_replace_each_other() {
        let q =
            p("quadrantChart\nclassDef a radius: 3, color: #abc\nclassDef a stroke-width: 2px\n");
        assert_eq!(q.classes.len(), 1);
        assert_eq!(q.classes[0].1.stroke_width.as_deref(), Some("2px"));
        assert_eq!(q.classes[0].1.radius, None);
    }

    #[test]
    fn accessibility() {
        let q = p("quadrantChart\naccTitle: T\naccDescr {\n  one\n  two\n}\n");
        assert_eq!(q.acc_title.as_deref(), Some("T"));
        assert_eq!(q.acc_descr.as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn rejects_bad_input() {
        for src in [
            "quadrantChart\nA: [1.5, 0]\n",
            "quadrantChart\nA: [0.5, 0.5] Color: #fff\n",
            "quadrantChart\nA: [0.5, 0.5] radius: x\n",
            "quadrantChart\nx-axis (a)\n",
            "quadrantChart\ntitle a\nquadrantChart\n",
            "quadrantChart\n\"`a` b\"\n",
            "title a\n",
        ] {
            assert!(parse(src, src).is_err(), "{src:?}");
        }
    }
}
