//! Git-graph SVG rendering.
//!
//! [`crate::layout::git`] builds the whole element tree (it has to, since
//! mermaid measures what it draws as it goes); this writes it out under the
//! root `<svg>` with mermaid's git stylesheet for the theme.

use std::fmt::Write;

use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::git::{js, El, LaidOutGit};
use crate::Background;

/// mermaid's git-graph stylesheet per theme, as the oracle emits it (for the
/// root id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/git/default.css"),
        Theme::Base => include_str!("../../resources/git/base.css"),
        Theme::Forest => include_str!("../../resources/git/forest.css"),
        Theme::Dark => include_str!("../../resources/git/dark.css"),
        Theme::Neutral => include_str!("../../resources/git/neutral.css"),
    }
}

/// Render a laid-out git graph.
pub fn to_svg(g: &LaidOutGit, background: &Background) -> String {
    let (vx, vy, vw, vh) = g.view_box;
    let mut s = String::new();
    let mut aria = String::new();
    if g.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if g.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{id}" width="{vw}" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{vh}" "#,
            r#"viewBox="{vx} {vy} {vw} {vh}" role="graphics-document document" "#,
            r#"aria-roledescription="gitGraph"{aria}{bg}>"#,
        ),
        id = ID,
        vw = js(vw),
        vh = js(vh),
        vx = js(vx),
        vy = js(vy),
        aria = aria,
        bg = super::background_attr(background),
    );
    if let Some(t) = &g.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &g.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    s.push_str("<style>");
    s.push_str(stylesheet(g.theme));
    s.push_str("</style>");
    for (i, e) in g.elements.iter().enumerate() {
        write_el(&mut s, e);
        // Every theme but `default` has a gradient, which mermaid's git
        // renderer appends in its own `<defs>` right after the leading `<g/>`.
        if i == 0 {
            if let Some((stop0, stop1)) = g.theme.palette().gradient_stops {
                let _ = write!(
                    s,
                    concat!(
                        r#"<defs><linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" "#,
                        r#"x1="0%" y1="0%" x2="100%" y2="0%">"#,
                        r#"<stop offset="0%" stop-color="{s0}" stop-opacity="1"/>"#,
                        r#"<stop offset="100%" stop-color="{s1}" stop-opacity="1"/>"#,
                        r#"</linearGradient></defs>"#,
                    ),
                    id = ID,
                    s0 = stop0,
                    s1 = stop1,
                );
            }
        }
    }
    s.push_str("</svg>");
    s
}

fn write_el(s: &mut String, e: &El) {
    s.push('<');
    s.push_str(e.tag);
    for (name, value) in &e.attrs {
        // The DOM serialiser writes a newline in an attribute as `&#10;`.
        let _ = write!(s, r#" {name}="{}""#, escape(value).replace('\n', "&#10;"));
    }
    if e.children.is_empty() && e.text.is_none() {
        s.push_str("/>");
        return;
    }
    s.push('>');
    if let Some(t) = &e.text {
        s.push_str(&escape_text(t));
    }
    for c in &e.children {
        write_el(s, c);
    }
    let _ = write!(s, "</{}>", e.tag);
}

/// Escape element text the way the DOM serialiser does (`&`, `<`, `>`).
fn escape_text(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn renders_a_simple_graph() {
        let svg = render_to_svg("gitGraph\n  commit id: \"A\"\n  commit id: \"B\"\n").unwrap();
        assert!(svg.contains(r#"aria-roledescription="gitGraph""#));
        assert!(svg.contains(r#"<circle cx="10" cy="-2" r="10" class="commit A commit0"/>"#));
        assert!(svg.contains(r#"<path d="M 10 -2 L 60 -2" class="arrow arrow0"/>"#));
        assert!(svg.contains(">main</tspan>"));
        assert!(!svg.contains("<defs>"));
    }

    #[test]
    fn themed_graphs_carry_the_gradient_defs() {
        // The oracle's output for `theme: dark`: the gradient sits in its own
        // `<defs>` between the leading `<g/>` and the first `g.commit-bullets`.
        let svg = render_to_svg("---\nconfig:\n  theme: dark\n---\ngitGraph\n  commit\n").unwrap();
        assert!(svg.contains(concat!(
            r#"</style><g/><defs><linearGradient id="my-svg-gradient" gradientUnits="objectBoundingBox" "#,
            r##"x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="#cccccc" stop-opacity="1"/>"##,
            r#"<stop offset="100%" stop-color="hsl(180, 0%, 18.3529411765%)" stop-opacity="1"/>"#,
            r#"</linearGradient></defs><g class="commit-bullets"/>"#,
        )));
    }
}
