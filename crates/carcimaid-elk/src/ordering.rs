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

//! Phase 3, crossing minimisation: `LayerSweepCrossingMinimizer` with the
//! barycentre heuristic, sweeping through nested graphs, and the greedy
//! switch that follows it in graphs without nesting.

use super::crossings::Counter;
use super::graph::*;
use super::model_order::Relations;
use super::random::java_sort;
use std::cmp::Ordering;

/// Attempts with different random orders (ELK's thoroughness).
const TRIES: usize = 7;
/// Java's `0.07f` as the double GWT computes with.
const RANDOM_AMOUNT: f64 = 0.07000000029802322;
/// ELK's default `hierarchicalSweepiness`.
const SWEEPINESS: f64 = 0.1;
/// Graphs with fewer nodes than this get a greedy switch afterwards.
const GREEDY_SWITCH_BELOW: usize = 40;

#[derive(Debug, Clone, Default)]
struct State {
    weight: f64,
    degree: usize,
    barycenter: Option<f64>,
    visited: bool,
}

/// Node and port orders to go back to.
#[derive(Debug, Clone)]
struct Order {
    nodes: Vec<Vec<NodeId>>,
    ports: Vec<Vec<Vec<PortId>>>,
}

/// `GraphInfoHolder` and the heuristics' per-graph state.
#[derive(Debug)]
struct Info {
    graph: GraphId,
    order: Vec<Vec<NodeId>>,
    counter: Counter,
    children: Vec<GraphId>,
    /// Laid out before its parent rather than swept into.
    bottom_up: bool,
    greedy: bool,
    node_relative: bool,
    ranks: Vec<f64>,
    port_bary: Vec<f64>,
    positions: Vec<Vec<usize>>,
    states: Vec<Vec<State>>,
    current: Option<Order>,
    best: Option<Order>,
}

struct Sweeper<'a> {
    a: &'a mut Arena,
    root: GraphId,
    infos: Vec<Info>,
    /// Index into `infos` by graph.
    of: Vec<usize>,
    changed: Vec<usize>,
}

/// Orders the nodes and ports of `root` and all graphs nested in it.
pub fn minimize_crossings(a: &mut Arena, root: GraphId, hierarchical: bool) {
    run(a, root, hierarchical, false);
}

/// Swaps neighbours while that removes crossings.
pub fn greedy_switch(a: &mut Arena, g: GraphId, node_count: usize) {
    if node_count < GREEDY_SWITCH_BELOW {
        run(a, g, false, true);
    }
}

fn run(a: &mut Arena, root: GraphId, hierarchical: bool, greedy: bool) {
    let layers = &a.graphs[root].layers;
    let single = layers.len() == 1 && layers[0].nodes.len() == 1;
    if layers.iter().all(|l| l.nodes.is_empty()) || (single && !hierarchical) {
        return;
    }
    let seed = a.graphs[root].rng.next_long();
    let mut s = Sweeper {
        of: vec![0; a.graphs.len()],
        a,
        root,
        infos: vec![],
        changed: vec![],
    };
    let mut graphs = vec![root];
    let mut sweep_on = vec![];
    let mut i = 0;
    while i < graphs.len() {
        let info = Info::new(s.a, graphs[i], greedy);
        graphs.extend(&info.children);
        if info.bottom_up {
            sweep_on.insert(0, i);
        }
        s.of[graphs[i]] = i;
        s.infos.push(info);
        i += 1;
    }

    for i in sweep_on {
        if s.infos[i].order.is_empty() {
            continue;
        }
        if greedy {
            s.improve(i);
        } else {
            s.a.graphs[root].rng.set_seed(seed);
            s.changed.clear();
            s.try_orders(i);
        }
        s.order_parent_ports(i);
    }
    for info in &mut s.infos {
        let best = if greedy {
            info.current.take()
        } else {
            info.best.take()
        };
        if let Some(best) = best {
            best.transfer(s.a, info.graph);
        }
    }
}

impl Order {
    fn of(a: &Arena, nodes: &[Vec<NodeId>]) -> Self {
        let ports = nodes
            .iter()
            .map(|l| l.iter().map(|&n| a.nodes[n].ports.clone()).collect())
            .collect();
        Order {
            nodes: nodes.to_vec(),
            ports,
        }
    }

    fn transfer(self, a: &mut Arena, g: GraphId) {
        for (l, (nodes, ports)) in self.nodes.into_iter().zip(self.ports).enumerate() {
            for (i, (&n, ports)) in nodes.iter().zip(ports).enumerate() {
                let node = &mut a.nodes[n];
                node.id = i;
                node.ports = ports;
                node.port_con = node.port_con.max(PortCon::FixedOrder);
            }
            a.graphs[g].layers[l].nodes = nodes;
        }
    }
}

impl Info {
    fn new(a: &mut Arena, g: GraphId, greedy: bool) -> Self {
        let order = a.node_order(g);
        let node_relative = !greedy && a.graphs[g].rng.next_bool();
        for layer in &order {
            for (i, &n) in layer.iter().enumerate() {
                a.nodes[n].id = i;
            }
        }
        let counter = Counter::new(a, &order);
        let children = order
            .iter()
            .flatten()
            .filter_map(|&n| a.nodes[n].nested)
            .collect();
        let bottom_up = bottom_up(a, g, &order, greedy);
        Info {
            graph: g,
            children,
            bottom_up,
            greedy,
            node_relative,
            ranks: vec![0.0; counter.ports()],
            port_bary: vec![0.0; counter.ports()],
            positions: order.iter().map(|l| (0..l.len()).collect()).collect(),
            states: order
                .iter()
                .map(|l| vec![State::default(); l.len()])
                .collect(),
            counter,
            order,
            current: None,
            best: None,
        }
    }
}

/// `LayerSweepTypeDecider`: whether to finish `g` before its parent, because
/// more of its paths start at inner nodes than at its border.
fn bottom_up(a: &Arena, g: GraphId, order: &[Vec<NodeId>], greedy: bool) -> bool {
    let Some(parent) = a.graphs[g].parent else {
        return true;
    };
    let few = |side| a.side_ports(parent, side).len() < 2;
    if a.nodes[parent].port_con >= PortCon::FixedOrder || (few(Side::East) && few(Side::West)) {
        return true;
    }
    if greedy {
        return false;
    }

    #[derive(Clone, Copy, Default)]
    struct Paths {
        edges: i64,
        border: i64,
        random: i64,
    }
    let mut paths: Vec<Vec<Paths>> = order
        .iter()
        .map(|l| vec![Paths::default(); l.len()])
        .collect();
    let (mut to_random, mut to_border) = (0, 0);
    let connected = |n, side| a.side_ports(n, side).iter().any(|&p| a.degree(p) > 0);
    for &n in order.iter().flatten() {
        let (l, i) = (a.layer_of(n), a.nodes[n].id);
        if a.nodes[n].kind == Kind::ExternalPort {
            paths[l][i].border = 1;
            if a.nodes[n].ext_side == Side::East {
                to_border += paths[l][i].edges;
            }
        } else if !connected(n, Side::West) {
            paths[l][i].random = 1;
        } else if !connected(n, Side::East) {
            to_random += paths[l][i].edges;
        }
        for e in a.node_out(n) {
            let own = paths[l][i];
            to_random += own.random;
            to_border += own.border;
            let t = a.tgt_node(e);
            let target = &mut paths[a.layer_of(t)][a.nodes[t].id];
            target.border += own.border;
            target.random += own.random;
            target.edges += own.edges + 1;
        }
    }
    let all = (to_random + to_border) as f64;
    all == 0.0 || (to_random - to_border) as f64 / all >= SWEEPINESS
}

fn first_index(forward: bool, len: usize) -> usize {
    if forward {
        0
    } else {
        len - 1
    }
}

impl Sweeper<'_> {
    /// Tries several random orders and keeps the one with fewest crossings.
    fn try_orders(&mut self, i: usize) {
        let g = self.infos[i].graph;
        if self.a.graphs[g].opts.model_order != ModelOrder::None {
            self.a.graphs[g].first_try = true;
        }
        let mut best = usize::MAX;
        for _ in 0..TRIES {
            let crossings = self.minimize(i);
            if crossings < best {
                best = crossings;
                for &c in &self.changed {
                    self.infos[c].best = self.infos[c].current.clone();
                }
                if best == 0 {
                    break;
                }
            }
        }
    }

    fn minimize(&mut self, i: usize) -> usize {
        let g = self.infos[i].graph;
        let mut forward = self.a.graphs[self.root].rng.next_bool();
        // ELK means to sweep the declared order both ways, but keeps the flag
        // for the second try under the name of the first, so there is only one.
        let first = std::mem::take(&mut self.a.graphs[g].first_try);
        if first && self.count(i) == 0 {
            return 0;
        }
        if first {
            forward = true;
        } else {
            self.randomize_first_layer(i, forward);
        }
        self.a.graphs[g].first_try = first;
        self.sweep(i, forward, true);
        self.a.graphs[g].first_try = false;
        let mut crossings = self.count(i);
        loop {
            self.remember();
            if crossings == 0 {
                return 0;
            }
            forward = !forward;
            let old = crossings;
            self.sweep(i, forward, false);
            crossings = self.count(i);
            if old <= crossings {
                return old;
            }
        }
    }

    /// The greedy switch only ever improves, so it runs until it is done.
    fn improve(&mut self, i: usize) {
        let mut forward = self.a.graphs[self.root].rng.next_bool();
        loop {
            let len = self.infos[i].order.len();
            let mut improved = self.switch(i, first_index(forward, len), false);
            improved |= self.sweep(i, forward, false);
            if !improved {
                break;
            }
            forward = !forward;
        }
        self.remember();
    }

    fn remember(&mut self) {
        for &c in &self.changed {
            let order = Order::of(self.a, &self.infos[c].order);
            self.infos[c].current = Some(order);
        }
    }

    fn count(&self, i: usize) -> usize {
        let info = &self.infos[i];
        let children = info.children.iter().map(|&c| self.of[c]);
        let nested: usize = children
            .filter(|&c| !self.infos[c].bottom_up)
            .map(|c| self.count(c))
            .sum();
        info.counter.count(self.a, &info.order) + nested
    }

    fn sweep(&mut self, i: usize, forward: bool, first_sweep: bool) -> bool {
        let g = self.infos[i].graph;
        let len = self.infos[i].order.len();
        let mut improved = false;
        for step in 0..len {
            let l = if forward { step } else { len - 1 - step };
            if step > 0 {
                if self.infos[i].greedy {
                    improved |= self.switch(i, l, true);
                } else {
                    let graph = &self.a.graphs[g];
                    let first = first_sweep && !graph.first_try;
                    self.order_layer(i, l, forward, first);
                }
            }
            if !self.infos[i].greedy {
                self.distribute_ports(i, l, forward);
            }
            for n in self.infos[i].order[l].clone() {
                let nested = self.a.nodes[n].nested.map(|g| self.of[g]);
                if let Some(nested) = nested.filter(|&i| !self.infos[i].bottom_up) {
                    improved |= self.sweep_nested(nested, n, forward, first_sweep);
                }
            }
        }
        if !self.changed.contains(&i) {
            self.changed.push(i);
        }
        improved
    }

    /// Sweeps through a nested graph, carrying the parent's port order in on
    /// one side and out on the other.
    fn sweep_nested(&mut self, i: usize, node: NodeId, forward: bool, first_sweep: bool) -> bool {
        let start = first_index(forward, self.infos[i].order.len());
        let first = self.infos[i].order[start][0];
        if self.a.nodes[first].kind == Kind::ExternalPort {
            let side = if forward { Side::West } else { Side::East };
            let mut ports = self.a.side_ports(node, side);
            if side == Side::West {
                ports.reverse();
            }
            self.infos[i].order[start] = ports
                .iter()
                .filter_map(|&p| self.a.ports[p].dummy)
                .collect();
        } else {
            self.randomize_first_layer(i, forward);
        }
        let improved = self.sweep(i, forward, first_sweep);
        let last = self.infos[i].order[first_index(!forward, self.infos[i].order.len())].clone();
        self.sort_parent_ports(&last, node, forward);
        improved
    }

    /// Orders the ports of `parent` like the external port dummies in the
    /// last layer swept.
    fn sort_parent_ports(&mut self, layer: &[NodeId], parent: NodeId, east: bool) {
        let side = if east { Side::East } else { Side::West };
        let mut dummies: Box<dyn Iterator<Item = &NodeId>> = if east {
            Box::new(layer.iter())
        } else {
            Box::new(layer.iter().rev())
        };
        let first = if east { layer.first() } else { layer.last() };
        if first.is_none_or(|&n| self.a.nodes[n].kind != Kind::ExternalPort) {
            return;
        }
        for i in 0..self.a.nodes[parent].ports.len() {
            let p = self.a.nodes[parent].ports[i];
            if self.a.ports[p].side == side && self.a.ports[p].dummy.is_some() {
                if let Some(port) = dummies.next().and_then(|&d| self.a.nodes[d].ext_port) {
                    self.a.nodes[parent].ports[i] = port;
                }
            }
        }
    }

    /// Fixes the ports of the parent once a graph is ordered on its own.
    fn order_parent_ports(&mut self, i: usize) {
        let info = &self.infos[i];
        let g = info.graph;
        let Some(parent) = self.a.graphs[g].parent else {
            return;
        };
        if !self.a.graphs[g].flags.external_ports {
            return;
        }
        let best = if info.greedy {
            &info.current
        } else {
            &info.best
        };
        let Some(best) = best else {
            return;
        };
        let (Some(first), Some(last)) = (best.nodes.first().cloned(), best.nodes.last().cloned())
        else {
            return;
        };
        self.sort_parent_ports(&last, parent, true);
        self.sort_parent_ports(&first, parent, false);
        self.a.nodes[parent].port_con = PortCon::FixedOrder;
    }

    // ----- Barycentre heuristic -----

    fn randomize_first_layer(&mut self, i: usize, forward: bool) {
        let l = first_index(forward, self.infos[i].order.len());
        let g = self.infos[i].graph;
        for j in 0..self.infos[i].order[l].len() {
            let n = self.infos[i].order[l][j];
            let value = self.a.graphs[g].rng.next_double();
            self.infos[i].states[l][self.a.nodes[n].id] = State {
                weight: value,
                degree: 1,
                barycenter: Some(value),
                visited: false,
            };
        }
        self.sort_layer(i, l);
    }

    fn order_layer(&mut self, i: usize, l: usize, forward: bool, first_sweep: bool) {
        let g = self.infos[i].graph;
        let fixed = if forward { l - 1 } else { l + 1 };
        self.rank_ports(i, fixed, forward);
        let layer = self.infos[i].order[l].clone();
        let ordered = !first_sweep || self.a.nodes[layer[0]].kind == Kind::ExternalPort;
        for &n in &layer {
            self.infos[i].states[l][self.a.nodes[n].id].visited = false;
        }
        for &n in &layer {
            self.barycenter(i, l, n, forward);
        }
        let ids: Vec<usize> = layer.iter().map(|&n| self.a.nodes[n].id).collect();
        let states = &mut self.infos[i].states[l];
        let set = |state: &mut State, value| {
            state.barycenter = Some(value);
            state.weight = value;
            state.degree = 1;
        };
        if ordered {
            // Unconnected nodes stay between their neighbours.
            let mut last = -1.0;
            for at in 0..ids.len() {
                let value = states[ids[at]].barycenter.unwrap_or_else(|| {
                    let next = ids[at + 1..].iter().find_map(|&x| states[x].barycenter);
                    let value = (last + next.unwrap_or(last + 1.0)) / 2.0;
                    set(&mut states[ids[at]], value);
                    value
                });
                last = value;
            }
        } else {
            let max = ids
                .iter()
                .filter_map(|&x| states[x].barycenter)
                .fold(0.0, f64::max)
                + 2.0;
            for &x in &ids {
                if states[x].barycenter.is_none() {
                    let value = self.a.graphs[g].rng.next_float() * max - 1.0;
                    set(&mut states[x], value);
                }
            }
        }
        self.sort_layer(i, l);
    }

    fn barycenter(&mut self, i: usize, l: usize, n: NodeId, forward: bool) {
        let id = self.a.nodes[n].id;
        if self.infos[i].states[l][id].visited {
            return;
        }
        let mut state = State {
            visited: true,
            ..State::default()
        };
        self.infos[i].states[l][id] = state.clone();
        for p in self.a.nodes[n].ports.clone() {
            let port = &self.a.ports[p];
            let edges = if forward {
                port.incoming.clone()
            } else {
                port.outgoing.clone()
            };
            for e in edges {
                let fixed = if forward {
                    self.a.src(e)
                } else {
                    self.a.tgt(e)
                };
                let node = self.a.owner(fixed);
                if self.a.nodes[node].layer != Some(l) {
                    state.weight += self.infos[i].ranks[self.a.ports[fixed].id];
                    state.degree += 1;
                } else if node != n {
                    self.barycenter(i, l, node, forward);
                    let other = &self.infos[i].states[l][self.a.nodes[node].id];
                    state.degree += other.degree;
                    state.weight += other.weight;
                }
            }
        }
        if state.degree > 0 {
            let g = self.infos[i].graph;
            let jitter = self.a.graphs[g].rng.next_float() * RANDOM_AMOUNT - RANDOM_AMOUNT / 2.0;
            state.weight += jitter;
            state.barycenter = Some(state.weight / state.degree as f64);
        }
        self.infos[i].states[l][id] = state;
    }

    fn sort_layer(&mut self, i: usize, l: usize) {
        let a = &*self.a;
        let info = &mut self.infos[i];
        let states = &info.states[l];
        let value = |n: NodeId| states[a.nodes[n].id].barycenter.unwrap_or(f64::INFINITY);
        let layer = &mut info.order[l];
        if !a.graphs[info.graph].opts.force_node_model_order {
            java_sort(layer, &mut |m, n| value(m).total_cmp(&value(n)));
            return;
        }
        // Nodes with a model order keep it, dummies go by barycentre. ELK
        // records these relations the wrong way round.
        let mut known = Relations::default();
        let mut compare = |m: NodeId, n: NodeId| {
            if let Some(o) = known.known(m, n, true) {
                return o;
            }
            let order = match (a.nodes[m].model_order, a.nodes[n].model_order) {
                (Some(x), Some(y)) => x.cmp(&y),
                _ => value(m).total_cmp(&value(n)),
            };
            match order {
                Ordering::Less => known.add(m, n),
                Ordering::Greater => known.add(n, m),
                Ordering::Equal => {}
            }
            order
        };
        for x in 1..layer.len() {
            let n = layer[x];
            let mut j = x;
            while j > 0 && compare(layer[j - 1], n).is_gt() {
                layer[j] = layer[j - 1];
                j -= 1;
            }
            layer[j] = n;
        }
    }

    // ----- Port distribution -----

    /// Ranks the ports of a layer that face the next one in the sweep.
    fn rank_ports(&mut self, i: usize, l: usize, outputs: bool) {
        let a = &*self.a;
        let info = &mut self.infos[i];
        let mut rank = 0.0;
        for &n in &info.order[l] {
            let used = |&&p: &&PortId| {
                let port = &a.ports[p];
                !if outputs {
                    &port.outgoing
                } else {
                    &port.incoming
                }
                .is_empty()
            };
            let ports: Vec<PortId> = a.nodes[n].ports.iter().filter(used).copied().collect();
            let count = ports.len() as f64;
            let step = if info.node_relative {
                1.0 / (count + 1.0)
            } else {
                1.0
            };
            if outputs {
                let mut pos = rank + step;
                for p in ports {
                    info.ranks[a.ports[p].id] = pos;
                    pos += step;
                }
            } else {
                // Inputs are listed bottom to top.
                let mut pos = if info.node_relative {
                    rank + 1.0 - step
                } else {
                    rank + count
                };
                for p in ports {
                    info.ranks[a.ports[p].id] = pos;
                    pos -= step;
                }
            }
            rank += if info.node_relative { 1.0 } else { count };
        }
    }

    fn distribute_ports(&mut self, i: usize, l: usize, forward: bool) {
        for at in 0..self.infos[i].order[l].len() {
            let n = self.infos[i].order[l][at];
            self.infos[i].positions[l][self.a.nodes[n].id] = at;
        }
        let (side, opposed) = if forward {
            (Side::West, Side::East)
        } else {
            (Side::East, Side::West)
        };
        let layer = self.infos[i].order[l].clone();
        if l == first_index(forward, self.infos[i].order.len()) {
            for n in layer {
                self.sort_ports(i, n, side);
            }
            return;
        }
        let fixed = if forward { l - 1 } else { l + 1 };
        self.rank_ports(i, fixed, forward);
        for n in layer {
            self.sort_ports(i, n, side);
        }
        self.rank_ports(i, l, !forward);
        for n in self.infos[i].order[fixed].clone() {
            if self.a.nodes[n].nested.is_none() {
                self.sort_ports(i, n, opposed);
            }
        }
    }

    fn sort_ports(&mut self, i: usize, n: NodeId, side: Side) {
        let a = &*self.a;
        if a.nodes[n].port_con >= PortCon::FixedOrder {
            return;
        }
        let info = &mut self.infos[i];
        let l = a.layer_of(n);
        let mut in_layer = vec![];
        let (mut min, mut max) = (0.0f64, 0.0f64);
        for p in a.side_ports(n, side) {
            let port = &a.ports[p];
            let same = |p: PortId| a.nodes[a.owner(p)].layer == Some(l);
            if a.connected(p).any(|e| same(a.other_end(e, p))) {
                in_layer.push(p);
                continue;
            }
            let rank = |p: PortId| info.ranks[a.ports[p].id];
            let mut sum = 0.0;
            for &e in &port.outgoing {
                sum += rank(a.tgt(e));
            }
            for &e in &port.incoming {
                sum -= rank(a.src(e));
            }
            if a.degree(p) > 0 {
                let value = sum / a.degree(p) as f64;
                info.port_bary[port.id] = value;
                min = min.min(value);
                max = max.max(value);
            }
        }
        // Edges within the layer leave above or below the others.
        let position = |n: NodeId| info.positions[l][a.nodes[n].id];
        let own = (position(n) + 1) as f64;
        let size = (a.graphs[info.graph].layers[l].nodes.len() + 1) as f64;
        for p in in_layer {
            let others: Vec<NodeId> = a
                .connected(p)
                .map(|e| a.owner(a.other_end(e, p)))
                .filter(|&o| a.nodes[o].layer == Some(l))
                .collect();
            let sum: usize = others.iter().map(|&o| position(o) + 1).sum();
            let value = sum as f64 / others.len() as f64;
            info.port_bary[a.ports[p].id] = match (side == Side::East, value < own) {
                (true, true) => min - value,
                (true, false) => max + (size - value),
                (false, true) => max + value,
                (false, false) => min - (size - value),
            };
        }
        let mut ports = a.nodes[n].ports.clone();
        java_sort(&mut ports, &mut |p, q| {
            let (p, q) = (&a.ports[p], &a.ports[q]);
            p.side.cmp(&q.side).then_with(|| {
                let (x, y) = (info.port_bary[p.id], info.port_bary[q.id]);
                // Zero means the port was not ranked.
                match (x == 0.0, y == 0.0) {
                    (true, true) => Ordering::Equal,
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    _ => x.total_cmp(&y),
                }
            })
        });
        self.a.nodes[n].ports = ports;
    }

    // ----- Greedy switch -----

    /// Swaps neighbours in a layer where that saves crossings, once or until
    /// nothing improves.
    fn switch(&mut self, i: usize, l: usize, repeat: bool) -> bool {
        let a = &*self.a;
        let order = &mut self.infos[i].order;
        let mut position = std::collections::HashMap::new();
        if l > 0 {
            for p in order[l - 1]
                .iter()
                .flat_map(|&n| a.side_ports(n, Side::East))
            {
                position.insert(p, position.len());
            }
        }
        if l + 1 < order.len() {
            let west = |&n: &NodeId| a.side_ports(n, Side::West).into_iter().rev();
            for (at, p) in order[l + 1].iter().flat_map(west).enumerate() {
                position.insert(p, at);
            }
        }
        let ends: std::collections::HashMap<NodeId, [Vec<usize>; 2]> = order[l]
            .iter()
            .map(|&n| {
                let at = |p| position.get(&p).copied();
                let west = a
                    .node_in(n)
                    .into_iter()
                    .filter_map(|e| at(a.src(e)))
                    .collect();
                let east = a
                    .node_out(n)
                    .into_iter()
                    .filter_map(|e| at(a.tgt(e)))
                    .collect();
                (n, [west, east])
            })
            .collect();
        let crossings = |upper: NodeId, lower: NodeId| -> usize {
            let pairs = ends[&upper].iter().zip(&ends[&lower]);
            pairs
                .map(|(u, l)| {
                    u.iter()
                        .map(|x| l.iter().filter(|&y| y < x).count())
                        .sum::<usize>()
                })
                .sum()
        };
        let mut improved = false;
        loop {
            let mut switched = false;
            for at in 1..order[l].len() {
                let (upper, lower) = (order[l][at - 1], order[l][at]);
                if crossings(upper, lower) > crossings(lower, upper) {
                    order[l].swap(at - 1, at);
                    switched = true;
                }
            }
            improved |= switched;
            if !switched || !repeat {
                return improved;
            }
        }
    }
}
