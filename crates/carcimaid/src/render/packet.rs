//! Packet diagram SVG rendering.
//!
//! [`crate::layout::packet`] places everything; this writes it out the way
//! mermaid's `packet/renderer.ts` appends it: a `<g>` per row holding each
//! block's box, its label and its bit numbers, then the title (present
//! even when empty).

use std::fmt::Write;

use super::pie::{open_svg, SvgHead};
use super::radar::shown;
use crate::layout::packet::LaidOutPacket;
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's own rules for this diagram type (see [`crate::theme`]).
const STYLE: &str = include_str!("../../resources/style/packet.css");

/// Render a laid-out packet diagram.
pub fn to_svg(p: &LaidOutPacket, background: &Background) -> String {
    let mut s = String::new();
    open_svg(
        &mut s,
        &SvgHead {
            role: "packet",
            view_x: 0.0,
            view_y: 0.0,
            width: p.width,
            height: p.height,
            use_max_width: p.use_max_width,
            acc_title: p.acc_title.as_deref(),
            acc_descr: p.acc_descr.as_deref(),
        },
        background,
    );
    let _ = write!(s, "<style>{}</style><g/>", p.theme_vars.stylesheet(STYLE));

    // `text` with its content, or self-closed when it has none.
    let text = |s: &mut String, attrs: String, content: &str| {
        if content.is_empty() {
            let _ = write!(s, "<text {attrs}/>");
        } else {
            let _ = write!(s, "<text {attrs}>{}</text>", shown(content));
        }
    };
    for row in &p.rows {
        s.push_str("<g>");
        for b in row {
            let _ = write!(
                s,
                r#"<rect x="{}" y="{}" width="{}" height="{}" class="packetBlock"/>"#,
                js_num(b.x),
                js_num(b.y),
                js_num(b.width),
                js_num(b.height)
            );
            text(
                &mut s,
                format!(
                    r#"x="{}" y="{}" class="packetLabel" dominant-baseline="middle" text-anchor="middle""#,
                    js_num(b.x + b.width / 2.0),
                    js_num(b.y + b.height / 2.0)
                ),
                &b.label,
            );
            for n in &b.bits {
                text(
                    &mut s,
                    format!(
                        r#"x="{}" y="{}" class="packetByte {}" dominant-baseline="auto" text-anchor="{}""#,
                        js_num(n.x),
                        js_num(n.y),
                        n.class,
                        n.anchor
                    ),
                    &n.text,
                );
            }
        }
        s.push_str("</g>");
    }
    text(
        &mut s,
        format!(
            r#"x="{}" y="{}" dominant-baseline="middle" text-anchor="middle" class="packetTitle""#,
            js_num(p.title_x),
            js_num(p.title_y)
        ),
        &p.title,
    );
    s.push_str("</svg>");
    s
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn renders_a_packet() {
        let svg = render_to_svg("packet\n  title Hello world\n  0-10: \"hello\"\n").unwrap();
        assert!(svg.contains(r#"aria-roledescription="packet""#));
        assert!(svg.contains(r#"viewBox="0 0 1026 94""#));
        assert!(svg.contains(
            r#"<g><rect x="1" y="15" width="347" height="32" class="packetBlock"/><text x="174.5" y="31" class="packetLabel" dominant-baseline="middle" text-anchor="middle">hello</text><text x="1" y="13" class="packetByte start" dominant-baseline="auto" text-anchor="start">0</text><text x="348" y="13" class="packetByte end" dominant-baseline="auto" text-anchor="end">10</text></g>"#
        ));
        assert!(svg.ends_with(r#"<text x="513" y="70.5" dominant-baseline="middle" text-anchor="middle" class="packetTitle">Hello world</text></svg>"#));
        assert!(svg.contains("#my-svg .packetBlock{stroke:black;stroke-width:1;fill:#efefef;}"));
    }
}
