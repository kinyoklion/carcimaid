//! Mindmap parser: a port of mermaid 11.15's jison `mindmap` grammar and of
//! `MindmapDB`'s `addNode` / `decorateNode`.
//!
//! The lexer is jison's (not flex): in the current start condition the rules
//! are tried in order and the first that matches wins. Indentation lexes as
//! `SPACELIST`, whose length is the node's level; a run of whitespace ending
//! in a line break is a `SPACELINE` (a blank line), and `%%` comments are
//! `SPACELINE`s too.
//!
//! The kanban grammar is a fork of this one (see [`Dialect`]), so its parser
//! ([`super::kanban`]) shares the lexer and the statement grammar.

use crate::ir::{Mindmap, MindmapConfig, MindmapNode, MindmapShape};
use crate::{Error, Result};

/// Which of the two jison grammars to lex and parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dialect {
    Mindmap,
    /// `kanban.jison`: the keyword is `kanban`, node ids stop at `@`, and a
    /// node can be followed by `@{ … }` shape data.
    Kanban,
}

impl Dialect {
    fn keyword(self) -> &'static str {
        match self {
            Dialect::Mindmap => "mindmap",
            Dialect::Kanban => "kanban",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    SpaceLine,
    Nl,
    /// The diagram keyword (`mindmap` or `kanban`).
    Mindmap,
    /// A piece of `@{ … }` shape data (kanban only).
    ShapeData(String),
    /// The lexer's `EOF` terminal (`$`), before the end of the input.
    Eof,
    SpaceList(usize),
    Icon(String),
    Class(String),
    DStart(String),
    Descr(String),
    DEnd(String),
    NodeId(String),
    /// The end of the input (`$end`).
    End,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Initial,
    Class,
    Icon,
    Node,
    NStr,
    NStr2,
    ShapeData,
    ShapeDataStr,
}

/// JavaScript's `\s`.
fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// JavaScript's `.`: anything but a line terminator.
fn is_dot(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The byte length of the longest prefix of `s` whose chars satisfy `f`.
fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.char_indices()
        .find(|&(_, c)| !f(c))
        .map_or(s.len(), |(i, _)| i)
}

fn lex(src: &str, dialect: Dialect) -> Result<Vec<Tok>> {
    let keyword = dialect.keyword();
    let kanban = dialect == Dialect::Kanban;
    let mut toks = Vec::new();
    let mut stack = vec![State::Initial];
    let mut at = 0;
    let mut eof_sent = false;
    loop {
        let s = &src[at..];
        let state = *stack.last().unwrap_or(&State::Initial);
        // (length consumed, token, state change)
        let mut push: Option<State> = None;
        let mut pop = false;
        let (len, tok) = match state {
            State::Initial => {
                let ws = run(s, is_space);
                if kanban && s.starts_with("@{") {
                    // `\@\{`, whose text is emptied.
                    push = Some(State::ShapeData);
                    (2, Some(Tok::ShapeData(String::new())))
                } else if s[ws..].starts_with("%%") {
                    // `\s*%%.*`
                    let rest = &s[ws + 2..];
                    (ws + 2 + run(rest, is_dot), Some(Tok::SpaceLine))
                } else if s.len() >= keyword.len()
                    && s.is_char_boundary(keyword.len())
                    && s[..keyword.len()].eq_ignore_ascii_case(keyword)
                    && !s[keyword.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    (keyword.len(), Some(Tok::Mindmap))
                } else if s.starts_with(":::") {
                    push = Some(State::Class);
                    (3, None)
                } else if s.len() >= 7
                    && s.is_char_boundary(7)
                    && s[..7].eq_ignore_ascii_case("::icon(")
                {
                    push = Some(State::Icon);
                    (7, None)
                } else if let Some(k) = s[..ws].rfind('\n').filter(|&k| k >= 1) {
                    // `[\s]+[\n]`: the whitespace up to its last line break.
                    (k + 1, Some(Tok::SpaceLine))
                } else if s.starts_with('\n') {
                    (run(s, |c| c == '\n'), Some(Tok::Nl))
                } else if let Some((d, n)) = ["-)", "(-", "))", ")", "((", "{{", "(", "["]
                    .iter()
                    .find(|d| s.starts_with(**d))
                    .map(|d| (*d, d.len()))
                {
                    push = Some(State::Node);
                    (n, Some(Tok::DStart(d.to_string())))
                } else if ws > 0 {
                    (ws, Some(Tok::SpaceList(s[..ws].chars().count())))
                } else {
                    let n = run(s, |c| {
                        !matches!(c, '(' | '[' | '\n' | ')' | '{' | '}') && !(kanban && c == '@')
                    });
                    if n > 0 {
                        (n, Some(Tok::NodeId(s[..n].to_string())))
                    } else if s.is_empty() {
                        if eof_sent {
                            toks.push(Tok::End);
                            return Ok(toks);
                        }
                        eof_sent = true;
                        (0, Some(Tok::Eof))
                    } else {
                        return Err(Error::Parse(format!(
                            "lexical error at {:?}",
                            s.chars().take(10).collect::<String>()
                        )));
                    }
                }
            }
            State::Class => {
                let n = run(s, is_dot);
                if n > 0 {
                    pop = true;
                    (n, Some(Tok::Class(s[..n].to_string())))
                } else if s.starts_with('\n') {
                    pop = true;
                    (1, None)
                } else {
                    return unexpected_end(s);
                }
            }
            State::Icon => {
                let n = run(s, |c| c != ')');
                if n > 0 {
                    (n, Some(Tok::Icon(s[..n].to_string())))
                } else if s.starts_with(')') {
                    pop = true;
                    (1, None)
                } else {
                    return unexpected_end(s);
                }
            }
            State::Node => {
                if s.starts_with("\"`") {
                    push = Some(State::NStr2);
                    (2, None)
                } else if s.starts_with('"') {
                    push = Some(State::NStr);
                    (1, None)
                } else if let Some(d) = ["))", ")", "]", "}}", "(-", "-)", "((", "("]
                    .iter()
                    .find(|d| s.starts_with(**d))
                {
                    pop = true;
                    (d.len(), Some(Tok::DEnd(d.to_string())))
                } else {
                    let n = run(s, |c| !matches!(c, ')' | ']' | '(' | '}'));
                    if n > 0 {
                        (n, Some(Tok::Descr(s[..n].to_string())))
                    } else {
                        // `.+(?!\(\()`: the rest of the line, short of a
                        // `((` that would follow it.
                        let line = run(s, is_dot);
                        let mut n = line;
                        while n > 0 && s[n..].starts_with("((") {
                            n = s[..n].char_indices().last().map_or(0, |(i, _)| i);
                        }
                        if n == 0 {
                            return unexpected_end(s);
                        }
                        (n, Some(Tok::Descr(s[..n].to_string())))
                    }
                }
            }
            State::NStr2 => {
                let n = run(s, |c| c != '`' && c != '"');
                if n > 0 {
                    (n, Some(Tok::Descr(s[..n].to_string())))
                } else if s.starts_with("`\"") {
                    pop = true;
                    (2, None)
                } else {
                    return unexpected_end(s);
                }
            }
            State::ShapeData => {
                if s.starts_with('"') {
                    push = Some(State::ShapeDataStr);
                    (1, Some(Tok::ShapeData("\"".into())))
                } else if s.starts_with('}') {
                    pop = true;
                    (1, None)
                } else {
                    let n = run(s, |c| !matches!(c, '}' | '^' | '"'));
                    if n == 0 {
                        return unexpected_end(s);
                    }
                    (n, Some(Tok::ShapeData(s[..n].to_string())))
                }
            }
            State::ShapeDataStr => {
                if s.starts_with('"') {
                    pop = true;
                    (1, Some(Tok::ShapeData("\"".into())))
                } else {
                    let n = run(s, |c| c != '"');
                    if n == 0 {
                        return unexpected_end(s);
                    }
                    // A line break and the indentation after it read as
                    // `<br/>`.
                    (n, Some(Tok::ShapeData(br_lines(&s[..n]))))
                }
            }
            State::NStr => {
                let n = run(s, |c| c != '"');
                if n > 0 {
                    (n, Some(Tok::Descr(s[..n].to_string())))
                } else if s.starts_with('"') {
                    pop = true;
                    (1, None)
                } else {
                    return unexpected_end(s);
                }
            }
        };
        at += len;
        if pop {
            stack.pop();
        }
        if let Some(p) = push {
            stack.push(p);
        }
        if let Some(t) = tok {
            toks.push(t);
        }
    }
}

/// `yytext.replace(/\n\s*/g, "<br/>")`.
fn br_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('\n') {
        out.push_str(&rest[..i]);
        out.push_str("<br/>");
        let after = &rest[i + 1..];
        rest = &after[run(after, is_space)..];
    }
    out.push_str(rest);
    out
}

fn unexpected_end<T>(s: &str) -> Result<T> {
    Err(Error::Parse(if s.is_empty() {
        "unexpected end of input".to_string()
    } else {
        format!(
            "lexical error at {:?}",
            s.chars().take(10).collect::<String>()
        )
    }))
}

/// A statement of the grammar.
pub(super) enum Stmt {
    /// A node, with the indentation in front of it.
    Node {
        indent: usize,
        id: String,
        descr: String,
        shape: MindmapShape,
        /// Its `@{ … }` shape data, the pieces joined (kanban only).
        shape_data: Option<String>,
    },
    Icon(String),
    Class(String),
    Blank,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    dialect: Dialect,
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.at).unwrap_or(&Tok::End)
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        self.at += 1;
        t
    }

    fn error<T>(&self) -> Result<T> {
        Err(Error::Parse(format!(
            "{}: parse error, unexpected {:?}",
            self.dialect.keyword(),
            self.peek()
        )))
    }

    /// `start: mindMap | spaceLines mindMap`, then the statements.
    fn document(&mut self) -> Result<Vec<Stmt>> {
        if *self.peek() == Tok::SpaceLine {
            self.bump();
            while matches!(self.peek(), Tok::SpaceLine | Tok::Nl) {
                self.bump();
            }
        }
        if self.bump() != Tok::Mindmap {
            self.at -= 1;
            return self.error();
        }
        if *self.peek() == Tok::Nl {
            self.bump();
        }
        // `mindMap: MINDMAP NL`: a mindmap without nodes.
        if matches!(self.peek(), Tok::Eof | Tok::End)
            && self.toks[self.at..]
                .iter()
                .all(|t| matches!(t, Tok::Eof | Tok::End))
        {
            return Ok(Vec::new());
        }
        let mut stmts = Vec::new();
        loop {
            stmts.push(self.statement()?);
            // `stop`: one of NL, EOF or SPACELINE, then any NLs and EOFs.
            match self.peek() {
                Tok::Nl | Tok::Eof | Tok::SpaceLine => {
                    self.bump();
                }
                _ => return self.error(),
            }
            while matches!(self.peek(), Tok::Nl | Tok::Eof) {
                self.bump();
            }
            if *self.peek() == Tok::End {
                return Ok(stmts);
            }
        }
    }

    fn statement(&mut self) -> Result<Stmt> {
        match self.peek().clone() {
            Tok::SpaceLine => {
                self.bump();
                Ok(Stmt::Blank)
            }
            Tok::Icon(i) => {
                self.bump();
                Ok(Stmt::Icon(i))
            }
            Tok::Class(c) => {
                self.bump();
                Ok(Stmt::Class(c))
            }
            Tok::SpaceList(n) => {
                self.bump();
                match self.peek().clone() {
                    Tok::Icon(i) => {
                        self.bump();
                        Ok(Stmt::Icon(i))
                    }
                    Tok::Class(c) => {
                        self.bump();
                        Ok(Stmt::Class(c))
                    }
                    Tok::DStart(_) | Tok::NodeId(_) => self.node(n),
                    Tok::SpaceLine | Tok::Nl | Tok::Eof => Ok(Stmt::Blank),
                    _ => self.error(),
                }
            }
            Tok::DStart(_) | Tok::NodeId(_) => self.node(0),
            _ => self.error(),
        }
    }

    /// `shapeData: shapeData SHAPE_DATA | SHAPE_DATA`, if one follows.
    fn shape_data(&mut self) -> Option<String> {
        let mut data: Option<String> = None;
        while let Tok::ShapeData(d) = self.peek().clone() {
            self.bump();
            data.get_or_insert_with(String::new).push_str(&d);
        }
        data
    }

    fn node(&mut self, indent: usize) -> Result<Stmt> {
        let id = match self.peek().clone() {
            Tok::NodeId(id) => {
                self.bump();
                if !matches!(self.peek(), Tok::DStart(_)) {
                    return Ok(Stmt::Node {
                        indent,
                        descr: id.clone(),
                        id,
                        shape: MindmapShape::Default,
                        shape_data: self.shape_data(),
                    });
                }
                Some(id)
            }
            _ => None,
        };
        let Tok::DStart(start) = self.bump() else {
            self.at -= 1;
            return self.error();
        };
        let Tok::Descr(descr) = self.bump() else {
            self.at -= 1;
            return self.error();
        };
        let Tok::DEnd(end) = self.bump() else {
            self.at -= 1;
            return self.error();
        };
        Ok(Stmt::Node {
            indent,
            id: id.unwrap_or_else(|| descr.clone()),
            descr,
            shape: shape_of(&start, &end),
            shape_data: self.shape_data(),
        })
    }
}

/// `MindmapDB.getType`.
fn shape_of(start: &str, end: &str) -> MindmapShape {
    match start {
        "[" => MindmapShape::Rect,
        "(" if end == ")" => MindmapShape::RoundedRect,
        "(" | ")" => MindmapShape::Cloud,
        "((" => MindmapShape::Circle,
        "))" => MindmapShape::Bang,
        "{{" => MindmapShape::Hexagon,
        _ => MindmapShape::Default,
    }
}

/// Lex and parse `source` (the diagram text after the frontmatter) into its
/// statements, after mermaid's preprocessing.
pub(super) fn statements(source: &str, dialect: Dialect) -> Result<Vec<Stmt>> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n").replace('\r', "\n"));
    let toks = lex(&text, dialect)
        .map_err(|e| Error::Parse(format!("{}: {}", dialect.keyword(), error_text(e))))?;
    Parser {
        toks,
        at: 0,
        dialect,
    }
    .document()
}

fn error_text(e: Error) -> String {
    match e {
        Error::Parse(m) => m,
        other => other.to_string(),
    }
}

/// Parse a mindmap. `original` is the full source (for the frontmatter and
/// init-directive config), `source` the diagram text after the frontmatter.
pub fn parse(original: &str, source: &str) -> Result<Mindmap> {
    let stmts = statements(source, Dialect::Mindmap)?;

    let sanitize = |t: &str| super::xychart::sanitize_with(t, decode_html);
    let mut nodes: Vec<MindmapNode> = Vec::new();
    let mut levels: Vec<i64> = Vec::new();
    let mut base: Option<i64> = None;
    for st in stmts {
        match st {
            Stmt::Node {
                indent,
                id,
                descr,
                shape,
                ..
            } => {
                let mut level = indent as i64;
                match base {
                    None => {
                        base = Some(level);
                        level = 0;
                    }
                    Some(b) => level -= b,
                }
                let parent = if nodes.is_empty() {
                    None
                } else {
                    let p = (0..nodes.len()).rev().find(|&i| levels[i] < level);
                    if p.is_none() {
                        return Err(Error::Parse(format!(
                            "There can be only one root. No parent could be found for (\"{}\")",
                            sanitize(&descr)
                        )));
                    }
                    p
                };
                let i = nodes.len();
                if let Some(p) = parent {
                    nodes[p].children.push(i);
                }
                nodes.push(MindmapNode {
                    node_id: sanitize(&id),
                    descr: sanitize(&descr),
                    shape,
                    level: level.max(0) as usize,
                    parent,
                    children: Vec::new(),
                    icon: None,
                    class: None,
                });
                levels.push(level);
            }
            Stmt::Icon(icon) => match nodes.last_mut() {
                Some(n) => n.icon = Some(sanitize(&icon)),
                None => {
                    return Err(Error::Parse(
                        "mindmap: an icon before the first node".into(),
                    ))
                }
            },
            Stmt::Class(class) => match nodes.last_mut() {
                Some(n) => n.class = Some(sanitize(&class)),
                None => {
                    return Err(Error::Parse(
                        "mindmap: a class before the first node".into(),
                    ))
                }
            },
            Stmt::Blank => {}
        }
    }

    let entries = super::config::entries(original);
    let num = |k: &str| super::config::get(&entries, k).and_then(|v| v.trim().parse::<f64>().ok());
    let mut config = MindmapConfig::default();
    if let Some(p) = num("mindmap.padding") {
        config.padding = p;
    }
    if let Some(w) = num("mindmap.maxNodeWidth") {
        config.max_node_width = w;
    }
    if let Some(v) = super::config::get(&entries, "mindmap.useMaxWidth") {
        config.use_max_width = v.trim() == "true";
    }
    Ok(Mindmap {
        theme: super::config::get(&entries, "theme")
            .and_then(super::theme_from_str)
            .unwrap_or_default(),
        nodes,
        config,
    })
}

/// Character references as the browser's HTML parser decodes them when
/// DOMPurify sanitizes a label: `&nbsp;` is a no-break space (which it writes
/// back as `&nbsp;`), and the common named references beyond the shared
/// table's are known too.
pub(super) fn decode_html(s: &str) -> String {
    const NAMED: &[(&str, char)] = &[
        ("&nbsp;", '\u{a0}'),
        ("&copy;", '©'),
        ("&reg;", '®'),
        ("&trade;", '™'),
        ("&hellip;", '…'),
        ("&mdash;", '—'),
        ("&ndash;", '–'),
        ("&laquo;", '«'),
        ("&raquo;", '»'),
        ("&lsquo;", '‘'),
        ("&rsquo;", '’'),
        ("&ldquo;", '“'),
        ("&rdquo;", '”'),
        ("&bull;", '•'),
        ("&middot;", '·'),
        ("&deg;", '°'),
        ("&plusmn;", '±'),
        ("&times;", '×'),
        ("&divide;", '÷'),
        ("&micro;", 'µ'),
        ("&para;", '¶'),
        ("&sect;", '§'),
        ("&cent;", '¢'),
        ("&pound;", '£'),
        ("&yen;", '¥'),
        ("&euro;", '€'),
        ("&larr;", '←'),
        ("&rarr;", '→'),
        ("&uarr;", '↑'),
        ("&darr;", '↓'),
        ("&harr;", '↔'),
        ("&le;", '≤'),
        ("&ge;", '≥'),
        ("&ne;", '≠'),
    ];
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    'scan: while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        for (name, c) in NAMED {
            if let Some(after) = tail.strip_prefix(name) {
                out.push(*c);
                rest = after;
                continue 'scan;
            }
        }
        // Anything else: one reference (or a bare `&`) as the shared table
        // decodes it.
        let end = tail[1..].find('&').map_or(tail.len(), |e| e + 1);
        out.push_str(&crate::text::decode_html_entities(&tail[..end]));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizing_decodes_named_references() {
        assert_eq!(
            super::super::xychart::sanitize_with(
                "x &copy; &nbsp; &quot; &amp;nbsp; y < z",
                decode_html
            ),
            "x © &nbsp; \" &amp;nbsp; y &lt; z"
        );
    }

    fn p(src: &str) -> Mindmap {
        parse(src, src).unwrap()
    }

    #[test]
    fn nests_by_indentation() {
        let m = p("mindmap\nroot\n  a((A))\n    b\n  c[C]\n  ::icon(fa fa-x)\n");
        let d: Vec<_> = m
            .nodes
            .iter()
            .map(|n| (n.descr.as_str(), n.shape, n.parent))
            .collect();
        assert_eq!(
            d,
            [
                ("root", MindmapShape::Default, None),
                ("A", MindmapShape::Circle, Some(0)),
                ("b", MindmapShape::Default, Some(1)),
                ("C", MindmapShape::Rect, Some(0)),
            ]
        );
        assert_eq!(m.nodes[3].icon.as_deref(), Some("fa fa-x"));
        assert_eq!(m.nodes[1].node_id, "a");
    }

    #[test]
    fn shapes() {
        let m = p("mindmap\nr))bang((\n  a)cloud(\n  b{{hex}}\n  c(round)\n  d(-x-)\n");
        let s: Vec<_> = m.nodes.iter().map(|n| n.shape).collect();
        assert_eq!(
            s,
            [
                MindmapShape::Bang,
                MindmapShape::Cloud,
                MindmapShape::Hexagon,
                MindmapShape::RoundedRect,
                MindmapShape::Default,
            ]
        );
    }

    #[test]
    fn blank_lines_and_comments() {
        let m = p("mindmap\nroot\n\n  %% note\n  a\n    \n  b\n");
        assert_eq!(m.nodes.len(), 3);
        assert_eq!(m.nodes[2].parent, Some(0));
    }

    #[test]
    fn strings_and_classes() {
        let m = p("mindmap\nroot[\"`**bold** text`\"]\n  a\n  :::urgent large\n");
        assert_eq!(m.nodes[0].descr, "**bold** text");
        assert_eq!(m.nodes[1].class.as_deref(), Some("urgent large"));
    }

    #[test]
    fn rejects_two_roots() {
        assert!(parse("mindmap\nroot\nother\n", "mindmap\nroot\nother\n").is_err());
        assert!(parse("mindmap\n  root\nother\n", "mindmap\n  root\nother\n").is_err());
    }
}
