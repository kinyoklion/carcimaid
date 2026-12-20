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
use crate::ir::{PieChart, Theme};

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
    pub theme: Theme,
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
    /// The pie rules of the stylesheet.
    pub css: String,
}

/// The pie theme variables of a theme, as mermaid's theme classes compute
/// them.
struct ThemeVars {
    /// `pie1` … `pie12`.
    colors: [Option<&'static str>; 12],
    title_text_color: &'static str,
    section_text_color: &'static str,
    legend_text_color: &'static str,
}

fn theme_vars(theme: Theme) -> ThemeVars {
    let c = |v: [&'static str; 12]| v.map(Some);
    match theme {
        Theme::Default => ThemeVars {
            colors: c([
                "#ECECFF",
                "#ffffde",
                "hsl(80, 100%, 56.2745098039%)",
                "hsl(240, 100%, 86.2745098039%)",
                "hsl(60, 100%, 63.5294117647%)",
                "hsl(80, 100%, 76.2745098039%)",
                "hsl(300, 100%, 76.2745098039%)",
                "hsl(180, 100%, 56.2745098039%)",
                "hsl(0, 100%, 56.2745098039%)",
                "hsl(300, 100%, 56.2745098039%)",
                "hsl(150, 100%, 56.2745098039%)",
                "hsl(0, 100%, 66.2745098039%)",
            ]),
            title_text_color: "black",
            section_text_color: "#333",
            legend_text_color: "black",
        },
        Theme::Base => ThemeVars {
            colors: c([
                "#fff4dd",
                "hsl(-79.4117647059, 100%, 93.3333333333%)",
                "hsl(220.5882352941, 100%, 98.3333333333%)",
                "hsl(40.5882352941, 100%, 83.3333333333%)",
                "hsl(-79.4117647059, 100%, 83.3333333333%)",
                "hsl(220.5882352941, 100%, 88.3333333333%)",
                "hsl(100.5882352941, 100%, 83.3333333333%)",
                "hsl(-19.4117647059, 100%, 83.3333333333%)",
                "hsl(160.5882352941, 100%, 93.3333333333%)",
                "hsl(100.5882352941, 100%, 73.3333333333%)",
                "hsl(-19.4117647059, 100%, 73.3333333333%)",
                "hsl(160.5882352941, 100%, 83.3333333333%)",
            ]),
            title_text_color: "#333",
            section_text_color: "#333",
            legend_text_color: "#333",
        },
        Theme::Forest => ThemeVars {
            colors: c([
                "#cde498",
                "#cdffb2",
                "hsl(78.1578947368, 58.4615384615%, 84.5098039216%)",
                "hsl(78.1578947368, 58.4615384615%, 44.5098039216%)",
                "hsl(98.961038961, 100%, 54.9019607843%)",
                "hsl(118.1578947368, 58.4615384615%, 44.5098039216%)",
                "hsl(138.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(18.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(198.1578947368, 58.4615384615%, 74.5098039216%)",
                "hsl(138.1578947368, 58.4615384615%, 24.5098039216%)",
                "hsl(18.1578947368, 58.4615384615%, 24.5098039216%)",
                "hsl(198.1578947368, 58.4615384615%, 24.5098039216%)",
            ]),
            title_text_color: "black",
            section_text_color: "#000000",
            legend_text_color: "black",
        },
        // `pie1` … `pie11` are `cScale1` … `cScale11`; nothing sets `pie12`.
        Theme::Dark => ThemeVars {
            colors: [
                Some("#0b0000"),
                Some("#4d1037"),
                Some("#3f5258"),
                Some("#4f2f1b"),
                Some("#6e0a0a"),
                Some("#3b0048"),
                Some("#995a01"),
                Some("#154706"),
                Some("#161722"),
                Some("#00296f"),
                Some("#01629c"),
                None,
            ],
            title_text_color: "lightgrey",
            section_text_color: "#ccc",
            legend_text_color: "lightgrey",
        },
        // `pie1` … `pie11` are `cScale1` … `cScale11`, `pie12` is `cScale0`.
        Theme::Neutral => ThemeVars {
            colors: c([
                "#F4F4F4", "#555", "#BBB", "#777", "#999", "#DDD", "#FFF", "#DDD", "#BBB", "#999",
                "#777", "#555",
            ]),
            title_text_color: "#333",
            section_text_color: "#000000",
            legend_text_color: "#333",
        },
    }
}

fn override_of<'a>(p: &'a PieChart, key: &str) -> Option<&'a str> {
    p.theme_overrides
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// A configuration value as it lands in the SVG: numbers the way
/// JavaScript prints them, anything else verbatim.
fn css_value(v: &str) -> String {
    let t = v.trim();
    match t.parse::<f64>() {
        Ok(n) if !t.is_empty() && !t.starts_with(['+', 'i', 'I', 'n', 'N']) => js_num(n),
        _ => t.to_string(),
    }
}

/// `pie1` … `pie12` with the overrides: an overriding `pieN` always wins;
/// the dark and neutral themes copy an overriding `cScaleN` too.
fn colors(p: &PieChart) -> Vec<Option<String>> {
    let base = theme_vars(p.theme).colors;
    (0..12)
        .map(|i| {
            if let Some(v) = override_of(p, &format!("pie{}", i + 1)) {
                return Some(css_value(v));
            }
            let scale = match (p.theme, i) {
                (Theme::Dark, 0..=10) => Some(i + 1),
                (Theme::Neutral, 0..=10) => Some(i + 1),
                (Theme::Neutral, _) => Some(0),
                _ => None,
            };
            if let Some(v) = scale.and_then(|n| override_of(p, &format!("cScale{n}"))) {
                return Some(css_value(v));
            }
            base[i].map(str::to_string)
        })
        .collect()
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
    let ov = |k: &str| override_of(p, k);
    let outer_stroke_width = ov("pieOuterStrokeWidth")
        .map_or(Some(2.0), parse_int)
        .unwrap_or(2.0);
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
    let colors = colors(p);
    let color = |i: usize| colors[i % colors.len()].clone();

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
    let legend_size = ov("pieLegendTextSize")
        .and_then(parse_float)
        .unwrap_or(17.0);
    let title_size = ov("pieTitleTextSize").and_then(parse_float).unwrap_or(25.0);
    let longest = legend
        .iter()
        .map(|l| measure(&l.text, legend_size))
        .fold(f64::NEG_INFINITY, f64::max);
    let chart_and_legend_width = PIE_WIDTH + MARGIN + LEGEND_RECT_SIZE + LEGEND_SPACING + longest;
    let title_width = measure(&p.title, title_size);
    let title_left = PIE_WIDTH / 2.0 - title_width / 2.0;
    let title_right = PIE_WIDTH / 2.0 + title_width / 2.0;
    let view_x = 0.0_f64.min(title_left);
    let view_right = chart_and_legend_width.max(title_right);

    LaidOutPie {
        theme: p.theme,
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
        css: stylesheet(p),
    }
}

/// The width `getBoundingClientRect` gives `text`: runs of spaces collapse
/// and the ends are trimmed, the advance is rounded up to 1/64px (a layout
/// unit) and the glyphs' ink is unioned with it as it is.
fn measure(text: &str, size: f64) -> f64 {
    let shown: Vec<&str> = text
        .split([' ', '\t', '\n', '\r'])
        .filter(|w| !w.is_empty())
        .collect();
    if shown.is_empty() {
        return 0.0;
    }
    let (lo, hi, advance) = crate::text::text_extent(&shown.join(" "), size);
    hi.max((advance * 64.0).ceil() / 64.0) - lo
}

/// The pie rules of mermaid's stylesheet (`pieStyles.ts`).
fn stylesheet(p: &PieChart) -> String {
    let vars = theme_vars(p.theme);
    let ov = |k: &str, default: &str| {
        override_of(p, k)
            .map(css_value)
            .unwrap_or_else(|| default.to_string())
    };
    let font = r#""trebuchet ms",verdana,arial,sans-serif"#;
    let id = crate::render::ID;
    format!(
        concat!(
            "#{id} .pieCircle{{stroke:{sc};stroke-width:{sw};opacity:{op};}}",
            "#{id} .pieOuterCircle{{stroke:{osc};stroke-width:{osw};fill:none;}}",
            "#{id} .pieTitleText{{text-anchor:middle;font-size:{tts};fill:{ttc};font-family:{font};}}",
            "#{id} .slice{{font-family:{font};fill:{stc};font-size:{sts};}}",
            "#{id} .legend text{{fill:{ltc};font-family:{font};font-size:{lts};}}",
        ),
        id = id,
        font = font,
        sc = ov("pieStrokeColor", "black"),
        sw = ov("pieStrokeWidth", "2px"),
        op = ov("pieOpacity", "0.7"),
        osc = ov("pieOuterStrokeColor", "black"),
        osw = ov("pieOuterStrokeWidth", "2px"),
        tts = ov("pieTitleTextSize", "25px"),
        ttc = ov("pieTitleTextColor", vars.title_text_color),
        stc = ov("pieSectionTextColor", vars.section_text_color),
        sts = ov("pieSectionTextSize", "17px"),
        ltc = ov("pieLegendTextColor", vars.legend_text_color),
        lts = ov("pieLegendTextSize", "17px"),
    )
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
