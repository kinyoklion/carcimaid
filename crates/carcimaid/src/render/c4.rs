//! C4 SVG rendering.
//!
//! [`crate::layout::c4`] places everything; this writes the drawing out as
//! `c4Renderer.js` and its `svgDraw.js` build it with d3: the icon symbols,
//! each element and boundary in the order they were placed, the arrowhead
//! markers, the relationships and the title.
//!
//! An element's `style` attribute comes last whatever the order d3 set it
//! in: Chromium writes inline styles back to the attribute only when the
//! document is serialised.

use std::fmt::Write;

use super::journey::{font_family, font_size_css};
use super::{escape, ID};
use crate::ir::{C4TextPlacement, Theme};
use crate::layout::c4::{C4Item, C4Text, LaidOutC4, PlacedC4Boundary, PlacedC4Shape};
use crate::layout::xychart::js_num;
use crate::text::split_breaks;
use crate::Background;

/// mermaid's stylesheet for C4 diagrams per theme, as the oracle emits it
/// (for the root id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/c4/default.css"),
        Theme::Base => include_str!("../../resources/c4/base.css"),
        Theme::Forest => include_str!("../../resources/c4/forest.css"),
        Theme::Dark => include_str!("../../resources/c4/dark.css"),
        Theme::Neutral => include_str!("../../resources/c4/neutral.css"),
    }
}

/// The person image (`person`).
const PERSON_IMG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAIAAADYYG7QAAACD0lEQVR4Xu2YoU4EMRCGT+4j8Ai8AhaH4QHgAUjQuFMECUgMIUgwJAgMhgQsAYUiJCiQIBBY+EITsjfTdme6V24v4c8vyGbb+ZjOtN0bNcvjQXmkH83WvYBWto6PLm6v7p7uH1/w2fXD+PBycX1Pv2l3IdDm/vn7x+dXQiAubRzoURa7gRZWd0iGRIiJbOnhnfYBQZNJjNbuyY2eJG8fkDE3bbG4ep6MHUAsgYxmE3nVs6VsBWJSGccsOlFPmLIViMzLOB7pCVO2AtHJMohH7Fh6zqitQK7m0rJvAVYgGcEpe//PLdDz65sM4pF9N7ICcXDKIB5Nv6j7tD0NoSdM2QrU9Gg0ewE1LqBhHR3BBdvj2vapnidjHxD/q6vd7Pvhr31AwcY8eXMTXAKECZZJFXuEq27aLgQK5uLMohCenGGuGewOxSjBvYBqeG6B+Nqiblggdjnc+ZXDy+FNFpFzw76O3UBAROuXh6FoiAcf5g9eTvUgzy0nWg6I8cXHRUpg5bOVBCo+KDpFajOf23GgPme7RSQ+lacIENUgJ6gg1k6HjgOlqnLqip4tEuhv0hNEMXUD0clyXE3p6pZA0S2nnvTlXwLJEZWlb7cTQH1+USgTN4VhAenm/wea1OCAOmqo6fE1WCb9WSKBah+rbUWPWAmE2Rvk0ApiB45eOyNAzU8xcTvj8KvkKEoOaIYeHNA3ZuygAvFMUO0AAAAASUVORK5CYII=";
/// The external person image (`external_person`).
const EXTERNAL_PERSON_IMG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAIAAADYYG7QAAAB6ElEQVR4Xu2YLY+EMBCG9+dWr0aj0Wg0Go1Go0+j8Xdv2uTCvv1gpt0ebHKPuhDaeW4605Z9mJvx4AdXUyTUdd08z+u6flmWZRnHsWkafk9DptAwDPu+f0eAYtu2PEaGWuj5fCIZrBAC2eLBAnRCsEkkxmeaJp7iDJ2QMDdHsLg8SxKFEJaAo8lAXnmuOFIhTMpxxKATebo4UiFknuNo4OniSIXQyRxEA3YsnjGCVEjVXD7yLUAqxBGUyPv/Y4W2beMgGuS7kVQIBycH0fD+oi5pezQETxdHKmQKGk1eQEYldK+jw5GxPfZ9z7Mk0Qnhf1W1m3w//EUn5BDmSZsbR44QQLBEqrBHqOrmSKaQAxdnLArCrxZcM7A7ZKs4ioRq8LFC+NpC3WCBJsvpVw5edm9iEXFuyNfxXAgSwfrFQ1c0iNda8AdejvUgnktOtJQQxmcfFzGglc5WVCj7oDgFqU18boeFSs52CUh8LE8BIVQDT1ABrB0HtgSEYlX5doJnCwv9TXocKCaKbnwhdDKPq4lf3SwU3HLq4V/+WYhHVMa/3b4IlfyikAduCkcBc7mQ3/z/Qq/cTuikhkzB12Ae/mcJC9U+Vo8Ej1gWAtgbeGgFsAMHr50BIWOLCbezvhpBFUdY6EJuJ/QDW0XoMX60zZ0AAAAASUVORK5CYII=";

/// The database symbol's path (`insertDatabaseIcon`).
const DATABASE_ICON: &str = include_str!("../../resources/c4/database-icon.txt");
const COMPUTER_ICON: &str = "M2 2v13h20v-13h-20zm18 11h-16v-9h16v9zm-10.228 6l.466-1h3.524l.467 1h-4.457zm14.228 3h-24l2-6h2.104l-1.33 4h18.45l-1.297-4h2.073l2 6zm-5-10h-14v-7h14v7z";
const CLOCK_ICON: &str = "M12 2c5.514 0 10 4.486 10 10s-4.486 10-10 10-10-4.486-10-10 4.486-10 10-10zm0-2c-6.627 0-12 5.373-12 12s5.373 12 12 12 12-5.373 12-12-5.373-12-12-12zm5.848 12.459c.202.038.202.333.001.372-1.907.361-6.045 1.111-6.547 1.111-.719 0-1.301-.582-1.301-1.301 0-.512.77-5.447 1.125-7.445.034-.192.312-.181.343.014l.985 6.238 5.394 1.011z";

/// Text as d3's `.text()` leaves it once serialised.
fn shown(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\u{a0}', "&nbsp;")
}

/// An element holding `text`, serialised as `<name/>` when it is empty.
fn element(name: &str, attrs: &str, text: &str) -> String {
    if text.is_empty() {
        format!("<{name}{attrs}/>")
    } else {
        format!("<{name}{attrs}>{}</{name}>", shown(text))
    }
}

/// The font a label is drawn in.
struct Font<'a> {
    family: &'a str,
    size: f64,
    weight: &'a str,
}

/// `_drawTextCandidateFunc`: `content` in the box at `(x, y)`, `w` by
/// `h`, in the configured placement, with `attrs` (already serialised,
/// each with a leading space) on each `<text>`.
#[allow(clippy::too_many_arguments)]
fn draw_text(
    s: &mut String,
    placement: C4TextPlacement,
    content: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    attrs: &str,
    font: &Font,
) {
    let tspans = |s: &mut String| {
        let lines = split_breaks(content);
        let style = format!(
            "text-anchor: middle; font-size: {}; font-weight: {}; font-family: {};",
            font_size_css(&js_num(font.size)),
            font.weight,
            font_family(font.family)
        );
        for (i, line) in lines.iter().enumerate() {
            let dy = i as f64 * font.size - (font.size * (lines.len() - 1) as f64) / 2.0;
            let _ = write!(
                s,
                r#"<text x="{}" y="{}" dominant-baseline="middle"{attrs} style="{}">{}</text>"#,
                js_num(x + w / 2.0),
                js_num(y),
                escape(&style),
                element(
                    "tspan",
                    &format!(r#" dy="{}" alignment-baseline="mathematical""#, js_num(dy)),
                    line
                ),
            );
        }
    };
    match placement {
        C4TextPlacement::Tspan => tspans(s),
        C4TextPlacement::Old => {
            let _ = write!(
                s,
                r#"<text x="{}" y="{}"{attrs} style="text-anchor: middle;">{}</text>"#,
                js_num(x + w / 2.0),
                js_num(y + h / 2.0 + 5.0),
                shown(content),
            );
        }
        C4TextPlacement::Fo => {
            let _ = write!(
                s,
                concat!(
                    r#"<switch><foreignObject x="{}" y="{}" width="{}" height="{}">"#,
                    r#"<div{} xmlns="http://www.w3.org/1999/xhtml" "#,
                    r#"style="display: table; height: 100%; width: 100%;">"#,
                    r#"{}</div></foreignObject>"#,
                ),
                js_num(x),
                js_num(y),
                js_num(w),
                js_num(h),
                attrs,
                element(
                    "div",
                    r#" style="display: table-cell; text-align: center; vertical-align: middle;""#,
                    content
                ),
            );
            tspans(s);
            s.push_str("</switch>");
        }
    }
}

/// `fill="…"` and, when `italic`, `font-style="italic"`.
fn text_attrs(fill: &str, italic: bool) -> String {
    let mut a = format!(r#" fill="{}""#, escape(fill));
    if italic {
        a.push_str(r#" font-style="italic""#);
    }
    a
}

/// `drawC4Shape`.
fn shape(s: &mut String, c: &LaidOutC4, p: &PlacedC4Shape) {
    let conf = &c.config;
    let font = &conf.fonts[&p.kind];
    let (x, y, w, h) = (p.x, p.y, p.width, p.height);
    s.push_str(r#"<g class="person-man">"#);
    let (fill, stroke) = (escape(&p.fill), escape(&p.stroke));
    if p.kind.ends_with("_db") {
        let half = js_num(w / 2.0);
        let _ = write!(
            s,
            concat!(
                r#"<path fill="{fill}" stroke-width="0.5" stroke="{stroke}" "#,
                r#"d="M{x},{y}c0,-10 {half},-10 {half},-10c0,0 {half},0 {half},10l0,{h}"#,
                r#"c0,10 -{half},10 -{half},10c0,0 -{half},0 -{half},-10l0,-{h}"/>"#,
                r#"<path fill="none" stroke-width="0.5" stroke="{stroke}" "#,
                r#"d="M{x},{y}c0,10 {half},10 {half},10c0,0 {half},0 {half},-10"/>"#,
            ),
            fill = fill,
            stroke = stroke,
            x = js_num(x),
            y = js_num(y),
            half = half,
            h = js_num(h),
        );
    } else if p.kind.ends_with("_queue") {
        let half = js_num(h / 2.0);
        let _ = write!(
            s,
            concat!(
                r#"<path fill="{fill}" stroke-width="0.5" stroke="{stroke}" "#,
                r#"d="M{x},{y}l{w},0c5,0 5,{half} 5,{half}c0,0 0,{half} -5,{half}"#,
                r#"l-{w},0c-5,0 -5,-{half} -5,-{half}c0,0 0,-{half} 5,-{half}"/>"#,
                r#"<path fill="none" stroke-width="0.5" stroke="{stroke}" "#,
                r#"d="M{x2},{y}c-5,0 -5,{half} -5,{half}c0,{half} 5,{half} 5,{half}"/>"#,
            ),
            fill = fill,
            stroke = stroke,
            x = js_num(x),
            x2 = js_num(x + w),
            y = js_num(y),
            w = js_num(w),
            half = half,
        );
    } else {
        let _ = write!(
            s,
            concat!(
                r#"<rect x="{}" y="{}" fill="{}" stroke="{}" width="{}" height="{}" "#,
                r#"rx="2.5" ry="2.5" stroke-width="0.5"/>"#,
            ),
            js_num(x),
            js_num(y),
            fill,
            stroke,
            js_num(w),
            js_num(h),
        );
    }
    let font_color = &p.font_color;
    let _ = write!(
        s,
        concat!(
            r#"<text fill="{}" font-family="{}" font-size="{}" font-style="italic" "#,
            r#"lengthAdjust="spacing" textLength="{}" x="{}" y="{}">&lt;&lt;{}&gt;&gt;</text>"#,
        ),
        escape(font_color),
        escape(&font.family),
        js_num(font.size - 2.0),
        js_num(p.type_width),
        js_num(x + w / 2.0 - p.type_width / 2.0),
        js_num(y + p.type_y),
        shown(&p.kind),
    );
    if p.kind == "person" || p.kind == "external_person" {
        let img = if p.kind == "person" {
            PERSON_IMG
        } else {
            EXTERNAL_PERSON_IMG
        };
        let _ = write!(
            s,
            r#"<image width="48" height="48" x="{}" y="{}" xlink:href="{img}"/>"#,
            js_num(x + w / 2.0 - 24.0),
            js_num(y + p.image_y),
        );
    }
    let placement = conf.text_placement;
    let label_font = Font {
        family: &font.family,
        size: font.size + 2.0,
        weight: "bold",
    };
    let plain = Font {
        family: &font.family,
        size: font.size,
        weight: &font.weight,
    };
    let attrs = text_attrs(font_color, false);
    draw_text(
        s,
        placement,
        &p.label.text,
        x,
        y + p.label.y,
        w,
        h,
        &attrs,
        &label_font,
    );
    if let Some(t) = &p.techn {
        let italic = text_attrs(font_color, true);
        draw_text(s, placement, &t.text, x, y + t.y, w, h, &italic, &plain);
    }
    if let Some(t) = &p.descr {
        // mermaid draws every description in the person font.
        let person = &conf.fonts["person"];
        let descr_font = Font {
            family: &person.family,
            size: person.size,
            weight: &person.weight,
        };
        draw_text(s, placement, &t.text, x, y + t.y, w, h, &attrs, &descr_font);
    }
    s.push_str("</g>");
}

/// `drawBoundary`.
fn boundary(s: &mut String, c: &LaidOutC4, b: &PlacedC4Boundary) {
    let conf = &c.config;
    let font = &conf.fonts["boundary"];
    let _ = write!(
        s,
        concat!(
            r#"<g><rect x="{}" y="{}" fill="{}" stroke="{}" width="{}" height="{}" "#,
            r#"rx="2.5" ry="2.5" stroke-width="1"{}/>"#,
        ),
        js_num(b.x),
        js_num(b.y),
        escape(&b.fill),
        escape(&b.stroke),
        js_num(b.width),
        js_num(b.height),
        if b.node {
            ""
        } else {
            r#" stroke-dasharray="7.0,7.0""#
        },
    );
    let attrs = text_attrs("#444444", false);
    let placement = conf.text_placement;
    let mut draw = |t: &C4Text, size: f64, weight: &str| {
        let f = Font {
            family: &font.family,
            size,
            weight,
        };
        draw_text(
            s,
            placement,
            &t.text,
            b.x,
            b.y + t.y,
            b.width,
            b.height,
            &attrs,
            &f,
        );
    };
    draw(&b.label, font.size + 2.0, "bold");
    if let Some(t) = &b.type_ {
        draw(t, font.size, &font.weight);
    }
    if let Some(t) = &b.descr {
        draw(t, font.size - 2.0, &font.weight);
    }
    s.push_str("</g>");
}

/// Render a laid-out C4 diagram.
pub fn to_svg(c: &LaidOutC4, background: &Background, librsvg: bool) -> String {
    if librsvg && c.config.text_placement == C4TextPlacement::Fo {
        // The text mermaid falls back to where there is no `foreignObject`.
        let mut c = c.clone();
        c.config.text_placement = C4TextPlacement::Tspan;
        return to_svg(&c, background, librsvg);
    }
    let conf = &c.config;
    let extra = if c.title.is_some() { 60.0 } else { 0.0 };
    let view_box = format!(
        "{} -{} {} {}",
        js_num(c.start_x - conf.diagram_margin_x),
        js_num(conf.diagram_margin_y + extra),
        js_num(c.width),
        js_num(c.height + extra)
    );
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(col) => format!("background-color: {col};"),
    };
    let aria = if c.acc_descr.is_some() {
        format!(r#" aria-describedby="chart-desc-{ID}""#)
    } else {
        String::new()
    };
    let mut s = String::new();
    if conf.use_max_width {
        let style = if bg.is_empty() {
            format!("max-width: {}px;", js_num(c.width))
        } else {
            format!("max-width: {}px; {bg}", js_num(c.width))
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" style="{style}" viewBox="{vb}" "#,
                r#"role="graphics-document document" aria-roledescription="c4"{aria}>"#,
            ),
            ID = ID,
            vb = view_box,
            aria = aria,
            style = escape(&style),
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
                r#"role="graphics-document document" aria-roledescription="c4"{aria}{style}>"#,
            ),
            ID = ID,
            w = js_num(c.width),
            h = js_num(c.height),
            vb = view_box,
            aria = aria,
            style = style,
        );
    }
    if let Some(d) = &c.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    s.push_str("<style>");
    s.push_str(stylesheet(c.theme));
    let _ = write!(
        s,
        concat!(
            r#"</style><g/>"#,
            r#"<defs><symbol id="{ID}-computer" width="24" height="24">"#,
            r#"<path transform="scale(.5)" d="{computer}"/></symbol></defs>"#,
            r#"<defs><symbol id="{ID}-database" fill-rule="evenodd" clip-rule="evenodd">"#,
            r#"<path transform="scale(.5)" d="{database}"/></symbol></defs>"#,
            r#"<defs><symbol id="{ID}-clock" width="24" height="24">"#,
            r#"<path transform="scale(.5)" d="{clock}"/></symbol></defs>"#,
        ),
        ID = ID,
        computer = COMPUTER_ICON,
        database = DATABASE_ICON.trim(),
        clock = CLOCK_ICON,
    );
    for item in &c.items {
        match item {
            C4Item::Shape(p) => shape(&mut s, c, p),
            C4Item::Boundary(b) => boundary(&mut s, c, b),
        }
    }
    let _ = write!(
        s,
        concat!(
            r#"<defs><marker id="{ID}-arrowhead" refX="9" refY="5" markerUnits="userSpaceOnUse" "#,
            r#"markerWidth="12" markerHeight="12" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z"/>"#,
            r#"</marker></defs>"#,
            r#"<defs><marker id="{ID}-arrowend" refX="1" refY="5" markerUnits="userSpaceOnUse" "#,
            r#"markerWidth="12" markerHeight="12" orient="auto"><path d="M 10 0 L 0 5 L 10 10 z"/>"#,
            r#"</marker></defs>"#,
            r##"<defs><marker id="{ID}-crosshead" markerWidth="15" markerHeight="8" orient="auto" "##,
            r##"refX="16" refY="4"><path fill="black" stroke="#000000" stroke-width="1px" "##,
            r##"d="M 9,2 V 6 L16,4 Z" style="stroke-dasharray: 0, 0;"/><path fill="none" "##,
            r##"stroke="#000000" stroke-width="1px" d="M 0,1 L 6,7 M 6,1 L 0,7" "##,
            r##"style="stroke-dasharray: 0, 0;"/></marker></defs>"##,
            r#"<defs><marker id="{ID}-filled-head" refX="18" refY="7" markerWidth="20" "#,
            r#"markerHeight="28" orient="auto"><path d="M 18,7 L9,13 L14,7 L9,1 Z"/>"#,
            r#"</marker></defs>"#,
        ),
        ID = ID,
    );

    // The relationships.
    if c.rels.is_empty() {
        s.push_str("<g/>");
    } else {
        s.push_str("<g>");
        let message = &conf.fonts["message"];
        let font = Font {
            family: &message.family,
            size: message.size,
            weight: &message.weight,
        };
        for (i, r) in c.rels.iter().enumerate() {
            let ((sx, sy), (ex, ey)) = (r.start, r.end);
            let mut markers = String::new();
            if r.kind != "rel_b" {
                let _ = write!(markers, r#" marker-end="url(#{ID}-arrowhead)""#);
            }
            if r.kind == "birel" || r.kind == "rel_b" {
                let _ = write!(markers, r#" marker-start="url(#{ID}-arrowend)""#);
            }
            let stroke = escape(&r.line_color);
            if i == 0 {
                let _ = write!(
                    s,
                    concat!(
                        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke-width="1" "#,
                        r#"stroke="{}"{} style="fill: none;"/>"#,
                    ),
                    js_num(sx),
                    js_num(sy),
                    js_num(ex),
                    js_num(ey),
                    stroke,
                    markers,
                );
            } else {
                let _ = write!(
                    s,
                    r#"<path fill="none" stroke-width="1" stroke="{}" d="M{},{} Q{},{} {},{} "{}/>"#,
                    stroke,
                    js_num(sx),
                    js_num(sy),
                    js_num(sx + (ex - sx) / 2.0 - (ex - sx) / 4.0),
                    js_num(sy + (ey - sy) / 2.0),
                    js_num(ex),
                    js_num(ey),
                    markers,
                );
            }
            let mid_x = sx.min(ex) + (ex - sx).abs() / 2.0 + r.offset_x;
            let mid_y = sy.min(ey) + (ey - sy).abs() / 2.0 + r.offset_y;
            let attrs = text_attrs(&r.text_color, false);
            draw_text(
                &mut s,
                conf.text_placement,
                &r.label.text,
                mid_x,
                mid_y,
                r.label.width,
                r.label.height,
                &attrs,
                &font,
            );
            if let Some(t) = &r.techn {
                let italic = text_attrs(&r.text_color, true);
                draw_text(
                    &mut s,
                    conf.text_placement,
                    &format!("[{}]", t.text),
                    mid_x,
                    mid_y + message.size + 5.0,
                    r.label.width.max(t.width),
                    t.height,
                    &italic,
                    &font,
                );
            }
        }
        s.push_str("</g>");
    }
    if let Some(t) = &c.title {
        let _ = write!(
            s,
            r#"<text x="{}" y="{}">{}</text>"#,
            js_num((c.stop_x - c.start_x) / 2.0 - 4.0 * conf.diagram_margin_x),
            js_num(c.start_y + conf.diagram_margin_y),
            shown(t),
        );
    }
    s.push_str("</svg>");
    s
}
