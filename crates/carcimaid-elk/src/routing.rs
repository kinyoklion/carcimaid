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

//! Phase 5, orthogonal edge routing (`OrthogonalEdgeRouter`), and putting the
//! graph back together: joining edges at dummies and sizing subgraphs.

use super::graph::*;
use super::segments::{Segment, Segments};

/// Lines shorter than this need no bends.
const TOLERANCE: f64 = 1e-3;

/// `LayerSizeAndGraphHeightCalculator`.
pub fn size_layers(a: &mut Arena, g: GraphId) {
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for l in 0..a.graphs[g].layers.len() {
        let nodes = &a.graphs[g].layers[l].nodes;
        let (Some(&first), Some(&last)) = (nodes.first(), nodes.last()) else {
            continue;
        };
        let width =
            |&n: &NodeId| a.nodes[n].size.x + a.nodes[n].margin.left + a.nodes[n].margin.right;
        let x = nodes.iter().map(width).fold(0.0, f64::max);
        let (first, last) = (&a.nodes[first], &a.nodes[last]);
        min = min.min(first.pos.y - first.margin.top);
        max = max.max(last.pos.y + last.size.y + last.margin.bottom);
        a.graphs[g].layers[l].width = x;
    }
    if min > max {
        (min, max) = (0.0, 0.0);
    }
    a.graphs[g].size.y = max - min;
    a.graphs[g].offset.y -= min;
}

/// Places the layers side by side with enough room to route between them.
pub fn route_edges(a: &mut Arena, g: GraphId) {
    let opts = a.graphs[g].opts;
    let mut x = 0.0;
    let order = a.node_order(g);
    for r in 0..=order.len() {
        let left: Option<&[NodeId]> = r.checked_sub(1).map(|l| &order[l][..]);
        let right: Option<&[NodeId]> = order.get(r).map(|l| &l[..]);
        let mut start = x;
        if left.is_some() {
            place_layer(a, g, r - 1, x);
            x += a.graphs[g].layers[r - 1].width;
            start = x + opts.edge_node_layers();
        }
        let slots = route_between(a, g, left.unwrap_or(&[]), right.unwrap_or(&[]), start);
        let external = |layer: Option<&[NodeId]>| {
            layer.is_none_or(|l| l.iter().all(|&n| a.nodes[n].kind == Kind::ExternalPort))
        };
        let inner = !external(left) && !external(right);
        if slots > 0 {
            let sides = left.iter().chain(&right).count() as f64;
            let width =
                (slots - 1) as f64 * opts.edge_edge_layers() + sides * opts.edge_node_layers();
            x += if inner {
                width.max(opts.node_node_layers())
            } else {
                width
            };
        } else if inner {
            x += opts.node_node_layers();
        }
    }
    a.graphs[g].size.x = x;
}

/// `LGraphUtil.placeNodesHorizontally`: nodes with more outgoing ports move
/// to the right of their layer.
fn place_layer(a: &mut Arena, g: GraphId, l: usize, x: f64) {
    let layer = a.graphs[g].layers[l].clone();
    let max = |f: fn(&Insets) -> f64| {
        layer
            .nodes
            .iter()
            .map(|&n| f(&a.nodes[n].margin))
            .fold(0.0, f64::max)
    };
    let (max_left, max_right) = (max(|m| m.left), max(|m| m.right));
    for n in layer.nodes {
        let used = |f: fn(&Port) -> &Vec<EdgeId>| {
            a.nodes[n]
                .ports
                .iter()
                .filter(|&&p| !f(&a.ports[p]).is_empty())
                .count() as f64
        };
        let (inputs, outputs) = (used(|p| &p.incoming), used(|p| &p.outgoing));
        let ratio = if inputs + outputs == 0.0 {
            0.5
        } else {
            outputs / (inputs + outputs)
        };
        let node = &mut a.nodes[n];
        let mut pos = (layer.width - node.size.x) * ratio;
        if ratio > 0.5 {
            pos -= max_right * 2.0 * (ratio - 0.5);
        } else if ratio < 0.5 {
            pos += max_left * 2.0 * (0.5 - ratio);
        }
        pos = pos
            .max(node.margin.left)
            .min(layer.width - node.margin.right - node.size.x);
        node.pos.x = x + pos;
    }
}

/// Bends the edges between two layers; returns how many slots they take.
fn route_between(
    a: &mut Arena,
    g: GraphId,
    left: &[NodeId],
    right: &[NodeId],
    start: f64,
) -> usize {
    let mut segments = Segments::default();
    let mut seen = std::collections::HashSet::new();
    for (nodes, side) in [(left, Side::East), (right, Side::West)] {
        for &n in nodes {
            for p in a.side_ports(n, side) {
                if !a.ports[p].outgoing.is_empty() && !seen.contains(&p) {
                    let mut s = Segment::default();
                    collect(a, p, &mut s, &mut seen);
                    s.update_extent();
                    segments.list.push(s);
                }
            }
        }
    }
    let spacing = a.graphs[g].opts.edge_edge_layers();
    segments.assign_slots(spacing, &mut a.graphs[g].rng);

    let mut slots = 0;
    for s in &segments.list {
        if s.is_straight() {
            continue;
        }
        slots = slots.max(s.slot + 1);
        if s.is_split_partner() {
            continue;
        }
        let x = start + s.slot as f64 * spacing;
        for &p in &s.ports {
            let from = a.anchor(p).y;
            for e in a.ports[p].outgoing.clone() {
                let to = a.anchor(a.tgt(e)).y;
                if (from - to).abs() <= TOLERANCE {
                    continue;
                }
                let bends = &mut a.edges[e].bends;
                bends.push(V::new(x, from));
                let mut last = x;
                if let Some(partner) = s.partner.map(|p| &segments.list[p]) {
                    let y = partner.incoming[0];
                    last = start + partner.slot as f64 * spacing;
                    bends.extend([V::new(x, y), V::new(last, y)]);
                }
                bends.push(V::new(last, to));
            }
        }
    }
    slots as usize
}

/// Adds all ports connected to `p` to a segment.
fn collect(a: &Arena, p: PortId, s: &mut Segment, seen: &mut std::collections::HashSet<PortId>) {
    let mut stack = vec![p];
    while let Some(p) = stack.pop() {
        if !seen.insert(p) {
            continue;
        }
        s.ports.push(p);
        let positions = if a.ports[p].side == Side::East {
            &mut s.incoming
        } else {
            &mut s.outgoing
        };
        Segment::insert(positions, a.anchor(p).y);
        let mut others: Vec<PortId> = a.connected(p).map(|e| a.other_end(e, p)).collect();
        others.reverse();
        stack.extend(others);
    }
}

// ----- After routing -----

/// `LongEdgeJoiner` and `LabelDummyRemover`: takes out all dummies.
pub fn join_edges(a: &mut Arena, g: GraphId, kind: Kind) {
    let opts = a.graphs[g].opts;
    for l in 0..a.graphs[g].layers.len() {
        for n in a.graphs[g].layers[l].nodes.clone() {
            if a.nodes[n].kind != kind {
                continue;
            }
            if kind == Kind::Label {
                place_labels(a, n, opts.vertical);
            }
            join(a, n, kind == Kind::LongEdge && opts.unnecessary_bends);
        }
        let nodes = std::mem::take(&mut a.graphs[g].layers[l].nodes);
        a.graphs[g].layers[l].nodes = nodes
            .into_iter()
            .filter(|&n| a.nodes[n].kind != kind)
            .collect();
    }
}

fn place_labels(a: &mut Arena, n: NodeId, vertical: bool) {
    let node = a.nodes[n].clone();
    for &l in &node.labels {
        let label = &mut a.labels[l];
        label.pos = if vertical {
            V::new(node.pos.x, node.pos.y + (node.size.y - label.size.y) / 2.0)
        } else {
            V::new(node.pos.x + (node.size.x - label.size.x) / 2.0, node.pos.y)
        };
    }
    let origin = node.origin_edge.expect("label dummies know their edge");
    a.edges[origin].labels.extend(node.labels);
}

fn join(a: &mut Arena, n: NodeId, bend: bool) {
    let (input, output) = (
        a.side_ports(n, Side::West)[0],
        a.side_ports(n, Side::East)[0],
    );
    let corner = a.anchor(a.nodes[n].ports[0]);
    let pairs: Vec<(EdgeId, EdgeId)> = a.ports[input]
        .incoming
        .iter()
        .copied()
        .zip(a.ports[output].outgoing.iter().copied())
        .collect();
    for (kept, dropped) in pairs {
        let target = a.tgt(dropped);
        let at = a.ports[target]
            .incoming
            .iter()
            .position(|&e| e == dropped)
            .expect("edge ends there");
        a.set_target(kept, None);
        a.edges[kept].target = Some(target);
        a.ports[target].incoming[at] = kept;
        a.edges[dropped].target = None;
        a.set_source(dropped, None);
        if bend {
            a.edges[kept].bends.push(corner);
        }
        let bends = std::mem::take(&mut a.edges[dropped].bends);
        a.edges[kept].bends.extend(bends);
        let labels = std::mem::take(&mut a.edges[dropped].labels);
        a.edges[kept].labels.extend(labels);
    }
}

/// `HierarchicalNodeResizingProcessor`: gives the subgraph's node its size
/// and its ports the positions their dummies got.
pub fn fit_parent(a: &mut Arena, g: GraphId) {
    let Graph {
        parent,
        padding,
        size,
        offset,
        ..
    } = a.graphs[g];
    let Some(parent) = parent else {
        return;
    };
    let outer = V::new(
        size.x + padding.left + padding.right,
        size.y + padding.top + padding.bottom,
    );
    for n in a.layer_nodes(g) {
        let Some(port) = a.nodes[n].ext_port else {
            continue;
        };
        let node = &mut a.nodes[n];
        let east = node.ext_side == Side::East;
        node.pos.x = if east {
            size.x + padding.right + node.border_offset - offset.x
        } else {
            -(padding.left + node.border_offset + offset.x)
        };
        a.ports[port].side = node.ext_side;
        a.ports[port].pos = V::new(
            if east {
                outer.x + node.border_offset
            } else {
                -node.border_offset
            },
            node.pos.y + node.size.y / 2.0 + padding.top + offset.y,
        );
    }
    a.nodes[parent].size = outer;
    if a.graphs[g].flags.external_ports {
        a.nodes[parent].port_con = PortCon::FixedPos;
    }
}
