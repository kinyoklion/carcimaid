//! Architecture parser: a port of mermaid 11.15's Langium `architecture`
//! grammar (`@mermaid-js/parser`) and of `ArchitectureDB`'s population and
//! validation.
//!
//! The lexer is Chevrotain's, as Langium builds it: whitespace first, then
//! the keywords (longest first, each giving way to a longer `ID`), then the
//! terminals in the order the grammars define them, the architecture
//! grammar's own (`ARROW_DIRECTION`, `ARROW_GROUP`, `ARROW_INTO`) before the
//! common ones. So an id starting with a capital `L`, `R`, `T` or `B` lexes
//! as a direction followed by the rest of the id, and fails to parse, as it
//! does in mermaid.

use super::treemap::{common, Common};
use crate::ir::{
    ArchDir, ArchEdge, ArchGroup, ArchNode, ArchNodeKind, Architecture, ArchitectureConfig,
};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    AccDescr(String),
    AccTitle(String),
    Title(String),
    /// `architecture-beta`.
    Header,
    Group,
    Service,
    Junction,
    In,
    Colon,
    /// `--`.
    DashDash,
    /// `-`.
    Dash,
    Dir(ArchDir),
    /// `{group}`.
    ArrowGroup,
    /// `<` or `>`.
    Into,
    /// `STRING`, converted.
    Str(String),
    Id(String),
    /// `ARCH_ICON`, converted.
    Icon(String),
    /// `ARCH_TITLE`, converted.
    ArchTitle(String),
    Newline,
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::AccDescr(_) => "accDescr".into(),
        Tok::AccTitle(_) => "accTitle".into(),
        Tok::Title(_) => "title".into(),
        Tok::Header => "`architecture-beta`".into(),
        Tok::Group => "`group`".into(),
        Tok::Service => "`service`".into(),
        Tok::Junction => "`junction`".into(),
        Tok::In => "`in`".into(),
        Tok::Colon => "`:`".into(),
        Tok::DashDash => "`--`".into(),
        Tok::Dash => "`-`".into(),
        Tok::Dir(d) => format!("`{}`", d.as_char()),
        Tok::ArrowGroup => "`{group}`".into(),
        Tok::Into => "an arrowhead".into(),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Id(s) => format!("`{s}`"),
        Tok::Icon(s) => format!("`({s})`"),
        Tok::ArchTitle(s) => format!("`[{s}]`"),
        Tok::Newline => "a line break".into(),
        Tok::Eof => "the end of the input".into(),
    }
}

/// A JavaScript `\w` character.
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The length of the `ID` terminal `/[\w]([-\w]*\w)?/` at `s`.
fn id_len(s: &str) -> usize {
    let b = s.as_bytes();
    if b.is_empty() || !is_word(b[0]) {
        return 0;
    }
    let run = b.iter().take_while(|&&c| is_word(c) || c == b'-').count();
    // backtrack to the last word character
    (1..=run).rev().find(|&i| is_word(b[i - 1])).unwrap_or(1)
}

/// The `STRING` terminal at `s` (`"…"` or `'…'` with backslash escapes),
/// with Langium's `convertString` value, and its length.
fn string_terminal(s: &str) -> Option<(String, usize)> {
    let q = s.chars().next().filter(|&c| c == '"' || c == '\'')?;
    let mut out = String::new();
    let mut chars = s.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        if c == q {
            return Some((out, i + 1));
        }
        if c == '\\' {
            let (_, e) = chars.next()?;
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

/// `ARCH_TITLE`: `/\[(?:"([^"\\]|\\.)*"|'([^'\\]|\\.)*'|[\w ]+)\]/`, with
/// the architecture value converter's value.
fn arch_title(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix('[')?;
    let inner_len = if rest.starts_with(['"', '\'']) {
        let q = rest.as_bytes()[0];
        let b = rest.as_bytes();
        let mut i = 1;
        loop {
            match b.get(i)? {
                b'\\' => {
                    b.get(i + 1)?;
                    i += 2;
                }
                &c if c == q => break i + 1,
                _ => i += 1,
            }
        }
    } else {
        let n = rest
            .bytes()
            .take_while(|&c| is_word(c) || c == b' ')
            .count();
        if n == 0 {
            return None;
        }
        n
    };
    if rest.as_bytes().get(inner_len) != Some(&b']') {
        return None;
    }
    let raw = &rest[..inner_len];
    let mut v = raw.trim();
    let quoted = v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')));
    let value = if quoted {
        v = &v[1..v.len() - 1];
        v.replace("\\\"", "\"").replace("\\'", "'")
    } else {
        v.to_string()
    };
    Some((value.trim().to_string(), inner_len + 2))
}

/// `ARCH_ICON`: `/\([\w-:]+\)/`, without the parentheses.
fn arch_icon(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix('(')?;
    let n = rest
        .bytes()
        .take_while(|&c| is_word(c) || c == b'-' || c == b':')
        .count();
    if n == 0 || rest.as_bytes().get(n) != Some(&b')') {
        return None;
    }
    Some((rest[..n].trim().to_string(), n + 2))
}

const KEYWORDS: [(&str, Tok); 5] = [
    ("architecture-beta", Tok::Header),
    ("junction", Tok::Junction),
    ("service", Tok::Service),
    ("group", Tok::Group),
    ("in", Tok::In),
];

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let s = &src[pos..];
        let (tok, len) = if s.starts_with([' ', '\t']) {
            (None, s.len() - s.trim_start_matches([' ', '\t']).len())
        } else if s.starts_with("%%") {
            (None, s.find(['\n', '\r']).unwrap_or(s.len()))
        } else if let Some(k) = KEYWORDS.iter().find(|(k, _)| s.starts_with(k)) {
            // a longer `ID` wins over the keyword
            let n = id_len(s);
            if n > k.0.len() {
                (Some(Tok::Id(s[..n].to_string())), n)
            } else {
                (Some(k.1.clone()), k.0.len())
            }
        } else if s.starts_with("--") {
            (Some(Tok::DashDash), 2)
        } else if s.starts_with(':') {
            (Some(Tok::Colon), 1)
        } else if s.starts_with('-') {
            (Some(Tok::Dash), 1)
        } else if let Some(d) = match s.as_bytes()[0] {
            b'L' => Some(ArchDir::L),
            b'R' => Some(ArchDir::R),
            b'T' => Some(ArchDir::T),
            b'B' => Some(ArchDir::B),
            _ => None,
        } {
            (Some(Tok::Dir(d)), 1)
        } else if s.starts_with("{group}") {
            (Some(Tok::ArrowGroup), 7)
        } else if s.starts_with(['<', '>']) {
            (Some(Tok::Into), 1)
        } else if let Some((c, n)) = common(s) {
            let t = match c {
                Common::AccDescr(v) => Tok::AccDescr(v),
                Common::AccTitle(v) => Tok::AccTitle(v),
                Common::Title(v) => Tok::Title(v),
            };
            (Some(t), n)
        } else if let Some((v, n)) = string_terminal(s) {
            (Some(Tok::Str(v)), n)
        } else if id_len(s) > 0 {
            let n = id_len(s);
            (Some(Tok::Id(s[..n].to_string())), n)
        } else if s.starts_with("\r\n") {
            (Some(Tok::Newline), 2)
        } else if s.starts_with('\n') {
            (Some(Tok::Newline), 1)
        } else if let Some((v, n)) = arch_icon(s) {
            (Some(Tok::Icon(v)), n)
        } else if let Some((v, n)) = arch_title(s) {
            (Some(Tok::ArchTitle(v)), n)
        } else {
            let line = src[..pos].matches('\n').count() + 1;
            let ch = s.chars().next().unwrap_or(' ');
            return Err(Error::Parse(format!(
                "architecture: unexpected character `{ch}` on line {line}"
            )));
        };
        if let Some(t) = tok {
            toks.push(t);
        }
        pos += len;
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

#[derive(Default)]
struct Ast {
    acc_title: Option<String>,
    acc_descr: Option<String>,
    groups: Vec<ArchGroup>,
    /// Services, then junctions, each as written.
    services: Vec<ArchNode>,
    junctions: Vec<ArchNode>,
    edges: Vec<ArchEdge>,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.at.min(self.toks.len() - 1)]
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.at < self.toks.len() - 1 {
            self.at += 1;
        }
        t
    }

    fn err<T>(&self, expected: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "architecture: expected {expected} but found {}",
            describe(self.peek())
        )))
    }

    fn id(&mut self) -> Result<String> {
        match self.peek() {
            Tok::Id(s) => {
                let s = s.clone();
                self.bump();
                Ok(s)
            }
            _ => self.err("an id"),
        }
    }

    fn dir(&mut self) -> Result<ArchDir> {
        match self.peek() {
            Tok::Dir(d) => {
                let d = *d;
                self.bump();
                Ok(d)
            }
            _ => self.err("a direction (L, R, T or B)"),
        }
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<()> {
        match self.peek() {
            Tok::Eof => Ok(()),
            Tok::Newline => {
                while self.eat(&Tok::Newline) {}
                Ok(())
            }
            _ => self.err("a line break"),
        }
    }

    fn parent(&mut self) -> Result<Option<String>> {
        if self.eat(&Tok::In) {
            Ok(Some(self.id()?))
        } else {
            Ok(None)
        }
    }

    fn title(&mut self) -> Option<String> {
        match self.peek() {
            Tok::ArchTitle(t) => {
                let t = t.clone();
                self.bump();
                Some(t)
            }
            _ => None,
        }
    }

    fn icon(&mut self) -> Option<String> {
        match self.peek() {
            Tok::Icon(t) => {
                let t = t.clone();
                self.bump();
                Some(t)
            }
            _ => None,
        }
    }

    fn document(&mut self) -> Result<Ast> {
        let mut ast = Ast::default();
        while self.eat(&Tok::Newline) {}
        if !self.eat(&Tok::Header) {
            return self.err("`architecture-beta`");
        }
        loop {
            match self.peek().clone() {
                Tok::Eof => return Ok(ast),
                Tok::Newline => {
                    self.bump();
                }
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
                Tok::Title(_) => {
                    // architecture diagrams draw no title
                    self.bump();
                    self.eol()?;
                }
                Tok::Group => {
                    self.bump();
                    let id = self.id()?;
                    let icon = self.icon();
                    let title = self.title();
                    let parent = self.parent()?;
                    self.eol()?;
                    ast.groups.push(ArchGroup {
                        id,
                        icon,
                        title,
                        parent,
                    });
                }
                Tok::Service => {
                    self.bump();
                    let id = self.id()?;
                    let (mut icon, mut icon_text) = (None, None);
                    match self.peek().clone() {
                        Tok::Str(s) => {
                            self.bump();
                            icon_text = Some(s);
                        }
                        Tok::Icon(s) => {
                            self.bump();
                            icon = Some(s);
                        }
                        _ => {}
                    }
                    let title = self.title();
                    let parent = self.parent()?;
                    self.eol()?;
                    ast.services.push(ArchNode {
                        id,
                        kind: ArchNodeKind::Service {
                            icon,
                            icon_text,
                            title,
                        },
                        parent,
                    });
                }
                Tok::Junction => {
                    self.bump();
                    let id = self.id()?;
                    let parent = self.parent()?;
                    self.eol()?;
                    ast.junctions.push(ArchNode {
                        id,
                        kind: ArchNodeKind::Junction,
                        parent,
                    });
                }
                Tok::Id(_) => {
                    let e = self.edge()?;
                    ast.edges.push(e);
                }
                _ => return self.err("a statement"),
            }
        }
    }

    fn edge(&mut self) -> Result<ArchEdge> {
        let lhs = self.id()?;
        let lhs_group = self.eat(&Tok::ArrowGroup);
        if !self.eat(&Tok::Colon) {
            return self.err("`:`");
        }
        let lhs_dir = self.dir()?;
        let lhs_into = self.eat(&Tok::Into);
        let mut title = None;
        if !self.eat(&Tok::DashDash) {
            if !self.eat(&Tok::Dash) {
                return self.err("`--` or `-[label]-`");
            }
            match self.title() {
                Some(t) => title = Some(t),
                None => return self.err("an edge label"),
            }
            if !self.eat(&Tok::Dash) {
                return self.err("`-`");
            }
        }
        let rhs_into = self.eat(&Tok::Into);
        let rhs_dir = self.dir()?;
        if !self.eat(&Tok::Colon) {
            return self.err("`:`");
        }
        let rhs = self.id()?;
        let rhs_group = self.eat(&Tok::ArrowGroup);
        self.eol()?;
        Ok(ArchEdge {
            lhs,
            lhs_dir,
            lhs_into,
            lhs_group,
            rhs,
            rhs_dir,
            rhs_into,
            rhs_group,
            title,
        })
    }
}

/// The order JavaScript enumerates an object's own string keys in: array
/// indices ascending, then the rest as inserted.
fn js_key_order<T>(items: Vec<T>, key: impl Fn(&T) -> &str) -> Vec<T> {
    let keys: Vec<String> = items.iter().map(|i| key(i).to_string()).collect();
    let order = crate::layout::fcose::js_key_order(&keys);
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

fn db_err<T>(msg: String) -> Result<T> {
    Err(Error::Parse(format!("architecture: {msg}")))
}

/// Parse an architecture diagram. `original` is the full source (for the
/// configuration); `source` is the diagram text with the frontmatter
/// stripped.
pub fn parse(original: &str, source: &str) -> Result<Architecture> {
    let text = source.replace("\r\n", "\n").replace('\r', "\n");
    let toks = lex(&text)?;
    let ast = Parser { toks, at: 0 }.document()?;

    // ArchitectureDB: groups, then services, then junctions, then edges.
    // (registered id → is a group)
    let mut registered: Vec<(String, bool)> = Vec::new();
    let lookup = |reg: &[(String, bool)], id: &str| reg.iter().find(|(k, _)| k == id).map(|r| r.1);
    for (kind, id, parent, is_group) in ast
        .groups
        .iter()
        .map(|g| ("group", &g.id, &g.parent, true))
        .chain(
            ast.services
                .iter()
                .map(|s| ("service", &s.id, &s.parent, false)),
        )
        .chain(
            ast.junctions
                .iter()
                .map(|j| ("junction", &j.id, &j.parent, false)),
        )
    {
        if let Some(g) = lookup(&registered, id) {
            let other = if g { "group" } else { "node" };
            return db_err(format!(
                "The {kind} id [{id}] is already in use by another {other}"
            ));
        }
        if let Some(p) = parent {
            if p == id {
                return db_err(format!("The {kind} [{id}] cannot be placed within itself"));
            }
            match lookup(&registered, p) {
                None => {
                    return db_err(format!(
                        "The {kind} [{id}]'s parent does not exist. Please make sure the parent is created before this {kind}"
                    ))
                }
                Some(false) => return db_err(format!("The {kind} [{id}]'s parent is not a group")),
                Some(true) => {}
            }
        }
        registered.push((id.clone(), is_group));
    }
    let mut nodes: Vec<ArchNode> = ast.services;
    nodes.extend(ast.junctions);
    let node_parent = |id: &str| -> Option<Option<String>> {
        nodes.iter().find(|n| n.id == id).map(|n| n.parent.clone())
    };
    for e in &ast.edges {
        for (side, id) in [("left", &e.lhs), ("right", &e.rhs)] {
            if lookup(&registered, id).is_none() {
                return db_err(format!(
                    "The {side}-hand id [{id}] does not yet exist. Please create the service/group before declaring an edge to it."
                ));
            }
        }
        // `this.nodes[id].in` on a group id is a TypeError.
        let (Some(lp), Some(rp)) = (node_parent(&e.lhs), node_parent(&e.rhs)) else {
            return db_err("an edge cannot connect to a group".into());
        };
        let same = matches!((&lp, &rp), (Some(a), Some(b)) if a == b);
        if e.lhs_group && same {
            return db_err(format!(
                "The left-hand id [{}] is modified to traverse the group boundary, but the edge does not pass through two groups.",
                e.lhs
            ));
        }
        if e.rhs_group && same {
            return db_err(format!(
                "The right-hand id [{}] is modified to traverse the group boundary, but the edge does not pass through two groups.",
                e.rhs
            ));
        }
    }

    let mut d = Architecture {
        groups: js_key_order(ast.groups, |g| &g.id),
        nodes: js_key_order(nodes, |n| &n.id),
        edges: ast.edges,
        ..Architecture::default()
    };
    let sanitize = super::xychart::sanitize;
    d.acc_title = ast
        .acc_title
        .filter(|t| !t.is_empty())
        .map(|t| sanitize(&t).trim_start().to_string());
    d.acc_descr = ast
        .acc_descr
        .filter(|t| !t.is_empty())
        .map(|t| super::treemap::acc_descr(&t));

    let entries = super::config::entries(original);
    let get = |k: &str| super::config::get(&entries, k);
    if let Some(th) = get("theme").and_then(super::theme_from_str) {
        d.theme = th;
    }
    let num = |k: &str| get(k).and_then(|v| v.trim().parse::<f64>().ok());
    let c: &mut ArchitectureConfig = &mut d.config;
    if let Some(v) = num("architecture.padding") {
        c.padding = v;
    }
    if let Some(v) = num("architecture.iconSize") {
        c.icon_size = v;
    }
    if let Some(v) = num("architecture.fontSize") {
        c.font_size = v;
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Result<Architecture> {
        parse(src, src)
    }

    #[test]
    fn parses_groups_services_junctions_and_edges() {
        let d = p("architecture-beta\n group g(cloud)[\"Quoted [x] title\"]\n service s1 \"Some text\" [T] in g\n service s2(aws:lambda)[\"a\\\"b\"]\n s1{group}:B <--> T:s2\n junction j1\n s2:L -[edge label]- R:j1\n").unwrap();
        assert_eq!(d.groups[0].title.as_deref(), Some("Quoted [x] title"));
        assert_eq!(d.groups[0].icon.as_deref(), Some("cloud"));
        assert_eq!(
            d.nodes[0].kind,
            ArchNodeKind::Service {
                icon: None,
                icon_text: Some("Some text".into()),
                title: Some("T".into())
            }
        );
        assert_eq!(
            d.nodes[1].kind,
            ArchNodeKind::Service {
                icon: Some("aws:lambda".into()),
                icon_text: None,
                title: Some("a\"b".into())
            }
        );
        assert_eq!(d.nodes[2].kind, ArchNodeKind::Junction);
        let e = &d.edges[0];
        assert!(e.lhs_group && e.lhs_into && e.rhs_into && !e.rhs_group);
        assert_eq!((e.lhs_dir, e.rhs_dir), (ArchDir::B, ArchDir::T));
        assert_eq!(d.edges[1].title.as_deref(), Some("edge label"));
    }

    #[test]
    fn ids_starting_with_a_capital_direction_fail_as_in_mermaid() {
        assert!(p("architecture-beta\n service Router(server)[R]\n").is_err());
        assert!(p("architecture-beta\n service t1[x]\n service l2[y]\n t1:L -- R:l2\n").is_ok());
    }

    #[test]
    fn keywords_give_way_to_longer_ids() {
        let d = p("architecture-beta\n service inbox[x]\n service group1[y]\n service internet(internet)[z]\n").unwrap();
        let ids: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["inbox", "group1", "internet"]);
    }

    #[test]
    fn nodes_follow_javascript_key_order() {
        let d = p(
            "architecture-beta\n junction 5\n service a1-b_c[x]\n service 2a[y]\n service 2[z]\n",
        )
        .unwrap();
        let ids: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["2", "5", "a1-b_c", "2a"]);
    }

    #[test]
    fn titles_trim_and_unquote() {
        let d = p(
            "architecture-beta\n service a[ spaced  out ]\n service b['single q']\n service c[ ]\n",
        )
        .unwrap();
        let titles: Vec<Option<&str>> = d
            .nodes
            .iter()
            .map(|n| match &n.kind {
                ArchNodeKind::Service { title, .. } => title.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(titles, [Some("spaced  out"), Some("single q"), Some("")]);
    }

    #[test]
    fn rejects_what_the_db_rejects() {
        assert!(p("architecture-beta\n service a[x]\n service a[y]\n").is_err());
        assert!(p("architecture-beta\n service a[x] in g\n").is_err());
        assert!(p("architecture-beta\n service a[x]\n service b[y] in a\n").is_err());
        assert!(p("architecture-beta\n service a[x]\n a:L -- R:b\n").is_err());
        assert!(p("architecture-beta\n group g[x]\n service a[x] in g\n a:L -- R:g\n").is_err());
        assert!(p("architecture-beta\n group g[x]\n service a[x] in g\n service b[x] in g\n a{group}:L -- R:b\n").is_err());
        assert!(p("architecture-beta\n service a[API-Gateway]\n").is_err());
    }
}
