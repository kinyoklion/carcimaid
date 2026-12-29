//! Requirement diagram layout.
//!
//! mermaid draws requirement diagrams through its unified (dagre-wrapper)
//! renderer: requirements and elements are `requirementBox` nodes and
//! relationships are edges labelled `<<kind>>`. This sizes every box the way
//! `requirementBox` does (a stack of markdown labels measured as Chromium's
//! `getBBox` reports them), hands the graph to the shared dagre layout with
//! the 50px spacing the renderer uses, and clips the edge routes to the boxes
//! as `insertEdge` does.

use std::collections::HashMap;

use crate::ir::{Edge, EdgeStyle, Flowchart, Node, NodeShape, RequirementDiagram};
use crate::layout::er::{self, Font, Label, Word, WordType};
use crate::layout::state::intersect_rect;
use crate::layout::LaidOutFlowchart;
use crate::theme::ThemeVariables;

/// `requirementBox`'s padding around its labels, and the gap under the name.
const PADDING: f64 = 20.0;
const GAP: f64 = 20.0;
/// The spacing the renderer falls back to (it reads `config.state`).
const SPACING: f64 = 50.0;

/// One `addText` label of a box, placed.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxLabel {
    pub label: Label,
    /// The `style` of the label group (and of its first row's words).
    pub style: String,
    /// Its final `translate`.
    pub x: f64,
    pub y: f64,
}

/// A requirement or element box.
#[derive(Debug, Clone, PartialEq)]
pub struct ReqBox {
    /// Its place among all the boxes, those replaced included.
    pub rank: usize,
    pub name: String,
    /// `default` and the node's classes, space-separated.
    pub classes: String,
    pub width: f64,
    pub height: f64,
    /// The labels in DOM order: kind, name, then the body.
    pub labels: Vec<BoxLabel>,
    /// The divider's y, when the box has body text above the last line.
    pub divider: Option<f64>,
    /// The node's own declarations (`fill:… !important;…`).
    pub node_style: String,
    /// `fill` and `stroke` for the rough.js shapes.
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: Option<String>,
}

/// A relationship edge.
#[derive(Debug, Clone, PartialEq)]
pub struct ReqEdge {
    pub id: String,
    pub label: Label,
    /// `contains` draws a solid line with the crossed circle at its start;
    /// the others a dashed line with an arrowhead at the end.
    pub contains: bool,
}

/// A laid-out requirement diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutRequirement {
    pub chart: LaidOutFlowchart,
    /// One per chart node, in the same order.
    pub boxes: Vec<ReqBox>,
    pub edges: Vec<ReqEdge>,
    /// Each edge's route, clipped to the boxes.
    pub routes: Vec<Vec<(f64, f64)>>,
}

/// mermaid's `styles2String` over a node's `cssStyles`: later declarations
/// of a property replace earlier ones in place, label properties go to the
/// label style, the rest to the node style.
pub fn styles(css: &[String]) -> (String, String, Vec<(String, String)>) {
    let mut map: Vec<(String, String)> = Vec::new();
    for decl in css {
        let mut parts = decl.split(':');
        let key = parts.next().unwrap_or("").trim().to_string();
        // A declaration without a colon joins back as `key:`.
        let value = parts
            .next()
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = value,
            None => map.push((key, value)),
        }
    }
    let (mut node, mut label) = (Vec::new(), Vec::new());
    for (k, v) in &map {
        let d = format!("{k}:{v} !important");
        if is_label_style(k) {
            label.push(d);
        } else {
            node.push(d);
        }
    }
    (node.join(";"), label.join(";"), map)
}

fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
            | "hyphens"
    )
}

/// The font a label style draws its text in, within `base` (the last `font-size` and
/// `font-weight` win, as in CSS).
fn font_of(style: &str, base: Font) -> Font {
    let mut f = base;
    for decl in style.split(';') {
        let mut kv = decl.splitn(2, ':');
        let key = kv.next().unwrap_or("").trim();
        let v = kv.next().unwrap_or("").replace("!important", "");
        let v = v.trim();
        match key {
            "font-size" => {
                if let Ok(px) = v.trim_end_matches("px").trim().parse::<f64>() {
                    f.size = px;
                }
            }
            "font-weight" => {
                f.bold =
                    matches!(v, "bold" | "bolder") || v.parse::<f64>().is_ok_and(|w| w >= 600.0);
            }
            _ => {}
        }
    }
    f
}

/// A label of plain words (no markdown), as `<<Kind>>` is drawn, wrapped at
/// `width`.
fn plain_label(text: &str, width: f64, font: Font, centered: bool) -> Label {
    let words = text
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| Word {
            text: w.to_string(),
            ty: WordType::Normal,
        })
        .collect();
    let rows = er::fit(words, width, unstyled(font));
    measure(rows, font, centered)
}

/// The font mermaid measures the rows of a label in: its words only get the
/// label's weight once they are wrapped.
fn unstyled(font: Font) -> Font {
    Font {
        bold: false,
        ..font
    }
}

/// A markdown label of user text.
fn text_label(text: &str, font: Font) -> Label {
    let width = er::wrap_width(text, 50.0);
    let rows = er::markdown_lines(text)
        .into_iter()
        .flat_map(|l| er::fit(l, width, unstyled(font)))
        .collect();
    measure(rows, font, false)
}

/// A row's `(left, right, advance)`, as Chromium's `getBBox` reports it:
/// each word is its own `tspan` (every one after the first led by a space),
/// shaped on its own, its advance rounded up to 1/64px; ink reaching past
/// the advance counts as is.
fn row_extent(line: &[Word], font: Font) -> (f64, f64, f64) {
    let (mut lo, mut hi, mut pen) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (i, w) in line.iter().enumerate() {
        let seg = if i == 0 {
            w.text.clone()
        } else {
            format!(" {}", w.text)
        };
        let bold = font.bold || w.ty == WordType::Strong;
        let (l, h, a) = font.face().extent_styled(&seg, bold);
        let a = (a * 64.0).ceil() / 64.0;
        lo = lo.min(pen + l);
        hi = hi.max(pen + h.max(a));
        pen += a;
    }
    (lo, hi, pen)
}

/// Measure rows as `getBBox` reports a `<text>` holding them; `centered`
/// for `text-anchor: middle`.
///
/// The height is the rows' line boxes; a last row whose ink reaches the
/// font's full descender (`_`) grows it by a pixel, except in bold, where
/// the oracle's labels (every name) stay 19px tall.
fn measure(lines: Vec<Vec<Word>>, font: Font, centered: bool) -> Label {
    let blank = lines
        .iter()
        .all(|l| l.iter().all(|w| w.text.trim().is_empty()));
    if blank {
        return Label {
            lines,
            raw_first: false,
            left: 0.0,
            width: 0.0,
            height: 0.0,
        };
    }
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for l in &lines {
        let (a, b, pen) = row_extent(l, font);
        let shift = if centered { pen / 2.0 } else { 0.0 };
        lo = lo.min(a - shift);
        hi = hi.max(b - shift);
    }
    let last: String = lines
        .last()
        .map(|l| {
            l.iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let overflow = font.face().descent_overflow_styled(&last, font.bold);
    let height = font.face().rows_height(lines.len(), overflow);
    Label {
        lines,
        raw_first: false,
        left: lo,
        width: hi - lo,
        height,
    }
}

/// The top of a label's text box below the `<text>` origin: the first
/// baseline sits at 1em, the box starts an ascent above it.
fn text_top(font: Font) -> f64 {
    font.face().box_top()
}

/// What a box shows: requirement or element fields.
enum Body<'a> {
    Requirement {
        kind: &'a str,
        id: &'a str,
        text: &'a str,
        risk: &'a str,
        verify: &'a str,
    },
    Element {
        kind: &'a str,
        doc_ref: &'a str,
    },
}

/// `requirementBox`: the labels stacked from the top, the box around them.
fn req_box(name: &str, classes: &[String], css: &[String], body: Body, base: Font) -> ReqBox {
    let (node_style, label_style, map) = styles(css);
    let get = |k: &str| map.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone());
    let font = font_of(&label_style, base);
    let name_style = format!("{label_style}; font-weight: bold;");
    let name_font = Font {
        bold: true,
        ..font_of(&name_style, base)
    };

    // (label, style, font, offset) for each label drawn.
    let mut placed: Vec<(Label, String, Font, f64)> = Vec::new();
    let mut add = |label: Option<Label>, style: &str, font: Font, offset: f64| -> f64 {
        match label {
            None => 0.0,
            Some(l) => {
                let h = l.height + 6.0;
                placed.push((l, style.to_string(), font, offset));
                h
            }
        }
    };
    let field = |prefix: &str, v: &str| {
        (!v.is_empty()).then(|| text_label(&format!("{prefix}: {v}"), font))
    };

    let kind = match &body {
        Body::Requirement { kind, .. } => format!("<<{kind}>>"),
        Body::Element { .. } => "<<Element>>".to_string(),
    };
    let type_height = add(
        {
            // The room mermaid leaves is measured with the brackets escaped.
            let raw = kind.replace('<', "&lt;").replace('>', "&gt;");
            Some(plain_label(&kind, er::wrap_width(&raw, 50.0), font, false))
        },
        &label_style,
        font,
        0.0,
    );
    let mut acc = type_height;
    let name_label = (!name.is_empty()).then(|| text_label(name, name_font));
    let name_height = add(name_label, &name_style, name_font, acc);
    acc += name_height + GAP;
    match body {
        Body::Requirement {
            id,
            text,
            risk,
            verify,
            ..
        } => {
            acc += add(field("ID", id), &label_style, font, acc);
            acc += add(field("Text", text), &label_style, font, acc);
            acc += add(field("Risk", risk), &label_style, font, acc);
            add(field("Verification", verify), &label_style, font, acc);
        }
        Body::Element { kind, doc_ref } => {
            acc += add(field("Type", kind), &label_style, font, acc);
            add(field("Doc Ref", doc_ref), &label_style, font, acc);
        }
    }

    // The group's bounding box: each label translated by
    // (-width/2, -height/2 + offset), its text box `height - 6` tall.
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (l, _, f, off) in &placed {
        let tx = -l.width / 2.0;
        let ty = -(l.height + 6.0) / 2.0 + off;
        x0 = x0.min(tx + l.left);
        x1 = x1.max(tx + l.left + l.width);
        let top = ty + text_top(*f);
        y0 = y0.min(top);
        y1 = y1.max(top + l.height);
    }
    let width = x1 - x0 + PADDING;
    let height = y1 - y0 + PADDING;
    let x = -width / 2.0;
    let y = -height / 2.0;

    let labels = placed
        .into_iter()
        .enumerate()
        .map(|(i, (label, style, _, off))| {
            let tx = -label.width / 2.0;
            let ty = -(label.height + 6.0) / 2.0 + off;
            let nx = if i < 2 { tx } else { x + PADDING / 2.0 };
            let ny = ty - height / 2.0 + PADDING;
            BoxLabel {
                label,
                style,
                x: nx,
                y: ny,
            }
        })
        .collect();
    let divider =
        (acc > type_height + name_height + GAP).then_some(y + type_height + name_height + GAP);
    ReqBox {
        rank: 0,
        name: name.to_string(),
        classes: classes.join(" "),
        width,
        height,
        labels,
        divider,
        node_style,
        fill: get("fill"),
        stroke: get("stroke"),
        stroke_width: get("stroke-width").map(|w| w.replace("px", "")),
    }
}

/// An edge's `<<kind>>` label, centred (`text-anchor: middle`).
fn edge_label(kind: &str, font: Font) -> Label {
    plain_label(&format!("<<{kind}>>"), 200.0, font, true)
}

/// Where an edge's label sits: dagre's label point when it lies on the drawn
/// curve, else the route's midpoint, which mermaid's `calcLabelPosition`
/// rounds to five decimals.
pub fn label_point(e: &crate::layout::PlacedEdge, route: &[(f64, f64)]) -> (f64, f64) {
    let d = crate::render::curve_basis(route);
    let mid = route[route.len() / 2];
    match e.dagre_label_pos {
        Some(p) if crate::render::class::label_coordinate_in_path(mid, &d) => p,
        _ => {
            let (x, y) = crate::layout::midpoint_by_length(route);
            let r = |v: f64| (v * 1e5).round() / 1e5;
            (r(x), r(y))
        }
    }
}

/// The `translate` that centres an edge label's text on its point.
pub fn edge_label_shift(l: &Label, font: Font) -> (f64, f64) {
    let top = text_top(font);
    (-(l.left + l.width / 2.0), -(top + l.height / 2.0))
}

/// The top-left of an edge label's background rect, relative to its text.
pub fn edge_label_rect(l: &Label, font: Font) -> (f64, f64) {
    (l.left - 2.0, text_top(font) - 2.0)
}

/// Lay out a requirement diagram.
pub fn layout(d: &RequirementDiagram) -> LaidOutRequirement {
    let font: Font = ThemeVariables::new(&d.theming).font().into();
    let mut boxes: Vec<ReqBox> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut seen = 0;
    let mut put = |b: ReqBox| {
        let b = ReqBox { rank: seen, ..b };
        seen += 1;
        match at.get(&b.name) {
            // A second node of the same name replaces the first in place, as
            // graphlib's `setNode` does.
            Some(&i) => boxes[i] = b,
            None => {
                at.insert(b.name.clone(), boxes.len());
                boxes.push(b);
            }
        }
    };
    for r in &d.requirements {
        put(req_box(
            &r.name,
            &r.classes,
            &r.css_styles,
            Body::Requirement {
                kind: &r.kind,
                id: &r.id,
                text: &r.text,
                risk: &r.risk,
                verify: &r.verify_method,
            },
            font,
        ));
    }
    for e in &d.elements {
        put(req_box(
            &e.name,
            &e.classes,
            &e.css_styles,
            Body::Element {
                kind: &e.kind,
                doc_ref: &e.doc_ref,
            },
            font,
        ));
    }

    let nodes: Vec<Node> = boxes
        .iter()
        .map(|b| Node {
            id: b.name.clone(),
            label: String::new(),
            markdown: false,
            shape: NodeShape::Rectangle,
            subgraph: None,
            classes: Vec::new(),
            styles: Vec::new(),
            subgraph_ref: None,
            ..Default::default()
        })
        .collect();
    let sizes: Vec<(f64, f64)> = boxes.iter().map(|b| (b.width, b.height)).collect();

    // Every edge of a pair is named `src-dst-0`, so a later one replaces an
    // earlier one in place (graphlib keys multigraph edges by name).
    let mut edges: Vec<Edge> = Vec::new();
    let mut req_edges: Vec<ReqEdge> = Vec::new();
    for r in &d.relations {
        let (Some(&from), Some(&to)) = (at.get(&r.src), at.get(&r.dst)) else {
            continue;
        };
        let id = format!("{}-{}-0", r.src, r.dst);
        let k = req_edges
            .iter()
            .position(|e| e.id == id)
            .unwrap_or(req_edges.len());
        let edge = Edge {
            from,
            to,
            label: Some(k.to_string()),
            markdown: false,
            style: EdgeStyle::Solid,
            arrow_start: crate::ir::ArrowType::None,
            arrow_end: crate::ir::ArrowType::None,
            link_style: Vec::new(),
            min_len: 1,
            ..Default::default()
        };
        let re = ReqEdge {
            id,
            label: edge_label(&r.kind, font),
            contains: r.kind == "contains",
        };
        if k == req_edges.len() {
            edges.push(edge);
            req_edges.push(re);
        } else {
            edges[k] = edge;
            req_edges[k] = re;
        }
    }

    let chart = Flowchart {
        direction: d.direction,
        theming: d.theming.clone(),
        nodes,
        edges,
        title: d.title.clone(),
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        node_spacing: Some(d.node_spacing.unwrap_or(SPACING)),
        rank_spacing: Some(d.rank_spacing.unwrap_or(SPACING)),
        ..Default::default()
    };
    let label_size = |key: &str, _: bool| {
        key.parse::<usize>()
            .ok()
            .and_then(|i| req_edges.get(i))
            .map(|e| (e.label.width + 4.0, e.label.height + 4.0))
            .unwrap_or((0.0, 0.0))
    };
    let mut laid = super::layout_flowchart_sized(
        &chart,
        &sizes,
        &super::SizedLayout {
            label_size: &label_size,
            extracted_shift: &|_| (0.0, 0.0),
            extracted_size: &|_, w, h| (w, h),
            lead_nodes: 0,
            extracted: None,
            order: None,
            sketched_cluster: None,
        },
    );

    let mut routes = Vec::with_capacity(laid.edges.len());
    for e in &laid.edges {
        let pts = &e.points;
        let mut out = pts.clone();
        if pts.len() >= 3 {
            let inner = &pts[1..pts.len() - 1];
            let a = &laid.nodes[e.from];
            let b = &laid.nodes[e.to];
            out = Vec::with_capacity(inner.len() + 2);
            out.push(intersect_rect((a.cx, a.cy), a.width, a.height, inner[0]));
            out.extend_from_slice(inner);
            out.push(intersect_rect(
                (b.cx, b.cy),
                b.width,
                b.height,
                inner[inner.len() - 1],
            ));
        }
        routes.push(out);
    }

    // The viewBox: the boxes, the routes and the edge labels' rects.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut add = |a: f64, b: f64, c: f64, e: f64| {
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(c);
        y1 = y1.max(e);
    };
    for n in &laid.nodes {
        add(
            n.cx - n.width / 2.0,
            n.cy - n.height / 2.0,
            n.cx + n.width / 2.0,
            n.cy + n.height / 2.0,
        );
    }
    for r in &routes {
        for &(x, y) in r {
            add(x, y, x, y);
        }
    }
    for (e, r) in laid.edges.iter().zip(&routes) {
        let l = &req_edges[e.index].label;
        let (lx, ly) = label_point(e, r);
        let (tx, ty) = edge_label_shift(l, font);
        let (rx, ry) = edge_label_rect(l, font);
        let (bx, by) = (lx + tx + rx, ly + ty + ry);
        add(bx, by, bx + l.width + 4.0, by + l.height + 4.0);
    }
    if x0 <= x1 {
        let m = super::MARGIN;
        laid.origin_x = x0 - m;
        laid.origin_y = y0 - m;
        laid.width = x1 - x0 + 2.0 * m;
        laid.height = y1 - y0 + 2.0 * m;
    }

    LaidOutRequirement {
        chart: laid,
        boxes,
        edges: req_edges,
        routes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram(src: &str) -> RequirementDiagram {
        crate::parser::requirement::parse(src, src).unwrap()
    }

    #[test]
    fn sizes_boxes_like_requirement_box() {
        let d = diagram(
            "requirementDiagram\nrequirement test_req {\nid: 1\ntext: the test text.\nrisk: high\nverifymethod: test\n}\nelement test_entity {\ntype: simulation\n}\n",
        );
        let l = layout(&d);
        // Five 25px rows below the 20px gap, plus padding.
        assert_eq!(l.boxes[0].height, 184.0);
        assert_eq!(l.boxes[0].divider, Some(-22.0));
        assert_eq!(l.boxes[1].height, 109.0);
        assert_eq!(l.boxes[1].divider, Some(15.5));
        let ys: Vec<f64> = l.boxes[0].labels.iter().map(|b| b.y).collect();
        assert_eq!(ys, [-84.5, -59.5, -14.5, 10.5, 35.5, 60.5]);
    }

    #[test]
    fn an_empty_body_has_no_divider() {
        let d = diagram("requirementDiagram\nrequirement a {\n}\nelement b {\ndocref: x\n}\n");
        let l = layout(&d);
        assert_eq!(l.boxes[0].divider, None);
        // Only the last line: mermaid leaves the divider out.
        assert_eq!(l.boxes[1].divider, None);
    }

    #[test]
    fn repeated_pairs_keep_the_last_relationship() {
        let d = diagram(
            "requirementDiagram\nrequirement a {\n}\nrequirement b {\n}\na - traces -> b\na - contains -> b\n",
        );
        let l = layout(&d);
        assert_eq!(l.edges.len(), 1);
        assert!(l.edges[0].contains);
    }
}
