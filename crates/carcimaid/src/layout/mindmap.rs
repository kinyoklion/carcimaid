//! Mindmap layout.
//!
//! mermaid draws a mindmap through its unified renderer with the
//! cose-bilkent layout: every node is drawn first and measured with
//! `getBBox`, the sizes go to cytoscape's cose-bilkent ([`super::cose`]),
//! the nodes move to the centres it finds, and each edge runs between the
//! points where cytoscape's own (unstyled, 30px round) nodes would clip it.
//! This sizes the nodes the way the shapes and `createText` do, measured as
//! Chromium measures them (in single precision), and reproduces the rest.

use crate::ir::{Look, Mindmap, MindmapShape};
use crate::layout::er::{self, Label};
use crate::theme::ThemeVariables;

/// A node as drawn, relative to its centre.
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapBox {
    /// The node's index in the diagram.
    pub index: usize,
    pub shape: MindmapShape,
    /// Its section (`None` for the root).
    pub section: Option<usize>,
    pub label: Label,
    /// The label's box (`getBBox` of the text, or of its background when
    /// the node has an icon): `(x, y, width, height)` in the label's frame.
    pub label_box: (f64, f64, f64, f64),
    /// Whether the label has a background (nodes with an icon).
    pub background: bool,
    /// The label group's translation.
    pub label_at: (f64, f64),
    /// The shape's geometry (see [`ShapeGeom`]).
    pub geom: ShapeGeom,
    /// The node group's `getBBox`, relative to its centre.
    pub bbox: (f64, f64, f64, f64),
    /// The centre cose-bilkent placed it at.
    pub center: (f64, f64),
}

/// The drawn shape.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeGeom {
    /// `defaultMindmapNode`: a box rounded at the top, with a line under it.
    Default {
        w: f64,
        h: f64,
        /// Square at the bottom (the `neo` look).
        tab: bool,
    },
    /// `drawRect`, with corner radius `rx` (`0` for none).
    Rect {
        w: f64,
        h: f64,
        rx: f64,
    },
    Circle {
        r: f64,
    },
    /// `cloud` / `bang`: the path's `d`, drawn translated by `at`.
    Path {
        d: String,
        at: (f64, f64),
    },
    /// `hexagon`: the polygon's points, translated by `at`.
    Polygon {
        points: Vec<(f64, f64)>,
        at: (f64, f64),
    },
}

/// An edge from a parent to a child.
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapEdge {
    pub parent: usize,
    pub child: usize,
    /// The child's section.
    pub section: Option<usize>,
    /// The parent's level plus one.
    pub depth: usize,
    /// Start, middle and end.
    pub points: [(f64, f64); 3],
}

/// A laid-out mindmap.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutMindmap {
    pub theme_vars: ThemeVariables,
    /// The nodes in drawing order (depth first).
    pub nodes: Vec<MindmapBox>,
    pub edges: Vec<MindmapEdge>,
    /// Each node's css classes after `mindmap-node`.
    pub classes: Vec<String>,
    pub view_box: (f64, f64, f64, f64),
    pub use_max_width: bool,
}

/// mermaid's `MAX_SECTIONS`.
const MAX_SECTIONS: usize = 12;

/// `getBBox` values are single precision.
fn f32r(v: f64) -> f64 {
    v as f32 as f64
}

pub fn layout(d: &Mindmap) -> LaidOutMindmap {
    let theme_vars = ThemeVariables::new(&d.theming);
    let mut sections = vec![None; d.nodes.len()];
    for (i, n) in d.nodes.iter().enumerate() {
        if n.level == 0 {
            continue;
        }
        sections[i] = match n.parent {
            Some(p) if d.nodes[p].level == 0 => {
                let k = d.nodes[p]
                    .children
                    .iter()
                    .position(|&c| c == i)
                    .unwrap_or(0);
                Some(k % (MAX_SECTIONS - 1))
            }
            Some(p) => sections[p],
            None => None,
        };
    }

    // Depth first from the root, as `flattenNodes` and `generateEdges` walk.
    let mut order = Vec::new();
    let mut edge_pairs = Vec::new();
    if !d.nodes.is_empty() {
        walk(d, 0, &mut order, &mut edge_pairs);
    }

    let mut boxes: Vec<MindmapBox> = order
        .iter()
        .map(|&i| node_box(d, i, sections[i], &theme_vars))
        .collect();
    let classes = order
        .iter()
        .map(|&i| {
            let n = &d.nodes[i];
            let mut c = if n.level == 0 && n.parent.is_none() {
                "section-root section--1".to_string()
            } else if let Some(s) = sections[i] {
                format!("section-{s}")
            } else {
                String::new()
            };
            if let Some(class) = &n.class {
                if !c.is_empty() {
                    c.push(' ');
                }
                c.push_str(class);
            }
            c
        })
        .collect();

    let pos_of = |i: usize| order.iter().position(|&o| o == i).unwrap_or(0);
    let sizes: Vec<(f64, f64)> = boxes.iter().map(|b| (b.bbox.2, b.bbox.3)).collect();
    let pairs: Vec<(usize, usize)> = edge_pairs
        .iter()
        .map(|&(p, c)| (pos_of(p), pos_of(c)))
        .collect();
    let centers = super::cose::layout(&sizes, &pairs);
    for (b, c) in boxes.iter_mut().zip(&centers) {
        b.center = *c;
    }

    let edges: Vec<MindmapEdge> = edge_pairs
        .iter()
        .zip(&pairs)
        .map(|(&(p, c), &(pi, ci))| MindmapEdge {
            parent: pi,
            child: ci,
            section: sections[c],
            depth: d.nodes[p].level + 1,
            points: edge_points(centers[pi], centers[ci]),
        })
        .collect();

    let view_box = view_box(&boxes, &edges, d.config.padding);
    LaidOutMindmap {
        theme_vars,
        nodes: boxes,
        edges,
        classes,
        view_box,
        use_max_width: d.config.use_max_width,
    }
}

fn walk(d: &Mindmap, i: usize, order: &mut Vec<usize>, edges: &mut Vec<(usize, usize)>) {
    order.push(i);
    for &c in &d.nodes[i].children {
        edges.push((i, c));
        walk(d, c, order, edges);
    }
}

/// Measure and shape a node.
fn node_box(d: &Mindmap, i: usize, section: Option<usize>, vars: &ThemeVariables) -> MindmapBox {
    let n = &d.nodes[i];
    let neo = d.theming.look == Look::Neo;
    let font = vars.font();
    let node_shape = match n.shape {
        MindmapShape::Default if vars.theme().is_redux() => MindmapShape::RoundedRect,
        s => s,
    };
    let cfg_padding = d.config.padding;
    // `MindmapDB.addNode` doubles the padding of boxes; the renderer then
    // overrides it for some shapes and zeroes their width, which makes
    // `labelHelper` wrap them at the default `wrappingWidth`.
    let (padding, wrap) = match node_shape {
        MindmapShape::RoundedRect => (15.0, 200.0),
        MindmapShape::Rect => (10.0, 200.0),
        MindmapShape::Hexagon => (cfg_padding * 2.0, 200.0),
        _ => (cfg_padding, d.config.max_node_width),
    };
    let wrap = if wrap == 0.0 { 200.0 } else { wrap };
    // The label's words show `&amp;`, `&lt;` and `&gt;` decoded (once), and
    // then mermaid's `#…;` placeholders restored as literal text: `#quot;`
    // shows as `&quot;`, and any other entity stays as written. (A label
    // holding a `<` was sanitized by the parser, which decoded its entities
    // and escaped `&`, `<` and `>` again.)
    let text = n
        .descr
        .replace("<br>", "<br/>")
        .replace("<br />", "<br/>")
        .replace("<br/ >", "<br/>");
    let label = er::label_decoded(&text, wrap, font.into(), |w| {
        crate::parser::state::decode_placeholders(&unescape_markup(w))
    });
    let rows_height = if label.height == 0.0 {
        0.0
    } else {
        super::kanban::rows_height(&label, font)
    };
    let background = n.icon.is_some() && !n.descr.is_empty();
    let text_box = (label.left, font.box_top(), label.width, rows_height);
    let label_box = if background {
        (
            text_box.0 - 2.0,
            text_box.1 - 2.0,
            text_box.2 + 4.0,
            text_box.3 + 4.0,
        )
    } else {
        text_box
    };
    let (bw, bh) = (f32r(label_box.2), f32r(label_box.3));
    let half_padding = padding / 2.0;

    let centered = (-bw / 2.0, -bh / 2.0);
    let left = (0.0, -bh / 2.0);
    // (geometry, label translation, shape bbox)
    let (geom, label_at, shape_box) = match node_shape {
        MindmapShape::Default => {
            let w = bw + 8.0 * half_padding;
            let h = bh + 2.0 * half_padding;
            (
                ShapeGeom::Default { w, h, tab: neo },
                centered,
                (-w / 2.0, -h / 2.0, w, h),
            )
        }
        MindmapShape::Rect | MindmapShape::RoundedRect => {
            let (px, py, rx) = if node_shape != MindmapShape::Rect {
                (padding, padding, vars.radius())
            } else if neo {
                (16.0, 12.0, 0.0)
            } else {
                (padding * 2.0, padding, 0.0)
            };
            let w = (bw + px * 2.0).max(0.0);
            let h = (bh + py * 2.0).max(0.0);
            (
                ShapeGeom::Rect { w, h, rx },
                left,
                (-w / 2.0, -h / 2.0, w, h),
            )
        }
        MindmapShape::Circle => {
            let r = bw / 2.0 + if neo { 32.0 } else { padding };
            (ShapeGeom::Circle { r }, left, (-r, -r, 2.0 * r, 2.0 * r))
        }
        MindmapShape::Cloud => {
            let w = bw + 2.0 * half_padding;
            let h = bh + 2.0 * half_padding;
            let d = cloud_path(w, h);
            let at = (-w / 2.0, -h / 2.0);
            let b = path_box(&d, at);
            (ShapeGeom::Path { d, at }, centered, b)
        }
        MindmapShape::Bang => {
            let w = bw + 10.0 * half_padding;
            let h = bh + 8.0 * half_padding;
            let ew = w.max(bw + 20.0);
            let eh = h.max(bh + 20.0);
            let d = bang_path(w, ew, eh);
            let at = (-ew / 2.0, -eh / 2.0);
            let b = path_box(&d, at);
            (ShapeGeom::Path { d, at }, centered, b)
        }
        MindmapShape::Hexagon => {
            let (px, py, slope) = if neo {
                (32.0, 70.0, 3.5)
            } else {
                (padding, padding, 4.0)
            };
            let h = bh + py;
            let m = h / slope;
            let w = bw + 2.0 * m + px;
            let points = vec![
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ];
            (
                ShapeGeom::Polygon {
                    points,
                    at: (-w / 2.0, h / 2.0),
                },
                left,
                (-w / 2.0, -h / 2.0, w, h),
            )
        }
    };

    // The node group's box: the shape and the label.
    let lb = (
        label_at.0 + label_box.0,
        label_at.1 + label_box.1,
        label_box.2,
        label_box.3,
    );
    let has_text = label_box.2 > 0.0 || label_box.3 > 0.0;
    let shape_box = f32_rect(shape_box);
    let bbox = if has_text {
        union(shape_box, f32_rect(lb))
    } else {
        shape_box
    };
    MindmapBox {
        index: i,
        shape: node_shape,
        section,
        label,
        label_box: (label_box.0, label_box.1, bw, bh),
        background,
        label_at,
        geom,
        bbox,
        center: (0.0, 0.0),
    }
}

/// `&amp;`, `&lt;` and `&gt;` decoded in one pass (`&amp;lt;` becomes
/// `&lt;`); every other entity is left as it is.
pub(crate) fn unescape_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let (ch, len) = if tail.starts_with("&amp;") {
            ('&', 5)
        } else if tail.starts_with("&lt;") {
            ('<', 4)
        } else if tail.starts_with("&gt;") {
            ('>', 4)
        } else {
            ('&', 1)
        };
        out.push(ch);
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// A box as Blink keeps it: single precision.
fn f32_rect(r: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    (f32r(r.0), f32r(r.1), f32r(r.2), f32r(r.3))
}

/// `gfx::RectF::Union`, in single precision.
fn union(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let f = |v: f64| v as f32;
    let x0 = f(a.0).min(f(b.0));
    let y0 = f(a.1).min(f(b.1));
    let x1 = (f(a.0) + f(a.2)).max(f(b.0) + f(b.2));
    let y1 = (f(a.1) + f(a.3)).max(f(b.1) + f(b.3));
    (x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64)
}

/// A cloud's or bang's path box, as `getBBox` measures it (see
/// [`super::skpath`]), moved by the path's translation.
fn path_box(d: &str, at: (f64, f64)) -> (f64, f64, f64, f64) {
    let Some((l, t, r, b)) = super::skpath::tight_bounds(d) else {
        return (at.0, at.1, 0.0, 0.0);
    };
    (
        f32r(l as f64 + at.0),
        f32r(t as f64 + at.1),
        (r - l) as f64,
        (b - t) as f64,
    )
}

/// A number as a JavaScript template literal prints it.
fn n(v: f64) -> String {
    super::xychart::js_num(v)
}

/// The `cloud` shape's path, `w` × `h`.
pub(crate) fn cloud_path(w: f64, h: f64) -> String {
    let r1 = 0.15 * w;
    let r2 = 0.25 * w;
    let r3 = 0.35 * w;
    let r4 = 0.2 * w;
    format!(
        "M0 0 \n    a{r1},{r1} 0 0,1 {a},{b}\n    a{r3},{r3} 1 0,1 {c},{b}\n    a{r2},{r2} 1 0,1 {d},{e}\n\n    a{r1},{r1} 1 0,1 {f},{g}\n    a{r4},{r4} 1 0,1 {mf},{i}\n\n    a{r2},{r1} 1 0,1 {ma},{f}\n    a{r3},{r3} 1 0,1 {mh},0\n    a{r1},{r1} 1 0,1 {ma},{mf}\n\n    a{r1},{r1} 1 0,1 {mj},{mg}\n    a{r4},{r4} 1 0,1 {j},{mi}\n  H0 V0 Z",
        r1 = n(r1),
        r2 = n(r2),
        r3 = n(r3),
        r4 = n(r4),
        a = n(w * 0.25),
        b = n(-w * 0.1),
        c = n(w * 0.4),
        d = n(w * 0.35),
        e = n(w * 0.2),
        f = n(w * 0.15),
        g = n(h * 0.35),
        mf = n(-w * 0.15),
        i = n(h * 0.65),
        ma = n(-w * 0.25),
        mh = n(-w * 0.5),
        mj = n(-w * 0.1),
        mg = n(-h * 0.35),
        j = n(w * 0.1),
        mi = n(-h * 0.65),
    )
}

/// The `bang` shape's path: radius from the padded width `w`, size
/// `ew` × `eh`.
pub(crate) fn bang_path(w: f64, ew: f64, eh: f64) -> String {
    let r = 0.15 * w;
    let r8 = r * 0.8;
    format!(
        "M0 0 \n    a{r},{r} 1 0,0 {q},{mt}\n    a{r},{r} 1 0,0 {q},0\n    a{r},{r} 1 0,0 {q},0\n    a{r},{r} 1 0,0 {q},{t}\n\n    a{r},{r} 1 0,0 {f},{s33}\n    a{r8},{r8} 1 0,0 0,{s34}\n    a{r},{r} 1 0,0 {mf},{s33}\n\n    a{r},{r} 1 0,0 {mq},{s15}\n    a{r},{r} 1 0,0 {mq},0\n    a{r},{r} 1 0,0 {mq},0\n    a{r},{r} 1 0,0 {mq},{ms15}\n\n    a{r},{r} 1 0,0 {mw1},{ms33}\n    a{r8},{r8} 1 0,0 0,{ms34}\n    a{r},{r} 1 0,0 {w1},{ms33}\n  H0 V0 Z",
        r = n(r),
        r8 = n(r8),
        q = n(ew * 0.25),
        mt = n(-eh * 0.1),
        t = n(eh * 0.1),
        f = n(ew * 0.15),
        s33 = n(eh * 0.33),
        s34 = n(eh * 0.34),
        mf = n(-ew * 0.15),
        mq = n(-ew * 0.25),
        s15 = n(eh * 0.15),
        ms15 = n(-eh * 0.15),
        mw1 = n(-ew * 0.1),
        ms33 = n(-eh * 0.33),
        ms34 = n(-eh * 0.34),
        w1 = n(ew * 0.1),
    )
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Default for Bounds {
    fn default() -> Self {
        Bounds {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }
}

impl Bounds {
    fn add(&mut self, x: f64, y: f64) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
}

/// cytoscape's straight edge between two of its default (30px round) nodes:
/// each end where the line between the centres leaves the other node's
/// circle, and the middle of the two.
fn edge_points(src: (f64, f64), tgt: (f64, f64)) -> [(f64, f64); 3] {
    // `intersectLineEllipse(x, y, centerX, centerY, 15, 15)`.
    let clip = |from: (f64, f64), center: (f64, f64)| {
        let mut dx = center.0 - from.0;
        let mut dy = center.1 - from.1;
        dx /= 15.0;
        dy /= 15.0;
        let len = (dx * dx + dy * dy).sqrt();
        let prop = (len - 1.0) / len;
        (
            (center.0 - from.0) * prop + from.0,
            (center.1 - from.1) * prop + from.1,
        )
    };
    // `shortenIntersection(intersection, offset, 0)`.
    let shorten = |p: (f64, f64), offset: (f64, f64)| {
        let disp = (p.0 - offset.0, p.1 - offset.1);
        let length = (disp.0 * disp.0 + disp.1 * disp.1).sqrt();
        let ratio = (length - 0.0) / length;
        (offset.0 + ratio * disp.0, offset.1 + ratio * disp.1)
    };
    let end = shorten(clip(src, tgt), src);
    let start = shorten(clip(tgt, src), tgt);
    let mid = (
        (start.0 + end.0 + start.0 + end.0) / 4.0,
        (start.1 + end.1 + start.1 + end.1) / 4.0,
    );
    [start, mid, end]
}

/// `setupViewPortForSVG`: the drawing's `getBBox` grown by the padding.
fn view_box(nodes: &[MindmapBox], edges: &[MindmapEdge], padding: f64) -> (f64, f64, f64, f64) {
    let mut b = Bounds::default();
    for n in nodes {
        let (x, y) = (f32r(n.center.0), f32r(n.center.1));
        b.add(f32r(x + n.bbox.0), f32r(y + n.bbox.1));
        b.add(f32r(x + n.bbox.0 + n.bbox.2), f32r(y + n.bbox.1 + n.bbox.3));
    }
    for e in edges {
        // The path through the (collinear) points, as its `d` rounds them.
        for p in [e.points[0], e.points[2]] {
            let r = |v: f64| f32r((v * 1000.0).round() / 1000.0);
            b.add(r(p.0), r(p.1));
        }
    }
    if !b.x0.is_finite() {
        return (-padding, -padding, 2.0 * padding, 2.0 * padding);
    }
    let (w, h) = (f32r(b.x1 - b.x0), f32r(b.y1 - b.y0));
    (
        b.x0 - padding,
        b.y0 - padding,
        w + padding * 2.0,
        h + padding * 2.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_only_markup_entities_once() {
        assert_eq!(
            unescape_markup("a &amp;amp; &lt;b&gt; &quot; &copy; &amp"),
            "a &amp; <b> &quot; &copy; &amp"
        );
        assert_eq!(unescape_markup("&amp;lt;"), "&lt;");
    }

    #[test]
    fn edge_points_sit_on_the_default_nodes() {
        let [s, m, e] = edge_points((0.0, 0.0), (100.0, 0.0));
        assert_eq!(s, (15.0, 0.0));
        assert_eq!(e, (85.0, 0.0));
        assert_eq!(m, (50.0, 0.0));
    }
}
