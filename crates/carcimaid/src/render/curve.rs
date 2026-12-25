//! Ports of the d3-shape curves mermaid draws edges with.

use super::{curve_basis, num};
use crate::ir::Curve;
use std::fmt::Write as _;

type Point = (f64, f64);

/// The path data of `curve` through `points`.
pub(super) fn path(curve: Curve, points: &[Point]) -> String {
    let mut d = Path::default();
    match *points {
        [] => return String::new(),
        [p] => return format!("M{},{}Z", num(p.0), num(p.1)),
        [a, ..] => d.start(a),
    }
    match curve {
        Curve::Basis => return curve_basis(points),
        // Rounding corners is mermaid's own, and not left to d3.
        Curve::Linear | Curve::Rounded => points[1..].iter().for_each(|&p| d.line(p)),
        Curve::Step => step(&mut d, points, 0.5),
        Curve::StepBefore => step(&mut d, points, 0.0),
        Curve::StepAfter => step(&mut d, points, 1.0),
        Curve::BumpX => {
            for w in points.windows(2) {
                let x = (w[0].0 + w[1].0) / 2.0;
                d.curve((x, w[0].1), (x, w[1].1), w[1]);
            }
        }
        Curve::BumpY => {
            for w in points.windows(2) {
                let y = (w[0].1 + w[1].1) / 2.0;
                d.curve((w[0].0, y), (w[1].0, y), w[1]);
            }
        }
        // With two points, the rest are straight.
        _ if points.len() == 2 => d.line(points[1]),
        Curve::Cardinal => cardinal(&mut d, points),
        Curve::CatmullRom => catmull_rom(&mut d, points),
        Curve::Natural => natural(&mut d, points),
        Curve::MonotoneX => monotone(&mut d, points),
        Curve::MonotoneY => {
            // The same, with x and y exchanged.
            let flip = |p: &Point| (p.1, p.0);
            let points: Vec<Point> = points.iter().map(flip).collect();
            d.flipped = true;
            monotone(&mut d, &points);
        }
    }
    d.data
}

#[derive(Default)]
struct Path {
    data: String,
    /// Write y for x and x for y.
    flipped: bool,
}

impl Path {
    fn start(&mut self, p: Point) {
        self.command('M', &[p]);
    }

    fn line(&mut self, p: Point) {
        self.command('L', &[p]);
    }

    fn curve(&mut self, c1: Point, c2: Point, p: Point) {
        self.command('C', &[c1, c2, p]);
    }

    fn command(&mut self, letter: char, points: &[Point]) {
        self.data.push(letter);
        for (i, &(x, y)) in points.iter().enumerate() {
            let (x, y) = if self.flipped { (y, x) } else { (x, y) };
            let comma = if i > 0 { "," } else { "" };
            let _ = write!(self.data, "{comma}{},{}", num(x), num(y));
        }
    }
}

/// `curveStep`, turning after the part `t` of the way to the next point.
fn step(d: &mut Path, points: &[Point], t: f64) {
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= 0.0 {
            d.line((a.0, b.1));
            d.line(b);
        } else {
            let x = a.0 * (1.0 - t) + b.0 * t;
            d.line((x, a.1));
            d.line((x, b.1));
        }
    }
    if t > 0.0 && t < 1.0 {
        d.line(points[points.len() - 1]);
    }
}

/// `curveCardinal`, with no tension.
fn cardinal(d: &mut Path, points: &[Point]) {
    let n = points.len();
    for i in 0..n - 1 {
        let (a, b) = (points[i], points[i + 1]);
        // The ends have no point beyond them; d3 repeats the one before.
        let before = if i == 0 { b } else { points[i - 1] };
        let after = if i + 2 == n { a } else { points[i + 2] };
        d.curve(
            (a.0 + (b.0 - before.0) / 6.0, a.1 + (b.1 - before.1) / 6.0),
            (b.0 + (a.0 - after.0) / 6.0, b.1 + (a.1 - after.1) / 6.0),
            b,
        );
    }
}

/// `curveCatmullRom`, centripetal (`alpha` 0.5).
fn catmull_rom(d: &mut Path, points: &[Point]) {
    let n = points.len();
    // The distance between points i and i + 1, and its square root.
    let gap = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        (a.0 - b.0).hypot(a.1 - b.1)
    };
    for i in 0..n - 1 {
        let (a, b) = (points[i], points[i + 1]);
        let (mut c1, mut c2) = (a, b);
        let (l12_2a, l12_a) = (gap(i), gap(i).sqrt());
        if i > 0 && gap(i - 1).sqrt() > 1e-12 {
            let p = points[i - 1];
            let (l01_2a, l01_a) = (gap(i - 1), gap(i - 1).sqrt());
            let k = 2.0 * l01_2a + 3.0 * l01_a * l12_a + l12_2a;
            let n = 3.0 * l01_a * (l01_a + l12_a);
            let at = |a: f64, b: f64, p: f64| (a * k - p * l12_2a + b * l01_2a) / n;
            c1 = (at(a.0, b.0, p.0), at(a.1, b.1, p.1));
        }
        if i + 2 < n && gap(i + 1).sqrt() > 1e-12 {
            let p = points[i + 2];
            let (l23_2a, l23_a) = (gap(i + 1), gap(i + 1).sqrt());
            let k = 2.0 * l23_2a + 3.0 * l23_a * l12_a + l12_2a;
            let m = 3.0 * l23_a * (l23_a + l12_a);
            let at = |a: f64, b: f64, p: f64| (b * k + a * l23_2a - p * l12_2a) / m;
            c2 = (at(a.0, b.0, p.0), at(a.1, b.1, p.1));
        }
        d.curve(c1, c2, b);
    }
}

/// `curveNatural`: a natural cubic spline.
fn natural(d: &mut Path, points: &[Point]) {
    let xs: Vec<f64> = points.iter().map(|p| p.0).collect();
    let ys: Vec<f64> = points.iter().map(|p| p.1).collect();
    let (x1, x2) = natural_controls(&xs);
    let (y1, y2) = natural_controls(&ys);
    for i in 0..points.len() - 1 {
        d.curve((x1[i], y1[i]), (x2[i], y2[i]), points[i + 1]);
    }
}

/// The first and second control points of each segment, in one dimension.
fn natural_controls(x: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = x.len() - 1;
    let (mut a, mut b, mut r) = (vec![1.0; n], vec![4.0; n], vec![0.0; n]);
    for i in 0..n {
        r[i] = 4.0 * x[i] + 2.0 * x[i + 1];
    }
    (a[0], b[0], r[0]) = (0.0, 2.0, x[0] + 2.0 * x[1]);
    (a[n - 1], b[n - 1], r[n - 1]) = (2.0, 7.0, 8.0 * x[n - 1] + x[n]);
    for i in 1..n {
        let m = a[i] / b[i - 1];
        b[i] -= m;
        r[i] -= m * r[i - 1];
    }
    a[n - 1] = r[n - 1] / b[n - 1];
    for i in (0..n - 1).rev() {
        a[i] = (r[i] - a[i + 1]) / b[i];
    }
    b[n - 1] = (x[n] + a[n - 1]) / 2.0;
    for i in 0..n - 1 {
        b[i] = 2.0 * x[i + 1] - a[i + 1];
    }
    (a, b)
}

/// `curveMonotoneX`: a cubic that does not overshoot in y.
fn monotone(d: &mut Path, points: &[Point]) {
    // d3 skips repeated points.
    let mut points = points.to_vec();
    points.dedup();
    let n = points.len();
    if n < 3 {
        points[1..].iter().for_each(|&p| d.line(p));
        return;
    }
    let mut slopes = vec![0.0; n];
    for i in 1..n - 1 {
        slopes[i] = inner_slope(points[i - 1], points[i], points[i + 1]);
    }
    let end_slope = |a: Point, b: Point, other: f64| {
        let h = b.0 - a.0;
        if h == 0.0 {
            other
        } else {
            (3.0 * (b.1 - a.1) / h - other) / 2.0
        }
    };
    slopes[0] = end_slope(points[0], points[1], slopes[1]);
    slopes[n - 1] = end_slope(points[n - 2], points[n - 1], slopes[n - 2]);
    for i in 0..n - 1 {
        let (a, b) = (points[i], points[i + 1]);
        let dx = (b.0 - a.0) / 3.0;
        d.curve(
            (a.0 + dx, a.1 + dx * slopes[i]),
            (b.0 - dx, b.1 - dx * slopes[i + 1]),
            b,
        );
    }
}

/// The slope at `b`, between `a` and `c`.
fn inner_slope(a: Point, b: Point, c: Point) -> f64 {
    let (h0, h1) = (b.0 - a.0, c.0 - b.0);
    // The sign of a zero step matters when dividing by it.
    let divisor = |h: f64, other: f64| match h == 0.0 {
        true if other < 0.0 => -0.0,
        true => 0.0,
        false => h,
    };
    let s0 = (b.1 - a.1) / divisor(h0, h1);
    let s1 = (c.1 - b.1) / divisor(h1, h0);
    let p = (s0 * h1 + s1 * h0) / (h0 + h1);
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    let least = s0.abs().min(s1.abs()).min(0.5 * p.abs());
    let slope = (sign(s0) + sign(s1)) * least;
    // (`f64::min` ignores a NaN; JavaScript's does not.)
    if s0.is_nan() || s1.is_nan() || p.is_nan() || slope.is_nan() {
        0.0
    } else {
        slope
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINTS: [Point; 4] = [(0.0, 0.0), (10.0, 20.0), (30.0, 20.0), (40.0, 50.0)];

    // Expected values are d3-shape's own.
    const ALL: [(Curve, &str); 11] = [
        (Curve::BumpX, "M0,0C5,0,5,20,10,20C20,20,20,20,30,20C35,20,35,50,40,50"),
        (Curve::BumpY, "M0,0C0,10,10,10,10,20C10,20,30,20,30,20C30,35,40,35,40,50"),
        (Curve::Cardinal, "M0,0C0,0,5,16.667,10,20C15,23.333,25,15,30,20C35,25,40,50,40,50"),
        (Curve::CatmullRom, "M0,0C0,0,4.757,16.76,10,20C14.959,23.065,25.112,16.477,30,20C36.146,24.43,40,50,40,50"),
        (Curve::Linear, "M0,0L10,20L30,20L40,50"),
        (Curve::MonotoneX, "M0,0C3.333,10,6.667,20,10,20C16.667,20,23.333,20,30,20C33.333,20,36.667,35,40,50"),
        (Curve::MonotoneY, "M0,0C1.667,6.667,3.333,13.333,10,20C10,20,30,20,30,20C36.667,30,38.333,40,40,50"),
        (Curve::Natural, "M0,0C2.222,9.111,4.444,18.222,10,20C15.556,21.778,24.444,16.222,30,20C35.556,23.778,37.778,36.889,40,50"),
        (Curve::Step, "M0,0L5,0L5,20L20,20L20,20L35,20L35,50L40,50"),
        (Curve::StepAfter, "M0,0L10,0L10,20L30,20L30,20L40,20L40,50"),
        (Curve::StepBefore, "M0,0L0,20L10,20L10,20L30,20L30,50L40,50"),
    ];

    #[test]
    fn curves_match_d3() {
        for (curve, d) in ALL {
            assert_eq!(path(curve, &POINTS), d, "{curve:?}");
        }
    }
}
