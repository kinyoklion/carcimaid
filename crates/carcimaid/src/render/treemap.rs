//! Treemap SVG rendering.
//!
//! [`crate::layout::treemap`] places the sections and leaves and settles
//! every label; this writes them out in the order mermaid's `renderer.ts`
//! appends them: the title, then a `g.treemapContainer` holding a
//! `g.treemapSection` per section (breadth first, the hidden root first)
//! and a `g.treemapLeafGroup` per leaf.

use std::fmt::Write;

use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::treemap::LaidOutTreemap;
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's treemap stylesheet per theme, as the oracle emits it (for the
/// root id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/treemap/default.css"),
        Theme::Base => include_str!("../../resources/treemap/base.css"),
        Theme::Forest => include_str!("../../resources/treemap/forest.css"),
        Theme::Dark => include_str!("../../resources/treemap/dark.css"),
        Theme::Neutral => include_str!("../../resources/treemap/neutral.css"),
    }
}

/// Text content as the CLI writes it out. d3 sets the text, mermaid's
/// `decodeEntities` turns the entity placeholders (`#35;` in the source) in
/// the serialized SVG into character references, and the CLI reads the SVG
/// back into the page and serializes it again, so the references come out
/// as the characters they stand for (escaped where XML needs it).
fn text(s: &str) -> String {
    let escape_text = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let with_refs = crate::parser::state::decode_placeholders(&escape_text(s));
    escape_text(&crate::text::decode_html_entities(&with_refs))
}

/// Render a laid-out treemap.
pub fn to_svg(t: &LaidOutTreemap, background: &Background) -> String {
    let mut s = String::new();
    let (vx, vy, vw, vh) = t.view_box;
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {};", escape(c)),
    };
    let mut aria = String::new();
    if t.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if t.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let view_box = format!(
        "{} {} {} {}",
        js_num(vx),
        js_num(vy),
        js_num(vw),
        js_num(vh)
    );
    if t.use_max_width {
        // The CLI sets the background through the style, so Chromium writes
        // the declarations back out, numbers to six significant digits.
        let max_width = css_number(vw);
        let style = if bg.is_empty() {
            format!("max-width: {max_width}px;")
        } else {
            format!("max-width: {max_width}px; {bg}")
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="{vb}" style="{style}" "#,
                r#"class="flowchart" role="graphics-document document" "#,
                r#"aria-roledescription="treemap"{aria}>"#,
            ),
            ID = ID,
            vb = view_box,
            style = style,
            aria = aria,
        );
    } else {
        let style = if bg.is_empty() {
            String::new()
        } else {
            format!(r#" style="{bg}""#)
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="{w}" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="{vb}" height="{h}" "#,
                r#"class="flowchart" role="graphics-document document" "#,
                r#"aria-roledescription="treemap"{aria}{style}>"#,
            ),
            ID = ID,
            w = js_num(vw),
            h = js_num(vh),
            vb = view_box,
            aria = aria,
            style = style,
        );
    }
    if let Some(a) = &t.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, text(a));
    }
    if let Some(d) = &t.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, text(d));
    }
    s.push_str("<style>");
    s.push_str(stylesheet(t.theme));
    for (id, body) in &t.class_css {
        if body.is_empty() || !super::state::is_css_ident(id) {
            continue;
        }
        for el in ["rect", "polygon", "ellipse", "circle", "path"] {
            let _ = write!(s, "#{ID} .{id} {el}{{{body}}}");
        }
    }
    s.push_str("</style><g/>");

    if let Some(title) = &t.title {
        let _ = write!(
            s,
            r#"<text x="{}" y="{}" class="treemapTitle" text-anchor="middle" dominant-baseline="middle">{}</text>"#,
            js_num(t.title_x),
            js_num(t.title_height / 2.0),
            text(title),
        );
    }
    let _ = write!(
        s,
        r#"<g transform="translate(0, {})" class="treemapContainer">"#,
        js_num(t.title_height)
    );
    let empty_or = |content: &str| -> String {
        if content.is_empty() {
            "/>".to_string()
        } else {
            format!(">{}</text>", text(content))
        }
    };
    for (i, sec) in t.sections.iter().enumerate() {
        let w = js_num(sec.width);
        let hidden = if sec.is_root { "display: none;" } else { "" };
        let _ = write!(
            s,
            r#"<g class="treemapSection" transform="translate({},{})">"#,
            js_num(sec.x),
            js_num(sec.y)
        );
        let _ = write!(
            s,
            r#"<rect width="{w}" height="25" class="treemapSectionHeader" fill="none" fill-opacity="0.6" stroke-width="0.6" style="{hidden}"/>"#
        );
        let _ = write!(
            s,
            r#"<clipPath id="clip-section-{ID}-{i}"><rect width="{}" height="25"/></clipPath>"#,
            js_num(js_max0(sec.width - 12.0))
        );
        let _ = write!(
            s,
            r#"<rect width="{w}" height="{}" class="treemapSection section{i}" fill="{}" fill-opacity="0.6" stroke="{}" stroke-width="2" stroke-opacity="0.4" style="{}"/>"#,
            js_num(sec.height),
            escape(&sec.fill),
            escape(&sec.stroke),
            escape(&sec.rect_style),
        );
        let _ = write!(
            s,
            r#"<text class="treemapSectionLabel" x="6" y="12.5" dominant-baseline="middle" font-weight="bold" style="{}"{}"#,
            escape(&sec.label_style),
            empty_or(&sec.label),
        );
        if t.show_values {
            let _ = write!(
                s,
                r#"<text class="treemapSectionValue" x="{}" y="12.5" text-anchor="end" dominant-baseline="middle" font-style="italic" style="{}"{}"#,
                js_num(sec.width - 10.0),
                escape(&sec.value_style),
                empty_or(&sec.value),
            );
        }
        s.push_str("</g>");
    }
    for (i, leaf) in t.leaves.iter().enumerate() {
        let (w, h) = (leaf.width, leaf.height);
        let _ = write!(
            s,
            r#"<g class="{}" transform="translate({},{})">"#,
            escape(&leaf.class),
            js_num(leaf.x),
            js_num(leaf.y)
        );
        let _ = write!(
            s,
            r#"<rect width="{}" height="{}" class="treemapLeaf" fill="{fill}" style="{}" fill-opacity="0.3" stroke="{fill}" stroke-width="3"/>"#,
            js_num(w),
            js_num(h),
            escape(&leaf.rect_style),
            fill = escape(&leaf.fill),
        );
        let _ = write!(
            s,
            r#"<clipPath id="clip-{ID}-{i}"><rect width="{}" height="{}"/></clipPath>"#,
            js_num(js_max0(w - 4.0)),
            js_num(js_max0(h - 4.0)),
        );
        let _ = write!(
            s,
            r#"<text class="treemapLabel" x="{}" y="{}" style="{}" clip-path="url(#clip-{ID}-{i})"{}"#,
            js_num(w / 2.0),
            js_num(h / 2.0),
            escape(&leaf.label_style),
            empty_or(&leaf.label),
        );
        if t.show_values {
            let _ = write!(
                s,
                r#"<text class="treemapValue" x="{}" y="{}" style="{}" clip-path="url(#clip-{ID}-{i})"{}"#,
                js_num(w / 2.0),
                js_num(leaf.value_y),
                escape(&leaf.value_style),
                empty_or(&leaf.value),
            );
        }
        s.push_str("</g>");
    }
    s.push_str("</g></svg>");
    s
}

/// A number as Chromium's CSS serialization writes it: at most six
/// significant digits, without trailing zeros.
fn css_number(v: f64) -> String {
    if !v.is_finite() || v == 0.0 || (v.abs() >= 1e-4 && v.abs() < 1e6) && v == v.round() {
        return js_num(v);
    }
    let p = crate::numfmt::to_precision(v, 6);
    if p.contains('e') {
        return p;
    }
    let p = if p.contains('.') {
        p.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        p
    };
    p
}

/// `Math.max(0, v)`, `NaN` when `v` is.
fn js_max0(v: f64) -> f64 {
    if v.is_nan() {
        v
    } else {
        v.max(0.0)
    }
}
