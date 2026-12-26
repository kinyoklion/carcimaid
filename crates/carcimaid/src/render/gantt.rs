//! Gantt chart SVG rendering.
//!
//! Writes [`crate::layout::gantt`]'s shapes the way `ganttRenderer.js` builds
//! them: the excluded days, the d3 axis (or two), the row backgrounds, the
//! task bars and then their labels, the section titles, the today marker and
//! the title, each in its own group.

use std::fmt::Write;

use super::{background_attr, escape, round, ID};
use crate::layout::gantt::{Axis, LaidOutGantt, TaskShape};
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's gantt stylesheet, its colours left as `${variable}`s.
const STYLE: &str = include_str!("../../resources/gantt/style.css");

/// mermaid turns a milestone's square into a diamond with a CSS transform, which
/// relies on the element's `transform-origin` attribute. librsvg knows no
/// `transform-origin` and turns the square about the corner of the chart
/// instead. So each milestone gets a rule of its own with the same transform
/// written about its centre, which draws the same everywhere. (A `transform`
/// attribute would do too, but mermaid's elements have none.)
fn milestone_rules(s: &mut String, tasks: &[TaskShape]) {
    // `rotate(45deg) scale(0.8, 0.8)`
    const A: f64 = 0.8 * std::f64::consts::FRAC_1_SQRT_2;
    for t in tasks {
        let milestone = t.class.split(' ').any(|c| c == "milestone");
        // Tasks can share an id, and a rule would then place them all alike.
        if !milestone || tasks.iter().filter(|o| o.id == t.id).count() > 1 {
            continue;
        }
        let (cx, cy) = (t.x + t.width / 2.0, t.y + t.height / 2.0);
        let _ = write!(
            s,
            "#{ID} #{ID}-{}{{transform:matrix({A:.6},{A:.6},-{A:.6},{A:.6},{},{});transform-origin:0 0;}}",
            css_ident(&t.id),
            round(cx - A * cx + A * cy),
            round(cy - A * cx - A * cy),
        );
    }
}

/// `id` as part of a CSS identifier.
fn css_ident(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii() {
            out.push(c);
        } else {
            let _ = write!(out, "\\{:x} ", c as u32);
        }
    }
    out
}

/// Escape element text the way the DOM serialiser does (`&`, `<`, `>`).
fn escape_text(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `<g>` around `content`, or `<g/>` when it is empty.
fn group(s: &mut String, content: &str) {
    if content.is_empty() {
        s.push_str("<g/>");
    } else {
        let _ = write!(s, "<g>{content}</g>");
    }
}

fn axis(s: &mut String, a: &Axis) {
    let _ = write!(
        s,
        concat!(
            r#"<g class="grid" transform="translate({}, {})" fill="none" font-size="10" "#,
            r#"font-family="sans-serif" text-anchor="middle">"#,
            r#"<path class="domain" stroke="currentColor" d="{}"/>"#
        ),
        js_num(a.x),
        js_num(a.y),
        a.domain,
    );
    let k = if a.top { -1.0 } else { 1.0 };
    let spacing = a.tick_size.max(0.0) + 3.0;
    let dy = if a.top { "0em" } else { "1em" };
    for (x, label) in &a.ticks {
        let _ = write!(
            s,
            concat!(
                r#"<g class="tick" opacity="1" transform="translate({},0)">"#,
                r#"<line stroke="currentColor" y2="{}"/>"#,
                r##"<text fill="#000" y="{}" dy="{}" stroke="none" font-size="10" "##,
                r#"style="text-anchor: middle;">{}</text></g>"#
            ),
            js_num(x + 0.5),
            js_num(k * a.tick_size),
            js_num(k * spacing),
            dy,
            escape_text(label),
        );
    }
    s.push_str("</g>");
}

/// Render a laid-out gantt chart.
pub fn to_svg(c: &LaidOutGantt, background: &Background) -> String {
    let mut s = String::new();
    let mut aria = String::new();
    if c.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if c.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{id}" width="{w}" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {w} {h}" height="{h}" "#,
            r#"role="graphics-document document" aria-roledescription="gantt"{aria}{bg}>"#,
        ),
        id = ID,
        w = js_num(c.width),
        h = js_num(c.height),
        aria = aria,
        bg = background_attr(background),
    );
    if let Some(t) = &c.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &c.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    s.push_str("<style>");
    s.push_str(&c.theme_vars.stylesheet(STYLE));
    milestone_rules(&mut s, &c.tasks);
    s.push_str("</style><g/>");

    if let Some(rects) = &c.excludes {
        let mut g = String::new();
        for r in rects {
            let _ = write!(
                g,
                r#"<rect id="{ID}-exclude-{}" x="{}" y="{}" width="{}" height="{}" transform-origin="{}" class="exclude-range"/>"#,
                escape(&r.date),
                js_num(r.x),
                js_num(r.y),
                js_num(r.width),
                js_num(r.height),
                r.origin,
            );
        }
        group(&mut s, &g);
    }

    axis(&mut s, &c.bottom_axis);
    if let Some(top) = &c.top_axis {
        axis(&mut s, top);
    }

    let mut g = String::new();
    for r in &c.rows {
        let _ = write!(
            g,
            r#"<rect x="0" y="{}" width="{}" height="{}" class="{}"/>"#,
            js_num(r.y),
            js_num(r.width),
            js_num(r.height),
            escape(&r.class),
        );
    }
    group(&mut s, &g);

    let mut g = String::new();
    for t in &c.tasks {
        let _ = write!(
            g,
            r#"<rect id="{ID}-{}" rx="3" ry="3" x="{}" y="{}" width="{}" height="{}" transform-origin="{}" class="{}"/>"#,
            escape(&t.id),
            js_num(t.x),
            js_num(t.y),
            js_num(t.width),
            js_num(t.height),
            t.origin,
            escape(&t.class),
        );
    }
    let font = js_num(c.font_size);
    for t in &c.tasks {
        let _ = write!(
            g,
            r#"<text id="{ID}-{}-text" font-size="{font}" x="{}" y="{}" text-height="{}" class="{}""#,
            escape(&t.id),
            js_num(t.text_x),
            js_num(t.text_y),
            js_num(c.bar_height),
            escape(&t.text_class),
        );
        if t.text.is_empty() {
            g.push_str("/>");
        } else {
            let _ = write!(g, ">{}</text>", escape_text(&t.text));
        }
    }
    group(&mut s, &g);

    let mut g = String::new();
    let section_font = js_num(c.section_font_size);
    for t in &c.section_titles {
        let _ = write!(
            g,
            r#"<text dy="{}" x="10" y="{}" font-size="{section_font}" class="{}">"#,
            t.dy,
            js_num(t.y),
            escape(&t.class),
        );
        for (j, row) in t.rows.iter().enumerate() {
            let dy = if j > 0 { r#" dy="1em""# } else { "" };
            if row.is_empty() {
                let _ = write!(g, r#"<tspan alignment-baseline="central" x="10"{dy}/>"#);
            } else {
                let _ = write!(
                    g,
                    r#"<tspan alignment-baseline="central" x="10"{dy}>{}</tspan>"#,
                    escape_text(row)
                );
            }
        }
        g.push_str("</text>");
    }
    group(&mut s, &g);

    if let Some(t) = &c.today {
        let style = t
            .style
            .as_ref()
            .map_or(String::new(), |st| format!(r#" style="{}""#, escape(st)));
        let _ = write!(
            s,
            r#"<g class="today"><line x1="{x}" x2="{x}" y1="{}" y2="{}" class="today"{style}/></g>"#,
            js_num(t.y1),
            js_num(t.y2),
            x = js_num(t.x),
        );
    }

    let _ = write!(
        s,
        r#"<text x="{}" y="{}" class="titleText""#,
        js_num(c.title_x),
        js_num(c.title_y)
    );
    if c.title.is_empty() {
        s.push_str("/>");
    } else {
        let _ = write!(s, ">{}</text>", escape_text(&c.title));
    }
    s.push_str("</svg>");
    s
}

#[cfg(test)]
mod tests {
    use super::STYLE;
    use crate::ir::Theme;
    use crate::theme::ThemeVariables;
    use crate::{render_to_svg_with, RenderOptions};

    /// The stylesheets the oracle emits for each theme, byte for byte.
    #[test]
    fn stylesheet_is_mermaids() {
        for (theme, want) in [
            (
                Theme::Default,
                include_str!("../../resources/gantt/default.css"),
            ),
            (Theme::Base, include_str!("../../resources/gantt/base.css")),
            (
                Theme::Forest,
                include_str!("../../resources/gantt/forest.css"),
            ),
            (Theme::Dark, include_str!("../../resources/gantt/dark.css")),
            (
                Theme::Neutral,
                include_str!("../../resources/gantt/neutral.css"),
            ),
        ] {
            let vars = ThemeVariables::new(theme, true, &[]);
            assert_eq!(vars.stylesheet(STYLE), want, "{theme:?}");
        }
    }

    #[test]
    fn renders_a_gantt_chart() {
        let opts = RenderOptions {
            now: Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_400_000_000)),
            ..RenderOptions::default()
        };
        let svg = render_to_svg_with(
            "gantt\n  title A Gantt Diagram\n  dateFormat YYYY-MM-DD\n  section Section\n  A task :a1, 2014-01-01, 30d\n  Another task :after a1, 20d\n",
            &opts,
        )
        .unwrap();
        assert!(svg.contains(r#"aria-roledescription="gantt""#));
        assert!(svg.contains(r#"viewBox="0 0 784 148" height="148""#));
        assert!(svg.contains(
            r#"<rect id="my-svg-a1" rx="3" ry="3" x="75" y="50" width="380" height="20" transform-origin="265px 60px" class="task task0 "/>"#
        ));
        assert!(
            svg.ends_with(r#"<text x="392" y="25" class="titleText">A Gantt Diagram</text></svg>"#)
        );
    }

    /// Each milestone's own transform maps its centre to itself, whatever the
    /// renderer makes of `transform-origin`.
    #[test]
    fn milestones_turn_about_their_centre() {
        let render = |src: &str| {
            let opts = RenderOptions {
                now: Some(std::time::UNIX_EPOCH),
                ..RenderOptions::default()
            };
            render_to_svg_with(src, &opts).unwrap()
        };
        let svg = render(
            "gantt\n dateFormat YYYY-MM-DD\n Dig :d, 2024-03-04, 4d\n Dug :milestone, m.1, after d, 0d\n Fill :f, after d, 9d\n Full :crit, milestone, m2, after f, 0d\n",
        );
        for (id, selector) in [("m.1", "m\\2e 1"), ("m2", "m2")] {
            let rect = &svg[svg.find(&format!("<rect id=\"my-svg-{id}\"")).unwrap()..];
            let origin = rect.split("transform-origin=\"").nth(1).unwrap();
            let origin: Vec<f64> = origin[..origin.find('"').unwrap()]
                .split(' ')
                .map(|v| v.trim_end_matches("px").parse().unwrap())
                .collect();
            let rule = format!("#my-svg #my-svg-{selector}{{transform:matrix(");
            let m = &svg[svg.find(&rule).expect(&rule) + rule.len()..];
            let m: Vec<f64> = m[..m.find(')').unwrap()]
                .split(',')
                .map(|v| v.parse().unwrap())
                .collect();
            let (x, y) = (origin[0], origin[1]);
            assert!((m[0] * x + m[2] * y + m[4] - x).abs() < 0.01);
            assert!((m[1] * x + m[3] * y + m[5] - y).abs() < 0.01);
            assert!((m[0].hypot(m[1]) - 0.8).abs() < 1e-4);
        }
        assert!(!svg.contains("#my-svg-f{"));
        // Two milestones with one id: no rule can place both.
        let twins = render(
            "gantt\n dateFormat YYYY-MM-DD\n A :milestone, m, 2024-03-04, 0d\n B :milestone, m, 2024-03-09, 0d\n",
        );
        assert!(!twins.contains("#my-svg-m{"));
    }
}
