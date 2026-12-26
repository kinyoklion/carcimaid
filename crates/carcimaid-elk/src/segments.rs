// Copyright (c) Kiel University and others.
//
// A Rust port of parts of the Eclipse Layout Kernel (ELK), modified for
// carcimaid. Unlike the rest of carcimaid, this file is made available under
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

//! Vertical edge segments between two layers and the dependencies that order
//! them into routing slots (`HyperEdgeSegment`, `HyperEdgeCycleDetector`,
//! `HyperEdgeSegmentSplitter` and most of `OrthogonalRoutingGenerator`).

use super::graph::PortId;
use super::random::JavaRandom;
use std::collections::VecDeque;

const TOLERANCE: f64 = 1e-3;

/// One vertical segment, connecting ports of the left and the right layer.
#[derive(Debug, Clone, Default)]
pub struct Segment {
    pub ports: Vec<PortId>,
    /// Sorted, distinct positions the segment connects to on the left and on
    /// the right.
    pub incoming: Vec<f64>,
    pub outgoing: Vec<f64>,
    pub start: f64,
    pub end: f64,
    pub slot: i32,
    /// The other half, if the segment was split to resolve a conflict.
    pub partner: Option<usize>,
    pub split_by: Option<usize>,
    mark: i32,
    ins: Vec<usize>,
    outs: Vec<usize>,
    in_weight: i32,
    out_weight: i32,
    critical_in: i32,
    critical_out: i32,
}

/// `source` should lie left of `target`.
#[derive(Debug, Clone, Copy)]
struct Dep {
    source: usize,
    target: usize,
    weight: i32,
    critical: bool,
}

#[derive(Debug, Default)]
pub struct Segments {
    pub list: Vec<Segment>,
    deps: Vec<Dep>,
}

impl Segment {
    pub fn insert(positions: &mut Vec<f64>, value: f64) {
        let at = positions
            .iter()
            .position(|&p| p >= value)
            .unwrap_or(positions.len());
        if positions.get(at) != Some(&value) {
            positions.insert(at, value);
        }
    }

    pub fn update_extent(&mut self) {
        let ends = |f: fn(&Vec<f64>) -> Option<&f64>| {
            [f(&self.incoming), f(&self.outgoing)]
                .into_iter()
                .flatten()
                .copied()
        };
        let start = ends(|v| v.first()).fold(f64::INFINITY, f64::min);
        let end = ends(|v| v.last()).fold(f64::NEG_INFINITY, f64::max);
        self.start = start;
        self.end = end;
    }

    /// Whether the segment has no vertical extent, so needs no slot.
    pub fn is_straight(&self) -> bool {
        (self.start - self.end).abs() < TOLERANCE
    }

    pub fn is_split_partner(&self) -> bool {
        self.partner.is_some() && self.split_by.is_none()
    }

    fn is_hyperedge(&self) -> bool {
        self.incoming.len() + self.outgoing.len() > 2
    }
}

/// How many of the sorted `positions` lie in `start..=end`.
fn within(positions: &[f64], start: f64, end: f64) -> usize {
    positions
        .iter()
        .take_while(|&&p| p <= end)
        .filter(|&&p| p >= start)
        .count()
}

/// Crossings when `left` is placed left of `right`.
fn crossings(left: &Segment, right: &Segment) -> usize {
    within(&left.outgoing, right.start, right.end) + within(&right.incoming, left.start, left.end)
}

fn smallest_gap(positions: impl Iterator<Item = f64>) -> f64 {
    let mut v: Vec<f64> = positions.collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    v.windows(2).map(|w| w[1] - w[0]).fold(f64::MAX, f64::min)
}

/// Horizontal parts closer than this overlap or almost do.
#[derive(Debug, Clone, Copy)]
struct Thresholds {
    conflict: f64,
    critical: f64,
}

/// Counts near overlaps, or `None` if some would actually overlap.
fn conflicts(a: &[f64], b: &[f64], t: Thresholds) -> Option<i32> {
    let (mut i, mut j, mut count) = (0, 0, 0);
    if a.is_empty() || b.is_empty() {
        return Some(0);
    }
    loop {
        let (x, y) = (a[i], b[j]);
        if x > y - t.critical && x < y + t.critical {
            return None;
        } else if x > y - t.conflict && x < y + t.conflict {
            count += 1;
        }
        if x <= y && i + 1 < a.len() {
            i += 1;
        } else if y <= x && j + 1 < b.len() {
            j += 1;
        } else {
            return Some(count);
        }
    }
}

struct FreeArea {
    start: f64,
    end: f64,
}

impl FreeArea {
    fn size(&self) -> f64 {
        self.end - self.start
    }
    fn center(&self) -> f64 {
        (self.start + self.end) / 2.0
    }
}

impl Segments {
    pub fn new(list: Vec<Segment>) -> Self {
        Segments { list, deps: vec![] }
    }

    pub fn depend(&mut self, source: usize, target: usize, weight: i32) {
        self.add(Dep {
            source,
            target,
            weight,
            critical: false,
        });
    }

    fn add(&mut self, dep: Dep) {
        let d = self.deps.len();
        self.list[dep.source].outs.push(d);
        self.list[dep.target].ins.push(d);
        self.deps.push(dep);
    }

    fn remove(&mut self, d: usize) {
        let Dep { source, target, .. } = self.deps[d];
        self.list[source].outs.retain(|&x| x != d);
        self.list[target].ins.retain(|&x| x != d);
    }

    pub fn sources(&self, i: usize) -> Vec<usize> {
        self.list[i]
            .ins
            .iter()
            .map(|&d| self.deps[d].source)
            .collect()
    }

    pub fn out_degree(&self, i: usize) -> usize {
        self.list[i].outs.len()
    }

    /// Orders the segments and gives each a routing slot.
    pub fn assign_slots(&mut self, edge_spacing: f64, rng: &mut JavaRandom) {
        let gap = smallest_gap(self.list.iter().flat_map(|s| s.incoming.iter().copied())).min(
            smallest_gap(self.list.iter().flat_map(|s| s.outgoing.iter().copied())),
        );
        let t = Thresholds {
            conflict: 0.5 * edge_spacing,
            critical: 0.2 * gap,
        };
        let mut critical = 0;
        for i in 0..self.list.len() {
            for j in i + 1..self.list.len() {
                critical += self.relate(i, j, t);
            }
        }
        if critical >= 2 {
            let cycles = self.cycles(true, rng);
            self.split(&cycles, t);
        }
        self.break_cycles(rng);
        self.number();
    }

    /// Adds the dependencies between two segments; returns how many are
    /// critical, meaning the other order would make edges overlap.
    fn relate(&mut self, i: usize, j: usize, t: Thresholds) -> usize {
        let (a, b) = (&self.list[i], &self.list[j]);
        if a.is_straight() || b.is_straight() {
            return 0;
        }
        let first = conflicts(&a.outgoing, &b.incoming, t);
        let second = conflicts(&b.outgoing, &a.incoming, t);
        if let (Some(first), Some(second)) = (first, second) {
            const CROSSING: i32 = 16;
            let first = first + CROSSING * crossings(a, b) as i32;
            let second = second + CROSSING * crossings(b, a) as i32;
            if first < second {
                self.depend(i, j, second - first);
            } else if first > second {
                self.depend(j, i, first - second);
            } else if first > 0 {
                self.depend(i, j, 0);
                self.depend(j, i, 0);
            }
            return 0;
        }
        let mut critical = 0;
        for (conflict, source, target) in [(first, j, i), (second, i, j)] {
            if conflict.is_none() {
                self.add(Dep {
                    source,
                    target,
                    weight: 1,
                    critical: true,
                });
                critical += 1;
            }
        }
        critical
    }

    /// Finds dependencies whose reversal leaves no cycles.
    fn cycles(&mut self, critical_only: bool, rng: &mut JavaRandom) -> Vec<usize> {
        let n = self.list.len();
        let (mut sources, mut sinks) = (VecDeque::new(), VecDeque::new());
        for i in 0..n {
            let weight = |deps: &[usize], all: bool| -> i32 {
                deps.iter()
                    .map(|&d| self.deps[d])
                    .filter(|d| all || d.critical)
                    .map(|d| d.weight)
                    .sum()
            };
            let s = &self.list[i];
            let (critical_in, critical_out) = (weight(&s.ins, false), weight(&s.outs, false));
            let in_weight = weight(&s.ins, !critical_only);
            let out_weight = weight(&s.outs, !critical_only);
            let s = &mut self.list[i];
            (s.critical_in, s.critical_out) = (critical_in, critical_out);
            (s.in_weight, s.out_weight) = (in_weight, out_weight);
            s.mark = -1 - i as i32;
            if out_weight == 0 {
                sinks.push_back(i);
            } else if in_weight == 0 {
                sources.push_back(i);
            }
        }

        let base = n as i32;
        let (mut next_sink, mut next_source) = (base - 1, base + 1);
        // ELK walks the unprocessed segments from the last to the first.
        let mut open: Vec<usize> = (0..n).rev().collect();
        while !open.is_empty() {
            while let Some(i) = sinks.pop_front() {
                open.retain(|&x| x != i);
                self.list[i].mark = next_sink;
                next_sink -= 1;
                self.release(i, critical_only, &mut sources, &mut sinks);
            }
            while let Some(i) = sources.pop_front() {
                open.retain(|&x| x != i);
                self.list[i].mark = next_source;
                next_source += 1;
                self.release(i, critical_only, &mut sources, &mut sinks);
            }
            let mut best = i32::MIN;
            let mut candidates = vec![];
            for &i in &open {
                let s = &self.list[i];
                if !critical_only && s.critical_out > 0 && s.critical_in <= 0 {
                    candidates = vec![i];
                    break;
                }
                let outflow = s.out_weight - s.in_weight;
                if outflow > best {
                    candidates.clear();
                    best = outflow;
                }
                if outflow >= best {
                    candidates.push(i);
                }
            }
            if !candidates.is_empty() {
                let i = candidates[rng.next_int(candidates.len())];
                open.retain(|&x| x != i);
                self.list[i].mark = next_source;
                next_source += 1;
                self.release(i, critical_only, &mut sources, &mut sinks);
            }
        }
        for s in &mut self.list {
            if s.mark < base {
                s.mark += base + 1;
            }
        }
        let backwards = |&d: &usize| {
            let Dep {
                source,
                target,
                critical,
                ..
            } = self.deps[d];
            (!critical_only || critical) && self.list[source].mark > self.list[target].mark
        };
        self.list
            .iter()
            .flat_map(|s| s.outs.iter().copied())
            .filter(backwards)
            .collect()
    }

    /// Takes a placed segment's dependencies out of its neighbours' weights.
    fn release(
        &mut self,
        i: usize,
        critical_only: bool,
        sources: &mut VecDeque<usize>,
        sinks: &mut VecDeque<usize>,
    ) {
        for d in self.list[i].outs.clone() {
            let Dep {
                target,
                weight,
                critical,
                ..
            } = self.deps[d];
            let t = &mut self.list[target];
            if (critical_only && !critical) || t.mark >= 0 || weight <= 0 {
                continue;
            }
            t.in_weight -= weight;
            if critical {
                t.critical_in -= weight;
            }
            if t.in_weight <= 0 && t.out_weight > 0 {
                sources.push_back(target);
            }
        }
        for d in self.list[i].ins.clone() {
            let Dep {
                source,
                weight,
                critical,
                ..
            } = self.deps[d];
            let s = &mut self.list[source];
            if (critical_only && !critical) || s.mark >= 0 || weight <= 0 {
                continue;
            }
            s.out_weight -= weight;
            if critical {
                s.critical_out -= weight;
            }
            if s.out_weight <= 0 && s.in_weight > 0 {
                sinks.push_back(source);
            }
        }
    }

    pub fn break_cycles(&mut self, rng: &mut JavaRandom) {
        for d in self.cycles(false, rng) {
            self.remove(d);
            let Dep {
                source,
                target,
                weight,
                critical,
            } = self.deps[d];
            if weight != 0 {
                self.add(Dep {
                    source: target,
                    target: source,
                    weight,
                    critical,
                });
            }
        }
    }

    fn number(&mut self) {
        let mut sources = VecDeque::new();
        let mut rightward = VecDeque::new();
        for (i, s) in self.list.iter_mut().enumerate() {
            s.in_weight = s.ins.len() as i32;
            s.out_weight = s.outs.len() as i32;
            if s.in_weight == 0 {
                sources.push_back(i);
            }
            if s.out_weight == 0 && s.incoming.is_empty() {
                rightward.push_back(i);
            }
        }
        let mut max = -1;
        while let Some(i) = sources.pop_front() {
            let slot = self.list[i].slot + 1;
            for d in self.list[i].outs.clone() {
                let target = self.deps[d].target;
                let t = &mut self.list[target];
                t.slot = t.slot.max(slot);
                max = max.max(t.slot);
                t.in_weight -= 1;
                if t.in_weight == 0 {
                    sources.push_back(target);
                }
            }
        }
        if max < 0 {
            return;
        }
        // Segments with no edges from the left move as far right as they can.
        for &i in &rightward {
            self.list[i].slot = max;
        }
        while let Some(i) = rightward.pop_front() {
            let slot = self.list[i].slot - 1;
            for source in self.sources(i) {
                let s = &mut self.list[source];
                if !s.incoming.is_empty() {
                    continue;
                }
                s.slot = s.slot.min(slot);
                s.out_weight -= 1;
                if s.out_weight == 0 {
                    rightward.push_back(source);
                }
            }
        }
    }

    // ----- Splitting segments that would overlap in either order -----

    fn split(&mut self, cycles: &[usize], t: Thresholds) {
        if cycles.is_empty() {
            return;
        }
        let mut positions: Vec<f64> = self
            .list
            .iter()
            .flat_map(|s| s.incoming.iter().chain(&s.outgoing).copied())
            .collect();
        positions.sort_by(f64::total_cmp);
        let mut areas: Vec<FreeArea> = positions
            .windows(2)
            .filter(|w| w[1] - w[0] >= 2.0 * t.critical)
            .map(|w| FreeArea {
                start: w[0] + t.critical,
                end: w[1] - t.critical,
            })
            .collect();

        let mut chosen: Vec<usize> = vec![];
        for &d in cycles {
            let Dep { source, target, .. } = self.deps[d];
            if chosen.contains(&source) || chosen.contains(&target) {
                continue;
            }
            let swap = self.list[source].is_hyperedge() && !self.list[target].is_hyperedge();
            let (split, by) = if swap {
                (target, source)
            } else {
                (source, target)
            };
            chosen.push(split);
            self.list[split].split_by = Some(by);
        }
        let length = |s: &Segment| s.end - s.start;
        chosen.sort_by(|&a, &b| length(&self.list[a]).total_cmp(&length(&self.list[b])));
        for i in chosen {
            let at = self.split_position(i, &mut areas, t);
            self.split_at(i, at, t);
        }
    }

    fn split_at(&mut self, i: usize, at: f64, t: Thresholds) {
        let partner = self.list.len();
        let segment = &mut self.list[i];
        let mut other = Segment {
            incoming: vec![at],
            outgoing: std::mem::replace(&mut segment.outgoing, vec![at]),
            partner: Some(i),
            ..Segment::default()
        };
        segment.partner = Some(partner);
        segment.update_extent();
        other.update_extent();
        let by = segment.split_by.expect("a segment is split by another");
        for d in [self.list[i].ins.clone(), self.list[i].outs.clone()].concat() {
            self.remove(d);
        }
        self.list.push(other);
        self.add(Dep {
            source: i,
            target: by,
            weight: 1,
            critical: true,
        });
        self.add(Dep {
            source: by,
            target: partner,
            weight: 1,
            critical: true,
        });
        for o in 0..self.list.len() {
            if o != by && o != i && o != partner {
                self.relate(o, i, t);
                self.relate(o, partner, t);
            }
        }
    }

    fn split_position(&self, i: usize, areas: &mut Vec<FreeArea>, t: Thresholds) -> f64 {
        let s = &self.list[i];
        let candidates: Vec<usize> = (0..areas.len())
            .take_while(|&a| areas[a].start <= s.end)
            .filter(|&a| areas[a].end >= s.start)
            .collect();
        let Some(&first) = candidates.first() else {
            return (s.start + s.end) / 2.0;
        };
        let mut best = first;
        if candidates.len() > 1 {
            let mut rating = self.rate(i, &areas[first]);
            for &a in &candidates[1..] {
                let r = self.rate(i, &areas[a]);
                if r < rating || (r == rating && areas[a].size() > areas[best].size()) {
                    (best, rating) = (a, r);
                }
            }
        }
        let area = areas.remove(best);
        let center = area.center();
        if area.size() / 2.0 >= t.critical {
            let mut at = best;
            if area.start <= center - t.critical {
                areas.insert(
                    at,
                    FreeArea {
                        start: area.start,
                        end: center - t.critical,
                    },
                );
                at += 1;
            }
            if center + t.critical <= area.end {
                areas.insert(
                    at,
                    FreeArea {
                        start: center + t.critical,
                        end: area.end,
                    },
                );
            }
        }
        center
    }

    /// Crossings and dependencies if segment `i` were split in `area`. The
    /// halves keep the extent they have without the connecting piece.
    fn rate(&self, i: usize, area: &FreeArea) -> (usize, usize) {
        let s = &self.list[i];
        let half = |incoming: Vec<f64>, outgoing: Vec<f64>| {
            let mut h = Segment {
                incoming,
                outgoing,
                ..Segment::default()
            };
            h.update_extent();
            h
        };
        let mut left = half(s.incoming.clone(), vec![]);
        let mut right = half(vec![], s.outgoing.clone());
        left.outgoing = vec![area.center()];
        right.incoming = vec![area.center()];
        let (mut dependencies, mut crossing) = (0, 0);
        let others = s.ins.iter().map(|&d| self.deps[d].source);
        for o in others.chain(s.outs.iter().map(|&d| self.deps[d].target)) {
            for part in [&left, &right] {
                let first = crossings(part, &self.list[o]);
                let second = crossings(&self.list[o], part);
                if first != second {
                    dependencies += 1;
                    crossing += first.min(second);
                } else if first > 0 {
                    dependencies += 2;
                    crossing += first;
                }
            }
        }
        let by = &self.list[s.split_by.expect("a segment is split by another")];
        (
            crossing + crossings(&left, by) + crossings(by, &right),
            dependencies + 2,
        )
    }
}
