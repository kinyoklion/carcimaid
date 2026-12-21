//! Kanban SVG rendering.
//!
//! [`crate::layout::kanban`] measures and places the sections and items;
//! this writes them out as mermaid's kanban renderer leaves the DOM: the
//! sections (clusters with their titles), then the items (cards with their
//! title, ticket and assignee labels, and a priority bar).

use std::fmt::Write;

use super::mindmap::{css_number, text_rows};
use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::kanban::{KanbanItem, KanbanLabel, KanbanSection, LaidOutKanban};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's kanban stylesheet per theme, as the oracle emits it (for the
/// root id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/kanban/default.css"),
        Theme::Base => include_str!("../../resources/kanban/base.css"),
        Theme::Forest => include_str!("../../resources/kanban/forest.css"),
        Theme::Dark => include_str!("../../resources/kanban/dark.css"),
        Theme::Neutral => include_str!("../../resources/kanban/neutral.css"),
    }
}

/// The style every item label carries (`cssStyles: ['text-align: left']`).
const ITEM_LABEL_STYLE: &str = "text-align:left !important";

/// Render a laid-out kanban board.
pub fn to_svg(k: &LaidOutKanban, background: &Background) -> String {
    let mut s = String::new();
    let (vx, vy, vw, vh) = k.view_box;
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    let view_box = format!(
        "{} {} {} {}",
        js_num(vx),
        js_num(vy),
        js_num(vw),
        js_num(vh)
    );
    if k.use_max_width {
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
                r#"aria-roledescription="kanban">"#,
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
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{h}" viewBox="{vb}" "#,
                r#"role="graphics-document document" aria-roledescription="kanban"{style}>"#,
            ),
            ID = ID,
            w = js_num(vw),
            h = js_num(vh),
            vb = view_box,
            style = style,
        );
    }
    s.push_str("<style>");
    s.push_str(stylesheet(k.theme));
    s.push_str("</style><g/>");

    if k.sections.is_empty() {
        s.push_str(r#"<g class="sections"/>"#);
    } else {
        s.push_str(r#"<g class="sections">"#);
        for sec in &k.sections {
            section(&mut s, sec);
        }
        s.push_str("</g>");
    }
    if k.items.is_empty() {
        s.push_str(r#"<g class="items"/>"#);
    } else {
        s.push_str(r#"<g class="items">"#);
        for it in &k.items {
            item(&mut s, it);
        }
        s.push_str("</g>");
    }
    s.push_str("</svg>");
    s
}

/// `kanbanSection`: the cluster's rect and its title.
fn section(s: &mut String, sec: &KanbanSection) {
    let (x, y, w, h) = sec.rect;
    let _ = write!(
        s,
        concat!(
            r#"<g class="cluster undefined section-{n}" id="{ID}-{id}" data-look="classic">"#,
            r#"<rect style="" rx="5" ry="5" x="{x}" y="{y}" width="{w}" height="{h}"/>"#,
            r#"<g class="cluster-label " transform="translate({lx}, {ly})"><g>"#,
            r#"<rect class="background" style="stroke: none"/>"#,
        ),
        n = sec.number,
        ID = ID,
        id = escape(&sec.id),
        x = js_num(x),
        y = js_num(y),
        w = js_num(w),
        h = js_num(h),
        lx = js_num(sec.label.at.0),
        ly = js_num(sec.label.at.1),
    );
    text_rows(s, &sec.label.label, r#" style="""#);
    s.push_str("</g></g></g>");
}

/// `kanbanItem`: the card, its labels and its priority bar.
fn item(s: &mut String, it: &KanbanItem) {
    let _ = write!(
        s,
        concat!(
            r#"<g class="node undefined " id="{ID}-{id}" transform="translate({cx}, {cy})">"#,
            r#"<rect class="basic label-container __APA__" style="" rx="5" ry="5" "#,
            r#"x="{x}" y="{y}" width="{w}" height="{h}"/>"#,
        ),
        ID = ID,
        id = escape(&it.id),
        cx = js_num(it.center.0),
        cy = js_num(it.center.1),
        x = js_num(-it.width / 2.0),
        y = js_num(-it.height / 2.0),
        w = js_num(it.width),
        h = js_num(it.height),
    );
    // A linked ticket goes first, in its link.
    if let Some(url) = &it.link {
        let _ = write!(
            s,
            r#"<a class="kanban-ticket-link" xlink:href="{}" target="_blank">"#,
            escape(url)
        );
        label(s, &it.ticket);
        s.push_str("</a>");
        label(s, &it.title);
    } else {
        label(s, &it.title);
        label(s, &it.ticket);
    }
    label(s, &it.assigned);
    if let Some((colour, x, y1, y2)) = it.priority {
        let _ = write!(
            s,
            r#"<line x1="{x}" y1="{}" x2="{x}" y2="{}" stroke-width="4""#,
            js_num(y1),
            js_num(y2),
            x = js_num(x),
        );
        if let Some(c) = colour {
            let _ = write!(s, r#" stroke="{c}""#);
        }
        s.push_str("/>");
    }
    s.push_str("</g>");
}

/// An item's `g.label`: `createText`'s text, behind which an item with an
/// icon gets a background rect two pixels larger all round.
fn label(s: &mut String, l: &KanbanLabel) {
    let _ = write!(
        s,
        r#"<g class="label" style="{ITEM_LABEL_STYLE}" transform="translate({}, {})"><rect/>"#,
        js_num(l.at.0),
        js_num(l.at.1),
    );
    if l.background {
        let (x, y, w, h) = l.bbox;
        let _ = write!(
            s,
            concat!(
                r#"<g style="{style}"><rect class="background" style="stroke: none" "#,
                r#"x="{x}" y="{y}" width="{w}" height="{h}"/>"#,
            ),
            style = ITEM_LABEL_STYLE,
            x = js_num(x),
            y = js_num(y),
            w = js_num(w),
            h = js_num(h),
        );
        text_rows(s, &l.label, "");
    } else {
        s.push_str(r#"<g><rect class="background" style="stroke: none"/>"#);
        text_rows(s, &l.label, &format!(r#" style="{ITEM_LABEL_STYLE}""#));
    }
    s.push_str("</g></g>");
}
