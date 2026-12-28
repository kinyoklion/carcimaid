//! Wardley map SVG rendering.
//!
//! [`crate::layout::wardley`] places everything; this writes it out as
//! mermaid's `wardleyRenderer.ts` appends it. That renderer first empties the
//! `<svg>`, the stylesheet included, so the colours are all on the elements
//! and the text is in the font of whatever is around the map.

use std::fmt::Write;

use super::pie::{open_svg, SvgHead};
use super::radar::shown;
use super::{escape, ID};
use crate::ir::{WardleyFlow, WardleyNodeKind, WardleyStrategy};
use crate::layout::wardley::{Colors, Label, LaidOutWardley, Node, NODE_RADIUS, PADDING, SQUARE};
use crate::layout::xychart::js_num;
use crate::Background;

/// Write a `<text>` with `attrs` after its position.
fn text(s: &mut String, at: &Label, attrs: &str) {
    let _ = write!(
        s,
        r#"<text x="{}" y="{}" {attrs}"#,
        js_num(at.x),
        js_num(at.y)
    );
    content(s, &at.text);
}

/// The rest of a `<text>` element, from the end of its attributes.
fn content(s: &mut String, text: &str) {
    if text.is_empty() {
        s.push_str("/>");
    } else {
        let _ = write!(s, ">{}</text>", shown(text));
    }
}

/// Write a `<line>` from x, y to x, y.
fn line(s: &mut String, class: &str, at: [f64; 4], attrs: &str) {
    if class.is_empty() {
        s.push_str("<line ");
    } else {
        let _ = write!(s, r#"<line class="{class}" "#);
    }
    let [x1, y1, x2, y2] = at.map(js_num);
    let _ = write!(s, r#"x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" {attrs}/>"#);
}

/// Write a `<circle>`.
fn circle(s: &mut String, class: &str, (x, y): (f64, f64), r: f64, attrs: &str) {
    s.push_str("<circle ");
    if !class.is_empty() {
        let _ = write!(s, r#"class="{class}" "#);
    }
    let _ = write!(
        s,
        r#"cx="{}" cy="{}" r="{}" {attrs}/>"#,
        js_num(x),
        js_num(y),
        js_num(r)
    );
}

/// Close a `<g>`, which is one empty tag if there is nothing in it.
fn close(s: &mut String) {
    let empty = s
        .rfind('<')
        .is_some_and(|i| s[i..].starts_with("<g ") && !s.ends_with("/>"));
    if empty {
        s.pop();
        s.push_str("/>");
    } else {
        s.push_str("</g>");
    }
}

/// Render a laid-out Wardley map.
pub fn to_svg(w: &LaidOutWardley, background: &Background) -> String {
    let mut s = String::new();
    open_svg(
        &mut s,
        &SvgHead {
            role: "wardley-beta",
            view_x: 0.0,
            view_y: 0.0,
            width: w.width,
            height: w.height,
            use_max_width: true,
            acc_title: w.acc_title.as_deref(),
            acc_descr: w.acc_descr.as_deref(),
        },
        background,
    );
    let quoted = |c: &String| escape(c);
    let c = &Colors {
        background: quoted(&w.colors.background),
        axis: quoted(&w.colors.axis),
        axis_text: quoted(&w.colors.axis_text),
        component_fill: quoted(&w.colors.component_fill),
        component_stroke: quoted(&w.colors.component_stroke),
        component_label: quoted(&w.colors.component_label),
        link: quoted(&w.colors.link),
        evolution: quoted(&w.colors.evolution),
    };
    let _ = write!(
        s,
        r#"<g class="wardley-map"><rect class="wardley-background" width="{}" height="{}" fill="{}"/>"#,
        js_num(w.width),
        js_num(w.height),
        c.background
    );
    axes(&mut s, w, c);

    if !w.pipelines.is_empty() {
        s.push_str(r#"<g class="wardley-pipelines">"#);
        for p in &w.pipelines {
            let [x, y, width, height] = p.map(js_num);
            let _ = write!(
                s,
                concat!(
                    r#"<rect class="wardley-pipeline-box" x="{x}" y="{y}" width="{width}" "#,
                    r#"height="{height}" fill="none" stroke="{axis}" stroke-width="1.5" "#,
                    r#"rx="4" ry="4"/>"#,
                ),
                x = x,
                y = y,
                width = width,
                height = height,
                axis = c.axis,
            );
        }
        close(&mut s);
        s.push_str(r#"<g class="wardley-pipeline-links">"#);
        let attrs = format!(
            r#"stroke="{}" stroke-width="1" stroke-dasharray="4 4""#,
            c.link
        );
        for at in &w.pipeline_links {
            line(&mut s, "wardley-pipeline-evolution-link", *at, &attrs);
        }
        close(&mut s);
    }

    links(&mut s, w, c);

    s.push_str(r#"<g class="wardley-trends">"#);
    let attrs = format!(
        r#"stroke="{}" stroke-width="1" stroke-dasharray="4 4" marker-end="url(#arrow-{ID})""#,
        c.evolution
    );
    for at in &w.trends {
        line(&mut s, "wardley-trend", *at, &attrs);
    }
    close(&mut s);
    s.push_str(r#"<g class="wardley-nodes">"#);
    for n in &w.nodes {
        node(&mut s, n, c);
    }
    close(&mut s);

    annotations(&mut s, w, c);
    let bold = format!(r#"fill="{}" font-weight="bold""#, c.axis_text);
    if !w.notes.is_empty() {
        s.push_str(r#"<g class="wardley-notes">"#);
        let attrs = format!(r#"text-anchor="start" font-size="11" {bold}"#);
        for n in &w.notes {
            text(&mut s, n, &attrs);
        }
        close(&mut s);
    }
    for (class, arrows, right) in [
        ("wardley-accelerators", &w.accelerators, true),
        ("wardley-deaccelerators", &w.deaccelerators, false),
    ] {
        if arrows.is_empty() {
            continue;
        }
        let _ = write!(s, r#"<g class="{class}">"#);
        for a in arrows {
            let _ = write!(
                s,
                r#"<path d="{}" fill="white" stroke="{}" stroke-width="1"/>"#,
                block_arrow(a.x, a.y, right),
                c.component_stroke
            );
            let label = Label {
                x: a.x + 30.0,
                y: a.y + 15.0 + 15.0,
                text: a.text.clone(),
            };
            let attrs = format!(r#"text-anchor="middle" font-size="10" {bold}"#);
            text(&mut s, &label, &attrs);
        }
        close(&mut s);
    }
    close(&mut s);
    defs(&mut s, c);
    s.push_str("</svg>");
    s
}

/// The title, the axes and the stages.
fn axes(s: &mut String, w: &LaidOutWardley, c: &Colors) {
    let (left, right) = (js_num(PADDING), js_num(w.width - PADDING));
    let (top, bottom) = (js_num(PADDING), js_num(w.height - PADDING));
    if !w.title.is_empty() {
        let _ = write!(
            s,
            concat!(
                r#"<text class="wardley-title" x="{x}" y="{y}" fill="{fill}" font-size="{size}" "#,
                r#"font-weight="bold" text-anchor="middle" dominant-baseline="middle""#,
            ),
            x = js_num(w.width / 2.0),
            y = js_num(PADDING / 2.0),
            fill = c.axis_text,
            size = js_num(12.0 * 1.05),
        );
        content(s, &w.title);
    }
    let axis = &c.axis;
    let _ = write!(
        s,
        concat!(
            r#"<g class="wardley-axes">"#,
            r#"<line x1="{left}" x2="{right}" y1="{bottom}" y2="{bottom}" stroke="{axis}" stroke-width="1"/>"#,
            r#"<line x1="{left}" x2="{left}" y1="{top}" y2="{bottom}" stroke="{axis}" stroke-width="1"/>"#,
        ),
        left = left,
        right = right,
        top = top,
        bottom = bottom,
        axis = axis,
    );
    let attrs = format!(
        r#"fill="{}" font-size="12" font-weight="bold" text-anchor="middle""#,
        c.axis_text
    );
    let _ = write!(
        s,
        r#"<text class="wardley-axis-label wardley-axis-label-x" x="{}" y="{}" {attrs}>Evolution</text>"#,
        js_num(PADDING + (w.width - PADDING * 2.0) / 2.0),
        js_num(w.height - PADDING / 4.0),
    );
    let (x, y) = (
        js_num(PADDING / 3.0),
        js_num(PADDING + (w.height - PADDING * 2.0) / 2.0),
    );
    let _ = write!(
        s,
        concat!(
            r#"<text class="wardley-axis-label wardley-axis-label-y" x="{x}" y="{y}" {attrs} "#,
            r#"transform="rotate(-90 {x} {y})">Visibility</text></g><g class="wardley-stages">"#,
        ),
        x = x,
        y = y,
        attrs = attrs,
    );
    for stage in &w.stages {
        if let Some(x) = stage.line.map(js_num) {
            let _ = write!(
                s,
                concat!(
                    r##"<line x1="{x}" x2="{x}" y1="{top}" y2="{bottom}" stroke="#000" "##,
                    r#"stroke-width="1" stroke-dasharray="5 5" opacity="0.8"/>"#,
                ),
                x = x,
                top = top,
                bottom = bottom,
            );
        }
        let _ = write!(
            s,
            r#"<text class="wardley-stage-label" x="{}" y="{}" fill="{}" font-size="10" text-anchor="middle""#,
            js_num(stage.center),
            js_num(w.height - PADDING / 1.5),
            c.axis_text
        );
        content(s, &stage.name);
    }
    close(s);
}

fn links(s: &mut String, w: &LaidOutWardley, c: &Colors) {
    s.push_str(r#"<g class="wardley-links">"#);
    for l in &w.links {
        let mut attrs = format!(r#"stroke="{}" stroke-width="1""#, c.link);
        let mut class = "wardley-link";
        if l.dashed {
            class = "wardley-link wardley-link--dashed";
            attrs.push_str(r#" stroke-dasharray="6 6""#);
        }
        if matches!(l.flow, Some(WardleyFlow::Forward | WardleyFlow::Both)) {
            let _ = write!(attrs, r#" marker-end="url(#link-arrow-end-{ID})""#);
        }
        if matches!(l.flow, Some(WardleyFlow::Backward | WardleyFlow::Both)) {
            let _ = write!(attrs, r#" marker-start="url(#link-arrow-start-{ID})""#);
        }
        line(s, class, l.line, &attrs);
    }
    for (label, angle) in w.links.iter().filter_map(|l| l.label.as_ref()) {
        let (x, y) = (js_num(label.x), js_num(label.y));
        let _ = write!(
            s,
            concat!(
                r#"<text class="wardley-link-label" x="{x}" y="{y}" fill="{fill}" font-size="10" "#,
                r#"text-anchor="middle" dominant-baseline="middle" transform="rotate({angle} {x} {y})""#,
            ),
            x = x,
            y = y,
            fill = c.axis_text,
            angle = js_num(*angle),
        );
        content(s, &label.text);
    }
    close(s);
}

fn node(s: &mut String, n: &Node, c: &Colors) {
    // `Math.cos(Math.PI / 6)` and `Math.sin(Math.PI / 6)`.
    const COS: f64 = 0.866_025_403_784_438_7;
    const SIN: f64 = 0.499_999_999_999_999_94;
    let kind = match n.kind {
        WardleyNodeKind::Anchor => "anchor",
        WardleyNodeKind::Component => "component",
        WardleyNodeKind::PipelineComponent => "pipeline-component",
    };
    let _ = write!(s, r#"<g class="wardley-node wardley-node--{kind}">"#);
    let (at, stroke) = ((n.x, n.y), &c.component_stroke);
    if let Some(strategy) = n.strategy {
        let (class, fill, stroke) = match strategy {
            WardleyStrategy::Outsource => ("wardley-outsource-overlay", "#666", &**stroke),
            WardleyStrategy::Buy => ("wardley-buy-overlay", "#ccc", &**stroke),
            WardleyStrategy::Build => ("wardley-build-overlay", "#eee", "#000"),
            WardleyStrategy::Market => ("wardley-market-overlay", "white", &**stroke),
        };
        let attrs = format!(r#"fill="{fill}" stroke="{stroke}" stroke-width="1""#);
        circle(s, class, at, NODE_RADIUS * 2.0, &attrs);
    }
    let market = n.strategy == Some(WardleyStrategy::Market);
    let plain = format!(
        r#"fill="{}" stroke="{stroke}" stroke-width="1""#,
        c.component_fill
    );
    if !n.pipeline_parent && !market && n.kind != WardleyNodeKind::Anchor {
        circle(s, "", at, NODE_RADIUS, &plain);
    }
    if market {
        // Three small circles, joined in a triangle.
        let radius = NODE_RADIUS * 1.2;
        let top = (n.x, n.y - radius);
        let left = (n.x - radius * COS, n.y + radius * SIN);
        let right = (n.x + radius * COS, n.y + radius * SIN);
        let attrs = format!(r#"stroke="{stroke}" stroke-width="1""#);
        for (a, b) in [(top, left), (left, right), (right, top)] {
            line(s, "wardley-market-line", [a.0, a.1, b.0, b.1], &attrs);
        }
        let attrs = format!(r#"fill="white" stroke="{stroke}" stroke-width="2""#);
        for dot in [top, left, right] {
            circle(s, "wardley-market-dot", dot, NODE_RADIUS * 0.7, &attrs);
        }
    }
    if n.pipeline_parent {
        let _ = write!(
            s,
            r#"<rect x="{}" y="{}" width="{size}" height="{size}" {plain}/>"#,
            js_num(n.x - SQUARE / 2.0),
            js_num(n.y - SQUARE / 2.0),
            size = js_num(SQUARE),
        );
    }
    if let Some((x, y1, y2)) = n.inertia {
        let attrs = format!(r#"stroke="{stroke}" stroke-width="6""#);
        line(s, "wardley-inertia", [x, y1, x, y2], &attrs);
    }
    let (fill, weight, anchor, baseline) = match n.kind {
        WardleyNodeKind::Anchor => ("#000", "bold", "middle", "middle"),
        _ => (&*c.component_label, "normal", "start", "auto"),
    };
    let attrs = format!(
        concat!(
            r#"class="wardley-node-label" fill="{fill}" font-size="10" font-weight="{weight}" "#,
            r#"text-anchor="{anchor}" dominant-baseline="{baseline}""#,
        ),
        fill = fill,
        weight = weight,
        anchor = anchor,
        baseline = baseline,
    );
    text(s, &n.label, &attrs);
    close(s);
}

/// The numbered circles, and the box with what they stand for.
fn annotations(s: &mut String, w: &LaidOutWardley, c: &Colors) {
    if w.annotations.is_empty() {
        return;
    }
    let (axis, fill) = (&c.axis, &c.axis_text);
    let outlined = format!(r#"fill="white" stroke="{axis}" stroke-width="1.5""#);
    s.push_str(r#"<g class="wardley-annotations">"#);
    for a in &w.annotations {
        s.push_str(r#"<g class="wardley-annotation">"#);
        circle(s, "", (a.x, a.y), 10.0, &outlined);
        let attrs = format!(
            r#"text-anchor="middle" dominant-baseline="central" font-size="10" fill="{fill}" font-weight="bold""#
        );
        text(s, a, &attrs);
        close(s);
    }
    if let Some(list) = &w.annotations_box {
        s.push_str(r#"<g class="wardley-annotations-box">"#);
        if let Some([x, y, width, height]) = list.rect.map(|r| r.map(js_num)) {
            let _ = write!(
                s,
                r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" {outlined} rx="4" ry="4"/>"#
            );
        }
        let attrs = format!(
            r#"font-size="11" fill="{fill}" text-anchor="start" dominant-baseline="middle""#
        );
        for l in &list.lines {
            text(s, l, &attrs);
        }
        close(s);
    }
    close(s);
}

/// The outline of an accelerator's arrow (to the `right`) or of a
/// deaccelerator's, with the line breaks mermaid's has.
fn block_arrow(x: f64, y: f64, right: bool) -> String {
    let (top, bottom) = (y - 15.0, y + 15.0);
    // The shaft's end, where the head starts, and the tip.
    let (end, neck, tip) = if right {
        (x, x + 60.0 - 20.0, x + 60.0)
    } else {
        (x + 60.0, x + 20.0, x)
    };
    let points = [
        (end, top),
        (neck, top),
        (neck, top - 8.0),
        (tip, y),
        (neck, bottom + 8.0),
        (neck, bottom),
        (end, bottom),
    ];
    let mut d = String::new();
    for (i, (x, y)) in points.into_iter().enumerate() {
        let command = if i == 0 { 'M' } else { 'L' };
        let _ = write!(d, "&#10;        {command} {} {}", js_num(x), js_num(y));
    }
    d.push_str("&#10;        Z&#10;      ");
    d
}

/// The arrow heads of trends and links.
fn defs(s: &mut String, c: &Colors) {
    s.push_str("<defs>");
    let forward = "M 0 0 L 10 5 L 0 10 z";
    let backward = "M 10 0 L 0 5 L 10 10 z";
    for (id, x, size, orient, d, fill) in [
        ("arrow", 9, 6, "auto-start-reverse", forward, &c.evolution),
        ("link-arrow-end", 9, 5, "auto", forward, &c.link),
        ("link-arrow-start", 1, 5, "auto", backward, &c.link),
    ] {
        let _ = write!(
            s,
            concat!(
                r#"<marker id="{id}-{ID}" viewBox="0 0 10 10" refX="{x}" refY="5" "#,
                r#"markerWidth="{size}" markerHeight="{size}" orient="{orient}">"#,
                r#"<path d="{d}" fill="{fill}" stroke="none"/></marker>"#,
            ),
            id = id,
            ID = ID,
            x = x,
            size = size,
            orient = orient,
            d = d,
            fill = fill,
        );
    }
    s.push_str("</defs>");
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    /// A whole map against the oracle's, but for the order of the root's
    /// attributes.
    #[test]
    fn writes_what_mermaid_does() {
        let svg = render_to_svg(include_str!("../../resources/wardley/tea.mmd")).unwrap();
        let body = |s: &str| s[s.find('>').unwrap()..].trim_end().to_string();
        assert_eq!(
            body(&svg),
            body(include_str!("../../resources/wardley/tea.svg"))
        );
    }

    #[test]
    fn colours_come_from_the_theme() {
        let render = |config: &str| {
            let body = "wardley-beta\ncomponent A [0.5, 0.5]\n";
            render_to_svg(&format!("---\nconfig:\n{config}---\n{body}")).unwrap()
        };
        let node = |fill: &str, stroke: &str| {
            format!(r#"r="6" fill="{fill}" stroke="{stroke}" stroke-width="1"/>"#)
        };
        let dark = render("  theme: dark\n");
        assert!(dark.contains(&node("#1f2020", "lightgrey")), "{dark}");
        assert!(dark.contains(r##"fill="#ff6b6b" stroke="none""##));
        // A named theme loses its other colours to one of the diagram's own.
        let own = "  themeVariables:\n    wardley:\n      componentFill: 'a\"b'\n";
        let svg = render(&format!("  theme: dark\n{own}"));
        assert!(svg.contains(&node("a&quot;b", "#000")), "{svg}");
        assert!(render(own).contains(&node("a&quot;b", "#333333")));
    }

    #[test]
    fn draws_degenerate_maps() {
        let svg = render_to_svg(concat!(
            "wardley-beta\nsize [0, 0]\ncomponent A [0.5, 0.5]\nA -> A; x\n",
            "annotations [0.5, 0.5]\nannotation 1,[0.5, 0.5] \"t\""
        ))
        .unwrap();
        assert!(svg.contains(r#"transform="rotate(0 NaN NaN)""#), "{svg}");
    }
}
