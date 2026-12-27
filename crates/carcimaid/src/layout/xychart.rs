//! xychart layout.
//!
//! A port of mermaid's xychart `chartBuilder` (the orchestrator, the title,
//! axis and plot components) and of the data labels its renderer adds to
//! bars. mermaid places everything itself — no layout engine — measuring the
//! title, axis titles and tick labels in the browser to size the axes. The
//! result is the list of "drawable elements" mermaid hands its renderer: each
//! names its group path (`plot` › `bar-plot-0`, `left-axis` › `ticks`, …) and
//! carries rects, texts or paths. [`crate::render::xychart`] serialises it.
//!
//! The scales are ports of d3's `scaleLinear` (with its `ticks()`) and
//! `scaleBand`, and line plots use d3's `line()` path formatting (coordinates
//! rounded to three decimals).

use crate::ir::{Theme, XyAxisConfig, XyAxisData, XyChart, XyChartConfig, XyX};
use crate::text::{ascent_descent, measure_width};

/// `BAR_WIDTH_TO_TICK_WIDTH_RATIO`
const BAR_WIDTH_TO_TICK_WIDTH_RATIO: f64 = 0.7;
/// `MAX_OUTER_PADDING_PERCENT_FOR_WRT_LABEL`
const MAX_OUTER_PADDING_PERCENT_FOR_WRT_LABEL: f64 = 0.2;
/// The width the mermaid CLI's page gives the diagram: its 800px viewport
/// less the body's 8px margins. The root `<svg>` is `width: 100%` with a
/// `max-width` of the chart width, so a wider chart is drawn scaled down —
/// and mermaid measures text in screen pixels, at the scaled size.
pub(crate) const PAGE_WIDTH: f64 = 784.0;

/// A laid-out xychart.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutXyChart {
    pub theme: Theme,
    pub width: f64,
    pub height: f64,
    pub background: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// The drawable elements, in mermaid's order.
    pub shapes: Vec<Drawable>,
}

/// One of mermaid's `DrawableElem`s: elements under a group path.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawable {
    /// The group classes, outermost first.
    pub groups: Vec<String>,
    pub kind: DrawableKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawableKind {
    /// Bars, and the data labels drawn after them.
    Rects(Vec<RectElem>, Vec<DataLabel>),
    Texts(Vec<TextElem>),
    Paths(Vec<PathElem>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RectElem {
    pub x: f64,
    /// `None` where d3 leaves the attribute out: a vertical bar whose value
    /// is missing scales to `undefined`.
    pub y: Option<f64>,
    pub width: f64,
    pub height: f64,
    pub fill: String,
    pub stroke: String,
    pub stroke_width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextElem {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub fill: String,
    /// The `font-size` attribute as mermaid writes it.
    pub font_size: f64,
    pub rotation: f64,
    /// `dominant-baseline`.
    pub baseline: &'static str,
    /// `text-anchor`.
    pub anchor: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathElem {
    pub d: String,
    pub stroke: String,
    pub stroke_width: f64,
}

/// A bar's value label (`showDataLabel`).
#[derive(Debug, Clone, PartialEq)]
pub struct DataLabel {
    pub x: f64,
    pub y: f64,
    pub anchor: &'static str,
    pub baseline: &'static str,
    pub fill: String,
    /// The `font-size` attribute (`<n>px`).
    pub font_size: String,
    pub text: String,
}

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

/// The theme's `xyChart` variables, with `themeVariables.xyChart` overrides.
struct ThemeConfig {
    background: String,
    title: String,
    data_label: String,
    x_title: String,
    x_label: String,
    x_tick: String,
    x_line: String,
    y_title: String,
    y_label: String,
    y_tick: String,
    y_line: String,
    palette: Vec<String>,
}

fn theme_config(theme: Theme, overrides: &[(String, String)]) -> ThemeConfig {
    let (background, text, palette) = match theme {
        Theme::Default => (
            "white",
            "#131300",
            "#ECECFF,#8493A6,#FFC3A0,#DCDDE1,#B8E994,#D1A36F,#C3CDE6,#FFB6C1,#496078,#F8F3E3",
        ),
        Theme::Base => (
            "#f4f4f4",
            "#333",
            "#FFF4DD,#FFD8B1,#FFA07A,#ECEFF1,#D6DBDF,#C3E0A8,#FFB6A4,#FFD74D,#738FA7,#FFFFF0",
        ),
        Theme::Forest => (
            "white",
            "#321b67",
            "#CDE498,#FF6B6B,#A0D2DB,#D7BDE2,#F0F0F0,#FFC3A0,#7FD8BE,#FF9A8B,#FAF3E0,#FFF176",
        ),
        Theme::Dark => (
            "#333",
            "#e0dfdf",
            "#3498db,#2ecc71,#e74c3c,#f1c40f,#bdc3c7,#ffffff,#34495e,#9b59b6,#1abc9c,#e67e22",
        ),
        Theme::Neutral => (
            "#ffffff",
            "#111111",
            "#EEE,#6BB8E4,#8ACB88,#C7ACD6,#E8DCC2,#FFB2A8,#FFF380,#7E8D91,#FFD8B1,#FAF3E0",
        ),
    };
    let get = |key: &str, default: &str| {
        overrides
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map_or_else(|| default.to_string(), |(_, v)| v.clone())
    };
    ThemeConfig {
        background: get("backgroundColor", background),
        title: get("titleColor", text),
        data_label: get("dataLabelColor", text),
        x_title: get("xAxisTitleColor", text),
        x_label: get("xAxisLabelColor", text),
        x_tick: get("xAxisTickColor", text),
        x_line: get("xAxisLineColor", text),
        y_title: get("yAxisTitleColor", text),
        y_label: get("yAxisLabelColor", text),
        y_tick: get("yAxisTickColor", text),
        y_line: get("yAxisLineColor", text),
        palette: get("plotColorPalette", palette)
            .split(',')
            .map(|c| c.trim().to_string())
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Text measurement
// ---------------------------------------------------------------------------

/// `TextDimensionCalculatorWithFont.getMaxDimension`: the largest width and
/// height of `texts` at `font_size`, as `getBoundingClientRect` reports them
/// (in screen pixels, at the page's `scale`).
fn max_dimension(texts: &[String], font_size: f64, scale: f64) -> (f64, f64) {
    let size = font_size * scale;
    let (mut w, mut h) = (0.0_f64, 0.0_f64);
    for t in texts {
        if t.is_empty() {
            continue;
        }
        let (asc, desc) = ascent_descent(size);
        w = w.max(measure_width(&decode_measured(t), size));
        h = h.max(asc + desc);
    }
    (w, h)
}

/// `createText`'s `decodeHTMLEntities`, applied to text before it is measured
/// (not to the text drawn): one pass over `&amp;`, `&lt;` and `&gt;` only.
fn decode_measured(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let (ch, n) = if rest.starts_with("&amp;") {
            ('&', 5)
        } else if rest.starts_with("&lt;") {
            ('<', 4)
        } else if rest.starts_with("&gt;") {
            ('>', 4)
        } else {
            ('&', 1)
        };
        out.push(ch);
        rest = &rest[n..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// d3 scales
// ---------------------------------------------------------------------------

/// JavaScript's `Math.round`.
pub(crate) fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// d3-array's `tickSpec`.
pub(crate) fn tick_spec(start: f64, stop: f64, count: f64) -> (f64, f64, f64) {
    let e10 = 50f64.sqrt();
    let e5 = 10f64.sqrt();
    let e2 = 2f64.sqrt();
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= e10 {
        10.0
    } else if error >= e5 {
        5.0
    } else if error >= e2 {
        2.0
    } else {
        1.0
    };
    let (mut i1, mut i2, inc);
    if power < 0.0 {
        let mut k = 10f64.powf(-power) / factor;
        i1 = js_round(start * k);
        i2 = js_round(stop * k);
        if i1 / k < start {
            i1 += 1.0;
        }
        if i2 / k > stop {
            i2 -= 1.0;
        }
        k = -k;
        inc = k;
    } else {
        let k = 10f64.powf(power) * factor;
        i1 = js_round(start / k);
        i2 = js_round(stop / k);
        if i1 * k < start {
            i1 += 1.0;
        }
        if i2 * k > stop {
            i2 -= 1.0;
        }
        inc = k;
    }
    if i2 < i1 && (0.5..2.0).contains(&count) {
        return tick_spec(start, stop, count * 2.0);
    }
    (i1, i2, inc)
}

/// d3-array's `ticks(start, stop, count)`.
fn d3_ticks(start: f64, stop: f64, count: f64) -> Vec<f64> {
    if count.is_nan() || count <= 0.0 {
        return Vec::new();
    }
    if start == stop {
        return vec![start];
    }
    let reverse = stop < start;
    let (i1, i2, inc) = if reverse {
        tick_spec(stop, start, count)
    } else {
        tick_spec(start, stop, count)
    };
    if i2.is_nan() || i1.is_nan() || i2 < i1 {
        return Vec::new();
    }
    let n = (i2 - i1 + 1.0) as usize;
    (0..n)
        .map(|i| {
            let i = i as f64;
            match (reverse, inc < 0.0) {
                (true, true) => (i2 - i) / -inc,
                (true, false) => (i2 - i) * inc,
                (false, true) => (i1 + i) / -inc,
                (false, false) => (i1 + i) * inc,
            }
        })
        .collect()
}

/// d3's `scaleLinear` over two-element domain and range.
fn linear_scale(domain: (f64, f64), range: (f64, f64), x: f64) -> f64 {
    let (d0, d1) = domain;
    let (r0, r1) = range;
    // bimap: a descending domain normalises from its low end and swaps the
    // range.
    let (a, b, ra, rb) = if d1 < d0 {
        (d1, d0, r1, r0)
    } else {
        (d0, d1, r0, r1)
    };
    let span = b - a;
    let t = if span != 0.0 && !span.is_nan() {
        (x - a) / span
    } else if span.is_nan() {
        f64::NAN
    } else {
        0.5
    };
    ra * (1.0 - t) + rb * t
}

// ---------------------------------------------------------------------------
// Axes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Position {
    Left,
    Bottom,
    Top,
}

struct AxisColors {
    title: String,
    label: String,
    tick: String,
    line: String,
}

/// A port of `BaseAxis` with its `BandAxis` / `LinearAxis` subclasses.
struct Axis {
    cfg: XyAxisConfig,
    colors: AxisColors,
    title: String,
    /// Band categories, or `None` for a linear axis.
    categories: Option<Vec<String>>,
    /// A linear axis's domain as given.
    domain: (f64, f64),
    /// The categories once deduplicated (the band scale's domain).
    band_domain: Vec<String>,
    position: Position,
    range: (f64, f64),
    bx: f64,
    by: f64,
    bw: f64,
    bh: f64,
    show_title: bool,
    show_label: bool,
    show_tick: bool,
    show_axis_line: bool,
    outer_padding: f64,
    title_text_height: f64,
    scale: f64,
}

impl Axis {
    fn new(data: &XyAxisData, cfg: &XyAxisConfig, colors: AxisColors, scale: f64) -> Axis {
        let (categories, domain) = match data {
            XyAxisData::Band { categories, .. } => (Some(categories.clone()), (0.0, 0.0)),
            XyAxisData::Linear { min, max, .. } => (None, (*min, *max)),
        };
        let mut band_domain: Vec<String> = Vec::new();
        for c in categories.iter().flatten() {
            if !band_domain.contains(c) {
                band_domain.push(c.clone());
            }
        }
        Axis {
            cfg: cfg.clone(),
            colors,
            title: data.title().to_string(),
            categories,
            domain,
            band_domain,
            position: Position::Left,
            range: (0.0, 10.0),
            bx: 0.0,
            by: 0.0,
            bw: 0.0,
            bh: 0.0,
            show_title: false,
            show_label: false,
            show_tick: false,
            show_axis_line: false,
            outer_padding: 0.0,
            title_text_height: 0.0,
            scale,
        }
    }

    fn set_range(&mut self, range: (f64, f64)) {
        self.range = range;
        if self.position == Position::Left {
            self.bh = range.1 - range.0;
        } else {
            self.bw = range.1 - range.0;
        }
    }

    fn get_range(&self) -> (f64, f64) {
        (
            self.range.0 + self.outer_padding,
            self.range.1 - self.outer_padding,
        )
    }

    fn set_position(&mut self, p: Position) {
        self.position = p;
        self.set_range(self.range);
    }

    /// The linear scale's domain: reversed on a left axis, since SVG y grows
    /// downwards.
    fn linear_domain(&self) -> (f64, f64) {
        if self.position == Position::Left {
            (self.domain.1, self.domain.0)
        } else {
            self.domain
        }
    }

    /// The tick values as the labels print them.
    fn tick_values(&self) -> Vec<TickValue> {
        match &self.categories {
            Some(c) => c.iter().cloned().map(TickValue::Category).collect(),
            None => {
                let (a, b) = self.linear_domain();
                d3_ticks(a, b, 10.0)
                    .into_iter()
                    .map(TickValue::Number)
                    .collect()
            }
        }
    }

    fn scale_value(&self, v: &TickValue) -> f64 {
        let range = self.get_range();
        match &self.categories {
            Some(_) => {
                let key = match v {
                    TickValue::Category(c) => c.clone(),
                    TickValue::Number(n) => js_num(*n),
                };
                let Some(idx) = self.band_domain.iter().position(|c| *c == key) else {
                    return range.0;
                };
                // scaleBand with paddingInner 1, paddingOuter 0, align 0.5.
                let n = self.band_domain.len() as f64;
                let (r0, r1) = range;
                let reverse = r1 < r0;
                let (mut start, stop) = if reverse { (r1, r0) } else { (r0, r1) };
                let step = (stop - start) / (n - 1.0).max(1.0);
                start += (stop - start - step * (n - 1.0)) * 0.5;
                let i = if reverse {
                    self.band_domain.len() - 1 - idx
                } else {
                    idx
                };
                start + step * i as f64
            }
            None => {
                let x = match v {
                    TickValue::Number(n) => *n,
                    TickValue::Category(c) => c.trim().parse().unwrap_or(f64::NAN),
                };
                linear_scale(self.linear_domain(), range, x)
            }
        }
    }

    fn tick_distance(&self) -> f64 {
        let r = self.get_range();
        (r.0 - r.1).abs() / self.tick_values().len() as f64
    }

    fn label_dimension(&self) -> (f64, f64) {
        let texts: Vec<String> = self.tick_values().iter().map(TickValue::text).collect();
        max_dimension(&texts, self.cfg.label_font_size, self.scale)
    }

    fn recalculate_outer_padding_to_draw_bar(&mut self) {
        let d = self.tick_distance();
        if BAR_WIDTH_TO_TICK_WIDTH_RATIO * d > self.outer_padding * 2.0 {
            self.outer_padding = (BAR_WIDTH_TO_TICK_WIDTH_RATIO * d / 2.0).floor();
        }
    }

    fn calculate_space(&mut self, avail_w: f64, avail_h: f64) -> (f64, f64) {
        if self.position == Position::Left {
            self.space_vertical(avail_w, avail_h);
        } else {
            self.space_horizontal(avail_w, avail_h);
        }
        (self.bw, self.bh)
    }

    fn space_horizontal(&mut self, avail_w: f64, avail_h: f64) {
        let mut h = avail_h;
        if self.cfg.show_axis_line && h > self.cfg.axis_line_width {
            h -= self.cfg.axis_line_width;
            self.show_axis_line = true;
        }
        if self.cfg.show_label {
            let (lw, lh) = self.label_dimension();
            let max_padding = MAX_OUTER_PADDING_PERCENT_FOR_WRT_LABEL * avail_w;
            self.outer_padding = (lw / 2.0).min(max_padding);
            let need = lh + self.cfg.label_padding * 2.0;
            if need <= h {
                h -= need;
                self.show_label = true;
            }
        }
        if self.cfg.show_tick && h >= self.cfg.tick_length {
            self.show_tick = true;
            h -= self.cfg.tick_length;
        }
        if self.cfg.show_title && !self.title.is_empty() {
            let (_, th) = max_dimension(
                std::slice::from_ref(&self.title),
                self.cfg.title_font_size,
                self.scale,
            );
            let need = th + self.cfg.title_padding * 2.0;
            self.title_text_height = th;
            if need <= h {
                h -= need;
                self.show_title = true;
            }
        }
        self.bw = avail_w;
        self.bh = avail_h - h;
    }

    fn space_vertical(&mut self, avail_w: f64, avail_h: f64) {
        let mut w = avail_w;
        if self.cfg.show_axis_line && w > self.cfg.axis_line_width {
            w -= self.cfg.axis_line_width;
            self.show_axis_line = true;
        }
        if self.cfg.show_label {
            let (lw, lh) = self.label_dimension();
            let max_padding = MAX_OUTER_PADDING_PERCENT_FOR_WRT_LABEL * avail_h;
            self.outer_padding = (lh / 2.0).min(max_padding);
            let need = lw + self.cfg.label_padding * 2.0;
            if need <= w {
                w -= need;
                self.show_label = true;
            }
        }
        if self.cfg.show_tick && w >= self.cfg.tick_length {
            self.show_tick = true;
            w -= self.cfg.tick_length;
        }
        if self.cfg.show_title && !self.title.is_empty() {
            let (_, th) = max_dimension(
                std::slice::from_ref(&self.title),
                self.cfg.title_font_size,
                self.scale,
            );
            let need = th + self.cfg.title_padding * 2.0;
            self.title_text_height = th;
            if need <= w {
                w -= need;
                self.show_title = true;
            }
        }
        self.bw = avail_w - w;
        self.bh = avail_h;
    }

    fn text(&self, text: String, x: f64, y: f64, title: bool) -> TextElem {
        TextElem {
            text,
            x,
            y,
            fill: if title {
                self.colors.title.clone()
            } else {
                self.colors.label.clone()
            },
            font_size: if title {
                self.cfg.title_font_size
            } else {
                self.cfg.label_font_size
            },
            rotation: 0.0,
            baseline: "text-before-edge",
            anchor: "middle",
        }
    }

    fn path(&self, d: String, tick: bool) -> PathElem {
        PathElem {
            d,
            stroke: if tick {
                self.colors.tick.clone()
            } else {
                self.colors.line.clone()
            },
            stroke_width: if tick {
                self.cfg.tick_width
            } else {
                self.cfg.axis_line_width
            },
        }
    }

    fn drawables(&self) -> Vec<Drawable> {
        match self.position {
            Position::Left => self.drawables_left(),
            Position::Bottom => self.drawables_bottom(),
            Position::Top => self.drawables_top(),
        }
    }

    fn drawables_left(&self) -> Vec<Drawable> {
        let c = &self.cfg;
        let g = |name: &str| vec!["left-axis".to_string(), name.to_string()];
        let mut out = Vec::new();
        let ticks = self.tick_values();
        let line_w = if self.show_axis_line {
            c.axis_line_width
        } else {
            0.0
        };
        if self.show_axis_line {
            let x = self.bx + self.bw - c.axis_line_width / 2.0;
            out.push(Drawable {
                groups: g("axisl-line"),
                kind: DrawableKind::Paths(vec![self.path(
                    format!(
                        "M {},{} L {},{} ",
                        js_num(x),
                        js_num(self.by),
                        js_num(x),
                        js_num(self.by + self.bh)
                    ),
                    false,
                )]),
            });
        }
        if self.show_label {
            let x = self.bx + self.bw
                - c.label_padding
                - if self.show_tick { c.tick_length } else { 0.0 }
                - line_w;
            out.push(Drawable {
                groups: g("label"),
                kind: DrawableKind::Texts(
                    ticks
                        .iter()
                        .map(|t| TextElem {
                            baseline: "middle",
                            anchor: "end",
                            ..self.text(t.text(), x, self.scale_value(t), false)
                        })
                        .collect(),
                ),
            });
        }
        if self.show_tick {
            let x = self.bx + self.bw - line_w;
            out.push(Drawable {
                groups: g("ticks"),
                kind: DrawableKind::Paths(
                    ticks
                        .iter()
                        .map(|t| {
                            let y = js_num(self.scale_value(t));
                            self.path(
                                format!("M {},{y} L {},{y}", js_num(x), js_num(x - c.tick_length)),
                                true,
                            )
                        })
                        .collect(),
                ),
            });
        }
        if self.show_title {
            out.push(Drawable {
                groups: g("title"),
                kind: DrawableKind::Texts(vec![TextElem {
                    rotation: 270.0,
                    ..self.text(
                        self.title.clone(),
                        self.bx + c.title_padding,
                        self.by + self.bh / 2.0,
                        true,
                    )
                }]),
            });
        }
        out
    }

    fn drawables_bottom(&self) -> Vec<Drawable> {
        let c = &self.cfg;
        let g = |name: &str| vec!["bottom-axis".to_string(), name.to_string()];
        let mut out = Vec::new();
        let ticks = self.tick_values();
        let line_w = if self.show_axis_line {
            c.axis_line_width
        } else {
            0.0
        };
        if self.show_axis_line {
            let y = js_num(self.by + c.axis_line_width / 2.0);
            out.push(Drawable {
                groups: g("axis-line"),
                kind: DrawableKind::Paths(vec![self.path(
                    format!(
                        "M {},{y} L {},{y}",
                        js_num(self.bx),
                        js_num(self.bx + self.bw)
                    ),
                    false,
                )]),
            });
        }
        if self.show_label {
            let y = self.by
                + c.label_padding
                + if self.show_tick { c.tick_length } else { 0.0 }
                + line_w;
            out.push(Drawable {
                groups: g("label"),
                kind: DrawableKind::Texts(
                    ticks
                        .iter()
                        .map(|t| self.text(t.text(), self.scale_value(t), y, false))
                        .collect(),
                ),
            });
        }
        if self.show_tick {
            let y = self.by + line_w;
            out.push(Drawable {
                groups: g("ticks"),
                kind: DrawableKind::Paths(
                    ticks
                        .iter()
                        .map(|t| {
                            let x = js_num(self.scale_value(t));
                            self.path(
                                format!("M {x},{} L {x},{}", js_num(y), js_num(y + c.tick_length)),
                                true,
                            )
                        })
                        .collect(),
                ),
            });
        }
        if self.show_title {
            out.push(Drawable {
                groups: g("title"),
                kind: DrawableKind::Texts(vec![self.text(
                    self.title.clone(),
                    self.range.0 + (self.range.1 - self.range.0) / 2.0,
                    self.by + self.bh - c.title_padding - self.title_text_height,
                    true,
                )]),
            });
        }
        out
    }

    fn drawables_top(&self) -> Vec<Drawable> {
        let c = &self.cfg;
        let g = |name: &str| vec!["top-axis".to_string(), name.to_string()];
        let mut out = Vec::new();
        let ticks = self.tick_values();
        let line_w = if self.show_axis_line {
            c.axis_line_width
        } else {
            0.0
        };
        if self.show_axis_line {
            let y = js_num(self.by + self.bh - c.axis_line_width / 2.0);
            out.push(Drawable {
                groups: g("axis-line"),
                kind: DrawableKind::Paths(vec![self.path(
                    format!(
                        "M {},{y} L {},{y}",
                        js_num(self.bx),
                        js_num(self.bx + self.bw)
                    ),
                    false,
                )]),
            });
        }
        if self.show_label {
            let y = self.by
                + if self.show_title {
                    self.title_text_height + c.title_padding * 2.0
                } else {
                    0.0
                }
                + c.label_padding;
            out.push(Drawable {
                groups: g("label"),
                kind: DrawableKind::Texts(
                    ticks
                        .iter()
                        .map(|t| self.text(t.text(), self.scale_value(t), y, false))
                        .collect(),
                ),
            });
        }
        if self.show_tick {
            let y = self.by;
            out.push(Drawable {
                groups: g("ticks"),
                kind: DrawableKind::Paths(
                    ticks
                        .iter()
                        .map(|t| {
                            let x = js_num(self.scale_value(t));
                            self.path(
                                format!(
                                    "M {x},{} L {x},{}",
                                    js_num(y + self.bh - line_w),
                                    js_num(y + self.bh - c.tick_length - line_w)
                                ),
                                true,
                            )
                        })
                        .collect(),
                ),
            });
        }
        if self.show_title {
            out.push(Drawable {
                groups: g("title"),
                kind: DrawableKind::Texts(vec![self.text(
                    self.title.clone(),
                    self.bx + self.bw / 2.0,
                    self.by + c.title_padding,
                    true,
                )]),
            });
        }
        out
    }
}

/// A tick: a category, or a number on a linear axis.
#[derive(Debug, Clone, PartialEq)]
enum TickValue {
    Category(String),
    Number(f64),
}

impl TickValue {
    fn text(&self) -> String {
        match self {
            TickValue::Category(c) => c.clone(),
            TickValue::Number(n) => js_num(*n),
        }
    }
}

// ---------------------------------------------------------------------------
// The orchestrator
// ---------------------------------------------------------------------------

/// Lay out an xychart.
pub fn layout(chart: &XyChart) -> LaidOutXyChart {
    let cfg = &chart.config;
    let theme = theme_config(chart.theme, &chart.theme_overrides);
    let scale = if cfg.width > PAGE_WIDTH {
        PAGE_WIDTH / cfg.width
    } else {
        1.0
    };
    let mut x_axis = Axis::new(
        &chart.x_axis,
        &cfg.x_axis,
        AxisColors {
            title: theme.x_title.clone(),
            label: theme.x_label.clone(),
            tick: theme.x_tick.clone(),
            line: theme.x_line.clone(),
        },
        scale,
    );
    let mut y_axis = Axis::new(
        &chart.y_axis,
        &cfg.y_axis,
        AxisColors {
            title: theme.y_title.clone(),
            label: theme.y_label.clone(),
            tick: theme.y_tick.clone(),
            line: theme.y_line.clone(),
        },
        scale,
    );
    let has_bar = chart.plots.iter().any(|p| p.bar);

    // `ChartTitle.calculateSpace`.
    let title_space = || -> Option<(f64, f64)> {
        let (tw, th) = max_dimension(
            std::slice::from_ref(&chart.title),
            cfg.title_font_size,
            scale,
        );
        let w = tw.max(cfg.width);
        let h = th + 2.0 * cfg.title_padding;
        (cfg.show_title && !chart.title.is_empty()).then_some((w, h))
    };

    let mut avail_w = cfg.width;
    let mut avail_h = cfg.height;
    let mut chart_w = (avail_w * cfg.plot_reserved_space_percent / 100.0).floor();
    let mut chart_h = (avail_h * cfg.plot_reserved_space_percent / 100.0).floor();
    avail_w -= chart_w;
    avail_h -= chart_h;
    let title = title_space();
    let (title_w, title_h) = title.unwrap_or((0.0, 0.0));
    let (plot_x, plot_y);
    if cfg.horizontal {
        let title_y_end = title_h;
        avail_h -= title_h;
        x_axis.set_position(Position::Left);
        let (w, _) = x_axis.calculate_space(avail_w, avail_h);
        avail_w -= w;
        plot_x = w;
        y_axis.set_position(Position::Top);
        let (_, h) = y_axis.calculate_space(avail_w, avail_h);
        avail_h -= h;
        plot_y = title_y_end + h;
        if avail_w > 0.0 {
            chart_w += avail_w;
        }
        if avail_h > 0.0 {
            chart_h += avail_h;
        }
        y_axis.set_range((plot_x, plot_x + chart_w));
        y_axis.bx = plot_x;
        y_axis.by = title_y_end;
        x_axis.set_range((plot_y, plot_y + chart_h));
        x_axis.bx = 0.0;
        x_axis.by = plot_y;
    } else {
        plot_y = title_h;
        avail_h -= title_h;
        x_axis.set_position(Position::Bottom);
        let (_, h) = x_axis.calculate_space(avail_w, avail_h);
        avail_h -= h;
        y_axis.set_position(Position::Left);
        let (w, _) = y_axis.calculate_space(avail_w, avail_h);
        plot_x = w;
        avail_w -= w;
        if avail_w > 0.0 {
            chart_w += avail_w;
        }
        if avail_h > 0.0 {
            chart_h += avail_h;
        }
        x_axis.set_range((plot_x, plot_x + chart_w));
        x_axis.bx = plot_x;
        x_axis.by = plot_y + chart_h;
        y_axis.set_range((plot_y, plot_y + chart_h));
        y_axis.bx = 0.0;
        y_axis.by = plot_y;
    }
    if has_bar {
        x_axis.recalculate_outer_padding_to_draw_bar();
    }

    let mut shapes = Vec::new();
    if title.is_some() {
        shapes.push(Drawable {
            groups: vec!["chart-title".into()],
            kind: DrawableKind::Texts(vec![TextElem {
                text: chart.title.clone(),
                x: title_w / 2.0,
                y: title_h / 2.0,
                fill: theme.title.clone(),
                font_size: cfg.title_font_size,
                rotation: 0.0,
                baseline: "middle",
                anchor: "middle",
            }]),
        });
    }
    let plot_rect = (plot_x, plot_y, chart_h);
    for (i, plot) in chart.plots.iter().enumerate() {
        let color = theme.palette[if i == 0 { 0 } else { i % theme.palette.len() }].clone();
        let points: Vec<(f64, f64)> = plot
            .data
            .iter()
            .map(|(x, y)| {
                let xv = match x {
                    XyX::Category(c) => TickValue::Category(c.clone()),
                    XyX::Number(n) => TickValue::Number(*n),
                };
                (
                    x_axis.scale_value(&xv),
                    y_axis.scale_value(&TickValue::Number(*y)),
                )
            })
            .collect();
        if plot.bar {
            shapes.push(bar_plot(
                chart, cfg, &theme, &x_axis, plot_rect, &points, i, &color,
            ));
        } else if !points.is_empty() {
            let d = line_path(&points, cfg.horizontal);
            shapes.push(Drawable {
                groups: vec!["plot".into(), format!("line-plot-{i}")],
                kind: DrawableKind::Paths(vec![PathElem {
                    d,
                    stroke: color,
                    stroke_width: 2.0,
                }]),
            });
        }
    }
    shapes.extend(x_axis.drawables());
    shapes.extend(y_axis.drawables());

    LaidOutXyChart {
        theme: chart.theme,
        width: cfg.width,
        height: cfg.height,
        background: theme.background,
        acc_title: chart.acc_title.clone(),
        acc_descr: chart.acc_descr.clone(),
        shapes,
    }
}

/// d3's `line()` through `points` (x and y swapped when horizontal), with
/// coordinates rounded to three decimals.
fn line_path(points: &[(f64, f64)], horizontal: bool) -> String {
    let r = |v: f64| js_num(js_round(v * 1000.0) / 1000.0);
    let mut d = String::new();
    for (i, &(a, b)) in points.iter().enumerate() {
        let (x, y) = if horizontal { (b, a) } else { (a, b) };
        d.push(if i == 0 { 'M' } else { 'L' });
        d.push_str(&r(x));
        d.push(',');
        d.push_str(&r(y));
    }
    d
}

/// `BarPlot.getDrawableElement`, plus the data labels the renderer adds.
#[allow(clippy::too_many_arguments)]
fn bar_plot(
    chart: &XyChart,
    cfg: &XyChartConfig,
    theme: &ThemeConfig,
    x_axis: &Axis,
    (px, py, ph): (f64, f64, f64),
    points: &[(f64, f64)],
    index: usize,
    color: &str,
) -> Drawable {
    let bar_width = (x_axis.outer_padding * 2.0).min(x_axis.tick_distance()) * (1.0 - 0.05);
    let half = bar_width / 2.0;
    let rects: Vec<RectElem> = points
        .iter()
        .map(|&(x, y)| {
            let (rx, ry, rw, rh) = if cfg.horizontal {
                (px, x - half, y - px, bar_width)
            } else {
                (x - half, y, bar_width, py + ph - y)
            };
            RectElem {
                x: rx,
                y: (cfg.horizontal || !ry.is_nan()).then_some(ry),
                width: rw,
                height: rh,
                fill: color.to_string(),
                stroke: color.to_string(),
                stroke_width: 0.0,
            }
        })
        .collect();
    let labels = if cfg.show_data_label {
        data_labels(chart, cfg, theme, &rects)
    } else {
        Vec::new()
    };
    Drawable {
        groups: vec!["plot".into(), format!("bar-plot-{index}")],
        kind: DrawableKind::Rects(rects, labels),
    }
}

/// The renderer's bar value labels: one uniform font size, the largest that
/// fits every bar by mermaid's 0.7em-per-character estimate.
fn data_labels(
    chart: &XyChart,
    cfg: &XyChartConfig,
    theme: &ThemeConfig,
    rects: &[RectElem],
) -> Vec<DataLabel> {
    // The labels are the *first* plot's values, whatever plot the bars are.
    let values: Vec<f64> = chart.plots[0].data.iter().map(|(_, y)| *y).collect();
    let items: Vec<(&RectElem, String)> = rects
        .iter()
        .enumerate()
        .map(|(i, r)| (r, values.get(i).map_or("undefined".into(), |v| js_num(*v))))
        .filter(|(r, _)| r.width > 0.0 && r.height > 0.0)
        .collect();
    let char_width = 0.7;
    let outside = cfg.show_data_label_outside_bar;
    let len = |s: &str| s.encode_utf16().count() as f64;
    let mut sizes = Vec::new();
    if cfg.horizontal {
        let right_margin = 10.0;
        for (r, label) in &items {
            // NaN-safe: a NaN width never fits, as in mermaid.
            let fits = |fs: f64| fs * len(label) * char_width <= r.width - right_margin;
            sizes.push(shrink_to_fit(r.height * 0.7, fits));
        }
        let uniform = sizes.iter().copied().fold(f64::INFINITY, f64::min).floor();
        items
            .iter()
            .map(|(r, label)| DataLabel {
                x: if outside {
                    r.x + r.width + right_margin
                } else {
                    r.x + r.width - right_margin
                },
                y: r.y.unwrap_or(f64::NAN) + r.height / 2.0,
                anchor: if outside { "start" } else { "end" },
                baseline: "middle",
                fill: theme.data_label.clone(),
                font_size: format!("{}px", js_num(uniform)),
                text: label.clone(),
            })
            .collect()
    } else {
        let y_offset = 10.0;
        for (r, label) in &items {
            let fits = |fs: f64| {
                let tw = fs * len(label) * char_width;
                let cx = r.x + r.width / 2.0;
                let left = cx - tw / 2.0;
                let right = cx + tw / 2.0;
                left >= r.x
                    && right <= r.x + r.width
                    && r.y.unwrap_or(f64::NAN) + y_offset + fs <= r.y.unwrap_or(f64::NAN) + r.height
            };
            sizes.push(shrink_to_fit(r.width / (len(label) * 0.7), fits));
        }
        let uniform = sizes.iter().copied().fold(f64::INFINITY, f64::min).floor();
        items
            .iter()
            .map(|(r, label)| DataLabel {
                x: r.x + r.width / 2.0,
                y: if outside {
                    r.y.unwrap_or(f64::NAN) - y_offset
                } else {
                    r.y.unwrap_or(f64::NAN) + y_offset
                },
                anchor: "middle",
                baseline: if outside { "auto" } else { "hanging" },
                fill: theme.data_label.clone(),
                font_size: format!("{}px", js_num(uniform)),
                text: label.clone(),
            })
            .collect()
    }
}

/// mermaid's data-label font-size search: from `fs0`, step down 1px at a time
/// until the label `fits` or the size is no longer positive. `fits` only
/// gets easier as the size shrinks, so this bisects over the number of steps
/// instead of taking them one by one: the chart size (and so `fs0`) comes
/// from the source, and stepping from a huge size would take forever (past
/// 2^53, `fs - 1` no longer even changes `fs`).
fn shrink_to_fit(fs0: f64, fits: impl Fn(f64) -> bool) -> f64 {
    let done = |k: f64| {
        let fs = fs0 - k;
        fits(fs) || fs <= 0.0 || fs.is_nan()
    };
    if done(0.0) {
        return fs0;
    }
    // `done(ceil(fs0))` holds: `fs0 - ceil(fs0) <= 0`. Find the least k.
    let (mut lo, mut hi) = (0.0_f64, fs0.ceil());
    for _ in 0..256 {
        if hi - lo <= 1.0 {
            break;
        }
        let mid = ((lo + hi) / 2.0).floor();
        if mid <= lo || mid >= hi {
            break;
        }
        if done(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    fs0 - hi
}

/// JavaScript's `Number.prototype.toString()`.
pub fn js_num(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if v == 0.0 {
        return "0".into();
    }
    let sign = if v < 0.0 { "-" } else { "" };
    // Rust's `{:e}` gives the shortest round-tripping digits, as JS does.
    let e = format!("{:e}", v.abs());
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let mut digits: String = mant.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    // When the value lies exactly halfway between the two shortest digit
    // strings, ECMAScript picks the even one.
    let exact = format!("{:.120e}", v.abs());
    let (exact_mant, exact_exp) = exact.split_once('e').unwrap_or((&exact, "0"));
    if exact_exp == exp {
        let all: String = exact_mant.chars().filter(|c| *c != '.').collect();
        let rest = &all[k as usize..];
        if rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0') {
            let truncated = &all[..k as usize];
            if truncated != digits && truncated.bytes().last().is_some_and(|d| d % 2 == 0) {
                digits = truncated.to_string();
            }
        }
    }
    let n = exp.parse::<i32>().unwrap_or(0) + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let es = if e >= 0 {
            format!("+{e}")
        } else {
            format!("{e}")
        };
        if k == 1 {
            format!("{digits}e{es}")
        } else {
            format!("{}.{}e{es}", &digits[..1], &digits[1..])
        }
    };
    format!("{sign}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers_like_javascript() {
        assert_eq!(js_num(1.0), "1");
        assert_eq!(js_num(53.099999999999994), "53.099999999999994");
        assert_eq!(js_num(-0.34), "-0.34");
        assert_eq!(js_num(1e21), "1e+21");
        assert_eq!(js_num(1.5e-7), "1.5e-7");
        // a tie between two shortest strings goes to the even digit
        assert_eq!(js_num(-826.968_078_613_281_3), "-826.9680786132812");
        assert_eq!(js_num(591.617_736_816_406_3), "591.6177368164062");
        assert_eq!(js_num(0.000001), "0.000001");
        assert_eq!(js_num(11000.0), "11000");
    }

    #[test]
    fn measures_text_with_its_basic_references_decoded() {
        assert_eq!(
            decode_measured("a &amp;amp; &lt;b&gt; &#35; &"),
            "a &amp; <b> &#35; &"
        );
    }

    #[test]
    fn shrink_to_fit_matches_stepping() {
        let step = |fs0: f64, limit: f64| {
            let mut fs = fs0;
            let fits = |fs: f64| fs <= limit;
            while !fits(fs) && fs > 0.0 {
                fs -= 1.0;
            }
            fs
        };
        for (fs0, limit) in [
            (30.5, 12.25),
            (30.5, 31.0),
            (7.3, -4.0),
            (8.0, -1.0),
            (1000.0, 999.5),
            (f64::NAN, 3.0),
            (5.0, f64::NAN),
        ] {
            let got = shrink_to_fit(fs0, |fs| fs <= limit);
            let want = step(fs0, limit);
            assert!(
                got == want || (got.is_nan() && want.is_nan()),
                "{fs0} {limit}: {got} vs {want}"
            );
        }
    }

    #[test]
    fn huge_charts_with_data_labels_finish() {
        for src in [
            "%%{init: {\"xyChart\": {\"width\": 1e20, \"showDataLabel\": true}}}%%\nxychart\n  x-axis [a]\n  bar [5]\n",
            "%%{init: {\"xyChart\": {\"height\": 1e20, \"showDataLabel\": true, \"chartOrientation\": \"horizontal\"}}}%%\nxychart\n  x-axis [a]\n  bar [5]\n",
        ] {
            let svg = crate::render_to_svg(src).unwrap();
            assert!(svg.contains(">5</text>"), "{svg}");
        }
    }

    #[test]
    fn ticks_match_d3() {
        assert_eq!(
            d3_ticks(1.0, 3.0, 10.0),
            vec![1.0, 1.2, 1.4, 1.6, 1.8, 2.0, 2.2, 2.4, 2.6, 2.8, 3.0]
        );
        assert_eq!(
            d3_ticks(30.0, 10.0, 10.0),
            vec![30.0, 28.0, 26.0, 24.0, 22.0, 20.0, 18.0, 16.0, 14.0, 12.0, 10.0]
        );
        assert_eq!(
            d3_ticks(4000.0, 11000.0, 10.0),
            (8..=22).map(|i| i as f64 * 500.0).collect::<Vec<_>>()
        );
    }
}
