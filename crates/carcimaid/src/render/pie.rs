//! Pie chart SVG rendering.
//!
//! [`crate::layout::pie`] places everything; this writes it out the way
//! mermaid's `pieRenderer.ts` appends it: one `<g>` centred on the pie
//! holding the outer circle, the slices, their percentages, the title
//! (present even when empty) and the legend entries.

use std::fmt::Write;

use super::radar::{shown, stylesheet};
use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::pie::LaidOutPie;
use crate::layout::xychart::js_num;
use crate::Background;

/// Render a laid-out pie chart.
pub fn to_svg(p: &LaidOutPie, background: &Background) -> String {
    let mut s = String::new();
    open_svg(
        &mut s,
        &SvgHead {
            role: "pie",
            view_x: p.view_x,
            view_y: 0.0,
            width: p.width,
            height: p.height,
            use_max_width: p.use_max_width,
            acc_title: p.acc_title.as_deref(),
            acc_descr: p.acc_descr.as_deref(),
        },
        background,
    );
    push_styles(&mut s, p.theme, &p.css);

    let _ = write!(
        s,
        r#"<g transform="translate({},{})"><circle cx="0" cy="0" r="{}" class="pieOuterCircle"/>"#,
        js_num(p.height / 2.0),
        js_num(p.height / 2.0),
        js_num(p.outer_radius)
    );
    for slice in &p.slices {
        let _ = write!(s, r#"<path d="{}""#, slice.d);
        if let Some(fill) = &slice.fill {
            let _ = write!(s, r#" fill="{}""#, escape(fill));
        }
        s.push_str(r#" class="pieCircle"/>"#);
    }
    for label in &p.labels {
        let _ = write!(
            s,
            r#"<text transform="translate({},{})" class="slice" style="text-anchor: middle;">{}</text>"#,
            js_num(label.x),
            js_num(label.y),
            shown(&label.text)
        );
    }
    let title_attrs = format!(r#"x="0" y="{}" class="pieTitleText""#, js_num(p.title_y));
    if p.title.is_empty() {
        let _ = write!(s, "<text {title_attrs}/>");
    } else {
        let _ = write!(s, "<text {title_attrs}>{}</text>", shown(&p.title));
    }
    for item in &p.legend {
        let _ = write!(
            s,
            r#"<g class="legend" transform="translate({},{})"><rect width="18" height="18""#,
            js_num(item.x),
            js_num(item.y)
        );
        if let Some(c) = &item.color {
            let _ = write!(
                s,
                r#" style="{}""#,
                escape(&format!("fill: {c}; stroke: {c};"))
            );
        }
        s.push_str("/>");
        if item.text.is_empty() {
            s.push_str(r#"<text x="22" y="14"/>"#);
        } else {
            let _ = write!(s, r#"<text x="22" y="14">{}</text>"#, shown(&item.text));
        }
        s.push_str("</g>");
    }
    s.push_str("</g></svg>");
    s
}

/// What the opening `<svg>` of a chart says.
pub(super) struct SvgHead<'a> {
    /// The `aria-roledescription`.
    pub role: &'a str,
    pub view_x: f64,
    pub view_y: f64,
    pub width: f64,
    pub height: f64,
    pub use_max_width: bool,
    pub acc_title: Option<&'a str>,
    pub acc_descr: Option<&'a str>,
}

/// Write a chart's opening `<svg>` with its accessible title and
/// description, as mermaid's `configureSvgSize` leaves it.
pub(super) fn open_svg(s: &mut String, h: &SvgHead, background: &Background) {
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    let mut aria = String::new();
    if h.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if h.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let (vx, vw, vh) = (js_num(h.view_x), js_num(h.width), js_num(h.height));
    if h.use_max_width {
        // The browser serializes the style's number to six digits.
        let mw = super::mindmap::css_number(h.width);
        let style = if bg.is_empty() {
            format!("max-width: {mw}px;")
        } else {
            format!("max-width: {mw}px; {bg}")
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="{x} {y} {w} {h}" "#,
                r#"style="{style}" role="graphics-document document" "#,
                r#"aria-roledescription="{role}"{aria}>"#,
            ),
            ID = ID,
            x = vx,
            y = js_num(h.view_y),
            w = vw,
            h = vh,
            style = escape(&style),
            aria = aria,
            role = h.role,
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
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="{x} {y} {w} {h}" "#,
                r#"height="{h}" role="graphics-document document" "#,
                r#"aria-roledescription="{role}"{aria}{style}>"#,
            ),
            ID = ID,
            x = vx,
            y = js_num(h.view_y),
            w = vw,
            h = vh,
            aria = aria,
            role = h.role,
            style = style,
        );
    }
    if let Some(t) = h.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, shown(t));
    }
    if let Some(d) = h.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, shown(d));
    }
}

/// Write the stylesheet: the common rules with the diagram's `css` spliced
/// in where mermaid puts a diagram's own rules, then the empty `<g/>`.
pub(super) fn push_styles(s: &mut String, theme: Theme, css: &str) {
    let common = stylesheet(theme);
    let split = common
        .find(&format!("#{ID} .node .neo-node"))
        .unwrap_or(common.len());
    s.push_str("<style>");
    s.push_str(&common[..split]);
    s.push_str(css);
    s.push_str(&common[split..]);
    s.push_str("</style><g/>");
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn renders_a_chart() {
        let svg = render_to_svg("pie title Pets\n  \"Dogs\": 386\n  \"Cats\": 85\n").unwrap();
        assert!(svg.contains(r#"aria-roledescription="pie""#));
        assert!(svg.contains(
            r#"<g transform="translate(225,225)"><circle cx="0" cy="0" r="186" class="pieOuterCircle"/><path d="M0,-185A185,185,0,1,1,"#
        ));
        assert!(svg.contains(r#"<text x="0" y="-200" class="pieTitleText">Pets</text>"#));
        assert!(svg.contains(r#"<g class="legend" transform="translate(216,-22)"><rect width="18" height="18" style="fill: rgb(236, 236, 255); stroke: rgb(236, 236, 255);"/><text x="22" y="14">Dogs</text></g>"#));
        assert!(svg.contains("#my-svg .pieCircle{stroke:black;"));
    }
}
