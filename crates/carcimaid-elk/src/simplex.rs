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

//! ELK's network simplex (`NetworkSimplex`), which assigns layers so edges
//! are short in total.

#[derive(Debug, Clone, Copy)]
struct Edge {
    source: usize,
    target: usize,
    tree: bool,
    visited: bool,
    cut: f64,
}

#[derive(Debug, Default, Clone)]
struct Node {
    layer: i32,
    incoming: Vec<usize>,
    outgoing: Vec<usize>,
    tree: bool,
    post: i32,
    low: i32,
    unknown: Vec<usize>,
}

impl Node {
    fn edges(&self) -> impl Iterator<Item = usize> + '_ {
        self.incoming.iter().chain(&self.outgoing).copied()
    }
}

/// Graphs at least this large are solved without their leaf nodes.
const REMOVE_SUBTREES: usize = 40;

struct Simplex {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    /// Nodes in ELK's list order, which changes when leaves are put back.
    order: Vec<usize>,
    list: Vec<usize>,
    tree: Vec<usize>,
}

/// Assigns a layer to each of `n` nodes. `edges` are listed by source node.
/// `previous` counts the nodes earlier components put in each layer. Also
/// returns the nodes in the order ELK then adds them to the layers.
pub fn layers(
    n: usize,
    edges: &[(usize, usize)],
    limit: usize,
    previous: Option<&[i32]>,
) -> (Vec<usize>, Vec<usize>) {
    let mut s = Simplex {
        nodes: vec![Node::default(); n],
        edges: vec![],
        order: (0..n).collect(),
        list: vec![],
        tree: vec![],
    };
    for &(source, target) in edges {
        let e = s.edges.len();
        s.edges.push(Edge {
            source,
            target,
            tree: false,
            visited: false,
            cut: 0.0,
        });
        s.nodes[source].outgoing.push(e);
        s.nodes[target].incoming.push(e);
    }
    let removed = if n >= REMOVE_SUBTREES {
        s.remove_subtrees()
    } else {
        vec![]
    };
    s.solve(limit);
    s.reattach(removed);
    s.balance(previous);
    (s.nodes.iter().map(|n| n.layer as usize).collect(), s.order)
}

impl Simplex {
    fn other(&self, e: usize, n: usize) -> usize {
        let e = &self.edges[e];
        if e.source == n {
            e.target
        } else {
            e.source
        }
    }

    fn slack(&self, e: usize) -> i32 {
        let e = &self.edges[e];
        self.nodes[e.target].layer - self.nodes[e.source].layer - 1
    }

    fn degree(&self, n: usize) -> usize {
        self.nodes[n].incoming.len() + self.nodes[n].outgoing.len()
    }

    fn remove_subtrees(&mut self) -> Vec<(usize, usize)> {
        let mut stack = vec![];
        let mut leaves: std::collections::VecDeque<usize> = self
            .order
            .iter()
            .copied()
            .filter(|&n| self.degree(n) == 1)
            .collect();
        while let Some(n) = leaves.pop_front() {
            let Some(e) = self.nodes[n].edges().next() else {
                continue;
            };
            let other = self.other(e, n);
            if self.nodes[n].outgoing.is_empty() {
                self.nodes[other].outgoing.retain(|&x| x != e);
            } else {
                self.nodes[other].incoming.retain(|&x| x != e);
            }
            if self.degree(other) == 1 {
                leaves.push_back(other);
            }
            stack.push((n, e));
            self.order.retain(|&x| x != n);
        }
        stack
    }

    fn reattach(&mut self, mut stack: Vec<(usize, usize)>) {
        while let Some((n, e)) = stack.pop() {
            let placed = self.other(e, n);
            if self.edges[e].target == n {
                self.nodes[placed].outgoing.push(e);
                self.nodes[n].layer = self.nodes[placed].layer + 1;
            } else {
                self.nodes[placed].incoming.push(e);
                self.nodes[n].layer = self.nodes[placed].layer - 1;
            }
            self.order.push(n);
        }
    }

    fn solve(&mut self, limit: usize) {
        self.list = self
            .order
            .iter()
            .flat_map(|&n| self.nodes[n].outgoing.clone())
            .collect();
        self.topological_layers();
        if self.list.is_empty() {
            return;
        }
        let root = self.order[0];
        loop {
            self.clear_visited();
            if self.tight_tree(root) >= self.order.len() {
                break;
            }
            let Some(&e) = self
                .list
                .iter()
                .filter(|&&e| {
                    self.nodes[self.edges[e].source].tree != self.nodes[self.edges[e].target].tree
                })
                .min_by_key(|&&e| self.slack(e))
            else {
                break;
            };
            let mut slack = self.slack(e);
            if self.nodes[self.edges[e].target].tree {
                slack = -slack;
            }
            for i in 0..self.order.len() {
                let n = self.order[i];
                if self.nodes[n].tree {
                    self.nodes[n].layer += slack;
                }
            }
        }
        self.cut_values();
        for _ in 0..limit {
            let Some(leave) = self
                .tree
                .iter()
                .copied()
                .find(|&e| self.edges[e].cut < -1e-10)
            else {
                break;
            };
            let Some(enter) = self.entering(leave) else {
                break;
            };
            self.exchange(leave, enter);
        }
    }

    fn clear_visited(&mut self) {
        for e in &mut self.edges {
            e.visited = false;
        }
    }

    fn topological_layers(&mut self) {
        let mut incident: Vec<usize> = self.nodes.iter().map(|n| n.incoming.len()).collect();
        let mut roots: std::collections::VecDeque<usize> = self
            .order
            .iter()
            .copied()
            .filter(|&n| incident[n] == 0)
            .collect();
        while let Some(n) = roots.pop_front() {
            for i in 0..self.nodes[n].outgoing.len() {
                let t = self.edges[self.nodes[n].outgoing[i]].target;
                self.nodes[t].layer = self.nodes[t].layer.max(self.nodes[n].layer + 1);
                incident[t] -= 1;
                if incident[t] == 0 {
                    roots.push_back(t);
                }
            }
        }
    }

    /// Grows the tree of tight edges from `n`, returning its size.
    fn tight_tree(&mut self, n: usize) -> usize {
        let mut count = 1;
        self.nodes[n].tree = true;
        for e in self.nodes[n].edges().collect::<Vec<_>>() {
            if self.edges[e].visited {
                continue;
            }
            self.edges[e].visited = true;
            let other = self.other(e, n);
            if self.edges[e].tree {
                count += self.tight_tree(other);
            } else if !self.nodes[other].tree && self.slack(e) == 0 {
                self.edges[e].tree = true;
                self.tree.push(e);
                count += self.tight_tree(other);
            }
        }
        count
    }

    fn postorder(&mut self, n: usize, next: &mut i32) -> i32 {
        let mut lowest = i32::MAX;
        for e in self.nodes[n].edges().collect::<Vec<_>>() {
            if self.edges[e].tree && !self.edges[e].visited {
                self.edges[e].visited = true;
                let other = self.other(e, n);
                lowest = lowest.min(self.postorder(other, next));
            }
        }
        self.nodes[n].post = *next;
        self.nodes[n].low = lowest.min(*next);
        *next += 1;
        self.nodes[n].low
    }

    fn in_head(&self, n: usize, e: usize) -> bool {
        let (s, t) = (
            &self.nodes[self.edges[e].source],
            &self.nodes[self.edges[e].target],
        );
        let p = self.nodes[n].post;
        if s.low <= p && p <= s.post && t.low <= p && p <= t.post {
            s.post >= t.post
        } else {
            s.post < t.post
        }
    }

    fn cut_values(&mut self) {
        self.clear_visited();
        self.postorder(self.order[0], &mut 1);
        let mut leaves = vec![];
        for i in 0..self.order.len() {
            let n = self.order[i];
            self.nodes[n].unknown = self.nodes[n]
                .edges()
                .filter(|&e| self.edges[e].tree)
                .collect();
            if self.nodes[n].unknown.len() == 1 {
                leaves.push(n);
            }
        }
        for mut n in leaves {
            while self.nodes[n].unknown.len() == 1 {
                let e = self.nodes[n].unknown[0];
                let Edge { source, target, .. } = self.edges[e];
                let mut cut = 1.0;
                for o in self.nodes[n].edges() {
                    if o == e {
                        continue;
                    }
                    let other = &self.edges[o];
                    if other.tree {
                        if source == other.source || target == other.target {
                            cut -= other.cut - 1.0;
                        } else {
                            cut += other.cut - 1.0;
                        }
                    } else if (n == source) == (other.source == n) {
                        cut += 1.0;
                    } else {
                        cut -= 1.0;
                    }
                }
                self.edges[e].cut = cut;
                self.nodes[source].unknown.retain(|&x| x != e);
                self.nodes[target].unknown.retain(|&x| x != e);
                n = if source == n { target } else { source };
            }
        }
    }

    fn entering(&self, leave: usize) -> Option<usize> {
        self.list
            .iter()
            .copied()
            .filter(|&e| {
                self.in_head(self.edges[e].source, leave)
                    && !self.in_head(self.edges[e].target, leave)
            })
            .min_by_key(|&e| self.slack(e))
    }

    fn exchange(&mut self, leave: usize, enter: usize) {
        self.edges[leave].tree = false;
        self.tree.retain(|&e| e != leave);
        self.edges[enter].tree = true;
        self.tree.push(enter);
        let mut delta = self.slack(enter);
        if !self.in_head(self.edges[enter].target, leave) {
            delta = -delta;
        }
        for i in 0..self.order.len() {
            let n = self.order[i];
            if !self.in_head(n, leave) {
                self.nodes[n].layer += delta;
            }
        }
        self.cut_values();
    }

    /// Normalises layers to start at 0 and moves nodes with as many incoming
    /// as outgoing edges to the emptiest layer they fit in.
    fn balance(&mut self, previous: Option<&[i32]>) {
        let lowest = self.nodes.iter().map(|n| n.layer).min().unwrap_or(0);
        let highest = self.nodes.iter().map(|n| n.layer).max().unwrap_or(0);
        let mut filling = vec![0; (highest - lowest + 1) as usize];
        for n in &mut self.nodes {
            n.layer -= lowest;
            filling[n.layer as usize] += 1;
        }
        for (f, p) in filling.iter_mut().zip(previous.unwrap_or_default()) {
            *f += p;
        }
        for i in 0..self.order.len() {
            let n = self.order[i];
            let node = &self.nodes[n];
            if node.incoming.len() != node.outgoing.len() {
                continue;
            }
            // ELK takes incoming edges that are not the shortest so far for
            // outgoing ones, which can keep a node from moving.
            let (mut before, mut after) = (i32::MAX, i32::MAX);
            for e in node.edges() {
                let span = self.slack(e) + 1;
                if self.edges[e].target == n && span < before {
                    before = span;
                } else {
                    after = after.min(span);
                }
            }
            if node.incoming.is_empty() {
                continue;
            }
            let layer = node.layer;
            let mut best = layer;
            for l in layer - before + 1..layer + after {
                if filling[l as usize] < filling[best as usize] {
                    best = l;
                }
            }
            if filling[best as usize] < filling[layer as usize] {
                filling[layer as usize] -= 1;
                filling[best as usize] += 1;
                self.nodes[n].layer = best;
            }
        }
    }
}
