//! Wardley map parser: a port of mermaid 11.15's Langium `wardley` grammar
//! (`@mermaid-js/parser`) and of the bookkeeping in `wardleyParser.ts` and
//! `wardleyBuilder.ts`.
//!
//! The lexer is Chevrotain's as Langium builds it: at each position the first
//! token type that matches wins, in the order of [`lex_one`]. The keywords are
//! terminals without a word boundary, so a bare name cannot start with one
//! (`buyer` is the strategy `buy` and then `er`), and a bare name takes the
//! words after it (`Cup of Tea`) up to one that does not start with a letter or
//! a `(`.

use super::config;
use super::packet::int_len;
use super::pie::string;
use super::treemap::{common, Common};
use crate::ir::{
    Theme, WardleyAnnotation, WardleyDiagram, WardleyFlow, WardleyLink, WardleyNode,
    WardleyNodeKind, WardleyPipeline, WardleyPlaced, WardleyStage, WardleyStrategy, WardleyTrend,
};
use crate::{Error, Result};
use std::collections::HashMap;

/// The keywords, in the order the lexer tries them.
const KEYWORDS: [&str; 14] = [
    "wardley-beta",
    "size",
    "evolution",
    "anchor",
    "component",
    "label",
    "inertia",
    "evolve",
    "pipeline",
    "note",
    "annotations",
    "annotation",
    "accelerator",
    "deaccelerator",
];

const STRATEGIES: [(&str, WardleyStrategy); 4] = [
    ("build", WardleyStrategy::Build),
    ("buy", WardleyStrategy::Buy),
    ("outsource", WardleyStrategy::Outsource),
    ("market", WardleyStrategy::Market),
];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    AccDescr(String),
    AccTitle(String),
    Title(String),
    /// One of `[],@/()-{}`.
    Punct(char),
    /// `WARDLEY_NUMBER`, which has a decimal point.
    Number(f64),
    Int(f64),
    /// `ARROW`: `->`.
    Arrow,
    /// `LINK_PORT`: `+<>`, `+>` or `+<`.
    Port(WardleyFlow),
    /// `LINK_ARROW`, as written: `-->`, `-.->`, `>`, `+'…'<>`, `+'…'<` or
    /// `+'…'>`.
    LinkArrow(String),
    /// `LINK_LABEL`, without its `;`.
    LinkLabel(String),
    Strategy(WardleyStrategy),
    Keyword(&'static str),
    /// `NAME_WITH_SPACES` or `ID`.
    Name(String),
    /// A `STRING`, as Langium's converter reads it.
    Str(String),
    Newline,
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::AccDescr(_) => "accDescr".into(),
        Tok::AccTitle(_) => "accTitle".into(),
        Tok::Title(_) => "title".into(),
        Tok::Punct(c) => format!("`{c}`"),
        Tok::Number(_) => "a decimal number".into(),
        Tok::Int(_) => "a whole number".into(),
        Tok::Arrow => "`->`".into(),
        Tok::Port(_) => "a flow marker".into(),
        Tok::LinkArrow(s) => format!("`{s}`"),
        Tok::LinkLabel(_) => "a link label".into(),
        Tok::Strategy(s) => {
            let name = STRATEGIES.iter().find(|(_, t)| t == s).map_or("", |s| s.0);
            format!("`{name}`")
        }
        Tok::Keyword(k) => format!("`{k}`"),
        Tok::Name(s) => format!("`{s}`"),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Newline => "a line break".into(),
        Tok::Eof => "the end of the input".into(),
    }
}

/// `/[0-9]+\.[0-9]+/`.
fn number_len(s: &str) -> Option<usize> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(s);
    let fraction = digits(s[whole..].strip_prefix('.')?);
    (whole > 0 && fraction > 0).then_some(whole + 1 + fraction)
}

/// `LINK_ARROW`.
fn link_arrow_len(s: &str) -> Option<usize> {
    if let Some(a) = ["-->", "-.->", ">"].iter().find(|a| s.starts_with(**a)) {
        return Some(a.len());
    }
    let label = s.strip_prefix("+'")?;
    let end = label.find('\'')?;
    let head = &label[end + 1..];
    let head = ["<>", "<", ">"].iter().find(|h| head.starts_with(**h))?;
    Some(2 + end + 1 + head.len())
}

/// `NAME_WITH_SPACES`:
/// `/(?!title\s|accTitle|accDescr)[A-Za-z]B*(?:[ \t]+[A-Za-z(]B*)*/`, where `B`
/// is `[A-Za-z0-9_()&]|-(?!>)`.
fn name_len(s: &str) -> Option<usize> {
    let title = s
        .strip_prefix("title")
        .is_some_and(|r| r.starts_with(char::is_whitespace));
    if title || s.starts_with("accTitle") || s.starts_with("accDescr") {
        return None;
    }
    let b = s.as_bytes();
    let body = |mut i: usize| {
        while b.get(i).is_some_and(|c| {
            c.is_ascii_alphanumeric()
                || b"_()&".contains(c)
                || (*c == b'-' && b.get(i + 1) != Some(&b'>'))
        }) {
            i += 1;
        }
        i
    };
    if !b.first()?.is_ascii_alphabetic() {
        return None;
    }
    let mut end = body(1);
    loop {
        let blanks = b[end..]
            .iter()
            .take_while(|c| matches!(c, b' ' | b'\t'))
            .count();
        let next = end + blanks;
        let word = b
            .get(next)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'(');
        if blanks == 0 || !word {
            return Some(end);
        }
        end = body(next + 1);
    }
}

/// `ID`: `/[\w]([-\w]*\w)?/`.
fn id_len(s: &str) -> usize {
    let word = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
    let b = s.as_bytes();
    if !b.first().is_some_and(word) {
        return 0;
    }
    let run = b.iter().take_while(|c| word(c) || **c == b'-').count();
    b[..run].iter().rposition(word).map_or(0, |i| i + 1)
}

/// The token at the start of `s` (`None` for a hidden one) and its length.
fn lex_one(s: &str) -> Option<(Option<Tok>, usize)> {
    let tok = |t: Tok, len: usize| Some((Some(t), len));
    if let Some(c) = s.chars().next().filter(|c| "[],@/(){}".contains(*c)) {
        return tok(Tok::Punct(c), 1);
    }
    // A `-` gives way to the longer tokens that start with one.
    if s.starts_with('-') && !s.starts_with("->") && link_arrow_len(s).is_none() {
        return tok(Tok::Punct('-'), 1);
    }
    if let Some(n) = number_len(s) {
        return tok(Tok::Number(s[..n].parse().unwrap_or(f64::NAN)), n);
    }
    if s.starts_with("->") {
        return tok(Tok::Arrow, 2);
    }
    for (port, flow) in [
        ("+<>", WardleyFlow::Both),
        ("+>", WardleyFlow::Forward),
        ("+<", WardleyFlow::Backward),
    ] {
        if s.starts_with(port) {
            return tok(Tok::Port(flow), port.len());
        }
    }
    if let Some(n) = link_arrow_len(s) {
        return tok(Tok::LinkArrow(s[..n].to_string()), n);
    }
    if let Some(rest) = s.strip_prefix(';') {
        let n = rest.find(['\n', '\r']).unwrap_or(rest.len());
        if n > 0 {
            return tok(Tok::LinkLabel(rest[..n].trim().to_string()), n + 1);
        }
    }
    if let Some((name, strategy)) = STRATEGIES.iter().find(|(n, _)| s.starts_with(n)) {
        return tok(Tok::Strategy(*strategy), name.len());
    }
    if let Some(k) = KEYWORDS.iter().find(|k| s.starts_with(**k)) {
        return tok(Tok::Keyword(k), k.len());
    }
    if let Some(n) = name_len(s) {
        return tok(Tok::Name(s[..n].to_string()), n);
    }
    let blanks = s.len() - s.trim_start_matches([' ', '\t']).len();
    if blanks > 0 {
        return Some((None, blanks));
    }
    if let Some((c, len)) = common(s) {
        let t = match c {
            Common::AccDescr(v) => Tok::AccDescr(v),
            Common::AccTitle(v) => Tok::AccTitle(v),
            Common::Title(v) => Tok::Title(v),
        };
        return tok(t, len);
    }
    let n = int_len(s);
    if n > 0 {
        return tok(Tok::Int(s[..n].parse().unwrap_or(f64::NAN)), n);
    }
    if let Some((v, len)) = string(s) {
        return tok(Tok::Str(v), len);
    }
    let n = id_len(s);
    if n > 0 {
        return tok(Tok::Name(s[..n].to_string()), n);
    }
    if s.starts_with('\n') {
        return tok(Tok::Newline, 1);
    }
    if s.starts_with("%%") {
        return Some((None, s.find('\n').unwrap_or(s.len())));
    }
    None
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let Some((tok, len)) = lex_one(&src[pos..]) else {
            let line = src[..pos].matches('\n').count() + 1;
            let ch = src[pos..].chars().next().unwrap_or(' ');
            return Err(Error::Parse(format!(
                "wardley: unexpected character `{ch}` on line {line}"
            )));
        };
        toks.extend(tok);
        pos += len;
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

/// An `anchor`, `component`, `note`, `accelerator`… with its two coordinates as
/// written.
struct Placed {
    name: String,
    at: (f64, f64),
}

struct Component {
    placed: Placed,
    label: Option<(f64, f64)>,
    strategy: Option<WardleyStrategy>,
    inertia: bool,
}

struct PipelineComponent {
    name: String,
    evolution: f64,
    label: Option<(f64, f64)>,
}

struct Link {
    from: String,
    from_port: Option<WardleyFlow>,
    /// As written, for a `LINK_ARROW`.
    arrow: Option<String>,
    to: String,
    to_port: Option<WardleyFlow>,
    label: Option<String>,
}

#[derive(Default)]
struct Ast {
    acc_descr: Option<String>,
    acc_title: Option<String>,
    title: Option<String>,
    size: Option<(f64, f64)>,
    stages: Vec<WardleyStage>,
    anchors: Vec<Placed>,
    components: Vec<Component>,
    links: Vec<Link>,
    evolves: Vec<(String, f64)>,
    pipelines: Vec<(String, Vec<PipelineComponent>)>,
    notes: Vec<Placed>,
    annotations: Vec<(f64, f64)>,
    annotation: Vec<(f64, Placed)>,
    accelerators: Vec<Placed>,
    deaccelerators: Vec<Placed>,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek_at(&self, k: usize) -> &Tok {
        self.toks.get(self.at + k).unwrap_or(&Tok::Eof)
    }

    fn peek(&self) -> &Tok {
        self.peek_at(0)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        let found = self.peek() == t;
        if found {
            self.at += 1;
        }
        found
    }

    fn err<T>(&self, expected: &str) -> Result<T> {
        let line = self.toks[..self.at.min(self.toks.len())]
            .iter()
            .filter(|t| **t == Tok::Newline)
            .count()
            + 1;
        Err(Error::Parse(format!(
            "wardley: expected {expected} but found {} on line {line}",
            describe(self.peek())
        )))
    }

    fn punct(&mut self, c: char) -> Result<()> {
        if self.eat(&Tok::Punct(c)) {
            return Ok(());
        }
        self.err(&format!("`{c}`"))
    }

    fn number(&mut self) -> Result<f64> {
        let Tok::Number(v) = *self.peek() else {
            return self.err("a decimal number");
        };
        self.at += 1;
        Ok(v)
    }

    fn int(&mut self) -> Result<f64> {
        let Tok::Int(v) = *self.peek() else {
            return self.err("a whole number");
        };
        self.at += 1;
        Ok(v)
    }

    /// `CoordinateValue: WARDLEY_NUMBER | INT`.
    fn coordinate(&mut self) -> Result<f64> {
        match self.peek() {
            Tok::Int(_) => self.int(),
            _ => self.number(),
        }
    }

    /// `STRING | ID | NAME_WITH_SPACES`.
    fn name(&mut self) -> Result<String> {
        match self.peek() {
            Tok::Name(v) | Tok::Str(v) => {
                let v = v.clone();
                self.at += 1;
                Ok(v)
            }
            _ => self.err("a name"),
        }
    }

    fn string(&mut self) -> Result<String> {
        match self.peek() {
            Tok::Str(_) => self.name(),
            _ => self.err("a quoted text"),
        }
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<()> {
        if *self.peek() == Tok::Eof {
            return Ok(());
        }
        if !self.eat(&Tok::Newline) {
            return self.err("a line break");
        }
        while self.eat(&Tok::Newline) {}
        Ok(())
    }

    /// `'[' a ',' b ']'`.
    fn pair(&mut self, value: fn(&mut Parser) -> Result<f64>) -> Result<(f64, f64)> {
        self.punct('[')?;
        let a = value(self)?;
        self.punct(',')?;
        let b = value(self)?;
        self.punct(']')?;
        Ok((a, b))
    }

    /// A name and its coordinates.
    fn placed(&mut self) -> Result<Placed> {
        Ok(Placed {
            name: self.name()?,
            at: self.pair(Parser::number)?,
        })
    }

    /// `Label?`, as an offset.
    fn label(&mut self) -> Result<Option<(f64, f64)>> {
        if !self.eat(&Tok::Keyword("label")) {
            return Ok(None);
        }
        let offset = |p: &mut Parser| {
            let sign = if p.eat(&Tok::Punct('-')) { -1.0 } else { 1.0 };
            Ok(sign * p.int()?)
        };
        self.pair(offset).map(Some)
    }

    fn port(&mut self) -> Option<WardleyFlow> {
        let Tok::Port(flow) = *self.peek() else {
            return None;
        };
        self.at += 1;
        Some(flow)
    }

    fn document(&mut self) -> Result<Ast> {
        while self.eat(&Tok::Newline) {}
        if !self.eat(&Tok::Keyword("wardley-beta")) {
            return self.err("`wardley-beta`");
        }
        let mut ast = Ast::default();
        loop {
            let first = self.peek().clone();
            if matches!(first, Tok::Name(_) | Tok::Str(_)) {
                let link = self.link()?;
                ast.links.push(link);
                self.eol()?;
                continue;
            }
            if first == Tok::Eof {
                return Ok(ast);
            }
            self.at += 1;
            match first {
                Tok::Newline => continue,
                Tok::AccDescr(v) => ast.acc_descr = Some(v),
                Tok::AccTitle(v) => ast.acc_title = Some(v),
                Tok::Title(v) => ast.title = Some(v),
                Tok::Keyword("size") => ast.size = Some(self.pair(Parser::int)?),
                Tok::Keyword("evolution") => ast.stages = self.stages()?,
                Tok::Keyword("anchor") => ast.anchors.push(self.placed()?),
                Tok::Keyword("component") => ast.components.push(self.component()?),
                Tok::Keyword("evolve") => ast.evolves.push((self.name()?, self.number()?)),
                Tok::Keyword("pipeline") => ast.pipelines.push(self.pipeline()?),
                Tok::Keyword("note") => ast.notes.push(Placed {
                    name: self.string()?,
                    at: self.pair(Parser::number)?,
                }),
                Tok::Keyword("annotations") => {
                    ast.annotations.push(self.pair(Parser::coordinate)?);
                }
                Tok::Keyword("annotation") => {
                    let number = self.int()?;
                    self.punct(',')?;
                    let at = self.pair(Parser::coordinate)?;
                    let name = self.string()?;
                    ast.annotation.push((number, Placed { name, at }));
                }
                Tok::Keyword("accelerator") => ast.accelerators.push(self.placed()?),
                Tok::Keyword("deaccelerator") => ast.deaccelerators.push(self.placed()?),
                _ => {
                    self.at -= 1;
                    return self.err("a statement");
                }
            }
            self.eol()?;
        }
    }

    /// `EvolutionStage (ARROW EvolutionStage)+`.
    fn stages(&mut self) -> Result<Vec<WardleyStage>> {
        let mut stages = Vec::new();
        loop {
            let mut name = self.name()?.trim().to_string();
            let mut boundary = None;
            if self.eat(&Tok::Punct('@')) {
                boundary = Some(self.number()?);
            }
            if self.eat(&Tok::Punct('/')) {
                let second = self.name()?;
                if !second.is_empty() {
                    name = format!("{name} / {}", second.trim());
                }
            }
            stages.push(WardleyStage { name, boundary });
            if !self.eat(&Tok::Arrow) {
                if stages.len() < 2 {
                    return self.err("`->`");
                }
                return Ok(stages);
            }
        }
    }

    fn component(&mut self) -> Result<Component> {
        let placed = self.placed()?;
        let label = self.label()?;
        let mut strategy = None;
        if let (Tok::Punct('('), Tok::Strategy(s)) = (self.peek(), self.peek_at(1)) {
            strategy = Some(*s);
            self.at += 2;
            self.punct(')')?;
        }
        let inertia = if self.eat(&Tok::Punct('(')) {
            if !self.eat(&Tok::Keyword("inertia")) {
                return self.err("`inertia`");
            }
            self.punct(')')?;
            true
        } else {
            self.eat(&Tok::Keyword("inertia"))
        };
        Ok(Component {
            placed,
            label,
            strategy,
            inertia,
        })
    }

    fn pipeline(&mut self) -> Result<(String, Vec<PipelineComponent>)> {
        let parent = self.name()?;
        self.punct('{')?;
        if *self.peek() != Tok::Newline {
            return self.err("a line break");
        }
        self.eol()?;
        let mut components = Vec::new();
        while self.eat(&Tok::Keyword("component")) {
            let name = self.name()?;
            self.punct('[')?;
            let evolution = self.number()?;
            self.punct(']')?;
            let label = self.label()?;
            self.eol()?;
            components.push(PipelineComponent {
                name,
                evolution,
                label,
            });
        }
        if components.is_empty() {
            return self.err("`component`");
        }
        self.punct('}')?;
        Ok((parent, components))
    }

    fn link(&mut self) -> Result<Link> {
        let from = self.name()?;
        let from_port = self.port();
        let arrow = match self.peek() {
            Tok::Arrow => Some("->".to_string()),
            Tok::LinkArrow(a) => Some(a.clone()),
            _ => None,
        };
        if arrow.is_some() {
            self.at += 1;
        }
        let to = self.name()?;
        let to_port = self.port();
        let mut label = None;
        if let Tok::LinkLabel(l) = self.peek() {
            label = Some(l.clone());
            self.at += 1;
        }
        Ok(Link {
            from,
            from_port,
            arrow,
            to,
            to_port,
            label,
        })
    }
}

/// `toPercent`: up to 1 a value is a fraction, above it a percentage.
fn percent(value: f64, what: &str) -> Result<f64> {
    let v = if value <= 1.0 { value * 100.0 } else { value };
    if v > 100.0 {
        return Err(Error::Parse(format!(
            "wardley: {what} must be between 0-1 (decimal) or 0-100 (percentage)"
        )));
    }
    Ok(v)
}

/// `toCoordinates`: `[visibility, evolution]` as `(x, y)`.
fn coordinates((visibility, evolution): (f64, f64), what: &str) -> Result<(f64, f64)> {
    Ok((
        percent(evolution, &format!("{what} evolution"))?,
        percent(visibility, &format!("{what} visibility"))?,
    ))
}

fn place(items: Vec<Placed>, what: &str) -> Result<Vec<WardleyPlaced>> {
    items
        .into_iter()
        .map(|p| {
            let (x, y) = coordinates(p.at, &format!("{what} \"{}\"", p.name))?;
            Ok(WardleyPlaced { x, y, text: p.name })
        })
        .collect()
}

/// `WardleyBuilder.addNode`: one that is already there moves, but keeps its
/// place in the order, and its label's offset where the new one has none.
fn add_node(
    nodes: &mut Vec<WardleyNode>,
    ids: &mut HashMap<String, usize>,
    id: String,
    node: WardleyNode,
) -> usize {
    let next = nodes.len();
    let i = *ids.entry(id).or_insert(next);
    if i == next {
        nodes.push(node);
    } else {
        let old = &nodes[i];
        nodes[i] = WardleyNode {
            label_offset: node.label_offset.or(old.label_offset),
            pipeline_parent: old.pipeline_parent,
            ..node
        };
    }
    i
}

/// `populateDb`.
fn populate(ast: Ast, d: &mut WardleyDiagram) -> Result<()> {
    d.size = ast.size;
    d.stages = ast.stages;
    let nodes = &mut d.nodes;
    let mut ids = HashMap::new();
    for a in place(ast.anchors, "Anchor")? {
        let id = a.text.clone();
        let node = WardleyNode {
            label: a.text,
            x: a.x,
            y: a.y,
            kind: WardleyNodeKind::Anchor,
            ..WardleyNode::default()
        };
        add_node(nodes, &mut ids, id, node);
    }
    for c in ast.components {
        let name = c.placed.name;
        let (x, y) = coordinates(c.placed.at, &format!("Component \"{name}\""))?;
        let id = name.clone();
        let node = WardleyNode {
            label: name,
            x,
            y,
            kind: WardleyNodeKind::Component,
            label_offset: c.label,
            inertia: c.inertia,
            strategy: c.strategy,
            pipeline_parent: false,
        };
        add_node(nodes, &mut ids, id, node);
    }
    d.notes = place(ast.notes, "Note")?;

    let mut pipeline_of = HashMap::new();
    for (parent, components) in ast.pipelines {
        let Some(&p) = ids.get(&parent) else {
            return Err(Error::Parse(format!(
                "Pipeline \"{parent}\" must reference an existing component with coordinates."
            )));
        };
        let y = nodes[p].y;
        nodes[p].pipeline_parent = true;
        let mut members = Vec::with_capacity(components.len());
        for c in components {
            let what = format!("Pipeline component \"{}\" evolution", c.name);
            let id = format!("{parent}_{}", c.name);
            let node = WardleyNode {
                label: c.name,
                x: percent(c.evolution, &what)?,
                y,
                kind: WardleyNodeKind::PipelineComponent,
                label_offset: c.label,
                ..WardleyNode::default()
            };
            members.push(add_node(nodes, &mut ids, id, node));
        }
        let pipeline = WardleyPipeline {
            parent: p,
            components: members,
        };
        // A second pipeline of the same node replaces the first.
        let next = d.pipelines.len();
        match *pipeline_of.entry(p).or_insert(next) {
            i if i == next => d.pipelines.push(pipeline),
            i => d.pipelines[i] = pipeline,
        }
    }

    // `resolveNodeId`; a link to a node there is not is not drawn.
    let mut labels = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        labels.entry(n.label.as_str()).or_insert(i);
    }
    let resolve = |name: &str| ids.get(name).or_else(|| labels.get(name)).copied();
    for l in ast.links {
        let (Some(source), Some(target)) = (resolve(&l.from), resolve(&l.to)) else {
            continue;
        };
        let arrow = l.arrow.unwrap_or_default();
        // `extractFlowFromArrow`, which looks through the label as well.
        let mut arrow_flow = None;
        let mut arrow_label = None;
        if let Some(rest) = arrow.strip_prefix("+'") {
            arrow_label = rest.split('\'').next().map(str::to_string);
            arrow_flow = if arrow.contains("<>") {
                Some(WardleyFlow::Both)
            } else if arrow.contains('<') {
                Some(WardleyFlow::Backward)
            } else {
                Some(WardleyFlow::Forward)
            };
        }
        d.links.push(WardleyLink {
            source,
            target,
            dashed: arrow.contains("-.->") || arrow.contains(".-."),
            label: arrow_label.or(l.label).filter(|l| !l.is_empty()),
            flow: l.from_port.or(l.to_port).or(arrow_flow),
        });
    }

    let mut trend_of = HashMap::new();
    for (name, target) in ast.evolves {
        let Some(&node) = ids.get(&name) else {
            continue;
        };
        let target = percent(target, &format!("Evolve target for \"{name}\""))?;
        let next = d.trends.len();
        match *trend_of.entry(node).or_insert(next) {
            i if i == next => d.trends.push(WardleyTrend { node, target }),
            i => d.trends[i].target = target,
        }
    }

    if let Some(at) = ast.annotations.first() {
        d.annotations_box = Some(coordinates(*at, "Annotations box")?);
    }
    for (number, a) in ast.annotation {
        let (x, y) = coordinates(a.at, &format!("Annotation {number}"))?;
        d.annotations.push(WardleyAnnotation {
            number,
            x,
            y,
            text: a.name,
        });
    }
    d.accelerators = place(ast.accelerators, "Accelerator")?;
    d.deaccelerators = place(ast.deaccelerators, "Deaccelerator")?;
    Ok(())
}

/// Parse a Wardley map. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram text
/// with the frontmatter stripped.
///
/// mermaid has options for these maps (`wardley-beta.width`, …), but its
/// default configuration does not name them, so it drops them from a diagram's
/// own configuration as unknown. Only a site's configuration can set them.
pub fn parse(original: &str, source: &str) -> Result<WardleyDiagram> {
    let text = source.replace("\r\n", "\n").replace('\r', "\n");
    let text = super::ishikawa::remove_comments(&super::state::remove_directives(&text));
    let mut text = super::state::encode_entities(text.trim_start());
    text.push('\n');
    let toks = lex(&text)?;
    let mut ast = Parser { toks, at: 0 }.document()?;

    let entries = config::entries(original);
    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    let mut theme_variables = config::theme_variables(&entries);
    for (k, v) in &entries {
        if let Some(name) = k.strip_prefix("themeVariables.") {
            if name.starts_with("wardley.") && !v.contains(['<', '>']) {
                theme_variables.push((name.to_string(), v.trim().to_string()));
            }
        }
    }
    let sanitize = super::xychart::sanitize;
    let text = |t: Option<String>| t.filter(|t| !t.is_empty());
    // The frontmatter's title is set before the parse; a `title` statement
    // replaces it unless it is empty.
    let title = text(ast.title.take()).or_else(|| super::frontmatter_title(original));
    let mut d = WardleyDiagram {
        theme: theme.unwrap_or(Theme::Default),
        theme_explicit: theme.is_some(),
        theme_variables,
        title: title.map(|t| sanitize(&t)).unwrap_or_default(),
        acc_title: text(ast.acc_title.take()).map(|t| sanitize(&t).trim_start().to_string()),
        acc_descr: text(ast.acc_descr.take()).map(|t| super::treemap::acc_descr(&t)),
        ..WardleyDiagram::default()
    };
    populate(ast, &mut d)?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(body: &str) -> Result<WardleyDiagram> {
        let s = format!("wardley-beta\n{body}");
        parse(&s, &s)
    }

    fn toks(s: &str) -> Vec<Tok> {
        let mut toks = lex(s).unwrap();
        toks.pop();
        toks
    }

    #[test]
    fn lexes_names_like_chevrotain() {
        let name = |s: &str| Tok::Name(s.to_string());
        assert_eq!(toks("Cup of Tea->"), [name("Cup of Tea"), Tok::Arrow]);
        assert_eq!(
            toks("end-user -> R&D (new) 4x"),
            [
                name("end-user"),
                Tok::Arrow,
                name("R&D (new)"),
                Tok::Int(4.0),
                name("x")
            ]
        );
        // `-->` leaves its first dash to the name before it.
        assert_eq!(toks("A--> B"), [name("A-"), Tok::Arrow, name("B")]);
        assert_eq!(
            toks("buyer titles _a-b-"),
            [
                Tok::Strategy(WardleyStrategy::Buy),
                name("er titles"),
                name("_a-b"),
                Tok::Punct('-')
            ]
        );
        assert_eq!(toks("0.5 12"), [Tok::Number(0.5), Tok::Int(12.0)]);
    }

    #[test]
    fn coordinates_are_visibility_then_evolution() {
        let d = p("anchor A [0.25, 0.5]\ncomponent B [79.0, 1.5]\nnote \"n\" [1.0, 0.0]").unwrap();
        let at: Vec<_> = d.nodes.iter().map(|n| (n.x, n.y)).collect();
        assert_eq!(at, [(50.0, 25.0), (1.5, 79.0)]);
        assert_eq!((d.notes[0].x, d.notes[0].y), (0.0, 100.0));
    }

    #[test]
    fn reads_components() {
        let d =
            p("component A [0.5, 0.5] label [-3, - 4] (buy) (inertia)\ncomponent B [0.5, 0.5] inertia\ncomponent A [0.1, 0.1]")
                .unwrap();
        assert_eq!(d.nodes.len(), 2);
        let a = &d.nodes[0];
        // The second `A` moves the first, whose label stays where it was.
        assert_eq!((a.x, a.label_offset), (10.0, Some((-3.0, -4.0))));
        assert_eq!((a.strategy, a.inertia), (None, false));
        assert!(d.nodes[1].inertia);
    }

    #[test]
    fn reads_links() {
        let d = p(concat!(
            "component A [0.5, 0.5]\ncomponent B [0.2, 0.5]\n",
            "A -> B; one %% two\nA -.-> B +<\nA +'x'<> B; y\nA +''> B; y\nA -> C\n\"A\" B\n",
        ))
        .unwrap();
        let links: Vec<_> = d
            .links
            .iter()
            .map(|l| (l.dashed, l.flow, l.label.as_deref()))
            .collect();
        assert_eq!(
            links,
            [
                (false, None, Some("one %% two")),
                (true, Some(WardleyFlow::Backward), None),
                (false, Some(WardleyFlow::Both), Some("x")),
                (false, Some(WardleyFlow::Forward), None),
                (false, None, None),
            ]
        );
    }

    #[test]
    fn links_find_pipeline_components_by_name() {
        let d = p("component P [0.4, 0.5]\ncomponent A [0.9, 0.5]\npipeline P {\n  component x [0.2]\n\n  component y [0.7]\n}\nA -> y\nA -> P_x\nevolve y 0.9")
            .unwrap();
        assert!(d.nodes[0].pipeline_parent);
        assert_eq!(d.pipelines[0].components, [2, 3]);
        assert_eq!(d.nodes[3].y, 40.0);
        let targets: Vec<_> = d.links.iter().map(|l| l.target).collect();
        assert_eq!(targets, [3, 2]);
        // `evolve` only knows ids.
        assert!(d.trends.is_empty());
    }

    #[test]
    fn reads_stages() {
        let d = p("evolution A@0.2 / \"b\" -> C d / '' -> E@1.0").unwrap();
        let stages: Vec<_> = d
            .stages
            .iter()
            .map(|s| (s.name.as_str(), s.boundary))
            .collect();
        assert_eq!(
            stages,
            [("A / b", Some(0.2)), ("C d", None), ("E", Some(1.0))]
        );
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for body in [
            "component A",
            "component A [1, 0.5]",
            "component A [0.5, 100.5]",
            "component 3D [0.5, 0.5]",
            "component buyer [0.5, 0.5]",
            "component A [0.5, 0.5] # comment",
            "component A [0.5, 0.5] (inertia) (buy)",
            "evolution A",
            "note Hello [0.5, 0.5]",
            "A B",
            "pipeline P {\n component a [0.5]\n}",
            "component P [0.5, 0.5]\npipeline P {\n}",
            "component P [0.5, 0.5]\npipeline P { component a [0.5]\n}",
            "component P [0.5, 0.5]\npipeline P {\n component a [0.5] }",
        ] {
            assert!(p(body).is_err(), "{body:?} should not parse");
        }
        assert!(crate::parser::parse("Wardley-Beta\n").is_err());
    }

    #[test]
    fn reads_titles_and_theme_variables() {
        let s = "---\ntitle: Front\nconfig:\n  theme: dark\n  themeVariables:\n    wardley:\n      axisColor: red\n---\nwardley-beta\naccTitle: T\naccDescr: D\n";
        let Ok(crate::ir::Diagram::Wardley(d)) = crate::parser::parse(s) else {
            unreachable!()
        };
        assert_eq!(d.title, "Front");
        assert_eq!(d.acc_title.as_deref(), Some("T"));
        assert_eq!(d.acc_descr.as_deref(), Some("D"));
        assert!(d.theme_explicit);
        assert_eq!(
            d.theme_variables,
            [("wardley.axisColor".to_string(), "red".to_string())]
        );
        assert_eq!(p("title  A   b ").unwrap().title, "A b");
    }
}
