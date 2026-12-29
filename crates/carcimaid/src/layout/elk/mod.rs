//! ELK layout for flowcharts (`layout: elk`).
//!
//! mermaid's `@mermaid-js/layout-elk` hands the flowchart to ELK's *layered*
//! algorithm as a compound graph, and post-processes the result (edge
//! endpoints are cut at the node shapes, corners are rounded). This module
//! does the same around `carcimaid-elk`, a port of that algorithm: it
//! translates the chart, with the options mermaid sets, and applies mermaid's
//! `cutter2` endpoint clipping to the routes. See `ATTRIBUTION.md`.
//!
//! The port is under ELK's licenses (EPL-2.0 OR GPL-3.0-or-later), so it is
//! behind the default `elk` feature. Without it, only the edge drawing here
//! (used for every flowchart) is built, and `layout: elk` falls back to the
//! default layout.

// Most of this module drives the port: without it, only the edge drawing
// is used.
#![cfg_attr(not(feature = "elk"), allow(dead_code, unused_imports))]

#[cfg(feature = "elk")]
use carcimaid_elk as alg;

use std::collections::HashMap;

use crate::text::Font;

use super::{LaidOutFlowchart, PlacedCluster, PlacedNode};
use crate::ir::{
    ArrowType, Direction, ElkCycleBreaking, ElkModelOrder, Flowchart, LayoutEngine, Look,
};

/// `spacing.baseValue` mermaid sets on the root graph.
const ROOT_BASE: f64 = 40.0;
/// mermaid's viewBox padding around the diagram's bounding box.
const VIEW_PADDING: f64 = 8.0;
/// Corner radius of mermaid's `rounded` edge curve.
const CORNER_RADIUS: f64 = 5.0;

/// Something an edge can attach to in a graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Item {
    Node(usize),
    Cluster(usize),
}

/// The item an edge endpoint attaches to.
fn endpoint(chart: &Flowchart, n: usize) -> Item {
    match chart.nodes[n].subgraph_ref {
        Some(s) => Item::Cluster(s),
        None => Item::Node(n),
    }
}

/// How ELK should lay out a subgraph relative to its parent
/// (`elk.hierarchyHandling`). mermaid separates subgraphs that set a
/// `direction`, unless an edge leads in or out of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hierarchy {
    Inherit,
    Separate,
    Include,
}

/// The chart as mermaid describes it to ELK.
#[cfg(feature = "elk")]
struct ElkInput {
    input: alg::Input,
    items: Vec<Item>,
    index: HashMap<Item, usize>,
}

#[cfg(feature = "elk")]
fn elk_input(chart: &Flowchart, sizes: &[(f64, f64)], font: Font) -> ElkInput {
    // Subgraphs come before what they contain, siblings in model order.
    let mut items = vec![];
    let mut nodes: Vec<alg::InNode> = vec![];
    let mut level = vec![(None, None)];
    while !level.is_empty() {
        let mut deeper = vec![];
        for (g, parent) in level {
            for it in items_of(chart, g) {
                let mut node = alg::InNode {
                    parent,
                    ..Default::default()
                };
                match it {
                    Item::Node(n) => node.size = sizes[n],
                    Item::Cluster(s) => {
                        let sg = &chart.subgraphs[s];
                        // mermaid gives ELK neither a title nor any options
                        // for a subgraph with nothing in it, so it has no size.
                        if !items_of(chart, Some(s)).is_empty() {
                            if !sg.title.is_empty() {
                                node.title = Some((title_width(sg, font), title_height(sg, font)));
                            }
                            node.dir = sg.direction.map(elk_direction);
                        }
                        deeper.push((Some(s), Some(nodes.len())));
                    }
                }
                items.push(it);
                nodes.push(node);
            }
        }
        level = deeper;
    }
    let index: HashMap<Item, usize> = items.iter().enumerate().map(|(i, &it)| (it, i)).collect();

    let mut hierarchy: Vec<Hierarchy> = nodes
        .iter()
        .map(|n| {
            if n.dir.is_some() {
                Hierarchy::Separate
            } else {
                Hierarchy::Inherit
            }
        })
        .collect();
    let mut edges = vec![];
    for e in &chart.edges {
        let (source, target) = (
            index[&endpoint(chart, e.from)],
            index[&endpoint(chart, e.to)],
        );
        if nodes[source].parent != nodes[target].parent {
            // Everything up to the common subgraph is laid out together.
            let chain = |n: usize| std::iter::successors(Some(n), |&n| nodes[n].parent);
            let common = chain(source).find(|&s| chain(target).any(|t| t == s));
            for end in [source, target] {
                for n in chain(end) {
                    hierarchy[n] = Hierarchy::Include;
                    if Some(n) == common {
                        break;
                    }
                }
            }
        }
        let label = e.label.as_deref().filter(|l| !l.is_empty());
        let label = label.map(|l| super::edge_label_size(l, e.markdown, font));
        edges.push(alg::InEdge {
            source,
            target,
            label,
        });
    }
    for i in 0..nodes.len() {
        nodes[i].include = match hierarchy[i] {
            Hierarchy::Include => true,
            Hierarchy::Separate => false,
            Hierarchy::Inherit => nodes[i].parent.is_none_or(|p| nodes[p].include),
        };
    }
    let options = alg::Options {
        base: ROOT_BASE,
        cycle_breaking: match chart.elk.cycle_breaking {
            ElkCycleBreaking::Greedy => alg::CycleBreaking::Greedy,
            ElkCycleBreaking::DepthFirst => alg::CycleBreaking::DepthFirst,
            ElkCycleBreaking::ModelOrder => alg::CycleBreaking::ModelOrder,
            ElkCycleBreaking::GreedyModelOrder => alg::CycleBreaking::GreedyModelOrder,
        },
        model_order: match chart.elk.model_order {
            ElkModelOrder::None => alg::ModelOrder::None,
            ElkModelOrder::NodesAndEdges => alg::ModelOrder::NodesAndEdges,
            ElkModelOrder::PreferEdges => alg::ModelOrder::PreferEdges,
            ElkModelOrder::PreferNodes => alg::ModelOrder::PreferNodes,
        },
        force_node_model_order: chart.elk.force_node_model_order,
        merge_edges: chart.elk.merge_edges,
        unnecessary_bends: true,
        vertical: false,
    };
    ElkInput {
        input: alg::Input::new(nodes, edges, options),
        items,
        index,
    }
}

#[cfg(feature = "elk")]
fn elk_direction(d: Direction) -> alg::Direction {
    match d {
        Direction::LeftRight => alg::Direction::Right,
        Direction::RightLeft => alg::Direction::Left,
        Direction::TopBottom => alg::Direction::Down,
        Direction::BottomTop => alg::Direction::Up,
    }
}

/// The children of graph `g` in mermaid's model order: subgraphs (in reverse
/// definition order — mermaid lists them that way), then vertices.
fn items_of(chart: &Flowchart, g: Option<usize>) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for s in (0..chart.subgraphs.len()).rev() {
        if chart.subgraphs[s].parent == g {
            items.push(Item::Cluster(s));
        }
    }
    for (n, node) in chart.nodes.iter().enumerate() {
        if node.subgraph_ref.is_none() && node.subgraph == g {
            items.push(Item::Node(n));
        }
    }
    items
}

/// The order mermaid inserts node elements: depth-first over the hierarchy.
fn dfs_nodes(chart: &Flowchart, g: Option<usize>, out: &mut Vec<usize>) {
    for it in items_of(chart, g) {
        match it {
            Item::Cluster(s) => dfs_nodes(chart, Some(s), out),
            Item::Node(n) => out.push(n),
        }
    }
}

/// The order mermaid draws subgraph rects: level by level, siblings in model
/// order. Returns a rank per subgraph.
fn bfs_clusters(chart: &Flowchart) -> Vec<usize> {
    let mut rank = vec![0; chart.subgraphs.len()];
    let mut next = 0;
    let mut level = vec![None];
    while !level.is_empty() {
        let mut deeper = Vec::new();
        for g in level {
            for it in items_of(chart, g) {
                if let Item::Cluster(s) = it {
                    rank[s] = next;
                    next += 1;
                    deeper.push(Some(s));
                }
            }
        }
        level = deeper;
    }
    rank
}

/// The height mermaid reports to ELK for a subgraph title (`bbox.height - 2`).
fn title_height(sg: &crate::ir::Subgraph, font: Font) -> f64 {
    title_label(sg, font).height.max(font.block_height(1)) - 2.0
}

fn title_width(sg: &crate::ir::Subgraph, font: Font) -> f64 {
    title_label(sg, font).width
}

fn title_label(sg: &crate::ir::Subgraph, font: Font) -> super::er::Label {
    crate::label::label(&sg.title, sg.markdown, crate::label::WRAP, font)
}

/// Lay out a flowchart with ELK.
#[cfg(feature = "elk")]
pub(super) fn layout_flowchart(chart: &Flowchart) -> LaidOutFlowchart {
    let theme_vars = super::theme_vars(chart);
    let font = theme_vars.font();
    let nominal = super::node_sizes(chart, font);
    let sketches = super::sketch_nodes(chart, &nominal, font);
    let sizes: Vec<(f64, f64)> = match &sketches {
        Some(sketches) => sketches.iter().map(|s| s.size).collect(),
        None => nominal.clone(),
    };
    let elk = elk_input(chart, &sizes, font);
    let out = elk.input.layout(elk_direction(chart.direction));
    let laid_out = |it: Item| out.boxes[elk.index[&it]];

    let mut dfs = Vec::new();
    dfs_nodes(chart, None, &mut dfs);
    let mut node_at = vec![usize::MAX; chart.nodes.len()];
    let nodes: Vec<PlacedNode> = dfs
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let alg::V { x, y } = laid_out(Item::Node(i)).0;
            node_at[i] = k;
            let (w, h) = sizes[i];
            let (nw, nh) = nominal[i];
            let mut n = super::placed_node(chart, i, x + w / 2.0, y + h / 2.0, nw, nh, None);
            n.font = font;
            n.sketch = sketches.as_ref().map(|s| s[i]);
            n
        })
        .collect();
    let mut cluster_box: HashMap<usize, (f64, f64, f64, f64)> = HashMap::new();
    let order = bfs_clusters(chart);
    let clusters: Vec<PlacedCluster> = elk
        .items
        .iter()
        .filter_map(|&it| match it {
            Item::Cluster(s) => Some(s),
            Item::Node(_) => None,
        })
        .map(|s| {
            let (alg::V { x, y }, alg::V { x: w, y: h }) = laid_out(Item::Cluster(s));
            cluster_box.insert(s, (x, y, w, h));
            // mermaid widens the drawn rect (about its ELK centre) to fit the title.
            // The title wraps at the box, or at its measured width if wider.
            let inner = w.max(title_width(&chart.subgraphs[s], font));
            let drawn = super::titled_width(chart, s, inner, font);
            let mut c =
                super::placed_cluster(chart, s, x + w / 2.0, y + h / 2.0, drawn, h, order[s]);
            c.title_wrap = super::title_wrap(chart, s, inner);
            c.font = font;
            c
        })
        .collect();

    let mut edges = Vec::with_capacity(chart.edges.len());
    for (i, (e, routed)) in chart.edges.iter().zip(&out.routes).enumerate() {
        let mut route: Vec<(f64, f64)> = routed.points.iter().map(|p| (p.x, p.y)).collect();
        route.dedup_by(|b, a| same(*a, *b));
        if route.len() < 2 {
            continue;
        }
        let bounds = |n: usize| -> Shape {
            match endpoint(chart, n) {
                Item::Node(n) => Shape::Node(&nodes[node_at[n]]),
                Item::Cluster(s) => {
                    let (x, y, w, h) = cluster_box[&s];
                    // Ends are cut at the box as measured, with a wrapped title.
                    let gw = w.max(title_width(&chart.subgraphs[s], font) + super::CLUSTER_PADDING);
                    Shape::Group(Rect {
                        x: x + w / 2.0,
                        y: y + h / 2.0,
                        w: gw,
                        h,
                    })
                }
            }
        };
        let points = cut_endpoints(bounds(e.from), bounds(e.to), route);
        let label_pos = match (&e.label, routed.label) {
            (Some(l), Some(alg::V { x: lx, y: ly })) => {
                let (lw, lh) = super::edge_label_size(l, e.markdown, font);
                let at = (lx + lw / 2.0, ly + lh / 2.0);
                // mermaid moves the label to the path midpoint when the point
                // halfway along the point list doesn't appear in the path data.
                let mid = points[points.len() / 2];
                let d = rounded_path(&marker_offsets(&points, e.arrow_start, e.arrow_end), true);
                Some(if label_coord_in_path(mid, &d) {
                    at
                } else {
                    super::midpoint_by_length(&points)
                })
            }
            _ => None,
        };
        let from = match endpoint(chart, e.from) {
            Item::Node(n) => node_at[n],
            Item::Cluster(_) => 0,
        };
        let to = match endpoint(chart, e.to) {
            Item::Node(n) => node_at[n],
            Item::Cluster(_) => 0,
        };
        let mut pe = super::placed_edge(chart, i, points, label_pos, None);
        pe.from = from;
        pe.to = to;
        edges.push(pe);
    }

    // mermaid's viewBox: the SVG content's bounding box plus 8px.
    let mut bb = BBox::default();
    for n in &nodes {
        // A rhombus polygon is drawn half a pixel right of its box.
        let dx = if n.shape == crate::ir::NodeShape::Rhombus {
            0.5
        } else {
            0.0
        };
        let (w, h) = (n.width / 2.0, n.height / 2.0);
        let (x0, y0, x1, y1) = match n.sketch {
            Some(s) => s.bounds,
            None => (dx - w, -h, dx + w, h),
        };
        bb.add(n.cx + x0, n.cy + y0);
        bb.add(n.cx + x1, n.cy + y1);
        if let Some((x0, y0, x1, y1)) = crate::render::label_bounds(n) {
            bb.add(n.cx + x0, n.cy + y0);
            bb.add(n.cx + x1, n.cy + y1);
        }
    }
    for c in &clusters {
        let (x0, y0, x1, y1) = if chart.theming.look == Look::HandDrawn {
            let palette = theme_vars.palette();
            let centre = (c.cx, c.cy);
            crate::render::sketch::cluster_bounds(
                centre,
                c.width,
                c.height,
                chart.theming.look,
                &palette,
            )
        } else {
            let (w, h) = (c.width / 2.0, c.height / 2.0);
            (c.cx - w, c.cy - h, c.cx + w, c.cy + h)
        };
        // Browsers leave a rect without a height out of the bounding box.
        if c.height > 0.0 || chart.theming.look == Look::HandDrawn {
            bb.add(x0, y0);
            bb.add(x1, y1);
        }
        if let Some((x0, y0, x1, y1)) = crate::render::title_bounds(c) {
            bb.add(x0, y0);
            bb.add(x1, y1);
        }
    }
    let mut any_label = false;
    for e in &edges {
        for &(x, y) in &marker_offsets(&e.points, e.arrow_start, e.arrow_end) {
            bb.add(x, y);
        }
        if let (Some(l), Some((x, y))) = (&e.label, e.label_pos) {
            let (lw, lh) = super::edge_label_size(l, e.markdown, font);
            bb.add(x - lw / 2.0, y - lh / 2.0);
            bb.add(x + lw / 2.0, y + lh / 2.0);
            any_label = true;
        }
    }
    // With no labelled edge, the empty edge-label groups (all at the origin)
    // still count toward the browser's bounding box.
    if !any_label && !edges.is_empty() {
        bb.add(0.0, 0.0);
    }

    LaidOutFlowchart {
        direction: chart.direction,
        origin_x: bb.min_x - VIEW_PADDING,
        origin_y: bb.min_y - VIEW_PADDING,
        width: bb.max_x - bb.min_x + 2.0 * VIEW_PADDING,
        height: bb.max_y - bb.min_y + 2.0 * VIEW_PADDING,
        nodes,
        edges,
        clusters,
        look: chart.theming.look,
        theme_vars,
        title: chart.title.clone(),
        acc_title: chart.acc_title.clone(),
        acc_descr: chart.acc_descr.clone(),
        scope_offsets: vec![(0.0, 0.0); chart.subgraphs.len()],
        member_rank: HashMap::new(),
        engine: LayoutEngine::Elk,
    }
}

struct BBox {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl Default for BBox {
    fn default() -> Self {
        BBox {
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
        }
    }
}

impl BBox {
    fn add(&mut self, x: f64, y: f64) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }
}

fn same(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() <= 1e-6 && (a.1 - b.1).abs() <= 1e-6
}

// ---------------------------------------------------------------------------
// mermaid's post-processing of ELK routes (`layout-elk/src/render.ts`,
// `geometry.ts`): the route is extended to the node centres and then cut where
// it crosses the node outline; subgraph endpoints on the border stay as-is.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

enum Shape<'a> {
    Node(&'a PlacedNode),
    Group(Rect),
}

impl Shape<'_> {
    fn rect(&self) -> Rect {
        match self {
            Shape::Node(n) => {
                let (w, h) = n.layout_size();
                Rect {
                    x: n.cx,
                    y: n.cy,
                    w,
                    h,
                }
            }
            Shape::Group(r) => *r,
        }
    }

    fn is_group(&self) -> bool {
        matches!(self, Shape::Group(_))
    }

    /// mermaid's `node.intersect(point)`: where the line from the centre to
    /// `p` crosses the outline.
    fn intersect(&self, p: (f64, f64)) -> (f64, f64) {
        match self {
            Shape::Node(n) => crate::render::sketch::intersect(n, p),
            Shape::Group(r) => intersect_rect(*r, p),
        }
    }
}

/// dagre/mermaid `intersectRect`.
fn intersect_rect(r: Rect, p: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (p.0 - r.x, p.1 - r.y);
    let (mut w, mut h) = (r.w / 2.0, r.h / 2.0);
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { h * dx / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { w * dy / dx };
    }
    (r.x + sx, r.y + sy)
}

fn outside(r: Rect, p: (f64, f64)) -> bool {
    // mermaid compares exactly; ELK ports sit exactly on the border there,
    // which our `x + w/2 - x` arithmetic can miss by an ulp.
    (p.0 - r.x).abs() >= r.w / 2.0 - 1e-9 || (p.1 - r.y).abs() >= r.h / 2.0 - 1e-9
}

fn on_border(r: Rect, p: (f64, f64)) -> bool {
    let tol = 0.5;
    let (l, rt, t, b) = (
        r.x - r.w / 2.0,
        r.x + r.w / 2.0,
        r.y - r.h / 2.0,
        r.y + r.h / 2.0,
    );
    let in_y = p.1 >= t - tol && p.1 <= b + tol;
    let in_x = p.0 >= l - tol && p.0 <= rt + tol;
    ((p.0 - l).abs() <= tol && in_y)
        || ((p.0 - rt).abs() <= tol && in_y)
        || ((p.1 - t).abs() <= tol && in_x)
        || ((p.1 - b).abs() <= tol && in_x)
}

/// geometry.ts `intersection`: rect border point on the segment inside→outside.
fn intersection(r: Rect, out: (f64, f64), inside: (f64, f64)) -> (f64, f64) {
    let (x, y) = (r.x, r.y);
    let dx = (x - inside.0).abs();
    let w = r.w / 2.0;
    let h = r.h / 2.0;
    let q_ = (out.1 - inside.1).abs();
    let r_ = (out.0 - inside.0).abs();
    if (y - out.1).abs() * w > (x - out.0).abs() * h {
        let q = if inside.1 < out.1 {
            out.1 - h - y
        } else {
            y - h - out.1
        };
        let rr = r_ * q / q_;
        let mut res = (
            if inside.0 < out.0 {
                inside.0 + rr
            } else {
                inside.0 - r_ + rr
            },
            if inside.1 < out.1 {
                inside.1 + q_ - q
            } else {
                inside.1 - q_ + q
            },
        );
        if r_ == 0.0 {
            res.0 = out.0;
        }
        if q_ == 0.0 {
            res.1 = out.1;
        }
        res
    } else {
        let rr = if inside.0 < out.0 {
            out.0 - w - x
        } else {
            x - w - out.0
        };
        let _ = dx;
        let q = q_ * rr / r_;
        let mut res = (
            if inside.0 < out.0 {
                inside.0 + r_ - rr
            } else {
                inside.0 - r_ + rr
            },
            if inside.1 < out.1 {
                inside.1 + q
            } else {
                inside.1 - q
            },
        );
        if r_ == 0.0 {
            res.0 = out.0;
        }
        if q_ == 0.0 {
            res.1 = out.1;
        }
        res
    }
}

/// geometry.ts `computeNodeIntersection`.
fn node_intersection(shape: &Shape, out: (f64, f64), center: (f64, f64)) -> (f64, f64) {
    let r = shape.rect();
    // ensureTrulyOutside: nudge a point sitting on the border 10px outward.
    let (dx, dy) = ((out.0 - r.x).abs(), (out.1 - r.y).abs());
    let out = if (dx - r.w / 2.0).abs() < 1.0 || (dy - r.h / 2.0).abs() < 1.0 {
        let (vx, vy) = (out.0 - r.x, out.1 - r.y);
        let len = (vx * vx + vy * vy).sqrt();
        if len > 0.0 {
            (r.x + vx / len * (len + 10.0), r.y + vy / len * (len + 10.0))
        } else {
            out
        }
    } else {
        out
    };
    let res = shape.intersect(out);
    let wrong_side = (out.0 < r.x && res.0 > r.x) || (out.0 > r.x && res.0 < r.x);
    let dist = ((out.0 - res.0).powi(2) + (out.1 - res.1).powi(2)).sqrt();
    if !wrong_side && dist > 1.0 && res.0.is_finite() && res.1.is_finite() {
        return res;
    }
    // fallbackIntersection
    let vertical = (out.0 - r.x).abs() < 1.0;
    let horizontal = (out.1 - r.y).abs() < 1.0;
    let inside = (
        if vertical {
            out.0
        } else if out.0 < r.x {
            r.x - r.w / 4.0
        } else {
            r.x + r.w / 4.0
        },
        if horizontal { out.1 } else { center.1 },
    );
    intersection(r, out, inside)
}

fn replace_endpoint(points: &mut Vec<(f64, f64)>, start: bool, v: (f64, f64)) {
    if points.is_empty() {
        return;
    }
    let i = if start { 0 } else { points.len() - 1 };
    if (points[i].0 - v.0).abs() < 0.1 && (points[i].1 - v.1).abs() < 0.1 {
        points.remove(i);
    } else {
        points[i] = v;
    }
}

/// mermaid's `cutter2` (and its subgraph-endpoint variant) over an ELK route.
fn cut_endpoints(start: Shape, end: Shape, route: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let (sr, er) = (start.rect(), end.rect());
    let (sc, ec) = ((sr.x, sr.y), (er.x, er.y));
    let mut pts = Vec::with_capacity(route.len() + 2);
    pts.push(sc);
    pts.extend(route.iter().copied());
    pts.push(ec);

    let skip_start = start.is_group() && on_border(sr, route[0]);
    let skip_end = end.is_group() && on_border(er, *route.last().unwrap());
    let mut pts = if skip_start || skip_end {
        if skip_start {
            pts.remove(0);
        }
        if skip_end {
            pts.pop();
        }
        if !skip_start {
            if let Some(&p) = pts.iter().find(|&&p| outside(sr, p)) {
                let v = node_intersection(&start, p, pts[0]);
                replace_endpoint(&mut pts, true, v);
            }
        }
        if !skip_end {
            if let Some(&p) = pts.iter().rev().find(|&&p| outside(er, p)) {
                let c = *pts.last().unwrap();
                let v = node_intersection(&end, p, c);
                replace_endpoint(&mut pts, false, v);
            }
        }
        pts
    } else {
        if let Some(&p) = pts.iter().find(|&&p| outside(sr, p)) {
            let v = node_intersection(&start, p, sc);
            replace_endpoint(&mut pts, true, v);
        }
        let out = pts
            .iter()
            .rev()
            .find(|&&p| outside(er, p))
            .copied()
            .or_else(|| (pts.len() > 1).then(|| pts[pts.len() - 2]));
        if let Some(p) = out {
            let v = node_intersection(&end, p, ec);
            replace_endpoint(&mut pts, false, v);
        }
        if pts.len() > 1 {
            let (a, b) = (pts[pts.len() - 1], pts[pts.len() - 2]);
            if ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() < 2.0 {
                pts.pop();
            }
        }
        pts
    };
    pts.dedup_by(|b, a| (a.0 - b.0).abs() <= 1e-6 && (a.1 - b.1).abs() <= 1e-6);
    if pts.len() < 2 {
        return route;
    }
    pts
}

// ---------------------------------------------------------------------------
// Edge path geometry shared with the renderer.
// ---------------------------------------------------------------------------

/// Marker offset mermaid applies at an arrowhead end (`markerOffsets`).
fn marker_offset(kind: ArrowType) -> f64 {
    match kind {
        ArrowType::Point => 4.0,
        _ => 0.0,
    }
}

/// mermaid's `applyMarkerOffsetsToPoints`: pull each arrowhead end back along
/// its last segment so the marker tip lands on the outline.
pub(crate) fn marker_offsets(
    points: &[(f64, f64)],
    start: ArrowType,
    end: ArrowType,
) -> Vec<(f64, f64)> {
    let mut out = points.to_vec();
    let n = points.len();
    if n < 2 {
        return out;
    }
    let shift = |a: (f64, f64), b: (f64, f64), off: f64| {
        let angle = (b.1 - a.1).atan2(b.0 - a.0);
        (off * angle.cos(), off * angle.sin())
    };
    let so = marker_offset(start);
    if so > 0.0 {
        let (dx, dy) = shift(points[0], points[1], so);
        out[0] = (points[0].0 + dx, points[0].1 + dy);
    }
    let eo = marker_offset(end);
    if eo > 0.0 {
        let (dx, dy) = shift(points[n - 2], points[n - 1], eo);
        out[n - 1] = (points[n - 1].0 - dx, points[n - 1].1 - dy);
    }
    out
}

/// mermaid's `generateRoundedPath`: straight segments with each corner
/// replaced by a quadratic curve. `exact` formats numbers like JavaScript
/// (for mermaid's label check); otherwise they are rounded for output.
pub(crate) fn rounded_path(points: &[(f64, f64)], exact: bool) -> String {
    let f = |v: f64| {
        if exact {
            format!("{v}")
        } else {
            crate::render::num(v)
        }
    };
    let n = points.len();
    if n < 2 {
        return String::new();
    }
    let mut d = String::new();
    for i in 0..n {
        let c = points[i];
        if i == 0 {
            d += &format!("M{},{}", f(c.0), f(c.1));
            continue;
        }
        if i == n - 1 {
            d += &format!("L{},{}", f(c.0), f(c.1));
            continue;
        }
        let (p, q) = (points[i - 1], points[i + 1]);
        let (dx1, dy1, dx2, dy2) = (c.0 - p.0, c.1 - p.1, q.0 - c.0, q.1 - c.1);
        let (l1, l2) = (dx1.hypot(dy1), dx2.hypot(dy2));
        if l1 < 1e-5 || l2 < 1e-5 {
            d += &format!("L{},{}", f(c.0), f(c.1));
            continue;
        }
        let (nx1, ny1, nx2, ny2) = (dx1 / l1, dy1 / l1, dx2 / l2, dy2 / l2);
        let angle = (nx1 * nx2 + ny1 * ny2).clamp(-1.0, 1.0).acos();
        if angle < 1e-5 || (std::f64::consts::PI - angle).abs() < 1e-5 {
            d += &format!("L{},{}", f(c.0), f(c.1));
            continue;
        }
        let cut = (CORNER_RADIUS / (angle / 2.0).sin())
            .min(l1 / 2.0)
            .min(l2 / 2.0);
        let (sx, sy) = (c.0 - nx1 * cut, c.1 - ny1 * cut);
        let (ex, ey) = (c.0 + nx2 * cut, c.1 + ny2 * cut);
        d += &format!(
            "L{},{}Q{},{} {},{}",
            f(sx),
            f(sy),
            f(c.0),
            f(c.1),
            f(ex),
            f(ey)
        );
    }
    d
}

/// mermaid's `isLabelCoordinateInPath`: whether the rounded coordinates of `p`
/// appear (as substrings) in the path data with its decimals rounded.
fn label_coord_in_path(p: (f64, f64), d: &str) -> bool {
    let mut sanitized = String::new();
    let mut num = String::new();
    let flush = |num: &mut String, out: &mut String| {
        if num.contains('.') {
            if let Ok(v) = num.parse::<f64>() {
                out.push_str(&format!("{}", js_round(v)));
            } else {
                out.push_str(num);
            }
        } else {
            out.push_str(num);
        }
        num.clear();
    };
    for ch in d.chars() {
        if ch.is_ascii_digit() || (ch == '.' && !num.is_empty() && !num.contains('.')) {
            num.push(ch);
        } else {
            flush(&mut num, &mut sanitized);
            sanitized.push(ch);
        }
    }
    flush(&mut num, &mut sanitized);
    sanitized.contains(&js_round(p.0).to_string()) || sanitized.contains(&js_round(p.1).to_string())
}

/// JavaScript's `Math.round` (halves round toward +∞).
fn js_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

#[cfg(all(test, feature = "elk"))]
mod tests {
    use crate::layout::{layout, LaidOut, LaidOutFlowchart};
    use crate::parser;

    fn elk(src: &str) -> LaidOutFlowchart {
        match layout(&parser::parse(src).unwrap()).unwrap() {
            LaidOut::Flowchart(f) => f,
            _ => unreachable!("expected a flowchart"),
        }
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5
    }

    #[test]
    fn matches_mermaid_elk_for_a_fork() {
        // Coordinates from mermaid 11.15.0 + @mermaid-js/layout-elk.
        let f = elk("---\nconfig:\n  layout: elk\n---\nflowchart LR\n    A{A} --> B & C\n");
        assert_eq!(f.engine, crate::ir::LayoutEngine::Elk);
        let centre = |i: usize| (f.nodes[i].cx, f.nodes[i].cy);
        assert!(close(centre(0), (42.0, 46.5)), "{:?}", centre(0));
        assert!(close(centre(1), (147.49, 36.5)), "{:?}", centre(1));
        assert!(close(centre(2), (147.59, 125.5)), "{:?}", centre(2));
        // A → C is routed orthogonally through the inter-layer gap at x = 92.
        let pts = &f.edges[1].points;
        assert!(pts.iter().any(|&p| close(p, (92.0, 56.5))), "{pts:?}");
        assert!(pts.iter().any(|&p| close(p, (92.0, 125.5))), "{pts:?}");
    }

    #[test]
    fn flowchart_elk_header_selects_elk() {
        let f = elk("flowchart-elk TD\n    A --> B\n");
        assert_eq!(f.engine, crate::ir::LayoutEngine::Elk);
        assert!(f.nodes[0].cy < f.nodes[1].cy);
    }
}
