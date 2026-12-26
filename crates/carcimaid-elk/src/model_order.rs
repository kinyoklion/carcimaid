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

//! Sorting nodes and ports by the order they were declared in
//! (`SortByInputModelProcessor`), and `PortListSorter`.

use super::graph::*;
use super::random::java_sort;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// The relations comparisons established so far. ELK's comparators consult
/// them to stay consistent within one sort.
#[derive(Debug, Default)]
pub struct Relations {
    bigger: HashMap<usize, HashSet<usize>>,
    smaller: HashMap<usize, HashSet<usize>>,
}

impl Relations {
    /// What is known about `a` against `b`. `strict` selects the variant that
    /// checks the last case correctly.
    pub fn known(&mut self, a: usize, b: usize, strict: bool) -> Option<Ordering> {
        let has =
            |m: &mut HashMap<usize, HashSet<usize>>, x, y| m.entry(x).or_default().contains(&y);
        if has(&mut self.bigger, a, b) {
            return Some(Ordering::Greater);
        }
        if has(&mut self.bigger, b, a) {
            return Some(Ordering::Less);
        }
        if has(&mut self.smaller, a, b) {
            return Some(Ordering::Less);
        }
        self.smaller.entry(b).or_default();
        let last = if strict {
            &mut self.smaller
        } else {
            &mut self.bigger
        };
        has(last, b, a).then_some(Ordering::Greater)
    }

    pub fn add(&mut self, bigger: usize, smaller: usize) {
        self.bigger.entry(bigger).or_default().insert(smaller);
        self.smaller.entry(smaller).or_default().insert(bigger);
        let below = self.bigger.entry(smaller).or_default().clone();
        let above = self.smaller.entry(bigger).or_default().clone();
        for x in &below {
            self.bigger.entry(bigger).or_default().insert(*x);
            let s = self.smaller.entry(*x).or_default();
            s.insert(bigger);
            s.extend(&above);
        }
        for x in &above {
            self.smaller.entry(smaller).or_default().insert(*x);
            let s = self.bigger.entry(*x).or_default();
            s.insert(smaller);
            s.extend(&below);
        }
    }

    /// Records and returns `order`; equal elements count as ascending.
    fn note(&mut self, a: usize, b: usize, order: Ordering) -> Ordering {
        if order.is_gt() {
            self.add(a, b)
        } else {
            self.add(b, a)
        }
        order
    }
}

/// `PortListSorter`: ports clockwise by side, westward ones bottom to top.
pub fn sort_port_lists(a: &mut Arena, g: GraphId) {
    for n in a.layer_nodes(g) {
        let mut ports = std::mem::take(&mut a.nodes[n].ports);
        ports.sort_by_key(|&p| a.ports[p].side);
        if a.nodes[n].port_con == PortCon::FixedSide && ports.len() > 1 {
            for side in [Side::South, Side::West] {
                let (lo, hi) = side_range(a, &ports, side);
                // ELK leaves two ports alone.
                if hi > lo + 2 {
                    ports[lo..hi].reverse();
                }
            }
        }
        a.nodes[n].ports = ports;
    }
}

/// ELK's `findPortSideRange`, whose upper end runs to the last port once the
/// side was found, excluding that port.
fn side_range(a: &Arena, ports: &[PortId], side: Side) -> (usize, usize) {
    let mut lo = 0;
    while lo < ports.len() - 1 && a.ports[ports[lo]].side < side {
        lo += 1;
    }
    let hi = if a.ports[ports[lo]].side <= side {
        ports.len() - 1
    } else {
        lo
    };
    (lo, hi)
}

/// `SortByInputModelProcessor`.
pub fn sort_by_model_order(a: &mut Arena, g: GraphId) {
    let strategy = a.graphs[g].opts.model_order;
    for l in 0..a.graphs[g].layers.len() {
        let previous = a.graphs[g].layers[l.saturating_sub(1)].nodes.clone();
        let mut nodes = a.graphs[g].layers[l].nodes.clone();
        for &n in &nodes {
            if a.nodes[n].port_con >= PortCon::FixedOrder {
                continue;
            }
            let targets = target_orders(a, n);
            let mut ports = std::mem::take(&mut a.nodes[n].ports);
            let mut known = Relations::default();
            java_sort(&mut ports, &mut |p, q| {
                compare_ports(a, strategy, &previous, &targets, &mut known, p, q)
            });
            a.nodes[n].ports = ports;
        }
        let mut known = Relations::default();
        java_sort(&mut nodes, &mut |m, n| {
            compare_nodes(a, strategy, &previous, &mut known, m, n)
        });
        a.graphs[g].layers[l].nodes = nodes;
    }
}

/// The lowest model order of the edges to each node this one leads to.
fn target_orders(a: &mut Arena, n: NodeId) -> HashMap<NodeId, i32> {
    let mut orders = HashMap::new();
    for p in a.nodes[n].ports.clone() {
        let Some(&e) = a.ports[p].outgoing.first() else {
            continue;
        };
        let target = final_target(a, e);
        a.ports[p].target_node = target;
        if let Some(t) = target.filter(|_| !a.edges[e].reversed) {
            let order = a.edges[e].model_order;
            orders
                .entry(t)
                .and_modify(|o: &mut i32| *o = order.min(*o))
                .or_insert(order);
        }
    }
    orders
}

/// The node an edge ends at, looking through dummy nodes.
fn final_target(a: &Arena, mut e: EdgeId) -> Option<NodeId> {
    loop {
        let n = a.tgt_node(e);
        if let Some(t) = a.nodes[n].long_target {
            return a.ports[t].node;
        }
        if a.nodes[n].kind == Kind::Normal {
            return Some(n);
        }
        e = *a.node_out(n).first()?;
    }
}

fn compare_ports(
    a: &Arena,
    strategy: ModelOrder,
    previous: &[NodeId],
    targets: &HashMap<NodeId, i32>,
    known: &mut Relations,
    p: PortId,
    q: PortId,
) -> Ordering {
    if let Some(o) = known.known(p, q, false) {
        return o;
    }
    let (pp, qp) = (&a.ports[p], &a.ports[q]);
    if pp.side != qp.side {
        return known.note(p, q, pp.side.cmp(&qp.side));
    }
    if let (Some(&pe), Some(&qe)) = (pp.incoming.first(), qp.incoming.first()) {
        let (pn, qn) = (a.src_node(pe), a.src_node(qe));
        if pn == qn {
            return known.note(p, q, a.edges[pe].model_order.cmp(&a.edges[qe].model_order));
        }
        // Inputs are listed bottom to top, so an upper source sorts later.
        for &n in previous {
            if n == pn {
                return known.note(p, q, Ordering::Greater);
            } else if n == qn {
                return known.note(p, q, Ordering::Less);
            }
        }
    }
    if let (Some(&pe), Some(&qe)) = (pp.outgoing.first(), qp.outgoing.first()) {
        let order = |t: Option<NodeId>| t.and_then(|t| a.nodes[t].model_order);
        if strategy == ModelOrder::PreferNodes {
            if let (Some(x), Some(y)) = (order(pp.target_node), order(qp.target_node)) {
                return known.note(p, q, x.cmp(&y));
            }
        }
        // ELK reads the first port's edge for both, so only the targets'
        // orders and reversed edges can tell the ports apart.
        let (mut x, mut y) = (a.edges[pe].model_order, a.edges[pe].model_order);
        if pp.target_node.is_some() && pp.target_node == qp.target_node {
            let order = match (a.edges[pe].reversed, a.edges[qe].reversed) {
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                _ => x.cmp(&y),
            };
            return known.note(p, q, order);
        }
        if let Some(&o) = pp.target_node.and_then(|t| targets.get(&t)) {
            x = o;
        }
        if let Some(&o) = qp.target_node.and_then(|t| targets.get(&t)) {
            y = o;
        }
        return known.note(p, q, x.cmp(&y));
    }
    let order = if !pp.incoming.is_empty() && !qp.outgoing.is_empty() {
        Ordering::Greater
    } else {
        Ordering::Less
    };
    known.note(p, q, order)
}

pub fn compare_nodes(
    a: &Arena,
    strategy: ModelOrder,
    previous: &[NodeId],
    known: &mut Relations,
    m: NodeId,
    n: NodeId,
) -> Ordering {
    if let Some(o) = known.known(m, n, false) {
        return o;
    }
    let (mo, no) = (a.nodes[m].model_order, a.nodes[n].model_order);
    if strategy != ModelOrder::PreferEdges {
        if let (Some(x), Some(y)) = (mo, no) {
            return known.note(m, n, x.cmp(&y));
        }
    }
    // Compare where the last ports with an edge from another layer come from.
    let source = |n: NodeId| {
        let ports = a.nodes[n].ports.iter().rev();
        ports
            .filter_map(|&p| a.ports[p].incoming.first())
            .map(|&e| a.src(e))
            .find(|&p| a.nodes[a.owner(p)].layer != a.nodes[n].layer)
    };
    if let (Some(mp), Some(np)) = (source(m), source(n)) {
        let (mn, nn) = (a.owner(mp), a.owner(np));
        if mn == nn {
            for &p in &a.nodes[mn].ports {
                if p == mp {
                    return known.note(m, n, Ordering::Less);
                } else if p == np {
                    return known.note(m, n, Ordering::Greater);
                }
            }
        }
        for &x in previous {
            if x == mn {
                return known.note(m, n, Ordering::Less);
            } else if x == nn {
                return known.note(m, n, Ordering::Greater);
            }
        }
    }
    if let (Some(x), Some(y)) = (mo, no) {
        return known.note(m, n, x.cmp(&y));
    }
    // Dummies without incoming edges go over the others.
    let first_edge = |n: NodeId| {
        let mut ports = a.nodes[n].ports.iter();
        ports
            .find_map(|&p| a.ports[p].incoming.first())
            .map_or(i32::MAX, |&e| a.edges[e].model_order)
    };
    known.note(m, n, first_edge(m).cmp(&first_edge(n)))
}
