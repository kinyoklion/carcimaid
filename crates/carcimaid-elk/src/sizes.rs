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

//! Port positions, margins and the dummy nodes of edge labels, all of which
//! must be settled before nodes are placed (`LabelAndNodeSizeProcessor`,
//! `InnermostNodeMarginCalculator`, `LabelDummySwitcher`,
//! `LabelSideSelector`, `HyperedgeDummyMerger`).

use super::graph::*;

/// Spreads the ports of ordinary nodes along their sides.
pub fn place_ports(a: &mut Arena, g: GraphId) {
    for n in a.layer_nodes(g) {
        if a.nodes[n].kind != Kind::Normal {
            continue;
        }
        let size = a.nodes[n].size;
        if a.nodes[n].port_con == PortCon::FixedPos {
            // Ports made for merged edges are not on the final border yet.
            for p in a.side_ports(n, Side::East) {
                a.ports[p].pos.x = size.x + a.ports[p].border_offset.unwrap_or(0.0);
            }
            continue;
        }
        for side in [Side::North, Side::East, Side::South, Side::West] {
            // Ports are listed clockwise.
            let mut ports = a.side_ports(n, side);
            if matches!(side, Side::South | Side::West) {
                ports.reverse();
            }
            let length = if matches!(side, Side::North | Side::South) {
                size.x
            } else {
                size.y
            };
            let step = port_distance(length, ports.len(), a.graphs[g].opts.port_port());
            let mut at = 0.0;
            for p in ports {
                at += step;
                let offset = a.ports[p].border_offset.unwrap_or(0.0);
                a.ports[p].pos = match side {
                    Side::North => V::new(at, -offset),
                    Side::South => V::new(at, size.y + offset),
                    Side::East => V::new(size.x + offset, at),
                    _ => V::new(-offset, at),
                };
            }
        }
    }
}

/// The distance between `n` evenly spread ports, rounded like in ELK, which
/// starts from the usual spacing and adds what is left over.
fn port_distance(length: f64, n: usize, spacing: f64) -> f64 {
    if n == 1 {
        return length / 2.0;
    }
    let mut needed = 0.0;
    for _ in 1..n {
        needed += spacing;
    }
    needed += 2.0 * spacing;
    spacing + (length - needed) / (n as f64 + 1.0)
}

/// Makes room for ports and centred titles that stick out of their nodes.
pub fn set_margins(a: &mut Arena, g: GraphId) {
    for n in a.layer_nodes(g) {
        let size = a.nodes[n].size;
        let mut m = Insets::default();
        if let Some(title) = a.nodes[n].title {
            if a.graphs[g].opts.vertical {
                m.top = ((title.y - size.y) / 2.0).max(0.0);
                m.bottom = m.top;
            } else {
                m.left = ((title.x - size.x) / 2.0).max(0.0);
                m.right = m.left;
            }
        }
        for &p in &a.nodes[n].ports {
            let pos = a.ports[p].pos;
            m.left = m.left.max(-pos.x);
            m.right = m.right.max(pos.x - size.x);
            m.top = m.top.max(-pos.y);
            m.bottom = m.bottom.max(pos.y - size.y);
        }
        a.nodes[n].margin = m;
    }
}

// ----- Edge labels -----

/// The long edge dummies next to `n` in one direction, nearest first.
fn dummies_from(a: &Arena, n: NodeId, forward: bool) -> Vec<NodeId> {
    let mut found = vec![];
    let mut at = n;
    loop {
        let next = if forward {
            a.node_out(at).first().map(|&e| a.tgt_node(e))
        } else {
            a.node_in(at).first().map(|&e| a.src_node(e))
        };
        match next {
            Some(next) if a.nodes[next].kind == Kind::LongEdge => {
                found.push(next);
                at = next;
            }
            _ => return found,
        }
    }
}

/// `LabelDummySwitcher`: moves labels to the middle layer of their edges.
pub fn center_labels(a: &mut Arena, g: GraphId) {
    let chains: Vec<_> = a
        .layer_nodes(g)
        .into_iter()
        .filter(|&n| a.nodes[n].kind == Kind::Label)
        .map(|label| {
            let mut chain = dummies_from(a, label, false);
            chain.reverse();
            chain.push(label);
            chain.extend(dummies_from(a, label, true));
            (label, chain)
        })
        .collect();
    for (label, chain) in chains {
        let middle = chain[(chain.len() - 1) / 2];
        if middle != label {
            swap(a, g, label, middle);
        }
        for n in dummies_from(a, label, false) {
            a.nodes[n].before_label_dummy = true;
        }
    }
}

fn swap(a: &mut Arena, g: GraphId, label: NodeId, dummy: NodeId) {
    let first = |a: &Arena, n: NodeId, output: bool| {
        let used = |&&p: &&PortId| {
            !if output {
                &a.ports[p].outgoing
            } else {
                &a.ports[p].incoming
            }
            .is_empty()
        };
        *a.nodes[n]
            .ports
            .iter()
            .find(used)
            .expect("dummies lie on an edge")
    };
    let (in1, out1) = (first(a, label, false), first(a, label, true));
    let (in2, out2) = (first(a, dummy, false), first(a, dummy, true));
    let (incoming1, outgoing1) = (
        a.ports[in1].incoming.clone(),
        a.ports[out1].outgoing.clone(),
    );
    let (incoming2, outgoing2) = (
        a.ports[in2].incoming.clone(),
        a.ports[out2].outgoing.clone(),
    );
    let (l1, l2) = (a.layer_of(label), a.layer_of(dummy));
    let index = |a: &Arena, l: usize, n: NodeId| {
        a.graphs[g].layers[l]
            .nodes
            .iter()
            .position(|&x| x == n)
            .expect("node is in its layer")
    };
    let (i1, i2) = (index(a, l1, label), index(a, l2, dummy));
    a.graphs[g].layers[l1].nodes[i1] = dummy;
    a.graphs[g].layers[l2].nodes[i2] = label;
    a.nodes[label].layer = Some(l2);
    a.nodes[dummy].layer = Some(l1);
    for e in incoming2 {
        a.set_target(e, Some(in1));
    }
    for e in outgoing2 {
        a.set_source(e, Some(out1));
    }
    for e in incoming1 {
        a.set_target(e, Some(in2));
    }
    for e in outgoing1 {
        a.set_source(e, Some(out2));
    }
}

/// `LabelSideSelector` for inline labels: the edge runs through the middle.
pub fn inline_labels(a: &mut Arena, g: GraphId) {
    let spacing = a.graphs[g].opts.edge_label();
    for n in a.layer_nodes(g) {
        if a.nodes[n].kind != Kind::Label {
            continue;
        }
        let size = &mut a.nodes[n].size;
        size.y = size.y - spacing - THICKNESS;
        let middle = size.y.ceil() / 2.0;
        for p in a.nodes[n].ports.clone() {
            a.ports[p].pos.y = middle;
        }
    }
}

// ----- Merged edges -----

/// `HyperedgeDummyMerger`: long edges that share an end run together.
pub fn merge_dummies(a: &mut Arena, g: GraphId) {
    let nodes = a.layer_nodes(g);
    let mut hyperedge: Vec<Option<usize>> = vec![None; a.ports.len()];
    let mut count = 0;
    for p in nodes.iter().flat_map(|&n| a.nodes[n].ports.clone()) {
        let mut stack = vec![p];
        while let Some(p) = stack.pop() {
            if hyperedge[p].is_some() {
                continue;
            }
            hyperedge[p] = Some(count);
            stack.extend(a.connected(p).map(|e| a.other_end(e, p)));
            let n = a.owner(p);
            if a.nodes[n].kind == Kind::LongEdge {
                stack.extend(&a.nodes[n].ports);
            }
        }
        count += 1;
    }

    for l in 0..a.graphs[g].layers.len() {
        let mut kept: Vec<NodeId> = vec![];
        for n in std::mem::take(&mut a.graphs[g].layers[l].nodes) {
            let last = kept.last().copied().filter(|&m| {
                a.nodes[n].kind == Kind::LongEdge && a.nodes[m].kind == Kind::LongEdge
            });
            let Some(m) = last else {
                kept.push(n);
                continue;
            };
            let (x, y) = (&a.nodes[n], &a.nodes[m]);
            let same_source = x.long_source.is_some() && x.long_source == y.long_source;
            let same_target = x.long_target.is_some() && x.long_target == y.long_target;
            let merge = if !x.has_label_dummies && !y.has_label_dummies {
                hyperedge[x.ports[0]] == hyperedge[y.ports[0]]
            } else {
                // Only the parts before or after both labels coincide.
                let before = |n: &Node| !n.has_label_dummies || n.before_label_dummy;
                let after = |n: &Node| !n.has_label_dummies || !n.before_label_dummy;
                (same_source && before(x) && before(y)) || (same_target && after(x) && after(y))
            };
            if !merge {
                kept.push(n);
                continue;
            }
            let (input, output) = (
                a.side_ports(m, Side::West)[0],
                a.side_ports(m, Side::East)[0],
            );
            for p in a.nodes[n].ports.clone() {
                for e in a.ports[p].incoming.clone() {
                    a.set_target(e, Some(input));
                }
                for e in a.ports[p].outgoing.clone() {
                    a.set_source(e, Some(output));
                }
            }
            if !same_source {
                a.nodes[m].long_source = None;
            }
            if !same_target {
                a.nodes[m].long_target = None;
            }
        }
        a.graphs[g].layers[l].nodes = kept;
    }
}
