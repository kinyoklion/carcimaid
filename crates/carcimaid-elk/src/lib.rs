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

//! A port of ELK's *layered* algorithm, as `elkjs` 0.9 runs it for mermaid.
//!
//! The algorithm places a directed graph in layers, in five phases: it breaks
//! cycles ([`cycles`]), assigns layers ([`layering`]), orders each layer to
//! avoid crossings ([`ordering`]), aligns the nodes ([`placement`]) and routes
//! the edges at right angles ([`routing`]). Subgraphs are laid out together
//! with their parent where edges cross their border, and on their own before
//! it otherwise.
//!
//! Many of ELK's choices come down to the order in which it visits things and
//! to draws from Java's random number generator, so the port keeps both.
//! Coordinates are ELK's internal ones, left to right; [`import`] converts.

mod crossings;
mod cycles;
mod graph;
mod import;
mod layering;
mod loops;
mod model_order;
mod ordering;
mod placement;
mod random;
mod routing;
mod segments;
mod simplex;
mod sizes;
#[cfg(test)]
mod tests;

pub use graph::{CycleBreaking, ModelOrder, Options, V};

use graph::{Arena, GraphId, Kind, NodeId};
use import::Imported;

/// Direction in which layers follow each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Right,
    Left,
    Down,
    Up,
}

impl Direction {
    pub fn is_vertical(self) -> bool {
        matches!(self, Direction::Down | Direction::Up)
    }
    pub fn is_reversed(self) -> bool {
        matches!(self, Direction::Left | Direction::Up)
    }
}

/// A node, or a subgraph if other nodes have it as their parent.
#[derive(Debug, Clone, Default)]
pub struct InNode {
    /// Must come before this node in the input.
    pub parent: Option<usize>,
    /// Ignored for subgraphs.
    pub size: (f64, f64),
    /// The size of a subgraph's title.
    pub title: Option<(f64, f64)>,
    pub dir: Option<Direction>,
    /// Lay the subgraph out together with its parent (`INCLUDE_CHILDREN`).
    pub include: bool,
}

#[derive(Debug, Clone, Default)]
pub struct InEdge {
    pub source: usize,
    pub target: usize,
    pub label: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub nodes: Vec<InNode>,
    pub edges: Vec<InEdge>,
    /// The children of each node, and those of the root last.
    children: Vec<Vec<usize>>,
    pub options: Options,
}

#[derive(Debug, Clone, Default)]
pub struct Route {
    pub points: Vec<V>,
    /// The top left of the label.
    pub label: Option<V>,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub size: (f64, f64),
    /// Top left and size by node.
    pub boxes: Vec<(V, V)>,
    pub routes: Vec<Route>,
}

impl Input {
    pub fn new(nodes: Vec<InNode>, edges: Vec<InEdge>, options: Options) -> Self {
        let mut children = vec![vec![]; nodes.len() + 1];
        for (i, n) in nodes.iter().enumerate() {
            children[n.parent.unwrap_or(nodes.len())].push(i);
        }
        Input {
            nodes,
            edges,
            children,
            options,
        }
    }

    fn children(&self, n: Option<usize>) -> &[usize] {
        &self.children[n.unwrap_or(self.nodes.len())]
    }

    fn is_within(&self, mut n: usize, container: Option<usize>) -> bool {
        loop {
            if self.nodes[n].parent == container {
                return true;
            }
            match self.nodes[n].parent {
                Some(p) => n = p,
                None => return false,
            }
        }
    }

    /// The innermost subgraph an edge lies in. An edge between a subgraph and
    /// something in it lies in that subgraph.
    fn edge_container(&self, source: usize, target: usize) -> Option<usize> {
        if source != target {
            for (outer, inner) in [(source, target), (target, source)] {
                if self.is_within(inner, Some(outer)) {
                    return Some(outer);
                }
            }
        }
        let mut c = self.nodes[source].parent;
        while c.is_some() && !self.is_within(target, c) {
            c = c.and_then(|c| self.nodes[c].parent);
        }
        c
    }

    pub fn layout(&self, dir: Direction) -> Output {
        let mut out = Output {
            size: (0.0, 0.0),
            boxes: self
                .nodes
                .iter()
                .map(|n| (V::default(), V::new(n.size.0, n.size.1)))
                .collect(),
            routes: vec![Route::default(); self.edges.len()],
        };
        out.size = self.run(None, dir, &mut out);
        out
    }

    /// Lays out the content of `container` relative to it, returning its size.
    fn run(&self, container: Option<usize>, dir: Direction, out: &mut Output) -> (f64, f64) {
        let together = container.is_none_or(|c| self.nodes[c].include);
        // Subgraphs that keep to themselves come first, as their size counts.
        let mut separate = vec![];
        let mut stack = self.children(container).to_vec();
        while let Some(n) = stack.pop() {
            let children = self.children(Some(n));
            if children.is_empty() {
                continue;
            }
            if together && self.nodes[n].include {
                stack.extend(children);
            } else {
                let (w, h) = self.run(Some(n), self.nodes[n].dir.unwrap_or(Direction::Right), out);
                out.boxes[n].1 = V::new(w, h);
                separate.push(n);
            }
        }

        let sizes: Vec<(f64, f64)> = out.boxes.iter().map(|b| (b.1.x, b.1.y)).collect();
        let mut im = Imported::new(self, container, &sizes, dir);
        if together {
            im.split_crossing_edges();
            layout_together(&mut im.a, im.root);
        } else {
            layout_components(&mut im.a, im.root, dir);
        }
        for (n, pos, size) in im.boxes(dir) {
            out.boxes[n] = (pos, size);
        }
        for (e, route) in im.routes(dir) {
            out.routes[e] = route;
        }
        for n in separate {
            self.shift_content(n, out);
        }
        im.size(dir)
    }

    /// Moves what is in `container`, laid out relative to it, into place.
    fn shift_content(&self, container: usize, out: &mut Output) {
        let by = out.boxes[container].0;
        for (n, (pos, _)) in out.boxes.iter_mut().enumerate() {
            if self.is_within(n, Some(container)) {
                *pos = *pos + by;
            }
        }
        for (e, route) in self.edges.iter().zip(&mut out.routes) {
            let c = self.edge_container(e.source, e.target);
            if c.is_some_and(|c| c == container || self.is_within(c, Some(container))) {
                for p in route.points.iter_mut().chain(&mut route.label) {
                    *p = *p + by;
                }
            }
        }
    }
}

/// `ElkLayered.doCompoundLayout`: orders the layers of all graphs in one go.
fn layout_together(a: &mut Arena, root: GraphId) {
    let mut graphs = vec![root];
    let mut stack = vec![root];
    while let Some(g) = stack.pop() {
        for n in &a.graphs[g].layerless {
            if let Some(nested) = a.nodes[*n].nested {
                graphs.push(nested);
                stack.push(nested);
            }
        }
    }
    graphs.reverse();
    for &g in &graphs {
        assign_layers(a, g);
    }
    ordering::minimize_crossings(a, root, true);
    for &g in &graphs {
        place(a, g);
        routing::fit_parent(a, g);
    }
}

/// `ElkLayered.doLayout`: lays out connected components one by one.
fn layout_components(a: &mut Arena, root: GraphId, dir: Direction) {
    let nodes = std::mem::take(&mut a.graphs[root].layerless);
    let count = nodes.len();
    let mut seen = vec![false; a.nodes.len()];
    let mut components = vec![];
    for n in nodes {
        if seen[n] {
            continue;
        }
        let mut component = vec![];
        connected(a, n, &mut seen, &mut component);
        // Components share the random numbers of their graph.
        let mut graph = a.graphs[root].clone();
        graph.layerless = component;
        a.graphs.push(graph);
        components.push(a.graphs.len() - 1);
    }
    let mut rng = a.graphs[root].rng.clone();
    for &g in &components {
        for n in a.graphs[g].layerless.clone() {
            a.nodes[n].graph = g;
        }
        a.graphs[g].rng = rng;
        assign_layers(a, g);
        ordering::minimize_crossings(a, g, false);
        ordering::greedy_switch(a, g, count);
        place(a, g);
        rng = a.graphs[g].rng.clone();
    }
    combine(a, root, components, dir);
}

fn connected(a: &Arena, n: NodeId, seen: &mut [bool], out: &mut Vec<NodeId>) {
    seen[n] = true;
    out.push(n);
    for &p in &a.nodes[n].ports {
        for e in a.connected(p) {
            let other = a.owner(a.other_end(e, p));
            if !seen[other] {
                connected(a, other, seen, out);
            }
        }
    }
}

/// `SimpleRowGraphPlacer`: arranges components in rows, smallest first. The
/// rows run along the output's `x`, whichever way the layers go.
fn combine(a: &mut Arena, root: GraphId, mut components: Vec<GraphId>, dir: Direction) {
    const ASPECT_RATIO: f64 = 1.600000023841858;
    let turn = |v: V| {
        if dir.is_vertical() {
            V::new(v.y, v.x)
        } else {
            v
        }
    };
    let area = |a: &Arena, g: GraphId| a.graphs[g].size.x * a.graphs[g].size.y;
    let spacing = a.graphs[root].opts.component();
    let single = components.len() == 1;
    if !single {
        components.sort_by(|&g, &h| area(a, g).total_cmp(&area(a, h)));
    }
    let widest = components
        .iter()
        .map(|&g| turn(a.graphs[g].size).x)
        .fold(0.0, f64::max);
    let total: f64 = components.iter().map(|&g| area(a, g)).sum();
    let max_width = widest.max(total.sqrt() * ASPECT_RATIO);

    let (mut at, mut height) = (V::default(), 0.0f64);
    let mut size = V::new(if single { 0.0 } else { spacing }, 0.0);
    let mut placed = vec![];
    for g in components {
        let own = turn(a.graphs[g].size);
        if at.x + own.x > max_width {
            at = V::new(0.0, at.y + height + spacing);
            height = 0.0;
        }
        placed.push((g, turn(at)));
        size.x = size.x.max(at.x + own.x);
        height = height.max(own.y);
        size.y = at.y + height;
        at.x += own.x + spacing;
    }
    let size = turn(size);
    a.graphs[root].size = size;
    for (g, mut by) in placed {
        if dir.is_reversed() {
            by.x = size.x - by.x - a.graphs[g].size.x;
        }
        by = by + a.graphs[g].offset;
        for n in a.layer_nodes(g) {
            a.nodes[n].pos = a.nodes[n].pos + by;
            a.nodes[n].graph = root;
            for e in a.node_out(n) {
                for b in &mut a.edges[e].bends {
                    *b = *b + by;
                }
                for l in a.edges[e].labels.clone() {
                    a.labels[l].pos = a.labels[l].pos + by;
                }
            }
        }
    }
}

/// The phases up to crossing minimisation.
fn assign_layers(a: &mut Arena, g: GraphId) {
    let flags = a.graphs[g].flags;
    if flags.self_loops {
        loops::hide(a, g);
    }
    cycles::reverse_constrained_edges(a, g);
    cycles::break_cycles(a, g);
    if flags.center_labels {
        layering::insert_label_dummies(a, g);
    }
    layering::hide_separate_nodes(a, g);
    layering::assign_layers(a, g);
    layering::place_constrained_nodes(a, g);
    layering::split_long_edges(a, g);
    layering::assign_port_sides(a, g);
    if flags.hyperedges || flags.non_free_ports {
        layering::route_inverted_ports(a, g);
    }
    model_order::sort_port_lists(a, g);
    if a.graphs[g].opts.model_order != ModelOrder::None {
        model_order::sort_by_model_order(a, g);
    }
}

/// The phases after crossing minimisation.
fn place(a: &mut Arena, g: GraphId) {
    let flags = a.graphs[g].flags;
    if flags.self_loops {
        loops::restore_ports(a, g);
    }
    sizes::place_ports(a, g);
    sizes::set_margins(a, g);
    if flags.self_loops {
        loops::route(a, g);
    }
    if flags.center_labels {
        sizes::center_labels(a, g);
        sizes::inline_labels(a, g);
    }
    if flags.hyperedges {
        sizes::merge_dummies(a, g);
    }
    placement::place_nodes(a, g);
    routing::size_layers(a, g);
    routing::route_edges(a, g);
    routing::join_edges(a, g, Kind::LongEdge);
    if flags.self_loops {
        loops::restore(a, g);
    }
    if flags.center_labels {
        routing::join_edges(a, g, Kind::Label);
    }
    cycles::restore_reversed(a, g);
}
