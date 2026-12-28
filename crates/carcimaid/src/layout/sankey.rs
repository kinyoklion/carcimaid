//! Sankey layout: a port of mermaid 11.15's `sankeyRenderer.ts` and of the
//! `d3-sankey` 0.12.3 generator it drives.
//!
//! d3-sankey gives every node a column (its depth, height or both,
//! depending on the alignment), sizes nodes by the larger of their in- and
//! outflow, stacks each column evenly and then relaxes the columns six
//! times towards the links' ideal positions, resolving overlaps as it goes.
//! The arithmetic is kept in the order d3 does it so the coordinates match
//! to the last bit. The viewBox is the drawing's `getBBox()`, which mermaid
//! reads back without padding.

use crate::ir::{Sankey, SankeyAlign};
use crate::layout::xychart::js_num;
use crate::theme::ThemeVariables;
use crate::{Error, Result};

/// The label font size (`font-size="14"` on the labels group).
const FONT_SIZE: f64 = 14.0;

/// d3's `schemeTableau10`.
const TABLEAU10: [&str; 10] = [
    "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
    "#9c755f", "#bab0ab",
];

/// A laid-out sankey diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutSankey {
    pub theme_vars: ThemeVariables,
    pub use_max_width: bool,
    /// `labelStyle: outlined`: each label is drawn twice, a background
    /// outline and the text.
    pub outlined_labels: bool,
    /// `showValues`: the labels' `dy` is `0em` rather than `0.35em`.
    pub show_values: bool,
    /// `(x, y, width, height)`.
    pub view_box: (f64, f64, f64, f64),
    pub nodes: Vec<SankeyNodeBox>,
    pub links: Vec<SankeyLinkPath>,
}

/// A node's rectangle and its label.
#[derive(Debug, Clone, PartialEq)]
pub struct SankeyNodeBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub fill: String,
    pub label: SankeyLabel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SankeyLabel {
    pub x: f64,
    pub y: f64,
    /// `true` for `text-anchor="end"`.
    pub end: bool,
    pub text: String,
}

/// How a link is stroked.
#[derive(Debug, Clone, PartialEq)]
pub enum SankeyStroke {
    /// `linkColor: gradient`: a `linearGradient` from `x1` to `x2`, from
    /// the source's colour to the target's.
    Gradient {
        x1: f64,
        x2: f64,
        from: String,
        to: String,
    },
    /// A plain colour.
    Color(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SankeyLinkPath {
    pub d: String,
    pub stroke: SankeyStroke,
    pub width: f64,
}

#[derive(Debug, Clone, Default)]
struct Node {
    source_links: Vec<usize>,
    target_links: Vec<usize>,
    value: f64,
    depth: usize,
    height: usize,
    layer: usize,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
}

#[derive(Debug, Clone, Default)]
struct Link {
    source: usize,
    target: usize,
    value: f64,
    width: f64,
    y0: f64,
    y1: f64,
}

/// `Math.min`: NaN wins.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Math.max`: NaN wins.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `d3.sum`: zeros and NaNs are skipped, the rest added left to right.
fn d3_sum(values: impl Iterator<Item = f64>) -> f64 {
    values
        .filter(|v| *v != 0.0 && !v.is_nan())
        .fold(0.0, |s, v| s + v)
}

/// `d3.min` over `values`: NaNs are skipped, and with none left the result
/// (`undefined`) behaves as NaN.
fn d3_min(values: impl Iterator<Item = f64>) -> f64 {
    values
        .filter(|v| !v.is_nan())
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.min(v))))
        .unwrap_or(f64::NAN)
}

/// A JavaScript comparator's result as an ordering, `0` and NaN falling
/// through to `tie`.
fn cmp(d: f64, tie: impl FnOnce() -> std::cmp::Ordering) -> std::cmp::Ordering {
    if d < 0.0 {
        std::cmp::Ordering::Less
    } else if d > 0.0 {
        std::cmp::Ordering::Greater
    } else {
        tie()
    }
}

/// The d3-sankey generator, configured as mermaid configures it.
struct Generator {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    /// `nodeWidth`.
    dx: f64,
    /// `nodePadding`.
    dy: f64,
    /// The padding in use (`dy`, or less when a column would not fit).
    py: f64,
    align: SankeyAlign,
    iterations: usize,
    nodes: Vec<Node>,
    links: Vec<Link>,
}

impl Generator {
    fn run(&mut self) -> Result<()> {
        self.compute_node_links();
        self.compute_node_values();
        self.compute_node_depths()?;
        self.compute_node_heights()?;
        self.compute_node_breadths();
        self.compute_link_breadths();
        Ok(())
    }

    fn compute_node_links(&mut self) {
        for (i, l) in self.links.iter().enumerate() {
            self.nodes[l.source].source_links.push(i);
            self.nodes[l.target].target_links.push(i);
        }
    }

    fn compute_node_values(&mut self) {
        for node in &mut self.nodes {
            let out = d3_sum(node.source_links.iter().map(|&l| self.links[l].value));
            let inc = d3_sum(node.target_links.iter().map(|&l| self.links[l].value));
            node.value = js_max(out, inc);
        }
    }

    /// Breadth-first from every node at once: a node's depth is the longest
    /// path to it (its height, with `up`, the longest path from it).
    fn longest_paths(&self, up: bool) -> Result<Vec<usize>> {
        let n = self.nodes.len();
        let mut out = vec![0; n];
        let mut current: Vec<bool> = vec![true; n];
        let mut x = 0;
        while current.iter().any(|&c| c) {
            let mut next = vec![false; n];
            for (i, node) in self.nodes.iter().enumerate() {
                if !current[i] {
                    continue;
                }
                out[i] = x;
                let links = if up {
                    &node.target_links
                } else {
                    &node.source_links
                };
                for &l in links {
                    let link = &self.links[l];
                    next[if up { link.source } else { link.target }] = true;
                }
            }
            x += 1;
            if x > n {
                return Err(Error::Layout("sankey: circular link".into()));
            }
            current = next;
        }
        Ok(out)
    }

    fn compute_node_depths(&mut self) -> Result<()> {
        let values = self.longest_paths(false)?;
        for (node, d) in self.nodes.iter_mut().zip(values) {
            node.depth = d;
        }
        Ok(())
    }

    fn compute_node_heights(&mut self) -> Result<()> {
        let values = self.longest_paths(true)?;
        for (node, h) in self.nodes.iter_mut().zip(values) {
            node.height = h;
        }
        Ok(())
    }

    fn align(&self, node: &Node, n: usize) -> usize {
        let n = n as i64;
        let v = match self.align {
            SankeyAlign::Left => node.depth as i64,
            SankeyAlign::Right => n - 1 - node.height as i64,
            SankeyAlign::Justify => {
                if node.source_links.is_empty() {
                    n - 1
                } else {
                    node.depth as i64
                }
            }
            SankeyAlign::Center => {
                if !node.target_links.is_empty() {
                    node.depth as i64
                } else if !node.source_links.is_empty() {
                    node.source_links
                        .iter()
                        .map(|&l| self.nodes[self.links[l].target].depth as i64)
                        .min()
                        .unwrap_or(0)
                        - 1
                } else {
                    0
                }
            }
        };
        v.clamp(0, n - 1) as usize
    }

    fn compute_node_layers(&mut self) -> Vec<Vec<usize>> {
        let x = self.nodes.iter().map(|n| n.depth).max().unwrap_or(0) + 1;
        let kx = (self.x1 - self.x0 - self.dx) / (x as f64 - 1.0);
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); x];
        for i in 0..self.nodes.len() {
            let layer = self.align(&self.nodes[i], x);
            let node = &mut self.nodes[i];
            node.layer = layer;
            node.x0 = self.x0 + layer as f64 * kx;
            node.x1 = node.x0 + self.dx;
            columns[layer].push(i);
        }
        // A column d3 never filled is a hole its loops would trip over; the
        // alignments never leave one.
        columns.retain(|c| !c.is_empty());
        columns
    }

    fn initialize_node_breadths(&mut self, columns: &[Vec<usize>]) {
        let py = self.py;
        let ky = d3_min(columns.iter().map(|c| {
            (self.y1 - self.y0 - (c.len() as f64 - 1.0) * py)
                / d3_sum(c.iter().map(|&n| self.nodes[n].value))
        }));
        for column in columns {
            let mut y = self.y0;
            for &n in column {
                let node = &mut self.nodes[n];
                node.y0 = y;
                node.y1 = y + node.value * ky;
                y = node.y1 + py;
                for l in node.source_links.clone() {
                    self.links[l].width = self.links[l].value * ky;
                }
            }
            let y = (self.y1 - y + py) / (column.len() as f64 + 1.0);
            for (i, &n) in column.iter().enumerate() {
                let node = &mut self.nodes[n];
                node.y0 += y * (i as f64 + 1.0);
                node.y1 += y * (i as f64 + 1.0);
            }
            self.reorder_links(column);
        }
    }

    fn compute_node_breadths(&mut self) {
        let mut columns = self.compute_node_layers();
        let longest = columns.iter().map(Vec::len).max().unwrap_or(0) as f64;
        self.py = js_min(self.dy, (self.y1 - self.y0) / (longest - 1.0));
        self.initialize_node_breadths(&columns);
        for i in 0..self.iterations {
            let alpha = 0.99_f64.powf(i as f64);
            let beta = (1.0 - alpha).max((i as f64 + 1.0) / self.iterations as f64);
            self.relax_right_to_left(&mut columns, alpha, beta);
            self.relax_left_to_right(&mut columns, alpha, beta);
        }
    }

    /// Reposition each node based on its incoming (target) links.
    fn relax_left_to_right(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for column in columns.iter_mut().skip(1) {
            for &t in column.iter() {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[t].target_links {
                    let link = &self.links[l];
                    let s = link.source;
                    let v = link.value * (self.nodes[t].layer as f64 - self.nodes[s].layer as f64);
                    y += self.target_top(s, t) * v;
                    w += v;
                }
                if w.is_nan() || w <= 0.0 {
                    continue;
                }
                let dy = (y / w - self.nodes[t].y0) * alpha;
                self.nodes[t].y0 += dy;
                self.nodes[t].y1 += dy;
                self.reorder_node_links(t);
            }
            self.sort_by_breadth(column);
            self.resolve_collisions(column, beta);
        }
    }

    /// Reposition each node based on its outgoing (source) links.
    fn relax_right_to_left(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for i in (0..columns.len().saturating_sub(1)).rev() {
            for &s in &columns[i] {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[s].source_links {
                    let link = &self.links[l];
                    let t = link.target;
                    let v = link.value * (self.nodes[t].layer as f64 - self.nodes[s].layer as f64);
                    y += self.source_top(s, t) * v;
                    w += v;
                }
                if w.is_nan() || w <= 0.0 {
                    continue;
                }
                let dy = (y / w - self.nodes[s].y0) * alpha;
                self.nodes[s].y0 += dy;
                self.nodes[s].y1 += dy;
                self.reorder_node_links(s);
            }
            self.sort_by_breadth(&mut columns[i]);
            self.resolve_collisions(&columns[i], beta);
        }
    }

    fn sort_by_breadth(&self, column: &mut [usize]) {
        column.sort_by(|&a, &b| {
            cmp(self.nodes[a].y0 - self.nodes[b].y0, || {
                std::cmp::Ordering::Equal
            })
        });
    }

    fn resolve_collisions(&mut self, column: &[usize], alpha: f64) {
        let i = column.len() >> 1;
        let subject = &self.nodes[column[i]];
        let (top, bottom) = (subject.y0 - self.py, subject.y1 + self.py);
        self.resolve_bottom_to_top(column, top, i as isize - 1, alpha);
        self.resolve_top_to_bottom(column, bottom, i + 1, alpha);
        self.resolve_bottom_to_top(column, self.y1, column.len() as isize - 1, alpha);
        self.resolve_top_to_bottom(column, self.y0, 0, alpha);
    }

    /// Push any overlapping nodes down.
    fn resolve_top_to_bottom(&mut self, column: &[usize], mut y: f64, from: usize, alpha: f64) {
        for &n in column.iter().skip(from) {
            let node = &mut self.nodes[n];
            let dy = (y - node.y0) * alpha;
            if dy > 1e-6 {
                node.y0 += dy;
                node.y1 += dy;
            }
            y = node.y1 + self.py;
        }
    }

    /// Push any overlapping nodes up.
    fn resolve_bottom_to_top(&mut self, column: &[usize], mut y: f64, from: isize, alpha: f64) {
        let mut i = from;
        while i >= 0 {
            let node = &mut self.nodes[column[i as usize]];
            let dy = (node.y1 - y) * alpha;
            if dy > 1e-6 {
                node.y0 -= dy;
                node.y1 -= dy;
            }
            y = node.y0 - self.py;
            i -= 1;
        }
    }

    /// `ascendingTargetBreadth`: by the target's top, then by link index.
    fn sort_by_target_breadth(&self, links: &mut [usize]) {
        links.sort_by(|&a, &b| {
            let d = self.nodes[self.links[a].target].y0 - self.nodes[self.links[b].target].y0;
            cmp(d, || a.cmp(&b))
        });
    }

    /// `ascendingSourceBreadth`: by the source's top, then by link index.
    fn sort_by_source_breadth(&self, links: &mut [usize]) {
        links.sort_by(|&a, &b| {
            let d = self.nodes[self.links[a].source].y0 - self.nodes[self.links[b].source].y0;
            cmp(d, || a.cmp(&b))
        });
    }

    fn reorder_node_links(&mut self, n: usize) {
        for l in self.nodes[n].target_links.clone() {
            let s = self.links[l].source;
            let mut links = std::mem::take(&mut self.nodes[s].source_links);
            self.sort_by_target_breadth(&mut links);
            self.nodes[s].source_links = links;
        }
        for l in self.nodes[n].source_links.clone() {
            let t = self.links[l].target;
            let mut links = std::mem::take(&mut self.nodes[t].target_links);
            self.sort_by_source_breadth(&mut links);
            self.nodes[t].target_links = links;
        }
    }

    fn reorder_links(&mut self, column: &[usize]) {
        for &n in column {
            let mut links = std::mem::take(&mut self.nodes[n].source_links);
            self.sort_by_target_breadth(&mut links);
            self.nodes[n].source_links = links;
            let mut links = std::mem::take(&mut self.nodes[n].target_links);
            self.sort_by_source_breadth(&mut links);
            self.nodes[n].target_links = links;
        }
    }

    /// The `target.y0` that would give an ideal link from source to target.
    fn target_top(&self, source: usize, target: usize) -> f64 {
        let s = &self.nodes[source];
        let mut y = s.y0 - (s.source_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &s.source_links {
            let link = &self.links[l];
            if link.target == target {
                break;
            }
            y += link.width + self.py;
        }
        for &l in &self.nodes[target].target_links {
            let link = &self.links[l];
            if link.source == source {
                break;
            }
            y -= link.width;
        }
        y
    }

    /// The `source.y0` that would give an ideal link from source to target.
    fn source_top(&self, source: usize, target: usize) -> f64 {
        let t = &self.nodes[target];
        let mut y = t.y0 - (t.target_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &t.target_links {
            let link = &self.links[l];
            if link.source == source {
                break;
            }
            y += link.width + self.py;
        }
        for &l in &self.nodes[source].source_links {
            let link = &self.links[l];
            if link.target == target {
                break;
            }
            y -= link.width;
        }
        y
    }

    fn compute_link_breadths(&mut self) {
        for node in &self.nodes {
            let mut y0 = node.y0;
            let mut y1 = y0;
            for &l in &node.source_links {
                let link = &mut self.links[l];
                link.y0 = y0 + link.width / 2.0;
                y0 += link.width;
            }
            for &l in &node.target_links {
                let link = &mut self.links[l];
                link.y1 = y1 + link.width / 2.0;
                y1 += link.width;
            }
        }
    }
}

/// JavaScript's `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// A `getBBox()` as Chromium keeps it: single precision `(x, y, w, h)`.
#[derive(Default, Clone, Copy)]
struct BBox(Option<(f32, f32, f32, f32)>);

impl BBox {
    /// Union in a box from its edges, each read as a float.
    fn add_edges(&mut self, left: f64, top: f64, right: f64, bottom: f64) {
        let (l, t) = (left as f32, top as f32);
        self.add(l, t, right as f32 - l, bottom as f32 - t);
    }

    fn add(&mut self, ox: f32, oy: f32, ow: f32, oh: f32) {
        self.0 = Some(match self.0 {
            None => (ox, oy, ow, oh),
            Some((x, y, w, h)) => {
                let (rx, ry) = (x.min(ox), y.min(oy));
                let (rr, rb) = ((x + w).max(ox + ow), (y + h).max(oy + oh));
                (rx, ry, rr - rx, rb - ry)
            }
        });
    }
}

/// The box Chromium gives a one-row `<text>` at `(x, baseline)`: the
/// advance box unioned with the grid-fitted ink, from the ascent to the
/// descent. Line breaks in the text collapse to spaces.
fn text_box(text: &str, x: f64, baseline: f64, end: bool) -> (f64, f64, f64, f64) {
    let shown: String = text
        .chars()
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect();
    let (left, right, advance) = crate::text::text_extent(&shown, FONT_SIZE);
    let width = ((right - left) * 64.0).ceil() / 64.0;
    // The `text-anchor: end` shift is the advance in 26.6 fixed point.
    let start = if end {
        x - (advance * 64.0).ceil() / 64.0
    } else {
        x
    };
    let (asc, desc) = crate::text::ascent_descent(FONT_SIZE);
    (start + left, baseline - asc, width, asc + desc)
}

/// Lay a sankey diagram out.
pub fn layout(d: &Sankey) -> Result<LaidOutSankey> {
    let c = &d.config;
    let mut g = Generator {
        x0: 0.0,
        y0: 0.0,
        x1: c.width,
        y1: c.height,
        dx: c.node_width,
        dy: c.node_padding + if c.show_values { 15.0 } else { 0.0 },
        py: 0.0,
        align: c.node_alignment,
        iterations: 6,
        nodes: vec![Node::default(); d.nodes.len()],
        links: d
            .links
            .iter()
            .map(|l| Link {
                source: l.source,
                target: l.target,
                value: l.value,
                ..Link::default()
            })
            .collect(),
    };
    g.py = g.dy;
    g.run()?;

    // `findCentralNodeLayer`: the layer of the first node of the largest
    // value.
    let mut max_value = 0.0;
    let mut central_layer = 0;
    for node in &g.nodes {
        if node.value > max_value {
            max_value = node.value;
            central_layer = node.layer;
        }
    }

    // `d3.scaleOrdinal(schemeTableau10)` hands out colours in the order it
    // is first asked, and only nodes without a configured colour ask.
    let mut fills = Vec::with_capacity(d.nodes.len());
    let mut asked = 0;
    for id in &d.nodes {
        match c.node_colors.iter().find(|(n, _)| n == id) {
            Some((_, color)) => fills.push(color.clone()),
            None => {
                fills.push(TABLEAU10[asked % TABLEAU10.len()].to_string());
                asked += 1;
            }
        }
    }

    let nodes: Vec<SankeyNodeBox> = g
        .nodes
        .iter()
        .zip(&d.nodes)
        .zip(&fills)
        .map(|((n, id), fill)| {
            let end = if c.outlined_labels {
                n.layer < central_layer
            } else {
                n.x0 >= c.width / 2.0
            };
            let text = if c.show_values {
                format!(
                    "{id}\n{}{}{}",
                    c.prefix,
                    js_num(js_round(n.value * 100.0) / 100.0),
                    c.suffix
                )
            } else {
                id.clone()
            };
            SankeyNodeBox {
                x0: n.x0,
                y0: n.y0,
                x1: n.x1,
                y1: n.y1,
                fill: fill.clone(),
                label: SankeyLabel {
                    x: if end { n.x0 - 6.0 } else { n.x1 + 6.0 },
                    y: (n.y1 + n.y0) / 2.0,
                    end,
                    text,
                },
            }
        })
        .collect();

    let links: Vec<SankeyLinkPath> = g
        .links
        .iter()
        .map(|l| {
            let (s, t) = (&g.nodes[l.source], &g.nodes[l.target]);
            let mx = (s.x1 + t.x0) / 2.0;
            let d = format!(
                "M{},{}C{},{},{},{},{},{}",
                js_num(s.x1),
                js_num(l.y0),
                js_num(mx),
                js_num(l.y0),
                js_num(mx),
                js_num(l.y1),
                js_num(t.x0),
                js_num(l.y1)
            );
            let stroke = match c.link_color.as_str() {
                "gradient" => SankeyStroke::Gradient {
                    x1: s.x1,
                    x2: t.x0,
                    from: fills[l.source].clone(),
                    to: fills[l.target].clone(),
                },
                "source" => SankeyStroke::Color(fills[l.source].clone()),
                "target" => SankeyStroke::Color(fills[l.target].clone()),
                other => SankeyStroke::Color(other.to_string()),
            };
            SankeyLinkPath {
                d,
                stroke,
                width: js_max(1.0, l.width),
            }
        })
        .collect();

    // `setupGraphViewbox` with no padding: the drawing's bounds. Chromium's
    // `getBBox()` leaves out empty shapes: a rect without a positive width
    // and height (NaN included), and a path whose data stops at a number
    // it cannot read. An invalid length attribute reads as 0.
    let mut bbox = BBox::default();
    for n in &nodes {
        let (w, h) = ((n.x1 - n.x0) as f32, (n.y1 - n.y0) as f32);
        if w > 0.0 && h > 0.0 {
            // A `rect` of the node's size in a group translated to its corner.
            bbox.add(n.x0 as f32, n.y0 as f32, w, h);
        }
    }
    let length = |v: f64| if v.is_finite() { v as f32 as f64 } else { 0.0 };
    let dy = if c.show_values { 0.0 } else { 0.35 * FONT_SIZE };
    for n in &nodes {
        let l = &n.label;
        let baseline = length(l.y) + dy;
        let (x, y, w, h) = text_box(&l.text, length(l.x), baseline, l.end);
        bbox.add(x as f32, y as f32, w as f32, h as f32);
    }
    for l in &g.links {
        let (s, t) = (&g.nodes[l.source], &g.nodes[l.target]);
        if ![s.x1, t.x0, l.y0, l.y1].iter().all(|v| v.is_finite()) {
            continue;
        }
        let (x0, x1) = (s.x1.min(t.x0), s.x1.max(t.x0));
        let (y0, y1) = (l.y0.min(l.y1), l.y0.max(l.y1));
        bbox.add_edges(x0, y0, x1, y1);
    }
    let (vx, vy, vw, vh) = bbox.0.unwrap_or_default();

    Ok(LaidOutSankey {
        theme_vars: ThemeVariables::new(&d.theming),
        use_max_width: c.use_max_width,
        outlined_labels: c.outlined_labels,
        show_values: c.show_values,
        view_box: (vx as f64, vy as f64, vw as f64, vh as f64),
        nodes,
        links,
    })
}
