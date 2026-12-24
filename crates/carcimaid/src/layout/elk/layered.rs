//! A Rust implementation of the Eclipse Layout Kernel's *layered* algorithm
//! (`org.eclipse.elk.layered`), the engine mermaid uses for `layout: elk`.
//!
//! This module lays out one flat graph (one level of a compound graph; the
//! hierarchy is handled by [`super`]). Everything here works in ELK's internal
//! left-to-right frame: layers advance along `x`, nodes within a layer are
//! stacked along `y`. The caller transposes/mirrors for other directions.
//!
//! The pipeline mirrors ELK's phases with the options mermaid sets:
//!
//! 1. **Cycle breaking** — ELK's `GREEDY` strategy (Eades et al.), whose ties
//!    are broken by a `java.util.Random` seeded with ELK's default seed `1`;
//!    the RNG is reproduced bit-for-bit so the same edges are reversed.
//! 2. **Edge-label dummies** — a labelled edge is routed through a dummy node
//!    the size of its label (`edgeLabels.inline`, `placement: CENTER`).
//! 3. **Layering** — network simplex, per connected component.
//! 4. **Crossing minimisation** — layer sweeps with the barycenter heuristic,
//!    seeded with (and tie-broken by) the model order.
//! 5. **Port distribution** — ports are spread evenly along each node side.
//! 6. **Node placement** — Brandes & Köpf, aligning *ports* (not centres),
//!    picking the most compact of the four candidate layouts.
//! 7. **Edge routing** — orthogonal, with hyperedge segments assigned to
//!    routing slots between layers so that crossings are minimised, and
//!    "unnecessary" bendpoints kept at long-edge dummies.

use std::collections::VecDeque;

/// Spacing values for one graph, derived from ELK's `spacing.baseValue`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// Between two regular nodes of the same layer.
    pub node_node: f64,
    /// Between a regular node and an edge (dummy) in the same layer.
    pub edge_node: f64,
    /// Between two edges (dummies) in the same layer.
    pub edge_edge: f64,
    /// Between two layers whose edges are all straight.
    pub node_node_layers: f64,
    /// Between a layer and the first/last routing slot.
    pub edge_node_layers: f64,
    /// Between two routing slots.
    pub edge_edge_layers: f64,
}

impl Spacing {
    /// The spacings ELK layered derives from `spacing.baseValue`: the base
    /// value is ELK's default `nodeNode` (20) scaled; edge spacings are half.
    pub fn from_base(base: f64) -> Spacing {
        Spacing {
            node_node: base,
            edge_node: base / 2.0,
            edge_edge: base / 2.0,
            node_node_layers: base,
            edge_node_layers: base / 2.0,
            edge_edge_layers: base / 2.0,
        }
    }
}

/// A node side in the internal (left-to-right) frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The input side (edges arrive from the previous layer).
    West,
    /// The output side (edges leave toward the next layer).
    East,
}

/// What an input node represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// A regular node (a flowchart vertex, or a collapsed subgraph).
    Normal,
    /// The inside end of an edge entering this graph from its parent: pinned
    /// to a separate first layer.
    ExternalWest,
    /// The inside end of an edge leaving this graph: pinned to a separate
    /// last layer.
    ExternalEast,
}

/// A port with a predetermined position (on a collapsed subgraph, where an
/// edge crosses its border).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FixedPort {
    pub side: Side,
    /// Offset along the side, from the node's top.
    pub pos: f64,
    /// How far outside the node border the port sits.
    pub offset: f64,
}

/// An input node, sized in the internal frame.
#[derive(Debug, Clone, PartialEq)]
pub struct InNode {
    pub w: f64,
    pub h: f64,
    pub kind: NodeKind,
    pub ports: Vec<FixedPort>,
}

/// An input edge between two input nodes. `src_port`/`tgt_port` index the
/// endpoint node's [`InNode::ports`]; `None` lets the layout create a port.
#[derive(Debug, Clone, PartialEq)]
pub struct InEdge {
    pub src: usize,
    pub tgt: usize,
    pub src_port: Option<usize>,
    pub tgt_port: Option<usize>,
    /// Label size `(along the edge, across it)` in the internal frame.
    pub label: Option<(f64, f64)>,
}

/// ELK's `cycleBreaking.strategy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleBreaking {
    Greedy,
    ModelOrder,
}

/// One graph to lay out.
#[derive(Debug, Clone)]
pub struct Input {
    pub nodes: Vec<InNode>,
    pub edges: Vec<InEdge>,
    pub spacing: Spacing,
    pub merge_edges: bool,
    pub cycle_breaking: CycleBreaking,
}

/// The route of one input edge, from its source port to its target port.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Route {
    pub points: Vec<(f64, f64)>,
    /// Top-left corner of the edge label, if the edge has one.
    pub label: Option<(f64, f64)>,
}

/// The layout of one graph; coordinates start at `(0, 0)` (no padding).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    /// Top-left corner of every input node.
    pub nodes: Vec<(f64, f64)>,
    pub edges: Vec<Route>,
    pub width: f64,
    pub height: f64,
}

// ---------------------------------------------------------------------------
// java.util.Random — ELK breaks ties with a `Random` seeded from its
// `randomSeed` option (default 1). Reproduced exactly so tie-breaks match.
// ---------------------------------------------------------------------------

struct JavaRandom {
    seed: u64,
}

impl JavaRandom {
    const MULT: u64 = 0x5_DEEC_E66D;
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: u64) -> JavaRandom {
        JavaRandom {
            seed: (seed ^ Self::MULT) & Self::MASK,
        }
    }

    fn next(&mut self, bits: u32) -> i64 {
        self.seed = (self.seed.wrapping_mul(Self::MULT).wrapping_add(0xB)) & Self::MASK;
        (self.seed >> (48 - bits)) as i64
    }

    fn next_int(&mut self, bound: i64) -> usize {
        if bound > 0 && bound & (bound - 1) == 0 {
            return ((bound * self.next(31)) >> 31) as usize;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits - val + (bound - 1) < (1 << 31) {
                return val as usize;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Internal graph
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum K {
    Normal,
    LongEdge,
    Label,
    ExtW,
    ExtE,
}

impl K {
    fn is_dummy(self) -> bool {
        !matches!(self, K::Normal)
    }
}

#[derive(Debug, Clone)]
struct N {
    w: f64,
    h: f64,
    k: K,
    layer: usize,
    ports: Vec<usize>,
    /// Model order (tie-breaker): input index for real nodes.
    model: usize,
    x: f64,
    y: f64,
    /// Horizontal margins (ports sitting outside the node border).
    ml: f64,
    mr: f64,
}

#[derive(Debug, Clone)]
struct P {
    node: usize,
    side: Side,
    /// Offset along the side from the node top.
    pos: f64,
    /// Distance outside the border.
    offset: f64,
    fixed: bool,
    /// Rank among the ports on the same side (crossing minimisation).
    rank: f64,
    edges: Vec<usize>,
}

#[derive(Debug, Clone)]
struct E {
    src: usize,
    tgt: usize,
}

struct G {
    nodes: Vec<N>,
    ports: Vec<P>,
    edges: Vec<E>,
    /// Per input edge: the chain of internal edges, in layering direction.
    chains: Vec<Vec<usize>>,
    reversed: Vec<bool>,
    label_node: Vec<Option<usize>>,
    layers: Vec<Vec<usize>>,
    /// Index of each node within its layer.
    index: Vec<usize>,
    /// Routing bendpoints per internal edge (filled by edge routing).
    bends: Vec<Vec<(f64, f64)>>,
    sp: Spacing,
}

const EPS: f64 = 1e-6;

/// Lay out one graph.
pub fn layout(input: &Input) -> Output {
    let mut g = G::import(input);
    g.layering(input);
    g.split_long_edges();
    g.build_layers();
    g.minimize_crossings();
    g.place_ports();
    g.place_nodes();
    let width = g.route_and_place_layers();
    g.output(input, width)
}

impl G {
    fn import(input: &Input) -> G {
        let mut g = G {
            nodes: Vec::new(),
            ports: Vec::new(),
            edges: Vec::new(),
            chains: vec![Vec::new(); input.edges.len()],
            reversed: vec![false; input.edges.len()],
            label_node: vec![None; input.edges.len()],
            layers: Vec::new(),
            index: Vec::new(),
            bends: Vec::new(),
            sp: input.spacing,
        };
        let mut fixed_ids: Vec<Vec<usize>> = Vec::new();
        for (i, n) in input.nodes.iter().enumerate() {
            let k = match n.kind {
                NodeKind::Normal => K::Normal,
                NodeKind::ExternalWest => K::ExtW,
                NodeKind::ExternalEast => K::ExtE,
            };
            let (mut ml, mut mr) = (0.0_f64, 0.0_f64);
            let mut ids = Vec::new();
            for fp in &n.ports {
                match fp.side {
                    Side::West => ml = ml.max(fp.offset),
                    Side::East => mr = mr.max(fp.offset),
                }
                ids.push(g.add_port(i, fp.side, fp.pos, fp.offset, true));
            }
            fixed_ids.push(ids);
            g.nodes.push(N {
                w: n.w,
                h: n.h,
                k,
                layer: 0,
                ports: Vec::new(),
                model: i,
                x: 0.0,
                y: 0.0,
                ml,
                mr,
            });
        }
        for (pi, p) in g.ports.iter().enumerate() {
            g.nodes[p.node].ports.push(pi);
        }

        // Cycle breaking on the node-level graph (self-loops excluded).
        let pairs: Vec<(usize, usize, usize)> = input
            .edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.src != e.tgt)
            .map(|(i, e)| (i, e.src, e.tgt))
            .collect();
        let rev = match input.cycle_breaking {
            CycleBreaking::Greedy => greedy_cycle_breaking(&g.nodes, &pairs),
            CycleBreaking::ModelOrder => pairs
                .iter()
                .map(|&(_, u, v)| order_key(&g.nodes[u]) > order_key(&g.nodes[v]))
                .collect(),
        };
        for (&(i, ..), r) in pairs.iter().zip(rev) {
            g.reversed[i] = r;
        }

        // Ports and internal edges (+ label dummies).
        for &(i, ..) in &pairs {
            let e = &input.edges[i];
            let (u, v, up, vp) = if g.reversed[i] {
                (e.tgt, e.src, e.tgt_port, e.src_port)
            } else {
                (e.src, e.tgt, e.src_port, e.tgt_port)
            };
            let sp = match up {
                Some(k) => fixed_ids[u][k],
                None => g.free_port(u, Side::East, input.merge_edges),
            };
            let tp = match vp {
                Some(k) => fixed_ids[v][k],
                None => g.free_port(v, Side::West, input.merge_edges),
            };
            match e.label {
                Some((lw, lh)) => {
                    let d = g.add_node(lw, lh + 1.0, K::Label, input.nodes.len() + i);
                    let pin = g.add_port(d, Side::West, (lh + 1.0) / 2.0, 0.0, false);
                    let pout = g.add_port(d, Side::East, (lh + 1.0) / 2.0, 0.0, false);
                    g.nodes[d].ports.extend([pin, pout]);
                    let e1 = g.add_edge(sp, pin);
                    let e2 = g.add_edge(pout, tp);
                    g.chains[i] = vec![e1, e2];
                    g.label_node[i] = Some(d);
                }
                None => {
                    let e1 = g.add_edge(sp, tp);
                    g.chains[i] = vec![e1];
                }
            }
        }
        g
    }

    fn add_node(&mut self, w: f64, h: f64, k: K, model: usize) -> usize {
        self.nodes.push(N {
            w,
            h,
            k,
            layer: 0,
            ports: Vec::new(),
            model,
            x: 0.0,
            y: 0.0,
            ml: 0.0,
            mr: 0.0,
        });
        self.nodes.len() - 1
    }

    fn add_port(&mut self, node: usize, side: Side, pos: f64, offset: f64, fixed: bool) -> usize {
        self.ports.push(P {
            node,
            side,
            pos,
            offset,
            fixed,
            rank: 0.0,
            edges: Vec::new(),
        });
        self.ports.len() - 1
    }

    /// A new free port on `node`'s `side` (or the shared one with mergeEdges).
    fn free_port(&mut self, node: usize, side: Side, merge: bool) -> usize {
        if merge {
            if let Some(&p) = self.nodes[node]
                .ports
                .iter()
                .find(|&&p| !self.ports[p].fixed && self.ports[p].side == side)
            {
                return p;
            }
        }
        let p = self.add_port(node, side, 0.0, 0.0, false);
        self.nodes[node].ports.push(p);
        p
    }

    fn add_edge(&mut self, src: usize, tgt: usize) -> usize {
        self.edges.push(E { src, tgt });
        let e = self.edges.len() - 1;
        self.ports[src].edges.push(e);
        self.ports[tgt].edges.push(e);
        e
    }

    fn src_node(&self, e: usize) -> usize {
        self.ports[self.edges[e].src].node
    }

    fn tgt_node(&self, e: usize) -> usize {
        self.ports[self.edges[e].tgt].node
    }

    /// Edges leaving `n` (in layering direction), in port order.
    fn out_edges(&self, n: usize) -> Vec<usize> {
        let mut v = Vec::new();
        for &p in &self.nodes[n].ports {
            for &e in &self.ports[p].edges {
                if self.edges[e].src == p {
                    v.push(e);
                }
            }
        }
        v
    }

    fn in_edges(&self, n: usize) -> Vec<usize> {
        let mut v = Vec::new();
        for &p in &self.nodes[n].ports {
            for &e in &self.ports[p].edges {
                if self.edges[e].tgt == p {
                    v.push(e);
                }
            }
        }
        v
    }

    // -- Phase 2: layering ---------------------------------------------------

    fn layering(&mut self, _input: &Input) {
        let n = self.nodes.len();
        let inner: Vec<usize> = (0..n)
            .filter(|&v| !matches!(self.nodes[v].k, K::ExtW | K::ExtE))
            .collect();
        let edges: Vec<(usize, usize)> = (0..self.edges.len())
            .map(|e| (self.src_node(e), self.tgt_node(e)))
            .filter(|&(u, v)| {
                !matches!(self.nodes[u].k, K::ExtW | K::ExtE)
                    && !matches!(self.nodes[v].k, K::ExtW | K::ExtE)
            })
            .collect();
        let rank = network_simplex(n, &inner, &edges);
        let has_w = self.nodes.iter().any(|x| x.k == K::ExtW);
        let shift = usize::from(has_w);
        let mut max = 0;
        for &v in &inner {
            self.nodes[v].layer = rank[v] + shift;
            max = max.max(self.nodes[v].layer);
        }
        let last = if inner.is_empty() { shift } else { max + 1 };
        for node in &mut self.nodes {
            match node.k {
                K::ExtW => node.layer = 0,
                K::ExtE => node.layer = last,
                _ => {}
            }
        }
        // Compact away empty layers (e.g. no inner nodes at all).
        let mut used: Vec<usize> = self.nodes.iter().map(|x| x.layer).collect();
        used.sort_unstable();
        used.dedup();
        for node in &mut self.nodes {
            node.layer = used.binary_search(&node.layer).unwrap();
        }
    }

    /// Replace each edge spanning several layers by a chain through
    /// zero-size long-edge dummies, one per intermediate layer.
    fn split_long_edges(&mut self) {
        for i in 0..self.chains.len() {
            let mut out = Vec::new();
            for &e in &self.chains[i].clone() {
                let (u, v) = (self.src_node(e), self.tgt_node(e));
                let (lu, lv) = (self.nodes[u].layer, self.nodes[v].layer);
                if lv <= lu + 1 {
                    out.push(e);
                    continue;
                }
                let final_tgt = self.edges[e].tgt;
                // Detach the original target port; rebuild as a chain.
                self.ports[final_tgt].edges.retain(|&x| x != e);
                let mut prev_e = e;
                for l in lu + 1..lv {
                    let d = self.add_node(0.0, 0.0, K::LongEdge, usize::MAX / 2 + i);
                    self.nodes[d].layer = l;
                    let pin = self.add_port(d, Side::West, 0.0, 0.0, false);
                    let pout = self.add_port(d, Side::East, 0.0, 0.0, false);
                    self.nodes[d].ports.extend([pin, pout]);
                    self.edges[prev_e].tgt = pin;
                    self.ports[pin].edges.push(prev_e);
                    out.push(prev_e);
                    prev_e = self.add_edge(pout, final_tgt);
                    // add_edge registered prev_e on final_tgt already.
                    self.ports[final_tgt].edges.retain(|&x| x != prev_e);
                }
                self.ports[final_tgt].edges.push(prev_e);
                out.push(prev_e);
            }
            self.chains[i] = out;
        }
    }

    fn build_layers(&mut self) {
        let nl = self.nodes.iter().map(|n| n.layer + 1).max().unwrap_or(0);
        self.layers = vec![Vec::new(); nl];
        for v in 0..self.nodes.len() {
            self.layers[self.nodes[v].layer].push(v);
        }
        self.index = vec![0; self.nodes.len()];
        self.reindex();
        // Initial port ranks: fixed ports by position, free ports by creation.
        for v in 0..self.nodes.len() {
            for side in [Side::West, Side::East] {
                let mut ps: Vec<usize> = self.side_ports(v, side);
                ps.sort_by(|&a, &b| {
                    let ka = if self.ports[a].fixed {
                        self.ports[a].pos
                    } else {
                        0.0
                    };
                    let kb = if self.ports[b].fixed {
                        self.ports[b].pos
                    } else {
                        0.0
                    };
                    ka.partial_cmp(&kb).unwrap().then(a.cmp(&b))
                });
                let n = ps.len() as f64;
                for (i, p) in ps.into_iter().enumerate() {
                    self.ports[p].rank = (i as f64 + 1.0) / (n + 1.0);
                }
            }
        }
    }

    fn reindex(&mut self) {
        for layer in &self.layers {
            for (i, &v) in layer.iter().enumerate() {
                self.index[v] = i;
            }
        }
    }

    fn side_ports(&self, v: usize, side: Side) -> Vec<usize> {
        self.nodes[v]
            .ports
            .iter()
            .copied()
            .filter(|&p| self.ports[p].side == side)
            .collect()
    }

    /// Global position of a port for crossing counting/barycenters.
    fn gpos(&self, p: usize) -> f64 {
        self.index[self.ports[p].node] as f64 + self.ports[p].rank
    }

    /// The port at the other end of edge `e` from port `p`.
    fn other(&self, e: usize, p: usize) -> usize {
        if self.edges[e].src == p {
            self.edges[e].tgt
        } else {
            self.edges[e].src
        }
    }

    // -- Phase 3: crossing minimisation ----------------------------------------

    /// Re-rank the free ports on `side` of every node in layer `l` by the
    /// current position of their opposite ends.
    fn sort_ports(&mut self, l: usize, side: Side) {
        for &v in &self.layers[l].clone() {
            let ps = self.side_ports(v, side);
            if ps.iter().any(|&p| self.ports[p].fixed) || ps.len() < 2 {
                continue;
            }
            let mut keyed: Vec<(f64, usize, usize)> = ps
                .iter()
                .map(|&p| {
                    let es = &self.ports[p].edges;
                    let k = if es.is_empty() {
                        self.ports[p].rank
                    } else {
                        es.iter().map(|&e| self.gpos(self.other(e, p))).sum::<f64>()
                            / es.len() as f64
                    };
                    (k, es.first().copied().unwrap_or(usize::MAX), p)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
            let n = keyed.len() as f64;
            for (i, &(_, _, p)) in keyed.iter().enumerate() {
                self.ports[p].rank = (i as f64 + 1.0) / (n + 1.0);
            }
        }
    }

    /// Reorder layer `l` by the barycenters of its neighbours on `side`.
    fn sweep_layer(&mut self, l: usize, side: Side) {
        let layer = self.layers[l].clone();
        let mut bary: Vec<Option<f64>> = Vec::with_capacity(layer.len());
        for &v in &layer {
            let mut sum = 0.0;
            let mut cnt = 0usize;
            for p in self.side_ports(v, side) {
                for &e in &self.ports[p].edges {
                    sum += self.gpos(self.other(e, p));
                    cnt += 1;
                }
            }
            bary.push((cnt > 0).then_some(sum / cnt as f64));
        }
        // Nodes without neighbours keep their place relative to the others.
        let filled: Vec<f64> = (0..layer.len())
            .map(|i| {
                bary[i].unwrap_or_else(|| {
                    let before = (0..i).rev().find_map(|j| bary[j]);
                    let after = (i + 1..layer.len()).find_map(|j| bary[j]);
                    match (before, after) {
                        (Some(a), Some(b)) => (a + b) / 2.0,
                        (Some(a), None) => a,
                        (None, Some(b)) => b,
                        (None, None) => i as f64,
                    }
                })
            })
            .collect();
        let mut order: Vec<usize> = (0..layer.len()).collect();
        order.sort_by(|&a, &b| {
            filled[a]
                .partial_cmp(&filled[b])
                .unwrap()
                .then(self.nodes[layer[a]].model.cmp(&self.nodes[layer[b]].model))
        });
        self.layers[l] = order.into_iter().map(|i| layer[i]).collect();
        for (i, &v) in self.layers[l].iter().enumerate() {
            self.index[v] = i;
        }
    }

    fn crossings(&self) -> usize {
        let mut total = 0;
        for l in 0..self.layers.len().saturating_sub(1) {
            let mut segs: Vec<(f64, f64)> = Vec::new();
            for &v in &self.layers[l] {
                for e in self.out_edges(v) {
                    segs.push((self.gpos(self.edges[e].src), self.gpos(self.edges[e].tgt)));
                }
            }
            for i in 0..segs.len() {
                for j in i + 1..segs.len() {
                    let (a, b) = (segs[i], segs[j]);
                    if (a.0 - b.0) * (a.1 - b.1) < -EPS {
                        total += 1;
                    }
                }
            }
        }
        total
    }

    fn minimize_crossings(&mut self) {
        let nl = self.layers.len();
        if nl < 2 {
            return;
        }
        let snapshot = |g: &G| {
            (
                g.layers.clone(),
                g.ports.iter().map(|p| p.rank).collect::<Vec<_>>(),
            )
        };
        let mut best = snapshot(self);
        let mut best_cross = self.crossings();
        let mut stale = 0;
        for sweep in 0..24 {
            if sweep % 2 == 0 {
                for l in 1..nl {
                    self.sort_ports(l - 1, Side::East);
                    self.sweep_layer(l, Side::West);
                    self.sort_ports(l, Side::West);
                }
            } else {
                for l in (0..nl - 1).rev() {
                    self.sort_ports(l + 1, Side::West);
                    self.sweep_layer(l, Side::East);
                    self.sort_ports(l, Side::East);
                }
            }
            let c = self.crossings();
            if c < best_cross {
                best_cross = c;
                best = snapshot(self);
                stale = 0;
            } else {
                stale += 1;
                if stale >= 2 || best_cross == 0 {
                    break;
                }
            }
        }
        self.layers = best.0;
        for (p, r) in best.1.into_iter().enumerate() {
            self.ports[p].rank = r;
        }
        self.reindex();
        // Settle the final port order on both sides against the final layers.
        for l in 0..nl {
            self.sort_ports(l, Side::West);
            self.sort_ports(l, Side::East);
        }
    }

    // -- Port distribution -------------------------------------------------------

    fn place_ports(&mut self) {
        for v in 0..self.nodes.len() {
            let h = self.nodes[v].h;
            for side in [Side::West, Side::East] {
                let mut free: Vec<usize> = self
                    .side_ports(v, side)
                    .into_iter()
                    .filter(|&p| !self.ports[p].fixed)
                    .collect();
                if self.nodes[v].k.is_dummy() {
                    for p in free {
                        self.ports[p].pos = h / 2.0;
                    }
                    continue;
                }
                free.sort_by(|&a, &b| self.ports[a].rank.partial_cmp(&self.ports[b].rank).unwrap());
                let n = free.len() as f64;
                for (i, p) in free.into_iter().enumerate() {
                    self.ports[p].pos = (i as f64 + 1.0) * h / (n + 1.0);
                }
            }
        }
    }

    // -- Phase 4: node placement (Brandes & Köpf) --------------------------------

    fn vspace(&self, a: usize, b: usize) -> f64 {
        match (self.nodes[a].k.is_dummy(), self.nodes[b].k.is_dummy()) {
            (false, false) => self.sp.node_node,
            (true, true) => self.sp.edge_edge,
            _ => self.sp.edge_node,
        }
    }

    /// Neighbours of each node in the previous (`left`) or next layer, as
    /// `(neighbour, edge)` pairs sorted by the neighbour's index.
    fn neighbors(&self, left: bool) -> Vec<Vec<(usize, usize)>> {
        (0..self.nodes.len())
            .map(|v| {
                let es = if left {
                    self.in_edges(v)
                } else {
                    self.out_edges(v)
                };
                let mut r: Vec<(usize, usize)> = es
                    .into_iter()
                    .map(|e| {
                        let u = if left {
                            self.src_node(e)
                        } else {
                            self.tgt_node(e)
                        };
                        (u, e)
                    })
                    .filter(|&(u, _)| u != v && self.nodes[u].layer != self.nodes[v].layer)
                    .collect();
                r.sort_by_key(|&(u, _)| self.index[u]);
                r
            })
            .collect()
    }

    fn is_inner(&self, v: usize, left_nb: &[Vec<(usize, usize)>]) -> bool {
        self.nodes[v].k == K::LongEdge
            && left_nb[v]
                .iter()
                .any(|&(u, _)| self.nodes[u].k == K::LongEdge)
    }

    /// Brandes & Köpf type-1 conflicts: non-inner segments crossing inner ones.
    fn mark_conflicts(&self, left_nb: &[Vec<(usize, usize)>]) -> Vec<bool> {
        let mut marked = vec![false; self.edges.len()];
        let nl = self.layers.len();
        if nl < 3 {
            return marked;
        }
        for i in 1..nl - 1 {
            let cur = &self.layers[i + 1];
            let prev_size = self.layers[i].len();
            let mut k0 = 0usize;
            let mut l = 0usize;
            for l1 in 0..cur.len() {
                let v = cur[l1];
                let inner = self.is_inner(v, left_nb);
                if l1 == cur.len() - 1 || inner {
                    let mut k1 = prev_size.saturating_sub(1);
                    if inner {
                        k1 = self.index[left_nb[v][0].0];
                    }
                    while l <= l1 {
                        let vl = cur[l];
                        if !self.is_inner(vl, left_nb) {
                            for &(u, e) in &left_nb[vl] {
                                let k = self.index[u];
                                if k < k0 || k > k1 {
                                    marked[e] = true;
                                }
                            }
                        }
                        l += 1;
                    }
                    k0 = k1;
                }
            }
        }
        marked
    }

    fn place_nodes(&mut self) {
        let left_nb = self.neighbors(true);
        let right_nb = self.neighbors(false);
        let marked = self.mark_conflicts(&left_nb);
        // ELK computes all four Brandes & Köpf layouts (vertical × horizontal
        // sweep directions) and keeps the most compact one.
        let dirs = [(true, true), (false, true), (true, false), (false, false)];
        let mut best: Option<Bk> = None;
        for &(down, right) in &dirs {
            let mut bal = Bk::new(self.nodes.len(), down, right);
            self.vertical_alignment(&mut bal, &left_nb, &right_nb, &marked);
            self.inside_block_shift(&mut bal);
            self.horizontal_compaction(&mut bal);
            if !self.check_order(&bal) {
                continue;
            }
            let better = match &best {
                None => true,
                Some(b) => b.size(self) > bal.size(self) + EPS,
            };
            if better {
                best = Some(bal);
            }
        }
        let bal = match best {
            Some(b) => b,
            None => {
                let mut bal = Bk::new(self.nodes.len(), true, true);
                self.vertical_alignment(&mut bal, &left_nb, &right_nb, &marked);
                self.inside_block_shift(&mut bal);
                self.horizontal_compaction(&mut bal);
                bal
            }
        };
        let mut min = f64::INFINITY;
        for v in 0..self.nodes.len() {
            self.nodes[v].y = bal.y[v].unwrap_or(0.0) + bal.inner_shift[v];
            min = min.min(self.nodes[v].y);
        }
        if min.is_finite() {
            for n in &mut self.nodes {
                n.y -= min;
            }
        }
    }

    fn vertical_alignment(
        &self,
        bal: &mut Bk,
        left_nb: &[Vec<(usize, usize)>],
        right_nb: &[Vec<(usize, usize)>],
        marked: &[bool],
    ) {
        let mut layers: Vec<&Vec<usize>> = self.layers.iter().collect();
        if !bal.right {
            layers.reverse();
        }
        for layer in layers {
            let mut nodes: Vec<usize> = layer.clone();
            let mut r: i64 = -1;
            if !bal.down {
                r = i64::MAX;
                nodes.reverse();
            }
            for v in nodes {
                let nb = if bal.right { &left_nb[v] } else { &right_nb[v] };
                if nb.is_empty() {
                    continue;
                }
                let d = nb.len() as f64;
                let low = ((d + 1.0) / 2.0).floor() as usize - 1;
                let high = ((d + 1.0) / 2.0).ceil() as usize - 1;
                let ms: Vec<usize> = if bal.down {
                    (low..=high).collect()
                } else {
                    (low..=high).rev().collect()
                };
                for m in ms {
                    if bal.align[v] != v {
                        continue;
                    }
                    let (u, e) = nb[m];
                    let iu = self.index[u] as i64;
                    let ok = if bal.down { r < iu } else { r > iu };
                    if !marked[e] && ok {
                        bal.align[u] = v;
                        bal.root[v] = bal.root[u];
                        bal.align[v] = bal.root[v];
                        r = iu;
                    }
                }
            }
        }
    }

    /// The first edge (in ELK's clockwise port order) joining `a` and `b`.
    fn edge_between(&self, a: usize, b: usize) -> Option<usize> {
        let mut east = self.side_ports(a, Side::East);
        east.sort_by(|&x, &y| self.ports[x].pos.partial_cmp(&self.ports[y].pos).unwrap());
        let mut west = self.side_ports(a, Side::West);
        west.sort_by(|&x, &y| self.ports[y].pos.partial_cmp(&self.ports[x].pos).unwrap());
        east.into_iter().chain(west).find_map(|p| {
            self.ports[p]
                .edges
                .iter()
                .copied()
                .find(|&e| self.ports[self.other(e, p)].node == b)
        })
    }

    fn inside_block_shift(&self, bal: &mut Bk) {
        for root in 0..self.nodes.len() {
            if bal.root[root] != root {
                continue;
            }
            let mut above = 0.0_f64;
            let mut below = self.nodes[root].h;
            bal.inner_shift[root] = 0.0;
            let mut cur = root;
            loop {
                let next = bal.align[cur];
                if next == root {
                    break;
                }
                let diff = match self.edge_between(cur, next) {
                    Some(e) => {
                        let (sp, tp) = (
                            &self.ports[self.edges[e].src],
                            &self.ports[self.edges[e].tgt],
                        );
                        if bal.right {
                            sp.pos - tp.pos
                        } else {
                            tp.pos - sp.pos
                        }
                    }
                    None => 0.0,
                };
                let shift = bal.inner_shift[cur] + diff;
                bal.inner_shift[next] = shift;
                above = above.max(-shift);
                below = below.max(shift + self.nodes[next].h);
                cur = next;
            }
            let mut cur = root;
            loop {
                bal.inner_shift[cur] += above;
                cur = bal.align[cur];
                if cur == root {
                    break;
                }
            }
            bal.block_size[root] = above + below;
        }
    }

    fn horizontal_compaction(&self, bal: &mut Bk) {
        let n = self.nodes.len();
        for v in 0..n {
            bal.sink[v] = v;
            bal.shift[v] = if bal.down {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            };
            bal.y[v] = None;
            bal.finished[v] = false;
        }
        bal.class_edges.clear();
        bal.queue.clear();
        let mut layers: Vec<usize> = (0..self.layers.len()).collect();
        if !bal.right {
            layers.reverse();
        }
        for &l in &layers {
            let mut nodes = self.layers[l].clone();
            if !bal.down {
                nodes.reverse();
            }
            for v in nodes {
                if bal.root[v] == v {
                    self.place_block(v, bal);
                }
            }
        }
        // Place classes relative to each other (longest path in class graph).
        let mut class_shift: Vec<Option<f64>> = vec![None; n];
        let mut indeg = vec![0usize; n];
        let mut is_class = vec![false; n];
        for &(a, b, _) in &bal.class_edges {
            indeg[b] += 1;
            is_class[a] = true;
            is_class[b] = true;
        }
        let mut queue: VecDeque<usize> = (0..n).filter(|&c| is_class[c] && indeg[c] == 0).collect();
        while let Some(c) = queue.pop_front() {
            let cs = *class_shift[c].get_or_insert(0.0);
            for &(a, b, sep) in &bal.class_edges.clone() {
                if a != c {
                    continue;
                }
                let cand = cs + sep;
                class_shift[b] = Some(match class_shift[b] {
                    None => cand,
                    Some(old) if bal.down => old.min(cand),
                    Some(old) => old.max(cand),
                });
                indeg[b] -= 1;
                if indeg[b] == 0 {
                    queue.push_back(b);
                }
            }
        }
        for c in 0..n {
            if let Some(s) = class_shift[c] {
                bal.shift[c] = s;
            }
        }
        // Apply: every block member takes its (shifted) root position.
        for &l in &layers {
            for &v in &self.layers[l] {
                let r = bal.root[v];
                if v == r {
                    let s = bal.shift[bal.sink[v]];
                    if s.is_finite() {
                        bal.y[v] = Some(bal.y[v].unwrap_or(0.0) + s);
                    }
                }
            }
        }
        for &l in &layers {
            for &v in &self.layers[l] {
                let r = bal.root[v];
                bal.y[v] = bal.y[r];
            }
        }
        self.post_process(bal);
    }

    fn place_block(&self, root: usize, bal: &mut Bk) {
        if bal.y[root].is_some() {
            return;
        }
        let mut initial = true;
        bal.y[root] = Some(0.0);
        let mut cur = root;
        let mut thresh = if bal.down {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        loop {
            let layer = &self.layers[self.nodes[cur].layer];
            let idx = self.index[cur];
            let has_nb = if bal.down {
                idx > 0
            } else {
                idx + 1 < layer.len()
            };
            if has_nb {
                let nb = if bal.down {
                    layer[idx - 1]
                } else {
                    layer[idx + 1]
                };
                let nb_root = bal.root[nb];
                self.place_block(nb_root, bal);
                thresh = self.threshold(bal, thresh, root, cur);
                if bal.sink[root] == root {
                    bal.sink[root] = bal.sink[nb_root];
                }
                if bal.sink[root] == bal.sink[nb_root] {
                    let spacing = self.vspace(cur, nb);
                    let cur_pos = bal.y[root].unwrap();
                    let nb_pos = bal.y[nb_root].unwrap();
                    if bal.down {
                        let new = nb_pos + bal.inner_shift[nb] + self.nodes[nb].h + spacing
                            - bal.inner_shift[cur];
                        let new = new.max(thresh);
                        bal.y[root] = Some(if initial { new } else { cur_pos.max(new) });
                    } else {
                        let new = nb_pos + bal.inner_shift[nb]
                            - spacing
                            - self.nodes[cur].h
                            - bal.inner_shift[cur];
                        let new = new.min(thresh);
                        bal.y[root] = Some(if initial { new } else { cur_pos.min(new) });
                    }
                    initial = false;
                } else {
                    let spacing = self.sp.node_node;
                    let y_root = bal.y[root].unwrap();
                    let y_nb = bal.y[nb_root].unwrap();
                    let required = if bal.down {
                        y_root + bal.inner_shift[cur]
                            - y_nb
                            - bal.inner_shift[nb]
                            - self.nodes[nb].h
                            - spacing
                    } else {
                        y_root + bal.inner_shift[cur] + self.nodes[cur].h + spacing
                            - (y_nb + bal.inner_shift[nb])
                    };
                    bal.class_edges
                        .push((bal.sink[root], bal.sink[nb_root], required));
                }
            } else {
                thresh = self.threshold(bal, thresh, root, cur);
            }
            cur = bal.align[cur];
            if cur == root {
                break;
            }
        }
        bal.finished[root] = true;
    }

    // ELK's `SimpleThresholdStrategy` (edge straightening, the default
    // `IMPROVE_STRAIGHTNESS`): a block's first/last node may be pinned so that
    // its edge to an already-placed block runs straight.

    fn threshold(&self, bal: &mut Bk, old: f64, root: usize, cur: usize) -> f64 {
        let is_root = root == cur;
        let is_last = bal.align[cur] == root;
        if !(is_root || is_last) {
            return old;
        }
        let mut t = old;
        if is_root {
            t = self.bound(bal, root, true);
        }
        if t.is_infinite() && is_last {
            t = self.bound(bal, cur, false);
        }
        t
    }

    /// Edges of block node `n` on the side swept first (`root_side`) or last.
    fn bound_edges(&self, bal: &Bk, n: usize, root_side: bool) -> Vec<usize> {
        if root_side == bal.right {
            self.in_edges(n)
        } else {
            self.out_edges(n)
        }
    }

    /// Block position making edge `e` (from block node `n`) straight.
    fn straight_pos(&self, bal: &Bk, n: usize, e: usize) -> (usize, f64) {
        let (sp, tp) = (self.edges[e].src, self.edges[e].tgt);
        let (mine, theirs) = if self.ports[sp].node == n {
            (sp, tp)
        } else {
            (tp, sp)
        };
        let other = self.ports[theirs].node;
        let pos =
            bal.y[bal.root[other]].unwrap_or(0.0) + bal.inner_shift[other] + self.ports[theirs].pos
                - bal.inner_shift[n]
                - self.ports[mine].pos;
        (other, pos)
    }

    fn bound(&self, bal: &mut Bk, n: usize, root_side: bool) -> f64 {
        let invalid = if bal.down {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        let mut has_edges = false;
        for e in self.bound_edges(bal, n, root_side) {
            let other = self.ports[self.other(
                e,
                if self.ports[self.edges[e].src].node == n {
                    self.edges[e].src
                } else {
                    self.edges[e].tgt
                },
            )]
            .node;
            if bal.root[other] == bal.root[n] || self.nodes[other].layer == self.nodes[n].layer {
                continue;
            }
            has_edges = true;
            if bal.finished[bal.root[other]] {
                return self.straight_pos(bal, n, e).1;
            }
        }
        if has_edges {
            bal.queue.push((n, root_side));
        }
        invalid
    }

    /// Straighten queued blocks whose neighbour wasn't placed in time, if the
    /// block can move without violating the spacing in any of its layers.
    fn post_process(&self, bal: &mut Bk) {
        let queue = std::mem::take(&mut bal.queue);
        for &(n, root_side) in queue.iter().rev() {
            let Some(e) = self.bound_edges(bal, n, root_side).into_iter().find(|&e| {
                let o = self.ports[self.edges[e].src].node;
                let o = if o == n {
                    self.ports[self.edges[e].tgt].node
                } else {
                    o
                };
                bal.root[o] != bal.root[n] && self.nodes[o].layer != self.nodes[n].layer
            }) else {
                continue;
            };
            let root = bal.root[n];
            let (_, want) = self.straight_pos(bal, n, e);
            let delta = want - bal.y[root].unwrap_or(0.0);
            if delta.abs() < EPS {
                continue;
            }
            let mut members = vec![root];
            let mut c = bal.align[root];
            while c != root {
                members.push(c);
                c = bal.align[c];
            }
            let top = |v: usize| bal.y[v].unwrap_or(0.0) + bal.inner_shift[v];
            let ok = members.iter().all(|&v| {
                let layer = &self.layers[self.nodes[v].layer];
                let i = self.index[v];
                if delta > 0.0 {
                    match layer.get(i + 1) {
                        Some(&w) if !members.contains(&w) => {
                            top(v) + self.nodes[v].h + delta + self.vspace(v, w) <= top(w) + EPS
                        }
                        _ => true,
                    }
                } else {
                    match i.checked_sub(1).map(|j| layer[j]) {
                        Some(u) if !members.contains(&u) => {
                            top(u) + self.nodes[u].h + self.vspace(u, v) <= top(v) + delta + EPS
                        }
                        _ => true,
                    }
                }
            });
            if ok {
                for v in members {
                    bal.y[v] = Some(bal.y[v].unwrap_or(0.0) + delta);
                }
            }
        }
    }

    fn check_order(&self, bal: &Bk) -> bool {
        for layer in &self.layers {
            let mut prev_bottom = f64::NEG_INFINITY;
            for &v in layer {
                let top = bal.y[v].unwrap_or(0.0) + bal.inner_shift[v];
                if top < prev_bottom - 1e-3 {
                    return false;
                }
                prev_bottom = top + self.nodes[v].h;
            }
        }
        true
    }

    // -- Phase 5: layer placement and orthogonal edge routing --------------------

    /// Place the layers left to right, routing the edges between each pair of
    /// adjacent layers through routing slots. Returns the graph width.
    fn route_and_place_layers(&mut self) -> f64 {
        let sp = self.sp;
        let mut xpos = 0.0;
        let nl = self.layers.len();
        let mut bends: Vec<Vec<(f64, f64)>> = vec![Vec::new(); self.edges.len()];
        for li in 0..=nl {
            let left = li.checked_sub(1);
            if let Some(l) = left {
                xpos = self.place_layer(l, xpos);
            }
            let right = (li < nl).then_some(li);
            let start = if left.is_some() {
                xpos + sp.edge_node_layers
            } else {
                xpos
            };
            let slots = match left {
                Some(l) => self.route_gap(l, start, &mut bends),
                None => 0,
            };
            let is_ext = |l: Option<usize>| match l {
                None => true,
                Some(l) => self.layers[l]
                    .iter()
                    .all(|&v| matches!(self.nodes[v].k, K::ExtW | K::ExtE)),
            };
            let (le, re) = (is_ext(left), is_ext(right));
            if slots > 0 {
                let mut inc = sp.edge_node_layers + (slots as f64 - 1.0) * sp.edge_edge_layers;
                if right.is_some() {
                    inc += sp.edge_node_layers;
                }
                if inc < sp.node_node_layers && !le && !re {
                    inc = sp.node_node_layers;
                }
                xpos += inc;
            } else if !le && !re {
                xpos += sp.node_node_layers;
            }
        }
        self.bends = bends;
        xpos
    }

    /// ELK's `placeNodesHorizontally`: align each node in its layer by the
    /// ratio of its output ports (inputs-only → left, outputs-only → right).
    fn place_layer(&mut self, l: usize, xpos: f64) -> f64 {
        let layer = self.layers[l].clone();
        let size = layer
            .iter()
            .map(|&v| self.nodes[v].w + self.nodes[v].ml + self.nodes[v].mr)
            .fold(0.0_f64, f64::max);
        let max_ml = layer
            .iter()
            .map(|&v| self.nodes[v].ml)
            .fold(0.0_f64, f64::max);
        let max_mr = layer
            .iter()
            .map(|&v| self.nodes[v].mr)
            .fold(0.0_f64, f64::max);
        for &v in &layer {
            let (mut ins, mut outs) = (0usize, 0usize);
            for &p in &self.nodes[v].ports {
                if self.ports[p].edges.iter().any(|&e| self.edges[e].tgt == p) {
                    ins += 1;
                }
                if self.ports[p].edges.iter().any(|&e| self.edges[e].src == p) {
                    outs += 1;
                }
            }
            let ratio = if ins + outs == 0 {
                0.5
            } else {
                outs as f64 / (ins + outs) as f64
            };
            let n = &self.nodes[v];
            let mut x = (size - n.w) * ratio;
            if ratio > 0.5 {
                x -= max_mr * 2.0 * (ratio - 0.5);
            } else if ratio < 0.5 {
                x += max_ml * 2.0 * (0.5 - ratio);
            }
            if x < n.ml {
                x = n.ml;
            }
            if x > size - n.mr - n.w {
                x = size - n.mr - n.w;
            }
            self.nodes[v].x = xpos + x;
        }
        xpos + size
    }

    fn port_abs(&self, p: usize) -> (f64, f64) {
        let pt = &self.ports[p];
        let n = &self.nodes[pt.node];
        let x = match pt.side {
            Side::West => n.x - pt.offset,
            Side::East => n.x + n.w + pt.offset,
        };
        (x, n.y + pt.pos)
    }

    /// Route the edges leaving layer `l`; returns the number of slots used.
    fn route_gap(&self, l: usize, start: f64, bends: &mut [Vec<(f64, f64)>]) -> usize {
        // Edges between layer l and l+1.
        let es: Vec<usize> = self.layers[l]
            .iter()
            .flat_map(|&v| self.out_edges(v))
            .collect();
        if es.is_empty() {
            return 0;
        }
        // Hyperedge segments: ports joined by edges in this gap (union-find).
        let mut parent: Vec<usize> = (0..self.ports.len()).collect();
        fn find(p: &mut [usize], x: usize) -> usize {
            let mut r = x;
            while p[r] != r {
                r = p[r];
            }
            let mut c = x;
            while p[c] != r {
                let n = p[c];
                p[c] = r;
                c = n;
            }
            r
        }
        for &e in &es {
            let (a, b) = (
                find(&mut parent, self.edges[e].src),
                find(&mut parent, self.edges[e].tgt),
            );
            if a != b {
                parent[b] = a;
            }
        }
        let mut seg_of: Vec<(usize, usize)> = Vec::new(); // (root, seg idx)
        let mut segs: Vec<Seg> = Vec::new();
        let mut edge_seg = Vec::with_capacity(es.len());
        for &e in &es {
            let r = find(&mut parent, self.edges[e].src);
            let si = match seg_of.iter().find(|(root, _)| *root == r) {
                Some(&(_, si)) => si,
                None => {
                    segs.push(Seg::default());
                    seg_of.push((r, segs.len() - 1));
                    segs.len() - 1
                }
            };
            let (sy, ty) = (
                self.port_abs(self.edges[e].src).1,
                self.port_abs(self.edges[e].tgt).1,
            );
            push_unique(&mut segs[si].incoming, sy);
            push_unique(&mut segs[si].outgoing, ty);
            edge_seg.push(si);
        }
        for s in &mut segs {
            let all = s.incoming.iter().chain(&s.outgoing);
            s.start = all.clone().fold(f64::INFINITY, |a, &b| a.min(b));
            s.end = all.fold(f64::NEG_INFINITY, |a, &b| a.max(b));
        }
        let ranks = assign_slots(&segs, self.sp.edge_edge_layers);
        let mut slots = 0;
        for (si, s) in segs.iter().enumerate() {
            if s.end - s.start > EPS {
                slots = slots.max(ranks[si] + 1);
            }
        }
        for (k, &e) in es.iter().enumerate() {
            let s = &segs[edge_seg[k]];
            let (sy, ty) = (
                self.port_abs(self.edges[e].src).1,
                self.port_abs(self.edges[e].tgt).1,
            );
            if s.end - s.start <= EPS || (sy - ty).abs() <= EPS {
                continue;
            }
            let x = start + ranks[edge_seg[k]] as f64 * self.sp.edge_edge_layers;
            bends[e] = vec![(x, sy), (x, ty)];
        }
        slots
    }

    fn output(&self, input: &Input, width: f64) -> Output {
        let mut height = 0.0_f64;
        for n in &self.nodes {
            height = height.max(n.y + n.h);
        }
        let nodes = (0..input.nodes.len())
            .map(|v| (self.nodes[v].x, self.nodes[v].y))
            .collect();
        let mut edges = Vec::with_capacity(input.edges.len());
        for (i, ie) in input.edges.iter().enumerate() {
            if ie.src == ie.tgt {
                edges.push(self.self_loop(ie.src, ie.label));
                continue;
            }
            let chain = &self.chains[i];
            let mut pts = vec![self.port_abs(self.edges[chain[0]].src)];
            for (k, &e) in chain.iter().enumerate() {
                pts.extend(self.bends[e].iter().copied());
                let tp = self.edges[e].tgt;
                let tn = self.ports[tp].node;
                if k + 1 == chain.len() {
                    pts.push(self.port_abs(tp));
                } else if self.nodes[tn].k == K::LongEdge {
                    // ELK `unnecessaryBendpoints`: keep a point per dummy.
                    pts.push(self.port_abs(tp));
                }
            }
            if self.reversed[i] {
                pts.reverse();
            }
            let label = self.label_node[i].map(|d| (self.nodes[d].x, self.nodes[d].y));
            edges.push(Route { points: pts, label });
        }
        Output {
            nodes,
            edges,
            width,
            height,
        }
    }

    /// A small loop on the node's output side (ELK routes self-loops around
    /// a side of the node; one loop per node is all flowcharts need).
    fn self_loop(&self, v: usize, label: Option<(f64, f64)>) -> Route {
        let n = &self.nodes[v];
        let (x, y1, y2) = (n.x + n.w, n.y + n.h / 3.0, n.y + 2.0 * n.h / 3.0);
        let out = x + self.sp.edge_node_layers;
        Route {
            points: vec![(x, y1), (out, y1), (out, y2), (x, y2)],
            label: label.map(|(_, lh)| (out, (y1 + y2) / 2.0 - lh / 2.0)),
        }
    }
}

/// Per-graph scratch for one Brandes & Köpf run.
struct Bk {
    down: bool,
    right: bool,
    root: Vec<usize>,
    align: Vec<usize>,
    inner_shift: Vec<f64>,
    block_size: Vec<f64>,
    sink: Vec<usize>,
    shift: Vec<f64>,
    y: Vec<Option<f64>>,
    class_edges: Vec<(usize, usize, f64)>,
    /// Blocks already placed (threshold strategy).
    finished: Vec<bool>,
    /// Block ends waiting to be straightened after compaction.
    queue: Vec<(usize, bool)>,
}

impl Bk {
    fn new(n: usize, down: bool, right: bool) -> Bk {
        Bk {
            down,
            right,
            root: (0..n).collect(),
            align: (0..n).collect(),
            inner_shift: vec![0.0; n],
            block_size: vec![0.0; n],
            sink: (0..n).collect(),
            shift: vec![0.0; n],
            y: vec![None; n],
            class_edges: Vec::new(),
            finished: vec![false; n],
            queue: Vec::new(),
        }
    }

    /// ELK's `layoutSize`: extent of all blocks.
    fn size(&self, g: &G) -> f64 {
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for v in 0..g.nodes.len() {
            let y = self.y[v].unwrap_or(0.0);
            min = min.min(y);
            max = max.max(y + self.block_size[self.root[v]]);
        }
        if min.is_finite() {
            max - min
        } else {
            0.0
        }
    }
}

/// A hyperedge segment between two layers.
#[derive(Debug, Clone, Default)]
struct Seg {
    /// Port positions on the left layer.
    incoming: Vec<f64>,
    /// Port positions on the right layer.
    outgoing: Vec<f64>,
    start: f64,
    end: f64,
}

fn push_unique(v: &mut Vec<f64>, x: f64) {
    if !v.iter().any(|&y| (y - x).abs() < EPS) {
        v.push(x);
    }
}

fn count_crossings(coords: &[f64], start: f64, end: f64) -> usize {
    coords
        .iter()
        .filter(|&&c| c >= start - EPS && c <= end + EPS)
        .count()
}

fn count_conflicts(a: &[f64], b: &[f64], threshold: f64) -> usize {
    let mut n = 0;
    for &x in a {
        for &y in b {
            if (x - y).abs() < threshold {
                n += 1;
            }
        }
    }
    n
}

/// ELK's routing-slot assignment: order the segments of one layer gap so that
/// horizontal parts cross as few vertical parts as possible.
fn assign_slots(segs: &[Seg], edge_spacing: f64) -> Vec<usize> {
    const CROSSING_PENALTY: usize = 16;
    const CONFLICT_PENALTY: usize = 1;
    let n = segs.len();
    let threshold = 0.2 * edge_spacing;
    let straight = |s: &Seg| s.end - s.start <= EPS;
    // dep[a] contains b when a must take a lower slot than b.
    let mut deps: Vec<(usize, usize, usize)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&segs[i], &segs[j]);
            if straight(a) || straight(b) {
                continue;
            }
            let conf1 = count_conflicts(&a.outgoing, &b.incoming, threshold);
            let conf2 = count_conflicts(&b.outgoing, &a.incoming, threshold);
            let cross1 = count_crossings(&a.outgoing, b.start, b.end)
                + count_crossings(&b.incoming, a.start, a.end);
            let cross2 = count_crossings(&b.outgoing, a.start, a.end)
                + count_crossings(&a.incoming, b.start, b.end);
            let d1 = CONFLICT_PENALTY * conf1 + CROSSING_PENALTY * cross1;
            let d2 = CONFLICT_PENALTY * conf2 + CROSSING_PENALTY * cross2;
            if d1 < d2 {
                deps.push((i, j, d2 - d1));
            } else if d1 > d2 {
                deps.push((j, i, d1 - d2));
            } else if d1 > 0 {
                // Equal preference: keep the model order, deterministically.
                deps.push((i, j, 0));
            }
        }
    }
    // Break cycles (Eades' greedy heuristic, weighted), then rank by longest path.
    let order = greedy_order(n, &deps);
    let mut pos = vec![0usize; n];
    for (i, &v) in order.iter().enumerate() {
        pos[v] = i;
    }
    let mut rank = vec![0usize; n];
    for &v in &order {
        for &(a, b, _) in &deps {
            if a == v && pos[b] > pos[a] {
                rank[b] = rank[b].max(rank[a] + 1);
            }
        }
    }
    rank
}

/// Eades et al. greedy linear ordering of a weighted digraph.
fn greedy_order(n: usize, deps: &[(usize, usize, usize)]) -> Vec<usize> {
    let mut alive = vec![true; n];
    let mut left = Vec::new();
    let mut right = Vec::new();
    let w = |v: usize, alive: &[bool], out: bool| -> i64 {
        deps.iter()
            .filter(|&&(a, b, _)| alive[a] && alive[b] && if out { a == v } else { b == v })
            .map(|&(_, _, w)| w as i64 + 1)
            .sum()
    };
    let mut remaining = n;
    while remaining > 0 {
        let mut progress = true;
        while progress {
            progress = false;
            for v in 0..n {
                if alive[v] && w(v, &alive, true) == 0 {
                    alive[v] = false;
                    right.push(v);
                    remaining -= 1;
                    progress = true;
                }
            }
            for v in 0..n {
                if alive[v] && w(v, &alive, false) == 0 {
                    alive[v] = false;
                    left.push(v);
                    remaining -= 1;
                    progress = true;
                }
            }
        }
        if remaining == 0 {
            break;
        }
        let v = (0..n)
            .filter(|&v| alive[v])
            .max_by_key(|&v| {
                (
                    w(v, &alive, true) - w(v, &alive, false),
                    std::cmp::Reverse(v),
                )
            })
            .unwrap();
        alive[v] = false;
        left.push(v);
        remaining -= 1;
    }
    right.reverse();
    left.extend(right);
    left
}

/// Model-order key for MODEL_ORDER cycle breaking (external ports pinned).
fn order_key(n: &N) -> i64 {
    match n.k {
        K::ExtW => -1,
        K::ExtE => i64::MAX,
        _ => n.model as i64,
    }
}

/// ELK's `GreedyCycleBreaker`: returns, per edge, whether it is reversed.
fn greedy_cycle_breaking(nodes: &[N], edges: &[(usize, usize, usize)]) -> Vec<bool> {
    let n = nodes.len();
    let mut indeg = vec![0i64; n];
    let mut outdeg = vec![0i64; n];
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, &(_, u, v)) in edges.iter().enumerate() {
        outdeg[u] += 1;
        indeg[v] += 1;
        incident[u].push(k);
        incident[v].push(k);
    }
    let mut mark = vec![0i64; n];
    let mut sinks: VecDeque<usize> = VecDeque::new();
    let mut sources: VecDeque<usize> = VecDeque::new();
    for v in 0..n {
        if outdeg[v] == 0 {
            sinks.push_back(v);
        } else if indeg[v] == 0 {
            sources.push_back(v);
        }
    }
    let mut unprocessed = n;
    let (mut next_right, mut next_left) = (-1i64, 1i64);
    let mut rng = JavaRandom::new(1);
    let update = |v: usize,
                  mark: &[i64],
                  indeg: &mut [i64],
                  outdeg: &mut [i64],
                  sinks: &mut VecDeque<usize>,
                  sources: &mut VecDeque<usize>| {
        for &k in &incident[v] {
            let (_, a, b) = edges[k];
            let (other, other_is_target) = if a == v { (b, true) } else { (a, false) };
            if other == v || mark[other] != 0 {
                continue;
            }
            if other_is_target {
                indeg[other] -= 1;
                if indeg[other] <= 0 && outdeg[other] > 0 {
                    sources.push_back(other);
                }
            } else {
                outdeg[other] -= 1;
                if outdeg[other] <= 0 && indeg[other] > 0 {
                    sinks.push_back(other);
                }
            }
        }
    };
    while unprocessed > 0 {
        while let Some(s) = sinks.pop_front() {
            if mark[s] != 0 {
                continue;
            }
            mark[s] = next_right;
            next_right -= 1;
            update(s, &mark, &mut indeg, &mut outdeg, &mut sinks, &mut sources);
            unprocessed -= 1;
        }
        while let Some(s) = sources.pop_front() {
            if mark[s] != 0 {
                continue;
            }
            mark[s] = next_left;
            next_left += 1;
            update(s, &mark, &mut indeg, &mut outdeg, &mut sinks, &mut sources);
            unprocessed -= 1;
        }
        if unprocessed > 0 && sinks.is_empty() && sources.is_empty() {
            let mut max_flow = i64::MIN;
            let mut max_nodes: Vec<usize> = Vec::new();
            for v in 0..n {
                if mark[v] == 0 {
                    let flow = outdeg[v] - indeg[v];
                    if flow >= max_flow {
                        if flow > max_flow {
                            max_nodes.clear();
                            max_flow = flow;
                        }
                        max_nodes.push(v);
                    }
                }
            }
            let v = max_nodes[rng.next_int(max_nodes.len() as i64)];
            mark[v] = next_left;
            next_left += 1;
            update(v, &mark, &mut indeg, &mut outdeg, &mut sinks, &mut sources);
            unprocessed -= 1;
        }
    }
    let base = n as i64 + 1;
    for m in &mut mark {
        if *m < 0 {
            *m += base;
        }
    }
    edges.iter().map(|&(_, u, v)| mark[u] > mark[v]).collect()
}

/// Network-simplex layering (Gansner et al.) of the nodes `members` (global
/// ids into a graph of `n` nodes) over `edges` (minimum length 1, weight 1).
/// Each connected component is normalised to start at layer 0.
fn network_simplex(n: usize, members: &[usize], edges: &[(usize, usize)]) -> Vec<usize> {
    let mut rank = vec![0i64; n];
    let mut is_member = vec![false; n];
    for &v in members {
        is_member[v] = true;
    }
    // Connected components (undirected), in model order.
    let mut comp = vec![usize::MAX; n];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(u, v) in edges {
        adj[u].push(v);
        adj[v].push(u);
    }
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for &s in members {
        if comp[s] != usize::MAX {
            continue;
        }
        let c = comps.len();
        let mut stack = vec![s];
        comp[s] = c;
        let mut list = Vec::new();
        while let Some(v) = stack.pop() {
            list.push(v);
            for &w in &adj[v] {
                if is_member[w] && comp[w] == usize::MAX {
                    comp[w] = c;
                    stack.push(w);
                }
            }
        }
        list.sort_unstable();
        comps.push(list);
    }
    for list in comps {
        let local: Vec<(usize, usize)> = edges
            .iter()
            .copied()
            .filter(|&(u, _)| comp[u] == comp[list[0]])
            .collect();
        ns_component(&list, &local, &mut rank);
        let min = list.iter().map(|&v| rank[v]).min().unwrap_or(0);
        for &v in &list {
            rank[v] -= min;
        }
    }
    rank.into_iter().map(|r| r.max(0) as usize).collect()
}

fn ns_component(nodes: &[usize], edges: &[(usize, usize)], rank: &mut [i64]) {
    if nodes.len() < 2 || edges.is_empty() {
        for &v in nodes {
            rank[v] = 0;
        }
        return;
    }
    // Initial layering: longest path from the sources.
    let mut indeg: std::collections::HashMap<usize, usize> =
        nodes.iter().map(|&v| (v, 0)).collect();
    for &(_, v) in edges {
        *indeg.get_mut(&v).unwrap() += 1;
    }
    let mut queue: VecDeque<usize> = nodes.iter().copied().filter(|v| indeg[v] == 0).collect();
    for &v in nodes {
        rank[v] = 0;
    }
    while let Some(u) = queue.pop_front() {
        for &(a, b) in edges {
            if a == u {
                rank[b] = rank[b].max(rank[a] + 1);
                let d = indeg.get_mut(&b).unwrap();
                *d -= 1;
                if *d == 0 {
                    queue.push_back(b);
                }
            }
        }
    }
    let slack = |rank: &[i64], (u, v): (usize, usize)| rank[v] - rank[u] - 1;

    // Feasible tight spanning tree.
    let mut in_tree: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut tree: Vec<usize> = Vec::new(); // indices into edges
    in_tree.insert(nodes[0]);
    loop {
        // Grow with tight edges.
        let mut grew = true;
        while grew {
            grew = false;
            for (k, &(u, v)) in edges.iter().enumerate() {
                if in_tree.contains(&u) != in_tree.contains(&v) && slack(rank, (u, v)) == 0 {
                    in_tree.insert(u);
                    in_tree.insert(v);
                    tree.push(k);
                    grew = true;
                }
            }
        }
        if in_tree.len() >= nodes.len() {
            break;
        }
        let mut best: Option<(usize, i64)> = None;
        for (k, &(u, v)) in edges.iter().enumerate() {
            if in_tree.contains(&u) != in_tree.contains(&v) {
                let s = slack(rank, (u, v));
                if best.is_none_or(|(_, bs)| s < bs) {
                    best = Some((k, s));
                }
            }
        }
        let Some((k, s)) = best else { break };
        let (u, _) = edges[k];
        let delta = if in_tree.contains(&u) { s } else { -s };
        for &v in &in_tree {
            rank[v] += delta;
        }
    }

    // Iterative improvement.
    let component_of =
        |tree: &[usize], skip: usize, start: usize| -> std::collections::HashSet<usize> {
            let mut seen = std::collections::HashSet::new();
            seen.insert(start);
            let mut stack = vec![start];
            while let Some(x) = stack.pop() {
                for &t in tree {
                    if t == skip {
                        continue;
                    }
                    let (a, b) = edges[t];
                    let y = if a == x {
                        b
                    } else if b == x {
                        a
                    } else {
                        continue;
                    };
                    if seen.insert(y) {
                        stack.push(y);
                    }
                }
            }
            seen
        };
    for _ in 0..(nodes.len() * 4 + 20) {
        let mut leave: Option<(usize, std::collections::HashSet<usize>)> = None;
        for &t in &tree {
            let (u, _) = edges[t];
            let tail = component_of(&tree, t, u);
            let mut cut = 0i64;
            for &(a, b) in edges {
                match (tail.contains(&a), tail.contains(&b)) {
                    (true, false) => cut += 1,
                    (false, true) => cut -= 1,
                    _ => {}
                }
            }
            if cut < 0 {
                leave = Some((t, tail));
                break;
            }
        }
        let Some((t, tail)) = leave else { break };
        // Entering edge: head component -> tail component, minimum slack.
        let mut enter: Option<(usize, i64)> = None;
        for (k, &(a, b)) in edges.iter().enumerate() {
            if !tail.contains(&a) && tail.contains(&b) {
                let s = slack(rank, (a, b));
                if enter.is_none_or(|(_, bs)| s < bs) {
                    enter = Some((k, s));
                }
            }
        }
        let Some((f, s)) = enter else { break };
        // Exchange and make f tight by moving the tail component.
        tree.retain(|&x| x != t);
        tree.push(f);
        for &v in &tail {
            rank[v] -= s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_the_jdk() {
        // `new java.util.Random(1)` yields next(32) = -1155869325, 431529176,
        // so next(31) = 1569548985, 215764588.
        let mut r = JavaRandom::new(1);
        assert_eq!(r.next_int(6), 3);
        assert_eq!(r.next_int(6), 4);
        let mut r = JavaRandom::new(1);
        assert_eq!(r.next_int(16), 11); // 1569548985 · 16 >> 31
    }

    #[test]
    fn chain_is_laid_out_in_consecutive_layers() {
        let node = InNode {
            w: 40.0,
            h: 30.0,
            kind: NodeKind::Normal,
            ports: Vec::new(),
        };
        let edge = |src, tgt| InEdge {
            src,
            tgt,
            src_port: None,
            tgt_port: None,
            label: None,
        };
        let out = layout(&Input {
            nodes: vec![node.clone(), node.clone(), node],
            edges: vec![edge(0, 1), edge(1, 2)],
            spacing: Spacing::from_base(40.0),
            cycle_breaking: CycleBreaking::Greedy,
            merge_edges: false,
        });
        let xs: Vec<f64> = out.nodes.iter().map(|p| p.0).collect();
        assert!(xs[0] < xs[1] && xs[1] < xs[2], "{xs:?}");
        // Layers are spaced by node width + edgeNodeBetweenLayers (2 × 20).
        assert!((xs[1] - xs[0] - 80.0).abs() < 1e-9, "{xs:?}");
        assert!(out
            .nodes
            .iter()
            .all(|p| (p.1 - out.nodes[0].1).abs() < 1e-9));
    }
}
