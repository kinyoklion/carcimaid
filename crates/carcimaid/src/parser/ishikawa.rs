//! Ishikawa (fishbone) diagram parser: a port of mermaid 11.15's
//! `ishikawa.jison` and of the bookkeeping in `ishikawaDb.ts`.
//!
//! The first line is the effect, and the lines after it are its causes,
//! nested by their indentation. The grammar is stricter about blank lines
//! than that suggests: see [`document`].

use super::config;
use crate::ir::{IshikawaDiagram, IshikawaNode, Look, Theme};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    /// Blank lines, or a `%%` comment.
    SpaceLine,
    Header,
    Newline,
    /// Indentation: how many characters of it.
    Space(usize),
    Text(String),
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::SpaceLine => "a blank line".into(),
        Tok::Header => "`ishikawa`".into(),
        Tok::Newline => "a line break".into(),
        Tok::Space(_) => "indentation".into(),
        Tok::Text(t) => format!("`{}`", t.trim()),
        Tok::Eof => "the end of the input".into(),
    }
}

/// What JavaScript's `\s` and `trim` take for white space.
fn is_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// The length of the `ishikawa` or `ishikawa-beta` (in any case) `s` starts
/// with, where a word ends after it.
fn header_len(s: &str) -> Option<usize> {
    ["ishikawa-beta", "ishikawa"].into_iter().find_map(|kw| {
        let head = s.get(..kw.len())?;
        let ends = !s[kw.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        (head.eq_ignore_ascii_case(kw) && ends).then_some(kw.len())
    })
}

/// Whether mermaid takes a diagram whose first word is `word` for an Ishikawa
/// diagram.
pub(super) fn is_header(word: &str) -> bool {
    header_len(word).is_some()
}

/// mermaid's `cleanupComments`: `%%` comment lines go, with the blank lines
/// before them (which matter to some grammars).
pub(super) fn remove_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        // `rest` is at the start of a line.
        let body = rest.trim_start_matches(is_space);
        let end = body.find('\n').map_or(body.len(), |i| i + 1);
        let line = body[..end].trim_end_matches('\n');
        if !(line.starts_with("%%") && line.len() > 2 && !line.starts_with("%%{")) {
            out.push_str(&rest[..rest.len() - body.len() + end]);
        }
        rest = &body[end..];
    }
    out
}

fn tokens(src: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut rest = src;
    while !rest.is_empty() {
        let body = rest.trim_start_matches(is_space);
        let blank = &rest[..rest.len() - body.len()];
        let line = body.find('\n').unwrap_or(body.len());
        let (tok, len) = if body.starts_with("%%") {
            (Tok::SpaceLine, blank.len() + line)
        } else if blank.is_empty() {
            match header_len(body) {
                Some(n) => (Tok::Header, n),
                None => (Tok::Text(body[..line].to_string()), line),
            }
        } else {
            match blank.rfind('\n') {
                None => (Tok::Space(blank.chars().count()), blank.len()),
                // One line break on its own.
                Some(0) => (Tok::Newline, 1),
                Some(i) => (Tok::SpaceLine, i + 1),
            }
        };
        out.push(tok);
        rest = &rest[len..];
    }
    out.push(Tok::Eof);
    out
}

/// Builds the tree (`IshikawaDB`).
#[derive(Default)]
struct Tree {
    /// The nodes from the effect to the last cause, with their levels. The
    /// children of each are complete but for the next one here.
    open: Vec<(usize, IshikawaNode)>,
    /// The indentation of the first cause.
    base: Option<usize>,
}

impl Tree {
    fn add(&mut self, indent: usize, text: &str) {
        let node = IshikawaNode {
            text: crate::label::sanitize(text.trim_matches(is_space)),
            children: Vec::new(),
        };
        if self.open.is_empty() {
            self.open.push((0, node));
            return;
        }
        let base = *self.base.get_or_insert(indent);
        let level = (indent + 1).saturating_sub(base).max(1);
        while self.open.len() > 1 && self.open.last().is_some_and(|(l, _)| *l >= level) {
            self.close();
        }
        self.open.push((level, node));
    }

    /// Hand the last open node to its parent.
    fn close(&mut self) {
        if let Some((_, node)) = self.open.pop() {
            if let Some((_, parent)) = self.open.last_mut() {
                parent.children.push(node);
            }
        }
    }

    fn finish(mut self) -> Option<IshikawaNode> {
        while self.open.len() > 1 {
            self.close();
        }
        self.open.pop().map(|(_, root)| root)
    }
}

/// `ishikawa` and its `document`: statements that each end with a line
/// break or blank lines. Blank lines are a statement of their own where they
/// do not end one, and then have to be followed by an end too: right after
/// the header, or after a line break and a comment, they are an error.
fn document(src: &str) -> Result<Option<IshikawaNode>> {
    let mut toks = tokens(src).into_iter().peekable();
    let unexpected = |t: Option<Tok>, wanted: &str| {
        let found = describe(&t.unwrap_or(Tok::Eof));
        Err(Error::Parse(format!(
            "ishikawa: expected {wanted}, found {found}"
        )))
    };
    if toks.next_if_eq(&Tok::SpaceLine).is_some() {
        while toks
            .next_if(|t| matches!(t, Tok::SpaceLine | Tok::Newline))
            .is_some()
        {}
    }
    match toks.next() {
        Some(Tok::Header) => {}
        t => return unexpected(t, "`ishikawa`"),
    }
    toks.next_if_eq(&Tok::Newline);
    let mut tree = Tree::default();
    loop {
        match toks.next() {
            Some(Tok::Space(indent)) => {
                if let Some(Tok::Text(t)) = toks.next_if(|t| matches!(t, Tok::Text(_))) {
                    tree.add(indent, &t);
                }
            }
            Some(Tok::Text(t)) => tree.add(0, &t),
            Some(Tok::SpaceLine) => {}
            t => return unexpected(t, "the effect or a cause"),
        }
        match toks.next() {
            Some(Tok::Newline | Tok::SpaceLine | Tok::Eof) => {}
            t => return unexpected(t, "the end of the line"),
        }
        while toks
            .next_if(|t| matches!(t, Tok::Newline | Tok::Eof))
            .is_some()
        {}
        if toks.peek().is_none() {
            return Ok(tree.finish());
        }
    }
}

/// JavaScript's `parseInt` for a font size, but for a plain number, which the
/// configuration keeps as it is.
fn font_size(v: &str) -> Option<f64> {
    let v = v.trim();
    if let Some(n) = v.parse::<f64>().ok().filter(|n| n.is_finite()) {
        return Some(n);
    }
    let sign = usize::from(v.starts_with(['+', '-']));
    let digits = v[sign..].bytes().take_while(u8::is_ascii_digit).count();
    v[..sign + digits].parse().ok()
}

/// Parse an Ishikawa diagram. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram text
/// with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<IshikawaDiagram> {
    let text = source.replace("\r\n", "\n").replace('\r', "\n");
    let text = remove_comments(&super::state::remove_directives(&text));
    let text = super::state::encode_entities(text.trim_start_matches(is_space));
    let entries = config::entries(original);
    let get = |k: &str| config::get(&entries, k).map(str::trim);
    let theme = get("theme").and_then(super::theme_from_str);
    let seed = get("handDrawnSeed").and_then(|v| v.parse().ok());
    Ok(IshikawaDiagram {
        theme: theme.unwrap_or(Theme::Default),
        theme_explicit: theme.is_some(),
        theme_variables: config::theme_variables(&entries),
        look: get("look")
            .and_then(super::look_from_str)
            .unwrap_or(Look::Classic),
        // rough.js draws a random sketch for the seed 0.
        hand_drawn_seed: seed.filter(|&s| s != 0).unwrap_or(1),
        font_size: get("fontSize").map_or(16.0, |v| font_size(v).unwrap_or(14.0)),
        diagram_padding: get("ishikawa.diagramPadding")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(20.0),
        use_max_width: get("ishikawa.useMaxWidth") != Some("false"),
        // mermaid adds the last line break itself.
        root: document(&format!("{text}\n"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> IshikawaDiagram {
        parse(s, s).unwrap()
    }

    /// The tree written as `text(child child(…))`.
    fn tree(s: &str) -> String {
        fn write(n: &IshikawaNode) -> String {
            let children: Vec<String> = n.children.iter().map(write).collect();
            if children.is_empty() {
                n.text.clone()
            } else {
                format!("{}({})", n.text, children.join(" "))
            }
        }
        p(s).root.as_ref().map(write).unwrap_or_default()
    }

    fn fails(s: &str) -> bool {
        parse(s, s).is_err()
    }

    #[test]
    fn nests_by_indentation() {
        assert_eq!(
            tree("ishikawa-beta\n  E\n    A\n      a1\n        a2\n      a3\n    B\n"),
            "E(A(a1(a2) a3) B)"
        );
        // The effect's own indentation does not count, nor does going back
        // past the first cause's.
        assert_eq!(tree("ishikawa\n    E\nA\n  a\nB"), "E(A(a) B)");
        assert_eq!(tree("ishikawa\nE\n   A\n B\n    b\n   C"), "E(A B(b) C)");
        // A tab is one character.
        assert_eq!(tree("ishikawa\nE\n  A\n\tB\n\t\t\tC"), "E(A B(C))");
    }

    #[test]
    fn reads_the_header_in_any_case() {
        assert_eq!(tree("ISHIKAWA-Beta E\n A"), "E(A)");
        assert_eq!(tree("ishikawa-betaX\n A"), "-betaX(A)");
        assert!(is_header("Ishikawa-beta") && !is_header("ishikawa_beta"));
        // It is a keyword on every line.
        assert!(fails("ishikawa\n E\n  Ishikawa was here"));
    }

    #[test]
    fn blank_lines_only_end_statements() {
        assert_eq!(tree("ishikawa\n E\n\n  A\n \t\n\n  B\n\n"), "E(A B)");
        assert!(fails("ishikawa\n\n E"));
        assert_eq!(p("ishikawa\n").root, None);
        assert_eq!(tree("ishikawa\n E\n\n%% c\n  A\n%%\n  B"), "E(A B)");
        assert_eq!(tree("ishikawa\n E %% not a comment"), "E %% not a comment");
    }

    #[test]
    fn reads_the_configuration() {
        let source = "---\nconfig:\n  fontSize: 12.7px\n  look: handDrawn\n  ishikawa:\n    diagramPadding: 5\n    useMaxWidth: false\n---\nishikawa\n E";
        let Ok(crate::ir::Diagram::Ishikawa(d)) = super::super::parse(source) else {
            unreachable!()
        };
        assert_eq!(d.font_size, 12.0);
        assert_eq!(d.look, Look::HandDrawn);
        assert_eq!((d.diagram_padding, d.use_max_width), (5.0, false));
        assert_eq!(font_size("large"), None);
        assert_eq!(font_size("12.5"), Some(12.5));
    }
}
