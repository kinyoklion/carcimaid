// Copyright (c) Kiel University and others.
//
// A Rust port of parts of the Eclipse Layout Kernel (ELK), modified for
// carcimaid. Unlike the rest of carcimaid, this file is made available under
// the terms of the Eclipse Public License 2.0, see LICENSE-EPL-2.0.md in
// the carcimaid-elk crate or https://www.eclipse.org/legal/epl-2.0.
//
// This Source Code may also be made available under the following Secondary
// Licenses when the conditions for such availability set forth in the Eclipse
// Public License v. 2.0 are satisfied: GPL-3.0 or later, see
// LICENSE-GPL-3.0.txt in the carcimaid-elk crate or
// https://www.gnu.org/licenses/gpl-3.0-standalone.html.
//
// SPDX-License-Identifier: EPL-2.0 OR GPL-3.0-or-later

//! Phase 4, node placement after Brandes and Köpf (`BKNodePlacer`): four
//! layouts align nodes with their neighbours in different directions, and
//! the most compact one is used. Layouts are often equally compact, so sums are
//! kept in ELK's order for the rounding errors to pick the same one.

use super::graph::*;
use std::collections::{HashSet, VecDeque};

/// One of the four alignments, by node id.
struct Layout {
    /// Nodes are packed upwards from the bottom.
    up: bool,
    /// Layers are visited from right to left.
    left: bool,
    root: Vec<NodeId>,
    /// The next node of the block, cyclically.
    align: Vec<NodeId>,
    block_size: Vec<f64>,
    inner_shift: Vec<f64>,
    sink: Vec<NodeId>,
    shift: Vec<Option<f64>>,
    y: Vec<f64>,
    placed: Vec<bool>,
    finished: Vec<bool>,
    /// Blocks that already had an edge straightened.
    straightened: Vec<bool>,
    only_dummies: Vec<bool>,
    classes: Vec<Class>,
    pending: VecDeque<Pending>,
}

struct Class {
    sink: NodeId,
    shift: Option<f64>,
    edges: Vec<(usize, f64)>,
    indegree: usize,
}

/// A block end whose edge may be straightened once other blocks are placed.
#[derive(Clone, Copy)]
struct Pending {
    free: NodeId,
    is_root: bool,
}

enum Pick {
    Edge(EdgeId),
    Later,
    None,
}

struct Placer<'a> {
    a: &'a Arena,
    layers: Vec<Vec<NodeId>>,
    opts: Options,
    /// Position in its layer, by node.
    index: Vec<usize>,
    left: Vec<Vec<(NodeId, EdgeId)>>,
    right: Vec<Vec<(NodeId, EdgeId)>>,
}

/// Sets the `y` of all nodes of `g`.
pub fn place_nodes(a: &mut Arena, g: GraphId) {
    let layers = a.node_order(g);
    let n = a.nodes.len();
    let mut p = Placer {
        opts: a.graphs[g].opts,
        index: vec![0; n],
        left: vec![vec![]; n],
        right: vec![vec![]; n],
        a,
        layers,
    };
    for layer in &p.layers {
        for (i, &n) in layer.iter().enumerate() {
            p.index[n] = i;
        }
    }
    for &n in p.layers.iter().flatten() {
        let between = |&e: &EdgeId| !p.in_layer(e);
        let mut left: Vec<_> =
            p.a.node_in(n)
                .into_iter()
                .filter(between)
                .map(|e| (p.a.src_node(e), e))
                .collect();
        let mut right: Vec<_> =
            p.a.node_out(n)
                .into_iter()
                .filter(between)
                .map(|e| (p.a.tgt_node(e), e))
                .collect();
        left.sort_by_key(|x| p.index[x.0]);
        right.sort_by_key(|x| p.index[x.0]);
        p.left[n] = left;
        p.right[n] = right;
    }

    let conflicts = p.conflicts();
    let mut layouts: Vec<Layout> = [(false, false), (true, false), (false, true), (true, true)]
        .into_iter()
        .map(|(up, left)| p.align(up, left, &conflicts))
        .collect();
    for l in &mut layouts {
        p.compact(l);
    }
    let mut chosen: Option<(usize, f64)> = None;
    for (i, l) in layouts.iter().enumerate() {
        let size = p.size(l);
        if p.is_ordered(l) && chosen.is_none_or(|(_, best)| best > size) {
            chosen = Some((i, size));
        }
    }
    let layout = &layouts[chosen.map_or(0, |c| c.0)];
    let nodes: Vec<NodeId> = p.layers.iter().flatten().copied().collect();
    for n in nodes {
        a.nodes[n].pos.y = layout.y[n] + layout.inner_shift[n];
    }
}

impl Layout {
    fn block(&self, root: NodeId) -> Vec<NodeId> {
        let mut nodes = vec![root];
        let mut n = self.align[root];
        while n != root {
            nodes.push(n);
            n = self.align[n];
        }
        nodes
    }

    fn class(&mut self, sink: NodeId) -> usize {
        self.classes
            .iter()
            .position(|c| c.sink == sink)
            .unwrap_or_else(|| {
                self.classes.push(Class {
                    sink,
                    shift: None,
                    edges: vec![],
                    indegree: 0,
                });
                self.classes.len() - 1
            })
    }
}

impl Placer<'_> {
    fn in_layer(&self, e: EdgeId) -> bool {
        self.a.nodes[self.a.src_node(e)].layer == self.a.nodes[self.a.tgt_node(e)].layer
    }

    /// The vertical space to keep between two neighbours.
    fn spacing(&self, m: NodeId, n: NodeId) -> f64 {
        use Kind::*;
        let o = &self.opts;
        match (self.a.nodes[m].kind, self.a.nodes[n].kind) {
            (Normal, Normal) | (Normal, Label) | (Label, Normal) => o.node_node(),
            (Normal, _) | (_, Normal) | (LongEdge, Label) | (Label, LongEdge) => o.edge_node(),
            (ExternalPort, ExternalPort) => o.port_port(),
            (ExternalPort, Label) | (Label, ExternalPort) => o.label_port_vertical(),
            _ => o.edge_edge(),
        }
    }

    /// Whether `n` continues a long edge from the layer before.
    fn is_inner(&self, n: NodeId) -> bool {
        self.a.nodes[n].kind == Kind::LongEdge
            && self.a.node_in(n).into_iter().any(|e| {
                self.a.nodes[self.a.src_node(e)].kind == Kind::LongEdge && !self.in_layer(e)
            })
    }

    /// Edges crossing the inner segment of a long edge, which stays straight.
    fn conflicts(&self) -> HashSet<EdgeId> {
        let mut marked = HashSet::new();
        for i in 1..self.layers.len().saturating_sub(1) {
            let layer = &self.layers[i + 1];
            let (mut low, mut l) = (0, 0);
            for (at, &n) in layer.iter().enumerate() {
                let inner = self.is_inner(n);
                if at + 1 != layer.len() && !inner {
                    continue;
                }
                let high = if inner {
                    self.index[self.left[n][0].0]
                } else {
                    self.layers[i].len().saturating_sub(1)
                };
                while l <= at {
                    if !self.is_inner(layer[l]) {
                        for &(m, e) in &self.left[layer[l]] {
                            if self.index[m] < low || self.index[m] > high {
                                marked.insert(e);
                            }
                        }
                    }
                    l += 1;
                }
                low = high;
            }
        }
        marked
    }

    /// Joins nodes with their median neighbours into blocks.
    fn align(&self, up: bool, left: bool, conflicts: &HashSet<EdgeId>) -> Layout {
        let n = self.a.nodes.len();
        let mut l = Layout {
            up,
            left,
            root: (0..n).collect(),
            align: (0..n).collect(),
            block_size: vec![0.0; n],
            inner_shift: vec![0.0; n],
            sink: (0..n).collect(),
            shift: vec![None; n],
            y: vec![0.0; n],
            placed: vec![false; n],
            finished: vec![false; n],
            straightened: vec![false; n],
            only_dummies: vec![true; n],
            classes: vec![],
            pending: VecDeque::new(),
        };
        for nodes in self.ordered(&l) {
            let mut last: Option<usize> = None;
            for v in nodes {
                let neighbors = if left { &self.right[v] } else { &self.left[v] };
                let d = neighbors.len();
                if d == 0 {
                    continue;
                }
                let mut medians = vec![(d - 1) / 2, d / 2];
                if up {
                    medians.reverse();
                }
                for m in medians {
                    let (u, e) = neighbors[m];
                    let i = self.index[u];
                    let free = last.is_none_or(|r| if up { r > i } else { r < i });
                    if l.align[v] == v && !conflicts.contains(&e) && free {
                        let root = l.root[u];
                        l.align[u] = v;
                        l.root[v] = root;
                        l.align[v] = root;
                        l.only_dummies[root] &= self.a.nodes[v].kind == Kind::LongEdge;
                        last = Some(i);
                    }
                }
            }
        }
        for &n in self.layers.iter().flatten() {
            if l.root[n] == n {
                self.shift_inside(&mut l, n);
            }
        }
        l
    }

    /// Layers and nodes in the order the layout visits them.
    fn ordered(&self, l: &Layout) -> Vec<Vec<NodeId>> {
        let mut layers = self.layers.clone();
        if l.left {
            layers.reverse();
        }
        if l.up {
            layers.iter_mut().for_each(|nodes| nodes.reverse());
        }
        layers
    }

    /// Lines up the ports along a block.
    fn shift_inside(&self, l: &mut Layout, root: NodeId) {
        let block = l.block(root);
        let node = |n: NodeId| &self.a.nodes[n];
        let mut above = node(root).margin.top;
        let mut below = node(root).size.y + node(root).margin.bottom;
        for w in block.windows(2) {
            let edges = self.a.node_edges(w[0]);
            let e = edges
                .into_iter()
                .find(|&e| self.a.tgt_node(e) == w[1] || self.a.src_node(e) == w[1])
                .expect("aligned nodes are connected");
            let (source, target) = (
                self.a.ports[self.a.src(e)].pos.y,
                self.a.ports[self.a.tgt(e)].pos.y,
            );
            let shift = l.inner_shift[w[0]]
                + if l.left {
                    target - source
                } else {
                    source - target
                };
            l.inner_shift[w[1]] = shift;
            above = above.max(node(w[1]).margin.top - shift);
            below = below.max(shift + node(w[1]).size.y + node(w[1]).margin.bottom);
        }
        for n in block {
            l.inner_shift[n] += above;
        }
        l.block_size[root] = above + below;
    }

    // ----- Compaction -----

    fn compact(&self, l: &mut Layout) {
        for n in self.ordered(l).into_iter().flatten() {
            if l.root[n] == n {
                self.place_block(l, n);
            }
        }
        self.place_classes(l);
        for n in self.ordered(l).into_iter().flatten() {
            l.y[n] = l.y[l.root[n]];
            if l.root[n] == n {
                l.y[n] += l.shift[l.sink[n]].unwrap_or(0.0);
            }
        }
        self.straighten_pending(l);
    }

    fn place_block(&self, l: &mut Layout, root: NodeId) {
        if l.placed[root] {
            return;
        }
        l.placed[root] = true;
        let mut first = true;
        let mut threshold = if l.up {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        };
        let node = |n: NodeId| &self.a.nodes[n];
        for n in l.block(root) {
            let layer = &self.layers[self.a.layer_of(n)];
            let at = self.index[n];
            let neighbor = if l.up {
                layer.get(at + 1)
            } else {
                at.checked_sub(1).map(|i| &layer[i])
            };
            let Some(&neighbor) = neighbor else {
                threshold = self.threshold(l, threshold, root, n);
                continue;
            };
            let other = l.root[neighbor];
            self.place_block(l, other);
            threshold = self.threshold(l, threshold, root, n);
            if l.sink[root] == root {
                l.sink[root] = l.sink[other];
            }
            if l.sink[root] == l.sink[other] {
                let spacing = self.spacing(n, neighbor);
                let base = l.y[other] + l.inner_shift[neighbor];
                l.y[root] = if l.up {
                    let pos = base
                        - node(neighbor).margin.top
                        - spacing
                        - node(n).margin.bottom
                        - node(n).size.y
                        - l.inner_shift[n];
                    let pos = pos.min(threshold);
                    if first {
                        pos
                    } else {
                        l.y[root].min(pos)
                    }
                } else {
                    let pos = base
                        + node(neighbor).size.y
                        + node(neighbor).margin.bottom
                        + spacing
                        + node(n).margin.top
                        - l.inner_shift[n];
                    let pos = pos.max(threshold);
                    if first {
                        pos
                    } else {
                        l.y[root].max(pos)
                    }
                };
                first = false;
            } else {
                let spacing = self.opts.node_node();
                let own = l.y[root] + l.inner_shift[n];
                let (y, shift) = (l.y[other], l.inner_shift[neighbor]);
                let neighbor = node(neighbor);
                let space = if l.up {
                    own + node(n).size.y + node(n).margin.bottom + spacing
                        - (y + shift - neighbor.margin.top)
                } else {
                    own - node(n).margin.top
                        - y
                        - shift
                        - neighbor.size.y
                        - neighbor.margin.bottom
                        - spacing
                };
                let (from, to) = (l.class(l.sink[root]), l.class(l.sink[other]));
                l.classes[from].edges.push((to, space));
                l.classes[to].indegree += 1;
            }
        }
        l.finished[root] = true;
    }

    fn place_classes(&self, l: &mut Layout) {
        let mut queue: VecDeque<usize> = (0..l.classes.len())
            .filter(|&c| l.classes[c].indegree == 0)
            .collect();
        while let Some(c) = queue.pop_front() {
            let shift = *l.classes[c].shift.get_or_insert(0.0);
            for (to, space) in l.classes[c].edges.clone() {
                let new = shift + space;
                let target = &mut l.classes[to];
                target.shift = Some(match target.shift {
                    None => new,
                    Some(old) if l.up => old.max(new),
                    Some(old) => old.min(new),
                });
                target.indegree -= 1;
                if target.indegree == 0 {
                    queue.push_back(to);
                }
            }
        }
        for c in &l.classes {
            l.shift[c.sink] = c.shift;
        }
    }

    // ----- Straightening one edge per block -----

    /// Where the block has to be for an edge at one of its ends to be
    /// straight (`SimpleThresholdStrategy`).
    fn threshold(&self, l: &mut Layout, old: f64, root: NodeId, n: NodeId) -> f64 {
        let is_last = l.align[n] == root;
        let mut t = old;
        if root == n {
            t = self.bound(l, root, true);
        }
        if is_last && t.is_infinite() {
            t = self.bound(l, n, false);
        }
        t
    }

    fn pick(&self, l: &Layout, p: Pending) -> Pick {
        let root = l.root[p.free];
        let edges = if p.is_root != l.left {
            self.a.node_in(p.free)
        } else {
            self.a.node_out(p.free)
        };
        let mut later = false;
        for e in edges {
            if (!l.only_dummies[root] && self.in_layer(e)) || l.straightened[root] {
                continue;
            }
            later = true;
            if l.finished[l.root[self.other_node(e, p.free)]] {
                return Pick::Edge(e);
            }
        }
        if later {
            Pick::Later
        } else {
            Pick::None
        }
    }

    fn other_node(&self, e: EdgeId, n: NodeId) -> NodeId {
        if self.a.src_node(e) == n {
            self.a.tgt_node(e)
        } else {
            self.a.src_node(e)
        }
    }

    fn bound(&self, l: &mut Layout, free: NodeId, is_root: bool) -> f64 {
        let pending = Pending { free, is_root };
        match self.pick(l, pending) {
            Pick::Edge(e) => {
                let (source, target) = (self.a.src(e), self.a.tgt(e));
                let (own, other) = if is_root != l.left {
                    (target, source)
                } else {
                    (source, target)
                };
                let (n, m) = (self.a.owner(own), self.a.owner(other));
                l.straightened[l.root[n]] = true;
                l.straightened[l.root[m]] = true;
                l.y[l.root[m]] + l.inner_shift[m] + self.a.ports[other].pos.y
                    - l.inner_shift[n]
                    - self.a.ports[own].pos.y
            }
            pick => {
                if matches!(pick, Pick::Later) {
                    l.pending.push_back(pending);
                }
                if l.up {
                    f64::INFINITY
                } else {
                    f64::NEG_INFINITY
                }
            }
        }
    }

    fn straighten_pending(&self, l: &mut Layout) {
        let mut retry = vec![];
        while let Some(p) = l.pending.pop_front() {
            if let Pick::Edge(e) = self.pick(l, p) {
                if !self.straighten(l, p.free, e) {
                    retry.push((p.free, e));
                }
            }
        }
        while let Some((free, e)) = retry.pop() {
            self.straighten(l, free, e);
        }
    }

    /// Moves a block towards a straight edge as far as there is space.
    fn straighten(&self, l: &mut Layout, free: NodeId, e: EdgeId) -> bool {
        let (source, target) = (self.a.src(e), self.a.tgt(e));
        let (fix, block) = if self.a.owner(source) == free {
            (target, source)
        } else {
            (source, target)
        };
        let pos = |p: PortId| {
            let n = self.a.owner(p);
            l.y[n] + l.inner_shift[n] + self.a.ports[p].pos.y
        };
        let delta = pos(block) - pos(fix);
        if delta == 0.0 || !delta.is_finite() {
            return false;
        }
        // ELK walks the block from this node, whichever it is.
        let nodes = l.block(self.a.owner(block));
        let top = |n: NodeId| l.y[l.root[n]] + l.inner_shift[n] - self.a.nodes[n].margin.top;
        let bottom = |n: NodeId| {
            l.y[l.root[n]]
                + l.inner_shift[n]
                + self.a.nodes[n].size.y
                + self.a.nodes[n].margin.bottom
        };
        let mut space = delta.abs();
        for &n in &nodes {
            let layer = &self.layers[self.a.layer_of(n)];
            let at = self.index[n];
            if delta > 0.0 {
                if at > 0 {
                    let m = layer[at - 1];
                    space = space.min(top(n) - (bottom(m) + self.spacing(n, m)));
                }
            } else if let Some(&m) = layer.get(at + 1) {
                space = space.min(top(m) - (bottom(n) + self.spacing(n, m)));
            }
        }
        for n in nodes {
            l.y[n] += if delta > 0.0 { -space } else { space };
        }
        space > 0.0
    }

    // ----- Choosing a layout -----

    fn size(&self, l: &Layout) -> f64 {
        let nodes = || self.layers.iter().flatten();
        let min = nodes().map(|&n| l.y[n]).fold(f64::INFINITY, f64::min);
        let max = nodes()
            .map(|&n| l.y[n] + l.block_size[l.root[n]])
            .fold(f64::NEG_INFINITY, f64::max);
        max - min
    }

    /// Whether the nodes of all layers are still in order.
    fn is_ordered(&self, l: &Layout) -> bool {
        self.layers.iter().all(|layer| {
            let mut pos = f64::NEG_INFINITY;
            layer.iter().all(|&n| {
                let node = &self.a.nodes[n];
                let y = l.y[n] + l.inner_shift[n];
                let bottom = y + node.size.y + node.margin.bottom;
                let fits = y - node.margin.top > pos && bottom > pos;
                pos = bottom;
                fits
            })
        })
    }
}
