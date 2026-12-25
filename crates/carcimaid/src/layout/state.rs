//! State-diagram layout.
//!
//! mermaid renders state diagrams through its unified (dagre-wrapper)
//! renderer, like class diagrams: states become nodes, composite states and
//! their concurrency regions clusters, and transitions edges. Before laying
//! out, mermaid-graphlib's `adjustClustersAndEdges` decides which clusters are
//! laid out on their own ("extracted") and re-points edges that name a
//! cluster at one of its states; that is replayed here, then the diagram is
//! handed to the shared dagre layout as a [`Flowchart`] graph, and finally the
//! edge routes are clipped to their end shapes the way `insertEdge` does.

use std::collections::HashMap;

use crate::ir::{
    Direction, Edge, EdgeStyle, Flowchart, Node, NodeShape, StateDiagram, StateShape, Subgraph,
};
use crate::layout::class::{namespace_key, replay_extraction, MiniGraph, TEXT_HEIGHT};
use crate::layout::{LaidOutFlowchart, Member};

/// Extra height of each further text line (1.1em at 16px).
pub const LINE_STEP: f64 = 17.6;
/// Width mermaid's labels wrap at.
pub const WRAP: f64 = 200.0;
/// Width of the end state's sketched circle (its `getBBox`).
pub const END_WIDTH: f64 = 14.013293216114318;
/// Padding of state boxes (`padding: 8`).
pub const STATE_PADDING: f64 = 8.0;

/// A laid-out state diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutState {
    /// Node, edge and cluster geometry (node / cluster ids are state ids).
    pub chart: LaidOutFlowchart,
    /// The parsed diagram.
    pub diagram: StateDiagram,
    /// State id → index in `diagram.nodes`.
    pub index: HashMap<String, usize>,
    /// Each node's position in mermaid's DOM insertion order within its
    /// scope (clusters keyed by [`namespace_key`]).
    pub dom_rank: HashMap<String, usize>,
    /// Each node's / extracted cluster's position in its scope graph's
    /// `nodes()`, which is also where it enters the DOM.
    pub graph_rank: HashMap<String, usize>,
    /// Whether each layout edge's route (by its `index`) was cut at a
    /// cluster it was re-pointed from (mermaid's `fromCluster` /
    /// `toCluster`), which moves its label off dagre's spot.
    pub cut_at_cluster: Vec<bool>,
    /// Whether each of `diagram.edges` ends in an arrowhead.
    pub edge_marker: Vec<bool>,
    /// Layout edge index → `diagram.edges` index.
    pub edge_of: Vec<usize>,
    /// Each edge's final route (indexed like `chart.edges`), already clipped,
    /// and whether mermaid moves its label off dagre's spot.
    pub routes: Vec<Vec<(f64, f64)>>,
    /// The layout direction of the scope each node is drawn in.
    pub node_dir: HashMap<String, Direction>,
}

/// The text mermaid draws for a label: it runs labels through `marked`, whose
/// escape tokens (`\\`, `\*`: a backslash before ASCII punctuation) the
/// line builder skips, so both characters vanish.
pub fn markdown_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(|n| n.is_ascii_punctuation()) {
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// Wrapped label lines and the label's (width, height).
pub fn text_box(text: &str) -> (Vec<Vec<String>>, f64, f64) {
    let lines = crate::text::wrap_label_advance(&markdown_text(text), WRAP, 16.0);
    let w = crate::text::rows_width(&lines, 16.0);
    let last = lines.last().map(|l| l.join(" ")).unwrap_or_default();
    let h = TEXT_HEIGHT
        + (lines.len().max(1) as f64 - 1.0) * LINE_STEP
        + crate::text::descent_overflow(&last, 16.0);
    (lines, w, h)
}

/// An edge label's text box: its rows are centred (`text-anchor="middle"`).
pub fn edge_label_box(text: &str) -> (f64, f64) {
    let (lines, _, h) = text_box(text);
    (crate::text::centered_rows_width(&lines, 16.0), h)
}

/// The geometry of a `rectWithTitle` state, relative to its centre.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleBox {
    pub title: Vec<Vec<String>>,
    pub descr: Vec<Vec<String>>,
    /// The outer rect `(x, y, w, h)`.
    pub rect: (f64, f64, f64, f64),
    /// The divider line's y.
    pub divider_y: f64,
    /// The label group's translation.
    pub label: (f64, f64),
    /// The title and description texts' translations.
    pub title_at: (f64, f64),
    pub descr_at: (f64, f64),
    /// The description's measured first row (`width` / `height` attributes).
    pub descr_size: (f64, f64),
}

/// A `createLabel` label's lines and (width, height): plain text (no
/// markdown), never wrapped, broken at newlines, `<br>`s and literal `\n`s.
fn plain_box(text: &str) -> (Vec<Vec<String>>, f64, f64) {
    let lines = crate::text::wrap_label_advance(&text.replace("\\n", "\n"), f64::INFINITY, 16.0);
    let w = crate::text::rows_width(&lines, 16.0);
    let last = lines.last().map(|l| l.join(" ")).unwrap_or_default();
    let h = TEXT_HEIGHT
        + (lines.len().max(1) as f64 - 1.0) * LINE_STEP
        + crate::text::descent_overflow(&last, 16.0);
    (lines, w, h)
}

/// mermaid's `rectWithTitle` arithmetic.
pub fn title_box(title: &str, description: &[String]) -> TitleBox {
    let (tl, tw, th) = plain_box(title);
    let text = description.join("<br/>");
    let (dl, dw, dh) = plain_box(&text);
    // The description is measured by its first row's bounding box.
    let dw1 = dl
        .first()
        .map(|l| crate::text::line_width(l, 16.0))
        .unwrap_or(0.0);
    let half = STATE_PADDING / 2.0;
    let descr_at = (
        if dw1 > tw { 0.0 } else { (tw - dw1) / 2.0 },
        th + half + 5.0,
    );
    let title_at = (if dw1 < tw { 0.0 } else { -(tw - dw1) / 2.0 }, 0.0);
    let right = (title_at.0 + tw).max(descr_at.0 + dw);
    let left = title_at.0.min(descr_at.0);
    let bw = right - left;
    let bh = descr_at.1 + dh;
    TitleBox {
        title: tl,
        descr: dl,
        rect: (
            -bw / 2.0 - half,
            -bh / 2.0 - half,
            bw + STATE_PADDING,
            bh + STATE_PADDING,
        ),
        divider_y: -bh / 2.0 - half + th + half,
        label: (-bw / 2.0, -bh / 2.0 - half + 3.0),
        title_at,
        descr_at,
        descr_size: (dw1, TEXT_HEIGHT),
    }
}

/// The size a leaf node takes in the layout.
fn node_size(n: &crate::ir::StateNode, dir: Direction) -> (f64, f64) {
    match n.shape {
        StateShape::Start => (14.0, 14.0),
        // mermaid sizes the end state by its rough.js circle's bounding box:
        // the sketched outline overshoots the 14px circle a little on the
        // right where the stroke closes.
        StateShape::End => (END_WIDTH, 14.0),
        StateShape::ForkJoin => {
            // 70×10 (10×70 across), grown by half the state padding.
            let (w, h) = if matches!(dir, Direction::LeftRight) {
                (10.0, 70.0)
            } else {
                (70.0, 10.0)
            };
            (w + STATE_PADDING / 2.0, h + STATE_PADDING / 2.0)
        }
        StateShape::Choice => (28.0, 28.0),
        StateShape::LoopPoint => (0.1, 0.1),
        StateShape::RectWithTitle => {
            let b = title_box(&n.label, &n.description);
            (b.rect.2, b.rect.3)
        }
        StateShape::Note => {
            let (_, w, h) = text_box(&n.label);
            (w + n.padding * 2.0, h + n.padding * 2.0)
        }
        _ => {
            let (_, w, h) = text_box(&n.label);
            (w + n.padding * 2.0, h + n.padding * 2.0)
        }
    }
}

/// mermaid-graphlib's view of the diagram's graph, enough to replay
/// `adjustClustersAndEdges`.
struct Graph<'a> {
    d: &'a StateDiagram,
    children: HashMap<&'a str, Vec<&'a str>>,
    parent: HashMap<&'a str, &'a str>,
    /// Edges as (id, v, w), in graphlib order.
    edges: Vec<(String, String, String)>,
}

impl<'a> Graph<'a> {
    fn children(&self, v: &str) -> &[&'a str] {
        self.children.get(v).map(Vec::as_slice).unwrap_or(&[])
    }

    /// `findCommonEdges(graph, id1, id2)`.
    fn common_edges(&self, id1: &str, id2: &str) -> usize {
        let e1: Vec<(&str, &str)> = self
            .edges
            .iter()
            .filter(|(_, v, w)| v == id1 || w == id1)
            .map(|(_, v, w)| {
                (
                    if v == id1 { id2 } else { v.as_str() },
                    if w == id1 { id1 } else { w.as_str() },
                )
            })
            .collect();
        let e2: Vec<(&str, &str)> = self
            .edges
            .iter()
            .filter(|(_, v, w)| v == id2 || w == id2)
            .map(|(_, v, w)| (v.as_str(), w.as_str()))
            .collect();
        e1.iter().filter(|a| e2.contains(a)).count()
    }

    /// `findNonClusterChild`.
    fn non_cluster_child(&self, id: &'a str, cluster: &str) -> Option<&'a str> {
        let children = self.children(id);
        if children.is_empty() {
            return Some(id);
        }
        let mut reserve = None;
        for &child in children {
            let found = self.non_cluster_child(child, cluster);
            if let Some(f) = found {
                if self.common_edges(cluster, f) > 0 {
                    reserve = Some(f);
                } else {
                    return Some(f);
                }
            }
        }
        reserve
    }

    fn descendants(&self, id: &str, out: &mut Vec<&'a str>) {
        for &c in self.children(id) {
            out.push(c);
            self.descendants(c, out);
        }
    }
}

/// An edge after `adjustClustersAndEdges`: (diagram edge index, v, w,
/// from-cluster, to-cluster).
type AdjEdge = (usize, String, String, Option<String>, Option<String>);

/// What `adjustClustersAndEdges` decides.
struct Adjusted {
    /// The clusters (nodes with children), in graph order.
    clusters: Vec<String>,
    /// Whether each cluster is laid out on its own.
    extracted: Vec<bool>,
    /// The edges in their final graphlib order: (diagram edge index, v, w,
    /// from-cluster, to-cluster).
    edges: Vec<AdjEdge>,
}

fn adjust(
    d: &StateDiagram,
    preset: &HashMap<String, (Option<String>, Option<String>)>,
) -> Adjusted {
    let mut g = Graph {
        d,
        children: HashMap::new(),
        parent: HashMap::new(),
        edges: Vec::new(),
    };
    for n in &d.nodes {
        if let Some(p) = &n.parent {
            g.parent.insert(n.id.as_str(), p.as_str());
            g.children
                .entry(p.as_str())
                .or_default()
                .push(n.id.as_str());
        }
    }
    for e in &d.edges {
        if e.start != e.end {
            g.edges.push((e.id.clone(), e.start.clone(), e.end.clone()));
        }
    }
    let clusters: Vec<&str> =
        g.d.nodes
            .iter()
            .map(|n| n.id.as_str())
            .filter(|id| !g.children(id).is_empty())
            .collect();
    let mut descendants: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut anchor: HashMap<&str, Option<&str>> = HashMap::new();
    for &c in &clusters {
        let mut out = Vec::new();
        g.descendants(c, &mut out);
        descendants.insert(c, out);
        anchor.insert(c, g.non_cluster_child(c, c));
    }
    let mut external: HashMap<&str, bool> = clusters.iter().map(|&c| (c, false)).collect();
    for &c in &clusters {
        let desc = &descendants[c];
        for (_, v, w) in &g.edges {
            let d1 = desc.iter().any(|x| x == v);
            let d2 = desc.iter().any(|x| x == w);
            if d1 != d2 {
                external.insert(c, true);
            }
        }
    }
    for &c in &clusters {
        let Some(child) = anchor[c] else { continue };
        if let Some(&p) = g.parent.get(child) {
            if p != c && external.get(p) == Some(&false) {
                anchor.insert(c, Some(p));
            }
        }
    }
    // Edges touching a cluster are re-pointed at its anchor (when it has
    // external connections) and moved to the end of the edge list.
    let index_of: HashMap<&str, usize> = d
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    let mut edges: Vec<AdjEdge> = g
        .edges
        .iter()
        .map(|(id, v, w)| {
            let (fc, tc) = preset.get(id).cloned().unwrap_or_default();
            (index_of[id.as_str()], v.clone(), w.clone(), fc, tc)
        })
        .collect();
    let snapshot = edges.clone();
    for e in snapshot {
        let (v0, w0) = (e.1.clone(), e.2.clone());
        if !external.contains_key(v0.as_str()) && !external.contains_key(w0.as_str()) {
            continue;
        }
        let anchor_of = |id: &str| -> String {
            match external.get(id) {
                Some(true) => anchor.get(id).copied().flatten().unwrap_or(id).to_string(),
                _ => id.to_string(),
            }
        };
        let v = anchor_of(&v0);
        let w = anchor_of(&w0);
        let pos = edges.iter().position(|x| x.0 == e.0).unwrap();
        let mut moved = edges.remove(pos);
        if v != v0 {
            if let Some(&p) = g.parent.get(v.as_str()) {
                external.insert(p, true);
            }
            moved.3 = Some(v0.clone());
        }
        if w != w0 {
            if let Some(&p) = g.parent.get(w.as_str()) {
                external.insert(p, true);
            }
            moved.4 = Some(w0.clone());
        }
        moved.1 = v;
        moved.2 = w;
        edges.push(moved);
    }
    Adjusted {
        extracted: clusters.iter().map(|c| !external[c]).collect(),
        clusters: clusters.iter().map(|c| c.to_string()).collect(),
        edges,
    }
}

/// Split each self-transition the way mermaid's dagre wrapper does: two
/// invisible waypoints `<s>---<s>---1` / `---2` (siblings of the state) and
/// three edges through them, `<s>-cyclic-special-1`, `-mid` (carrying the
/// label) and `-2` (carrying the arrowhead). On a composite state the first
/// and last are cut at its box. Returns the diagram, whether each edge draws
/// an arrowhead, and the cluster cuts mermaid presets.
#[allow(clippy::type_complexity)]
fn split_self_loops(
    d0: &StateDiagram,
) -> (
    StateDiagram,
    Vec<bool>,
    HashMap<String, (Option<String>, Option<String>)>,
) {
    let mut d = d0.clone();
    d.edges.clear();
    let mut marker = Vec::new();
    let mut preset = HashMap::new();
    for e in &d0.edges {
        if e.start != e.end {
            marker.push(!e.note);
            d.edges.push(e.clone());
            continue;
        }
        let s = &e.start;
        let Some(node) = d0.nodes.iter().find(|n| &n.id == s) else {
            continue;
        };
        let group = d0.nodes.iter().any(|n| n.parent.as_deref() == Some(s));
        let point = |k: u8| format!("{s}---{s}---{k}");
        for k in [1, 2] {
            let id = point(k);
            if !d.nodes.iter().any(|n| n.id == id) {
                d.nodes.push(crate::ir::StateNode {
                    id: id.clone(),
                    shape: StateShape::LoopPoint,
                    dom_id: id,
                    parent: node.parent.clone(),
                    ..Default::default()
                });
            }
        }
        let edge = |id: String, a: String, b: String, label: String| crate::ir::StateEdge {
            id,
            start: a,
            end: b,
            label,
            note: e.note,
        };
        let first = format!("{s}-cyclic-special-1");
        let last = format!("{s}-cyclic-special-2");
        d.edges
            .push(edge(first.clone(), s.clone(), point(1), String::new()));
        d.edges.push(edge(
            format!("{s}-cyclic-special-mid"),
            point(1),
            point(2),
            e.label.clone(),
        ));
        d.edges
            .push(edge(last.clone(), point(2), s.clone(), String::new()));
        marker.extend([false, false, !e.note]);
        if group {
            preset.insert(first, (Some(s.clone()), None));
            preset.insert(last, (None, Some(s.clone())));
        }
    }
    (d, marker, preset)
}

/// Lay out a state diagram.
pub fn layout(d0: &StateDiagram) -> LaidOutState {
    let (d, edge_marker, preset) = split_self_loops(d0);
    let d = &d;
    let index: HashMap<String, usize> = d
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.clone(), i))
        .collect();
    let adj = adjust(d, &preset);
    let sg_of: HashMap<&str, usize> = adj
        .clusters
        .iter()
        .enumerate()
        .map(|(i, c)| (c.as_str(), i))
        .collect();
    let parent_sg = |id: &str| -> Option<usize> {
        let p = d.nodes[*index.get(id)?].parent.as_deref()?;
        sg_of.get(p).copied()
    };
    let subgraphs: Vec<Subgraph> = adj
        .clusters
        .iter()
        .map(|c| {
            let n = &d.nodes[index[c]];
            Subgraph {
                id: c.clone(),
                // Only a composite state shows its label as a title.
                title: if n.shape == StateShape::Group {
                    n.label.clone()
                } else {
                    String::new()
                },
                markdown: false,
                parent: parent_sg(c),
                direction: Some(n.dir.unwrap_or_default()),
                classes: Vec::new(),
                styles: Vec::new(),
            }
        })
        .collect();

    // Leaf nodes, then a reference node for every cluster an edge names.
    let mut nodes: Vec<Node> = Vec::new();
    let mut node_at: HashMap<String, usize> = HashMap::new();
    let node = |id: &str, sg: Option<usize>, sref: Option<usize>| Node {
        id: id.to_string(),
        label: String::new(),
        markdown: false,
        shape: NodeShape::Rectangle,
        subgraph: sg,
        classes: Vec::new(),
        styles: Vec::new(),
        subgraph_ref: sref,
        click: Default::default(),
    };
    for n in &d.nodes {
        if sg_of.contains_key(n.id.as_str()) {
            continue;
        }
        node_at.insert(n.id.clone(), nodes.len());
        nodes.push(node(&n.id, parent_sg(&n.id), None));
    }
    let mut edges = Vec::new();
    let mut edge_of = Vec::new();
    let mut cut: Vec<(Option<String>, Option<String>)> = Vec::new();
    let mut endpoint = |id: &str, nodes: &mut Vec<Node>| -> usize {
        if let Some(&i) = node_at.get(id) {
            return i;
        }
        let s = sg_of[id];
        node_at.insert(id.to_string(), nodes.len());
        nodes.push(node(id, subgraphs[s].parent, Some(s)));
        nodes.len() - 1
    };
    for (i, v, w, fc, tc) in &adj.edges {
        let from = endpoint(v, &mut nodes);
        let to = endpoint(w, &mut nodes);
        let e = &d.edges[*i];
        edges.push(Edge {
            from,
            to,
            label: (!e.label.is_empty()).then(|| e.label.clone()),
            markdown: false,
            style: EdgeStyle::Solid,
            arrow_start: crate::ir::ArrowType::None,
            arrow_end: crate::ir::ArrowType::None,
            link_style: Vec::new(),
            min_len: 1,
        });
        edge_of.push(*i);
        cut.push((fc.clone(), tc.clone()));
    }

    let chart = Flowchart {
        direction: d.direction,
        look: d.look,
        theme: d.theme,
        nodes,
        edges,
        subgraphs,
        title: d.title.clone(),
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        node_spacing: d.node_spacing,
        rank_spacing: d.rank_spacing,
        ..Default::default()
    };

    // Replay the extraction over mermaid's graph (graph order, cluster keys).
    let key = |id: &str| -> String {
        if sg_of.contains_key(id) {
            namespace_key(id)
        } else {
            id.to_string()
        }
    };
    let mut g = MiniGraph::default();
    g.dir = d.direction;
    for n in &d.nodes {
        g.set_node(&key(&n.id));
        if let Some(p) = &n.parent {
            g.set_parent(&key(&n.id), &key(p));
        }
    }
    for (_, v, w, _, _) in &adj.edges {
        g.set_edge(&key(v), &key(w));
    }
    let own_dir = |s: usize| chart.subgraphs[s].direction.unwrap_or_default();
    let replay = replay_extraction(g, &chart, &adj.extracted, Some(&own_dir));

    // The direction of the scope each node is laid out in.
    let ext = &adj.extracted;
    let scope_dir = |sg: Option<usize>| -> Direction {
        let mut cur = sg;
        while let Some(s) = cur {
            if ext[s] {
                return chart.subgraphs[s].direction.unwrap_or_default();
            }
            cur = chart.subgraphs[s].parent;
        }
        d.direction
    };
    let mut node_dir = HashMap::new();
    let sizes: Vec<(f64, f64)> = chart
        .nodes
        .iter()
        .map(|n| match index.get(&n.id) {
            Some(&i) if n.subgraph_ref.is_none() => {
                let dir = scope_dir(n.subgraph);
                node_dir.insert(n.id.clone(), dir);
                node_size(&d.nodes[i], dir)
            }
            _ => (0.0, 0.0),
        })
        .collect();
    let label_size = |l: &str, _: bool| {
        let (w, h) = edge_label_box(l);
        (w + 4.0, h + 4.0)
    };
    let title_width = |s: usize| {
        let t = &chart.subgraphs[s].title;
        if t.is_empty() {
            0.0
        } else {
            text_box(t).1 + STATE_PADDING
        }
    };
    // An extracted composite state takes its rendered group's bounding box:
    // a title's text box starts 1px above the outer rect (the label sits 2px
    // above it and its ink box 1px below that), so the node is 1px taller and
    // the rect sits half a pixel above the node's centre.
    let titled = |s: usize| !chart.subgraphs[s].title.is_empty();
    let extracted_size =
        |s: usize, w: f64, h: f64| (w.max(title_width(s)), h + if titled(s) { 1.0 } else { 0.0 });
    let extracted_shift = |s: usize| (0.0, if titled(s) { -0.5 } else { 0.0 });
    let rank_of = |m: Member| -> usize {
        let k = match m {
            Member::Node(n) => key(&chart.nodes[n].id),
            Member::Sub(s) => namespace_key(&chart.subgraphs[s].id),
        };
        replay.graph_rank.get(&k).copied().unwrap_or(usize::MAX)
    };
    let mut laid = super::layout_flowchart_sized(
        &chart,
        &sizes,
        &super::SizedLayout {
            label_size: &label_size,
            extracted_shift: &extracted_shift,
            extracted_size: &extracted_size,
            lead_nodes: 0,
            extracted: Some(ext),
            order: Some(&rank_of),
            sketched_cluster: None,
        },
    );

    // A composite state is at least as wide as its title plus padding.
    for c in &mut laid.clusters {
        let need = title_width(c.sg_index);
        if c.width <= need {
            c.width = need;
        }
        if let Some(&r) = replay.rank.get(&namespace_key(&c.id)) {
            c.order = r;
        }
    }

    // Final edge routes: ends moved onto the node shapes, or cut at the
    // cluster an edge was re-pointed from.
    let cluster_box = |id: &str| {
        laid.clusters
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.cx, c.cy, c.width, c.height))
    };
    let shape_of = |pi: usize| {
        let n = &laid.nodes[pi];
        index.get(&n.id).map(|&i| d.nodes[i].shape)
    };
    let mut routes = Vec::with_capacity(laid.edges.len());
    let cut_at_cluster: Vec<bool> = cut
        .iter()
        .map(|(f, t)| f.is_some() || t.is_some())
        .collect();
    for e in &laid.edges {
        let pts = &e.points;
        let mut out = pts.clone();
        if pts.len() >= 3 && !e.from_cluster && !e.to_cluster {
            let inner = &pts[1..pts.len() - 1];
            let a = &laid.nodes[e.from];
            let b = &laid.nodes[e.to];
            out = Vec::with_capacity(inner.len() + 2);
            out.push(intersect(a, shape_of(e.from), inner[0]));
            out.extend_from_slice(inner);
            out.push(intersect(b, shape_of(e.to), inner[inner.len() - 1]));
        }
        let (fc, tc) = &cut[e.index];
        if let Some(c) = tc.as_deref().and_then(cluster_box) {
            out = cut_path(pts, c);
        }
        if let Some(c) = fc.as_deref().and_then(cluster_box) {
            let mut rev = out.clone();
            rev.reverse();
            out = cut_path(&rev, c);
            out.reverse();
        }
        routes.push(out);
    }

    // mermaid's viewBox is the bbox of everything drawn: nodes, clusters
    // (titles included), routes and edge labels.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut add = |a: f64, b: f64, c: f64, e: f64| {
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(c);
        y1 = y1.max(e);
    };
    for n in &laid.nodes {
        add(
            n.cx - n.width / 2.0,
            n.cy - n.height / 2.0,
            n.cx + n.width / 2.0,
            n.cy + n.height / 2.0,
        );
    }
    for c in &laid.clusters {
        add(
            c.cx - c.width / 2.0,
            c.cy - c.height / 2.0,
            c.cx + c.width / 2.0,
            c.cy + c.height / 2.0,
        );
    }
    for r in &routes {
        for &(x, y) in r {
            add(x, y, x, y);
        }
    }
    for e in &laid.edges {
        if let (Some(l), Some((x, y))) = (&e.label, e.dagre_label_pos) {
            let (w, h) = label_size(l, true);
            add(x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0);
        }
    }
    if x0 <= x1 {
        let m = super::MARGIN;
        laid.origin_x = x0 - m;
        laid.origin_y = y0 - m;
        laid.width = x1 - x0 + 2.0 * m;
        laid.height = y1 - y0 + 2.0 * m;
    }

    LaidOutState {
        chart: laid,
        diagram: d.clone(),
        index,
        edge_marker,
        cut_at_cluster,
        dom_rank: replay.rank,
        graph_rank: replay.graph_rank,
        edge_of,
        routes,
        node_dir,
    }
}

/// Where the line from a node's centre toward `p` leaves its shape.
fn intersect(n: &super::PlacedNode, shape: Option<StateShape>, p: (f64, f64)) -> (f64, f64) {
    match shape {
        Some(StateShape::Start) | Some(StateShape::End) => {
            intersect_ellipse((n.cx, n.cy), n.width / 2.0, n.width / 2.0, p)
        }
        Some(StateShape::Choice) => {
            let s = 28.0;
            let pts = [
                (0.0, s / 2.0),
                (s / 2.0, 0.0),
                (0.0, -s / 2.0),
                (-s / 2.0, 0.0),
            ];
            intersect_polygon((n.cx, n.cy), n.width, n.height, &pts, p)
        }
        _ => intersect_rect((n.cx, n.cy), n.width, n.height, p),
    }
}

/// mermaid `intersect.rect`.
pub(crate) fn intersect_rect(c: (f64, f64), w: f64, h: f64, p: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let (mut w, mut h) = (w / 2.0, h / 2.0);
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
    (c.0 + sx, c.1 + sy)
}

/// mermaid `intersectEllipse`.
pub(crate) fn intersect_ellipse(c: (f64, f64), rx: f64, ry: f64, p: (f64, f64)) -> (f64, f64) {
    let (px, py) = (c.0 - p.0, c.1 - p.1);
    let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
    if det == 0.0 {
        return c;
    }
    let mut dx = (rx * ry * px / det).abs();
    if p.0 < c.0 {
        dx = -dx;
    }
    let mut dy = (rx * ry * py / det).abs();
    if p.1 < c.1 {
        dy = -dy;
    }
    (c.0 + dx, c.1 + dy)
}

/// mermaid `intersectPolygon`.
pub(crate) fn intersect_polygon(
    c: (f64, f64),
    w: f64,
    h: f64,
    poly: &[(f64, f64)],
    p: (f64, f64),
) -> (f64, f64) {
    let min_x = poly.iter().map(|q| q.0).fold(f64::INFINITY, f64::min);
    let min_y = poly.iter().map(|q| q.1).fold(f64::INFINITY, f64::min);
    let left = c.0 - w / 2.0 - min_x;
    let top = c.1 - h / 2.0 - min_y;
    let mut hits = Vec::new();
    for i in 0..poly.len() {
        let p1 = poly[i];
        let p2 = poly[(i + 1) % poly.len()];
        if let Some(h) = intersect_line(c, p, (left + p1.0, top + p1.1), (left + p2.0, top + p2.1))
        {
            hits.push(h);
        }
    }
    if hits.is_empty() {
        return c;
    }
    let dist = |q: &(f64, f64)| ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt();
    hits.sort_by(|a, b| {
        dist(a)
            .partial_cmp(&dist(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits[0]
}

/// mermaid `intersectLine`.
fn intersect_line(
    p1: (f64, f64),
    p2: (f64, f64),
    q1: (f64, f64),
    q2: (f64, f64),
) -> Option<(f64, f64)> {
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    if r3 != 0.0 && r4 != 0.0 && r3 * r4 > 0.0 {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    let eps = 1e-6;
    if r1.abs() < eps && r2.abs() < eps && r1 * r2 > 0.0 {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    let offset = (denom / 2.0).abs();
    let num = b1 * c2 - b2 * c1;
    let x = if num < 0.0 {
        (num - offset) / denom
    } else {
        (num + offset) / denom
    };
    let num = a2 * c1 - a1 * c2;
    let y = if num < 0.0 {
        (num - offset) / denom
    } else {
        (num + offset) / denom
    };
    Some((x, y))
}

/// mermaid `cutPathAtIntersect`: the route up to where it enters the
/// cluster box `(cx, cy, w, h)`.
fn cut_path(points: &[(f64, f64)], b: (f64, f64, f64, f64)) -> Vec<(f64, f64)> {
    let (cx, cy, w, h) = b;
    let outside = |p: (f64, f64)| (p.0 - cx).abs() >= w / 2.0 || (p.1 - cy).abs() >= h / 2.0;
    let mut out: Vec<(f64, f64)> = Vec::new();
    let Some(&first) = points.first() else {
        return out;
    };
    let mut last_out = first;
    let mut inside = false;
    for &p in points {
        if !outside(p) && !inside {
            let q = intersection(b, last_out, p);
            if !out.iter().any(|e| e.0 == q.0 && e.1 == q.1) {
                out.push(q);
            }
            inside = true;
        } else {
            last_out = p;
            if !inside {
                out.push(p);
            }
        }
    }
    out
}

/// mermaid's `intersection` (edges.js): where the segment from `outside`
/// to `inside` crosses the box.
fn intersection(b: (f64, f64, f64, f64), o: (f64, f64), i: (f64, f64)) -> (f64, f64) {
    let (x, y, w, h) = (b.0, b.1, b.2 / 2.0, b.3 / 2.0);
    let q_ = (o.1 - i.1).abs();
    let r_ = (o.0 - i.0).abs();
    if (y - o.1).abs() * w > (x - o.0).abs() * h {
        let q = if i.1 < o.1 { o.1 - h - y } else { y - h - o.1 };
        let r = r_ * q / q_;
        let mut res = (
            if i.0 < o.0 { i.0 + r } else { i.0 - r_ + r },
            if i.1 < o.1 {
                i.1 + q_ - q
            } else {
                i.1 - q_ + q
            },
        );
        if r == 0.0 {
            res = o;
        }
        if r_ == 0.0 {
            res.0 = o.0;
        }
        if q_ == 0.0 {
            res.1 = o.1;
        }
        res
    } else {
        let r = if i.0 < o.0 { o.0 - w - x } else { x - w - o.0 };
        let q = q_ * r / r_;
        let mut res = (
            if i.0 < o.0 {
                i.0 + r_ - r
            } else {
                i.0 - r_ + r
            },
            if i.1 < o.1 { i.1 + q } else { i.1 - q },
        );
        if r == 0.0 {
            res = o;
        }
        if r_ == 0.0 {
            res.0 = o.0;
        }
        if q_ == 0.0 {
            res.1 = o.1;
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::markdown_text;

    #[test]
    fn markdown_escapes_vanish() {
        assert_eq!(markdown_text(r"using \\nshould"), "using nshould");
        assert_eq!(markdown_text(r"a \na"), r"a \na");
        assert_eq!(markdown_text(r"\*x"), "x");
    }
}
