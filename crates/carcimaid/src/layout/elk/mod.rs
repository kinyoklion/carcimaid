//! ELK layout for flowcharts (`layout: elk`).
//!
//! mermaid's `@mermaid-js/layout-elk` hands the flowchart to ELK's *layered*
//! algorithm as a compound graph: subgraphs are ELK nodes with children
//! (`hierarchyHandling: INCLUDE_CHILDREN`), every edge carries a centred inline
//! label, and the result is post-processed by mermaid (edge endpoints are cut
//! at the node shapes, corners are rounded). This module reproduces that:
//!
//! - [`layered`] is a from-scratch Rust implementation of the ELK layered
//!   algorithm for one flat graph.
//! - This module drives it over the subgraph hierarchy bottom-up: each
//!   subgraph is laid out first, then placed in its parent as a fixed-size
//!   node whose border carries a port for every edge crossing it (inside the
//!   subgraph, that edge ends at an *external port* dummy, as in ELK).
//! - Finally the per-level edge pieces are stitched together and mermaid's
//!   `cutter2` endpoint clipping is applied.
//!
//! The parameters (spacing base values 40/30, padding 12, …) are those mermaid
//! 11 passes to ELK; see `ATTRIBUTION.md`.

pub mod layered;

use std::collections::HashMap;

use crate::text::Font;

use super::{LaidOutFlowchart, PlacedCluster, PlacedNode};
use crate::ir::{ArrowType, Direction, Flowchart, LayoutEngine};
use layered::{CycleBreaking, FixedPort, InEdge, InNode, NodeKind, Side, Spacing};

/// `spacing.baseValue` mermaid sets on the root graph.
const ROOT_BASE: f64 = 40.0;
/// `spacing.baseValue` mermaid sets on every subgraph.
const SUBGRAPH_BASE: f64 = 30.0;
/// ELK's default graph padding.
const PADDING: f64 = 12.0;
/// Space ELK reserves between a subgraph title and its content
/// (`spacing.labelNode`).
const TITLE_GAP: f64 = 5.0;
/// How far outside a subgraph border ELK puts the port of an edge crossing it.
const EXT_PORT_OFFSET: f64 = 7.5;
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

/// A polyline.
type Points = Vec<(f64, f64)>;

/// One level of the hierarchy, laid out; all coordinates are absolute
/// (final orientation) relative to the level's own box.
#[derive(Default)]
struct Level {
    w: f64,
    h: f64,
    nodes: Vec<(usize, f64, f64)>,
    clusters: Vec<(usize, f64, f64, f64, f64)>,
    /// `(edge, ordering key, points)` — the pieces of each edge.
    pieces: Vec<(usize, i64, Points)>,
    /// Label top-left per edge.
    labels: Vec<(usize, (f64, f64))>,
    /// Where each boundary-crossing edge meets this level's border.
    ports: HashMap<usize, (f64, f64)>,
}

struct Ctx<'a> {
    chart: &'a Flowchart,
    sizes: &'a [(f64, f64)],
    /// Containers of each edge's source/target, innermost first, root = None.
    src_chain: Vec<Vec<Option<usize>>>,
    tgt_chain: Vec<Vec<Option<usize>>>,
    /// The graph each edge belongs to (lowest common container).
    lca: Vec<Option<usize>>,
    dirs: Vec<Direction>,
    font: Font,
}

fn chain_from(chart: &Flowchart, mut cur: Option<usize>) -> Vec<Option<usize>> {
    let mut v = vec![cur];
    while let Some(s) = cur {
        cur = chart.subgraphs[s].parent;
        v.push(cur);
    }
    v
}

/// The item an edge endpoint attaches to, and the container it sits in.
fn endpoint(chart: &Flowchart, n: usize) -> (Item, Option<usize>) {
    match chart.nodes[n].subgraph_ref {
        Some(s) => (Item::Cluster(s), chart.subgraphs[s].parent),
        None => (Item::Node(n), chart.nodes[n].subgraph),
    }
}

impl<'a> Ctx<'a> {
    fn new(chart: &'a Flowchart, sizes: &'a [(f64, f64)], font: Font) -> Ctx<'a> {
        let mut src_chain = Vec::new();
        let mut tgt_chain = Vec::new();
        let mut lca = Vec::new();
        for e in &chart.edges {
            let s = chain_from(chart, endpoint(chart, e.from).1);
            let t = chain_from(chart, endpoint(chart, e.to).1);
            lca.push(*s.iter().find(|x| t.contains(x)).unwrap_or(&None));
            src_chain.push(s);
            tgt_chain.push(t);
        }
        // A subgraph keeps its own `direction` only when no edge crosses its
        // border; otherwise it is laid out in its parent's direction.
        let crossing: Vec<bool> = (0..chart.subgraphs.len())
            .map(|s| {
                (0..chart.edges.len())
                    .any(|i| src_chain[i].contains(&Some(s)) != tgt_chain[i].contains(&Some(s)))
            })
            .collect();
        let mut dirs = vec![chart.direction; chart.subgraphs.len()];
        // Parents are defined before their children, so one pass suffices.
        for s in 0..chart.subgraphs.len() {
            let parent = chart.subgraphs[s]
                .parent
                .map(|p| dirs[p])
                .unwrap_or(chart.direction);
            dirs[s] = match chart.subgraphs[s].direction {
                Some(d) if !crossing[s] => d,
                _ => parent,
            };
        }
        Ctx {
            chart,
            sizes,
            src_chain,
            tgt_chain,
            lca,
            dirs,
            font,
        }
    }

    fn dir(&self, g: Option<usize>) -> Direction {
        g.map(|s| self.dirs[s]).unwrap_or(self.chart.direction)
    }

    /// The item representing endpoint `n` of edge `e` inside graph `g`.
    fn rep(&self, n: usize, g: Option<usize>, chain: &[Option<usize>]) -> Item {
        let (item, own) = endpoint(self.chart, n);
        if own == g {
            return item;
        }
        let at = chain.iter().position(|&c| c == g).unwrap();
        Item::Cluster(chain[at - 1].unwrap())
    }

    /// Lay out graph `g` (the root when `None`) and, recursively, its
    /// subgraphs.
    fn level(&self, g: Option<usize>) -> Level {
        let chart = self.chart;
        let dir = self.dir(g);
        let horizontal = matches!(dir, Direction::LeftRight | Direction::RightLeft);
        let to_int = |w: f64, h: f64| if horizontal { (w, h) } else { (h, w) };

        // Children first.
        let mut subs: HashMap<usize, Level> = HashMap::new();
        for (s, sub) in chart.subgraphs.iter().enumerate() {
            if sub.parent == g {
                subs.insert(s, self.level(Some(s)));
            }
        }

        // Nodes in mermaid's model order, then external-port dummies.
        let items = items_of(chart, g);
        let index_of: HashMap<Item, usize> =
            items.iter().enumerate().map(|(i, &t)| (t, i)).collect();
        let mut nodes: Vec<InNode> = items
            .iter()
            .map(|&it| {
                let (w, h) = match it {
                    Item::Node(n) => self.sizes[n],
                    Item::Cluster(s) => (subs[&s].w, subs[&s].h),
                };
                let (w, h) = to_int(w, h);
                InNode {
                    w,
                    h,
                    kind: NodeKind::Normal,
                    ports: Vec::new(),
                }
            })
            .collect();

        // A fixed port on a child cluster where edge `e` crosses its border.
        let cluster_port = |nodes: &mut Vec<InNode>, s: usize, e: usize, side: Side| -> usize {
            let sub = &subs[&s];
            let (px, py) = sub.ports[&e];
            let (_, pos) = abs_to_int(dir, (px, py), (sub.w, sub.h));
            let ports = &mut nodes[index_of[&Item::Cluster(s)]].ports;
            ports.push(FixedPort {
                side,
                pos,
                offset: EXT_PORT_OFFSET,
            });
            ports.len() - 1
        };

        let mut edges: Vec<InEdge> = Vec::new();
        let mut edge_meta: Vec<(usize, i64)> = Vec::new();
        let mut ext_nodes: Vec<(usize, usize)> = Vec::new(); // (in-node, edge)
        for (i, e) in chart.edges.iter().enumerate() {
            let (cs, ct) = (&self.src_chain[i], &self.tgt_chain[i]);
            let lca = self.lca[i];
            let si = cs.iter().position(|&c| c == g);
            let ti = ct.iter().position(|&c| c == g);
            let li = cs.iter().position(|&c| c == lca).unwrap();
            let lti = ct.iter().position(|&c| c == lca).unwrap();
            // Which piece of edge i (if any) lives in this graph.
            let (src, tgt, key) = if g == lca {
                (Some(cs), Some(ct), 0)
            } else if let Some(k) = si.filter(|&k| k < li) {
                (Some(cs), None, k as i64 - 1000)
            } else if let Some(k) = ti.filter(|&k| k < lti) {
                (None, Some(ct), 1000 - k as i64)
            } else {
                continue;
            };
            let mut end = |nodes: &mut Vec<InNode>,
                           n: Option<(usize, &Vec<Option<usize>>)>,
                           west: bool| match n {
                Some((n, chain)) => match self.rep(n, g, chain) {
                    Item::Cluster(s) if endpoint(chart, n).0 != Item::Cluster(s) => {
                        let side = if west { Side::East } else { Side::West };
                        (
                            index_of[&Item::Cluster(s)],
                            Some(cluster_port(nodes, s, i, side)),
                        )
                    }
                    it => (index_of[&it], None),
                },
                None => {
                    nodes.push(InNode {
                        w: 0.0,
                        h: 0.0,
                        kind: if west {
                            NodeKind::ExternalWest
                        } else {
                            NodeKind::ExternalEast
                        },
                        ports: Vec::new(),
                    });
                    ext_nodes.push((nodes.len() - 1, i));
                    (nodes.len() - 1, None)
                }
            };
            let (s_node, s_port) = end(&mut nodes, src.map(|c| (e.from, c)), true);
            let (t_node, t_port) = end(&mut nodes, tgt.map(|c| (e.to, c)), false);
            let label = (key == 0)
                .then(|| e.label.as_deref().filter(|l| !l.is_empty()))
                .flatten()
                .map(|l| {
                    let (w, h) = super::edge_label_size(l, e.markdown, self.font);
                    to_int(w, h)
                });
            edges.push(InEdge {
                src: s_node,
                tgt: t_node,
                src_port: s_port,
                tgt_port: t_port,
                label,
            });
            edge_meta.push((i, key));
        }

        let input = layered::Input {
            nodes,
            edges,
            spacing: Spacing::from_base(if g.is_none() {
                ROOT_BASE
            } else {
                SUBGRAPH_BASE
            }),
            merge_edges: g.is_none() && chart.elk.merge_edges,
            cycle_breaking: match chart.elk.cycle_breaking {
                crate::ir::ElkCycleBreaking::Greedy => CycleBreaking::Greedy,
                crate::ir::ElkCycleBreaking::ModelOrder => CycleBreaking::ModelOrder,
            },
        };
        let out = layered::layout(&input);

        // Padding (absolute sides) mapped onto the internal frame.
        let top = match g {
            Some(s) => {
                let sg = &chart.subgraphs[s];
                if sg.title.is_empty() {
                    PADDING
                } else {
                    PADDING + title_height(sg, self.font) + TITLE_GAP
                }
            }
            None => PADDING,
        };
        let (pl, pr, pt, pb) = match dir {
            Direction::LeftRight => (PADDING, PADDING, top, PADDING),
            Direction::RightLeft => (PADDING, PADDING, top, PADDING),
            Direction::TopBottom => (top, PADDING, PADDING, PADDING),
            Direction::BottomTop => (PADDING, top, PADDING, PADDING),
        };
        let bw = out.width + pl + pr;
        let bh = out.height + pt + pb;
        let box_int = (bw, bh);
        let (aw, ah) = if horizontal { (bw, bh) } else { (bh, bw) };
        let conv = |p: (f64, f64)| int_to_abs(dir, (p.0 + pl, p.1 + pt), box_int);
        // A node box (internal top-left + internal size) -> absolute top-left.
        let conv_box = |x: f64, y: f64, w: f64, h: f64| {
            let (a, b) = conv((x, y));
            let (c, d) = conv((x + w, y + h));
            (a.min(c), b.min(d))
        };

        let mut lv = Level {
            w: aw,
            h: ah,
            ..Level::default()
        };
        if let Some(s) = g {
            lv.clusters.push((s, 0.0, 0.0, aw, ah));
        }
        for (k, &it) in items.iter().enumerate() {
            let (x, y) = out.nodes[k];
            let (iw, ih) = (input.nodes[k].w, input.nodes[k].h);
            let (ax, ay) = conv_box(x, y, iw, ih);
            match it {
                Item::Node(n) => lv.nodes.push((n, ax, ay)),
                Item::Cluster(s) => {
                    let sub = subs.remove(&s).unwrap();
                    lv.nodes
                        .extend(sub.nodes.iter().map(|&(n, x, y)| (n, x + ax, y + ay)));
                    lv.clusters.extend(
                        sub.clusters
                            .iter()
                            .map(|&(c, x, y, w, h)| (c, x + ax, y + ay, w, h)),
                    );
                    lv.pieces
                        .extend(sub.pieces.into_iter().map(|(e, key, pts)| {
                            (
                                e,
                                key,
                                pts.into_iter().map(|(x, y)| (x + ax, y + ay)).collect(),
                            )
                        }));
                    lv.labels.extend(
                        sub.labels
                            .into_iter()
                            .map(|(e, (x, y))| (e, (x + ax, y + ay))),
                    );
                }
            }
        }
        // External ports sit just outside this graph's border.
        let mut ext_pos: HashMap<usize, (f64, f64)> = HashMap::new();
        for &(k, e) in &ext_nodes {
            let iy = out.nodes[k].1 + pt;
            let ix = match input.nodes[k].kind {
                NodeKind::ExternalWest => -EXT_PORT_OFFSET,
                _ => bw + EXT_PORT_OFFSET,
            };
            let p = int_to_abs(dir, (ix, iy), box_int);
            ext_pos.insert(k, p);
            lv.ports.insert(e, p);
        }
        for (j, route) in out.edges.iter().enumerate() {
            let (e, key) = edge_meta[j];
            let mut pts: Vec<(f64, f64)> = route.points.iter().map(|&p| conv(p)).collect();
            let ie = &input.edges[j];
            if let (Some(p), Some(first)) = (ext_pos.get(&ie.src), pts.first_mut()) {
                *first = *p;
            }
            if let (Some(p), Some(last)) = (ext_pos.get(&ie.tgt), pts.last_mut()) {
                *last = *p;
            }
            lv.pieces.push((e, key, pts));
            if let (Some((lx, ly)), Some((lw, lh))) = (route.label, ie.label) {
                // The label's internal box -> absolute top-left.
                lv.labels.push((e, conv_box(lx, ly, lw, lh)));
            }
        }
        lv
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

/// Internal (left-to-right) point inside a box of internal size `bx` to the
/// absolute orientation of `dir`.
fn int_to_abs(dir: Direction, (x, y): (f64, f64), (bw, _bh): (f64, f64)) -> (f64, f64) {
    match dir {
        Direction::LeftRight => (x, y),
        Direction::RightLeft => (bw - x, y),
        Direction::TopBottom => (y, x),
        Direction::BottomTop => (y, bw - x),
    }
}

/// Inverse of [`int_to_abs`] for a box of *absolute* size `(aw, ah)`.
fn abs_to_int(dir: Direction, (x, y): (f64, f64), (aw, ah): (f64, f64)) -> (f64, f64) {
    match dir {
        Direction::LeftRight => (x, y),
        Direction::RightLeft => (aw - x, y),
        Direction::TopBottom => (y, x),
        Direction::BottomTop => (ah - y, x),
    }
}

/// Lay out a flowchart with ELK.
pub(super) fn layout_flowchart(chart: &Flowchart) -> LaidOutFlowchart {
    let theme_vars = super::theme_vars(chart);
    let font = theme_vars.font();
    let nominal = super::node_sizes(chart, font);
    let sketches = super::sketch_nodes(chart, &nominal, font);
    let sizes: Vec<(f64, f64)> = match &sketches {
        Some(sketches) => sketches.iter().map(|s| s.size).collect(),
        None => nominal.clone(),
    };
    let ctx = Ctx::new(chart, &sizes, font);
    let root = ctx.level(None);

    let mut dfs = Vec::new();
    dfs_nodes(chart, None, &mut dfs);
    let mut dfs_rank = vec![0; chart.nodes.len()];
    for (k, &n) in dfs.iter().enumerate() {
        dfs_rank[n] = k;
    }
    let mut placed = root.nodes.clone();
    placed.sort_by_key(|&(n, ..)| dfs_rank[n]);
    let mut node_at = vec![usize::MAX; chart.nodes.len()];
    let nodes: Vec<PlacedNode> = placed
        .iter()
        .enumerate()
        .map(|(k, &(i, x, y))| {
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
    let clusters: Vec<PlacedCluster> = root
        .clusters
        .iter()
        .map(|&(s, x, y, w, h)| {
            cluster_box.insert(s, (x, y, w, h));
            // mermaid widens the drawn rect (about its ELK centre) to fit the title.
            let drawn = w.max(title_width(&chart.subgraphs[s], font) + super::CLUSTER_PADDING);
            let mut c =
                super::placed_cluster(chart, s, x + w / 2.0, y + h / 2.0, drawn, h, order[s]);
            c.font = font;
            c.extracted = false;
            c.home = None;
            c
        })
        .collect();

    // Stitch each edge's pieces (innermost source level → … → innermost
    // target level) into one route.
    let mut pieces: Vec<Vec<(i64, Points)>> = vec![Vec::new(); chart.edges.len()];
    for (e, key, pts) in root.pieces {
        pieces[e].push((key, pts));
    }
    let labels: HashMap<usize, (f64, f64)> = root.labels.into_iter().collect();
    let mut edges = Vec::with_capacity(chart.edges.len());
    for (i, e) in chart.edges.iter().enumerate() {
        let mut ps = std::mem::take(&mut pieces[i]);
        ps.sort_by_key(|(k, _)| *k);
        let mut route: Vec<(f64, f64)> = Vec::new();
        for (_, pts) in ps {
            for p in pts {
                if route.last().is_none_or(|q| !same(*q, p)) {
                    route.push(p);
                }
            }
        }
        if route.len() < 2 {
            continue;
        }
        let bounds = |n: usize| -> Shape {
            match endpoint(chart, n).0 {
                Item::Node(n) => Shape::Node(&nodes[node_at[n]]),
                Item::Cluster(s) => {
                    let (x, y, w, h) = cluster_box[&s];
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
        let label_pos = match (&e.label, labels.get(&i)) {
            (Some(l), Some(&(lx, ly))) if !l.is_empty() => {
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
        let from = match endpoint(chart, e.from).0 {
            Item::Node(n) => node_at[n],
            Item::Cluster(_) => 0,
        };
        let to = match endpoint(chart, e.to).0 {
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
        bb.add(c.cx - c.width / 2.0, c.cy - c.height / 2.0);
        bb.add(c.cx + c.width / 2.0, c.cy + c.height / 2.0);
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
        look: chart.look,
        theme: chart.theme,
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
            // mermaid intersects the diamond as drawn in its own box (the
            // half-pixel render offset of the polygon doesn't apply).
            Shape::Node(n) if n.sketch.is_none() && n.shape == crate::ir::NodeShape::Rhombus => {
                let (cx, cy, hw, hh) = (n.cx, n.cy, n.width / 2.0, n.height / 2.0);
                let poly = [(cx, cy - hh), (cx + hw, cy), (cx, cy + hh), (cx - hw, cy)];
                intersect_polygon((cx, cy), p, &poly).unwrap_or((cx, cy))
            }
            Shape::Node(n) => {
                crate::render::clip_to_shape(n, p).unwrap_or_else(|| intersect_rect(self.rect(), p))
            }
            Shape::Group(r) => intersect_rect(*r, p),
        }
    }
}

/// mermaid's `intersectPolygon`: the crossing of the segment centre→`p` with
/// the polygon outline nearest to `p`.
fn intersect_polygon(c: (f64, f64), p: (f64, f64), poly: &[(f64, f64)]) -> Option<(f64, f64)> {
    let mut best: Option<((f64, f64), f64)> = None;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if let Some(q) = intersect_segments(c, p, a, b) {
            let d = (q.0 - p.0).hypot(q.1 - p.1);
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((q, d));
            }
        }
    }
    best.map(|(q, _)| q)
}

/// Intersection of segments p1–p2 and q1–q2 (dagre's `intersectLine`).
fn intersect_segments(
    p1: (f64, f64),
    p2: (f64, f64),
    q1: (f64, f64),
    q2: (f64, f64),
) -> Option<(f64, f64)> {
    let (a1, b1) = (p2.1 - p1.1, p1.0 - p2.0);
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let (r3, r4) = (a1 * q1.0 + b1 * q1.1 + c1, a1 * q2.0 + b1 * q2.1 + c1);
    if r3 != 0.0 && r4 != 0.0 && r3 * r4 > 0.0 {
        return None;
    }
    let (a2, b2) = (q2.1 - q1.1, q1.0 - q2.0);
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let (r1, r2) = (a2 * p1.0 + b2 * p1.1 + c2, a2 * p2.0 + b2 * p2.1 + c2);
    if r1 != 0.0 && r2 != 0.0 && r1 * r2 > 0.0 {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(((b1 * c2 - b2 * c1) / denom, (a2 * c1 - a1 * c2) / denom))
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
    // mermaid's angle uses atan(dy/dx), so the offset direction follows the
    // sign of the cosine (it is effectively undirected along x).
    let shift = |a: (f64, f64), b: (f64, f64), off: f64| {
        let angle = ((b.1 - a.1) / (b.0 - a.0)).atan();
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

#[cfg(test)]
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
