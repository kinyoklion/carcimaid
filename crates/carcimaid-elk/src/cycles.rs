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

//! Phase 1, cycle breaking, and the processors around it.

use super::graph::*;

type Queue = std::collections::VecDeque<usize>;

pub fn break_cycles(a: &mut Arena, g: GraphId) {
    match a.graphs[g].opts.cycle_breaking {
        CycleBreaking::Greedy => greedy(a, g, false),
        CycleBreaking::GreedyModelOrder => greedy(a, g, true),
        CycleBreaking::DepthFirst => depth_first(a, g),
        CycleBreaking::ModelOrder => model_order(a, g),
    }
}

/// `GreedyCycleBreaker`: orders nodes so few edges point backwards. Ties go
/// to a random node, or to the first in model order.
fn greedy(a: &mut Arena, g: GraphId, by_model_order: bool) {
    let nodes = a.graphs[g].layerless.clone();
    let n = nodes.len();
    let (mut indeg, mut outdeg, mut mark) = (vec![0i32; n], vec![0i32; n], vec![0i32; n]);
    let (mut sources, mut sinks) = (Queue::new(), Queue::new());
    for (i, &node) in nodes.iter().enumerate() {
        a.nodes[node].id = i;
        indeg[i] = a
            .node_in(node)
            .iter()
            .filter(|&&e| !a.is_self_loop(e))
            .count() as i32;
        outdeg[i] = a
            .node_out(node)
            .iter()
            .filter(|&&e| !a.is_self_loop(e))
            .count() as i32;
        if outdeg[i] == 0 {
            sinks.push_back(i);
        } else if indeg[i] == 0 {
            sources.push_back(i);
        }
    }

    let (mut next_right, mut next_left) = (-1, 1);
    let mut left = n;
    let mut max_nodes: Vec<usize> = vec![];
    while left > 0 {
        while let Some(i) = sinks.pop_front() {
            mark[i] = next_right;
            next_right -= 1;
            update(
                a,
                &nodes,
                i,
                &mut indeg,
                &mut outdeg,
                &mark,
                &mut sources,
                &mut sinks,
            );
            left -= 1;
        }
        while let Some(i) = sources.pop_front() {
            mark[i] = next_left;
            next_left += 1;
            update(
                a,
                &nodes,
                i,
                &mut indeg,
                &mut outdeg,
                &mark,
                &mut sources,
                &mut sinks,
            );
            left -= 1;
        }
        if left == 0 {
            break;
        }
        let mut max_outflow = i32::MIN;
        for i in 0..n {
            if mark[i] == 0 {
                let outflow = outdeg[i] - indeg[i];
                if outflow >= max_outflow {
                    if outflow > max_outflow {
                        max_nodes.clear();
                        max_outflow = outflow;
                    }
                    max_nodes.push(i);
                }
            }
        }
        let by_order = max_nodes
            .iter()
            .copied()
            .filter(|&i| by_model_order && a.nodes[nodes[i]].model_order.is_some())
            .min_by_key(|&i| a.nodes[nodes[i]].model_order);
        let i = match by_order {
            Some(i) => i,
            None => max_nodes[a.graphs[g].rng.next_int(max_nodes.len())],
        };
        mark[i] = next_left;
        next_left += 1;
        update(
            a,
            &nodes,
            i,
            &mut indeg,
            &mut outdeg,
            &mark,
            &mut sources,
            &mut sinks,
        );
        left -= 1;
    }

    for m in &mut mark {
        if *m < 0 {
            *m += n as i32 + 1;
        }
    }
    for (i, &node) in nodes.iter().enumerate() {
        for port in a.nodes[node].ports.clone() {
            for e in a.ports[port].outgoing.clone() {
                if mark[i] > mark[a.nodes[a.tgt_node(e)].id] {
                    a.reverse(e);
                }
            }
        }
    }
}

/// Takes a placed node's edges out of its neighbours' degrees.
#[allow(clippy::too_many_arguments)]
fn update(
    a: &Arena,
    nodes: &[NodeId],
    i: usize,
    indeg: &mut [i32],
    outdeg: &mut [i32],
    mark: &[i32],
    sources: &mut Queue,
    sinks: &mut Queue,
) {
    for &port in &a.nodes[nodes[i]].ports {
        for e in a.connected(port) {
            let other = a.other_end(e, port);
            if a.owner(other) == nodes[i] {
                continue;
            }
            let j = a.nodes[a.owner(other)].id;
            if mark[j] != 0 {
                continue;
            }
            if a.tgt(e) == other {
                indeg[j] -= 1;
                if indeg[j] <= 0 && outdeg[j] > 0 {
                    sources.push_back(j);
                }
            } else {
                outdeg[j] -= 1;
                if outdeg[j] <= 0 && indeg[j] > 0 {
                    sinks.push_back(j);
                }
            }
        }
    }
}

fn depth_first(a: &mut Arena, g: GraphId) {
    fn dfs(
        a: &Arena,
        n: NodeId,
        visited: &mut [bool],
        active: &mut [bool],
        found: &mut Vec<EdgeId>,
    ) {
        let i = a.nodes[n].id;
        if visited[i] {
            return;
        }
        visited[i] = true;
        active[i] = true;
        for e in a.node_out(n) {
            if a.is_self_loop(e) {
                continue;
            }
            let t = a.tgt_node(e);
            if active[a.nodes[t].id] {
                found.push(e);
            } else {
                dfs(a, t, visited, active, found);
            }
        }
        active[i] = false;
    }

    let nodes = a.graphs[g].layerless.clone();
    for (i, &n) in nodes.iter().enumerate() {
        a.nodes[n].id = i;
    }
    let (mut visited, mut active) = (vec![false; nodes.len()], vec![false; nodes.len()]);
    let mut found = vec![];
    let sources: Vec<NodeId> = nodes
        .iter()
        .copied()
        .filter(|&n| a.node_in(n).is_empty())
        .collect();
    for n in sources.into_iter().chain(nodes) {
        dfs(a, n, &mut visited, &mut active, &mut found);
    }
    for e in found {
        a.reverse(e);
    }
}

/// `ModelOrderCycleBreaker`: reverses edges that go back in model order.
fn model_order(a: &mut Arena, g: GraphId) {
    let nodes = a.graphs[g].layerless.clone();
    let offset = nodes
        .iter()
        .filter_map(|&n| a.nodes[n].model_order.map(|o| o + 1))
        .fold(nodes.len() as i32, i32::max);
    let (mut first, mut last) = (0, 0);
    let mut order = |a: &Arena, n: NodeId| {
        let base = match a.nodes[n].layer_con {
            Some(LayerCon::FirstSeparate) => {
                first += 1;
                -2 * offset + first - 1
            }
            Some(LayerCon::First) => -offset,
            Some(LayerCon::Last) => offset,
            Some(LayerCon::LastSeparate) => {
                last += 1;
                2 * offset + last - 1
            }
            _ => 0,
        };
        base + a.nodes[n].model_order.unwrap_or(0)
    };
    let mut found = vec![];
    for &n in &nodes {
        let source = order(a, n);
        for e in a.node_out(n) {
            if order(a, a.tgt_node(e)) < source {
                found.push(e);
            }
        }
    }
    for e in found {
        a.reverse(e);
    }
}

/// `EdgeAndLayerConstraintEdgeReverser`: edges must leave nodes of the first
/// layers and enter nodes of the last ones.
pub fn reverse_constrained_edges(a: &mut Arena, g: GraphId) {
    use LayerCon::*;
    let con = |a: &Arena, n: NodeId| a.nodes[n].layer_con.unwrap_or_default();
    let reverse = |a: &mut Arena, n: NodeId, outgoing: bool, incoming: bool| {
        let own = con(a, n);
        for port in a.nodes[n].ports.clone() {
            if outgoing {
                for e in a.ports[port].outgoing.clone() {
                    let t = a.tgt_node(e);
                    let label = own == Last && a.nodes[t].kind == Kind::Label;
                    if !a.edges[e].reversed && !label && con(a, t) != LastSeparate {
                        a.reverse(e);
                    }
                }
            }
            if incoming {
                for e in a.ports[port].incoming.clone() {
                    let s = a.src_node(e);
                    let label = own == First && a.nodes[s].kind == Kind::Label;
                    if !a.edges[e].reversed && !label && con(a, s) != FirstSeparate {
                        a.reverse(e);
                    }
                }
            }
        }
    };
    let mut rest = vec![];
    for n in a.graphs[g].layerless.clone() {
        match con(a, n) {
            First | FirstSeparate => reverse(a, n, false, true),
            Last | LastSeparate => reverse(a, n, true, false),
            None => rest.push(n),
        }
    }
    for n in rest {
        if a.nodes[n].port_con < PortCon::FixedSide || a.nodes[n].ports.is_empty() {
            continue;
        }
        // A node whose ports are all inverted is better turned around.
        let inverted = a.nodes[n].ports.iter().all(|&p| {
            let port = &a.ports[p];
            let flow = a.net_flow(p);
            ((port.side == Side::East && flow > 0) || (port.side == Side::West && flow < 0))
                && port
                    .outgoing
                    .iter()
                    .all(|&e| !matches!(con(a, a.tgt_node(e)), Last | LastSeparate))
                && port
                    .incoming
                    .iter()
                    .all(|&e| !matches!(con(a, a.src_node(e)), First | FirstSeparate))
        });
        if inverted {
            reverse(a, n, true, true);
        }
    }
}

/// `ReversedEdgeRestorer`: turns reversed edges back around.
pub fn restore_reversed(a: &mut Arena, g: GraphId) {
    for n in a.layer_nodes(g) {
        for port in a.nodes[n].ports.clone() {
            for e in a.ports[port].outgoing.clone() {
                if a.edges[e].reversed {
                    let (s, t) = (a.src(e), a.tgt(e));
                    a.set_source(e, Some(t));
                    a.set_target(e, Some(s));
                    a.edges[e].reversed = false;
                    a.edges[e].bends.reverse();
                }
            }
        }
    }
}
