//! Venn diagram SVG rendering.
//!
//! [`crate::layout::venn`] places everything; this writes it out as
//! mermaid's `vennRenderer.ts` leaves it: the title, then a group with an
//! area per set and union (its shape and its label) and the `text` nodes,
//! which are HTML whatever the configuration.

use std::fmt::Write;

use super::escape_attr;
use super::pie::{open_svg, SvgHead};
use super::radar::shown;
use crate::layout::venn::{LaidOutVenn, VennNodes, VennShape};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's venn stylesheet, its colours left as `${variable}`s.
const STYLE: &str = include_str!("../../resources/style/venn.css");

/// The inline style of a `text` node.
const NODE_STYLE: &str = concat!(
    "display: flex; width: 100%; height: 100%; white-space: normal; ",
    "align-items: center; justify-content: center; text-align: center; ",
    "overflow-wrap: normal; word-break: normal;",
);

/// Render a laid-out venn diagram.
pub fn to_svg(v: &LaidOutVenn, background: &Background) -> String {
    let mut s = String::new();
    open_svg(
        &mut s,
        &SvgHead {
            role: "venn",
            view_x: 0.0,
            view_y: 0.0,
            width: v.width,
            height: v.height,
            use_max_width: v.use_max_width,
            acc_title: None,
            acc_descr: None,
        },
        background,
    );
    let _ = write!(s, "<style>{}</style><g/>", v.theme_vars.stylesheet(STYLE));

    if !v.title.is_empty() {
        let size = js_num(32.0 * v.scale);
        let _ = write!(
            s,
            concat!(
                r#"<text class="venn-title" font-size="{size}px" text-anchor="middle" "#,
                r#"dominant-baseline="middle" x="50%" y="{size}" style="{style}">{title}</text>"#,
            ),
            size = size,
            style = escape_attr(&v.title_style),
            title = shown(&v.title),
        );
    }
    let _ = write!(
        s,
        r#"<g transform="translate(0, {})">"#,
        js_num(v.title_height)
    );
    for a in &v.areas {
        let _ = write!(
            s,
            r#"<g class="venn-area {}" data-venn-sets="{}">"#,
            a.class,
            attr(&a.sets)
        );
        match &a.shape {
            VennShape::Path { d, style } => {
                let _ = write!(
                    s,
                    r#"<path d="{}" style="{}"/>"#,
                    d.replace('\n', "&#10;"),
                    escape_attr(style)
                );
            }
            VennShape::Sketch(paths) => {
                s.push_str("<g>");
                for p in paths {
                    let _ = write!(
                        s,
                        r#"<path d="{}" stroke="{}" stroke-width="{}" fill="none"/>"#,
                        p.d,
                        escape_attr(&p.stroke),
                        js_num(p.stroke_width)
                    );
                }
                s.push_str("</g>");
            }
        }
        let (x, y) = (js_num(a.at.0), js_num(a.at.1));
        let _ = write!(
            s,
            r#"<text class="label" text-anchor="middle" dy=".35em" x="{x}" y="{y}" style="{}">"#,
            escape_attr(&a.label_style)
        );
        let _ = write!(s, r#"<tspan x="{x}" y="{y}" dy="0.35em""#);
        close(&mut s, &a.label, "tspan");
        s.push_str("</text></g>");
    }
    if let Some(groups) = &v.nodes {
        s.push_str(r#"<g class="venn-text-nodes""#);
        if groups.is_empty() {
            s.push_str("/>");
        } else {
            s.push('>');
            for g in groups {
                push_nodes(&mut s, g, v);
            }
            s.push_str("</g>");
        }
    }
    s.push_str("</g></svg>");
    s
}

/// An attribute's value with the entity placeholders in it decoded.
fn attr(v: &str) -> String {
    shown(v).replace('"', "&quot;").replace('\n', "&#10;")
}

/// The end of the open tag `tag` with `text` in it.
fn close(s: &mut String, text: &str, tag: &str) {
    if text.is_empty() {
        s.push_str("/>");
    } else {
        let _ = write!(s, ">{}</{tag}>", shown(text));
    }
}

fn push_nodes(s: &mut String, g: &VennNodes, v: &LaidOutVenn) {
    let n = |x: f64| js_num(x * v.scale);
    let _ = write!(s, r#"<g class="venn-text-area" font-size="{}px">"#, n(40.0));
    if v.debug {
        let _ = write!(
            s,
            concat!(
                r#"<circle class="venn-text-debug-circle" cx="{}" cy="{}" r="{}" fill="none" "#,
                r#"stroke="purple" stroke-width="{}" stroke-dasharray="{} {}"/>"#,
            ),
            js_num(g.centre.0),
            js_num(g.centre.1),
            js_num(g.radius),
            n(1.5),
            n(6.0),
            n(4.0),
        );
    }
    for node in &g.nodes {
        if v.debug {
            let [x, y, w, h] = node.cell.map(js_num);
            let _ = write!(
                s,
                concat!(
                    r#"<rect class="venn-text-debug-cell" x="{}" y="{}" width="{}" height="{}" "#,
                    r#"fill="none" stroke="teal" stroke-width="{}" stroke-dasharray="{} {}"/>"#,
                ),
                x,
                y,
                w,
                h,
                n(1.0),
                n(4.0),
                n(3.0),
            );
        }
        let _ = write!(
            s,
            concat!(
                r#"<foreignObject class="venn-text-node-fo" width="{}" height="{}" "#,
                r#"x="{}" y="{}" overflow="visible">"#,
                r#"<span class="venn-text-node" xmlns="http://www.w3.org/1999/xhtml" style="{}"#,
            ),
            js_num(node.width),
            js_num(node.height),
            js_num(node.x),
            js_num(node.y),
            NODE_STYLE,
        );
        if let Some(c) = &node.color {
            let _ = write!(s, " color: {};", escape_attr(c));
        }
        // An HTML element is never self-closed.
        let _ = write!(s, r#"">{}</span></foreignObject>"#, shown(&node.text));
    }
    s.push_str("</g>");
}

#[cfg(test)]
mod tests {
    fn render(src: &str) -> crate::Result<String> {
        crate::render_to_svg(src)
    }

    /// A whole diagram, stylesheet included (the comparison harness ignores
    /// it), against the oracle's.
    #[test]
    fn writes_what_mermaid_does() {
        assert_eq!(
            render("venn-beta\n  set A\n").unwrap(),
            include_str!("../../resources/venn/single-set.svg").trim_end()
        );
    }

    #[test]
    fn keeps_only_the_styles_the_browser_reads() {
        let svg = render(
            "venn-beta\nset A\nstyle A fill:tomato, stroke:nope, stroke-width:\"4 px\", fill-opacity:\"40%\"",
        )
        .unwrap();
        assert!(
            svg.contains("style=\"fill-opacity: 0.4; fill: tomato; stroke-opacity: 0.95;\""),
            "{svg}"
        );
    }

    #[test]
    fn needs_a_set() {
        assert!(render("venn-beta\n").is_err());
    }
}
