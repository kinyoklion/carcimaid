//! Mindmap SVG rendering.
//!
//! [`crate::layout::mindmap`] measures, shapes and places every node; this
//! writes them out as mermaid's unified renderer does with the cose-bilkent
//! layout: the arrowhead markers, the (empty) `subgraphs`, the edge paths,
//! the empty edge labels, then the nodes, and after them the theme's drop
//! shadow (and gradient) definitions.

use std::fmt::Write;

use super::{curve_basis, escape, neo, ID};
use crate::ir::Look;
use crate::layout::er::{Label, WordType};
use crate::layout::mindmap::{LaidOutMindmap, MindmapBox, ShapeGeom};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's own rules for this diagram type (see [`crate::theme`]).
const STYLE: &str = include_str!("../../resources/style/mindmap.css");

/// The unified renderer's arrowhead markers for a `mindmap` diagram.
const MARKERS: &str = concat!(
    r#"<marker id="my-svg_mindmap-pointEnd" class="marker mindmap" viewBox="0 0 10 10" refX="5" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="8" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="my-svg_mindmap-pointStart" class="marker mindmap" viewBox="0 0 10 10" refX="4.5" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="8" orient="auto"><path d="M 0 5 L 10 10 L 10 0 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="my-svg_mindmap-pointEnd-margin" class="marker mindmap" viewBox="0 0 11.5 14" refX="11.5" refY="7" markerUnits="userSpaceOnUse" markerWidth="10.5" markerHeight="14" orient="auto"><path d="M 0 0 L 11.5 7 L 0 14 z" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="my-svg_mindmap-pointStart-margin" class="marker mindmap" viewBox="0 0 11.5 14" refX="1" refY="7" markerUnits="userSpaceOnUse" markerWidth="11.5" markerHeight="14" orient="auto"><polygon points="0,7 11.5,14 11.5,0" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"/></marker>"#,
);

/// Text content, escaped (the layout has already decoded its entities).
pub(super) fn text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Render a laid-out mindmap.
pub fn to_svg(m: &LaidOutMindmap, background: &Background) -> String {
    let mut s = String::new();
    let look = neo::flat_name(m.theme_vars.look());
    if m.nodes.is_empty() {
        // mermaid stops before drawing anything, or sizing the svg.
        let style = match background {
            Background::Default => r#" style="background-color: white;""#.to_string(),
            Background::Transparent => String::new(),
            Background::Color(c) => format!(r#" style="background-color: {};""#, escape(c)),
        };
        return format!(
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" role="graphics-document document" "#,
                r#"aria-roledescription="mindmap"{style}><style>{css}</style><g/></svg>"#,
            ),
            ID = ID,
            style = style,
            css = m.theme_vars.stylesheet(STYLE),
        );
    }
    let (vx, vy, vw, vh) = m.view_box;
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {};", escape(c)),
    };
    let view_box = format!(
        "{} {} {} {}",
        js_num(vx),
        js_num(vy),
        js_num(vw),
        js_num(vh)
    );
    if m.use_max_width {
        let style = if bg.is_empty() {
            format!("max-width: {}px;", css_number(vw))
        } else {
            format!("max-width: {}px; {bg}", css_number(vw))
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" class="mindmapDiagram" "#,
                r#"style="{style}" viewBox="{vb}" role="graphics-document document" "#,
                r#"aria-roledescription="mindmap">"#,
            ),
            ID = ID,
            style = escape(&style),
            vb = view_box,
        );
    } else {
        let style = if bg.is_empty() {
            String::new()
        } else {
            format!(r#" style="{}""#, escape(&bg))
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="{w}" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" class="mindmapDiagram" "#,
                r#"height="{h}" viewBox="{vb}" role="graphics-document document" "#,
                r#"aria-roledescription="mindmap"{style}>"#,
            ),
            ID = ID,
            w = js_num(vw),
            h = js_num(vh),
            vb = view_box,
            style = style,
        );
    }
    s.push_str("<style>");
    s.push_str(&m.theme_vars.stylesheet(STYLE));
    s.push_str("</style><g>");
    s.push_str(MARKERS);
    s.push_str(r#"<g class="subgraphs"/>"#);

    if m.edges.is_empty() {
        s.push_str(r#"<g class="edgePaths"/><g class="edgeLabels"/>"#);
    } else {
        s.push_str(r#"<g class="edgePaths">"#);
        for e in &m.edges {
            let (p, c) = (m.nodes[e.parent].index, m.nodes[e.child].index);
            let section = e
                .section
                .map(|s| format!(" section-edge-{s}"))
                .unwrap_or_default();
            let d = curve_basis(&e.points);
            let points: Vec<String> = e
                .points
                .iter()
                .map(|(x, y)| format!(r#"{{"x":{},"y":{}}}"#, js_num(*x), js_num(*y)))
                .collect();
            let _ = write!(
                s,
                concat!(
                    r#"<path d="{d}" id="{ID}-edge_{p}_{c}" class=" edge-thickness-normal "#,
                    r#"edge-pattern-solid edge{section} edge-depth-{depth}" "#,
                    r#"style="{dashes}undefined;;;undefined" data-edge="true" data-et="edge" "#,
                    r#"data-id="edge_{p}_{c}" data-points="{pts}" data-look="{look}"/>"#,
                ),
                dashes = if m.theme_vars.look() == Look::Neo {
                    neo::dash_style(&d, false, (0.0, 0.0))
                } else {
                    String::new()
                },
                look = look,
                d = d,
                ID = ID,
                p = p,
                c = c,
                section = section,
                depth = e.depth,
                pts = base64(format!("[{}]", points.join(",")).as_bytes()),
            );
        }
        s.push_str(r#"</g><g class="edgeLabels">"#);
        for e in &m.edges {
            // An empty label. mermaid follows it with a `g` holding only a
            // dimensionless background rect, which draws nothing and is left
            // out (as for flowcharts).
            let _ = write!(
                s,
                concat!(
                    r#"<g class="edgeLabel"><g class="label" data-id="edge_{p}_{c}" "#,
                    r#"transform="translate(0, 0)"><text y="-10.1" text-anchor="middle">"#,
                    r#"<tspan class="text-outer-tspan row" x="0" y="-0.1em" dy="1.1em" "#,
                    r#"text-anchor="middle"/></text></g></g>"#,
                ),
                p = m.nodes[e.parent].index,
                c = m.nodes[e.child].index,
            );
        }
        s.push_str("</g>");
    }

    s.push_str(r#"<g class="nodes">"#);
    for (b, classes) in m.nodes.iter().zip(&m.classes) {
        node(&mut s, b, classes, look);
    }
    s.push_str("</g></g>");
    super::push_theme_defs(&mut s, &m.theme_vars);
    if m.theme_vars.gradient().is_some() {
        s.push_str("<defs>");
        super::push_gradient(&mut s, &m.theme_vars);
        s.push_str("</defs>");
    }
    s.push_str("</svg>");
    s
}

fn node(s: &mut String, b: &MindmapBox, classes: &str, look: &str) {
    let i = b.index;
    let _ = write!(
        s,
        r#"<g class="node mindmap-node {classes} " id="{ID}-node_{i}" data-look="{look}" transform="translate({x}, {y})">"#,
        classes = escape(classes),
        ID = ID,
        i = i,
        x = js_num(b.center.0),
        y = js_num(b.center.1),
    );
    match &b.geom {
        ShapeGeom::Default { w, h, tab } => {
            let rd = 5.0;
            // The `neo` look rounds only the top corners.
            let d = if *tab {
                format!(
                "\n    M{} {}\n    v{}\n    q0,-{rd} {rd},-{rd}\n    h{}\n    q{rd},0 {rd},{rd}\n    v{}\n    H{}\n    Z\n  ",
                js_num(-w / 2.0),
                js_num(h / 2.0 - rd),
                js_num(-h + 2.0 * rd),
                js_num(w - 2.0 * rd),
                js_num(h - rd),
                js_num(-w / 2.0),
                rd = rd,
                )
            } else {
                format!(
                "\n    M{} {}\n    v{}\n    q0,-{rd} {rd},-{rd}\n    h{}\n    q{rd},0 {rd},{rd}\n    v{}\n    q0,{rd} {},{rd}\n    h{}\n    q{},0 {},{}\n    Z\n  ",
                js_num(-w / 2.0),
                js_num(h / 2.0 - rd),
                js_num(-h + 2.0 * rd),
                js_num(w - 2.0 * rd),
                js_num(h - 2.0 * rd),
                js_num(-rd),
                js_num(-(w - 2.0 * rd)),
                js_num(-rd),
                js_num(-rd),
                js_num(-rd),
                rd = rd,
                )
            };
            let _ = write!(
                s,
                r#"<path id="{ID}-node_{i}" class="node-bkg node-{ty}" style="" d="{d}"/>"#,
                ty = 0,
                d = escape(&d).replace('\n', "&#10;"),
            );
            let _ = write!(
                s,
                r#"<line class="node-line-" x1="{}" y1="{}" x2="{}" y2="{}"/>"#,
                js_num(-w / 2.0),
                js_num(h / 2.0),
                js_num(w / 2.0),
                js_num(h / 2.0),
            );
            label(s, b);
        }
        ShapeGeom::Rect { w, h, rx } => {
            let r = if *rx > 0.0 {
                format!(r#" rx="{0}" ry="{0}""#, js_num(*rx))
            } else {
                String::new()
            };
            let _ = write!(
                s,
                r#"<rect class="basic label-container" style=""{r} x="{}" y="{}" width="{}" height="{}"/>"#,
                js_num(-w / 2.0),
                js_num(-h / 2.0),
                js_num(*w),
                js_num(*h),
            );
            label(s, b);
        }
        ShapeGeom::Circle { r } => {
            let _ = write!(
                s,
                r#"<circle class="basic label-container" style="" r="{}" cx="0" cy="0"/>"#,
                js_num(*r),
            );
            label(s, b);
        }
        ShapeGeom::Path { d, at } => {
            let _ = write!(
                s,
                r#"<path class="basic label-container" style="" d="{}" transform="translate({}, {})"/>"#,
                escape(d).replace('\n', "&#10;"),
                js_num(at.0),
                js_num(at.1),
            );
            label(s, b);
        }
        ShapeGeom::Polygon { points, at } => {
            let pts: Vec<String> = points
                .iter()
                .map(|(x, y)| format!("{},{}", js_num(*x), js_num(*y)))
                .collect();
            let _ = write!(
                s,
                r#"<polygon points="{}" class="label-container" transform="translate({},{})"/>"#,
                pts.join(" "),
                js_num(at.0),
                js_num(at.1),
            );
            label(s, b);
        }
    }
    s.push_str("</g>");
}

/// The node's `g.label`: `createText`'s text, behind which a node with an
/// icon gets a background rect two pixels larger all round. (The bare
/// `<rect/>` and the dimensionless background mermaid also adds draw
/// nothing and are left out.)
fn label(s: &mut String, b: &MindmapBox) {
    let _ = write!(
        s,
        r#"<g class="label" style="" transform="translate({}, {})">"#,
        js_num(b.label_at.0),
        js_num(b.label_at.1),
    );
    if b.background {
        let (x, y, w, h) = b.label_box;
        let _ = write!(
            s,
            r#"<g style=""><rect class="background" style="stroke: none" x="{}" y="{}" width="{}" height="{}"/>"#,
            js_num(x),
            js_num(y),
            js_num(w),
            js_num(h),
        );
        text_rows(s, &b.label, "");
    } else {
        s.push_str("<g>");
        text_rows(s, &b.label, r#" style="""#);
    }
    s.push_str("</g></g>");
}

/// `createFormattedText`'s `<text>`: a `tspan.row` per line, a `tspan` per
/// word.
pub(super) fn text_rows(s: &mut String, l: &Label, style: &str) {
    let _ = write!(s, r#"<text y="-10.1"{style}>"#);
    for (i, words) in l.lines.iter().enumerate() {
        let _ = write!(
            s,
            r#"<tspan class="text-outer-tspan row" x="0" y="{}em" dy="1.1em""#,
            // JS `lineIndex * 1.1 - 0.1`, printed in full.
            i as f64 * 1.1 - 0.1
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
                r#"<tspan font-style="{}" class="text-inner-tspan" font-weight="{}">{}</tspan>"#,
                if w.ty == WordType::Em {
                    "italic"
                } else {
                    "normal"
                },
                if w.ty == WordType::Strong {
                    "bold"
                } else {
                    "normal"
                },
                text(&w.text)
            );
        }
        s.push_str("</tspan>");
    }
    s.push_str("</text>");
}

/// A number as Chromium's CSS serialization writes it: at most six
/// significant digits, a tie rounded to the even one, without trailing zeros.
pub(crate) fn css_number(v: f64) -> String {
    if !v.is_finite() || v == 0.0 || (v.abs() >= 1e-4 && v.abs() < 1e6) && v == v.round() {
        return js_num(v);
    }
    // JavaScript's `toPrecision` rounds ties up.
    let v = format!("{v:.5e}").parse().unwrap_or(v);
    let p = crate::numfmt::to_precision(v, 6);
    if p.contains('e') || !p.contains('.') {
        return p;
    }
    p.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Standard base64 (`btoa` of the JSON, which is ASCII).
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_numbers_round_ties_to_even() {
        assert_eq!(css_number(80.15625), "80.1562");
        assert_eq!(css_number(159.5625), "159.562");
        assert_eq!(css_number(80.09375), "80.0938");
        assert_eq!(css_number(99.96875), "99.9688");
        assert_eq!(css_number(57.5), "57.5");
        assert_eq!(css_number(1234567.0), "1.23457e+6");
    }

    #[test]
    fn odd_inputs_render_or_fail_cleanly() {
        for src in [
            "mindmap\n",
            "mindmap\n  only\n",
            "mindmap\n  root\n    \"\"\n    \"`*`\"\n    y(( ))\n",
            "mindmap\n  r<&>\"\n    a::icon(x)\n    ::icon(fa fa-x)\n    :::c1 c2\n",
        ] {
            let svg = crate::render_to_svg(src).unwrap();
            assert!(svg.ends_with("</svg>"), "{src:?}");
            assert!(!svg.contains("NaN"), "{src:?}: {svg}");
        }
        // Empty delimiters, as in mermaid, and two roots.
        for src in [
            "mindmap\n  r\n    x[]\n",
            "mindmap\n  r\n    a))((\n",
            "mindmap\n  r\n    c{{}}\n",
            "mindmap\n a\nb\n",
        ] {
            assert!(crate::render_to_svg(src).is_err(), "{src:?}");
        }
    }

    #[test]
    fn base64_matches_btoa() {
        assert_eq!(base64(b"[{\"x\":1}]"), "W3sieCI6MX1d");
        assert_eq!(base64(b"ab"), "YWI=");
    }

    #[test]
    fn renders_a_small_mindmap() {
        let svg = crate::render_to_svg("mindmap\nroot((R))\n  a[A]\n  b)B(\n  c))C((\n  d{{D}}\n")
            .unwrap();
        assert!(svg.contains(r#"aria-roledescription="mindmap""#));
        assert_eq!(svg.matches(r#"class="edgeLabel""#).count(), 4);
        assert!(svg.contains("<circle"));
        assert!(svg.contains("<polygon points="));
    }
}
