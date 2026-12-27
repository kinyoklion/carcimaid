//! Ishikawa (fishbone) diagram layout: a port of mermaid 11.15's
//! `ishikawaRenderer.ts`.
//!
//! The effect is the fish's head, at the right end of the spine. Its causes
//! branch off the spine in pairs, one up and one down, each pair starting
//! where the text of the last one ends. A cause's descendants are bones that
//! alternate between horizontal and parallel to the cause's.

use super::timeline::BBox;
use super::xychart::js_num;
use crate::ir::{IshikawaDiagram, IshikawaNode, Look};
use crate::render::sketch::path_bounds;
use crate::text::Font;
use crate::theme::ThemeVariables;

const SPINE_BASE_LENGTH: f64 = 250.0;
const BONE_STUB: f64 = 30.0;
const BONE_BASE: f64 = 60.0;
const BONE_PER_CHILD: f64 = 5.0;
/// The cosine and sine of 82°, the angle between the causes and the spine, as
/// V8 computes them.
const COS_A: f64 = 0.1391731009600657;
const SIN_A: f64 = 0.9902680687415703;

/// A path rough.js drew.
#[derive(Debug, Clone, PartialEq)]
pub struct SketchPath {
    pub d: String,
    pub stroke: String,
    pub stroke_width: f64,
    pub fill: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum IshikawaShape {
    /// From x, y to x, y.
    Line([f64; 4]),
    /// x, y, width and height.
    Rect([f64; 4]),
    Path(String),
    Sketch(Vec<SketchPath>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct IshikawaText {
    pub class: &'static str,
    pub anchor: &'static str,
    pub x: f64,
    /// Where the first line goes.
    pub y: f64,
    pub line_height: f64,
    pub lines: Vec<String>,
}

/// A cause, or one of its descendants.
#[derive(Debug, Clone, PartialEq)]
pub struct IshikawaBone {
    pub line: IshikawaShape,
    /// The hand-drawn look's arrowhead (the lines have markers otherwise).
    pub arrow: Option<Vec<SketchPath>>,
    /// The box around the label, which only the causes have.
    pub label_box: Option<IshikawaShape>,
    pub label: IshikawaText,
}

/// A laid-out diagram, but for its stylesheet.
#[derive(Debug, Clone, PartialEq)]
pub struct IshikawaFish {
    pub spine: IshikawaShape,
    pub spine_y: f64,
    pub head: IshikawaShape,
    pub head_label: IshikawaText,
    /// The translation of the head's label.
    pub head_label_at: (f64, f64),
    /// The causes above and below the spine, with their descendants.
    pub pairs: Vec<Vec<IshikawaBone>>,
    /// x, y, width and height.
    pub view_box: [f64; 4],
}

/// A laid-out Ishikawa diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutIshikawa {
    pub theme_vars: ThemeVariables,
    pub hand_drawn: bool,
    pub use_max_width: bool,
    /// `None` where the source has no effect.
    pub fish: Option<IshikawaFish>,
}

/// Which way a cause goes from the spine.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Up,
    Down,
}

impl Side {
    fn sign(self) -> f64 {
        match self {
            Side::Up => -1.0,
            Side::Down => 1.0,
        }
    }
}

/// How the lines of a label are placed on their `y`.
#[derive(Clone, Copy, PartialEq)]
enum Baseline {
    Alphabetic,
    Middle,
    Hanging,
}

/// What rough.js draws with.
struct Pen {
    seed: i32,
    line: String,
    fill: String,
}

impl Pen {
    fn options(&self, roughness: f64, stroke_width: f64) -> roughr::Options {
        let mut o = roughr::Generator::new().default_options();
        o.seed = self.seed;
        o.roughness = roughness;
        o.stroke = self.line.clone();
        o.stroke_width = stroke_width;
        o
    }

    /// The options of a filled box.
    fn boxed(&self) -> roughr::Options {
        let mut o = self.options(1.5, 2.0);
        o.fill = Some(self.fill.clone());
        o.fill_weight = 2.5;
        o.hachure_gap = 5.0;
        o
    }

    fn line(&self, [x1, y1, x2, y2]: [f64; 4]) -> Vec<SketchPath> {
        let o = self.options(1.5, 2.0);
        sketch(&roughr::Generator::new().line(x1, y1, x2, y2, &o), &o)
    }

    /// `drawArrowMarker`: an arrowhead at `(x, y)` pointing along `(dx, dy)`.
    fn arrow(&self, x: f64, y: f64, dx: f64, dy: f64) -> Option<Vec<SketchPath>> {
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            return None;
        }
        let (ux, uy) = (dx / len, dy / len);
        let s = 6.0;
        let (px, py) = (-uy * s, ux * s);
        let n = js_num;
        let d = format!(
            "M {} {} L {} {} L {} {} Z",
            n(x),
            n(y),
            n(x - ux * s * 2.0 + px),
            n(y - uy * s * 2.0 + py),
            n(x - ux * s * 2.0 - px),
            n(y - uy * s * 2.0 - py),
        );
        let mut o = self.options(1.0, 1.0);
        o.fill = Some(self.line.clone());
        o.fill_style = "solid".to_string();
        Some(sketch(&roughr::Generator::new().path(&d, &o), &o))
    }
}

/// The paths of a rough.js drawing.
fn sketch(drawable: &roughr::Drawable, o: &roughr::Options) -> Vec<SketchPath> {
    let mut paths = Vec::new();
    let fill = drawable.fill_path(None);
    if let Some(color) = o.fill.as_ref().filter(|_| !fill.is_empty()) {
        let solid = o.fill_style == "solid";
        let none = || roughr::Options::NONE.to_string();
        paths.push(SketchPath {
            d: fill,
            stroke: if solid { none() } else { color.clone() },
            stroke_width: if solid { 0.0 } else { o.fill_weight },
            fill: if solid { color.clone() } else { none() },
        });
    }
    paths.push(SketchPath {
        d: drawable.stroke_path(None),
        stroke: o.stroke.clone(),
        stroke_width: o.stroke_width,
        fill: roughr::Options::NONE.to_string(),
    });
    paths
}

fn sketch_box(paths: &[SketchPath]) -> BBox {
    let mut b = BBox::default();
    for (x0, y0, x1, y1) in paths.iter().filter_map(|p| path_bounds(&p.d)) {
        b.union(BBox::new(x0, y0, x1, y1));
    }
    b
}

fn shape_box(shape: &IshikawaShape) -> BBox {
    match shape {
        IshikawaShape::Line([x1, y1, x2, y2]) => {
            BBox::new(x1.min(*x2), y1.min(*y2), x1.max(*x2), y1.max(*y2))
        }
        IshikawaShape::Rect([x, y, w, h]) => BBox::new(*x, *y, x + w, y + h),
        // The head's box needs its size: see `Canvas::head`.
        IshikawaShape::Path(_) => BBox::default(),
        IshikawaShape::Sketch(paths) => sketch_box(paths),
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// JavaScript's `\s`.
fn is_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// A string's `length` in JavaScript.
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `wrapText`: `text` with its words on lines of at most `max` characters
/// (which entity escapes count towards as mermaid encodes them), where it is
/// longer than that.
fn wrap_text(text: &str, max: f64) -> String {
    if js_len(text) as f64 <= max {
        return text.to_string();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut last_len = 0;
    let mut words = text.split(is_space).peekable();
    let mut first = true;
    while let Some(word) = words.next() {
        // `split(/\s+/)` only has empty strings at the ends.
        if word.is_empty() && !first && words.peek().is_some() {
            continue;
        }
        first = false;
        let len = js_len(word);
        match lines.last_mut() {
            Some(last) if (last_len + 1 + len) as f64 <= max => {
                last.push(' ');
                last.push_str(word);
                last_len += 1 + len;
            }
            _ => {
                lines.push(word.to_string());
                last_len = len;
            }
        }
    }
    lines.join("\n")
}

/// `text.split(/<br\s*\/?>|\n/)`
fn split_lines(text: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let br = rest.strip_prefix("<br").and_then(|r| {
            let r = r.trim_start_matches(is_space);
            r.strip_prefix('/').unwrap_or(r).strip_prefix('>')
        });
        if let Some(after) = br.or_else(|| rest.strip_prefix('\n')) {
            lines.push(String::new());
            rest = after;
        } else {
            lines.last_mut().expect("a line").push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    lines
}

/// The lines as SVG lays them out: runs of blanks, which may go on from one
/// line to the next, collapse to one space, and those at either end of the
/// text go.
fn collapse(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut space = true;
    for line in lines {
        let mut shown = String::with_capacity(line.len());
        for c in line.chars() {
            let blank = matches!(c, ' ' | '\t' | '\n' | '\r');
            if !blank {
                shown.push(c);
            } else if !space {
                shown.push(' ');
            }
            space = blank;
        }
        out.push(shown);
    }
    if space {
        if let Some(last) = out.iter_mut().rev().find(|l| !l.is_empty()) {
            last.pop();
        }
    }
    out
}

/// `sideStats`: how many descendants the causes on a side have, together and
/// at most.
fn side_stats<'a>(causes: impl Iterator<Item = &'a IshikawaNode>) -> (f64, f64) {
    fn descendants(n: &IshikawaNode) -> usize {
        n.children.iter().map(|c| 1 + descendants(c)).sum()
    }
    let (total, max) = causes
        .map(descendants)
        .fold((0, 0), |(total, max), n| (total + n, std::cmp::max(max, n)));
    (total as f64, max as f64)
}

/// A descendant of a cause, and where it goes among the others.
struct Entry<'a> {
    depth: usize,
    text: &'a str,
    /// Its parent among the entries (`None` for the cause itself).
    parent: Option<usize>,
    children: usize,
}

/// `flattenTree`: the descendants of a cause in the order they are drawn,
/// and in that of their distance from the spine.
#[derive(Default)]
struct Flat<'a> {
    entries: Vec<Entry<'a>>,
    order: Vec<usize>,
}

impl<'a> Flat<'a> {
    fn walk(&mut self, nodes: &'a [IshikawaNode], parent: Option<usize>, depth: usize, side: Side) {
        let mut add = |n: &'a IshikawaNode| {
            let i = self.entries.len();
            self.entries.push(Entry {
                depth,
                text: &n.text,
                parent,
                children: n.children.len(),
            });
            // Horizontal bones come before their children, slanted ones after.
            if depth.is_multiple_of(2) {
                self.order.push(i);
            }
            self.walk(&n.children, Some(i), depth + 1, side);
            if !depth.is_multiple_of(2) {
                self.order.push(i);
            }
        };
        match side {
            Side::Up => nodes.iter().rev().for_each(&mut add),
            Side::Down => nodes.iter().for_each(&mut add),
        }
    }
}

/// A bone others are attached to.
#[derive(Clone, Copy)]
struct Parent {
    from: (f64, f64),
    to: (f64, f64),
    children: usize,
    drawn: usize,
}

struct Canvas {
    /// The font of the causes' labels.
    font: Font,
    line_height: f64,
    pen: Option<Pen>,
}

impl Canvas {
    /// `drawMultilineText`: a label centred on `y`, and its `getBBox`.
    fn text(
        &self,
        text: &str,
        (x, y): (f64, f64),
        class: &'static str,
        anchor: &'static str,
        baseline: Baseline,
    ) -> (IshikawaText, BBox) {
        let lines = split_lines(text);
        let label = IshikawaText {
            class,
            anchor,
            x,
            y: y - ((lines.len() - 1) as f64 * self.line_height) / 2.0,
            line_height: self.line_height,
            lines,
        };
        // The stylesheet gives the head a font size of its own.
        let head = class == "ishikawa-head-label";
        let font = Font {
            size: if head { 14.0 } else { self.font.size },
            ..self.font
        };
        let (ascent, descent) = font.ascent_descent();
        let shift = match baseline {
            Baseline::Alphabetic => 0.0,
            Baseline::Middle => font.x_height() / 2.0,
            Baseline::Hanging => ascent * 8.0 / 10.0,
        };
        // Its `text-anchor` overrides the attribute.
        let end = anchor == "end";
        let mut b = BBox::default();
        let mut row_y = label.y as f32;
        for (i, row) in collapse(&label.lines).iter().enumerate() {
            // Blink moves the pen for a line's first character, if any.
            if row.is_empty() {
                continue;
            }
            if i > 0 {
                row_y += self.line_height as f32;
            }
            let (l, r, advance) = font.run_box(row, head);
            let start = x as f32 - (if end { advance } else { advance / 2.0 }) as f32;
            b.union(BBox::new(
                f64::from(start + l as f32),
                f64::from(row_y - (ascent - shift) as f32),
                f64::from(start + r as f32),
                f64::from(row_y + (descent + shift) as f32),
            ));
        }
        (label, b)
    }

    fn line(&self, at: [f64; 4]) -> IshikawaShape {
        match &self.pen {
            Some(pen) => IshikawaShape::Sketch(pen.line(at)),
            None => IshikawaShape::Line(at),
        }
    }

    fn arrow(&self, x: f64, y: f64, dx: f64, dy: f64) -> Option<Vec<SketchPath>> {
        self.pen.as_ref().and_then(|p| p.arrow(x, y, dx, dy))
    }

    /// `drawHead`: the head's outline, its label, the label's translation and
    /// the box around them.
    fn head(&self, text: &str, font_size: f64) -> (IshikawaShape, IshikawaText, (f64, f64), BBox) {
        let max = (110.0 / (font_size * 0.6)).floor().max(6.0);
        let (label, tb) = self.text(
            &wrap_text(text, max),
            (0.0, 0.0),
            "ishikawa-head-label",
            "start",
            Baseline::Middle,
        );
        let (tx, ty, tw, th) = tb.rect();
        let w = f64::max(60.0, tw + 6.0);
        let h = f64::max(40.0, th * 2.0 + 40.0);
        let (top, bottom) = (js_num(-h / 2.0), js_num(h / 2.0));
        let d = format!("M 0 {top} L 0 {bottom} Q {} 0 0 {top} Z", js_num(w * 2.4));
        let at = ((w - tw) / 2.0 - tx + 3.0, -ty - th / 2.0);
        let (shape, mut b) = match &self.pen {
            Some(pen) => {
                let o = pen.boxed();
                let paths = sketch(&roughr::Generator::new().path(&d, &o), &o);
                let b = sketch_box(&paths);
                (IshikawaShape::Sketch(paths), b)
            }
            // The curve reaches half as far as its control point.
            None => (
                IshikawaShape::Path(d),
                BBox::new(0.0, -h / 2.0, w * 2.4 / 2.0, h / 2.0),
            ),
        };
        b.union(tb.offset(at.0, at.1));
        (shape, label, at, b)
    }

    /// `drawBranch`: a cause and its descendants, added to `bones`. Returns
    /// their box, and widens `left` to that of their labels.
    fn branch(
        &self,
        node: &IshikawaNode,
        start: (f64, f64),
        side: Side,
        length: f64,
        bones: &mut Vec<IshikawaBone>,
        left: &mut f64,
    ) -> BBox {
        let up = side == Side::Up;
        let direction = side.sign();
        let line_len = length * if node.children.is_empty() { 0.2 } else { 1.0 };
        let dx = -COS_A * line_len;
        let dy = SIN_A * line_len * direction;
        let end = (start.0 + dx, start.1 + dy);

        let line = self.line([start.0, start.1, end.0, end.1]);
        let mut all = shape_box(&line);
        let arrow = self.arrow(start.0, start.1, start.0 - end.0, start.1 - end.1);
        all.union(sketch_box(arrow.as_deref().unwrap_or_default()));
        let (label, tb) = self.text(
            &node.text,
            (end.0, end.1 + 11.0 * direction),
            "ishikawa-label cause",
            "middle",
            Baseline::Middle,
        );
        let (tx, ty, tw, th) = tb.rect();
        *left = left.min(tx);
        let around = [tx - 20.0, ty - 2.0, tw + 40.0, th + 4.0];
        let label_box = match &self.pen {
            Some(pen) => {
                let o = pen.boxed();
                let [x, y, w, h] = around;
                let drawable = roughr::Generator::new().rectangle(x, y, w, h, &o);
                IshikawaShape::Sketch(sketch(&drawable, &o))
            }
            None => IshikawaShape::Rect(around),
        };
        let mut group = shape_box(&label_box);
        group.union(tb);
        all.union(group);
        bones.push(IshikawaBone {
            line,
            arrow,
            label_box: Some(label_box),
            label,
        });

        let mut flat = Flat::default();
        flat.walk(&node.children, None, 2, side);
        let count = flat.entries.len();
        let mut ys = vec![0.0; count];
        for (slot, &i) in flat.order.iter().enumerate() {
            ys[i] = start.1 + dy * ((slot + 1) as f64 / (count + 1) as f64);
        }
        let mut cause = Parent {
            from: start,
            to: end,
            children: node.children.len(),
            drawn: 0,
        };
        let mut parents: Vec<Option<Parent>> = vec![None; count];
        for (i, e) in flat.entries.iter().enumerate() {
            let y = ys[i];
            let parent = match e.parent {
                Some(p) => parents[p].as_mut().unwrap_or(&mut cause),
                None => &mut cause,
            };
            let level = e.depth.is_multiple_of(2);
            let (from, to) = if level {
                // From the parent, at its own height.
                let run = parent.to.1 - parent.from.1;
                let t = if run != 0.0 {
                    (y - parent.from.1) / run
                } else {
                    0.5
                };
                let x = lerp(parent.from.0, parent.to.0, t);
                let long = if e.children > 0 {
                    BONE_BASE + e.children as f64 * BONE_PER_CHILD
                } else {
                    BONE_STUB
                };
                ((x, y), (x - long, y))
            } else {
                // From its place among the parent's children, up or down to
                // its own height.
                let k = parent.drawn;
                parent.drawn += 1;
                let t = (parent.children as f64 - k as f64) / (parent.children as f64 + 1.0);
                let x = lerp(parent.from.0, parent.to.0, t);
                let from = (x, parent.from.1);
                let run = (y - from.1) / (SIN_A * direction);
                (from, (x + -COS_A * run, y))
            };
            if e.children > 0 {
                parents[i] = Some(Parent {
                    from,
                    to,
                    children: e.children,
                    drawn: 0,
                });
            }
            let line = self.line([from.0, from.1, to.0, to.1]);
            let arrow = if level {
                self.arrow(from.0, from.1, 1.0, 0.0)
            } else {
                self.arrow(from.0, from.1, from.0 - to.0, from.1 - to.1)
            };
            let (class, baseline) = match (level, up) {
                (true, _) => ("ishikawa-label align", Baseline::Middle),
                // The stylesheet's `baseline` is not a keyword, so this one
                // has the default.
                (_, true) => ("ishikawa-label up", Baseline::Alphabetic),
                _ => ("ishikawa-label down", Baseline::Hanging),
            };
            let text = wrap_text(e.text, 15.0);
            let (label, tb) = self.text(&text, to, class, "end", baseline);
            *left = left.min(tb.rect().0);
            let mut group = shape_box(&line);
            group.union(sketch_box(arrow.as_deref().unwrap_or_default()));
            group.union(tb);
            all.union(group);
            bones.push(IshikawaBone {
                line,
                arrow,
                label_box: None,
                label,
            });
        }
        all
    }

    fn fish(&self, root: &IshikawaNode, font_size: f64, padding: f64) -> IshikawaFish {
        let (head, head_label, head_label_at, head_box) = self.head(&root.text, font_size);
        let causes = &root.children;
        let side = |odd: usize| causes.iter().skip(odd).step_by(2);
        let (upper_total, upper_max) = side_stats(side(0));
        let (lower_total, lower_max) = side_stats(side(1));
        let total = upper_total + lower_total;
        // The causes with more descendants get longer bones.
        let length = |own: f64, max: f64| {
            let share = if total > 0.0 {
                let pool = SPINE_BASE_LENGTH * 2.0;
                f64::max(SPINE_BASE_LENGTH * 0.3, pool * (own / total))
            } else {
                SPINE_BASE_LENGTH
            };
            share.max(max * (font_size * 2.0))
        };
        let upper = length(upper_total, upper_max);
        let lower = length(lower_total, lower_max);
        let spine_y = upper.max(SPINE_BASE_LENGTH);

        let mut x = if causes.is_empty() { 0.0 } else { -20.0 };
        let mut pairs = Vec::new();
        let mut boxes = Vec::new();
        for pair in causes.chunks(2) {
            let mut bones = Vec::new();
            let mut left = f64::INFINITY;
            let mut b = BBox::default();
            for (cause, (side, len)) in pair.iter().zip([(Side::Up, upper), (Side::Down, lower)]) {
                b.union(self.branch(cause, (x, spine_y), side, len, &mut bones, &mut left));
            }
            x = left;
            pairs.push(bones);
            boxes.push(b);
        }

        let spine = self.line([x, spine_y, 0.0, spine_y]);
        let spine_box = shape_box(&spine);
        let mut all = BBox::default();
        // The hand-drawn spine comes last.
        if self.pen.is_none() {
            all.union(spine_box);
        }
        all.union(head_box.offset(0.0, spine_y));
        for b in boxes {
            all.union(b);
        }
        all.union(spine_box);
        let (bx, by, bw, bh) = all.rect();
        IshikawaFish {
            spine,
            spine_y,
            head,
            head_label,
            head_label_at,
            pairs,
            view_box: [
                bx - padding,
                by - padding,
                bw + padding * 2.0,
                bh + padding * 2.0,
            ],
        }
    }
}

/// Lay out an Ishikawa diagram.
pub fn layout(d: &IshikawaDiagram) -> LaidOutIshikawa {
    let theme_vars = ThemeVariables::new(d.theme, d.theme_explicit, &d.theme_variables);
    let hand_drawn = d.look == Look::HandDrawn;
    let canvas = Canvas {
        font: theme_vars.font(),
        line_height: d.font_size * 1.05,
        pen: hand_drawn.then(|| Pen {
            seed: d.hand_drawn_seed,
            line: theme_vars.get("lineColor").to_string(),
            fill: theme_vars.get("mainBkg").to_string(),
        }),
    };
    let fish = d
        .root
        .as_ref()
        .map(|root| canvas.fish(root, d.font_size, d.diagram_padding));
    LaidOutIshikawa {
        theme_vars,
        hand_drawn,
        use_max_width: d.use_max_width,
        fish,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_by_characters() {
        assert_eq!(wrap_text("Out of  focus", 15.0), "Out of  focus");
        assert_eq!(
            wrap_text("Shutter speed  too slow", 15.0),
            "Shutter speed\ntoo slow"
        );
        assert_eq!(
            wrap_text("Supercalifragilistic is it", 6.0),
            "Supercalifragilistic\nis it"
        );
    }

    #[test]
    fn splits_at_breaks() {
        assert_eq!(split_lines("a<br>b<br />c\nd<b>"), ["a", "b", "c", "d<b>"]);
        assert_eq!(split_lines(""), [""]);
    }

    #[test]
    fn collapses_blanks_across_lines() {
        let lines = [" a  b ", " c", " "].map(String::from);
        assert_eq!(collapse(&lines), ["a b ", "c", ""]);
    }
}
