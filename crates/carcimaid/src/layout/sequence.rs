//! Geometry for `sequenceDiagram`, ported from mermaid's `sequenceRenderer`.
//!
//! Milestone: box participants + messages + autonumber + title. Notes, blocks
//! (loop/alt/opt/par/rect) and activations parse but do not yet contribute
//! geometry — they will be layered on next. See `scratchpad/seq_spec.md`.

use crate::ir::{
    BlockBoundary, NotePlacement, ParticipantKind, SeqArrow, SeqEvent, SeqMessage, SequenceDiagram,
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
const ACTIVATION_WIDTH: f64 = 10.0;
/// Height of the stick figure, without its label.
const ACTOR_FIGURE_HEIGHT: f64 = 65.0;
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
/// Per-line message text height (mermaid's rounded bbox height at 16px). The
/// vertical message stepping is very sensitive to this; calibrated to the
/// oracle (single-line message line sits at `cursor + 2*19 + boxMargin`).
const SEQ_LINE_HEIGHT: f64 = 19.0;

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
    /// Control-structure boxes (loop/alt/opt/par), in event order.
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
    /// Colour theme, carried through to the rendered `<style>` block.
    pub theme: crate::ir::Theme,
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
}

impl PlacedActor {
    /// Lifeline / box centre x.
    pub fn cx(&self) -> f64 {
        self.x + self.width / 2.0
    }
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
}

/// Tracks the activation-bar stack while walking the event stream.
#[derive(Default)]
struct ActivationState {
    /// The bars being drawn, including the ones central connections open.
    stack: Vec<ActiveBar>,
    /// `(actor, startx)` of the bars that message lines stop at. mermaid places
    /// lines in an earlier pass, which ignores central connections.
    line_bars: Vec<(usize, f64)>,
    done: Vec<PlacedActivation>,
}

struct ActiveBar {
    actor: usize,
    startx: f64,
    starty: f64,
    order: usize,
}

impl ActivationState {
    fn count(&self, actor: usize) -> usize {
        self.stack.iter().filter(|b| b.actor == actor).count()
    }
    /// Open a bar on `actor` at `cursor`. Stacked bars step right by half the
    /// activation width (mermaid's `newActivation`).
    fn start(&mut self, actor: usize, actors: &[PlacedActor], cursor: f64, order: usize) {
        let stacked = self.line_bars.iter().filter(|b| b.0 == actor).count();
        self.line_bars
            .push((actor, Self::bar_x(&actors[actor], stacked)));
        self.start_central(actor, actors, cursor, order);
    }
    /// Open the bar mermaid adds for a central connection. Nothing ends it, so
    /// it only shows in how later bars on `actor` stack.
    fn start_central(&mut self, actor: usize, actors: &[PlacedActor], cursor: f64, order: usize) {
        self.stack.push(ActiveBar {
            actor,
            startx: Self::bar_x(&actors[actor], self.count(actor)),
            starty: cursor + 2.0,
            order,
        });
    }
    /// Widen the open bars to take in an element that starts at `y`, as
    /// mermaid's `updateBounds` does for everything it draws: bar `i` reaches up
    /// to `y + i * boxMargin`. This is what pulls the first bar back up to where
    /// it was opened, while the ones above it stay 2px lower.
    fn insert(&mut self, y: f64) {
        for (i, b) in self.stack.iter_mut().enumerate() {
            b.starty = b.starty.min(y + i as f64 * BOX_MARGIN);
        }
    }
    /// Left edge of a bar on top of `stacked` others.
    fn bar_x(actor: &PlacedActor, stacked: usize) -> f64 {
        actor.cx() + (stacked as f64 - 1.0) * ACTIVATION_WIDTH / 2.0
    }
    /// Close the most recent bar on `actor` at `cursor`, emitting the rect.
    /// Returns where it stops.
    fn end(&mut self, actor: usize, cursor: f64) -> f64 {
        if let Some(pos) = self.line_bars.iter().rposition(|b| b.0 == actor) {
            self.line_bars.remove(pos);
        }
        let Some(pos) = self.stack.iter().rposition(|b| b.actor == actor) else {
            return cursor;
        };
        let bar = self.stack.remove(pos);
        let remaining = self.count(actor);
        let (mut y, mut stopy) = (bar.starty, cursor);
        // Very short activations are nudged so the bar stays visible.
        if y + 18.0 > cursor {
            y = cursor - 6.0;
            stopy = cursor + 12.0;
        }
        self.done.push(PlacedActivation {
            x: bar.startx,
            y,
            w: ACTIVATION_WIDTH,
            h: stopy - y,
            class_idx: remaining % 3,
            order: bar.order,
        });
        self.insert(stopy - 10.0);
        stopy
    }
    /// `[left, right]` bounds of `actor` — `cx ± 1` widened by any open bars.
    fn bounds(&self, actor: usize, actors: &[PlacedActor]) -> (f64, f64) {
        let cx = actors[actor].cx();
        let (mut l, mut r) = (cx - 1.0, cx + 1.0);
        for &(_, x) in self.line_bars.iter().filter(|b| b.0 == actor) {
            l = l.min(x);
            r = r.max(x + ACTIVATION_WIDTH);
        }
        (l, r)
    }
    /// The finished bars, and the stream ids of those never ended.
    fn finish(self) -> (Vec<PlacedActivation>, Vec<usize>) {
        (self.done, self.stack.iter().map(|b| b.order).collect())
    }
}

/// A control-structure box (loop / alt / opt / par) with its label, condition,
/// and section dividers.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedBlock {
    /// Event-stream index of the closing `end` (mermaid's `data-id`).
    pub id: usize,
    /// Keyword label shown in the corner tab (`loop`/`alt`/`opt`/`par`).
    pub label: String,
    /// The condition/title text (`[…]`), if any.
    pub title: String,
    pub startx: f64,
    pub stopx: f64,
    pub starty: f64,
    pub stopy: f64,
    /// `else`/`and` section dividers: `(y, title)`.
    pub sections: Vec<(f64, String)>,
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
    /// Label baseline y.
    pub text_y: f64,
    pub start_x: f64,
    pub stop_x: f64,
    /// Ends of the drawn line: `start_x`/`stop_x`, moved to make room for the
    /// number if there is one.
    pub line_x: (f64, f64),
    /// Centre x of each central connection's circle (source, then target).
    pub circles: Vec<f64>,
    /// A self-message (`from == to`), drawn as a cubic loop path.
    pub self_loop: bool,
    /// Autonumber index, if numbering is active for this message.
    pub seq_num: Option<i64>,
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
struct Rows(Vec<String>);

impl Rows {
    /// Split `text` on its `<br>`s or, if it has none and there is a `wrap_at`,
    /// wrap it to that width.
    fn new(text: &str, wrap_at: Option<f64>) -> Rows {
        let text = text::encode_placeholders(text);
        Rows(match wrap_at {
            Some(max) => text::wrap_label_hyphenated(&text, max, &Rows::line_width),
            None => text::split_breaks(&text)
                .into_iter()
                .map(str::to_string)
                .collect(),
        })
    }

    fn line_width(line: &str) -> f64 {
        // SVG text drops white space at the ends and collapses it elsewhere.
        let line = line.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        text::measure_width_hinted(&line, LABEL_FONT).round()
    }

    /// The widest line's width, as mermaid's `calculateTextDimensions` rounds
    /// it.
    fn width(&self) -> f64 {
        self.0
            .iter()
            .map(|l| Rows::line_width(l))
            .fold(0.0, f64::max)
    }

    /// The height, which is zero without any text.
    fn height(&self) -> f64 {
        match self.0.as_slice() {
            [line] if line.is_empty() => 0.0,
            lines => lines.len() as f64 * SEQ_LINE_HEIGHT,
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
        self.0.iter().map(shown).collect()
    }
}

fn box_startx_actors(actors: &[PlacedActor]) -> f64 {
    actors.iter().map(|a| a.x).fold(0.0_f64, f64::min)
}
fn box_stopx_actors(actors: &[PlacedActor]) -> f64 {
    actors.iter().map(|a| a.x + a.width).fold(0.0_f64, f64::max)
}

/// Advance the cursor and stack/close a block for a [`BlockBoundary`] event.
/// `fallback_lo/hi` bound an empty block's box to the actor span.
#[allow(clippy::too_many_arguments)]
fn handle_block(
    b: &BlockBoundary,
    eid: usize,
    cursor: &mut f64,
    open: &mut Vec<OpenBlock>,
    blocks: &mut Vec<PlacedBlock>,
    rects: &mut Vec<PlacedRect>,
    fallback_lo: f64,
    fallback_hi: f64,
) {
    // The label extra height mermaid adds for a non-empty condition/section.
    let label_extra = |title: &str| {
        if title.trim().is_empty() {
            0.0
        } else {
            SEQ_LINE_HEIGHT.max(LABEL_BOX_HEIGHT)
        }
    };
    let start = |label: &str, title: &str, cursor: &mut f64, open: &mut Vec<OpenBlock>| {
        *cursor += BOX_MARGIN; // preMargin
        let starty = *cursor;
        *cursor += BOX_MARGIN + BOX_TEXT_MARGIN + label_extra(title); // postMargin + label
        open.push(OpenBlock {
            label: label.to_string(),
            title: title.to_string(),
            starty,
            minx: f64::INFINITY,
            maxx: f64::NEG_INFINITY,
            maxy: starty,
            sections: Vec::new(),
            is_rect: false,
            fill: String::new(),
        });
    };
    let section = |title: &str, cursor: &mut f64, open: &mut [OpenBlock]| {
        *cursor += BOX_MARGIN + BOX_TEXT_MARGIN;
        let y = *cursor;
        *cursor += BOX_MARGIN + label_extra(title);
        if let Some(b) = open.last_mut() {
            b.sections.push((y, title.to_string()));
        }
    };
    match b {
        BlockBoundary::LoopStart(t) => start("loop", t, cursor, open),
        BlockBoundary::AltStart(t) => start("alt", t, cursor, open),
        BlockBoundary::OptStart(t) => start("opt", t, cursor, open),
        BlockBoundary::ParStart(t) => start("par", t, cursor, open),
        BlockBoundary::AltElse(t) | BlockBoundary::ParAnd(t) => section(t, cursor, open),
        BlockBoundary::RectStart(color) => {
            // Coloured background region (rendered as a filled rect at the back).
            *cursor += BOX_MARGIN;
            open.push(OpenBlock {
                label: String::new(),
                title: String::new(),
                starty: *cursor,
                minx: f64::INFINITY,
                maxx: f64::NEG_INFINITY,
                maxy: *cursor,
                sections: Vec::new(),
                is_rect: true,
                fill: color.clone(),
            });
            *cursor += BOX_MARGIN;
        }
        // `end` (parsed as LoopEnd for every construct) / explicit ends: close
        // the top open block.
        BlockBoundary::LoopEnd
        | BlockBoundary::AltEnd
        | BlockBoundary::OptEnd
        | BlockBoundary::ParEnd
        | BlockBoundary::RectEnd => {
            let Some(b) = open.pop() else { return };
            // `minx`/`maxx`/`maxy` already include the depth margin (expand_open);
            // an empty block falls back to the actor span ± one boxMargin.
            let (startx, stopx, stopy) = if b.minx.is_finite() {
                (b.minx, b.maxx, b.maxy)
            } else {
                (fallback_lo - BOX_MARGIN, fallback_hi + BOX_MARGIN, b.maxy)
            };
            *cursor = stopy;
            if b.is_rect {
                rects.push(PlacedRect {
                    x: startx,
                    y: b.starty,
                    w: stopx - startx,
                    h: stopy - b.starty,
                    fill: b.fill,
                });
            } else {
                blocks.push(PlacedBlock {
                    id: eid,
                    label: b.label,
                    title: b.title,
                    startx,
                    stopx,
                    starty: b.starty,
                    stopy,
                    sections: b.sections,
                });
            }
        }
    }
}

/// A block being accumulated between its start and `end` while walking events.
struct OpenBlock {
    label: String,
    title: String,
    starty: f64,
    /// Content bounding box (min/max x, max stop-y) of enclosed messages/notes.
    minx: f64,
    maxx: f64,
    maxy: f64,
    sections: Vec<(f64, String)>,
    is_rect: bool,
    /// Fill colour for `rect` background regions.
    fill: String,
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

/// Expand every open block's box with an enclosed element spanning `[x0, x1]`
/// horizontally down to `stopy`. Each open block is inset by `n * boxMargin`
/// where `n` is its depth from the top of the stack (mermaid's `updateBounds`),
/// so an outer nested block extends further out than an inner one. The margin
/// is baked into the stored extent (the close step uses it directly).
fn expand_open(open: &mut [OpenBlock], x0: f64, x1: f64, stopy: f64) {
    let len = open.len();
    let (lo, hi) = (x0.min(x1), x0.max(x1));
    for (i, b) in open.iter_mut().enumerate() {
        let m = (len - i) as f64 * BOX_MARGIN; // bottom-of-stack (outermost) = largest
        b.minx = b.minx.min(lo - m);
        b.maxx = b.maxx.max(hi + m);
        b.maxy = b.maxy.max(stopy + m);
    }
}

/// Note box `(startx, width)` and lines from mermaid's `buildNoteModel`, by
/// placement.
fn note_geometry(note: &crate::ir::SeqNote, actors: &[PlacedActor]) -> (f64, f64, Rows) {
    // Wrapped, this is only a first guess at the lines.
    let text_w = Rows::new(&note.text, note.wrap.then_some(ACTOR_WIDTH)).width();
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
    (x, width, Rows::new(&note.text, wrap_at))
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
fn label_room(d: &SequenceDiagram, neighbours: &Neighbours) -> Vec<Option<f64>> {
    let mut room: Vec<Option<f64>> = vec![None; d.participants.len()];
    let mut widen = |after: usize, width: f64| {
        let r = room[after].get_or_insert(0.0);
        *r = r.max(width);
    };
    let width = |text: &str, wrap: bool| {
        let wrap_at = wrap.then_some(ACTOR_WIDTH - 2.0 * WRAP_PADDING);
        Rows::new(text, wrap_at).width() + 2.0 * WRAP_PADDING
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

/// Lay out a sequence diagram.
pub fn layout(d: &SequenceDiagram) -> LaidOutSequence {
    let n = d.participants.len();
    let mirror = d.config.mirror_actors;
    // 1. Actor label lines, widths, and heights. A wrapped label uses the fixed
    //    width and grows the box height; an unwrapped one widens to its widest
    //    `<br>` line and stays one row tall.
    let labels: Vec<Rows> = d
        .participants
        .iter()
        .map(|p| Rows::new(&p.label, p.wrap.then_some(ACTOR_WIDTH - 2.0 * WRAP_PADDING)))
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
    let label_margins: Vec<Option<f64>> = label_room(d, &neighbours)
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
        let name = Rows::new(&d.boxes[b].name, d.boxes[b].wrap.then_some(wrap_at));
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
            footer_height: footer_height(p.kind, widths[i], max_actor_h),
            label_lines: labels[i].shown(),
            starty: 0.0, // set to top_y below
            stopy: 0.0,  // set to bottom_y after the walk
            created: false,
            destroyed: false,
        })
        .collect();

    // A participant `box` reserves space above the actors for its label, so the
    // whole diagram shifts down by boxMargin + label height when boxes exist.
    let has_boxes = !d.boxes.is_empty();
    let box_label_h = box_names.iter().map(Rows::height).fold(0.0, f64::max);
    let top_y = if has_boxes {
        BOX_MARGIN + box_label_h
    } else {
        0.0
    };
    for a in &mut actors {
        a.starty = top_y;
    }

    // 5. Walk the event stream in order, stepping the shared vertical cursor.
    //    `sid` is the event-stream index used for `data-id`. mermaid inserts a
    //    phantom activeStart/End message for a `+`/`-` suffix, so `sid` skips an
    //    extra slot for those (keeping later ids aligned).
    let mut cursor = top_y + max_actor_h; // bumpVerticalPos(maxHeight) after actors
    let mut messages = Vec::new();
    // Horizontal extent of the messages.
    let mut reach = (0.0_f64, 0.0_f64);
    // The lowest that messages and activations reach. It only shows without
    // feet, which are lower still.
    let mut lowest = 0.0_f64;
    // Only a note is sized from its text as drawn, so in the theme's font (at a
    // size its inline style fixes). The rest is measured before mermaid's
    // stylesheet applies.
    let theme_vars = ThemeVariables::new(d.theme, d.theme_explicit, &d.theme_variables);
    let note_line_height = Font {
        size: LABEL_FONT,
        ..theme_vars.font()
    }
    .block_height(1);
    let mut notes = Vec::new();
    let mut blocks: Vec<PlacedBlock> = Vec::new();
    let mut rects: Vec<PlacedRect> = Vec::new();
    let mut open: Vec<OpenBlock> = Vec::new();
    let mut acts = ActivationState::default();
    let mut autonum: Option<(i64, i64)> = None;
    // Participants awaiting their introducing/destroying message.
    let mut pending_create: Vec<usize> = Vec::new();
    let mut pending_destroy: Vec<usize> = Vec::new();
    let mut sid = 0usize;
    for ev in &d.events {
        let eid = sid;
        // `create`/`destroy` don't push a message, so they don't consume a
        // stream id (unlike autonumber/activate, which mermaid records).
        if !matches!(ev, SeqEvent::Create(_) | SeqEvent::Destroy(_)) {
            sid += 1;
        }
        match ev {
            SeqEvent::Autonumber(v) => autonum = *v,
            SeqEvent::Create(a) => {
                actors[*a].created = true;
                pending_create.push(*a);
            }
            SeqEvent::Destroy(a) => pending_destroy.push(*a),
            SeqEvent::Activate(a) => acts.start(*a, &actors, cursor, eid),
            SeqEvent::Deactivate(a) => lowest = lowest.max(acts.end(*a, cursor)),
            SeqEvent::Block(b) => handle_block(
                b,
                eid,
                &mut cursor,
                &mut open,
                &mut blocks,
                &mut rects,
                box_startx_actors(&actors),
                box_stopx_actors(&actors),
            ),
            SeqEvent::Note(note) => {
                cursor += BOX_MARGIN; // bumpVerticalPos(boxMargin)
                let starty = cursor;
                let (nx, nw, rows) = note_geometry(note, &actors);
                let lines = rows.shown();
                let n_lines = lines.len().max(1) as f64;
                let height = n_lines * note_line_height + 2.0 * NOTE_MARGIN;
                cursor += height;
                expand_open(&mut open, nx, nx + nw, starty + height);
                acts.insert(starty);
                notes.push(PlacedNote {
                    id: eid,
                    x: nx,
                    y: starty,
                    width: nw,
                    height,
                    line_height: note_line_height,
                    lines,
                });
            }
            SeqEvent::Message(m) => {
                let c = cursor;
                let self_loop = m.from == m.to;

                // Endpoints from activation bounds (base = cx ± 1, matching the
                // no-activation case): near edge of source, far edge of target.
                let (fl, fr) = acts.bounds(m.from, &actors);
                let (tl, tr) = acts.bounds(m.to, &actors);
                let (mut start_x, mut stop_x, mut exp_lo, mut exp_hi);
                // A central connection at the source starts the line further on.
                let central_offset = match (m.central_from, m.arrow.is_bidirectional()) {
                    (true, true) if fl > tl => -2.0,
                    (true, _) => 4.0,
                    (false, _) => 0.0,
                };
                if self_loop {
                    // Self-message: a cubic loop bulging right to cx+61. The
                    // cursor advances 30 past the line (for the loop's height).
                    start_x = fr + central_offset; // cx + 1 (or bar edge)
                    stop_x = start_x;
                    exp_lo = fl;
                    exp_hi = start_x + 61.0;
                } else {
                    let l2r = fl <= tl;
                    let mut sx = if l2r { fr } else { fl };
                    let mut ex = if l2r { tl } else { tr };
                    // Stop at the edge of the bar this message is about to open
                    // on an inactive target (central connections open one too).
                    if (m.activate || m.central_to) && (tr - tl) <= 2.0 {
                        let edge = ACTIVATION_WIDTH / 2.0 - 1.0;
                        ex += if l2r { -edge } else { edge };
                    }
                    if has_end_marker(m.arrow) {
                        ex += if l2r { -3.0 } else { 3.0 };
                    }
                    // Bidirectional and *solid* reverse arrows have a filled head
                    // at the source (pull it back); stick reverse heads don't.
                    let solid_rev = matches!(
                        m.arrow,
                        SeqArrow::SolidTopRev
                            | SeqArrow::SolidBottomRev
                            | SeqArrow::SolidTopRevDotted
                            | SeqArrow::SolidBottomRevDotted
                    );
                    if m.arrow.is_bidirectional() || solid_rev {
                        sx += if l2r { 3.0 } else { -3.0 };
                    }
                    start_x = sx + central_offset;
                    stop_x = ex;
                    // The line can start past the lifeline, at a central
                    // connection, and widen an enclosing block.
                    exp_lo = fl.min(tl).min(start_x.min(stop_x));
                    exp_hi = fr.max(tr).max(start_x.max(stop_x));
                }

                // A wrapped message wraps to its line, or to `ACTOR_WIDTH` if
                // that is more.
                let span = (start_x - stop_x).abs() + 2.0 * WRAP_PADDING;
                let rows = Rows::new(&m.text, m.wrap.then_some(span.max(ACTOR_WIDTH)));
                let text_h = rows.height();
                let line_height = text_h / rows.0.len().max(1) as f64;
                let line_y = c + line_height + text_h + BOX_MARGIN;
                let text_y = (c + 15.0).round();
                cursor = if self_loop { line_y + 30.0 } else { line_y };
                if self_loop {
                    lowest = lowest.max(line_y + 60.0);
                }

                // create/destroy: the introducing/destroying message centres the
                // actor's box/endpoint on this line and bumps the cursor by half
                // an actor height. `a` pulls the arrow to the box edge, and
                // mermaid's bounds reach as far again the other way.
                let half_h = max_actor_h / 2.0;
                // The receiving end is pulled back 3 further, for the arrowhead.
                let half_w = |a: &PlacedActor| match a.kind {
                    ParticipantKind::Actor
                    | ParticipantKind::Control
                    | ParticipantKind::Entity
                    | ParticipantKind::Database => 18.0,
                    _ => a.width / 2.0,
                };
                if let Some(pos) = pending_create.iter().position(|&x| x == m.to) {
                    pending_create.remove(pos);
                    actors[m.to].starty = line_y - half_h;
                    let a = half_w(&actors[m.to]) + 3.0;
                    let a = if actors[m.to].x < actors[m.from].x {
                        a
                    } else {
                        -a
                    };
                    exp_lo = exp_lo.min(stop_x - a);
                    exp_hi = exp_hi.max(stop_x - a);
                    stop_x += a;
                    cursor = line_y + half_h;
                } else if let Some(pos) = pending_destroy.iter().position(|&x| x == m.from) {
                    pending_destroy.remove(pos);
                    actors[m.from].stopy = line_y - half_h;
                    actors[m.from].destroyed = true;
                    let a = if mirror { half_w(&actors[m.from]) } else { 0.0 };
                    let a = if actors[m.from].x < actors[m.to].x {
                        a
                    } else {
                        -a
                    };
                    exp_lo = exp_lo.min(start_x - a);
                    exp_hi = exp_hi.max(start_x - a);
                    start_x += a;
                    cursor = line_y + half_h;
                } else if let Some(pos) = pending_destroy.iter().position(|&x| x == m.to) {
                    pending_destroy.remove(pos);
                    actors[m.to].stopy = line_y - half_h;
                    actors[m.to].destroyed = true;
                    let a = if mirror {
                        half_w(&actors[m.to]) + 3.0
                    } else {
                        0.0
                    };
                    let a = if actors[m.to].x < actors[m.from].x {
                        a
                    } else {
                        -a
                    };
                    exp_lo = exp_lo.min(stop_x - a);
                    exp_hi = exp_hi.max(stop_x - a);
                    stop_x += a;
                    cursor = line_y + half_h;
                }

                acts.insert(c);
                // The activations a message implies follow it in mermaid's
                // stream, each taking the next id.
                if m.activate {
                    acts.start(m.to, &actors, cursor, sid);
                    sid += 1;
                }
                if m.central_to {
                    acts.start_central(m.to, &actors, cursor, sid);
                    sid += 1;
                }
                if m.central_from {
                    acts.start_central(m.from, &actors, cursor, sid);
                    sid += 1;
                }
                // A `-` suffix ends the source's bar.
                if m.deactivate {
                    lowest = lowest.max(acts.end(m.from, cursor));
                    sid += 1;
                }

                let seq_num = autonum.map(|(idx, _)| idx);
                if let Some((idx, step)) = autonum {
                    autonum = Some((idx + step, step));
                }

                let (lo, hi) = (fl.min(tl) + 1.0, fr.max(tr) - 1.0);
                // The number sits by the end without an arrowhead.
                let num_x = if self_loop || (start_x <= stop_x) != m.arrow.is_reverse() {
                    lo
                } else {
                    hi
                };
                let line_x = if seq_num.is_some() {
                    numbered_line(m, start_x, stop_x)
                } else {
                    (start_x, stop_x)
                };

                // Loop bounds span the involved actors' outer edges (activation
                // bounds) / the self-loop bulge, not the adjusted endpoints.
                expand_open(&mut open, exp_lo, exp_hi, cursor);
                reach = (reach.0.min(exp_lo), reach.1.max(exp_hi));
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
                    circles: central_circles(m, &actors, seq_num.is_some()),
                    self_loop,
                    seq_num,
                    num_x,
                });
            }
        }
    }
    let (activations, open_activations) = acts.finish();

    // 6. Bottom (mirror) actors.
    let bottom_y = cursor + BOX_MARGIN * 2.0;
    if mirror {
        let max_footer_h = actors.iter().map(|a| a.footer_height).fold(0.0, f64::max);
        cursor = bottom_y + max_footer_h + BOX_MARGIN;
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
            let bh = cursor; // box.height = final verticalPos - box.y(0)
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

    // 7. Content bounding box (actors + note extents; notes can overhang).
    let mut box_startx = actors.iter().map(|a| a.x).fold(0.0_f64, f64::min);
    let mut box_stopx = actors.iter().map(|a| a.x + a.width).fold(0.0_f64, f64::max);
    for note in &notes {
        box_startx = box_startx.min(note.x);
        box_stopx = box_stopx.max(note.x + note.width);
    }
    for b in &blocks {
        box_startx = box_startx.min(b.startx);
        box_stopx = box_stopx.max(b.stopx);
    }
    for a in &activations {
        box_startx = box_startx.min(a.x);
        box_stopx = box_stopx.max(a.x + a.w);
    }
    for r in &rects {
        box_startx = box_startx.min(r.x);
        box_stopx = box_stopx.max(r.x + r.w);
    }
    box_startx = box_startx.min(reach.0);
    box_stopx = box_stopx.max(reach.1);
    // Boxes contribute their *unpadded* extent to the diagram bounds (the
    // padded rect overflows visually but doesn't grow the viewBox); mermaid
    // inserts `box.x .. box.x + box.width`.
    for (b, seen) in box_seen.iter().enumerate() {
        if *seen {
            box_startx = box_startx.min(box_x[b]);
            box_stopx = box_stopx.max(box_right[b]);
        }
    }
    // A box grouping starts at y=0 (above the down-shifted actors).
    let box_starty = if has_boxes { 0.0 } else { top_y };
    let box_stopy = if mirror { cursor } else { cursor.max(lowest) };

    // 8. Overall size & viewBox.
    let box_h = box_stopy - box_starty;
    let mut height = box_h + 2.0 * DIAGRAM_MARGIN_Y;
    if mirror {
        height += BOTTOM_MARGIN_ADJ - BOX_MARGIN;
    }
    let box_w = box_stopx - box_startx;
    let width = box_w + 2.0 * DIAGRAM_MARGIN_X;
    let extra_title = if d.title.is_some() { 40.0 } else { 0.0 };

    LaidOutSequence {
        width,
        height,
        vb_min_x: box_startx - DIAGRAM_MARGIN_X,
        vb_min_y: -(DIAGRAM_MARGIN_Y + extra_title),
        vb_w: width,
        vb_h: height + extra_title,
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
        theme: d.theme,
        theme_vars,
    }
}
