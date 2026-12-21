//! Sankey diagram parser: a port of mermaid 11.15's `sankey.jison` (CSV
//! records of `source,target,value`, RFC 4180 quoting) with the text
//! preparation of `sankeyUtils.ts` and the bookkeeping of `sankeyDB.ts`.
//!
//! The jison lexer only knows printable ASCII: an unquoted field is a run
//! of `[\x20-\x7E]` other than `"` and `,`, and a quoted one may add `,`,
//! line breaks and `""`. Any other character (a tab, a non-ASCII letter,
//! the placeholder mermaid's `encodeEntities` writes for `#name;`) makes
//! the lexer hand the parser an empty field it cannot use, so the diagram
//! is rejected.

use super::config;
use crate::ir::{Sankey, SankeyAlign, SankeyConfig, SankeyLink, Theme};
use crate::{Error, Result};

/// `TEXTDATA`: `[\x20-\x21\x23-\x2B\x2D-\x7E]`.
fn is_textdata(c: char) -> bool {
    matches!(c, '\x20'..='\x7e') && c != '"' && c != ','
}

/// `prepareTextForParsing`: horizontal whitespace at the very start and end
/// goes, runs of line breaks become one `\n`, and the result is trimmed.
fn prepare(text: &str) -> String {
    let horizontal = |c: char| c.is_whitespace() && c != '\n' && c != '\r';
    let t = text
        .trim_start_matches(horizontal)
        .trim_end_matches(horizontal);
    let mut out = String::with_capacity(t.len());
    let mut in_break = false;
    for c in t.chars() {
        if c == '\n' || c == '\r' {
            if !in_break {
                out.push('\n');
            }
            in_break = true;
        } else {
            out.push(c);
            in_break = false;
        }
    }
    out.trim().to_string()
}

struct Parser<'a> {
    s: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn error(&self, expected: &str) -> Error {
        let line = self.s[..self.pos].matches('\n').count() + 1;
        let found = match self.s[self.pos..].chars().next() {
            None => "the end of the input".to_string(),
            Some('\n') => "a line break".to_string(),
            Some(c) => format!("`{c}`"),
        };
        Error::Parse(format!(
            "sankey: expected {expected} on line {line}, found {found}"
        ))
    }

    fn rest(&self) -> &str {
        &self.s[self.pos..]
    }

    fn eat(&mut self, c: char) -> bool {
        if self.rest().starts_with(c) {
            self.pos += c.len_utf8();
            true
        } else {
            false
        }
    }

    /// `field`: a quoted (`escaped`) or a bare (`non_escaped`) one, as
    /// written (the record trims it and reads its `""`).
    fn field(&mut self) -> Result<String> {
        if self.eat('"') {
            // `ESCAPED_TEXT`: `(TEXTDATA | , | CR | LF | "")*`.
            let start = self.pos;
            loop {
                let r = self.rest();
                if r.starts_with("\"\"") {
                    self.pos += 2;
                } else if let Some(c) = r
                    .chars()
                    .next()
                    .filter(|&c| is_textdata(c) || matches!(c, ',' | '\r' | '\n'))
                {
                    self.pos += c.len_utf8();
                } else {
                    break;
                }
            }
            // An empty `ESCAPED_TEXT` never reaches the parser before the
            // closing quote: the quote wins.
            if self.pos == start {
                return Err(self.error("a field"));
            }
            let text = self.s[start..self.pos].to_string();
            if !self.eat('"') {
                return Err(self.error("`\"`"));
            }
            return Ok(text);
        }
        let start = self.pos;
        let len: usize = self
            .rest()
            .chars()
            .take_while(|&c| is_textdata(c))
            .map(char::len_utf8)
            .sum();
        if len == 0 {
            return Err(self.error("a field"));
        }
        self.pos += len;
        Ok(self.s[start..self.pos].to_string())
    }

    fn record(&mut self) -> Result<[String; 3]> {
        let source = self.field()?;
        if !self.eat(',') {
            return Err(self.error("`,`"));
        }
        let target = self.field()?;
        if !self.eat(',') {
            return Err(self.error("`,`"));
        }
        let value = self.field()?;
        Ok([source, target, value])
    }
}

/// The records of a prepared sankey text.
fn records(text: &str) -> Result<Vec<[String; 3]>> {
    let mut p = Parser { s: text, pos: 0 };
    let lower = text.get(..11).map(str::to_ascii_lowercase);
    if lower.as_deref() == Some("sankey-beta") {
        p.pos = 11;
    } else if text
        .get(..6)
        .is_some_and(|h| h.eq_ignore_ascii_case("sankey"))
    {
        p.pos = 6;
    } else {
        return Err(p.error("`sankey`"));
    }
    if !p.eat('\n') {
        return Err(p.error("a line break"));
    }
    let mut out = vec![p.record()?];
    while p.eat('\n') {
        out.push(p.record()?);
    }
    if p.pos < text.len() {
        return Err(p.error("a line break"));
    }
    Ok(out)
}

/// JavaScript's `parseFloat`: the longest prefix that reads as a decimal
/// number, or NaN.
pub(crate) fn parse_float(s: &str) -> f64 {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    if t[i..].starts_with("Infinity") {
        return if b[0] == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int = digits(i);
    i += int;
    let mut frac = 0;
    if b.get(i) == Some(&b'.') {
        frac = digits(i + 1);
        if int > 0 || frac > 0 {
            i += 1 + frac;
        }
    }
    if int == 0 && frac == 0 {
        return f64::NAN;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let exp = digits(i + 1 + sign);
        if exp > 0 {
            i += 1 + sign + exp;
        }
    }
    t[..i].parse().unwrap_or(f64::NAN)
}

/// mermaid's `sanitizeText` (DOMPurify with `style` forbidden): `script`
/// and `style` elements go with their content, then the text is serialised
/// as [`super::xychart::sanitize`] describes.
fn sanitize(text: &str) -> String {
    if !text.contains('<') {
        return text.to_string();
    }
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    'outer: while let Some(i) = rest.find('<') {
        for tag in ["script", "style"] {
            let open = &rest[i + 1..];
            let named = open
                .get(..tag.len())
                .is_some_and(|n| n.eq_ignore_ascii_case(tag))
                && open[tag.len()..]
                    .starts_with(|c: char| c == '>' || c.is_whitespace() || c == '/');
            if named {
                kept.push_str(&rest[..i]);
                let close = format!("</{tag}");
                let lower = rest[i..].to_ascii_lowercase();
                rest = match lower.find(&close) {
                    Some(j) => {
                        let after = &rest[i + j..];
                        after.find('>').map_or("", |k| &after[k + 1..])
                    }
                    None => "",
                };
                continue 'outer;
            }
        }
        kept.push_str(&rest[..=i]);
        rest = &rest[i + 1..];
    }
    kept.push_str(rest);
    if kept.contains('<') {
        return super::xychart::sanitize(&kept);
    }
    crate::text::decode_html_entities(&kept)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\u{a0}', "&nbsp;")
}

/// Parse a sankey diagram. `original` is the full source (for the
/// configuration), `source` the text after the frontmatter.
pub fn parse(original: &str, source: &str) -> Result<Sankey> {
    // mermaid drops directives and comment lines, encodes `#name;` escapes
    // and appends a line break before the diagram's own preparation.
    let text = prepare(&format!("{}\n", super::state::preprocess(source)));
    let mut d = Sankey::default();
    for [source, target, value] in records(&text)? {
        let mut node = |id: &str| {
            let id = sanitize(&id.trim().replace("\"\"", "\""));
            match d.nodes.iter().position(|n| *n == id) {
                Some(i) => i,
                None => {
                    d.nodes.push(id);
                    d.nodes.len() - 1
                }
            }
        };
        let source = node(&source);
        let target = node(&target);
        d.links.push(SankeyLink {
            source,
            target,
            value: parse_float(value.trim()),
        });
    }

    let entries = config::entries(original);
    let get = |k: &str| config::get(&entries, &format!("sankey.{k}")).map(str::trim);
    let num = |k: &str| get(k).and_then(|v| v.parse::<f64>().ok());
    let flag = |k: &str| get(k).map(|v| v == "true");
    let c: &mut SankeyConfig = &mut d.config;
    if let Some(v) = num("width") {
        c.width = v;
    }
    if let Some(v) = num("height") {
        c.height = v;
    }
    if let Some(v) = num("nodeWidth") {
        c.node_width = v;
    }
    if let Some(v) = num("nodePadding") {
        c.node_padding = v;
    }
    if let Some(v) = flag("useMaxWidth") {
        c.use_max_width = v;
    }
    if let Some(v) = flag("showValues") {
        c.show_values = v;
    }
    if let Some(v) = get("linkColor") {
        c.link_color = v.to_string();
    }
    // The affixes are kept as written, spaces and all.
    if let Some(v) = config::get(&entries, "sankey.prefix") {
        c.prefix = v.to_string();
    }
    if let Some(v) = config::get(&entries, "sankey.suffix") {
        c.suffix = v.to_string();
    }
    if let Some(v) = get("nodeAlignment") {
        c.node_alignment = match v {
            "left" => SankeyAlign::Left,
            "right" => SankeyAlign::Right,
            "center" => SankeyAlign::Center,
            "justify" => SankeyAlign::Justify,
            // d3-sankey is handed `undefined` and the render fails.
            other => {
                return Err(Error::Parse(format!(
                    "sankey: unknown nodeAlignment `{other}`"
                )))
            }
        };
    }
    if let Some(v) = get("labelStyle") {
        c.outlined_labels = v == "outlined";
    }
    for (k, v) in &entries {
        if let Some(id) = k.strip_prefix("sankey.nodeColors.") {
            match c.node_colors.iter_mut().find(|(n, _)| n == id) {
                Some(slot) => slot.1 = v.clone(),
                None => c.node_colors.push((id.to_string(), v.clone())),
            }
        }
    }
    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    d.theme_explicit = theme.is_some();
    d.theme = theme.unwrap_or(Theme::Default);
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Result<Sankey> {
        parse(src, src)
    }

    #[test]
    fn reads_records_and_nodes_in_order() {
        let d = p("sankey-beta\n\n  a,b,10\n\"x, \"\"y\"\"\",b,2.5\n b , c ,1e1kg  ").unwrap();
        assert_eq!(d.nodes, ["a", "b", "x, \"y\"", "c"]);
        let l: Vec<_> = d
            .links
            .iter()
            .map(|l| (l.source, l.target, l.value))
            .collect();
        assert_eq!(l, [(0, 1, 10.0), (2, 1, 2.5), (1, 3, 10.0)]);
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for src in [
            "sankey",
            "sankey\n",
            "sankey a,b,1",
            "sankey\na,b",
            "sankey\na,,1",
            "sankey\na,b,1,2",
            "sankey\n\"\",b,1",
            "sankey\nCafé,b,1",
            "sankey\na\t,b,1",
            "sankey\na,b,1\n  \nc,d,1",
            "sankey\nx #9829;,b,1",
            "sankey\n\"a,b,1",
        ] {
            assert!(p(src).is_err(), "{src:?} should not parse");
        }
    }

    #[test]
    fn parse_float_reads_a_prefix() {
        assert_eq!(parse_float("10abc"), 10.0);
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("-2.e3x"), -2000.0);
        assert_eq!(parse_float("1e"), 1.0);
        assert!(parse_float("abc").is_nan());
        assert!(parse_float(".").is_nan());
    }

    #[test]
    fn sanitizes_ids() {
        assert_eq!(sanitize("R&D <b>x</b>"), "R&amp;D <b>x</b>");
        assert_eq!(sanitize("<script>alert(1)</script>Ops"), "Ops");
        assert_eq!(sanitize("a &amp; b"), "a &amp; b");
    }

    #[test]
    fn reads_the_configuration() {
        let Ok(crate::ir::Diagram::Sankey(d)) = crate::parser::parse(
            "---\nconfig:\n  theme: dark\n  sankey:\n    width: 800\n    prefix: $\n    \
                   nodeAlignment: left\n    nodeColors:\n      a: \"#fff\"\n---\nsankey\na,b,1",
        ) else {
            panic!("not a sankey diagram");
        };
        assert_eq!(d.config.width, 800.0);
        assert_eq!(d.config.prefix, "$");
        assert_eq!(d.config.node_alignment, SankeyAlign::Left);
        assert_eq!(
            d.config.node_colors,
            [("a".to_string(), "#fff".to_string())]
        );
        assert_eq!(d.theme, Theme::Dark);
        let bad = "---\nconfig:\n  sankey:\n    nodeAlignment: foo\n---\nsankey\na,b,1";
        assert!(crate::parser::parse(bad).is_err());
    }
}
