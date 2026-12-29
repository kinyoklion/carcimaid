//! What the `neo` look changes on every edge: mermaid gives its path a dash
//! pattern that stops short of the arrowheads, and points it at the `-margin`
//! variant of each marker.

use std::fmt::Write;

use crate::ir::Look;
use crate::layout::xychart::js_num;

/// The `data-look` of an element that has no hand-drawn form.
pub(crate) fn flat_name(look: Look) -> &'static str {
    match look {
        Look::Neo => "neo",
        _ => "classic",
    }
}

/// What goes between a marker's name and the rest of its id.
pub(crate) fn margin(look: Look) -> &'static str {
    match look {
        Look::Neo => "-margin",
        _ => "",
    }
}

/// The most dashes a pattern lists (10,000px of them). mermaid has no limit, but
/// the configuration can make an edge any length.
const MAX_DASHES: usize = 2_500;

/// The declarations put in front of a neo edge's own style: a dash pattern
/// along the path `d` that leaves `gaps` at its ends, drawn in dashes itself if
/// the edge is `dashed`. Beyond [`MAX_DASHES`] those just repeat, over the gaps
/// too.
pub(crate) fn dash_style(d: &str, dashed: bool, gaps: (f64, f64)) -> String {
    let drawn = path_length(d) - gaps.0 - gaps.1;
    let dashes = (drawn / 4.0).floor().max(0.0) as usize;
    if dashed && dashes > MAX_DASHES {
        return "stroke-dasharray: 2 2; stroke-dashoffset: 0;".to_string();
    }
    let mut out = format!("stroke-dasharray: 0 {} ", js_num(gaps.0));
    if dashed {
        out.push_str(&vec!["2 2"; dashes].join(" "));
    } else {
        let _ = write!(out, "{}", js_num(drawn));
    }
    let _ = write!(out, " {}; stroke-dashoffset: 0;", js_num(gaps.1));
    out
}

type Point = (f64, f64);

/// The length of a path of absolute `M`, `L`, `H`, `V`, `C`, `Q` and `Z`
/// commands (what d3's curves write), as `getTotalLength` gives it.
fn path_length(d: &str) -> f64 {
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let mut total = 0.0;
    let mut rest = d;
    while let Some(i) = rest.find(|c: char| c.is_ascii_alphabetic()) {
        let command = rest.as_bytes()[i];
        rest = &rest[i + 1..];
        let end = rest
            .find(|c: char| c.is_ascii_alphabetic() && c != 'e')
            .unwrap_or(rest.len());
        let n = numbers(&rest[..end]);
        rest = &rest[end..];
        match command {
            b'M' | b'L' => {
                for (k, p) in n.as_chunks::<2>().0.iter().enumerate() {
                    let p = (p[0], p[1]);
                    if command == b'M' && k == 0 {
                        start = p;
                    } else {
                        total += distance(at, p);
                    }
                    at = p;
                }
            }
            b'H' | b'V' => {
                for &v in &n {
                    let p = if command == b'H' {
                        (v, at.1)
                    } else {
                        (at.0, v)
                    };
                    total += distance(at, p);
                    at = p;
                }
            }
            b'C' => {
                for p in n.as_chunks::<6>().0 {
                    let c = [at, (p[0], p[1]), (p[2], p[3]), (p[4], p[5])];
                    total += cubic_length(c);
                    at = c[3];
                }
            }
            b'Q' => {
                for p in n.as_chunks::<4>().0 {
                    let (q, end) = ((p[0], p[1]), (p[2], p[3]));
                    let toward =
                        |a: Point| (a.0 + (q.0 - a.0) * 2.0 / 3.0, a.1 + (q.1 - a.1) * 2.0 / 3.0);
                    total += cubic_length([at, toward(at), toward(end), end]);
                    at = end;
                }
            }
            b'Z' => {
                total += distance(at, start);
                at = start;
            }
            _ => {}
        }
    }
    total
}

/// The numbers in a command's arguments.
fn numbers(args: &str) -> Vec<f64> {
    args.split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|v| v.parse().ok())
        .collect()
}

fn distance(a: Point, b: Point) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// A cubic Bézier curve's length: Simpson's rule over its speed.
fn cubic_length(p: [Point; 4]) -> f64 {
    const STEPS: usize = 32;
    let speed = |t: f64| {
        let u = 1.0 - t;
        let axis = |a: f64, b: f64, c: f64, d: f64| {
            3.0 * (u * u * (b - a) + 2.0 * u * t * (c - b) + t * t * (d - c))
        };
        axis(p[0].0, p[1].0, p[2].0, p[3].0).hypot(axis(p[0].1, p[1].1, p[2].1, p[3].1))
    };
    let sum: f64 = (0..=STEPS)
        .map(|i| {
            let weight = match i {
                0 | STEPS => 1.0,
                _ if i % 2 == 1 => 4.0,
                _ => 2.0,
            };
            weight * speed(i as f64 / STEPS as f64)
        })
        .sum();
    sum / (3.0 * STEPS as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_paths() {
        assert_eq!(path_length("M0,0L3,4L3,10"), 11.0);
        assert_eq!(path_length("M0,0 L10,0 V5 H0 Z"), 30.0);
        // A quarter circle of radius 10, near enough.
        let k = 5.522847498;
        let quarter = path_length(&format!("M10,0C10,{k},{k},10,0,10"));
        assert!((quarter - 15.71).abs() < 0.01, "{quarter}");
        // As the reference renderer measured it.
        let edge = "M302.523,193.384L293.94,192.823C285.357,192.263,268.191,191.142,251.025,190.021C233.858,188.9,216.692,187.779,208.109,187.219L199.526,186.658";
        assert!((path_length(edge) - 103.216385).abs() < 1e-4);
        assert!((path_length("M0,0Q5,0,10,0") - 10.0).abs() < 1e-9);
    }

    #[test]
    fn dashes_leave_room_for_the_markers() {
        assert_eq!(
            dash_style("M0,0L20,0", false, (0.0, 4.0)),
            "stroke-dasharray: 0 0 16 4; stroke-dashoffset: 0;"
        );
        assert_eq!(
            dash_style("M0,0L20,0", true, (4.0, 4.0)),
            "stroke-dasharray: 0 4 2 2 2 2 2 2 4; stroke-dashoffset: 0;"
        );
    }

    #[test]
    fn long_dashed_edges_repeat_their_pattern() {
        let style = |to: &str| dash_style(&format!("M0,0L{to},0"), true, (0.0, 0.0));
        assert_eq!(style("10000").matches("2 2").count(), MAX_DASHES);
        for to in ["10004", "1000000000000", "1e308"] {
            assert_eq!(style(to), "stroke-dasharray: 2 2; stroke-dashoffset: 0;");
        }
    }
}
