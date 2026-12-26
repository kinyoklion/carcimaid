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

//! Counting the crossings between two neighbouring layers
//! (`AllCrossingsCounter`, `CrossingsCounter`, `HyperedgeCrossingsCounter`).

use super::graph::*;

/// A Fenwick tree over port positions.
struct Tree {
    sums: Vec<usize>,
    counts: Vec<usize>,
    size: usize,
}

impl Tree {
    fn new(n: usize) -> Self {
        Tree {
            sums: vec![0; n + 1],
            counts: vec![0; n],
            size: 0,
        }
    }

    fn add(&mut self, index: usize) {
        self.size += 1;
        self.counts[index] += 1;
        let mut i = index + 1;
        while i < self.sums.len() {
            self.sums[i] += 1;
            i = (i | (i - 1)) + 1;
        }
    }

    /// How many entries lie before `index`.
    fn rank(&self, index: usize) -> usize {
        let (mut i, mut sum) = (index, 0);
        while i > 0 {
            sum += self.sums[i];
            i &= i - 1;
        }
        sum
    }

    fn remove_all(&mut self, index: usize) {
        let n = std::mem::take(&mut self.counts[index]);
        self.size -= n;
        let mut i = index + 1;
        while n > 0 && i < self.sums.len() {
            self.sums[i] -= n;
            i = (i | (i - 1)) + 1;
        }
    }
}

/// Counts crossings in one graph's layers. Ports must have consecutive ids.
#[derive(Debug, Clone, Default)]
pub struct Counter {
    /// Whether several edges share a port between a layer and the next.
    hyperedges: Vec<bool>,
    ports: usize,
}

impl Counter {
    /// Numbers the ports of all nodes.
    pub fn new(a: &mut Arena, order: &[Vec<NodeId>]) -> Self {
        let mut c = Counter {
            hyperedges: vec![false; order.len()],
            ports: 0,
        };
        for (l, layer) in order.iter().enumerate() {
            for &n in layer {
                for i in 0..a.nodes[n].ports.len() {
                    let p = a.nodes[n].ports[i];
                    a.ports[p].id = c.ports;
                    c.ports += 1;
                    if a.degree(p) > 1 {
                        match a.ports[p].side {
                            Side::East => c.hyperedges[l] = true,
                            Side::West if l > 0 => c.hyperedges[l - 1] = true,
                            _ => {}
                        }
                    }
                }
            }
        }
        c
    }

    pub fn ports(&self) -> usize {
        self.ports
    }

    pub fn count(&self, a: &Arena, order: &[Vec<NodeId>]) -> usize {
        let (Some(first), Some(last)) = (order.first(), order.last()) else {
            return 0;
        };
        let mut sum = self.in_layer(a, first, Side::West) + self.in_layer(a, last, Side::East);
        for (l, pair) in order.windows(2).enumerate() {
            sum += if self.hyperedges[l] {
                hyperedge_crossings(a, &pair[0], &pair[1])
                    + self.in_layer(a, &pair[0], Side::East)
                    + self.in_layer(a, &pair[1], Side::West)
            } else {
                self.between(a, &pair[0], &pair[1])
            };
        }
        sum
    }

    fn between(&self, a: &Arena, left: &[NodeId], right: &[NodeId]) -> usize {
        let mut ports: Vec<PortId> = left
            .iter()
            .flat_map(|&n| a.side_ports(n, Side::East))
            .collect();
        ports.extend(
            right
                .iter()
                .rev()
                .flat_map(|&n| a.side_ports(n, Side::West)),
        );
        self.sweep(a, &ports, false)
    }

    fn in_layer(&self, a: &Arena, nodes: &[NodeId], side: Side) -> usize {
        let mut ports = vec![];
        for &n in nodes {
            let mut side_ports = a.side_ports(n, side);
            if side == Side::West {
                side_ports.reverse();
            }
            ports.extend(side_ports);
        }
        self.sweep(a, &ports, true)
    }

    fn sweep(&self, a: &Arena, ports: &[PortId], in_layer: bool) -> usize {
        // Ports outside the sweep keep a stale position in ELK; an edge to
        // one only occurs for sides that are not swept, which never count.
        let mut position = vec![0; self.ports];
        for (i, &p) in ports.iter().enumerate() {
            position[a.ports[p].id] = i;
        }
        let mut tree = Tree::new(ports.len());
        let mut crossings = 0;
        for (i, &p) in ports.iter().enumerate() {
            tree.remove_all(i);
            let mut ends = vec![];
            let mut leaving = 0;
            for e in a.connected(p) {
                let other = a.other_end(e, p);
                if in_layer && a.nodes[a.owner(other)].layer != a.nodes[a.owner(p)].layer {
                    leaving += 1;
                    continue;
                }
                let end = position[a.ports[other].id];
                if end > i {
                    crossings += tree.rank(end);
                    ends.push(end);
                }
            }
            crossings += tree.size * leaving;
            for end in ends {
                tree.add(end);
            }
        }
        crossings
    }
}

#[derive(Debug, Clone)]
struct Hyperedge {
    ports: Vec<PortId>,
    upper_left: usize,
    lower_left: usize,
    upper_right: usize,
    lower_right: usize,
}

/// Estimates crossings where edges share ports, treating connected edges as
/// one hyperedge spanning its corner ports.
fn hyperedge_crossings(a: &Arena, left: &[NodeId], right: &[NodeId]) -> usize {
    let crosses = |e: EdgeId| a.nodes[a.src_node(e)].layer != a.nodes[a.tgt_node(e)].layer;
    let mut position = std::collections::HashMap::new();
    let mut sources = 0;
    for &n in left {
        for &p in &a.nodes[n].ports {
            if a.ports[p].outgoing.iter().any(|&e| crosses(e)) {
                position.insert(p, sources);
                sources += 1;
            }
        }
    }
    let mut targets = 0;
    for &n in right {
        for &p in a.nodes[n].ports.iter().rev() {
            if a.ports[p].incoming.iter().any(|&e| crosses(e)) {
                position.insert(p, targets);
                targets += 1;
            }
        }
    }

    // Union the edges that share ports, keeping the order of creation.
    let mut edges: Vec<Option<Hyperedge>> = vec![];
    let mut of: std::collections::HashMap<PortId, usize> = std::collections::HashMap::new();
    for &n in left {
        for &s in &a.nodes[n].ports {
            for &e in &a.ports[s].outgoing {
                if !crosses(e) {
                    continue;
                }
                let t = a.tgt(e);
                match (of.get(&s).copied(), of.get(&t).copied()) {
                    (None, None) => {
                        let i = edges.len();
                        edges.push(Some(Hyperedge {
                            ports: vec![s, t],
                            upper_left: sources,
                            lower_left: 0,
                            upper_right: targets,
                            lower_right: 0,
                        }));
                        of.insert(s, i);
                        of.insert(t, i);
                    }
                    (None, Some(i)) => {
                        edges[i].as_mut().expect("live").ports.push(s);
                        of.insert(s, i);
                    }
                    (Some(i), None) => {
                        edges[i].as_mut().expect("live").ports.push(t);
                        of.insert(t, i);
                    }
                    (Some(i), Some(j)) if i != j => {
                        let other = edges[j].take().expect("live");
                        for &p in &other.ports {
                            of.insert(p, i);
                        }
                        edges[i].as_mut().expect("live").ports.extend(other.ports);
                    }
                    _ => {}
                }
            }
        }
    }
    let mut edges: Vec<Hyperedge> = edges.into_iter().flatten().collect();
    let left_layer = left.first().map(|&n| a.nodes[n].layer);
    for h in &mut edges {
        for &p in &h.ports {
            let at = position.get(&p).copied().unwrap_or(0);
            if Some(a.nodes[a.owner(p)].layer) == left_layer {
                h.upper_left = h.upper_left.min(at);
                h.lower_left = h.lower_left.max(at);
            } else {
                h.upper_right = h.upper_right.min(at);
                h.lower_right = h.lower_right.max(at);
            }
        }
    }
    edges.sort_by_key(|h| (h.upper_left, h.upper_right));

    // Inversions of the straight line between upper corners.
    let mut crossings = 0;
    for (i, h) in edges.iter().enumerate() {
        crossings += edges[..i]
            .iter()
            .filter(|o| o.upper_right > h.upper_right)
            .count();
    }
    // Overlaps of the hyperedges' extents on either side.
    crossings += overlaps(edges.iter().map(|h| (h.upper_left, h.lower_left)));
    crossings += overlaps(edges.iter().map(|h| (h.upper_right, h.lower_right)));
    crossings
}

fn overlaps(spans: impl Iterator<Item = (usize, usize)>) -> usize {
    // (position, opposite position, hyperedge, is the lower corner)
    let mut corners: Vec<(usize, usize, usize, bool)> = spans
        .enumerate()
        .flat_map(|(i, (upper, lower))| [(upper, lower, i, false), (lower, upper, i, true)])
        .collect();
    corners.sort_unstable();
    let (mut open, mut crossings) = (0usize, 0);
    for (.., lower) in corners {
        if lower {
            open = open.saturating_sub(1);
            crossings += open;
        } else {
            open += 1;
        }
    }
    crossings
}
