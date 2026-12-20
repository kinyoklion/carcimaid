//! Quadrant chart SVG rendering.
//!
//! [`crate::layout::quadrant`] places everything; this writes it out the way
//! `quadrantRenderer.ts` does: a `g.main` holding the quadrants, the border
//! lines, the data points, the axis labels and the title, each in its own
//! group (present even when empty).

use std::fmt::Write;

use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::quadrant::{LaidOutQuadrant, QuadrantText};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's quadrant chart stylesheet per theme, as the oracle emits it (for
/// the root id `my-svg`). Quadrant charts style everything with attributes,
/// so this is only the stylesheet every diagram carries, the same as the
/// xychart's.
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/xychart/default.css"),
        Theme::Base => include_str!("../../resources/xychart/base.css"),
        Theme::Forest => include_str!("../../resources/xychart/forest.css"),
        Theme::Dark => include_str!("../../resources/xychart/dark.css"),
        Theme::Neutral => include_str!("../../resources/xychart/neutral.css"),
    }
}

/// Text content as the CLI writes it out: d3 sets it, mermaid's
/// `decodeEntities` turns the `#name;` placeholders into character
/// references, and the browser reads those back as the characters they name.
fn shown(s: &str) -> String {
    let escape_text = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let with_refs = crate::parser::state::decode_placeholders(&escape_text(s));
    escape_text(&crate::text::decode_html_entities(&with_refs))
}

fn text(s: &mut String, t: &QuadrantText) {
    let _ = write!(
        s,
        concat!(
            r#"<text x="0" y="0" fill="{}" font-size="{}" dominant-baseline="{}" "#,
            r#"text-anchor="{}" transform="translate({}, {}) rotate({})""#,
        ),
        escape(&t.fill),
        js_num(t.font_size),
        t.baseline,
        t.anchor,
        js_num(t.x),
        js_num(t.y),
        js_num(t.rotation),
    );
    if t.text.is_empty() {
        s.push_str("/>");
    } else {
        let _ = write!(s, ">{}</text>", shown(&t.text));
    }
}

/// Render a laid-out quadrant chart.
pub fn to_svg(q: &LaidOutQuadrant, background: &Background) -> String {
    let mut s = String::new();
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    let mut aria = String::new();
    if q.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if q.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let (w, h) = (js_num(q.width), js_num(q.height));
    if q.use_max_width {
        let style = if bg.is_empty() {
            format!("max-width: {w}px;")
        } else {
            format!("max-width: {w}px; {bg}")
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" style="{style}" "#,
                r#"viewBox="0 0 {w} {h}" role="graphics-document document" "#,
                r#"aria-roledescription="quadrantChart"{aria}>"#,
            ),
            ID = ID,
            style = escape(&style),
            w = w,
            h = h,
            aria = aria,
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
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{h}" "#,
                r#"viewBox="0 0 {w} {h}" role="graphics-document document" "#,
                r#"aria-roledescription="quadrantChart"{aria}{style}>"#,
            ),
            ID = ID,
            w = w,
            h = h,
            aria = aria,
            style = style,
        );
    }
    if let Some(t) = &q.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &q.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    s.push_str("<style>");
    s.push_str(stylesheet(q.theme));
    s.push_str(r#"</style><g/><g class="main"><g class="quadrants">"#);
    for b in &q.quadrants {
        let _ = write!(
            s,
            r#"<g class="quadrant"><rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
            js_num(b.x),
            js_num(b.y),
            js_num(b.width),
            js_num(b.height),
            escape(&b.fill),
        );
        text(&mut s, &b.text);
        s.push_str("</g>");
    }
    s.push_str(r#"</g><g class="border">"#);
    for l in &q.borders {
        let _ = write!(
            s,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" style="stroke: {}; stroke-width: {};"/>"#,
            js_num(l.x1),
            js_num(l.y1),
            js_num(l.x2),
            js_num(l.y2),
            escape(&l.stroke),
            js_num(l.stroke_width),
        );
    }
    s.push_str("</g>");
    if q.points.is_empty() {
        s.push_str(r#"<g class="data-points"/>"#);
    } else {
        s.push_str(r#"<g class="data-points">"#);
        for p in &q.points {
            let _ = write!(
                s,
                concat!(
                    r#"<g class="data-point"><circle cx="{}" cy="{}" r="{}" fill="{}" "#,
                    r#"stroke="{}" stroke-width="{}"/>"#,
                ),
                js_num(p.x),
                js_num(p.y),
                js_num(p.radius),
                escape(&p.fill),
                escape(&p.stroke),
                escape(&p.stroke_width),
            );
            text(&mut s, &p.text);
            s.push_str("</g>");
        }
        s.push_str("</g>");
    }
    if q.axis_labels.is_empty() {
        s.push_str(r#"<g class="labels"/>"#);
    } else {
        s.push_str(r#"<g class="labels">"#);
        for t in &q.axis_labels {
            s.push_str(r#"<g class="label">"#);
            text(&mut s, t);
            s.push_str("</g>");
        }
        s.push_str("</g>");
    }
    match &q.title {
        Some(t) => {
            s.push_str(r#"<g class="title">"#);
            text(&mut s, t);
            s.push_str("</g>");
        }
        None => s.push_str(r#"<g class="title"/>"#),
    }
    s.push_str("</g></svg>");
    s
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn renders_a_chart() {
        let svg = render_to_svg(
            "quadrantChart\n  title T\n  x-axis Low --> High\n  quadrant-1 One\n  A: [0.5, 0.5]\n",
        )
        .unwrap();
        assert!(svg.contains(r#"aria-roledescription="quadrantChart""#));
        assert!(svg.contains(r#"viewBox="0 0 500 500""#));
        assert!(svg.contains(
            r##"<g class="quadrant"><rect x="250" y="45" width="245" height="212" fill="#ECECFF"/>"##
        ));
        assert!(svg.contains(r#"<circle cx="250" cy="257" r="5" fill="hsl(240, 100%, NaN%)""#));
        assert!(svg.ends_with(r#"translate(250, 10) rotate(0)">T</text></g></g></svg>"#));
    }
}
