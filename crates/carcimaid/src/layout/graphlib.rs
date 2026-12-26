//! mermaid-graphlib's rewriting of a compound graph before it is laid out
//! (`adjustClustersAndEdges`), and the matching `cutPathAtIntersect`.
//!
//! dagre cannot route an edge to a cluster. So mermaid lays a cluster out on
//! its own ("extracts" it, leaving a plain node) if no edge crosses its border,
//! and otherwise re-points the edges that name it at one of the nodes inside,
//! later cutting their routes where they enter its box.

use std::collections::{HashMap, HashSet};

/// `keys` as JavaScript lists an object's: those that read as array indices
/// (`"1"`, `"20"`) first, in numeric order, then the rest as inserted.
pub(crate) fn js_key_order<T: Clone>(keys: &[T], name: impl Fn(&T) -> &str) -> Vec<T> {
    let index = |k: &T| -> Option<u32> {
        let k = name(k);
        let digits = !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit());
        if digits && (k == "0" || !k.starts_with('0')) {
            k.parse::<u32>().ok().filter(|&n| n != u32::MAX)
        } else {
            None
        }
    };
    let mut out = keys.to_vec();
    // (`None` would sort first; a stable sort keeps the rest in order.)
    out.sort_by_key(|k| index(k).map_or((1, 0), |n| (0, n)));
    out
}

/// An edge of the graph being adjusted.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct GraphEdge {
    pub v: String,
    pub w: String,
    /// The clusters the edge is cut at, having been re-pointed from them.
    pub from_cluster: Option<String>,
    pub to_cluster: Option<String>,
}

/// The graph as mermaid-graphlib sees it.
struct Graph<'a> {
    children: HashMap<&'a str, Vec<&'a str>>,
    parent: HashMap<&'a str, &'a str>,
    edges: &'a [GraphEdge],
}

impl<'a> Graph<'a> {
    fn children(&self, v: &str) -> &[&'a str] {
        self.children.get(v).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Whether `findCommonEdges(graph, id1, id2)` finds any.
    fn common_edges(&self, id1: &str, id2: &str) -> bool {
        self.edges
            .iter()
            .filter(|e| e.v == id1 || e.w == id1)
            .map(|e| (if e.v == id1 { id2 } else { &e.v }, e.w.as_str()))
            .any(|(v, w)| {
                self.edges
                    .iter()
                    .any(|e| (e.v == id2 || e.w == id2) && e.v == v && e.w == w)
            })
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
                if self.common_edges(cluster, f) {
                    reserve = Some(f);
                } else {
                    return Some(f);
                }
            }
        }
        reserve
    }

    fn descendants(&self, id: &str, out: &mut HashSet<&'a str>) {
        for &c in self.children(id) {
            out.insert(c);
            self.descendants(c, out);
        }
    }
}

/// What [`adjust`] decides.
pub(crate) struct Adjusted {
    /// The clusters (nodes with children), in graph order.
    pub clusters: Vec<String>,
    /// Whether each cluster is laid out on its own.
    pub extracted: Vec<bool>,
    /// The edges in their final graphlib order, with their index in the input.
    pub edges: Vec<(usize, GraphEdge)>,
}

/// Replay `adjustClustersAndEdges` over `nodes` (each with its parent, which
/// must not form a cycle) and `edges`. Self-loops are left out: mermaid has
/// already split those.
pub(crate) fn adjust(nodes: &[(&str, Option<&str>)], edges: &[GraphEdge]) -> Adjusted {
    let mut g = Graph {
        children: HashMap::new(),
        parent: HashMap::new(),
        edges,
    };
    let nodes = js_key_order(nodes, |n| n.0);
    for &(id, parent) in &nodes {
        if let Some(p) = parent {
            g.parent.insert(id, p);
            g.children.entry(p).or_default().push(id);
        }
    }
    let clusters: Vec<&str> = nodes
        .iter()
        .map(|n| n.0)
        .filter(|id| !g.children(id).is_empty())
        .collect();
    let mut anchor: HashMap<&str, Option<&str>> = HashMap::new();
    // Whether each cluster has external connections.
    let mut external: HashMap<&str, bool> = HashMap::new();
    for &c in &clusters {
        let mut inside = HashSet::new();
        g.descendants(c, &mut inside);
        let crosses = |e: &GraphEdge| inside.contains(&*e.v) != inside.contains(&*e.w);
        external.insert(c, edges.iter().any(crosses));
        anchor.insert(c, g.non_cluster_child(c, c));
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
    let (mut kept, mut moved) = (Vec::new(), Vec::new());
    for (i, e) in edges.iter().enumerate().filter(|(_, e)| e.v != e.w) {
        if !external.contains_key(&*e.v) && !external.contains_key(&*e.w) {
            kept.push((i, e.clone()));
            continue;
        }
        let anchor_of = |id: &str| -> String {
            match external.get(id) {
                Some(true) => anchor.get(id).copied().flatten().unwrap_or(id).to_string(),
                _ => id.to_string(),
            }
        };
        let (v, w) = (anchor_of(&e.v), anchor_of(&e.w));
        let mut to = e.clone();
        if v != e.v {
            if let Some(&p) = g.parent.get(&*v) {
                external.insert(p, true);
            }
            to.from_cluster = Some(e.v.clone());
        }
        if w != e.w {
            if let Some(&p) = g.parent.get(&*w) {
                external.insert(p, true);
            }
            to.to_cluster = Some(e.w.clone());
        }
        (to.v, to.w) = (v, w);
        moved.push((i, to));
    }
    kept.append(&mut moved);
    Adjusted {
        extracted: clusters.iter().map(|c| !external[c]).collect(),
        clusters: clusters.iter().map(|c| c.to_string()).collect(),
        edges: kept,
    }
}

/// mermaid `cutPathAtIntersect`: the route up to where it enters the
/// cluster box `(cx, cy, w, h)`.
pub(crate) fn cut_path(points: &[(f64, f64)], b: (f64, f64, f64, f64)) -> Vec<(f64, f64)> {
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
