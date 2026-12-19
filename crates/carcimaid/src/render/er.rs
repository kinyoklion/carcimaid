//! Entity relationship diagram SVG rendering.
//!
//! mermaid draws ER diagrams through its dagre-wrapper DOM (`g.root` >
//! clusters / edgePaths / edgeLabels / nodes) with the ER cardinality
//! markers; entities are `erBox` shapes: a plain rect for an entity without
//! attributes, otherwise rough.js rects for the box and its row stripes, the
//! name and attribute labels, and hairline divider polygons.

use std::fmt::Write;

use super::{emit_drawable, escape, round, ID};
use crate::ir::{Palette, Theme};
use crate::layout::er::{
    label_point, label_shift, table_positions, EntityBox, EntityShape, Label, LaidOutEr, Table,
    WordType,
};
use crate::layout::{PlacedEdge, PlacedNode};
use crate::Background;

/// The title's baseline (`-titleTopMargin`).
const TITLE_Y: f64 = -25.0;
/// The title's font size (the ER stylesheet has no `.erDiagramTitleText`
/// rule, so it is the root's 16px).
const TITLE_FONT_SIZE: f64 = 16.0;
/// Ascent of 16px text as Chromium's `getBBox` reports it.
const TITLE_ASCENT: f64 = 15.0;
/// The viewBox padding around the content.
const VIEW_MARGIN: f64 = 8.0;

/// mermaid's ER stylesheet per theme, as the oracle emits it (for the root
/// id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/er/default.css"),
        Theme::Base => include_str!("../../resources/er/base.css"),
        Theme::Forest => include_str!("../../resources/er/forest.css"),
        Theme::Dark => include_str!("../../resources/er/dark.css"),
        Theme::Neutral => include_str!("../../resources/er/neutral.css"),
    }
}

/// The theme's attribute row fills (`rowOdd`, `rowEven`).
fn row_fills(theme: Theme) -> (&'static str, &'static str) {
    match theme {
        Theme::Default => ("hsl(240, 100%, 100%)", "hsl(240, 100%, 97.2745098039%)"),
        Theme::Base => (
            "hsl(40.5882352941, 100%, 100%)",
            "hsl(40.5882352941, 100%, 98.3333333333%)",
        ),
        Theme::Forest => (
            "hsl(78.1578947368, 58.4615384615%, 100%)",
            "hsl(78.1578947368, 58.4615384615%, 94.5098039216%)",
        ),
        Theme::Dark => (
            "hsl(180, 1.5873015873%, 17.3529411765%)",
            "hsl(180, 1.5873015873%, 2.3529411765%)",
        ),
        Theme::Neutral => ("hsl(0, 0%, 100%)", "#f4f4f4"),
    }
}

/// The cardinality markers, as mermaid's `markers.js` appends them.
const MARKERS: &str = concat!(
    r#"<defs><marker id="SVGID_er-onlyOneStart" class="marker onlyOne er" refX="0" refY="9" markerWidth="18" markerHeight="18" orient="auto"><path d="M9,0 L9,18 M15,0 L15,18"/></marker></defs>"#,
    r#"<defs><marker id="SVGID_er-onlyOneEnd" class="marker onlyOne er" refX="18" refY="9" markerWidth="18" markerHeight="18" orient="auto"><path d="M3,0 L3,18 M9,0 L9,18"/></marker></defs>"#,
    r#"<defs><marker id="SVGID_er-zeroOrOneStart" class="marker zeroOrOne er" refX="0" refY="9" markerWidth="30" markerHeight="18" orient="auto"><circle fill="white" cx="21" cy="9" r="6"/><path d="M9,0 L9,18"/></marker></defs>"#,
    r#"<defs><marker id="SVGID_er-zeroOrOneEnd" class="marker zeroOrOne er" refX="30" refY="9" markerWidth="30" markerHeight="18" orient="auto"><circle fill="white" cx="9" cy="9" r="6"/><path d="M21,0 L21,18"/></marker></defs>"#,
    r#"<defs><marker id="SVGID_er-oneOrMoreStart" class="marker oneOrMore er" refX="18" refY="18" markerWidth="45" markerHeight="36" orient="auto"><path d="M0,18 Q 18,0 36,18 Q 18,36 0,18 M42,9 L42,27"/></marker></defs>"#,
    r#"<defs><marker id="SVGID_er-oneOrMoreEnd" class="marker oneOrMore er" refX="27" refY="18" markerWidth="45" markerHeight="36" orient="auto"><path d="M3,9 L3,27 M9,18 Q27,0 45,18 Q27,36 9,18"/></marker></defs>"#,
    r#"<defs><marker id="SVGID_er-zeroOrMoreStart" class="marker zeroOrMore er" refX="18" refY="18" markerWidth="57" markerHeight="36" orient="auto"><circle fill="white" cx="48" cy="18" r="6"/><path d="M0,18 Q18,0 36,18 Q18,36 0,18"/></marker></defs>"#,
    r#"<defs><marker id="SVGID_er-zeroOrMoreEnd" class="marker zeroOrMore er" refX="39" refY="18" markerWidth="57" markerHeight="36" orient="auto"><circle fill="white" cx="9" cy="18" r="6"/><path d="M21,18 Q39,0 57,18 Q39,36 21,18"/></marker></defs>"#,
);

/// Render a laid-out ER diagram.
pub fn to_svg(le: &LaidOutEr, background: &Background) -> String {
    let chart = &le.chart;
    let mut s = String::new();
    let (ox, oy) = (chart.origin_x, chart.origin_y);
    let center_x = ox + chart.width / 2.0;
    let bottom = oy + chart.height;
    let (vx, vy, vw, vh) = match &chart.title {
        Some(t) => {
            let tw = crate::text::measure_width(t, TITLE_FONT_SIZE);
            let left = ox.min(center_x - tw / 2.0 - VIEW_MARGIN);
            let right = (ox + chart.width).max(center_x + tw / 2.0 + VIEW_MARGIN);
            let top = oy.min(TITLE_Y - TITLE_ASCENT - VIEW_MARGIN);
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
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" class="erDiagram" "#,
            r#"height="{vh}" viewBox="{vx} {vy} {vw} {vh}" role="graphics-document document" "#,
            r#"aria-roledescription="er"{aria}{bg}>"#,
        ),
        id = ID,
        vw = round(vw),
        vx = round(vx),
        vh = round(vh),
        vy = round(vy),
        aria = aria,
        bg = super::background_attr(background),
    );
    if let Some(t) = &chart.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &chart.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    let _ = write!(
        s,
        "<style>{}</style>",
        stylesheet(chart.theme).replace("my-svg", ID)
    );
    s.push_str("<g>");
    s.push_str(&MARKERS.replace("SVGID", ID));
    s.push_str(r#"<g class="root"><g class="clusters"/><g class="edgePaths">"#);
    for e in &chart.edges {
        edge_path(&mut s, le, e);
    }
    s.push_str(r#"</g><g class="edgeLabels">"#);
    for e in &chart.edges {
        edge_label(&mut s, le, e);
    }
    s.push_str(r#"</g><g class="nodes">"#);
    let pal = chart.theme.palette();
    for n in &chart.nodes {
        match le.boxes.get(&n.id) {
            Some(b) => entity(&mut s, le, n, b, &pal),
            None => loop_point(&mut s, n),
        }
    }
    s.push_str("</g></g></g>");
    // The drop shadows are white on the dark theme.
    let flood = if chart.theme == Theme::Dark {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let _ = write!(
        s,
        concat!(
            r#"<defs><filter id="{id}-drop-shadow" height="130%" width="130%">"#,
            r#"<feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"/>"#,
            r#"</filter></defs>"#,
            r#"<defs><filter id="{id}-drop-shadow-small" height="150%" width="150%">"#,
            r#"<feDropShadow dx="2" dy="2" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"/>"#,
            r#"</filter></defs>"#,
        ),
        id = ID,
        flood = flood,
    );
    if let Some((stop0, stop1)) = pal.gradient_stops {
        let _ = write!(
            s,
            concat!(
                r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" "#,
                r#"x1="0%" y1="0%" x2="100%" y2="0%">"#,
                r#"<stop offset="0%" stop-color="{s0}" stop-opacity="1"/>"#,
                r#"<stop offset="100%" stop-color="{s1}" stop-opacity="1"/></linearGradient>"#,
            ),
            id = ID,
            s0 = stop0,
            s1 = stop1,
        );
    }
    if let Some(t) = &chart.title {
        let _ = write!(
            s,
            r#"<text text-anchor="middle" x="{}" y="{TITLE_Y}" class="erDiagramTitleText">{}</text>"#,
            round(center_x),
            escape(t),
        );
    }
    s.push_str("</svg>");
    s
}

fn edge_path(s: &mut String, le: &LaidOutEr, e: &PlacedEdge) {
    let er = &le.edges[e.index];
    let d = super::curve_basis(&le.routes[e.index]);
    let eid = escape(&er.id);
    let pattern = if er.dashed { "dashed" } else { "solid" };
    let mut markers = String::new();
    if let Some(m) = er.marker_start {
        let _ = write!(markers, r#" marker-start="url(#{ID}_er-{m}Start)""#);
    }
    if let Some(m) = er.marker_end {
        let _ = write!(markers, r#" marker-end="url(#{ID}_er-{m}End)""#);
    }
    let _ = write!(
        s,
        concat!(
            r#"<path d="{d}" id="{id}-{eid}" class=" edge-thickness-normal edge-pattern-{pattern} relationshipLine" "#,
            r#"style="undefined;;;undefined" data-edge="true" data-et="edge" data-id="{eid}" "#,
            r#"data-look="classic"{markers}/>"#,
        ),
        d = d,
        id = ID,
        eid = eid,
        pattern = pattern,
        markers = markers,
    );
}

fn edge_label(s: &mut String, le: &LaidOutEr, e: &PlacedEdge) {
    let er = &le.edges[e.index];
    let eid = escape(&er.id);
    let Some(l) = &er.label else {
        // An empty label: its text alone, and the background group
        // `createText` left behind in the labels group.
        let _ = write!(
            s,
            concat!(
                r#"<g class="edgeLabel"><g class="label" data-id="{eid}" transform="translate(0, 0)">"#,
                r#"<text y="-10.1" text-anchor="middle"><tspan class="text-outer-tspan row" x="0" "#,
                r#"y="-0.1em" dy="1.1em" text-anchor="middle"/></text></g></g>"#,
                r#"<g><rect class="background" style="stroke: none"/></g>"#,
            ),
            eid = eid
        );
        return;
    };
    let route = &le.routes[e.index];
    let (lx, ly) = label_point(e, route);
    let (tx, ty) = label_shift(l);
    let (bx, by) = if l.width == 0.0 {
        (-2.0, -2.0)
    } else {
        (l.left - 2.0, -1.0)
    };
    let _ = write!(
        s,
        concat!(
            r#"<g class="edgeLabel" transform="translate({lx}, {ly})">"#,
            r#"<g class="label" data-id="{eid}" transform="translate({tx}, {ty})"><g>"#,
            r#"<rect class="background" style="" x="{bx}" y="{by}" width="{bw}" height="{bh}"/>"#,
        ),
        lx = round(lx),
        ly = round(ly),
        eid = eid,
        tx = round(tx),
        ty = round(ty),
        bx = round(bx),
        by = round(by),
        bw = round(l.width + 4.0),
        bh = round(l.height + 4.0),
    );
    text(s, l, true, "", "");
    s.push_str("</g></g></g>");
}

/// A self-loop waypoint (mermaid's `labelRect`).
fn loop_point(s: &mut String, n: &PlacedNode) {
    let _ = write!(
        s,
        concat!(
            r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})">"#,
            r#"<rect width="0.1" height="0.1"/><g class="label" style="" transform="translate(0, 0)">"#,
            r#"<rect/><g><rect class="background" style="stroke: none"/><text y="-10.1" style="">"#,
            r#"<tspan class="text-outer-tspan row" x="0" y="-0.1em" dy="1.1em"/></text></g></g></g>"#,
        ),
        escape(&n.id),
        round(n.cx),
        round(n.cy),
    );
}

fn entity(s: &mut String, le: &LaidOutEr, n: &PlacedNode, b: &EntityBox, pal: &Palette) {
    let e = &le.diagram.entities[b.entity];
    let classes = escape(&e.css_classes);
    let dom_id = format!("{ID}-{}", escape(&e.id));
    let text_style = text_style(&b.label_style);
    match &b.shape {
        EntityShape::Plain {
            label,
            width,
            height,
        } => {
            let _ = write!(
                s,
                concat!(
                    r#"<g class="node {classes} " id="{dom_id}" data-look="classic" transform="translate({cx}, {cy})">"#,
                    r#"<rect class="basic label-container" style="{ns}" x="{x}" y="{y}" width="{w}" height="{h}"/>"#,
                    r#"<g class="label" style="{ls}" transform="translate(0, {ly})"><rect/><g>"#,
                    r#"<rect class="background" style="stroke: none"/>"#,
                ),
                classes = classes,
                dom_id = dom_id,
                cx = round(n.cx),
                cy = round(n.cy),
                ns = escape(&b.node_style),
                x = round(-width / 2.0),
                y = round(-height / 2.0),
                w = round(*width),
                h = round(*height),
                ls = escape(&b.label_style),
                ly = round(-label.height / 2.0),
            );
            let tr = format!(
                r#" transform="translate({}, 0)""#,
                round(-label.width / 2.0)
            );
            text(s, label, false, &text_style, &tr);
            s.push_str("</g></g></g>");
        }
        EntityShape::Table(t) => {
            let _ = write!(
                s,
                r#"<g class="node {classes} " id="{dom_id}" data-look="classic" transform="translate({}, {})">"#,
                round(n.cx),
                round(n.cy),
            );
            table(s, le, t, b, pal, &text_style);
            s.push_str("</g>");
        }
    }
}

/// The text style `createText` gives node labels: the label style with
/// `color` as `fill` (and no fill / stroke declarations).
fn text_style(label_style: &str) -> String {
    label_style
        .split(';')
        .filter(|d| {
            let k = d.split(':').next().unwrap_or("").trim();
            !matches!(k, "fill" | "stroke" | "stroke-width")
        })
        .collect::<Vec<_>>()
        .join(";")
        .replace("color:", "fill:")
}

fn table(s: &mut String, le: &LaidOutEr, t: &Table, b: &EntityBox, pal: &Palette, ts: &str) {
    let e = &le.diagram.entities[b.entity];
    let css = escape(&e.css_styles.concat());
    let (w, h) = (t.width, t.height);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let gen = roughr::Generator::new();
    let mut o = super::rough_options(0.0, pal);
    o.fill_style = "solid".into();
    // The node's declarations override the paths' own (`stroke` ones on
    // every path, all of them on even rows).
    let strokes: String = b
        .node_style
        .split(';')
        .filter(|d| d.contains("stroke"))
        .collect::<Vec<_>>()
        .join("; ");
    let path_style = if b.node_style.is_empty() {
        String::new()
    } else {
        format!(r#" style="{}""#, escape(&strokes))
    };
    let even_style = if b.node_style.is_empty() {
        String::new()
    } else {
        format!(r#" style="{}""#, escape(&b.node_style))
    };

    let outer = gen.rectangle(x, y, w, h, &o);
    let _ = write!(s, r#"<g class="outer-path" style="{css}">"#);
    emit_drawable(
        s,
        &outer,
        false,
        &path_style,
        Some(pal.node_bkg),
        pal.node_border,
        "1.3",
        "0 0",
    );
    s.push_str("</g>");
    let (odd, even) = row_fills(le.chart.theme);
    for (i, (ry, rh, _)) in t.rows.iter().enumerate() {
        let is_even = (i + 1) % 2 == 0 && *ry != 0.0;
        let fill = if is_even { even } else { odd };
        let mut ro = o.clone();
        ro.fill = Some(fill.to_string());
        let rect = gen.rectangle(x, tidy(t.name_height + y + ry), w, *rh, &ro);
        let _ = write!(
            s,
            r#"<g style="{css}" class="row-rect-{}">"#,
            if is_even { "even" } else { "odd" }
        );
        let st = if is_even { &even_style } else { &path_style };
        emit_drawable(
            s,
            &rect,
            false,
            st,
            Some(fill),
            pal.node_border,
            "1.3",
            "0 0",
        );
        s.push_str("</g>");
    }

    let (name_at, cells_at) = table_positions(t);
    cell(s, "name", &t.name, name_at, &b.label_style, ts);
    for ((_, _, cells), at) in t.rows.iter().zip(&cells_at) {
        for (k, class) in [
            "attribute-type",
            "attribute-name",
            "attribute-keys",
            "attribute-comment",
        ]
        .iter()
        .enumerate()
        {
            cell(s, class, &cells[k], at[k], &b.label_style, ts);
        }
    }

    // Dividers: under the name, between the columns, and under the name
    // again (the attribute row lines start from the first row only).
    let thickness = 0.0001;
    let ny = tidy(t.name_height + y);
    let mut divider = |pts: [(f64, f64); 4]| {
        let poly = gen.polygon(&pts.map(|(a, b)| [a, b]), &o);
        s.push_str(r#"<g class="divider">"#);
        emit_drawable(
            s,
            &poly,
            true,
            &path_style,
            Some(pal.node_bkg),
            pal.node_border,
            "1.3",
            "0 0",
        );
        s.push_str("</g>");
    };
    let horizontal = |yc: f64| {
        [
            (x, yc - thickness / 2.0),
            (x, yc + thickness / 2.0),
            (w + x, yc + thickness / 2.0),
            (w + x, yc - thickness / 2.0),
        ]
    };
    let vertical = |xc: f64| {
        [
            (xc - thickness / 2.0, ny),
            (xc + thickness / 2.0, ny),
            (xc + thickness / 2.0, h + y),
            (xc - thickness / 2.0, h + y),
        ]
    };
    let [c0, c1, c2, _] = t.columns;
    divider(horizontal(ny));
    divider(vertical(c0 + x));
    if t.keys_present {
        divider(vertical(c0 + c1 + x));
    }
    if t.comment_present {
        divider(vertical(c0 + c1 + c2 + x));
    }
    divider(horizontal(ny));
}

/// `v` with float residue around zero removed (`-1.4e-14` would print in
/// exponent form).
fn tidy(v: f64) -> f64 {
    if v.abs() < 1e-9 {
        0.0
    } else {
        v
    }
}

/// One `addText` label of a table.
fn cell(s: &mut String, class: &str, l: &Label, at: (f64, f64), ls: &str, ts: &str) {
    let _ = write!(
        s,
        concat!(
            r#"<g class="label {}" transform="translate({}, {})" style="{}">"#,
            r#"<g><rect class="background" style="stroke: none"/></g>"#,
        ),
        class,
        round(at.0),
        round(at.1),
        escape(ls),
    );
    text(s, l, false, ts, "");
    s.push_str("</g>");
}

/// A label's `<text>`: one `tspan.row` per line holding a `tspan` per word.
fn text(s: &mut String, l: &Label, anchor: bool, style: &str, extra: &str) {
    let ta = if anchor {
        r#" text-anchor="middle""#
    } else {
        ""
    };
    let _ = write!(
        s,
        r#"<text y="-10.1"{ta} style="{}"{extra}>"#,
        escape(style)
    );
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
        if i == 0 && l.raw_first {
            s.push_str(&escape(&words[0].text));
        } else {
            for (j, w) in words.iter().enumerate() {
                let text = if j == 0 {
                    w.text.clone()
                } else {
                    format!(" {}", w.text)
                };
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
                    escape(&text)
                );
            }
        }
        s.push_str("</tspan>");
    }
    s.push_str("</text>");
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn draws_entities_markers_and_tables() {
        let svg = render_to_svg(
            "---\ntitle: Shop\n---\nerDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER {\n    int id PK\n    string note\n  }\n",
        )
        .unwrap();
        assert!(svg.contains(r#"class="erDiagram""#));
        assert!(svg.contains(r#"aria-roledescription="er""#));
        assert!(svg.contains(r#"marker-start="url(#my-svg_er-onlyOneStart)""#));
        assert!(svg.contains(r#"marker-end="url(#my-svg_er-zeroOrMoreEnd)""#));
        assert!(svg.contains(r#"id="my-svg-entity-CUSTOMER-0""#));
        assert!(svg.contains(r#"class="row-rect-odd""#));
        assert!(svg.contains(r#"class="row-rect-even""#));
        assert!(svg.contains(r#"class="erDiagramTitleText">Shop</text>"#));
        // An entity without attributes is a plain rect at least 100px wide.
        assert!(svg.contains(r#"<rect class="basic label-container" style="" x="-65.219""#));
    }

    #[test]
    fn self_relationships_go_through_two_waypoints() {
        let svg = render_to_svg("erDiagram\n  A ||..o{ A : refers\n").unwrap();
        for part in ["cyclic-special-1", "cyclic-special-mid", "cyclic-special-2"] {
            assert!(svg.contains(&format!(r#"data-id="entity-A-0-{part}""#)));
        }
        assert!(svg.contains(r#"id="entity-A-0---entity-A-0---1""#));
        assert!(svg.contains("edge-pattern-dashed"));
    }

    #[test]
    fn dark_theme_shadows_are_white() {
        let svg = render_to_svg("---\nconfig:\n  theme: dark\n---\nerDiagram\n  A\n").unwrap();
        assert!(svg.contains(r##"flood-color="#FFFFFF""##));
        assert!(svg.contains(r#"<linearGradient id="my-svg-gradient""#));
    }

    #[test]
    fn a_second_self_relationship_replaces_the_first() {
        let svg =
            render_to_svg("erDiagram\n  A ||--o{ A : parent\n  A }|..|{ A : sibling\n").unwrap();
        // One loop of three edges, drawn with the last relationship.
        assert_eq!(
            svg.matches(r#"id="my-svg-entity-A-0-cyclic-special-mid""#)
                .count(),
            1
        );
        assert_eq!(svg.matches(r#"relationshipLine""#).count(), 3);
        assert!(svg.contains("oneOrMoreStart"));
        assert!(svg.contains(">sibling<"));
        assert!(!svg.contains(">parent<"));
    }
}
