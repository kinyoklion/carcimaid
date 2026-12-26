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

//! Phase 2, layering, with the dummy nodes and layer constraints around it.

use super::graph::*;
use super::simplex;

/// ELK's thoroughness (7) times the layerer's iteration factor.
const ITERATIONS: usize = 7 * 4;

/// `NetworkSimplexLayerer`: layers each connected component on its own, the
/// largest seen so far first.
pub fn assign_layers(a: &mut Arena, g: GraphId) {
    let nodes = std::mem::take(&mut a.graphs[g].layerless);
    for (i, &n) in nodes.iter().enumerate() {
        a.nodes[n].id = i;
    }
    let mut components: std::collections::VecDeque<Vec<NodeId>> = std::collections::VecDeque::new();
    let mut visited = vec![false; nodes.len()];
    for &n in &nodes {
        if visited[a.nodes[n].id] {
            continue;
        }
        let mut component = vec![];
        collect(a, n, &mut visited, &mut component);
        if components
            .front()
            .is_none_or(|first| first.len() < component.len())
        {
            components.push_front(component);
        } else {
            components.push_back(component);
        }
    }

    let several = components.len() > 1;
    let mut previous: Option<Vec<i32>> = None;
    for component in components {
        for (i, &n) in component.iter().enumerate() {
            a.nodes[n].id = i;
        }
        let edges: Vec<(usize, usize)> = component
            .iter()
            .flat_map(|&n| a.node_out(n))
            .filter(|&e| !a.is_self_loop(e))
            .map(|e| (a.nodes[a.src_node(e)].id, a.nodes[a.tgt_node(e)].id))
            .collect();
        let limit = ITERATIONS * (component.len() as f64).sqrt() as usize;
        let (layers, order) = simplex::layers(component.len(), &edges, limit, previous.as_deref());
        for i in order {
            while a.graphs[g].layers.len() <= layers[i] {
                a.graphs[g].layers.push(Layer::default());
            }
            a.graphs[g].layers[layers[i]].nodes.push(component[i]);
        }
        if several {
            previous = Some(
                a.graphs[g]
                    .layers
                    .iter()
                    .map(|l| l.nodes.len() as i32)
                    .collect(),
            );
        }
    }
    a.reindex_layers(g);
}

fn collect(a: &Arena, n: NodeId, visited: &mut [bool], out: &mut Vec<NodeId>) {
    visited[a.nodes[n].id] = true;
    out.push(n);
    for &p in &a.nodes[n].ports {
        for e in a.connected(p) {
            let other = a.owner(a.other_end(e, p));
            if !visited[a.nodes[other].id] {
                collect(a, other, visited, out);
            }
        }
    }
}

/// `LabelDummyInserter`: gives each centre label a node on its edge.
pub fn insert_label_dummies(a: &mut Arena, g: GraphId) {
    let spacing = a.graphs[g].opts.edge_label();
    let mut dummies = vec![];
    for n in a.graphs[g].layerless.clone() {
        for e in a.node_out(n) {
            if a.is_self_loop(e) || a.edges[e].labels.is_empty() {
                continue;
            }
            let dummy = a.new_node(g, Kind::Label);
            let labels = std::mem::take(&mut a.edges[e].labels);
            let node = &mut a.nodes[dummy];
            node.origin_edge = Some(e);
            node.port_con = PortCon::FixedPos;
            node.long_source = a.edges[e].source;
            node.long_target = a.edges[e].target;
            split_edge(a, e, dummy);
            let width = labels
                .iter()
                .map(|&l| a.labels[l].size.x)
                .fold(0.0, f64::max);
            let height = labels.iter().map(|&l| a.labels[l].size.y);
            // The dummy starts out as thick as the edge. ELK takes that into
            // the maximum in vertical layouts, but adds it in horizontal ones.
            let height = if a.graphs[g].opts.vertical {
                height.fold(THICKNESS, f64::max)
            } else {
                THICKNESS + height.sum::<f64>()
            };
            a.nodes[dummy].size = V::new(width, height + spacing + THICKNESS);
            a.nodes[dummy].labels = labels;
            dummies.push(dummy);
        }
    }
    a.graphs[g].layerless.extend(dummies);
}

/// Routes `e` through `dummy`; a new edge leads on to the old target.
fn split_edge(a: &mut Arena, e: EdgeId, dummy: NodeId) {
    let target = a.tgt(e);
    a.nodes[dummy].size.y = THICKNESS;
    // Ports sit at half the thickness, rounded down to the top.
    let input = a.new_port(dummy, Side::West);
    let output = a.new_port(dummy, Side::East);
    a.set_target(e, Some(input));
    let next = a.new_edge(output, target, Some(e));
    link_dummy(a, dummy, e, next);
}

/// Records on a long edge dummy which ports the whole edge connects.
fn link_dummy(a: &mut Arena, dummy: NodeId, incoming: EdgeId, outgoing: EdgeId) {
    let (before, after) = (a.src_node(incoming), a.tgt_node(outgoing));
    let from = match (a.nodes[before].kind, a.nodes[after].kind) {
        (Kind::LongEdge, _) => Some((before, a.nodes[before].has_label_dummies)),
        (Kind::Label, _) => Some((before, true)),
        (_, Kind::Label) => Some((after, true)),
        _ => None,
    };
    let (source, target, labelled) = match from {
        Some((n, labelled)) => (a.nodes[n].long_source, a.nodes[n].long_target, labelled),
        None => (a.edges[incoming].source, a.edges[outgoing].target, false),
    };
    let node = &mut a.nodes[dummy];
    node.long_source = source;
    node.long_target = target;
    node.has_label_dummies = labelled;
}

/// `LongEdgeSplitter`: edges only connect neighbouring layers afterwards.
pub fn split_long_edges(a: &mut Arena, g: GraphId) {
    if a.graphs[g].layers.len() <= 2 {
        return;
    }
    for l in 0..a.graphs[g].layers.len() - 1 {
        for n in a.graphs[g].layers[l].nodes.clone() {
            for e in a.node_out(n) {
                let target = a.layer_of(a.tgt_node(e));
                if target != l && target != l + 1 {
                    let dummy = a.new_node(g, Kind::LongEdge);
                    a.nodes[dummy].origin_edge = Some(e);
                    a.nodes[dummy].port_con = PortCon::FixedPos;
                    a.nodes[dummy].layer = Some(l + 1);
                    a.graphs[g].layers[l + 1].nodes.push(dummy);
                    split_edge(a, e, dummy);
                }
            }
        }
    }
}

/// `LayerConstraintPreprocessor`: takes external port dummies out of the
/// graph, so they can get layers of their own.
pub fn hide_separate_nodes(a: &mut Arena, g: GraphId) {
    use LayerCon::*;
    let mut hidden = vec![];
    for n in a.graphs[g].layerless.clone() {
        let first = match a.nodes[n].layer_con {
            Some(FirstSeparate) => true,
            Some(LastSeparate) => false,
            _ => continue,
        };
        for e in a.node_edges(n) {
            let outgoing = a.edges[e]
                .source
                .is_some_and(|p| a.ports[p].node == Some(n));
            let opposite = if outgoing {
                a.edges[e].target
            } else {
                a.edges[e].source
            };
            // An edge between two hidden nodes was cut from the other side.
            let Some(opposite) = opposite else {
                continue;
            };
            if outgoing {
                a.set_target(e, Option::None);
            } else {
                a.set_source(e, Option::None);
            }
            a.edges[e].opposite = Some(opposite);
            let other = a.owner(opposite);
            if a.nodes[other].layer_con.is_some() {
                continue;
            }
            if first {
                a.nodes[other].hidden_first = true;
            } else {
                a.nodes[other].hidden_last = true;
            }
            if a.node_edges(other).is_empty() {
                a.nodes[other].layer_con =
                    match (a.nodes[other].hidden_first, a.nodes[other].hidden_last) {
                        (true, false) => Some(First),
                        (false, true) => Some(Last),
                        _ => Option::None,
                    };
            }
        }
        hidden.push(n);
    }
    a.graphs[g].layerless.retain(|n| !hidden.contains(n));
    a.graphs[g].hidden = hidden;
}

/// `LayerConstraintPostprocessor`: moves constrained nodes to the outer
/// layers and puts the hidden ones into layers around them.
pub fn place_constrained_nodes(a: &mut Arena, g: GraphId) {
    use LayerCon::*;
    let mut layers = std::mem::take(&mut a.graphs[g].layers);
    if !layers.is_empty() {
        let last = layers.len() - 1;
        let mut labels = (Layer::default(), Layer::default());
        for l in 0..layers.len() {
            for n in layers[l].nodes.clone() {
                let (to, incoming) = match a.nodes[n].layer_con {
                    Some(First) => (0, true),
                    Some(Last) => (last, false),
                    _ => continue,
                };
                let at = a.layer_of(n);
                layers[at].nodes.retain(|&x| x != n);
                layers[to].nodes.push(n);
                a.nodes[n].layer = Some(to);
                let edges = if incoming {
                    a.node_in(n)
                } else {
                    a.node_out(n)
                };
                for e in edges {
                    let other = if incoming {
                        a.src_node(e)
                    } else {
                        a.tgt_node(e)
                    };
                    if a.nodes[other].kind == Kind::Label {
                        for layer in layers.iter_mut().chain([&mut labels.0, &mut labels.1]) {
                            layer.nodes.retain(|&x| x != other);
                        }
                        if incoming {
                            &mut labels.0
                        } else {
                            &mut labels.1
                        }
                        .nodes
                        .push(other);
                    }
                }
            }
        }
        layers.retain(|l| !l.nodes.is_empty());
        if !labels.0.nodes.is_empty() {
            layers.insert(0, labels.0);
        }
        if !labels.1.nodes.is_empty() {
            layers.push(labels.1);
        }
    }
    let hidden = std::mem::take(&mut a.graphs[g].hidden);
    let (mut first, mut last) = (Layer::default(), Layer::default());
    for n in hidden {
        let layer = if a.nodes[n].layer_con == Some(FirstSeparate) {
            &mut first
        } else {
            &mut last
        };
        layer.nodes.push(n);
        for e in a.node_edges(n) {
            let opposite = a.edges[e].opposite;
            if a.edges[e].target.is_none() {
                a.set_target(e, opposite);
            } else if a.edges[e].source.is_none() {
                a.set_source(e, opposite);
            }
        }
    }
    if !first.nodes.is_empty() {
        layers.insert(0, first);
    }
    if !last.nodes.is_empty() {
        layers.push(last);
    }
    a.graphs[g].layers = layers;
    a.reindex_layers(g);
}

/// `PortSideProcessor`: inputs go west and outputs east.
pub fn assign_port_sides(a: &mut Arena, g: GraphId) {
    for n in a.layer_nodes(g) {
        if a.nodes[n].port_con >= PortCon::FixedSide {
            // Such ports were created with a side.
            continue;
        }
        for p in a.nodes[n].ports.clone() {
            a.ports[p].side = match a.ports[p].dummy {
                Some(d) => a.nodes[d].ext_side,
                None if a.net_flow(p) < 0 => Side::East,
                None => Side::West,
            };
        }
        a.nodes[n].port_con = PortCon::FixedSide;
        a.nodes[n].free_ports = true;
    }
}

/// `InvertedPortProcessor`: an edge entering from the east or leaving to the
/// west turns around in a dummy node beside its end.
pub fn route_inverted_ports(a: &mut Arena, g: GraphId) {
    let count = a.graphs[g].layers.len();
    let mut pending: Vec<NodeId> = vec![];
    for l in 0..=count {
        // Dummies go to the layer of the node they were made for, but only
        // after its nodes were visited.
        if l > 0 {
            for d in pending.drain(..) {
                a.nodes[d].layer = Some(l - 1);
                a.graphs[g].layers[l - 1].nodes.push(d);
            }
        }
        if l == count {
            break;
        }
        for n in a.graphs[g].layers[l].nodes.clone() {
            if a.nodes[n].kind != Kind::Normal || a.nodes[n].port_con < PortCon::FixedSide {
                continue;
            }
            for (side, incoming) in [(Side::East, true), (Side::West, false)] {
                for p in a.side_ports(n, side) {
                    let port = &a.ports[p];
                    let edges = if incoming {
                        port.incoming.clone()
                    } else {
                        port.outgoing.clone()
                    };
                    for e in edges {
                        if a.is_self_loop(e) {
                            continue;
                        }
                        let dummy = a.new_node(g, Kind::LongEdge);
                        a.nodes[dummy].origin_edge = Some(e);
                        a.nodes[dummy].port_con = PortCon::FixedPos;
                        let input = a.new_port(dummy, Side::West);
                        let output = a.new_port(dummy, Side::East);
                        let target = a.tgt(e);
                        a.set_target(e, Some(input));
                        let next = a.new_edge(output, target, Some(e));
                        let (s, t) = (a.src(e), a.tgt(next));
                        let end = |n: NodeId, p, whole: fn(&Node) -> Option<PortId>| {
                            if a.nodes[n].kind == Kind::LongEdge {
                                whole(&a.nodes[n])
                            } else {
                                Some(p)
                            }
                        };
                        let source = end(a.owner(s), s, |n| n.long_source);
                        let target = end(a.owner(t), t, |n| n.long_target);
                        a.nodes[dummy].long_source = source;
                        a.nodes[dummy].long_target = target;
                        pending.push(dummy);
                    }
                }
            }
        }
    }
}
