//! C4 diagram parser: a port of mermaid 11.15's jison `c4Diagram` grammar
//! and of `c4Db`.
//!
//! The lexer is jison's: the rules are tried in order and the first that
//! matches wins, and a keyword rule (`Person`, `Rel`, …) only matches as a
//! whole word. A keyword enters its own state, where `(` opens the
//! attribute list: quoted strings, `$key="value"` pairs, or bare text up to
//! the next comma (bare text runs on past a `)` and across lines, as
//! mermaid's does). A `)` ends the list.
//!
//! The database is `c4Db`'s: a statement that names an alias already
//! declared updates that element (or relationship, by its two ends) in
//! place, and a `$key="value"` attribute sets the field it names rather
//! than the one its position would.

use super::{config, xychart::sanitize};
use crate::ir::{C4Boundary, C4Config, C4Diagram, C4Font, C4Rel, C4Shape, C4TextPlacement, Theme};
use crate::{Error, Result};

/// A statement keyword, which takes an attribute list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kw {
    /// `addPersonOrSystem` with this element kind.
    PersonOrSystem(&'static str),
    /// `addContainer` with this element kind.
    Container(&'static str),
    /// `addComponent` with this element kind.
    Component(&'static str),
    /// `Boundary`, `Enterprise_Boundary` and `System_Boundary`: the type
    /// spliced in as the third attribute, if any.
    Boundary(Option<&'static str>),
    ContainerBoundary,
    /// A deployment node, with its node type.
    Node(&'static str),
    /// A relationship of this type.
    Rel(&'static str),
    RelIndex,
    UpdateElStyle,
    UpdateRelStyle,
    UpdateLayoutConfig,
}

impl Kw {
    fn is_boundary(self) -> bool {
        matches!(self, Kw::Boundary(_) | Kw::ContainerBoundary | Kw::Node(_))
    }
}

/// The keywords in the order the lexer tries them.
const KEYWORDS: &[(&str, Kw)] = &[
    ("Person_Ext", Kw::PersonOrSystem("external_person")),
    ("Person", Kw::PersonOrSystem("person")),
    (
        "SystemQueue_Ext",
        Kw::PersonOrSystem("external_system_queue"),
    ),
    ("SystemDb_Ext", Kw::PersonOrSystem("external_system_db")),
    ("System_Ext", Kw::PersonOrSystem("external_system")),
    ("SystemQueue", Kw::PersonOrSystem("system_queue")),
    ("SystemDb", Kw::PersonOrSystem("system_db")),
    ("System", Kw::PersonOrSystem("system")),
    ("Boundary", Kw::Boundary(None)),
    ("Enterprise_Boundary", Kw::Boundary(Some("ENTERPRISE"))),
    ("System_Boundary", Kw::Boundary(Some("SYSTEM"))),
    (
        "ContainerQueue_Ext",
        Kw::Container("external_container_queue"),
    ),
    ("ContainerDb_Ext", Kw::Container("external_container_db")),
    ("Container_Ext", Kw::Container("external_container")),
    ("ContainerQueue", Kw::Container("container_queue")),
    ("ContainerDb", Kw::Container("container_db")),
    ("Container", Kw::Container("container")),
    ("Container_Boundary", Kw::ContainerBoundary),
    (
        "ComponentQueue_Ext",
        Kw::Component("external_component_queue"),
    ),
    ("ComponentDb_Ext", Kw::Component("external_component_db")),
    ("Component_Ext", Kw::Component("external_component")),
    ("ComponentQueue", Kw::Component("component_queue")),
    ("ComponentDb", Kw::Component("component_db")),
    ("Component", Kw::Component("component")),
    ("Deployment_Node", Kw::Node("node")),
    ("Node", Kw::Node("node")),
    ("Node_L", Kw::Node("nodeL")),
    ("Node_R", Kw::Node("nodeR")),
    ("Rel", Kw::Rel("rel")),
    ("BiRel", Kw::Rel("birel")),
    ("Rel_Up", Kw::Rel("rel_u")),
    ("Rel_U", Kw::Rel("rel_u")),
    ("Rel_Down", Kw::Rel("rel_d")),
    ("Rel_D", Kw::Rel("rel_d")),
    ("Rel_Left", Kw::Rel("rel_l")),
    ("Rel_L", Kw::Rel("rel_l")),
    ("Rel_Right", Kw::Rel("rel_r")),
    ("Rel_R", Kw::Rel("rel_r")),
    ("Rel_Back", Kw::Rel("rel_b")),
    ("RelIndex", Kw::RelIndex),
    ("UpdateElementStyle", Kw::UpdateElStyle),
    ("UpdateRelStyle", Kw::UpdateRelStyle),
    ("UpdateLayoutConfig", Kw::UpdateLayoutConfig),
];

/// The diagram headers.
const HEADERS: [&str; 5] = [
    "C4Context",
    "C4Container",
    "C4Component",
    "C4Dynamic",
    "C4Deployment",
];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Header(&'static str),
    /// A line holding `direction TB` (or `BT`, `RL`, `LR`) anywhere, which
    /// the grammar takes only as the whole diagram.
    Direction,
    /// `title …`, with the text after `title `.
    Title(String),
    /// `accDescription …`.
    AccDescription(String),
    /// `accTitle: …`, untrimmed.
    AccTitle(String),
    /// `accDescr: …` or the inside of `accDescr { … }`, untrimmed.
    AccDescr(String),
    Newline,
    Keyword(Kw),
    /// A quoted string or bare text.
    Str(String),
    /// `$key=` of a `$key="value"` pair.
    StrKey(String),
    StrValue(String),
    /// An empty attribute (`""`, `,,`, or `( ,`).
    Empty,
    LBrace,
    RBrace,
    /// The end of the input inside a keyword's state, before its `(`.
    EofInStruct,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    /// A keyword's state, before its `(`.
    Struct,
    Attribute,
    Str,
    StrKv,
    StrKvKey,
    StrKvValue,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

/// Whether `c` is a word character (`\w`).
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The length of the run of `s`'s leading characters that satisfy `f`.
fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.find(|c: char| !f(c)).unwrap_or(s.len())
}

/// JavaScript's `\s`.
fn js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `.*direction\s+(TB|BT|RL|LR)`: whether the line `s` starts holds a
/// `direction` statement.
fn direction(s: &str) -> bool {
    let line = &s[..s.find('\n').unwrap_or(s.len())];
    line.match_indices("direction").any(|(i, _)| {
        let rest = &s[i + "direction".len()..];
        let n = run(rest, js_space);
        n > 0
            && ["TB", "BT", "RL", "LR"]
                .iter()
                .any(|d| rest[n..].starts_with(d))
    })
}

/// `"<kw>"\s[^#\n;]+`: the text after the keyword and its space.
fn keyword_text<'a>(s: &'a str, kw: &str) -> Option<(usize, &'a str)> {
    let rest = s.strip_prefix(kw)?;
    let sp = rest.chars().next().filter(|&c| js_space(c))?;
    let after = &rest[sp.len_utf8()..];
    let n = run(after, |c| !matches!(c, '#' | '\n' | ';'));
    (n > 0).then(|| (kw.len() + sp.len_utf8() + n, &after[..n]))
}

/// `<kw>\s*"<c>"\s*`: the length matched.
fn keyword_then(s: &str, kw: &str, c: char) -> Option<usize> {
    let rest = s.strip_prefix(kw)?;
    let n = run(rest, js_space);
    let after = rest[n..].strip_prefix(c)?;
    Some(s.len() - after.len() + run(after, js_space))
}

/// A whole-word keyword at the start of `s` (jison appends `\b` to a rule
/// that ends in a word character).
fn keyword(s: &str, kw: &str) -> bool {
    s.starts_with(kw) && !s[kw.len()..].starts_with(word)
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut stack: Vec<State> = Vec::new();
    let mut at = 0;
    while at < src.len() {
        let s = &src[at..];
        let first = s.chars().next().unwrap_or('\0');
        let (len, tok) = match stack.last().copied() {
            None => {
                if direction(s) {
                    (s.len(), Some(Tok::Direction))
                } else if let Some((n, v)) = keyword_text(s, "title") {
                    (n, Some(Tok::Title(v.to_string())))
                } else if let Some((n, v)) = keyword_text(s, "accDescription") {
                    (n, Some(Tok::AccDescription(v.to_string())))
                } else if let Some(n) = keyword_then(s, "accTitle", ':') {
                    stack.push(State::AccTitle);
                    (n, None)
                } else if let Some(n) = keyword_then(s, "accDescr", ':') {
                    stack.push(State::AccDescr);
                    (n, None)
                } else if let Some(n) = keyword_then(s, "accDescr", '{') {
                    stack.push(State::AccDescrMultiline);
                    (n, None)
                } else if s.starts_with("%%") {
                    // A comment, with the line breaks after it.
                    let n = run(s, |c| c != '\n');
                    (n + run(&s[n..], |c| c == '\n' || c == '\r'), None)
                } else if let Some(n) = newline(s) {
                    (n, Some(Tok::Newline))
                } else if js_space(first) {
                    (run(s, js_space), None)
                } else if let Some(h) = HEADERS.iter().find(|h| keyword(s, h)) {
                    (h.len(), Some(Tok::Header(h)))
                } else if let Some((k, kw)) = KEYWORDS.iter().find(|(k, _)| keyword(s, k)) {
                    stack.push(State::Struct);
                    (k.len(), Some(Tok::Keyword(*kw)))
                } else if first == '{' {
                    (1, Some(Tok::LBrace))
                } else if first == '}' {
                    (1, Some(Tok::RBrace))
                } else {
                    return Err(lex_error(s));
                }
            }
            Some(State::AccTitle | State::AccDescr) => {
                let n = run(s, |c| c != '\n');
                let v = s[..n].to_string();
                let tok = if stack.pop() == Some(State::AccTitle) {
                    Tok::AccTitle(v)
                } else {
                    Tok::AccDescr(v)
                };
                (n, Some(tok))
            }
            Some(State::AccDescrMultiline) => {
                if first == '}' {
                    stack.pop();
                    (1, None)
                } else {
                    let n = run(s, |c| c != '}');
                    (n, Some(Tok::AccDescr(s[..n].to_string())))
                }
            }
            Some(State::Struct) => {
                if first == '(' {
                    stack.push(State::Attribute);
                    let n = 1 + run(&s[1..], |c| c == ' ');
                    if s[n..].starts_with(',') {
                        (n + 1, Some(Tok::Empty))
                    } else {
                        (1, None)
                    }
                } else if first == ')' {
                    stack.pop();
                    stack.pop();
                    (1, None)
                } else {
                    return Err(lex_error(s));
                }
            }
            Some(State::Attribute) => {
                let spaces = run(s, |c| c == ' ');
                if first == ')' {
                    stack.pop();
                    stack.pop();
                    (1, None)
                } else if s.starts_with(",,") {
                    (2, Some(Tok::Empty))
                } else if first == ',' {
                    (1, None)
                } else if s[spaces..].starts_with("\"\"") {
                    (spaces + 2, Some(Tok::Empty))
                } else if s[spaces..].starts_with('"') {
                    stack.push(State::Str);
                    (spaces + 1, None)
                } else if s[spaces..].starts_with('$') {
                    stack.push(State::StrKv);
                    (spaces + 1, None)
                } else {
                    let n = run(s, |c| c != ',');
                    (n, Some(Tok::Str(s[..n].to_string())))
                }
            }
            Some(State::Str) => {
                if first == '"' {
                    stack.pop();
                    (1, None)
                } else {
                    let n = run(s, |c| c != '"');
                    (n, Some(Tok::Str(s[..n].to_string())))
                }
            }
            Some(State::StrKv) => {
                let n = run(s, |c| c != '=');
                stack.push(State::StrKvKey);
                (n, Some(Tok::StrKey(s[..n].to_string())))
            }
            Some(State::StrKvKey) => {
                let spaces = run(&s[1..], |c| c == ' ');
                if first == '=' && s[1 + spaces..].starts_with('"') {
                    stack.pop();
                    stack.push(State::StrKvValue);
                    (spaces + 2, None)
                } else {
                    return Err(lex_error(s));
                }
            }
            Some(State::StrKvValue) => {
                if first == '"' {
                    stack.pop();
                    stack.pop();
                    (1, None)
                } else {
                    let n = run(s, |c| c != '"');
                    (n, Some(Tok::StrValue(s[..n].to_string())))
                }
            }
        };
        if let Some(t) = tok {
            toks.push(t);
        }
        at += len;
    }
    match stack.last() {
        Some(State::Struct) => toks.push(Tok::EofInStruct),
        // jison's lexer returns its bare end of input in an attribute list,
        // which the grammar does not accept.
        Some(
            State::Attribute | State::Str | State::StrKv | State::StrKvKey | State::StrKvValue,
        ) => {
            return Err(Error::Parse(
                "C4: the input ends inside an attribute list".into(),
            ));
        }
        _ => {}
    }
    Ok(toks)
}

/// `\s*(\r?\n)+`: white space that runs to a line break, through the last
/// line break of the run.
fn newline(s: &str) -> Option<usize> {
    let n = run(s, js_space);
    let last = s[..n].rfind('\n')?;
    Some(last + 1)
}

fn lex_error(s: &str) -> Error {
    let near: String = s.chars().take(20).collect();
    Error::Parse(format!("C4: unrecognised text near {near:?}"))
}

/// An attribute: text, or a `$key="value"` pair.
#[derive(Debug, Clone, PartialEq)]
enum Attr {
    Str(String),
    Kv(String, String),
}

impl Attr {
    /// The attribute as text; a pair is an object, which no text field
    /// takes.
    fn text(&self) -> Option<&str> {
        match self {
            Attr::Str(s) => Some(s),
            Attr::Kv(..) => None,
        }
    }
}

/// The fields a `$key="value"` pair can set on an element, boundary or
/// relationship.
trait Fields {
    /// `obj[key] = { text: value }`: a pair in a text position.
    fn set_text(&mut self, key: &str, value: &str);
    /// `obj[key] = value`: a pair in any other position.
    fn set_value(&mut self, key: &str, value: &str);
}

/// A text field (`descr`, `techn`, `type`): the text written, `""` when
/// left out, or whatever field a pair there names.
fn text_field<T: Fields>(
    obj: &mut T,
    attr: Option<&Attr>,
    slot: fn(&mut T) -> &mut Option<String>,
) {
    match attr {
        Some(Attr::Kv(k, v)) => obj.set_text(k, v),
        Some(Attr::Str(s)) => *slot(obj) = Some(s.clone()),
        None => *slot(obj) = Some(String::new()),
    }
}

/// A value field (`tags`, `link`): a pair sets the field it names; text
/// sets this one, which nothing reads.
fn value_field<T: Fields>(obj: &mut T, attr: Option<&Attr>) {
    if let Some(Attr::Kv(k, v)) = attr {
        obj.set_value(k, v);
    }
}

impl Fields for C4Shape {
    fn set_text(&mut self, key: &str, value: &str) {
        match key {
            "label" => self.label = value.to_string(),
            "descr" => self.descr = Some(value.to_string()),
            "techn" => self.techn = Some(value.to_string()),
            "type" => self.type_ = Some(value.to_string()),
            "sprite" => self.sprite = true,
            _ => {}
        }
    }
    fn set_value(&mut self, key: &str, value: &str) {
        match key {
            "sprite" => self.sprite = !value.is_empty(),
            "bgColor" => self.bg_color = Some(value.to_string()),
            "fontColor" => self.font_color = Some(value.to_string()),
            "borderColor" => self.border_color = Some(value.to_string()),
            _ => {}
        }
    }
}

impl Fields for C4Boundary {
    fn set_text(&mut self, key: &str, value: &str) {
        match key {
            "label" => self.label = value.to_string(),
            "descr" => self.descr = Some(value.to_string()),
            "type" => self.type_ = Some(value.to_string()),
            "sprite" => self.sprite = true,
            _ => {}
        }
    }
    fn set_value(&mut self, key: &str, value: &str) {
        match key {
            "sprite" => self.sprite = !value.is_empty(),
            "bgColor" => self.bg_color = Some(value.to_string()),
            "fontColor" => self.font_color = Some(value.to_string()),
            "borderColor" => self.border_color = Some(value.to_string()),
            _ => {}
        }
    }
}

impl Fields for C4Rel {
    fn set_text(&mut self, key: &str, value: &str) {
        match key {
            "label" => self.label = value.to_string(),
            "descr" => self.descr = Some(value.to_string()),
            "techn" => self.techn = Some(value.to_string()),
            _ => {}
        }
    }
    fn set_value(&mut self, key: &str, value: &str) {
        match key {
            "textColor" => self.text_color = Some(value.to_string()),
            "lineColor" => self.line_color = Some(value.to_string()),
            "offsetX" => self.offset_x = Some(parse_int(value)),
            "offsetY" => self.offset_y = Some(parse_int(value)),
            _ => {}
        }
    }
}

impl C4Rel {
    /// `rel[key] = n`: a number in any field. A colour that is `NaN` or 0
    /// is falsy, so the renderer falls back on its default.
    fn set_number(&mut self, key: &str, n: f64) {
        let colour = || (n != 0.0 && !n.is_nan()).then(|| format!("{n}"));
        match key {
            "textColor" => self.text_color = colour(),
            "lineColor" => self.line_color = colour(),
            "offsetX" => self.offset_x = Some(n),
            "offsetY" => self.offset_y = Some(n),
            _ => {}
        }
    }
}

/// JavaScript's `parseInt(s)`: the integer the text starts with, `NaN`
/// when there is none.
pub(crate) fn parse_int(s: &str) -> f64 {
    let t = s.trim_start_matches(js_space);
    let (sign, digits) = match t.strip_prefix('-') {
        Some(d) => (-1.0, d),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    let (radix, digits) = match digits.get(..2) {
        Some(p) if p.eq_ignore_ascii_case("0x") => (16, &digits[2..]),
        _ => (10, digits),
    };
    let n = run(digits, |c| c.is_digit(radix));
    if n == 0 {
        return f64::NAN;
    }
    sign * digits[..n].chars().fold(0.0, |v, c| {
        v * radix as f64 + c.to_digit(radix).unwrap_or(0) as f64
    })
}

/// The alias an attribute names: text, as written.
fn alias(attr: Option<&Attr>, what: &str) -> Result<String> {
    match attr {
        Some(Attr::Str(s)) => Ok(s.clone()),
        _ => Err(Error::Parse(format!("C4: {what} needs an alias"))),
    }
}

/// `c4Db`'s state while parsing.
struct Db {
    d: C4Diagram,
    boundary_parse_stack: Vec<String>,
    current_boundary_parse: String,
    parent_boundary_parse: String,
    wrap: bool,
}

impl Db {
    fn new(wrap: bool) -> Db {
        Db {
            d: C4Diagram {
                boundaries: vec![C4Boundary {
                    alias: "global".into(),
                    label: "global".into(),
                    type_: Some("global".into()),
                    ..C4Boundary::default()
                }],
                shape_in_row: 4.0,
                boundary_in_row: 2.0,
                ..C4Diagram::default()
            },
            boundary_parse_stack: vec![String::new()],
            current_boundary_parse: "global".into(),
            parent_boundary_parse: String::new(),
            wrap,
        }
    }

    /// The element `alias` names, declared now if it is new.
    fn shape(&mut self, alias: String) -> &mut C4Shape {
        let i = match self.d.shapes.iter().position(|s| s.alias == alias) {
            Some(i) => i,
            None => {
                self.d.shapes.push(C4Shape {
                    alias,
                    ..C4Shape::default()
                });
                self.d.shapes.len() - 1
            }
        };
        &mut self.d.shapes[i]
    }

    /// `addPersonOrSystem`, `addContainer` and `addComponent`: the latter
    /// two take a technology before the description.
    fn add_shape(&mut self, kind: &'static str, attrs: &[Attr], techn: bool) -> Result<()> {
        let alias = alias(attrs.first(), kind)?;
        let label = attrs.get(1);
        let rest = &attrs[attrs.len().min(2)..];
        let (techn_attr, rest) = if techn {
            (rest.first(), rest.get(1..).unwrap_or(&[]))
        } else {
            (None, rest)
        };
        let parent = self.current_boundary_parse.clone();
        let wrap = self.wrap;
        let shape = self.shape(alias);
        shape.label = match label {
            Some(a) => a
                .text()
                .ok_or_else(|| Error::Parse("C4: a label must be text".into()))?
                .to_string(),
            None => String::new(),
        };
        if techn {
            text_field(shape, techn_attr, |s| &mut s.techn);
        }
        text_field(shape, rest.first(), |s| &mut s.descr);
        match rest.get(1) {
            Some(Attr::Kv(k, v)) => shape.set_value(k, v),
            Some(Attr::Str(s)) => shape.sprite = !s.is_empty(),
            None => shape.sprite = false,
        }
        value_field(shape, rest.get(2));
        value_field(shape, rest.get(3));
        shape.type_c4_shape = kind.to_string();
        shape.parent_boundary = parent;
        shape.wrap = wrap;
        Ok(())
    }

    /// `addPersonOrSystemBoundary`, `addContainerBoundary` and
    /// `addDeploymentNode`.
    fn add_boundary(
        &mut self,
        attrs: &[Attr],
        default_type: &str,
        node: Option<&str>,
    ) -> Result<()> {
        let alias = alias(attrs.first(), "a boundary")?;
        let i = match self.d.boundaries.iter().position(|b| b.alias == alias) {
            Some(i) => i,
            None => {
                self.d.boundaries.push(C4Boundary {
                    alias: alias.clone(),
                    ..C4Boundary::default()
                });
                self.d.boundaries.len() - 1
            }
        };
        let b = &mut self.d.boundaries[i];
        b.label = match attrs.get(1) {
            Some(a) => a
                .text()
                .ok_or_else(|| Error::Parse("C4: a label must be text".into()))?
                .to_string(),
            None => String::new(),
        };
        match attrs.get(2) {
            Some(Attr::Kv(k, v)) => b.set_text(k, v),
            Some(Attr::Str(s)) => b.type_ = Some(s.clone()),
            None => b.type_ = Some(default_type.to_string()),
        }
        let mut rest = &attrs[attrs.len().min(3)..];
        if node.is_some() {
            // `addDeploymentNode` takes a sprite after the description but
            // never reads it.
            text_field(b, rest.first(), |b| &mut b.descr);
            rest = rest.get(2..).unwrap_or(&[]);
        }
        value_field(b, rest.first());
        value_field(b, rest.get(1));
        if let Some(n) = node {
            b.node_type = Some(n.to_string());
        }
        b.parent_boundary = self.current_boundary_parse.clone();
        b.wrap = self.wrap;
        self.parent_boundary_parse = std::mem::replace(&mut self.current_boundary_parse, alias);
        self.boundary_parse_stack
            .push(self.parent_boundary_parse.clone());
        Ok(())
    }

    fn pop_boundary_parse_stack(&mut self) {
        self.current_boundary_parse = self.parent_boundary_parse.clone();
        self.boundary_parse_stack.pop();
        self.parent_boundary_parse = self.boundary_parse_stack.pop().unwrap_or_default();
        self.boundary_parse_stack
            .push(self.parent_boundary_parse.clone());
    }

    /// `addRel`: `from, to, label, ?techn, ?descr, ?sprite, ?tags, $link`.
    fn add_rel(&mut self, kind: &str, attrs: &[Attr]) -> Result<()> {
        let (Some(from), Some(to), Some(label)) = (attrs.first(), attrs.get(1), attrs.get(2))
        else {
            return Ok(());
        };
        let (Some(from), Some(to)) = (from.text(), to.text()) else {
            return Err(Error::Parse(
                "C4: a relationship's ends must be aliases".into(),
            ));
        };
        let i = match self
            .d
            .rels
            .iter()
            .position(|r| r.from == from && r.to == to)
        {
            Some(i) => i,
            None => {
                self.d.rels.push(C4Rel::default());
                self.d.rels.len() - 1
            }
        };
        let r = &mut self.d.rels[i];
        r.type_ = kind.to_string();
        r.from = from.to_string();
        r.to = to.to_string();
        r.label = label
            .text()
            .ok_or_else(|| Error::Parse("C4: a label must be text".into()))?
            .to_string();
        text_field(r, attrs.get(3), |r| &mut r.techn);
        text_field(r, attrs.get(4), |r| &mut r.descr);
        for a in attrs.iter().skip(5).take(3) {
            value_field(r, Some(a));
        }
        r.wrap = self.wrap;
        Ok(())
    }

    /// `updateElStyle`: `elementName, ?bgColor, ?fontColor, ?borderColor,
    /// ?shadowing, ?shape, ?sprite, ?techn, ?legendText, ?legendSprite`.
    fn update_el_style(&mut self, attrs: &[Attr]) {
        let Some(name) = attrs.first().and_then(Attr::text) else {
            return;
        };
        const POSITIONS: [&str; 6] = [
            "bgColor",
            "fontColor",
            "borderColor",
            "shadowing",
            "shape",
            "sprite",
        ];
        let apply = |obj: &mut dyn Fields| {
            for (i, a) in attrs.iter().skip(1).enumerate() {
                match a {
                    Attr::Kv(k, v) => obj.set_value(k, v),
                    Attr::Str(s) => {
                        if let Some(k) = POSITIONS.get(i) {
                            obj.set_value(k, s);
                        }
                    }
                }
            }
        };
        if let Some(s) = self.d.shapes.iter_mut().find(|s| s.alias == name) {
            apply(s);
        } else if let Some(b) = self.d.boundaries.iter_mut().find(|b| b.alias == name) {
            apply(b);
        }
    }

    /// `updateRelStyle`: `from, to, ?textColor, ?lineColor, ?offsetX,
    /// ?offsetY`.
    fn update_rel_style(&mut self, attrs: &[Attr]) {
        let (Some(from), Some(to)) = (
            attrs.first().and_then(Attr::text),
            attrs.get(1).and_then(Attr::text),
        ) else {
            return;
        };
        let Some(r) = self
            .d
            .rels
            .iter_mut()
            .find(|r| r.from == from && r.to == to)
        else {
            return;
        };
        const POSITIONS: [&str; 4] = ["textColor", "lineColor", "offsetX", "offsetY"];
        for (i, a) in attrs.iter().skip(2).enumerate() {
            match a {
                // In the offsets' positions a pair's value is `parseInt`ed,
                // whatever field it names.
                Attr::Kv(k, v) if i >= 2 => r.set_number(k, parse_int(v)),
                Attr::Kv(k, v) => r.set_value(k, v),
                Attr::Str(s) => {
                    if let Some(k) = POSITIONS.get(i) {
                        r.set_value(k, s);
                    }
                }
            }
        }
    }

    /// `updateLayoutConfig`: `?c4ShapeInRow, ?c4BoundaryInRow`. A pair
    /// counts by its position, whatever its key.
    fn update_layout_config(&mut self, attrs: &[Attr]) {
        let value = |a: Option<&Attr>| match a {
            Some(Attr::Str(s)) | Some(Attr::Kv(_, s)) => parse_int(s),
            None => f64::NAN,
        };
        let shapes = value(attrs.first());
        let boundaries = value(attrs.get(1));
        if shapes >= 1.0 {
            self.d.shape_in_row = shapes;
        }
        if boundaries >= 1.0 {
            self.d.boundary_in_row = boundaries;
        }
    }
}

/// `commonDb.setAccDescription`: sanitised, with the white space after
/// each line break removed.
fn set_acc_description(t: &str) -> String {
    let s = sanitize(t);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            while chars.peek().is_some_and(|c| js_space(*c)) {
                chars.next();
            }
        }
    }
    out
}

struct Parser {
    toks: std::iter::Peekable<std::vec::IntoIter<Tok>>,
    db: Db,
}

impl Parser {
    fn peek(&mut self) -> Option<&Tok> {
        self.toks.peek()
    }

    fn error(&mut self, what: &str) -> Error {
        Error::Parse(format!("C4: expected {what}, found {:?}", self.peek()))
    }

    /// The attributes after a keyword: one or more.
    fn attributes(&mut self) -> Result<Vec<Attr>> {
        let mut attrs = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Str(_)) => {
                    let Some(Tok::Str(s)) = self.toks.next() else {
                        unreachable!()
                    };
                    attrs.push(Attr::Str(s.trim().to_string()));
                }
                Some(Tok::Empty) => {
                    self.toks.next();
                    attrs.push(Attr::Str(String::new()));
                }
                Some(Tok::StrKey(_)) => {
                    let Some(Tok::StrKey(k)) = self.toks.next() else {
                        unreachable!()
                    };
                    match self.toks.next() {
                        Some(Tok::StrValue(v)) => {
                            attrs.push(Attr::Kv(k.trim().to_string(), v.trim().to_string()))
                        }
                        other => {
                            return Err(Error::Parse(format!(
                                "C4: expected the value of ${k}, found {other:?}"
                            )))
                        }
                    }
                }
                _ => break,
            }
        }
        if attrs.is_empty() {
            return Err(self.error("attributes"));
        }
        Ok(attrs)
    }

    /// `statements` (at the top, up to the end) or a boundary's
    /// `diagramStatements` (up to its `}`).
    fn statements(&mut self, in_boundary: bool) -> Result<()> {
        let mut first = true;
        loop {
            let other = match self.toks.next() {
                Some(Tok::Title(t)) => {
                    self.db.d.title = Some(sanitize(&t));
                    true
                }
                Some(Tok::AccDescription(t)) => {
                    self.db.d.acc_descr = Some(set_acc_description(&t));
                    true
                }
                Some(Tok::AccTitle(t)) => {
                    self.db.d.title = Some(sanitize(t.trim()));
                    true
                }
                Some(Tok::AccDescr(t)) => {
                    self.db.d.acc_descr = Some(set_acc_description(t.trim()));
                    true
                }
                Some(Tok::Keyword(kw)) => {
                    let attrs = self.attributes()?;
                    self.statement(kw, attrs)?;
                    false
                }
                other => {
                    return Err(Error::Parse(format!(
                        "C4: expected a statement, found {other:?}"
                    )))
                }
            };
            if other && in_boundary && first {
                return Err(Error::Parse(
                    "C4: a boundary must start with an element or relationship".into(),
                ));
            }
            first = false;
            let end = |t: Option<&Tok>| match t {
                None => !in_boundary,
                Some(Tok::RBrace) => in_boundary,
                _ => false,
            };
            if self.peek() == Some(&Tok::Newline) {
                self.toks.next();
            } else if !end(self.peek()) && !(other && matches!(self.peek(), Some(Tok::Keyword(_))))
            {
                return Err(self.error("a line break"));
            }
            if end(self.peek()) {
                return Ok(());
            }
        }
    }

    fn statement(&mut self, kw: Kw, mut attrs: Vec<Attr>) -> Result<()> {
        let db = &mut self.db;
        match kw {
            Kw::PersonOrSystem(k) => db.add_shape(k, &attrs, false)?,
            Kw::Container(k) | Kw::Component(k) => db.add_shape(k, &attrs, true)?,
            Kw::Boundary(spliced) => {
                if let Some(t) = spliced {
                    attrs.insert(attrs.len().min(2), Attr::Str(t.to_string()));
                }
                db.add_boundary(&attrs, "system", None)?;
            }
            Kw::ContainerBoundary => {
                attrs.insert(attrs.len().min(2), Attr::Str("CONTAINER".into()));
                db.add_boundary(&attrs, "container", None)?;
            }
            Kw::Node(n) => db.add_boundary(&attrs, "node", Some(n))?,
            Kw::Rel(k) => db.add_rel(k, &attrs)?,
            Kw::RelIndex => db.add_rel("rel", &attrs[1..])?,
            Kw::UpdateElStyle => db.update_el_style(&attrs),
            Kw::UpdateRelStyle => db.update_rel_style(&attrs),
            Kw::UpdateLayoutConfig => db.update_layout_config(&attrs),
        }
        if kw.is_boundary() {
            // `{` and a line break, or a line break, `{` and maybe another.
            match self.toks.next() {
                Some(Tok::LBrace) => {
                    if self.toks.next() != Some(Tok::Newline) {
                        return Err(Error::Parse("C4: expected a line break after `{`".into()));
                    }
                }
                Some(Tok::Newline) => {
                    if self.toks.next() != Some(Tok::LBrace) {
                        return Err(Error::Parse("C4: expected `{` after a boundary".into()));
                    }
                    if self.peek() == Some(&Tok::Newline) {
                        self.toks.next();
                    }
                }
                other => return Err(Error::Parse(format!("C4: expected `{{`, found {other:?}"))),
            }
            self.statements(true)?;
            self.toks.next(); // `}`
            self.db.pop_boundary_parse_stack();
        }
        Ok(())
    }
}

/// Parse a C4 diagram. `original` is the full source (for its
/// configuration), `source` the diagram text after the frontmatter.
pub fn parse(original: &str, source: &str) -> Result<C4Diagram> {
    let text = super::xychart::preprocess(source);
    let entries = config::entries(original);
    // The elements' `wrap` is the top-level setting, which `c4.wrap` gates.
    let wrap = get(&entries, "wrap") == Some("true");

    let toks = lex(&text)?;
    if toks
        .iter()
        .any(|t| matches!(t, Tok::Direction | Tok::EofInStruct))
    {
        return Err(Error::Parse(
            "C4: unexpected `direction` or end of input".into(),
        ));
    }
    let mut p = Parser {
        toks: toks.into_iter().peekable(),
        db: Db::new(wrap),
    };
    match p.toks.next() {
        Some(Tok::Header(h)) => p.db.d.c4_type = h.to_string(),
        other => {
            return Err(Error::Parse(format!(
                "C4: expected the header, found {other:?}"
            )))
        }
    }
    if p.toks.next() != Some(Tok::Newline) {
        return Err(Error::Parse(
            "C4: expected a line break after the header".into(),
        ));
    }
    p.statements(false)?;
    let mut d = p.db.d;
    d.config = read_config(&entries);
    let theme = get(&entries, "theme").and_then(super::theme_from_str);
    d.theme_explicit = theme.is_some();
    d.theme = theme.unwrap_or(Theme::Default);
    Ok(d)
}

/// A configuration value, trimmed.
fn get<'a>(entries: &'a [(String, String)], key: &str) -> Option<&'a str> {
    config::get(entries, key).map(str::trim)
}

/// The `c4` configuration.
fn read_config(entries: &[(String, String)]) -> C4Config {
    let get = |k: &str| get(entries, k);
    let mut c = C4Config::default();
    let num = |k: &str| get(&format!("c4.{k}")).and_then(|v| v.parse::<f64>().ok());
    for (key, slot) in [
        ("diagramMarginX", &mut c.diagram_margin_x),
        ("diagramMarginY", &mut c.diagram_margin_y),
        ("c4ShapeMargin", &mut c.c4_shape_margin),
        ("c4ShapePadding", &mut c.c4_shape_padding),
        ("width", &mut c.width),
        ("height", &mut c.height),
        ("nextLinePaddingX", &mut c.next_line_padding_x),
    ] {
        if let Some(v) = num(key) {
            *slot = v;
        }
    }
    if let Some(v) = get("c4.wrap") {
        c.wrap = v == "true";
    }
    if let Some(v) = get("c4.useMaxWidth") {
        c.use_max_width = v == "true";
    }
    c.text_placement = match get("c4.textPlacement") {
        Some("fo") => C4TextPlacement::Fo,
        Some("old") => C4TextPlacement::Old,
        _ => C4TextPlacement::Tspan,
    };
    let unquote = |v: &str| v.trim_matches(|c| c == '"' || c == '\'').to_string();
    let names: Vec<String> = c.fonts.keys().cloned().collect();
    for name in names {
        let font: &mut C4Font = c.fonts.get_mut(&name).expect("a configured font");
        if let Some(v) = get(&format!("c4.{name}FontFamily")) {
            font.family = v.to_string();
        }
        if let Some(v) = num(&format!("{name}FontSize")) {
            font.size = v;
        }
        if let Some(v) = get(&format!("c4.{name}FontWeight")) {
            font.weight = unquote(v);
        }
        if let Some((bg, border)) = c.colors.get_mut(&name) {
            if let Some(v) = get(&format!("c4.{name}_bg_color")) {
                *bg = unquote(v);
            }
            if let Some(v) = get(&format!("c4.{name}_border_color")) {
                *border = unquote(v);
            }
        }
    }
    // `setConf`: `c4.fontFamily`, `fontSize` and `fontWeight` set the
    // person, system and message fonts.
    for name in ["person", "system", "message"] {
        let font = c.fonts.get_mut(name).expect("a configured font");
        if let Some(v) = get("c4.fontFamily") {
            font.family = v.to_string();
        }
        if let Some(v) = num("fontSize") {
            font.size = v;
        }
        if let Some(v) = get("c4.fontWeight") {
            font.weight = unquote(v);
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> C4Diagram {
        parse(src, src).unwrap()
    }

    #[test]
    fn elements_boundaries_and_rels() {
        let d = p(concat!(
            "C4Context\ntitle T\nEnterprise_Boundary(b0, \"B\") {\n",
            "  Person(a, \"A\", \"desc\")\n  System_Ext(s, \"S\")\n}\n",
            "Rel(a, s, \"Uses\", \"HTTP\")\n",
        ));
        assert_eq!(d.c4_type, "C4Context");
        assert_eq!(d.title.as_deref(), Some("T"));
        assert_eq!(d.shapes.len(), 2);
        assert_eq!(d.shapes[0].type_c4_shape, "person");
        assert_eq!(d.shapes[0].parent_boundary, "b0");
        assert_eq!(d.shapes[0].descr.as_deref(), Some("desc"));
        assert_eq!(d.shapes[1].descr.as_deref(), Some(""));
        assert_eq!(d.boundaries[1].type_.as_deref(), Some("ENTERPRISE"));
        assert_eq!(d.boundaries[1].parent_boundary, "global");
        assert_eq!(d.rels[0].techn.as_deref(), Some("HTTP"));
    }

    #[test]
    fn pairs_set_the_field_they_name() {
        let d = p(concat!(
            "C4Container\nPerson(c, Customer, \"d\", $tags=\"v1.0\")\n",
            "Container(x, \"X\", $descr=\"D\")\n",
            "Container(y, \"Y\", \"T\", $descr=\"E\")\n",
            "Rel(c, x, \"Uses\")\nUpdateRelStyle(c, x, $offsetY=\"-40\", $textColor=\"red\")\n",
            "UpdateElementStyle(c, $fontColor=\"red\", $bgColor=\"grey\")\n",
            "UpdateLayoutConfig($c4ShapeInRow=\"3\", $c4BoundaryInRow=\"1\")\n",
        ));
        assert_eq!(d.shapes[0].label, "Customer");
        assert!(!d.shapes[0].sprite);
        // A pair in the technology's place sets the description, which the
        // missing description then resets, as in `c4Db`.
        assert_eq!(d.shapes[1].descr.as_deref(), Some(""));
        assert_eq!(d.shapes[1].techn, None);
        assert_eq!(d.shapes[2].techn.as_deref(), Some("T"));
        assert_eq!(d.shapes[2].descr.as_deref(), Some("E"));
        assert_eq!(d.rels[0].offset_y, Some(-40.0));
        assert_eq!(d.rels[0].text_color.as_deref(), Some("red"));
        assert_eq!(d.shapes[0].bg_color.as_deref(), Some("grey"));
        assert_eq!((d.shape_in_row, d.boundary_in_row), (3.0, 1.0));
    }

    #[test]
    fn bare_text_runs_to_the_next_comma() {
        let d = p("C4Context\nPerson(a, A)\nPerson(b, \"B\")\n");
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[0].label, "A)\nPerson(b");
        assert_eq!(d.shapes[0].descr.as_deref(), Some("B"));
    }

    #[test]
    fn accessibility_and_redeclaring() {
        let d = p(concat!(
            "C4Dynamic\naccTitle: Acc\naccDescr {\n  one\n  two\n}\n",
            "Person(a, \"A\")\nPerson(a, \"A2\")\nRelIndex(1, a, a, \"self\")\n",
        ));
        assert_eq!(d.title.as_deref(), Some("Acc"));
        assert_eq!(d.acc_descr.as_deref(), Some("one\ntwo"));
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[0].label, "A2");
        assert_eq!(d.rels[0].label, "self");
    }

    #[test]
    fn a_sprite_pair_in_the_sprite_position_sets_it() {
        let d = p(concat!(
            "C4Container\nContainer(c, \"C\", \"Rust\", \"desc\", $sprite=\"img\")\n",
            "Person(p, \"P\", \"d\", $sprite=\"img\")\n",
            "Person(q, \"Q\", \"d\", \"img\")\n",
            "Person(r, \"R\", \"d\", \"\")\n",
        ));
        let sprites: Vec<bool> = d.shapes.iter().map(|s| s.sprite).collect();
        assert_eq!(sprites, [true, true, true, false]);
    }

    #[test]
    fn rel_style_offsets_parse_any_pair() {
        let d = p(concat!(
            "C4Context\nPerson(a, \"A\")\nPerson(b, \"B\")\nRel(a, b, \"x\")\n",
            "UpdateRelStyle(a, b, $textColor=\"blue\", $lineColor=\"red\")\n",
            "UpdateRelStyle(a, b, $offsetX=\"10\", $offsetY=\"-20\", $lineColor=\"red\", $textColor=\"12px\")\n",
        ));
        let r = &d.rels[0];
        assert_eq!(r.text_color.as_deref(), Some("12"));
        assert_eq!(r.line_color, None);
        assert_eq!(r.offset_x, Some(10.0));
        assert_eq!(r.offset_y, Some(-20.0));
    }

    #[test]
    fn rejects_bad_input() {
        for src in [
            "C4Context\n",
            "C4Context Person(a, \"A\")\n",
            "C4Context\nPerson (a, \"A\")\n",
            "C4Context\nPerson(a, \"A\") Person(b, \"B\")\n",
            "C4Context\nBoundary(b, \"B\") {\n}\n",
            "C4Context\nBoundary(b, \"B\") {\ntitle x\nPerson(a, \"A\")\n}\n",
            "C4Context\nPerson(a, \"A\")\ndirection LR\n",
            "C4Contexts\nPerson(a, \"A\")\n",
            "C4Context\nPerson\n",
            "C4Context\nPerson(a, \"A\"",
            "C4Context\nPerson(a, A",
            "C4Context\nPerson(a, $label=\"A",
        ] {
            assert!(parse(src, src).is_err(), "{src:?}");
        }
    }

    #[test]
    fn parses_ints_like_javascript() {
        assert_eq!(parse_int(" -40px"), -40.0);
        assert_eq!(parse_int("0x1F"), 31.0);
        assert!(parse_int("x").is_nan());
    }

    #[test]
    fn reads_config() {
        let src = "---\nconfig:\n  theme: dark\n  c4:\n    diagramMarginX: 20\n    \
                   person_bg_color: \"#123456\"\n    messageFontSize: 10\n---\nC4Context\nPerson(a, \"A\")\n";
        let d = parse(src, "C4Context\nPerson(a, \"A\")\n").unwrap();
        assert_eq!(d.config.diagram_margin_x, 20.0);
        assert_eq!(d.config.colors["person"].0, "#123456");
        assert_eq!(d.config.fonts["message"].size, 10.0);
        assert_eq!(d.theme, Theme::Dark);
    }
}
