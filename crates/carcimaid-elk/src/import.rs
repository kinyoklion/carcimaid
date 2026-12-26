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

//! Building the graph from what mermaid hands to ELK (`ElkGraphImporter`),
//! splitting edges that cross subgraph borders into one segment per level
//! (`CompoundGraphPreprocessor`), and reading the result back
//! (`CompoundGraphPostprocessor`, `ElkGraphLayoutTransferrer`).

use super::graph::*;
use super::{Direction, Input, Route};

/// A segment of a border-crossing edge in one graph.
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    edge: EdgeId,
    graph: GraphId,
    ty: PortType,
}

/// An imported graph with the links back to the input.
#[derive(Debug, Default)]
pub struct Imported {
    pub a: Arena,
    pub root: GraphId,
    /// Input node and edge indices with what they became.
    nodes: Vec<(usize, NodeId)>,
    edges: Vec<(usize, EdgeId, Option<LabelId>)>,
    crossing: Vec<(EdgeId, Vec<Segment>)>,
}

/// A port on a subgraph's border with the edges that pass through it.
struct ExtPort {
    orig: Vec<EdgeId>,
    new_edge: EdgeId,
    dummy_node: NodeId,
    dummy_port: PortId,
    ty: PortType,
    exported: bool,
}

/// Internal coordinates of a size in a graph laid out along `dir`.
fn to_internal(dir: Direction, (w, h): (f64, f64)) -> V {
    if dir.is_vertical() {
        V::new(h, w)
    } else {
        V::new(w, h)
    }
}

impl Imported {
    /// Imports the graph inside `container` (the whole graph for `None`).
    /// Nodes for which `flat` holds were laid out already.
    pub fn new(
        input: &Input,
        container: Option<usize>,
        sizes: &[(f64, f64)],
        dir: Direction,
    ) -> Self {
        let mut im = Imported::default();
        let hierarchical = container.is_none_or(|c| input.nodes[c].include);
        let opts = match container {
            None => input.options,
            Some(c) => nested_options(input, c),
        };
        let opts = Options {
            vertical: dir.is_vertical(),
            ..opts
        };
        im.root = im.a.new_graph(
            opts,
            padding(container.and_then(|c| input.nodes[c].title), dir),
        );
        let root = im.root;

        let mut of: Vec<Option<NodeId>> = vec![None; input.nodes.len()];
        let ordered = opts.model_order != ModelOrder::None
            || matches!(
                opts.cycle_breaking,
                CycleBreaking::ModelOrder | CycleBreaking::GreedyModelOrder
            )
            || opts.force_node_model_order;
        let mut counter = 0;
        let mut queue: Vec<(usize, GraphId)> = input
            .children(container)
            .iter()
            .map(|&n| (n, root))
            .collect();
        let mut at = 0;
        while at < queue.len() {
            let (n, g) = queue[at];
            at += 1;
            let node = im.a.new_node(g, Kind::Normal);
            im.a.nodes[node].size = to_internal(dir, sizes[n]);
            im.a.nodes[node].title = input.nodes[n].title.map(|t| to_internal(dir, t));
            if ordered && g == root {
                im.a.nodes[node].model_order = Some(counter);
                counter += 1;
            }
            im.a.graphs[g].layerless.push(node);
            of[n] = Some(node);
            im.nodes.push((n, node));
            if hierarchical && input.nodes[n].include && !input.children(Some(n)).is_empty() {
                let opts = Options {
                    vertical: dir.is_vertical(),
                    ..nested_options(input, n)
                };
                let nested = im.a.new_graph(opts, padding(input.nodes[n].title, dir));
                im.a.graphs[nested].parent = Some(node);
                im.a.nodes[node].nested = Some(nested);
                queue.extend(input.children(Some(n)).iter().map(|&c| (c, nested)));
            }
        }

        // Edges belong to the innermost graph around both ends, and ELK walks
        // those graphs breadth-first.
        let mut containers = vec![container];
        let mut at = 0;
        let mut counter = 0;
        while at < containers.len() {
            let c = containers[at];
            at += 1;
            for (i, e) in input.edges.iter().enumerate() {
                if input.edge_container(e.source, e.target) != c {
                    continue;
                }
                let (Some(source), Some(target)) = (of[e.source], of[e.target]) else {
                    continue;
                };
                let parent = c
                    .and_then(|c| of[c])
                    .and_then(|n| im.a.nodes[n].nested)
                    .unwrap_or(root);
                let order = if ordered { counter } else { 0 };
                counter += 1;
                im.edge(i, input, source, target, parent, order, dir);
            }
            if hierarchical {
                containers.extend(
                    input
                        .children(c)
                        .iter()
                        .filter(|&&n| input.nodes[n].include)
                        .map(|&n| Some(n)),
                );
            }
        }
        im
    }

    #[allow(clippy::too_many_arguments)]
    fn edge(
        &mut self,
        index: usize,
        input: &Input,
        source: NodeId,
        target: NodeId,
        graph: GraphId,
        order: i32,
        dir: Direction,
    ) {
        let a = &mut self.a;
        if source == target {
            a.graphs[graph].flags.self_loops = true;
        }
        let mut port = |n: NodeId, g: GraphId, ty: PortType| {
            let side = if ty == PortType::Output {
                Side::East
            } else {
                Side::West
            };
            if a.graphs[g].opts.merge_edges {
                a.collector(n, ty, side)
            } else {
                a.new_port(n, side)
            }
        };
        let sp = port(source, graph, PortType::Output);
        let target_graph = self.a.nodes[target].graph;
        let a = &mut self.a;
        let tp = if a.graphs[target_graph].opts.merge_edges {
            a.collector(target, PortType::Input, Side::West)
        } else {
            a.new_port(target, Side::West)
        };
        let e = a.new_edge(sp, tp, None);
        a.edges[e].model_order = order;
        if [sp, tp]
            .iter()
            .any(|&p| a.ports[p].incoming.len() > 1 || a.ports[p].outgoing.len() > 1)
        {
            a.graphs[graph].flags.hyperedges = true;
        }
        let label = input.edges[index].label.map(|size| {
            a.labels.push(Label {
                size: to_internal(dir, size),
                ..Label::default()
            });
            a.labels.len() - 1
        });
        if let Some(l) = label {
            a.edges[e].labels.push(l);
            a.graphs[graph].flags.center_labels = true;
        }
        self.edges.push((index, e, label));
    }

    // ----- Compound graphs -----

    /// Replaces each edge that crosses a subgraph border by one segment per
    /// graph it passes through, joined at external ports.
    pub fn split_crossing_edges(&mut self) {
        let mut exts = vec![];
        let mut dummies = vec![];
        self.transform(self.root, None, &mut exts, &mut dummies);

        let mut crossing = std::mem::take(&mut self.crossing);
        for (orig, segments) in &mut crossing {
            self.sort_segments(segments);
            let labels = std::mem::take(&mut self.a.edges[*orig].labels);
            for l in labels {
                // The label goes to the segment in the outermost graph.
                let at = segments
                    .iter()
                    .position(|s| s.ty == PortType::Input)
                    .map_or(segments.len() - 1, |i| i.saturating_sub(1));
                let e = segments[at].edge;
                self.a.edges[e].labels.push(l);
                self.a.labels[l].origin_edge = Some(*orig);
                let g = self.a.nodes[self.a.src_node(e)].graph;
                self.a.graphs[g].flags.center_labels = true;
            }
            self.a.set_source(*orig, None);
            self.a.set_target(*orig, None);
        }
        self.crossing = crossing;

        let a = &mut self.a;
        for (port, dummy) in dummies {
            a.nodes[dummy].ext_port = Some(port);
            a.ports[port].dummy = Some(dummy);
            a.ports[port].side = a.nodes[dummy].ext_side;
            let owner = a.owner(port);
            a.nodes[owner].port_con = PortCon::FixedSide;
            let g = a.nodes[owner].graph;
            a.graphs[g].flags.non_free_ports = true;
        }
    }

    fn level(&self, mut g: GraphId) -> usize {
        let mut level = 0;
        while let Some(p) = self.a.graphs[g].parent {
            g = self.a.nodes[p].graph;
            level += 1;
        }
        level
    }

    /// Orders segments from the source outwards, then inwards to the target.
    fn sort_segments(&self, segments: &mut [Segment]) {
        segments.sort_by_key(|s| {
            let level = self.level(s.graph) as i64;
            match s.ty {
                PortType::Output => (0, -level),
                PortType::Input => (1, level),
            }
        });
    }

    fn record(&mut self, orig: EdgeId, edge: EdgeId, graph: GraphId, ty: PortType) {
        let segment = Segment { edge, graph, ty };
        match self.crossing.iter_mut().find(|(e, _)| *e == orig) {
            Some((_, segments)) => segments.push(segment),
            None => self.crossing.push((orig, vec![segment])),
        }
    }

    fn transform(
        &mut self,
        g: GraphId,
        parent: Option<NodeId>,
        exts: &mut Vec<ExtPort>,
        dummies: &mut Vec<(PortId, NodeId)>,
    ) -> Vec<usize> {
        let mut contained = vec![];
        for node in self.a.graphs[g].layerless.clone() {
            let Some(nested) = self.a.nodes[node].nested else {
                continue;
            };
            contained.extend(self.transform(nested, Some(node), exts, dummies));
            if !self.a.graphs[nested].flags.external_ports {
                continue;
            }
            // Edges to the subgraph itself get a port through its border too.
            for port in self.a.nodes[node].ports.clone() {
                if !dummies.iter().any(|&(p, _)| p == port) {
                    let flow = -self.a.net_flow(port);
                    let dummy = self.ext_dummy(nested, flow, self.a.ports[port].border_offset);
                    dummies.push((port, dummy));
                    self.a.nodes[dummy].ext_port = Some(port);
                    self.a.graphs[nested].layerless.push(dummy);
                }
            }
        }
        let mut exported = vec![];
        self.inner_segments(g, parent, &contained, &mut exported, exts, dummies);
        if let Some(parent) = parent {
            self.outer_segments(g, parent, &mut exported, exts, dummies);
        }
        exported
    }

    fn inner_segments(
        &mut self,
        g: GraphId,
        parent: Option<NodeId>,
        contained: &[usize],
        exported: &mut Vec<usize>,
        exts: &mut Vec<ExtPort>,
        dummies: &mut Vec<(PortId, NodeId)>,
    ) {
        let mut created = vec![];
        for &x in contained {
            let mut current = None;
            let (ty, port) = (exts[x].ty, exts[x].dummy_port);
            for e in exts[x].orig.clone() {
                let far = match ty {
                    PortType::Output => self.a.tgt(e),
                    PortType::Input => self.a.src(e),
                };
                let far_node = self.a.owner(far);
                if self.a.nodes[far_node].graph == g {
                    let (s, t) = if ty == PortType::Output {
                        (port, far)
                    } else {
                        (far, port)
                    };
                    let edge = self.a.new_edge(s, t, Some(e));
                    self.record(e, edge, g, ty);
                } else if parent.is_none_or(|p| self.a.is_descendant(far_node, p)) {
                    // Both ends are in sibling subgraphs; joined once.
                    let other = contained
                        .iter()
                        .find(|&&o| o != x && exts[o].orig.contains(&e));
                    if let Some(&other) = other.filter(|_| ty == PortType::Output) {
                        let edge = self.a.new_edge(port, exts[other].dummy_port, Some(e));
                        self.record(e, edge, g, ty);
                    }
                } else if let Some(p) = parent {
                    self.introduce(g, p, e, port, ty, &mut current, &mut created, exts, dummies);
                }
            }
        }
        self.finish_created(g, &created, exported, exts);
    }

    fn outer_segments(
        &mut self,
        g: GraphId,
        parent: NodeId,
        exported: &mut Vec<usize>,
        exts: &mut Vec<ExtPort>,
        dummies: &mut Vec<(PortId, NodeId)>,
    ) {
        let mut created = vec![];
        for child in self.a.graphs[g].layerless.clone() {
            for port in self.a.nodes[child].ports.clone() {
                for ty in [PortType::Output, PortType::Input] {
                    let mut current = None;
                    let edges = match ty {
                        PortType::Output => self.a.ports[port].outgoing.clone(),
                        PortType::Input => self.a.ports[port].incoming.clone(),
                    };
                    for e in edges {
                        let far = match ty {
                            PortType::Output => self.a.tgt_node(e),
                            PortType::Input => self.a.src_node(e),
                        };
                        if !self.a.is_descendant(far, parent) {
                            self.introduce(
                                g,
                                parent,
                                e,
                                port,
                                ty,
                                &mut current,
                                &mut created,
                                exts,
                                dummies,
                            );
                        }
                    }
                }
            }
        }
        self.finish_created(g, &created, exported, exts);
    }

    fn finish_created(
        &mut self,
        g: GraphId,
        created: &[usize],
        exported: &mut Vec<usize>,
        exts: &[ExtPort],
    ) {
        for &x in created {
            let dummy = exts[x].dummy_node;
            if !self.a.graphs[g].layerless.contains(&dummy) {
                self.a.graphs[g].layerless.push(dummy);
            }
            if exts[x].exported {
                exported.push(x);
            }
        }
    }

    /// Leads `orig` through the border of `parent`, sharing the port that
    /// `current` already made for the same end.
    #[allow(clippy::too_many_arguments)]
    fn introduce(
        &mut self,
        g: GraphId,
        parent: NodeId,
        orig: EdgeId,
        opposite: PortId,
        ty: PortType,
        current: &mut Option<usize>,
        created: &mut Vec<usize>,
        exts: &mut Vec<ExtPort>,
        dummies: &mut Vec<(PortId, NodeId)>,
    ) {
        let outside = match ty {
            PortType::Input => self.a.src(orig),
            PortType::Output => self.a.tgt(orig),
        };
        let ends_at_parent = self.a.owner(outside) == parent;
        let x = match *current {
            Some(x) if !ends_at_parent => {
                exts[x].orig.push(orig);
                x
            }
            _ => {
                let dummy = self.border_dummy(g, parent, outside, ends_at_parent, ty, dummies);
                let inner = self.a.nodes[dummy].ports[0];
                let (s, t) = match ty {
                    PortType::Input => (inner, opposite),
                    PortType::Output => (opposite, inner),
                };
                let new_edge = self.a.new_edge(s, t, Some(orig));
                exts.push(ExtPort {
                    orig: vec![orig],
                    new_edge,
                    dummy_node: dummy,
                    dummy_port: self.a.nodes[dummy]
                        .ext_port
                        .expect("dummy stands for a port"),
                    ty,
                    exported: !ends_at_parent,
                });
                created.push(exts.len() - 1);
                exts.len() - 1
            }
        };
        let edge = exts[x].new_edge;
        self.record(orig, edge, g, ty);
        if exts[x].exported {
            *current = Some(x);
        }
    }

    fn border_dummy(
        &mut self,
        g: GraphId,
        parent: NodeId,
        outside: PortId,
        ends_at_parent: bool,
        ty: PortType,
        dummies: &mut Vec<(PortId, NodeId)>,
    ) -> NodeId {
        let dummy = if ends_at_parent {
            if let Some(&(_, d)) = dummies.iter().find(|&&(p, _)| p == outside) {
                self.a.graphs[g].flags.external_ports = true;
                return d;
            }
            let flow = self.border_flow(outside, parent);
            let d = self.ext_dummy(g, flow, self.a.ports[outside].border_offset);
            self.a.nodes[d].ext_port = Some(outside);
            dummies.push((outside, d));
            d
        } else {
            let offset = self.a.graphs[g].opts.edge_edge() / 2.0;
            let flow = if ty == PortType::Input { -1 } else { 1 };
            let d = self.ext_dummy(g, flow, Some(offset));
            let side = if ty == PortType::Input {
                Side::West
            } else {
                Side::East
            };
            let port = self.a.new_port(parent, side);
            self.a.ports[port].border_offset = Some(offset);
            self.a.nodes[d].ext_port = Some(port);
            dummies.push((port, d));
            d
        };
        self.a.graphs[g].flags.external_ports = true;
        dummy
    }

    /// Output votes minus input votes for a subgraph's own port, where edges
    /// to its children count the other way round.
    fn border_flow(&self, port: PortId, node: NodeId) -> i32 {
        let a = &self.a;
        let inside = |n: NodeId| a.graphs[a.nodes[n].graph].parent == Some(node);
        let out = a.ports[port].outgoing.iter().map(|&e| {
            if a.is_self_loop(e) || !inside(a.tgt_node(e)) {
                1
            } else {
                -1
            }
        });
        let inc = a.ports[port].incoming.iter().map(|&e| {
            if a.is_self_loop(e) || !inside(a.src_node(e)) {
                -1
            } else {
                1
            }
        });
        out.chain(inc).sum()
    }

    fn ext_dummy(&mut self, g: GraphId, flow: i32, offset: Option<f64>) -> NodeId {
        let d = self.a.new_node(g, Kind::ExternalPort);
        let (side, con, inner) = if flow >= 0 {
            (Side::East, LayerCon::LastSeparate, Side::West)
        } else {
            (Side::West, LayerCon::FirstSeparate, Side::East)
        };
        self.a.new_port(d, inner);
        let node = &mut self.a.nodes[d];
        node.port_con = PortCon::FixedPos;
        node.border_offset = offset.unwrap_or(0.0);
        node.ext_side = side;
        node.layer_con = Some(con);
        d
    }

    // ----- Results -----

    /// The origin of a graph's content relative to the layout's corner.
    fn origin(&self, g: GraphId) -> V {
        let graph = &self.a.graphs[g];
        let own = graph.offset + V::new(graph.padding.left, graph.padding.top);
        match graph.parent {
            Some(p) => self.origin(self.a.nodes[p].graph) + self.a.nodes[p].pos + own,
            None => own,
        }
    }

    /// The size of the whole layout in internal coordinates.
    fn extent(&self) -> V {
        let g = &self.a.graphs[self.root];
        V::new(
            g.size.x + g.padding.left + g.padding.right,
            g.size.y + g.padding.top + g.padding.bottom,
        )
    }

    pub fn size(&self, dir: Direction) -> (f64, f64) {
        let s = to_internal(dir, (self.extent().x, self.extent().y));
        (s.x, s.y)
    }

    /// Node boxes as `(input node, top left, size)`.
    pub fn boxes(&self, dir: Direction) -> Vec<(usize, V, V)> {
        self.nodes
            .iter()
            .map(|&(i, n)| {
                let node = &self.a.nodes[n];
                (
                    i,
                    self.outward(dir, self.origin(node.graph) + node.pos, node.size),
                    { to_internal(dir, (node.size.x, node.size.y)) },
                )
            })
            .collect()
    }

    /// Converts the top left of a box from internal to output coordinates.
    fn outward(&self, dir: Direction, p: V, size: V) -> V {
        let x = if dir.is_reversed() {
            self.extent().x - p.x - size.x
        } else {
            p.x
        };
        if dir.is_vertical() {
            V::new(p.y, x)
        } else {
            V::new(x, p.y)
        }
    }

    /// The routes of the edges as `(input edge, route)`.
    pub fn routes(&self, dir: Direction) -> Vec<(usize, Route)> {
        self.edges
            .iter()
            .map(|&(i, e, label)| {
                let mut points = match self.crossing.iter().find(|(o, _)| *o == e) {
                    Some((_, segments)) => self.joined(segments),
                    None => self.segment_points(e),
                };
                for p in &mut points {
                    *p = self.outward(dir, *p, V::default());
                }
                let label = label.map(|l| {
                    let label = &self.a.labels[l];
                    let g = self.label_graph(e, l);
                    self.outward(dir, self.origin(g) + label.pos, label.size)
                });
                (i, Route { points, label })
            })
            .collect()
    }

    /// The graph an edge label was placed in.
    fn label_graph(&self, e: EdgeId, l: LabelId) -> GraphId {
        let mut segments = self
            .crossing
            .iter()
            .filter(|(o, _)| *o == e)
            .flat_map(|(_, s)| s);
        let edge = segments
            .find(|s| self.a.edges[s.edge].labels.contains(&l))
            .map_or(e, |s| s.edge);
        self.edge_graph(edge)
    }

    /// The graph whose coordinate system an edge's points are in.
    fn edge_graph(&self, e: EdgeId) -> GraphId {
        self.a.nodes[self.a.src_node(e)].graph
    }

    fn segment_points(&self, e: EdgeId) -> Vec<V> {
        let origin = self.origin(self.edge_graph(e));
        let edge = &self.a.edges[e];
        let mut points = vec![origin + self.a.anchor(self.a.src(e))];
        points.extend(edge.bends.iter().map(|&b| origin + b));
        points.push(origin + self.a.anchor(self.a.tgt(e)));
        points
    }

    /// Joins an edge's segments, bending where they meet unless they line up.
    fn joined(&self, segments: &[Segment]) -> Vec<V> {
        const TOLERANCE: f64 = 1e-3;
        let extra = self.a.graphs[self.root].opts.unnecessary_bends;
        let mut points: Vec<V> = vec![];
        let mut last: Option<V> = None;
        let mut end = V::default();
        for s in segments {
            let p = self.segment_points(s.edge);
            let (first, next) = (p[0], p[1]);
            match last {
                None => points.push(first),
                Some(last) => {
                    let dx = (last.x - next.x).abs() > TOLERANCE;
                    let dy = (last.y - next.y).abs() > TOLERANCE;
                    if (dx && dy) || (extra && (dx || dy)) {
                        points.push(first);
                    }
                }
            }
            points.extend(&p[1..p.len() - 1]);
            last = Some(p[p.len() - 2]);
            end = p[p.len() - 1];
        }
        points.push(end);
        points
    }
}

/// What mermaid sets on a subgraph; everything else is ELK's default.
fn nested_options(input: &Input, n: usize) -> Options {
    Options {
        base: 30.0,
        merge_edges: input.nodes[n].dir.is_some() && input.options.merge_edges,
        ..Options::default()
    }
}

/// ELK's padding (12) plus room for a title inside the top edge.
fn padding(title: Option<(f64, f64)>, dir: Direction) -> Insets {
    let (side, top) = (12.0, 12.0 + title.map_or(0.0, |t| t.1 + 5.0));
    let mut p = Insets {
        top: side,
        right: side,
        bottom: side,
        left: side,
    };
    match (dir.is_vertical(), dir.is_reversed()) {
        (false, _) => p.top = top,
        (true, false) => p.left = top,
        (true, true) => p.right = top,
    }
    p
}
