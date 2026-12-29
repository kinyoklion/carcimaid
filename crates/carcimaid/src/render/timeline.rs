//! Timeline SVG rendering.
//!
//! [`crate::layout::timeline`] wraps, sizes and places everything; this
//! writes the drawing out as mermaid's d3 renderers build it: the arrowhead
//! marker, then the nodes and lines in the order they were drawn, the title
//! and the axis. The vertical renderer draws without the diagram's id (so
//! its ids say `undefined`) and moves the axis to the front of the document.

use std::fmt::Write;

use super::mindmap::css_number;
use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::timeline::{LaidOutTimeline, TimelineItem, TimelineNode};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's own rules for this diagram type (see [`crate::theme`]).
const STYLE: &str = include_str!("../../resources/style/timeline.css");

/// A label's text as the oracle's SVG holds it. mermaid's `#name;` escapes
/// reach the drawing as placeholders, which it turns back into character
/// references in the SVG's markup; the browser decodes those. Everything
/// else is shown as written.
pub(super) fn shown(s: &str) -> String {
    const OPEN: char = '\u{fb02}';
    const CLOSE: &str = "\u{b6}\u{df}";
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(OPEN) {
        out.push_str(&rest[..i]);
        let after = &rest[i + OPEN.len_utf8()..];
        let (numeric, name) = if let Some(n) = after.strip_prefix("\u{b0}\u{b0}") {
            (true, n)
        } else if let Some(n) = after.strip_prefix('\u{b0}') {
            (false, n)
        } else {
            out.push(OPEN);
            rest = after;
            continue;
        };
        match name.find(CLOSE) {
            Some(j) => {
                let reference = format!("&{}{};", if numeric { "#" } else { "" }, &name[..j]);
                out.push_str(&crate::text::decode_html_entities(&reference));
                rest = &name[j + CLOSE.len()..];
            }
            None => {
                out.push(OPEN);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Render a laid-out timeline.
pub fn to_svg(t: &LaidOutTimeline, background: &Background, librsvg: bool) -> String {
    let prefix = if t.vertical { "undefined" } else { ID };
    let marker = if t.vertical {
        "url(#arrowhead)".to_string()
    } else {
        format!("url(#{ID}-arrowhead)")
    };
    let (vx, vy, vw, vh) = t.view_box;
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
    let mut s = String::new();
    if t.use_max_width {
        let style = if bg.is_empty() {
            format!("max-width: {}px;", css_number(vw))
        } else {
            format!("max-width: {}px; {bg}", css_number(vw))
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" style="{style}" "#,
                r#"viewBox="{vb}" role="graphics-document document" "#,
                r#"aria-roledescription="timeline">"#,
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
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{h}" "#,
                r#"viewBox="{vb}" role="graphics-document document" "#,
                r#"aria-roledescription="timeline"{style}>"#,
            ),
            ID = ID,
            w = js_num(vw),
            h = js_num(vh),
            vb = view_box,
            style = style,
        );
    }
    let mut items = t.items.iter().peekable();
    if t.vertical {
        // The lowered axis.
        if let Some(axis) = items.next() {
            item(&mut s, axis, prefix, &marker, t, librsvg);
        }
    }
    s.push_str("<style>");
    s.push_str(&t.theme_vars.stylesheet(STYLE));
    let _ = write!(
        s,
        concat!(
            r#"</style><g/><g/><defs><marker id="{prefix}-arrowhead" refX="5" refY="2" "#,
            r#"markerWidth="6" markerHeight="4" orient="auto">"#,
            r#"<path d="M 0,0 V 4 L6,2 Z"/></marker>"#,
        ),
        prefix = prefix,
    );
    let theme = t.theme_vars.theme();
    if t.neo && theme.is_redux() {
        let (opacity, flood) = match theme.is_dark() {
            true => ("0.2", "#FFFFFF"),
            false => ("0.06", "#000000"),
        };
        let _ = write!(
            s,
            concat!(
                r#"<filter id="{ID}-drop-shadow" height="130%" width="130%"><feDropShadow "#,
                r#"dx="4" dy="4" stdDeviation="0" flood-opacity="{o}" flood-color="{f}"/></filter>"#,
            ),
            ID = ID,
            o = opacity,
            f = flood,
        );
    }
    if t.neo && !t.vertical && theme != Theme::Neutral {
        super::push_gradient(&mut s, &t.theme_vars);
    }
    s.push_str("</defs>");
    for it in items {
        item(&mut s, it, prefix, &marker, t, librsvg);
    }
    s.push_str("</svg>");
    s
}

fn item(
    s: &mut String,
    it: &TimelineItem,
    prefix: &str,
    marker: &str,
    t: &LaidOutTimeline,
    librsvg: bool,
) {
    match it {
        TimelineItem::Node {
            class,
            x,
            y,
            node: n,
        } => {
            let class = class
                .map(|c| format!(r#" class="{c}""#))
                .unwrap_or_default();
            let _ = write!(
                s,
                r#"<g{class} transform="translate({}, {})">"#,
                js_num(*x),
                js_num(*y)
            );
            draw_node(s, n, prefix, t, librsvg);
            s.push_str("</g>");
        }
        TimelineItem::Line {
            x1,
            y1,
            x2,
            y2,
            dashed,
        } => {
            let _ = write!(
                s,
                concat!(
                    r#"<g class="lineWrapper"><line x1="{}" y1="{}" x2="{}" y2="{}" "#,
                    r#"stroke-width="{}" stroke="black" marker-end="{}"{}/></g>"#,
                ),
                js_num(*x1),
                js_num(*y1),
                js_num(*x2),
                js_num(*y2),
                if *dashed { 2 } else { 4 },
                marker,
                if *dashed {
                    r#" stroke-dasharray="5,5""#
                } else {
                    ""
                },
            );
        }
        TimelineItem::Title { x, text } => {
            let _ = write!(
                s,
                r#"<text x="{}" font-size="4ex" font-weight="bold" y="20">{}</text>"#,
                js_num(*x),
                shown(text)
            );
        }
    }
}

/// `drawNode`: the background path and its underline, then the text. Its first
/// row's `dy` replaces the text's own in a browser, but librsvg adds the two, so
/// for `librsvg` the text has none.
fn draw_node(s: &mut String, n: &TimelineNode, prefix: &str, t: &LaidOutTimeline, librsvg: bool) {
    let (w, h) = (n.width, n.height);
    // The `redux` themes have plain rectangles.
    let redux = t.theme_vars.theme().is_redux();
    let (path, underline) = if redux {
        let (a, h, w) = (js_num(h - 5.0), js_num(h), js_num(w));
        (format!("M0 {a} v-{a} h{w} v{h} H0 Z"), String::new())
    } else {
        let (a, b) = (js_num(h - 5.0), js_num(-h + 10.0));
        (
            format!(
                "M0 {a} v{b} q0,-5,5,-5 h{} q5,0,5,5 v{a} H0 Z",
                js_num(w - 10.0)
            ),
            format!(
                r#"<line class="node-line-{}" x1="0" y1="{h}" x2="{w}" y2="{h}"/>"#,
                n.section,
                h = js_num(h),
                w = js_num(w),
            ),
        )
    };
    let _ = write!(
        s,
        concat!(
            r#"<g class="timeline-node section-{sec}"{look}><g>"#,
            r#"<path id="{prefix}-node-{id}" class="node-bkg node-undefined" "#,
            r#"d="{path}"/>{underline}</g>"#,
            r#"<g transform="translate({tx}, {ty})"><text{dy} "#,
            r#"alignment-baseline="middle" dominant-baseline="middle" text-anchor="middle">"#,
        ),
        dy = if librsvg { "" } else { r#" dy="1em""# },
        sec = n.section,
        look = if t.neo { r#" data-look="neo""# } else { "" },
        prefix = prefix,
        id = n.id,
        path = path,
        underline = underline,
        tx = js_num(w / 2.0),
        ty = js_num(n.text_y),
    );
    for (i, row) in n.rows.iter().enumerate() {
        let dy = if i == 0 { "1em" } else { "1.1em" };
        if row.is_empty() {
            let _ = write!(s, r#"<tspan x="0" dy="{dy}"/>"#);
        } else {
            let _ = write!(s, r#"<tspan x="0" dy="{dy}">{}</tspan>"#, shown(row));
        }
    }
    s.push_str("</text></g></g>");
}

#[cfg(test)]
mod tests {
    use super::shown;

    #[test]
    fn placeholders_become_characters() {
        assert_eq!(shown("a \u{fb02}\u{b0}quot\u{b6}\u{df} b"), "a \" b");
        assert_eq!(shown("\u{fb02}\u{b0}\u{b0}35\u{b6}\u{df}"), "#");
        assert_eq!(shown("&amp; <b>"), "&amp;amp; &lt;b&gt;");
        assert_eq!(shown("\u{fb02}\u{b0}bogus\u{b6}\u{df}"), "&amp;bogus;");
    }
}
