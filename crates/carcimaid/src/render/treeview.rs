//! Tree view SVG rendering.
//!
//! [`crate::layout::treeview`] places everything; this writes it out as
//! mermaid's `treeView/renderer.ts` appends it: one group with each name, the
//! line in front of it, and the line down its children after them.

use std::fmt::Write;

use super::pie::{open_svg, SvgHead};
use super::radar::shown;
use crate::layout::treeview::{LaidOutTreeView, TreeViewItem};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's tree view stylesheet, its colours left as `${variable}`s.
const STYLE: &str = include_str!("../../resources/treeview/style.css");

/// Render a laid-out tree view.
pub fn to_svg(t: &LaidOutTreeView, background: &Background) -> String {
    let mut s = String::new();
    open_svg(
        &mut s,
        &SvgHead {
            role: "treeView",
            // A line at 0 is half to the left of it.
            view_x: -t.line_thickness / 2.0,
            view_y: 0.0,
            width: t.width,
            height: t.height,
            use_max_width: t.use_max_width,
            acc_title: t.acc_title.as_deref(),
            acc_descr: t.acc_descr.as_deref(),
        },
        background,
    );
    let _ = write!(s, "<style>{}</style><g/>", stylesheet(t));
    s.push_str(r#"<g class="tree-view">"#);
    let thickness = js_num(t.line_thickness);
    for item in &t.items {
        match item {
            TreeViewItem::Label { x, y, name } => {
                let _ = write!(
                    s,
                    r#"<text dominant-baseline="middle" class="treeView-node-label" x="{}" y="{}""#,
                    js_num(*x),
                    js_num(*y)
                );
                if name.is_empty() {
                    s.push_str("/>");
                } else {
                    let _ = write!(s, ">{}</text>", shown(name));
                }
            }
            TreeViewItem::Line(at) => {
                let [x1, y1, x2, y2] = at.map(js_num);
                let _ = write!(
                    s,
                    concat!(
                        r#"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" "#,
                        r#"stroke-width="{thickness}" class="treeView-node-line"/>"#,
                    ),
                    x1 = x1,
                    y1 = y1,
                    x2 = x2,
                    y2 = y2,
                    thickness = thickness,
                );
            }
        }
    }
    s.push_str("</g></svg>");
    s
}

fn stylesheet(t: &LaidOutTreeView) -> String {
    let mut template = STYLE.to_string();
    for (property, name, value) in [
        ("font-size", "labelFontSize", &t.label_font_size),
        ("fill", "labelColor", &t.label_color),
        ("stroke", "lineColor", &t.line_color),
    ] {
        // A declaration without a value is left out, as mermaid's CSS
        // preprocessor does.
        let declaration = if value.is_empty() {
            String::new()
        } else {
            format!("{property}:{};", value.replace('&', "&amp;"))
        };
        template = template.replace(&format!("{property}:${{treeView.{name}}};"), &declaration);
    }
    t.theme_vars.stylesheet(&template)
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
                "treeView-beta\n    \"packages\"\n        \"mermaid\"\n            \"src\"\n        \"parser\"\n"
            ),
            include_str!("../../resources/treeview/packages.svg").trim_end()
        );
    }

    #[test]
    fn styles_from_the_theme_variables() {
        let svg = render("---\nconfig:\n  themeVariables:\n    treeView:\n      labelFontSize: 20px\n      labelColor: '#f00'\n      lineColor: ''\n---\ntreeView-beta\n");
        assert!(svg.contains(".treeView-node-label{font-size:20px;fill:#f00;}"));
        assert!(!svg.contains("${"), "{svg}");
        assert!(svg.contains(r#"y="17">/</text>"#), "{svg}");
    }

    #[test]
    fn blank_names_have_no_height() {
        let svg = render("treeView-beta\n\"\"\n\" \"");
        assert!(svg.contains(r#"viewBox="-0.5 0 25 49""#), "{svg}");
        assert!(svg.contains(r#"y="34"/>"#) && svg.contains(r#"y="44"> </text>"#));
    }
}
