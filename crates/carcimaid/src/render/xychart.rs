//! xychart SVG rendering.
//!
//! [`crate::layout::xychart`] produces mermaid's drawable elements; this
//! writes them out the way `xychartRenderer.ts` does: a `g.main` holding the
//! background rect, then each element under its group path (groups are
//! created on first use, so their order is the order elements first name
//! them), followed by the empty `g.mermaid-tmp-group` mermaid measured text
//! in.

use std::fmt::Write;

use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::xychart::{js_num, DrawableKind, LaidOutXyChart};
use crate::Background;

/// mermaid's xychart stylesheet per theme, as the oracle emits it (for the
/// root id `my-svg`). xycharts style everything with attributes, so this is
/// only the stylesheet every diagram carries.
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/xychart/default.css"),
        Theme::Base => include_str!("../../resources/xychart/base.css"),
        Theme::Forest => include_str!("../../resources/xychart/forest.css"),
        Theme::Dark => include_str!("../../resources/xychart/dark.css"),
        Theme::Neutral => include_str!("../../resources/xychart/neutral.css"),
    }
}

/// A `<g>` under construction: its class and its content, children in order.
struct Group {
    class: String,
    content: String,
    children: Vec<Group>,
}

impl Group {
    fn new(class: &str) -> Group {
        Group {
            class: class.to_string(),
            content: String::new(),
            children: Vec::new(),
        }
    }

    /// The group at `path` below this one, created where missing.
    fn at(&mut self, path: &[String]) -> &mut Group {
        let Some((first, rest)) = path.split_first() else {
            return self;
        };
        let i = match self.children.iter().position(|g| g.class == *first) {
            Some(i) => i,
            None => {
                self.children.push(Group::new(first));
                self.children.len() - 1
            }
        };
        self.children[i].at(rest)
    }

    fn write(&self, s: &mut String) {
        if self.content.is_empty() && self.children.is_empty() {
            let _ = write!(s, r#"<g class="{}"/>"#, escape(&self.class));
            return;
        }
        let _ = write!(s, r#"<g class="{}">"#, escape(&self.class));
        s.push_str(&self.content);
        for c in &self.children {
            c.write(s);
        }
        s.push_str("</g>");
    }
}

/// Render a laid-out xychart.
pub fn to_svg(c: &LaidOutXyChart, background: &Background) -> String {
    let mut s = String::new();
    let mut aria = String::new();
    if c.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if c.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let bg = match background {
        Background::Default => " background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(col) => format!(" background-color: {};", escape(col)),
    };
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{id}" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" style="max-width: {w}px;{bg}" "#,
            r#"viewBox="0 0 {w} {h}" role="graphics-document document" "#,
            r#"aria-roledescription="xychart"{aria}>"#,
        ),
        id = ID,
        w = js_num(c.width),
        h = js_num(c.height),
        bg = bg,
        aria = aria,
    );
    if let Some(t) = &c.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &c.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    s.push_str("<style>");
    s.push_str(stylesheet(c.theme));
    s.push_str("</style><g/>");

    let mut main = Group::new("main");
    let _ = write!(
        main.content,
        r#"<rect width="{}" height="{}" class="background" fill="{}"/>"#,
        js_num(c.width),
        js_num(c.height),
        escape(&c.background),
    );
    for shape in &c.shapes {
        let empty = match &shape.kind {
            DrawableKind::Rects(r, _) => r.is_empty(),
            DrawableKind::Texts(t) => t.is_empty(),
            DrawableKind::Paths(p) => p.is_empty(),
        };
        if empty {
            continue;
        }
        let g = main.at(&shape.groups);
        let out = &mut g.content;
        match &shape.kind {
            DrawableKind::Rects(rects, labels) => {
                for r in rects {
                    let y =
                        r.y.map_or(String::new(), |y| format!(r#" y="{}""#, js_num(y)));
                    let _ = write!(
                        out,
                        r#"<rect x="{}"{y} width="{}" height="{}" fill="{}" stroke="{}" stroke-width="{}"/>"#,
                        js_num(r.x),
                        js_num(r.width),
                        js_num(r.height),
                        escape(&r.fill),
                        escape(&r.stroke),
                        js_num(r.stroke_width),
                    );
                }
                for l in labels {
                    let _ = write!(
                        out,
                        r#"<text x="{}" y="{}" text-anchor="{}" dominant-baseline="{}" fill="{}" font-size="{}">{}</text>"#,
                        js_num(l.x),
                        js_num(l.y),
                        l.anchor,
                        l.baseline,
                        escape(&l.fill),
                        escape(&l.font_size),
                        escape_text(&l.text),
                    );
                }
            }
            DrawableKind::Texts(texts) => {
                for t in texts {
                    let _ = write!(
                        out,
                        r#"<text x="0" y="0" fill="{}" font-size="{}" dominant-baseline="{}" text-anchor="{}" transform="translate({}, {}) rotate({})">{}</text>"#,
                        escape(&t.fill),
                        js_num(t.font_size),
                        t.baseline,
                        t.anchor,
                        js_num(t.x),
                        js_num(t.y),
                        js_num(t.rotation),
                        escape_text(&t.text),
                    );
                }
            }
            DrawableKind::Paths(paths) => {
                for p in paths {
                    let _ = write!(
                        out,
                        r#"<path d="{}" fill="none" stroke="{}" stroke-width="{}"/>"#,
                        escape(&p.d),
                        escape(&p.stroke),
                        js_num(p.stroke_width),
                    );
                }
            }
        }
    }
    main.write(&mut s);
    s.push_str(r#"<g class="mermaid-tmp-group"/></svg>"#);
    s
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
    fn renders_a_line_chart() {
        let svg = render_to_svg("xychart\n  line [10, 30, 20]\n").unwrap();
        assert!(svg.contains(r#"aria-roledescription="xychart""#));
        assert!(svg.contains(r#"viewBox="0 0 700 500""#));
        assert!(svg.contains(
            r#"<rect width="700" height="500" class="background" fill="white"/><g class="plot"><g class="line-plot-0"><path d="M"#
        ));
        assert!(svg.ends_with(r#"<g class="mermaid-tmp-group"/></svg>"#));
    }
}
