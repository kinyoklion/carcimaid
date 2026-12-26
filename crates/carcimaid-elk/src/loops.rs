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

//! Self-loops, which ELK takes out of the graph and routes around their node
//! (`SelfLoopPreProcessor`, `SelfLoopPortRestorer`, `SelfLoopRouter`,
//! `SelfLoopPostProcessor`).

use super::graph::*;
use super::segments::{Segment, Segments};

const SIDES: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

/// The self-loops of one node.
#[derive(Debug, Clone, Default)]
pub struct Holder {
    loops: Vec<Loop>,
    ports: Vec<LoopPort>,
    /// Routing slots in use per side.
    slots: [usize; 5],
}

#[derive(Debug, Clone)]
struct LoopPort {
    port: PortId,
    only_loops: bool,
    hidden: bool,
    /// Incoming minus outgoing self-loops.
    flow: i32,
}

/// Self-loops connected through shared ports.
#[derive(Debug, Clone, Default)]
struct Loop {
    /// Indices into the holder's ports.
    ports: Vec<usize>,
    /// Edges with their source and target ports.
    edges: Vec<(EdgeId, usize, usize)>,
    label: Option<LoopLabel>,
    /// Distinct port sides in the order the ports were added.
    sides: Vec<Side>,
    first: usize,
    last: usize,
    occupied: Vec<Side>,
    slot: [usize; 5],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Center,
    Left(usize),
    Right(usize),
    Top(usize),
}

#[derive(Debug, Clone)]
struct LoopLabel {
    labels: Vec<LabelId>,
    size: V,
    pos: V,
    side: Side,
}

/// Takes the self-loops out of the graph, with ports only they use.
pub fn hide(a: &mut Arena, g: GraphId) {
    for n in a.graphs[g].layerless.clone() {
        if a.nodes[n].kind != Kind::Normal {
            continue;
        }
        let edges: Vec<EdgeId> = a
            .node_out(n)
            .into_iter()
            .filter(|&e| a.is_self_loop(e))
            .collect();
        if edges.is_empty() {
            continue;
        }
        let mut h = Holder::default();
        let mut ends = vec![];
        for &e in &edges {
            let mut port = |p: PortId| {
                h.ports.iter().position(|q| q.port == p).unwrap_or_else(|| {
                    let only_loops = a.connected(p).all(|e| a.is_self_loop(e));
                    h.ports.push(LoopPort {
                        port: p,
                        only_loops,
                        hidden: false,
                        flow: 0,
                    });
                    h.ports.len() - 1
                })
            };
            let (s, t) = (port(a.src(e)), port(a.tgt(e)));
            h.ports[s].flow -= 1;
            h.ports[t].flow += 1;
            ends.push((e, s, t));
        }
        let mut visited = vec![false; h.ports.len()];
        for start in 0..h.ports.len() {
            if !visited[start] {
                h.loops.push(connected_loop(a, start, &ends, &mut visited));
            }
        }
        for &e in &edges {
            a.set_source(e, None);
            a.set_target(e, None);
        }
        // Ports of a subgraph whose border is crossed keep their place.
        let bordered = a.nodes[n]
            .nested
            .is_some_and(|c| a.graphs[c].flags.external_ports);
        if a.nodes[n].port_con < PortCon::FixedOrder && !bordered {
            for p in &mut h.ports {
                if p.only_loops {
                    a.set_port_node(p.port, None);
                    p.hidden = true;
                }
            }
        }
        a.nodes[n].self_loops = Some(Box::new(h));
    }
}

fn connected_loop(
    a: &Arena,
    start: usize,
    ends: &[(EdgeId, usize, usize)],
    visited: &mut [bool],
) -> Loop {
    let mut l = Loop::default();
    let mut queue = std::collections::VecDeque::from([start]);
    while let Some(p) = queue.pop_front() {
        visited[p] = true;
        let out = ends
            .iter()
            .filter(|&&(_, s, _)| s == p)
            .map(|end| (end, end.2));
        let inc = ends
            .iter()
            .filter(|&&(_, _, t)| t == p)
            .map(|end| (end, end.1));
        for (&(e, s, t), other) in out.chain(inc) {
            if !l.edges.iter().any(|x| x.0 == e) {
                l.edges.push((e, s, t));
                for p in [s, t] {
                    if !l.ports.contains(&p) {
                        l.ports.push(p);
                    }
                }
                if !a.edges[e].labels.is_empty() {
                    let label = l.label.get_or_insert_with(|| LoopLabel {
                        labels: vec![],
                        size: V::default(),
                        pos: V::default(),
                        side: Side::North,
                    });
                    label.labels.extend(&a.edges[e].labels);
                }
            }
            if !visited[other] {
                queue.push_back(other);
            }
        }
    }
    l
}

fn with_loops(a: &mut Arena, g: GraphId, mut f: impl FnMut(&mut Arena, NodeId, &mut Holder)) {
    for n in a.layer_nodes(g) {
        if let Some(mut h) = a.nodes[n].self_loops.take() {
            f(a, n, &mut h);
            a.nodes[n].self_loops = Some(h);
        }
    }
}

/// Puts the hidden ports back, spreading the loops over the node's sides.
pub fn restore_ports(a: &mut Arena, g: GraphId) {
    with_loops(a, g, |a, n, h| {
        let hidden = h.ports.iter().any(|p| p.hidden);
        if hidden && a.nodes[n].free_ports {
            assign_sides(a, h);
        }
        for l in &mut h.loops {
            for &p in &l.ports {
                let side = a.ports[h.ports[p].port].side;
                if !l.sides.contains(&side) {
                    l.sides.push(side);
                }
            }
        }
        if hidden {
            place_ports(a, n, h);
        }
    });
}

/// mermaid asks for loops to be spread over all sides, but sets that on the
/// graph where ELK looks for it on the node, so they all go to the top.
fn assign_sides(a: &mut Arena, h: &Holder) {
    for p in h.ports.iter().filter(|p| p.hidden) {
        a.ports[p.port].side = Side::North;
    }
}

/// The two sides of a loop around a corner, or opposing, in clockwise order.
fn two_sides(l: &Loop) -> (Side, Side) {
    let (a, b) = (l.sides[0].min(l.sides[1]), l.sides[0].max(l.sides[1]));
    if (a, b) == (Side::North, Side::West) {
        (b, a)
    } else {
        (a, b)
    }
}

/// The sides of a loop touching three, in clockwise order.
fn three_sides(l: &Loop) -> [Side; 3] {
    let missing = SIDES
        .into_iter()
        .find(|s| !l.sides.contains(s))
        .unwrap_or(Side::North);
    let first = missing.right();
    [first, first.right(), first.right().right()]
}

/// `PortRestorer`: orders the ports so that loops do not cross.
fn place_ports(a: &mut Arena, n: NodeId, h: &mut Holder) {
    const START: usize = 0;
    const MIDDLE: usize = 1;
    const END: usize = 2;
    let mut areas: [[Vec<PortId>; 3]; 5] = Default::default();
    let mut add = |ports: &[usize], side: Side, area: usize, prepend: bool| {
        let hidden = ports
            .iter()
            .rev()
            .filter(|&&p| h.ports[p].hidden)
            .map(|&p| h.ports[p].port);
        let at = &mut areas[side as usize][area];
        let index = if prepend { 0 } else { at.len() };
        at.splice(index..index, hidden.collect::<Vec<_>>());
    };
    let on = |a: &Arena, l: &Loop, side: Side| -> Vec<usize> {
        l.ports
            .iter()
            .copied()
            .filter(|&p| a.ports[h.ports[p].port].side == side)
            .collect()
    };
    let opposing = |l: &Loop| l.sides.len() == 2 && l.sides[0].right().right() == l.sides[1];

    for l in h.loops.iter().filter(|l| l.sides.len() == 1) {
        let mut ports = l.ports.clone();
        ports.sort_by_key(|&p| h.ports[p].flow);
        let positive = ports
            .iter()
            .position(|&p| h.ports[p].flow > 0)
            .unwrap_or(ports.len());
        let split = if positive > 0 && positive + 1 < ports.len() {
            positive
        } else {
            ports.len() / 2
        };
        add(&ports[..split], l.sides[0], MIDDLE, true);
        add(&ports[split..], l.sides[0], MIDDLE, false);
    }
    let two = |pass: bool| {
        h.loops
            .iter()
            .filter(move |l| l.sides.len() == 2 && opposing(l) == pass)
    };
    for l in two(false) {
        let (first, second) = two_sides(l);
        add(&on(a, l, first), first, END, true);
        add(&on(a, l, second), second, START, false);
    }
    for l in h.loops.iter().filter(|l| l.sides.len() == 3) {
        let [first, second, third] = three_sides(l);
        add(&on(a, l, first), first, END, true);
        add(&on(a, l, second), second, MIDDLE, false);
        add(&on(a, l, third), third, START, false);
    }
    for l in h.loops.iter().filter(|l| l.sides.len() == 4) {
        for &side in &l.sides {
            add(&on(a, l, side), side, MIDDLE, false);
        }
    }
    for l in two(true) {
        let (first, second) = two_sides(l);
        add(&on(a, l, first), first, END, true);
        add(&on(a, l, second), second, START, false);
    }

    let old = std::mem::take(&mut a.nodes[n].ports);
    let mut ports = vec![];
    for side in SIDES {
        let [start, middle, end] = std::mem::take(&mut areas[side as usize]);
        let own: Vec<PortId> = old
            .iter()
            .copied()
            .filter(|&p| a.ports[p].side == side)
            .collect();
        ports.extend(start);
        // Edges on the west go between the loops at the bottom and the middle.
        if side == Side::West {
            ports.extend(own);
            ports.extend(middle);
        } else {
            ports.extend(middle);
            ports.extend(own);
        }
        ports.extend(end);
    }
    for &p in &ports {
        a.ports[p].node = Some(n);
    }
    a.nodes[n].ports = ports;
    for p in &mut h.ports {
        p.hidden = false;
    }
}

/// Routes the loops around their nodes and grows the margins to fit them.
pub fn route(a: &mut Arena, g: GraphId) {
    let opts = a.graphs[g].opts;
    with_loops(a, g, |a, n, h| {
        for (i, &p) in a.nodes[n].ports.clone().iter().enumerate() {
            a.ports[p].id = i;
        }
        for i in 0..h.loops.len() {
            let l = &mut h.loops[i];
            l.ports.sort_by_key(|&p| a.ports[h.ports[p].port].id);
            let (first, last) = extent(a, n, h, i);
            let l = &mut h.loops[i];
            (l.first, l.last) = (first, last);
            let mut side = a.ports[first].side;
            let target = a.ports[last].side;
            l.occupied.push(side);
            while side != target {
                side = side.right();
                l.occupied.push(side);
            }
        }
        for l in &mut h.loops {
            place_label(a, n, l, opts.vertical);
        }
        assign_slots(a, g, n, h);
        bend(a, n, h, &opts);
    });
}

/// The first and last port of a loop going clockwise.
fn extent(a: &Arena, n: NodeId, h: &Holder, i: usize) -> (PortId, PortId) {
    let l = &h.loops[i];
    let id = |p: PortId| a.ports[p].id;
    let on = |side| {
        l.ports
            .iter()
            .map(|&p| h.ports[p].port)
            .filter(move |&p| a.ports[p].side == side)
    };
    let low = |side| {
        on(side)
            .min_by_key(|&p| id(p))
            .expect("the loop has a port there")
    };
    let high = |side| {
        on(side)
            .max_by_key(|&p| id(p))
            .expect("the loop has a port there")
    };
    // How much lies on the way: connected ports weigh more than others.
    let penalty = |from: PortId, to: PortId| {
        let ports = &a.nodes[n].ports;
        let sums: Vec<i32> = ports
            .iter()
            .scan(0, |sum, &p| {
                *sum += if a.degree(p) == 0 { 1 } else { 3 };
                Some(*sum)
            })
            .collect();
        let from = id(from);
        let to = if id(to) == 0 {
            ports.len() - 1
        } else {
            id(to) - 1
        };
        if from <= to {
            sums[to] - sums[from]
        } else {
            sums[ports.len() - 1] - sums[from] + sums[to]
        }
    };
    match l.sides.len() {
        1 => (low(l.sides[0]), high(l.sides[0])),
        2 if l.sides[0].right().right() == l.sides[1] => {
            let one = (low(l.sides[0]), high(l.sides[1]));
            let two = (low(l.sides[1]), high(l.sides[0]));
            if penalty(one.0, one.1) <= penalty(two.0, two.1) {
                one
            } else {
                two
            }
        }
        2 => {
            let (first, second) = two_sides(l);
            (low(first), high(second))
        }
        3 => {
            let [first, _, last] = three_sides(l);
            (low(first), high(last))
        }
        _ => {
            // Leave out the most expensive gap between neighbouring ports.
            let ports: Vec<PortId> = l.ports.iter().map(|&p| h.ports[p].port).collect();
            let mut worst = (ports[ports.len() - 1], ports[0]);
            for w in ports.windows(2) {
                if penalty(w[0], w[1]) > penalty(worst.0, worst.1) {
                    worst = (w[0], w[1]);
                }
            }
            (worst.1, worst.0)
        }
    }
}

fn place_label(a: &Arena, n: NodeId, l: &mut Loop, vertical: bool) {
    let Some(label) = &mut l.label else {
        return;
    };
    let mut size = V::default();
    for &x in &label.labels {
        let s = a.labels[x].size;
        size = if vertical {
            V::new(size.x + s.x, size.y.max(s.y))
        } else {
            V::new(size.x.max(s.x), size.y + s.y)
        };
    }
    let (first, last) = (a.ports[l.first].side, a.ports[l.last].side);
    let (side, align) = match l.sides.len() {
        1 if matches!(first, Side::East | Side::West) => {
            let upper = a.ports[l.last].pos.y < a.ports[l.first].pos.y;
            (first, Align::Top(if upper { l.last } else { l.first }))
        }
        1 => (first, Align::Center),
        2 if first.right() == last => match (first, last) {
            (Side::North, _) => (Side::North, Align::Left(l.first)),
            (_, Side::North) => (Side::North, Align::Right(l.last)),
            (Side::South, _) => (Side::South, Align::Right(l.first)),
            _ => (Side::South, Align::Left(l.last)),
        },
        4 if first == Side::North => (Side::South, Align::Center),
        4 => (Side::North, Align::Center),
        _ => {
            let has = |s| l.occupied.contains(&s);
            if !has(Side::North) {
                (Side::South, Align::Center)
            } else if !has(Side::South) {
                (Side::North, Align::Center)
            } else if !has(Side::West) {
                (Side::North, Align::Left(l.first))
            } else {
                (Side::North, Align::Right(l.last))
            }
        }
    };
    label.side = side;
    label.size = size;
    match align {
        Align::Center => label.pos.x = (a.nodes[n].size.x - size.x) / 2.0,
        Align::Left(p) => label.pos.x = a.ports[p].pos.x,
        Align::Right(p) => label.pos.x = a.ports[p].pos.x - size.x,
        Align::Top(p) => label.pos.y = a.ports[p].pos.y,
    }
}

/// `RoutingSlotAssigner`: nests the loops so that they cross little.
fn assign_slots(a: &mut Arena, g: GraphId, n: NodeId, h: &mut Holder) {
    let count = h.loops.len();
    let ports = a.nodes[n].ports.len();
    let overlap = |i: usize, j: usize| match (&h.loops[i].label, &h.loops[j].label) {
        (Some(x), Some(y))
            if i != j && x.side == y.side && matches!(x.side, Side::North | Side::South) =>
        {
            x.pos.x <= y.pos.x + y.size.x && x.pos.x + x.size.x >= y.pos.x
        }
        _ => false,
    };
    let overlaps: Vec<Vec<bool>> = (0..count)
        .map(|i| (0..count).map(|j| overlap(i, j)).collect())
        .collect();
    // The ports each loop passes.
    let active: Vec<Vec<bool>> = h
        .loops
        .iter()
        .map(|l| {
            let mut passed = vec![false; ports];
            let (mut i, last) = (a.ports[l.first].id, a.ports[l.last].id);
            passed[i] = true;
            while i != last {
                i = (i + 1) % ports;
                passed[i] = true;
            }
            passed
        })
        .collect();
    let mut segments = Segments::new(vec![Segment::default(); count]);
    let crossings = |upper: usize, lower: usize| -> i32 {
        let ids = h.loops[upper]
            .ports
            .iter()
            .map(|&p| a.ports[h.ports[p].port].id);
        ids.filter(|&id| active[lower][id]).count() as i32
    };
    for (i, labels) in overlaps.iter().enumerate() {
        for (j, &labels) in labels.iter().enumerate().skip(i + 1) {
            let (first, second) = (crossings(i, j), crossings(j, i));
            if first < second {
                segments.depend(i, j, second - first);
            } else if second < first {
                segments.depend(j, i, first - second);
            } else if first != 0 || labels {
                segments.depend(i, j, 0);
                segments.depend(j, i, 0);
            }
        }
    }
    segments.break_cycles(&mut a.graphs[g].rng);

    let mut slots = vec![0usize; count];
    let mut open: Vec<usize> = (0..count).map(|i| segments.out_degree(i)).collect();
    let mut sinks: std::collections::VecDeque<usize> =
        (0..count).filter(|&i| open[i] == 0).collect();
    while let Some(i) = sinks.pop_front() {
        for s in segments.sources(i) {
            slots[s] = slots[s].max(slots[i] + 1);
            open[s] -= 1;
            if open[s] == 0 {
                sinks.push_back(s);
            }
        }
    }
    for (i, &slot) in slots.iter().enumerate() {
        for side in h.loops[i].occupied.clone() {
            set_slot(h, i, side, slot);
        }
    }

    // Move the loops towards the node, side by side.
    let mut free = vec![0usize; ports];
    for side in SIDES {
        let s = side as usize;
        let mut loops: Vec<usize> = (0..count)
            .filter(|&i| h.loops[i].occupied.contains(&side))
            .collect();
        loops.sort_by_key(|&i| h.loops[i].slot[s]);
        let on_side: Vec<usize> = a.nodes[n]
            .ports
            .iter()
            .filter(|&&p| a.ports[p].side == side)
            .map(|&p| a.ports[p].id)
            .collect();
        let (Some(&low), Some(&high)) = (on_side.iter().min(), on_side.iter().max()) else {
            for (slot, i) in loops.into_iter().enumerate() {
                set_slot(h, i, side, slot);
            }
            continue;
        };
        let mut label_slots: Vec<Option<usize>> = vec![None; count];
        for i in loops {
            let passed: Vec<usize> = (low..=high).filter(|&p| active[i][p]).collect();
            let mut slot = passed.iter().map(|&p| free[p]).max().unwrap_or(0);
            while (0..count).any(|j| overlaps[i][j] && label_slots[j] == Some(slot)) {
                slot += 1;
            }
            set_slot(h, i, side, slot);
            for p in passed {
                free[p] = slot + 1;
            }
            if h.loops[i].label.is_some() {
                label_slots[i] = Some(slot);
            }
        }
    }
}

/// Slot counts never shrink, even when a loop moves inwards.
fn set_slot(h: &mut Holder, i: usize, side: Side, slot: usize) {
    let s = side as usize;
    h.loops[i].slot[s] = slot;
    h.slots[s] = h.slots[s].max(slot + 1);
}

/// `OrthogonalSelfLoopRouter`: bends the loops along their slots.
fn bend(a: &mut Arena, n: NodeId, h: &mut Holder, opts: &Options) {
    let size = a.nodes[n].size;
    let mut margin = a.nodes[n].margin;
    let mut positions: [Vec<f64>; 5] = Default::default();
    for side in SIDES {
        let s = side as usize;
        let mut heights = vec![0.0f64; h.slots[s]];
        if matches!(side, Side::North | Side::South) {
            for l in &h.loops {
                if let Some(label) = l.label.as_ref().filter(|x| x.side == side) {
                    heights[l.slot[s]] = heights[l.slot[s]].max(label.size.y);
                }
            }
        }
        let distance = opts.node_self_loop();
        let (mut pos, sign) = match side {
            Side::North => (-margin.top - distance, -1.0),
            Side::East => (size.x + margin.right + distance, 1.0),
            Side::South => (size.y + margin.bottom + distance, 1.0),
            _ => (-margin.left - distance, -1.0),
        };
        for height in heights {
            positions[s].push(pos);
            let label = if height > 0.0 {
                height + opts.edge_label()
            } else {
                0.0
            };
            pos += sign * (label + opts.edge_edge());
        }
    }

    let mut grow = |p: V| {
        margin.left = margin.left.max(-p.x);
        margin.right = margin.right.max(p.x - size.x);
        margin.top = margin.top.max(-p.y);
        margin.bottom = margin.bottom.max(p.y - size.y);
    };
    for l in &mut h.loops {
        let base = |side: Side| {
            let pos = positions[side as usize][l.slot[side as usize]];
            if matches!(side, Side::North | Side::South) {
                V::new(0.0, pos)
            } else {
                V::new(pos, 0.0)
            }
        };
        for &(e, s, t) in &l.edges {
            let (s, t) = (&a.ports[h.ports[s].port], &a.ports[h.ports[t].port]);
            let outer = |p: &Port| {
                let b = base(p.side);
                if b.x == 0.0 && matches!(p.side, Side::North | Side::South) {
                    V::new(p.pos.x, b.y)
                } else {
                    V::new(b.x, p.pos.y)
                }
            };
            let clockwise = if s.side.right() == t.side {
                true
            } else if s.side.left() == t.side {
                false
            } else {
                l.occupied.contains(&s.side.right())
            };
            let mut bends = vec![outer(s)];
            let mut side = s.side;
            while side != t.side {
                let next = if clockwise { side.right() } else { side.left() };
                bends.push(base(side) + base(next));
                side = next;
            }
            bends.push(outer(t));
            bends.iter().for_each(|&b| grow(b));
            a.edges[e].bends = bends;
        }
        if let Some(label) = &mut l.label {
            let pos = positions[label.side as usize][l.slot[label.side as usize]];
            let gap = opts.edge_label();
            match label.side {
                Side::North => label.pos.y = pos - (gap + label.size.y),
                Side::South => label.pos.y = pos + gap,
                Side::West => label.pos.x = pos - (gap + label.size.x),
                _ => label.pos.x = pos + gap,
            }
            grow(label.pos);
            grow(label.pos + label.size);
        }
    }
    a.nodes[n].margin = margin;
}

/// Puts the loops back into the graph once their nodes are placed.
pub fn restore(a: &mut Arena, g: GraphId) {
    let vertical = a.graphs[g].opts.vertical;
    with_loops(a, g, |a, n, h| {
        let pos = a.nodes[n].pos;
        for l in &h.loops {
            for &(e, s, t) in &l.edges {
                a.set_source(e, Some(h.ports[s].port));
                a.set_target(e, Some(h.ports[t].port));
                for b in &mut a.edges[e].bends {
                    *b = *b + pos;
                }
            }
            let Some(label) = &l.label else {
                continue;
            };
            let mut at = label.pos + pos;
            for &x in &label.labels {
                let size = a.labels[x].size;
                let slack = label.size.x - size.x;
                a.labels[x].pos = if vertical {
                    let dy = if label.side == Side::North {
                        label.size.y - size.y
                    } else {
                        0.0
                    };
                    V::new(at.x, at.y + dy)
                } else {
                    V::new(at.x + slack / 2.0, at.y)
                };
                at = if vertical {
                    V::new(at.x + size.x, at.y)
                } else {
                    V::new(at.x, at.y + size.y)
                };
            }
        }
    });
}
