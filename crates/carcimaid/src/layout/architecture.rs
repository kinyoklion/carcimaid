//! Architecture diagram layout.
//!
//! mermaid places an architecture diagram with cytoscape and fCoSE: the
//! edges' sides become a grid of relative positions (the "spatial maps"),
//! the grid becomes alignment and relative-placement constraints, and fCoSE
//! ([`super::fcose`]) lays the services and junctions out under them inside
//! their groups (cytoscape compound nodes). It runs the layout twice: after
//! the first run it bends every edge that joins a horizontal side to a
//! vertical one, and lays out again. Each run starts by measuring the
//! diagram as cytoscape bounds it (labels included) and ends by moving the
//! result back onto that centre, so this models cytoscape's bounding boxes
//! too. The drawing then follows mermaid's `svgDraw`.

use crate::ir::{ArchDir, ArchNodeKind, Architecture, ArchitectureConfig};
use crate::layout::er::{self, Label};
use crate::layout::fcose::{self, js_key_order, Constraints, InEdge, InNode, Relative};
use crate::parser::git::V8Random;
use crate::theme::ThemeVariables;

/// Whether a built-in icon's body holds `id` attributes (only `database`
/// does), which Iconify's `replaceIDs` renames.
pub fn icon_has_ids(name: &str) -> bool {
    matches!(name, "database" | "mermaid-architecture:database")
}

/// How many times the page has called `Math.random` before the layout
/// runs: Iconify draws its id prefix's random part when it loads, and
/// `replaceIDs` draws a random suffix for every icon with ids it renames,
/// as each service's icon is drawn before the layout.
fn random_calls_before_layout(d: &Architecture) -> usize {
    1 + d
        .nodes
        .iter()
        .filter(
            |n| matches!(&n.kind, ArchNodeKind::Service { icon: Some(i), .. } if icon_has_ids(i)),
        )
        .count()
}

/// A service as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchServiceBox {
    pub id: String,
    /// The `translate` of its group: the cytoscape position (the icon spans
    /// it to it plus the icon size).
    pub at: (f64, f64),
    pub icon: ServiceIcon,
    pub label: Option<Label>,
}

/// What a service's icon is.
#[derive(Debug, Clone, PartialEq)]
pub enum ServiceIcon {
    /// An icon by name, as written.
    Named(String),
    /// `"text"`: the blank icon with the text over it.
    Text(String),
    /// No icon: a rounded background path.
    None,
}

/// A junction as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchJunctionBox {
    pub id: String,
    pub at: (f64, f64),
}

/// An arrowhead: its side and translation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArchArrow {
    pub dir: ArchDir,
    pub at: (f64, f64),
}

/// An edge label: the text and its transform.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchEdgeLabel {
    pub label: Label,
    pub transform: String,
    /// `dominant-baseline`: `middle`, or `auto` for a bent edge's label.
    pub baseline: &'static str,
}

/// An edge as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchEdgeBox {
    pub source: String,
    pub target: String,
    pub start: (f64, f64),
    pub mid: (f64, f64),
    pub end: (f64, f64),
    pub arrows: Vec<ArchArrow>,
    pub label: Option<ArchEdgeLabel>,
}

/// A group as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchGroupBox {
    pub id: String,
    /// The background rect: `(x, y, width, height)`.
    pub rect: (f64, f64, f64, f64),
    /// The icon's name and translation.
    pub icon: Option<(String, (f64, f64))>,
    /// The title and its translation.
    pub label: Option<(Label, (f64, f64))>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutArchitecture {
    pub theme_vars: ThemeVariables,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: ArchitectureConfig,
    pub services: Vec<ArchServiceBox>,
    pub junctions: Vec<ArchJunctionBox>,
    pub edges: Vec<ArchEdgeBox>,
    pub groups: Vec<ArchGroupBox>,
    pub view_box: (f64, f64, f64, f64),
}

// ---------------------------------------------------------------------------
// JavaScript objects
// ---------------------------------------------------------------------------

/// A JavaScript object: string keys, enumerated array indices first.
#[derive(Debug, Clone)]
struct JsObj<V> {
    keys: Vec<String>,
    vals: Vec<V>,
}

impl<V> JsObj<V> {
    fn new() -> Self {
        JsObj {
            keys: Vec::new(),
            vals: Vec::new(),
        }
    }
    fn get(&self, k: &str) -> Option<&V> {
        self.keys.iter().position(|x| x == k).map(|i| &self.vals[i])
    }
    fn get_mut(&mut self, k: &str) -> Option<&mut V> {
        self.keys
            .iter()
            .position(|x| x == k)
            .map(move |i| &mut self.vals[i])
    }
    fn set(&mut self, k: &str, v: V) {
        match self.keys.iter().position(|x| x == k) {
            Some(i) => self.vals[i] = v,
            None => {
                self.keys.push(k.to_string());
                self.vals.push(v);
            }
        }
    }
    fn entry(&mut self, k: &str, default: impl FnOnce() -> V) -> &mut V {
        if self.get(k).is_none() {
            self.set(k, default());
        }
        self.get_mut(k).unwrap()
    }
    /// `Object.entries`.
    fn entries(&self) -> Vec<(&String, &V)> {
        js_key_order(&self.keys)
            .into_iter()
            .map(|i| (&self.keys[i], &self.vals[i]))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Spatial maps and constraints
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Alignment {
    Horizontal,
    Vertical,
}

/// `getArchitectureDirectionPair`.
fn pair(a: ArchDir, b: ArchDir) -> Option<(ArchDir, ArchDir)> {
    (a != b).then_some((a, b))
}

fn pair_key(p: (ArchDir, ArchDir)) -> String {
    format!("{}{}", p.0.as_char(), p.1.as_char())
}

fn dir_of(c: char) -> ArchDir {
    match c {
        'L' => ArchDir::L,
        'R' => ArchDir::R,
        'T' => ArchDir::T,
        _ => ArchDir::B,
    }
}

/// `shiftPositionByArchitectureDirectionPair`.
fn shift(pos: (i64, i64), p: (ArchDir, ArchDir)) -> (i64, i64) {
    let (x, y) = pos;
    let (lhs, rhs) = p;
    let lx = if lhs == ArchDir::L { -1 } else { 1 };
    if lhs.is_x() {
        if !rhs.is_x() {
            (x + lx, y + if rhs == ArchDir::T { 1 } else { -1 })
        } else {
            (x + lx, y)
        }
    } else if rhs.is_x() {
        (
            x + if rhs == ArchDir::L { 1 } else { -1 },
            y + if lhs == ArchDir::T { 1 } else { -1 },
        )
    } else {
        (x, y + if lhs == ArchDir::T { 1 } else { -1 })
    }
}

/// `ArchitectureDB.getDataStructures`: the spatial maps and the group
/// alignments.
#[allow(clippy::type_complexity)]
fn data_structures(d: &Architecture) -> (Vec<JsObj<(i64, i64)>>, JsObj<JsObj<Alignment>>) {
    let parent_of = |id: &str| {
        d.nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.parent.clone())
    };
    let mut group_alignments: JsObj<JsObj<Alignment>> = JsObj::new();
    let mut adj: JsObj<JsObj<String>> = JsObj::new();
    for n in &d.nodes {
        let mut inner: JsObj<String> = JsObj::new();
        // the node's edges: each edge it is an end of, twice for a loop
        for e in &d.edges {
            let times = usize::from(e.lhs == n.id) + usize::from(e.rhs == n.id);
            for _ in 0..times {
                let (lg, rg) = (parent_of(&e.lhs), parent_of(&e.rhs));
                if let (Some(lg), Some(rg)) = (&lg, &rg) {
                    if lg != rg && e.lhs_dir.is_x() == e.rhs_dir.is_x() {
                        let al = if e.lhs_dir.is_x() {
                            Alignment::Horizontal
                        } else {
                            Alignment::Vertical
                        };
                        group_alignments.entry(lg, JsObj::new).set(rg, al);
                        group_alignments.entry(rg, JsObj::new).set(lg, al);
                    }
                }
                if e.lhs == n.id {
                    if let Some(p) = pair(e.lhs_dir, e.rhs_dir) {
                        inner.set(&pair_key(p), e.rhs.clone());
                    }
                } else if let Some(p) = pair(e.rhs_dir, e.lhs_dir) {
                    inner.set(&pair_key(p), e.lhs.clone());
                }
            }
        }
        adj.set(&n.id, inner);
    }

    let ids: Vec<String> = adj.entries().iter().map(|(k, _)| (*k).clone()).collect();
    let mut maps = Vec::new();
    let Some(first) = ids.first() else {
        return (maps, group_alignments);
    };
    let mut visited: Vec<String> = vec![first.clone()];
    let mut not_visited: Vec<String> = ids[1..].to_vec();
    let bfs = |start: &str, visited: &mut Vec<String>, not_visited: &mut Vec<String>| {
        let mut sm: JsObj<(i64, i64)> = JsObj::new();
        sm.set(start, (0, 0));
        let mut queue = std::collections::VecDeque::from([start.to_string()]);
        while let Some(id) = queue.pop_front() {
            if !visited.contains(&id) {
                visited.push(id.clone());
            }
            not_visited.retain(|x| *x != id);
            let pos = *sm.get(&id).unwrap();
            let Some(a) = adj.get(&id) else { continue };
            for (dir, rhs) in a.entries() {
                if !visited.contains(rhs) {
                    let mut cs = dir.chars();
                    let p = (dir_of(cs.next().unwrap()), dir_of(cs.next().unwrap()));
                    sm.set(rhs, shift(pos, p));
                    queue.push_back(rhs.clone());
                }
            }
        }
        sm
    };
    maps.push(bfs(first, &mut visited, &mut not_visited));
    while let Some(next) = not_visited.first().cloned() {
        maps.push(bfs(&next, &mut visited, &mut not_visited));
    }
    (maps, group_alignments)
}

/// `getAlignments`.
fn alignments(
    d: &Architecture,
    maps: &[JsObj<(i64, i64)>],
    group_alignments: &JsObj<JsObj<Alignment>>,
) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    let group_of = |id: &str| {
        d.nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.parent.clone())
            .unwrap_or_else(|| "default".to_string())
    };
    let flatten = |obj: &JsObj<JsObj<Vec<String>>>, dir: Alignment| -> Vec<Vec<String>> {
        let mut prev: JsObj<Vec<String>> = JsObj::new();
        for (key, aligns) in obj.entries() {
            let mut cnt = 0;
            let arr = aligns.entries();
            if arr.len() == 1 {
                prev.set(key, arr[0].1.clone());
                continue;
            }
            for i in 0..arr.len().saturating_sub(1) {
                for j in i + 1..arr.len() {
                    let (ag, an) = arr[i];
                    let (bg, bn) = arr[j];
                    let al = group_alignments.get(ag).and_then(|m| m.get(bg)).copied();
                    if al == Some(dir) || ag == "default" || bg == "default" {
                        let v = prev.entry(key, Vec::new);
                        v.extend(an.iter().cloned());
                        v.extend(bn.iter().cloned());
                    } else {
                        prev.set(&format!("{key}-{cnt}"), an.clone());
                        cnt += 1;
                        prev.set(&format!("{key}-{cnt}"), bn.clone());
                        cnt += 1;
                    }
                }
            }
        }
        prev.entries()
            .into_iter()
            .map(|(_, v)| v.clone())
            .filter(|v| v.len() > 1)
            .collect()
    };
    let (mut horizontal, mut vertical) = (Vec::new(), Vec::new());
    for sm in maps {
        let mut h: JsObj<JsObj<Vec<String>>> = JsObj::new();
        let mut v: JsObj<JsObj<Vec<String>>> = JsObj::new();
        for (id, &(x, y)) in sm.entries() {
            let g = group_of(id);
            h.entry(&y.to_string(), JsObj::new)
                .entry(&g, Vec::new)
                .push(id.clone());
            v.entry(&x.to_string(), JsObj::new)
                .entry(&g, Vec::new)
                .push(id.clone());
        }
        horizontal.extend(flatten(&h, Alignment::Horizontal));
        vertical.extend(flatten(&v, Alignment::Vertical));
    }
    (horizontal, vertical)
}

/// `getRelativeConstraints`.
fn relative_constraints(maps: &[JsObj<(i64, i64)>], gap: f64) -> Vec<Relative> {
    let mut out = Vec::new();
    for sm in maps {
        let mut inv: JsObj<String> = JsObj::new();
        for (id, &(x, y)) in sm.entries() {
            inv.set(&format!("{x},{y}"), id.clone());
        }
        let mut queue = std::collections::VecDeque::from([(0i64, 0i64)]);
        let mut visited: Vec<(i64, i64)> = Vec::new();
        // (direction, shift, horizontal, current id is `a`)
        let dirs: [((i64, i64), bool, bool); 4] = [
            ((-1, 0), true, false),
            ((1, 0), true, true),
            ((0, 1), false, false),
            ((0, -1), false, true),
        ];
        while let Some(cur) = queue.pop_front() {
            if !visited.contains(&cur) {
                visited.push(cur);
            }
            let Some(cur_id) = inv.get(&format!("{},{}", cur.0, cur.1)).cloned() else {
                continue;
            };
            for (sh, horizontal, cur_first) in dirs {
                let np = (cur.0 + sh.0, cur.1 + sh.1);
                let Some(new_id) = inv.get(&format!("{},{}", np.0, np.1)).cloned() else {
                    continue;
                };
                if visited.contains(&np) {
                    continue;
                }
                queue.push_back(np);
                // `L`: {left: new, right: cur}; `R`: {right: new, left: cur};
                // `T`: {top: new, bottom: cur}; `B`: {bottom: new, top: cur}.
                let (a, b) = if cur_first {
                    (cur_id.clone(), new_id)
                } else {
                    (new_id, cur_id.clone())
                };
                out.push(Relative {
                    horizontal,
                    a,
                    b,
                    gap,
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The cytoscape model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum CyKind {
    Group,
    Service,
    Junction,
}

#[derive(Debug, Clone)]
struct CyNode {
    id: String,
    kind: CyKind,
    parent: Option<usize>,
    /// The label's canvas width (services with a title).
    label_w: Option<f64>,
    label_lines: usize,
    /// The position of a leaf (a compound's follows its children).
    pos: (f64, f64),
}

#[derive(Debug, Clone)]
struct CyEdge {
    /// Index into the diagram's edges.
    edge: usize,
    source: usize,
    target: usize,
    source_dir: ArchDir,
    target_dir: ArchDir,
    segments: bool,
    weight: f64,
    distance: f64,
    label_w: Option<f64>,
    label_lines: usize,
}

struct Cy<'a> {
    nodes: Vec<CyNode>,
    edges: Vec<CyEdge>,
    cfg: &'a ArchitectureConfig,
}

/// `Math.ceil(ctx.measureText(line).width)` per line, the widest, and the
/// line count (cytoscape's `calculateLabelDimensions`).
fn canvas_label(text: &str, font_size: f64) -> (f64, usize) {
    let lines: Vec<&str> = text.split('\n').collect();
    let w = lines
        .iter()
        .map(|l| crate::text::advance_width(l, font_size).ceil())
        .fold(0.0, f64::max);
    (w, lines.len())
}

type Bb = (f64, f64, f64, f64);

fn union(a: Option<Bb>, b: Bb) -> Option<Bb> {
    Some(match a {
        None => b,
        Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
    })
}

fn expand(b: Bb, by: f64) -> Bb {
    (b.0 - by, b.1 - by, b.2 + by, b.3 + by)
}

impl Cy<'_> {
    fn children(&self, i: usize) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&c| self.nodes[c].parent == Some(i))
            .collect()
    }

    fn is_parent(&self, i: usize) -> bool {
        self.nodes.iter().any(|n| n.parent == Some(i))
    }

    /// A node's outer size and position.
    fn geometry(&self, i: usize) -> ((f64, f64), (f64, f64)) {
        let n = &self.nodes[i];
        match n.kind {
            CyKind::Service | CyKind::Junction => {
                let s = self.cfg.icon_size;
                ((s, s), n.pos)
            }
            CyKind::Group if !self.is_parent(i) => {
                // a childless group: cytoscape's default 30px plus padding
                let s = 30.0 + 2.0 * self.cfg.padding;
                ((s, s), n.pos)
            }
            CyKind::Group => {
                let mut bb = None;
                for c in self.children(i) {
                    let (body, label) = self.body_and_label(c);
                    bb = union(bb, expand(body, 1.0));
                    if let Some(l) = label {
                        bb = union(bb, l);
                    }
                }
                let bb = bb.unwrap();
                // auto size, plus the padding and the compound's 1px border
                let extra = 2.0 * self.cfg.padding + 1.0;
                (
                    (bb.2 - bb.0 + extra, bb.3 - bb.1 + extra),
                    ((bb.0 + bb.2) / 2.0, (bb.1 + bb.3) / 2.0),
                )
            }
        }
    }

    /// A node's body bounds and its label's bounds (with cytoscape's 2px
    /// margin of error).
    fn body_and_label(&self, i: usize) -> (Bb, Option<Bb>) {
        let ((w, h), (x, y)) = self.geometry(i);
        let body = (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
        let n = &self.nodes[i];
        let label = n.label_w.map(|lw| {
            let lh = self.cfg.font_size * n.label_lines as f64;
            let ly = y + h / 2.0;
            (
                x - lw / 2.0 - 2.0,
                ly - 2.0,
                x + lw / 2.0 + 2.0,
                ly + lh + 2.0,
            )
        });
        (body, label)
    }

    /// `edge.sourceEndpoint()` / `targetEndpoint()`.
    fn endpoint(&self, node: usize, dir: ArchDir) -> (f64, f64) {
        let ((w, h), (x, y)) = self.geometry(node);
        let (fx, fy) = match dir {
            ArchDir::L => (0.0, 0.5),
            ArchDir::R => (1.0, 0.5),
            ArchDir::T => (0.5, 0.0),
            ArchDir::B => (0.5, 1.0),
        };
        (fx * w + x, fy * h + y)
    }

    /// An edge's source endpoint, midpoint and target endpoint.
    fn edge_points(&self, e: &CyEdge) -> [(f64, f64); 3] {
        let s = self.endpoint(e.source, e.source_dir);
        let t = self.endpoint(e.target, e.target_dir);
        let mid = if e.segments {
            let dx = t.0 - s.0;
            let dy = t.1 - s.1;
            let l = (dx * dx + dy * dy).sqrt();
            let (nx, ny) = (-dy / l, dx / l);
            let (w1, w2) = (1.0 - e.weight, e.weight);
            (
                s.0 * w1 + t.0 * w2 + nx * e.distance,
                s.1 * w1 + t.1 * w2 + ny * e.distance,
            )
        } else {
            ((s.0 + t.0) / 2.0, (s.1 + t.1) / 2.0)
        };
        [s, mid, t]
    }

    /// `cy.elements().boundingBox()`.
    fn elements_bbox(&self) -> Option<Bb> {
        let mut all = None;
        for i in 0..self.nodes.len() {
            let (body, label) = self.body_and_label(i);
            let mut b = Some(body);
            if let Some(l) = label {
                b = union(b, l);
            }
            all = union(all, expand(b.unwrap(), 1.0));
        }
        for e in &self.edges {
            let pts = self.edge_points(e);
            let mut b = None;
            for p in pts {
                // cytoscape's default edge width is 3
                b = union(b, (p.0 - 1.5, p.1 - 1.5, p.0 + 1.5, p.1 + 1.5));
            }
            if let Some(lw) = e.label_w {
                let lh = self.cfg.font_size * e.label_lines as f64;
                let (mx, my) = pts[1];
                b = union(
                    b,
                    (
                        mx - lw / 2.0 - 2.0,
                        my - lh / 2.0 - 2.0,
                        mx + lw / 2.0 + 2.0,
                        my + lh / 2.0 + 2.0,
                    ),
                );
            }
            let b = b.unwrap();
            if b.2 - b.0 > 0.0 && b.3 - b.1 > 0.0 {
                all = union(all, expand(b, 1.0));
            } else {
                all = union(all, b);
            }
        }
        all
    }

    /// One `layout.run()`: fCoSE, then `relocateComponent` onto the centre
    /// the elements had before.
    fn run(&mut self, constraints: &Constraints, rng: &mut V8Random) {
        let Some(bb) = self.elements_bbox() else {
            return;
        };
        let centre = (bb.0 + (bb.2 - bb.0) / 2.0, bb.1 + (bb.3 - bb.1) / 2.0);
        let nodes: Vec<InNode> = (0..self.nodes.len())
            .map(|i| {
                let ((w, h), (x, y)) = self.geometry(i);
                InNode {
                    id: self.nodes[i].id.clone(),
                    parent: self.nodes[i].parent,
                    x,
                    y,
                    w,
                    h,
                    padding: if self.nodes[i].kind == CyKind::Group {
                        self.cfg.padding
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        let edges: Vec<InEdge> = self
            .edges
            .iter()
            .map(|e| {
                let same = self.nodes[e.source].parent == self.nodes[e.target].parent;
                InEdge {
                    source: e.source,
                    target: e.target,
                    ideal_length: if same {
                        1.5 * self.cfg.icon_size
                    } else {
                        0.5 * self.cfg.icon_size
                    },
                    elasticity: if same { 0.45 } else { 0.001 },
                }
            })
            .collect();
        let rects = fcose::layout(&nodes, &edges, constraints, rng);
        if rects.iter().all(Option::is_none) {
            return;
        }
        let (mut x1, mut y1, mut x2, mut y2) = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for &(x, y, w, h) in rects.iter().flatten() {
            x1 = x1.min(x);
            x2 = x2.max(x + w);
            y1 = y1.min(y);
            y2 = y2.max(y + h);
        }
        let dx = centre.0 - (x2 + x1) / 2.0;
        let dy = centre.1 - (y2 + y1) / 2.0;
        for (i, r) in rects.iter().enumerate() {
            let Some((x, y, w, h)) = *r else { continue };
            if self.is_parent(i) {
                continue;
            }
            // `setCenter(getCenterX() + diff, …)`, then `getCenterX()`
            let left = (x + w / 2.0 + dx) - w / 2.0;
            let top = (y + h / 2.0 + dy) - h / 2.0;
            self.nodes[i].pos = (left + w / 2.0, top + h / 2.0);
        }
    }

    /// The `layoutstop` handler: bend each edge whose ends moved apart on
    /// both axes into a right angle.
    fn bend_edges(&mut self) {
        for k in 0..self.edges.len() {
            let e = &self.edges[k];
            let (_, (sx, sy)) = self.geometry(e.source);
            let (_, (tx, ty)) = self.geometry(e.target);
            if sx == tx || sy == ty {
                continue;
            }
            let s = self.endpoint(e.source, e.source_dir);
            let t = self.endpoint(e.target, e.target_dir);
            let (px, py) = if e.source_dir.is_x() {
                (t.0, s.1)
            } else {
                (s.0, t.1)
            };
            let (w, d) = segment_weights(s, t, px, py);
            self.edges[k].weight = w;
            self.edges[k].distance = d;
        }
    }
}

/// `getSegmentWeights`.
fn segment_weights(s: (f64, f64), t: (f64, f64), px: f64, py: f64) -> (f64, f64) {
    let (sx, sy) = s;
    let (tx, ty) = t;
    let mut d = (py - sy + ((sx - px) * (sy - ty)) / (sx - tx))
        / (1.0 + ((sy - ty) / (sx - tx)).powi(2)).sqrt();
    let mut w = ((py - sy).powi(2) + (px - sx).powi(2) - d.powi(2)).sqrt();
    let dist = ((tx - sx).powi(2) + (ty - sy).powi(2)).sqrt();
    w /= dist;
    let delta1 = (tx - sx) * (py - sy) - (ty - sy) * (px - sx);
    let delta1 = if delta1 >= 0.0 { 1.0 } else { -1.0 };
    let delta2 = (tx - sx) * (px - sx) + (ty - sy) * (py - sy);
    let delta2 = if delta2 >= 0.0 { 1.0 } else { -1.0 };
    d = d.abs() * delta1;
    w *= delta2;
    (w, d)
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// A `createText` label (markdown, wrapped at `width`).
fn text_label(text: &str, width: f64, font: er::Font) -> Label {
    let text = text
        .replace("<br>", "<br/>")
        .replace("<br />", "<br/>")
        .replace("<br/ >", "<br/>");
    er::label_decoded(&text, width, font, |w| {
        crate::parser::state::decode_placeholders(&super::mindmap::unescape_markup(w))
    })
}

pub fn layout(d: &Architecture) -> LaidOutArchitecture {
    let cfg = &d.config;
    let icon = cfg.icon_size;
    let font = cfg.font_size;

    // cytoscape's elements: groups, services, junctions, edges
    let mut cy_nodes: Vec<CyNode> = Vec::new();
    for g in &d.groups {
        cy_nodes.push(CyNode {
            id: g.id.clone(),
            kind: CyKind::Group,
            parent: None,
            label_w: None,
            label_lines: 0,
            pos: (0.0, 0.0),
        });
    }
    let services: Vec<&crate::ir::ArchNode> = d
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, ArchNodeKind::Service { .. }))
        .collect();
    let junctions: Vec<&crate::ir::ArchNode> = d
        .nodes
        .iter()
        .filter(|n| n.kind == ArchNodeKind::Junction)
        .collect();
    for n in services.iter().chain(junctions.iter()) {
        let (label_w, label_lines) = match &n.kind {
            ArchNodeKind::Service { title: Some(t), .. } if !t.is_empty() => {
                let (w, l) = canvas_label(t, font);
                (Some(w), l)
            }
            _ => (None, 0),
        };
        cy_nodes.push(CyNode {
            id: n.id.clone(),
            kind: if n.kind == ArchNodeKind::Junction {
                CyKind::Junction
            } else {
                CyKind::Service
            },
            parent: None,
            label_w,
            label_lines,
            pos: (0.0, 0.0),
        });
    }
    let index_of = |nodes: &[CyNode], id: &str| nodes.iter().position(|n| n.id == id);
    let parents: Vec<Option<String>> = d
        .groups
        .iter()
        .map(|g| g.parent.clone())
        .chain(
            services
                .iter()
                .chain(junctions.iter())
                .map(|n| n.parent.clone()),
        )
        .collect();
    for (i, p) in parents.iter().enumerate() {
        cy_nodes[i].parent = p.as_deref().and_then(|p| index_of(&cy_nodes, p));
    }
    let mut cy_edges: Vec<CyEdge> = Vec::new();
    let mut edge_ids: Vec<String> = Vec::new();
    for (k, e) in d.edges.iter().enumerate() {
        let id = format!("{}-{}", e.lhs, e.rhs);
        if edge_ids.contains(&id) {
            // cytoscape refuses a second element with the same id
            continue;
        }
        let (Some(source), Some(target)) =
            (index_of(&cy_nodes, &e.lhs), index_of(&cy_nodes, &e.rhs))
        else {
            continue;
        };
        edge_ids.push(id);
        let (label_w, label_lines) = match &e.title {
            Some(t) if !t.is_empty() => {
                let (w, l) = canvas_label(t, 16.0);
                (Some(w), l)
            }
            _ => (None, 0),
        };
        cy_edges.push(CyEdge {
            edge: k,
            source,
            target,
            source_dir: e.lhs_dir,
            target_dir: e.rhs_dir,
            segments: e.lhs_dir.is_x() != e.rhs_dir.is_x(),
            weight: 0.0,
            distance: 0.5,
            label_w,
            label_lines,
        });
    }

    let (maps, group_alignments) = data_structures(d);
    let (horizontal, vertical) = alignments(d, &maps, &group_alignments);
    let constraints = Constraints {
        horizontal,
        vertical,
        relative: relative_constraints(&maps, 1.5 * icon),
    };

    let mut cy = Cy {
        nodes: cy_nodes,
        edges: cy_edges,
        cfg,
    };
    let mut rng = V8Random::new(1);
    for _ in 0..random_calls_before_layout(d) {
        rng.next_f64();
    }
    cy.run(&constraints, &mut rng);
    cy.bend_edges();
    cy.run(&constraints, &mut rng);

    draw(d, &cy)
}

/// mermaid's `svgDraw`: the shapes as placed, and the viewBox.
fn draw(d: &Architecture, cy: &Cy) -> LaidOutArchitecture {
    let theme_vars = ThemeVariables::new(&d.theming);
    let label_font = er::Font::from(theme_vars.font());
    let cfg = &d.config;
    let icon = cfg.icon_size;
    let half = icon / 2.0;
    let mut bbox = BBox::default();

    // edges
    let arrow = icon / 6.0;
    let mut edges = Vec::new();
    for ce in &cy.edges {
        let e = &d.edges[ce.edge];
        let [mut start, mid, mut end] = cy.edge_points(ce);
        let shift = cfg.padding + 4.0;
        if e.lhs_group {
            match e.lhs_dir {
                ArchDir::L => start.0 -= shift,
                ArchDir::R => start.0 += shift,
                ArchDir::T => start.1 -= shift,
                ArchDir::B => start.1 += shift + 18.0,
            }
        }
        if e.rhs_group {
            match e.rhs_dir {
                ArchDir::L => end.0 -= shift,
                ArchDir::R => end.0 += shift,
                ArchDir::T => end.1 -= shift,
                ArchDir::B => end.1 += shift + 18.0,
            }
        }
        if !e.lhs_group && cy.nodes[ce.source].kind == CyKind::Junction {
            match e.lhs_dir {
                ArchDir::L => start.0 += half,
                ArchDir::R => start.0 -= half,
                ArchDir::T => start.1 += half,
                ArchDir::B => start.1 -= half,
            }
        }
        if !e.rhs_group && cy.nodes[ce.target].kind == CyKind::Junction {
            match e.rhs_dir {
                ArchDir::L => end.0 += half,
                ArchDir::R => end.0 -= half,
                ArchDir::T => end.1 += half,
                ArchDir::B => end.1 -= half,
            }
        }
        for p in [start, mid, end] {
            bbox.add(p.0, p.1);
        }
        let mut arrows = Vec::new();
        for (into, dir, p) in [(e.lhs_into, e.lhs_dir, start), (e.rhs_into, e.rhs_dir, end)] {
            if !into {
                continue;
            }
            let x = if dir.is_x() {
                arrow_shift(dir, p.0, arrow)
            } else {
                p.0 - arrow / 2.0
            };
            let y = if !dir.is_x() {
                arrow_shift(dir, p.1, arrow)
            } else {
                p.1 - arrow / 2.0
            };
            for (px, py) in arrow_points(dir, arrow) {
                bbox.add(x + px, y + py);
            }
            arrows.push(ArchArrow { dir, at: (x, y) });
        }
        let label = e.title.as_ref().filter(|t| !t.is_empty()).map(|t| {
            let xy = e.lhs_dir.is_x() != e.rhs_dir.is_x();
            let width = if xy {
                (start.0 - end.0).abs() / 2.0
            } else if e.lhs_dir.is_x() {
                (start.0 - end.0).abs()
            } else {
                (start.1 - end.1).abs() / 1.5
            };
            let label = text_label(t, width, label_font);
            let rows = text_rows_box(&label, label_font);
            if xy {
                xy_label(label, label_font, e.lhs_dir, e.rhs_dir, mid, &mut bbox)
            } else if e.lhs_dir.is_x() {
                if let Some((l, t, r, b)) = rows {
                    bbox.add(mid.0 + l, mid.1 + t);
                    bbox.add(mid.0 + r, mid.1 + b);
                }
                ArchEdgeLabel {
                    label,
                    transform: format!("translate({}, {})", num(mid.0), num(mid.1)),
                    baseline: "middle",
                }
            } else {
                if let Some((l, t, r, b)) = rows {
                    // rotate(-90): (x, y) → (y, -x)
                    bbox.add(mid.0 + t, mid.1 - r);
                    bbox.add(mid.0 + b, mid.1 - l);
                }
                ArchEdgeLabel {
                    label,
                    transform: format!("translate({}, {}) rotate(-90)", num(mid.0), num(mid.1)),
                    baseline: "middle",
                }
            }
        });
        edges.push(ArchEdgeBox {
            source: e.lhs.clone(),
            target: e.rhs.clone(),
            start,
            mid,
            end,
            arrows,
            label,
        });
    }

    // services and junctions
    let mut services = Vec::new();
    let mut junctions = Vec::new();
    for (i, n) in cy.nodes.iter().enumerate() {
        let at = cy.geometry(i).1;
        match n.kind {
            CyKind::Service => {
                let node = d.nodes.iter().find(|x| x.id == n.id).unwrap();
                let ArchNodeKind::Service {
                    icon: ic,
                    icon_text,
                    title,
                } = &node.kind
                else {
                    unreachable!()
                };
                bbox.add(at.0, at.1);
                bbox.add(at.0 + icon, at.1 + icon);
                let label = title.as_ref().filter(|t| !t.is_empty()).map(|t| {
                    let label = text_label(t, icon * 1.5, label_font);
                    if let Some((l, tp, r, b)) = text_rows_box(&label, label_font) {
                        bbox.add(at.0 + half + l, at.1 + icon + tp);
                        bbox.add(at.0 + half + r, at.1 + icon + b);
                    }
                    label
                });
                let icon = match (ic, icon_text) {
                    (Some(name), _) => ServiceIcon::Named(name.clone()),
                    (None, Some(t)) => ServiceIcon::Text(t.clone()),
                    (None, None) => ServiceIcon::None,
                };
                services.push(ArchServiceBox {
                    id: n.id.clone(),
                    at,
                    icon,
                    label,
                });
            }
            CyKind::Junction => {
                bbox.add(at.0, at.1);
                bbox.add(at.0 + icon, at.1 + icon);
                junctions.push(ArchJunctionBox {
                    id: n.id.clone(),
                    at,
                });
            }
            CyKind::Group => {}
        }
    }

    // groups
    let mut groups = Vec::new();
    let group_icon = cfg.padding * 0.75;
    for (i, n) in cy.nodes.iter().enumerate() {
        if n.kind != CyKind::Group {
            continue;
        }
        let g = d.groups.iter().find(|g| g.id == n.id).unwrap();
        let ((w, h), (x, y)) = cy.geometry(i);
        // `node.boundingBox()`: the body, 1px larger all round
        let (x1, y1) = (x - w / 2.0 - 1.0, y - h / 2.0 - 1.0);
        let (bw, bh) = (w + 2.0, h + 2.0);
        let rect = (x1 + half, y1 + half, bw, bh);
        bbox.add(rect.0, rect.1);
        bbox.add(rect.0 + bw, rect.1 + bh);
        let (mut sx, mut sy) = (x1, y1);
        let icon_at = g.icon.as_ref().map(|name| {
            let at = (sx + half + 1.0, sy + half + 1.0);
            bbox.add(at.0, at.1);
            bbox.add(at.0 + group_icon, at.1 + group_icon);
            sx += group_icon;
            sy += cfg.font_size / 2.0 - 1.0 - 2.0;
            (name.clone(), at)
        });
        let label = g.title.as_ref().filter(|t| !t.is_empty()).map(|t| {
            let label = text_label(t, bw, label_font);
            let at = (sx + half + 4.0, sy + half + 2.0);
            if let Some((l, r)) = label_x_extent(&label) {
                let (top, bottom) = rows_extent(&label, label_font, false);
                bbox.add(at.0 + l, at.1 + top);
                bbox.add(at.0 + r, at.1 + bottom);
            }
            (label, at)
        });
        groups.push(ArchGroupBox {
            id: n.id.clone(),
            rect,
            icon: icon_at,
            label,
        });
    }

    let view_box = match bbox.get() {
        Some((x, y, w, h)) => {
            let p = cfg.padding;
            (x - p, y - p, w + 2.0 * p, h + 2.0 * p)
        }
        // an empty `getBBox`
        None => (
            -cfg.padding,
            -cfg.padding,
            2.0 * cfg.padding,
            2.0 * cfg.padding,
        ),
    };
    LaidOutArchitecture {
        theme_vars,
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        config: cfg.clone(),
        services,
        junctions,
        edges,
        groups,
        view_box,
    }
}

/// `ArchitectureDirectionArrowShift`.
fn arrow_shift(dir: ArchDir, orig: f64, size: f64) -> f64 {
    match dir {
        ArchDir::L | ArchDir::T => orig - size + 2.0,
        ArchDir::R | ArchDir::B => orig - 2.0,
    }
}

/// `ArchitectureDirectionArrow`'s points.
pub fn arrow_points(dir: ArchDir, s: f64) -> [(f64, f64); 3] {
    match dir {
        ArchDir::L => [(s, s / 2.0), (0.0, s), (0.0, 0.0)],
        ArchDir::R => [(0.0, s / 2.0), (s, 0.0), (s, s)],
        ArchDir::T => [(0.0, 0.0), (s, 0.0), (s / 2.0, s)],
        ArchDir::B => [(s / 2.0, 0.0), (s, s), (0.0, s)],
    }
}

/// The horizontal extent of a start-anchored label's rows, relative to its
/// x.
fn label_x_extent(label: &Label) -> Option<(f64, f64)> {
    if label.lines.iter().all(Vec::is_empty) {
        return None;
    }
    Some((label.left, label.left + label.width))
}

/// The top and bottom of a label's rows, relative to its y, with the default
/// (alphabetic) or the `middle` baseline.
fn rows_extent(label: &Label, font: er::Font, middle: bool) -> (f64, f64) {
    let rows = label.lines.len().max(1) as f64;
    let (ascent, descent) = font.face().ascent_descent();
    let shift = match middle {
        true => font.face().x_height() / 2.0,
        false => 0.0,
    };
    // The rows' baselines are at 1em, 2.1em, …
    let last = font.size + (rows - 1.0) * 1.1 * font.size;
    (font.size - (ascent - shift), last + descent + shift)
}

/// The box of a `createText` label drawn with `dominant-baseline: middle`
/// and `text-anchor: middle`, relative to its translation:
/// `(left, top, right, bottom)`.
fn text_rows_box(label: &Label, font: er::Font) -> Option<(f64, f64, f64, f64)> {
    if label.lines.iter().all(Vec::is_empty) {
        return None;
    }
    let (top, bottom) = rows_extent(label, font, true);
    let (l, r) = er::centered_extent(label, font);
    Some((l, top, r, bottom))
}

/// The label of an edge that bends, rotated 45° along it. mermaid measures
/// the text with `getBoundingClientRect` before and after rotating it.
fn xy_label(
    label: Label,
    font: er::Font,
    a: ArchDir,
    b: ArchDir,
    mid: (f64, f64),
    bbox: &mut BBox,
) -> ArchEdgeLabel {
    let (fx, fy) = match (a, b) {
        (ArchDir::L, ArchDir::T) | (ArchDir::T, ArchDir::L) => (1.0, 1.0),
        (ArchDir::B, ArchDir::L) | (ArchDir::L, ArchDir::B) => (1.0, -1.0),
        (ArchDir::B, ArchDir::R) | (ArchDir::R, ArchDir::B) => (-1.0, -1.0),
        _ => (-1.0, 1.0),
    };
    let angle: f64 = -fx * fy * 45.0;
    // the unrotated box, with the default (alphabetic) baseline
    let (l, r) = er::centered_extent(&label, font);
    let (t, btm) = rows_extent(&label, font, false);
    // getBoundingClientRect before the rotation is taken with the middle
    // baseline
    let (top, bottom) = rows_extent(&label, font, true);
    let orig_h = bottom - top;
    let rad = angle.to_radians();
    let (c, s) = (rad.cos(), rad.sin());
    let corners = [(l, t), (r, t), (l, btm), (r, btm)];
    let rot = |(x, y): (f64, f64), oy: f64| (x * c - (y - oy) * s, x * s + (y - oy) * c + oy);
    let (mut minx, mut maxx, mut miny, mut maxy) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for p in corners {
        let (x, y) = rot(p, 0.0);
        minx = minx.min(x);
        maxx = maxx.max(x);
        miny = miny.min(y);
        maxy = maxy.max(y);
    }
    let (new_w, new_h) = (maxx - minx, maxy - miny);
    let tx = mid.0 + fx * new_w / 2.0;
    let ty = mid.1 - orig_h / 2.0 + fy * new_h / 2.0;
    for p in corners {
        let (x, y) = rot(p, orig_h / 2.0);
        bbox.add(tx + x, ty + y);
    }
    let transform = format!(
        "\n                translate({}, {})\n                translate({}, {})\n                rotate({}, 0, {})\n              ",
        num(mid.0),
        num(mid.1 - orig_h / 2.0),
        num(fx * new_w / 2.0),
        num(fy * new_h / 2.0),
        num(angle),
        num(orig_h / 2.0),
    );
    ArchEdgeLabel {
        label,
        transform,
        baseline: "auto",
    }
}

fn num(v: f64) -> String {
    crate::layout::xychart::js_num(v)
}

/// A running `getBBox`, in single precision as Chromium reports it.
#[derive(Debug, Default)]
struct BBox {
    b: Option<Bb>,
}

impl BBox {
    fn add(&mut self, x: f64, y: f64) {
        if x.is_finite() && y.is_finite() {
            self.b = union(self.b, (x, y, x, y));
        }
    }
    fn get(&self) -> Option<Bb> {
        self.b.map(|(x1, y1, x2, y2)| {
            let f = |v: f64| v as f32 as f64;
            (f(x1), f(y1), f(f(x2) - f(x1)), f(f(y2) - f(y1)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay(src: &str) -> LaidOutArchitecture {
        match crate::parser::parse(src).unwrap() {
            crate::ir::Diagram::Architecture(a) => layout(&a),
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_lone_service_sits_where_two_recentring_runs_put_it() {
        let l = lay("architecture-beta\n service a(server)[A]\n");
        let (x, y) = l.services[0].at;
        assert!(x.abs() < 1e-9, "{x}");
        assert!((y - 18.0).abs() < 1e-9, "{y}");
    }

    #[test]
    fn key_order_puts_array_indices_first() {
        let mut o: JsObj<i32> = JsObj::new();
        o.set("b", 1);
        o.set("-1", 2);
        o.set("2", 3);
        o.set("0", 4);
        let keys: Vec<&str> = o.entries().iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["0", "2", "b", "-1"]);
    }
}
