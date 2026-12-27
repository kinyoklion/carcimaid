//! Ishikawa (fishbone) diagram SVG rendering.
//!
//! [`crate::layout::ishikawa`] places everything; this writes it out as
//! mermaid's `ishikawaRenderer.ts` leaves it: the spine, the head, then a
//! group per pair of causes. The hand-drawn look has rough.js's paths for
//! the lines and boxes, and the spine at the end.

use std::fmt::Write;

use super::mindmap::css_number;
use super::radar::shown;
use super::{escape_attr, ID};
use crate::layout::ishikawa::{
    IshikawaBone, IshikawaFish, IshikawaShape, IshikawaText, LaidOutIshikawa, SketchPath,
};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's Ishikawa stylesheet, its colours left as `${variable}`s.
const STYLE: &str = include_str!("../../resources/ishikawa/style.css");

/// Render a laid-out Ishikawa diagram.
pub fn to_svg(d: &LaidOutIshikawa, background: &Background) -> String {
    let mut s = String::new();
    open_svg(&mut s, d, background);
    let _ = write!(s, "<style>{}</style><g/>", d.theme_vars.stylesheet(STYLE));
    if let Some(fish) = &d.fish {
        push_fish(&mut s, fish, d.hand_drawn);
    }
    s.push_str("</svg>");
    s
}

fn open_svg(s: &mut String, d: &LaidOutIshikawa, background: &Background) {
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    let style = |v: &str| match v {
        "" => String::new(),
        v => format!(r#" style="{}""#, escape_attr(v)),
    };
    const XMLNS: &str =
        r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;
    const ROLE: &str = r#"role="graphics-document document" aria-roledescription="ishikawa""#;
    let Some(fish) = &d.fish else {
        // mermaid leaves the element it starts with.
        let _ = write!(
            s,
            r#"<svg id="{ID}" width="100%" {XMLNS} {ROLE}{}>"#,
            style(&bg)
        );
        return;
    };
    let [x, y, w, h] = fish.view_box.map(js_num);
    if d.use_max_width {
        // The browser serializes the style's number to six digits.
        let max = format!("max-width: {}px; {bg}", css_number(fish.view_box[2]));
        let _ = write!(
            s,
            r#"<svg id="{ID}" width="100%" {XMLNS}{} viewBox="{x} {y} {w} {h}" {ROLE}>"#,
            style(max.trim_end())
        );
    } else {
        let _ = write!(
            s,
            r#"<svg id="{ID}" width="{w}" {XMLNS} height="{h}" viewBox="{x} {y} {w} {h}" {ROLE}{}>"#,
            style(&bg)
        );
    }
}

fn push_fish(s: &mut String, fish: &IshikawaFish, hand_drawn: bool) {
    s.push_str(r#"<g class="ishikawa">"#);
    if !hand_drawn {
        let _ = write!(
            s,
            concat!(
                r#"<defs><marker id="ishikawa-arrow-{ID}" viewBox="0 0 10 10" refX="0" refY="5" "#,
                r#"markerWidth="6" markerHeight="6" orient="auto">"#,
                r#"<path d="M 10 0 L 0 5 L 10 10 Z" class="ishikawa-arrow"/></marker></defs>"#,
            ),
            ID = ID
        );
        push_shape(s, &fish.spine, "ishikawa-spine", false);
    }
    let _ = write!(
        s,
        r#"<g class="ishikawa-head-group" transform="translate(0,{})">"#,
        js_num(fish.spine_y)
    );
    push_shape(s, &fish.head, "ishikawa-head", false);
    push_text(s, &fish.head_label, Some(fish.head_label_at));
    s.push_str("</g>");
    for pair in &fish.pairs {
        s.push_str(r#"<g class="ishikawa-pair">"#);
        for bone in pair {
            push_bone(s, bone);
        }
        s.push_str("</g>");
    }
    if hand_drawn {
        push_shape(s, &fish.spine, "ishikawa-spine", false);
    }
    s.push_str("</g>");
}

fn push_bone(s: &mut String, bone: &IshikawaBone) {
    let cause = bone.label_box.as_ref();
    if cause.is_none() {
        s.push_str(r#"<g class="ishikawa-sub-group">"#);
    }
    let class = match cause {
        Some(_) => "ishikawa-branch",
        None => "ishikawa-sub-branch",
    };
    push_shape(s, &bone.line, class, true);
    if let Some(arrow) = &bone.arrow {
        s.push_str("<g>");
        push_sketch(s, arrow);
        s.push_str("</g>");
    }
    if let Some(label_box) = cause {
        s.push_str(r#"<g class="ishikawa-label-group">"#);
        push_shape(s, label_box, "ishikawa-label-box", false);
    }
    push_text(s, &bone.label, None);
    s.push_str("</g>");
}

/// Write a shape, a line with an arrowhead at its start if `arrow`.
fn push_shape(s: &mut String, shape: &IshikawaShape, class: &str, arrow: bool) {
    let _ = match shape {
        IshikawaShape::Line(at) => {
            let [x1, y1, x2, y2] = at.map(js_num);
            let marker = if arrow {
                format!(r#" marker-start="url(#ishikawa-arrow-{ID})""#)
            } else {
                String::new()
            };
            write!(
                s,
                r#"<line class="{class}" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}"{marker}/>"#
            )
        }
        IshikawaShape::Rect(at) => {
            let [x, y, w, h] = at.map(js_num);
            write!(
                s,
                r#"<rect class="{class}" x="{x}" y="{y}" width="{w}" height="{h}"/>"#
            )
        }
        IshikawaShape::Path(d) => write!(s, r#"<path class="{class}" d="{d}"/>"#),
        IshikawaShape::Sketch(paths) => {
            let _ = write!(s, r#"<g class="{class}">"#);
            push_sketch(s, paths);
            write!(s, "</g>")
        }
    };
}

fn push_sketch(s: &mut String, paths: &[SketchPath]) {
    for p in paths {
        let _ = write!(
            s,
            r#"<path d="{}" stroke="{}" stroke-width="{}" fill="{}"/>"#,
            p.d,
            escape_attr(&p.stroke),
            js_num(p.stroke_width),
            escape_attr(&p.fill)
        );
    }
}

fn push_text(s: &mut String, t: &IshikawaText, at: Option<(f64, f64)>) {
    let x = js_num(t.x);
    let _ = write!(
        s,
        r#"<text class="{}" text-anchor="{}" x="{x}" y="{}""#,
        t.class,
        t.anchor,
        js_num(t.y)
    );
    if let Some((dx, dy)) = at {
        let _ = write!(
            s,
            r#" transform="translate({},{})""#,
            js_num(dx),
            js_num(dy)
        );
    }
    s.push('>');
    for (i, line) in t.lines.iter().enumerate() {
        let dy = if i == 0 { 0.0 } else { t.line_height };
        let _ = write!(s, r#"<tspan x="{x}" dy="{}""#, js_num(dy));
        if line.is_empty() {
            s.push_str("/>");
        } else {
            let _ = write!(s, ">{}</tspan>", shown(line));
        }
    }
    s.push_str("</text>");
}

#[cfg(test)]
mod tests {
    fn render(src: &str) -> String {
        crate::render_to_svg(src).unwrap()
    }

    /// A whole diagram, stylesheet included (the comparison harness ignores
    /// it), against the oracle's.
    #[test]
    fn writes_what_mermaid_does() {
        assert_eq!(
            render(
                "ishikawa-beta\n  Blurry Photo\n    Process\n      Out of focus\n    User\n      Shaky hands\n"
            ),
            include_str!("../../resources/ishikawa/two-causes.svg").trim_end()
        );
    }

    #[test]
    fn sketches_the_hand_drawn_look() {
        let svg = render("---\nconfig:\n  look: handDrawn\n---\nishikawa\n E\n A\n  a");
        assert!(!svg.contains("<marker") && !svg.contains("<line"), "{svg}");
        assert!(svg.contains(r#"<g class="ishikawa-sub-branch"><path d="M"#));
        assert!(svg.contains(r##"stroke="none" stroke-width="0" fill="#333333"/>"##));
    }

    #[test]
    fn draws_nothing_without_an_effect() {
        assert!(render("ishikawa-beta\n").ends_with("</style><g/></svg>"));
    }

    #[test]
    fn escapes_labels() {
        let svg = render("ishikawa\n E #lt;i> & <b>f</b>\n");
        assert!(svg.contains("&amp;") && !svg.contains("<b>"), "{svg}");
    }
}
