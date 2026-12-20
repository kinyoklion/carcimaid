//! Radar chart layout: a port of mermaid 11.15's radar `renderer.ts`.
//!
//! Nothing is measured: the chart is a circle of `min(width, height) / 2`
//! around the centre of the configured drawing area, the axes are spread
//! evenly from twelve o'clock, and each curve's values are scaled between
//! `min` and `max`. The arithmetic follows mermaid's operation for
//! operation (the graticule and the curves even order the angle's factors
//! differently), so the coordinates carry the same floating-point digits.

use std::fmt::Write;

use super::xychart::js_num;
use crate::ir::{Radar, Theme};

/// A graticule ring.
#[derive(Debug, Clone, PartialEq)]
pub enum Ring {
    /// A `<circle>` of this radius.
    Circle(f64),
    /// A `<polygon>`'s `points`.
    Polygon(String),
}

/// An axis line and its label.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarAxisLine {
    pub x2: f64,
    pub y2: f64,
    pub label: String,
    pub label_x: f64,
    pub label_y: f64,
}

/// A drawn curve.
#[derive(Debug, Clone, PartialEq)]
pub enum RadarShape {
    /// A `<path>`'s `d` (the `circle` graticule).
    Path(String),
    /// A `<polygon>`'s `points` (the `polygon` graticule).
    Polygon(String),
}

/// A legend entry.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarLegendItem {
    pub x: f64,
    pub y: f64,
    pub label: String,
}

/// A laid-out radar chart.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutRadar {
    pub theme: Theme,
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub use_max_width: bool,
    /// The drawing's size with its margins.
    pub width: f64,
    pub height: f64,
    /// Where the chart's centre is.
    pub center: (f64, f64),
    pub rings: Vec<Ring>,
    pub axes: Vec<RadarAxisLine>,
    /// Each drawn curve with its index among all curves (a curve whose
    /// entry count differs from the axis count is not drawn).
    pub curves: Vec<(usize, RadarShape)>,
    pub legend: Vec<RadarLegendItem>,
    pub title_y: f64,
    /// The radar rules of the stylesheet.
    pub css: String,
    /// `themeVariables.fontSize` and `lineColor` overrides, which the
    /// stylesheet every diagram carries reads too.
    pub font_size: Option<String>,
    pub line_color: Option<String>,
}

/// `Math.max(a, b)`: `NaN` if either is.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min(a, b)`: `NaN` if either is.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `relativeRadius`.
fn relative_radius(value: f64, min: f64, max: f64, radius: f64) -> f64 {
    let clipped = js_min(js_max(value, min), max);
    radius * (clipped - min) / (max - min)
}

fn point(x: f64, y: f64) -> String {
    format!("{},{}", js_num(x), js_num(y))
}

/// `closedRoundCurve`: a closed cardinal-like spline through the points.
fn closed_round_curve(points: &[(f64, f64)], tension: f64) -> String {
    let n = points.len();
    let mut d = format!("M{}", point(points[0].0, points[0].1));
    for i in 0..n {
        let p0 = points[(i + n - 1) % n];
        let p1 = points[i];
        let p2 = points[(i + 1) % n];
        let p3 = points[(i + 2) % n];
        let cp1 = (
            p1.0 + (p2.0 - p0.0) * tension,
            p1.1 + (p2.1 - p0.1) * tension,
        );
        let cp2 = (
            p2.0 - (p3.0 - p1.0) * tension,
            p2.1 - (p3.1 - p1.1) * tension,
        );
        let _ = write!(
            d,
            " C{} {} {}",
            point(cp1.0, cp1.1),
            point(cp2.0, cp2.1),
            point(p2.0, p2.1)
        );
    }
    d.push_str(" Z");
    d
}

/// Lay out a radar chart.
pub fn layout(r: &Radar) -> LaidOutRadar {
    let c = &r.config;
    let width = c.width + c.margin_left + c.margin_right;
    let height = c.height + c.margin_top + c.margin_bottom;
    let center = (c.margin_left + c.width / 2.0, c.margin_top + c.height / 2.0);
    let radius = c.width.min(c.height) / 2.0;
    let n = r.axes.len() as f64;
    let half_pi = std::f64::consts::PI / 2.0;

    // `drawGraticule`.
    let mut rings = Vec::new();
    let mut i = 0.0;
    while i < r.ticks {
        let ring = radius * (i + 1.0) / r.ticks;
        if r.polygon {
            let points: Vec<String> = (0..r.axes.len())
                .map(|j| {
                    let angle = 2.0 * j as f64 * std::f64::consts::PI / n - half_pi;
                    point(ring * angle.cos(), ring * angle.sin())
                })
                .collect();
            rings.push(Ring::Polygon(points.join(" ")));
        } else {
            rings.push(Ring::Circle(ring));
        }
        i += 1.0;
    }

    // `drawAxes`.
    let axes = r
        .axes
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let angle = 2.0 * i as f64 * std::f64::consts::PI / n - half_pi;
            RadarAxisLine {
                x2: radius * c.axis_scale_factor * angle.cos(),
                y2: radius * c.axis_scale_factor * angle.sin(),
                label: a.label.clone(),
                label_x: radius * c.axis_label_factor * angle.cos(),
                label_y: radius * c.axis_label_factor * angle.sin(),
            }
        })
        .collect();

    // `drawCurves`.
    let max = r.max.unwrap_or_else(|| {
        r.curves
            .iter()
            .map(|cv| cv.entries.iter().copied().fold(f64::NEG_INFINITY, js_max))
            .fold(f64::NEG_INFINITY, js_max)
    });
    let curves = r
        .curves
        .iter()
        .enumerate()
        .filter(|(_, cv)| cv.entries.len() == r.axes.len())
        .map(|(index, cv)| {
            let points: Vec<(f64, f64)> = cv
                .entries
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let angle = 2.0 * std::f64::consts::PI * i as f64 / n - half_pi;
                    let rr = relative_radius(v, r.min, max, radius);
                    (rr * angle.cos(), rr * angle.sin())
                })
                .collect();
            let shape = if r.polygon {
                let pts: Vec<String> = points.iter().map(|p| point(p.0, p.1)).collect();
                RadarShape::Polygon(pts.join(" "))
            } else {
                RadarShape::Path(closed_round_curve(&points, c.curve_tension))
            };
            (index, shape)
        })
        .collect();

    // `drawLegend`.
    let mut legend = Vec::new();
    if r.show_legend {
        let x = (c.width / 2.0 + c.margin_right) * 3.0 / 4.0;
        let y = -(c.height / 2.0 + c.margin_top) * 3.0 / 4.0;
        for (i, cv) in r.curves.iter().enumerate() {
            legend.push(RadarLegendItem {
                x,
                y: y + i as f64 * 20.0,
                label: cv.label.clone(),
            });
        }
    }

    LaidOutRadar {
        theme: r.theme,
        title: r.title.clone(),
        acc_title: r.acc_title.clone(),
        acc_descr: r.acc_descr.clone(),
        use_max_width: c.use_max_width,
        width,
        height,
        center,
        rings,
        axes,
        curves,
        legend,
        title_y: -c.height / 2.0 - c.margin_top,
        css: stylesheet(r),
        font_size: override_of(r, "fontSize").map(css_value),
        line_color: override_of(r, "lineColor").map(css_value),
    }
}

// ---------------------------------------------------------------------------
// Stylesheet
// ---------------------------------------------------------------------------

/// The theme's `titleColor` and `lineColor` (the radar axis colour).
fn theme_colors(theme: Theme) -> (&'static str, &'static str) {
    match theme {
        Theme::Default => ("#333", "#333333"),
        Theme::Base => ("rgb(8.5000000002, 5.7500000001, 0)", "#0b0b0b"),
        Theme::Forest => ("#333", "#000000"),
        Theme::Dark => ("#F9FFFE", "lightgrey"),
        Theme::Neutral => ("#333", "#666"),
    }
}

fn override_of<'a>(r: &'a Radar, key: &str) -> Option<&'a str> {
    r.theme_overrides
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// A configuration value as it lands in the stylesheet: numbers the way
/// JavaScript prints them, anything else verbatim.
fn css_value(v: &str) -> String {
    let t = v.trim();
    match t.parse::<f64>() {
        Ok(n) if !t.is_empty() && !t.starts_with(['+', 'i', 'I', 'n', 'N']) => js_num(n),
        _ => t.to_string(),
    }
}

/// The radar rules of mermaid's stylesheet (`styles.ts`).
///
/// The theme variables are the theme's, with the `themeVariables` overrides
/// on top. A theme the configuration names derives its radar axis colour
/// from an overridden `lineColor`. An overriding `themeVariables.radar`
/// object replaces the theme's: the keys it leaves out fall back to the
/// default theme's.
fn stylesheet(r: &Radar) -> String {
    let ov = |k: &str| override_of(r, k);
    let (title_color, line_color) = theme_colors(r.theme);
    let title_color = ov("titleColor").unwrap_or(title_color);
    let font_size = ov("fontSize").unwrap_or("16px");
    let radar_object = r
        .theme_overrides
        .iter()
        .any(|(k, _)| k.starts_with("radar."));
    let axis_color = if radar_object {
        "#333333"
    } else if r.theme_explicit {
        ov("lineColor").unwrap_or(line_color)
    } else {
        line_color
    };
    let opt = |k: &str, default: &str| {
        ov(&format!("radar.{k}"))
            .map(css_value)
            .unwrap_or_else(|| default.to_string())
    };
    let axis_color = opt("axisColor", axis_color);
    let axis_stroke_width = opt("axisStrokeWidth", "2");
    let axis_label_font_size = opt("axisLabelFontSize", "12");
    let curve_opacity = opt("curveOpacity", "0.5");
    let curve_stroke_width = opt("curveStrokeWidth", "2");
    let graticule_color = opt("graticuleColor", "#DEDEDE");
    let graticule_stroke_width = opt("graticuleStrokeWidth", "1");
    let graticule_opacity = opt("graticuleOpacity", "0.3");
    let legend_font_size = opt("legendFontSize", "12");

    let id = crate::render::ID;
    let mut s = String::new();
    let _ = write!(
        s,
        concat!(
            "#{id} .radarTitle{{font-size:{fs};color:{tc};dominant-baseline:hanging;",
            "text-anchor:middle;}}",
            "#{id} .radarAxisLine{{stroke:{ac};stroke-width:{asw};}}",
            "#{id} .radarAxisLabel{{dominant-baseline:middle;text-anchor:middle;",
            "font-size:{alfs}px;color:{ac};}}",
            "#{id} .radarGraticule{{fill:{gc};fill-opacity:{go};stroke:{gc};stroke-width:{gsw};}}",
            "#{id} .radarLegendText{{text-anchor:start;font-size:{lfs}px;",
            "dominant-baseline:hanging;}}",
        ),
        id = id,
        fs = css_value(font_size),
        tc = css_value(title_color),
        ac = axis_color,
        asw = axis_stroke_width,
        alfs = axis_label_font_size,
        gc = graticule_color,
        go = graticule_opacity,
        gsw = graticule_stroke_width,
        lfs = legend_font_size,
    );
    let scales = super::treemap::scales(r.theme);
    for (i, fill) in scales.fill.iter().enumerate() {
        let color = ov(&format!("cScale{i}")).map_or_else(|| fill.to_string(), css_value);
        let _ = write!(
            s,
            concat!(
                "#{id} .radarCurve-{i}{{color:{c};fill:{c};fill-opacity:{o};stroke:{c};",
                "stroke-width:{w};}}",
                "#{id} .radarLegendBox-{i}{{fill:{c};fill-opacity:{o};stroke:{c};}}",
            ),
            id = id,
            i = i,
            c = color,
            o = curve_opacity,
            w = curve_stroke_width,
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_curve_matches_mermaid() {
        // radar_000 in the corpus: `axis A, B, C` / `curve c1{1, 2, 3}`.
        let r = crate::parser::radar::parse(
            "radar-beta\naxis A, B, C\ncurve c1{1, 2, 3}",
            "radar-beta\naxis A, B, C\ncurve c1{1, 2, 3}",
        )
        .unwrap();
        let l = layout(&r);
        let RadarShape::Path(d) = &l.curves[0].1 else {
            panic!("expected a path")
        };
        assert!(
            d.starts_with("M6.123233995736766e-15,-100 C73.61215932167728,-108.50000000000003 ")
        );
        assert_eq!(l.axes[1].x2, 259.8076211353316);
        assert_eq!(
            l.rings,
            (1..=5)
                .map(|i| Ring::Circle(60.0 * i as f64))
                .collect::<Vec<_>>()
        );
    }
}
