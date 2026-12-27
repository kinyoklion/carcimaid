//! The circle layout of [venn.js](https://github.com/upsetjs/venn.js) 2.0,
//! which mermaid's venn renderer calls: a port of its `layout.js` and
//! `circleintersection.js`, of the text placement of its `diagram.js`, and of
//! the minimizers it takes from [fmin](https://github.com/benfred/fmin)
//! (Nelder–Mead, conjugate gradient and bisection).
//!
//! The circles' areas are the sets' sizes. They are placed greedily, then
//! moved to bring the overlaps' areas as near as possible to the unions'
//! sizes. The arithmetic follows the original operation by operation, since
//! the minimizers stop at a tolerance and so end up where the rounding takes
//! them.
//!
//! Sets are numbered in the order JavaScript lists an object's keys, which
//! is the order venn.js visits them in (see [`Names`]).

use std::f64::consts::PI;

use crate::fdlibm::{acos, atan2};
use crate::parser::git::V8Random;

const SMALL: f64 = 1e-10;

/// A set (one member) or an intersection, with its area.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Area {
    pub sets: Vec<usize>,
    pub size: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Circle {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

/// The circles of a solution by set number, in the order the object holding
/// them lists its keys.
pub(super) type Circles = Vec<(usize, Circle)>;

/// Whether an object lists `name` before its other keys, by value: the
/// decimal spelling of an array index.
fn array_index(name: &str) -> Option<u32> {
    let n: u32 = name.parse().ok()?;
    (n != u32::MAX && n.to_string() == name).then_some(n)
}

/// The distinct set names, numbered in key order.
#[derive(Debug, Clone, Default)]
pub(super) struct Names {
    names: Vec<String>,
    /// How many of them, at the front, are array indices.
    indices: usize,
}

impl Names {
    pub fn new<'a>(names: impl Iterator<Item = &'a str>) -> Names {
        let mut distinct: Vec<String> = Vec::new();
        for n in names {
            if !distinct.iter().any(|d| d == n) {
                distinct.push(n.to_string());
            }
        }
        distinct.sort_by_key(|n| array_index(n).map_or((1, 0), |i| (0, i)));
        let indices = distinct.iter().filter(|n| array_index(n).is_some()).count();
        Names {
            names: distinct,
            indices,
        }
    }

    pub fn number(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// `circles` in key order, after they were assigned to an object in the
    /// order given.
    fn key_order(&self, mut circles: Circles) -> Circles {
        circles.sort_by_key(|&(id, _)| if id < self.indices { id } else { self.indices });
        circles
    }
}

/// `Array.prototype.sort` with a comparator returning `order`; a `NaN`
/// counts as equal, so this must not rely on a consistent order.
fn js_sort<T>(v: &mut [T], order: impl Fn(&T, &T) -> f64) {
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && order(&v[j - 1], &v[j]) > 0.0 {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// `Math.max`, for which a `NaN` wins.
pub(super) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min`, for which a `NaN` wins.
pub(super) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

// fmin

/// `bisect(f, a, b)`: a zero of `f`, whose values at `a` and `b` have
/// opposite signs.
fn bisect(f: impl Fn(f64) -> f64, mut a: f64, b: f64) -> Result<f64, String> {
    let (fa, fb) = (f(a), f(b));
    let mut delta = b - a;
    if fa * fb > 0.0 {
        return Err("Initial bisect points must have opposite signs".into());
    }
    if fa == 0.0 {
        return Ok(a);
    }
    if fb == 0.0 {
        return Ok(b);
    }
    for _ in 0..100 {
        delta /= 2.0;
        let mid = a + delta;
        let fmid = f(mid);
        if fmid * fa >= 0.0 {
            a = mid;
        }
        if delta.abs() < 1e-10 || fmid == 0.0 {
            return Ok(mid);
        }
    }
    Ok(a + delta)
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).fold(0.0, |sum, (a, b)| sum + a * b)
}

fn norm2(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

/// `w1 * v1 + w2 * v2`
fn weighted_sum(w1: f64, v1: &[f64], w2: f64, v2: &[f64]) -> Vec<f64> {
    v1.iter().zip(v2).map(|(a, b)| w1 * a + w2 * b).collect()
}

/// `nelderMead(f, x0)`: the downhill simplex method. The two tolerances are
/// `minErrorDelta` for the value and for the position.
fn nelder_mead(
    f: impl Fn(&[f64]) -> f64,
    x0: &[f64],
    max_iterations: usize,
    (min_error_delta, min_tolerance): (f64, f64),
) -> Vec<f64> {
    struct Point {
        x: Vec<f64>,
        fx: f64,
    }
    let at = |x: Vec<f64>| Point { fx: f(&x), x };
    let n = x0.len();
    let mut simplex = vec![at(x0.to_vec())];
    for i in 0..n {
        let mut x = x0.to_vec();
        x[i] = if x[i] != 0.0 && !x[i].is_nan() {
            x[i] * 1.05
        } else {
            0.001
        };
        simplex.push(at(x));
    }
    let order = |a: &Point, b: &Point| a.fx - b.fx;

    for _ in 0..max_iterations {
        js_sort(&mut simplex, order);
        let mut max_diff = 0.0;
        for i in 0..n {
            max_diff = js_max(max_diff, (simplex[0].x[i] - simplex[1].x[i]).abs());
        }
        if (simplex[0].fx - simplex[n].fx).abs() < min_error_delta && max_diff < min_tolerance {
            break;
        }

        // The centroid of all but the worst point.
        let centroid: Vec<f64> = (0..n)
            .map(|i| simplex[..n].iter().fold(0.0, |sum, p| sum + p.x[i]) / n as f64)
            .collect();
        let toward = |w1: f64, w2: f64, p: &Point| at(weighted_sum(w1, &centroid, w2, &p.x));

        // Reflect the worst point past the centroid.
        let reflected = toward(2.0, -1.0, &simplex[n]);
        if reflected.fx < simplex[0].fx {
            let expanded = toward(3.0, -2.0, &simplex[n]);
            simplex[n] = if expanded.fx < reflected.fx {
                expanded
            } else {
                reflected
            };
        } else if reflected.fx >= simplex[n - 1].fx {
            let inside = reflected.fx > simplex[n].fx;
            let (contracted, limit) = if inside {
                (toward(0.5, 0.5, &simplex[n]), simplex[n].fx)
            } else {
                (toward(1.5, -0.5, &simplex[n]), reflected.fx)
            };
            if contracted.fx < limit {
                simplex[n] = contracted;
            } else {
                for i in 1..=n {
                    simplex[i] = at(weighted_sum(0.5, &simplex[0].x, 0.5, &simplex[i].x));
                }
            }
        } else {
            simplex[n] = reflected;
        }
    }
    js_sort(&mut simplex, order);
    simplex.swap_remove(0).x
}

/// A point of the conjugate gradient method: its value and gradient.
#[derive(Debug, Clone)]
struct Slope {
    x: Vec<f64>,
    fx: f64,
    fxprime: Vec<f64>,
}

/// `wolfeLineSearch`: a step along `pk` that satisfies the Wolfe conditions
/// (0 when there is none), and the point it leads to.
fn wolfe_line_search(
    f: &impl Fn(&[f64]) -> (f64, Vec<f64>),
    pk: &[f64],
    current: &Slope,
    next: &mut Slope,
    a: f64,
) -> f64 {
    const C1: f64 = 1e-6;
    const C2: f64 = 0.1;
    let phi0 = current.fx;
    let phi_prime0 = dot(&current.fxprime, pk);
    let mut step = |a: f64| {
        let x = weighted_sum(1.0, &current.x, a, pk);
        let (fx, fxprime) = f(&x);
        *next = Slope { x, fx, fxprime };
        (fx, dot(&next.fxprime, pk))
    };
    let zoom = |step: &mut dyn FnMut(f64) -> (f64, f64), mut lo: f64, mut high: f64, phi_lo| {
        let mut phi_lo: f64 = phi_lo;
        for _ in 0..16 {
            let a = (lo + high) / 2.0;
            let (phi, phi_prime) = step(a);
            if phi > phi0 + C1 * a * phi_prime0 || phi >= phi_lo {
                high = a;
            } else {
                if phi_prime.abs() <= -C2 * phi_prime0 {
                    return a;
                }
                if phi_prime * (high - lo) >= 0.0 {
                    high = lo;
                }
                lo = a;
                phi_lo = phi;
            }
        }
        0.0
    };

    let mut a = if a == 0.0 || a.is_nan() { 1.0 } else { a };
    let mut a0 = 0.0;
    let mut phi_old = phi0;
    for iteration in 0..10 {
        let (phi, phi_prime) = step(a);
        if phi > phi0 + C1 * a * phi_prime0 || (iteration > 0 && phi >= phi_old) {
            return zoom(&mut step, a0, a, phi_old);
        }
        if phi_prime.abs() <= -C2 * phi_prime0 {
            return a;
        }
        if phi_prime >= 0.0 {
            return zoom(&mut step, a, a0, phi);
        }
        phi_old = phi;
        a0 = a;
        a *= 2.0;
    }
    a
}

/// `conjugateGradient(f, initial)`, where `f` gives a value and its gradient.
fn conjugate_gradient(
    f: impl Fn(&[f64]) -> (f64, Vec<f64>),
    initial: Vec<f64>,
    max_iterations: usize,
) -> Slope {
    let (fx, fxprime) = f(&initial);
    let mut current = Slope {
        x: initial,
        fx,
        fxprime,
    };
    let mut next = current.clone();
    let downhill = |s: &Slope| -> Vec<f64> { s.fxprime.iter().map(|v| -v).collect() };
    let mut pk = downhill(&current);
    let mut a = 1.0;
    for _ in 0..max_iterations {
        a = wolfe_line_search(&f, &pk, &current, &mut next, a);
        if a == 0.0 || a.is_nan() {
            // No such step: start again from the gradient.
            pk = downhill(&current);
        } else {
            // The Polak–Ribière update of the direction.
            let yk = weighted_sum(1.0, &next.fxprime, -1.0, &current.fxprime);
            let delta = dot(&current.fxprime, &current.fxprime);
            let beta = js_max(0.0, dot(&yk, &next.fxprime) / delta);
            pk = weighted_sum(beta, &pk, -1.0, &next.fxprime);
            std::mem::swap(&mut current, &mut next);
        }
        if norm2(&current.fxprime) <= 1e-5 {
            break;
        }
    }
    current
}

// circleintersection.js

pub(super) fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt()
}

impl Circle {
    fn centre(&self) -> (f64, f64) {
        (self.x, self.y)
    }

    /// The distance between two circles' centres.
    fn to(&self, o: &Circle) -> f64 {
        distance(self.centre(), o.centre())
    }
}

/// The area of a circle's segment `width` deep.
fn circle_area(r: f64, width: f64) -> f64 {
    r * r * acos(1.0 - width / r) - (r - width) * (width * (2.0 * r - width)).sqrt()
}

/// The overlap of two circles `d` apart.
fn circle_overlap(r1: f64, r2: f64, d: f64) -> f64 {
    if d >= r1 + r2 {
        return 0.0;
    }
    if d <= (r1 - r2).abs() {
        return PI * js_min(r1, r2) * js_min(r1, r2);
    }
    let w1 = r1 - (d * d - r2 * r2 + r1 * r1) / (2.0 * d);
    let w2 = r2 - (d * d - r1 * r1 + r2 * r2) / (2.0 * d);
    circle_area(r1, w1) + circle_area(r2, w2)
}

/// Where two circles cross.
fn circle_circle_intersection(c1: &Circle, c2: &Circle) -> Option<[(f64, f64); 2]> {
    let d = c1.to(c2);
    let (r1, r2) = (c1.radius, c2.radius);
    if d >= r1 + r2 || d <= (r1 - r2).abs() {
        return None;
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).sqrt();
    let x0 = c1.x + (a * (c2.x - c1.x)) / d;
    let y0 = c1.y + (a * (c2.y - c1.y)) / d;
    let rx = -(c2.y - c1.y) * (h / d);
    let ry = -(c2.x - c1.x) * (h / d);
    Some([(x0 + rx, y0 - ry), (x0 - rx, y0 + ry)])
}

fn centre_of(points: &[(f64, f64)]) -> (f64, f64) {
    let (x, y) = points
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.0, y + p.1));
    (x / points.len() as f64, y / points.len() as f64)
}

/// An arc of the outline of an intersection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Arc {
    pub circle: Circle,
    width: f64,
    pub p1: (f64, f64),
    pub p2: (f64, f64),
    pub large: bool,
}

/// The area common to all `circles`, and its outline.
pub(super) fn intersection_area(circles: &[Circle]) -> (f64, Vec<Arc>) {
    struct Point {
        at: (f64, f64),
        parents: [usize; 2],
        angle: f64,
    }
    // The crossings that lie within every circle.
    let mut inner: Vec<Point> = Vec::new();
    for i in 0..circles.len() {
        for j in i + 1..circles.len() {
            for at in circle_circle_intersection(&circles[i], &circles[j])
                .into_iter()
                .flatten()
            {
                if circles
                    .iter()
                    .all(|c| distance(at, c.centre()) < c.radius + SMALL)
                {
                    inner.push(Point {
                        at,
                        parents: [i, j],
                        angle: 0.0,
                    });
                }
            }
        }
    }

    let mut arc_area = 0.0;
    let mut polygon_area = 0.0;
    let mut arcs: Vec<Arc> = Vec::new();
    if inner.len() > 1 {
        // Going round the crossings by their angle from the middle.
        let points: Vec<_> = inner.iter().map(|p| p.at).collect();
        let centre = centre_of(&points);
        for p in &mut inner {
            p.angle = atan2(p.at.0 - centre.0, p.at.1 - centre.1);
        }
        js_sort(&mut inner, |a, b| b.angle - a.angle);

        let mut p2 = &inner[inner.len() - 1];
        for p1 in &inner {
            polygon_area += (p2.at.0 + p1.at.0) * (p1.at.1 - p2.at.1);
            let mid = ((p1.at.0 + p2.at.0) / 2.0, (p1.at.1 + p2.at.1) / 2.0);
            let mut arc: Option<Arc> = None;
            for parent in p1.parents.iter().filter(|p| p2.parents.contains(p)) {
                let circle = circles[*parent];
                let a1 = atan2(p1.at.0 - circle.x, p1.at.1 - circle.y);
                let a2 = atan2(p2.at.0 - circle.x, p2.at.1 - circle.y);
                let mut diff = a2 - a1;
                if diff < 0.0 {
                    diff += 2.0 * PI;
                }
                // The arc's depth, at the angle halfway along it.
                let a = a2 - diff / 2.0;
                let top = (
                    circle.x + circle.radius * a.sin(),
                    circle.y + circle.radius * a.cos(),
                );
                let mut width = distance(mid, top);
                if width > circle.radius * 2.0 {
                    width = circle.radius * 2.0;
                }
                if arc.is_none_or(|arc| arc.width > width) {
                    arc = Some(Arc {
                        circle,
                        width,
                        p1: p1.at,
                        p2: p2.at,
                        large: width > circle.radius,
                    });
                }
            }
            if let Some(arc) = arc {
                arcs.push(arc);
                arc_area += circle_area(arc.circle.radius, arc.width);
                p2 = p1;
            }
        }
    } else if let Some(&first) = circles.first() {
        // Disjoint, or the smallest circle is inside all the others.
        let smallest =
            circles[1..].iter().fold(
                first,
                |small, c| {
                    if c.radius < small.radius {
                        *c
                    } else {
                        small
                    }
                },
            );
        let disjoint = circles
            .iter()
            .any(|c| c.to(&smallest) > (smallest.radius - c.radius).abs());
        if !disjoint {
            let Circle { x, y, radius } = smallest;
            arc_area = radius * radius * PI;
            arcs.push(Arc {
                circle: smallest,
                width: radius * 2.0,
                p1: (x, y + radius),
                p2: (x - SMALL, y + radius),
                large: true,
            });
        }
    }
    polygon_area /= 2.0;
    (arc_area + polygon_area, arcs)
}

// layout.js

/// How far apart two circles must be to overlap by `overlap`.
fn distance_from_intersect_area(r1: f64, r2: f64, overlap: f64) -> Result<f64, String> {
    if js_min(r1, r2) * js_min(r1, r2) * PI <= overlap + SMALL {
        return Ok((r1 - r2).abs());
    }
    bisect(|d| circle_overlap(r1, r2, d) - overlap, 0.0, r1 + r2)
}

/// `areas` and an empty intersection for each pair of sets without one.
fn add_missing_areas(areas: &[Area], names: &Names) -> Vec<Area> {
    let mut out = areas.to_vec();
    let mut ids: Vec<usize> = areas
        .iter()
        .filter(|a| a.sets.len() == 1)
        .map(|a| a.sets[0])
        .collect();
    let pairs: std::collections::HashSet<(usize, usize)> = areas
        .iter()
        .filter(|a| a.sets.len() == 2)
        .flat_map(|a| [(a.sets[0], a.sets[1]), (a.sets[1], a.sets[0])])
        .collect();
    let key = |id: &usize| names.names[*id].encode_utf16();
    ids.sort_by(|a, b| key(a).cmp(key(b)));
    for (i, &a) in ids.iter().enumerate() {
        for &b in &ids[i + 1..] {
            if !pairs.contains(&(a, b)) {
                out.push(Area {
                    sets: vec![a, b],
                    size: 0.0,
                });
            }
        }
    }
    out
}

/// `lossFunction`: how far the overlaps are from their sizes, squared.
fn loss(circles: &[Circle], areas: &[Area]) -> f64 {
    let mut output = 0.0;
    for area in areas {
        let overlap = match area.sets[..] {
            [_] => continue,
            [a, b] => {
                let (a, b) = (&circles[a], &circles[b]);
                circle_overlap(a.radius, b.radius, a.to(b))
            }
            _ => {
                let circles: Vec<Circle> = area.sets.iter().map(|&s| circles[s]).collect();
                intersection_area(&circles).0
            }
        };
        output += (overlap - area.size) * (overlap - area.size);
    }
    output
}

fn radius_of(size: f64) -> f64 {
    (size / PI).sqrt()
}

/// `greedyLayout`: place the sets one by one, the most overlapped first,
/// each at the best of the positions its overlaps suggest.
fn greedy_layout(areas: &[Area], sets: usize) -> Result<Vec<Circle>, String> {
    struct Overlap {
        set: usize,
        size: f64,
        weight: f64,
    }
    let mut circles = vec![Circle::default(); sets];
    let mut sizes = vec![0.0; sets];
    for area in areas.iter().filter(|a| a.sets.len() == 1) {
        let set = area.sets[0];
        sizes[set] = area.size;
        circles[set] = Circle {
            x: 1e10,
            y: 1e10,
            radius: radius_of(area.size),
        };
    }
    let pairs: Vec<Area> = areas
        .iter()
        .filter(|a| a.sets.len() == 2)
        .cloned()
        .collect();
    let mut overlaps: Vec<Vec<Overlap>> = (0..sets).map(|_| Vec::new()).collect();
    for Area { sets, size } in &pairs {
        let (left, right) = (sets[0], sets[1]);
        let size = *size;
        // A set inside another is not positioned early for that.
        let inside = size + SMALL >= js_min(sizes[left], sizes[right]);
        let weight = if inside { 0.0 } else { 1.0 };
        overlaps[left].push(Overlap {
            set: right,
            size,
            weight,
        });
        overlaps[right].push(Overlap {
            set: left,
            size,
            weight,
        });
    }
    let mut most: Vec<(usize, f64)> = overlaps
        .iter()
        .map(|o| o.iter().fold(0.0, |sum, o| sum + o.size * o.weight))
        .enumerate()
        .collect();
    js_sort(&mut most, |a, b| b.1 - a.1);

    let mut positioned = vec![false; sets];
    for (i, &(index, _)) in most.iter().enumerate() {
        if i == 0 {
            circles[index].x = 0.0;
            circles[index].y = 0.0;
            positioned[index] = true;
            continue;
        }
        let mut overlap: Vec<&Overlap> = overlaps[index]
            .iter()
            .filter(|o| positioned[o.set])
            .collect();
        js_sort(&mut overlap, |a, b| b.size - a.size);

        let radius = circles[index].radius;
        let mut around: Vec<Circle> = Vec::with_capacity(overlap.len());
        for o in &overlap {
            let c = circles[o.set];
            around.push(Circle {
                radius: distance_from_intersect_area(radius, c.radius, o.size)?,
                ..c
            });
        }
        let mut points = Vec::new();
        for (j, p1) in around.iter().enumerate() {
            let d1 = p1.radius;
            points.push((p1.x + d1, p1.y));
            points.push((p1.x - d1, p1.y));
            points.push((p1.x, p1.y + d1));
            points.push((p1.x, p1.y - d1));
            for p2 in &around[j + 1..] {
                points.extend(circle_circle_intersection(p1, p2).into_iter().flatten());
            }
        }
        let mut best_loss = 1e50;
        let mut best = *points
            .first()
            .ok_or("ERROR: missing pairwise overlap information")?;
        for point in points {
            (circles[index].x, circles[index].y) = point;
            let local = loss(&circles, &pairs);
            if local < best_loss {
                best_loss = local;
                best = point;
            }
        }
        (circles[index].x, circles[index].y) = best;
        positioned[index] = true;
    }
    Ok(circles)
}

/// `constrainedMDSLayout`: multidimensional scaling of the distances the
/// overlaps ask for, the best of ten runs from random positions.
fn constrained_mds_layout(
    areas: &[Area],
    sets: usize,
    rng: &mut V8Random,
) -> Result<Vec<Circle>, String> {
    // A set given twice has a row for each, the last of which the overlaps
    // go by.
    let rows: Vec<&Area> = areas.iter().filter(|a| a.sets.len() == 1).collect();
    let n = rows.len();
    let mut row_of = vec![0; sets];
    for (row, area) in rows.iter().enumerate() {
        row_of[area.sets[0]] = row;
    }

    // `getDistanceMatrices`; the constraint is 1 for a subset and -1 for
    // disjoint sets.
    let mut distances = vec![vec![0.0; n]; n];
    let mut constraints = vec![vec![0; n]; n];
    for area in areas.iter().filter(|a| a.sets.len() == 2) {
        let (left, right) = (row_of[area.sets[0]], row_of[area.sets[1]]);
        let (s1, s2) = (rows[left].size, rows[right].size);
        let d = distance_from_intersect_area(radius_of(s1), radius_of(s2), area.size)?;
        distances[left][right] = d;
        distances[right][left] = d;
        let c = if area.size + 1e-10 >= js_min(s1, s2) {
            1
        } else if area.size <= 1e-10 {
            -1
        } else {
            0
        };
        constraints[left][right] = c;
        constraints[right][left] = c;
    }
    let norms: Vec<f64> = distances.iter().map(|row| norm2(row)).collect();
    let norm = norm2(&norms) / n as f64;
    for d in distances.iter_mut().flatten() {
        *d /= norm;
    }

    // `constrainedMDSGradient`
    let gradient = |x: &[f64]| {
        let mut prime = vec![0.0; x.len()];
        let mut loss = 0.0;
        for i in 0..n {
            let (xi, yi) = (x[2 * i], x[2 * i + 1]);
            for j in i + 1..n {
                let (xj, yj) = (x[2 * j], x[2 * j + 1]);
                let (dij, constraint) = (distances[i][j], constraints[i][j]);
                let squared = (xj - xi) * (xj - xi) + (yj - yi) * (yj - yi);
                let distance = squared.sqrt();
                let delta = squared - dij * dij;
                if (constraint > 0 && distance <= dij) || (constraint < 0 && distance >= dij) {
                    continue;
                }
                loss += 2.0 * delta * delta;
                prime[2 * i] += 4.0 * delta * (xi - xj);
                prime[2 * i + 1] += 4.0 * delta * (yi - yj);
                prime[2 * j] += 4.0 * delta * (xj - xi);
                prime[2 * j + 1] += 4.0 * delta * (yj - yi);
            }
        }
        (loss, prime)
    };
    let mut best: Option<Slope> = None;
    for _ in 0..10 {
        let initial = (0..n * 2).map(|_| rng.next_f64()).collect();
        let current = conjugate_gradient(gradient, initial, MAX_ITERATIONS);
        if best.as_ref().is_none_or(|b| current.fx < b.fx) {
            best = Some(current);
        }
    }
    let positions = best.map(|b| b.x).unwrap_or_default();

    let mut circles = vec![Circle::default(); sets];
    for (i, row) in rows.iter().enumerate() {
        circles[row.sets[0]] = Circle {
            x: positions[2 * i] * norm,
            y: positions[2 * i + 1] * norm,
            radius: radius_of(row.size),
        };
    }
    Ok(circles)
}

const MAX_ITERATIONS: usize = 500;

/// `venn`: circles whose overlaps are about the sizes of `areas`.
///
/// `Math.random` places the first guess of larger diagrams, so `rng` replays
/// it.
pub(super) fn venn(
    areas: &[Area],
    names: &Names,
    rng: &mut V8Random,
) -> Result<Vec<Circle>, String> {
    let sets = names.names.len();
    let areas = add_missing_areas(areas, names);
    let mut circles = greedy_layout(&areas, sets)?;
    if areas.len() >= 8 {
        let constrained = constrained_mds_layout(&areas, sets, rng)?;
        if loss(&constrained, &areas) + 1e-8 < loss(&circles, &areas) {
            circles = constrained;
        }
    }
    let place = |x: &[f64]| -> Vec<Circle> {
        circles
            .iter()
            .zip(x.chunks(2))
            .map(|(c, p)| Circle {
                x: p[0],
                y: p[1],
                radius: c.radius,
            })
            .collect()
    };
    let initial: Vec<f64> = circles.iter().flat_map(|c| [c.x, c.y]).collect();
    let solution = nelder_mead(
        |x| loss(&place(x), &areas),
        &initial,
        MAX_ITERATIONS,
        (1e-6, 1e-5),
    );
    Ok(place(&solution))
}

/// `orientateCircles`: the largest circle at the origin, the second largest
/// to its right and the third below them.
fn orientate(circles: &mut Circles) {
    const ORIENTATION: f64 = PI / 2.0;
    js_sort(circles, |a, b| b.1.radius - a.1.radius);
    if let Some(&(_, largest)) = circles.first() {
        for (_, c) in circles.iter_mut() {
            c.x -= largest.x;
            c.y -= largest.y;
        }
    }
    if let [(_, a), (_, b)] = &mut circles[..] {
        // A circle inside the other goes to one side of it.
        if a.to(b) < (b.radius - a.radius).abs() {
            b.x = a.x + a.radius - b.radius - 1e-10;
            b.y = a.y;
        }
    }
    if circles.len() > 1 {
        let rotation = atan2(circles[1].1.x, circles[1].1.y) - ORIENTATION;
        let (c, s) = (rotation.cos(), rotation.sin());
        for (_, circle) in circles.iter_mut() {
            let (x, y) = (circle.x, circle.y);
            circle.x = c * x - s * y;
            circle.y = s * x + c * y;
        }
    }
    if circles.len() > 2 {
        let mut angle = atan2(circles[2].1.x, circles[2].1.y) - ORIENTATION;
        while angle < 0.0 {
            angle += 2.0 * PI;
        }
        while angle > 2.0 * PI {
            angle -= 2.0 * PI;
        }
        if angle > PI {
            let slope = circles[1].1.y / (1e-10 + circles[1].1.x);
            for (_, circle) in circles.iter_mut() {
                let d = (circle.x + slope * circle.y) / (1.0 + slope * slope);
                circle.x = 2.0 * d - circle.x;
                circle.y = 2.0 * d * slope - circle.y;
            }
        }
    }
}

/// `disjointCluster`: the groups of circles that touch.
fn disjoint_clusters(circles: Circles) -> Vec<Circles> {
    fn find(parent: &mut [usize], i: usize) -> usize {
        let mut root = i;
        while parent[root] != root {
            root = parent[root];
        }
        parent[i] = root;
        root
    }
    let mut parent: Vec<usize> = (0..circles.len()).collect();
    for i in 0..circles.len() {
        for j in i + 1..circles.len() {
            let (a, b) = (&circles[i].1, &circles[j].1);
            if a.to(b) + 1e-10 < a.radius + b.radius {
                let (from, to) = (find(&mut parent, j), find(&mut parent, i));
                parent[from] = to;
            }
        }
    }
    let mut clusters: Vec<(usize, Circles)> = Vec::new();
    for (i, &circle) in circles.iter().enumerate() {
        let root = find(&mut parent, i);
        match clusters.iter_mut().find(|(r, _)| *r == root) {
            Some((_, cluster)) => cluster.push(circle),
            None => clusters.push((root, vec![circle])),
        }
    }
    clusters.into_iter().map(|(_, c)| c).collect()
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    x: (f64, f64),
    y: (f64, f64),
}

fn bounding_box(circles: &Circles) -> Bounds {
    let range = |at: fn(&Circle) -> f64| {
        circles
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), (_, c)| {
                (js_min(min, at(c) - c.radius), js_max(max, at(c) + c.radius))
            })
    };
    Bounds {
        x: range(|c| c.x),
        y: range(|c| c.y),
    }
}

/// `normalizeSolution`: turn each group of touching circles the same way up,
/// and lay the groups out in a grid.
pub(super) fn normalize_solution(solution: &[Circle], names: &Names) -> Circles {
    let circles: Circles = solution.iter().copied().enumerate().collect();
    let mut clusters: Vec<(Circles, Bounds)> = disjoint_clusters(circles)
        .into_iter()
        .map(|mut c| {
            orientate(&mut c);
            let bounds = bounding_box(&c);
            (c, bounds)
        })
        .collect();
    let size = |b: &Bounds| (b.x.1 - b.x.0) * (b.y.1 - b.y.0);
    js_sort(&mut clusters, |a, b| size(&b.1) - size(&a.1));

    let mut clusters = clusters.into_iter();
    let Some((mut circles, mut bounds)) = clusters.next() else {
        return Circles::new();
    };
    let spacing = (bounds.x.1 - bounds.x.0) / 50.0;
    // How far to move a group whose range is `own`: past what is there, or
    // to its far end (centred on it, where it is the smaller).
    let offset = |there: (f64, f64), own: (f64, f64), past: bool| {
        if past {
            return there.1 - own.0 + spacing;
        }
        let centring = (own.1 - own.0) / 2.0 - (there.1 - there.0) / 2.0;
        there.1 - own.1 + if centring < 0.0 { centring } else { 0.0 }
    };
    let rest: Vec<(Circles, Bounds)> = clusters.collect();
    for three in rest.chunks(3) {
        for ((cluster, own), (right, bottom)) in
            three
                .iter()
                .zip([(true, false), (false, true), (true, true)])
        {
            let dx = offset(bounds.x, own.x, right);
            let dy = offset(bounds.y, own.y, bottom);
            circles.extend(cluster.iter().map(|&(id, c)| {
                let (x, y) = (c.x + dx, c.y + dy);
                (id, Circle { x, y, ..c })
            }));
        }
        bounds = bounding_box(&circles);
    }
    names.key_order(circles)
}

/// `scaleSolution`: fit the circles into `width` × `height`, less `padding`
/// on every side, and centre them.
pub(super) fn scale_solution(solution: Circles, width: f64, height: f64, padding: f64) -> Circles {
    let (width, height) = (width - 2.0 * padding, height - 2.0 * padding);
    let Bounds { x, y } = bounding_box(&solution);
    if x.0 == x.1 || y.0 == y.1 {
        return solution;
    }
    let scaling = js_min(height / (y.1 - y.0), width / (x.1 - x.0));
    let x_offset = (width - (x.1 - x.0) * scaling) / 2.0;
    let y_offset = (height - (y.1 - y.0) * scaling) / 2.0;
    solution
        .into_iter()
        .map(|(id, c)| {
            let c = Circle {
                radius: scaling * c.radius,
                x: padding + x_offset + (c.x - x.0) * scaling,
                y: padding + y_offset + (c.y - y.0) * scaling,
            };
            (id, c)
        })
        .collect()
}

// diagram.js

/// How far `p` is inside every circle of `interior` and outside every one of
/// `exterior`.
fn circle_margin(p: (f64, f64), interior: &[Circle], exterior: &[Circle]) -> f64 {
    let mut margins = interior
        .iter()
        .map(|c| c.radius - distance(c.centre(), p))
        .chain(exterior.iter().map(|c| distance(c.centre(), p) - c.radius));
    let first = margins.next().unwrap_or(f64::NAN);
    margins.fold(first, |margin, m| if m <= margin { m } else { margin })
}

/// `computeTextCentre`: the point with the largest margin.
fn text_centre(interior: &[Circle], exterior: &[Circle]) -> (f64, f64) {
    let mut initial = (0.0, 0.0);
    let mut margin = None;
    for c in interior {
        let half = c.radius / 2.0;
        for p in [
            (c.x, c.y),
            (c.x + half, c.y),
            (c.x - half, c.y),
            (c.x, c.y + half),
            (c.x, c.y - half),
        ] {
            let m = circle_margin(p, interior, exterior);
            if margin.is_none_or(|margin| m >= margin) {
                initial = p;
                margin = Some(m);
            }
        }
    }
    let solution = nelder_mead(
        |p| -circle_margin((p[0], p[1]), interior, exterior),
        &[initial.0, initial.1],
        500,
        (1e-10, 1e-10),
    );
    let p = (solution[0], solution[1]);
    let outside = |c: &Circle| distance(p, c.centre()) > c.radius;
    let within = |c: &Circle| distance(p, c.centre()) < c.radius;
    if !interior.iter().any(outside) && !exterior.iter().any(within) {
        return p;
    }

    // There is no such point where circles cover each other.
    if let [only] = interior {
        return only.centre();
    }
    let (_, arcs) = intersection_area(interior);
    match arcs[..] {
        // Not on screen: the sets are disjoint.
        [] => (0.0, -1000.0),
        [arc] => arc.circle.centre(),
        _ if !exterior.is_empty() => text_centre(interior, &[]),
        _ => centre_of(&arcs.iter().map(|a| a.p1).collect::<Vec<_>>()),
    }
}

/// `computeTextCentres`: where each area's label goes.
pub(super) fn text_centres(circles: &Circles, areas: &[Area]) -> Vec<(f64, f64)> {
    // For each circle, those that cover it completely.
    let covers = |a: &Circle, b: &Circle| a.to(b) + b.radius <= a.radius + 1e-10;
    let mut covered_by: Vec<(usize, usize)> = Vec::new();
    for (i, (ci, a)) in circles.iter().enumerate() {
        for (cj, b) in &circles[i + 1..] {
            if covers(a, b) {
                covered_by.push((*cj, *ci));
            } else if covers(b, a) {
                covered_by.push((*ci, *cj));
            }
        }
    }
    areas
        .iter()
        .map(|area| {
            let excluded = |id: usize| {
                covered_by
                    .iter()
                    .any(|(inner, outer)| *outer == id && area.sets.contains(inner))
            };
            let mut interior = Vec::new();
            let mut exterior = Vec::new();
            for &(id, c) in circles {
                if area.sets.contains(&id) {
                    interior.push(c);
                } else if !excluded(id) {
                    exterior.push(c);
                }
            }
            text_centre(&interior, &exterior)
        })
        .collect()
}

/// The circle of set `id`.
pub(super) fn circle(circles: &Circles, id: usize) -> Circle {
    circles
        .iter()
        .find(|(i, _)| *i == id)
        .map_or_else(Circle::default, |(_, c)| *c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn overlaps_have_the_sizes_asked_for() {
        // From venn.js's own `layout.spec.js`.
        for (r1, r2, overlap) in [
            (1.0, 1.0, 0.5),
            (1.9544100476116797, 2.256758334191025, 11.0),
            (111.06512962798197, 113.32348546565727, 1218.0),
        ] {
            let d = distance_from_intersect_area(r1, r2, overlap).unwrap();
            assert!(close(circle_overlap(r1, r2, d), overlap));
        }
        let areas = [(vec![0], 20.0), (vec![1], 12.0), (vec![0, 1], 3.0)]
            .map(|(sets, size)| Area { sets, size });
        let names = Names::new(["A", "B"].into_iter());
        let circles = venn(&areas, &names, &mut V8Random::new(1)).unwrap();
        assert!(loss(&circles, &areas) < 1e-3);
    }

    #[test]
    fn measures_intersections() {
        let circle = |x: f64, y: f64, radius: f64| Circle { x, y, radius };
        // From venn.js's `circleintersection.spec.js`.
        let (area, arcs) = intersection_area(&[
            circle(0.501, 0.320, 0.629),
            circle(0.945, 0.022, 1.015),
            circle(0.021, 0.863, 0.261),
            circle(0.528, 0.090, 0.676),
        ]);
        assert!(close(area, 0.0008914), "{area}");
        assert!(!arcs.is_empty());
        // One circle inside the other, and two apart.
        let (area, arcs) = intersection_area(&[circle(0.0, 0.0, 3.0), circle(1.0, 0.0, 1.0)]);
        assert_eq!((area, arcs.len()), (PI, 1));
        let (area, arcs) = intersection_area(&[circle(0.0, 0.0, 1.0), circle(5.0, 0.0, 1.0)]);
        assert_eq!((area, arcs.len()), (0.0, 0));
    }

    #[test]
    fn numbers_sets_like_object_keys() {
        let names = Names::new(["b", "10", "a", "2", "02", "b"].into_iter());
        assert_eq!(names.names, ["2", "10", "b", "a", "02"]);
        assert_eq!(names.number("a"), Some(3));
        let c = Circle::default();
        let order = names.key_order(vec![(4, c), (1, c), (2, c), (0, c)]);
        assert_eq!(order.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1, 4, 2]);
    }

    #[test]
    fn survives_sizes_without_a_circle() {
        for size in [-1.0, 0.0, f64::NAN, 1e300] {
            let areas = [(vec![0], size), (vec![1], 12.0), (vec![0, 1], 3.0)]
                .map(|(sets, size)| Area { sets, size });
            let names = Names::new(["A", "B"].into_iter());
            if let Ok(c) = venn(&areas, &names, &mut V8Random::new(1)) {
                let c = scale_solution(normalize_solution(&c, &names), 800.0, 450.0, 15.0);
                assert_eq!(text_centres(&c, &areas).len(), 3);
            }
        }
    }
}
