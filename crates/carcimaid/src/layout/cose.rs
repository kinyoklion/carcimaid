//! A port of the cose-bilkent force-directed layout (`cytoscape-cose-bilkent`
//! 4.1.0 over `cose-base` 1.0.3 and `layout-base` 1.0.2), as mermaid runs it
//! for mindmaps: `quality: 'proof'`, `randomize: true`, `animate: false`,
//! and the plugin's other defaults.
//!
//! Only the path a flat forest takes is ported: mermaid hands the layout a
//! single tree (the mindmap), so there are no compound nodes, no zero-degree
//! members to tile, and the graph is connected, which leaves no nodes to
//! apply gravity to. A forest is first placed radially (deterministically:
//! the random scatter and tree reduction are only for graphs that are not
//! forests), then the spring embedder runs with the FR-grid repulsion
//! variant until it converges. The arithmetic follows the JavaScript
//! operation for operation, so positions come out bit for bit the same.

/// `LayoutConstants.DEFAULT_GRAPH_MARGIN`.
const GRAPH_MARGIN: f64 = 15.0;
/// `idealEdgeLength`, `nodeRepulsion`, `edgeElasticity` and `numIter`.
const EDGE_LENGTH: f64 = 50.0;
const REPULSION: f64 = 4500.0;
const SPRING: f64 = 0.45;
const MAX_ITERATIONS: usize = 2500;
/// `FDLayoutConstants.MIN_REPULSION_DIST` (computed from the default edge
/// length when the module loads).
const MIN_REPULSION_DIST: f64 = 5.0;
const CONVERGENCE_CHECK_PERIOD: usize = 100;
const GRID_CALCULATION_CHECK_PERIOD: usize = 10;
const MAX_NODE_DISPLACEMENT: f64 = 300.0;
const ADAPTATION_LOWER_NODE_LIMIT: f64 = 1000.0;
const ADAPTATION_UPPER_NODE_LIMIT: f64 = 5000.0;
const COOLING_ADAPTATION_FACTOR: f64 = 0.33;
const WORLD_BOUNDARY: f64 = 1_000_000.0;
const WORLD_CENTER_X: f64 = 1200.0;
const WORLD_CENTER_Y: f64 = 900.0;
const COMPONENT_SEPARATION: f64 = 60.0;
const INT_MIN: f64 = -2_147_483_648.0;
const INT_MAX: f64 = 2_147_483_647.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
}

impl Rect {
    pub(crate) fn right(&self) -> f64 {
        self.x + self.w
    }
    pub(crate) fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub(crate) fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub(crate) fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    pub(crate) fn intersects(&self, a: &Rect) -> bool {
        !(self.right() < a.x || self.bottom() < a.y || a.right() < self.x || a.bottom() < self.y)
    }
}

#[derive(Debug, Clone)]
struct Node {
    rect: Rect,
    /// Incident edges, in the order they were added.
    edges: Vec<usize>,
    spring: (f64, f64),
    repulsion: (f64, f64),
    grid: (usize, usize, usize, usize),
    surrounding: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Edge {
    source: usize,
    target: usize,
}

/// The graph: nodes `(width, height)` and edges between node indices.
/// Returns each node's centre.
pub fn layout(sizes: &[(f64, f64)], edges: &[(usize, usize)]) -> Vec<(f64, f64)> {
    let mut l = Cose::new(sizes, edges);
    l.run();
    l.nodes.iter().map(|n| (n.rect.cx(), n.rect.cy())).collect()
}

struct Cose {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    // Root graph bounds (`updateBounds`).
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    total_iterations: usize,
    max_iterations: usize,
    cooling_factor: f64,
    initial_cooling_factor: f64,
    cooling_cycle: f64,
    max_cooling_cycle: f64,
    final_temperature: f64,
    total_displacement: f64,
    old_total_displacement: f64,
    total_displacement_threshold: f64,
    repulsion_range: f64,
    grid: Vec<Vec<Vec<usize>>>,
}

impl Cose {
    fn new(sizes: &[(f64, f64)], edges: &[(usize, usize)]) -> Self {
        // `processChildrenList`: each node sits at its position (0, 0).
        let mut nodes: Vec<Node> = sizes
            .iter()
            .map(|&(w, h)| Node {
                rect: Rect {
                    x: 0.0 - w / 2.0,
                    y: 0.0 - h / 2.0,
                    w,
                    h,
                },
                edges: Vec::new(),
                spring: (0.0, 0.0),
                repulsion: (0.0, 0.0),
                grid: (0, 0, 0, 0),
                surrounding: Vec::new(),
            })
            .collect();
        let mut es: Vec<Edge> = Vec::new();
        for &(s, t) in edges {
            // Self-loops and parallel edges are skipped.
            let parallel = nodes[s].edges.iter().any(|&e| {
                let e = &es[e];
                e.source == t || e.target == t
            });
            if s == t || parallel {
                continue;
            }
            let i = es.len();
            es.push(Edge {
                source: s,
                target: t,
            });
            nodes[s].edges.push(i);
            nodes[t].edges.push(i);
        }
        Cose {
            nodes,
            edges: es,
            left: 0.0,
            right: 0.0,
            top: 0.0,
            bottom: 0.0,
            total_iterations: 0,
            max_iterations: MAX_ITERATIONS,
            cooling_factor: 0.0,
            initial_cooling_factor: 0.0,
            cooling_cycle: 0.0,
            max_cooling_cycle: MAX_ITERATIONS as f64 / CONVERGENCE_CHECK_PERIOD as f64,
            final_temperature: CONVERGENCE_CHECK_PERIOD as f64 / MAX_ITERATIONS as f64,
            total_displacement: 0.0,
            old_total_displacement: 0.0,
            total_displacement_threshold: 0.0,
            repulsion_range: 0.0,
            grid: Vec::new(),
        }
    }

    fn other_end(&self, e: usize, n: usize) -> usize {
        let e = &self.edges[e];
        if e.source == n {
            e.target
        } else {
            e.source
        }
    }

    fn run(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        // `classicLayout`, not incremental.
        let forest = self.flat_forest();
        if forest.is_empty() {
            // Only forests are ever laid out here (mindmaps are trees).
            return;
        }
        self.position_nodes_radially(&forest);
        self.init_spring_embedder();
        while !self.tick() {}
        self.update_bounds();
        // `doPostLayout`: move the drawing so its top left (with the graph
        // margin) is at the origin.
        let (left, top) = self.update_left_top();
        for n in 0..self.nodes.len() {
            self.transform_node(n, (left, top), (0.0, 0.0));
        }
    }

    /// `Layout.getFlatForest`: the trees, each in BFS order.
    fn flat_forest(&self) -> Vec<Vec<usize>> {
        let mut forest = Vec::new();
        let mut unprocessed: Vec<usize> = (0..self.nodes.len()).collect();
        while let Some(&first) = unprocessed.first() {
            let mut visited: Vec<usize> = Vec::new();
            let mut seen = vec![false; self.nodes.len()];
            let mut parent: Vec<Option<usize>> = vec![None; self.nodes.len()];
            let mut queue = std::collections::VecDeque::from([first]);
            while let Some(cur) = queue.pop_front() {
                if !seen[cur] {
                    seen[cur] = true;
                    visited.push(cur);
                }
                for &e in &self.nodes[cur].edges {
                    let nb = self.other_end(e, cur);
                    if parent[cur] != Some(nb) {
                        if !seen[nb] {
                            queue.push_back(nb);
                            parent[nb] = Some(cur);
                        } else {
                            return Vec::new();
                        }
                    }
                }
            }
            unprocessed.retain(|n| !seen[*n]);
            forest.push(visited);
        }
        forest
    }

    /// `Layout.findCenterOfTree`, including its habit of dropping every
    /// other node of the list on each pass.
    fn center_of_tree(list: &[usize]) -> usize {
        let mut list = list.to_vec();
        if list.len() <= 2 {
            return list[0];
        }
        loop {
            let mut i = 0;
            while i < list.len() {
                list.remove(i);
                i += 1;
            }
            if list.len() == 1 || list.len() == 2 {
                return list[0];
            }
        }
    }

    fn position_nodes_radially(&mut self, forest: &[Vec<usize>]) {
        let columns = (forest.len() as f64).sqrt().ceil() as usize;
        let mut height = 0.0_f64;
        let mut current_y = 0.0;
        let mut current_x = 0.0;
        let mut point = (0.0, 0.0);
        for (i, tree) in forest.iter().enumerate() {
            if i % columns == 0 {
                current_x = 0.0;
                current_y = height;
                if i != 0 {
                    current_y += COMPONENT_SEPARATION;
                }
                height = 0.0;
            }
            let center = Self::center_of_tree(tree);
            point = self.radial_layout(tree, center, (current_x, current_y));
            if point.1 > height {
                height = point.1.floor();
            }
            current_x = (point.0 + COMPONENT_SEPARATION).floor();
        }
        let (left, top) = self.update_left_top();
        let new_left_top = (
            WORLD_CENTER_X - point.0 / 2.0,
            WORLD_CENTER_Y - point.1 / 2.0,
        );
        for n in 0..self.nodes.len() {
            self.transform_node(n, (left, top), new_left_top);
        }
    }

    fn radial_layout(&mut self, tree: &[usize], center: usize, start: (f64, f64)) -> (f64, f64) {
        let mut max_diagonal = INT_MIN;
        for &n in tree {
            let r = self.nodes[n].rect;
            let d = (r.w * r.w + r.h * r.h).sqrt();
            if d > max_diagonal {
                max_diagonal = d;
            }
        }
        let separation = max_diagonal.max(EDGE_LENGTH);
        self.branch_radial_layout(center, None, 0.0, 359.0, 0.0, separation);
        let (mut left, mut right, mut top, mut bottom) = (INT_MAX, -INT_MAX, INT_MAX, -INT_MAX);
        for &n in tree {
            let r = self.nodes[n].rect;
            left = left.min(r.x);
            right = right.max(r.right());
            top = top.min(r.y);
            bottom = bottom.max(r.bottom());
        }
        // The bounds rectangle's right and bottom are recomputed from its
        // width and height, as `RectangleD` stores them.
        let (bw, bh) = (right - left, bottom - top);
        for &n in tree {
            self.transform_node(n, (left, top), start);
        }
        (start.0 + ((left + bw) - left), start.1 + ((top + bh) - top))
    }

    fn branch_radial_layout(
        &mut self,
        node: usize,
        parent: Option<usize>,
        start_angle: f64,
        end_angle: f64,
        distance: f64,
        separation: f64,
    ) {
        let mut half = ((end_angle - start_angle) + 1.0) / 2.0;
        if half < 0.0 {
            half += 180.0;
        }
        let node_angle = (half + start_angle) % 360.0;
        let teta = (node_angle * (2.0 * std::f64::consts::PI)) / 360.0;
        let x = distance * teta.cos();
        let y = distance * teta.sin();
        let r = &mut self.nodes[node].rect;
        r.x = x - r.w / 2.0;
        r.y = y - r.h / 2.0;

        let neighbor_edges = self.nodes[node].edges.clone();
        let inc = neighbor_edges.len();
        let mut child_count = inc as f64;
        if parent.is_some() {
            child_count -= 1.0;
        }
        let start_index = match parent {
            Some(p) => {
                let e = neighbor_edges
                    .iter()
                    .position(|&e| self.other_end(e, node) == p)
                    .unwrap_or(0);
                (e + 1) % inc
            }
            None => 0,
        };
        let step = (end_angle - start_angle).abs() / child_count;
        let mut branch = 0.0;
        let mut i = start_index;
        while branch != child_count {
            let nb = self.other_end(neighbor_edges[i], node);
            if Some(nb) != parent {
                let child_start = (start_angle + branch * step) % 360.0;
                let child_end = (child_start + step) % 360.0;
                self.branch_radial_layout(
                    nb,
                    Some(node),
                    child_start,
                    child_end,
                    distance + separation,
                    separation,
                );
                branch += 1.0;
            }
            i = (i + 1) % inc;
        }
    }

    /// `LNode.transform` under a `Transform` whose device origin is `device`
    /// and world origin `world` (both extents 1).
    fn transform_node(&mut self, n: usize, device: (f64, f64), world: (f64, f64)) {
        let r = &mut self.nodes[n].rect;
        let left = r.x.clamp(-WORLD_BOUNDARY, WORLD_BOUNDARY);
        let top = r.y.clamp(-WORLD_BOUNDARY, WORLD_BOUNDARY);
        r.x = world.0 + ((left - device.0) * 1.0 / 1.0);
        r.y = world.1 + ((top - device.1) * 1.0 / 1.0);
    }

    /// `LGraph.updateLeftTop` of the root graph.
    fn update_left_top(&mut self) -> (f64, f64) {
        let (mut top, mut left) = (INT_MAX, INT_MAX);
        for n in &self.nodes {
            top = top.min(n.rect.y);
            left = left.min(n.rect.x);
        }
        self.left = left - GRAPH_MARGIN;
        self.top = top - GRAPH_MARGIN;
        (self.left, self.top)
    }

    /// `LGraph.updateBounds` of the root graph.
    fn update_bounds(&mut self) {
        let (mut left, mut right, mut top, mut bottom) = (INT_MAX, -INT_MAX, INT_MAX, -INT_MAX);
        for n in &self.nodes {
            let r = n.rect;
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
        let (w, h) = (right - left, bottom - top);
        self.left = left - GRAPH_MARGIN;
        self.right = left + w + GRAPH_MARGIN;
        self.top = top - GRAPH_MARGIN;
        self.bottom = top + h + GRAPH_MARGIN;
    }

    fn init_spring_embedder(&mut self) {
        let s = self.nodes.len() as f64;
        self.cooling_factor = if s > ADAPTATION_LOWER_NODE_LIMIT {
            COOLING_ADAPTATION_FACTOR.max(
                1.0 - (s - ADAPTATION_LOWER_NODE_LIMIT)
                    / (ADAPTATION_UPPER_NODE_LIMIT - ADAPTATION_LOWER_NODE_LIMIT)
                    * (1.0 - COOLING_ADAPTATION_FACTOR),
            )
        } else {
            1.0
        };
        self.initial_cooling_factor = self.cooling_factor;
        self.max_iterations = (self.nodes.len() * 5).max(self.max_iterations);
        self.total_displacement_threshold = (3.0 * EDGE_LENGTH) / 100.0 * s;
        // `calcRepulsionRange`: 2 × (level + 1) × idealEdgeLength.
        self.repulsion_range = 2.0 * (0.0 + 1.0) * EDGE_LENGTH;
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

    /// One iteration; `true` once the layout is done.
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
            // Proof quality leaves the cooling adjuster at 1.
            let exponent = (100.0 * (self.initial_cooling_factor - self.final_temperature)).ln()
                / self.max_cooling_cycle.ln();
            self.cooling_factor = (self.initial_cooling_factor
                - cooling_pow(self.cooling_cycle, exponent, self.initial_cooling_factor) / 100.0
                    * 1.0)
                .max(self.final_temperature);
        }
        self.total_displacement = 0.0;
        self.update_bounds();
        self.calc_spring_forces();
        self.calc_repulsion_forces();
        self.move_nodes();
        false
    }

    fn calc_spring_forces(&mut self) {
        for e in 0..self.edges.len() {
            let (s, t) = (self.edges[e].source, self.edges[e].target);
            let (tr, sr) = (self.nodes[t].rect, self.nodes[s].rect);
            let Some(clip) = clip_points(&tr, &sr) else {
                continue;
            };
            let mut lx = clip[0] - clip[2];
            let mut ly = clip[1] - clip[3];
            if lx.abs() < 1.0 {
                lx = sign(lx);
            }
            if ly.abs() < 1.0 {
                ly = sign(ly);
            }
            let length = (lx * lx + ly * ly).sqrt();
            if length == 0.0 {
                continue;
            }
            let force = SPRING * (length - EDGE_LENGTH);
            let fx = force * (lx / length);
            let fy = force * (ly / length);
            self.nodes[s].spring.0 += fx;
            self.nodes[s].spring.1 += fy;
            self.nodes[t].spring.0 -= fx;
            self.nodes[t].spring.1 -= fy;
        }
    }

    fn calc_repulsion_forces(&mut self) {
        let refresh = self.total_iterations % GRID_CALCULATION_CHECK_PERIOD == 1;
        if refresh {
            self.update_grid();
        }
        let n = self.nodes.len();
        let mut processed = vec![false; n];
        for a in 0..n {
            if refresh {
                let mut surrounding: Vec<usize> = Vec::new();
                let mut in_surrounding = vec![false; n];
                let (sx, fx, sy, fy) = self.nodes[a].grid;
                let (gw, gh) = (self.grid.len() as i64, self.grid[0].len() as i64);
                for i in (sx as i64 - 1)..(fx as i64 + 2) {
                    for j in (sy as i64 - 1)..(fy as i64 + 2) {
                        if i < 0 || j < 0 || i >= gw || j >= gh {
                            continue;
                        }
                        for &b in &self.grid[i as usize][j as usize] {
                            if a == b || processed[b] || in_surrounding[b] {
                                continue;
                            }
                            let (ra, rb) = (self.nodes[a].rect, self.nodes[b].rect);
                            let dx = (ra.cx() - rb.cx()).abs() - (ra.w / 2.0 + rb.w / 2.0);
                            let dy = (ra.cy() - rb.cy()).abs() - (ra.h / 2.0 + rb.h / 2.0);
                            if dx <= self.repulsion_range && dy <= self.repulsion_range {
                                in_surrounding[b] = true;
                                surrounding.push(b);
                            }
                        }
                    }
                }
                self.nodes[a].surrounding = surrounding;
            }
            for k in 0..self.nodes[a].surrounding.len() {
                let b = self.nodes[a].surrounding[k];
                self.calc_repulsion_force(a, b);
            }
            processed[a] = true;
        }
    }

    #[allow(clippy::needless_range_loop)]
    fn update_grid(&mut self) {
        let range = self.repulsion_range;
        let size_x = ((self.right - self.left) / range).ceil() as usize;
        let size_y = ((self.bottom - self.top) / range).ceil() as usize;
        self.grid = vec![vec![Vec::new(); size_y]; size_x];
        let (left, top) = (self.left, self.top);
        for n in 0..self.nodes.len() {
            let r = self.nodes[n].rect;
            let start_x = ((r.x - left) / range).floor() as usize;
            let finish_x = ((r.w + r.x - left) / range).floor() as usize;
            let start_y = ((r.y - top) / range).floor() as usize;
            let finish_y = ((r.h + r.y - top) / range).floor() as usize;
            for i in start_x..=finish_x {
                for j in start_y..=finish_y {
                    self.grid[i][j].push(n);
                }
            }
            self.nodes[n].grid = (start_x, finish_x, start_y, finish_y);
        }
    }

    fn calc_repulsion_force(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.nodes[a].rect, self.nodes[b].rect);
        if ra.intersects(&rb) {
            let (ox, oy) = separation_amount(&ra, &rb, EDGE_LENGTH / 2.0);
            let fx = 2.0 * ox;
            let fy = 2.0 * oy;
            // Every node has one "child" (itself): 1 × 1 / (1 + 1).
            let c = 1.0 * 1.0 / (1.0 + 1.0);
            self.nodes[a].repulsion.0 -= c * fx;
            self.nodes[a].repulsion.1 -= c * fy;
            self.nodes[b].repulsion.0 += c * fx;
            self.nodes[b].repulsion.1 += c * fy;
        } else {
            let clip = clip_points(&ra, &rb).unwrap_or([f64::NAN; 4]);
            let mut dx = clip[2] - clip[0];
            let mut dy = clip[3] - clip[1];
            if dx.abs() < MIN_REPULSION_DIST {
                dx = sign(dx) * MIN_REPULSION_DIST;
            }
            if dy.abs() < MIN_REPULSION_DIST {
                dy = sign(dy) * MIN_REPULSION_DIST;
            }
            let d2 = dx * dx + dy * dy;
            let d = d2.sqrt();
            let force = REPULSION * 1.0 * 1.0 / d2;
            let fx = force * dx / d;
            let fy = force * dy / d;
            self.nodes[a].repulsion.0 -= fx;
            self.nodes[a].repulsion.1 -= fy;
            self.nodes[b].repulsion.0 += fx;
            self.nodes[b].repulsion.1 += fy;
        }
    }

    /// `CoSENode.move` for every node (no gravity: the graph is connected).
    fn move_nodes(&mut self) {
        let cf = self.cooling_factor;
        let limit = cf * MAX_NODE_DISPLACEMENT;
        for n in &mut self.nodes {
            let mut dx = cf * (n.spring.0 + n.repulsion.0 + 0.0) / 1.0;
            let mut dy = cf * (n.spring.1 + n.repulsion.1 + 0.0) / 1.0;
            if dx.abs() > limit {
                dx = limit * sign(dx);
            }
            if dy.abs() > limit {
                dy = limit * sign(dy);
            }
            n.rect.x += dx;
            n.rect.y += dy;
            self.total_displacement += dx.abs() + dy.abs();
            n.spring = (0.0, 0.0);
            n.repulsion = (0.0, 0.0);
        }
    }
}

/// `Math.pow(cycle, exponent)` in the cooling schedule.
///
/// The schedule is chaotic enough that the last bit of the cooling factor
/// can change how many iterations run, and the platform's `pow` and V8's
/// disagree on it now and then. Below `ADAPTATION_LOWER_NODE_LIMIT` nodes
/// the initial cooling factor is 1, so the exponent is always
/// `ln 96 / ln 25` and the cycle 1 to 25: those are V8's values. Anything
/// else (graphs of a thousand nodes and more) uses `powf`.
fn cooling_pow(cycle: f64, exponent: f64, initial: f64) -> f64 {
    const V8_POW: [f64; 25] = [
        1.0,
        2.6721379557162637,
        4.74848763464932,
        7.140321254379494,
        9.797958971132713,
        12.688614040795791,
        15.788627053658772,
        19.07992343983501,
        22.548134816417495,
        26.181498055314396,
        29.970162105620904,
        33.905727183844746,
        37.98092508439659,
        42.189389618730246,
        46.52548701922507,
        50.984187615743544,
        55.560966744341485,
        60.25172687355656,
        65.05273546109957,
        69.96057469111715,
        74.9721003323884,
        80.08440770139887,
        85.29480323234884,
        90.60078052411225,
        96.00000000000003,
    ];
    if initial == 1.0 && (1.0..=25.0).contains(&cycle) && cycle.fract() == 0.0 {
        V8_POW[cycle as usize - 1]
    } else {
        cycle.powf(exponent)
    }
}

/// `IMath.sign`.
pub(crate) fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `IGeometry.calcSeparationAmount` for two overlapping rectangles.
pub(crate) fn separation_amount(a: &Rect, b: &Rect, buffer: f64) -> (f64, f64) {
    let dir_x = if a.cx() < b.cx() { -1.0 } else { 1.0 };
    let dir_y = if a.cy() < b.cy() { -1.0 } else { 1.0 };
    let mut ox = a.right().min(b.right()) - a.x.max(b.x);
    let mut oy = a.bottom().min(b.bottom()) - a.y.max(b.y);
    if a.x <= b.x && a.right() >= b.right() {
        ox += (b.x - a.x).min(a.right() - b.right());
    } else if b.x <= a.x && b.right() >= a.right() {
        ox += (a.x - b.x).min(b.right() - a.right());
    }
    if a.y <= b.y && a.bottom() >= b.bottom() {
        oy += (b.y - a.y).min(a.bottom() - b.bottom());
    } else if b.y <= a.y && b.bottom() >= a.bottom() {
        oy += (a.y - b.y).min(b.bottom() - a.bottom());
    }
    let mut slope = ((b.cy() - a.cy()) / (b.cx() - a.cx())).abs();
    if b.cy() == a.cy() && b.cx() == a.cx() {
        slope = 1.0;
    }
    let mut move_y = slope * ox;
    let mut move_x = oy / slope;
    if ox < move_x {
        move_x = ox;
    } else {
        move_y = oy;
    }
    (
        -dir_x * ((move_x / 2.0) + buffer),
        -dir_y * ((move_y / 2.0) + buffer),
    )
}

/// `IGeometry.getIntersection2`: where the line between the centres leaves
/// each rectangle, `[ax, ay, bx, by]`; `None` when the rectangles overlap
/// (the JavaScript returns `true` and the centres).
pub(crate) fn clip_points(a: &Rect, b: &Rect) -> Option<[f64; 4]> {
    let (p1x, p1y, p2x, p2y) = (a.cx(), a.cy(), b.cx(), b.cy());
    if a.intersects(b) {
        return None;
    }
    let mut r = [f64::NAN; 4];
    let (top_left_ax, top_left_ay, top_right_ax) = (a.x, a.y, a.right());
    let (bottom_left_ax, bottom_left_ay, bottom_right_ax) = (a.x, a.bottom(), a.right());
    let (half_wa, half_ha) = (a.w / 2.0, a.h / 2.0);
    let (top_left_bx, top_left_by, top_right_bx) = (b.x, b.y, b.right());
    let (bottom_left_bx, bottom_left_by, bottom_right_bx) = (b.x, b.bottom(), b.right());
    let (half_wb, half_hb) = (b.w / 2.0, b.h / 2.0);
    if p1x == p2x {
        if p1y > p2y {
            return Some([p1x, top_left_ay, p2x, bottom_left_by]);
        } else if p1y < p2y {
            return Some([p1x, bottom_left_ay, p2x, top_left_by]);
        }
        return Some(r);
    }
    if p1y == p2y {
        if p1x > p2x {
            return Some([top_left_ax, p1y, top_right_bx, p2y]);
        }
        return Some([top_right_ax, p1y, top_left_bx, p2y]);
    }
    let slope_a = a.h / a.w;
    let slope_b = b.h / b.w;
    let slope = (p2y - p1y) / (p2x - p1x);
    let (mut a_found, mut b_found) = (false, false);
    if -slope_a == slope {
        if p1x > p2x {
            r[0] = bottom_left_ax;
            r[1] = bottom_left_ay;
        } else {
            r[0] = top_right_ax;
            r[1] = top_left_ay;
        }
        a_found = true;
    } else if slope_a == slope {
        if p1x > p2x {
            r[0] = top_left_ax;
            r[1] = top_left_ay;
        } else {
            r[0] = bottom_right_ax;
            r[1] = bottom_left_ay;
        }
        a_found = true;
    }
    if -slope_b == slope {
        if p2x > p1x {
            r[2] = bottom_left_bx;
            r[3] = bottom_left_by;
        } else {
            r[2] = top_right_bx;
            r[3] = top_left_by;
        }
        b_found = true;
    } else if slope_b == slope {
        if p2x > p1x {
            r[2] = top_left_bx;
            r[3] = top_left_by;
        } else {
            r[2] = bottom_right_bx;
            r[3] = bottom_left_by;
        }
        b_found = true;
    }
    if a_found && b_found {
        return Some(r);
    }
    let cardinal = |s: f64, line: u8| if s > slope { line } else { 1 + line % 4 };
    let (dir_a, dir_b) = if p1x > p2x {
        if p1y > p2y {
            (cardinal(slope_a, 4), cardinal(slope_b, 2))
        } else {
            (cardinal(-slope_a, 3), cardinal(-slope_b, 1))
        }
    } else if p1y > p2y {
        (cardinal(-slope_a, 1), cardinal(-slope_b, 3))
    } else {
        (cardinal(slope_a, 2), cardinal(slope_b, 4))
    };
    if !a_found {
        match dir_a {
            1 => {
                r[0] = p1x + (-half_ha) / slope;
                r[1] = top_left_ay;
            }
            2 => {
                r[0] = bottom_right_ax;
                r[1] = p1y + half_wa * slope;
            }
            3 => {
                r[0] = p1x + half_ha / slope;
                r[1] = bottom_left_ay;
            }
            _ => {
                r[0] = bottom_left_ax;
                r[1] = p1y + (-half_wa) * slope;
            }
        }
    }
    if !b_found {
        match dir_b {
            1 => {
                r[2] = p2x + (-half_hb) / slope;
                r[3] = top_left_by;
            }
            2 => {
                r[2] = bottom_right_bx;
                r[3] = p2y + half_wb * slope;
            }
            3 => {
                r[2] = p2x + half_hb / slope;
                r[3] = bottom_left_by;
            }
            _ => {
                r[2] = bottom_left_bx;
                r[3] = p2y + (-half_wb) * slope;
            }
        }
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The positions mermaid's cose-bilkent gives the demo mindmap
    /// (`corpus/mindmap/mermaid/mindmap_008.mmd`), node sizes as Chromium
    /// measured them.
    #[test]
    fn matches_cose_bilkent() {
        let sizes = [
            (72.078125, 29.0),
            (77.40625, 64.9375),
            (140.09375, 29.0),
            (140.09375, 29.0),
            (211.875, 49.0),
            (140.09375, 29.0),
            (140.09375, 29.0),
            (104.4921875, 39.0),
            (144.09375, 33.0),
            (93.875, 77.25),
        ];
        let edges = [
            (0, 1),
            (1, 2),
            (1, 3),
            (0, 4),
            (4, 5),
            (4, 6),
            (0, 7),
            (7, 8),
            (7, 9),
        ];
        let expected = [
            (380.96544483130174, 235.67538708580605),
            (510.30226198515516, 222.67278330850286),
            (615.7725218212827, 152.68192890700254),
            (632.2620066234135, 275.21182633203773),
            (314.88604404652347, 316.77438325846583),
            (509.2447440580813, 370.3188106065745),
            (85.046875, 294.8812676647393),
            (318.08860499558705, 159.90645304494558),
            (165.09390234296995, 108.97290685369501),
            (372.50465216096995, 53.625),
        ];
        assert_eq!(layout(&sizes, &edges), expected);
    }
}
