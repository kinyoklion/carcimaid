//! Pie chart layout: a port of mermaid 11.15's `pieRenderer.ts`, with the
//! d3 pieces it uses (`d3.pie`, `d3.arc` and its `centroid`, and the
//! rounding `d3-path` writes coordinates with).
//!
//! The chart is a fixed 450 × 450 square: a circle of radius 185 around its
//! centre, the percentages on a circle of `textPosition` times that, and the
//! legend to its right. Only the width depends on the text: the viewBox
//! grows to the legend's longest label and to the title.

use std::fmt::Write;

use super::xychart::js_num;
use crate::ir::PieChart;
use crate::text::Font;
use crate::theme::ThemeVariables;

const MARGIN: f64 = 40.0;
const LEGEND_RECT_SIZE: f64 = 18.0;
const LEGEND_SPACING: f64 = 4.0;
const HEIGHT: f64 = 450.0;
const PIE_WIDTH: f64 = HEIGHT;

/// A drawn slice.
#[derive(Debug, Clone, PartialEq)]
pub struct PieSlice {
    /// The `<path>`'s `d`.
    pub d: String,
    /// The `fill`: the theme colour as written (`None` when the theme has
    /// none for this index).
    pub fill: Option<String>,
}

/// A slice's percentage label.
#[derive(Debug, Clone, PartialEq)]
pub struct PieLabel {
    pub x: f64,
    pub y: f64,
    pub text: String,
}

/// A legend entry.
#[derive(Debug, Clone, PartialEq)]
pub struct PieLegendItem {
    /// The `translate` of its `<g>`.
    pub x: f64,
    pub y: f64,
    /// The colour as the browser serializes it in the `style` attribute.
    pub color: Option<String>,
    pub text: String,
}

/// A laid-out pie chart.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutPie {
    pub theme_vars: ThemeVariables,
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub use_max_width: bool,
    /// The viewBox's `x` and width (its height is always 450).
    pub view_x: f64,
    pub width: f64,
    pub height: f64,
    /// The outer circle's radius.
    pub outer_radius: f64,
    pub slices: Vec<PieSlice>,
    pub labels: Vec<PieLabel>,
    pub title_y: f64,
    pub legend: Vec<PieLegendItem>,
}

/// JavaScript's `parseInt(s, 10)`.
fn parse_int(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let (neg, digits) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let n: String = digits.chars().take_while(char::is_ascii_digit).collect();
    let v: f64 = n.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// `parseFloat` of a CSS length such as `17px`.
fn parse_float(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let end = t
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+'))))
        .map_or(t.len(), |(i, _)| i);
    t[..end].parse().ok()
}

/// JavaScript's `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `Number.prototype.toFixed(0)` of a non-negative percentage.
fn to_fixed0(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    js_num(js_round(v))
}

/// A coordinate as `d3-path` writes it: rounded to three decimals.
fn r3(v: f64) -> String {
    js_num(js_round(v * 1000.0) / 1000.0)
}

/// `d3.arc()` with an inner radius of 0 and no padding or corners, for a
/// slice from `a0` to `a1` (radians clockwise from twelve o'clock, `a1` not
/// before `a0`). The radius is never 0, so d3's branch for that is left out.
fn arc_path(radius: f64, a0: f64, a1: f64) -> String {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    const EPSILON: f64 = 1e-12;
    const PATH_EPSILON: f64 = 1e-6;
    let (a0, a1) = (a0 - FRAC_PI_2, a1 - FRAC_PI_2);
    let span = a1 - a0;
    let (x0, y0) = (radius * a0.cos(), radius * a0.sin());
    let mut d = format!("M{},{}", r3(x0), r3(y0));
    // `path.arc(0, 0, radius, a0, a1)`, starting where the pen is.
    let r = js_num(radius);
    if span > TAU - PATH_EPSILON {
        let _ = write!(
            d,
            "A{r},{r},0,1,1,{},{}A{r},{r},0,1,1,{},{}",
            r3(-x0),
            r3(-y0),
            r3(x0),
            r3(y0)
        );
    } else if span > PATH_EPSILON {
        let _ = write!(
            d,
            "A{r},{r},0,{},1,{},{}",
            u8::from(span >= PI),
            r3(radius * a1.cos()),
            r3(radius * a1.sin())
        );
    }
    // A full circle closes on itself; a slice runs back to the centre.
    if span <= TAU - EPSILON {
        d.push_str("L0,0");
    }
    d.push('Z');
    d
}

/// Lay out a pie chart.
pub fn layout(p: &PieChart) -> LaidOutPie {
    let vars = ThemeVariables::new(&p.theming);
    let outer_stroke_width = parse_int(vars.get("pieOuterStrokeWidth")).unwrap_or(2.0);
    let radius = PIE_WIDTH.min(HEIGHT) / 2.0 - MARGIN;
    let label_radius = radius * p.text_position;

    let sum = p.sections.iter().fold(0.0, |acc, s| acc + s.value);
    // `createPieArcs`: sections under 1% are left out, and `d3.pie` spreads
    // the others over the full turn in source order.
    let shown: Vec<(usize, f64)> = p
        .sections
        .iter()
        .enumerate()
        .filter(|(_, s)| s.value / sum * 100.0 >= 1.0)
        .map(|(i, s)| (i, s.value))
        .collect();
    let pie_sum = shown
        .iter()
        .filter(|(_, v)| *v > 0.0)
        .fold(0.0, |acc, (_, v)| acc + v);
    let k = if pie_sum != 0.0 {
        std::f64::consts::TAU / pie_sum
    } else {
        0.0
    };
    // Only some themes set all twelve.
    let color = |i: usize| vars.find(&format!("pie{}", i % 12 + 1)).map(str::to_string);

    let mut slices = Vec::new();
    let mut labels = Vec::new();
    let mut a0 = 0.0;
    for &(i, v) in &shown {
        let a1 = a0 + if v > 0.0 { v * k } else { 0.0 };
        // Arcs that would read 0% are not drawn.
        let percent = to_fixed0(v / sum * 100.0);
        if percent != "0" {
            slices.push(PieSlice {
                d: arc_path(radius, a0, a1),
                fill: color(i),
            });
            let a = (a0 + a1) / 2.0 - std::f64::consts::PI / 2.0;
            let r = (label_radius + label_radius) / 2.0;
            labels.push(PieLabel {
                x: a.cos() * r,
                y: a.sin() * r,
                text: format!("{percent}%"),
            });
        }
        a0 = a1;
    }

    let n = p.sections.len() as f64;
    let legend: Vec<PieLegendItem> = p
        .sections
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let height = LEGEND_RECT_SIZE + LEGEND_SPACING;
            let offset = height * n / 2.0;
            PieLegendItem {
                x: 12.0 * LEGEND_RECT_SIZE,
                y: i as f64 * height - offset,
                color: color(i).map(|c| super::treemap::css_color(&c)),
                text: if p.show_data {
                    format!("{} [{}]", s.label, js_num(s.value))
                } else {
                    s.label.clone()
                },
            }
        })
        .collect();

    // The widths come from `getBoundingClientRect`, at the font sizes the
    // stylesheet gives the legend and the title.
    let legend_size = parse_float(vars.get("pieLegendTextSize")).unwrap_or(17.0);
    let title_size = parse_float(vars.get("pieTitleTextSize")).unwrap_or(25.0);
    let font = |size| Font {
        size,
        ..vars.font()
    };
    let longest = legend
        .iter()
        .map(|l| measure(&l.text, font(legend_size)))
        .fold(f64::NEG_INFINITY, f64::max);
    let chart_and_legend_width = PIE_WIDTH + MARGIN + LEGEND_RECT_SIZE + LEGEND_SPACING + longest;
    let title_width = measure(&p.title, font(title_size));
    let title_left = PIE_WIDTH / 2.0 - title_width / 2.0;
    let title_right = PIE_WIDTH / 2.0 + title_width / 2.0;
    let view_x = 0.0_f64.min(title_left);
    let view_right = chart_and_legend_width.max(title_right);

    LaidOutPie {
        theme_vars: vars,
        title: p.title.clone(),
        acc_title: p.acc_title.clone(),
        acc_descr: p.acc_descr.clone(),
        use_max_width: p.use_max_width,
        view_x,
        width: view_right - view_x,
        height: HEIGHT,
        outer_radius: radius + outer_stroke_width / 2.0,
        slices,
        labels,
        title_y: -(HEIGHT - 50.0) / 2.0,
        legend,
    }
}

/// The width `getBoundingClientRect` gives `text`: runs of spaces collapse
/// and the ends are trimmed, the advance is rounded up to 1/64px (a layout
/// unit) and the glyphs' ink is unioned with it as it is.
fn measure(text: &str, font: Font) -> f64 {
    let shown: Vec<&str> = text
        .split([' ', '\t', '\n', '\r'])
        .filter(|w| !w.is_empty())
        .collect();
    if shown.is_empty() {
        return 0.0;
    }
    let (lo, hi, advance) = font.extent(&shown.join(" "));
    hi.max((advance * 64.0).ceil() / 64.0) - lo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_match_d3() {
        use std::f64::consts::TAU;
        // pie_000 in the corpus: 40, 80 and 90.
        let k = TAU / 210.0;
        assert_eq!(
            arc_path(185.0, 0.0, 40.0 * k),
            "M0,-185A185,185,0,0,1,172.212,-67.588L0,0Z"
        );
        assert_eq!(
            arc_path(185.0, 120.0 * k, 210.0 * k),
            "M-80.268,166.679A185,185,0,0,1,0,-185L0,0Z"
        );
        assert_eq!(
            arc_path(185.0, 0.0, TAU),
            "M0,-185A185,185,0,1,1,0,185A185,185,0,1,1,0,-185Z"
        );
    }

    #[test]
    fn rounds_like_javascript() {
        assert_eq!(to_fixed0(12.5), "13");
        assert_eq!(to_fixed0(0.49), "0");
        assert_eq!(r3(-0.0004), "0");
        assert_eq!(r3(-1.0005), "-1");
    }
}
