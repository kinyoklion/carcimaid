//! Radar chart SVG rendering.
//!
//! [`crate::layout::radar`] places everything; this writes it out the way
//! mermaid's radar `renderer.ts` appends it: one `<g>` centred on the chart
//! holding the graticule, each axis line followed by its label, the curves,
//! the legend entries and, last, the title (present even when empty).

use std::fmt::Write;

use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::radar::{LaidOutRadar, RadarShape, Ring};
use crate::layout::xychart::js_num;
use crate::Background;

/// The stylesheet every diagram carries, as the oracle emits it (for the
/// root id `my-svg`): the same as the xychart's. The radar rules go in
/// before the `neo` look's.
pub(super) fn stylesheet(theme: Theme) -> &'static str {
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
pub(super) fn shown(s: &str) -> String {
    let escape_text = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let with_refs = crate::parser::state::decode_placeholders(&escape_text(s));
    escape_text(&crate::text::decode_html_entities(&with_refs))
}

/// Set `property` in the rule that starts with `selector` (which ends in
/// `{`), where the rule has it.
fn set_property(css: &mut String, selector: &str, property: &str, value: &str) {
    let Some(start) = css.find(selector).map(|i| i + selector.len()) else {
        return;
    };
    let Some(end) = css[start..].find('}').map(|i| start + i) else {
        return;
    };
    let body = &css[start..end];
    let needle = format!("{property}:");
    let at = body
        .match_indices(&needle)
        .find(|(i, _)| *i == 0 || body.as_bytes()[i - 1] == b';')
        .map(|(i, _)| i);
    let Some(at) = at else {
        return;
    };
    let from = start + at + needle.len();
    let to = css[from..end].find(';').map_or(end, |i| from + i);
    css.replace_range(from..to, value);
}

/// Render a laid-out radar chart.
pub fn to_svg(r: &LaidOutRadar, background: &Background) -> String {
    let mut s = String::new();
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    let mut aria = String::new();
    if r.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if r.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let (w, h) = (js_num(r.width), js_num(r.height));
    if r.use_max_width {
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
                r#"aria-roledescription="radar"{aria}>"#,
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
                r#"aria-roledescription="radar"{aria}{style}>"#,
            ),
            ID = ID,
            w = w,
            h = h,
            aria = aria,
            style = style,
        );
    }
    if let Some(t) = &r.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, shown(t));
    }
    if let Some(d) = &r.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, shown(d));
    }
    let mut common = stylesheet(r.theme).to_string();
    if let Some(fs) = &r.font_size {
        for selector in [format!("#{ID}{{"), format!("#{ID} svg{{")] {
            set_property(&mut common, &selector, "font-size", fs);
        }
    }
    if let Some(c) = &r.line_color {
        set_property(&mut common, &format!("#{ID} .marker{{"), "fill", c);
        set_property(&mut common, &format!("#{ID} .marker{{"), "stroke", c);
        set_property(&mut common, &format!("#{ID} .marker.cross{{"), "stroke", c);
    }
    let split = common
        .find(&format!("#{ID} .node .neo-node"))
        .unwrap_or(common.len());
    s.push_str("<style>");
    s.push_str(&common[..split]);
    s.push_str(&r.css);
    s.push_str(&common[split..]);
    s.push_str("</style><g/>");

    let _ = write!(
        s,
        r#"<g transform="translate({}, {})">"#,
        js_num(r.center.0),
        js_num(r.center.1)
    );
    for ring in &r.rings {
        match ring {
            Ring::Circle(radius) => {
                let _ = write!(
                    s,
                    r#"<circle r="{}" class="radarGraticule"/>"#,
                    js_num(*radius)
                );
            }
            Ring::Polygon(points) => {
                let _ = write!(s, r#"<polygon points="{points}" class="radarGraticule"/>"#);
            }
        }
    }
    let text = |s: &mut String, attrs: String, content: &str| {
        if content.is_empty() {
            let _ = write!(s, "<text {attrs}/>");
        } else {
            let _ = write!(s, "<text {attrs}>{}</text>", shown(content));
        }
    };
    for a in &r.axes {
        let _ = write!(
            s,
            r#"<line x1="0" y1="0" x2="{}" y2="{}" class="radarAxisLine"/>"#,
            js_num(a.x2),
            js_num(a.y2)
        );
        text(
            &mut s,
            format!(
                r#"x="{}" y="{}" class="radarAxisLabel""#,
                js_num(a.label_x),
                js_num(a.label_y)
            ),
            &a.label,
        );
    }
    for (index, shape) in &r.curves {
        match shape {
            RadarShape::Path(d) => {
                let _ = write!(s, r#"<path d="{d}" class="radarCurve-{index}"/>"#);
            }
            RadarShape::Polygon(points) => {
                let _ = write!(
                    s,
                    r#"<polygon points="{points}" class="radarCurve-{index}"/>"#
                );
            }
        }
    }
    for (i, item) in r.legend.iter().enumerate() {
        let _ = write!(
            s,
            r#"<g transform="translate({}, {})"><rect width="12" height="12" class="radarLegendBox-{i}"/>"#,
            js_num(item.x),
            js_num(item.y)
        );
        text(
            &mut s,
            r#"x="16" y="0" class="radarLegendText""#.to_string(),
            &item.label,
        );
        s.push_str("</g>");
    }
    text(
        &mut s,
        format!(r#"class="radarTitle" x="0" y="{}""#, js_num(r.title_y)),
        &r.title,
    );
    s.push_str("</g></svg>");
    s
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn renders_a_chart() {
        let svg =
            render_to_svg("radar-beta\n  title T\n  axis A, B, C\n  curve c1{1, 2, 3}\n").unwrap();
        assert!(svg.contains(r#"aria-roledescription="radar""#));
        assert!(svg.contains(r#"viewBox="0 0 700 700""#));
        assert!(svg.contains(
            r#"<g transform="translate(350, 350)"><circle r="60" class="radarGraticule"/>"#
        ));
        assert!(svg.contains(
            r#"<line x1="0" y1="0" x2="259.8076211353316" y2="149.99999999999994" class="radarAxisLine"/>"#
        ));
        assert!(svg.contains(r#"<g transform="translate(262.5, -262.5)"><rect width="12" height="12" class="radarLegendBox-0"/><text x="16" y="0" class="radarLegendText">c1</text></g>"#));
        assert!(svg.ends_with(r#"<text class="radarTitle" x="0" y="-350">T</text></g></svg>"#));
        assert!(svg.contains("#my-svg .radarCurve-11{"));
    }
}
