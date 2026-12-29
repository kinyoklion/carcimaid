//! Timeline layout: a port of mermaid 11.15's two timeline renderers
//! (`timelineRenderer.ts` for `timeline` / `timeline LR` and
//! `timelineRendererVertical.ts` for `timeline TD`) and of `svgDraw.js`'s
//! `drawNode`.
//!
//! The renderers place everything at fixed offsets; only the node heights
//! come from the text. A label is wrapped as `svgDraw`'s `wrap` does it: the
//! text is split on runs of whitespace and on `<br>` (keeping the
//! separators as words), and a word that makes the row's
//! `getComputedTextLength()` exceed the width starts a new row. A node is as
//! tall as its text's `getBBox()` plus half a line and its padding.
//!
//! The diagram's size is the SVG's `getBBox()`, which Chromium keeps in
//! single precision; so are the text boxes the node heights come from.

use crate::ir::Timeline;
use crate::text::Font;
use crate::theme::ThemeVariables;

/// A drawn node (`drawNode`): a section, a time period or an event.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineNode {
    /// The id number in `<prefix>-node-<n>`.
    pub id: usize,
    /// The colour section (`section-<n>`), from -1.
    pub section: i64,
    pub width: f64,
    pub height: f64,
    /// How far down the text sits.
    pub text_y: f64,
    /// The text's rows (`tspan`s) as `wrap` leaves them.
    pub rows: Vec<String>,
}

/// An element of the drawing, in document order.
#[derive(Debug, Clone, PartialEq)]
pub enum TimelineItem {
    /// A node in a wrapper group translated to `(x, y)`, whose class is
    /// `class` (none for a section).
    Node {
        class: Option<&'static str>,
        x: f64,
        y: f64,
        node: TimelineNode,
    },
    /// A `g.lineWrapper` holding a line: the dashed connectors to the events
    /// (`dashed`, 2px) or the axis (4px).
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        dashed: bool,
    },
    /// The title text, at `(x, 20)`.
    Title { x: f64, text: String },
}

/// A laid-out timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutTimeline {
    pub theme_vars: ThemeVariables,
    /// Drawn by the vertical renderer: ids and markers say `undefined`, and
    /// the axis comes first in the document.
    pub vertical: bool,
    pub neo: bool,
    pub items: Vec<TimelineItem>,
    /// The `viewBox` (`x`, `y`, `width`, `height`).
    pub view_box: (f64, f64, f64, f64),
    pub use_max_width: bool,
}

/// `themeVariables.THEME_COLOR_LIMIT`.
const THEME_COLOR_LIMIT: i64 = 12;

/// The text a period's virtual node is measured with: the renderers pass
/// the whole task object, which d3 writes as its string form.
const TASK_OBJECT_TEXT: &str = "[object Object]";

/// A `getBBox()` result as Chromium keeps it: a single-precision `RectF`
/// (`x`, `y`, `width`, `height`), with `UnionEvenIfEmpty` for unions, so a
/// line's zero-width box still counts. `None` is nothing drawn.
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct BBox(Option<(f32, f32, f32, f32)>);

impl BBox {
    /// The box from `(x0, y0)` to `(x1, y1)`.
    pub(super) fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> BBox {
        let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
        BBox(Some((x0, y0, x1 - x0, y1 - y0)))
    }

    pub(super) fn union(&mut self, other: BBox) {
        let Some((ox, oy, ow, oh)) = other.0 else {
            return;
        };
        self.0 = Some(match self.0 {
            None => (ox, oy, ow, oh),
            Some((x, y, w, h)) => {
                let (rx, ry) = (x.min(ox), y.min(oy));
                let (rr, rb) = ((x + w).max(ox + ow), (y + h).max(oy + oh));
                // Chromium widens the box where rounding leaves it short.
                let size = |from: f32, to: f32| {
                    let v = to - from;
                    if from + v < to {
                        f32::from_bits(v.to_bits() + 1)
                    } else {
                        v
                    }
                };
                (rx, ry, size(rx, rr), size(ry, rb))
            }
        });
    }

    /// The box moved by a `translate(dx, dy)`.
    pub(super) fn offset(self, dx: f64, dy: f64) -> BBox {
        BBox(
            self.0
                .map(|(x, y, w, h)| (x + dx as f32, y + dy as f32, w, h)),
        )
    }

    /// `(x, y, width, height)`, all zero when nothing was drawn.
    pub(super) fn rect(&self) -> (f64, f64, f64, f64) {
        match self.0 {
            None => (0.0, 0.0, 0.0, 0.0),
            Some((x, y, w, h)) => (x as f64, y as f64, w as f64, h as f64),
        }
    }
}

/// A run's right edge in its `getBBox()`: its advance, rounded up to 1/64px,
/// or its glyphs' ink where that reaches further.
fn run_right(r: f64, advance: f64) -> f64 {
    r.max((advance * 64.0).ceil() / 64.0)
}

/// JavaScript's `\s`.
fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// The text as SVG lays it out: runs of spaces, tabs and line breaks
/// collapse to one space.
fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// `text.split(/(\s+|<br>)/)`: the words with the separators between them.
fn split_words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let sep = if rest.starts_with(is_space) {
            rest.char_indices()
                .find(|&(_, c)| !is_space(c))
                .map_or(rest.len(), |(j, _)| j)
        } else if rest.starts_with("<br>") {
            4
        } else {
            0
        };
        if sep > 0 {
            out.push(&s[start..i]);
            out.push(&s[i..i + sep]);
            i += sep;
            start = i;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(&s[start..]);
    out
}

/// The renderer's text measurements in the stylesheet's font.
struct Measure {
    font: Font,
    /// Whether the theme is a `redux` one, whose nodes are plain rectangles
    /// with bold text (but measured beforehand in regular).
    redux: bool,
    /// The top-level `fontSize`, for the half line under the text.
    font_size: f64,
}

impl Measure {
    /// `getComputedTextLength()` of a row.
    fn length(&self, row: &str, bold: bool) -> f64 {
        self.font.run_box(&collapse(row), bold).2
    }

    /// `svgDraw`'s `wrap`: the rows (`tspan`s) `text` breaks into at `width`.
    fn wrap(&self, text: &str, width: f64, bold: bool) -> Vec<String> {
        let trim = |s: String| s.trim_matches(is_space).to_string();
        let mut rows = vec![String::new()];
        let mut line: Vec<&str> = Vec::new();
        for word in split_words(text) {
            line.push(word);
            let row = trim(line.join(" "));
            let over = self.length(&row, bold) > width;
            *rows.last_mut().expect("a row") = row;
            if over || word == "<br>" {
                line.pop();
                *rows.last_mut().expect("a row") = trim(line.join(" "));
                line = vec![if word == "<br>" { "" } else { word }];
                rows.push(word.to_string());
            }
        }
        rows
    }

    /// The `getBBox()` of a node's text: the rows' boxes, each row
    /// centred on `x = 0` and `1.1em` below the last (`1em` for the first),
    /// in single precision. Rows with nothing to draw take no part.
    fn text_box(&self, rows: &[String], bold: bool) -> BBox {
        let mut b = BBox::default();
        let mut y = 0f32;
        let size = self.font.size;
        // The rows are drawn with `dominant-baseline: middle`.
        let (ascent, descent) = self.font.ascent_descent();
        let middle = self.font.x_height() / 2.0;
        let (above, below) = (ascent - middle, descent + middle);
        for (i, row) in rows.iter().enumerate() {
            let shown = collapse(row);
            if shown.is_empty() {
                continue;
            }
            y += if i == 0 {
                size as f32
            } else {
                (1.1 * size) as f32
            };
            let (l, r, adv) = self.font.extent_styled(&shown, bold);
            let shift = -(adv as f32) / 2.0;
            b.union(BBox::new(
                (shift + l.min(0.0) as f32) as f64,
                (y - above as f32) as f64,
                (shift + run_right(r, adv) as f32) as f64,
                (y + below as f32) as f64,
            ));
        }
        b
    }

    /// The height `drawNode` and `getVirtualNodeHeight` give a node with
    /// these rows, before `maxHeight`.
    fn height(&self, rows: &[String], padding: f64) -> f64 {
        self.text_box(rows, false).rect().3 + self.font_size * 1.1 * 0.5 + padding
    }

    /// `getVirtualNodeHeight`.
    fn virtual_height(&self, text: &str, width: f64, padding: f64) -> f64 {
        self.height(&self.wrap(text, width, false), padding)
    }
}

/// The drawing so far, with its running `getBBox`.
struct Canvas<'a> {
    m: &'a Measure,
    items: Vec<TimelineItem>,
    bbox: BBox,
    /// `svgDraw`'s `nodeCount`.
    nodes: usize,
    vertical: bool,
}

impl Canvas<'_> {
    /// `drawNode`, in a wrapper group translated to `(x, y)`. Returns the
    /// node's height.
    #[allow(clippy::too_many_arguments)]
    fn node(
        &mut self,
        class: Option<&'static str>,
        x: f64,
        y: f64,
        text: &str,
        width: f64,
        padding: f64,
        max_height: f64,
        full_section: i64,
    ) -> TimelineNode {
        let rows = self.m.wrap(text, width, self.m.redux);
        let tb = self.m.text_box(&rows, self.m.redux);
        let height = (tb.rect().3 + self.m.font_size * 1.1 * 0.5 + padding).max(max_height);
        let width = width + 2.0 * padding;
        let text_y = match (self.m.redux, class) {
            (false, _) => padding / 2.0,
            // The vertical renderer forgets to say that these are events.
            (true, Some("eventWrapper")) if !self.vertical => padding / 2.0 + 3.0,
            (true, _) => padding,
        };
        let node = TimelineNode {
            id: self.nodes,
            section: full_section % THEME_COLOR_LIMIT - 1,
            width,
            height,
            text_y,
            rows,
        };
        self.nodes += 1;
        // The background path and its underline, then the text's group.
        let mut b = BBox::new(0.0, 0.0, width, height);
        b.union(BBox::new(0.0, height, width, height));
        b.union(tb.offset(width / 2.0, text_y));
        self.bbox.union(b.offset(x, y));
        self.items.push(TimelineItem::Node {
            class,
            x,
            y,
            node: node.clone(),
        });
        node
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, dashed: bool) {
        self.bbox
            .union(BBox::new(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)));
        self.items.push(TimelineItem::Line {
            x1,
            y1,
            x2,
            y2,
            dashed,
        });
    }

    /// The title, at `x` on the baseline `y = 20`, in bold at `4ex`.
    fn title(&mut self, x: f64, title: &str) {
        let font = Font {
            size: 4.0 * self.m.font.x_height(),
            ..self.m.font
        };
        let shown = collapse(title.trim_matches(is_space));
        let (l, r, adv) = font.extent_styled(&shown, true);
        let (ascent, descent) = font.ascent_descent();
        self.bbox.union(BBox::new(
            x + l.min(0.0),
            20.0 - ascent,
            x + run_right(r, adv),
            20.0 + descent,
        ));
        self.items.push(TimelineItem::Title {
            x,
            text: title.to_string(),
        });
    }
}

/// Lay out a timeline.
pub fn layout(t: &Timeline) -> LaidOutTimeline {
    let theme_vars = ThemeVariables::new(&t.theming);
    let m = Measure {
        font: theme_vars.font(),
        redux: theme_vars.theme().is_redux(),
        font_size: t.config.font_size,
    };
    let mut c = Canvas {
        m: &m,
        items: Vec::new(),
        bbox: BBox::default(),
        nodes: 0,
        vertical: t.vertical,
    };
    if t.vertical {
        vertical(t, &mut c);
    } else {
        horizontal(t, &mut c);
    }
    // `setupGraphViewbox`.
    let (x, y, w, h) = c.bbox.rect();
    let p = t.config.padding;
    LaidOutTimeline {
        theme_vars,
        vertical: t.vertical,
        neo: t.neo,
        items: c.items,
        view_box: (x - p, y - p, w + 2.0 * p, h + 2.0 * p),
        use_max_width: t.config.use_max_width,
    }
}

/// `timelineRenderer.ts`'s `draw`.
fn horizontal(t: &Timeline, c: &mut Canvas) {
    let left = t.config.left_margin;
    let m = c.m;
    let mut master_x = 50.0 + left;
    let section_begin_y = 50.0;

    let mut max_section_height = 0f64;
    for s in &t.sections {
        max_section_height = max_section_height.max(m.virtual_height(s, 150.0, 20.0) + 20.0);
    }
    let mut max_task_height = 0f64;
    let mut max_event_line_length = 0f64;
    for task in &t.tasks {
        max_task_height =
            max_task_height.max(m.virtual_height(TASK_OBJECT_TEXT, 150.0, 20.0) + 20.0);
        let mut len = 0.0;
        for e in &task.events {
            len += m.virtual_height(e, 150.0, 20.0);
        }
        if !task.events.is_empty() {
            len += (task.events.len() - 1) as f64 * 10.0;
        }
        max_event_line_length = max_event_line_length.max(len);
    }

    let has_sections = !t.sections.is_empty();
    let draw_tasks = |c: &mut Canvas,
                      tasks: &[&crate::ir::TimelineTask],
                      mut color: i64,
                      mut x: f64,
                      y: f64,
                      without_sections: bool| {
        let mut max_task_height = max_task_height;
        for task in tasks {
            let node = c.node(
                Some("taskWrapper"),
                x,
                y,
                &task.task,
                150.0,
                20.0,
                max_task_height,
                color,
            );
            max_task_height = max_task_height.max(node.height);
            // The connector's group goes in before the events.
            // (`masterY` goes down 100px for the events and back up.)
            let at = c.items.len();
            let mut ey = y + 100.0 + 100.0;
            let y = y + 100.0 - 100.0;
            for e in &task.events {
                let n = c.node(Some("eventWrapper"), x, ey, e, 150.0, 20.0, 50.0, color);
                ey = ey + 10.0 + n.height;
            }
            let events = c.items.split_off(at);
            c.line(
                x + 190.0 / 2.0,
                y + max_task_height,
                x + 190.0 / 2.0,
                y + max_task_height + 100.0 + max_event_line_length + 100.0,
                true,
            );
            c.items.extend(events);
            x += 200.0;
            if without_sections && !t.config.disable_multicolor {
                color += 1;
            }
        }
    };

    if has_sections {
        for (number, s) in t.sections.iter().enumerate() {
            let tasks: Vec<_> = t.tasks.iter().filter(|k| &k.section == s).collect();
            let count = tasks.len().max(1) as f64;
            c.node(
                None,
                master_x,
                section_begin_y,
                s,
                200.0 * count - 50.0,
                20.0,
                max_section_height,
                number as i64,
            );
            let master_y = section_begin_y + max_section_height + 50.0;
            if !tasks.is_empty() {
                draw_tasks(c, &tasks, number as i64, master_x, master_y, false);
            }
            master_x += 200.0 * count;
        }
    } else {
        let tasks: Vec<_> = t.tasks.iter().collect();
        draw_tasks(c, &tasks, 0, master_x, 50.0, true);
    }

    let (bx, _, bw, _) = c.bbox.rect();
    if let Some(title) = &t.title {
        let x = if t.neo {
            bx * 2.0 + left
        } else {
            bw / 2.0 - left
        };
        c.title(x, title);
    }
    let depth_y = if has_sections {
        max_section_height + max_task_height + 150.0
    } else {
        max_task_height + 100.0
    };
    c.line(left, depth_y, bw + 3.0 * left, depth_y, false);
}

/// `timelineRendererVertical.ts`'s `draw`.
fn vertical(t: &Timeline, c: &mut Canvas) {
    const NODE_WIDTH: f64 = 200.0;
    const NODE_PADDING: f64 = 5.0;
    const EVENT_WIDTH: f64 = NODE_WIDTH + 100.0;
    const EVENT_SPACING: f64 = 10.0;
    const SECTION_TASK_GAP: f64 = 20.0;
    const TASK_AXIS_GAP: f64 = 20.0;
    const TASK_VERTICAL_GAP: f64 = 30.0;
    const EVENT_AXIS_GAP: f64 = 50.0;
    let left = t.config.left_margin;
    let m = c.m;
    let master_x = 50.0 + left;
    let content_top_y = 50.0;
    let left_width = NODE_WIDTH + NODE_PADDING * 2.0 + TASK_AXIS_GAP;
    let right_width = EVENT_WIDTH + NODE_PADDING * 2.0 + EVENT_AXIS_GAP;
    let timeline_x = master_x + left_width;
    let section_width = (left_width + right_width - NODE_PADDING * 2.0).max(50.0);

    let mut max_section_height = 0f64;
    for s in &t.sections {
        max_section_height =
            max_section_height.max(m.virtual_height(s, section_width, NODE_PADDING));
    }
    let mut max_task_height = 0f64;
    let mut max_event_stack_height = 0f64;
    for task in &t.tasks {
        max_task_height =
            max_task_height.max(m.virtual_height(TASK_OBJECT_TEXT, NODE_WIDTH, NODE_PADDING));
        let mut stack = 0.0;
        for e in &task.events {
            stack += m.virtual_height(e, EVENT_WIDTH, NODE_PADDING);
        }
        if !task.events.is_empty() {
            stack += (task.events.len() - 1) as f64 * EVENT_SPACING;
        }
        max_event_stack_height = max_event_stack_height.max(stack);
    }
    let task_spacing = max_task_height.max(max_event_stack_height) + TASK_VERTICAL_GAP;

    let draw_tasks = |c: &mut Canvas,
                      tasks: &[&crate::ir::TimelineTask],
                      mut color: i64,
                      mut y: f64,
                      without_sections: bool| {
        let mut max_task_height = max_task_height;
        for task in tasks {
            // The wrapper's x depends on the node's width, which is fixed.
            let x = timeline_x - TASK_AXIS_GAP - (NODE_WIDTH + 2.0 * NODE_PADDING);
            let node = c.node(
                Some("taskWrapper"),
                x,
                y,
                &task.task,
                NODE_WIDTH,
                NODE_PADDING,
                max_task_height,
                color,
            );
            max_task_height = max_task_height.max(node.height);
            let events_x = timeline_x + EVENT_AXIS_GAP;
            let mut ey = y;
            for e in &task.events {
                let n = c.node(
                    Some("eventWrapper"),
                    events_x,
                    ey,
                    e,
                    EVENT_WIDTH,
                    NODE_PADDING,
                    0.0,
                    color,
                );
                let line_y = ey + n.height / 2.0;
                c.line(timeline_x, line_y, events_x, line_y, true);
                ey = ey + n.height + EVENT_SPACING;
            }
            y += task_spacing;
            if without_sections && !t.config.disable_multicolor {
                color += 1;
            }
        }
    };

    if !t.sections.is_empty() {
        let mut master_y = content_top_y;
        for (number, s) in t.sections.iter().enumerate() {
            let tasks: Vec<_> = t.tasks.iter().filter(|k| &k.section == s).collect();
            let node = c.node(
                None,
                timeline_x - left_width,
                master_y,
                s,
                section_width,
                NODE_PADDING,
                max_section_height,
                number as i64,
            );
            let task_start_y = master_y + node.height + SECTION_TASK_GAP;
            if !tasks.is_empty() {
                draw_tasks(c, &tasks, number as i64, task_start_y, false);
            }
            let count = tasks.len();
            let section_height =
                node.height + SECTION_TASK_GAP + task_spacing * count.max(1) as f64
                    - if count > 0 {
                        TASK_VERTICAL_GAP * 2.0
                    } else {
                        0.0
                    };
            master_y += section_height;
        }
    } else {
        let tasks: Vec<_> = t.tasks.iter().collect();
        draw_tasks(c, &tasks, 0, content_top_y, true);
    }

    if let Some(title) = &t.title {
        let (_, _, bw, _) = c.bbox.rect();
        c.title(bw / 2.0 - left, title);
    }
    let (_, by, _, bh) = c.bbox.rect();
    let top = content_top_y - m.font_size * 2.0;
    let bottom = by + bh + (m.font_size * 0.5 + 20.0);
    // The axis is lowered to the front of the document.
    c.line(timeline_x, top, timeline_x, bottom, false);
    let axis = c.items.pop().expect("the axis");
    c.items.insert(0, axis);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_javascript() {
        assert_eq!(split_words("a b"), ["a", " ", "b"]);
        assert_eq!(split_words("a  <br>b"), ["a", "  ", "", "<br>", "b"]);
        assert_eq!(split_words(" x "), ["", " ", "x", " ", ""]);
        assert_eq!(split_words(""), [""]);
    }

    #[test]
    fn wraps_and_breaks() {
        let m = Measure {
            font: Font::default(),
            redux: false,
            font_size: 16.0,
        };
        assert_eq!(
            m.wrap("Machinery, Water power, Steam <br>power", 150.0, false),
            ["Machinery,   Water", "power,   Steam", "power"]
        );
        // A word wider than the row leaves an empty first row behind.
        assert_eq!(
            m.wrap(
                "Supercalifragilisticexpialidociousandmoreandmore ",
                150.0,
                false
            ),
            ["", "Supercalifragilisticexpialidociousandmoreandmore", ""]
        );
    }

    #[test]
    fn node_heights_are_single_precision() {
        let m = Measure {
            font: Font::default(),
            redux: false,
            font_size: 16.0,
        };
        let rows: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(m.height(&rows, 20.0), 82.99999694824219);
        assert_eq!(m.height(&rows[..1], 20.0), 47.8);
    }
}
