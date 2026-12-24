//! Parser for mermaid class diagrams (`classDiagram` / `classDiagram-v2`).
//!
//! A hand-written, line-oriented port of mermaid's `classDiagram.jison` grammar
//! and the bookkeeping its `ClassDB` does while parsing (class creation order,
//! generic types, member classification, lollipop interfaces, namespaces,
//! `cssClass`/`style`/`classDef`, links and notes).

use crate::ir::{
    ClassArrow, ClassDiagram, ClassInterface, ClassMember, ClassNamespace, ClassNode, ClassNote,
    ClassRelation, Direction,
};
use crate::{Error, Result};

/// Parse a class diagram body (frontmatter already stripped).
pub fn parse(source: &str) -> Result<ClassDiagram> {
    let mut p = Parser {
        d: ClassDiagram {
            hierarchical_namespaces: true,
            ..Default::default()
        },
        ns_stack: Vec::new(),
    };
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    let mut seen_header = false;
    // The class whose `{ … }` body is open, if any.
    let mut body: Option<String> = None;
    // A namespace header still waiting for its `{`.
    let mut pending_ns = false;
    while i < lines.len() {
        let raw = lines[i];
        i += 1;
        let t = raw.trim();
        // mermaid's `cleanupComments` drops `%%` lines (but not `%%{…}%%`
        // directives, which the directive preprocessor removes separately).
        if t.is_empty() || t.starts_with("%%") {
            continue;
        }
        if !seen_header {
            let head = t.split_whitespace().next().unwrap_or("");
            if head == "classDiagram" || head == "classDiagram-v2" {
                seen_header = true;
                p.d.v2 = head == "classDiagram-v2";
                continue;
            }
            return Err(Error::Parse(format!("expected `classDiagram`, got `{t}`")));
        }

        if let Some(cls) = body.clone() {
            // Inside `class X { … }`: one member per line until `}`.
            let (content, closes) = match t.find('}') {
                Some(pos) => (t[..pos].trim(), true),
                None => (t, false),
            };
            if !content.is_empty() {
                p.add_member(&cls, content);
            }
            if closes {
                body = None;
            }
            continue;
        }

        if pending_ns {
            if t.starts_with('{') {
                pending_ns = false;
                continue;
            }
            return Err(Error::Parse(format!(
                "expected `{{` after namespace, got `{t}`"
            )));
        }

        if let Some(rest) = strip_word(t, "direction") {
            p.d.direction = match rest.trim() {
                "TB" | "TD" => Direction::TopBottom,
                "BT" => Direction::BottomTop,
                "LR" => Direction::LeftRight,
                "RL" => Direction::RightLeft,
                other => return Err(Error::Parse(format!("unknown direction `{other}`"))),
            };
            continue;
        }
        if let Some(rest) = t.strip_prefix("accTitle") {
            if let Some(v) = rest.trim_start().strip_prefix(':') {
                p.d.acc_title = Some(v.trim().to_string());
                continue;
            }
        }
        if let Some(rest) = t.strip_prefix("accDescr") {
            let rest = rest.trim_start();
            if let Some(v) = rest.strip_prefix(':') {
                p.d.acc_descr = Some(v.trim().to_string());
                continue;
            }
            if let Some(v) = rest.strip_prefix('{') {
                // Multi-line description up to the closing `}`.
                let mut text = String::new();
                let mut cur = v.to_string();
                loop {
                    if let Some(end) = cur.find('}') {
                        text.push_str(&cur[..end]);
                        break;
                    }
                    text.push_str(&cur);
                    text.push('\n');
                    if i >= lines.len() {
                        break;
                    }
                    cur = lines[i].to_string();
                    i += 1;
                }
                p.d.acc_descr = Some(
                    text.lines()
                        .map(str::trim)
                        .collect::<Vec<_>>()
                        .join("\n")
                        .trim()
                        .to_string(),
                );
                continue;
            }
        }
        if t.starts_with('}') {
            if p.ns_stack.pop().is_none() {
                return Err(Error::Parse("unbalanced `}`".into()));
            }
            continue;
        }
        if let Some(rest) = strip_word(t, "namespace") {
            let rest = rest.trim();
            let (head, opens) = match rest.strip_suffix('{') {
                Some(h) => (h.trim(), true),
                None => (rest, false),
            };
            let (name, label) = split_bracket_label(head)?;
            if name.is_empty() {
                return Err(Error::Parse("namespace without a name".into()));
            }
            p.add_namespace(name, label);
            pending_ns = !opens;
            continue;
        }
        if let Some(rest) = strip_word(t, "class") {
            if let Some(open) = p.class_statement(rest.trim())? {
                body = Some(open);
            }
            continue;
        }
        if let Some(rest) = t.strip_prefix("<<") {
            // `<<annotation>> ClassName`
            let Some(end) = rest.find(">>") else {
                return Err(Error::Parse(format!("unterminated annotation: `{t}`")));
            };
            let ann = rest[..end].trim().to_string();
            let (name, extra) = take_class_token(rest[end + 2..].trim())?;
            if !extra.trim().is_empty() {
                return Err(Error::Parse(format!("cannot parse annotation `{t}`")));
            }
            let id = split_generic(&name).0;
            if let Some(c) = p.class_mut(&id) {
                c.annotations.push(ann);
            } else {
                return Err(Error::Parse(format!("annotation for unknown class `{id}`")));
            }
            continue;
        }
        if let Some(rest) = strip_word(t, "note") {
            let rest = rest.trim();
            if let Some(r) = strip_word(rest, "for") {
                let r = r.trim();
                let (name, after) = take_class_token(r)?;
                let text = parse_quoted(after.trim())?;
                p.add_note(text, Some(split_generic(&name).0));
            } else {
                let text = parse_quoted(rest)?;
                p.add_note(text, None);
            }
            continue;
        }
        if let Some(rest) = strip_word(t, "cssClass") {
            let rest = rest.trim();
            let ids = parse_quoted(rest)?;
            let after = rest[ids.len() + 2..].trim();
            p.set_css_class(&ids, after);
            continue;
        }
        if let Some(rest) = strip_word(t, "style") {
            let rest = rest.trim();
            let (id, styles) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            p.set_css_style(id, styles.trim());
            continue;
        }
        if let Some(rest) = strip_word(t, "classDef") {
            let rest = rest.trim();
            let (ids, styles) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            p.define_class(ids, styles.trim());
            continue;
        }
        if let Some(rest) = strip_word(t, "link") {
            let (id, args) = take_class_token(rest.trim())?;
            let strs = quoted_args(args);
            p.set_link(&id, strs.first().cloned(), args_target(args));
            if let Some(tip) = strs.get(1) {
                p.set_tooltip(&id, tip);
            }
            continue;
        }
        if let Some(rest) = strip_word(t, "callback") {
            let (id, args) = take_class_token(rest.trim())?;
            p.set_click_event(&id);
            if let Some(tip) = quoted_args(args).get(1) {
                p.set_tooltip(&id, tip);
            }
            continue;
        }
        if let Some(rest) = strip_word(t, "click") {
            let (id, args) = take_class_token(rest.trim())?;
            let args = args.trim();
            if let Some(h) = strip_word(args, "href") {
                let strs = quoted_args(h);
                p.set_link(&id, strs.first().cloned(), args_target(h));
                if let Some(tip) = strs.get(1) {
                    p.set_tooltip(&id, tip);
                }
            } else {
                p.set_click_event(&id);
                // `click X call fn(args) "tooltip"`: the tooltip is the last quoted
                // string after the call.
                let after_call = args.rfind(')').map(|e| &args[e + 1..]).unwrap_or(args);
                if let Some(tip) = quoted_args(after_call).last() {
                    p.set_tooltip(&id, tip);
                }
            }
            continue;
        }

        p.relation_or_member(t)?;
    }
    if !seen_header {
        return Err(Error::Parse("empty class diagram".into()));
    }
    Ok(p.d)
}

struct Parser {
    d: ClassDiagram,
    /// Open namespaces (qualified ids), innermost last.
    ns_stack: Vec<String>,
}

impl Parser {
    fn class_mut(&mut self, id: &str) -> Option<&mut ClassNode> {
        self.d.classes.iter_mut().find(|c| c.id == id)
    }

    /// mermaid `addClass`: create the class on first reference. `name` may
    /// carry a generic suffix (`Foo~T~`).
    fn add_class(&mut self, name: &str) {
        let (id, ty) = split_generic(name);
        if self.d.class_index(&id).is_some() {
            return;
        }
        let text = if ty.is_empty() {
            id.clone()
        } else {
            format!("{id}<{ty}>")
        };
        // mermaid's module-level `classCounter`: one per created class.
        let counter = self.d.classes.len();
        self.d.classes.push(ClassNode {
            id,
            text,
            dom_counter: counter,
            ..Default::default()
        });
    }

    fn set_class_label(&mut self, name: &str, label: &str) {
        let (id, ty) = split_generic(name);
        if let Some(c) = self.class_mut(&id) {
            c.text = if ty.is_empty() {
                label.to_string()
            } else {
                format!("{label}<{ty}>")
            };
        }
    }

    /// mermaid `addMember`: an `<<annotation>>`, a method (contains `)`), or an
    /// attribute.
    fn add_member(&mut self, class: &str, member: &str) {
        self.add_class(class);
        let id = split_generic(class).0;
        let m = member.trim();
        let Some(c) = self.class_mut(&id) else {
            return;
        };
        if m.starts_with("<<") && m.ends_with(">>") && m.len() >= 4 {
            c.annotations.push(m[2..m.len() - 2].to_string());
        } else if m.find(')').is_some_and(|p| p > 0) {
            c.methods.push(parse_method(m));
        } else if !m.is_empty() {
            c.members.push(parse_attribute(m));
        }
    }

    fn add_namespace(&mut self, name: &str, label: Option<String>) {
        let qualified = match self.ns_stack.last() {
            Some(prefix) => format!("{prefix}.{name}"),
            None => name.to_string(),
        };
        self.ns_stack.push(qualified.clone());
        if let Some(i) = self.d.namespace_index(&qualified) {
            let ns = &mut self.d.namespaces[i];
            ns.explicit = true;
            if let Some(l) = label {
                ns.label = l;
            }
            return;
        }
        let parts: Vec<&str> = qualified.split('.').collect();
        let mut acc = String::new();
        for (k, part) in parts.iter().enumerate() {
            let parent = if k == 0 { None } else { Some(acc.clone()) };
            if k > 0 {
                acc.push('.');
            }
            acc.push_str(part);
            let leaf = k == parts.len() - 1;
            match self.d.namespace_index(&acc) {
                Some(i) => {
                    if leaf {
                        self.d.namespaces[i].explicit = true;
                    }
                    if self.d.namespaces[i].parent.is_none() {
                        self.d.namespaces[i].parent = parent;
                    }
                }
                None => self.d.namespaces.push(ClassNamespace {
                    id: acc.clone(),
                    label: match (&label, leaf) {
                        (Some(l), true) => l.clone(),
                        _ => part.to_string(),
                    },
                    parent,
                    explicit: leaf,
                }),
            }
        }
    }

    fn add_note(&mut self, text: String, class: Option<String>) {
        let id = format!("note{}", self.d.notes.len());
        self.d.notes.push(ClassNote {
            id,
            class,
            text,
            parent: self.ns_stack.last().cloned(),
        });
    }

    fn add_interface(&mut self, label: &str) -> String {
        let id = format!("interface{}", self.d.interfaces.len());
        self.d.interfaces.push(ClassInterface {
            id: id.clone(),
            label: label.to_string(),
        });
        id
    }

    /// mermaid `setCssClass`: append a CSS class to each (comma-separated) id.
    fn set_css_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            let key = if id.starts_with(|c: char| c.is_ascii_digit()) {
                format!("classId-{id}")
            } else {
                id.to_string()
            };
            if let Some(c) = self.class_mut(&key) {
                c.css_classes.push(class.to_string());
            }
        }
    }

    fn set_css_style(&mut self, id: &str, styles: &str) {
        if let Some(c) = self.class_mut(id) {
            for s in styles.split(',') {
                let s = s.trim();
                if !s.is_empty() {
                    c.styles.push(s.to_string());
                }
            }
        }
    }

    /// mermaid `defineClass`: record the class and push its styles onto every
    /// class already carrying it.
    fn define_class(&mut self, ids: &str, styles: &str) {
        let decls: Vec<String> = styles
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        for id in ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            for c in &mut self.d.classes {
                // mermaid tests `cssClasses.includes(id)` on the joined string.
                let joined = format!("default {}", c.css_classes.join(" "));
                if joined.contains(id) {
                    c.styles.extend(decls.iter().cloned());
                }
            }
        }
    }

    fn set_link(&mut self, id: &str, url: Option<String>, target: Option<String>) {
        if let Some(c) = self.class_mut(id) {
            c.link = url;
            c.link_target = Some(target.unwrap_or_else(|| "_blank".into()));
        }
        self.set_css_class(id, "clickable");
    }

    fn set_click_event(&mut self, id: &str) {
        self.set_css_class(id, "clickable");
    }

    fn set_tooltip(&mut self, id: &str, tip: &str) {
        if let Some(c) = self.class_mut(id) {
            c.tooltip = Some(tip.to_string());
        }
    }

    /// `class Name[~T~]["Label"][:::css][<<ann>>][ { …members… } ]`. Returns the
    /// class id when a body was opened and continues on following lines.
    fn class_statement(&mut self, rest: &str) -> Result<Option<String>> {
        let (name, mut after) = take_class_token(rest)?;
        self.add_class(&name);
        let id = split_generic(&name).0;
        // A class declared inside a namespace body belongs to it.
        if let Some(ns) = self.ns_stack.last().cloned() {
            if let Some(c) = self.class_mut(&id) {
                c.parent = Some(ns);
            }
        }
        after = after.trim_start();
        if let Some(r) = after.strip_prefix('[') {
            // `["label"]`: the label is a quoted string, so it may itself hold
            // `]` (or `[`); only `"]` closes it.
            let r = r.trim_start();
            let (label, rest) = match r.strip_prefix('"') {
                Some(q) => {
                    let end = q
                        .find("\"]")
                        .ok_or_else(|| Error::Parse(format!("unterminated label in `{after}`")))?;
                    (q[..end].to_string(), &q[end + 2..])
                }
                None => {
                    let end = r
                        .find(']')
                        .ok_or_else(|| Error::Parse(format!("unterminated label in `{after}`")))?;
                    (r[..end].trim().to_string(), &r[end + 1..])
                }
            };
            self.set_class_label(&name, &label);
            after = rest.trim_start();
        }
        if let Some(r) = after.strip_prefix(":::") {
            let end = r
                .find(|c: char| c.is_whitespace() || c == '{' || c == '<')
                .unwrap_or(r.len());
            self.set_css_class(&id, &r[..end]);
            after = r[end..].trim_start();
        }
        if let Some(r) = after.strip_prefix("<<") {
            let end = r
                .find(">>")
                .ok_or_else(|| Error::Parse("unterminated annotation".into()))?;
            if let Some(c) = self.class_mut(&id) {
                c.annotations.push(r[..end].trim().to_string());
            }
            after = r[end + 2..].trim_start();
        }
        if let Some(r) = after.strip_prefix('{') {
            let r = r.trim();
            // Members on the same line (`class A { }` / `class A { int x }`).
            match r.find('}') {
                Some(pos) => {
                    let inner = r[..pos].trim();
                    if !inner.is_empty() {
                        self.add_member(&name, inner);
                    }
                    return Ok(None);
                }
                None => {
                    if !r.is_empty() {
                        self.add_member(&name, r);
                    }
                    return Ok(Some(name));
                }
            }
        }
        if !after.is_empty() {
            return Err(Error::Parse(format!(
                "unexpected `{after}` in class statement"
            )));
        }
        Ok(None)
    }

    /// A relation (`A "1" <|-- "*" B : label`) or a member statement
    /// (`A : +int x`).
    fn relation_or_member(&mut self, t: &str) -> Result<()> {
        let (head, label) = split_label(t);
        match find_line(head) {
            Some((pos, dashed)) => {
                let left = &head[..pos];
                let right = &head[pos + 2..];
                let (left, type1) = strip_left_arrow(left);
                let (right, type2) = strip_right_arrow(right);
                let (left, title1) = strip_trailing_quoted(left.trim_end());
                let (title2, right) = strip_leading_quoted(right.trim_start());
                let (id1, rest1) = take_class_token(left.trim())?;
                let (id2, rest2) = take_class_token(right.trim())?;
                if !rest1.trim().is_empty() || !rest2.trim().is_empty() {
                    return Err(Error::Parse(format!("cannot parse relation `{t}`")));
                }
                self.add_relation(ClassRelation {
                    id1,
                    id2,
                    title1: title1.unwrap_or_default(),
                    title2: title2.unwrap_or_default(),
                    arrow_start: type1,
                    arrow_end: type2,
                    dashed,
                    label: label.map(|l| l.trim().to_string()),
                });
                Ok(())
            }
            None => {
                let (name, rest) = take_class_token(head.trim())?;
                if !rest.trim().is_empty() {
                    return Err(Error::Parse(format!("cannot parse statement `{t}`")));
                }
                if let Some(member) = label {
                    self.add_member(&name, member.trim());
                }
                Ok(())
            }
        }
    }

    /// mermaid `addRelation`, including the lollipop-interface rewrite.
    fn add_relation(&mut self, mut r: ClassRelation) {
        let marker_type = |a: ClassArrow| a != ClassArrow::None;
        if r.arrow_start == ClassArrow::Lollipop && !marker_type(r.arrow_end) {
            self.add_class(&r.id2);
            r.id1 = self.add_interface(&r.id1.clone());
        } else if r.arrow_end == ClassArrow::Lollipop && !marker_type(r.arrow_start) {
            self.add_class(&r.id1);
            r.id2 = self.add_interface(&r.id2.clone());
        } else {
            self.add_class(&r.id1);
            self.add_class(&r.id2);
        }
        r.id1 = split_generic(&r.id1).0;
        r.id2 = split_generic(&r.id2).0;
        self.d.relations.push(r);
    }
}

/// `t` with the leading keyword `word` removed when it is followed by a word
/// boundary.
fn strip_word<'a>(t: &'a str, word: &str) -> Option<&'a str> {
    let rest = t.strip_prefix(word)?;
    match rest.chars().next() {
        None => Some(rest),
        Some(c) if c.is_alphanumeric() || c == '_' || c == '-' => None,
        Some(_) => Some(rest),
    }
}

/// Split `Name~T~` into (`Name`, `T`). mermaid splits on the first `~`.
pub(crate) fn split_generic(name: &str) -> (String, String) {
    match name.find('~') {
        Some(p) if p > 0 => {
            let ty = name[p + 1..].split('~').next().unwrap_or("");
            (name[..p].to_string(), ty.to_string())
        }
        _ => (name.to_string(), String::new()),
    }
}

/// Take one class identifier from the start of `s`: a backtick-quoted name or a
/// run of name characters, with any `~generic~` suffix. Returns it and the rest.
fn take_class_token(s: &str) -> Result<(String, &str)> {
    let s = s.trim_start();
    if let Some(r) = s.strip_prefix('`') {
        let end = r
            .find('`')
            .ok_or_else(|| Error::Parse("unterminated backtick name".into()))?;
        let mut name = r[..end].to_string();
        let mut rest = &r[end + 1..];
        if let Some(g) = rest.strip_prefix('~') {
            let (ty, after) = take_generic(g);
            name = format!("{name}~{ty}~");
            rest = after;
        }
        return Ok((name, rest));
    }
    let end = s
        .char_indices()
        .find(|&(_, c)| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '.'))
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    if end == 0 {
        return Err(Error::Parse(format!("expected a class name at `{s}`")));
    }
    let mut name = s[..end].to_string();
    let mut rest = &s[end..];
    if let Some(g) = rest.strip_prefix('~') {
        let (ty, after) = take_generic(g);
        name = format!("{name}~{ty}~");
        rest = after;
    }
    Ok((name, rest))
}

/// The generic body after an opening `~`, up to the matching closing `~`
/// (nested generics like `List~int~` close with a doubled `~~`).
fn take_generic(g: &str) -> (String, &str) {
    // Balance nested `~`: a `~` directly followed by a name char opens a level.
    let bytes: Vec<(usize, char)> = g.char_indices().collect();
    let mut depth = 0usize;
    for (k, &(i, c)) in bytes.iter().enumerate() {
        if c == '~' {
            let next = bytes.get(k + 1).map(|&(_, c)| c);
            let prev = if k > 0 { Some(bytes[k - 1].1) } else { None };
            let opens = prev.is_some_and(|p| p.is_alphanumeric() || p == '_')
                && next.is_some_and(|n| n.is_alphanumeric() || n == '_');
            if opens {
                depth += 1;
            } else if depth == 0 {
                return (g[..i].to_string(), &g[i + 1..]);
            } else {
                depth -= 1;
            }
        } else if c.is_whitespace() && depth == 0 {
            break;
        }
    }
    (g.to_string(), "")
}

/// Split `Name["label"]` into (`Name`, `Some(label)`).
fn split_bracket_label(s: &str) -> Result<(&str, Option<String>)> {
    match s.find('[') {
        Some(open) => {
            let name = s[..open].trim();
            let inner = &s[open + 1..];
            let close = inner
                .rfind(']')
                .ok_or_else(|| Error::Parse(format!("unterminated label in `{s}`")))?;
            let label = inner[..close].trim();
            let label = label
                .strip_prefix('"')
                .and_then(|l| l.strip_suffix('"'))
                .unwrap_or(label);
            Ok((name, Some(label.to_string())))
        }
        None => Ok((s.trim(), None)),
    }
}

/// The contents of a leading `"…"` string.
fn parse_quoted(s: &str) -> Result<String> {
    let s = s.trim_start();
    let r = s
        .strip_prefix('"')
        .ok_or_else(|| Error::Parse(format!("expected a quoted string at `{s}`")))?;
    let end = r
        .find('"')
        .ok_or_else(|| Error::Parse("unterminated string".into()))?;
    Ok(r[..end].to_string())
}

/// All `"…"` strings in `s`, in order.
pub(super) fn quoted_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(start) = rest.find('"') {
        let r = &rest[start + 1..];
        match r.find('"') {
            Some(end) => {
                out.push(r[..end].to_string());
                rest = &r[end + 1..];
            }
            None => break,
        }
    }
    out
}

/// A link target keyword (`_blank`, `_self`, `_parent`, `_top`) in `s`.
fn args_target(s: &str) -> Option<String> {
    s.split_whitespace()
        .find(|w| matches!(*w, "_blank" | "_self" | "_parent" | "_top"))
        .map(str::to_string)
}

/// Split a statement at its `: label` (the first single `:` outside quotes,
/// ignoring `:::` style separators).
fn split_label(t: &str) -> (&str, Option<&str>) {
    let bytes = t.as_bytes();
    let mut in_q = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_q = !in_q,
            b':' if !in_q => {
                if t[i..].starts_with(":::") {
                    i += 3;
                    continue;
                }
                return (&t[..i], Some(&t[i + 1..]));
            }
            _ => {}
        }
        i += 1;
    }
    (t, None)
}

/// The byte position of a relation's line (`--` solid or `..` dashed) outside
/// quotes and backticks.
fn find_line(head: &str) -> Option<(usize, bool)> {
    let bytes = head.as_bytes();
    let (mut in_q, mut in_b) = (false, false);
    for i in 0..bytes.len().saturating_sub(1) {
        match bytes[i] {
            b'"' if !in_b => in_q = !in_q,
            b'`' if !in_q => in_b = !in_b,
            b'-' if !in_q && !in_b && bytes[i + 1] == b'-' => return Some((i, false)),
            b'.' if !in_q && !in_b && bytes[i + 1] == b'.' => return Some((i, true)),
            _ => {}
        }
    }
    None
}

/// Strip the arrowhead written just before the line (`<|`, `*`, `o`, `<`, `()`).
fn strip_left_arrow(s: &str) -> (&str, ClassArrow) {
    let t = s.trim_end();
    if let Some(r) = t.strip_suffix("<|") {
        return (r, ClassArrow::Extension);
    }
    if let Some(r) = t.strip_suffix("()") {
        return (r, ClassArrow::Lollipop);
    }
    if let Some(r) = t.strip_suffix('*') {
        return (r, ClassArrow::Composition);
    }
    if let Some(r) = t.strip_suffix('<') {
        return (r, ClassArrow::Dependency);
    }
    if let Some(r) = t.strip_suffix('o') {
        // `\s*o\b`: a standalone `o`, not the end of a name.
        if r.is_empty() || r.ends_with(char::is_whitespace) || r.ends_with('"') {
            return (r, ClassArrow::Aggregation);
        }
    }
    (s, ClassArrow::None)
}

/// Strip the arrowhead written just after the line (`|>`, `*`, `o`, `>`, `()`).
fn strip_right_arrow(s: &str) -> (&str, ClassArrow) {
    let t = s.trim_start();
    if let Some(r) = t.strip_prefix("|>") {
        return (r, ClassArrow::Extension);
    }
    if let Some(r) = t.strip_prefix("()") {
        return (r, ClassArrow::Lollipop);
    }
    if let Some(r) = t.strip_prefix('*') {
        return (r, ClassArrow::Composition);
    }
    if let Some(r) = t.strip_prefix('>') {
        return (r, ClassArrow::Dependency);
    }
    if let Some(r) = t.strip_prefix('o') {
        if r.is_empty() || r.starts_with(char::is_whitespace) || r.starts_with('"') {
            return (r, ClassArrow::Aggregation);
        }
    }
    (s, ClassArrow::None)
}

/// Split a trailing `"…"` cardinality off `s`.
fn strip_trailing_quoted(s: &str) -> (&str, Option<String>) {
    if let Some(r) = s.strip_suffix('"') {
        if let Some(open) = r.rfind('"') {
            return (&r[..open], Some(r[open + 1..].trim().to_string()));
        }
    }
    (s, None)
}

/// Split a leading `"…"` cardinality off `s`.
fn strip_leading_quoted(s: &str) -> (Option<String>, &str) {
    if let Some(r) = s.strip_prefix('"') {
        if let Some(end) = r.find('"') {
            return (Some(r[..end].trim().to_string()), &r[end + 1..]);
        }
    }
    (None, s)
}

/// mermaid `parseGenericTypes`: turn `~T~` pairs into `<T>` (nesting via the
/// outermost-pair rule, `~K, V~` rejoined across the comma split).
pub(crate) fn parse_generic_types(input: &str) -> String {
    let sets: Vec<String> = {
        let mut v = Vec::new();
        let mut cur = String::new();
        for c in input.chars() {
            if c == ',' {
                v.push(std::mem::take(&mut cur));
                v.push(",".to_string());
            } else {
                cur.push(c);
            }
        }
        v.push(cur);
        v
    };
    let count = |s: &str| s.matches('~').count();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sets.len() {
        let mut this = sets[i].clone();
        if this == "," && i > 0 && i + 1 < sets.len() {
            let (prev, next) = (&sets[i - 1], &sets[i + 1]);
            if count(prev) == 1 && count(next) == 1 {
                this = format!("{prev},{next}");
                i += 1;
                out.pop();
            }
        }
        out.push(process_set(&this));
        i += 1;
    }
    out.concat()
}

fn process_set(input: &str) -> String {
    let n = input.matches('~').count();
    if n <= 1 {
        return input.to_string();
    }
    let mut input = input.to_string();
    let mut starting = false;
    if !n.is_multiple_of(2) && input.starts_with('~') {
        input = input[1..].to_string();
        starting = true;
    }
    let mut chars: Vec<char> = input.chars().collect();
    loop {
        let first = chars.iter().position(|&c| c == '~');
        let last = chars.iter().rposition(|&c| c == '~');
        match (first, last) {
            (Some(f), Some(l)) if f != l => {
                chars[f] = '<';
                chars[l] = '>';
            }
            _ => break,
        }
    }
    let mut s: String = chars.into_iter().collect();
    if starting {
        s.insert(0, '~');
    }
    s
}

fn is_visibility(c: char) -> bool {
    matches!(c, '#' | '+' | '~' | '-')
}

/// The CSS style for a `$` (static) / `*` (abstract) classifier.
fn classifier_style(c: &str) -> String {
    match c {
        "*" => "font-style:italic;".into(),
        "$" => "text-decoration:underline;".into(),
        _ => String::new(),
    }
}

/// Keep one leading space (mermaid: `startsWith(' ') ? ' ' + trim : trim`).
fn trim_keep_space(s: &str) -> String {
    if s.starts_with(' ') {
        format!(" {}", s.trim())
    } else {
        s.trim().to_string()
    }
}

/// mermaid `ClassMember` for an attribute row.
fn parse_attribute(input: &str) -> ClassMember {
    let mut vis = "";
    let mut start = 0;
    if let Some(c) = input.chars().next() {
        if is_visibility(c) {
            vis = &input[..c.len_utf8()];
            start = c.len_utf8();
        }
    }
    let mut end = input.len();
    let mut classifier = "";
    if let Some(c) = input.chars().last() {
        if c == '$' || c == '*' {
            classifier = &input[input.len() - 1..];
            end -= 1;
        }
    }
    let id = if start <= end { &input[start..end] } else { "" };
    let id = trim_keep_space(id);
    ClassMember {
        text: format!("{vis}{}", parse_generic_types(&id)),
        css_style: classifier_style(classifier),
    }
}

/// mermaid `ClassMember` for a method row: port of
/// `/([#+~-])?(.+)\((.*)\)([\s$*])?(.*)([$*])?/`.
fn parse_method(input: &str) -> ClassMember {
    let mut vis = "";
    let mut body = input;
    if let Some(c) = input.chars().next() {
        if is_visibility(c) && input[1..].contains('(') && input.find('(') != Some(1) {
            vis = &input[..1];
            body = &input[1..];
        }
    }
    // Greedy `(.+)\(`: the last `(` that still has a `)` after it.
    let close = body.rfind(')');
    let open = close.and_then(|c| body[..c].rfind('('));
    let (Some(open), Some(close)) = (open, close) else {
        return ClassMember {
            text: input.to_string(),
            css_style: String::new(),
        };
    };
    let id = &body[..open];
    let params = body[open + 1..close].trim();
    let after = &body[close + 1..];
    let (mut classifier, rest) = match after.chars().next() {
        Some(c) if c.is_whitespace() || c == '$' || c == '*' => {
            (c.to_string().trim().to_string(), &after[c.len_utf8()..])
        }
        _ => (String::new(), after),
    };
    let mut ret = rest.trim().to_string();
    if classifier.is_empty() {
        if let Some(last) = ret.chars().last() {
            if last == '$' || last == '*' {
                classifier = last.to_string();
                ret.pop();
            }
        }
    }
    let id = trim_keep_space(id);
    let mut text = format!(
        "{vis}{}({})",
        parse_generic_types(&id),
        parse_generic_types(params)
    );
    if !ret.is_empty() {
        text.push_str(" : ");
        text.push_str(&parse_generic_types(&ret));
    }
    ClassMember {
        text,
        css_style: classifier_style(&classifier),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generics() {
        assert_eq!(parse_generic_types("List~int~"), "List<int>");
        assert_eq!(
            parse_generic_types("List~List~OT~~"),
            "List<List<OT>>".to_string()
        );
        assert_eq!(parse_generic_types("Map~K, V~"), "Map<K, V>");
    }

    #[test]
    fn members_and_methods() {
        assert_eq!(parse_attribute("-int chimp").text, "-int chimp");
        assert_eq!(
            parse_attribute("+String bar$").css_style,
            "text-decoration:underline;"
        );
        let m = parse_method("test(List~int~ ids) List~bool~");
        assert_eq!(m.text, "test(List<int> ids) : List<bool>");
        let m = parse_method("someMethod()*");
        assert_eq!(m.text, "someMethod()");
        assert_eq!(m.css_style, "font-style:italic;");
        assert_eq!(parse_method("+login()").text, "+login()");
    }

    #[test]
    fn relations() {
        let d = parse(
            "classDiagram\nClass01 \"1\" <|--|> \"*\" Other : Cool\nA ()-- B\nC ..> D\nE o-- F",
        )
        .unwrap();
        let r = &d.relations[0];
        assert_eq!((r.id1.as_str(), r.id2.as_str()), ("Class01", "Other"));
        assert_eq!((r.title1.as_str(), r.title2.as_str()), ("1", "*"));
        assert_eq!(r.arrow_start, ClassArrow::Extension);
        assert_eq!(r.arrow_end, ClassArrow::Extension);
        assert_eq!(r.label.as_deref(), Some("Cool"));
        assert_eq!(d.relations[1].id1, "interface0");
        assert!(d.relations[2].dashed);
        assert_eq!(d.relations[2].arrow_end, ClassArrow::Dependency);
        assert_eq!(d.relations[3].arrow_start, ClassArrow::Aggregation);
    }

    #[test]
    fn class_bodies_and_namespaces() {
        let d = parse(
            "classDiagram\nnamespace A.B {\n  class Foo~T~ {\n    <<service>>\n    int id\n    size()\n  }\n}\n",
        )
        .unwrap();
        let c = &d.classes[0];
        assert_eq!(c.id, "Foo");
        assert_eq!(c.text, "Foo<T>");
        assert_eq!(c.annotations, vec!["service"]);
        assert_eq!(c.members.len(), 1);
        assert_eq!(c.methods.len(), 1);
        assert_eq!(c.parent.as_deref(), Some("A.B"));
        assert_eq!(d.namespaces.len(), 2);
        assert!(!d.namespaces[0].explicit && d.namespaces[1].explicit);
    }
}
