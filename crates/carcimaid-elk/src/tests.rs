// Tests of carcimaid's port of the Eclipse Layout Kernel (ELK). Like the
// port, and unlike the rest of carcimaid, this file is made available under
// the terms of the Eclipse Public License 2.0, see LICENSE-EPL-2.0.md in
// the carcimaid-elk crate or https://www.eclipse.org/legal/epl-2.0.
//
// This Source Code may also be made available under the following Secondary
// Licenses when the conditions for such availability set forth in the Eclipse
// Public License v. 2.0 are satisfied: GPL-3.0 or later, see
// LICENSE-GPL-3.0.txt in the carcimaid-elk crate or
// https://www.gnu.org/licenses/gpl-3.0-standalone.html.
//
// SPDX-License-Identifier: EPL-2.0 OR GPL-3.0-or-later

//! Compares the port with the output of the real elkjs.

use super::*;

fn direction(s: &str) -> Option<Direction> {
    match s {
        "R" => Some(Direction::Right),
        "L" => Some(Direction::Left),
        "D" => Some(Direction::Down),
        "U" => Some(Direction::Up),
        _ => None,
    }
}

fn numbers(fields: &[&str]) -> Vec<f64> {
    fields.iter().map(|f| f.parse().unwrap()).collect()
}

fn pair(a: &str, b: &str) -> Option<(f64, f64)> {
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn close(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3)
}

fn check(case: &str) -> Result<(), String> {
    let mut dir = Direction::Down;
    let mut options = Options {
        base: 40.0,
        unnecessary_bends: true,
        ..Options::default()
    };
    let (mut nodes, mut edges) = (vec![], vec![]);
    let (mut size, mut boxes, mut routes) = (vec![], vec![], vec![]);
    for line in case.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        match f[0] {
            "G" => {
                dir = direction(f[1]).unwrap();
                options.cycle_breaking = match f[2] {
                    "DEPTH_FIRST" => CycleBreaking::DepthFirst,
                    "MODEL_ORDER" => CycleBreaking::ModelOrder,
                    "GREEDY_MODEL_ORDER" => CycleBreaking::GreedyModelOrder,
                    _ => CycleBreaking::Greedy,
                };
                options.model_order = match f[3] {
                    "NODES_AND_EDGES" => ModelOrder::NodesAndEdges,
                    "PREFER_EDGES" => ModelOrder::PreferEdges,
                    "PREFER_NODES" => ModelOrder::PreferNodes,
                    _ => ModelOrder::None,
                };
                options.force_node_model_order = f[4] == "1";
                options.merge_edges = f[5] == "1";
            }
            "N" => nodes.push(InNode {
                parent: f[1].parse().ok(),
                size: pair(f[2], f[3]).unwrap(),
                title: pair(f[7], f[4]),
                dir: direction(f[5]),
                include: f[6] == "1",
            }),
            "E" => edges.push(InEdge {
                source: f[1].parse().unwrap(),
                target: f[2].parse().unwrap(),
                label: pair(f[3], f[4]),
            }),
            "S" => size = numbers(&f[1..]),
            "B" => boxes.push(numbers(&f[1..])),
            "R" => routes.push((pair(f[1], f[2]), numbers(&f[3..]))),
            _ => panic!("unknown line {line}"),
        }
    }
    let out = Input::new(nodes, edges, options).layout(dir);
    if !close(&[out.size.0, out.size.1], &size) {
        return Err(format!("size {:?}, not {size:?}", out.size));
    }
    for (i, ((pos, size), want)) in out.boxes.iter().zip(&boxes).enumerate() {
        if !close(&[pos.x, pos.y, size.x, size.y], want) {
            return Err(format!("node {i} at {pos:?} {size:?}, not {want:?}"));
        }
    }
    for (i, (route, (label, want))) in out.routes.iter().zip(&routes).enumerate() {
        let points: Vec<f64> = route.points.iter().flat_map(|p| [p.x, p.y]).collect();
        if !close(&points, want) {
            return Err(format!("edge {i} along {points:?}, not {want:?}"));
        }
        let at = route.label.map(|l| (l.x, l.y));
        let matches = match (at, label) {
            (Some(a), Some(b)) => close(&[a.0, a.1], &[b.0, b.1]),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !matches {
            return Err(format!("label {i} at {at:?}, not {label:?}"));
        }
    }
    Ok(())
}

#[test]
fn matches_elkjs() {
    let data = include_str!("testdata/elkjs.txt");
    let cases: Vec<&str> = data.split("\n\n").skip(1).collect();
    assert!(cases.len() > 50);
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| check(case.trim()).err().map(|e| format!("{e}\n{case}\n")))
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}
