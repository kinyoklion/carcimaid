//! Port of rough.js `generator.js`: the public `RoughGenerator` API, its default
//! options, `Drawable`/`OpSet` assembly, and `opsToPath` serialization.
//!
//! Deviation from rough.js: [`Generator::new`] sets the default `seed` to `1`
//! (non-zero) so output is fully deterministic. rough.js defaults `seed` to `0`,
//! which routes its PRNG to the non-deterministic `Math.random()`.

use crate::core::{Op, OpSet, OpSetType, OpType, Options, Point};
use crate::pathdata::{absolutize, normalize, parse_path};
use crate::renderer::{self, ellipse_with_params, generate_ellipse_params, solid_fill_polygon};

/// rough.js `Drawable`.
#[derive(Clone, Debug)]
pub struct Drawable {
    pub shape: String,
    pub options: Options,
    pub sets: Vec<OpSet>,
}

impl Drawable {
    /// Serialize all stroke op-sets (`OpSetType::Path`) to a single SVG path
    /// `d` string. `fixed_decimals` mirrors rough.js `opsToPath`'s optional
    /// decimal rounding (`None` = full precision, as rough.js `toPaths` uses).
    pub fn stroke_path(&self, fixed_decimals: Option<usize>) -> String {
        self.combined(OpSetType::Path, fixed_decimals)
    }

    /// Serialize all fill op-sets (`OpSetType::FillPath` or `FillSketch`) to a
    /// single SVG path `d` string.
    pub fn fill_path(&self, fixed_decimals: Option<usize>) -> String {
        let mut parts = Vec::new();
        for set in &self.sets {
            if matches!(set.op_set_type, OpSetType::FillPath | OpSetType::FillSketch) {
                let s = ops_to_path(set, fixed_decimals);
                if !s.is_empty() {
                    parts.push(s);
                }
            }
        }
        parts.join(" ")
    }

    fn combined(&self, t: OpSetType, fixed_decimals: Option<usize>) -> String {
        let mut parts = Vec::new();
        for set in &self.sets {
            if set.op_set_type == t {
                let s = ops_to_path(set, fixed_decimals);
                if !s.is_empty() {
                    parts.push(s);
                }
            }
        }
        parts.join(" ")
    }
}

/// The rough.js hand-drawn shape generator.
#[derive(Clone, Debug)]
pub struct Generator {
    default_options: Options,
}

impl Default for Generator {
    fn default() -> Self {
        Self::new()
    }
}

impl Generator {
    /// Create a generator with rough.js's default options, except `seed = 1`
    /// (deterministic).
    pub fn new() -> Self {
        // seed = 1 (non-zero): deliberate deviation from rough.js for determinism.
        let default_options = Options {
            seed: 1,
            ..Options::default()
        };
        Generator { default_options }
    }

    /// A clone of this generator's default options (with `seed = 1`). Tweak the
    /// returned value and pass it to the drawing methods.
    pub fn default_options(&self) -> Options {
        self.default_options.clone()
    }

    fn prep(options: &Options) -> Options {
        let mut o = options.clone();
        o.randomizer = None; // fresh PRNG per shape, like rough.js `_o`
        o
    }

    fn d(shape: &str, sets: Vec<OpSet>, options: Options) -> Drawable {
        Drawable {
            shape: shape.to_string(),
            sets,
            options,
        }
    }

    pub fn line(&self, x1: f64, y1: f64, x2: f64, y2: f64, options: &Options) -> Drawable {
        let mut o = Self::prep(options);
        let set = renderer::line(x1, y1, x2, y2, &mut o);
        Self::d("line", vec![set], o)
    }

    pub fn rectangle(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        options: &Options,
    ) -> Drawable {
        let mut o = Self::prep(options);
        let outline = renderer::rectangle(x, y, width, height, &mut o);
        let mut paths = Vec::new();
        if o.fill.is_some() {
            let points = vec![
                [x, y],
                [x + width, y],
                [x + width, y + height],
                [x, y + height],
            ];
            if o.fill_style == "solid" {
                paths.push(solid_fill_polygon(&[points], &mut o));
            } else {
                paths.push(renderer::pattern_fill_polygons(&[points], &mut o));
            }
        }
        if o.stroke != Options::NONE {
            paths.push(outline);
        }
        Self::d("rectangle", paths, o)
    }

    pub fn ellipse(&self, x: f64, y: f64, width: f64, height: f64, options: &Options) -> Drawable {
        let mut o = Self::prep(options);
        let params = generate_ellipse_params(width, height, &mut o);
        let response = ellipse_with_params(x, y, &mut o, &params);
        let mut paths = Vec::new();
        if o.fill.is_some() {
            if o.fill_style == "solid" {
                let mut shape = ellipse_with_params(x, y, &mut o, &params).opset;
                shape.op_set_type = OpSetType::FillPath;
                paths.push(shape);
            } else {
                paths.push(renderer::pattern_fill_polygons(
                    std::slice::from_ref(&response.estimated_points),
                    &mut o,
                ));
            }
        }
        if o.stroke != Options::NONE {
            paths.push(response.opset);
        }
        Self::d("ellipse", paths, o)
    }

    pub fn circle(&self, x: f64, y: f64, diameter: f64, options: &Options) -> Drawable {
        let mut ret = self.ellipse(x, y, diameter, diameter, options);
        ret.shape = "circle".to_string();
        ret
    }

    pub fn linear_path(&self, points: &[Point], options: &Options) -> Drawable {
        let mut o = Self::prep(options);
        let set = renderer::linear_path(points, false, &mut o);
        Self::d("linearPath", vec![set], o)
    }

    pub fn polygon(&self, points: &[Point], options: &Options) -> Drawable {
        let mut o = Self::prep(options);
        let outline = renderer::linear_path(points, true, &mut o);
        let mut paths = Vec::new();
        if o.fill.is_some() {
            if o.fill_style == "solid" {
                paths.push(solid_fill_polygon(&[points.to_vec()], &mut o));
            } else {
                paths.push(renderer::pattern_fill_polygons(&[points.to_vec()], &mut o));
            }
        }
        if o.stroke != Options::NONE {
            paths.push(outline);
        }
        Self::d("polygon", paths, o)
    }

    /// rough.js `arc`. `closed`/fill supported (solid + hachure).
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        start: f64,
        stop: f64,
        closed: bool,
        options: &Options,
    ) -> Drawable {
        let mut o = Self::prep(options);
        let outline = renderer::arc(x, y, width, height, start, stop, closed, true, &mut o);
        let mut paths = Vec::new();
        if closed && o.fill.is_some() {
            if o.fill_style == "solid" {
                let mut fo = o.clone();
                fo.disable_multi_stroke = true;
                let mut shape =
                    renderer::arc(x, y, width, height, start, stop, true, false, &mut fo);
                shape.op_set_type = OpSetType::FillPath;
                paths.push(shape);
                // Keep the shared PRNG state advanced consistently.
                o.randomizer = fo.randomizer;
            } else {
                paths.push(renderer::pattern_fill_arc(
                    x, y, width, height, start, stop, &mut o,
                ));
            }
        }
        if o.stroke != Options::NONE {
            paths.push(outline);
        }
        Self::d("arc", paths, o)
    }

    /// rough.js `curve`. Stroke + solid fill supported. (Hachure fill on curves
    /// is omitted; it requires the `points-on-curve` bezier sampler.)
    pub fn curve(&self, points: &[Point], options: &Options) -> Drawable {
        let mut o = Self::prep(options);
        let outline = renderer::curve(points, &mut o);
        let mut paths = Vec::new();
        if o.fill.is_some() && o.fill.as_deref() != Some(Options::NONE) && o.fill_style == "solid" {
            let mut fo = o.clone();
            fo.disable_multi_stroke = true;
            fo.roughness = if o.roughness != 0.0 {
                o.roughness + o.fill_shape_roughness_gain
            } else {
                0.0
            };
            let fill_shape = renderer::curve(points, &mut fo);
            o.randomizer = fo.randomizer;
            paths.push(OpSet::new(
                OpSetType::FillPath,
                merged_shape(fill_shape.ops),
            ));
        }
        if o.stroke != Options::NONE {
            paths.push(outline);
        }
        Self::d("curve", paths, o)
    }

    /// rough.js `path`. Stroke via `svgPath`; solid fill via the merged
    /// single-subpath shape; hachure fill via [`points_on_path`]'s polylines.
    ///
    /// The `simplification` option is not implemented.
    pub fn path(&self, d: &str, options: &Options) -> Drawable {
        let mut o = Self::prep(options);
        let mut paths = Vec::new();
        if d.is_empty() {
            return Self::d("path", paths, o);
        }
        // rough.js: d.replace(/\n/g,' ').replace(/(-\s)/g,'-') (the third
        // replace in rough.js is a no-op due to a quoting bug).
        let d_clean = d.replace('\n', " ").replace("- ", "-");

        let has_fill = match &o.fill {
            Some(f) => f != "transparent" && f != Options::NONE,
            None => false,
        };
        let has_stroke = o.stroke != Options::NONE;

        let sets = points_on_path(&d_clean, 1.0, (1.0 + o.roughness) / 2.0);
        let shape = renderer::svg_path(&d_clean, &mut o);

        if has_fill {
            if o.fill_style == "solid" {
                if sets.len() == 1 {
                    let mut fo = o.clone();
                    fo.disable_multi_stroke = true;
                    fo.roughness = if o.roughness != 0.0 {
                        o.roughness + o.fill_shape_roughness_gain
                    } else {
                        0.0
                    };
                    let fill_shape = renderer::svg_path(&d_clean, &mut fo);
                    o.randomizer = fo.randomizer;
                    paths.push(OpSet::new(
                        OpSetType::FillPath,
                        merged_shape(fill_shape.ops),
                    ));
                } else {
                    paths.push(solid_fill_polygon(&sets, &mut o));
                }
            } else {
                paths.push(renderer::pattern_fill_polygons(&sets, &mut o));
            }
        }

        if has_stroke {
            paths.push(shape);
        }

        Self::d("path", paths, o)
    }
}

/// rough.js `_mergedShape`: keep op 0, drop any subsequent `move` ops.
fn merged_shape(input: Vec<Op>) -> Vec<Op> {
    input
        .into_iter()
        .enumerate()
        .filter(|(i, op)| *i == 0 || op.op != OpType::Move)
        .map(|(_, op)| op)
        .collect()
}

/// `points-on-path`'s `pointsOnPath`: an SVG path as polylines, one per
/// subpath. Curves are split until flat within `tolerance`, then each polyline
/// is simplified to within `distance`.
fn points_on_path(d: &str, tolerance: f64, distance: f64) -> Vec<Vec<Point>> {
    let mut sets: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let mut start: Point = [0.0, 0.0];
    // Consecutive curves are sampled together.
    let mut curve: Vec<Point> = Vec::new();
    fn flush(curve: &mut Vec<Point>, current: &mut Vec<Point>, tolerance: f64) {
        if curve.len() >= 4 {
            current.extend(points_on_bezier_curves(curve, tolerance));
        }
        curve.clear();
    }
    for seg in normalize(&absolutize(&parse_path(d))) {
        let v = &seg.data;
        match seg.key {
            'M' => {
                flush(&mut curve, &mut current, tolerance);
                if !current.is_empty() {
                    sets.push(std::mem::take(&mut current));
                }
                start = [v[0], v[1]];
                current.push(start);
            }
            'L' => {
                flush(&mut curve, &mut current, tolerance);
                current.push([v[0], v[1]]);
            }
            'C' => {
                if curve.is_empty() {
                    curve.push(current.last().copied().unwrap_or(start));
                }
                curve.extend([[v[0], v[1]], [v[2], v[3]], [v[4], v[5]]]);
            }
            'Z' => {
                flush(&mut curve, &mut current, tolerance);
                current.push(start);
            }
            _ => {}
        }
    }
    flush(&mut curve, &mut current, tolerance);
    if !current.is_empty() {
        sets.push(current);
    }
    sets.iter()
        .map(|set| {
            let mut out = Vec::new();
            simplify(set, distance, &mut out);
            out
        })
        .collect()
}

/// `points-on-curve`'s `pointsOnBezierCurves` for a chain of cubic beziers
/// (`1 + 3n` points).
fn points_on_bezier_curves(points: &[Point], tolerance: f64) -> Vec<Point> {
    let mut out = Vec::new();
    for i in 0..(points.len() - 1) / 3 {
        let p = &points[i * 3..];
        split_bezier([p[0], p[1], p[2], p[3]], tolerance, &mut out);
    }
    out
}

/// `points-on-curve`'s `getPointsOnBezierCurveWithSplitting`.
fn split_bezier(p: [Point; 4], tolerance: f64, out: &mut Vec<Point>) {
    // A NaN flatness must not recurse forever.
    let flat = flatness(&p);
    if flat < tolerance || !flat.is_finite() {
        if out
            .last()
            .is_none_or(|&l| distance_sq(l, p[0]).sqrt() > 1.0)
        {
            out.push(p[0]);
        }
        out.push(p[3]);
        return;
    }
    let q1 = lerp(p[0], p[1], 0.5);
    let q2 = lerp(p[1], p[2], 0.5);
    let q3 = lerp(p[2], p[3], 0.5);
    let r1 = lerp(q1, q2, 0.5);
    let r2 = lerp(q2, q3, 0.5);
    let mid = lerp(r1, r2, 0.5);
    split_bezier([p[0], q1, r1, mid], tolerance, out);
    split_bezier([mid, r2, q3, p[3]], tolerance, out);
}

/// `points-on-curve`'s `flatness`.
fn flatness(p: &[Point; 4]) -> f64 {
    let axis = |i: usize| {
        let u = 3.0 * p[1][i] - 2.0 * p[0][i] - p[3][i];
        let v = 3.0 * p[2][i] - 2.0 * p[3][i] - p[0][i];
        (u * u).max(v * v)
    };
    axis(0) + axis(1)
}

/// `points-on-curve`'s `simplifyPoints` (Ramer-Douglas-Peucker).
fn simplify(points: &[Point], epsilon: f64, out: &mut Vec<Point>) {
    let (first, last) = (points[0], points[points.len() - 1]);
    let mut max_sq = 0.0;
    let mut max_at = 1;
    for (i, &p) in points.iter().enumerate().skip(1) {
        if i + 1 == points.len() {
            break;
        }
        let d = distance_to_segment_sq(p, first, last);
        if d > max_sq {
            max_sq = d;
            max_at = i;
        }
    }
    if max_sq.sqrt() > epsilon {
        simplify(&points[..=max_at], epsilon, out);
        simplify(&points[max_at..], epsilon, out);
    } else {
        if out.is_empty() {
            out.push(first);
        }
        out.push(last);
    }
}

fn distance_sq(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn distance_to_segment_sq(p: Point, v: Point, w: Point) -> f64 {
    let l2 = distance_sq(v, w);
    if l2 == 0.0 {
        return distance_sq(p, v);
    }
    let t = ((p[0] - v[0]) * (w[0] - v[0]) + (p[1] - v[1]) * (w[1] - v[1])) / l2;
    distance_sq(p, lerp(v, w, t.clamp(0.0, 1.0)))
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// rough.js `opsToPath`. `fixed_decimals` = `Some(n)` rounds each number to `n`
/// decimals (like rough.js when passed `fixedDecimals`); `None` uses full
/// precision (as rough.js `toPaths` does).
pub fn ops_to_path(op_set: &OpSet, fixed_decimals: Option<usize>) -> String {
    let mut path = String::new();
    for item in &op_set.ops {
        let d: Vec<f64> = match fixed_decimals {
            Some(n) => item.data.iter().map(|v| round_fixed(*v, n)).collect(),
            None => item.data.clone(),
        };
        match item.op {
            OpType::Move => {
                path.push_str(&format!("M{} {} ", fmt_num(d[0]), fmt_num(d[1])));
            }
            OpType::BCurveTo => {
                path.push_str(&format!(
                    "C{} {}, {} {}, {} {} ",
                    fmt_num(d[0]),
                    fmt_num(d[1]),
                    fmt_num(d[2]),
                    fmt_num(d[3]),
                    fmt_num(d[4]),
                    fmt_num(d[5]),
                ));
            }
            OpType::LineTo => {
                path.push_str(&format!("L{} {} ", fmt_num(d[0]), fmt_num(d[1])));
            }
        }
    }
    path.trim().to_string()
}

/// JS `+d.toFixed(n)` — round to `n` decimals then re-parse (drops trailing 0s).
fn round_fixed(d: f64, n: usize) -> f64 {
    format!("{:.*}", n, d).parse::<f64>().unwrap_or(d)
}

/// Format a number the way JS `${number}` (Number.prototype.toString) does for
/// the coordinate ranges rough.js emits: shortest round-trip, no trailing
/// `.0`, `-0` normalized to `0`, and exponent notation below 1e-6 or from
/// 1e21 on (`3.28e-14`, `1e+21`).
fn fmt_num(d: f64) -> String {
    let d = if d == 0.0 { 0.0 } else { d }; // normalize -0.0 -> 0
    let a = d.abs();
    if a != 0.0 && !(1e-6..1e21).contains(&a) {
        let e = format!("{:e}", d);
        return match e.split_once('e') {
            Some((m, x)) if !x.starts_with('-') => format!("{m}e+{x}"),
            _ => e,
        };
    }
    format!("{}", d)
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn straight_paths_keep_their_corners() {
        // Collinear points go; the closing point stays.
        let sets = points_on_path("M0,0 L5,0 L10,0 L10,10 Z", 1.0, 0.85);
        assert_eq!(
            sets,
            [vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 0.0]]]
        );
    }

    #[test]
    fn curves_are_sampled_onto_the_curve() {
        let sets = points_on_path("M-50,0 A50,50 0 0 1 50,0", 1.0, 0.85);
        assert_eq!(sets.len(), 1);
        assert!(sets[0].len() > 4);
        for p in &sets[0] {
            assert!(
                ((p[0] * p[0] + p[1] * p[1]).sqrt() - 50.0).abs() < 0.1,
                "{p:?}"
            );
        }
    }

    #[test]
    fn each_subpath_is_a_set() {
        assert_eq!(
            points_on_path("M0,0 M5,5 L9,9 M1,1 L2,2", 1.0, 0.85).len(),
            3
        );
    }
}

#[cfg(test)]
mod fmt_tests {
    #[test]
    fn fmt_num_uses_js_exponents() {
        assert_eq!(
            super::fmt_num(-3.2800750208310675e-14),
            "-3.2800750208310675e-14"
        );
        assert_eq!(super::fmt_num(1e21), "1e+21");
        assert_eq!(super::fmt_num(0.000001), "0.000001");
        assert_eq!(super::fmt_num(-0.0), "0");
    }
}
