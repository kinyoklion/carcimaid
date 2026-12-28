//! Geometry for `sequenceDiagram`, ported from mermaid's `sequenceRenderer`.
//!
//! As there, [`arrange`] first works out the horizontal extents of messages and
//! notes, which give the room for block titles, and [`layout`] then steps down
//! the events with a [`Bounds`].

use crate::ir::{
    BlockBoundary, Look, NotePlacement, ParticipantKind, SeqArrow, SeqEvent, SeqMessage,
    SequenceDiagram,
};
use crate::text::{self, Font};
use crate::theme::ThemeVariables;

// --- mermaid sequence config defaults (see SequenceDiagramConfig). ---
const DIAGRAM_MARGIN_X: f64 = 50.0;
const DIAGRAM_MARGIN_Y: f64 = 10.0;
const ACTOR_MARGIN: f64 = 50.0;
const ACTOR_WIDTH: f64 = 150.0;
const ACTOR_HEIGHT: f64 = 65.0;
const BOX_MARGIN: f64 = 10.0;
const BOX_TEXT_MARGIN: f64 = 5.0;
const NOTE_MARGIN: f64 = 10.0;
const WRAP_PADDING: f64 = 10.0;
const BOTTOM_MARGIN_ADJ: f64 = 1.0;
const LABEL_BOX_HEIGHT: f64 = 20.0;
const LABEL_BOX_WIDTH: f64 = 50.0;
const ACTIVATION_WIDTH: f64 = 10.0;
/// Space above the entries of a link menu, and the height of each.
pub(crate) const MENU_PADDING: f64 = 20.0;
pub(crate) const MENU_ENTRY_HEIGHT: f64 = 30.0;
/// Height of the stick figure, without its label.
pub(crate) const ACTOR_FIGURE_HEIGHT: f64 = 65.0;
/// How much smaller the `neo` look draws it.
pub(crate) const NEO_FIGURE_SCALE: f64 = 0.5;
/// Where mermaid ends the lifelines of a diagram without feet: it draws them
/// this long, and only shortens them to the foot. The view box cuts them off.
const LIFELINE_END: f64 = 2000.0;
/// Radius of the circle that boundary, control and entity participants draw.
pub(crate) const PARTICIPANT_CIRCLE_RADIUS: f64 = 22.0;
/// Radius of the circle behind an autonumber; numbered lines make room for it.
const SEQUENCE_NUMBER_RADIUS: f64 = 6.0;
/// How far a central connection's circle moves along the line to clear the
/// number, when both sit on the same lifeline.
const CENTRAL_CONNECTION_CIRCLE_OFFSET: f64 = 16.5;
/// Actor/message label font size. mermaid's CLI emits actor and message labels
/// at 16px (the schema's 14 is overridden at runtime); both are calibrated to
/// the oracle here.
const LABEL_FONT: f64 = 16.0;

/// A laid-out sequence diagram: absolute geometry ready to render.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutSequence {
    /// SVG `width`/`height` attributes (mermaid's pre-title box + margins).
    pub width: f64,
    pub height: f64,
    /// viewBox `min-x min-y w h`.
    pub vb_min_x: f64,
    pub vb_min_y: f64,
    pub vb_w: f64,
    pub vb_h: f64,
    pub actors: Vec<PlacedActor>,
    pub messages: Vec<PlacedMessage>,
    pub notes: Vec<PlacedNote>,
    /// Control-structure boxes (loop/alt/opt/par/critical/break), in event order.
    pub blocks: Vec<PlacedBlock>,
    /// Activation bars.
    pub activations: Vec<PlacedActivation>,
    /// Stream ids of activations that never end. mermaid draws no bar for
    /// them, only an empty group.
    pub open_activations: Vec<usize>,
    /// Coloured `rect` background regions (drawn behind everything).
    pub rects: Vec<PlacedRect>,
    /// Participant `box` groupings (drawn behind actors).
    pub boxes: Vec<PlacedBox>,
    /// Y of the top actor boxes (0) and the bottom (mirror) boxes.
    pub top_y: f64,
    pub bottom_y: f64,
    /// Whether the participants are drawn at the foot too.
    pub mirror_actors: bool,
    pub actor_height: f64,
    pub title: Option<String>,
    /// Left edge of the title.
    pub title_x: f64,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// The participants' link menus.
    pub menus: Vec<PlacedMenu>,
    /// Whether the menus are always shown, not only on a click.
    pub force_menus: bool,
    pub look: Look,
    /// The theme's variables with the diagram's `themeVariables` applied.
    pub theme_vars: ThemeVariables,
}

/// A participant with its lifeline x and box width.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedActor {
    pub id: String,
    pub label: String,
    pub kind: ParticipantKind,
    /// Left edge of the actor box.
    pub x: f64,
    pub width: f64,
    /// Box height (`ACTOR_HEIGHT`, or taller for a wrapped multi-line label).
    pub height: f64,
    /// Height at the foot of the lifeline.
    pub footer_height: f64,
    /// Label display lines (wrapped / `<br>`-split).
    pub label_lines: Vec<String>,
    /// Top-box y. `top_y` normally; for a `create`d actor, the y of the message
    /// that introduces it (box centred on that line).
    pub starty: f64,
    /// Lifeline end y. `bottom_y` normally ([`LIFELINE_END`] with no foot to
    /// run to); for a `destroy`ed actor, the top of its foot, or the message
    /// that destroys it if there is none.
    pub stopy: f64,
    /// `create`d mid-diagram (no top box at `top_y`).
    pub created: bool,
    /// `destroy`ed (lifeline ends at `stopy` with an X; no footer box).
    pub destroyed: bool,
    /// The CSS class that stands in for `actor`.
    pub class: Option<String>,
}

impl PlacedActor {
    /// Lifeline / box centre x.
    pub fn cx(&self) -> f64 {
        self.x + self.width / 2.0
    }
}

/// A participant's link menu. mermaid hangs it from the top row, even for a
/// participant that is created further down.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedMenu {
    pub actor: usize,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Label lines and URL of each entry.
    pub entries: Vec<(Vec<String>, String)>,
}

/// The menus of the participants with links. mermaid fails on the figures' ones,
/// which are left out here.
fn menus(d: &SequenceDiagram, actors: &[PlacedActor], ruler: Ruler) -> Vec<PlacedMenu> {
    let mut out = Vec::new();
    for (i, (p, a)) in d.participants.iter().zip(actors).enumerate() {
        if p.links.is_empty() || p.kind.is_figure() {
            continue;
        }
        let labels: Vec<Rows> = p.links.iter().map(|(l, _)| ruler.rows(l, None)).collect();
        let widest = labels.iter().map(Rows::width).fold(0.0, f64::max);
        out.push(PlacedMenu {
            actor: i,
            // Below the participant as it was drawn last.
            y: if d.config.mirror_actors {
                a.footer_height
            } else {
                a.height
            },
            width: a.width.max(widest + 2.0 * WRAP_PADDING + 2.0 * BOX_MARGIN),
            height: MENU_PADDING + MENU_ENTRY_HEIGHT * labels.len() as f64,
            entries: labels
                .iter()
                .zip(&p.links)
                .map(|(rows, (_, url))| (rows.shown(), url.clone()))
                .collect(),
        });
    }
    out
}

/// The height a participant has once mermaid has drawn it at the top, which is
/// what it lays the foot out with. The figures take that of what was drawn
/// (without its label), and all but the stick figure add `labelBoxHeight`,
/// `control` twice.
fn footer_height(kind: ParticipantKind, width: f64, height: f64) -> f64 {
    let circle = 2.0 * PARTICIPANT_CIRCLE_RADIUS;
    match kind {
        ParticipantKind::Participant | ParticipantKind::Collections | ParticipantKind::Queue => {
            height
        }
        ParticipantKind::Actor => ACTOR_FIGURE_HEIGHT,
        ParticipantKind::Boundary | ParticipantKind::Entity => circle + LABEL_BOX_HEIGHT,
        ParticipantKind::Control => circle + 2.0 * LABEL_BOX_HEIGHT,
        ParticipantKind::Database => width / 3.0 + LABEL_BOX_HEIGHT,
    }
}

/// An activation bar on a participant's lifeline.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedActivation {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// `class="activation{class_idx}"` (0/1/2, cycling by remaining stack depth).
    pub class_idx: usize,
    /// Stream id of the opening event (for document ordering).
    pub order: usize,
    /// Whose it is.
    pub actor: usize,
}

/// Left edge of an activation bar on top of `stacked` others.
fn bar_x(actor: &PlacedActor, stacked: usize) -> f64 {
    actor.cx() + (stacked as f64 - 1.0) * ACTIVATION_WIDTH / 2.0
}

/// The activation bars that message lines stop at, as `(actor, startx)`.
/// mermaid places lines in an earlier pass, which ignores the bars of central
/// connections.
#[derive(Default)]
struct LineBars(Vec<(usize, f64)>);

impl LineBars {
    fn start(&mut self, actor: usize, actors: &[PlacedActor]) {
        let stacked = self.0.iter().filter(|b| b.0 == actor).count();
        self.0.push((actor, bar_x(&actors[actor], stacked)));
    }

    fn end(&mut self, actor: usize) {
        if let Some(pos) = self.0.iter().rposition(|b| b.0 == actor) {
            self.0.remove(pos);
        }
    }

    /// `[left, right]` bounds of `actor` — `cx ± 1` widened by any open bars.
    fn bounds(&self, actor: usize, actors: &[PlacedActor]) -> (f64, f64) {
        let cx = actors[actor].cx();
        let (mut l, mut r) = (cx - 1.0, cx + 1.0);
        for &(_, x) in self.0.iter().filter(|b| b.0 == actor) {
            l = l.min(x);
            r = r.max(x + ACTIVATION_WIDTH);
        }
        (l, r)
    }
}

/// An activation bar being drawn.
struct ActiveBar {
    actor: usize,
    startx: f64,
    starty: f64,
    order: usize,
}

/// A block or `rect` region between its start and `end`.
struct OpenBlock {
    label: &'static str,
    title: Vec<String>,
    /// What has been drawn inside it, with the margins around that. There is
    /// no `startx <= stopx` before anything is.
    startx: f64,
    stopx: f64,
    starty: f64,
    stopy: f64,
    sections: Vec<(f64, Vec<String>)>,
    /// Fill colour of a `rect` region.
    fill: Option<String>,
}

/// mermaid's `bounds`: the vertical cursor, the extent of the diagram, and the
/// blocks and activation bars that are open at the cursor.
struct Bounds {
    cursor: f64,
    /// The extent of everything drawn so far. It starts at y=0.
    startx: f64,
    stopx: f64,
    stopy: f64,
    open: Vec<OpenBlock>,
    /// The open bars, including the ones central connections open.
    bars: Vec<ActiveBar>,
}

impl Bounds {
    fn new() -> Bounds {
        Bounds {
            cursor: 0.0,
            startx: f64::INFINITY,
            stopx: f64::NEG_INFINITY,
            stopy: 0.0,
            open: Vec::new(),
            bars: Vec::new(),
        }
    }

    /// Move the cursor down.
    fn bump(&mut self, by: f64) {
        self.cursor += by;
        self.stopy = self.stopy.max(self.cursor);
    }

    /// Take in an element that spans `x` and `y` (each in any order): the open
    /// blocks grow around it, the outer ones by a `boxMargin` more each, and the
    /// diagram around them.
    ///
    /// Open activation bars are also widened: bar `i` reaches up to the top of
    /// the element plus `i * boxMargin`. This is what pulls the first bar back
    /// up to where it was opened, while the ones above it stay 2px lower.
    fn insert(&mut self, x: (f64, f64), y: (f64, f64)) {
        let (startx, stopx) = (x.0.min(x.1), x.0.max(x.1));
        let (starty, stopy) = (y.0.min(y.1), y.0.max(y.1));
        let depth = self.open.len();
        for (i, b) in self.open.iter_mut().enumerate() {
            let margin = (depth - i) as f64 * BOX_MARGIN;
            b.startx = b.startx.min(startx - margin);
            b.stopx = b.stopx.max(stopx + margin);
            b.starty = b.starty.min(starty - margin);
            b.stopy = b.stopy.max(stopy + margin);
        }
        let margin = depth as f64 * BOX_MARGIN;
        self.startx = self.startx.min(startx - margin);
        self.stopx = self.stopx.max(stopx + margin);
        self.stopy = self.stopy.max(stopy + margin);
        for (i, b) in self.bars.iter_mut().enumerate() {
            b.starty = b.starty.min(starty + i as f64 * BOX_MARGIN);
        }
    }

    /// Move down past the title of a block or of one of its sections.
    fn skip_title(&mut self, title: Option<&Rows>) {
        if let Some(title) = title {
            self.bump(title.height().max(LABEL_BOX_HEIGHT));
        }
    }

    fn open_block(&mut self, label: &'static str, title: Option<&Rows>) {
        self.open_region(label, title, None);
        self.bump(BOX_MARGIN + BOX_TEXT_MARGIN);
        self.skip_title(title);
    }

    fn open_rect(&mut self, fill: &str) {
        self.open_region("", None, Some(fill.to_string()));
        self.bump(BOX_MARGIN);
    }

    fn open_region(&mut self, label: &'static str, title: Option<&Rows>, fill: Option<String>) {
        self.bump(BOX_MARGIN);
        self.open.push(OpenBlock {
            label,
            title: title.map_or(Vec::new(), Rows::shown),
            startx: f64::INFINITY,
            stopx: f64::NEG_INFINITY,
            starty: self.cursor,
            stopy: self.cursor,
            sections: Vec::new(),
            fill,
        });
    }

    /// Start the next section (`else`, `and`, `option`) of the open block.
    fn add_section(&mut self, title: Option<&Rows>) {
        self.bump(BOX_MARGIN + BOX_TEXT_MARGIN);
        if let Some(b) = self.open.last_mut() {
            b.sections
                .push((self.cursor, title.map_or(Vec::new(), Rows::shown)));
        }
        self.bump(BOX_MARGIN);
        self.skip_title(title);
    }

    /// Close the innermost block and move to its end. One with nothing in it
    /// goes around `fallback`; mermaid gives it no geometry at all.
    fn close_block(&mut self, fallback: (f64, f64)) -> Option<OpenBlock> {
        if self.open.last()?.startx > self.open.last()?.stopx {
            self.insert(fallback, (self.cursor, self.cursor));
        }
        let block = self.open.pop()?;
        self.bump(block.stopy - self.cursor);
        Some(block)
    }

    fn bar_count(&self, actor: usize) -> usize {
        self.bars.iter().filter(|b| b.actor == actor).count()
    }

    /// Open a bar on `actor` at the cursor. Stacked bars step right by half the
    /// activation width. Nothing ends the bar of a central connection, so it
    /// only shows in how later bars on `actor` stack.
    fn start_bar(&mut self, actor: usize, actors: &[PlacedActor], order: usize) {
        self.bars.push(ActiveBar {
            actor,
            startx: bar_x(&actors[actor], self.bar_count(actor)),
            starty: self.cursor + 2.0,
            order,
        });
    }

    /// Close the most recent bar on `actor` at the cursor.
    fn end_bar(&mut self, actor: usize) -> Option<PlacedActivation> {
        let pos = self.bars.iter().rposition(|b| b.actor == actor)?;
        let bar = self.bars.remove(pos);
        let (mut y, mut stopy) = (bar.starty, self.cursor);
        // Very short activations are nudged so the bar stays visible.
        if y + 18.0 > stopy {
            y = stopy - 6.0;
            stopy += 12.0;
        }
        let placed = PlacedActivation {
            x: bar.startx,
            y,
            w: ACTIVATION_WIDTH,
            h: stopy - y,
            class_idx: self.bar_count(actor) % 3,
            order: bar.order,
            actor,
        };
        self.insert(
            (bar.startx, bar.startx + ACTIVATION_WIDTH),
            (stopy - 10.0, stopy),
        );
        Some(placed)
    }
}

/// A control-structure box (loop / alt / opt / par / critical / break) with its
/// label, condition, and section dividers.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedBlock {
    /// Event-stream index of the closing `end` (mermaid's `data-id`).
    pub id: usize,
    /// Keyword label shown in the corner tab (`loop`/`alt`/…).
    pub label: String,
    /// Display lines of the condition/title (`[…]`), wrapped to the block; none
    /// without one.
    pub title: Vec<String>,
    pub startx: f64,
    pub stopx: f64,
    pub starty: f64,
    pub stopy: f64,
    /// `else`/`and`/`option` section dividers: `(y, title lines)`.
    pub sections: Vec<(f64, Vec<String>)>,
    /// Distance between the lines of a title.
    pub line_height: f64,
}

/// A note box attached to one or more participants.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedNote {
    /// Event-stream index (mermaid's `data-id="i{id}"`).
    pub id: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Distance between the lines' tops.
    pub line_height: f64,
    /// Display lines (already wrapped / `<br>`-split / entity-decoded).
    pub lines: Vec<String>,
}

/// A message arrow with its computed endpoints and label position.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedMessage {
    /// Event-stream index (mermaid's `data-id="i{id}"`).
    pub id: usize,
    pub from: usize,
    pub to: usize,
    /// Label display lines (wrapped / `<br>`-split).
    pub lines: Vec<String>,
    pub arrow: SeqArrow,
    /// Arrow line y (both endpoints share it — messages are horizontal).
    pub line_y: f64,
    /// Each label line's y.
    pub text_y: Vec<f64>,
    pub start_x: f64,
    pub stop_x: f64,
    /// Ends of the drawn line: `start_x`/`stop_x`, moved to make room for the
    /// number if there is one.
    pub line_x: (f64, f64),
    /// Centre x of each central connection's circle (source, then target).
    pub circles: Vec<f64>,
    /// A self-message (`from == to`), drawn as a cubic loop path.
    pub self_loop: bool,
    /// The message's number, if it shows one.
    pub seq_num: Option<f64>,
    /// Centre x of the number.
    pub num_x: f64,
}

/// Ends of a numbered message's line (from mermaid's `drawMessage`). The
/// asymmetries between directions are mermaid's.
fn numbered_line(m: &SeqMessage, start_x: f64, stop_x: f64) -> (f64, f64) {
    let r = SEQUENCE_NUMBER_RADIUS;
    let to_right = start_x < stop_x;
    let from_shift = if m.central_from { -7.5 } else { 0.0 };
    let central = m.central_from || m.central_to;
    if m.arrow.is_bidirectional() {
        let x1 = if to_right {
            start_x + 2.0 * r
        } else {
            start_x - r + if central { -5.0 } else { 0.0 } + from_shift
        };
        (x1, stop_x)
    } else if m.arrow.is_reverse() {
        let (x1, x2) = if to_right {
            (start_x, stop_x - 2.0 * r)
        } else {
            (start_x + from_shift, stop_x - r)
        };
        (x1, x2 + if central { 15.0 } else { 0.0 })
    } else {
        (start_x + r, stop_x)
    }
}

/// Centre x of a message's central-connection circles (mermaid's
/// `drawCentralConnection`): on the lifeline, or beside the number when the
/// number is on that lifeline.
fn central_circles(m: &SeqMessage, actors: &[PlacedActor], numbered: bool) -> Vec<f64> {
    let (mut from, mut to) = (actors[m.from].cx(), actors[m.to].cx());
    if numbered {
        let offset = if from <= to {
            CENTRAL_CONNECTION_CIRCLE_OFFSET
        } else {
            -CENTRAL_CONNECTION_CIRCLE_OFFSET
        };
        if m.arrow.is_reverse() {
            to -= offset;
        } else {
            from += offset;
        }
    }
    let from = m.central_from.then_some(from);
    let to = m.central_to.then_some(to);
    from.into_iter().chain(to).collect()
}

/// A label's display lines as mermaid measures them, before [`Rows::shown`]. Its
/// `#…;` escapes are still placeholders then, of another width than the
/// character they end up as.
struct Rows {
    lines: Vec<String>,
    ruler: Ruler,
}

/// What the text of a diagram is measured in before it is drawn: the font the
/// configuration names. The default font's name comes with a `;` that makes it
/// invalid there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ruler(Font);

impl Ruler {
    fn new(vars: &ThemeVariables) -> Ruler {
        let family = message_font_family(vars).unwrap_or_default();
        Ruler(Font::from_css(&family, "16px"))
    }

    /// Split `text` on its `<br>`s or, if it has none and there is a `wrap_at`,
    /// wrap it to that width.
    fn rows(self, text: &str, wrap_at: Option<f64>) -> Rows {
        let text = text::encode_placeholders(text);
        let lines = match wrap_at {
            Some(max) => text::wrap_label_hyphenated(&text, max, &|l: &str| self.line_width(l)),
            None => text::split_breaks(&text)
                .into_iter()
                .map(str::to_string)
                .collect(),
        };
        Rows { lines, ruler: self }
    }

    fn line_width(self, line: &str) -> f64 {
        // SVG text drops white space at the ends and collapses it elsewhere.
        let line = line.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        self.0.width_hinted(&line).round()
    }
}

/// The `fontFamily` of the configuration (not the theme's), which mermaid also
/// writes on the text it draws.
pub(crate) fn message_font_family(vars: &ThemeVariables) -> Option<String> {
    let family = vars.find("rootFontFamily")?;
    if family.contains(';') {
        return None;
    }
    Some(crate::render::journey::font_family(family))
}

impl Rows {
    /// The widest line's width, as mermaid's `calculateTextDimensions` rounds
    /// it.
    fn width(&self) -> f64 {
        self.lines
            .iter()
            .map(|l| self.ruler.line_width(l))
            .fold(0.0, f64::max)
    }

    /// The height, which is zero without any text.
    fn height(&self) -> f64 {
        match self.lines.as_slice() {
            [line] if line.is_empty() => 0.0,
            lines => lines.len() as f64 * self.ruler.0.block_height(1).round(),
        }
    }

    /// The lines as drawn.
    fn shown(&self) -> Vec<String> {
        let shown = |line: &String| {
            let line = line
                .replace("\u{fb02}\u{b0}\u{b0}", "#")
                .replace("\u{fb02}\u{b0}", "#")
                .replace("\u{b6}\u{df}", ";");
            text::decode_entities(line.trim())
        };
        self.lines.iter().map(shown).collect()
    }
}

/// A participant `box` grouping rect + label.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedBox {
    /// Rect geometry (already padded).
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Fill colour (CSS) or `None` (transparent).
    pub color: Option<String>,
    /// Name display lines (wrapped / `<br>`-split); none without a name.
    pub name_lines: Vec<String>,
    /// Centre x and baseline y of the label.
    pub label_cx: f64,
    pub label_y: f64,
}

/// A coloured `rect` background region.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub fill: String,
}

/// Note box `(startx, width)` and lines from mermaid's `buildNoteModel`, by
/// placement.
fn note_geometry(
    note: &crate::ir::SeqNote,
    actors: &[PlacedActor],
    ruler: Ruler,
) -> (f64, f64, Rows) {
    // Wrapped, this is only a first guess at the lines.
    let text_w = ruler
        .rows(&note.text, note.wrap.then_some(ACTOR_WIDTH))
        .width();
    let padded = text_w + 2.0 * NOTE_MARGIN;
    let a = &actors[note.actors[0]];
    let (x, width) = match note.placement {
        NotePlacement::RightOf => {
            // Without the margin when wrapped, unlike to the left.
            let width = if note.wrap {
                ACTOR_WIDTH.max(text_w)
            } else {
                a.width.max(padded)
            };
            (a.x + (a.width + ACTOR_MARGIN) / 2.0, width)
        }
        NotePlacement::LeftOf => {
            let least = if note.wrap { ACTOR_WIDTH } else { a.width };
            let width = least.max(padded);
            (a.x - width + (a.width - ACTOR_MARGIN) / 2.0, width)
        }
        NotePlacement::Over if note.actors.len() >= 2 && note.actors[0] != note.actors[1] => {
            let b = &actors[note.actors[1]];
            let width = (a.cx() - b.cx()).abs() + ACTOR_MARGIN;
            (a.cx().min(b.cx()) - ACTOR_MARGIN / 2.0, width)
        }
        NotePlacement::Over => {
            // A wrapped note keeps to the participant; an unwrapped one grows
            // to its text.
            let width = a.width.max(ACTOR_WIDTH);
            let width = if note.wrap { width } else { width.max(padded) };
            (a.x + (a.width - width) / 2.0, width)
        }
    };
    let wrap_at = note.wrap.then_some(width - 2.0 * WRAP_PADDING);
    (x, width, ruler.rows(&note.text, wrap_at))
}

/// The participants before and after each one, as mermaid links them up.
struct Neighbours {
    prev: Vec<Option<usize>>,
    next: Vec<Option<usize>>,
}

impl Neighbours {
    /// Declaring a participant again puts it last, without closing the gap it
    /// leaves.
    fn new(d: &SequenceDiagram) -> Neighbours {
        let n = d.participants.len();
        let (mut prev, mut next) = (vec![None; n], vec![None; n]);
        let mut last: Option<usize> = None;
        for &i in &d.declared {
            prev[i] = last;
            next[i] = None;
            if let Some(last) = last {
                next[last] = Some(i);
            }
            last = Some(i);
        }
        Neighbours { prev, next }
    }
}

/// The room mermaid keeps after each participant for the widest label there
/// (`getMaxMessageWidthPerActor`), if there is one. Messages between neighbours,
/// self-messages and notes count.
fn label_room(d: &SequenceDiagram, neighbours: &Neighbours, ruler: Ruler) -> Vec<Option<f64>> {
    let mut room: Vec<Option<f64>> = vec![None; d.participants.len()];
    let mut widen = |after: usize, width: f64| {
        let r = room[after].get_or_insert(0.0);
        *r = r.max(width);
    };
    let width = |text: &str, wrap: bool| {
        let wrap_at = wrap.then_some(ACTOR_WIDTH - 2.0 * WRAP_PADDING);
        ruler.rows(text, wrap_at).width() + 2.0 * WRAP_PADDING
    };
    for ev in &d.events {
        match ev {
            SeqEvent::Message(m) => {
                let w = width(&m.text, m.wrap);
                if neighbours.next[m.to] == Some(m.from) {
                    widen(m.to, w);
                } else if neighbours.prev[m.to] == Some(m.from) {
                    widen(m.from, w);
                } else if m.from == m.to {
                    widen(m.from, w / 2.0);
                }
            }
            SeqEvent::Note(note) => {
                let from = note.actors[0];
                let to = *note.actors.get(1).unwrap_or(&from);
                let (prev, next) = (neighbours.prev[to], neighbours.next[to]);
                let w = width(&note.text, note.wrap);
                match (note.placement, prev) {
                    (NotePlacement::RightOf, _) if next.is_some() => widen(from, w),
                    (NotePlacement::LeftOf, Some(prev)) => widen(prev, w),
                    (NotePlacement::Over, _) => {
                        // Over two participants, this is before the second and
                        // after the first.
                        if let Some(prev) = prev {
                            widen(prev, w / 2.0);
                        }
                        if next.is_some() {
                            widen(from, w / 2.0);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    room
}

/// `true` if this arrow paints a marker at its target (so the line is pulled
/// back from the actor centre to seat the marker). Open arrows (`->`, `-->`)
/// draw no marker and reach the centre.
fn has_end_marker(arrow: SeqArrow) -> bool {
    // Only solid/filled heads pull the stop endpoint back by 3. Open arrows,
    // stick (open-line) directional heads, and reverse arrows (head at source)
    // reach the actor centre.
    !matches!(
        arrow,
        SeqArrow::SolidOpen
            | SeqArrow::DottedOpen
            | SeqArrow::StickTop
            | SeqArrow::StickBottom
            | SeqArrow::StickTopDotted
            | SeqArrow::StickBottomDotted
    ) && !arrow.is_reverse()
}

/// Where a message goes horizontally, from mermaid's `buildMessageModel`.
struct MessageSpan {
    start_x: f64,
    stop_x: f64,
    /// From the outer edge of the participants' lifelines or bars to the other.
    bounds: (f64, f64),
    rows: Rows,
    /// What the message asks of the blocks around it.
    width: f64,
}

fn message_span(
    m: &SeqMessage,
    actors: &[PlacedActor],
    bars: &LineBars,
    look: Look,
    ruler: Ruler,
) -> MessageSpan {
    // Endpoints from activation bounds (base = cx ± 1, matching the
    // no-activation case): near edge of source, far edge of target.
    let (fl, fr) = bars.bounds(m.from, actors);
    let (tl, tr) = bars.bounds(m.to, actors);
    let l2r = fl <= tl;
    // A central connection at the source starts the line further on.
    let central_offset = match (m.central_from, m.arrow.is_bidirectional()) {
        (true, true) if fl > tl => -2.0,
        (true, _) => 4.0,
        (false, _) => 0.0,
    };
    let mut start_x = if l2r { fr } else { fl } + central_offset;
    let mut stop_x = if l2r { tl } else { tr };
    if look == Look::Neo {
        // Its arrowheads stop a little shorter, on top of the usual.
        let gap = if l2r { 3.0 } else { -3.0 };
        if m.arrow != SeqArrow::SolidOpen {
            stop_x -= gap;
        }
        if m.arrow.is_bidirectional() {
            start_x += gap;
        }
    }
    if m.from == m.to {
        stop_x = start_x;
    } else {
        // Stop at the edge of the bar this message is about to open on an
        // inactive target (central connections open one too).
        if (m.activate || m.central_to) && (tr - tl) <= 2.0 {
            let edge = ACTIVATION_WIDTH / 2.0 - 1.0;
            stop_x += if l2r { -edge } else { edge };
        }
        if has_end_marker(m.arrow) {
            stop_x += if l2r { -3.0 } else { 3.0 };
        }
        // Bidirectional and *solid* reverse arrows have a filled head at the
        // source (pull it back); stick reverse heads don't.
        let solid_rev = matches!(
            m.arrow,
            SeqArrow::SolidTopRev
                | SeqArrow::SolidBottomRev
                | SeqArrow::SolidTopRevDotted
                | SeqArrow::SolidBottomRevDotted
        );
        if m.arrow.is_bidirectional() || solid_rev {
            start_x += if l2r { 3.0 } else { -3.0 };
        }
    }

    // A wrapped message wraps to its line, or to `ACTOR_WIDTH` if that is more.
    let span = ((start_x - stop_x).abs() + 2.0 * WRAP_PADDING).max(ACTOR_WIDTH);
    let rows = ruler.rows(&m.text, m.wrap.then_some(span));
    let width = if m.wrap {
        span
    } else {
        span.max(rows.width() + 2.0 * WRAP_PADDING)
    };
    MessageSpan {
        start_x,
        stop_x,
        bounds: (fl.min(tl), fr.max(tr)),
        rows,
        width,
    }
}

/// What mermaid works out for an event before it steps down the diagram.
enum Arranged {
    Message(MessageSpan),
    /// `(startx, width)` and lines.
    Note(f64, f64, Rows),
    /// The title of a block or section, in brackets and wrapped.
    Title(Rows),
    /// Nothing, also for a block or section without a title.
    None,
}

/// The room for the titles in a block, as `calculateLoopBounds` finds it.
struct TitleRoom {
    from: f64,
    to: f64,
    width: f64,
    /// Nothing inside the block gives it a place, so [`Bounds::close_block`]
    /// falls back to the participants' span.
    empty: bool,
}

impl TitleRoom {
    /// Take in something inside the block. mermaid makes room for the label tab
    /// each time, not once.
    fn widen(&mut self, width: f64) {
        self.width = self.width.max(width) - LABEL_BOX_WIDTH;
    }

    fn insert_note(&mut self, x: f64, width: f64) {
        self.from = self.from.min(x);
        self.to = self.to.max(x + width);
        self.widen(self.to - self.from);
    }

    fn insert_message(&mut self, m: &SeqMessage, span: &MessageSpan, actors: &[PlacedActor]) {
        if m.from == m.to {
            // Around the left edge of the participant, not its centre.
            let actor = &actors[m.from];
            let reach = span.width.max(actor.width) / 2.0;
            self.from = self.from.min(actor.x - reach);
            self.to = self.to.max(actor.x + reach);
            self.widen(self.to - self.from);
        } else {
            self.from = self.from.min(span.start_x);
            self.to = self.to.max(span.stop_x);
            self.widen(span.width);
        }
    }
}

/// Arrange each event of `d` horizontally (`calculateLoopBounds`). `fallback` is
/// the span of blocks with nothing in them.
fn arrange(
    d: &SequenceDiagram,
    actors: &[PlacedActor],
    fallback: (f64, f64),
    ruler: Ruler,
) -> Vec<Arranged> {
    let mut bars = LineBars::default();
    let mut rooms: Vec<TitleRoom> = Vec::new();
    // The open blocks' indices in `rooms`; `None` for `rect`, which has no title.
    let mut open: Vec<Option<usize>> = Vec::new();
    // `(event, room, title)`. The titles have to wait for the final widths.
    let mut titles: Vec<(usize, usize, &str)> = Vec::new();
    let mut arranged = Vec::with_capacity(d.events.len());
    for (i, ev) in d.events.iter().enumerate() {
        let mut out = Arranged::None;
        match ev {
            SeqEvent::Activate(a) => bars.start(*a, actors),
            SeqEvent::Deactivate(a) => {
                bars.end(*a);
                // The bar gives the block a place but, as in mermaid, its title
                // no room.
                for &room in open.iter().flatten() {
                    rooms[room].empty = false;
                }
            }
            SeqEvent::Block(b) => {
                let title = match b {
                    BlockBoundary::LoopStart(t)
                    | BlockBoundary::AltStart(t)
                    | BlockBoundary::OptStart(t)
                    | BlockBoundary::ParStart(t)
                    | BlockBoundary::CriticalStart(t)
                    | BlockBoundary::BreakStart(t) => {
                        open.push(Some(rooms.len()));
                        rooms.push(TitleRoom {
                            from: f64::INFINITY,
                            to: f64::NEG_INFINITY,
                            width: 0.0,
                            empty: true,
                        });
                        t
                    }
                    BlockBoundary::AltElse(t)
                    | BlockBoundary::ParAnd(t)
                    | BlockBoundary::CriticalOption(t) => t,
                    BlockBoundary::RectStart(_) => {
                        open.push(None);
                        ""
                    }
                    BlockBoundary::LoopEnd
                    | BlockBoundary::AltEnd
                    | BlockBoundary::OptEnd
                    | BlockBoundary::ParEnd
                    | BlockBoundary::RectEnd => {
                        open.pop();
                        ""
                    }
                };
                if let (false, Some(Some(room))) = (title.is_empty(), open.last()) {
                    titles.push((i, *room, title));
                }
            }
            SeqEvent::Note(note) => {
                let (x, width, rows) = note_geometry(note, actors, ruler);
                for &room in open.iter().flatten() {
                    rooms[room].insert_note(x, width);
                    rooms[room].empty = false;
                }
                out = Arranged::Note(x, width, rows);
            }
            SeqEvent::Message(m) => {
                let span = message_span(m, actors, &bars, d.theming.look, ruler);
                for &room in open.iter().flatten() {
                    rooms[room].insert_message(m, &span, actors);
                    rooms[room].empty = false;
                }
                if m.activate {
                    bars.start(m.to, actors);
                }
                if m.deactivate {
                    bars.end(m.from);
                }
                out = Arranged::Message(span);
            }
            SeqEvent::Autonumber { .. } | SeqEvent::Create(_) | SeqEvent::Destroy(_) => {}
        }
        arranged.push(out);
    }
    for (i, room, title) in titles {
        let room = &rooms[room];
        let width = if room.empty {
            fallback.1 - fallback.0
        } else {
            room.width
        };
        let wrap_at = width - 2.0 * WRAP_PADDING;
        arranged[i] = Arranged::Title(ruler.rows(&format!("[{title}]"), Some(wrap_at)));
    }
    arranged
}

/// Lay out a sequence diagram.
pub fn layout(d: &SequenceDiagram) -> LaidOutSequence {
    let n = d.participants.len();
    let mirror = d.config.mirror_actors;
    let theme_vars = ThemeVariables::new(&d.theming);
    let ruler = Ruler::new(&theme_vars);
    let neo = d.theming.look == Look::Neo;
    // 1. Actor label lines, widths, and heights. A wrapped label uses the fixed
    //    width and grows the box height; an unwrapped one widens to its widest
    //    `<br>` line and stays one row tall.
    let labels: Vec<Rows> = d
        .participants
        .iter()
        .map(|p| ruler.rows(&p.label, p.wrap.then_some(ACTOR_WIDTH - 2.0 * WRAP_PADDING)))
        .collect();
    let sizes = d.participants.iter().zip(&labels).map(|(p, label)| {
        if p.wrap {
            (ACTOR_WIDTH, label.height().max(ACTOR_HEIGHT))
        } else {
            let width = ACTOR_WIDTH.max(label.width() + 2.0 * WRAP_PADDING);
            (width, ACTOR_HEIGHT)
        }
    });
    let (widths, heights): (Vec<f64>, Vec<f64>) = sizes.unzip();

    // 2. Per-actor margin to its next actor, where a label needs room.
    let neighbours = Neighbours::new(d);
    let label_margins: Vec<Option<f64>> = label_room(d, &neighbours, ruler)
        .iter()
        .enumerate()
        .map(|(i, room)| {
            let next_half = neighbours.next[i].map_or(0.0, |next| widths[next] / 2.0);
            room.map(|r| (r + ACTOR_MARGIN - widths[i] / 2.0 - next_half).max(ACTOR_MARGIN))
        })
        .collect();

    // 3. Per-box margin (boxTextMargin, widened if the box label is wider than
    //     its members) + which participants belong to each box.
    let nb = d.boxes.len();
    let mut box_margin = vec![BOX_TEXT_MARGIN; nb];
    let mut box_names: Vec<Rows> = Vec::with_capacity(nb);
    for (b, bm) in box_margin.iter_mut().enumerate() {
        // mermaid: totalWidth = Σ(actor.width + actor.margin) + 8*boxMargin
        // - 2*boxTextMargin; if the title is wider, grow the margin to close half
        // the gap on each side so the box fits the (unwrapped) title.
        let members_w: f64 = (0..n)
            .filter(|&i| d.participants[i].box_idx == Some(b))
            .map(|i| widths[i] + label_margins[i].unwrap_or(0.0))
            .sum();
        let total_w = members_w + 8.0 * BOX_MARGIN - 2.0 * BOX_TEXT_MARGIN;
        let wrap_at = total_w - 2.0 * WRAP_PADDING;
        let name = ruler.rows(&d.boxes[b].name, d.boxes[b].wrap.then_some(wrap_at));
        let min_width = total_w.max(name.width() + 2.0 * WRAP_PADDING);
        box_names.push(name);
        if total_w < min_width {
            *bm += (min_width - total_w) / 2.0;
        }
    }

    // 4. Actor x positions, injecting box entry/exit margins (mermaid's
    //    addActorRenderingData). `box_x`/`box_right` bound each box.
    let mut xs = vec![0.0_f64; n];
    let mut box_x = vec![0.0_f64; nb];
    let mut box_right = vec![0.0_f64; nb];
    let mut box_seen = vec![false; nb];
    // Created participants get +width/2 extra left margin (room for the
    // introducing arrow); pre-scan the events for `create`. mermaid tests the
    // stream id they are created at, so one created first of all gets none.
    let mut is_created = vec![false; n];
    let mut first = true;
    for ev in &d.events {
        match ev {
            SeqEvent::Create(a) => is_created[*a] = !first,
            SeqEvent::Destroy(_) => {}
            _ => first = false,
        }
    }
    let (mut prev_width, mut prev_margin) = (0.0_f64, 0.0_f64);
    let mut prev_box: Option<usize> = None;
    for i in 0..n {
        let bx = d.participants[i].box_idx;
        // Leaving a box.
        if let Some(pb) = prev_box {
            if Some(pb) != bx {
                prev_margin += BOX_MARGIN + box_margin[pb];
            }
        }
        // Entering a box.
        if let Some(b) = bx {
            if Some(b) != prev_box && !box_seen[b] {
                box_x[b] = prev_width + prev_margin;
                box_seen[b] = true;
                prev_margin += box_margin[b];
            }
        }
        if is_created[i] {
            prev_margin += widths[i] / 2.0;
        }
        xs[i] = prev_width + prev_margin;
        prev_width += widths[i] + prev_margin;
        if let Some(b) = bx {
            box_right[b] = prev_width + box_margin[b];
        }
        prev_margin = label_margins[i].unwrap_or(ACTOR_MARGIN);
        prev_box = bx;
    }

    // Every participant is as tall as the tallest.
    let max_actor_h = heights.iter().cloned().fold(ACTOR_HEIGHT, f64::max);
    let mut actors: Vec<PlacedActor> = d
        .participants
        .iter()
        .enumerate()
        .map(|(i, p)| PlacedActor {
            id: p.id.clone(),
            label: p.label.clone(),
            kind: p.kind,
            x: xs[i],
            width: widths[i],
            height: max_actor_h,
            footer_height: match (p.kind, neo) {
                (ParticipantKind::Actor, true) => ACTOR_FIGURE_HEIGHT * NEO_FIGURE_SCALE,
                _ => footer_height(p.kind, widths[i], max_actor_h),
            },
            label_lines: labels[i].shown(),
            starty: 0.0, // set to top_y below
            stopy: 0.0,  // set to bottom_y after the walk
            created: false,
            destroyed: false,
            class: p.class.clone(),
        })
        .collect();

    // A participant `box` reserves space above the actors for its label, so the
    // whole diagram shifts down by boxMargin + label height when boxes exist.
    let has_boxes = !d.boxes.is_empty();
    let box_label_h = box_names.iter().map(Rows::height).fold(0.0, f64::max);
    let mut bounds = Bounds::new();
    if has_boxes {
        bounds.bump(BOX_MARGIN + box_label_h);
    }
    let top_y = bounds.cursor;
    for a in &mut actors {
        a.starty = top_y;
        bounds.insert((a.x, a.x + a.width), (0.0, a.height));
    }
    bounds.bump(max_actor_h);
    // Blocks with nothing in them go around the participants, or where the
    // first one would be.
    let actors_span = if actors.is_empty() {
        (0.0, ACTOR_WIDTH)
    } else {
        (bounds.startx, bounds.stopx)
    };
    let arranged = arrange(d, &actors, actors_span, ruler);

    // 5. Walk the event stream in order, stepping the shared vertical cursor.
    //    `sid` is the event-stream index used for `data-id`. mermaid inserts a
    //    phantom activeStart/End message for a `+`/`-` suffix, so `sid` skips an
    //    extra slot for those (keeping later ids aligned).
    let mut messages = Vec::new();
    // Notes are sized, and the lines of block titles spaced, by their text as
    // drawn, so in the theme's font (at a size its inline style fixes). The rest
    // is measured before mermaid's stylesheet applies.
    let drawn_line_height = match message_font_family(&theme_vars) {
        Some(_) => ruler.0,
        None => Font {
            size: LABEL_FONT,
            ..theme_vars.font()
        },
    }
    .block_height(1);
    let mut notes = Vec::new();
    let mut blocks: Vec<PlacedBlock> = Vec::new();
    let mut rects: Vec<PlacedRect> = Vec::new();
    let mut activations: Vec<PlacedActivation> = Vec::new();
    // Every message is counted, whether or not it shows its number.
    let (mut number, mut number_step) = (1.0, 1.0);
    let mut autonumber = false;
    // Participants awaiting their introducing/destroying message.
    let mut pending_create: Vec<usize> = Vec::new();
    let mut pending_destroy: Vec<usize> = Vec::new();
    let mut sid = 0usize;
    for (ev, arranged) in d.events.iter().zip(arranged) {
        let eid = sid;
        // `create`/`destroy` don't push a message, so they don't consume a
        // stream id (unlike autonumber/activate, which mermaid records).
        if !matches!(ev, SeqEvent::Create(_) | SeqEvent::Destroy(_)) {
            sid += 1;
        }
        match ev {
            SeqEvent::Autonumber {
                visible,
                start,
                step,
            } => {
                autonumber = *visible;
                // mermaid ignores a zero.
                number = start.filter(|n| *n != 0.0).unwrap_or(number);
                number_step = step.filter(|n| *n != 0.0).unwrap_or(number_step);
            }
            SeqEvent::Create(a) => {
                actors[*a].created = true;
                pending_create.push(*a);
            }
            SeqEvent::Destroy(a) => pending_destroy.push(*a),
            SeqEvent::Activate(a) => bounds.start_bar(*a, &actors, eid),
            SeqEvent::Deactivate(a) => activations.extend(bounds.end_bar(*a)),
            SeqEvent::Block(b) => {
                let title = match &arranged {
                    Arranged::Title(rows) => Some(rows),
                    _ => None,
                };
                match b {
                    BlockBoundary::LoopStart(_) => bounds.open_block("loop", title),
                    BlockBoundary::AltStart(_) => bounds.open_block("alt", title),
                    BlockBoundary::OptStart(_) => bounds.open_block("opt", title),
                    BlockBoundary::ParStart(_) => bounds.open_block("par", title),
                    BlockBoundary::CriticalStart(_) => bounds.open_block("critical", title),
                    BlockBoundary::BreakStart(_) => bounds.open_block("break", title),
                    BlockBoundary::RectStart(color) => bounds.open_rect(color),
                    BlockBoundary::AltElse(_)
                    | BlockBoundary::ParAnd(_)
                    | BlockBoundary::CriticalOption(_) => bounds.add_section(title),
                    // `end` closes the innermost block, whatever it is.
                    BlockBoundary::LoopEnd
                    | BlockBoundary::AltEnd
                    | BlockBoundary::OptEnd
                    | BlockBoundary::ParEnd
                    | BlockBoundary::RectEnd => {
                        let Some(b) = bounds.close_block(actors_span) else {
                            continue;
                        };
                        match b.fill {
                            Some(fill) => rects.push(PlacedRect {
                                x: b.startx,
                                y: b.starty,
                                w: b.stopx - b.startx,
                                h: b.stopy - b.starty,
                                fill,
                            }),
                            None => blocks.push(PlacedBlock {
                                id: eid,
                                label: b.label.to_string(),
                                title: b.title,
                                startx: b.startx,
                                stopx: b.stopx,
                                starty: b.starty,
                                stopy: b.stopy,
                                sections: b.sections,
                                line_height: drawn_line_height,
                            }),
                        }
                    }
                }
            }
            SeqEvent::Note(_) => {
                let Arranged::Note(x, width, rows) = arranged else {
                    unreachable!("notes are arranged as notes");
                };
                bounds.bump(BOX_MARGIN);
                let y = bounds.cursor;
                let lines = rows.shown();
                let n_lines = lines.len().max(1) as f64;
                let height = n_lines * drawn_line_height + 2.0 * NOTE_MARGIN;
                bounds.bump(height);
                bounds.insert((x, x + width), (y, y + height));
                notes.push(PlacedNote {
                    id: eid,
                    x,
                    y,
                    width,
                    height,
                    line_height: drawn_line_height,
                    lines,
                });
            }
            SeqEvent::Message(m) => {
                let Arranged::Message(span) = arranged else {
                    unreachable!("messages are arranged as messages");
                };
                let MessageSpan {
                    mut start_x,
                    mut stop_x,
                    bounds: (lo, hi),
                    rows,
                    ..
                } = span;
                let c = bounds.cursor;
                let self_loop = m.from == m.to;

                let text_h = rows.height();
                let line_height = text_h / rows.lines.len().max(1) as f64;
                let line_y = c + line_height + text_h + BOX_MARGIN;
                let step = rows.ruler.0.block_height(1);
                let text_y = (0..rows.lines.len())
                    .map(|i| (c + 15.0 + i as f64 * step).round())
                    .collect();
                if self_loop {
                    // Room for the loop below the line, and for the label (or
                    // half a participant) to both sides.
                    let dx = (rows.width() / 2.0).max(ACTOR_WIDTH / 2.0);
                    bounds.insert((start_x - dx, start_x + dx), (line_y + 20.0, line_y + 60.0));
                    bounds.bump(line_y + 30.0 - c);
                } else {
                    bounds.insert((start_x, stop_x), (line_y - 10.0, line_y));
                    bounds.bump(line_y - c);
                }
                bounds.insert((lo, hi), (c, bounds.cursor - 10.0));

                // create/destroy: the introducing/destroying message centres the
                // actor's box/endpoint on this line and bumps the cursor by half
                // an actor height. The arrow is pulled back to the box edge, and
                // mermaid's bounds reach as far again the other way.
                let half_h = max_actor_h / 2.0;
                let half_w = |a: &PlacedActor| match a.kind {
                    ParticipantKind::Actor
                    | ParticipantKind::Control
                    | ParticipantKind::Entity
                    | ParticipantKind::Database => 18.0,
                    _ => a.width / 2.0,
                };
                // `end` is where the line meets `actor`, `far` its other end.
                let mut pull_back = |actor: usize, other: usize, by: f64, end: &mut f64, far| {
                    let by = if actors[actor].x < actors[other].x {
                        by
                    } else {
                        -by
                    };
                    bounds.insert((*end - by, far), (c, bounds.cursor + half_h));
                    *end += by;
                };
                // The receiving end is pulled back 3 further, for the arrowhead.
                if let Some(pos) = pending_create.iter().position(|&x| x == m.to) {
                    pending_create.remove(pos);
                    let by = half_w(&actors[m.to]) + 3.0;
                    pull_back(m.to, m.from, by, &mut stop_x, start_x);
                    actors[m.to].starty = line_y - half_h;
                    bounds.bump(half_h);
                } else if let Some(pos) = pending_destroy.iter().position(|&x| x == m.from) {
                    pending_destroy.remove(pos);
                    if mirror {
                        let by = half_w(&actors[m.from]);
                        pull_back(m.from, m.to, by, &mut start_x, stop_x);
                    }
                    actors[m.from].stopy = line_y - half_h;
                    actors[m.from].destroyed = true;
                    bounds.bump(half_h);
                } else if let Some(pos) = pending_destroy.iter().position(|&x| x == m.to) {
                    pending_destroy.remove(pos);
                    if mirror {
                        let by = half_w(&actors[m.to]) + 3.0;
                        pull_back(m.to, m.from, by, &mut stop_x, start_x);
                    }
                    actors[m.to].stopy = line_y - half_h;
                    actors[m.to].destroyed = true;
                    bounds.bump(half_h);
                }

                // The activations a message implies follow it in mermaid's
                // stream, each taking the next id.
                let opens = [
                    (m.activate, m.to),
                    (m.central_to, m.to),
                    (m.central_from, m.from),
                ];
                for (_, actor) in opens.into_iter().filter(|o| o.0) {
                    bounds.start_bar(actor, &actors, sid);
                    sid += 1;
                }
                // A `-` suffix ends the source's bar.
                if m.deactivate {
                    activations.extend(bounds.end_bar(m.from));
                    sid += 1;
                }

                let numbered = autonumber || d.config.show_sequence_numbers;
                let seq_num = numbered.then_some(number);
                number = ((number + number_step) * 100.0).round() / 100.0;

                // The number sits by the end without an arrowhead.
                let num_x = if self_loop || (start_x <= stop_x) != m.arrow.is_reverse() {
                    lo + 1.0
                } else {
                    hi - 1.0
                };
                let line_x = if numbered {
                    numbered_line(m, start_x, stop_x)
                } else {
                    (start_x, stop_x)
                };

                messages.push(PlacedMessage {
                    id: eid,
                    from: m.from,
                    to: m.to,
                    lines: rows.shown(),
                    arrow: m.arrow,
                    line_y,
                    text_y,
                    start_x,
                    stop_x,
                    line_x,
                    // mermaid makes no room here for `showSequenceNumbers`.
                    circles: central_circles(m, &actors, autonumber),
                    self_loop,
                    seq_num,
                    num_x,
                });
            }
        }
    }
    let open_activations = bounds.bars.iter().map(|b| b.order).collect();

    // 6. Bottom (mirror) actors.
    let bottom_y = bounds.cursor + BOX_MARGIN * 2.0;
    if mirror {
        let max_footer_h = actors.iter().map(|a| a.footer_height).fold(0.0, f64::max);
        bounds.bump(BOX_MARGIN * 2.0);
        bounds.bump(max_footer_h + BOX_MARGIN);
    }
    // Destroyed lifelines already have their (earlier) stopy.
    for a in &mut actors {
        match (a.destroyed, mirror) {
            (true, true) => {}
            (true, false) => a.stopy += a.footer_height / 2.0,
            (false, true) => a.stopy = bottom_y,
            (false, false) => a.stopy = LIFELINE_END,
        }
    }

    // 6c. Participant boxes span the full content height. Padding = boxMargin*2.
    let boxes: Vec<PlacedBox> = d
        .boxes
        .iter()
        .enumerate()
        .filter(|(b, _)| box_seen[*b])
        .map(|(b, sb)| {
            // The box rect starts at y=0 (above the shifted-down actors); its
            // label sits in the reserved band at top.
            let pad = BOX_MARGIN * 2.0;
            let bw = box_right[b] - box_x[b];
            let bh = bounds.cursor; // box.height = final verticalPos - box.y(0)
            PlacedBox {
                x: box_x[b] - pad,
                y: -pad * 0.25,
                w: bw + 2.0 * pad,
                h: bh + pad * 0.75,
                color: sb.color.clone(),
                name_lines: if sb.name.is_empty() {
                    Vec::new()
                } else {
                    box_names[b].shown()
                },
                label_cx: box_x[b] + bw / 2.0,
                label_y: BOX_TEXT_MARGIN + box_label_h / 2.0,
            }
        })
        .collect();

    // 7. Boxes contribute their *unpadded* extent to the diagram bounds (the
    //    padded rect overflows visually but doesn't grow the viewBox), and
    //    lengthen the diagram a little.
    for (b, _) in box_seen.iter().enumerate().filter(|(_, seen)| **seen) {
        bounds.insert((box_x[b], box_right[b]), (0.0, bounds.cursor));
    }
    if has_boxes {
        bounds.bump(BOX_MARGIN);
    }
    let (box_startx, box_stopx) = if bounds.startx <= bounds.stopx {
        (bounds.startx, bounds.stopx)
    } else {
        (0.0, 0.0)
    };

    // 8. Overall size & viewBox. There is room for the menus, shown or not.
    let menus = menus(d, &actors, ruler);
    let box_h = menus
        .iter()
        .map(|m| m.y + m.height)
        .fold(bounds.stopy, f64::max);
    let mut height = box_h + 2.0 * DIAGRAM_MARGIN_Y;
    if mirror {
        height += BOTTOM_MARGIN_ADJ - BOX_MARGIN;
    }
    let content_w = box_stopx - box_startx;
    let box_w = menus
        .iter()
        .map(|m| actors[m.actor].x + m.width)
        .fold(content_w, f64::max);
    let width = box_w + 2.0 * DIAGRAM_MARGIN_X;
    let extra_title = if d.title.is_some() { 40.0 } else { 0.0 };

    LaidOutSequence {
        width,
        height,
        vb_min_x: box_startx - DIAGRAM_MARGIN_X,
        vb_min_y: -(DIAGRAM_MARGIN_Y + extra_title),
        vb_w: width,
        vb_h: height + extra_title + if neo && n > 0 { 30.0 } else { 0.0 },
        actors,
        messages,
        notes,
        blocks,
        activations,
        open_activations,
        rects,
        boxes,
        top_y,
        bottom_y,
        mirror_actors: mirror,
        actor_height: max_actor_h,
        title: d.title.clone(),
        title_x: content_w / 2.0 - 2.0 * DIAGRAM_MARGIN_X,
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        menus,
        force_menus: d.config.force_menus,
        look: d.theming.look,
        theme_vars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid_out(source: &str) -> LaidOutSequence {
        layout(&crate::parser::sequence::parse(source).unwrap())
    }

    #[test]
    fn empty_blocks_have_a_size_and_unbroken_titles() {
        for source in [
            "sequenceDiagram\nloop Not yet\nend\n",
            "sequenceDiagram\nparticipant A\nloop Not yet\nrect red\nend\nend\n",
            "sequenceDiagram\nA->>B: x\nopt Not yet\nend\nB->>A: y\n",
            "sequenceDiagram\nA->>B: x\nopt Not yet\nactivate A\nend\n",
        ] {
            let out = laid_out(source);
            let b = &out.blocks[0];
            assert!(b.startx < b.stopx && b.starty < b.stopy, "{b:?}");
            assert!(out.width.is_finite() && out.height > b.stopy, "{source}");
            assert_eq!(b.title, ["[Not yet]"], "{source}");
        }
    }

    #[test]
    fn figures_have_no_menu() {
        let out = laid_out("sequenceDiagram\nactor A\nlink A: x @ /x\nlink B: y @ /y\nA->>B: z\n");
        let actors: Vec<usize> = out.menus.iter().map(|m| m.actor).collect();
        assert_eq!(actors, [1]);
    }

    #[test]
    fn section_titles_of_empty_blocks_stay_on_one_line() {
        let out =
            laid_out("sequenceDiagram\nA->>B: x\nalt first\nelse second thing\nend\nB->>A: y\n");
        let b = &out.blocks[0];
        assert_eq!(b.title, ["[first]"]);
        assert_eq!(b.sections[0].1, ["[second thing]"]);
        assert!(b.sections[0].0 < b.stopy);
    }
}
