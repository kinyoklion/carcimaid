//! ZenUML SVG rendering: ZenUML's own SVG components (`src/svg/components`)
//! and `composeSvg`, written out the way the browser serializes them once
//! mermaid's wrapper has put them into the page.

use std::fmt::Write;

use crate::layout::xychart::js_num;
use crate::layout::zenuml::{
    emoji_unicode, style_attr, CommentGeom, CreationGeom, DividerGeom, FragmentGeom, FragmentKind,
    GroupGeom, LaidOutZenuml, LifelineGeom, MessageGeom, OccurrenceGeom, ParticipantGeom,
    ReturnGeom, SelfCallGeom,
};
use crate::Background;

mod markdown;

const THEME_STYLES: &str = include_str!("../../resources/zenuml/theme.css");

/// A participant icon: its content, the scale that fits it to 24px and the
/// presentation attributes of its source `<svg>`.
struct Icon {
    content: &'static str,
    scale: &'static str,
    attrs: &'static str,
}

fn icon(ty: &str) -> Option<Icon> {
    let (content, scale, attrs) = match ty.to_lowercase().as_str() {
        "actor" => (
            include_str!("../../resources/zenuml/actor.svg"),
            "1",
            r#" fill="none""#,
        ),
        "database" => (
            include_str!("../../resources/zenuml/database.svg"),
            "1",
            r#" fill="none""#,
        ),
        "ec2" => (include_str!("../../resources/zenuml/ec2.svg"), "0.5", ""),
        "lambda" => (include_str!("../../resources/zenuml/lambda.svg"), "0.5", ""),
        "azurefunction" => (
            include_str!("../../resources/zenuml/azurefunction.svg"),
            "1.3333333333333333",
            "",
        ),
        "sqs" => (include_str!("../../resources/zenuml/sqs.svg"), "0.5", ""),
        "sns" => (include_str!("../../resources/zenuml/sns.svg"), "0.5", ""),
        "iam" => (include_str!("../../resources/zenuml/iam.svg"), "0.5", ""),
        "boundary" => (
            include_str!("../../resources/zenuml/boundary.svg"),
            "0.2376237623762376",
            r#" fill="none""#,
        ),
        "control" => (
            include_str!("../../resources/zenuml/control.svg"),
            "0.27906976744186046",
            r#" fill="none""#,
        ),
        "entity" => (
            include_str!("../../resources/zenuml/entity.svg"),
            "0.3",
            r#" fill="none""#,
        ),
        _ => return None,
    };
    Some(Icon {
        content,
        scale,
        attrs,
    })
}

/// Text content as the browser serializes it.
fn text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\u{a0}', "&nbsp;")
}

/// An attribute value as the browser serializes it.
fn attr(s: &str) -> String {
    text(s).replace('"', "&quot;")
}

fn n(v: f64) -> String {
    js_num(v)
}

/// `resolveEmojiInText`, then escaped as text.
fn label(s: &str) -> String {
    text(&crate::layout::zenuml::resolve_emoji_text(s))
}

/// Render a laid-out ZenUML diagram.
pub fn to_svg(g: &LaidOutZenuml, background: &Background) -> String {
    let padding = 10.0;
    let header_h = 28.0;
    let left_margin = 1.0 + padding + g.frame_border_left;
    let view_w = g.width + left_margin + padding + g.frame_border_right + 1.0;
    let view_h = g.height + padding * 2.0 + header_h - 1.0;

    let mut s = String::new();
    let (w, h) = (n(view_w), n(view_h));
    let bg = match background {
        Background::Default => "background-color: white;".to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!("background-color: {c};"),
    };
    if g.use_max_width {
        let mw = crate::render::mindmap::css_number(view_w);
        let style = if bg.is_empty() {
            format!("max-width: {mw}px;")
        } else {
            format!("max-width: {mw}px; {bg}")
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="my-svg" width="100%" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" style="{style}" "#,
                r#"viewBox="0 0 {w} {h}" role="graphics-document document" "#,
                r#"aria-roledescription="zenuml">"#
            ),
            style = attr(&style),
            w = w,
            h = h,
        );
    } else {
        let style = if bg.is_empty() {
            String::new()
        } else {
            format!(r#" style="{}""#, attr(&bg))
        };
        let _ = write!(
            s,
            concat!(
                r#"<svg id="my-svg" width="{w}" xmlns="http://www.w3.org/2000/svg" "#,
                r#"xmlns:xlink="http://www.w3.org/1999/xlink" height="{h}" "#,
                r#"viewBox="0 0 {w} {h}" role="graphics-document document" "#,
                r#"aria-roledescription="zenuml"{style}>"#
            ),
            w = w,
            h = h,
            style = style,
        );
    }

    // defs and frame
    let _ = write!(s, "<defs>\n  <style>{THEME_STYLES}</style>\n</defs>\n");
    let _ = writeln!(
        s,
        r##"<rect class="frame-border-outer" x="0" y="0" width="{w}" height="{h}" rx="4" fill="#666"/>"##
    );
    let _ = writeln!(
        s,
        r##"<rect class="frame-border-inner" x="1" y="1" width="{}" height="{}" rx="3" fill="#fff"/>"##,
        n(view_w - 2.0),
        n(view_h - 2.0)
    );
    let _ = writeln!(
        s,
        r#"<line class="frame-header-line" x1="1" y1="33.5" x2="{}" y2="33.5"/>"#,
        n(view_w - 1.0)
    );
    if let Some(title) = &g.title {
        let _ = write!(
            s,
            r#"<text x="5" y="16.75" dominant-baseline="central" class="frame-title">{}</text>"#,
            text(title)
        );
    }
    s.push('\n');

    let mut parts: Vec<String> = Vec::new();
    parts.extend(g.groups.iter().map(group));
    parts.extend(g.lifelines.iter().map(lifeline));
    let created: Vec<&str> = g
        .creations
        .iter()
        .map(|c| g.participants[c.participant].name.as_str())
        .collect();
    for p in &g.participants {
        if !created.contains(&p.name.as_str()) {
            parts.push(participant(p));
        }
    }
    parts.extend(g.occurrences.iter().map(occurrence));
    for p in &g.participants {
        if created.contains(&p.name.as_str()) {
            parts.push(participant(p));
        }
    }
    parts.extend(g.messages.iter().map(message));
    parts.extend(g.self_calls.iter().map(self_call));
    parts.extend(g.creations.iter().map(|c| creation(c, &g.participants)));
    parts.extend(g.returns.iter().map(ret));
    parts.extend(g.fragments.iter().map(fragment));
    parts.extend(g.dividers.iter().map(divider));
    parts.extend(g.comments.iter().map(comment));

    let _ = write!(
        s,
        "<g transform=\"translate({}, 34)\">\n{}\n</g></svg>",
        n(left_margin),
        parts.join("\n")
    );
    s
}

fn group(g: &GroupGeom) -> String {
    let rect_y = g.y - 2.0;
    let name = text(&g.name);
    let mut out = format!(
        "<g class=\"participant-group\">\n  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" class=\"group-outline\" stroke-width=\"1\" stroke-dasharray=\"4 3\"/>\n  ",
        n(g.x - 0.5),
        n(rect_y),
        n(g.width + 1.0),
        n(g.height + 1.5)
    );
    if !name.is_empty() {
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{}" height="19.5" class="group-title-bg"/>"#,
            n(g.x + 0.5),
            n(rect_y + 0.5),
            n(g.width - 1.0)
        );
    }
    out.push_str("\n  ");
    if !name.is_empty() {
        let _ = write!(
            out,
            r#"<text x="{}" y="{}" text-anchor="middle" dominant-baseline="middle" class="group-title-text">{name}</text>"#,
            n(g.x + g.width / 2.0),
            n(g.y + 10.0)
        );
    }
    out.push_str("\n</g>");
    out
}

fn lifeline(l: &LifelineGeom) -> String {
    format!(
        r#"<line x1="{x}" y1="{}" x2="{x}" y2="{}" class="lifeline" stroke-dasharray="5,5" stroke-dashoffset="5" shape-rendering="crispEdges"/>"#,
        n(l.top_y),
        n(l.bottom_y),
        x = n(l.x + 0.5)
    )
}

const EMOJI_FONT: &str = r#"font-family="'Apple Color Emoji','Segoe UI Emoji','Noto Color Emoji','Twemoji Mozilla',sans-serif""#;

fn icon_svg(icon: &Icon, x: f64, y: f64) -> String {
    format!(
        "<g class=\"participant-icon\" transform=\"translate({}, {}) scale({})\"{}>\n    {}\n  </g>",
        n(x),
        n(y),
        icon.scale,
        icon.attrs,
        icon.content
    )
}

fn participant(p: &ParticipantGeom) -> String {
    let rect = |out: &mut String, fill: &str| {
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="3" class="participant-box"{fill}/>"#,
            n(p.x - p.width / 2.0 + 1.0),
            n(p.y + 1.0),
            n(p.width - 2.0),
            n(p.height - 2.0)
        );
    };
    if p.is_starter {
        let Some(icon) = icon("actor") else {
            return String::new();
        };
        let mut out = format!(
            "<g class=\"participant participant-starter\" data-participant=\"{}\">\n  ",
            attr(&p.name)
        );
        rect(&mut out, "");
        let _ = write!(
            out,
            "\n  {}\n</g>",
            icon_svg(&icon, p.x - 12.0 - 2.0, p.y + (p.height - 24.0) / 2.0)
        );
        return out;
    }

    let ic = p.ty.as_deref().and_then(icon);
    let mut text_x = p.x;
    let mut anchor = "middle";
    let text_y = p.y + p.height / 2.0 - 0.25;
    let label_y = if p.stereotype.is_some() {
        text_y + 8.0
    } else {
        text_y
    };
    let mut icon_part = String::new();
    let mut emoji_part = String::new();
    let emoji_text = |x: f64, e: &str| {
        format!(
            r#"<text x="{}" y="{}" dominant-baseline="central" {EMOJI_FONT} class="participant-emoji">{}</text>"#,
            n(x),
            n(label_y),
            text(&emoji_unicode(e))
        )
    };
    let tw = p.label_width.unwrap_or(0.0);
    if let Some(icon) = &ic {
        let emoji_extra = if p.emoji.is_some() { 20.0 } else { 0.0 };
        let group_w = 24.0 + 4.0 + 16.0 + tw + emoji_extra;
        let group_x = p.x - group_w / 2.0;
        let icon_x = group_x + 4.0;
        let boundary = p.ty.as_deref().map(str::to_lowercase).as_deref() == Some("boundary");
        let icon_y = p.y + (p.height - 24.0) / 2.0 + if boundary { 2.75 } else { 0.0 };
        if let Some(e) = &p.emoji {
            let ex = icon_x + 24.0 + 4.0;
            text_x = ex + 20.0 + 4.0;
            emoji_part = emoji_text(ex, e);
        } else {
            text_x = group_x + 24.0 + 4.0 + 8.0;
        }
        anchor = "start";
        icon_part = icon_svg(icon, icon_x, icon_y);
    } else if let Some(e) = &p.emoji {
        let group_w = 20.0 + 8.0 + tw;
        let inner = group_w.max(p.stereotype_width.unwrap_or(0.0));
        let group_x = p.x - inner / 2.0;
        text_x = group_x + 20.0 + 4.0;
        anchor = "start";
        emoji_part = emoji_text(group_x, e);
    }
    let text_style = r##" style="fill:#222;""##;
    let mut stereo_part = String::new();
    if let Some(st) = &p.stereotype {
        let sx = match (&ic, p.label_width) {
            (Some(_), Some(w)) => text_x + w / 2.0,
            _ => p.x,
        };
        stereo_part = format!(
            r#"<text x="{}" y="{}" text-anchor="middle" dominant-baseline="central" class="stereotype-label" font-size="16"{text_style}>{}</text>"#,
            n(sx),
            n(text_y - 8.0),
            text(&format!("«{st}»"))
        );
    }
    let text_length = match p.label_width {
        Some(w) if p.name.contains(':') => {
            format!(r#" textLength="{}" lengthAdjust="spacing""#, n(w))
        }
        _ => String::new(),
    };
    let (fill, label_style) = match &p.color {
        Some(c) => {
            let hex = if c.starts_with('#') {
                c.clone()
            } else {
                format!("#{c}")
            };
            (format!(r#" style="fill:{};""#, attr(&hex)), text_style)
        }
        None => (String::new(), ""),
    };
    let mut out = format!(
        "<g class=\"participant\" data-participant=\"{}\">\n  ",
        attr(&p.name)
    );
    rect(&mut out, &fill);
    let _ = write!(
        out,
        "\n  {icon_part}\n  {emoji_part}\n  {stereo_part}\n  <text x=\"{}\" y=\"{}\" text-anchor=\"{anchor}\" dominant-baseline=\"central\" class=\"participant-label\"{text_length}{label_style}>{}</text>\n</g>",
        n(text_x),
        n(label_y),
        text(&p.label)
    );
    out
}

fn occurrence(o: &OccurrenceGeom) -> String {
    format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" rx="1" class="occurrence" data-participant="{}"/>"#,
        n(o.x + 1.0),
        n(o.y + 1.0),
        n(o.width - 2.0),
        n(o.height - 2.0),
        attr(&o.participant)
    )
}

fn style_of(style: &Option<crate::layout::zenuml::StyleList>) -> String {
    match style {
        Some(s) => format!(r#" style="{}""#, attr(&style_attr(s))),
        None => String::new(),
    }
}

fn arrow_head(tip_x: f64, tip_y: f64, left: bool, open: bool) -> String {
    let (d, fill) = if open {
        ("M1 1.25 L6.15 4.5 L1 7.75", "none")
    } else {
        ("M1 1.25 L6.15 4.5 L1 7.75 Z", "#000")
    };
    let x = if left { tip_x } else { tip_x - 7.0 };
    let transform = if left {
        r#" transform="scale(-1, 1) translate(-7, 0)""#
    } else {
        ""
    };
    format!(
        "<svg x=\"{}\" y=\"{}\" width=\"7\" height=\"10\" viewBox=\"0 0 7 9\" overflow=\"visible\" class=\"arrow-head{}\">\n    <g{transform}>\n      <path d=\"{d}\" stroke=\"#000\" stroke-linecap=\"round\" stroke-width=\"2\" fill=\"{fill}\"/>\n    </g>\n  </svg>",
        n(x),
        n(tip_y - 5.0),
        if open { " arrow-open" } else { "" }
    )
}

fn seq_number(x: f64, y: f64, number: &str) -> String {
    if number.is_empty() {
        return String::new();
    }
    format!(
        r#"<text x="{}" y="{}" text-anchor="end" class="seq-number">{}</text>"#,
        n(x),
        n(y),
        text(number)
    )
}

fn message(m: &MessageGeom) -> String {
    let ltr = m.from_x < m.to_x;
    let from = if ltr { m.from_x + 1.0 } else { m.from_x };
    let to = if ltr { m.to_x } else { m.to_x + 1.0 };
    let dir = if m.to_x > m.from_x {
        1.0
    } else if m.to_x < m.from_x {
        -1.0
    } else {
        0.0
    };
    let label_x = (m.from_x + m.to_x) / 2.0 - dir * 3.5 + 0.5;
    let label_y = m.y - 3.5;
    let line_y = m.y - 0.5;
    format!(
        "<g class=\"message\">\n  <line x1=\"{}\" y1=\"{ly}\" x2=\"{}\" y2=\"{ly}\" class=\"message-line\"/>\n  {}\n  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" class=\"message-label\"{}>{}</text>\n  {}\n</g>",
        n(from),
        n(to),
        arrow_head(to, line_y, m.is_reverse, m.open),
        n(label_x),
        n(label_y),
        style_of(&m.style),
        label(&m.label),
        seq_number(from.min(to) - 4.0, label_y, &m.number),
        ly = n(line_y),
    )
}

fn self_call(s: &SelfCallGeom) -> String {
    let x1 = s.x;
    let (label_dy, svg_dy, path_end, arrow_tx, arrow_fill, arrow_path) = if s.open {
        (15.0, 20.0, "L1,15", 0, "none", "M1 1.25 L6.15 4.5 L1 7.75")
    } else {
        (
            12.0,
            14.0,
            "L14,15",
            7,
            "#000",
            "M1 1.25 L6.15 4.5 L1 7.75 Z",
        )
    };
    format!(
        "<g class=\"message self-call\">\n  <svg x=\"{}\" y=\"{}\" width=\"30\" height=\"24\">\n    <path d=\"M0,2 L26,2 Q28,2 28,4 L28,13 Q28,15 26,15 {path_end}\" fill=\"none\" stroke=\"#000\" stroke-width=\"2\"/>\n    <g transform=\"translate({arrow_tx}, 10)\">\n      <svg height=\"10\" width=\"7\" viewBox=\"0 0 7 9\">\n        <g transform=\"scale(-1, 1) translate(-7, 0)\">\n          <path d=\"{arrow_path}\" stroke=\"#000\" stroke-linecap=\"round\" fill=\"{arrow_fill}\" stroke-width=\"2\"/>\n        </g>\n      </svg>\n    </g>\n  </svg>\n  <text x=\"{}\" y=\"{}\" text-anchor=\"start\" class=\"message-label\"{}>{}</text>\n  {}\n</g>",
        n(x1 + 1.0),
        n(s.y + svg_dy),
        n(x1 + 6.0),
        n(s.y + label_dy),
        style_of(&s.style),
        label(crate::layout::zenuml::tree::js_trim(&s.label)),
        seq_number(x1 - 3.0, s.y + 12.0, &s.number),
    )
}

fn creation(c: &CreationGeom, participants: &[ParticipantGeom]) -> String {
    let m = &c.message;
    let p = &participants[c.participant];
    let rtl = m.to_x < m.from_x;
    let to = if rtl {
        p.x + p.width / 2.0
    } else {
        p.x - p.width / 2.0
    };
    let from = if rtl { m.from_x } else { m.from_x + 1.0 };
    let label_x = from + (to - from) / 2.0 + if rtl { 3.5 } else { -3.0 };
    let label_y = m.y - 3.0;
    let style = style_of(&m.style);
    let content = match m
        .label
        .strip_prefix('«')
        .and_then(|s| s.strip_suffix('»'))
        .filter(|s| !s.is_empty() && !s.contains('\n'))
    {
        Some("create") | None => format!("<tspan{style}>{}</tspan>", text(&m.label)),
        Some(inner) => format!(
            "<tspan{style}>«</tspan><tspan dx=\"4\"{style}>{}</tspan><tspan dx=\"4\"{style}>»</tspan>",
            text(inner)
        ),
    };
    let dir = if rtl { 1.0 } else { -1.0 };
    let ax = to + dir * 5.15;
    format!(
        "<g class=\"creation\">\n  <line x1=\"{}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\" class=\"message-line\" stroke-dasharray=\"6,4\"/>\n  <polyline points=\"{},{} {},{y} {},{}\" fill=\"none\" stroke-linecap=\"round\" class=\"arrow-head arrow-open\"/>\n  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" class=\"message-label\">{content}</text>\n  {}\n</g>",
        n(from),
        n(to),
        n(ax),
        n(m.y - 3.25),
        n(to),
        n(ax),
        n(m.y + 3.25),
        n(label_x),
        n(label_y),
        seq_number(from.min(to) - 4.0, label_y, &m.number),
        y = n(m.y),
    )
}

fn ret(r: &ReturnGeom) -> String {
    if r.is_self {
        let icon_x = r.from_x + 4.0;
        let icon_y = r.y - 12.0;
        return format!(
            "<g class=\"return return-self\">\n  <g transform=\"translate({},{}) scale(0.0234375)\">\n    <path d=\"M256 0C114.84 0 0 114.84 0 256s114.84 256 256 256 256-114.84 256-256S397.16 0 256 0Zm0 469.33c-117.63 0-213.33-95.7-213.33-213.33S138.37 42.67 256 42.67 469.33 138.37 469.33 256 373.63 469.33 256 469.33Z\" class=\"return-icon\"/>\n    <path d=\"M288 192h-87.16l27.58-27.58a21.33 21.33 0 1 0-30.17-30.17l-64 64a21.33 21.33 0 0 0 0 30.17l64 64a21.33 21.33 0 0 0 30.17-30.17l-27.58-27.58H288a53.33 53.33 0 0 1 0 106.67h-32a21.33 21.33 0 0 0 0 42.66h32a96 96 0 0 0 0-192Z\" class=\"return-icon\"/>\n  </g>\n  <text x=\"{}\" y=\"{}\" text-anchor=\"start\" class=\"return-label\">{}</text>\n</g>",
            n(icon_x),
            n(icon_y),
            n(icon_x + 16.0),
            n(r.y - 1.0),
            label(&r.label)
        );
    }
    let min_x = r.from_x.min(r.to_x);
    let label_x = min_x + (r.to_x - r.from_x).abs() / 2.0 + if r.is_reverse { 3.5 } else { -3.5 };
    let line_y = r.y.floor();
    let label_y = line_y - 3.0;
    let dir = if r.is_reverse { -1.0 } else { 1.0 };
    let ax = r.to_x - dir * 5.15;
    format!(
        "<g class=\"return\">\n  <line x1=\"{}\" y1=\"{ly}\" x2=\"{}\" y2=\"{ly}\" class=\"return-line\"/>\n  <polyline points=\"{},{} {},{ly} {},{}\" fill=\"none\" stroke-linecap=\"round\" class=\"return-arrow\"/>\n  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" class=\"return-label\">{}</text>\n  {}\n</g>",
        n(r.from_x),
        n(r.to_x),
        n(ax),
        n(line_y - 3.25),
        n(r.to_x),
        n(ax),
        n(line_y + 3.25),
        n(label_x),
        n(label_y),
        label(&r.label),
        seq_number(min_x - 4.0, label_y, &r.number),
        ly = n(line_y),
    )
}

/// `renderBracketedLabel`.
fn bracketed(x: f64, y: f64, inner: &str, inner_w: Option<f64>, cls: &str) -> String {
    let w = inner_w.unwrap_or(inner.encode_utf16().count() as f64 * 7.0);
    let inner_x = x + 3.89 + 4.0;
    let close_x = inner_x + w + 4.0;
    format!(
        r#"<g><text x="{}" y="{y}" class="{cls}">[</text><text x="{}" y="{y}" class="{cls}" opacity="0.65">{}</text><text x="{}" y="{y}" class="{cls}">]</text></g>"#,
        n(x),
        n(inner_x),
        label(inner),
        n(close_x),
        y = n(y),
    )
}

fn fragment_icon(kind: FragmentKind, x: f64, y: f64) -> String {
    let body = match kind {
        FragmentKind::Loop => include_str!("../../resources/zenuml/fragment-loop.svg"),
        FragmentKind::Opt => include_str!("../../resources/zenuml/fragment-opt.svg"),
        FragmentKind::Par => include_str!("../../resources/zenuml/fragment-par.svg"),
        FragmentKind::Critical => include_str!("../../resources/zenuml/fragment-critical.svg"),
        FragmentKind::Tcf => include_str!("../../resources/zenuml/fragment-tcf.svg"),
        FragmentKind::Ref => include_str!("../../resources/zenuml/fragment-ref.svg"),
        FragmentKind::Section => include_str!("../../resources/zenuml/fragment-section.svg"),
        FragmentKind::Alt => include_str!("../../resources/zenuml/fragment-alt.svg"),
    };
    // The files hold the icon after its opening tag's `x`/`y`.
    format!(
        r#"<svg x="{}" y="{}" {}"#,
        n(x),
        n(y),
        body.trim_end_matches('\n')
    )
}

fn fragment(f: &FragmentGeom) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push(format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" rx="4" class="fragment-border"/>"#,
        n(f.x + 0.5),
        n(f.y + 0.5),
        n(f.width - 1.0),
        n(f.height - 1.0)
    ));
    let hx = f.x + 1.0;
    let hy = f.header_y;
    parts.push(format!(
        r#"<rect x="{}" y="{}" width="{}" height="25" class="fragment-header"/>"#,
        n(hx),
        n(hy),
        n(f.width - 2.0)
    ));
    parts.push(fragment_icon(f.kind, hx + 4.0, hy));
    let kind_label = match f.kind {
        FragmentKind::Alt => "Alt",
        FragmentKind::Loop => "Loop",
        FragmentKind::Opt => "Opt",
        FragmentKind::Par => "Par",
        FragmentKind::Critical => "Critical",
        FragmentKind::Section => "Section",
        FragmentKind::Tcf => "Try",
        FragmentKind::Ref => "Ref",
    };
    parts.push(format!(
        r#"<text x="{}" y="{}" dominant-baseline="central" class="fragment-label">{kind_label}</text>"#,
        n(hx + 26.0),
        n(hy + 12.5 - 0.5)
    ));
    if !f.number.is_empty() {
        parts.push(format!(
            r#"<text x="{}" y="{}" text-anchor="end" dominant-baseline="central" class="seq-number">{}</text>"#,
            n(f.x - 3.0),
            n(hy + 12.5 - 4.5),
            text(&f.number)
        ));
    }
    if !f.label.is_empty() {
        parts.push(bracketed(
            hx,
            hy + 25.0 + 15.0,
            &f.label,
            f.label_width,
            "fragment-condition",
        ));
    }
    if f.sections.len() > 1 {
        for s in &f.sections[1..] {
            let line_y = s.y;
            parts.push(format!(
                r#"<line x1="{}" y1="{y}" x2="{}" y2="{y}" class="fragment-separator"/>"#,
                n(f.x + 1.0 + s.content_inset_left.unwrap_or(0.0)),
                n(f.x + f.width - 1.0),
                y = n(line_y + 0.5)
            ));
            if s.label.is_empty() {
                continue;
            }
            let label_y = line_y + 16.0;
            let is_finally = s.label.starts_with("finally");
            if let Some(inner) = s.inner_label.as_ref().filter(|_| s.label != "[else]") {
                parts.push(bracketed(
                    f.x + 1.0,
                    label_y,
                    inner,
                    s.inner_label_width,
                    "fragment-section-label",
                ));
                continue;
            }
            let units = |t: &str| t.encode_utf16().count() as f64 * 7.0;
            match s.label.find(' ').filter(|&i| i > 0 && !is_finally) {
                Some(i) => {
                    let keyword = s
                        .keyword
                        .clone()
                        .unwrap_or_else(|| s.label[..i].to_string());
                    let condition = s
                        .detail
                        .clone()
                        .unwrap_or_else(|| s.label[i + 1..].to_string());
                    let kw = s.keyword_width.unwrap_or_else(|| units(&keyword));
                    let kx = f.x + 5.0;
                    let cx = kx + kw + 8.0;
                    let bg = kw + s.detail_width.unwrap_or_else(|| units(&condition)) + 16.0;
                    parts.push(format!(
                        r##"<g opacity="0.65"><rect x="{}" y="{}" width="{}" height="20" fill="#fff"/><text x="{}" y="{ly}" class="fragment-section-label" fill="#222">{}</text><text x="{}" y="{ly}" class="fragment-section-label" fill="#222">{}</text></g>"##,
                        n(kx - 4.0),
                        n(line_y + 1.0),
                        n(bg),
                        n(kx),
                        text(&keyword),
                        n(cx),
                        text(&condition),
                        ly = n(label_y),
                    ));
                }
                None => {
                    let fx = f.x + 5.0;
                    if s.label == "[else]" {
                        parts.push(format!(
                            r#"<text x="{}" y="{}" class="fragment-section-label">{}</text>"#,
                            n(fx),
                            n(label_y),
                            text(&s.label)
                        ));
                        continue;
                    }
                    let bg = s.label_width.unwrap_or_else(|| units(&s.label)) + 8.0;
                    parts.push(format!(
                        r##"<g opacity="0.65"><rect x="{}" y="{}" width="{}" height="20" fill="#fff"/><text x="{}" y="{}" class="fragment-section-label">{}</text></g>"##,
                        n(fx - 4.0),
                        n(line_y + 1.0),
                        n(bg),
                        n(fx),
                        n(label_y),
                        text(&s.label)
                    ));
                }
            }
        }
    }
    format!(
        "<g class=\"fragment fragment-{}\">\n  {}\n</g>",
        f.kind.name(),
        parts.join("\n  ")
    )
}

fn divider(d: &DividerGeom) -> String {
    let raw = crate::layout::zenuml::divider_label(&d.label);
    let lbl = crate::layout::zenuml::resolve_emoji_text(&raw);
    let cx = d.width / 2.0;
    let total = d.label_width + 16.0 + 2.0;
    let inner_w = total - 1.0;
    let inner_h = 27.0;
    let bx = cx - inner_w / 2.0;
    let by = d.y - inner_h / 2.0;
    format!(
        "<g class=\"divider\">\n  <line x1=\"0\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\" class=\"divider-line\"/>\n  <line x1=\"{}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\" class=\"divider-line\"/>\n  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"2\" class=\"divider-bg\"/>\n  <text x=\"{}\" y=\"{y}\" text-anchor=\"middle\" dominant-baseline=\"central\" class=\"divider-label\">{}</text>\n</g>",
        n(bx - 0.5),
        n(bx + inner_w + 0.5),
        n(d.width),
        n(bx),
        n(by),
        n(inner_w),
        n(inner_h),
        n(cx),
        text(&lbl),
        y = n(d.y),
    )
}

fn comment(c: &CommentGeom) -> String {
    let lines = markdown::svg_lines(&c.text);
    let mut tspans = String::new();
    for (i, line) in lines.iter().enumerate() {
        let body = if line.is_empty() { " " } else { line.as_str() };
        if i == 0 {
            let _ = write!(
                tspans,
                r#"<tspan x="{}" y="{}">{body}</tspan>"#,
                n(c.x),
                n(c.y)
            );
        } else {
            let _ = write!(tspans, r#"<tspan x="{}" dy="20">{body}</tspan>"#, n(c.x));
        }
    }
    format!(
        r#"<text class="comment-text"{}>{tspans}</text>"#,
        style_of(&c.style)
    )
}
