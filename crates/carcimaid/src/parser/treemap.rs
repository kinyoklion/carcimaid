//! Treemap parser: a port of mermaid 11.15's Langium `treemap` grammar
//! (`@mermaid-js/parser`) and of the treemap's `populate`/`buildHierarchy`.
//!
//! The grammar's lexer is Chevrotain's: at each position the token types are
//! tried in definition order and the first that matches wins. Line breaks and
//! `%%` comments are hidden, but runs of spaces and tabs are not: they lex as
//! `INDENTATION` (the hidden `WS` comes after it and never matches), so the
//! rows are told apart by the grammar alone and an item's level is the length
//! of the run in front of it, wherever that run is. Trailing spaces after a
//! leaf's value therefore indent the next item, as they do in mermaid.

use super::git::{collapse_ws, line_until_comment};
use crate::ir::{Treemap, TreemapConfig, TreemapNode};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    AccDescr(String),
    AccTitle(String),
    Title(String),
    /// `treemap` / `treemap-beta`.
    Keyword,
    /// `classDef name styles;`: the class name and its style text.
    ClassDef(String, Option<String>),
    /// `:::`.
    StyleSep,
    /// `:`.
    Sep,
    /// `,`.
    Comma,
    /// A run of spaces and tabs, by its length.
    Indent(usize),
    /// `ID2`.
    Id(String),
    /// `NUMBER2`, as `parseFloat` reads it once commas are dropped.
    Number(f64),
    /// `STRING2`, without its quotes.
    Str(String),
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::AccDescr(_) => "accDescr".into(),
        Tok::AccTitle(_) => "accTitle".into(),
        Tok::Title(_) => "title".into(),
        Tok::Keyword => "treemap".into(),
        Tok::ClassDef(..) => "classDef".into(),
        Tok::StyleSep => "`:::`".into(),
        Tok::Sep => "`:`".into(),
        Tok::Comma => "`,`".into(),
        Tok::Indent(_) => "indentation".into(),
        Tok::Id(s) => format!("`{s}`"),
        Tok::Number(_) => "a number".into(),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Eof => "the end of the input".into(),
    }
}

/// A token of mermaid's common Langium terminals.
pub(super) enum Common {
    AccDescr(String),
    AccTitle(String),
    Title(String),
}

/// The `ACC_DESCR`, `ACC_TITLE` and `TITLE` terminals at `s` (each allows
/// spaces and tabs in front), with the value its converter gives.
pub(super) fn common(s: &str) -> Option<(Common, usize)> {
    let ws = s.len() - s.trim_start_matches([' ', '\t']).len();
    let t = &s[ws..];
    if let Some(rest) = t.strip_prefix("accDescr") {
        let r = rest.trim_start_matches([' ', '\t']);
        if let Some(r) = r.strip_prefix(':') {
            let v = line_until_comment(r);
            let len = s.len() - r.len() + v.len();
            return Some((Common::AccDescr(collapse_ws(v.trim())), len));
        }
        let r = rest.trim_start();
        let r = r.strip_prefix('{')?;
        let close = r.find('}')?;
        let lines: Vec<String> = r[..close]
            .split('\n')
            .map(|l| collapse_ws(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        return Some((
            Common::AccDescr(lines.join("\n")),
            s.len() - r.len() + close + 1,
        ));
    }
    if let Some(rest) = t.strip_prefix("accTitle") {
        let r = rest.trim_start_matches([' ', '\t']).strip_prefix(':')?;
        let v = line_until_comment(r);
        let len = s.len() - r.len() + v.len();
        return Some((Common::AccTitle(collapse_ws(v.trim())), len));
    }
    if let Some(rest) = t.strip_prefix("title") {
        if rest.starts_with([' ', '\t']) {
            let v = line_until_comment(rest);
            return Some((Common::Title(collapse_ws(v.trim())), ws + 5 + v.len()));
        }
        return Some((Common::Title(String::new()), ws + 5));
    }
    None
}

fn common_terminal(s: &str) -> Option<(Tok, usize)> {
    common(s).map(|(c, len)| {
        let t = match c {
            Common::AccDescr(v) => Tok::AccDescr(v),
            Common::AccTitle(v) => Tok::AccTitle(v),
            Common::Title(v) => Tok::Title(v),
        };
        (t, len)
    })
}

/// `CLASS_DEF`: `/classDef\s+([a-zA-Z_][a-zA-Z0-9_]+)(?:\s+([^;\r\n]*))?(?:;)?/`.
fn class_def(s: &str) -> Option<(Tok, usize)> {
    let rest = s.strip_prefix("classDef")?;
    let r = rest.trim_start();
    if r.len() == rest.len() {
        return None;
    }
    let name_len = r
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_alphabetic() || c == '_' || (i > 0 && c.is_ascii_digit())))
        .map_or(r.len(), |(i, _)| i);
    if name_len < 2 {
        return None;
    }
    let name = r[..name_len].to_string();
    let mut end = s.len() - r.len() + name_len;
    let after = &r[name_len..];
    let a = after.trim_start();
    let mut style = None;
    if a.len() < after.len() {
        let len = a.find([';', '\r', '\n']).unwrap_or(a.len());
        style = Some(a[..len].to_string());
        end = s.len() - a.len() + len;
    }
    if s[end..].starts_with(';') {
        end += 1;
    }
    Some((Tok::ClassDef(name, style), end))
}

/// JavaScript's `parseFloat` of a `NUMBER2` once its commas are dropped:
/// the longest prefix that reads as a decimal number, else `NaN`.
fn parse_number(s: &str) -> f64 {
    let s: String = s.chars().filter(|&c| c != ',').collect();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i;
    let mut end = i;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if int_digits > 0 || j > i + 1 {
            end = j;
        }
    }
    if end == 0 {
        return f64::NAN;
    }
    s[..end].parse().unwrap_or(f64::NAN)
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let s = &src[pos..];
        let span = |f: &dyn Fn(char) -> bool| s.find(|c: char| !f(c)).unwrap_or(s.len());
        let (tok, len) = if let Some(t) = common_terminal(s) {
            (Some(t.0), t.1)
        } else if s.starts_with("treemap-beta") {
            (Some(Tok::Keyword), 12)
        } else if s.starts_with("treemap") {
            (Some(Tok::Keyword), 7)
        } else if let Some(t) = class_def(s) {
            (Some(t.0), t.1)
        } else if s.starts_with(":::") {
            (Some(Tok::StyleSep), 3)
        } else if s.starts_with(':') {
            (Some(Tok::Sep), 1)
        } else if s.starts_with(',') {
            (Some(Tok::Comma), 1)
        } else if s.starts_with([' ', '\t']) {
            let n = span(&|c| c == ' ' || c == '\t');
            (Some(Tok::Indent(n)), n)
        } else if s.starts_with("%%") {
            (None, s.find('\n').unwrap_or(s.len()))
        } else if s.starts_with('\n') {
            (None, 1)
        } else if s.starts_with("\r\n") {
            (None, 2)
        } else if s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            let n = span(&|c| c.is_ascii_alphanumeric() || c == '_');
            (Some(Tok::Id(s[..n].to_string())), n)
        } else if s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '_' | '.' | ',')) {
            let n = span(&|c| c.is_ascii_digit() || matches!(c, '_' | '.' | ','));
            (Some(Tok::Number(parse_number(&s[..n]))), n)
        } else if let Some(q @ ('"' | '\'')) = s.chars().next() {
            match s[1..].find(q) {
                Some(close) => (Some(Tok::Str(s[1..1 + close].to_string())), close + 2),
                None => return Err(lex_error(src, pos)),
            }
        } else {
            return Err(lex_error(src, pos));
        };
        if let Some(t) = tok {
            toks.push(t);
        }
        pos += len;
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

fn lex_error(src: &str, pos: usize) -> Error {
    let line = src[..pos].matches('\n').count() + 1;
    let ch = src[pos..].chars().next().unwrap_or(' ');
    Error::Parse(format!(
        "treemap: unexpected character `{ch}` on line {line}"
    ))
}

/// A parsed `TreemapRow`'s item.
struct Item {
    level: usize,
    name: String,
    /// `Some` for a leaf.
    value: Option<f64>,
    class_selector: Option<String>,
}

#[derive(Default)]
struct Ast {
    acc_descr: Option<String>,
    acc_title: Option<String>,
    title: Option<String>,
    items: Vec<Item>,
    class_defs: Vec<(String, Option<String>)>,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self, k: usize) -> &Tok {
        self.toks.get(self.at + k).unwrap_or(&Tok::Eof)
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek(0).clone();
        if self.at < self.toks.len() {
            self.at += 1;
        }
        t
    }

    fn err<T>(&self, expected: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "treemap: expected {expected} but found {}",
            describe(self.peek(0))
        )))
    }

    fn document(&mut self) -> Result<Ast> {
        if self.bump() != Tok::Keyword {
            self.at -= 1;
            return self.err("`treemap`");
        }
        let mut ast = Ast::default();
        loop {
            match self.peek(0).clone() {
                Tok::AccDescr(v) => {
                    self.bump();
                    ast.acc_descr = Some(v);
                }
                Tok::AccTitle(v) => {
                    self.bump();
                    ast.acc_title = Some(v);
                }
                Tok::Title(v) => {
                    self.bump();
                    ast.title = Some(v);
                }
                Tok::Indent(_) | Tok::Str(_) | Tok::ClassDef(..) => self.row(&mut ast)?,
                Tok::Eof => return Ok(ast),
                _ => return self.err("an item, a classDef or the end of the input"),
            }
        }
    }

    /// `TreemapRow: indent=INDENTATION? (item=Item | ClassDef)`.
    fn row(&mut self, ast: &mut Ast) -> Result<()> {
        let level = match self.peek(0) {
            Tok::Indent(n) => {
                let n = *n;
                self.bump();
                n
            }
            _ => 0,
        };
        match self.peek(0).clone() {
            Tok::ClassDef(name, style) => {
                self.bump();
                ast.class_defs.push((name, style));
                Ok(())
            }
            Tok::Str(name) => {
                self.bump();
                let item = self.item(level, name)?;
                ast.items.push(item);
                Ok(())
            }
            _ => self.err("a quoted name or a classDef"),
        }
    }

    /// `Item: Leaf | Section`, told apart by what follows the name.
    fn item(&mut self, level: usize, name: String) -> Result<Item> {
        let is_sep = |t: &Tok| matches!(t, Tok::Sep | Tok::Comma);
        let leaf = is_sep(self.peek(0))
            || (matches!(self.peek(0), Tok::Indent(_)) && is_sep(self.peek(1)));
        let mut value = None;
        if leaf {
            // Leaf: name INDENTATION? (':' | ',') INDENTATION? value
            if matches!(self.peek(0), Tok::Indent(_)) {
                self.bump();
            }
            self.bump();
            if matches!(self.peek(0), Tok::Indent(_)) {
                self.bump();
            }
            match self.peek(0) {
                Tok::Number(v) => {
                    value = Some(*v);
                    self.bump();
                }
                _ => return self.err("a number"),
            }
        }
        let mut class_selector = None;
        if *self.peek(0) == Tok::StyleSep {
            self.bump();
            match self.peek(0).clone() {
                Tok::Id(id) => {
                    self.bump();
                    class_selector = Some(id);
                }
                _ => return self.err("a class name"),
            }
        }
        Ok(Item {
            level,
            name,
            value,
            class_selector,
        })
    }
}

/// `TreeMapDB.addClass`: the declarations of a `classDef`, appended to any
/// the class already has (`\,` escapes a comma; other commas separate).
fn add_class(classes: &mut Vec<(String, Vec<String>)>, id: &str, style: &str) {
    let styles = style
        .replace("\\,", "\u{a7}\u{a7}\u{a7}")
        .replace(',', ";")
        .replace("\u{a7}\u{a7}\u{a7}", ",");
    let i = match classes.iter().position(|(c, _)| c == id) {
        Some(i) => i,
        None => {
            classes.push((id.to_string(), Vec::new()));
            classes.len() - 1
        }
    };
    classes[i].1.extend(styles.split(';').map(str::to_string));
}

/// `buildHierarchy`: nest the items by level. An item goes under the nearest
/// section above it with a lower level; leaves never take children.
fn build_hierarchy(items: Vec<(usize, TreemapNode)>) -> Vec<TreemapNode> {
    // Arena of nodes; `kids` holds child indices in order.
    let mut nodes: Vec<TreemapNode> = Vec::new();
    let mut kids: Vec<Vec<usize>> = Vec::new();
    let mut roots = Vec::new();
    let mut stack: Vec<(usize, usize)> = Vec::new(); // (node, level)
    for (level, node) in items {
        let is_section = node.children.is_some();
        let i = nodes.len();
        nodes.push(node);
        kids.push(Vec::new());
        while stack.last().is_some_and(|&(_, l)| l >= level) {
            stack.pop();
        }
        match stack.last() {
            Some(&(parent, _)) => kids[parent].push(i),
            None => roots.push(i),
        }
        if is_section {
            stack.push((i, level));
        }
    }
    fn assemble(i: usize, nodes: &mut [TreemapNode], kids: &[Vec<usize>]) -> TreemapNode {
        let mut n = std::mem::take(&mut nodes[i]);
        if n.children.is_some() {
            n.children = Some(kids[i].iter().map(|&k| assemble(k, nodes, kids)).collect());
        }
        n
    }
    roots
        .into_iter()
        .map(|r| assemble(r, &mut nodes, &kids))
        .collect()
}

/// Parse a treemap. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram
/// text with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<Treemap> {
    let text = format!(
        "{}\n",
        super::state::preprocess(&source.replace("\r\n", "\n").replace('\r', "\n"))
    );
    let toks = lex(&text)?;
    let ast = Parser { toks, at: 0 }.document()?;

    let mut classes: Vec<(String, Vec<String>)> = Vec::new();
    for (name, style) in &ast.class_defs {
        add_class(&mut classes, name, style.as_deref().unwrap_or(""));
    }
    let items = ast
        .items
        .into_iter()
        .map(|it| {
            let styles = it
                .class_selector
                .as_ref()
                .and_then(|c| classes.iter().find(|(id, _)| id == c))
                .map(|(_, s)| s)
                .filter(|s| !s.is_empty())
                .cloned();
            let node = TreemapNode {
                name: it.name,
                children: if it.value.is_some() {
                    None
                } else {
                    Some(Vec::new())
                },
                value: it.value,
                class_selector: it.class_selector,
                css_compiled_styles: styles,
            };
            (it.level, node)
        })
        .collect();

    let mut d = Treemap {
        nodes: build_hierarchy(items),
        class_defs: classes,
        ..Treemap::default()
    };
    let sanitize = super::xychart::sanitize;
    // The frontmatter title is set before the parse; a non-empty `title`
    // statement replaces it.
    d.title = super::frontmatter_title(original)
        .filter(|t| !t.is_empty())
        .map(|t| sanitize(&t));
    if let Some(t) = ast.title.filter(|t| !t.is_empty()) {
        d.title = Some(sanitize(&t));
    }
    d.acc_title = ast
        .acc_title
        .filter(|t| !t.is_empty())
        .map(|t| sanitize(&t).trim_start().to_string());
    d.acc_descr = ast
        .acc_descr
        .filter(|t| !t.is_empty())
        .map(|t| acc_descr(&t));

    let entries = super::config::entries(original);
    let get = |k: &str| super::config::get(&entries, k);
    if let Some(th) = get("theme").and_then(super::theme_from_str) {
        d.theme = th;
    }
    let num = |k: &str| get(k).and_then(|v| v.trim().parse::<f64>().ok());
    let c: &mut TreemapConfig = &mut d.config;
    if let Some(v) = num("treemap.padding") {
        c.padding = v;
    }
    if let Some(v) = num("treemap.diagramPadding") {
        c.diagram_padding = v;
    }
    if let Some(v) = num("treemap.nodeWidth") {
        c.node_width = Some(v);
    }
    if let Some(v) = num("treemap.nodeHeight") {
        c.node_height = Some(v);
    }
    if let Some(v) = get("treemap.showValues") {
        c.show_values = v != "false";
    }
    if let Some(v) = get("treemap.useMaxWidth") {
        c.use_max_width = v == "true";
    }
    // mermaid's config `sanitize` drops strings that could carry markup.
    if let Some(v) = get("treemap.valueFormat")
        .filter(|v| !v.contains('<') && !v.contains('>') && !v.contains("url(data:"))
    {
        c.value_format = v.to_string();
    }
    Ok(d)
}

/// The sanitized `accDescr`, with the whitespace after each line break
/// dropped (`.replace(/\n\s+/g, "\n")`).
pub(super) fn acc_descr(t: &str) -> String {
    let s = super::xychart::sanitize(t);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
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

    fn parse_src(src: &str) -> Result<Treemap> {
        parse(src, src)
    }

    #[test]
    fn nests_items_by_indentation() {
        let d = parse_src(
            "treemap-beta\n\"Root\"\n    \"A\": 10\n    \"B\":::cls\n        \"C\" , 1,000.5 :::x\n  \"D\": 3\nclassDef cls fill:red,color:blue;\n",
        );
        // `"C" , 1,000.5 :::x`: the space before `:::` is a row's indentation,
        // which cannot be followed by `:::`.
        assert!(d.is_err());
        let d = parse_src(
            "treemap-beta\n\"Root\"\n    \"A\": 10\n    \"B\":::cls\n        \"C\" , 1,000.5:::x\n  \"D\": 3\nclassDef cls fill:red,color:blue;\n",
        )
        .unwrap();
        assert_eq!(d.nodes.len(), 1);
        let root = &d.nodes[0];
        let kids = root.children.as_ref().unwrap();
        assert_eq!(kids.len(), 3);
        assert_eq!(kids[0].value, Some(10.0));
        assert_eq!(kids[1].class_selector.as_deref(), Some("cls"));
        assert_eq!(
            kids[1].css_compiled_styles.as_deref(),
            Some(&["fill:red".to_string(), "color:blue".to_string()][..])
        );
        let c = &kids[1].children.as_ref().unwrap()[0];
        assert_eq!((c.name.as_str(), c.value), ("C", Some(1000.5)));
        assert_eq!(c.css_compiled_styles, None);
        assert_eq!(kids[2].name, "D");
    }

    #[test]
    fn trailing_spaces_indent_the_next_item() {
        let d = parse_src("treemap\n\"a\"\n  \"b\": 1   \n\"c\": 2").unwrap();
        // `"c"` has level 3, so it goes under `"a"` with `"b"`.
        assert_eq!(d.nodes.len(), 1);
        assert_eq!(d.nodes[0].children.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn reads_titles_and_accessibility_text() {
        let d = parse_src(
            "treemap\n  title  My   title  %% c\n  accTitle: x  y\n  accDescr {\n  line one\n   line two\n}\n\"a\":1",
        )
        .unwrap();
        assert_eq!(d.title.as_deref(), Some("My title"));
        assert_eq!(d.acc_title.as_deref(), Some("x y"));
        assert_eq!(d.acc_descr.as_deref(), Some("line one\nline two"));
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for src in [
            "treemapx\n\"a\": 1",
            "treemap\n\"a\":-1",
            "treemap\n\"a\": 1\n  @",
            "treemap\n\"a\":::title",
            "treemap\n\"a\": 1\n  ",
        ] {
            assert!(parse_src(src).is_err(), "{src:?} should not parse");
        }
    }

    #[test]
    fn reads_numbers_like_parse_float() {
        assert_eq!(parse_number("1,000.5"), 1000.5);
        assert_eq!(parse_number("1_000"), 1.0);
        assert_eq!(parse_number("1.2.3"), 1.2);
        assert_eq!(parse_number(".5"), 0.5);
        assert!(parse_number("...").is_nan());
        assert!(parse_number("_1").is_nan());
    }

    #[test]
    fn class_def_runs_on_to_the_next_line_without_styles() {
        // `\s+` crosses the line break, so the next line becomes the styles.
        let d = parse_src("treemap\nclassDef  c2\n\"a\": 1:::c1").unwrap();
        assert!(d.nodes.is_empty());
    }
}
