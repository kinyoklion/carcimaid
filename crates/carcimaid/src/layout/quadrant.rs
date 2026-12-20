//! Quadrant chart layout: a port of mermaid 11.15's `QuadrantBuilder`.
//!
//! Nothing is measured: the quadrants fill the chart less the space the
//! configuration reserves for the title and the axis labels, and the points
//! are placed with d3's linear scales. The arithmetic follows mermaid's
//! operation for operation, so the coordinates carry the same floating-point
//! digits.

use crate::ir::{QuadrantChart, QuadrantStyles, Theme};

/// A text, as the renderer's `<text>` takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantText {
    pub text: String,
    pub fill: String,
    pub font_size: f64,
    /// `dominant-baseline`: `hanging` or `middle`.
    pub baseline: &'static str,
    /// `text-anchor`: `start` or `middle`.
    pub anchor: &'static str,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fill: String,
    pub text: QuadrantText,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantLine {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    /// The `stroke` as the browser serialises it in a `style` attribute.
    pub stroke: String,
    pub stroke_width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantDot {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub fill: String,
    pub stroke: String,
    pub stroke_width: String,
    pub text: QuadrantText,
}

/// A laid-out quadrant chart.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutQuadrant {
    pub theme: Theme,
    pub width: f64,
    pub height: f64,
    pub use_max_width: bool,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub quadrants: Vec<QuadrantBox>,
    pub borders: Vec<QuadrantLine>,
    /// The points, in drawing order (the reverse of the source's).
    pub points: Vec<QuadrantDot>,
    pub axis_labels: Vec<QuadrantText>,
    pub title: Option<QuadrantText>,
}

/// The theme's quadrant variables.
struct Colors {
    quadrant_fill: [String; 4],
    quadrant_text: [String; 4],
    point_fill: String,
    point_text: String,
    x_axis_text: String,
    y_axis_text: String,
    title: String,
    internal_border: String,
    external_border: String,
}

/// The theme's `quadrant*` variables with the `themeVariables` overrides.
fn colors(q: &QuadrantChart) -> Colors {
    let (fills, texts, text, border) = match q.theme {
        Theme::Default => (
            ["#ECECFF", "#f1f1ff", "#f6f6ff", "#fbfbff"],
            ["#131300", "#0e0e00", "#090900", "#040400"],
            "#131300",
            "rgb(199, 199, 241)",
        ),
        Theme::Base => (
            ["#fff4dd", "#fff9e2", "#fffee7", "#ffffec"],
            ["#333", "#2e2e2e", "#292929", "#242424"],
            "#333",
            "rgb(238, 222, 187)",
        ),
        Theme::Forest => (
            ["#cde498", "#d2e99d", "#d7eea2", "#dcf3a7"],
            ["#321b67", "#2d1662", "#28115d", "#230c58"],
            "#321b67",
            "rgb(171, 181, 148)",
        ),
        Theme::Dark => (
            ["#1f2020", "#242525", "#292a2a", "#2e2f2f"],
            ["#e0dfdf", "#dbdada", "#d6d5d5", "#d1d0d0"],
            "#e0dfdf",
            "rgb(204, 204, 204)",
        ),
        Theme::Neutral => (
            ["#eee", "#f3f3f3", "#f8f8f8", "#fdfdfd"],
            ["#111111", "#0c0c0c", "#070707", "#020202"],
            "#111111",
            "rgb(213, 213, 213)",
        ),
    };
    let over = |key: &str| {
        q.theme_overrides
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    };
    let get = |key: &str, default: &str| over(key).unwrap_or_else(|| default.to_string());
    let quadrant_fill = [1, 2, 3, 4].map(|i| get(&format!("quadrant{i}Fill"), fills[i - 1]));
    let quadrant_text = [1, 2, 3, 4].map(|i| get(&format!("quadrant{i}TextFill"), texts[i - 1]));
    // The themes compute `quadrantPointFill || isDark(quadrant1Fill) ?
    // lighten(quadrant1Fill) : darken(quadrant1Fill)`: either way the
    // lightness is adjusted by an undefined amount. mermaid only recomputes
    // the variables from the overrides when the configuration names the theme.
    let point_base = if q.theme_explicit {
        quadrant_fill[0].as_str()
    } else {
        fills[0]
    };
    let point_fill = over("quadrantPointFill").unwrap_or_else(|| nan_lightness(point_base));
    Colors {
        point_fill,
        point_text: get("quadrantPointTextFill", text),
        x_axis_text: get("quadrantXAxisTextFill", text),
        y_axis_text: get("quadrantYAxisTextFill", text),
        title: get("quadrantTitleFill", text),
        internal_border: over("quadrantInternalBorderStrokeFill")
            .map_or_else(|| border.to_string(), |c| css_color(&c)),
        external_border: over("quadrantExternalBorderStrokeFill")
            .map_or_else(|| border.to_string(), |c| css_color(&c)),
        quadrant_fill,
        quadrant_text,
    }
}

/// The red, green and blue channels of a `#rgb` / `#rrggbb` colour.
fn hex_rgb(c: &str) -> Option<[u8; 3]> {
    let h = c.trim().strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let ch = |s: &str| u8::from_str_radix(s, 16).ok();
    match h.len() {
        3 => {
            let d = |i: usize| ch(&h[i..=i].repeat(2));
            Some([d(0)?, d(1)?, d(2)?])
        }
        6 => Some([ch(&h[0..2])?, ch(&h[2..4])?, ch(&h[4..6])?]),
        _ => None,
    }
}

/// khroma's `lighten`/`darken` without an amount: the colour's hue and
/// saturation, and a lightness of `NaN`.
fn nan_lightness(c: &str) -> String {
    let [r, g, b] = hex_rgb(c)
        .unwrap_or([0, 0, 0])
        .map(|v| f64::from(v) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let (h, s) = if max == min {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let l = (max + min) / 2.0;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s * 100.0)
    };
    let round = |v: f64| crate::layout::xychart::js_num((v * 1e10).round() / 1e10);
    format!("hsl({}, {}%, NaN%)", round(h), round(s))
}

/// A colour as the browser serialises it in a `style` attribute: hex
/// colours become `rgb(…)`, anything else is kept as written.
fn css_color(c: &str) -> String {
    match hex_rgb(c) {
        Some([r, g, b]) => format!("rgb({r}, {g}, {b})"),
        None => c.trim().to_string(),
    }
}

/// d3's `scaleLinear().domain([0, 1]).range([a, b])`.
fn scale(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

fn text(
    text: &str,
    fill: &str,
    font_size: f64,
    middle_baseline: bool,
    left: bool,
    (x, y): (f64, f64),
    rotation: f64,
) -> QuadrantText {
    QuadrantText {
        text: text.to_string(),
        fill: fill.to_string(),
        font_size,
        baseline: if middle_baseline { "middle" } else { "hanging" },
        anchor: if left { "start" } else { "middle" },
        x,
        y,
        rotation,
    }
}

/// Lay out a quadrant chart.
pub fn layout(q: &QuadrantChart) -> LaidOutQuadrant {
    let c = &q.config;
    let col = colors(q);
    let show_x = !(q.x_axis_left.is_empty() && q.x_axis_right.is_empty());
    let show_y = !(q.y_axis_top.is_empty() && q.y_axis_bottom.is_empty());
    let show_title = !q.title.is_empty();
    let x_bottom = !q.points.is_empty() || c.x_axis_bottom;

    // `calculateSpace`.
    let x_space = c.x_axis_label_padding * 2.0 + c.x_axis_label_font_size;
    let x_top_space = if !x_bottom && show_x { x_space } else { 0.0 };
    let x_bottom_space = if x_bottom && show_x { x_space } else { 0.0 };
    let y_space = c.y_axis_label_padding * 2.0 + c.y_axis_label_font_size;
    let y_left_space = if !c.y_axis_right && show_y {
        y_space
    } else {
        0.0
    };
    let y_right_space = if c.y_axis_right && show_y {
        y_space
    } else {
        0.0
    };
    let title_space = if show_title {
        c.title_font_size + c.title_padding * 2.0
    } else {
        0.0
    };
    let left = c.quadrant_padding + y_left_space;
    let top = c.quadrant_padding + x_top_space + title_space;
    let width = c.chart_width - c.quadrant_padding * 2.0 - y_left_space - y_right_space;
    let height =
        c.chart_height - c.quadrant_padding * 2.0 - x_top_space - x_bottom_space - title_space;
    let half_w = width / 2.0;
    let half_h = height / 2.0;

    // `getQuadrantPoints`: the points were prepended as they were read.
    let points = q
        .points
        .iter()
        .rev()
        .map(|p| {
            let class = q
                .classes
                .iter()
                .find(|(n, _)| *n == p.class_name)
                .map(|(_, s)| s);
            let pick = |f: fn(&QuadrantStyles) -> Option<&String>| {
                f(&p.styles).or_else(|| class.and_then(f)).cloned()
            };
            let x = scale(left, width + left, p.x);
            let y = scale(height + top, top, p.y);
            QuadrantDot {
                x,
                y,
                radius: p
                    .styles
                    .radius
                    .or_else(|| class.and_then(|s| s.radius))
                    .unwrap_or(c.point_radius),
                fill: pick(|s| s.color.as_ref()).unwrap_or_else(|| col.point_fill.clone()),
                stroke: pick(|s| s.stroke_color.as_ref()).unwrap_or_else(|| col.point_fill.clone()),
                stroke_width: pick(|s| s.stroke_width.as_ref())
                    .unwrap_or_else(|| "0px".to_string()),
                text: text(
                    &p.text,
                    &col.point_text,
                    c.point_label_font_size,
                    false,
                    false,
                    (x, y + c.point_text_padding),
                    0.0,
                ),
            }
        })
        .collect();

    // `getQuadrants`.
    let quadrants = [
        (left + half_w, top),
        (left, top),
        (left, top + half_h),
        (left + half_w, top + half_h),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (x, y))| {
        let (ty, middle) = if q.points.is_empty() {
            (y + half_h / 2.0, true)
        } else {
            (y + c.quadrant_text_top_padding, false)
        };
        QuadrantBox {
            x,
            y,
            width: half_w,
            height: half_h,
            fill: col.quadrant_fill[i].clone(),
            text: text(
                &q.quadrants[i],
                &col.quadrant_text[i],
                c.quadrant_label_font_size,
                middle,
                false,
                (x + half_w / 2.0, ty),
                0.0,
            ),
        }
    })
    .collect();

    // `getAxisLabels`.
    let mut axis_labels = Vec::new();
    let x_middle = !q.x_axis_right.is_empty();
    let y_middle = !q.y_axis_top.is_empty();
    let label_y = if x_bottom {
        c.x_axis_label_padding + top + height + c.quadrant_padding
    } else {
        c.x_axis_label_padding + title_space
    };
    let x_shift = if x_middle { half_w / 2.0 } else { 0.0 };
    if show_x {
        for (t, x) in [
            (&q.x_axis_left, left + x_shift),
            (&q.x_axis_right, left + half_w + x_shift),
        ] {
            if !t.is_empty() {
                axis_labels.push(text(
                    t,
                    &col.x_axis_text,
                    c.x_axis_label_font_size,
                    false,
                    !x_middle,
                    (x, label_y),
                    0.0,
                ));
            }
        }
    }
    let label_x = if c.y_axis_right {
        c.y_axis_label_padding + left + width + c.quadrant_padding
    } else {
        c.y_axis_label_padding
    };
    let y_shift = if y_middle { half_h / 2.0 } else { 0.0 };
    if show_y {
        for (t, y) in [
            (&q.y_axis_bottom, top + height - y_shift),
            (&q.y_axis_top, top + half_h - y_shift),
        ] {
            if !t.is_empty() {
                axis_labels.push(text(
                    t,
                    &col.y_axis_text,
                    c.y_axis_label_font_size,
                    false,
                    !y_middle,
                    (label_x, y),
                    -90.0,
                ));
            }
        }
    }

    // `getBorders`.
    let ext = c.quadrant_external_border_stroke_width;
    let int = c.quadrant_internal_border_stroke_width;
    let half_ext = ext / 2.0;
    let line = |x1, y1, x2, y2, stroke: &str, stroke_width| QuadrantLine {
        x1,
        y1,
        x2,
        y2,
        stroke: stroke.to_string(),
        stroke_width,
    };
    let e = col.external_border.as_str();
    let i = col.internal_border.as_str();
    let borders = vec![
        line(left - half_ext, top, left + width + half_ext, top, e, ext),
        line(
            left + width,
            top + half_ext,
            left + width,
            top + height - half_ext,
            e,
            ext,
        ),
        line(
            left - half_ext,
            top + height,
            left + width + half_ext,
            top + height,
            e,
            ext,
        ),
        line(left, top + half_ext, left, top + height - half_ext, e, ext),
        line(
            left + half_w,
            top + half_ext,
            left + half_w,
            top + height - half_ext,
            i,
            int,
        ),
        line(
            left + half_ext,
            top + half_h,
            left + width - half_ext,
            top + half_h,
            i,
            int,
        ),
    ];

    let title = show_title.then(|| {
        text(
            &q.title,
            &col.title,
            c.title_font_size,
            false,
            false,
            (c.chart_width / 2.0, c.title_padding),
            0.0,
        )
    });

    LaidOutQuadrant {
        theme: q.theme,
        width: c.chart_width,
        height: c.chart_height,
        use_max_width: c.use_max_width,
        acc_title: q.acc_title.clone(),
        acc_descr: q.acc_descr.clone(),
        quadrants,
        borders,
        points,
        axis_labels,
        title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_fill_keeps_hue_and_saturation() {
        assert_eq!(nan_lightness("#ECECFF"), "hsl(240, 100%, NaN%)");
        assert_eq!(nan_lightness("#fff4dd"), "hsl(40.5882352941, 100%, NaN%)");
        assert_eq!(nan_lightness("#1f2020"), "hsl(180, 1.5873015873%, NaN%)");
        assert_eq!(nan_lightness("#eee"), "hsl(0, 0%, NaN%)");
    }

    #[test]
    fn style_colours_are_serialised_like_the_browser() {
        assert_eq!(css_color("#abc"), "rgb(170, 187, 204)");
        assert_eq!(css_color("#ff1010"), "rgb(255, 16, 16)");
        assert_eq!(css_color("red"), "red");
    }
}
