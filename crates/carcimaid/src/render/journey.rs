//! User journey SVG rendering.
//!
//! [`crate::layout::journey`] places everything; this writes the drawing
//! out as `journeyRenderer.ts` and its `svgDraw.js` build it with d3: the
//! arrowhead marker, the actor legend, a group per section and per task
//! (its line, face, box, people and label), the title and the activity
//! line.
//!
//! An element's `style` attribute comes last whatever the order d3 set it
//! in: Chromium writes inline styles back to the attribute only when the
//! document is serialised.

use std::fmt::Write;

use super::mindmap::css_number;
use super::timeline::shown;
use super::{escape, ID};
use crate::ir::{JourneyTextPlacement, Theme};
use crate::layout::journey::{split_breaks, JourneyItem, LaidOutJourney, MAX_HEIGHT};
use crate::layout::xychart::js_num;
use crate::text::{line_height, wrap_label_advance};
use crate::Background;

/// mermaid's journey stylesheet per theme, as the oracle emits it (for the
/// root id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/journey/default.css"),
        Theme::Base => include_str!("../../resources/journey/base.css"),
        Theme::Forest => include_str!("../../resources/journey/forest.css"),
        Theme::Dark => include_str!("../../resources/journey/dark.css"),
        Theme::Neutral => include_str!("../../resources/journey/neutral.css"),
    }
}

/// The face's mouth for a score above 3: d3's `arc()` from π/2 to 3π/2,
/// radii 7.5 and 15/2.2.
const SMILE: &str = "M7.5,0A7.5,7.5,0,1,1,-7.5,0L-6.818,0A6.818,6.818,0,1,0,6.818,0Z";
/// Below 3: the arc from 3π/2 to 5π/2.
const FROWN: &str = "M-7.5,0A7.5,7.5,0,1,1,7.5,0L6.818,0A6.818,6.818,0,1,0,-6.818,0Z";

/// A CSS `font-family` list as Chromium serialises it: a family that is
/// one identifier is written bare, any other quoted (a generic family keeps
/// the quotes it was written with).
pub(super) fn font_family(list: &str) -> String {
    let identifier = |w: &str| {
        let mut cs = w.chars();
        cs.next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '-' || !c.is_ascii())
            && cs.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || !c.is_ascii())
    };
    list.split(',')
        .map(|f| {
            let f = f.trim();
            let quoted = f.len() >= 2
                && (f.starts_with('"') && f.ends_with('"')
                    || f.starts_with('\'') && f.ends_with('\''));
            let name = if quoted { &f[1..f.len() - 1] } else { f };
            let generic = matches!(
                name,
                "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy" | "system-ui"
            );
            if identifier(name) && !(quoted && generic) {
                name.to_string()
            } else {
                format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The CSS value d3's `style('font-size', v)` leaves: a number gains `px`.
pub(super) fn font_size_css(v: &str) -> String {
    match v.trim().parse::<f64>() {
        Ok(n) => format!("{}px", js_num(n)),
        Err(_) => v.trim().to_string(),
    }
}

/// An element holding `text`, serialised as `<name/>` when it is empty.
fn element(name: &str, attrs: &str, text: &str) -> String {
    if text.is_empty() {
        format!("<{name}{attrs}/>")
    } else {
        format!("<{name}{attrs}>{}</{name}>", shown(text))
    }
}

/// `_drawTextCandidateFunc`: a section or task label in the box at
/// `(x, y)`, `w` by `h`, in the configured placement.
#[allow(clippy::too_many_arguments)]
fn label(
    s: &mut String,
    j: &LaidOutJourney,
    text: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    class: &str,
    librsvg: bool,
) {
    let conf = &j.config;
    let cx = js_num(x + w / 2.0);
    let tspans = |s: &mut String, fill: bool| {
        let lines = split_breaks(text);
        let size: f64 = conf.task_font_size.trim().parse().unwrap_or(f64::NAN);
        let style = format!(
            "text-anchor: middle; font-size: {}; font-family: {};",
            font_size_css(&conf.task_font_size),
            font_family(&conf.task_font_family)
        );
        for (i, line) in lines.iter().enumerate() {
            let dy = i as f64 * size - (size * (lines.len() - 1) as f64) / 2.0;
            let _ = write!(
                s,
                concat!(
                    r#"<text x="{cx}" y="{cy}"{fill} dominant-baseline="central" "#,
                    r#"alignment-baseline="central" class="{class}" style="{style}">"#,
                    r#"{tspan}</text>"#,
                ),
                cx = cx,
                cy = js_num(y + h / 2.0),
                fill = if fill { r##" fill="#fff""## } else { "" },
                class = class,
                style = escape(&style),
                tspan = element("tspan", &format!(r#" x="{cx}" dy="{}""#, js_num(dy)), line),
            );
        }
    };
    match conf.text_placement {
        JourneyTextPlacement::Fo if librsvg => html_label_as_text(s, j, text, x, y, w, h, class),
        JourneyTextPlacement::Fo => {
            let _ = write!(
                s,
                concat!(
                    r#"<switch><foreignObject x="{x}" y="{y}" width="{w}" height="{h}" "#,
                    r#"position="fixed"><div class="{class}" xmlns="http://www.w3.org/1999/xhtml" "#,
                    r#"style="display: table; height: 100%; width: 100%;"><div class="label" "#,
                    r#"style="display: table-cell; text-align: center; vertical-align: middle;">"#,
                    r#"{text}</div></div></foreignObject>"#,
                ),
                x = js_num(x),
                y = js_num(y),
                w = js_num(w),
                h = js_num(h),
                class = class,
                text = shown(text),
            );
            tspans(s, false);
            s.push_str("</switch>");
        }
        JourneyTextPlacement::Tspan => tspans(s, true),
        JourneyTextPlacement::Old => {
            let _ = write!(
                s,
                r#"<text x="{cx}" y="{}" class="{class}" style="text-anchor: middle;">{}</text>"#,
                js_num(y + h / 2.0 + 5.0),
                shown(text),
            );
        }
    }
}

/// The label's `foreignObject` as SVG text, which librsvg can draw: in the same
/// font and colour, wrapped to the box's width and centred in it.
#[allow(clippy::too_many_arguments)]
fn html_label_as_text(
    s: &mut String,
    j: &LaidOutJourney,
    text: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    class: &str,
) {
    const SIZE: f64 = 16.0;
    const RULE: &str = "#my-svg .label{color:";
    let css = stylesheet(j.theme);
    let colour = css
        .rfind(RULE)
        .and_then(|i| css[i + RULE.len()..].split([';', '}']).next())
        .unwrap_or("#333");
    let cx = js_num(x + w / 2.0);
    let rows: Vec<String> = split_breaks(text)
        .iter()
        .flat_map(|line| wrap_label_advance(line, w, SIZE))
        .map(|words| words.join(" "))
        .collect();
    let step = line_height(SIZE).round();
    let _ = write!(
        s,
        concat!(
            r#"<text x="{cx}" y="{cy}" dominant-baseline="central" class="{class}" "#,
            r#"style="text-anchor: middle; fill: {colour};">"#,
        ),
        cx = cx,
        cy = js_num(y + h / 2.0 - step * (rows.len().max(1) - 1) as f64 / 2.0),
        class = class,
        colour = colour,
    );
    for (i, row) in rows.iter().enumerate() {
        let dy = if i == 0 { 0.0 } else { step };
        let attrs = format!(r#" x="{cx}" dy="{}""#, js_num(dy));
        s.push_str(&element("tspan", &attrs, row));
    }
    s.push_str("</text>");
}

/// Render a laid-out user journey.
pub fn to_svg(j: &LaidOutJourney, background: &Background, librsvg: bool) -> String {
    let conf = &j.config;
    let extra = if j.title.is_some() { 70.0 } else { 0.0 };
    let view_box = format!(
        "{} -25 {} {}",
        js_num(j.start_x),
        js_num(j.width),
        js_num(j.height + extra)
    );
    let svg_height = js_num(j.height + extra + 25.0);
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    let mut aria = String::new();
    if j.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if j.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let mut s = String::new();
    if conf.use_max_width {
        let style = if bg.is_empty() {
            format!("max-width: {}px;", css_number(j.width))
        } else {
            format!("max-width: {}px; {bg}", css_number(j.width))
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" style="{style}" "#,
                r#"viewBox="{vb}" preserveAspectRatio="xMinYMin meet" height="{h}" "#,
                r#"role="graphics-document document" aria-roledescription="journey"{aria}>"#,
            ),
            ID = ID,
            style = escape(&style),
            vb = view_box,
            h = svg_height,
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
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{h}" viewBox="{vb}" "#,
                r#"preserveAspectRatio="xMinYMin meet" role="graphics-document document" "#,
                r#"aria-roledescription="journey"{aria}{style}>"#,
            ),
            ID = ID,
            w = js_num(j.width),
            h = svg_height,
            vb = view_box,
            aria = aria,
            style = style,
        );
    }
    if let Some(t) = &j.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &j.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    s.push_str("<style>");
    s.push_str(stylesheet(j.theme));
    let _ = write!(
        s,
        concat!(
            r#"</style><g/><defs><marker id="{ID}-arrowhead" refX="5" refY="2" "#,
            r#"markerWidth="6" markerHeight="4" orient="auto">"#,
            r#"<path d="M 0,0 V 4 L6,2 Z"/></marker></defs>"#,
        ),
        ID = ID,
    );

    // The legend.
    let tspan_x = js_num(40.0 + conf.box_text_margin * 2.0);
    for a in &j.actors {
        let _ = write!(
            s,
            r##"<circle cx="20" cy="{}" class="actor-{}" fill="{}" stroke="#000" r="7"/>"##,
            js_num(a.cy),
            a.position,
            a.colour,
        );
        for (y, row) in &a.rows {
            let _ = write!(s, r#"<text x="40" y="{}" class="legend">"#, js_num(*y));
            if row.is_empty() {
                let _ = write!(s, r#"<tspan x="{tspan_x}"/>"#);
            } else {
                let _ = write!(s, r#"<tspan x="{tspan_x}">{}</tspan>"#, shown(row));
            }
            s.push_str("</text>");
        }
    }

    // The sections and tasks.
    let mut task_count = 0;
    for item in &j.items {
        match item {
            JourneyItem::Section(sec) => {
                let class = format!("journey-section section-type-{}", sec.num);
                let _ = write!(
                    s,
                    concat!(
                        r##"<g><rect x="{x}" y="50" fill="{fill}" stroke="#666" width="{w}" "##,
                        r#"height="{h}" rx="3" ry="3" class="{class}"/>"#,
                    ),
                    x = js_num(sec.x),
                    fill = sec.fill,
                    w = js_num(sec.width),
                    h = js_num(conf.height),
                    class = class,
                );
                label(
                    &mut s,
                    j,
                    &sec.text,
                    sec.x,
                    50.0,
                    sec.width,
                    conf.height,
                    &class,
                    librsvg,
                );
                s.push_str("</g>");
            }
            JourneyItem::Task(t) => {
                let center = js_num(t.x + conf.width / 2.0);
                let c = t.x + conf.width / 2.0;
                let face_y = 300.0 + (5.0 - t.score) * 30.0;
                let _ = write!(
                    s,
                    concat!(
                        r#"<g><line id="{ID}-task{n}" x1="{c}" y1="{y}" x2="{c}" y2="{max}" "#,
                        r##"class="task-line" stroke-width="1px" stroke-dasharray="4 2" stroke="#666"/>"##,
                        r#"<circle cx="{c}" cy="{fy}" class="face" r="15" stroke-width="2" "#,
                        r#"overflow="visible"/><g>"#,
                    ),
                    ID = ID,
                    n = task_count,
                    c = center,
                    y = js_num(j.task_y),
                    max = js_num(MAX_HEIGHT),
                    fy = js_num(face_y),
                );
                task_count += 1;
                for ex in [c - 5.0, c + 5.0] {
                    let _ = write!(
                        s,
                        concat!(
                            r#"<circle cx="{}" cy="{}" r="1.5" stroke-width="2" "#,
                            r##"fill="#666" stroke="#666"/>"##,
                        ),
                        js_num(ex),
                        js_num(face_y - 5.0),
                    );
                }
                // A NaN score is neither, and gets the flat mouth.
                let mouth = if t.score > 3.0 {
                    Some((SMILE, 2.0))
                } else if t.score < 3.0 {
                    Some((FROWN, 7.0))
                } else {
                    None
                };
                if let Some((d, dy)) = mouth {
                    let _ = write!(
                        s,
                        r#"<path class="mouth" d="{d}" transform="translate({},{})"/>"#,
                        center,
                        js_num(face_y + dy),
                    );
                } else {
                    let _ = write!(
                        s,
                        concat!(
                            r##"<line class="mouth" stroke="#666" x1="{}" y1="{y}" x2="{}" "##,
                            r#"y2="{y}" stroke-width="1px"/>"#,
                        ),
                        js_num(c - 5.0),
                        js_num(c + 5.0),
                        y = js_num(face_y + 7.0),
                    );
                }
                let _ = write!(
                    s,
                    concat!(
                        r##"</g><rect x="{x}" y="{y}" fill="{fill}" stroke="#666" width="{w}" "##,
                        r#"height="{h}" rx="3" ry="3" class="task task-type-{num}"/>"#,
                    ),
                    x = js_num(t.x),
                    y = js_num(j.task_y),
                    fill = t.fill,
                    w = js_num(conf.width),
                    h = js_num(conf.height),
                    num = t.num,
                );
                let mut px = t.x + 14.0;
                for (pos, colour, name) in &t.people {
                    let _ = write!(
                        s,
                        concat!(
                            r#"<circle cx="{}" cy="{}" class="actor-{}" fill="{}" "#,
                            r##"stroke="#000" r="7">{}</circle>"##,
                        ),
                        js_num(px),
                        js_num(j.task_y),
                        pos,
                        colour,
                        element("title", "", name),
                    );
                    px += 10.0;
                }
                label(
                    &mut s,
                    j,
                    &t.text,
                    t.x,
                    j.task_y,
                    conf.width,
                    conf.height,
                    "task",
                    librsvg,
                );
                s.push_str("</g>");
            }
        }
    }

    if let Some(title) = &j.title {
        let _ = write!(
            s,
            concat!(
                r#"<text x="{x}" font-size="{size}" font-weight="bold" y="25" fill="{fill}" "#,
                r#"font-family="{family}">{title}</text>"#,
            ),
            x = js_num(j.left_margin),
            size = escape(&conf.title_font_size),
            fill = escape(&conf.title_color),
            family = escape(&conf.title_font_family),
            title = shown(title),
        );
    }
    let line_y = js_num(conf.height * 4.0);
    let _ = write!(
        s,
        concat!(
            r#"<line x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke-width="4" stroke="black" "#,
            r#"marker-end="url(#{ID}-arrowhead)"/></svg>"#,
        ),
        x1 = js_num(j.left_margin),
        y = line_y,
        x2 = js_num(j.width - j.left_margin - 4.0),
        ID = ID,
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_families_serialise_like_chromium() {
        assert_eq!(
            font_family(r#""Open Sans", sans-serif"#),
            r#""Open Sans", sans-serif"#
        );
        assert_eq!(font_family("Arial"), "Arial");
        assert_eq!(font_family("Times New Roman"), r#""Times New Roman""#);
        assert_eq!(font_family(r#""Arial""#), "Arial");
    }

    #[test]
    fn font_sizes_gain_px() {
        assert_eq!(font_size_css("14"), "14px");
        assert_eq!(font_size_css("1.5rem"), "1.5rem");
    }
}
