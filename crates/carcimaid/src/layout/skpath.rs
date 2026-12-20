//! A path's bounding box as Chromium's `getBBox` measures it.
//!
//! Blink parses the path data in single precision, hands each elliptical arc
//! to Skia's `SkPath::arcTo`, which turns it into conic sections, and takes
//! the box from `SkPath::computeTightBounds`, which bounds each conic by its
//! extrema. All of it is `float` arithmetic, and a mindmap's layout depends on
//! the last bit of a node's size, so this follows those steps operation by
//! operation for the commands mermaid's cloud and bang shapes use (`M`, `L`,
//! `H`, `V`, `Z` and `a`/`A`, absolute or relative).

/// The tight bounds `(left, top, right, bottom)` of path data `d`.
pub fn tight_bounds(d: &str) -> Option<(f32, f32, f32, f32)> {
    let mut p = Parser {
        s: d.as_bytes(),
        i: 0,
    };
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    let mut add = |x: f32, y: f32| {
        bounds = Some(match bounds {
            None => (x, y, x, y),
            Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
        });
    };
    let (mut cx, mut cy) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    let mut cmd = b'M';
    loop {
        p.skip_ws();
        let Some(&c) = p.s.get(p.i) else { break };
        if c.is_ascii_alphabetic() {
            cmd = c;
            p.i += 1;
        } else if cmd == b'Z' || cmd == b'z' {
            return None;
        }
        match cmd {
            b'M' | b'm' | b'L' | b'l' => {
                let (mut x, mut y) = (p.number()?, p.number()?);
                if cmd.is_ascii_lowercase() {
                    x += cx;
                    y += cy;
                }
                if cmd == b'M' || cmd == b'm' {
                    sx = x;
                    sy = y;
                    cmd = if cmd == b'M' { b'L' } else { b'l' };
                }
                cx = x;
                cy = y;
                add(x, y);
            }
            b'H' | b'h' => {
                let x = p.number()?;
                cx = if cmd == b'h' { cx + x } else { x };
                add(cx, cy);
            }
            b'V' | b'v' => {
                let y = p.number()?;
                cy = if cmd == b'v' { cy + y } else { y };
                add(cx, cy);
            }
            b'Z' | b'z' => {
                cx = sx;
                cy = sy;
            }
            b'A' | b'a' => {
                let rx = p.number()?;
                let ry = p.number()?;
                let angle = p.number()?;
                let large = p.flag()?;
                let sweep = p.flag()?;
                let (mut x, mut y) = (p.number()?, p.number()?);
                if cmd == b'a' {
                    x += cx;
                    y += cy;
                }
                for (p0, p1, p2, w) in arc_to((cx, cy), rx, ry, angle, large, sweep, (x, y)) {
                    for (ex, ey) in conic_extremas(p0, p1, p2, w) {
                        add(ex, ey);
                    }
                    add(p2.0, p2.1);
                }
                cx = x;
                cy = y;
                add(x, y);
            }
            _ => return None,
        }
    }
    bounds
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while let Some(&c) = self.s.get(self.i) {
            if c == b',' || c.is_ascii_whitespace() {
                self.i += 1;
            } else {
                break;
            }
        }
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip_ws();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    /// Blink's `GenericParseNumber` at `float` precision: the integer part
    /// summed from the right, each decimal digit scaled by a running `0.1`.
    fn number(&mut self) -> Option<f32> {
        self.skip_ws();
        let s = self.s;
        let mut i = self.i;
        let mut sign = 1.0f32;
        if let Some(&c) = s.get(i) {
            if c == b'+' || c == b'-' {
                if c == b'-' {
                    sign = -1.0;
                }
                i += 1;
            }
        }
        let start = i;
        while s.get(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        let mut integer = 0.0f32;
        let mut multiplier = 1.0f32;
        for &c in s[start..i].iter().rev() {
            integer += multiplier * (c - b'0') as f32;
            multiplier *= 10.0;
        }
        let mut decimal = 0.0f32;
        let mut any = i > start;
        if s.get(i) == Some(&b'.') {
            i += 1;
            let mut frac = 1.0f32;
            while let Some(&c) = s.get(i).filter(|c| c.is_ascii_digit()) {
                frac *= 0.1;
                decimal += (c - b'0') as f32 * frac;
                i += 1;
                any = true;
            }
        }
        if !any {
            return None;
        }
        let mut number = integer + decimal;
        number *= sign;
        if matches!(s.get(i), Some(b'e') | Some(b'E'))
            && s.get(i + 1)
                .is_some_and(|c| c.is_ascii_digit() || *c == b'-' || *c == b'+')
        {
            i += 1;
            let mut esign = 1i32;
            if let Some(&c) = s.get(i) {
                if c == b'+' || c == b'-' {
                    if c == b'-' {
                        esign = -1;
                    }
                    i += 1;
                }
            }
            let mut exponent = 0i32;
            while let Some(&c) = s.get(i).filter(|c| c.is_ascii_digit()) {
                exponent = exponent
                    .saturating_mul(10)
                    .saturating_add((c - b'0') as i32);
                i += 1;
            }
            number *= 10f64.powi(esign * exponent) as f32;
        }
        self.i = i;
        Some(number)
    }
}

type Pt = (f32, f32);

const PI: f32 = std::f32::consts::PI;
const NEARLY_ZERO: f32 = 1.0 / 4096.0;

fn sin(v: f32) -> f32 {
    (v as f64).sin() as f32
}

fn cos(v: f32) -> f32 {
    (v as f64).cos() as f32
}

fn snap(v: f32) -> f32 {
    if v.abs() <= NEARLY_ZERO {
        0.0
    } else {
        v
    }
}

/// An affine `SkMatrix`: `x' = sx·x + kx·y + tx`, `y' = ky·x + sy·y + ty`.
#[derive(Clone, Copy)]
struct Matrix {
    sx: f32,
    kx: f32,
    ky: f32,
    sy: f32,
}

impl Matrix {
    /// `setRotate(degrees)`.
    fn rotate(degrees: f32) -> Matrix {
        let rad = degrees * (PI / 180.0);
        let (s, c) = (snap(sin(rad)), snap(cos(rad)));
        Matrix {
            sx: c,
            kx: -s,
            ky: s,
            sy: c,
        }
    }

    fn map(&self, (x, y): Pt) -> Pt {
        (
            x * self.sx + y * self.kx + 0.0,
            y * self.sy + x * self.ky + 0.0,
        )
    }

    /// `self · other` (`preConcat`), each entry `a·b + c·d` in double.
    fn pre_concat(&self, o: &Matrix) -> Matrix {
        let mam =
            |a: f32, b: f32, c: f32, d: f32| (a as f64 * b as f64 + c as f64 * d as f64) as f32;
        Matrix {
            sx: mam(self.sx, o.sx, self.kx, o.ky),
            kx: mam(self.sx, o.kx, self.kx, o.sy),
            ky: mam(self.ky, o.sx, self.sy, o.ky),
            sy: mam(self.ky, o.kx, self.sy, o.sy),
        }
    }
}

/// `SkPath::arcTo` (the SVG form): the conics `(start, control, end, w)`.
#[allow(clippy::too_many_arguments)]
fn arc_to(
    from: Pt,
    rx: f32,
    ry: f32,
    angle: f32,
    large: bool,
    sweep: bool,
    to: Pt,
) -> Vec<(Pt, Pt, Pt, f32)> {
    if rx == 0.0 || ry == 0.0 || from == to {
        return Vec::new();
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    let mid = ((from.0 - to.0) * 0.5, (from.1 - to.1) * 0.5);
    let tm = Matrix::rotate(-angle).map(mid);
    let (srx, sry) = (rx * rx, ry * ry);
    let (sqx, sqy) = (tm.0 * tm.0, tm.1 * tm.1);
    let mut radii_scale = sqx / srx + sqy / sry;
    if radii_scale > 1.0 {
        radii_scale = radii_scale.sqrt();
        rx *= radii_scale;
        ry *= radii_scale;
    }
    let scale = Matrix {
        sx: 1.0 / rx,
        kx: 0.0,
        ky: 0.0,
        sy: 1.0 / ry,
    };
    let to_unit = if angle == 0.0 {
        scale
    } else {
        scale.pre_concat(&Matrix::rotate(-angle))
    };
    let mut u0 = to_unit.map(from);
    let mut u1 = to_unit.map(to);
    let mut delta = (u1.0 - u0.0, u1.1 - u0.1);
    let d = delta.0 * delta.0 + delta.1 * delta.1;
    let mut scale_factor = (1.0 / d - 0.25).max(0.0).sqrt();
    // kCW is SVG's sweep 1.
    if !sweep != large {
        scale_factor = -scale_factor;
    }
    delta = (delta.0 * scale_factor, delta.1 * scale_factor);
    let mut center = ((u0.0 + u1.0) * 0.5, (u0.1 + u1.1) * 0.5);
    center = (center.0 - delta.1, center.1 + delta.0);
    u0 = (u0.0 - center.0, u0.1 - center.1);
    u1 = (u1.0 - center.0, u1.1 - center.1);
    let theta1 = (u0.1 as f64).atan2(u0.0 as f64) as f32;
    let theta2 = (u1.1 as f64).atan2(u1.0 as f64) as f32;
    let mut theta_arc = theta2 - theta1;
    if theta_arc < 0.0 && sweep {
        theta_arc += PI * 2.0;
    } else if theta_arc > 0.0 && !sweep {
        theta_arc -= PI * 2.0;
    }
    if theta_arc.abs() < PI / (1000.0 * 1000.0) {
        return Vec::new();
    }
    let rot = Matrix::rotate(angle);
    let from_unit = Matrix {
        sx: rot.sx * rx,
        ky: rot.ky * rx,
        kx: rot.kx * ry,
        sy: rot.sy * ry,
    };
    let segments = (theta_arc / (2.0 * PI / 3.0)).abs().ceil() as i32;
    let theta_width = theta_arc / segments as f32;
    let t = ((0.5 * theta_width) as f64).tan() as f32;
    if !t.is_finite() {
        return Vec::new();
    }
    let w = (0.5 + cos(theta_width) * 0.5).sqrt();
    let is_int = |v: f32| v == v.floor();
    let expect_integers = (PI / 2.0 - theta_width.abs()).abs() <= NEARLY_ZERO
        && is_int(rx)
        && is_int(ry)
        && is_int(to.0)
        && is_int(to.1);
    let mut out = Vec::new();
    let mut start = from;
    let mut start_theta = theta1;
    for i in 0..segments {
        let end_theta = start_theta + theta_width;
        let (s, c) = (snap(sin(end_theta)), snap(cos(end_theta)));
        let p1 = (c + center.0, s + center.1);
        let p0 = (p1.0 + t * s, p1.1 + -t * c);
        let mut m0 = from_unit.map(p0);
        let mut m1 = from_unit.map(p1);
        if expect_integers {
            m0 = (m0.0.round(), m0.1.round());
            m1 = (m1.0.round(), m1.1.round());
        }
        if i == segments - 1 {
            m1 = to;
        }
        out.push((start, m0, m1, w));
        start = m1;
        start_theta = end_theta;
    }
    out
}

/// `compute_conic_extremas`: the points where the conic peaks in x and y
/// (its end point, which Skia lists after them, is added by the caller).
fn conic_extremas(p0: Pt, p1: Pt, p2: Pt, w: f32) -> Vec<Pt> {
    let mut ts = Vec::new();
    if let Some(t) = find_extrema(p0.0, p1.0, p2.0, w) {
        ts.push(t);
    }
    if let Some(t) = find_extrema(p0.1, p1.1, p2.1, w) {
        ts.push(t);
    }
    // `SkConicCoeff`.
    let eval = |a0: f32, a1: f32, a2: f32, t: f32| {
        let p1w = a1 * w;
        let na = a2 - (p1w + p1w) + a0;
        let nb = (p1w - a0) + (p1w - a0);
        let numer = (na * t + nb) * t + a0;
        let db = (w - 1.0) + (w - 1.0);
        let da = 0.0 - db;
        let denom = (da * t + db) * t + 1.0;
        numer / denom
    };
    ts.into_iter()
        .map(|t| (eval(p0.0, p1.0, p2.0, t), eval(p0.1, p1.1, p2.1, t)))
        .collect()
}

/// `conic_find_extrema` along one axis.
fn find_extrema(a0: f32, a1: f32, a2: f32, w: f32) -> Option<f32> {
    let p20 = a2 - a0;
    let p10 = a1 - a0;
    let wp10 = w * p10;
    let a = w * p20 - p20;
    let b = p20 - 2.0 * wp10;
    let c = wp10;
    let roots = unit_quad_roots(a, b, c);
    if roots.len() == 1 {
        Some(roots[0])
    } else {
        None
    }
}

fn valid_unit_divide(mut numer: f32, mut denom: f32) -> Option<f32> {
    if numer < 0.0 {
        numer = -numer;
        denom = -denom;
    }
    if denom == 0.0 || numer == 0.0 || numer >= denom {
        return None;
    }
    let r = numer / denom;
    if r.is_nan() || r == 0.0 {
        return None;
    }
    Some(r)
}

/// `SkFindUnitQuadRoots`.
fn unit_quad_roots(a: f32, b: f32, c: f32) -> Vec<f32> {
    if a == 0.0 {
        return valid_unit_divide(-c, b).into_iter().collect();
    }
    let dr = b as f64 * b as f64 - 4.0 * a as f64 * c as f64;
    if dr < 0.0 {
        return Vec::new();
    }
    let r = dr.sqrt() as f32;
    if !r.is_finite() {
        return Vec::new();
    }
    let q = if b < 0.0 {
        -(b - r) / 2.0
    } else {
        -(b + r) / 2.0
    };
    let mut roots: Vec<f32> = Vec::new();
    roots.extend(valid_unit_divide(q, a));
    roots.extend(valid_unit_divide(c, q));
    if roots.len() == 2 {
        if roots[0] > roots[1] {
            roots.swap(0, 1);
        } else if roots[0] == roots[1] {
            roots.pop();
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_circle_bounds() {
        let b = tight_bounds("M0 0 a10,10 0 0,1 20,0").unwrap();
        assert_eq!(b.0, 0.0);
        assert_eq!(b.2, 20.0);
        assert!((b.1 + 10.0).abs() < 1e-4);
        assert_eq!(b.3, 0.0);
    }

    #[test]
    fn parses_numbers_like_blink() {
        let mut p = Parser {
            s: b" 19.470000000000002,-0.5e1",
            i: 0,
        };
        assert!((p.number().unwrap() - 19.47).abs() < 1e-5);
        assert_eq!(p.number().unwrap(), -5.0);
    }
}
