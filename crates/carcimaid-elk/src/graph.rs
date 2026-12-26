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

//! ELK layered's graph model (`LGraph`, `LNode`, `LPort`, `LEdge`, `LLabel`)
//! as an index-based arena. Coordinates are always in ELK's internal
//! left-to-right system: layers advance along `x`, nodes stack along `y`.

use super::random::JavaRandom;

pub type GraphId = usize;
pub type NodeId = usize;
pub type PortId = usize;
pub type EdgeId = usize;
pub type LabelId = usize;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct V {
    pub x: f64,
    pub y: f64,
}

impl V {
    pub fn new(x: f64, y: f64) -> Self {
        V { x, y }
    }
}

impl std::ops::Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V::new(self.x + o.x, self.y + o.y)
    }
}

/// Insets, used for paddings and margins.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Insets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// Port sides in ELK's enum order, which its sorts rely on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Side {
    #[default]
    Undefined,
    North,
    East,
    South,
    West,
}

impl Side {
    /// The next side clockwise.
    pub fn right(self) -> Side {
        match self {
            Side::Undefined => Side::Undefined,
            Side::North => Side::East,
            Side::East => Side::South,
            Side::South => Side::West,
            Side::West => Side::North,
        }
    }

    pub fn left(self) -> Side {
        self.right().right().right()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Normal,
    LongEdge,
    ExternalPort,
    Label,
}

/// Port constraints, from least to most constrained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum PortCon {
    #[default]
    Free,
    FixedSide,
    FixedOrder,
    FixedPos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerCon {
    #[default]
    None,
    First,
    FirstSeparate,
    Last,
    LastSeparate,
}

/// Whether an external port takes edges into the nested graph or out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortType {
    Input,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CycleBreaking {
    #[default]
    Greedy,
    DepthFirst,
    ModelOrder,
    GreedyModelOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModelOrder {
    #[default]
    None,
    NodesAndEdges,
    PreferEdges,
    PreferNodes,
}

/// The layout options of one graph that mermaid can influence. The defaults
/// are ELK's, which is what mermaid leaves nested subgraphs with.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// `spacing.baseValue`, from which every other spacing derives.
    pub base: f64,
    pub cycle_breaking: CycleBreaking,
    pub model_order: ModelOrder,
    pub force_node_model_order: bool,
    pub merge_edges: bool,
    pub unnecessary_bends: bool,
    /// Whether layers run along `y` in the output (for label sizing).
    pub vertical: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            base: 20.0,
            cycle_breaking: CycleBreaking::default(),
            model_order: ModelOrder::default(),
            force_node_model_order: false,
            merge_edges: false,
            unnecessary_bends: false,
            vertical: false,
        }
    }
}

/// Spacings scaled from the base value (ELK's defaults assume 20).
impl Options {
    fn scaled(&self, default: f64) -> f64 {
        default / 20.0 * self.base
    }
    pub fn node_node(&self) -> f64 {
        self.scaled(20.0)
    }
    pub fn edge_node(&self) -> f64 {
        self.scaled(10.0)
    }
    pub fn edge_edge(&self) -> f64 {
        self.scaled(10.0)
    }
    pub fn port_port(&self) -> f64 {
        self.scaled(10.0)
    }
    pub fn edge_label(&self) -> f64 {
        self.scaled(2.0)
    }
    pub fn label_port_vertical(&self) -> f64 {
        self.scaled(1.0)
    }
    pub fn node_self_loop(&self) -> f64 {
        self.scaled(10.0)
    }
    pub fn component(&self) -> f64 {
        self.scaled(20.0)
    }
    pub fn node_node_layers(&self) -> f64 {
        self.scaled(20.0)
    }
    pub fn edge_node_layers(&self) -> f64 {
        self.scaled(10.0)
    }
    pub fn edge_edge_layers(&self) -> f64 {
        self.scaled(10.0)
    }
}

/// ELK's `GraphProperties`, which decide the intermediate processors to run.
#[derive(Debug, Clone, Copy, Default)]
pub struct Flags {
    pub external_ports: bool,
    pub non_free_ports: bool,
    pub hyperedges: bool,
    pub self_loops: bool,
    pub center_labels: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Layer {
    pub nodes: Vec<NodeId>,
    pub width: f64,
}

#[derive(Debug, Clone)]
pub struct Graph {
    pub parent: Option<NodeId>,
    pub opts: Options,
    pub flags: Flags,
    pub rng: JavaRandom,
    pub padding: Insets,
    pub size: V,
    pub offset: V,
    pub layerless: Vec<NodeId>,
    pub layers: Vec<Layer>,
    /// Nodes taken out for the separate first and last layers.
    pub hidden: Vec<NodeId>,
    /// Crossing minimisation still tries the model order first.
    pub first_try: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub graph: GraphId,
    pub kind: Kind,
    pub pos: V,
    pub size: V,
    pub margin: Insets,
    pub ports: Vec<PortId>,
    pub nested: Option<GraphId>,
    pub layer: Option<usize>,
    pub id: usize,
    pub port_con: PortCon,
    /// Constraints before `PortSideProcessor` fixed the sides.
    pub free_ports: bool,
    pub layer_con: Option<LayerCon>,
    pub hidden_first: bool,
    pub hidden_last: bool,
    pub model_order: Option<i32>,
    /// External port dummies: the side of the parent and the port there.
    pub ext_side: Side,
    pub ext_port: Option<PortId>,
    pub border_offset: f64,
    /// Long edge and label dummies: the ports the whole edge connects.
    pub long_source: Option<PortId>,
    pub long_target: Option<PortId>,
    pub has_label_dummies: bool,
    pub before_label_dummy: bool,
    pub origin_edge: Option<EdgeId>,
    pub labels: Vec<LabelId>,
    /// The size of a subgraph's title.
    pub title: Option<V>,
    pub self_loops: Option<Box<super::loops::Holder>>,
}

#[derive(Debug, Clone, Default)]
pub struct Port {
    pub node: Option<NodeId>,
    pub pos: V,
    pub side: Side,
    pub incoming: Vec<EdgeId>,
    pub outgoing: Vec<EdgeId>,
    /// The external port dummy standing for this port in the nested graph.
    pub dummy: Option<NodeId>,
    pub border_offset: Option<f64>,
    pub input_collect: bool,
    pub output_collect: bool,
    pub target_node: Option<NodeId>,
    pub id: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Edge {
    pub source: Option<PortId>,
    pub target: Option<PortId>,
    pub bends: Vec<V>,
    pub labels: Vec<LabelId>,
    pub reversed: bool,
    pub model_order: i32,
    /// The hidden end of an edge to a separate first or last layer.
    pub opposite: Option<PortId>,
}

#[derive(Debug, Clone, Default)]
pub struct Label {
    pub pos: V,
    pub size: V,
    /// The cross-hierarchy edge the label belongs to.
    pub origin_edge: Option<EdgeId>,
}

/// ELK's default edge thickness.
pub const THICKNESS: f64 = 1.0;

#[derive(Debug, Clone, Default)]
pub struct Arena {
    pub graphs: Vec<Graph>,
    pub nodes: Vec<Node>,
    pub ports: Vec<Port>,
    pub edges: Vec<Edge>,
    pub labels: Vec<Label>,
}

impl Arena {
    pub fn new_graph(&mut self, opts: Options, padding: Insets) -> GraphId {
        self.graphs.push(Graph {
            parent: None,
            opts,
            flags: Flags::default(),
            rng: JavaRandom::new(1),
            padding,
            size: V::default(),
            offset: V::default(),
            layerless: vec![],
            layers: vec![],
            hidden: vec![],
            first_try: false,
        });
        self.graphs.len() - 1
    }

    /// A node belonging to `g`; the caller adds it to a node list.
    pub fn new_node(&mut self, g: GraphId, kind: Kind) -> NodeId {
        self.nodes.push(Node {
            graph: g,
            kind,
            ..Node::default()
        });
        self.nodes.len() - 1
    }

    pub fn new_port(&mut self, node: NodeId, side: Side) -> PortId {
        self.ports.push(Port {
            node: Some(node),
            side,
            ..Port::default()
        });
        let p = self.ports.len() - 1;
        self.nodes[node].ports.push(p);
        p
    }

    pub fn new_edge(&mut self, source: PortId, target: PortId, like: Option<EdgeId>) -> EdgeId {
        let mut edge = Edge::default();
        if let Some(o) = like {
            edge.model_order = self.edges[o].model_order;
            edge.reversed = self.edges[o].reversed;
        }
        self.edges.push(edge);
        let e = self.edges.len() - 1;
        self.set_source(e, Some(source));
        self.set_target(e, Some(target));
        e
    }

    pub fn set_source(&mut self, e: EdgeId, p: Option<PortId>) {
        if let Some(old) = self.edges[e].source {
            self.ports[old].outgoing.retain(|&x| x != e);
        }
        self.edges[e].source = p;
        if let Some(new) = p {
            self.ports[new].outgoing.push(e);
        }
    }

    pub fn set_target(&mut self, e: EdgeId, p: Option<PortId>) {
        if let Some(old) = self.edges[e].target {
            self.ports[old].incoming.retain(|&x| x != e);
        }
        self.edges[e].target = p;
        if let Some(new) = p {
            self.ports[new].incoming.push(e);
        }
    }

    pub fn set_port_node(&mut self, p: PortId, node: Option<NodeId>) {
        if let Some(old) = self.ports[p].node {
            self.nodes[old].ports.retain(|&x| x != p);
        }
        self.ports[p].node = node;
        if let Some(new) = node {
            self.nodes[new].ports.push(p);
        }
    }

    pub fn src(&self, e: EdgeId) -> PortId {
        self.edges[e].source.expect("edge has a source")
    }
    pub fn tgt(&self, e: EdgeId) -> PortId {
        self.edges[e].target.expect("edge has a target")
    }
    pub fn owner(&self, p: PortId) -> NodeId {
        self.ports[p].node.expect("port has a node")
    }
    pub fn src_node(&self, e: EdgeId) -> NodeId {
        self.owner(self.src(e))
    }
    pub fn tgt_node(&self, e: EdgeId) -> NodeId {
        self.owner(self.tgt(e))
    }
    pub fn is_self_loop(&self, e: EdgeId) -> bool {
        match (self.edges[e].source, self.edges[e].target) {
            (Some(a), Some(b)) => {
                self.ports[a].node.is_some() && self.ports[a].node == self.ports[b].node
            }
            _ => false,
        }
    }
    /// The end of `e` that is not `p`.
    pub fn other_end(&self, e: EdgeId, p: PortId) -> PortId {
        if self.src(e) == p {
            self.tgt(e)
        } else {
            self.src(e)
        }
    }

    /// A port's edges, incoming first.
    pub fn connected(&self, p: PortId) -> impl Iterator<Item = EdgeId> + '_ {
        let p = &self.ports[p];
        p.incoming.iter().chain(&p.outgoing).copied()
    }
    pub fn degree(&self, p: PortId) -> usize {
        self.ports[p].incoming.len() + self.ports[p].outgoing.len()
    }
    /// Incoming minus outgoing edges.
    pub fn net_flow(&self, p: PortId) -> i32 {
        self.ports[p].incoming.len() as i32 - self.ports[p].outgoing.len() as i32
    }

    pub fn node_out(&self, n: NodeId) -> Vec<EdgeId> {
        self.nodes[n]
            .ports
            .iter()
            .flat_map(|&p| self.ports[p].outgoing.iter().copied())
            .collect()
    }
    pub fn node_in(&self, n: NodeId) -> Vec<EdgeId> {
        self.nodes[n]
            .ports
            .iter()
            .flat_map(|&p| self.ports[p].incoming.iter().copied())
            .collect()
    }
    /// A node's edges port by port, incoming before outgoing.
    pub fn node_edges(&self, n: NodeId) -> Vec<EdgeId> {
        self.nodes[n]
            .ports
            .iter()
            .flat_map(|&p| self.connected(p))
            .collect()
    }
    pub fn side_ports(&self, n: NodeId, side: Side) -> Vec<PortId> {
        self.nodes[n]
            .ports
            .iter()
            .copied()
            .filter(|&p| self.ports[p].side == side)
            .collect()
    }

    /// A port's position relative to its graph.
    pub fn anchor(&self, p: PortId) -> V {
        self.nodes[self.owner(p)].pos + self.ports[p].pos
    }

    pub fn layer_of(&self, n: NodeId) -> usize {
        self.nodes[n].layer.expect("node has a layer")
    }

    /// Refreshes every node's layer index after layers changed.
    pub fn reindex_layers(&mut self, g: GraphId) {
        for l in 0..self.graphs[g].layers.len() {
            for i in 0..self.graphs[g].layers[l].nodes.len() {
                let n = self.graphs[g].layers[l].nodes[i];
                self.nodes[n].layer = Some(l);
            }
        }
    }

    pub fn layer_nodes(&self, g: GraphId) -> Vec<NodeId> {
        self.graphs[g]
            .layers
            .iter()
            .flat_map(|l| l.nodes.iter().copied())
            .collect()
    }

    /// Reverses an edge, moving it to collector ports where edges are merged.
    pub fn reverse(&mut self, e: EdgeId) {
        let (source, target) = (self.src(e), self.tgt(e));
        self.set_source(e, None);
        self.set_target(e, None);
        let new_source = if self.ports[target].input_collect {
            self.collector(self.owner(target), PortType::Output, Side::East)
        } else {
            target
        };
        self.set_source(e, Some(new_source));
        let new_target = if self.ports[source].output_collect {
            self.collector(self.owner(source), PortType::Input, Side::West)
        } else {
            source
        };
        self.set_target(e, Some(new_target));
        let edge = &mut self.edges[e];
        edge.reversed = !edge.reversed;
        edge.bends.reverse();
    }

    /// The port that collects all merged edges of one direction.
    pub fn collector(&mut self, n: NodeId, ty: PortType, side: Side) -> PortId {
        let is = |p: &Port| match ty {
            PortType::Input => p.input_collect,
            PortType::Output => p.output_collect,
        };
        if let Some(&p) = self.nodes[n].ports.iter().find(|&&p| is(&self.ports[p])) {
            return p;
        }
        let p = self.new_port(n, side);
        let size = self.nodes[n].size;
        let port = &mut self.ports[p];
        port.input_collect = ty == PortType::Input;
        port.output_collect = ty == PortType::Output;
        port.pos = match side {
            Side::East => V::new(size.x, size.y / 2.0),
            _ => V::new(0.0, size.y / 2.0),
        };
        p
    }

    /// Whether `n` lies strictly inside `ancestor`.
    pub fn is_descendant(&self, n: NodeId, ancestor: NodeId) -> bool {
        let mut cur = self.graphs[self.nodes[n].graph].parent;
        while let Some(p) = cur {
            if p == ancestor {
                return true;
            }
            cur = self.graphs[self.nodes[p].graph].parent;
        }
        false
    }

    /// Orders of nodes per layer, as crossing minimisation works on them.
    pub fn node_order(&self, g: GraphId) -> Vec<Vec<NodeId>> {
        self.graphs[g]
            .layers
            .iter()
            .map(|l| l.nodes.clone())
            .collect()
    }
}
