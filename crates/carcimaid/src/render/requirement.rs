//! Requirement diagram SVG rendering.
//!
//! mermaid draws requirement diagrams through its dagre-wrapper DOM
//! (`g.root` > clusters / edgePaths / edgeLabels / nodes) with the two
//! requirement markers; each box is a `requirementBox`: a rough.js rect (at
//! roughness 0), the stacked labels and a rough.js divider line.

use std::fmt::Write;

use super::{emit_drawable, escape, neo, ID};
use crate::ir::Look;
use crate::layout::er::{Label, WordType};
use crate::layout::requirement::{edge_label_rect, edge_label_shift, LaidOutRequirement, ReqBox};
use crate::layout::xychart::js_num;
use crate::layout::{LaidOutFlowchart, PlacedEdge, PlacedNode};
use crate::Background;

/// The title's baseline (`-titleTopMargin`).
const TITLE_Y: f64 = -25.0;
/// The viewBox padding around the content.
const VIEW_MARGIN: f64 = 8.0;

/// mermaid's own rules for this diagram type (see [`crate::theme`]).
const STYLE: &str = include_str!("../../resources/style/requirement.css");

/// The `requirement_contains` and `requirement_arrow` markers, as
/// `markers.js` appends them.
const MARKERS: &str = concat!(
    r#"<defs><marker id="SVGID_requirement-requirement_containsStart" refX="0" refY="10" markerWidth="20" markerHeight="20" orient="auto">"#,
    r#"<g><circle cx="10" cy="10" r="9" fill="none"/><line x1="1" x2="19" y1="10" y2="10"/><line y1="1" y2="19" x1="10" x2="10"/></g></marker></defs>"#,
    r#"<defs><marker id="SVGID_requirement-requirement_arrowEnd" refX="20" refY="10" markerWidth="20" markerHeight="20" orient="auto">"#,
    r#"<path d="M0,0&#10;      L20,10&#10;      M20,10&#10;      L0,20"/></marker></defs>"#,
);

/// The markers. The `neo` look sizes them without regard to the line's width,
/// and draws them in the theme's.
fn markers(chart: &LaidOutFlowchart) -> String {
    let classic = MARKERS.replace("SVGID", ID);
    if chart.look != Look::Neo {
        return classic;
    }
    let width = escape(chart.theme_vars.get("strokeWidth"));
    let fixed = classic.replace(
        r#"orient="auto""#,
        r#"orient="auto" markerUnits="userSpaceOnUse""#,
    );
    let (contains, arrow) = fixed.split_at(fixed.rfind("<defs>").unwrap_or(0));
    let contains = contains.replace("/>", &format!(r#" stroke-width="{width}"/>"#));
    let arrow = arrow
        .replace(
            r#"="userSpaceOnUse""#,
            &format!(r#"="userSpaceOnUse" stroke-width="{width}" viewBox="0 0 25 20""#),
        )
        .replace("/>", r#" stroke-linejoin="miter"/>"#);
    contains + &arrow
}

/// Render a laid-out requirement diagram.
pub fn to_svg(lr: &LaidOutRequirement, background: &Background) -> String {
    let chart = &lr.chart;
    let mut s = String::new();
    let (ox, oy) = (chart.origin_x, chart.origin_y);
    let center_x = ox + chart.width / 2.0;
    let bottom = oy + chart.height;
    let (vx, vy, vw, vh) = match &chart.title {
        Some(t) => {
            // The stylesheet has no rule for the title.
            let font = chart.theme_vars.font();
            let tw = font.width(t);
            let left = ox.min(center_x - tw / 2.0 - VIEW_MARGIN);
            let right = (ox + chart.width).max(center_x + tw / 2.0 + VIEW_MARGIN);
            let top = oy.min(TITLE_Y - font.ascent_descent().0 - VIEW_MARGIN);
            (left, top, right - left, bottom - top)
        }
        None => (ox, oy, chart.width, chart.height),
    };
    let mut aria = String::new();
    if chart.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if chart.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{id}" width="{vw}" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" class="requirementDiagram" "#,
            r#"height="{vh}" viewBox="{vx} {vy} {vw} {vh}" role="graphics-document document" "#,
            r#"aria-roledescription="requirement"{aria}{bg}>"#,
        ),
        id = ID,
        vw = js_num(vw),
        vx = js_num(vx),
        vh = js_num(vh),
        vy = js_num(vy),
        aria = aria,
        bg = super::background_attr(background),
    );
    if let Some(t) = &chart.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &chart.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    let _ = write!(s, "<style>{}</style>", chart.theme_vars.stylesheet(STYLE));
    s.push_str("<g>");
    s.push_str(&markers(chart));
    s.push_str(r#"<g class="root"><g class="clusters"/>"#);
    if chart.edges.is_empty() {
        s.push_str(r#"<g class="edgePaths"/><g class="edgeLabels"/>"#);
    } else {
        s.push_str(r#"<g class="edgePaths">"#);
        for e in &chart.edges {
            edge_path(&mut s, lr, e);
        }
        s.push_str(r#"</g><g class="edgeLabels">"#);
        for e in &chart.edges {
            edge_label(&mut s, lr, e);
        }
        s.push_str("</g>");
    }
    s.push_str(r#"<g class="nodes">"#);
    let pal = chart.theme_vars.palette();
    for (n, b) in chart.nodes.iter().zip(&lr.boxes) {
        node(&mut s, n, b, &pal, chart);
    }
    s.push_str("</g></g></g>");
    super::push_theme_defs(&mut s, &chart.theme_vars);
    if let Some(t) = &chart.title {
        let _ = write!(
            s,
            r#"<text text-anchor="middle" x="{}" y="{TITLE_Y}" class="requirementDiagramTitleText">{}</text>"#,
            js_num(center_x),
            escape(t),
        );
    }
    s.push_str("</svg>");
    s
}

fn edge_path(s: &mut String, lr: &LaidOutRequirement, e: &PlacedEdge) {
    let re = &lr.edges[e.index];
    let d = super::curve_basis(&lr.routes[e.index]);
    let eid = escape(&re.id);
    let (pattern, style, marker) = if re.contains {
        (
            "solid",
            "fill:none;;;;fill:none;",
            format!(r#" marker-start="url(#{ID}_requirement-requirement_containsStart)""#),
        )
    } else {
        (
            "dashed",
            "fill:none;stroke-dasharray: 10,7;;;fill:none;stroke-dasharray: 10,7",
            format!(r#" marker-end="url(#{ID}_requirement-requirement_arrowEnd)""#),
        )
    };
    let look = lr.chart.look;
    let dashes = if look == Look::Neo {
        neo::dash_style(&d, !re.contains, (0.0, 0.0))
    } else {
        String::new()
    };
    let _ = write!(
        s,
        concat!(
            r#"<path d="{d}" id="{id}-{eid}" class=" edge-thickness-normal edge-pattern-{pattern} relationshipLine" "#,
            r#"style="{dashes}{style}" data-edge="true" data-et="edge" data-id="{eid}" "#,
            r#"data-look="{look}"{marker}/>"#,
        ),
        d = d,
        id = ID,
        eid = eid,
        pattern = pattern,
        dashes = dashes,
        look = neo::flat_name(look),
        style = style,
        marker = marker,
    );
}

fn edge_label(s: &mut String, lr: &LaidOutRequirement, e: &PlacedEdge) {
    let re = &lr.edges[e.index];
    let l = &re.label;
    let route = &lr.routes[e.index];
    let font = lr.chart.theme_vars.font().into();
    let (lx, ly) = crate::layout::requirement::label_point(e, route);
    let (tx, ty) = edge_label_shift(l, font);
    let (bx, by) = edge_label_rect(l, font);
    let _ = write!(
        s,
        concat!(
            r#"<g class="edgeLabel" transform="translate({lx}, {ly})">"#,
            r#"<g class="label" data-id="{eid}" transform="translate({tx}, {ty})"><g>"#,
            r#"<rect class="background" style="" x="{bx}" y="{by}" width="{bw}" height="{bh}"/>"#,
        ),
        lx = js_num(lx),
        ly = js_num(ly),
        eid = escape(&re.id),
        tx = js_num(tx),
        ty = js_num(ty),
        bx = js_num(bx),
        by = js_num(by),
        bw = js_num(l.width + 4.0),
        bh = js_num(l.height + 4.0),
    );
    text(s, l, true, "", "");
    s.push_str("</g></g></g>");
}

/// The text style `createText` gives node labels: no fill or stroke
/// declarations, `color` as `fill`.
fn text_style(style: &str) -> String {
    let mut out = style.to_string();
    for key in ["stroke:", "stroke-width:", "fill:"] {
        out = remove_decls(&out, key);
    }
    out.replace("color:", "fill:")
}

/// `style.replace(/<key>[^;]+;?/g, '')`.
fn remove_decls(style: &str, key: &str) -> String {
    let mut out = String::new();
    let mut rest = style;
    while let Some(i) = rest.find(key) {
        let after = &rest[i + key.len()..];
        let n = after.find(';').unwrap_or(after.len());
        if n == 0 {
            out.push_str(&rest[..i + key.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..i]);
        let skip = if after[n..].starts_with(';') {
            n + 1
        } else {
            n
        };
        rest = &after[skip..];
    }
    out.push_str(rest);
    out
}

fn node(
    s: &mut String,
    n: &PlacedNode,
    b: &ReqBox,
    pal: &crate::ir::Palette,
    chart: &LaidOutFlowchart,
) {
    let _ = write!(
        s,
        r#"<g class="node {} " id="{ID}-{}" data-look="{}"{} transform="translate({}, {})">"#,
        escape(&b.classes),
        escape(&b.name),
        neo::flat_name(chart.look),
        chart.theme_vars.color_id(b.rank),
        js_num(n.cx),
        js_num(n.cy),
    );
    let gen = roughr::Generator::new();
    let mut o = super::rough_options(0.0, pal);
    o.fill_style = "solid".into();
    if let Some(f) = &b.fill {
        o.fill = Some(f.clone());
    }
    if let Some(st) = &b.stroke {
        o.stroke = st.clone();
    }
    let fill = o.fill.clone().unwrap_or_default();
    let stroke = o.stroke.clone();
    let sw = b.stroke_width.clone().unwrap_or_else(|| "1.3".into());
    if let Ok(w) = sw.parse::<f64>() {
        o.stroke_width = w;
    }
    let (w, h) = (b.width, b.height);
    let rect = gen.rectangle(-w / 2.0, -h / 2.0, w, h, &o);
    let _ = write!(
        s,
        r#"<g class="basic label-container outer-path" style="{}">"#,
        escape(&b.node_style)
    );
    // mermaid styles the paths too in the themes that set either of these.
    let vars = &chart.theme_vars;
    let on_paths = vars.is_set("requirementEdgeLabelBackground") || vars.theme().is_colorful();
    let st = match on_paths {
        true => super::style_attr(&b.node_style),
        false => String::new(),
    };
    emit_drawable(s, &rect, false, &st, Some(&fill), &stroke, &sw, "0 0");
    s.push_str("</g>");
    for bl in &b.labels {
        let _ = write!(
            s,
            concat!(
                r#"<g class="label" style="{style}" transform="translate({x}, {y})"><g>"#,
                r#"<rect class="background" style="stroke: none"/>"#,
            ),
            style = escape(&bl.style),
            x = js_num(bl.x),
            y = js_num(bl.y),
        );
        text(s, &bl.label, false, &text_style(&bl.style), &bl.style);
        s.push_str("</g></g>");
    }
    if let Some(ly) = b.divider {
        let (x0, x1) = (-w / 2.0, w / 2.0);
        s.push_str(r#"<g class="divider">"#);
        if chart.look == Look::Neo {
            // Thin rather than flat, so that a gradient can paint it.
            let y1 = ly + 0.001;
            let line = gen.polygon(&[[x0, ly], [x1, ly], [x1, y1], [x0, y1]], &o);
            emit_drawable(s, &line, true, &st, Some(&fill), &stroke, &sw, "0 0");
        } else {
            let line = gen.line(x0, ly, x1, ly, &o);
            emit_drawable(s, &line, false, &st, None, &stroke, &sw, "0 0");
        }
        s.push_str("</g>");
    }
    s.push_str("</g>");
}

/// A label's `<text>`: one `tspan.row` per line holding a `tspan` per word.
/// The words of the first row carry `word_style`, as `addText` sets it.
fn text(s: &mut String, l: &Label, anchor: bool, style: &str, word_style: &str) {
    let ta = if anchor {
        r#" text-anchor="middle""#
    } else {
        ""
    };
    let _ = write!(s, r#"<text y="-10.1"{ta} style="{}">"#, escape(style));
    for (i, words) in l.lines.iter().enumerate() {
        let _ = write!(
            s,
            r#"<tspan class="text-outer-tspan row" x="0" y="{}em" dy="1.1em"{ta}"#,
            // JS `lineIndex * 1.1 - 0.1`, printed in full (`4.300000000000001`).
            i as f64 * 1.1 - 0.1
        );
        if words.is_empty() {
            s.push_str("/>");
            continue;
        }
        s.push('>');
        let ws = if i == 0 && !word_style.is_empty() {
            format!(r#" style="{}""#, escape(word_style))
        } else {
            String::new()
        };
        for (j, w) in words.iter().enumerate() {
            if j > 0 {
                s.push(' ');
            }
            let _ = write!(
                s,
                r#"<tspan font-style="{}" class="text-inner-tspan" font-weight="{}"{ws}>{}</tspan>"#,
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
                escape(&w.text)
            );
        }
        s.push_str("</tspan>");
    }
    s.push_str("</text>");
}

#[cfg(test)]
mod tests {
    use super::remove_decls;
    use crate::render_to_svg;

    #[test]
    fn draws_boxes_markers_and_labels() {
        let svg = render_to_svg(
            "---\ntitle: Reqs\n---\nrequirementDiagram\nrequirement test_req {\nid: 1\ntext: the test text.\nrisk: high\nverifymethod: test\n}\nelement test_entity {\ntype: simulation\n}\ntest_entity - satisfies -> test_req\ntest_req - contains -> test_req\n",
        )
        .unwrap();
        assert!(svg.contains(r#"class="requirementDiagram""#));
        assert!(svg.contains(r#"aria-roledescription="requirement""#));
        assert!(svg.contains(r#"id="my-svg-test_req" data-look="classic""#));
        assert!(svg.contains("&lt;&lt;Requirement&gt;&gt;"));
        assert!(svg.contains("&lt;&lt;satisfies&gt;&gt;"));
        assert!(svg.contains(r#"marker-end="url(#my-svg_requirement-requirement_arrowEnd)""#));
        assert!(
            svg.contains(r#"marker-start="url(#my-svg_requirement-requirement_containsStart)""#)
        );
        assert!(svg.contains(r#"<g class="divider">"#));
        assert!(svg.contains(r#"class="requirementDiagramTitleText">Reqs</text>"#));
    }

    #[test]
    fn styles_reach_shapes_and_text() {
        let svg = render_to_svg(
            "requirementDiagram\nelement a {\ntype: x\n}\nstyle a fill:#f9f,stroke:blue,color:grey\n",
        )
        .unwrap();
        assert!(svg.contains(r#"style="fill:#f9f !important;stroke:blue !important""#));
        assert!(svg.contains(r##"fill="#f9f""##));
        assert!(svg.contains(r#"stroke="blue""#));
        assert!(svg.contains(r#"<text y="-10.1" style="fill:grey !important">"#));
    }

    #[test]
    fn removes_declarations_like_the_regex() {
        assert_eq!(remove_decls("fill:red;color:blue", "fill:"), "color:blue");
        assert_eq!(remove_decls("color:blue;fill:red", "fill:"), "color:blue;");
        assert_eq!(remove_decls("fill:;x:y", "fill:"), "fill:;x:y");
    }
}
