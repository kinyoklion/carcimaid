//! Sankey SVG rendering.
//!
//! [`crate::layout::sankey`] places everything; this writes it out the way
//! mermaid's `sankeyRenderer.ts` appends it: the node rectangles, then
//! their labels (twice each for `labelStyle: outlined`), then the links,
//! each in its own group with its gradient.

use std::fmt::Write;

use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::sankey::{LaidOutSankey, SankeyStroke};
use crate::layout::xychart::js_num;
use crate::Background;

/// The sankey rules of mermaid's stylesheet for `theme`: its `styles.js`
/// with the theme's `fontFamily`, `mainBkg` and `textColor`.
fn sankey_css(theme: Theme) -> String {
    let (main_bkg, text_color) = match theme {
        Theme::Default => ("#ECECFF", "#333"),
        Theme::Base => ("#fff4dd", "#333"),
        Theme::Dark => ("#1f2020", "#ccc"),
        Theme::Forest => ("#cde498", "#000000"),
        Theme::Neutral => ("#eee", "#000000"),
    };
    let font = r#""trebuchet ms",verdana,arial,sans-serif"#;
    format!(
        concat!(
            "#{id} .label{{font-family:{font};}}",
            "#{id} .node-labels{{font-family:{font};}}",
            "#{id} .sankey-label-bg{{stroke:{bkg};stroke-width:4px;stroke-linejoin:round;",
            "paint-order:stroke;}}",
            "#{id} .sankey-label-fg{{fill:{text};}}",
            "#{id} .node rect{{shape-rendering:crispEdges;}}",
            "#{id} .link{{fill:none;stroke-opacity:0.5;mix-blend-mode:multiply;}}",
        ),
        id = ID,
        font = font,
        bkg = main_bkg,
        text = text_color,
    )
}

/// Text content as the browser serialises it.
fn text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Render a laid-out sankey diagram.
pub fn to_svg(d: &LaidOutSankey, background: &Background, librsvg: bool) -> String {
    let mut s = String::new();
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    let (vx, vy, vw, vh) = d.view_box;
    let view_box = format!(
        "{} {} {} {}",
        js_num(vx),
        js_num(vy),
        js_num(vw),
        js_num(vh)
    );
    if d.use_max_width {
        let mw = super::mindmap::css_number(vw);
        let style = if bg.is_empty() {
            format!("max-width: {mw}px;")
        } else {
            format!("max-width: {mw}px; {bg}")
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="{ID}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" style="{style}" "#,
                r#"viewBox="{vb}" role="graphics-document document" "#,
                r#"aria-roledescription="sankey">"#,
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
                r#"aria-roledescription="sankey"{style}>"#,
            ),
            ID = ID,
            w = js_num(vw),
            h = js_num(vh),
            vb = view_box,
            style = style,
        );
    }

    // The stylesheet the other charts share, with the sankey rules where
    // mermaid puts a diagram's own.
    let common = super::radar::stylesheet(d.theme);
    let split = common
        .find(&format!("#{ID} .node .neo-node"))
        .unwrap_or(common.len());
    s.push_str("<style>");
    s.push_str(&common[..split]);
    s.push_str(&sankey_css(d.theme));
    s.push_str(&common[split..]);
    s.push_str("</style><g/>");

    s.push_str(r#"<g class="nodes">"#);
    for (i, n) in d.nodes.iter().enumerate() {
        let (x, y) = (js_num(n.x0), js_num(n.y0));
        let _ = write!(
            s,
            concat!(
                r#"<g class="node" id="node-{i}" transform="translate({x},{y})" x="{x}" y="{y}">"#,
                r#"<rect height="{h}" width="{w}" fill="{fill}"/></g>"#,
            ),
            i = i + 1,
            x = x,
            y = y,
            h = js_num(n.y1 - n.y0),
            w = js_num(n.x1 - n.x0),
            fill = escape(&n.fill),
        );
    }
    s.push_str("</g>");

    s.push_str(r#"<g class="node-labels" font-size="14">"#);
    let classes: &[Option<&str>] = if d.outlined_labels {
        &[Some("sankey-label-bg"), Some("sankey-label-fg")]
    } else {
        &[None]
    };
    let dy = if d.show_values { "0em" } else { "0.35em" };
    for class in classes {
        for n in &d.nodes {
            let l = &n.label;
            s.push_str("<text");
            if let Some(c) = class {
                let _ = write!(s, r#" class="{c}""#);
            }
            let _ = write!(
                s,
                r#" x="{}" y="{}" dy="{dy}" text-anchor="{}">"#,
                js_num(l.x),
                js_num(l.y),
                if l.end { "end" } else { "start" }
            );
            if librsvg {
                // It drops the line break before the value, where a browser
                // shows a space.
                s.push_str(&text(&l.text.replace('\n', " ")));
            } else {
                s.push_str(&text(&l.text));
            }
            s.push_str("</text>");
        }
    }
    s.push_str("</g>");

    s.push_str(r#"<g class="links" fill="none" stroke-opacity="0.5">"#);
    // Gradient ids continue the count the node ids started.
    let mut uid = d.nodes.len();
    for l in &d.links {
        s.push_str(r#"<g class="link" style="mix-blend-mode: multiply;">"#);
        let stroke = match &l.stroke {
            SankeyStroke::Gradient { x1, x2, from, to } => {
                uid += 1;
                let id = format!("linearGradient-{uid}");
                let _ = write!(
                    s,
                    concat!(
                        r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" "#,
                        r#"x1="{x1}" x2="{x2}"><stop offset="0%" stop-color="{from}"/>"#,
                        r#"<stop offset="100%" stop-color="{to}"/></linearGradient>"#,
                    ),
                    id = id,
                    x1 = js_num(*x1),
                    x2 = js_num(*x2),
                    from = escape(from),
                    to = escape(to),
                );
                format!("url(#{id})")
            }
            SankeyStroke::Color(c) => c.clone(),
        };
        let _ = write!(
            s,
            r#"<path d="{}" stroke="{}" stroke-width="{}"/></g>"#,
            l.d,
            escape(&stroke),
            js_num(l.width)
        );
    }
    s.push_str("</g></svg>");
    s
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn renders_a_diagram() {
        let svg = render_to_svg("sankey\na,b,10\nb,c,20\n").unwrap();
        assert!(svg.contains(r#"aria-roledescription="sankey""#));
        assert!(svg.contains(r#"viewBox="0 0 600 400""#));
        assert!(svg.contains(
            r##"<g class="node" id="node-2" transform="translate(295,0)" x="295" y="0"><rect height="400" width="10" fill="#f28e2c"/></g>"##
        ));
        assert!(
            svg.contains("<text x=\"584\" y=\"200\" dy=\"0em\" text-anchor=\"end\">c\n20</text>")
        );
        assert!(svg.contains(
            r##"<path d="M305,200C447.5,200,447.5,200,590,200" stroke="url(#linearGradient-5)" stroke-width="400"/>"##
        ));
    }

    #[test]
    fn leaves_empty_shapes_out_of_the_view_box() {
        let svg = render_to_svg("sankey\na,b,0\n").unwrap();
        assert!(svg.contains(r#"width="568" "#), "{svg}");
        assert!(
            svg.contains(r#"height="16" viewBox="16 -13 568 16""#),
            "{svg}"
        );
    }

    #[test]
    fn rejects_circular_links() {
        assert!(render_to_svg("sankey\na,b,1\nb,a,1\n").is_err());
    }
}
