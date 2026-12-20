//! A port of the fCoSE force-directed layout (`cytoscape-fcose` 2.2.0 over
//! `cose-base` 2.2.0 and `layout-base` 2.0.1), as mermaid runs it for
//! architecture diagrams: `quality: 'proof'`, `randomize: false`,
//! `animate: false`, with alignment and relative-placement constraints.
//!
//! With `randomize: false` there is no spectral phase: the layout starts
//! from the nodes' current positions, enforces the constraints on them
//! (`ConstraintHandler.handleConstraints`) and then runs the incremental
//! CoSE spring embedder over the compound graph, keeping the constraints as
//! it moves the nodes. mermaid always passes an alignment constraint object,
//! even an empty one, which turns fCoSE's tiling, component packing and tree
//! reduction off, so this port has none of them. The arithmetic follows the
//! JavaScript operation for operation, `Math.random` included (the order in
//! which relative-placement constraints are relaxed is shuffled with it), so
//! positions come out bit for bit the same.

use super::cose::{clip_points, separation_amount, sign, Rect};
use crate::parser::git::V8Random;

/// `LayoutConstants.DEFAULT_GRAPH_MARGIN`.
const GRAPH_MARGIN: f64 = 15.0;
const EMPTY_COMPOUND_NODE_SIZE: f64 = 40.0;
const SIMPLE_NODE_SIZE: f64 = 40.0;
const REPULSION: f64 = 4500.0;
const PER_LEVEL_IDEAL_EDGE_LENGTH_FACTOR: f64 = 0.1;
const GRAVITY: f64 = 0.25;
const GRAVITY_RANGE: f64 = 3.8;
const COMPOUND_GRAVITY: f64 = 1.0;
const COMPOUND_GRAVITY_RANGE: f64 = 1.5;
const COOLING_FACTOR_INCREMENTAL: f64 = 0.3;
const MAX_NODE_DISPLACEMENT_INCREMENTAL: f64 = 100.0;
const CONVERGENCE_CHECK_PERIOD: usize = 100;
const GRID_CALCULATION_CHECK_PERIOD: usize = 10;
const FINAL_TEMPERATURE: f64 = 0.04;
const INT_MAX: f64 = 2_147_483_647.0;

/// A node handed to the layout, in cytoscape's element order.
#[derive(Debug, Clone)]
pub struct InNode {
    pub id: String,
    /// The parent's index in the input list.
    pub parent: Option<usize>,
    /// The node's centre (cytoscape's position).
    pub x: f64,
    pub y: f64,
    /// `layoutDimensions`: the outer width and height.
    pub w: f64,
    pub h: f64,
    /// `parseInt(node.css('padding'))`.
    pub padding: f64,
}

/// An edge handed to the layout.
#[derive(Debug, Clone)]
pub struct InEdge {
    pub source: usize,
    pub target: usize,
    pub ideal_length: f64,
    pub elasticity: f64,
}

/// A relative-placement constraint: `a` left of (or above) `b` by `gap`.
#[derive(Debug, Clone)]
pub struct Relative {
    pub horizontal: bool,
    pub a: String,
    pub b: String,
    pub gap: f64,
}

/// fCoSE's `alignmentConstraint` and `relativePlacementConstraint`.
#[derive(Debug, Clone, Default)]
pub struct Constraints {
    /// Groups of node ids sharing a y.
    pub horizontal: Vec<Vec<String>>,
    /// Groups of node ids sharing an x.
    pub vertical: Vec<Vec<String>>,
    pub relative: Vec<Relative>,
}

#[derive(Debug, Clone, Default)]
struct Node {
    id: String,
    rect: Rect,
    /// The graph holding the node.
    owner: usize,
    /// The node's own child graph, for a compound.
    child: Option<usize>,
    edges: Vec<usize>,
    /// `paddingLeft` (the margin of the child graph); `None` for the root
    /// graph's parent.
    padding: Option<f64>,
    no_of_children: f64,
    estimated_size: f64,
    inclusion_depth: f64,
    spring: (f64, f64),
    repulsion: (f64, f64),
    gravitation: (f64, f64),
    displacement: (f64, f64),
    grid: (i64, i64, i64, i64),
    surrounding: Vec<usize>,
}

#[derive(Debug, Clone, Default)]
struct Graph {
    /// The node this graph is the child of.
    parent: usize,
    nodes: Vec<usize>,
    edges: Vec<usize>,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    estimated_size: f64,
    is_connected: bool,
}

#[derive(Debug, Clone, Default)]
struct Edge {
    source: usize,
    target: usize,
    ideal_length: f64,
    elasticity: f64,
    inter_graph: bool,
    lca: usize,
    source_in_lca: usize,
    target_in_lca: usize,
    length: f64,
    length_x: f64,
    length_y: f64,
    overlapping: bool,
}

/// An insertion-ordered map with string keys (a JavaScript `Map`).
#[derive(Debug, Clone)]
struct OMap<V> {
    keys: Vec<String>,
    vals: Vec<V>,
}

impl<V> Default for OMap<V> {
    fn default() -> Self {
        OMap {
            keys: Vec::new(),
            vals: Vec::new(),
        }
    }
}

impl<V> OMap<V> {
    fn idx(&self, k: &str) -> Option<usize> {
        self.keys.iter().position(|x| x == k)
    }
    fn has(&self, k: &str) -> bool {
        self.idx(k).is_some()
    }
    fn get(&self, k: &str) -> Option<&V> {
        self.idx(k).map(|i| &self.vals[i])
    }
    fn get_mut(&mut self, k: &str) -> Option<&mut V> {
        self.idx(k).map(|i| &mut self.vals[i])
    }
    fn set(&mut self, k: &str, v: V) {
        match self.idx(k) {
            Some(i) => self.vals[i] = v,
            None => {
                self.keys.push(k.to_string());
                self.vals.push(v);
            }
        }
    }
}

/// A DAG edge of the relative-placement constraints.
#[derive(Debug, Clone)]
struct Adj {
    id: String,
    gap: f64,
    horizontal: bool,
}

struct Fcose<'r> {
    nodes: Vec<Node>,
    graphs: Vec<Graph>,
    /// The graph manager's graph list (indices into `graphs`).
    graph_order: Vec<usize>,
    edges: Vec<Edge>,
    /// The graph manager's inter-graph edges.
    inter_edges: Vec<usize>,
    root: usize,
    /// Nodes gravity applies to.
    gravity_nodes: Vec<usize>,
    constraints: Constraints,
    rng: &'r mut V8Random,
    // FDLayout state
    ideal_edge_length: f64,
    min_repulsion_dist: f64,
    total_iterations: usize,
    cooling_cycle: f64,
    max_cooling_cycle: f64,
    cooling_factor: f64,
    initial_cooling_factor: f64,
    max_iterations: usize,
    total_displacement: f64,
    old_total_displacement: f64,
    total_displacement_threshold: f64,
    repulsion_range: f64,
    grid: Vec<Vec<Vec<usize>>>,
    // constraint state (`initConstraintVariables`)
    dummy_to_node_v: OMap<Vec<String>>,
    dummy_to_node_h: OMap<Vec<String>>,
    in_relative_h: Vec<String>,
    in_relative_v: Vec<String>,
    relative_map_h: OMap<Vec<(bool, String, f64)>>,
    relative_map_v: OMap<Vec<(bool, String, f64)>>,
    temp_pos_h: OMap<f64>,
    temp_pos_v: OMap<f64>,
}

/// Lay out `nodes` and `edges` under `constraints`, returning each node's
/// rect (left, top, width, height) as the layout leaves it, before
/// `relocateComponent`. `rng` is the page's `Math.random`.
pub fn layout(
    nodes: &[InNode],
    edges: &[InEdge],
    constraints: &Constraints,
    rng: &mut V8Random,
) -> Vec<Option<(f64, f64, f64, f64)>> {
    if nodes.is_empty() {
        return Vec::new();
    }
    let mut f = Fcose {
        nodes: Vec::new(),
        graphs: Vec::new(),
        graph_order: Vec::new(),
        edges: Vec::new(),
        inter_edges: Vec::new(),
        root: 0,
        gravity_nodes: Vec::new(),
        constraints: constraints.clone(),
        rng,
        ideal_edge_length: 50.0,
        min_repulsion_dist: 5.0,
        total_iterations: 0,
        cooling_cycle: 0.0,
        max_cooling_cycle: 0.0,
        cooling_factor: COOLING_FACTOR_INCREMENTAL,
        initial_cooling_factor: COOLING_FACTOR_INCREMENTAL,
        max_iterations: 2500,
        total_displacement: 0.0,
        old_total_displacement: 0.0,
        total_displacement_threshold: 0.0,
        repulsion_range: 0.0,
        grid: Vec::new(),
        dummy_to_node_v: OMap::default(),
        dummy_to_node_h: OMap::default(),
        in_relative_h: Vec::new(),
        in_relative_v: Vec::new(),
        relative_map_h: OMap::default(),
        relative_map_v: OMap::default(),
        temp_pos_h: OMap::default(),
        temp_pos_v: OMap::default(),
    };
    // `addRoot`: the root graph and its (padding-less) parent node.
    let root_parent = f.new_node(String::new(), Rect::default(), None);
    f.root = f.add_graph(root_parent);
    // `processChildrenList` over the top-most nodes.
    let mut id_to_l = vec![usize::MAX; nodes.len()];
    let has_children: Vec<bool> = (0..nodes.len())
        .map(|i| nodes.iter().any(|n| n.parent == Some(i)))
        .collect();
    let top: Vec<usize> = (0..nodes.len())
        .filter(|&i| nodes[i].parent.is_none())
        .collect();
    f.process_children(f.root, &top, nodes, &has_children, &mut id_to_l);
    // `processEdges`.
    let mut ideal_total = 0.0;
    let mut edge_count = 0usize;
    for e in edges {
        let (s, t) = (id_to_l[e.source], id_to_l[e.target]);
        if s == usize::MAX || t == usize::MAX || s == t || f.edges_between(s, t) {
            continue;
        }
        f.add_edge(s, t, e.ideal_length, e.elasticity);
        ideal_total += e.ideal_length;
        edge_count += 1;
    }
    let default_edge_length = if edge_count > 0 {
        ideal_total / edge_count as f64
    } else {
        50.0
    };
    f.min_repulsion_dist = default_edge_length / 10.0;
    f.ideal_edge_length = if default_edge_length < 10.0 {
        10.0
    } else {
        default_edge_length
    };
    f.run_layout(default_edge_length);

    // `relocateComponent` is done by the caller, which knows the original
    // centre: hand back every laid-out node's rect.
    id_to_l
        .iter()
        .map(|&l| {
            (l != usize::MAX).then(|| {
                let r = f.nodes[l].rect;
                (r.x, r.y, r.w, r.h)
            })
        })
        .collect()
}

impl<'r> Fcose<'r> {
    fn new_node(&mut self, id: String, rect: Rect, padding: Option<f64>) -> usize {
        self.nodes.push(Node {
            id,
            rect,
            padding,
            no_of_children: 1.0,
            ..Default::default()
        });
        self.nodes.len() - 1
    }

    /// `LGraphManager.add(graph, parentNode)`.
    fn add_graph(&mut self, parent: usize) -> usize {
        self.graphs.push(Graph {
            parent,
            ..Default::default()
        });
        let g = self.graphs.len() - 1;
        self.graph_order.push(g);
        self.nodes[parent].child = Some(g);
        g
    }

    fn add_node_to(&mut self, g: usize, n: usize) {
        self.nodes[n].owner = g;
        self.graphs[g].nodes.push(n);
    }

    fn process_children(
        &mut self,
        graph: usize,
        children: &[usize],
        input: &[InNode],
        has_children: &[bool],
        id_to_l: &mut [usize],
    ) {
        for &c in children {
            let n = &input[c];
            let rect = Rect {
                x: n.x - n.w / 2.0,
                y: n.y - n.h / 2.0,
                w: n.w,
                h: n.h,
            };
            let l = self.new_node(n.id.clone(), rect, Some(n.padding));
            self.add_node_to(graph, l);
            id_to_l[c] = l;
            if has_children[c] {
                let g = self.add_graph(l);
                let kids: Vec<usize> = (0..input.len())
                    .filter(|&i| input[i].parent == Some(c))
                    .collect();
                self.process_children(g, &kids, input, has_children, id_to_l);
            }
        }
    }

    fn edges_between(&self, a: usize, b: usize) -> bool {
        self.nodes[a].edges.iter().any(|&e| {
            let e = &self.edges[e];
            e.target == b || e.source == b
        })
    }

    fn add_edge(&mut self, s: usize, t: usize, ideal: f64, elasticity: f64) {
        let sg = self.nodes[s].owner;
        let tg = self.nodes[t].owner;
        self.edges.push(Edge {
            source: s,
            target: t,
            ideal_length: ideal,
            elasticity,
            inter_graph: sg != tg,
            ..Default::default()
        });
        let e = self.edges.len() - 1;
        if sg == tg {
            self.graphs[sg].edges.push(e);
        } else {
            self.inter_edges.push(e);
        }
        self.nodes[s].edges.push(e);
        if t != s {
            self.nodes[t].edges.push(e);
        }
    }

    fn all_nodes(&self) -> Vec<usize> {
        self.graph_order
            .iter()
            .flat_map(|&g| self.graphs[g].nodes.iter().copied())
            .collect()
    }

    fn all_edges(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .graph_order
            .iter()
            .flat_map(|&g| self.graphs[g].edges.iter().copied())
            .collect();
        v.extend(self.inter_edges.iter().copied());
        v
    }

    /// The node owning graph `g` (`graph.getParent()`).
    fn parent_of_graph(&self, g: usize) -> usize {
        self.graphs[g].parent
    }

    // -----------------------------------------------------------------
    // Layout.runLayout / CoSELayout.classicLayout
    // -----------------------------------------------------------------

    fn run_layout(&mut self, default_edge_length: f64) {
        if self.graphs[self.root].nodes.is_empty() {
            return;
        }
        // classicLayout
        self.gravity_nodes = self.calculate_nodes_to_apply_gravitation_to();
        for n in self.all_nodes() {
            self.nodes[n].no_of_children = self.no_of_children(n);
        }
        self.calc_lowest_common_ancestors();
        self.calc_inclusion_tree_depths(self.root, 1.0);
        self.calc_graph_estimated_size(self.root);
        self.calc_ideal_edge_lengths();
        // mermaid always passes an alignment constraint object (if empty),
        // so trees are never reduced and the constraints always handled.
        self.handle_constraints();
        self.init_constraint_variables();
        self.init_spring_embedder(default_edge_length);
        loop {
            if self.tick() {
                break;
            }
        }
        self.update_bounds();
    }

    fn calculate_nodes_to_apply_gravitation_to(&mut self) -> Vec<usize> {
        let mut list = Vec::new();
        for gi in 0..self.graph_order.len() {
            let g = self.graph_order[gi];
            self.update_connected(g);
            if !self.graphs[g].is_connected {
                list.extend(self.graphs[g].nodes.iter().copied());
            }
        }
        list
    }

    fn with_children(&self, n: usize, out: &mut Vec<usize>) {
        if !out.contains(&n) {
            out.push(n);
        }
        if let Some(c) = self.nodes[n].child {
            for &k in &self.graphs[c].nodes {
                self.with_children(k, out);
            }
        }
    }

    /// `LEdge.getOtherEndInGraph`.
    fn other_end_in_graph(&self, e: usize, n: usize, g: usize) -> Option<usize> {
        let edge = &self.edges[e];
        let mut other = if edge.source == n {
            edge.target
        } else {
            edge.source
        };
        loop {
            let owner = self.nodes[other].owner;
            if owner == g {
                return Some(other);
            }
            if owner == self.root {
                return None;
            }
            other = self.graphs[owner].parent;
        }
    }

    fn update_connected(&mut self, g: usize) {
        if self.graphs[g].nodes.is_empty() {
            self.graphs[g].is_connected = true;
            return;
        }
        let mut queue = std::collections::VecDeque::new();
        let mut visited: Vec<usize> = Vec::new();
        let first = self.graphs[g].nodes[0];
        let mut kids = Vec::new();
        self.with_children(first, &mut kids);
        for k in kids {
            queue.push_back(k);
            if !visited.contains(&k) {
                visited.push(k);
            }
        }
        while let Some(cur) = queue.pop_front() {
            let edges = self.nodes[cur].edges.clone();
            for e in edges {
                if let Some(nb) = self.other_end_in_graph(e, cur, g) {
                    if !visited.contains(&nb) {
                        let mut kids = Vec::new();
                        self.with_children(nb, &mut kids);
                        for k in kids {
                            queue.push_back(k);
                            if !visited.contains(&k) {
                                visited.push(k);
                            }
                        }
                    }
                }
            }
        }
        let n = self.graphs[g].nodes.len();
        let mut connected = false;
        if visited.len() >= n {
            let in_graph = visited
                .iter()
                .filter(|&&v| self.nodes[v].owner == g)
                .count();
            connected = in_graph == n;
        }
        self.graphs[g].is_connected = connected;
    }

    fn no_of_children(&self, n: usize) -> f64 {
        let mut c = 0.0;
        match self.nodes[n].child {
            None => c = 1.0,
            Some(g) => {
                for &k in &self.graphs[g].nodes {
                    c += self.no_of_children(k);
                }
            }
        }
        if c == 0.0 {
            1.0
        } else {
            c
        }
    }

    fn calc_lowest_common_ancestors(&mut self) {
        for e in self.all_edges() {
            let (s, t) = (self.edges[e].source, self.edges[e].target);
            let mut lca = None;
            let mut source_in_lca = s;
            let mut target_in_lca = t;
            if s == t {
                self.edges[e].lca = self.nodes[s].owner;
                self.edges[e].source_in_lca = s;
                self.edges[e].target_in_lca = t;
                continue;
            }
            let mut source_ancestor = self.nodes[s].owner;
            while lca.is_none() {
                target_in_lca = t;
                let mut target_ancestor = self.nodes[t].owner;
                while lca.is_none() {
                    if target_ancestor == source_ancestor {
                        lca = Some(target_ancestor);
                        break;
                    }
                    if target_ancestor == self.root {
                        break;
                    }
                    target_in_lca = self.graphs[target_ancestor].parent;
                    target_ancestor = self.nodes[target_in_lca].owner;
                }
                if source_ancestor == self.root {
                    break;
                }
                if lca.is_none() {
                    source_in_lca = self.graphs[source_ancestor].parent;
                    source_ancestor = self.nodes[source_in_lca].owner;
                }
            }
            let edge = &mut self.edges[e];
            edge.lca = lca.unwrap_or(self.root);
            edge.source_in_lca = source_in_lca;
            edge.target_in_lca = target_in_lca;
        }
    }

    fn calc_inclusion_tree_depths(&mut self, g: usize, depth: f64) {
        for n in self.graphs[g].nodes.clone() {
            self.nodes[n].inclusion_depth = depth;
            if let Some(c) = self.nodes[n].child {
                self.calc_inclusion_tree_depths(c, depth + 1.0);
            }
        }
    }

    fn graph_inclusion_depth(&self, g: usize) -> f64 {
        if g == self.root {
            1.0
        } else {
            self.nodes[self.graphs[g].parent].inclusion_depth
        }
    }

    fn calc_node_estimated_size(&mut self, n: usize) -> f64 {
        match self.nodes[n].child {
            None => {
                let r = self.nodes[n].rect;
                let s = (r.w + r.h) / 2.0;
                self.nodes[n].estimated_size = s;
                s
            }
            Some(g) => {
                let s = self.calc_graph_estimated_size(g);
                let node = &mut self.nodes[n];
                node.estimated_size = s;
                node.rect.w = s;
                node.rect.h = s;
                s
            }
        }
    }

    fn calc_graph_estimated_size(&mut self, g: usize) -> f64 {
        let mut size = 0.0;
        let nodes = self.graphs[g].nodes.clone();
        for &n in &nodes {
            size += self.calc_node_estimated_size(n);
        }
        let s = if size == 0.0 {
            EMPTY_COMPOUND_NODE_SIZE
        } else {
            size / (nodes.len() as f64).sqrt()
        };
        self.graphs[g].estimated_size = s;
        s
    }

    fn calc_ideal_edge_lengths(&mut self) {
        for e in self.all_edges() {
            if !self.edges[e].inter_graph {
                continue;
            }
            let edge = &self.edges[e];
            let original = edge.ideal_length;
            let size_s = self.nodes[edge.source_in_lca].estimated_size;
            let size_t = self.nodes[edge.target_in_lca].estimated_size;
            let mut ideal = original;
            ideal += size_s + size_t - 2.0 * SIMPLE_NODE_SIZE;
            let lca_depth = self.graph_inclusion_depth(edge.lca);
            ideal += original
                * PER_LEVEL_IDEAL_EDGE_LENGTH_FACTOR
                * (self.nodes[edge.source].inclusion_depth
                    + self.nodes[edge.target].inclusion_depth
                    - 2.0 * lca_depth);
            self.edges[e].ideal_length = ideal;
        }
    }

    fn init_spring_embedder(&mut self, default_edge_length: f64) {
        let s = self.all_nodes().len();
        // incremental (fewer than ADAPTATION_LOWER_NODE_LIMIT nodes keep the
        // cooling factor)
        if s > 1000 {
            let cf = self.cooling_factor;
            self.cooling_factor =
                (cf * 0.33).max(cf - (s as f64 - 1000.0) / (5000.0 - 1000.0) * cf * (1.0 - 0.33));
        }
        self.max_iterations = (s * 5).max(self.max_iterations);
        let threshold_per_node = 3.0 * default_edge_length / 100.0;
        self.total_displacement_threshold = threshold_per_node * s as f64;
        // CoSELayout.calcRepulsionRange (level 0)
        self.repulsion_range = 2.0 * (0.0 + 1.0) * self.ideal_edge_length;
        self.cooling_cycle = 0.0;
        self.max_cooling_cycle = self.max_iterations as f64 / CONVERGENCE_CHECK_PERIOD as f64;
    }

    fn tick(&mut self) -> bool {
        self.total_iterations += 1;
        if self.total_iterations == self.max_iterations {
            return true;
        }
        if self
            .total_iterations
            .is_multiple_of(CONVERGENCE_CHECK_PERIOD)
        {
            if self.is_converged() {
                return true;
            }
            self.cooling_cycle += 1.0;
            // quality 'proof': the cooling adjuster stays 1
            let exponent = (100.0 * (self.initial_cooling_factor - FINAL_TEMPERATURE)).ln()
                / self.max_cooling_cycle.ln();
            let p = cooling_pow(
                self.cooling_cycle,
                exponent,
                self.initial_cooling_factor,
                self.max_cooling_cycle,
            );
            self.cooling_factor =
                (self.initial_cooling_factor - p / 100.0 * 1.0).max(FINAL_TEMPERATURE);
        }
        self.total_displacement = 0.0;
        self.update_bounds();
        self.calc_spring_forces();
        self.calc_repulsion_forces();
        self.calc_gravitational_forces();
        self.move_nodes();
        false
    }

    fn is_converged(&mut self) -> bool {
        let mut oscillating = false;
        if self.total_iterations as f64 > self.max_iterations as f64 / 3.0 {
            oscillating = (self.total_displacement - self.old_total_displacement).abs() < 2.0;
        }
        let converged = self.total_displacement < self.total_displacement_threshold;
        self.old_total_displacement = self.total_displacement;
        converged || oscillating
    }

    // -----------------------------------------------------------------
    // Bounds
    // -----------------------------------------------------------------

    fn update_bounds(&mut self) {
        self.update_graph_bounds(self.root, true);
    }

    fn update_node_bounds(&mut self, n: usize) {
        let Some(g) = self.nodes[n].child else {
            return;
        };
        if self.graphs[g].nodes.is_empty() {
            return;
        }
        self.update_graph_bounds(g, true);
        let gr = &self.graphs[g];
        let (l, t, r, b) = (gr.left, gr.top, gr.right, gr.bottom);
        let node = &mut self.nodes[n];
        node.rect.x = l;
        node.rect.y = t;
        node.rect.w = r - l;
        node.rect.h = b - t;
    }

    fn update_graph_bounds(&mut self, g: usize, recursive: bool) {
        let mut left = INT_MAX;
        let mut right = -INT_MAX;
        let mut top = INT_MAX;
        let mut bottom = -INT_MAX;
        let nodes = self.graphs[g].nodes.clone();
        for &n in &nodes {
            if recursive && self.nodes[n].child.is_some() {
                self.update_node_bounds(n);
            }
            let r = self.nodes[n].rect;
            if left > r.x {
                left = r.x;
            }
            if right < r.right() {
                right = r.right();
            }
            if top > r.y {
                top = r.y;
            }
            if bottom < r.bottom() {
                bottom = r.bottom();
            }
        }
        let bx = left;
        let by = top;
        let bw = right - left;
        let bh = bottom - top;
        if nodes.is_empty() {
            return;
        }
        let parent = self.parent_of_graph(self.nodes[nodes[0]].owner);
        let margin = self.nodes[parent].padding.unwrap_or(GRAPH_MARGIN);
        let gr = &mut self.graphs[g];
        gr.left = bx - margin;
        gr.right = bx + bw + margin;
        gr.top = by - margin;
        gr.bottom = by + bh + margin;
    }

    // -----------------------------------------------------------------
    // Forces
    // -----------------------------------------------------------------

    fn calc_spring_forces(&mut self) {
        for e in self.all_edges() {
            self.calc_spring_force(e);
        }
    }

    fn calc_spring_force(&mut self, e: usize) {
        let (s, t) = (self.edges[e].source, self.edges[e].target);
        // updateLength
        let tr = self.nodes[t].rect;
        let sr = self.nodes[s].rect;
        match clip_points(&tr, &sr) {
            None => {
                self.edges[e].overlapping = true;
                return;
            }
            Some(c) => {
                let edge = &mut self.edges[e];
                edge.overlapping = false;
                edge.length_x = c[0] - c[2];
                edge.length_y = c[1] - c[3];
                if edge.length_x.abs() < 1.0 {
                    edge.length_x = sign(edge.length_x);
                }
                if edge.length_y.abs() < 1.0 {
                    edge.length_y = sign(edge.length_y);
                }
                edge.length =
                    (edge.length_x * edge.length_x + edge.length_y * edge.length_y).sqrt();
            }
        }
        let edge = &self.edges[e];
        let length = edge.length;
        if length == 0.0 {
            return;
        }
        let spring = edge.elasticity * (length - edge.ideal_length);
        let fx = spring * (edge.length_x / length);
        let fy = spring * (edge.length_y / length);
        self.nodes[s].spring.0 += fx;
        self.nodes[s].spring.1 += fy;
        self.nodes[t].spring.0 -= fx;
        self.nodes[t].spring.1 -= fy;
    }

    fn calc_repulsion_forces(&mut self) {
        let nodes = self.all_nodes();
        if self.total_iterations % GRID_CALCULATION_CHECK_PERIOD == 1 {
            self.update_grid(&nodes);
        }
        let mut processed: Vec<bool> = vec![false; self.nodes.len()];
        for &a in &nodes {
            self.repulsion_of_a_node(a, &processed);
            processed[a] = true;
        }
    }

    fn update_grid(&mut self, nodes: &[usize]) {
        let root = &self.graphs[self.root];
        let (left, top) = (root.left, root.top);
        let size_x = ((root.right - root.left) / self.repulsion_range).ceil() as i64;
        let size_y = ((root.bottom - root.top) / self.repulsion_range).ceil() as i64;
        let (sx, sy) = (size_x.max(0) as usize, size_y.max(0) as usize);
        self.grid = vec![vec![Vec::new(); sy]; sx];
        for &v in nodes {
            let r = self.nodes[v].rect;
            let start_x = ((r.x - left) / self.repulsion_range).floor() as i64;
            let finish_x = ((r.w + r.x - left) / self.repulsion_range).floor() as i64;
            let start_y = ((r.y - top) / self.repulsion_range).floor() as i64;
            let finish_y = ((r.h + r.y - top) / self.repulsion_range).floor() as i64;
            for i in start_x..=finish_x {
                for j in start_y..=finish_y {
                    if i >= 0 && j >= 0 && (i as usize) < sx && (j as usize) < sy {
                        self.grid[i as usize][j as usize].push(v);
                    }
                    self.nodes[v].grid = (start_x, finish_x, start_y, finish_y);
                }
            }
        }
    }

    fn repulsion_of_a_node(&mut self, a: usize, processed: &[bool]) {
        if self.total_iterations % GRID_CALCULATION_CHECK_PERIOD == 1 {
            let mut surrounding: Vec<usize> = Vec::new();
            let (sx, fx, sy, fy) = self.nodes[a].grid;
            let gl = self.grid.len() as i64;
            let gh = self.grid.first().map_or(0, |c| c.len()) as i64;
            for i in (sx - 1)..(fx + 2) {
                for j in (sy - 1)..(fy + 2) {
                    if i < 0 || j < 0 || i >= gl || j >= gh {
                        continue;
                    }
                    for &b in &self.grid[i as usize][j as usize] {
                        if self.nodes[a].owner != self.nodes[b].owner || a == b {
                            continue;
                        }
                        if !processed[b] && !surrounding.contains(&b) {
                            let (ra, rb) = (self.nodes[a].rect, self.nodes[b].rect);
                            let dx = (ra.cx() - rb.cx()).abs() - (ra.w / 2.0 + rb.w / 2.0);
                            let dy = (ra.cy() - rb.cy()).abs() - (ra.h / 2.0 + rb.h / 2.0);
                            if dx <= self.repulsion_range && dy <= self.repulsion_range {
                                surrounding.push(b);
                            }
                        }
                    }
                }
            }
            self.nodes[a].surrounding = surrounding;
        }
        let surrounding = self.nodes[a].surrounding.clone();
        for b in surrounding {
            self.calc_repulsion_force(a, b);
        }
    }

    fn calc_repulsion_force(&mut self, a: usize, b: usize) {
        let ra = self.nodes[a].rect;
        let rb = self.nodes[b].rect;
        if ra.intersects(&rb) {
            let (ox, oy) = separation_amount(&ra, &rb, self.ideal_edge_length_default() / 2.0);
            let fx = 2.0 * ox;
            let fy = 2.0 * oy;
            let (ca, cb) = (self.nodes[a].no_of_children, self.nodes[b].no_of_children);
            let k = ca * cb / (ca + cb);
            self.nodes[a].repulsion.0 -= k * fx;
            self.nodes[a].repulsion.1 -= k * fy;
            self.nodes[b].repulsion.0 += k * fx;
            self.nodes[b].repulsion.1 += k * fy;
        } else {
            let c = clip_points(&ra, &rb).unwrap_or([0.0; 4]);
            let mut dx = c[2] - c[0];
            let mut dy = c[3] - c[1];
            if dx.abs() < self.min_repulsion_dist {
                dx = sign(dx) * self.min_repulsion_dist;
            }
            if dy.abs() < self.min_repulsion_dist {
                dy = sign(dy) * self.min_repulsion_dist;
            }
            let d2 = dx * dx + dy * dy;
            let d = d2.sqrt();
            let (ca, cb) = (self.nodes[a].no_of_children, self.nodes[b].no_of_children);
            let force = (REPULSION / 2.0 + REPULSION / 2.0) * ca * cb / d2;
            let fx = force * dx / d;
            let fy = force * dy / d;
            self.nodes[a].repulsion.0 -= fx;
            self.nodes[a].repulsion.1 -= fy;
            self.nodes[b].repulsion.0 += fx;
            self.nodes[b].repulsion.1 += fy;
        }
    }

    /// `FDLayoutConstants.DEFAULT_EDGE_LENGTH` (the edges' mean ideal length).
    fn ideal_edge_length_default(&self) -> f64 {
        self.min_repulsion_dist * 10.0
    }

    fn calc_gravitational_forces(&mut self) {
        for n in self.gravity_nodes.clone() {
            let owner = self.nodes[n].owner;
            let g = &self.graphs[owner];
            let ocx = (g.right + g.left) / 2.0;
            let ocy = (g.top + g.bottom) / 2.0;
            let r = self.nodes[n].rect;
            let dx = r.cx() - ocx;
            let dy = r.cy() - ocy;
            let adx = dx.abs() + r.w / 2.0;
            let ady = dy.abs() + r.h / 2.0;
            if owner == self.root {
                let est = g.estimated_size * GRAVITY_RANGE;
                if adx > est || ady > est {
                    self.nodes[n].gravitation = (-GRAVITY * dx, -GRAVITY * dy);
                }
            } else {
                let est = g.estimated_size * COMPOUND_GRAVITY_RANGE;
                if adx > est || ady > est {
                    self.nodes[n].gravitation = (
                        -GRAVITY * dx * COMPOUND_GRAVITY,
                        -GRAVITY * dy * COMPOUND_GRAVITY,
                    );
                }
            }
        }
    }

    fn move_nodes(&mut self) {
        let nodes = self.all_nodes();
        for &n in &nodes {
            self.calculate_displacement(n);
        }
        self.update_displacements();
        for &n in &nodes {
            let node = &mut self.nodes[n];
            let simple = node.child.is_none();
            let empty = node
                .child
                .map(|g| self.graphs[g].nodes.is_empty())
                .unwrap_or(false);
            let node = &mut self.nodes[n];
            if simple || empty {
                node.rect.x += node.displacement.0;
                node.rect.y += node.displacement.1;
                self.total_displacement += node.displacement.0.abs() + node.displacement.1.abs();
            }
            node.spring = (0.0, 0.0);
            node.repulsion = (0.0, 0.0);
            node.gravitation = (0.0, 0.0);
            node.displacement = (0.0, 0.0);
        }
    }

    fn calculate_displacement(&mut self, n: usize) {
        let cf = self.cooling_factor;
        let max = cf * MAX_NODE_DISPLACEMENT_INCREMENTAL;
        let node = &mut self.nodes[n];
        node.displacement.0 +=
            cf * (node.spring.0 + node.repulsion.0 + node.gravitation.0) / node.no_of_children;
        node.displacement.1 +=
            cf * (node.spring.1 + node.repulsion.1 + node.gravitation.1) / node.no_of_children;
        if node.displacement.0.abs() > max {
            node.displacement.0 = max * sign(node.displacement.0);
        }
        if node.displacement.1.abs() > max {
            node.displacement.1 = max * sign(node.displacement.1);
        }
        let (dx, dy) = node.displacement;
        if let Some(g) = node.child {
            if !self.graphs[g].nodes.is_empty() {
                self.propagate_displacement(g, dx, dy);
            }
        }
    }

    fn propagate_displacement(&mut self, g: usize, dx: f64, dy: f64) {
        for n in self.graphs[g].nodes.clone() {
            match self.nodes[n].child {
                None => {
                    self.nodes[n].displacement.0 += dx;
                    self.nodes[n].displacement.1 += dy;
                }
                Some(c) => self.propagate_displacement(c, dx, dy),
            }
        }
    }

    // -----------------------------------------------------------------
    // Constraints
    // -----------------------------------------------------------------

    fn node_by_id(&self, id: &str) -> Option<usize> {
        self.all_nodes()
            .into_iter()
            .find(|&n| self.nodes[n].id == id)
    }

    /// `ConstraintHandler.handleConstraints` (the enforcement phase only:
    /// without randomization there is no transformation).
    fn handle_constraints(&mut self) {
        let all = self.all_nodes();
        let mut index: OMap<usize> = OMap::default();
        let mut xs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        for &n in &all {
            if self.nodes[n].child.is_none() {
                index.set(&self.nodes[n].id, xs.len());
                xs.push(self.nodes[n].rect.cx());
                ys.push(self.nodes[n].rect.cy());
            }
        }
        let c = self.constraints.clone();
        // the DAG of relative placements
        let mut dag: OMap<Vec<Adj>> = OMap::default();
        for r in &c.relative {
            let adj = Adj {
                id: r.b.clone(),
                gap: r.gap,
                horizontal: r.horizontal,
            };
            match dag.get_mut(&r.a) {
                Some(v) => v.push(adj),
                None => dag.set(&r.a, vec![adj]),
            }
            if !dag.has(&r.b) {
                dag.set(&r.b, Vec::new());
            }
        }
        let avg = |set: &[String], coords: &[f64], index: &OMap<usize>| -> f64 {
            let mut sum = 0.0;
            let mut seen: Vec<&String> = Vec::new();
            for id in set {
                if seen.contains(&id) {
                    continue;
                }
                seen.push(id);
                sum += coords[*index.get(id).unwrap_or(&0)];
            }
            sum / seen.len() as f64
        };
        // alignment
        for group in &c.vertical {
            let x = avg(group, &xs, &index);
            for id in group {
                if let Some(&i) = index.get(id) {
                    xs[i] = x;
                }
            }
        }
        for group in &c.horizontal {
            let y = avg(group, &ys, &index);
            for id in group {
                if let Some(&i) = index.get(id) {
                    ys[i] = y;
                }
            }
        }
        // relative placement
        if !c.relative.is_empty() {
            let mut node_to_dummy_v: OMap<String> = OMap::default();
            let mut node_to_dummy_h: OMap<String> = OMap::default();
            let mut dummy_to_node_v: OMap<Vec<String>> = OMap::default();
            let mut dummy_to_node_h: OMap<Vec<String>> = OMap::default();
            let mut dummy_pos_v: OMap<f64> = OMap::default();
            let mut dummy_pos_h: OMap<f64> = OMap::default();
            for (i, group) in c.vertical.iter().enumerate() {
                let d = format!("dummy{i}");
                dummy_to_node_v.set(&d, Vec::new());
                for id in group {
                    node_to_dummy_v.set(id, d.clone());
                    dummy_to_node_v.get_mut(&d).unwrap().push(id.clone());
                }
                dummy_pos_v.set(&d, xs[*index.get(&group[0]).unwrap_or(&0)]);
            }
            for (i, group) in c.horizontal.iter().enumerate() {
                let d = format!("dummy{i}");
                dummy_to_node_h.set(&d, Vec::new());
                for id in group {
                    node_to_dummy_h.set(id, d.clone());
                    dummy_to_node_h.get_mut(&d).unwrap().push(id.clone());
                }
                dummy_pos_h.set(&d, ys[*index.get(&group[0]).unwrap_or(&0)]);
            }
            let mut dag_h: OMap<Vec<Adj>> = OMap::default();
            let mut dag_v: OMap<Vec<Adj>> = OMap::default();
            for (k, adjs) in dag.keys.iter().zip(dag.vals.iter()) {
                for adj in adjs {
                    let (n2d, target_dag) = if adj.horizontal {
                        (&node_to_dummy_v, &mut dag_h)
                    } else {
                        (&node_to_dummy_h, &mut dag_v)
                    };
                    let source = n2d.get(k).cloned().unwrap_or_else(|| k.clone());
                    let target = match n2d.get(&adj.id) {
                        Some(d) => Adj {
                            id: d.clone(),
                            gap: adj.gap,
                            horizontal: adj.horizontal,
                        },
                        None => adj.clone(),
                    };
                    let tid = target.id.clone();
                    match target_dag.get_mut(&source) {
                        Some(v) => v.push(target),
                        None => target_dag.set(&source, vec![target]),
                    }
                    if !target_dag.has(&tid) {
                        target_dag.set(&tid, Vec::new());
                    }
                }
            }
            let sources_of = |dag: &OMap<Vec<Adj>>| -> Vec<Vec<String>> {
                let und = dag_to_undirected(dag);
                let comps = find_components(&und);
                let rev = dag_to_reversed(dag);
                comps
                    .iter()
                    .map(|comp| {
                        comp.iter()
                            .filter(|id| rev.get(id).is_none_or(|v| v.is_empty()))
                            .cloned()
                            .collect()
                    })
                    .collect()
            };
            let src_h = sources_of(&dag_h);
            let src_v = sources_of(&dag_v);
            let pos_h = place_relative(&dag_h, &xs, &index, &dummy_pos_v, &src_h);
            let pos_v = place_relative(&dag_v, &ys, &index, &dummy_pos_h, &src_v);
            for (k, &v) in pos_h.keys.iter().zip(pos_h.vals.iter()) {
                match dummy_to_node_v.get(k) {
                    Some(ns) => {
                        for id in ns {
                            if let Some(&i) = index.get(id) {
                                xs[i] = v;
                            }
                        }
                    }
                    None => {
                        if let Some(&i) = index.get(k) {
                            xs[i] = v;
                        }
                    }
                }
            }
            for (k, &v) in pos_v.keys.iter().zip(pos_v.vals.iter()) {
                match dummy_to_node_h.get(k) {
                    Some(ns) => {
                        for id in ns {
                            if let Some(&i) = index.get(id) {
                                ys[i] = v;
                            }
                        }
                    }
                    None => {
                        if let Some(&i) = index.get(k) {
                            ys[i] = v;
                        }
                    }
                }
            }
        }
        for &n in &all {
            if self.nodes[n].child.is_none() {
                let i = *index.get(&self.nodes[n].id).unwrap_or(&0);
                let r = &mut self.nodes[n].rect;
                r.x = xs[i] - r.w / 2.0;
                r.y = ys[i] - r.h / 2.0;
            }
        }
    }

    /// `initConstraintVariables` (`RELAX_MOVEMENT_ON_CONSTRAINTS`).
    fn init_constraint_variables(&mut self) {
        let c = self.constraints.clone();
        if c.relative.is_empty() {
            return;
        }
        let mut node_to_dummy_v: OMap<String> = OMap::default();
        let mut node_to_dummy_h: OMap<String> = OMap::default();
        for (i, group) in c.vertical.iter().enumerate() {
            let d = format!("dummy{i}");
            self.dummy_to_node_v.set(&d, Vec::new());
            for id in group {
                node_to_dummy_v.set(id, d.clone());
                self.dummy_to_node_v.get_mut(&d).unwrap().push(id.clone());
            }
        }
        for (i, group) in c.horizontal.iter().enumerate() {
            let d = format!("dummy{i}");
            self.dummy_to_node_h.set(&d, Vec::new());
            for id in group {
                node_to_dummy_h.set(id, d.clone());
                self.dummy_to_node_h.get_mut(&d).unwrap().push(id.clone());
            }
        }
        for r in &c.relative {
            let n2d = if r.horizontal {
                &node_to_dummy_v
            } else {
                &node_to_dummy_h
            };
            let a = n2d.get(&r.a).cloned().unwrap_or_else(|| r.a.clone());
            let b = n2d.get(&r.b).cloned().unwrap_or_else(|| r.b.clone());
            for id in [&a, &b] {
                let known = if r.horizontal {
                    self.in_relative_h.contains(id)
                } else {
                    self.in_relative_v.contains(id)
                };
                if known {
                    continue;
                }
                let d2n = if r.horizontal {
                    &self.dummy_to_node_v
                } else {
                    &self.dummy_to_node_h
                };
                let real = match d2n.get(id) {
                    Some(ns) => ns[0].clone(),
                    None => id.clone(),
                };
                let rect = self
                    .node_by_id(&real)
                    .map(|n| self.nodes[n].rect)
                    .unwrap_or_default();
                if r.horizontal {
                    self.in_relative_h.push(id.clone());
                    self.relative_map_h.set(id, Vec::new());
                    self.temp_pos_h.set(id, rect.cx());
                } else {
                    self.in_relative_v.push(id.clone());
                    self.relative_map_v.set(id, Vec::new());
                    self.temp_pos_v.set(id, rect.cy());
                }
            }
            let map = if r.horizontal {
                &mut self.relative_map_h
            } else {
                &mut self.relative_map_v
            };
            // (is the other node after this one, other id, gap)
            map.get_mut(&a).unwrap().push((true, b.clone(), r.gap));
            map.get_mut(&b).unwrap().push((false, a.clone(), r.gap));
        }
    }

    fn displacement_of(&self, id: &str, horizontal: bool) -> f64 {
        match self.node_by_id(id) {
            Some(n) => {
                if horizontal {
                    self.nodes[n].displacement.0
                } else {
                    self.nodes[n].displacement.1
                }
            }
            None => 0.0,
        }
    }

    fn set_displacement(&mut self, id: &str, horizontal: bool, v: f64) {
        if let Some(n) = self.node_by_id(id) {
            if horizontal {
                self.nodes[n].displacement.0 = v;
            } else {
                self.nodes[n].displacement.1 = v;
            }
        }
    }

    /// `updateDisplacements`.
    fn update_displacements(&mut self) {
        let c = self.constraints.clone();
        for (groups, horizontal) in [(&c.vertical, true), (&c.horizontal, false)] {
            for group in groups.iter() {
                let mut total = 0.0;
                for id in group {
                    total += self.displacement_of(id, horizontal);
                }
                let avg = total / group.len() as f64;
                for id in group {
                    self.set_displacement(id, horizontal, avg);
                }
            }
        }
        if c.relative.is_empty() {
            return;
        }
        if self.total_iterations.is_multiple_of(10) {
            let mut h = std::mem::take(&mut self.in_relative_h);
            self.shuffle(&mut h);
            self.in_relative_h = h;
            let mut v = std::mem::take(&mut self.in_relative_v);
            self.shuffle(&mut v);
            self.in_relative_v = v;
        }
        for horizontal in [true, false] {
            let order = if horizontal {
                self.in_relative_h.clone()
            } else {
                self.in_relative_v.clone()
            };
            for id in order {
                let d2n = if horizontal {
                    &self.dummy_to_node_v
                } else {
                    &self.dummy_to_node_h
                };
                let members = d2n.get(&id).cloned();
                let mut displacement = match &members {
                    Some(ns) => self.displacement_of(&ns[0], horizontal),
                    None => self.displacement_of(&id, horizontal),
                };
                let (map, temp) = if horizontal {
                    (&self.relative_map_h, &self.temp_pos_h)
                } else {
                    (&self.relative_map_v, &self.temp_pos_v)
                };
                let here = *temp.get(&id).unwrap_or(&0.0);
                for (after, other, gap) in map.get(&id).cloned().unwrap_or_default() {
                    let there = *temp.get(&other).unwrap_or(&0.0);
                    if after {
                        let diff = there - here - displacement;
                        if diff < gap {
                            displacement -= gap - diff;
                        }
                    } else {
                        let diff = here - there + displacement;
                        if diff < gap {
                            displacement += gap - diff;
                        }
                    }
                }
                let temp = if horizontal {
                    &mut self.temp_pos_h
                } else {
                    &mut self.temp_pos_v
                };
                temp.set(&id, here + displacement);
                match members {
                    Some(ns) => {
                        for n in ns {
                            self.set_displacement(&n, horizontal, displacement);
                        }
                    }
                    None => self.set_displacement(&id, horizontal, displacement),
                }
            }
        }
    }

    /// The layout's `shuffle`: only the last third of the list moves.
    fn shuffle(&mut self, array: &mut [String]) {
        let len = array.len();
        if len == 0 {
            return;
        }
        let mut i = len - 1;
        while i as f64 >= 2.0 * len as f64 / 3.0 {
            let j = (self.rng.next_f64() * (i + 1) as f64).floor() as usize;
            array.swap(i, j);
            if i == 0 {
                break;
            }
            i -= 1;
        }
    }
}

fn dag_to_undirected(dag: &OMap<Vec<Adj>>) -> OMap<Vec<Adj>> {
    let mut und: OMap<Vec<Adj>> = OMap::default();
    for k in &dag.keys {
        und.set(k, Vec::new());
    }
    for (k, adjs) in dag.keys.iter().zip(dag.vals.iter()) {
        for adj in adjs {
            und.get_mut(k).unwrap().push(adj.clone());
            if let Some(v) = und.get_mut(&adj.id) {
                v.push(Adj {
                    id: k.clone(),
                    gap: adj.gap,
                    horizontal: adj.horizontal,
                });
            }
        }
    }
    und
}

fn dag_to_reversed(dag: &OMap<Vec<Adj>>) -> OMap<Vec<Adj>> {
    let mut rev: OMap<Vec<Adj>> = OMap::default();
    for k in &dag.keys {
        rev.set(k, Vec::new());
    }
    for (k, adjs) in dag.keys.iter().zip(dag.vals.iter()) {
        for adj in adjs {
            if let Some(v) = rev.get_mut(&adj.id) {
                v.push(Adj {
                    id: k.clone(),
                    gap: adj.gap,
                    horizontal: adj.horizontal,
                });
            }
        }
    }
    rev
}

fn find_components(graph: &OMap<Vec<Adj>>) -> Vec<Vec<String>> {
    let mut comps: Vec<Vec<String>> = Vec::new();
    let mut visited: Vec<String> = Vec::new();
    for k in &graph.keys {
        if visited.contains(k) {
            continue;
        }
        let mut comp = vec![k.clone()];
        visited.push(k.clone());
        let mut queue = std::collections::VecDeque::from([k.clone()]);
        while let Some(cur) = queue.pop_front() {
            for nb in graph.get(&cur).map(|v| v.as_slice()).unwrap_or(&[]) {
                if !visited.contains(&nb.id) {
                    queue.push_back(nb.id.clone());
                    visited.push(nb.id.clone());
                    comp.push(nb.id.clone());
                }
            }
        }
        comps.push(comp);
    }
    comps
}

/// `findAppropriatePositionForRelativePlacement` in its enforcement form
/// (no fixed nodes).
fn place_relative(
    graph: &OMap<Vec<Adj>>,
    coords: &[f64],
    index: &OMap<usize>,
    dummy_positions: &OMap<f64>,
    component_sources: &[Vec<String>],
) -> OMap<f64> {
    let coord = |id: &str| -> f64 {
        match index.get(id) {
            Some(&i) => coords[i],
            None => *dummy_positions.get(id).unwrap_or(&0.0),
        }
    };
    let mut in_deg: OMap<usize> = OMap::default();
    for k in &graph.keys {
        in_deg.set(k, 0);
    }
    for adjs in &graph.vals {
        for a in adjs {
            if let Some(d) = in_deg.get_mut(&a.id) {
                *d += 1;
            }
        }
    }
    let mut pos: OMap<f64> = OMap::default();
    let mut past: OMap<Vec<String>> = OMap::default();
    let mut queue: std::collections::VecDeque<String> = Default::default();
    for (k, &d) in in_deg.keys.iter().zip(in_deg.vals.iter()) {
        if d == 0 {
            queue.push_back(k.clone());
        } else {
            pos.set(k, f64::NEG_INFINITY);
        }
        past.set(k, vec![k.clone()]);
    }
    for comp in component_sources {
        let mut p = 0.0;
        for id in comp {
            p += coord(id);
        }
        p /= comp.len() as f64;
        for id in comp {
            pos.set(id, p);
        }
    }
    while let Some(cur) = queue.pop_front() {
        let cur_pos = *pos.get(&cur).unwrap_or(&0.0);
        for nb in graph.get(&cur).cloned().unwrap_or_default() {
            if *pos.get(&nb.id).unwrap_or(&f64::NEG_INFINITY) < cur_pos + nb.gap {
                pos.set(&nb.id, cur_pos + nb.gap);
            }
            let d = in_deg.get_mut(&nb.id).unwrap();
            *d -= 1;
            if *d == 0 {
                queue.push_back(nb.id.clone());
            }
            let mut union = past.get(&cur).cloned().unwrap_or_default();
            for x in past.get(&nb.id).cloned().unwrap_or_default() {
                if !union.contains(&x) {
                    union.push(x);
                }
            }
            past.set(&nb.id, union);
        }
    }
    // readjust each sink's component to its original centre
    let sinks: Vec<String> = graph
        .keys
        .iter()
        .zip(graph.vals.iter())
        .filter(|(_, v)| v.is_empty())
        .map(|(k, _)| k.clone())
        .collect();
    let mut comps: Vec<Vec<String>> = Vec::new();
    for (k, value) in past.keys.iter().zip(past.vals.iter()) {
        if !sinks.contains(k) {
            continue;
        }
        let first = &value[0];
        match comps.iter().position(|c| c.contains(first)) {
            None => {
                let mut c: Vec<String> = Vec::new();
                for v in value {
                    if !c.contains(v) {
                        c.push(v.clone());
                    }
                }
                comps.push(c);
            }
            Some(at) => {
                for v in value {
                    if !comps[at].contains(v) {
                        comps[at].push(v.clone());
                    }
                }
            }
        }
    }
    for comp in &comps {
        let (mut min_b, mut min_a) = (f64::INFINITY, f64::INFINITY);
        let (mut max_b, mut max_a) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for id in comp {
            let before = coord(id);
            let after = *pos.get(id).unwrap_or(&0.0);
            if before < min_b {
                min_b = before;
            }
            if before > max_b {
                max_b = before;
            }
            if after < min_a {
                min_a = after;
            }
            if after > max_a {
                max_a = after;
            }
        }
        let diff = (min_b + max_b) / 2.0 - (min_a + max_a) / 2.0;
        for id in comp {
            let v = *pos.get(id).unwrap_or(&0.0);
            pos.set(id, v + diff);
        }
    }
    pos
}

/// `Math.pow(cycle, exponent)` in the cooling schedule. For fewer than 500
/// nodes (2500 iterations) with fCoSE's incremental cooling factor 0.3, the
/// exponent is always `ln 26 / ln 25` and the cycle 1 to 25: those are V8's
/// values. Anything else uses `powf`.
fn cooling_pow(cycle: f64, exponent: f64, initial: f64, max_cycle: f64) -> f64 {
    const V8_POW: [f64; 25] = [
        1.0,
        2.016962973183477,
        3.0404284395288546,
        4.068139635193131,
        5.0990195135927845,
        6.132431585143718,
        7.167954192654435,
        8.205287013924684,
        9.244205095895865,
        10.284533558456669,
        11.326132502936279,
        12.368887442815737,
        13.412702938985271,
        14.457498200059257,
        15.50320394284009,
        16.549760091429302,
        17.597114052203946,
        18.645219394935975,
        19.694034827061778,
        20.74352338387001,
        21.793651780586632,
        22.844389887792374,
        23.895710302136873,
        24.947587991633398,
        26.0,
    ];
    if initial == COOLING_FACTOR_INCREMENTAL
        && max_cycle == 25.0
        && (1.0..=25.0).contains(&cycle)
        && cycle.fract() == 0.0
    {
        V8_POW[cycle as usize - 1]
    } else {
        cycle.powf(exponent)
    }
}

/// The order JavaScript enumerates an object's keys in: array-index keys
/// ascending, then the rest as inserted. Returns indices into `keys`.
pub(crate) fn js_key_order(keys: &[String]) -> Vec<usize> {
    let index = |k: &str| -> Option<u32> {
        if k == "0" {
            return Some(0);
        }
        if k.is_empty() || k.starts_with('0') || !k.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        k.parse::<u32>().ok().filter(|&v| v != u32::MAX)
    };
    let mut ints: Vec<(u32, usize)> = keys
        .iter()
        .enumerate()
        .filter_map(|(i, k)| index(k).map(|v| (v, i)))
        .collect();
    ints.sort();
    let mut out: Vec<usize> = ints.into_iter().map(|(_, i)| i).collect();
    out.extend((0..keys.len()).filter(|&i| index(&keys[i]).is_none()));
    out
}
