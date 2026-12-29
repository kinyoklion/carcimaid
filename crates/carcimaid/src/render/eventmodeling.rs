//! Event modeling SVG rendering.
//!
//! [`crate::layout::eventmodeling`] places everything; this writes it out as
//! mermaid's `eventmodeling/renderer.ts` appends it: the swimlanes, the boxes,
//! whose text is HTML whatever the configuration, the arrows between them and
//! the arrow head.

use std::fmt::Write;

use super::pie::{open_svg, SvgHead};
use super::radar::shown;
use super::{escape_attr, ID};
use crate::ir::EventEntity;
use crate::layout::eventmodeling::{EventBox, LaidOutEventModel, BOX_PADDING, LABEL_AT};
use crate::layout::xychart::js_num;
use crate::Background;

/// Render a laid-out event model.
pub fn to_svg(e: &LaidOutEventModel, background: &Background) -> String {
    let mut s = String::new();
    let [view_x, view_y, width, height] = e.view_box;
    open_svg(
        &mut s,
        &SvgHead {
            role: "eventmodeling",
            view_x,
            view_y,
            width,
            height,
            use_max_width: e.use_max_width,
            acc_title: e.acc_title.as_deref(),
            acc_descr: e.acc_descr.as_deref(),
        },
        background,
    );
    let _ = write!(s, "<style>{}</style><g/>", e.theme_vars.stylesheet(""));

    // Not every theme has colours for these.
    let color = |name: &str| {
        let default = match name {
            "emSwimlaneBackgroundOdd" => "rgb(250,250,250)",
            "emSwimlaneBackgroundStroke" => "rgb(240,240,240)",
            "emUiFill" => "white",
            "emUiStroke" => "#dbdada",
            "emProcessorFill" => "#edb3f6",
            "emProcessorStroke" => "#b88cbf",
            "emReadModelFill" => "#d3f1a2",
            "emReadModelStroke" => "#a3b732",
            "emCommandFill" => "#bcd6fe",
            "emCommandStroke" => "#679ac3",
            "emEventFill" => "#ffb778",
            "emEventStroke" => "#c19a0f",
            "emRelationStroke" => "#000",
            _ => "#000000",
        };
        escape_attr(e.theme_vars.find(name).unwrap_or(default))
    };
    let (fill, stroke) = (
        color("emSwimlaneBackgroundOdd"),
        color("emSwimlaneBackgroundStroke"),
    );
    for lane in &e.lanes {
        let _ = write!(
            s,
            concat!(
                r#"<g class="em-swimlane"><rect x="0" y="{y}" rx="3" width="{w}" height="{h}" "#,
                r#"fill="{fill}" stroke="{stroke}"/>"#,
                r#"<text font-weight="bold" x="{lx}" y="{ly}">{label}</text></g>"#,
            ),
            y = js_num(lane.y),
            w = js_num(e.lane_width),
            h = js_num(lane.height),
            fill = fill,
            stroke = stroke,
            lx = js_num(LABEL_AT),
            ly = js_num(lane.y + LABEL_AT),
            label = shown(&lane.label),
        );
    }
    for b in &e.boxes {
        let entity = match b.entity {
            EventEntity::Ui => "Ui",
            EventEntity::Processor => "Processor",
            EventEntity::ReadModel => "ReadModel",
            EventEntity::Command => "Command",
            EventEntity::Event => "Event",
        };
        event_box(
            &mut s,
            b,
            &color(&format!("em{entity}Fill")),
            &color(&format!("em{entity}Stroke")),
        );
    }
    let stroke = color("emRelationStroke");
    for r in &e.relations {
        let [x1, y1, x2, y2] = r.map(js_num);
        let _ = write!(
            s,
            concat!(
                r#"<path class="em-relation" fill="none" stroke="{stroke}" stroke-width="1" "#,
                r##"marker-end="url(#em-arrowhead-{ID})" d="M{x1} {y1} L{x2} {y2}"/>"##,
            ),
            stroke = stroke,
            ID = ID,
            x1 = x1,
            y1 = y1,
            x2 = x2,
            y2 = y2,
        );
    }
    let _ = write!(
        s,
        concat!(
            r#"<defs><marker id="em-arrowhead-{ID}" markerWidth="10" markerHeight="7" "#,
            r#"refX="10" refY="3.5" orient="auto">"#,
            r#"<polygon points="0 0, 10 3.5, 0 7" fill="{fill}"/></marker></defs></svg>"#,
        ),
        ID = ID,
        fill = color("emArrowhead"),
    );
    s
}

fn event_box(s: &mut String, b: &EventBox, fill: &str, stroke: &str) {
    let _ = write!(
        s,
        concat!(
            r#"<g class="em-box"><rect x="{x}" y="{y}" rx="3" width="{w}" height="{h}" "#,
            r#"stroke="{stroke}" fill="{fill}"/>"#,
            r#"<foreignObject x="{tx}" y="{ty}" width="{tw}" height="{th}">"#,
            r#"<div xmlns="http://www.w3.org/1999/xhtml" "#,
            r#"style="display: table; height: 100%; width: 100%;">"#,
            r#"<span style="display: table-cell; text-align: center; vertical-align: middle;">"#,
            r#"{html}</span></div></foreignObject></g>"#,
        ),
        x = js_num(b.x),
        y = js_num(b.y),
        w = js_num(b.width),
        h = js_num(b.height),
        stroke = stroke,
        fill = fill,
        tx = js_num(b.x + BOX_PADDING),
        ty = js_num(b.y + BOX_PADDING),
        tw = js_num(b.width - 2.0 * BOX_PADDING),
        th = js_num(b.height - 2.0 * BOX_PADDING),
        html = xhtml(&b.html),
    );
}

/// HTML as XML: elements without content are closed, and text only has the
/// character references XML knows.
fn xhtml(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while !rest.is_empty() {
        let (text, tag) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
        let text = crate::text::decode_html_entities(&text.replace("&nbsp;", "\u{a0}"));
        out.push_str(&shown(&text));
        let end = tag.find('>').map_or(tag.len(), |i| i + 1);
        match &tag[..end] {
            "<br>" | "<br/>" => out.push_str("<br />"),
            void @ ("<hr>" | "<wbr>" | "<img>" | "<input>" | "<col>") => {
                out.push_str(&void.replace('>', " />"));
            }
            tag => out.push_str(tag),
        }
        rest = &tag[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::xhtml;

    fn render(src: &str) -> String {
        crate::render_to_svg(src).unwrap()
    }

    /// A whole diagram, stylesheet included (the comparison harness ignores
    /// it), against the oracle's.
    #[test]
    fn writes_what_mermaid_does() {
        assert_eq!(
            render(include_str!("../../resources/eventmodeling/cart.mmd")),
            include_str!("../../resources/eventmodeling/cart.svg").trim_end()
        );
    }

    #[test]
    fn fixed_width_and_background() {
        let src = "---\nconfig:\n  eventmodeling:\n    useMaxWidth: false\n    padding: 1\n---\neventmodeling\n";
        let svg = render(src);
        assert!(svg.contains(r#"viewBox="-1 -1 2 2" height="2""#), "{svg}");
        assert!(!svg.contains("max-width"));
    }

    #[test]
    fn html_becomes_xml() {
        assert_eq!(
            xhtml("a&nbsp;&amp;&lt;<br/><hr><b>\u{fb02}\u{b0}\u{b0}35\u{b6}\u{df}</b>"),
            "a\u{a0}&amp;&lt;<br /><hr /><b>#</b>"
        );
    }
}
