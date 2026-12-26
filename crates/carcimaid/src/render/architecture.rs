//! Architecture diagram SVG rendering.
//!
//! [`crate::layout::architecture`] places everything; this writes it out as
//! mermaid's `svgDraw` does: the edges (with their arrowheads and labels),
//! then the services and junctions, then the groups.

use std::fmt::Write;

use super::mindmap::{text, text_rows};
use super::{escape, ID};
use crate::ir::Theme;
use crate::layout::architecture::{
    arrow_points, ArchEdgeBox, ArchGroupBox, LaidOutArchitecture, ServiceIcon,
};
use crate::layout::er::Label;
use crate::layout::xychart::js_num;
use crate::Background;

/// mermaid's architecture stylesheet per theme, as the oracle emits it (for
/// the root id `my-svg`).
fn stylesheet(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => include_str!("../../resources/architecture/default.css"),
        Theme::Base => include_str!("../../resources/architecture/base.css"),
        Theme::Forest => include_str!("../../resources/architecture/forest.css"),
        Theme::Dark => include_str!("../../resources/architecture/dark.css"),
        Theme::Neutral => include_str!("../../resources/architecture/neutral.css"),
    }
}

/// mermaid's built-in architecture icon bodies (`architectureIcons`, and
/// the `unknown` icon any other name falls back to).
fn icon_body(name: &str) -> &'static str {
    match name {
        "database" => include_str!("../../resources/architecture/icons/database.svg"),
        "server" => include_str!("../../resources/architecture/icons/server.svg"),
        "disk" => include_str!("../../resources/architecture/icons/disk.svg"),
        "internet" => include_str!("../../resources/architecture/icons/internet.svg"),
        "cloud" => include_str!("../../resources/architecture/icons/cloud.svg"),
        "blank" => include_str!("../../resources/architecture/icons/blank.svg"),
        _ => include_str!("../../resources/architecture/icons/unknown.svg"),
    }
}

/// Iconify's `replaceIDs` prefix: `IconifyId`, the page's load time and a
/// random number, in hex. Both vary; this fixes them.
const ICONIFY_PREFIX: &str = "IconifyId1a28f272ccad433f7";

/// `getIconSVG`: the icon `name` (a bare name, or `prefix:name`; only the
/// built-in pack is known) as an `<svg>` `size` pixels square, its ids
/// renamed by Iconify's page-wide counter.
pub(super) fn icon_svg(s: &mut String, name: &str, size: f64, counter: &mut usize) {
    let known = if name.contains(':') {
        name.strip_prefix("mermaid-architecture:").unwrap_or("")
    } else {
        name
    };
    let body = replace_ids(icon_body(known), counter);
    let _ = write!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{w}" viewBox="0 0 80 80">{body}</svg>"#,
        w = js_num(size),
    );
}

/// Iconify's `replaceIDs`: each id an `id="…"` attribute names (in order)
/// becomes the prefix and the next count, wherever it is referenced: after
/// `#`, `;` or `"`, and before `"`, `)` or `.` and a letter.
fn replace_ids(body: &str, counter: &mut usize) -> String {
    let mut ids: Vec<&str> = Vec::new();
    let mut rest = body;
    while let Some(p) = rest.find("id=\"") {
        let before = body.len() - rest.len() + p;
        let r = &rest[p + 4..];
        let end = r.find('"').unwrap_or(r.len());
        let id = &r[..end];
        let ws_before = before > 0 && body[..before].ends_with(|c: char| c.is_whitespace());
        if ws_before && !id.is_empty() && !id.contains(char::is_whitespace) {
            ids.push(id);
        }
        rest = &r[end..];
    }
    // A marker no icon contains stands in for Iconify's random suffix, so
    // a renamed id is not matched again.
    const MARK: char = '\u{1}';
    let mut out = body.to_string();
    for id in ids {
        let new = format!("{ICONIFY_PREFIX}{counter}{MARK}");
        *counter += 1;
        let mut res = String::with_capacity(out.len());
        let mut i = 0;
        let b = out.as_bytes();
        while i < out.len() {
            let c = b[i];
            if matches!(c, b'#' | b';' | b'"') && out[i + 1..].starts_with(id) {
                let after = &out[i + 1 + id.len()..];
                let ab = after.as_bytes();
                let ends = matches!(ab.first(), Some(b'"' | b')'))
                    || (ab.first() == Some(&b'.') && ab.get(1).is_some_and(u8::is_ascii_lowercase));
                if ends {
                    res.push(c as char);
                    res.push_str(&new);
                    i += 1 + id.len();
                    continue;
                }
            }
            let ch = out[i..].chars().next().unwrap();
            res.push(ch);
            i += ch.len_utf8();
        }
        out = res;
    }
    out.replace(MARK, "")
}

/// A `createText` label in its `g`: a dimensionless background rect, then
/// the text.
fn label_group(s: &mut String, attrs: &str, label: &Label) {
    let _ = write!(s, "<g {attrs}><g>");
    s.push_str(r#"<rect class="background" style="stroke: none"/>"#);
    text_rows(s, label, r#" style="""#);
    s.push_str("</g></g>");
}

/// Render a laid-out architecture diagram.
pub fn to_svg(a: &LaidOutArchitecture, background: &Background) -> String {
    let mut s = String::new();
    let (vx, vy, vw, vh) = a.view_box;
    let style = match background {
        Background::Default => r#" style="background-color: white;""#.to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!(r#" style="background-color: {};""#, escape(c)),
    };
    let mut aria = String::new();
    if a.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if a.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{ID}" width="{w}" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{h}" "#,
            r#"viewBox="{vx} {vy} {vw} {vh}" role="graphics-document document" "#,
            r#"aria-roledescription="architecture"{aria}{style}>"#,
        ),
        ID = ID,
        w = js_num(vw),
        h = js_num(vh),
        vx = js_num(vx),
        vy = js_num(vy),
        vw = js_num(vw),
        vh = js_num(vh),
        aria = aria,
        style = style,
    );
    if let Some(t) = &a.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, text(t));
    }
    if let Some(d) = &a.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, text(d));
    }
    s.push_str("<style>");
    s.push_str(stylesheet(a.theme));
    s.push_str("</style><g/>");

    let icon = a.config.icon_size;
    let mut counter = 0usize;

    if a.edges.is_empty() {
        s.push_str(r#"<g class="architecture-edges"/>"#);
    } else {
        s.push_str(r#"<g class="architecture-edges">"#);
        for e in &a.edges {
            edge(&mut s, e, icon / 6.0);
        }
        s.push_str("</g>");
    }

    if a.services.is_empty() && a.junctions.is_empty() {
        s.push_str(r#"<g class="architecture-services"/>"#);
    } else {
        s.push_str(r#"<g class="architecture-services">"#);
        for sv in &a.services {
            let _ = write!(
                s,
                r#"<g id="{ID}-service-{}" class="architecture-service" transform="translate({},{})">"#,
                escape(&sv.id),
                js_num(sv.at.0),
                js_num(sv.at.1),
            );
            if let Some(l) = &sv.label {
                label_group(
                    &mut s,
                    &format!(
                        r#"dy="1em" alignment-baseline="middle" dominant-baseline="middle" text-anchor="middle" transform="translate({}, {})""#,
                        js_num(icon / 2.0),
                        js_num(icon)
                    ),
                    l,
                );
            }
            s.push_str("<g>");
            match &sv.icon {
                ServiceIcon::Named(name) => {
                    s.push_str("<g>");
                    icon_svg(&mut s, name, icon, &mut counter);
                    s.push_str("</g>");
                }
                ServiceIcon::Text(t) => {
                    s.push_str("<g>");
                    icon_svg(&mut s, "blank", icon, &mut counter);
                    s.push_str("</g>");
                    let lines = ((icon - 2.0) / 16.0).floor();
                    let _ = write!(
                        s,
                        concat!(
                            r#"<g><foreignObject width="{w}" height="{w}">"#,
                            r#"<div class="node-icon-text" style="height: {w}px;" xmlns="http://www.w3.org/1999/xhtml">"#,
                            r#"<div style="-webkit-line-clamp: {n};">{t}</div></div></foreignObject></g>"#,
                        ),
                        w = js_num(icon),
                        n = js_num(lines),
                        t = text(t),
                    );
                }
                ServiceIcon::None => {
                    let _ = write!(
                        s,
                        r#"<path class="node-bkg" id="{ID}-node-{}" d="M0,{i} V5 Q0,0 5,0 H{i5} Q{i},0 {i},5 V{i} Z"/>"#,
                        escape(&sv.id),
                        i = js_num(icon),
                        i5 = js_num(icon - 5.0),
                    );
                }
            }
            s.push_str("</g></g>");
        }
        for j in &a.junctions {
            let _ = write!(
                s,
                concat!(
                    r#"<g class="architecture-junction" transform="translate({},{})"><g>"#,
                    r#"<rect id="{ID}-node-{}" fill-opacity="0" width="{w}" height="{w}"/></g></g>"#,
                ),
                js_num(j.at.0),
                js_num(j.at.1),
                escape(&j.id),
                ID = ID,
                w = js_num(icon),
            );
        }
        s.push_str("</g>");
    }

    if a.groups.is_empty() {
        s.push_str(r#"<g class="architecture-groups"/>"#);
    } else {
        s.push_str(r#"<g class="architecture-groups">"#);
        for g in &a.groups {
            group(&mut s, g, a.config.padding * 0.75, &mut counter);
        }
        s.push_str("</g>");
    }
    s.push_str("</svg>");
    s
}

fn edge(s: &mut String, e: &ArchEdgeBox, arrow: f64) {
    let _ = write!(
        s,
        r#"<g><path d="M {},{} L {},{} L{},{} " class="edge" id="{ID}-L_{}_{}_0"/>"#,
        js_num(e.start.0),
        js_num(e.start.1),
        js_num(e.mid.0),
        js_num(e.mid.1),
        js_num(e.end.0),
        js_num(e.end.1),
        escape(&e.source),
        escape(&e.target),
    );
    for a in &e.arrows {
        let pts: Vec<String> = arrow_points(a.dir, arrow)
            .iter()
            .map(|(x, y)| format!("{},{}", js_num(*x), js_num(*y)))
            .collect();
        let _ = write!(
            s,
            r#"<polygon points="{}" transform="translate({},{})" class="arrow"/>"#,
            pts.join(" "),
            js_num(a.at.0),
            js_num(a.at.1),
        );
    }
    if let Some(l) = &e.label {
        label_group(
            s,
            &format!(
                r#"dy="1em" alignment-baseline="middle" dominant-baseline="{}" text-anchor="middle" transform="{}""#,
                l.baseline,
                escape(&l.transform).replace('\n', "&#10;")
            ),
            &l.label,
        );
    }
    s.push_str("</g>");
}

fn group(s: &mut String, g: &ArchGroupBox, icon_size: f64, counter: &mut usize) {
    let (x, y, w, h) = g.rect;
    let _ = write!(
        s,
        r#"<rect id="{ID}-group-{}" x="{}" y="{}" width="{}" height="{}" class="node-bkg"/>"#,
        escape(&g.id),
        js_num(x),
        js_num(y),
        js_num(w),
        js_num(h),
    );
    if g.icon.is_none() && g.label.is_none() {
        s.push_str("<g/>");
        return;
    }
    s.push_str("<g>");
    if let Some((name, at)) = &g.icon {
        let _ = write!(
            s,
            r#"<g transform="translate({}, {})"><g>"#,
            js_num(at.0),
            js_num(at.1)
        );
        icon_svg(s, name, icon_size, counter);
        s.push_str("</g></g>");
    }
    if let Some((l, at)) = &g.label {
        label_group(
            s,
            &format!(
                r#"dy="1em" alignment-baseline="middle" dominant-baseline="start" text-anchor="start" transform="translate({}, {})""#,
                js_num(at.0),
                js_num(at.1)
            ),
            l,
        );
    }
    s.push_str("</g>");
}

#[cfg(test)]
mod tests {

    fn render(src: &str) -> String {
        crate::render_to_svg(src).unwrap()
    }

    #[test]
    fn renders_a_small_architecture_diagram() {
        let svg = render(
            "architecture-beta\n group api(cloud)[API]\n service db(database)[Database] in api\n service s(server)[Server] in api\n db:L -- R:s\n",
        );
        assert!(svg.contains(r#"aria-roledescription="architecture""#));
        assert!(svg.contains(r#"id="my-svg-service-db""#));
        assert!(svg.contains(r#"id="my-svg-group-api""#));
        assert!(svg.contains(r#"id="my-svg-L_db_s_0""#));
        assert!(svg.contains("IconifyId1a28f272ccad433f70"));
    }

    #[test]
    fn unknown_icons_fall_back_to_the_question_mark() {
        let svg = render("architecture-beta\n service a(aws:lambda)[A]\n");
        assert!(svg.contains("<tspan x=\"0\" y=\"0\">?</tspan>"));
    }
}
