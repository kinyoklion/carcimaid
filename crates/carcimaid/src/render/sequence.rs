//! SVG emission for `sequenceDiagram`, aligned to mermaid's sequence DOM.
//!
//! Document order (driven by mermaid's `.lower()` calls; see `seq_spec.md`):
//! ```text
//! [bottom actor <g> …reverse] [top actor <g> …reverse (lifeline + inner g)]
//! <style> <g/> <defs symbols> <defs markers> [message <text>/<line> …] [title]
//! ```

use super::seq_defs;
use super::ID;
use crate::ir::{Look, ParticipantKind, SeqArrow, Theme};
use crate::layout::sequence::{
    message_font_family, LaidOutSequence, PlacedActor, PlacedMenu, PlacedMessage,
    ACTOR_FIGURE_HEIGHT, MENU_ENTRY_HEIGHT, MENU_PADDING, NEO_FIGURE_SCALE,
    PARTICIPANT_CIRCLE_RADIUS,
};
use std::fmt::Write;

/// Render a laid-out sequence diagram to an SVG document string.
pub fn to_svg(s: &LaidOutSequence, background: &crate::Background) -> String {
    let mut out = String::new();
    let mut aria = String::new();
    if s.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    if s.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    let _ = write!(
        out,
        concat!(
            r#"<svg aria-roledescription="sequence" role="graphics-document document""#,
            r#"{aria}{bg} xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}" "#,
            r#"viewBox="{vx} {vy} {vw} {vh}" id="{id}">"#,
        ),
        aria = aria,
        bg = super::background_attr(background),
        w = n(s.width),
        h = n(s.height),
        vx = n(s.vb_min_x),
        vy = n(s.vb_min_y),
        vw = n(s.vb_w),
        vh = n(s.vb_h),
        id = ID,
    );

    if let Some(t) = &s.acc_title {
        let _ = write!(out, r#"<title id="chart-title-{ID}">{}</title>"#, esc(t));
    }
    if let Some(d) = &s.acc_descr {
        let _ = write!(out, r#"<desc id="chart-desc-{ID}">{}</desc>"#, esc(d));
    }

    // mermaid writes the font the configuration names on the text too.
    let font = message_font_family(&s.theme_vars)
        .map(|f| format!("font-family: {}; ", esc(&f)))
        .unwrap_or_default();

    // 0a. Participant `box` groupings (drawn behind everything). mermaid
    //     lowers each in turn, reversing the order.
    for b in s.boxes.iter().rev() {
        let _ = write!(out, "<g>");
        let fill = b.color.as_deref().unwrap_or("transparent");
        let _ = write!(
            out,
            concat!(
                r#"<rect x="{x}" y="{y}" fill="{f}" stroke="rgb(0,0,0, 0.5)" width="{w}" "#,
                r#"height="{h}" class="rect"/>"#,
            ),
            x = n(b.x),
            y = n(b.y),
            f = esc(fill),
            w = n(b.w),
            h = n(b.h),
        );
        tspan_label(
            &mut out,
            b.label_cx,
            b.label_y,
            &b.name_lines,
            "text",
            &font,
        );
        let _ = write!(out, "</g>");
    }

    // 0b. Coloured `rect` background regions (behind everything). Emitted in
    //     reverse close-order so an inner (later-listed) nested rect draws on
    //     top of its enclosing rect (mermaid lowers each, reversing the order).
    for r in s.rects.iter().rev() {
        let _ = write!(
            out,
            r#"<rect x="{x}" y="{y}" fill="{f}" width="{w}" height="{h}" class="rect"/>"#,
            x = n(r.x),
            y = n(r.y),
            f = esc(&r.fill),
            w = n(r.w),
            h = n(r.h),
        );
    }

    // 1. Bottom (footer) participants, reverse order. A figure leaves only an
    //    empty `<g>` here: mermaid lowers the group of its (missing) lifeline,
    //    and draws the figure later.
    let actor_border = esc(&s.theme_vars.inline_color("actorBorder"));
    let actor_bkg = esc(&s.theme_vars.inline_color("actorBkg"));
    let last = s.actors.len().saturating_sub(1);
    let footer = |i: usize, actor| Head {
        actor,
        // A destroyed actor's footer sits at its destroy point, not the bottom.
        y: if actor.destroyed {
            actor.stopy
        } else {
            s.bottom_y
        },
        height: actor.footer_height,
        top: false,
        // mermaid's counter stays at the last participant.
        index: last,
        border: &actor_border,
        fill: &actor_bkg,
        colors: actor_colors(s, i),
        look: s.look,
        font: &font,
    };
    let header = |index, actor| Head {
        actor,
        y: actor.starty,
        height: actor.height,
        top: true,
        index,
        border: &actor_border,
        fill: &actor_bkg,
        colors: actor_colors(s, index),
        look: s.look,
        font: &font,
    };
    let feet: &[PlacedActor] = if s.mirror_actors { &s.actors } else { &[] };
    for (i, a) in feet.iter().enumerate().rev() {
        if a.kind.is_figure() {
            out.push_str("<g></g>");
        } else {
            footer(i, a).draw_box(&mut out);
        }
    }
    // 2. Top participants with lifelines, reverse participant order (id carries
    //    the forward index, matching mermaid's `actor{N}`/`root-{N}`). For
    //    figures, only the lifeline `<g>` is lowered here.
    for (i, a) in s.actors.iter().enumerate().rev() {
        out.push_str("<g");
        if !s.force_menus && s.menus.iter().any(|m| m.actor == i) {
            // Toggle the menu, which is drawn last.
            let _ = write!(
                out,
                concat!(
                    r#" onclick="var pu = document.getElementById('actor{i}_popup'); "#,
                    r#"if (pu != null) {{ pu.style.display = "#,
                    r#"pu.style.display == 'block' ? 'none' : 'block'; }}" cursor="pointer""#,
                ),
                i = i,
            );
        }
        let _ = write!(
            out,
            concat!(
                r#"><line id="actor{i}" x1="{cx}" y1="{y1}" x2="{cx}" y2="{y2}" "#,
                r##"class="actor-line 200" stroke-width="0.5px" stroke="#999" "##,
                r#"name="{name}" data-et="life-line" data-id="{name}"/>"#,
            ),
            i = i,
            cx = n(a.cx()),
            y1 = n(a.starty + lifeline_offset(a)),
            y2 = n(a.stopy),
            name = esc(&a.id),
        );
        if !a.kind.is_figure() {
            header(i, a).draw_box(&mut out);
        }
        out.push_str("</g>");
    }

    // 3. <style> (content is not structurally compared; kept compact but real).
    let _ = write!(out, "<style>{}</style>", s.theme_vars.stylesheet(STYLE));
    // 4. Empty <g> skeleton mermaid leaves behind.
    out.push_str("<g></g>");
    // 5. Actor icon symbols + 6. arrow markers (verbatim from the oracle).
    out.push_str(seq_defs::SYMBOL_DEFS);
    out.push_str(seq_defs::MARKER_DEFS);
    if s.look == Look::Neo {
        // mermaid gives this one the opposite colour of its others, and no
        // diagram id.
        let flood = match s.theme_vars.theme() {
            Theme::Redux | Theme::ReduxColor => "#000000",
            _ => "#FFFFFF",
        };
        let _ = write!(
            out,
            concat!(
                r#"<defs><filter id="drop-shadow" height="130%" width="130%"><feDropShadow "#,
                r#"dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="{}"/>"#,
                r#"</filter></defs>"#,
            ),
            flood,
        );
    }

    // 7. Notes and control-structure boxes, in event order (both precede the
    //    figures and all messages in mermaid's DOM).
    let mut pre: Vec<(usize, PreElem)> = Vec::new();
    pre.extend(s.notes.iter().map(|nt| (nt.id, PreElem::Note(nt))));
    pre.extend(s.blocks.iter().map(|b| (b.id, PreElem::Block(b))));
    pre.extend(
        s.activations
            .iter()
            .map(|a| (a.order, PreElem::Activation(a))),
    );
    pre.extend(s.open_activations.iter().map(|&id| (id, PreElem::Anchor)));
    pre.sort_by_key(|(id, _)| *id);
    for (_, el) in &pre {
        match el {
            PreElem::Note(nt) => note_box(&mut out, nt, s.look, &font),
            PreElem::Block(b) => block_box(&mut out, b, s.look, &font),
            PreElem::Activation(a) => activation_bar(&mut out, a, s),
            PreElem::Anchor => out.push_str("<g></g>"),
        }
    }
    // 7b. Top figures (not lowered, so they land here in participant order).
    for (i, a) in s.actors.iter().enumerate() {
        if a.kind.is_figure() {
            header(i, a).draw_figure(&mut out);
        }
    }
    for m in &s.messages {
        message(&mut out, m, &s.actors, &font);
    }

    // Bottom (footer) figures are drawn after the messages (footer pass).
    for (i, a) in feet.iter().enumerate().filter(|(_, a)| a.kind.is_figure()) {
        footer(i, a).draw_figure(&mut out);
    }

    // 8. Link menus and title.
    for m in &s.menus {
        menu(&mut out, s, m, &font);
    }
    if let Some(t) = &s.title {
        let _ = write!(
            out,
            r#"<text x="{x}" y="-25">{t}</text>"#,
            x = n(s.title_x),
            t = esc(t),
        );
    }

    out.push_str("</svg>");
    out
}

/// Emit a participant's link menu.
fn menu(out: &mut String, s: &LaidOutSequence, m: &PlacedMenu, font: &str) {
    let actor = &s.actors[m.actor];
    let end = if s.mirror_actors {
        "actor-bottom"
    } else {
        "actor-top"
    };
    // Styled like the participant's box. mermaid keeps no class for `queue`.
    let class = match actor.kind {
        ParticipantKind::Queue => String::new(),
        _ => format!(" {} {end}", esc(base_class(actor))),
    };
    let radius = match actor.kind {
        ParticipantKind::Participant => box_radius(s.look),
        _ => 0,
    };
    let _ = write!(
        out,
        concat!(
            r#"<g id="actor{i}_popup" class="actorPopupMenu" display="{display}">"#,
            r##"<rect class="actorPopupMenuPanel{class}" x="{x}" y="{y}" fill="{fill}" "##,
            r##"stroke="#666" width="{w}" height="{h}" rx="{r}" ry="{r}"/>"##,
        ),
        i = m.actor,
        display = if s.force_menus {
            // Not a valid value, so it does show.
            "block !important"
        } else {
            "none"
        },
        class = class,
        x = n(actor.x),
        y = n(m.y),
        fill = base_fill(actor),
        w = n(m.width),
        h = n(m.height),
        r = radius,
    );
    let x = n(actor.x + 10.0);
    for (i, (lines, url)) in m.entries.iter().enumerate() {
        let y = m.y + MENU_PADDING + 10.0 + i as f64 * MENU_ENTRY_HEIGHT;
        let _ = write!(out, r#"<a xlink:href="{}" target="_blank">"#, esc(url));
        for (j, line) in lines.iter().enumerate() {
            let _ = write!(
                out,
                concat!(
                    r#"<text x="{x}" y="{y}" dominant-baseline="central" "#,
                    r#"alignment-baseline="central" class="actor" "#,
                    r#"style="text-anchor: start; font-size: 16px; font-weight: 400; {font}">"#,
                    r#"<tspan x="{x}" dy="{dy}">{t}</tspan></text>"#,
                ),
                font = font,
                x = x,
                y = n(y),
                dy = n(j as f64 * 16.0 - 16.0 * (lines.len() as f64 - 1.0) / 2.0),
                t = esc(line),
            );
        }
        out.push_str("</a>");
    }
    out.push_str("</g>");
}

/// The `data-look` attribute mermaid marks what the `neo` look restyles with.
fn look_attr(look: Look) -> &'static str {
    match look {
        Look::Neo => r#" data-look="neo""#,
        _ => "",
    }
}

/// The inline style of participant `i`'s box and activations in the themes that
/// give each its own colours.
fn actor_colors(s: &LaidOutSequence, i: usize) -> Option<String> {
    if !s.theme_vars.theme().is_colorful() {
        return None;
    }
    let mut style = String::new();
    for (property, colors) in [("stroke", "borderColorArray"), ("fill", "bkgColorArray")] {
        let name = format!("{colors}.{}", i % 12);
        if s.theme_vars.find(&name).is_some() {
            let color = esc(&s.theme_vars.inline_color(&name));
            let _ = write!(style, "{property}: {color}; ");
        }
    }
    Some(style.trim_end().to_string())
}

/// The corner radius of a plain participant.
fn box_radius(look: Look) -> u32 {
    match look {
        Look::Neo => 6,
        _ => 3,
    }
}

/// The CSS class of a box-like participant: that of its `properties`, if any.
fn base_class(a: &PlacedActor) -> &str {
    a.class.as_deref().unwrap_or("actor")
}

/// The `fill` of a box-like participant, which is another with its own class.
fn base_fill(a: &PlacedActor) -> &'static str {
    match a.class {
        Some(_) => "#EDF2AE",
        None => "#eaeaea",
    }
}

/// How far below the top of a participant its lifeline starts.
fn lifeline_offset(a: &PlacedActor) -> f64 {
    match a.kind {
        ParticipantKind::Participant | ParticipantKind::Collections | ParticipantKind::Queue => {
            a.height
        }
        ParticipantKind::Database => a.height + 10.0,
        ParticipantKind::Control | ParticipantKind::Entity => 75.0,
        ParticipantKind::Actor | ParticipantKind::Boundary => 80.0,
    }
}

/// A participant as drawn at one end of its lifeline. The shapes are those of
/// mermaid's `drawActorType*` functions, whose offsets often differ between the
/// two ends.
struct Head<'a> {
    actor: &'a PlacedActor,
    y: f64,
    height: f64,
    /// At the top of the lifeline, not the foot.
    top: bool,
    /// The number in the ids.
    index: usize,
    /// The theme's `actorBorder` and `actorBkg`, which mermaid writes inline.
    border: &'a str,
    fill: &'a str,
    /// How it is painted in the colourful themes, each its own way.
    colors: Option<String>,
    look: Look,
    font: &'a str,
}

impl Head<'_> {
    fn end_class(&self) -> &'static str {
        if self.top {
            "actor-top"
        } else {
            "actor-bottom"
        }
    }

    /// The classes of a box-like participant.
    fn box_class(&self) -> String {
        format!("{} {}", esc(base_class(self.actor)), self.end_class())
    }

    /// The `data-*` attributes, which only the top has.
    fn data(&self) -> String {
        if !self.top {
            return String::new();
        }
        format!(
            r#" data-et="participant" data-type="{}" data-id="{}""#,
            self.actor.kind.name(),
            esc(&self.actor.id),
        )
    }

    /// Emit the label centred in a box of the head's height, `dy` below it.
    fn label(&self, out: &mut String, dx: f64, dy: f64, class: &str) {
        // A stick figure's label goes by the figure's own height, unscaled.
        let height = match self.actor.kind {
            ParticipantKind::Actor => ACTOR_FIGURE_HEIGHT,
            _ => self.height,
        };
        let (cx, cy) = (self.actor.cx() + dx, self.y + dy + height / 2.0);
        tspan_label(out, cx, cy, &self.actor.label_lines, class, self.font);
    }

    /// The attribute that casts its shadow, in the `neo` look.
    fn shadow(&self) -> &'static str {
        match self.look {
            Look::Neo => r##" filter="url(#drop-shadow)""##,
            _ => "",
        }
    }

    /// The `style` attribute with its own colours, else `other`.
    fn style(&self, other: &str) -> String {
        match self.colors.as_deref().unwrap_or(other) {
            "" => String::new(),
            style => format!(r#" style="{style}""#),
        }
    }

    /// Emit a box-like participant.
    fn draw_box(&self, out: &mut String) {
        out.push_str("<g");
        if self.top {
            let _ = write!(out, r#" id="root-{}"{}"#, self.index, look_attr(self.look));
        }
        if self.actor.kind == ParticipantKind::Collections {
            out.push_str(self.shadow());
        }
        if self.actor.kind == ParticipantKind::Queue {
            let _ = write!(out, r#" class="{}""#, self.box_class());
        }
        let _ = write!(out, "{}>", self.data());
        match self.actor.kind {
            ParticipantKind::Collections => self.collections(out),
            ParticipantKind::Queue => self.queue(out),
            ParticipantKind::Database => self.database(out),
            _ => {
                let r = box_radius(self.look);
                let corners = format!(r#" rx="{r}" ry="{r}"{}"#, self.shadow());
                self.rect(out, 0.0, &corners, &self.box_class());
                self.label(out, 0.0, 0.0, "actor actor-box");
            }
        }
        out.push_str("</g>");
    }

    /// Emit the participant's rect, moved down and to the left by `offset`.
    fn rect(&self, out: &mut String, offset: f64, corners: &str, class: &str) {
        let _ = write!(
            out,
            concat!(
                r##"<rect x="{x}" y="{y}" fill="{fill}" stroke="#666" width="{w}" "##,
                r#"height="{h}" name="{name}"{corners} class="{class}"{look}{style}/>"#,
            ),
            look = look_attr(self.look),
            style = self.style(""),
            x = n(self.actor.x - offset),
            y = n(self.y + offset),
            fill = base_fill(self.actor),
            w = n(self.actor.width),
            h = n(self.height),
            name = esc(&self.actor.id),
            corners = corners,
            class = class,
        );
    }

    fn collections(&self, out: &mut String) {
        const OFFSET: f64 = 6.0;
        self.rect(out, 0.0, "", &self.box_class());
        self.rect(out, OFFSET, "", "actor");
        self.label(out, -OFFSET, OFFSET, "actor actor-box");
    }

    fn queue(&self, out: &mut String) {
        let (w, h) = (self.actor.width, self.height);
        let ry = h / 2.0;
        let rx = ry / (2.5 + h / 50.0);
        let start = format!("M {},{}", n(self.actor.x), n(self.y + ry));
        let arc = format!("a {},{} 0 0 0 0,", n(rx), n(ry));
        // The paths keep the line breaks of mermaid's.
        let _ = write!(
            out,
            concat!(
                r#"<g transform="translate({rx}, {up})"{shadow}{style}><path d="{start}&#10;    {arc}{h}&#10;"#,
                r#"    h {inner}&#10;    {arc}-{h}&#10;    Z&#10;  "/></g>"#,
                r#"<g transform="translate({right}, {up})"{style}>"#,
                r#"<path d="{start}&#10;      {arc}{h}"/></g>"#,
            ),
            shadow = self.shadow(),
            style = self.style(""),
            rx = n(rx),
            up = n(-ry),
            start = start,
            arc = arc,
            h = n(h),
            inner = n(w - 2.0 * rx),
            right = n(w - rx),
        );
        self.label(out, 0.0, 0.0, "actor actor-box");
    }

    fn database(&self, out: &mut String) {
        // As tall as it is wide.
        let w = self.actor.width / 3.0;
        let rx = w / 2.0;
        let ry = rx / (2.5 + w / 50.0);
        let _ = write!(
            out,
            concat!(
                r#"<g class="{class}" transform="translate({w}, {ry})"{shadow}{style}>"#,
                r#"<path d="&#10;  M {x},{y}&#10;  a {rx},{ry} 0 0 0 {w},0&#10;"#,
                r#"  a {rx},{ry} 0 0 0 -{w},0&#10;  l 0,{side}&#10;"#,
                r#"  a {rx},{ry} 0 0 0 {w},0&#10;  l 0,-{side}&#10;"/></g>"#,
            ),
            class = self.box_class(),
            shadow = self.shadow(),
            style = self.style(&format!("stroke: {};", self.border)),
            x = n(self.actor.x),
            y = n(self.y + ry),
            w = n(w),
            rx = n(rx),
            ry = n(ry),
            side = n(w - 2.0 * ry),
        );
        self.label(out, 0.0, 35.0, "actor actor-box");
    }

    /// Emit a figure.
    fn draw_figure(&self, out: &mut String) {
        let kind = self.actor.kind;
        let (class, transform, style) = match kind {
            ParticipantKind::Entity => (
                "actor",
                if self.top {
                    "translate(0, 6)"
                } else {
                    "translate(0, 22)"
                },
                String::new(),
            ),
            ParticipantKind::Control => (
                "actor-man",
                "",
                format!("stroke: {}; fill: {};", self.border, self.fill),
            ),
            ParticipantKind::Boundary => (
                "actor-man",
                "translate(0,21)",
                format!("stroke: {};", self.border),
            ),
            _ => ("actor-man", "", format!("stroke: {};", self.border)),
        };
        let _ = write!(
            out,
            r#"<g class="{class} {end}" name="{name}""#,
            class = class,
            end = self.end_class(),
            name = esc(&self.actor.id),
        );
        if !transform.is_empty() {
            let _ = write!(out, r#" transform="{transform}""#);
        }
        out.push_str(&self.style(&style));
        if matches!(kind, ParticipantKind::Entity | ParticipantKind::Boundary) {
            out.push_str(self.shadow());
        }
        let _ = write!(out, "{}>", self.data());
        let label_dy = match kind {
            ParticipantKind::Boundary => self.boundary(out),
            ParticipantKind::Control => self.control(out),
            ParticipantKind::Entity => self.entity(out),
            _ => self.stick_figure(out),
        };
        self.label(out, 0.0, label_dy, "actor actor-man");
        out.push_str("</g>");
    }

    // Each figure returns how far its label is moved down.

    fn stick_figure(&self, out: &mut String) -> f64 {
        // Smaller in the `neo` look, and moved down to stay in place.
        let (k, down) = match self.look {
            Look::Neo => (NEO_FIGURE_SCALE, 30.0 * (1.0 - NEO_FIGURE_SCALE)),
            _ => (1.0, 0.0),
        };
        let cx = self.actor.cx();
        let at = |x: f64, y: f64| (cx + x * k, self.y + down + y * k);
        // Only the torso and arms carry ids.
        let torso = format!(r#" id="actor-man-torso{}""#, self.index);
        let arms = format!(r#" id="actor-man-arms{}""#, self.index);
        line(out, &torso, at(0.0, 25.0), at(0.0, 45.0));
        line(out, &arms, at(-18.0, 33.0), at(18.0, 33.0));
        line(out, "", at(-18.0, 60.0), at(0.0, 45.0));
        line(out, "", at(0.0, 45.0), at(16.0, 60.0));
        self.sized_circle(out, at(0.0, 10.0).1, 15.0, k);
        match self.look {
            Look::Neo => down + 35.0 * k - 10.0,
            _ => 35.0,
        }
    }

    fn boundary(&self, out: &mut String) -> f64 {
        let r = PARTICIPANT_CIRCLE_RADIUS;
        let (cx, cy) = (self.actor.cx(), self.y + 12.0);
        let bar = cx - r * 2.5;
        let torso = format!(r#" id="actor-man-torso{}""#, self.index);
        let arms = format!(r#" id="actor-man-arms{}""#, self.index);
        line(out, &torso, (bar, cy), (cx - 15.0, cy));
        line(out, &arms, (bar, cy - 10.0), (bar, cy + 10.0));
        let _ = write!(
            out,
            r#"<circle cx="{}" cy="{}" r="{}"/>"#,
            n(cx),
            n(cy),
            n(r)
        );
        15.0
    }

    fn control(&self, out: &mut String) -> f64 {
        let r = PARTICIPANT_CIRCLE_RADIUS;
        let (cx, cy) = (self.actor.cx(), self.y + 32.0);
        let _ = write!(
            out,
            concat!(
                r#"<defs><marker id="{id}-filled-head-control" refX="11" refY="5.8" "#,
                r#"markerWidth="20" markerHeight="28" orient="172.5" stroke-width="1.2">"#,
                r#"<path d="M 14.4 5.6 L 7.2 10.4 L 8.8 5.6 L 7.2 0.8 Z"/></marker></defs>"#,
                r#"<circle cx="{cx}" cy="{cy}" r="{r}" filter="{shadow}"/>"#,
                r#"<line marker-end="url(#{id}-filled-head-control)" transform="translate({cx}, {top})"/>"#,
            ),
            id = ID,
            shadow = match self.look {
                Look::Neo => "url(#drop-shadow)",
                _ => "",
            },
            cx = n(cx),
            cy = n(cy),
            r = n(r),
            top = n(cy - r),
        );
        r + if self.top { 12.0 } else { 5.0 }
    }

    fn entity(&self, out: &mut String) -> f64 {
        let r = PARTICIPANT_CIRCLE_RADIUS;
        let cx = self.actor.cx();
        let (cy, label_dy) = if self.top {
            (self.y + 25.0, 30.0)
        } else {
            (self.y + 10.0, 15.0)
        };
        self.sized_circle(out, cy, r, 1.0);
        let base = cy + r;
        line(out, r#" stroke-width="2""#, (cx - r, base), (cx + r, base));
        label_dy
    }

    /// Emit a circle with the participant's size on it, which has no effect.
    fn sized_circle(&self, out: &mut String, cy: f64, r: f64, scale: f64) {
        let _ = write!(
            out,
            r#"<circle cx="{}" cy="{}" r="{}" width="{}" height="{}"/>"#,
            n(self.actor.cx()),
            n(cy),
            n(r * scale),
            n(self.actor.width * scale),
            n(self.height * scale),
        );
    }
}

/// Emit a `<line>` with `attrs` (each after a space) on it.
fn line(out: &mut String, attrs: &str, from: (f64, f64), to: (f64, f64)) {
    let _ = write!(
        out,
        r#"<line{attrs} x1="{}" y1="{}" x2="{}" y2="{}"/>"#,
        n(from.0),
        n(from.1),
        n(to.0),
        n(to.1),
    );
}

/// Emit a participant's or box's label (`byTspan`): one `<text>` per `<br>` line,
/// all at the box centre `cy`, with each `<tspan>` vertically centred via
/// `dy = i*16 - 16*(lines-1)/2`.
fn tspan_label(out: &mut String, cx: f64, cy: f64, lines: &[String], class: &str, font: &str) {
    let count = lines.len().max(1) as f64;
    for (i, line) in lines.iter().enumerate() {
        let dy = i as f64 * 16.0 - 16.0 * (count - 1.0) / 2.0;
        let _ = write!(
            out,
            concat!(
                r#"<text x="{cx}" y="{cy}" dominant-baseline="central" alignment-baseline="central" "#,
                r#"class="{class}" style="text-anchor: middle; font-size: 16px; font-weight: 400; {font}">"#,
                r#"<tspan x="{cx}" dy="{dy}">{t}</tspan></text>"#,
            ),
            font = font,
            cx = n(cx),
            cy = n(cy),
            class = class,
            dy = n(dy),
            t = esc(line_or_zwsp(line)),
        );
    }
}

/// A pre-message element (note or control-structure block), for event-ordered
/// emission.
enum PreElem<'a> {
    Note(&'a crate::layout::sequence::PlacedNote),
    Block(&'a crate::layout::sequence::PlacedBlock),
    Activation(&'a crate::layout::sequence::PlacedActivation),
    /// The empty group of an activation that never ends.
    Anchor,
}

/// Emit an activation bar: `<g><rect class="activationN"/></g>`.
fn activation_bar(
    out: &mut String,
    a: &crate::layout::sequence::PlacedActivation,
    s: &LaidOutSequence,
) {
    let style = actor_colors(s, a.actor).map(|mut c| {
        if !c.contains("fill:") {
            let fill = esc(&s.theme_vars.inline_color("mainBkg"));
            let _ = write!(c, " fill: {fill};");
        }
        format!(r#" style="{c}""#)
    });
    let _ = write!(
        out,
        concat!(
            r##"<g><rect x="{x}" y="{y}" fill="#EDF2AE" stroke="#666" width="{w}" height="{h}" "##,
            r#"class="activation{c}"{look}{style}/></g>"#,
        ),
        look = look_attr(s.look),
        style = style.unwrap_or_default(),
        x = n(a.x),
        y = n(a.y),
        w = n(a.w),
        h = n(a.h),
        c = a.class_idx,
    );
}

/// Emit a control-structure box: 4 `loopLine`s, section dividers, the corner
/// `labelBox` polygon + `labelText`, the `loopText` condition, and section
/// titles — matching mermaid's `drawLoop`.
fn block_box(out: &mut String, b: &crate::layout::sequence::PlacedBlock, look: Look, font: &str) {
    let _ = write!(
        out,
        r#"<g data-et="control-structure" data-id="i{}">"#,
        b.id
    );
    let line = |out: &mut String, x1: f64, y1: f64, x2: f64, y2: f64, dashed: bool| {
        let style = if dashed {
            r#" style="stroke-dasharray: 3, 3;""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" class="loopLine"{}/>"#,
            n(x1),
            n(y1),
            n(x2),
            n(y2),
            style,
        );
    };
    // Box border: top, right, bottom, left.
    line(out, b.startx, b.starty, b.stopx, b.starty, false);
    line(out, b.stopx, b.starty, b.stopx, b.stopy, false);
    line(out, b.startx, b.stopy, b.stopx, b.stopy, false);
    line(out, b.startx, b.starty, b.startx, b.stopy, false);
    // Section dividers (else/and).
    for (y, _) in &b.sections {
        line(out, b.startx, *y, b.stopx, *y, true);
    }
    // Corner label tab + keyword.
    let tab = if look == Look::Neo { 35.0 } else { 20.0 };
    let _ = write!(
        out,
        r#"<polygon points="{}" class="labelBox"/>"#,
        genpoints(b.startx, b.starty, 50.0, tab, 7.0),
    );
    let _ = write!(
        out,
        concat!(
            r#"<text x="{x}" y="{y}" text-anchor="middle" dominant-baseline="middle" "#,
            r#"alignment-baseline="middle" class="labelText" style="{font}font-size: 16px; font-weight: 400;">{t}</text>"#,
        ),
        font = font,
        x = n((b.startx + 25.0).round()),
        y = n((b.starty + tab / 2.0 + 2.5).round()),
        t = esc(&b.label),
    );
    // Condition text. mermaid draws an empty line if there is none.
    let y = |top: f64, line: usize| n((top + 17.5 + line as f64 * b.line_height).round());
    let cx = n(b.startx + 25.0 + (b.stopx - b.startx) / 2.0);
    let title: &[String] = if b.title.is_empty() {
        &[String::new()]
    } else {
        &b.title
    };
    for (i, line) in title.iter().enumerate() {
        let _ = write!(
            out,
            concat!(
                r#"<text x="{x}" y="{y}" text-anchor="middle" class="loopText" "#,
                r#"style="{font}font-size: 16px; font-weight: 400;"><tspan x="{x}">{t}</tspan></text>"#,
            ),
            font = font,
            x = cx,
            y = y(b.starty, i),
            t = esc(line_or_zwsp(line)),
        );
    }
    // Section titles (else/and conditions).
    let cx = n(b.startx + (b.stopx - b.startx) / 2.0);
    for (top, title) in &b.sections {
        for (i, line) in title.iter().enumerate() {
            let _ = write!(
                out,
                concat!(
                    r#"<text x="{x}" y="{y}" text-anchor="middle" class="sectionTitle" "#,
                    r#"style="{font}font-size: 16px; font-weight: 400;">{t}</text>"#,
                ),
                font = font,
                x = cx,
                y = y(*top, i),
                t = esc(line_or_zwsp(line)),
            );
        }
    }
    out.push_str("</g>");
}

/// mermaid's `genPoints` for the label tab polygon (cut corner).
fn genpoints(x: f64, y: f64, w: f64, h: f64, cut: f64) -> String {
    format!(
        "{},{} {},{} {},{} {},{} {},{}",
        n(x),
        n(y),
        n(x + w),
        n(y),
        n(x + w),
        n(y + h - cut),
        n(x + w - cut * 1.2),
        n(y + h),
        n(x),
        n(y + h),
    )
}

/// Emit a note: `<g data-et="note">` wrapping a `note` rect + `noteText`.
fn note_box(out: &mut String, note: &crate::layout::sequence::PlacedNote, look: Look, font: &str) {
    let cx = note.x + note.width / 2.0;
    let _ = write!(out, r#"<g data-et="note" data-id="i{id}">"#, id = note.id,);
    let _ = write!(
        out,
        concat!(
            r##"<rect x="{x}" y="{y}" fill="#EDF2AE" stroke="#666" width="{w}" height="{h}" "##,
            r#"class="note"{look}/>"#,
        ),
        look = look_attr(look),
        x = n(note.x),
        y = n(note.y),
        w = n(note.width),
        h = n(note.height),
    );
    // One `<text>` (with a `<tspan>`) per display line, stepping y.
    for (i, line) in note.lines.iter().enumerate() {
        let _ = write!(
            out,
            concat!(
                r#"<text x="{cx}" y="{ty}" text-anchor="middle" dominant-baseline="middle" "#,
                r#"alignment-baseline="middle" class="noteText" dy="1em" "#,
                r#"style="{font}font-size: 16px; font-weight: 400;"><tspan x="{cx}">{t}</tspan></text>"#,
            ),
            font = font,
            cx = n(cx),
            ty = n(note.y + 5.0 + i as f64 * note.line_height),
            t = esc(line_or_zwsp(line)),
        );
    }
    out.push_str("</g>");
}

/// Emit one message: label `<text>`, arrow `<line>`, and autonumber elements.
fn message(
    out: &mut String,
    m: &PlacedMessage,
    actors: &[crate::layout::sequence::PlacedActor],
    font: &str,
) {
    let (lo, hi) = (m.start_x.min(m.stop_x), m.start_x.max(m.stop_x));
    let text_x = (lo + (hi - lo) / 2.0).round();
    // One `<text>` per `<br>`-separated line, stepping y (mermaid uses separate
    // texts for messageText, not tspans).
    for (line, y) in m.lines.iter().zip(&m.text_y) {
        let _ = write!(
            out,
            concat!(
                r#"<text x="{x}" y="{y}" text-anchor="middle" dominant-baseline="middle" "#,
                r#"alignment-baseline="middle" style="{font}font-size: 16px; font-weight: 400;" "#,
                r#"class="messageText" dy="1em">{t}</text>"#,
            ),
            font = font,
            x = n(text_x),
            y = n(*y),
            t = esc(line_or_zwsp(line)),
        );
    }

    let dotted = m.arrow.is_dotted();
    let class = if dotted {
        "messageLine1"
    } else {
        "messageLine0"
    };
    let style = if dotted {
        r#" style="stroke-dasharray: 3, 3; fill: none;""#
    } else {
        r#" style="fill: none;""#
    };
    let end_marker = end_marker_id(m.arrow);
    let marker_end = match end_marker {
        Some(mk) => format!(r#" marker-end="url(#{ID}-{mk})""#),
        None => String::new(),
    };
    let start_marker = match m.arrow {
        SeqArrow::BiSolid | SeqArrow::BiDotted => Some("arrowhead"),
        // Reverse directional arrows put the head at the source (the opposite
        // top/bottom head).
        SeqArrow::SolidTopRev | SeqArrow::SolidTopRevDotted => Some("solidBottomArrowHead"),
        SeqArrow::SolidBottomRev | SeqArrow::SolidBottomRevDotted => Some("solidTopArrowHead"),
        SeqArrow::StickTopRev | SeqArrow::StickTopRevDotted => Some("stickBottomArrowHead"),
        SeqArrow::StickBottomRev | SeqArrow::StickBottomRevDotted => Some("stickTopArrowHead"),
        _ => None,
    };
    let marker_start = match start_marker {
        Some(mk) => format!(r#" marker-start="url(#{ID}-{mk})""#),
        None => String::new(),
    };
    if m.self_loop {
        // Cubic loop bulging right: M sx,Y C sx+60,Y-10 sx+60,Y+30 sx,Y+20.
        // A number pushes a head at the start of the loop to the right, and
        // mermaid sets the line's `x1`/`x2` on the path too (with no effect).
        let sx = m.start_x;
        let y = m.line_y;
        let numbered = m.seq_num.is_some();
        let lx = if numbered && start_marker.is_some() {
            sx + 10.0
        } else {
            sx
        };
        let mut line_attrs = String::new();
        if numbered {
            let _ = write!(line_attrs, r#" x1="{}""#, n(m.line_x.0));
            if m.arrow.is_reverse() {
                let _ = write!(line_attrs, r#" x2="{}""#, n(m.line_x.1));
            }
        }
        let _ = write!(
            out,
            concat!(
                r#"<path d="M {lx},{y} C {c1x},{y1} {c2x},{y2} {sx},{y3}"{la} class="{class}" "#,
                r#"data-et="message" data-id="i{idx}" data-from="{from}" data-to="{to}" "#,
                r#"stroke-width="2" stroke="none"{me}{ms}{style}/>"#,
            ),
            sx = n(sx),
            y = n(y),
            lx = n(lx),
            c1x = n(lx + 60.0),
            c2x = n(sx + 60.0),
            la = line_attrs,
            y1 = n(y - 10.0),
            y2 = n(y + 30.0),
            y3 = n(y + 20.0),
            class = class,
            idx = m.id,
            from = esc(&actors[m.from].id),
            to = esc(&actors[m.to].id),
            me = marker_end,
            ms = marker_start,
            style = style,
        );
    } else {
        let _ = write!(
            out,
            concat!(
                r#"<line x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" class="{class}" "#,
                r#"data-et="message" data-id="i{idx}" data-from="{from}" data-to="{to}" "#,
                r#"stroke-width="2" stroke="none"{me}{ms}{style}/>"#,
            ),
            x1 = n(m.line_x.0),
            x2 = n(m.line_x.1),
            y = n(m.line_y),
            class = class,
            idx = m.id,
            from = esc(&actors[m.from].id),
            to = esc(&actors[m.to].id),
            me = marker_end,
            ms = marker_start,
            style = style,
        );
    }

    if !m.circles.is_empty() {
        out.push_str("<g>");
        for cx in &m.circles {
            let _ = write!(
                out,
                r#"<circle cx="{}" cy="{}" r="5" width="10" height="10"/>"#,
                n(*cx),
                n(m.line_y),
            );
        }
        out.push_str("</g>");
    }

    if let Some(seq) = m.seq_num {
        // Autonumber circle (drawn by the zero-length line's marker) + number.
        let ax = m.num_x;
        let seq = seq.to_string();
        let fs = match seq.len() {
            0..=3 => "12px",
            4..=5 => "9px",
            _ => "7px",
        };
        let _ = write!(
            out,
            concat!(
                r#"<line x1="{ax}" y1="{y}" x2="{ax}" y2="{y}" stroke-width="0" "#,
                r#"marker-start="url(#{id}-sequencenumber)"/>"#,
                r#"<text x="{ax}" y="{ty}" font-family="sans-serif" font-size="{fs}" "#,
                r#"text-anchor="middle" class="sequenceNumber">{seq}</text>"#,
            ),
            ax = n(ax),
            y = n(m.line_y),
            id = ID,
            ty = n(m.line_y + 4.0),
            fs = fs,
            seq = seq,
        );
    }
}

/// The marker id (suffix) painted at a message's target, or `None` for open
/// arrows which draw no head.
fn end_marker_id(arrow: SeqArrow) -> Option<&'static str> {
    match arrow {
        SeqArrow::SolidArrow | SeqArrow::DottedArrow | SeqArrow::BiSolid | SeqArrow::BiDotted => {
            Some("arrowhead")
        }
        SeqArrow::SolidCross | SeqArrow::DottedCross => Some("crosshead"),
        SeqArrow::SolidPoint | SeqArrow::DottedPoint => Some("filled-head"),
        // Directional (non-reverse) arrows point at the target.
        SeqArrow::SolidTop | SeqArrow::SolidTopDotted => Some("solidTopArrowHead"),
        SeqArrow::SolidBottom | SeqArrow::SolidBottomDotted => Some("solidBottomArrowHead"),
        SeqArrow::StickTop | SeqArrow::StickTopDotted => Some("stickTopArrowHead"),
        SeqArrow::StickBottom | SeqArrow::StickBottomDotted => Some("stickBottomArrowHead"),
        // Open + reverse directional arrows draw no end marker.
        SeqArrow::SolidOpen
        | SeqArrow::DottedOpen
        | SeqArrow::SolidTopRev
        | SeqArrow::SolidBottomRev
        | SeqArrow::SolidTopRevDotted
        | SeqArrow::SolidBottomRevDotted
        | SeqArrow::StickTopRev
        | SeqArrow::StickBottomRev
        | SeqArrow::StickTopRevDotted
        | SeqArrow::StickBottomRevDotted => None,
    }
}

/// mermaid's sequence stylesheet, its colours left as `${variable}`s. These
/// rules override the elements' presentation attributes (lifeline stroke,
/// loop-line dash/colour, activation fill, all-`line` width), so emitting them
/// is what makes the render match the oracle visually and what carries the
/// theme. Structural comparison ignores `<style>` text.
const STYLE: &str = include_str!("../../resources/style/sequence.css");

/// mermaid renders an empty label line (from a trailing or consecutive `<br/>`)
/// as a zero-width space, so the `<text>`/`<tspan>` keeps its line height.
fn line_or_zwsp(line: &str) -> &str {
    if line.is_empty() {
        "\u{200b}"
    } else {
        line
    }
}

/// Format a coordinate: integers without a decimal point, else trimmed to 3dp
/// (matching mermaid's compact numeric output).
fn n(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// Minimal XML text/attribute escaping.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
