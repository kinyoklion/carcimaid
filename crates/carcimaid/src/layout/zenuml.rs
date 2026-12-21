//! ZenUML layout: a port of the native SVG renderer in `@zenuml/core` 3.48
//! (`src/svg/*` and `src/positioning/*`), which mermaid's `zenuml` diagram
//! calls.
//!
//! The pipeline is ZenUML's: participants and messages are collected from the
//! parse tree; horizontal positions come from a longest-path solver over the
//! gaps participants and message labels need (`Coordinates`); vertical
//! positions from replaying the HTML renderer's box model statement by
//! statement (`VerticalCoordinates`); the geometry builders then place
//! every participant, message, occurrence, fragment, return and comment.

mod style;
mod tables;
pub(crate) mod tree;

use std::collections::HashMap;

use crate::ir::{ZenRule, ZenumlDiagram};
use style::{canvas_width, font_width, parse_comment, resolve_emoji, Style};
use tree::{frame_border, or, truthy, Message, MessageKind, Tree, STARTER};

pub(crate) use style::{emoji_unicode, style_attr, Style as StyleList};

/// `resolveEmojiInText`.
pub(crate) fn resolve_emoji_text(s: &str) -> String {
    resolve_emoji(s)
}

/// A divider's text without its `==` marks.
pub(crate) fn divider_label(label: &str) -> String {
    divider_text(label)
}

// positioning/Constants.ts
const FRAGMENT_PADDING_X: f64 = 10.0;
const FRAGMENT_MIN_WIDTH: f64 = 100.0;
const MARGIN: f64 = 20.0;
const ARROW_HEAD_WIDTH: f64 = 10.0;
const OCCURRENCE_WIDTH: f64 = 15.0;
const OCCURRENCE_BAR_SIDE_WIDTH: f64 = (OCCURRENCE_WIDTH - 1.0) / 2.0;
const MIN_PARTICIPANT_WIDTH: f64 = 80.0;
const PARTICIPANT_ICON_WIDTH: f64 = 40.0;
const LIFELINE_WIDTH: f64 = 1.0;
const OCCURRENCE_EMPTY_HEIGHT: f64 = 24.0;
// positioning/vertical/LayoutMetrics.ts
const STATEMENT_MARGIN_Y: f64 = 16.0;
const FRAGMENT_HEADER_HEIGHT: f64 = 25.0;
const FRAGMENT_PADDING_BOTTOM: f64 = 10.0;
// svg/svgConstants.ts
const PARTICIPANT_TOP_SPACE: f64 = 28.0;
const PARTICIPANT_BOX_PADDING: f64 = 16.0;
const PARTICIPANT_ICON_ROW_WIDTH: f64 = 28.0;
const PARTICIPANT_EMOJI_WIDTH: f64 = 20.0;
const PARTICIPANT_VISUAL_HEIGHT: f64 = 40.0;
const PARTICIPANT_MAX_WIDTH: f64 = 250.0;
const COMMENT_FONT_ASCENT: f64 = 15.0;

/// A laid-out ZenUML diagram, in the terms of ZenUML's `DiagramGeometry`.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutZenuml {
    pub width: f64,
    pub height: f64,
    pub frame_border_left: f64,
    pub frame_border_right: f64,
    pub title: Option<String>,
    pub participants: Vec<ParticipantGeom>,
    pub lifelines: Vec<LifelineGeom>,
    pub messages: Vec<MessageGeom>,
    pub self_calls: Vec<SelfCallGeom>,
    pub occurrences: Vec<OccurrenceGeom>,
    pub creations: Vec<CreationGeom>,
    pub fragments: Vec<FragmentGeom>,
    pub dividers: Vec<DividerGeom>,
    pub returns: Vec<ReturnGeom>,
    pub comments: Vec<CommentGeom>,
    pub groups: Vec<GroupGeom>,
    pub use_max_width: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticipantGeom {
    pub name: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub is_starter: bool,
    pub label_width: Option<f64>,
    pub ty: Option<String>,
    pub stereotype: Option<String>,
    pub stereotype_width: Option<f64>,
    pub color: Option<String>,
    pub emoji: Option<String>,
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LifelineGeom {
    pub x: f64,
    pub top_y: f64,
    pub bottom_y: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageGeom {
    pub from_x: f64,
    pub to_x: f64,
    pub y: f64,
    pub label: String,
    pub open: bool,
    pub is_reverse: bool,
    pub number: String,
    pub style: Option<Style>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelfCallGeom {
    pub x: f64,
    pub y: f64,
    pub label: String,
    pub open: bool,
    pub number: String,
    pub style: Option<Style>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OccurrenceGeom {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub participant: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreationGeom {
    /// Index into [`LaidOutZenuml::participants`].
    pub participant: usize,
    pub message: MessageGeom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FragmentKind {
    Loop,
    Opt,
    Par,
    Critical,
    Section,
    Alt,
    Tcf,
    Ref,
}

impl FragmentKind {
    pub fn name(self) -> &'static str {
        match self {
            FragmentKind::Loop => "loop",
            FragmentKind::Opt => "opt",
            FragmentKind::Par => "par",
            FragmentKind::Critical => "critical",
            FragmentKind::Section => "section",
            FragmentKind::Alt => "alt",
            FragmentKind::Tcf => "tcf",
            FragmentKind::Ref => "ref",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FragmentGeom {
    pub kind: FragmentKind,
    pub label: String,
    pub label_width: Option<f64>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub header_y: f64,
    pub sections: Vec<SectionGeom>,
    pub number: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SectionGeom {
    pub label: String,
    pub y: f64,
    pub label_width: Option<f64>,
    pub inner_label: Option<String>,
    pub inner_label_width: Option<f64>,
    pub keyword: Option<String>,
    pub keyword_width: Option<f64>,
    pub detail: Option<String>,
    pub detail_width: Option<f64>,
    pub content_inset_left: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DividerGeom {
    pub y: f64,
    pub width: f64,
    pub label: String,
    pub label_width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnGeom {
    pub from_x: f64,
    pub to_x: f64,
    pub y: f64,
    pub label: String,
    pub is_reverse: bool,
    pub is_self: bool,
    pub number: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommentGeom {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub style: Option<Style>,
    pub fragment_comment: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupGeom {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Lay out a parsed ZenUML diagram.
pub fn layout(d: &ZenumlDiagram) -> LaidOutZenuml {
    let t = Tree::new(d);
    let coords = Coordinates::new(&t);
    let vertical = VerticalCoordinates::new(&t, &coords);
    let title = t
        .title()
        .filter(|s| !s.is_empty())
        .map(|s| resolve_emoji(&s));
    build_geometry(&t, &coords, &vertical, title, d.use_max_width)
}

/// `cssToSvgStyle`: `None` for an empty style.
fn svg_style(s: &Style) -> Option<Style> {
    (!s.is_empty()).then(|| s.clone())
}

// ---------------------------------------------------------------------------
// Participants and horizontal positions
// ---------------------------------------------------------------------------

/// `OrderedParticipants`' `Participant`.
#[derive(Debug, Clone)]
struct PModel {
    name: String,
    left: String,
    label: Option<String>,
    ty: Option<String>,
    stereotype: Option<String>,
    color: Option<String>,
    group: Option<String>,
    emoji: Option<String>,
}

impl PModel {
    fn display_name(&self) -> &str {
        match &self.label {
            Some(l) if !l.is_empty() => l,
            _ => &self.name,
        }
    }
}

/// `OrderedParticipants(root)`.
fn ordered_participants(t: &Tree) -> Vec<PModel> {
    let mut list = t.participants(0).into_list();
    let messages = t.messages(0);
    let empty = messages.is_empty() && list.is_empty();
    let missing_from = messages.iter().any(|m| !truthy(&m.from));
    if empty || missing_from {
        list.insert(
            0,
            tree::ParticipantInfo {
                name: STARTER.into(),
                starter: true,
                ..Default::default()
            },
        );
    }
    let mut out: Vec<PModel> = Vec::with_capacity(list.len());
    for (i, p) in list.iter().enumerate() {
        out.push(PModel {
            name: p.name.clone(),
            left: if i > 0 {
                list[i - 1].name.clone()
            } else {
                String::new()
            },
            label: p.label.clone(),
            ty: p.ty.clone(),
            stereotype: p.stereotype.clone(),
            color: p.color.clone(),
            group: p.group.clone(),
            emoji: p.emoji.clone(),
        });
    }
    out
}

/// `_getParticipantWidth`: the label's width plus room for an icon and an
/// emoji, at least 80, plus the margin.
fn participant_width(p: &PModel) -> f64 {
    let icon = if p.ty.is_some() {
        PARTICIPANT_ICON_WIDTH
    } else {
        0.0
    };
    let emoji = if truthy(&p.emoji) { 24.0 } else { 0.0 };
    let label = canvas_width(p.display_name());
    (label + icon + emoji).max(MIN_PARTICIPANT_WIDTH) + MARGIN
}

/// ZenUML's `Coordinates`: participant widths and the positions the
/// longest-path solver gives them.
struct Coordinates {
    participants: Vec<PModel>,
    /// Each participant's width, by index.
    widths: Vec<f64>,
    positions: Vec<f64>,
}

impl Coordinates {
    fn new(t: &Tree) -> Self {
        let participants = ordered_participants(t);
        let widths = participants.iter().map(participant_width).collect();
        let mut c = Coordinates {
            participants,
            widths,
            positions: Vec::new(),
        };
        let n = c.participants.len();
        // withParticipantGaps
        let mut m = vec![vec![0.0f64; n]; n];
        for (i, row) in m.iter_mut().enumerate() {
            if i + 1 < n {
                row[i + 1] = c.participant_gap(&c.participants[i + 1]);
            }
        }
        // withMessageGaps
        for msg in t.messages(0) {
            let from = or(msg.from.clone(), || Some(STARTER.into())).unwrap_or_default();
            let fi = c.index(&from);
            let ti = msg.to.as_deref().and_then(|to| c.index(to));
            let (Some(fi), Some(ti)) = (fi, ti) else {
                continue;
            };
            let (l, r) = (fi.min(ti), fi.max(ti));
            let w = c.message_width(&msg);
            m[l][r] = (w + ARROW_HEAD_WIDTH + OCCURRENCE_WIDTH).max(m[l][r]);
        }
        c.positions = find_optimal(&m);
        c
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.participants.iter().position(|p| p.name == name)
    }

    fn names(&self) -> Vec<String> {
        self.participants.iter().map(|p| p.name.clone()).collect()
    }

    fn half(&self, name: &str) -> f64 {
        self.index(name).map_or(0.0, |i| self.widths[i] / 2.0)
    }

    fn participant_gap(&self, p: &PModel) -> f64 {
        self.half(&p.left) + self.half(&p.name)
    }

    fn position(&self, name: &str) -> f64 {
        if name.is_empty() {
            return 0.0;
        }
        let Some(i) = self.index(name) else {
            return 0.0;
        };
        let left_gap = self.participant_gap(&self.participants[0]);
        left_gap + self.positions[i]
    }

    fn width(&self) -> f64 {
        let last = &self.participants[self.participants.len() - 1].name;
        (self.position(last) + self.half(last)).max(200.0)
    }

    fn distance(&self, left: &str, right: &str) -> f64 {
        self.position(right) - self.position(left)
    }

    fn message_width(&self, m: &Message) -> f64 {
        let half = self.half(m.to.as_deref().unwrap_or(""));
        let mut w = canvas_width(&m.signature);
        if m.kind == MessageKind::Creation {
            w += half;
        }
        w
    }
}

/// A dual number: a position moving at a velocity.
#[derive(Clone, Copy)]
struct Dual {
    p: f64,
    v: f64,
}

fn dual_less_than(x: Dual, y: Dual) -> bool {
    let eps = f64::EPSILON.sqrt();
    let d = x.p - y.p;
    d < -eps || (d.abs() <= eps && x.v < y.v)
}

/// `find_optimal` (David Eisenstat's algorithm): the positions satisfying
/// every minimum gap in `matrix` while keeping the gaps as even as possible.
fn find_optimal(matrix: &[Vec<f64>]) -> Vec<f64> {
    let n = matrix.len();
    let mut graph: Vec<Vec<(usize, Dual)>> = Vec::with_capacity(n);
    for j in 0..n {
        let mut edges = Vec::new();
        for (i, row) in matrix.iter().enumerate().take(j) {
            if row[j] > 0.0 {
                edges.push((i, Dual { p: row[j], v: 0.0 }));
            }
        }
        graph.push(edges);
    }
    let mut gaps: Vec<Dual> = (1..n).map(|_| Dual { p: 0.0, v: 1.0 }).collect();
    loop {
        // longestPathTable
        let mut delta = f64::INFINITY;
        let mut track = |x: Dual, y: Dual| -> bool {
            let lt = dual_less_than(x, y);
            let (a, b) = if lt { (y, x) } else { (x, y) };
            if a.v < b.v {
                delta = delta.min((a.p - b.p) / (b.v - a.v));
            }
            lt
        };
        let mut maximum = Dual { p: 0.0, v: 0.0 };
        let mut table: Vec<(Option<usize>, Dual)> = Vec::with_capacity(n);
        for j in 0..n {
            let mut argument = None;
            if j > 0 {
                maximum = Dual {
                    p: maximum.p + gaps[j - 1].p,
                    v: maximum.v + gaps[j - 1].v,
                };
            }
            for &(i, len) in &graph[j] {
                let x = Dual {
                    p: table[i].1.p + len.p,
                    v: table[i].1.v + len.v,
                };
                if track(maximum, x) {
                    argument = Some(i);
                    maximum = x;
                }
            }
            table.push((argument, maximum));
        }
        if delta == f64::INFINITY {
            return table.iter().map(|e| e.1.p).collect();
        }
        if table[n - 1].1.v > 0.0 {
            // freezeCriticalGaps
            let mut j = n - 1;
            while j > 0 {
                match table[j].0 {
                    Some(a) => j = a,
                    None => {
                        j -= 1;
                        gaps[j].v = 0.0;
                    }
                }
            }
        } else {
            for g in &mut gaps {
                g.p += g.v * delta;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Vertical positions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct StatCoord {
    top: f64,
    height: f64,
}

/// ZenUML's `VerticalCoordinates`: each statement's top and height.
struct VerticalCoordinates {
    stats: HashMap<usize, StatCoord>,
    creation_tops: HashMap<String, f64>,
    total_height: f64,
}

struct VLayout<'a, 'b> {
    t: &'a Tree<'b>,
    participants: Vec<String>,
    stats: HashMap<usize, StatCoord>,
    creation_tops: HashMap<String, f64>,
}

impl VerticalCoordinates {
    fn new(t: &Tree, c: &Coordinates) -> Self {
        let messages = t.messages(0);
        let origin = match messages.first() {
            None => STARTER.to_string(),
            Some(m) => or(m.from.clone(), || Some(STARTER.into())).unwrap_or_default(),
        };
        let mut v = VLayout {
            t,
            participants: c.names(),
            stats: HashMap::new(),
            creation_tops: HashMap::new(),
        };
        let total_height = match t.root_block() {
            Some(b) => v.layout_block(b, &origin, 56.0, false),
            None => 56.0,
        };
        VerticalCoordinates {
            stats: v.stats,
            creation_tops: v.creation_tops,
            total_height,
        }
    }
}

impl VLayout<'_, '_> {
    /// `BlockVM.layout`.
    fn layout_block(&mut self, block: usize, origin: &str, start: f64, par: bool) -> f64 {
        let stats = self.t.stats(block);
        if stats.is_empty() {
            return start;
        }
        let mut cursor = start + STATEMENT_MARGIN_Y;
        for (i, &s) in stats.iter().enumerate() {
            if par && i != 0 {
                cursor += 1.0;
            }
            let c = self.measure(s, cursor, origin);
            self.stats.insert(s, c);
            cursor = c.top + c.height + STATEMENT_MARGIN_Y;
        }
        cursor
    }

    fn opt_block(&mut self, block: Option<usize>, origin: &str, start: f64) -> f64 {
        match block {
            Some(b) => self.layout_block(b, origin, start, false),
            None => start,
        }
    }

    /// `StatementVM.measureComment`.
    fn comment_height(&self, n: usize) -> f64 {
        comment_lines_height(&self.t.comment(n))
    }

    /// `findLeftParticipant`.
    fn left_participant(&self, n: usize, fallback: &str) -> String {
        let local = self.t.local_participants(n);
        self.participants
            .iter()
            .find(|p| local.contains(p))
            .cloned()
            .or_else(|| local.first().filter(|s| !s.is_empty()).cloned())
            .unwrap_or_else(|| fallback.to_string())
    }

    fn measure(&mut self, stat: usize, top: f64, origin: &str) -> StatCoord {
        let t = self.t;
        let Some(ZenChildKind { rule, node }) = stat_child(t, stat) else {
            return StatCoord { top, height: 0.0 };
        };
        let height = match rule {
            ZenRule::Creation => {
                let participant =
                    or(t.owner(node), || Some(origin.to_string())).unwrap_or_default();
                let comment = self.comment_height(node);
                if !participant.is_empty() {
                    self.creation_tops.insert(participant, top + comment - 8.0);
                }
                let mut cursor = top + comment + 40.0;
                if let Some(block) = t.brace_block(node) {
                    let o = self.left_participant(node, origin);
                    cursor = self.layout_block(block, &o, cursor, false);
                    cursor += 2.0;
                } else {
                    cursor += 22.0;
                }
                if t.assignment(node).is_some() {
                    cursor += 12.0;
                }
                cursor - top
            }
            ZenRule::Message => {
                let comment = self.comment_height(node);
                let mut cursor = top + comment;
                let source = or(t.from(node), || Some(STARTER.into()));
                let target = or(t.owner(node), || Some(STARTER.into()));
                let is_self = source == target;
                cursor += if is_self { 30.0 } else { 16.0 };
                if let Some(block) = t.brace_block(node) {
                    let o = self.left_participant(node, origin);
                    cursor = self.layout_block(block, &o, cursor, false);
                    cursor += 2.0;
                } else {
                    cursor += 22.0;
                }
                if t.assignment(node).is_some() && !is_self {
                    cursor += 12.0;
                }
                cursor - top
            }
            ZenRule::AsyncMessage => {
                let comment = self.comment_height(node);
                let source = or(t.from(node), || {
                    or(t.provided_from(node), || {
                        or(t.origin(node), || Some(origin.to_string()))
                    })
                });
                let target = or(t.owner(node), || {
                    or(t.child(node, ZenRule::To).map(|x| t.formatted(x)), || {
                        source.clone()
                    })
                });
                comment + if source == target { 44.0 } else { 16.0 }
            }
            ZenRule::Ret => {
                let comment = self.comment_height(node);
                let async_msg = t.child(node, ZenRule::AsyncMessage);
                let source = or(async_msg.and_then(|m| t.from(m)), || {
                    or(t.from(node), || Some(STARTER.into()))
                });
                let target = or(
                    async_msg
                        .and_then(|m| t.child(m, ZenRule::To))
                        .map(|x| t.formatted(x)),
                    || or(t.return_to(node), || Some(STARTER.into())),
                );
                let is_self = source == target;
                let mut h = comment + if is_self { 20.0 } else { 0.0 };
                if !is_self {
                    let block = t.parent(stat);
                    let is_last = block.is_some_and(|b| t.stats(b).last() == Some(&stat));
                    let mut inside = false;
                    let mut ctx = block.and_then(|b| t.parent(b));
                    while let Some(c) = ctx {
                        if matches!(t.rule(c), ZenRule::Message | ZenRule::Creation) {
                            inside = true;
                            break;
                        }
                        ctx = t.parent(c);
                    }
                    if !is_last || !inside {
                        h += 16.0;
                    }
                }
                h
            }
            ZenRule::Divider => 40.0,
            ZenRule::Loop | ZenRule::Opt | ZenRule::Par | ZenRule::Section | ZenRule::Critical => {
                let comment = self.comment_height(node);
                let mut cursor = top + 1.0 + FRAGMENT_HEADER_HEIGHT + comment;
                let has_condition = t
                    .child(node, ZenRule::ParExpr)
                    .and_then(|p| t.child(p, ZenRule::Condition))
                    .is_some();
                if has_condition {
                    cursor += 20.0;
                }
                if let Some(block) = t.brace_block(node) {
                    let o = self.left_participant(node, origin);
                    cursor = self.layout_block(block, &o, cursor, rule == ZenRule::Par);
                }
                cursor += FRAGMENT_PADDING_BOTTOM + 1.0;
                cursor - top
            }
            ZenRule::Tcf => {
                let left = self.left_participant(node, origin);
                let comment = self.comment_height(node);
                let mut cursor = top + 1.0 + FRAGMENT_HEADER_HEIGHT + comment;
                let try_block = t
                    .child(node, ZenRule::TryBlock)
                    .and_then(|b| t.brace_block(b));
                if try_block.is_some() {
                    cursor = self.opt_block(try_block, &left, cursor);
                }
                for c in t.children(node, ZenRule::CatchBlock) {
                    cursor += 29.0;
                    cursor = self.opt_block(t.brace_block(c), &left, cursor);
                }
                let finally = t
                    .child(node, ZenRule::FinallyBlock)
                    .and_then(|b| t.brace_block(b));
                if finally.is_some() {
                    cursor += 29.0;
                    cursor = self.opt_block(finally, &left, cursor);
                }
                cursor += FRAGMENT_PADDING_BOTTOM + 1.0;
                cursor - top
            }
            ZenRule::Alt => {
                let left = self.left_participant(node, origin);
                let comment = self.comment_height(node);
                let mut cursor = top + 1.0 + FRAGMENT_HEADER_HEIGHT + comment;
                if let Some(if_block) = t.child(node, ZenRule::IfBlock) {
                    cursor += 20.0;
                    cursor = self.opt_block(t.brace_block(if_block), &left, cursor);
                }
                for b in t.children(node, ZenRule::ElseIfBlock) {
                    cursor += 29.0;
                    cursor = self.opt_block(t.brace_block(b), &left, cursor);
                }
                let else_block = t
                    .child(node, ZenRule::ElseBlock)
                    .and_then(|b| t.brace_block(b));
                if else_block.is_some() {
                    cursor += 29.0;
                    cursor = self.opt_block(else_block, &left, cursor);
                }
                cursor += FRAGMENT_PADDING_BOTTOM + 1.0;
                cursor - top
            }
            ZenRule::Ref => {
                self.comment_height(node) + FRAGMENT_HEADER_HEIGHT + FRAGMENT_PADDING_BOTTOM
            }
            _ => 0.0,
        };
        StatCoord { top, height }
    }
}

/// What a `stat` holds.
struct ZenChildKind {
    rule: ZenRule,
    node: usize,
}

fn stat_child(t: &Tree, stat: usize) -> Option<ZenChildKind> {
    use ZenRule as Z;
    for rule in [
        Z::Creation,
        Z::Message,
        Z::AsyncMessage,
        Z::Ret,
        Z::Divider,
        Z::Loop,
        Z::Opt,
        Z::Par,
        Z::Section,
        Z::Critical,
        Z::Tcf,
        Z::Alt,
        Z::Ref,
    ] {
        if let Some(node) = t.child(stat, rule) {
            return Some(ZenChildKind { rule, node });
        }
    }
    None
}

/// `MarkdownMeasurer.measure`: 20px a line of a comment whose text is not
/// empty once styling is taken off.
fn comment_lines_height(comment: &str) -> f64 {
    let trimmed = tree::js_trim(comment);
    if trimmed.is_empty() || parse_comment(comment).text.is_empty() {
        return 0.0;
    }
    trimmed.split('\n').count() as f64 * 20.0
}

// ---------------------------------------------------------------------------
// walkStatements
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sync,
    Async,
    Creation,
    Return,
    Divider,
    Fragment,
}

#[derive(Debug, Clone)]
struct Section {
    label: String,
    block: Option<usize>,
}

#[derive(Debug, Clone)]
struct Info {
    stat: usize,
    kind: Kind,
    from: String,
    to: String,
    label: String,
    is_self: bool,
    has_block: bool,
    fragment_kind: Option<FragmentKind>,
    sections: Vec<Section>,
    comment: String,
    sender_depth: f64,
    target_has_occurrence: bool,
    target_depth: f64,
    number: String,
    depth: usize,
    /// The kind of message whose block holds the statement, if any.
    parent_sync: Option<Kind>,
    section_reset: bool,
}

struct Walker<'a, 'b> {
    t: &'a Tree<'b>,
}

type Occ = Vec<(String, f64)>;

fn occ_get(o: &Occ, name: &str) -> f64 {
    o.iter().find(|(k, _)| k == name).map_or(0.0, |e| e.1)
}

fn occ_has(o: &Occ, name: &str) -> bool {
    o.iter().any(|(k, _)| k == name)
}

fn occ_inc(o: &Occ, name: &str) -> Occ {
    let mut o = o.clone();
    match o.iter_mut().find(|(k, _)| k == name) {
        Some(e) => e.1 += 1.0,
        None => o.push((name.to_string(), 1.0)),
    }
    o
}

impl Walker<'_, '_> {
    #[allow(clippy::too_many_arguments)]
    fn walk_block(
        &mut self,
        block: usize,
        origin: &str,
        occ: &Occ,
        parent_number: &str,
        depth: usize,
        parent_kind: Option<Kind>,
        offset: usize,
    ) -> Vec<Info> {
        let t = self.t;
        let mut results = Vec::new();
        for (i, stat) in t.stats(block).into_iter().enumerate() {
            let ordinal = offset + i + 1;
            let number = if parent_number.is_empty() {
                ordinal.to_string()
            } else {
                format!("{parent_number}.{ordinal}")
            };
            let comment = t.comment(stat);
            let mut info = Info {
                stat,
                kind: Kind::Fragment,
                from: String::new(),
                to: String::new(),
                label: String::new(),
                is_self: false,
                has_block: false,
                fragment_kind: None,
                sections: Vec::new(),
                comment,
                sender_depth: 0.0,
                target_has_occurrence: false,
                target_depth: 0.0,
                number: number.clone(),
                depth,
                parent_sync: parent_kind,
                section_reset: false,
            };
            let Some(ZenChildKind { rule, node }) = stat_child(t, stat) else {
                continue;
            };
            match rule {
                ZenRule::Message => {
                    let from = or(t.from(node), || Some(origin.to_string())).unwrap_or_default();
                    let to = or(t.owner(node), || Some(STARTER.into())).unwrap_or_default();
                    let block = t.brace_block(node);
                    info.kind = Kind::Sync;
                    info.label = tree::js_trim(&t.signature_text(node)).to_string();
                    info.is_self = from == to;
                    info.has_block = block.is_some();
                    info.sender_depth = occ_get(occ, &from);
                    info.target_has_occurrence = occ_has(occ, &to);
                    info.target_depth = occ_get(occ, &to);
                    info.from = from;
                    info.to = to.clone();
                    results.push(info);
                    if let Some(b) = block {
                        let inner = occ_inc(occ, &to);
                        let more = self.walk_block(
                            b,
                            &to,
                            &inner,
                            &number,
                            depth + 1,
                            Some(Kind::Sync),
                            0,
                        );
                        results.extend(more);
                    }
                }
                ZenRule::AsyncMessage => {
                    let from = or(t.from(node), || {
                        or(t.provided_from(node), || {
                            or(t.origin(node), || Some(origin.to_string()))
                        })
                    })
                    .unwrap_or_default();
                    let to = or(t.owner(node), || {
                        or(t.child(node, ZenRule::To).map(|x| t.formatted(x)), || {
                            Some(from.clone())
                        })
                    })
                    .unwrap_or_default();
                    let content = t.child(node, ZenRule::Content).map(|c| t.text(c));
                    let label = or(content, || Some(t.signature_text(node))).unwrap_or_default();
                    info.kind = Kind::Async;
                    info.label = tree::js_trim(&label).to_string();
                    info.is_self = from == to;
                    info.sender_depth = occ_get(occ, &from);
                    info.target_has_occurrence = occ_has(occ, &to);
                    info.target_depth = if info.target_has_occurrence { 1.0 } else { 0.0 };
                    info.from = from;
                    info.to = to;
                    results.push(info);
                }
                ZenRule::Creation => {
                    let from = or(t.from(node), || Some(origin.to_string())).unwrap_or_default();
                    let to = t.owner(node).unwrap_or_default();
                    let label = t.signature_text(node);
                    let label = if label.is_empty() {
                        "«create»".to_string()
                    } else {
                        label
                    };
                    let block = t.brace_block(node);
                    info.kind = Kind::Creation;
                    info.label = tree::js_trim(&label).to_string();
                    info.has_block = block.is_some();
                    info.sender_depth = occ_get(occ, &from);
                    info.target_has_occurrence = occ_has(occ, &to);
                    info.from = from;
                    info.to = to.clone();
                    let inner_origin = if to.is_empty() {
                        origin.to_string()
                    } else {
                        to.clone()
                    };
                    results.push(info);
                    if let Some(b) = block {
                        let inner = occ_inc(occ, &to);
                        let more = self.walk_block(
                            b,
                            &inner_origin,
                            &inner,
                            &number,
                            depth + 1,
                            Some(Kind::Creation),
                            0,
                        );
                        results.extend(more);
                    }
                }
                ZenRule::Ret => {
                    let async_msg = t.child(node, ZenRule::AsyncMessage);
                    let from = or(async_msg.and_then(|m| t.from(m)), || {
                        or(t.from(node), || Some(origin.to_string()))
                    })
                    .unwrap_or_default();
                    let to = or(
                        async_msg
                            .and_then(|m| t.child(m, ZenRule::To))
                            .map(|x| t.formatted(x)),
                        || or(t.return_to(node), || Some(STARTER.into())),
                    )
                    .unwrap_or_default();
                    info.kind = Kind::Return;
                    info.label = tree::js_trim(&t.signature_text(node)).to_string();
                    info.is_self = from == to;
                    info.sender_depth = occ_get(occ, &from);
                    info.target_depth = occ_get(occ, &to);
                    info.from = from;
                    info.to = to;
                    results.push(info);
                }
                ZenRule::Divider => {
                    info.kind = Kind::Divider;
                    info.label = tree::js_trim(&t.formatted(node)).to_string();
                    info.comment = String::new();
                    info.parent_sync = None;
                    results.push(info);
                }
                _ => {
                    let (kind, label, sections) = self.fragment_info(rule, node);
                    info.kind = Kind::Fragment;
                    info.from = origin.to_string();
                    info.label = label;
                    info.fragment_kind = Some(kind);
                    info.sections = sections.clone();
                    info.sender_depth = occ_get(occ, origin);
                    info.parent_sync = None;
                    results.push(info);
                    // walkFragmentBlocks
                    let mut offset = 0;
                    for (k, s) in sections.iter().enumerate() {
                        let Some(b) = s.block else { continue };
                        if kind == FragmentKind::Ref {
                            continue;
                        }
                        let mut stmts =
                            self.walk_block(b, origin, occ, &number, depth + 1, None, offset);
                        if k > 0 && matches!(kind, FragmentKind::Alt | FragmentKind::Tcf) {
                            if let Some(first) = stmts.first_mut() {
                                first.section_reset = true;
                            }
                        }
                        results.extend(stmts);
                        offset += t.stats(b).len();
                    }
                }
            }
        }
        results
    }

    /// `extractFragmentInfo`.
    fn fragment_info(&self, rule: ZenRule, node: usize) -> (FragmentKind, String, Vec<Section>) {
        let t = self.t;
        let condition_label = |n: usize| {
            t.child(n, ZenRule::ParExpr)
                .and_then(|p| t.child(p, ZenRule::Condition))
                .map(|c| t.formatted(c))
                .unwrap_or_default()
        };
        match rule {
            ZenRule::Loop | ZenRule::Opt | ZenRule::Par | ZenRule::Critical | ZenRule::Section => {
                let kind = match rule {
                    ZenRule::Loop => FragmentKind::Loop,
                    ZenRule::Opt => FragmentKind::Opt,
                    ZenRule::Par => FragmentKind::Par,
                    ZenRule::Critical => FragmentKind::Critical,
                    _ => FragmentKind::Section,
                };
                let label = condition_label(node);
                let sections = vec![Section {
                    label: label.clone(),
                    block: t.brace_block(node),
                }];
                (kind, label, sections)
            }
            ZenRule::Alt => {
                let mut sections = Vec::new();
                let if_block = t.child(node, ZenRule::IfBlock);
                if let Some(b) = if_block {
                    sections.push(Section {
                        label: "Alt".into(),
                        block: t.brace_block(b),
                    });
                }
                for b in t.children(node, ZenRule::ElseIfBlock) {
                    sections.push(Section {
                        label: format!("[ {} ]", condition_label(b)),
                        block: t.brace_block(b),
                    });
                }
                if let Some(b) = t.child(node, ZenRule::ElseBlock) {
                    sections.push(Section {
                        label: "[else]".into(),
                        block: t.brace_block(b),
                    });
                }
                let label = if_block.map(condition_label).unwrap_or_default();
                (FragmentKind::Alt, label, sections)
            }
            ZenRule::Tcf => {
                let mut sections = Vec::new();
                if let Some(b) = t.child(node, ZenRule::TryBlock) {
                    sections.push(Section {
                        label: "Try".into(),
                        block: t.brace_block(b),
                    });
                }
                for b in t.children(node, ZenRule::CatchBlock) {
                    let exception = t
                        .child(b, ZenRule::Invocation)
                        .and_then(|i| t.child(i, ZenRule::Parameters))
                        .map(|p| t.formatted(p))
                        .unwrap_or_default();
                    sections.push(Section {
                        label: format!("catch {exception}"),
                        block: t.brace_block(b),
                    });
                }
                if let Some(b) = t.child(node, ZenRule::FinallyBlock) {
                    sections.push(Section {
                        label: "finally".into(),
                        block: t.brace_block(b),
                    });
                }
                (FragmentKind::Tcf, String::new(), sections)
            }
            _ => (FragmentKind::Ref, t.formatted(node), Vec::new()),
        }
    }
}

// ---------------------------------------------------------------------------
// computeReturnDebt
// ---------------------------------------------------------------------------

/// A JavaScript array of numbers read with `|| 0`: holes read as zero.
#[derive(Default)]
struct JsNums(Vec<f64>);

impl JsNums {
    fn get(&self, i: usize) -> f64 {
        self.0.get(i).copied().unwrap_or(0.0)
    }
    fn set(&mut self, i: usize, v: f64) {
        if i >= self.0.len() {
            self.0.resize(i + 1, 0.0);
        }
        self.0[i] = v;
    }
    fn add(&mut self, i: usize, v: f64) {
        let cur = self.get(i);
        self.set(i, cur + v);
    }
    fn push(&mut self, v: f64) {
        self.0.push(v);
    }
    fn pop(&mut self) {
        self.0.pop();
    }
    fn len(&self) -> usize {
        self.0.len()
    }
}

#[derive(Default)]
struct Debt {
    by_stat: HashMap<usize, f64>,
    inner: HashMap<usize, f64>,
    total: f64,
}

/// `computeReturnDebt`: how far returns the vertical layout gave no room push
/// later statements down.
fn compute_return_debt(t: &Tree, infos: &[Info], v: &VerticalCoordinates) -> Debt {
    const RETURN_HEIGHT: f64 = 16.0;
    let mut out = Debt::default();
    let mut debt = JsNums(vec![0.0]);
    let mut direct = JsNums(vec![0.0]);
    let mut max_depth = 0usize;
    let mut owner_keys: Vec<Option<usize>> = vec![None];
    let mut owner_kinds: Vec<Option<Kind>> = vec![None];
    let mut non_return: Vec<bool> = vec![false];
    let mut nb_assign = JsNums(vec![0.0]);
    let mut has_assign: Vec<bool> = vec![false];

    let close = |max_depth: &mut usize,
                 debt: &mut JsNums,
                 direct: &mut JsNums,
                 owner_keys: &mut Vec<Option<usize>>,
                 owner_kinds: &mut Vec<Option<Kind>>,
                 non_return: &mut Vec<bool>,
                 has_assign: &mut Vec<bool>,
                 out: &mut Debt| {
        let closed = debt.get(*max_depth);
        let owner = owner_keys.get(*max_depth).copied().flatten();
        let kind = owner_kinds.get(*max_depth).copied().flatten();
        let d = direct.get(*max_depth);
        let inner = (closed - d) + (d - RETURN_HEIGHT).max(0.0);
        if let Some(o) = owner {
            if inner > 0.0 {
                out.inner.insert(o, inner);
            }
        }
        let assign = has_assign.get(*max_depth).copied().unwrap_or(false);
        debt.pop();
        direct.pop();
        owner_keys.pop();
        owner_kinds.pop();
        non_return.pop();
        has_assign.pop();
        *max_depth -= 1;
        if owner.is_some() && kind == Some(Kind::Sync) {
            debt.add(*max_depth, inner);
            if assign {
                debt.add(*max_depth, 4.0);
            }
        }
    };

    for info in infos {
        let depth = info.depth;
        while max_depth > depth {
            close(
                &mut max_depth,
                &mut debt,
                &mut direct,
                &mut owner_keys,
                &mut owner_kinds,
                &mut non_return,
                &mut has_assign,
                &mut out,
            );
            nb_assign.pop();
        }
        while max_depth < depth {
            max_depth += 1;
            debt.push(0.0);
            direct.push(0.0);
            owner_keys.push(None);
            owner_kinds.push(None);
            non_return.push(false);
            has_assign.push(false);
            nb_assign.push(0.0);
        }
        if info.section_reset && depth < debt.len() {
            debt.set(depth, 0.0);
            direct.set(depth, 0.0);
        }
        let mut total = 0.0;
        for d in 0..=depth {
            total += debt.get(d) + nb_assign.get(d);
        }
        out.by_stat.insert(info.stat, total);

        if info.kind == Kind::Return && !info.is_self {
            let allocated = v.stats.get(&info.stat).is_some_and(|c| c.height > 0.0);
            if !allocated {
                let first = direct.get(depth) == 0.0;
                debt.add(depth, RETURN_HEIGHT);
                direct.add(depth, RETURN_HEIGHT);
                if first && total != 0.0 && info.parent_sync == Some(Kind::Sync) {
                    nb_assign.add(depth, 1.0);
                }
            }
        } else if info.kind != Kind::Return && depth < non_return.len() {
            non_return[depth] = true;
        }

        if matches!(info.kind, Kind::Sync | Kind::Creation) && info.has_block {
            let assign = info.kind == Kind::Sync
                && t.child(info.stat, ZenRule::Message)
                    .and_then(|m| t.assignment(m))
                    .is_some()
                && !info.is_self;
            if depth + 1 > max_depth {
                max_depth = depth + 1;
                debt.push(0.0);
                direct.push(0.0);
                owner_keys.push(Some(info.stat));
                owner_kinds.push(Some(info.kind));
                non_return.push(false);
                has_assign.push(assign);
            } else {
                owner_keys[depth + 1] = Some(info.stat);
                owner_kinds[depth + 1] = Some(info.kind);
                debt.set(depth + 1, 0.0);
                direct.set(depth + 1, 0.0);
                non_return[depth + 1] = false;
                has_assign[depth + 1] = assign;
            }
        }
    }
    while max_depth > 0 {
        close(
            &mut max_depth,
            &mut debt,
            &mut direct,
            &mut owner_keys,
            &mut owner_kinds,
            &mut non_return,
            &mut has_assign,
            &mut out,
        );
    }
    out.total = debt.get(0);
    out
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

struct Built {
    messages: Vec<MessageGeom>,
    self_calls: Vec<SelfCallGeom>,
    occurrences: Vec<OccurrenceGeom>,
    creations: Vec<CreationGeom>,
    fragments: Vec<FragmentGeom>,
    returns: Vec<ReturnGeom>,
    dividers: Vec<DividerGeom>,
    comments: Vec<CommentGeom>,
    max_return_bottom: f64,
}

/// `measureSvgFragmentLabelWidth`.
fn fragment_label_width(text: &str) -> f64 {
    font_width(text, 14.0)
}

/// `cleanLabel` for dividers: `label.replace(/^=+\s*|\s*=+$/g, "").trim()`.
fn divider_text(label: &str) -> String {
    let mut s = label;
    let lead = s.len() - s.trim_start_matches('=').len();
    if lead > 0 {
        s = s[lead..].trim_start_matches(crate::parser::zenuml::js_space);
    }
    let without_eq = s.trim_end_matches('=');
    if without_eq.len() < s.len() {
        s = without_eq.trim_end_matches(crate::parser::zenuml::js_space);
    }
    tree::js_trim(s).to_string()
}

fn build_messages(
    t: &Tree,
    c: &Coordinates,
    v: &VerticalCoordinates,
    participants: &[ParticipantGeom],
) -> Built {
    let infos = match t.root_block() {
        Some(b) => Walker { t }.walk_block(b, STARTER, &Vec::new(), "", 0, None, 0),
        None => Vec::new(),
    };
    let mut b = Built {
        messages: Vec::new(),
        self_calls: Vec::new(),
        occurrences: Vec::new(),
        creations: Vec::new(),
        fragments: Vec::new(),
        returns: Vec::new(),
        dividers: Vec::new(),
        comments: Vec::new(),
        max_return_bottom: 0.0,
    };
    let diagram_width = c.width();
    let all = c.names();

    // blockChildCount: the largest ordinal under each number.
    let mut child_count: HashMap<String, usize> = HashMap::new();
    for s in &infos {
        let (parent, ord) = match s.number.rfind('.') {
            Some(i) => (&s.number[..i], &s.number[i + 1..]),
            None => ("", s.number.as_str()),
        };
        let ord: usize = ord.parse().unwrap_or(0);
        let e = child_count.entry(parent.to_string()).or_insert(0);
        if ord > *e {
            *e = ord;
        }
    }
    let assign_number = |n: &str| format!("{n}.{}", child_count.get(n).copied().unwrap_or(0) + 1);

    let debt = compute_return_debt(t, &infos, v);

    for info in &infos {
        let Some(&coord) = v.stats.get(&info.stat) else {
            continue;
        };
        let adjust = debt.by_stat.get(&info.stat).copied().unwrap_or(0.0);
        let comment = (!info.comment.is_empty()).then(|| parse_comment(&info.comment));
        let comment_text = comment.as_ref().map(|c| c.text.clone()).unwrap_or_default();

        if !comment_text.is_empty() && info.kind != Kind::Fragment {
            let mut cp = info.from.clone();
            if info.kind == Kind::Creation
                && !info.from.is_empty()
                && !info.to.is_empty()
                && c.position(&info.from) > c.position(&info.to)
            {
                cp = info.to.clone();
            }
            let x = if cp.is_empty() { 10.0 } else { c.position(&cp) };
            let offset = if info.sender_depth >= 1.0 {
                OCCURRENCE_BAR_SIDE_WIDTH + 1.0
            } else {
                1.0
            };
            let code_pad = if comment_text
                .trim_start_matches(crate::parser::zenuml::js_space)
                .starts_with('`')
            {
                2.0
            } else {
                0.0
            };
            b.comments.push(CommentGeom {
                x: x + offset + code_pad,
                y: coord.top + adjust + COMMENT_FONT_ASCENT,
                text: comment_text.clone(),
                style: comment.as_ref().and_then(|c| svg_style(&c.comment_style)),
                fragment_comment: false,
            });
        }
        let message_style = comment.as_ref().and_then(|c| svg_style(&c.message_style));
        let comment_height = if comment_text.is_empty() {
            0.0
        } else {
            tree::js_trim(&info.comment).split('\n').count() as f64 * 20.0
        };

        match info.kind {
            Kind::Sync | Kind::Async => {
                let mut from_x = c.position(&info.from);
                let to_x = c.position(&info.to);
                let message_height = if info.is_self { 30.0 } else { 16.0 };
                let message_y = coord.top + adjust + comment_height + message_height - 0.5;
                if info.sender_depth >= 1.0 && !info.is_self {
                    let d = info.sender_depth;
                    from_x = if from_x < to_x {
                        from_x + d * OCCURRENCE_BAR_SIDE_WIDTH
                    } else {
                        from_x - OCCURRENCE_BAR_SIDE_WIDTH + (d - 1.0) * OCCURRENCE_BAR_SIDE_WIDTH
                    };
                }
                let target_depth = if info.target_depth != 0.0 {
                    info.target_depth
                } else if info.target_has_occurrence {
                    1.0
                } else {
                    0.0
                };
                let nesting = target_depth * OCCURRENCE_BAR_SIDE_WIDTH;
                let is_async = info.kind == Kind::Async;
                if info.is_self {
                    let x = if info.sender_depth >= 1.0 {
                        from_x
                            + OCCURRENCE_BAR_SIDE_WIDTH
                            + (info.sender_depth - 1.0) * OCCURRENCE_BAR_SIDE_WIDTH
                    } else {
                        from_x
                    };
                    b.self_calls.push(SelfCallGeom {
                        x,
                        y: coord.top + comment_height,
                        label: info.label.clone(),
                        open: is_async,
                        number: info.number.clone(),
                        style: message_style.clone(),
                    });
                } else {
                    let ltr = from_x < to_x;
                    let arrow_to = if !is_async {
                        if ltr {
                            to_x - OCCURRENCE_BAR_SIDE_WIDTH + nesting
                        } else {
                            to_x + OCCURRENCE_BAR_SIDE_WIDTH + nesting
                        }
                    } else if target_depth > 0.0 {
                        if ltr {
                            to_x - nesting
                        } else {
                            to_x + nesting
                        }
                    } else {
                        to_x
                    };
                    b.messages.push(MessageGeom {
                        from_x,
                        to_x: arrow_to,
                        y: message_y,
                        label: info.label.clone(),
                        open: is_async,
                        is_reverse: arrow_to < from_x,
                        number: info.number.clone(),
                        style: message_style.clone(),
                    });
                }
                if info.kind == Kind::Sync {
                    let occ_x = to_x - OCCURRENCE_BAR_SIDE_WIDTH;
                    let occ_y = message_y - 1.5;
                    let mut occ_h = coord.height - message_height - comment_height + 2.0;
                    let inner = debt.inner.get(&info.stat).copied().unwrap_or(0.0);
                    if inner > 0.0 {
                        occ_h += inner;
                    }
                    let assignment = t
                        .child(info.stat, ZenRule::Message)
                        .and_then(|m| t.assignment(m));
                    if assignment.is_some() && !info.is_self && info.has_block {
                        occ_h += 4.0;
                    }
                    let return_y = occ_y + occ_h - 2.0;
                    if occ_h > 0.0 {
                        b.occurrences.push(OccurrenceGeom {
                            x: occ_x,
                            y: occ_y,
                            width: OCCURRENCE_WIDTH,
                            height: occ_h,
                            participant: info.to.clone(),
                        });
                        if let Some((assignee, _)) = assignment.filter(|_| !info.is_self) {
                            let ltr = from_x < to_x;
                            let ret_from = if ltr {
                                to_x - OCCURRENCE_BAR_SIDE_WIDTH + nesting + 1.0
                            } else {
                                to_x + OCCURRENCE_BAR_SIDE_WIDTH + nesting + 1.0
                            };
                            let mut sender_x = from_x;
                            if info.sender_depth == 0.0 {
                                sender_x += if ltr {
                                    LIFELINE_WIDTH + 1.0
                                } else {
                                    LIFELINE_WIDTH
                                };
                            } else if ltr {
                                sender_x += 2.0;
                            }
                            b.returns.push(ReturnGeom {
                                from_x: ret_from,
                                to_x: sender_x,
                                y: return_y,
                                label: assignee,
                                is_reverse: ltr,
                                is_self: false,
                                number: assign_number(&info.number),
                            });
                            b.max_return_bottom = b.max_return_bottom.max(return_y + 46.0);
                        }
                    }
                }
            }
            Kind::Creation => {
                let mut from_x = c.position(&info.from);
                let to_x = c.position(&info.to);
                if info.sender_depth >= 1.0 {
                    let off = OCCURRENCE_BAR_SIDE_WIDTH
                        + (info.sender_depth - 1.0) * OCCURRENCE_BAR_SIDE_WIDTH;
                    from_x = if from_x < to_x {
                        from_x + off
                    } else {
                        from_x - off
                    };
                }
                let target = participants.iter().position(|p| p.name == info.to);
                let message_y = match target {
                    Some(i) => participants[i].y + PARTICIPANT_VISUAL_HEIGHT / 2.0,
                    None => coord.top + 20.0,
                };
                if let Some(i) = target {
                    b.creations.push(CreationGeom {
                        participant: i,
                        message: MessageGeom {
                            from_x,
                            to_x,
                            y: message_y,
                            label: info.label.clone(),
                            open: true,
                            is_reverse: to_x < from_x,
                            number: info.number.clone(),
                            style: message_style.clone(),
                        },
                    });
                }
                let occ_x = to_x - OCCURRENCE_BAR_SIDE_WIDTH;
                let occ_y = match target {
                    Some(i) => participants[i].y + PARTICIPANT_VISUAL_HEIGHT - 2.0,
                    None => coord.top + 40.0 - 2.0,
                };
                let occ_h = (coord.top + coord.height - occ_y).max(OCCURRENCE_EMPTY_HEIGHT);
                if occ_h > 0.0 {
                    b.occurrences.push(OccurrenceGeom {
                        x: occ_x,
                        y: occ_y,
                        width: OCCURRENCE_WIDTH,
                        height: occ_h,
                        participant: info.to.clone(),
                    });
                    let assignment = t
                        .child(info.stat, ZenRule::Creation)
                        .and_then(|m| t.assignment(m));
                    if let Some((assignee, _)) = assignment {
                        let occ_bottom = occ_y + occ_h - 2.0;
                        let raw_from = c.position(&info.from);
                        let ltr = raw_from < to_x;
                        let nest = (info.sender_depth - 1.0).max(0.0) * OCCURRENCE_BAR_SIDE_WIDTH;
                        let sender_x = if info.sender_depth >= 1.0 {
                            raw_from
                                + nest
                                + if ltr {
                                    OCCURRENCE_BAR_SIDE_WIDTH + 2.0
                                } else {
                                    -OCCURRENCE_BAR_SIDE_WIDTH
                                }
                        } else {
                            raw_from
                        };
                        let created_x = if ltr {
                            to_x - OCCURRENCE_BAR_SIDE_WIDTH + 1.0
                        } else {
                            to_x + OCCURRENCE_BAR_SIDE_WIDTH + 1.0
                        };
                        b.returns.push(ReturnGeom {
                            from_x: created_x,
                            to_x: sender_x,
                            y: occ_bottom,
                            label: assignee,
                            is_reverse: created_x > sender_x,
                            is_self: false,
                            number: assign_number(&info.number),
                        });
                        b.max_return_bottom = b.max_return_bottom.max(occ_bottom + 46.0);
                    }
                }
            }
            Kind::Fragment => {
                let top = coord.top + adjust;
                let (frag, comment) = build_fragment(
                    t,
                    info,
                    StatCoord {
                        top,
                        height: coord.height,
                    },
                    c,
                    v,
                    &all,
                    comment_height,
                    &comment_text,
                    comment.as_ref().and_then(|c| svg_style(&c.comment_style)),
                );
                b.fragments.push(frag);
                if let Some(cm) = comment {
                    b.comments.push(cm);
                }
            }
            Kind::Return => {
                let raw_from = c.position(&info.from);
                let raw_to = c.position(&info.to);
                let reverse = raw_to < raw_from;
                let fl = info.sender_depth;
                let center = |raw: f64, layers: f64| {
                    if layers <= 1.0 {
                        raw
                    } else {
                        raw + OCCURRENCE_BAR_SIDE_WIDTH * (layers - 1.0)
                    }
                };
                let from_x = if reverse {
                    if fl == 0.0 {
                        raw_from
                    } else {
                        center(raw_from, fl) - OCCURRENCE_BAR_SIDE_WIDTH
                    }
                } else {
                    raw_from + OCCURRENCE_BAR_SIDE_WIDTH * fl + 1.0
                };
                let tl = info.target_depth;
                let mut to_x = if reverse {
                    raw_to + OCCURRENCE_BAR_SIDE_WIDTH * tl
                } else if tl == 0.0 {
                    raw_to
                } else {
                    center(raw_to, tl) - OCCURRENCE_BAR_SIDE_WIDTH
                };
                if reverse {
                    to_x += LIFELINE_WIDTH;
                }
                let y = coord.top + adjust + if coord.height == 0.0 { 16.5 } else { 15.5 };
                b.returns.push(ReturnGeom {
                    from_x,
                    to_x,
                    y,
                    label: info.label.clone(),
                    is_reverse: reverse,
                    is_self: info.is_self,
                    number: info.number.clone(),
                });
                let pad = if coord.height == 0.0 { 45.5 } else { 44.5 };
                b.max_return_bottom = b.max_return_bottom.max(y + pad);
            }
            Kind::Divider => {
                let clean = divider_text(&info.label);
                b.dividers.push(DividerGeom {
                    y: coord.top + adjust + coord.height / 2.0,
                    width: diagram_width,
                    label: info.label.clone(),
                    label_width: fragment_label_width(&resolve_emoji(&clean)),
                });
            }
        }
    }

    // Keep returns at least 16px apart.
    b.returns
        .sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
    for i in 1..b.returns.len() {
        if b.returns[i].y - b.returns[i - 1].y < 16.0 {
            b.returns[i].y = b.returns[i - 1].y + 16.0;
        }
    }
    // Nested occurrences on one participant step right.
    let snapshot = b.occurrences.clone();
    for (i, inner) in snapshot.iter().enumerate() {
        let depth = snapshot
            .iter()
            .enumerate()
            .filter(|&(j, outer)| {
                j != i
                    && outer.participant == inner.participant
                    && outer.y <= inner.y
                    && outer.y + outer.height >= inner.y + inner.height
            })
            .count();
        if depth > 0 {
            b.occurrences[i].x = inner.x + depth as f64 * OCCURRENCE_BAR_SIDE_WIDTH;
        }
    }
    b
}

/// The extra width self messages under `n` need past `right`.
fn self_message_extra(t: &Tree, n: usize, c: &Coordinates, right: &str) -> f64 {
    let mut extra = 0.0f64;
    for m in t.messages(n) {
        if m.from != m.to {
            continue;
        }
        let from = or(m.from.clone(), || Some(STARTER.into())).unwrap_or_default();
        let e = c.message_width(&m) - c.distance(&from, right) - c.half(right);
        extra = extra.max(e);
    }
    extra
}

/// The leftmost and rightmost of `names` in diagram order.
fn extent(all: &[String], names: &[String]) -> (String, String) {
    let left = all
        .iter()
        .find(|p| names.contains(p))
        .cloned()
        .unwrap_or_default();
    let right = all
        .iter()
        .rev()
        .find(|p| names.contains(p))
        .cloned()
        .unwrap_or_default();
    (left, right)
}

#[allow(clippy::too_many_arguments)]
fn build_fragment(
    t: &Tree,
    info: &Info,
    coord: StatCoord,
    c: &Coordinates,
    v: &VerticalCoordinates,
    all: &[String],
    comment_height: f64,
    comment_text: &str,
    comment_style: Option<Style>,
) -> (FragmentGeom, Option<CommentGeom>) {
    let kind = info.fragment_kind.unwrap_or(FragmentKind::Loop);
    let frag_ctx = stat_child(t, info.stat)
        .map(|k| k.node)
        .unwrap_or(info.stat);

    // getDeepParticipantNames
    let mut names = t.local_participants(frag_ctx);
    for s in &info.sections {
        if let Some(b) = s.block {
            for n in t.participants(b).names() {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    let (left, right) = extent(all, &names);
    let border = frame_border(t.frame(info.stat, all).as_ref());

    let (width, x) = if !left.is_empty() && !right.is_empty() {
        let pw = c.distance(&left, &right) + c.half(&left) + c.half(&right);
        let extra = self_message_extra(t, info.stat, c, &right);
        (
            pw.max(FRAGMENT_MIN_WIDTH) + border.0 + border.1 + extra,
            c.position(&left) - c.half(&left),
        )
    } else {
        (FRAGMENT_MIN_WIDTH.max(c.width()), 0.0)
    };

    let mut sections = Vec::new();
    if info.sections.len() > 1 {
        let mut y = coord.top;
        for (i, s) in info.sections.iter().enumerate() {
            if i > 0 {
                if let Some(first) = s.block.and_then(|b| t.stats(b).first().copied()) {
                    if let Some(ic) = v.stats.get(&first) {
                        y = ic.top - 20.0 - 8.0 - 8.0 - 1.0;
                    }
                }
            }
            let label = &s.label;
            let bracketed = label.len() >= 2 && label.starts_with('[') && label.ends_with(']');
            let inner = bracketed.then(|| tree::js_trim(&label[1..label.len() - 1]).to_string());
            let split = label
                .find(' ')
                .filter(|&i| i > 0 && !label.starts_with("finally") && !label.starts_with('['));
            sections.push(SectionGeom {
                label: label.clone(),
                y,
                label_width: (!label.is_empty())
                    .then(|| fragment_label_width(&resolve_emoji(label))),
                inner_label_width: inner
                    .as_ref()
                    .map(|s| fragment_label_width(&resolve_emoji(s))),
                inner_label: inner,
                keyword: split.map(|i| label[..i].to_string()),
                keyword_width: split.map(|i| fragment_label_width(&label[..i])),
                detail: split.map(|i| label[i + 1..].to_string()),
                detail_width: split.map(|i| fragment_label_width(&label[i + 1..])),
                content_inset_left: None,
            });
        }
    }
    if kind == FragmentKind::Par && sections.is_empty() {
        let stats = info
            .sections
            .first()
            .and_then(|s| s.block)
            .map(|b| t.stats(b))
            .unwrap_or_default();
        if stats.len() > 1 {
            sections.push(SectionGeom {
                y: coord.top,
                ..SectionGeom::default()
            });
            for &s in &stats[1..] {
                let Some(ic) = v.stats.get(&s) else { continue };
                sections.push(SectionGeom {
                    y: ic.top - 1.0,
                    content_inset_left: Some(border.0 + c.half(&left)),
                    ..SectionGeom::default()
                });
            }
        }
    }

    let comment = (!comment_text.is_empty()).then(|| CommentGeom {
        x: x + 1.0,
        y: coord.top + 1.0 + COMMENT_FONT_ASCENT,
        text: comment_text.to_string(),
        style: comment_style,
        fragment_comment: true,
    });
    let label = info.label.clone();
    (
        FragmentGeom {
            kind,
            label_width: (!label.is_empty()).then(|| fragment_label_width(&resolve_emoji(&label))),
            label,
            x,
            y: coord.top,
            width,
            height: coord.height,
            header_y: coord.top + 1.0 + comment_height,
            sections,
            number: info.number.clone(),
        },
        comment,
    )
}

fn build_participants(c: &Coordinates, v: &VerticalCoordinates) -> Vec<ParticipantGeom> {
    c.participants
        .iter()
        .map(|m| {
            let x = c.position(&m.name);
            let half = c.half(&m.name);
            let is_starter = m.name == STARTER;
            let mut label_width = None;
            let mut stereotype_width = None;
            let mut width = if !is_starter {
                let tw = font_width(m.display_name(), 16.0);
                label_width = Some(tw);
                let icon = if m.ty.is_some() {
                    PARTICIPANT_ICON_ROW_WIDTH
                } else {
                    0.0
                };
                let emoji = if truthy(&m.emoji) {
                    PARTICIPANT_EMOJI_WIDTH
                } else {
                    0.0
                };
                if truthy(&m.stereotype) {
                    stereotype_width = Some(font_width(
                        &format!("«{}»", m.stereotype.as_deref().unwrap_or("")),
                        16.0,
                    ));
                }
                let stereo_box = stereotype_width.map_or(0.0, |w| w + 8.0);
                (tw + PARTICIPANT_BOX_PADDING + icon + emoji)
                    .max(stereo_box)
                    .clamp(MIN_PARTICIPANT_WIDTH, PARTICIPANT_MAX_WIDTH)
            } else {
                (half * 2.0 - MARGIN).min(PARTICIPANT_MAX_WIDTH)
            };
            if is_starter {
                width = width.min(80.0);
            }
            let y = match v.creation_tops.get(&m.name) {
                Some(&top) => PARTICIPANT_TOP_SPACE.max(top + 8.0),
                None => PARTICIPANT_TOP_SPACE,
            };
            ParticipantGeom {
                name: m.name.clone(),
                label: m.display_name().to_string(),
                x,
                y,
                width,
                height: PARTICIPANT_VISUAL_HEIGHT,
                is_starter,
                label_width,
                ty: m.ty.clone(),
                stereotype: m.stereotype.clone().filter(|s| !s.is_empty()),
                stereotype_width,
                color: m.color.clone().filter(|s| !s.is_empty()),
                emoji: m.emoji.clone().filter(|s| !s.is_empty()),
                group: m.group.clone(),
            }
        })
        .collect()
}

fn build_groups(participants: &[ParticipantGeom], height: f64) -> Vec<GroupGeom> {
    let mut order: Vec<&str> = Vec::new();
    for p in participants {
        if let Some(g) = &p.group {
            if !order.contains(&g.as_str()) {
                order.push(g);
            }
        }
    }
    order
        .into_iter()
        .map(|g| {
            let members = participants
                .iter()
                .filter(|p| p.group.as_deref() == Some(g));
            let (mut min_left, mut max_right, mut min_y) =
                (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY);
            for m in members {
                min_left = min_left.min(m.x - m.width / 2.0);
                max_right = max_right.max(m.x + m.width / 2.0);
                min_y = min_y.min(m.y);
            }
            let y = min_y - 20.0 + 1.5;
            GroupGeom {
                name: g.to_string(),
                x: min_left - 2.0,
                y,
                width: max_right - min_left + 4.0,
                height: (height - y + 13.0).max(0.0),
            }
        })
        .collect()
}

fn build_geometry(
    t: &Tree,
    c: &Coordinates,
    v: &VerticalCoordinates,
    title: Option<String>,
    use_max_width: bool,
) -> LaidOutZenuml {
    let all = c.names();
    let border = frame_border(t.frame(0, &all).as_ref());
    let participants = build_participants(c, v);
    let mut b = build_messages(t, c, v, &participants);

    let mut max_occ = 0.0f64;
    let mut max_other = 0.0f64;
    for o in &b.occurrences {
        max_occ = max_occ.max(o.y + o.height);
    }
    for m in &b.messages {
        max_other = max_other.max(m.y);
    }
    for s in &b.self_calls {
        let h = if s.open { 44.0 } else { 30.0 };
        max_other = max_other.max(s.y + h);
    }
    for cr in &b.creations {
        max_other = max_other.max(cr.message.y + PARTICIPANT_VISUAL_HEIGHT);
    }
    for f in &b.fragments {
        max_other = max_other.max(f.y + f.height);
    }
    for d in &b.dividers {
        max_other = max_other.max(d.y);
    }
    let height = (v.total_height + 28.0)
        .max(max_occ + 13.0)
        .max(max_other + 13.0)
        .max(b.max_return_bottom);
    let lifeline_bottom = height + PARTICIPANT_VISUAL_HEIGHT - 28.0;
    let lifelines = participants
        .iter()
        .map(|p| LifelineGeom {
            x: p.x,
            top_y: p.y + p.height,
            bottom_y: lifeline_bottom,
        })
        .collect();

    let local = t.local_participants(0);
    let (left, right) = extent(&all, &local);
    let pw = c.distance(&left, &right) + c.half(&left) + c.half(&right);
    let extra = self_message_extra(t, 0, c, &right);
    let mut width = pw.max(FRAGMENT_MIN_WIDTH) + extra;
    for (l, from, to) in b
        .messages
        .iter()
        .map(|m| (&m.label, m.from_x, m.to_x))
        .chain(b.returns.iter().map(|r| (&r.label, r.from_x, r.to_x)))
        .chain(
            b.creations
                .iter()
                .map(|cr| (&cr.message.label, cr.message.from_x, cr.message.to_x)),
        )
    {
        let right_extent = (from + to) / 2.0 + canvas_width(l) / 2.0 + 10.0;
        if right_extent > width {
            width = right_extent;
        }
    }

    for f in &mut b.fragments {
        f.x -= border.0;
    }
    for cm in &mut b.comments {
        if cm.fragment_comment {
            cm.x -= border.0;
        }
    }
    let n = b.fragments.len();
    let mut depths = vec![0usize; n];
    for i in 0..n {
        let inner = b.fragments[i].clone();
        let mut d = 0;
        for (j, outer) in b.fragments.iter().enumerate() {
            if i == j {
                continue;
            }
            if outer.x <= inner.x
                && outer.y <= inner.y
                && outer.x + outer.width >= inner.x + inner.width
                && outer.y + outer.height >= inner.y + inner.height
            {
                d += 1;
            }
        }
        depths[i] = d;
        b.fragments[i].x += d as f64 * FRAGMENT_PADDING_X;
    }
    let content_right = width + border.1;
    for (f, &d) in b.fragments.iter_mut().zip(&depths) {
        let target = content_right - d as f64 * FRAGMENT_PADDING_X;
        let current = f.x + f.width;
        if current >= target - 20.0 && current < target {
            f.width = target - f.x;
        }
    }
    let groups = build_groups(&participants, height);

    LaidOutZenuml {
        width,
        height,
        frame_border_left: border.0,
        frame_border_right: border.1,
        title,
        participants,
        lifelines,
        messages: b.messages,
        self_calls: b.self_calls,
        occurrences: b.occurrences,
        creations: b.creations,
        fragments: b.fragments,
        dividers: b.dividers,
        returns: b.returns,
        comments: b.comments,
        groups,
        use_max_width,
    }
}
