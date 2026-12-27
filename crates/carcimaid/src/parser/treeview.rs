//! Tree view parser: a port of mermaid 11.15's Langium `treeView` grammar
//! (`@mermaid-js/parser`) and of the bookkeeping in `treeView/db.ts`.
//!
//! The lexer is Chevrotain's as Langium builds it, as the treemap's is: line
//! breaks and `%%` comments are hidden, but a run of spaces and tabs is an
//! `INDENTATION` token wherever it is, and there may be one in front of each
//! name. Blanks at the end of a line therefore indent the next name, and are
//! an error where that has an indentation of its own, or where there is none.

use super::config;
use super::pie::keyword;
use super::treemap::{common, Common};
use crate::ir::{Theme, TreeViewDiagram, TreeViewNode};
use crate::{Error, Result};

const HEADER: &str = "treeView-beta";

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    AccDescr(String),
    AccTitle(String),
    /// Read, but not drawn.
    Title,
    Header,
    /// A run of spaces and tabs, by its length.
    Indent(usize),
    /// `STRING2`, without its quotes.
    Name(String),
}

fn describe(t: Option<&Tok>) -> String {
    match t {
        Some(Tok::AccDescr(_)) => "accDescr".into(),
        Some(Tok::AccTitle(_)) => "accTitle".into(),
        Some(Tok::Title) => "title".into(),
        Some(Tok::Header) => format!("`{HEADER}`"),
        Some(Tok::Indent(_)) => "indentation".into(),
        Some(Tok::Name(s)) => format!("\"{s}\""),
        None => "the end of the input".into(),
    }
}

/// The token at the start of `s` (`None` for a hidden one) and its length.
fn lex_one(s: &str) -> Option<(Option<Tok>, usize)> {
    // These take the blanks in front of them.
    if let Some((c, len)) = common(s) {
        let t = match c {
            Common::AccDescr(v) => Tok::AccDescr(v),
            Common::AccTitle(v) => Tok::AccTitle(v),
            Common::Title(_) => Tok::Title,
        };
        return Some((Some(t), len));
    }
    if keyword(s, HEADER) {
        return Some((Some(Tok::Header), HEADER.len()));
    }
    let blanks = s.len() - s.trim_start_matches([' ', '\t']).len();
    if blanks > 0 {
        return Some((Some(Tok::Indent(blanks)), blanks));
    }
    if s.starts_with("%%") {
        return Some((None, s.find('\n').unwrap_or(s.len())));
    }
    if s.starts_with('\n') {
        return Some((None, 1));
    }
    let quote = s.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let name = &s[1..][..s[1..].find(quote)?];
    Some((Some(Tok::Name(name.to_string())), name.len() + 2))
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let Some((tok, len)) = lex_one(&src[pos..]) else {
            let line = src[..pos].matches('\n').count() + 1;
            let ch = src[pos..].chars().next().unwrap_or(' ');
            return Err(Error::Parse(format!(
                "treeView: unexpected character `{ch}` on line {line}"
            )));
        };
        toks.extend(tok);
        pos += len;
    }
    Ok(toks)
}

/// The grammar's `TreeView`: the header, the title and accessibility
/// statements, then the names.
fn document(src: &str, d: &mut TreeViewDiagram) -> Result<()> {
    let unexpected = |wanted: &str, t: Option<&Tok>| {
        let found = describe(t);
        Err(Error::Parse(format!(
            "treeView: expected {wanted} but found {found}"
        )))
    };
    let mut toks = lex(src)?.into_iter().peekable();
    match toks.next() {
        Some(Tok::Header) => {}
        t => return unexpected("`treeView-beta`", t.as_ref()),
    }
    while let Some(t) =
        toks.next_if(|t| matches!(t, Tok::AccDescr(_) | Tok::AccTitle(_) | Tok::Title))
    {
        // An empty one leaves what is there.
        match t {
            Tok::AccDescr(v) if !v.is_empty() => {
                d.acc_descr = Some(super::treemap::acc_descr(&v));
            }
            Tok::AccTitle(v) if !v.is_empty() => {
                d.acc_title = Some(super::xychart::sanitize(&v).trim_start().to_string());
            }
            _ => {}
        }
    }
    // The indentations of the nodes that are still open.
    let mut open: Vec<usize> = Vec::new();
    while let Some(t) = toks.next() {
        let (indent, t) = match t {
            Tok::Indent(n) => (n, toks.next()),
            t => (0, Some(t)),
        };
        let Some(Tok::Name(name)) = t else {
            return unexpected("a quoted name", t.as_ref());
        };
        while open.last().is_some_and(|&o| o >= indent) {
            open.pop();
        }
        open.push(indent);
        d.nodes.push(TreeViewNode {
            depth: open.len(),
            name,
        });
    }
    Ok(())
}

/// Parse a tree view. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram text
/// with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<TreeViewDiagram> {
    let text = source.replace("\r\n", "\n").replace('\r', "\n");
    let text = super::ishikawa::remove_comments(&super::state::remove_directives(&text));
    let text = super::state::encode_entities(text.trim_start());
    let entries = config::entries(original);
    let get = |k: &str| config::get(&entries, k).map(str::trim);
    let num = |k: &str, default: f64| {
        get(&format!("treeView.{k}"))
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    };
    let css = |k: &str, default: &str| {
        get(&format!("themeVariables.treeView.{k}"))
            .filter(|v| !v.contains(['<', '>', '{', '}', ';']))
            .unwrap_or(default)
            .to_string()
    };
    let theme = get("theme").and_then(super::theme_from_str);
    let mut d = TreeViewDiagram {
        theme: theme.unwrap_or(Theme::Default),
        theme_explicit: theme.is_some(),
        theme_variables: config::theme_variables(&entries),
        label_font_size: css("labelFontSize", "16px"),
        label_color: css("labelColor", "black"),
        line_color: css("lineColor", "black"),
        row_indent: num("rowIndent", 10.0),
        padding_x: num("paddingX", 5.0),
        padding_y: num("paddingY", 5.0),
        line_thickness: num("lineThickness", 1.0),
        use_max_width: get("treeView.useMaxWidth") != Some("false"),
        ..TreeViewDiagram::default()
    };
    document(&text, &mut d)?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names with their depths.
    fn tree(s: &str) -> String {
        let nodes = parse(s, s).unwrap().nodes;
        let nodes: Vec<_> = nodes
            .iter()
            .map(|n| format!("{}{}", n.depth, n.name))
            .collect();
        nodes.join(" ")
    }

    fn fails(s: &str) -> bool {
        parse(s, s).is_err()
    }

    #[test]
    fn nests_by_indentation() {
        assert_eq!(
            tree("treeView-beta\n    \"a\"\n      'b'\n  \"c\"\n\t\t\t\"d\"\n   \"e\"\n\"f\""),
            "1a 2b 1c 2d 2e 1f"
        );
        assert_eq!(tree("treeView-beta \"a\"  \"b\" \"c\""), "1a 2b 1c");
        assert_eq!(tree("treeView-beta"), "");
    }

    #[test]
    fn blanks_indent_the_next_name() {
        assert_eq!(tree("treeView-beta\n\"a\"  \n\"b\"\n\n\"c\""), "1a 2b 1c");
        assert!(fails("treeView-beta\n\"a\" \n \"b\""));
        assert!(fails("treeView-beta\n\"a\"\n  \n \"b\""));
        assert!(fails("treeView-beta\n\"a\" "));
    }

    #[test]
    fn comments_take_the_blank_lines_before_them() {
        assert_eq!(
            tree("%% c\ntreeView-beta %% c\n\"a\"%% c\n  \n  %% c\n  \"b\""),
            "1a 2b"
        );
        assert!(fails("treeView-beta\n\"a\" %% c\n  \"b\""));
    }

    #[test]
    fn statements_come_before_the_names() {
        let s = "treeView-beta title T\n  accTitle: A  t\n accDescr {\n a\n  b }\n\"n\"";
        let d = parse(s, s).unwrap();
        assert_eq!(d.acc_title.as_deref(), Some("A t"));
        assert_eq!(d.acc_descr.as_deref(), Some("a\nb"));
        assert_eq!(d.nodes.len(), 1);
        assert!(fails("treeView-beta\n\"n\"\ntitle T"));
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for s in [
            "treeView-betas\n\"a\"",
            "treeView-beta\"a\"",
            "treeView-beta\n\"a\"\n  b",
            "treeView-beta\n\"a",
        ] {
            assert!(fails(s), "{s:?}");
        }
    }

    #[test]
    fn reads_the_configuration() {
        let s = "---\nconfig:\n  treeView:\n    rowIndent: 80\n    useMaxWidth: false\n  themeVariables:\n    treeView:\n      labelFontSize: '20px'\n      lineColor: a;b\n---\ntreeView-beta\n\"a\"";
        let Ok(crate::ir::Diagram::TreeView(d)) = super::super::parse(s) else {
            unreachable!()
        };
        assert_eq!(
            (d.row_indent, d.padding_x, d.use_max_width),
            (80.0, 5.0, false)
        );
        assert_eq!((&*d.label_font_size, &*d.line_color), ("20px", "black"));
    }
}
