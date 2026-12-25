//! Block diagram SVG rendering.
//!
//! Writes [`crate::layout::block`]'s shapes the way mermaid's block renderer
//! builds them with the old `dagre-wrapper` helpers: the point, circle and
//! cross markers, then one `<g class="block">` holding every block's node
//! group (shape, then label), then each edge's path and label.

use std::fmt::Write;

use super::state::{is_css_ident, is_inert_decl};
use super::{background_attr, escape, ID};
use crate::ir::Theme;
use crate::layout::block::{BlockShape, EdgePath, Label, LaidOutBlock, ShapeEl};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's block stylesheet per theme, as the oracle emits it (for the
/// root id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/block/default.css"),
        Theme::Base => include_str!("../../resources/block/base.css"),
        Theme::Forest => include_str!("../../resources/block/forest.css"),
        Theme::Dark => include_str!("../../resources/block/dark.css"),
        Theme::Neutral => include_str!("../../resources/block/neutral.css"),
    }
}

/// `insertMarkers(svg, ['point', 'circle', 'cross'], 'block', id)`.
fn markers(s: &mut String) {
    let _ = write!(
        s,
        r#"<marker id="{id}_block-pointEnd" class="marker block" viewBox="0 0 10 10" refX="6" refY="5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker><marker id="{id}_block-pointStart" class="marker block" viewBox="0 0 10 10" refX="4.5" refY="5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 0 5 L 10 10 L 10 0 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker><marker id="{id}_block-circleEnd" class="marker block" viewBox="0 0 10 10" refX="11" refY="5" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker><marker id="{id}_block-circleStart" class="marker block" viewBox="0 0 10 10" refX="-1" refY="5" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker><marker id="{id}_block-crossEnd" class="marker cross block" viewBox="0 0 11 11" refX="12" refY="5.2" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><path d="M 1,1 l 9,9 M 10,1 l -9,9" class="arrowMarkerPath" style="stroke-width: 2; stroke-dasharray: 1, 0;"/></marker><marker id="{id}_block-crossStart" class="marker cross block" viewBox="0 0 11 11" refX="-1" refY="5.2" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><path d="M 1,1 l 9,9 M 10,1 l -9,9" class="arrowMarkerPath" style="stroke-width: 2; stroke-dasharray: 1, 0;"/></marker>"#,
        id = ID
    );
}

/// Render a laid-out block diagram.
pub fn to_svg(b: &LaidOutBlock, background: &Background) -> String {
    let mut s = String::new();
    let (vx, vy, vw, vh) = b.view_box;
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{id}" width="{w}" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{h}" viewBox="{vx} {vy} {vw} {vh}" "#,
            r#"role="graphics-document document" aria-roledescription="block"{bg}>"#,
        ),
        id = ID,
        w = js_num(b.width),
        h = js_num(b.height),
        vx = js_num(vx),
        vy = js_num(vy),
        vw = js_num(vw),
        vh = js_num(vh),
        bg = background_attr(background),
    );
    s.push_str("<style>");
    s.push_str(stylesheet(b.theme));
    class_defs(&mut s, b);
    s.push_str("</style><g/>");
    markers(&mut s);
    s.push_str(r#"<g class="block">"#);
    for n in &b.nodes {
        node(&mut s, n);
    }
    for e in &b.edges {
        edge(&mut s, e);
    }
    s.push_str("</g></svg>");
    s
}

/// `createCssStyles`: each `classDef` as `!important` rules on the shape
/// elements, and its text declarations on `tspan`s.
fn class_defs(s: &mut String, b: &LaidOutBlock) {
    for c in &b.class_defs {
        // Diagram text must not escape its rule (or the `<style>` element).
        if !is_css_ident(&c.id) {
            continue;
        }
        let styles: Vec<&String> = c.styles.iter().filter(|d| is_inert_decl(d)).collect();
        if !styles.is_empty() {
            let decls: String = styles.iter().map(|d| format!("{d}!important;")).collect();
            for el in ["rect", "polygon", "ellipse", "circle", "path"] {
                let _ = write!(s, "#{ID} .{} {el}{{{decls}}}", c.id);
            }
        }
        let text: Vec<&String> = c.text_styles.iter().filter(|d| is_inert_decl(d)).collect();
        if !text.is_empty() {
            let decls: String = text
                .iter()
                .map(|d| format!("{}!important;", d.replacen("color", "fill", 1)))
                .collect();
            let _ = write!(s, "#{ID} .{} tspan{{{decls}}}", c.id);
        }
    }
}

fn node(s: &mut String, n: &BlockShape) {
    let _ = write!(
        s,
        r#"<g class="node default {}" id="{ID}-{}""#,
        escape(&n.class),
        escape(&n.id)
    );
    if let Some(ry) = n.label_offset_y {
        let _ = write!(s, r#" label-offset-y="{}""#, js_num(ry));
    }
    let _ = write!(
        s,
        r#" transform="translate({}, {})">"#,
        js_num(n.x),
        js_num(n.y)
    );
    match &n.shape {
        ShapeEl::Rect {
            class,
            style,
            rx,
            ry,
            x,
            y,
            width,
            height,
        } => {
            s.push_str("<rect");
            if let Some(c) = class {
                let _ = write!(s, r#" class="{c}""#);
            }
            let _ = write!(
                s,
                r#" style="{}" rx="{}" ry="{}" x="{}" y="{}" width="{}" height="{}"/>"#,
                escape(style),
                js_num(*rx),
                js_num(*ry),
                js_num(*x),
                js_num(*y),
                js_num(*width),
                js_num(*height),
            );
        }
        ShapeEl::Polygon {
            points,
            tx,
            ty,
            style,
        } => {
            let pts: Vec<String> = points
                .iter()
                .map(|(x, y)| format!("{},{}", js_num(*x), js_num(*y)))
                .collect();
            let _ = write!(
                s,
                r#"<polygon points="{}" class="label-container" transform="translate({},{})" style="{}"/>"#,
                pts.join(" "),
                js_num(*tx),
                js_num(*ty),
                escape(style),
            );
        }
        ShapeEl::Circle {
            style,
            r,
            width,
            height,
        } => {
            let _ = write!(
                s,
                r#"<circle style="{}" rx="0" ry="0" r="{}" width="{}" height="{}"/>"#,
                escape(style),
                js_num(*r),
                js_num(*width),
                js_num(*height),
            );
        }
        ShapeEl::DoubleCircle {
            class,
            style,
            outer,
            inner,
        } => {
            let _ = write!(s, r#"<g class="{}">"#, escape(class));
            for (r, w, h) in [outer, inner] {
                let _ = write!(
                    s,
                    r#"<circle style="{}" rx="0" ry="0" r="{}" width="{}" height="{}"/>"#,
                    escape(style),
                    js_num(*r),
                    js_num(*w),
                    js_num(*h),
                );
            }
            s.push_str("</g>");
        }
        ShapeEl::Path { style, d, tx, ty } => {
            let _ = write!(
                s,
                r#"<path style="{}" d="{}" transform="translate({},{})"/>"#,
                escape(style),
                d,
                js_num(*tx),
                js_num(*ty),
            );
        }
    }
    // `createText` on a node: the label's `color:` becomes the text's fill.
    let text_style = n.label_style.replace("color:", "fill:");
    let _ = write!(
        s,
        concat!(
            r#"<g class="label" style="{}" transform="translate(0, {})"><rect/><g>"#,
            r#"<rect class="background" style="stroke: none"/><text y="-10.1" style="{}">"#,
        ),
        escape(&n.label_style),
        js_num(-n.label.height / 2.0),
        escape(&text_style),
    );
    rows(s, &n.label, "");
    s.push_str("</text></g></g></g>");
}

/// The `text-outer-tspan` rows of a label, one `text-inner-tspan` per word.
fn rows(s: &mut String, l: &Label, extra: &str) {
    for (i, words) in l.rows.iter().enumerate() {
        let _ = write!(
            s,
            r#"<tspan class="text-outer-tspan row" x="0" y="{}em" dy="1.1em"{extra}"#,
            js_num(i as f64 * 1.1 - 0.1),
        );
        if words.is_empty() {
            s.push_str("/>");
            continue;
        }
        s.push('>');
        for (j, w) in words.iter().enumerate() {
            if j > 0 {
                s.push(' ');
            }
            let _ = write!(
                s,
                r#"<tspan font-style="normal" class="text-inner-tspan" font-weight="normal">{}</tspan>"#,
                escape(w),
            );
        }
        s.push_str("</tspan>");
    }
}

fn edge(s: &mut String, e: &EdgePath) {
    let thickness = if e.thick { "thick" } else { "normal" };
    let pattern = if e.dotted { "dotted" } else { "solid" };
    let _ = write!(
        s,
        concat!(
            r#"<path d="{d}" id="{id}-{eid}" class=" edge-thickness-{t} edge-pattern-{p} "#,
            r#"edge-thickness-{t} edge-pattern-{p} flowchart-link LS-a1 LE-b1""#,
        ),
        d = e.d,
        id = ID,
        eid = escape(&e.id),
        t = thickness,
        p = pattern,
    );
    if let Some(m) = e.marker_start {
        let _ = write!(s, r#" marker-start="url(#{ID}_block-{m}Start)""#);
    }
    if let Some(m) = e.marker_end {
        let _ = write!(s, r#" marker-end="url(#{ID}_block-{m}End)""#);
    }
    s.push_str("/>");
    let Some(l) = &e.label else {
        return;
    };
    let lb = &l.label;
    // `computeLabelTransform` centres the text's box on the edge midpoint.
    let _ = write!(
        s,
        concat!(
            r#"<g class="edgeLabel" transform="translate({}, {})">"#,
            r#"<g class="label" transform="translate({}, {})"><text y="-10.1" text-anchor="middle">"#,
        ),
        js_num(l.x),
        js_num(l.y),
        js_num(-(lb.x + lb.width / 2.0)),
        js_num(-(lb.y + lb.height / 2.0)),
    );
    rows(s, lb, r#" text-anchor="middle""#);
    // The background group `createText` left behind when the text moved.
    s.push_str(r#"</text></g></g><g><rect class="background" style="stroke: none"/></g>"#);
}
