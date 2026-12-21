//! C4 layout: a port of mermaid 11.15's `c4Renderer.js`.
//!
//! There is no graph layout: elements fill rows inside their boundary, left
//! to right (four to a row unless `UpdateLayoutConfig` says otherwise, and
//! never past the boundary's share of the screen width), and boundaries
//! sit side by side two to a row, each wrapped around what it holds.
//! Relationships are straight lines (the first) or quadratic curves (the
//! rest) between the points where the line joining two elements' centres
//! leaves each of them.
//!
//! Text is measured as mermaid's `calculateTextDimensions` measures it, in
//! the font the configuration names (Open Sans, which the oracle's image
//! installs), and wrapped as its `wrapLabel` wraps it.

use crate::ir::{C4Boundary, C4Config, C4Diagram, C4Font, C4Shape, Theme};
use crate::text;

/// `screen.availWidth` in the oracle's headless Chromium: the width the
/// outermost boundaries share.
pub const SCREEN_WIDTH: f64 = 800.0;

/// A label, as `calcC4ShapeTextWH` leaves it.
#[derive(Debug, Clone, PartialEq)]
pub struct C4Text {
    /// The text, with `<br/>`s where it wrapped.
    pub text: String,
    pub width: f64,
    pub height: f64,
    /// Its offset from the top of its element (`NaN` when never placed).
    pub y: f64,
}

/// A drawn element.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedC4Shape {
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fill: String,
    pub stroke: String,
    pub font_color: String,
    /// The `«kind»` width, and its offset from the top.
    pub type_width: f64,
    pub type_y: f64,
    /// The person image's offset from the top (people only).
    pub image_y: f64,
    pub label: C4Text,
    /// The technology or `$type` line, bracketed.
    pub techn: Option<C4Text>,
    pub descr: Option<C4Text>,
}

/// A drawn boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedC4Boundary {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fill: String,
    pub stroke: String,
    /// Deployment nodes are drawn solid, other boundaries dashed.
    pub node: bool,
    pub label: C4Text,
    pub type_: Option<C4Text>,
    pub descr: Option<C4Text>,
}

/// What is drawn, in drawing order: each element as it is placed, and
/// each boundary once everything inside it is.
#[derive(Debug, Clone, PartialEq)]
pub enum C4Item {
    Shape(PlacedC4Shape),
    Boundary(PlacedC4Boundary),
}

/// A drawn relationship.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedC4Rel {
    pub kind: String,
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub label: C4Text,
    pub techn: Option<C4Text>,
    pub text_color: String,
    pub line_color: String,
    pub offset_x: f64,
    pub offset_y: f64,
}

/// A laid-out C4 diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutC4 {
    pub theme: Theme,
    pub title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: C4Config,
    pub items: Vec<C4Item>,
    pub rels: Vec<PlacedC4Rel>,
    /// The drawing's box: its left and top edges, and the SVG's size.
    pub start_x: f64,
    pub start_y: f64,
    pub stop_x: f64,
    pub width: f64,
    pub height: f64,
}

/// `<br>` in its spellings (`lineBreakRegex`, `/<br\s*\/?>/gi`): the
/// length of the one `s` starts with.
fn line_break(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 3 || !b[0..3].eq_ignore_ascii_case(b"<br") {
        return None;
    }
    let mut i = 3;
    while i < b.len() && (b[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    if b.get(i) == Some(&b'/') {
        i += 1;
    }
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

/// `text.split(common.lineBreakRegex)`.
pub fn split_breaks(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < text.len() {
        if let Some(n) = line_break(&text[i..]) {
            out.push(&text[start..i]);
            i += n;
            start = i;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(&text[start..]);
    out
}

/// A font as `calculateTextDimensions` is handed it.
#[derive(Debug, Clone)]
struct Font {
    family: String,
    size: f64,
    weight: String,
}

impl Font {
    fn of(f: &C4Font) -> Font {
        Font {
            family: f.family.clone(),
            size: f.size,
            weight: f.weight.clone(),
        }
    }

    fn sized(mut self, delta: f64) -> Font {
        self.size += delta;
        self
    }

    fn bold(mut self) -> Font {
        self.weight = "bold".into();
        self
    }

    /// `calculateTextDimensions`' defaults, for a font the configuration
    /// lacks.
    fn fallback() -> Font {
        Font {
            family: "Arial".into(),
            size: 12.0,
            weight: "400".into(),
        }
    }

    fn is_bold(&self) -> bool {
        match self.weight.trim() {
            "bold" | "bolder" => true,
            w => w.parse::<f64>().is_ok_and(|n| n >= 600.0),
        }
    }

    /// Whether the family resolves to Open Sans (else DejaVu Sans, which
    /// the oracle's image falls back to for everything else).
    fn open_sans(&self) -> bool {
        let first = self.family.split(',').next().unwrap_or("").trim();
        first
            .trim_matches(|c| c == '"' || c == '\'')
            .eq_ignore_ascii_case("open sans")
    }

    /// One line's `getBBox()` width and height.
    fn line_box(&self, line: &str) -> (f64, f64) {
        // SVG text drops leading and trailing white space and collapses runs.
        let shown = line.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        if self.open_sans() {
            (
                text::open_sans_width(&shown, self.size, self.is_bold()),
                text::open_sans_row_height(self.size, self.is_bold()),
            )
        } else {
            let (ascent, descent) = text::ascent_descent(self.size);
            (
                text::measure_width_hinted(&shown, self.size),
                ascent + descent,
            )
        }
    }

    /// `calculateTextDimensions(text, font)`: the widest line and the sum
    /// of the line heights, each rounded.
    fn dims(&self, text: &str) -> (f64, f64) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let (mut w, mut h) = (0.0_f64, 0.0);
        for line in split_breaks(text) {
            let (lw, lh) = self.line_box(line);
            w = w.max(lw).round();
            h += lh.round();
        }
        (w, h)
    }

    fn width(&self, text: &str) -> f64 {
        self.dims(text).0
    }

    fn height(&self, text: &str) -> f64 {
        self.dims(text).1
    }
}

/// `breakString`: a word too wide for `max` cut into hyphenated pieces.
fn break_string(word: &str, max: f64, font: &Font) -> (Vec<String>, String) {
    let chars: Vec<char> = word.chars().collect();
    let mut lines = Vec::new();
    let mut current = String::new();
    for (i, c) in chars.iter().enumerate() {
        let next = format!("{current}{c}");
        if font.width(&next) >= max {
            lines.push(if i + 1 == chars.len() {
                next
            } else {
                format!("{next}-")
            });
            current.clear();
        } else {
            current = next;
        }
    }
    (lines, current)
}

/// `wrapLabel`: the words of `label` packed into lines under `max`,
/// joined with `<br/>`.
fn wrap_label(label: &str, max: f64, font: &Font) -> String {
    if label.is_empty() || split_breaks(label).len() > 1 {
        return label.to_string();
    }
    let words: Vec<&str> = label.split(' ').filter(|w| !w.is_empty()).collect();
    let mut completed: Vec<String> = Vec::new();
    let mut next = String::new();
    for (i, word) in words.iter().enumerate() {
        let word_length = font.width(&format!("{word} "));
        let next_length = font.width(&next);
        if word_length > max {
            let (pieces, remaining) = break_string(word, max, font);
            completed.push(std::mem::take(&mut next));
            completed.extend(pieces);
            next = remaining;
        } else if next_length + word_length >= max {
            completed.push(std::mem::replace(&mut next, word.to_string()));
        } else if next.is_empty() {
            next = word.to_string();
        } else {
            next = format!("{next} {word}");
        }
        if i + 1 == words.len() {
            completed.push(next.clone());
        }
    }
    completed.retain(|l| !l.is_empty());
    completed.join("<br/>")
}

/// `calcC4ShapeTextWH`: a label's size, wrapped at `limit` when `wrap`.
fn measure(text: &str, wrap: bool, font: &Font, limit: f64) -> C4Text {
    if wrap {
        let text = wrap_label(text, limit, font);
        let height = font.height(&text);
        C4Text {
            text,
            width: limit,
            height,
            y: f64::NAN,
        }
    } else {
        let (mut width, mut height) = (0.0_f64, 0.0);
        for line in split_breaks(text) {
            width = width.max(font.width(line));
            height += font.height(line);
        }
        C4Text {
            text: text.to_string(),
            width,
            height,
            y: f64::NAN,
        }
    }
}

/// The non-empty text of an optional field.
fn present(t: &Option<String>) -> Option<&str> {
    t.as_deref().filter(|t| !t.is_empty())
}

/// A colour set on an element, if it is set to something.
fn colour(c: &Option<String>) -> Option<&str> {
    c.as_deref().filter(|c| !c.is_empty())
}

/// The `Bounds` of a row-filling region.
#[derive(Debug, Clone, Default)]
struct Bounds {
    start_x: f64,
    stop_x: f64,
    start_y: f64,
    stop_y: f64,
    width_limit: f64,
    next_start_x: f64,
    next_stop_x: f64,
    next_start_y: f64,
    next_stop_y: f64,
    cnt: f64,
}

impl Bounds {
    fn set_data(&mut self, sx: f64, ex: f64, sy: f64, ey: f64) {
        (self.start_x, self.stop_x, self.start_y, self.stop_y) = (sx, ex, sy, ey);
        (
            self.next_start_x,
            self.next_stop_x,
            self.next_start_y,
            self.next_stop_y,
        ) = (sx, ex, sy, ey);
    }

    /// Place a `width` by `height` element after the last, starting a new
    /// row when it would pass the width limit or the row is full.
    fn insert(
        &mut self,
        width: f64,
        height: f64,
        margin: f64,
        in_row: f64,
        next_line_padding: f64,
    ) -> (f64, f64) {
        self.cnt += 1.0;
        let mut sx = if self.next_start_x == self.next_stop_x {
            self.next_stop_x + margin
        } else {
            self.next_stop_x + margin * 2.0
        };
        let mut ex = sx + width;
        let mut sy = self.next_start_y + margin * 2.0;
        let mut ey = sy + height;
        if sx >= self.width_limit || ex >= self.width_limit || self.cnt > in_row {
            sx = self.next_start_x + margin + next_line_padding;
            sy = self.next_stop_y + margin * 2.0;
            ex = sx + width;
            self.next_stop_x = ex;
            self.next_start_y = self.next_stop_y;
            ey = sy + height;
            self.next_stop_y = ey;
            self.cnt = 1.0;
        }
        self.start_x = self.start_x.min(sx);
        self.start_y = self.start_y.min(sy);
        self.stop_x = self.stop_x.max(ex);
        self.stop_y = self.stop_y.max(ey);
        self.next_start_x = self.next_start_x.min(sx);
        self.next_start_y = self.next_start_y.min(sy);
        self.next_stop_x = self.next_stop_x.max(ex);
        self.next_stop_y = self.next_stop_y.max(ey);
        (sx, sy)
    }
}

/// `Math.max` with JavaScript's `NaN` handling.
trait JsMax {
    fn js_max(self, o: f64) -> f64;
}

impl JsMax for f64 {
    fn js_max(self, o: f64) -> f64 {
        if self.is_nan() || o.is_nan() {
            f64::NAN
        } else {
            self.max(o)
        }
    }
}

struct Layout<'a> {
    d: &'a C4Diagram,
    conf: &'a C4Config,
    items: Vec<C4Item>,
    /// Where each element was drawn, by alias.
    placed: Vec<(String, (f64, f64, f64, f64))>,
    global_max_x: f64,
    global_max_y: f64,
}

impl Layout<'_> {
    fn font(&self, name: &str) -> Font {
        self.conf
            .fonts
            .get(name)
            .map(Font::of)
            .unwrap_or_else(Font::fallback)
    }

    /// `drawC4ShapeArray`.
    fn draw_shapes(&mut self, bounds: &mut Bounds, shapes: &[&C4Shape]) {
        let conf = self.conf;
        for shape in shapes {
            let kind = shape.type_c4_shape.as_str();
            let type_font = self.font(kind).sized(-2.0);
            let type_width = type_font.width(&format!("«{kind}»"));
            let type_height = type_font.size + 2.0;
            let type_y = conf.c4_shape_padding;
            let mut y = type_y + type_height - 4.0;

            let mut image_y = 0.0;
            if matches!(kind, "person" | "external_person") {
                image_y = y;
                y = image_y + 48.0;
            }
            if shape.sprite {
                image_y = y;
                y = image_y + 48.0;
            }

            let wrap = shape.wrap && conf.wrap;
            let limit = conf.width - conf.c4_shape_padding * 2.0;
            let mut label = measure(
                &shape.label,
                wrap,
                &self.font(kind).sized(2.0).bold(),
                limit,
            );
            label.y = y + 8.0;
            y = label.y + label.height;

            let mut techn = None;
            if let Some(t) = present(&shape.type_) {
                let mut m = measure(&format!("[{t}]"), wrap, &self.font(kind), limit);
                m.y = y + 5.0;
                y = m.y + m.height;
                techn = Some(m);
            } else if let Some(t) = present(&shape.techn) {
                // mermaid looks the technology's font up by its text, finds
                // none, and so measures it in `calculateTextDimensions`'
                // default font.
                let mut m = measure(&format!("[{t}]"), wrap, &Font::fallback(), limit);
                m.y = y + 5.0;
                y = m.y + m.height;
                techn = Some(m);
            }
            // Drawn is the technology if there is one, else the type: with
            // both, the technology, which was never placed.
            if present(&shape.type_).is_some() {
                if let Some(t) = present(&shape.techn) {
                    techn = Some(C4Text {
                        text: t.to_string(),
                        width: 0.0,
                        height: 0.0,
                        y: f64::NAN,
                    });
                }
            }

            let mut rect_height = y;
            let mut rect_width = label.width;
            let mut descr = None;
            if let Some(t) = present(&shape.descr) {
                let mut m = measure(t, wrap, &self.font(kind), limit);
                m.y = y + 20.0;
                y = m.y + m.height;
                rect_width = label.width.max(m.width);
                rect_height = y - split_breaks(&m.text).len() as f64 * 5.0;
                descr = Some(m);
            }
            rect_width += conf.c4_shape_padding;
            let width = conf.width.max(rect_width);
            let height = conf.height.max(rect_height);
            let (x, sy) = bounds.insert(
                width,
                height,
                conf.c4_shape_margin,
                self.d.shape_in_row,
                conf.next_line_padding_x,
            );
            let (fill, stroke) = conf.colors.get(kind).cloned().unwrap_or_default();
            self.placed
                .push((shape.alias.clone(), (x, sy, width, height)));
            self.items.push(C4Item::Shape(PlacedC4Shape {
                kind: kind.to_string(),
                x,
                y: sy,
                width,
                height,
                fill: colour(&shape.bg_color).map_or(fill, str::to_string),
                stroke: colour(&shape.border_color).map_or(stroke, str::to_string),
                font_color: colour(&shape.font_color).unwrap_or("#FFFFFF").to_string(),
                type_width,
                type_y,
                image_y,
                label,
                techn,
                descr,
            }));
        }
        bounds.stop_x += conf.c4_shape_margin;
        bounds.stop_y += conf.c4_shape_margin;
    }

    /// `drawInsideBoundary`.
    fn draw_inside(&mut self, parent: &mut Bounds, boundaries: &[&C4Boundary]) {
        let conf = self.conf;
        let in_row = self.d.boundary_in_row;
        let mut current = Bounds {
            width_limit: parent.width_limit / in_row.min(boundaries.len() as f64),
            ..Bounds::default()
        };
        for (i, b) in boundaries.iter().enumerate() {
            let mut y = 0.0;
            if b.sprite {
                y = 48.0;
            }
            let wrap = b.wrap && conf.wrap;
            let font = self.font("boundary");
            let mut label = measure(
                &b.label,
                wrap,
                &font.clone().sized(2.0).bold(),
                current.width_limit,
            );
            label.y = y + 8.0;
            y = label.y + label.height;
            let mut type_ = None;
            if let Some(t) = present(&b.type_) {
                let mut m = measure(&format!("[{t}]"), wrap, &font, current.width_limit);
                m.y = y + 5.0;
                y = m.y + m.height;
                type_ = Some(m);
            }
            let mut descr = None;
            if let Some(t) = present(&b.descr) {
                let mut m = measure(t, wrap, &font.clone().sized(-2.0), current.width_limit);
                m.y = y + 20.0;
                y = m.y + m.height;
                descr = Some(m);
            }

            if i == 0 || (i as f64) % in_row == 0.0 {
                let x = parent.start_x + conf.diagram_margin_x;
                let top = parent.stop_y + conf.diagram_margin_y + y;
                current.set_data(x, x, top, top);
            } else {
                let x = if current.stop_x != current.start_x {
                    current.stop_x + conf.diagram_margin_x
                } else {
                    current.start_x
                };
                let top = current.start_y;
                current.set_data(x, x, top, top);
            }
            let shapes: Vec<&C4Shape> = self
                .d
                .shapes
                .iter()
                .filter(|s| s.parent_boundary == b.alias)
                .collect();
            // The row count carries on from the boundary before: mermaid
            // never resets it.
            if !shapes.is_empty() {
                self.draw_shapes(&mut current, &shapes);
            }
            let children: Vec<&C4Boundary> = self
                .d
                .boundaries
                .iter()
                .filter(|c| c.parent_boundary == b.alias)
                .collect();
            if !children.is_empty() {
                self.draw_inside(&mut current, &children);
            }
            if b.alias != "global" {
                let (fill, stroke) = (
                    colour(&b.bg_color).unwrap_or("none"),
                    colour(&b.border_color).unwrap_or("#444444"),
                );
                self.items.push(C4Item::Boundary(PlacedC4Boundary {
                    x: current.start_x,
                    y: current.start_y,
                    width: current.stop_x - current.start_x,
                    height: current.stop_y - current.start_y,
                    fill: fill.to_string(),
                    stroke: stroke.to_string(),
                    node: b.node_type.is_some(),
                    label,
                    type_,
                    descr,
                }));
            }
            parent.stop_y = (current.stop_y + conf.c4_shape_margin).js_max(parent.stop_y);
            parent.stop_x = (current.stop_x + conf.c4_shape_margin).js_max(parent.stop_x);
            self.global_max_x = self.global_max_x.js_max(parent.stop_x);
            self.global_max_y = self.global_max_y.js_max(parent.stop_y);
        }
    }
}

/// `getIntersectPoint`: where the line from `node`'s centre towards `to`
/// leaves it. `None` when `to` is `node`'s own corner (mermaid's `null`).
fn intersect(node: (f64, f64, f64, f64), to: (f64, f64)) -> Option<(f64, f64)> {
    let (x1, y1, w, h) = node;
    let (x2, y2) = to;
    let cx = x1 + w / 2.0;
    let cy = y1 + h / 2.0;
    let dx = (x1 - x2).abs();
    let dy = (y1 - y2).abs();
    let tan = dy / dx;
    let node_tan = h / w;
    let mut p = None;
    if y1 == y2 && x1 < x2 {
        p = Some((x1 + w, cy));
    } else if y1 == y2 && x1 > x2 {
        p = Some((x1, cy));
    } else if x1 == x2 && y1 < y2 {
        p = Some((cx, y1 + h));
    } else if x1 == x2 && y1 > y2 {
        p = Some((cx, y1));
    }
    if x1 > x2 && y1 < y2 {
        p = Some(if node_tan >= tan {
            (x1, cy + (tan * w) / 2.0)
        } else {
            (cx - ((dx / dy) * h) / 2.0, y1 + h)
        });
    } else if x1 < x2 && y1 < y2 {
        p = Some(if node_tan >= tan {
            (x1 + w, cy + (tan * w) / 2.0)
        } else {
            (cx + ((dx / dy) * h) / 2.0, y1 + h)
        });
    } else if x1 < x2 && y1 > y2 {
        p = Some(if node_tan >= tan {
            (x1 + w, cy - (tan * w) / 2.0)
        } else {
            (cx + ((h / 2.0) * dx) / dy, y1)
        });
    } else if x1 > x2 && y1 > y2 {
        p = Some(if node_tan >= tan {
            (x1, cy - (w / 2.0) * tan)
        } else {
            (cx - ((h / 2.0) * dx) / dy, y1)
        });
    }
    p
}

/// Lay a C4 diagram out.
pub fn layout(d: &C4Diagram) -> crate::Result<LaidOutC4> {
    let conf = &d.config;
    let mut l = Layout {
        d,
        conf,
        items: Vec::new(),
        placed: Vec::new(),
        global_max_x: conf.diagram_margin_x,
        global_max_y: conf.diagram_margin_y,
    };
    let mut screen = Bounds::default();
    screen.set_data(
        conf.diagram_margin_x,
        conf.diagram_margin_x,
        conf.diagram_margin_y,
        conf.diagram_margin_y,
    );
    screen.width_limit = SCREEN_WIDTH;
    let roots: Vec<&C4Boundary> = d
        .boundaries
        .iter()
        .filter(|b| b.parent_boundary.is_empty())
        .collect();
    l.draw_inside(&mut screen, &roots);

    let message = l.font("message");
    let mut rels = Vec::new();
    for (i, r) in d.rels.iter().enumerate() {
        let wrap = r.wrap && conf.wrap;
        let text = if d.c4_type == "C4Dynamic" {
            format!("{}: {}", i + 1, r.label)
        } else {
            r.label.clone()
        };
        let label = measure(&text, wrap, &message, message.width(&text));
        let techn = present(&r.techn).map(|t| measure(t, wrap, &message, message.width(t)));
        let find = |alias: &str| {
            l.placed
                .iter()
                .find(|(a, _)| a == alias)
                .map(|(_, b)| *b)
                .ok_or_else(|| crate::Error::Parse(format!("C4: no element `{alias}` to relate")))
        };
        let from = find(&r.from)?;
        let to = find(&r.to)?;
        let centre = |n: (f64, f64, f64, f64)| (n.0 + n.2 / 2.0, n.1 + n.3 / 2.0);
        let (Some(start), Some(end)) = (intersect(from, centre(to)), intersect(to, centre(from)))
        else {
            return Err(crate::Error::Parse(format!(
                "C4: `{}` and `{}` are drawn in the same place",
                r.from, r.to
            )));
        };
        let offset = |o: Option<f64>| o.filter(|v| *v != 0.0 && !v.is_nan()).unwrap_or(0.0);
        rels.push(PlacedC4Rel {
            kind: r.type_.clone(),
            start,
            end,
            label,
            techn,
            text_color: colour(&r.text_color).unwrap_or("#444444").to_string(),
            line_color: colour(&r.line_color).unwrap_or("#444444").to_string(),
            offset_x: offset(r.offset_x),
            offset_y: offset(r.offset_y),
        });
    }

    let (start_x, start_y) = (screen.start_x, screen.start_y);
    let (stop_x, stop_y) = (l.global_max_x, l.global_max_y);
    Ok(LaidOutC4 {
        theme: d.theme,
        title: d.title.clone().filter(|t| !t.is_empty()),
        acc_descr: d.acc_descr.clone(),
        config: conf.clone(),
        items: l.items,
        rels,
        start_x,
        start_y,
        stop_x,
        width: stop_x - start_x + 2.0 * conf.diagram_margin_x,
        height: stop_y - start_y + 2.0 * conf.diagram_margin_y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_breaks() {
        assert_eq!(split_breaks("a<br/>b<BR >c<br>"), ["a", "b", "c", ""]);
        assert_eq!(split_breaks("a<b"), ["a<b"]);
    }

    #[test]
    fn wraps_and_hyphenates() {
        let f = Font::fallback();
        assert_eq!(wrap_label("one two three", 1000.0, &f), "one two three");
        let w = wrap_label("one two three", 40.0, &f);
        assert!(w.contains("<br/>"), "{w}");
        let h = wrap_label("abcdefghijklmnop", 40.0, &f);
        assert!(h.contains("-<br/>"), "{h}");
    }

    #[test]
    fn intersects_box_edges() {
        let node = (0.0, 0.0, 100.0, 50.0);
        assert_eq!(intersect(node, (200.0, 0.0)), Some((100.0, 25.0)));
        assert_eq!(intersect(node, (0.0, 200.0)), Some((50.0, 50.0)));
        // mermaid compares the box's corner, not its centre, with the target.
        assert_eq!(intersect(node, (50.0, 200.0)), Some((56.25, 50.0)));
        assert_eq!(intersect(node, (0.0, 0.0)), None);
    }
}
