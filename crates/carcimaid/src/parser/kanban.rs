//! Kanban parser: a port of mermaid 11.15's jison `kanban` grammar (a fork
//! of the mindmap grammar, whose lexer and statement parser it shares, see
//! [`super::mindmap::Dialect`]) and of `kanbanDb`'s `addNode`,
//! `getSection` and `decorateNode`.
//!
//! The first node's indentation is the section level: a node indented the
//! same as the last section starts a new section, and any other node is an
//! item of the last section. A node's `@{ … }` shape data is YAML (read with
//! js-yaml's JSON schema) that can set its `label`, `ticket`, `assigned`,
//! `priority` and `icon`.

use super::mindmap::{self, decode_html, Dialect, Stmt};
use crate::ir::{Kanban, KanbanConfig, KanbanNode, Theme};
use crate::{Error, Result};

/// Parse a kanban board. `original` is the full source (for the frontmatter
/// and init-directive config), `source` the diagram text after the
/// frontmatter.
pub fn parse(original: &str, source: &str) -> Result<Kanban> {
    let stmts = mindmap::statements(source, Dialect::Kanban)?;
    let sanitize = |t: &str| super::xychart::sanitize_with(t, decode_html);

    let mut nodes: Vec<KanbanNode> = Vec::new();
    // `kbn<n>` ids for nodes whose id sanitizes to nothing.
    let mut cnt = 0;
    for st in stmts {
        match st {
            Stmt::Node {
                indent,
                id,
                descr,
                shape_data,
                ..
            } => {
                let id = match sanitize(&id) {
                    id if id.is_empty() => {
                        cnt += 1;
                        format!("kbn{}", cnt - 1)
                    }
                    id => id,
                };
                let mut node = KanbanNode {
                    id,
                    label: sanitize(&descr),
                    level: indent,
                    ..KanbanNode::default()
                };
                if let Some(data) = shape_data {
                    apply_metadata(&mut node, &data)?;
                }
                node.section = section_of(&nodes, indent)?.map(|s| nodes[s].id.clone());
                nodes.push(node);
            }
            Stmt::Icon(icon) => match nodes.last_mut() {
                Some(n) => n.icon = Some(sanitize(&icon)),
                None => return Err(Error::Parse("kanban: an icon before the first node".into())),
            },
            // A class is kept on the node, but never drawn.
            Stmt::Class(_) => {
                if nodes.is_empty() {
                    return Err(Error::Parse("kanban: a class before the first node".into()));
                }
            }
            Stmt::Blank => {}
        }
    }

    let entries = super::config::entries(original);
    let get = |k: &str| super::config::get(&entries, k).map(str::trim);
    let num = |k: &str| get(k).and_then(|v| v.parse::<f64>().ok());
    let mut config = KanbanConfig::default();
    // `conf.kanban.sectionWidth || 200`.
    if let Some(w) = num("kanban.sectionWidth").filter(|w| *w != 0.0 && !w.is_nan()) {
        config.section_width = w;
    }
    if let Some(u) = get("kanban.ticketBaseUrl") {
        config.ticket_base_url = unquote(u).to_string();
    }
    // The renderer pads and sizes the drawing with the mindmap's options.
    if let Some(p) = num("mindmap.padding") {
        config.padding = p;
    }
    if let Some(v) = get("mindmap.useMaxWidth") {
        config.use_max_width = v == "true";
    }
    let theme = get("theme").and_then(super::theme_from_str);
    Ok(Kanban {
        theme_explicit: theme.is_some(),
        theme: theme.unwrap_or(Theme::Default),
        nodes,
        config,
    })
}

/// A configuration string, without the quotes a JSON or YAML source may
/// leave on it.
fn unquote(v: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = v.strip_prefix(q).and_then(|r| r.strip_suffix(q)) {
            return inner;
        }
    }
    v
}

/// `getSection(level)`: the section a node at `level` belongs to (the last
/// one written), or `None` when it starts a section itself.
fn section_of(nodes: &[KanbanNode], level: usize) -> Result<Option<usize>> {
    let Some(first) = nodes.first() else {
        return Ok(None);
    };
    let section_level = first.level;
    let mut last = None;
    for (i, n) in nodes.iter().enumerate().rev() {
        if n.level == section_level && last.is_none() {
            last = Some(i);
        }
        if n.level < section_level {
            return Err(Error::Parse(format!(
                "Items without section detected, found section (\"{}\")",
                n.label
            )));
        }
    }
    Ok(match last {
        Some(i) if nodes[i].level == level => None,
        other => other,
    })
}

/// A YAML value, as js-yaml's JSON schema resolves it: a scalar, or a
/// sequence of values (mappings are not accepted as values).
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Seq(Vec<Value>),
}

impl Value {
    /// JavaScript truthiness.
    fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(n) => *n != 0.0 && !n.is_nan(),
            Value::Str(s) => !s.is_empty(),
            Value::Seq(_) => true,
        }
    }

    /// `String(value)`.
    fn to_js_string(&self) -> String {
        match self {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Num(n) => crate::layout::xychart::js_num(*n),
            Value::Str(s) => s.clone(),
            // `Array.prototype.toString`: the items joined with `,`, a
            // null item as nothing.
            Value::Seq(items) => items
                .iter()
                .map(|v| match v {
                    Value::Null => String::new(),
                    v => v.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
        }
    }
}

/// `addNode`'s handling of the node's shape data.
fn apply_metadata(node: &mut KanbanNode, data: &str) -> Result<()> {
    let doc = metadata(data)?;
    let get = |k: &str| doc.iter().find(|(key, _)| key == k).map(|(_, v)| v);
    if let Some(Value::Str(shape)) = get("shape") {
        if *shape != shape.to_lowercase() || shape.contains('_') {
            return Err(Error::Parse(format!(
                "No such shape: {shape}. Shape names should be lowercase."
            )));
        }
    }
    let set = |k: &str| get(k).filter(|v| v.truthy()).map(Value::to_js_string);
    if let Some(label) = set("label") {
        node.label = label;
    }
    if let Some(icon) = set("icon") {
        node.icon = Some(icon);
    }
    if let Some(assigned) = set("assigned") {
        node.assigned = Some(assigned);
    }
    if let Some(ticket) = set("ticket") {
        node.ticket = Some(ticket);
    }
    if let Some(priority) = set("priority") {
        node.priority = Some(priority);
    }
    Ok(())
}

/// Read shape data as `addNode` loads it: on one line it is the body of a
/// flow mapping (`{ key: value, … }`), over several a block mapping.
fn metadata(data: &str) -> Result<Vec<(String, Value)>> {
    let entries = if data.contains('\n') {
        block_mapping(data)?
    } else {
        let mut r = Reader {
            s: data.as_bytes(),
            pos: 0,
        };
        r.flow_entries()?
    };
    for (i, (k, _)) in entries.iter().enumerate() {
        if entries[..i].iter().any(|(other, _)| other == k) {
            return Err(yaml_error(&format!("duplicated mapping key ({k})")));
        }
    }
    Ok(entries)
}

fn yaml_error(m: &str) -> Error {
    Error::Parse(format!("kanban: shape data: {m}"))
}

/// A block mapping: one `key: value` per line, all indented alike. A key
/// with no value on its line can take a block sequence (`- item` lines,
/// indented at least as far as the key).
fn block_mapping(data: &str) -> Result<Vec<(String, Value)>> {
    let mut out = Vec::new();
    let mut indent = None;
    let lines: Vec<&str> = data
        .lines()
        .filter(|l| {
            let b = l.trim_start();
            !b.is_empty() && !b.starts_with('#')
        })
        .collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let body = line.trim_start();
        let ind = line.len() - body.len();
        if *indent.get_or_insert(ind) != ind {
            return Err(yaml_error("bad indentation of a mapping entry"));
        }
        let mut r = Reader {
            s: body.as_bytes(),
            pos: 0,
        };
        let key = r.scalar(false)?;
        r.skip_inline_space();
        if !r.eat(b':') {
            // A lone scalar is a document that is not a mapping.
            if out.is_empty() && data.lines().filter(|l| !l.trim().is_empty()).count() == 1 {
                return Ok(Vec::new());
            }
            return Err(yaml_error("can not read a block mapping entry"));
        }
        r.skip_inline_space();
        let value = if r.at_end() || r.peek() == Some(b'#') {
            let mut items = Vec::new();
            while let Some(next) = lines.get(i) {
                let item = next.trim_start();
                let item_ind = next.len() - item.len();
                let rest = match item.strip_prefix('-') {
                    Some(rest) if rest.is_empty() || rest.starts_with([' ', '\t']) => rest,
                    _ => break,
                };
                if item_ind < ind {
                    break;
                }
                if items.is_empty() || item_ind == items_indent(&lines, i - items.len()) {
                    i += 1;
                } else {
                    return Err(yaml_error("bad indentation of a sequence entry"));
                }
                let mut ir = Reader {
                    s: rest.trim_start().as_bytes(),
                    pos: 0,
                };
                let v = if ir.at_end() || ir.peek() == Some(b'#') {
                    Value::Null
                } else {
                    ir.scalar(false)?
                };
                ir.skip_inline_space();
                if !(ir.at_end() || ir.peek() == Some(b'#')) {
                    return Err(yaml_error("can not read a block sequence entry"));
                }
                items.push(v);
            }
            if items.is_empty() {
                Value::Null
            } else {
                Value::Seq(items)
            }
        } else {
            r.scalar(false)?
        };
        r.skip_inline_space();
        if !(r.at_end() || r.peek() == Some(b'#')) {
            return Err(yaml_error(
                "end of the stream or a document separator is expected",
            ));
        }
        out.push((key.to_js_string(), value));
    }
    Ok(out)
}

/// The indentation of the sequence item on `lines[first]`.
fn items_indent(lines: &[&str], first: usize) -> usize {
    let l = lines[first];
    l.len() - l.trim_start().len()
}

/// A byte cursor over YAML text.
struct Reader<'a> {
    s: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.s.len()
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn skip_inline_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    /// Whitespace, line breaks and comments.
    fn skip_space(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.pos += 1,
                Some(b'#') => {
                    while !matches!(self.peek(), None | Some(b'\n')) {
                        self.pos += 1;
                    }
                }
                _ => return,
            }
        }
    }

    /// The entries of `{ … }` (the braces are implied).
    fn flow_entries(&mut self) -> Result<Vec<(String, Value)>> {
        let mut out = Vec::new();
        loop {
            self.skip_space();
            if self.at_end() {
                return Ok(out);
            }
            let key = self.scalar(true)?;
            self.skip_space();
            let value = if self.eat(b':') {
                self.skip_space();
                if matches!(self.peek(), None | Some(b',')) {
                    Value::Null
                } else {
                    self.scalar(true)?
                }
            } else {
                Value::Null
            };
            self.skip_space();
            out.push((key.to_js_string(), value));
            if self.at_end() {
                return Ok(out);
            }
            if !self.eat(b',') {
                return Err(yaml_error("missed comma between flow collection entries"));
            }
        }
    }

    /// The items of a flow sequence, after its `[`.
    fn flow_sequence(&mut self) -> Result<Value> {
        let mut items = Vec::new();
        loop {
            self.skip_space();
            if self.eat(b']') {
                return Ok(Value::Seq(items));
            }
            if self.at_end() {
                return Err(yaml_error(
                    "unexpected end of the stream within a flow collection",
                ));
            }
            items.push(self.scalar(true)?);
            self.skip_space();
            if self.eat(b']') {
                return Ok(Value::Seq(items));
            }
            if !self.eat(b',') {
                return Err(yaml_error("missed comma between flow collection entries"));
            }
        }
    }

    /// A quoted or plain scalar, or a flow sequence. In flow context a
    /// plain scalar also ends at `,` and the flow indicators; a key ends at
    /// `: `.
    fn scalar(&mut self, flow: bool) -> Result<Value> {
        match self.peek() {
            Some(b'[') => {
                self.pos += 1;
                self.flow_sequence()
            }
            Some(b']' | b'{' | b'}') => Err(yaml_error("unexpected flow indicator")),
            Some(b'\'') => {
                self.pos += 1;
                let mut out = Vec::new();
                loop {
                    match self.peek() {
                        None => {
                            return Err(yaml_error(
                                "unexpected end of the stream within a single quoted scalar",
                            ))
                        }
                        Some(b'\'') if self.s.get(self.pos + 1) == Some(&b'\'') => {
                            out.push(b'\'');
                            self.pos += 2;
                        }
                        Some(b'\'') => {
                            self.pos += 1;
                            break;
                        }
                        Some(c) => {
                            out.push(c);
                            self.pos += 1;
                        }
                    }
                }
                Ok(Value::Str(fold(&String::from_utf8_lossy(&out))))
            }
            Some(b'"') => {
                self.pos += 1;
                let mut out = String::new();
                loop {
                    let rest = std::str::from_utf8(&self.s[self.pos..]).unwrap_or("");
                    let Some(c) = rest.chars().next() else {
                        return Err(yaml_error(
                            "unexpected end of the stream within a double quoted scalar",
                        ));
                    };
                    self.pos += c.len_utf8();
                    match c {
                        '"' => break,
                        '\\' => {
                            let rest = std::str::from_utf8(&self.s[self.pos..]).unwrap_or("");
                            let Some(e) = rest.chars().next() else {
                                continue;
                            };
                            self.pos += e.len_utf8();
                            let hex = |n: usize, r: &mut Self| -> Result<char> {
                                let h =
                                    r.s.get(r.pos..r.pos + n)
                                        .and_then(|h| std::str::from_utf8(h).ok());
                                r.pos += n;
                                h.and_then(|h| u32::from_str_radix(h, 16).ok())
                                    .and_then(char::from_u32)
                                    .ok_or_else(|| yaml_error("expected hexadecimal character"))
                            };
                            match e {
                                'n' => out.push('\n'),
                                't' | '\t' => out.push('\t'),
                                'r' => out.push('\r'),
                                '0' => out.push('\0'),
                                'a' => out.push('\x07'),
                                'b' => out.push('\x08'),
                                'v' => out.push('\x0b'),
                                'f' => out.push('\x0c'),
                                'e' => out.push('\x1b'),
                                ' ' => out.push(' '),
                                '"' => out.push('"'),
                                '/' => out.push('/'),
                                '\\' => out.push('\\'),
                                'N' => out.push('\u{85}'),
                                '_' => out.push('\u{a0}'),
                                'L' => out.push('\u{2028}'),
                                'P' => out.push('\u{2029}'),
                                'x' => out.push(hex(2, self)?),
                                'u' => out.push(hex(4, self)?),
                                'U' => out.push(hex(8, self)?),
                                _ => return Err(yaml_error("unknown escape sequence")),
                            }
                        }
                        c => out.push(c),
                    }
                }
                Ok(Value::Str(fold(&out)))
            }
            _ => {
                let start = self.pos;
                while let Some(c) = self.peek() {
                    let next = self.s.get(self.pos + 1).copied();
                    let ends_key = c == b':'
                        && matches!(
                            next,
                            None | Some(b' ' | b'\t' | b'\n' | b'\r' | b',' | b']')
                        );
                    let comment = c == b'#'
                        && self.pos > start
                        && matches!(self.s[self.pos - 1], b' ' | b'\t' | b'\n');
                    let indicator = flow && matches!(c, b',' | b'[' | b']' | b'{' | b'}');
                    if ends_key || comment || indicator || (!flow && c == b'\n') {
                        break;
                    }
                    self.pos += 1;
                }
                let text = String::from_utf8_lossy(&self.s[start..self.pos]);
                Ok(resolve(&fold(text.trim())))
            }
        }
    }
}

/// Line folding: a line break and the whitespace around it read as a space.
fn fold(s: &str) -> String {
    if !s.contains('\n') {
        return s.to_string();
    }
    s.split('\n').map(str::trim).collect::<Vec<_>>().join(" ")
}

/// A plain scalar's type under js-yaml's JSON (core) schema.
fn resolve(s: &str) -> Value {
    match s {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return Value::Num(f64::INFINITY),
        "-.inf" | "-.Inf" | "-.INF" => return Value::Num(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return Value::Num(f64::NAN),
        _ => {}
    }
    let (sign, digits) = match s.as_bytes()[0] {
        b'-' => (-1.0, &s[1..]),
        b'+' => (1.0, &s[1..]),
        _ => (1.0, s),
    };
    let radix = |prefix: &str, radix: u32| {
        digits
            .strip_prefix(prefix)
            .filter(|d| !d.is_empty())
            .and_then(|d| i64::from_str_radix(&d.replace('_', ""), radix).ok())
    };
    if let Some(n) = radix("0x", 16)
        .or_else(|| radix("0o", 8))
        .or_else(|| radix("0b", 2))
    {
        return Value::Num(sign * n as f64);
    }
    let decimal = !digits.is_empty()
        && digits.bytes().all(|c| c.is_ascii_digit() || c == b'_')
        && digits.as_bytes()[0] != b'_';
    if decimal {
        if let Ok(n) = digits.replace('_', "").parse::<f64>() {
            return Value::Num(sign * n);
        }
    }
    // `[-+]?(\.[0-9]+|[0-9][0-9_]*)(\.[0-9_]*)?([eE][-+]?[0-9]+)?`
    let float = {
        let b = digits.as_bytes();
        let mut i = 0;
        let int_digits = b
            .iter()
            .take_while(|c| c.is_ascii_digit() || **c == b'_')
            .count();
        let ok_int = int_digits > 0 && b[0].is_ascii_digit();
        i += int_digits;
        let mut frac = 0;
        let has_dot = b.get(i) == Some(&b'.');
        if has_dot {
            i += 1;
            frac = b[i..]
                .iter()
                .take_while(|c| c.is_ascii_digit() || **c == b'_')
                .count();
            i += frac;
        }
        let ok_mantissa =
            ok_int || (int_digits == 0 && has_dot && frac > 0 && b[1].is_ascii_digit());
        if ok_mantissa && matches!(b.get(i), Some(b'e' | b'E')) {
            i += 1;
            if matches!(b.get(i), Some(b'+' | b'-')) {
                i += 1;
            }
            let exp = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            if exp == 0 {
                i = usize::MAX;
            } else {
                i += exp;
            }
        }
        ok_mantissa && i == b.len()
    };
    if float {
        if let Ok(n) = digits.replace('_', "").parse::<f64>() {
            return Value::Num(sign * n);
        }
    }
    Value::Str(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Kanban {
        parse(src, src).unwrap()
    }

    #[test]
    fn sections_and_items() {
        let k = p("kanban\n  a[Todo]\n    b[One]\n      c[Deeper]\n  d\n    e[Two]\n");
        let n: Vec<_> = k
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.label.as_str(), n.section.as_deref()))
            .collect();
        assert_eq!(
            n,
            [
                ("a", "Todo", None),
                ("b", "One", Some("a")),
                ("c", "Deeper", Some("a")),
                ("d", "d", None),
                ("e", "Two", Some("d")),
            ]
        );
    }

    #[test]
    fn rejects_items_before_their_section() {
        assert!(parse(
            "kanban\n    a[x]\n  b[y]\n  c[z]\n",
            "kanban\n    a[x]\n  b[y]\n  c[z]\n"
        )
        .is_err());
    }

    #[test]
    fn shape_data() {
        let k = p(concat!(
            "kanban\n  s[S]\n",
            "    a[A]@{ priority: 'Very Low', ticket: MC-2037, assigned: 'knsv' }\n",
            "    b[B]@{ label: \"New\", ticket: 12, priority: 1.50 }\n",
            "    c[C]@{\n      assigned: kim\n      icon: 'fa fa-x' # note\n    }\n",
        ));
        let a = &k.nodes[1];
        assert_eq!(a.priority.as_deref(), Some("Very Low"));
        assert_eq!(a.ticket.as_deref(), Some("MC-2037"));
        assert_eq!(a.assigned.as_deref(), Some("knsv"));
        let b = &k.nodes[2];
        assert_eq!(b.label, "New");
        assert_eq!(b.ticket.as_deref(), Some("12"));
        assert_eq!(b.priority.as_deref(), Some("1.5"));
        let c = &k.nodes[3];
        assert_eq!(c.assigned.as_deref(), Some("kim"));
        assert_eq!(c.icon.as_deref(), Some("fa fa-x"));
    }

    #[test]
    fn sequences_join_with_commas() {
        let k = p(concat!(
            "kanban\n  s[S]\n",
            "    a[A]@{ assigned: [x, 'y z', 3], ticket: [] }\n",
            "    b[B]@{\n      assigned:\n        - alice\n        - bob\n      priority: High\n    }\n",
            "    c[C]@{\n      assigned:\n      - one\n      -\n      - [two, three]\n    }\n",
        ));
        assert_eq!(k.nodes[1].assigned.as_deref(), Some("x,y z,3"));
        assert_eq!(k.nodes[1].ticket.as_deref(), Some(""));
        assert_eq!(k.nodes[2].assigned.as_deref(), Some("alice,bob"));
        assert_eq!(k.nodes[2].priority.as_deref(), Some("High"));
        assert_eq!(k.nodes[3].assigned.as_deref(), Some("one,,two,three"));
    }

    #[test]
    fn rejects_bad_shape_data() {
        for src in [
            "kanban\n  s[S]\n    a[A]@{ shape: Rect }\n",
            "kanban\n  s[S]\n    a[A]@{ ticket: 'x }\n",
            "kanban\n  s[S]\n    a[A]@{ ticket: x, ticket: y }\n",
            "kanban\n  s[S]\n    a[A]@{ assigned: [x, y }\n",
            "kanban\n  s[S]\n    a[A]@{ assigned: x] }\n",
        ] {
            assert!(parse(src, src).is_err(), "{src}");
        }
    }

    #[test]
    fn config() {
        let src = "---\nconfig:\n  theme: dark\n  kanban:\n    sectionWidth: 300\n    ticketBaseUrl: 'https://x/#TICKET#'\n  mindmap:\n    padding: 30\n---\nkanban\n  a\n";
        let k = parse(src, "kanban\n  a\n").unwrap();
        assert_eq!(k.theme, Theme::Dark);
        assert_eq!(k.config.section_width, 300.0);
        assert_eq!(k.config.ticket_base_url, "https://x/#TICKET#");
        assert_eq!(k.config.padding, 30.0);
    }

    #[test]
    fn resolves_scalars_as_json_schema() {
        assert_eq!(resolve("0x1f"), Value::Num(31.0));
        assert_eq!(resolve("-2.5e1"), Value::Num(-25.0));
        assert_eq!(resolve("1_000"), Value::Num(1000.0));
        assert_eq!(resolve("MC-2037"), Value::Str("MC-2037".into()));
        assert_eq!(resolve("1.2.3"), Value::Str("1.2.3".into()));
        assert_eq!(resolve("True"), Value::Bool(true));
        assert_eq!(resolve("~"), Value::Null);
    }
}
