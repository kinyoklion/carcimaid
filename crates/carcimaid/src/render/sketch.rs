//! The hand-drawn look's geometry.
//!
//! mermaid sizes a sketched node by the bounding box of what rough.js drew, not
//! by the shape it asked for, and lays the diagram out with that. Sketched
//! outlines overshoot their corners, so everything downstream (positions, edge
//! ends, the viewBox) depends on the sketch. This module measures sketches for
//! the layout, and draws the parts (edges, cluster boxes) it has to measure.

use super::{
    asset, curve, cylinder_cut, emit_sketch_line, hand_drawn_colors, offset_line_by, outline,
    render_shape, rough_options, rounded_rect_path, ARROW_INSET,
};
use crate::ir::{ArrowType, Look, NodeShape, Palette};
use crate::layout::state::{intersect_ellipse, intersect_polygon, intersect_rect};
use crate::layout::{LaidOutFlowchart, PlacedEdge, PlacedNode, Sketch};

/// A bounding box: left, top, right, bottom.
pub(crate) type Bounds = (f64, f64, f64, f64);

const EMPTY: Bounds = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);

/// The seed the hand-drawn look is drawn with (`handDrawnSeed`).
const SEED: i32 = 1;

pub(super) fn union(a: Bounds, b: Bounds) -> Bounds {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

pub(super) fn shifted(b: Bounds, dx: f64, dy: f64) -> Bounds {
    (b.0 + dx, b.1 + dy, b.2 + dx, b.3 + dy)
}

/// A node's size and bounds once sketched, relative to its centre.
pub(crate) fn measure(node: &PlacedNode, look: Look, pal: &Palette) -> Sketch {
    if let Some(a) = &node.asset {
        return asset::measure(node, a, look.roughness(), pal);
    }
    let nominal = (
        -node.width / 2.0,
        -node.height / 2.0,
        node.width / 2.0,
        node.height / 2.0,
    );
    let node = PlacedNode {
        // mermaid measures the whole rectangle before removing its sides.
        shape: match node.shape {
            NodeShape::DataStore => NodeShape::Rectangle,
            other => other,
        },
        ..node.clone()
    };
    let mut svg = String::new();
    render_shape(&mut svg, &node, look.roughness(), pal);
    let (first, all) = markup_bounds(&svg);
    // A text block is a plain rectangle in this look too.
    let first = first.unwrap_or(nominal);
    let mut size = (first.2 - first.0, first.3 - first.1);
    if node.shape == NodeShape::Fork {
        // `forkJoin` adds half the state diagram's padding.
        size = (size.0 + 4.0, size.1 + 4.0);
    }
    Sketch {
        size,
        bounds: all.unwrap_or(nominal),
    }
}

/// The bounds of the paths in `svg`, a shape's markup as [`render_shape`] writes
/// it (`<g>`s, translated only at the top level, and `<path>`s): of its first
/// top-level element, which sizes the node, and of everything.
fn markup_bounds(svg: &str) -> (Option<Bounds>, Option<Bounds>) {
    let (mut first, mut all) = (None, None);
    let (mut depth, mut elements) = (0, 0);
    let mut at = (0.0, 0.0);
    for tag in svg.split('<').skip(1) {
        if tag.starts_with("/g") {
            depth -= 1;
            continue;
        }
        if depth == 0 {
            elements += 1;
            at = attribute(tag, "transform").map_or((0.0, 0.0), translation);
        }
        if tag.starts_with("g") {
            depth += 1;
        } else if let Some(b) = attribute(tag, "d").and_then(path_bounds) {
            let b = shifted(b, at.0, at.1);
            all = Some(all.map_or(b, |a| union(a, b)));
            if elements == 1 {
                first = all;
            }
        }
    }
    (first, all)
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &tag[start..];
    Some(&rest[..rest.find('"')?])
}

/// The numbers in `translate(x, y)`.
fn translation(transform: &str) -> (f64, f64) {
    let mut n = transform
        .trim_start_matches("translate(")
        .trim_end_matches(')')
        .split(',')
        .filter_map(|v| v.trim().parse().ok());
    (n.next().unwrap_or(0.0), n.next().unwrap_or(0.0))
}

/// `getBBox` of a path that rough.js wrote (absolute `M`, `L` and `C`): the
/// tight bounds of what it draws.
pub(super) fn path_bounds(d: &str) -> Option<Bounds> {
    let mut bounds: Option<Bounds> = None;
    let mut pen = (0.0, 0.0);
    let mut numbers = Vec::with_capacity(6);
    let mut command = 'M';
    for token in d.split([' ', ',']).filter(|t| !t.is_empty()) {
        let token = match token.chars().next() {
            Some(c) if c.is_ascii_alphabetic() => {
                command = c;
                numbers.clear();
                &token[1..]
            }
            _ => token,
        };
        if token.is_empty() {
            continue;
        }
        numbers.push(token.parse::<f64>().ok()?);
        let n = &numbers;
        let to = match (command, n.len()) {
            ('M' | 'L', 2) => (n[0], n[1]),
            ('C', 6) => (n[4], n[5]),
            _ => continue,
        };
        if command != 'M' {
            let (x, y) = if command == 'C' {
                (
                    bezier_range(pen.0, n[0], n[2], to.0),
                    bezier_range(pen.1, n[1], n[3], to.1),
                )
            } else {
                (
                    (to.0.min(pen.0), to.0.max(pen.0)),
                    (to.1.min(pen.1), to.1.max(pen.1)),
                )
            };
            let b = (x.0, y.0, x.1, y.1);
            bounds = Some(bounds.map_or(b, |a| union(a, b)));
        }
        pen = to;
        numbers.clear();
    }
    bounds
}

/// The least and greatest value of a cubic bezier in one dimension.
fn bezier_range(p0: f64, p1: f64, p2: f64, p3: f64) -> (f64, f64) {
    let (mut lo, mut hi) = (p0.min(p3), p0.max(p3));
    // Between the ends only if a control point is.
    if p1.min(p2) >= lo && p1.max(p2) <= hi {
        return (lo, hi);
    }
    // The derivative's roots: a·t² + b·t + c.
    let a = 3.0 * (p1 - p2) + p3 - p0;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let roots = if a.abs() < 1e-12 {
        [-c / b, f64::NAN]
    } else {
        let root = (b * b - 4.0 * a * c).sqrt();
        [(-b + root) / (2.0 * a), (-b - root) / (2.0 * a)]
    };
    for t in roots {
        if t > 0.0 && t < 1.0 {
            let u = 1.0 - t;
            let v = u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3;
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    (lo, hi)
}

/// The sketched box of a `w` × `h` cluster whose top left corner is `at`.
pub(super) fn cluster(
    at: (f64, f64),
    w: f64,
    h: f64,
    roughness: f64,
    pal: &Palette,
) -> roughr::Drawable {
    let d = rounded_rect_path(at.0, at.1, w, h, 0.0);
    roughr::Generator::new().path(&d, &rough_options(roughness, pal))
}

/// The bounds of a sketched cluster box centred on `c`, `w` × `h` before
/// sketching.
pub(crate) fn cluster_bounds(c: (f64, f64), w: f64, h: f64, look: Look, pal: &Palette) -> Bounds {
    let at = (c.0 - w / 2.0, c.1 - h / 2.0);
    let drawable = cluster(at, w, h, look.roughness(), pal);
    [drawable.fill_path(None), drawable.stroke_path(None)]
        .iter()
        .filter_map(|d| path_bounds(d))
        .fold((at.0, at.1, at.0 + w, at.1 + h), union)
}

/// The sketch of an edge along the path `d`.
pub(super) fn line(d: &str) -> String {
    let gen = roughr::Generator::new();
    let mut o = gen.default_options();
    o.roughness = 0.3;
    o.seed = SEED;
    gen.path(d, &o).stroke_path(None)
}

/// The path drawn for a hand-drawn edge along `route` (its
/// [`edge_route`](super::edge_route)).
pub(crate) fn edge_path(edge: &PlacedEdge, route: &[(f64, f64)]) -> String {
    // Of the flowchart's markers, mermaid only makes room for the arrowhead.
    let room = |arrow| (arrow == ArrowType::Point).then_some(ARROW_INSET);
    let points = offset_line_by(route, room(edge.arrow_start), room(edge.arrow_end));
    line(&curve::path(edge.curve, &points))
}

/// The top and bottom edges of a hand-drawn data store, along the bounds of the
/// sketched rectangle's outline.
pub(super) fn data_store_edges(s: &mut String, node: &PlacedNode, roughness: f64, pal: &Palette) {
    let gen = roughr::Generator::new();
    let o = rough_options(roughness, pal);
    let (w, h) = (node.width, node.height);
    let rect = gen.rectangle(-w / 2.0, -h / 2.0, w, h, &o);
    let Some((x0, y0, x1, y1)) = path_bounds(&rect.stroke_path(None)) else {
        return;
    };
    let (_, stroke, sw, dash) = hand_drawn_colors(&node.shape_style, pal);
    for y in [y0, y1] {
        let edge = gen.line(x0, y, x1, y, &o);
        emit_sketch_line(s, &edge, ("", &stroke, &sw, &dash));
    }
}

/// mermaid's `node.intersect`: where the line from a sketched node's centre to
/// `p` crosses its outline. The outline is the shape's own, placed in the corner
/// of the sketch's box.
pub(super) fn intersect(node: &PlacedNode, p: (f64, f64)) -> (f64, f64) {
    if let Some(a) = &node.asset {
        return asset::intersect(node, a, p);
    }
    let c = (node.cx, node.cy);
    let (w, h) = node.layout_size();
    let circle = |r: f64| intersect_ellipse(c, r, r, p);
    match node.shape {
        NodeShape::Circle
        | NodeShape::DoubleCircle
        | NodeShape::FilledCircle
        | NodeShape::CrossedCircle => circle(node.width / 2.0),
        // These read the radius back off the node, which is now the sketch's.
        NodeShape::SmallCircle | NodeShape::FramedCircle => circle(w / 2.0),
        NodeShape::Cylinder | NodeShape::LinedCylinder => {
            let radii = (node.width / 2.0, crate::layout::cylinder_ry(node.width));
            let (x, y) = intersect_rect(c, w, h, p);
            let cut = cylinder_cut((x - c.0, y - c.1), (w / 2.0, h / 2.0), radii, p.1 > c.1);
            (x, y + cut)
        }
        NodeShape::HorizontalCylinder => {
            let radii = (node.height / 2.0, crate::layout::cylinder_ry(node.height));
            let (x, y) = intersect_rect(c, w, h, p);
            let cut = cylinder_cut((y - c.1, x - c.0), (h / 2.0, w / 2.0), radii, p.0 > c.0);
            (x + cut, y)
        }
        NodeShape::DividedRect
        | NodeShape::LinedProcess
        | NodeShape::Bang
        | NodeShape::Cloud
        | NodeShape::Fork => intersect_rect(c, w, h, p),
        NodeShape::Rhombus => {
            // As large as the sketch, and half a pixel up and to the left.
            let square = PlacedNode {
                width: w,
                ..node.clone()
            };
            let (x, y) = intersect_polygon(c, w, h, &points(&square), p);
            (x - 0.5, y - 0.5)
        }
        _ => {
            let poly = points(node);
            if poly.is_empty() {
                intersect_rect(c, w, h, p)
            } else {
                intersect_polygon(c, w, h, &poly, p)
            }
        }
    }
}

fn points(node: &PlacedNode) -> Vec<(f64, f64)> {
    outline(node).iter().map(|p| (p[0], p[1])).collect()
}

/// The bounds of a hand-drawn flowchart's nodes, cluster boxes and edges.
pub(crate) fn extent(chart: &LaidOutFlowchart) -> Bounds {
    let palette = chart.theme_vars.palette();
    // Sketches depend on the coordinates they are drawn at: their own scope's.
    let (_, _, clusters) = super::scope_relative(chart);
    let offset = |scope: Option<usize>| scope.map_or((0.0, 0.0), |s| chart.scope_offsets[s]);
    let mut all = EMPTY;
    for n in &chart.nodes {
        let half = (n.width / 2.0, n.height / 2.0);
        let b = n
            .sketch
            .map_or((-half.0, -half.1, half.0, half.1), |s| s.bounds);
        all = union(all, shifted(b, n.cx, n.cy));
    }
    for c in &clusters {
        let own = if c.extracted {
            Some(c.sg_index)
        } else {
            c.home
        };
        let (dx, dy) = offset(own);
        let b = cluster_bounds((c.cx, c.cy), c.width, c.height, chart.look, &palette);
        all = union(all, shifted(b, dx, dy));
    }
    all
}

/// The bounds of the edge path `d`.
pub(crate) fn edge_bounds(d: &str) -> Bounds {
    path_bounds(d).unwrap_or(EMPTY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_bounds_are_tight() {
        assert_eq!(
            path_bounds("M0 0 C0 10, 20 10, 20 0 M-5 3 L-4 -1 M99 99"),
            Some((-5.0, -1.0, 20.0, 7.5))
        );
        assert_eq!(path_bounds("M3 4"), None);
        assert_eq!(path_bounds(""), None);
    }

    #[test]
    fn markup_bounds_split_the_first_element_from_the_rest() {
        let svg = concat!(
            r#"<g transform="translate(10, -5)"><g><path d="M0 0 L4 2"/></g></g>"#,
            r#"<g><path d="M-3 0 L0 0"/></g>"#,
        );
        assert_eq!(
            markup_bounds(svg),
            (
                Some((10.0, -5.0, 14.0, -3.0)),
                Some((-3.0, -5.0, 14.0, 0.0))
            )
        );
    }

    /// The drawing of `body` in the hand-drawn look.
    fn draw(body: &str) -> String {
        let source = format!("---\nconfig:\n  look: handDrawn\n---\n{body}");
        crate::render_to_svg(&source).unwrap()
    }

    fn laid_out(body: &str) -> LaidOutFlowchart {
        let source = format!("---\nconfig:\n  look: handDrawn\n---\n{body}");
        let diagram = crate::parser::parse(&source).unwrap();
        match crate::layout::layout(&diagram).unwrap() {
            crate::layout::LaidOut::Flowchart(f) => f,
            other => panic!("not a flowchart: {other:?}"),
        }
    }

    #[test]
    fn nodes_are_laid_out_at_their_sketched_size() {
        let chart = laid_out("flowchart LR\n A[Hello]");
        let node = &chart.nodes[0];
        let (w, h) = node.layout_size();
        assert!(w > node.width && w < node.width + 5.0, "{w}");
        assert!(h > node.height && h < node.height + 5.0, "{h}");
    }

    #[test]
    fn edges_are_sketched() {
        let svg = draw("flowchart LR\n A --> B\n linkStyle 0 stroke:red");
        let start = svg.find(r##"<path d="M"##).unwrap();
        let edge = svg[start..]
            .split('>')
            .find(|e| e.contains(r#"data-et="edge""#))
            .unwrap();
        for part in [
            r##"stroke="#000" stroke-width="1" fill="none""##,
            r#" transition""#,
            r#"data-look="handDrawn""#,
            r#"style="stroke:red;fill:none""#,
            "pointEnd_stroke_red)",
        ] {
            assert!(edge.contains(part), "{part} not in {edge}");
        }
    }

    #[test]
    fn node_groups_carry_only_the_nodes_own_style() {
        let svg = draw(
            "flowchart LR\n A:::c --> B\n classDef c fill:#abc\n style B fill:#def, stroke:#123",
        );
        assert!(svg.contains(r##"style=""><path"##));
        assert!(svg.contains(r##"stroke="#abc" stroke-width="4""##));
        assert!(svg.contains(r##"style="fill:#def, stroke:#123"><path"##));
    }

    #[test]
    fn text_blocks_have_no_box() {
        // Outside `.node`, nothing else stops their rect being filled black.
        let svg = draw("flowchart LR\n A@{ shape: text }");
        assert!(svg.contains(r#"<rect class="text""#));
        assert!(svg.contains("rect.text{fill:none;stroke-width:0;}"));
    }

    #[test]
    fn every_shape_and_layout_draws() {
        let shapes = [
            "bang",
            "notch-rect",
            "cloud",
            "hourglass",
            "bolt",
            "brace",
            "brace-r",
            "braces",
            "lean-r",
            "lean-l",
            "cyl",
            "diam",
            "delay",
            "h-cyl",
            "lin-cyl",
            "curv-trap",
            "div-rect",
            "doc",
            "rounded",
            "tri",
            "fork",
            "win-pane",
            "f-circ",
            "lin-doc",
            "lin-rect",
            "notch-pent",
            "flip-tri",
            "sl-rect",
            "trap-t",
            "docs",
            "st-rect",
            "odd",
            "flag",
            "hex",
            "trap-b",
            "rect",
            "circle",
            "sm-circ",
            "dbl-circ",
            "fr-circ",
            "bow-rect",
            "fr-rect",
            "cross-circ",
            "tag-doc",
            "tag-rect",
            "stadium",
            "text",
            "datastore",
        ];
        for layout in ["dagre", "elk"] {
            for shape in shapes {
                let source = format!(
                    concat!(
                        "---\nconfig:\n  look: handDrawn\n  layout: {}\n---\n",
                        "flowchart LR\n subgraph s\n A@{{ shape: {} }} -->|go| B\n end\n B --> C",
                    ),
                    layout, shape
                );
                let svg = crate::render_to_svg(&source).unwrap();
                // (Past the stylesheet, whose animations are `infinite`.)
                let (_, svg) = svg.split_once("</style>").unwrap();
                assert!(
                    !svg.contains("NaN") && !svg.contains("inf"),
                    "{shape} in {layout}"
                );
            }
        }
    }
}
