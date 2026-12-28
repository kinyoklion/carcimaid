//! Class-diagram layout.
//!
//! mermaid renders class diagrams through its unified (dagre-wrapper) renderer,
//! the same pipeline flowcharts use: classes become `classBox` nodes, notes
//! `note` nodes, lollipop interfaces hidden `rect` nodes, namespaces clusters,
//! and relations edges. So the diagram is translated into a [`Flowchart`]
//! graph, each node is sized the way its mermaid shape sizes itself, and the
//! shared dagre layout places everything.

use std::collections::HashMap;

use crate::ir::{
    ClassDiagram, ClassNode, Direction, Edge, EdgeStyle, Flowchart, Look, Node, NodeShape, Subgraph,
};
use crate::layout::graphlib::js_key_order;
use crate::layout::{LaidOutFlowchart, LoopPart};
use crate::text::Font;
use crate::theme::ThemeVariables;

/// mermaid's `classBox` padding (`config.class.padding ?? 12`) and the gap
/// between its compartments.
pub const CLASS_PADDING: f64 = 12.0;
/// Padding of a namespace cluster (`class.padding ?? 16`).
pub const NAMESPACE_PADDING: f64 = 16.0;
/// Padding mermaid's `note` shape puts around its label (`class.padding ?? 6`).
pub const NOTE_PADDING: f64 = 6.0;
/// The vertical gap `textHelper` leaves between member rows (non-HTML labels).
const ROW_GAP: f64 = 3.0;
/// Width mermaid's markdown labels wrap at.
pub const NOTE_WRAP: f64 = 200.0;

/// A laid-out class diagram: the shared flowchart geometry plus what each
/// placed node / edge stands for.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutClass {
    /// Each node's position in mermaid's DOM insertion order within its scope.
    pub dom_rank: HashMap<String, usize>,
    /// Node, edge and cluster geometry (node ids are class / note / interface
    /// ids; cluster ids are namespace ids).
    pub chart: LaidOutFlowchart,
    /// The parsed diagram.
    pub diagram: ClassDiagram,
    /// What each placed node id stands for.
    pub kinds: HashMap<String, NodeKind>,
    /// What each layout edge (by [`crate::layout::PlacedEdge::index`]) stands for.
    pub edge_kinds: Vec<EdgeKind>,
    /// Which part of a self-relation each layout edge is, if it is one.
    pub loop_parts: Vec<Option<LoopPart>>,
    /// Box geometry per class (indexed like `diagram.classes`).
    pub boxes: Vec<ClassBox>,
}

/// What a laid-out node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// `diagram.classes[i]`.
    Class(usize),
    /// `diagram.notes[i]`.
    Note(usize),
    /// `diagram.interfaces[i]`.
    Interface(usize),
    /// `diagram.namespaces[i]`, when empty (drawn as a plain box).
    Namespace(usize),
}

/// What a laid-out edge is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// The dotted link from `diagram.notes[i]` to its class.
    Note(usize),
    /// `diagram.relations[i]`.
    Relation(usize),
}

/// One text row of a class box.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassRow {
    /// Displayed text.
    pub text: super::er::Label,
    /// Inline style of the row's `g.label` (classifier style).
    pub style: String,
    /// The row's `translate(0, y)` inside its group.
    pub y: f64,
}

/// The geometry of a `classBox`, replicating mermaid's `textHelper` +
/// `classBox` placement arithmetic (which is driven by `getBBox` heights).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassBox {
    /// Outer rect `(x, y, width, height)` relative to the node centre.
    pub rect: (f64, f64, f64, f64),
    /// Annotation row (`«interface»`), if any.
    pub annotation: Option<ClassRow>,
    /// Title row.
    pub label: Option<ClassRow>,
    /// Attribute rows.
    pub members: Vec<ClassRow>,
    /// Method rows.
    pub methods: Vec<ClassRow>,
    /// Group translations: annotation, label, members, methods.
    pub groups: [(f64, f64); 4],
    /// The y of each divider line.
    pub dividers: Vec<f64>,
}

impl ClassBox {
    /// The dagre node size (the rect's size).
    pub fn size(&self) -> (f64, f64) {
        (self.rect.2, self.rect.3)
    }
}

/// Compute a class box's geometry, with its text in `font`.
pub fn class_box(c: &ClassNode, font: Font) -> ClassBox {
    let text_height = font.block_height(1);
    let pad = CLASS_PADDING;
    let gap = CLASS_PADDING;
    // A member's `g.label` sits at `-bbox.h / (2 * rows) + yOffset`; its text
    // box spans [y + 1, y + 1 + h] in the default font (the first baseline is
    // 16px down, ascent 15).
    let row_y = |text: &super::er::Label, h: f64, offset: f64| {
        -h / (2.0 * text.lines.len().max(1) as f64) + offset
    };
    // A row is a pixel taller if it has a `_`, whose ink pokes out below.
    let row_h = |text: &super::er::Label| text.height.max(text_height);

    let annotation = c.annotations.first().map(|a| {
        let text = row_label(&format!("«{a}»"), false, font);
        ClassRow {
            y: row_y(&text, row_h(&text), 0.0),
            text,
            style: String::new(),
        }
    });
    let ann_w = annotation.as_ref().map(|a| a.text.width).unwrap_or(0.0);
    let ann_h = annotation.as_ref().map_or(0.0, |a| row_h(&a.text));
    let title = row_label(&c.text, true, font);
    let label_w = title.width;
    let label_h = match title.lines.len() {
        0 | 1 => text_height,
        _ => title.height,
    };

    let rows = |list: &[crate::ir::ClassMember]| -> (Vec<ClassRow>, f64, f64) {
        let mut out = Vec::new();
        let mut offset = 0.0;
        let mut width: f64 = 0.0;
        for m in list {
            let text = row_label(&m.text, false, font);
            width = width.max(text.width);
            let h = row_h(&text);
            let y = row_y(&text, h, offset);
            out.push(ClassRow {
                text,
                style: m.css_style.clone(),
                y,
            });
            offset += h + ROW_GAP;
        }
        let h = if list.is_empty() {
            0.0
        } else {
            offset - ROW_GAP
        };
        (out, h, width)
    };
    let (members, members_h, members_w) = rows(&c.members);
    let (methods, methods_h, methods_w) = rows(&c.methods);
    // textHelper treats an empty members group as GAP/2 tall.
    let members_th = if members_h <= 0.0 {
        gap / 2.0
    } else {
        members_h
    };

    // Initial (textHelper) group offsets.
    let label_ty = ann_h;
    let members_ty = ann_h + label_h + gap * 2.0;
    let methods_ty = ann_h + label_h + members_th + gap * 4.0;

    // The shape's bbox: the union of the non-empty groups.
    let top_of = |ty: f64| ty - text_height / 2.0 + font.box_top();
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    let mut span = |a: f64, b: f64| {
        lo = lo.min(a);
        hi = hi.max(b);
    };
    if annotation.is_some() {
        span(top_of(0.0), top_of(0.0) + ann_h);
    }
    span(top_of(label_ty), top_of(label_ty) + label_h);
    if !members.is_empty() {
        span(top_of(members_ty), top_of(members_ty) + members_h);
    }
    if !methods.is_empty() {
        span(top_of(methods_ty), top_of(methods_ty) + methods_h);
    }
    let bbox_h = hi - lo;
    let mut xl = -label_w / 2.0;
    let mut xr = label_w / 2.0;
    if annotation.is_some() {
        xl = xl.min(-ann_w / 2.0);
        xr = xr.max(ann_w / 2.0);
    }
    if !members.is_empty() || !methods.is_empty() {
        xl = xl.min(0.0);
        xr = xr.max(members_w).max(methods_w);
    }
    let w = xr - xl;

    let empty = members.is_empty() && methods.is_empty();
    // renderExtraBox: an empty class still draws its two compartments.
    let extra = empty;
    let mut h = bbox_h;
    if empty {
        h += gap;
    } else if !members.is_empty() && methods.is_empty() {
        h += gap * 2.0;
    }
    let x = -w / 2.0;
    let y = -h / 2.0;
    let extra_h = if extra { pad * 2.0 } else { 0.0 };
    let shift = if extra { pad } else { 0.0 };
    let rect = (
        x - pad,
        y - pad - shift,
        w + 2.0 * pad,
        h + 2.0 * pad + extra_h,
    );

    let shrink = if extra { pad / 2.0 } else { 0.0 };
    let ann_gh = ann_h - shrink;
    let label_gh = label_h - shrink;
    let members_gh = members_h - shrink;
    let base = y + pad - shift;
    // Non-HTML labels are nudged up 4px.
    let groups = [
        (
            if annotation.is_some() {
                -ann_w / 2.0
            } else {
                0.0
            },
            base - 4.0,
        ),
        (-label_w / 2.0, label_ty + base - 4.0),
        (x, members_ty + base - 4.0),
        (
            x,
            ann_gh + label_gh + members_gh.max(gap / 2.0) + y + gap * 4.0 + pad - 4.0,
        ),
    ];
    let dividers = vec![
        ann_gh + label_gh + y + pad,
        ann_gh + label_gh + members_gh + y + gap * 2.0 + pad,
    ];
    ClassBox {
        rect,
        annotation,
        label: Some(ClassRow {
            y: row_y(&title, label_h, 0.0),
            text: title,
            style: "font-weight: bolder".into(),
        }),
        members,
        methods,
        groups,
        dividers,
    }
}

/// The text of a class box's row: markdown, in which angle brackets are plain
/// text.
fn row_label(text: &str, bold: bool, font: Font) -> super::er::Label {
    // Rows are wrapped before the text gets its weight.
    let plain = super::er::Font::from(font);
    let font = super::er::Font { bold, ..plain };
    let source = text.replace('<', "&lt;").replace('>', "&gt;");
    let width = super::er::wrap_width(text, 50.0);
    let decode = |w: &str| crate::text::decode_html_entities(w);
    let label = super::er::label_decoded(&source, width, plain, decode);
    if label.lines.iter().all(Vec::is_empty) {
        super::er::raw_label(&decode(text), font)
    } else if bold {
        super::er::measure(label.lines, false, font)
    } else {
        label
    }
}

/// A note's label: markdown.
pub fn note_label(text: &str, font: Font) -> super::er::Label {
    crate::label::label(text, true, NOTE_WRAP, font)
}

/// Lay out a class diagram.
pub fn layout(d: &ClassDiagram) -> LaidOutClass {
    let font = ThemeVariables::new(&d.theming).font();
    // Namespaces → subgraphs (only the declared ones in compact mode).
    let hier = d.hierarchical_namespaces;
    // Listed in reverse: the shared flowchart layout walks subgraphs from the
    // end (mermaid's flowDb stores them reversed), while classDb hands
    // namespaces over in definition order.
    // The namespace a class / note is drawn in: its own, or in compact mode
    // its nearest declared ancestor.
    let home_of = |id: Option<&String>| -> Option<String> {
        let mut cur = id.cloned();
        while let Some(c) = cur {
            let i = d.namespace_index(&c)?;
            if hier || d.namespaces[i].explicit {
                return Some(c);
            }
            cur = d.namespaces[i].parent.clone();
        }
        None
    };
    let homes: Vec<Option<String>> = d
        .classes
        .iter()
        .map(|c| home_of(c.parent.as_ref()))
        .chain(d.notes.iter().map(|n| home_of(n.parent.as_ref())))
        .collect();
    // A namespace with nothing in it is no cluster: mermaid draws it as a
    // plain labelled box.
    let has_content = |i: usize| {
        let id = &d.namespaces[i].id;
        homes.iter().any(|h| h.as_ref() == Some(id))
            || (hier && d.namespaces.iter().any(|n| n.parent.as_ref() == Some(id)))
    };
    let listed: Vec<usize> = (0..d.namespaces.len())
        .filter(|&i| hier || d.namespaces[i].explicit)
        .collect();
    let empty: Vec<usize> = listed
        .iter()
        .copied()
        .filter(|&i| !has_content(i))
        .collect();
    let shown: Vec<usize> = listed
        .iter()
        .rev()
        .copied()
        .filter(|i| !empty.contains(i))
        .collect();
    let sg_index = |id: &str| shown.iter().position(|&i| d.namespaces[i].id == id);
    let resolve = |id: Option<&String>| home_of(id).and_then(|h| sg_index(&h));
    let subgraphs: Vec<Subgraph> = shown
        .iter()
        .map(|&i| {
            let ns = &d.namespaces[i];
            Subgraph {
                id: ns.id.clone(),
                title: if hier {
                    ns.label.clone()
                } else {
                    ns.id.clone()
                },
                markdown: false,
                parent: if hier {
                    ns.parent.as_deref().and_then(sg_index)
                } else {
                    None
                },
                direction: None,
                classes: Vec::new(),
                styles: Vec::new(),
            }
        })
        .collect();

    let mut nodes = Vec::new();
    let mut sizes = Vec::new();
    let mut kinds = HashMap::new();
    let mut boxes = Vec::new();
    let node = |id: &str, sg: Option<usize>| Node {
        id: id.to_string(),
        label: String::new(),
        markdown: false,
        shape: NodeShape::Rectangle,
        subgraph: sg,
        classes: Vec::new(),
        styles: Vec::new(),
        subgraph_ref: None,
        ..Default::default()
    };
    for &i in &empty {
        let ns = &d.namespaces[i];
        let label = if hier { &ns.label } else { &ns.id };
        sizes.push(namespace_box(label, font, d.theming.look));
        let parent = if hier {
            ns.parent.as_deref().and_then(sg_index)
        } else {
            None
        };
        nodes.push(node(&ns.id, parent));
        kinds.insert(ns.id.clone(), NodeKind::Namespace(i));
    }
    for (i, c) in d.classes.iter().enumerate() {
        let b = class_box(c, font);
        sizes.push(b.size());
        boxes.push(b);
        nodes.push(node(&c.id, resolve(c.parent.as_ref())));
        kinds.insert(c.id.clone(), NodeKind::Class(i));
    }
    for (i, n) in d.notes.iter().enumerate() {
        let l = note_label(&n.text, font);
        sizes.push((l.width + NOTE_PADDING * 2.0, l.height + NOTE_PADDING * 2.0));
        nodes.push(node(&n.id, resolve(n.parent.as_ref())));
        kinds.insert(n.id.clone(), NodeKind::Note(i));
    }
    for (i, it) in d.interfaces.iter().enumerate() {
        sizes.push(interface_size(&it.label, font, d.theming.look));
        nodes.push(node(&it.id, None));
        kinds.insert(it.id.clone(), NodeKind::Interface(i));
    }
    let index_of: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();

    let mut edges = Vec::new();
    let mut edge_kinds = Vec::new();
    let edge = |from: usize, to: usize, label: Option<String>| Edge {
        from,
        to,
        label,
        markdown: true,
        style: EdgeStyle::Solid,
        arrow_start: crate::ir::ArrowType::None,
        arrow_end: crate::ir::ArrowType::None,
        link_style: Vec::new(),
        min_len: 1,
        ..Default::default()
    };
    for (i, n) in d.notes.iter().enumerate() {
        let Some(class) = &n.class else { continue };
        if let (Some(&from), Some(&to)) =
            (index_of.get(n.id.as_str()), index_of.get(class.as_str()))
        {
            if matches!(kinds.get(class), Some(NodeKind::Class(_))) {
                edges.push(edge(from, to, None));
                edge_kinds.push(EdgeKind::Note(i));
            }
        }
    }
    for (i, r) in d.relations.iter().enumerate() {
        if let (Some(&from), Some(&to)) =
            (index_of.get(r.id1.as_str()), index_of.get(r.id2.as_str()))
        {
            let label = r.label.clone().filter(|l| !l.is_empty());
            edges.push(edge(from, to, label));
            edge_kinds.push(EdgeKind::Relation(i));
        }
    }

    let chart = Flowchart {
        direction: d.direction,
        theming: d.theming.clone(),
        nodes,
        edges,
        subgraphs,
        title: d.title.clone(),
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        ..Default::default()
    };
    let (mut chart, origin) = super::split_self_loops(&chart);
    let edge_kinds = origin.iter().map(|&(i, _)| edge_kinds[i]).collect();
    let loop_parts = origin.into_iter().map(|(_, part)| part).collect();
    let loop_points = chart.nodes.len() - sizes.len();
    sizes.extend(vec![(0.1, 0.1); loop_points]);
    // Replay mermaid's cluster extraction: it fixes each namespace's layout
    // direction and the DOM order of nodes within each scope.
    let extracted = super::compute_extracted(&chart);
    let (dom_rank, dirs) = dom_order(&chart, &extracted);
    for (sg, dir) in chart.subgraphs.iter_mut().zip(dirs) {
        sg.direction = dir;
    }
    let mut laid = super::layout_flowchart_sized(
        &chart,
        &sizes,
        &super::SizedLayout {
            label_size: &|l: &str, markdown| super::edge_label_size(l, markdown, font),
            extracted_shift: &|_| (super::MARGIN - NAMESPACE_PADDING, 0.0),
            extracted_size: &|_, w, h| (w, h),
            // mermaid adds every namespace (empty ones are plain nodes) ahead
            // of the classes.
            lead_nodes: empty.len(),
            extracted: None,
            order: None,
            sketched_cluster: None,
        },
    );
    // mermaid's viewBox is the getBBox of everything drawn, so content that
    // pokes out of the node/edge bounds widens it: an interface's label is
    // start-anchored at the node centre, past its (label-sized) box, and an
    // edge label can be wider than the nodes around it.
    let mut extra = Vec::new();
    for n in &laid.nodes {
        if let Some(NodeKind::Interface(i)) = kinds.get(&n.id) {
            let label = font.width(&d.interfaces[*i].label);
            extra.push((n.cx, n.cy, n.cx + label, n.cy));
        }
    }
    for e in &laid.edges {
        if let (Some(l), Some((x, y))) = (&e.label, e.dagre_label_pos) {
            let (w, h) = super::edge_label_size(l, true, font);
            extra.push((x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0));
        }
    }
    for c in &mut laid.clusters {
        if let Some(&r) = dom_rank.get(&namespace_key(&c.id)) {
            c.order = r;
        }
    }
    // A namespace is at least as wide as its (unwrapped) title plus padding.
    for c in &mut laid.clusters {
        let need = font.width(&c.title) + NAMESPACE_PADDING;
        if c.width < need {
            c.width = need;
            extra.push((c.cx - need / 2.0, c.cy, c.cx + need / 2.0, c.cy));
        }
    }
    for (x0, y0, x1, y1) in extra {
        let m = super::MARGIN;
        let (left, top) = (laid.origin_x.min(x0 - m), laid.origin_y.min(y0 - m));
        let right = (laid.origin_x + laid.width).max(x1 + m);
        let bottom = (laid.origin_y + laid.height).max(y1 + m);
        laid.origin_x = left;
        laid.origin_y = top;
        laid.width = right - left;
        laid.height = bottom - top;
    }
    LaidOutClass {
        chart: laid,
        diagram: d.clone(),
        kinds,
        edge_kinds,
        loop_parts,
        boxes,
        dom_rank,
    }
}

/// Replay mermaid-graphlib's `extractor` over the class graph. Returns the
/// order mermaid inserts nodes into the DOM within each separately laid out
/// scope (`node id → rank`), and each extracted namespace's layout direction.
///
/// mermaid walks `graph.nodes()` of each scope's graphlib graph. The root
/// graph keeps definition order, but an extracted namespace's graph is built
/// by `copy`, which visits the cluster's children depth first and, after every
/// leaf it copies, re-adds *all* edges inside the cluster — and graphlib's
/// `setEdge` creates missing endpoint nodes. So a node can enter a scope (and
/// the DOM) early, as the endpoint of an edge.
///
/// Extraction itself also walks `graph.nodes()`, so a nested namespace whose
/// node was created before its parent's is extracted first, from the outer
/// graph — and takes the direction opposite to *that* graph's, not its
/// parent's.
fn dom_order(
    chart: &Flowchart,
    extracted: &[bool],
) -> (HashMap<String, usize>, Vec<Option<Direction>>) {
    // Root graph: namespaces (definition order: our subgraph list is
    // reversed), then classes / notes / interfaces, then the edges.
    let mut g = MiniGraph {
        dir: chart.direction,
        ..Default::default()
    };
    let sg_key = |s: usize| namespace_key(&chart.subgraphs[s].id);
    for s in (0..chart.subgraphs.len()).rev() {
        g.set_node(&sg_key(s));
        if let Some(p) = chart.subgraphs[s].parent {
            g.set_parent(&sg_key(s), &sg_key(p));
        }
    }
    for n in &chart.nodes {
        g.set_node(&n.id);
        if let Some(sg) = n.subgraph {
            g.set_parent(&n.id, &sg_key(sg));
        }
    }
    for e in &chart.edges {
        g.set_edge(&chart.nodes[e.from].id, &chart.nodes[e.to].id);
    }
    let r = replay_extraction(g, chart, extracted, None);
    (r.rank, r.dirs)
}

/// Run [`dom_order`]'s replay over an already-built root graph `g` (whose
/// cluster nodes are keyed by [`namespace_key`] of the subgraph ids).
pub(crate) fn replay_extraction(
    mut g: MiniGraph,
    chart: &Flowchart,
    extracted: &[bool],
    own_dir: Option<&dyn Fn(usize) -> Option<Direction>>,
) -> Replay {
    let sg_key = |s: usize| namespace_key(&chart.subgraphs[s].id);
    // Every cluster's descendants, from the original graph.
    fn collect(g: &MiniGraph, v: &str, out: &mut Vec<String>) {
        for c in g.children(v) {
            out.push(c.clone());
            collect(g, &c, out);
        }
    }
    let mut descendants: HashMap<String, Vec<String>> = HashMap::new();
    for s in 0..chart.subgraphs.len() {
        let mut out = Vec::new();
        collect(&g, &sg_key(s), &mut out);
        descendants.insert(sg_key(s), out);
    }
    let index: HashMap<String, usize> =
        (0..chart.subgraphs.len()).map(|s| (sg_key(s), s)).collect();

    let mut ctx = Extraction {
        index: &index,
        extracted,
        descendants: &descendants,
        own_dir,
        rank: HashMap::new(),
        graph_rank: HashMap::new(),
        dirs: vec![None; chart.subgraphs.len()],
    };
    extract(&mut g, None, &mut ctx);
    Replay {
        rank: ctx.rank,
        graph_rank: ctx.graph_rank,
        dirs: ctx.dirs,
    }
}

/// What [`replay_extraction`] finds.
pub(crate) struct Replay {
    /// Node / namespace key → DOM insertion rank within its scope.
    pub rank: HashMap<String, usize>,
    /// Node / namespace key → position in its scope graph's `nodes()` (the
    /// order dagre receives them in).
    pub graph_rank: HashMap<String, usize>,
    /// Each extracted namespace's layout direction.
    pub dirs: Vec<Option<Direction>>,
}

/// A namespace's node key in the [`dom_order`] graphs (kept apart from class
/// ids, which may coincide with namespace names).
pub(crate) fn namespace_key(id: &str) -> String {
    format!("\u{1}{id}")
}

/// State threaded through [`extract`].
struct Extraction<'a> {
    /// Namespace node key → subgraph index.
    index: &'a HashMap<String, usize>,
    extracted: &'a [bool],
    descendants: &'a HashMap<String, Vec<String>>,
    /// An extracted cluster's own layout direction, when it has one (state
    /// diagrams); otherwise it runs across its parent's.
    own_dir: Option<&'a dyn Fn(usize) -> Option<Direction>>,
    /// Node / namespace key → insertion rank within its scope.
    rank: HashMap<String, usize>,
    /// Node / namespace key → position in its scope graph's `nodes()`.
    graph_rank: HashMap<String, usize>,
    dirs: Vec<Option<Direction>>,
}

/// One level of mermaid-graphlib's `extractor` (see [`dom_order`]) over the
/// graph of extracted namespace `owner` (`None` for the root graph).
fn extract(g: &mut MiniGraph, owner: Option<&str>, ctx: &mut Extraction) {
    for v in g.nodes() {
        let Some(&s) = ctx.index.get(&v) else {
            continue;
        };
        if !ctx.extracted[s] || g.children(&v).is_empty() {
            continue;
        }
        let dir = match ctx.own_dir.and_then(|f| f(s)) {
            Some(dir) => dir,
            None if matches!(g.dir, Direction::TopBottom) => Direction::LeftRight,
            None => Direction::TopBottom,
        };
        ctx.dirs[s] = Some(dir);
        let mut sub = MiniGraph {
            dir,
            ..Default::default()
        };
        copy(&v, g, &mut sub, &v, ctx.descendants);
        g.cluster_graphs.insert(v, sub);
    }
    for (i, v) in g.nodes().into_iter().enumerate() {
        ctx.graph_rank.entry(v).or_insert(i);
    }
    // Leaf nodes enter the DOM in `graph.nodes()` order.
    for (i, v) in g.nodes().into_iter().enumerate() {
        if !ctx.index.contains_key(&v) {
            ctx.rank.entry(v).or_insert(i);
        }
    }
    // Clusters are inserted while positioning, in `sortNodesByHierarchy`
    // order, after `recursiveRender` has parented the scope's top-level nodes
    // to its own cluster.
    let mut h = g.structure();
    if let Some(o) = owner {
        for v in h.nodes() {
            if v != o && !h.parent.contains_key(&v) {
                h.set_parent(&v, o);
            }
        }
    }
    let top: Vec<String> = h
        .nodes()
        .into_iter()
        .filter(|v| !h.parent.contains_key(v))
        .collect();
    // (An extracted namespace is also a node of the enclosing graph; the rank
    // from its own graph, visited later, is the one its rect renders with.)
    for (i, v) in h.sorted(&top).into_iter().enumerate() {
        if ctx.index.contains_key(&v) {
            ctx.rank.insert(v, i);
        }
    }
    for v in g.nodes() {
        if let Some(mut sub) = g.cluster_graphs.remove(&v) {
            extract(&mut sub, Some(&v), ctx);
        }
    }
}

/// mermaid-graphlib's `copy`: move cluster `cluster`'s contents from `from`
/// into `to` (the graph of extracted cluster `root`).
fn copy(
    cluster: &str,
    from: &mut MiniGraph,
    to: &mut MiniGraph,
    root: &str,
    descendants: &HashMap<String, Vec<String>>,
) {
    let mut nodes = from.children(cluster);
    if cluster != root {
        nodes.push(cluster.to_string());
    }
    for node in nodes {
        if !from.children(&node).is_empty() {
            copy(&node, from, to, root, descendants);
        } else {
            to.set_node(&node);
            if let Some(sub) = from.cluster_graphs.remove(&node) {
                to.cluster_graphs.insert(node.clone(), sub);
            }
            let parent = from.parent.get(&node).cloned();
            if let Some(p) = &parent {
                if p != root {
                    to.set_parent(&node, p);
                }
            }
            if cluster != root && node != cluster {
                to.set_parent(&node, cluster);
            }
            let inside = |x: &str| {
                descendants
                    .get(root)
                    .is_some_and(|d| d.iter().any(|y| y == x))
            };
            for (v, w) in from.edges.clone() {
                if inside(&v) && inside(&w) {
                    to.set_edge(&v, &w);
                }
            }
        }
        from.remove_node(&node);
    }
}

/// Just enough of a compound graphlib graph to reproduce its node order.
#[derive(Default)]
pub(crate) struct MiniGraph {
    /// The graph's `rankdir`.
    pub(crate) dir: Direction,
    /// Extracted clusters' own graphs, keyed by their node here.
    cluster_graphs: HashMap<String, MiniGraph>,
    order: Vec<String>,
    parent: HashMap<String, String>,
    children: HashMap<String, Vec<String>>,
    edges: Vec<(String, String)>,
}

impl MiniGraph {
    /// A copy of the node / parent / edge structure (no cluster graphs).
    fn structure(&self) -> MiniGraph {
        MiniGraph {
            dir: self.dir,
            cluster_graphs: HashMap::new(),
            order: self.order.clone(),
            parent: self.parent.clone(),
            children: self.children.clone(),
            edges: self.edges.clone(),
        }
    }

    /// mermaid's `sorter`: `nodes`, then each one's descendants (sorted the
    /// same way) in turn.
    fn sorted(&self, nodes: &[String]) -> Vec<String> {
        let mut out = nodes.to_vec();
        for v in nodes {
            out.extend(self.sorted(&self.children(v)));
        }
        out
    }

    /// graphlib's `nodes()`: `Object.keys` of its node table, so keys that
    /// read as array indices (`"1"`, `"20"`) come first in numeric order,
    /// then the rest in insertion order.
    fn nodes(&self) -> Vec<String> {
        js_key_order(&self.order, |v| v.strip_prefix('\u{1}').unwrap_or(v))
    }

    fn has(&self, v: &str) -> bool {
        self.order.iter().any(|x| x == v)
    }

    pub(crate) fn set_node(&mut self, v: &str) {
        if !self.has(v) {
            self.order.push(v.to_string());
        }
    }

    fn children(&self, v: &str) -> Vec<String> {
        let children = self.children.get(v).map_or(&[][..], Vec::as_slice);
        js_key_order(children, |v| v.strip_prefix('\u{1}').unwrap_or(v))
    }

    pub(crate) fn set_parent(&mut self, v: &str, p: &str) {
        self.set_node(p);
        self.set_node(v);
        if let Some(old) = self.parent.remove(v) {
            if let Some(list) = self.children.get_mut(&old) {
                list.retain(|x| x != v);
            }
        }
        self.parent.insert(v.to_string(), p.to_string());
        self.children
            .entry(p.to_string())
            .or_default()
            .push(v.to_string());
    }

    pub(crate) fn set_edge(&mut self, v: &str, w: &str) {
        self.set_node(v);
        self.set_node(w);
        if !self.edges.iter().any(|(a, b)| a == v && b == w) {
            self.edges.push((v.to_string(), w.to_string()));
        }
    }

    fn remove_node(&mut self, v: &str) {
        if !self.has(v) {
            return;
        }
        self.order.retain(|x| x != v);
        for c in self.children.remove(v).unwrap_or_default() {
            self.parent.remove(&c);
        }
        if let Some(p) = self.parent.remove(v) {
            if let Some(list) = self.children.get_mut(&p) {
                list.retain(|x| x != v);
            }
        }
        self.edges.retain(|(a, b)| a != v && b != v);
    }
}

/// An empty namespace's box: mermaid's `squareRect` around its label with the
/// namespace padding (twice that horizontally).
pub fn namespace_box(label: &str, font: Font, look: Look) -> (f64, f64) {
    if look == Look::Neo {
        return interface_size(label, font, look);
    }
    (
        font.width(label) + NAMESPACE_PADDING * 4.0,
        font.block_height(1) + NAMESPACE_PADDING * 2.0,
    )
}

/// A lollipop interface's hidden `rect` node: exactly its label's bbox (the
/// node has no padding), but for what the `neo` look pads every rectangle with.
pub fn interface_size(label: &str, font: Font, look: Look) -> (f64, f64) {
    let (w, h) = (font.width(label), font.block_height(1));
    match look {
        Look::Neo => (w + 32.0, h + 24.0),
        _ => (w, h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(text: &str, members: &[&str], methods: &[&str]) -> ClassNode {
        let m = |t: &&str| crate::ir::ClassMember {
            text: t.to_string(),
            css_style: String::new(),
        };
        ClassNode {
            id: text.into(),
            text: text.into(),
            members: members.iter().map(m).collect(),
            methods: methods.iter().map(m).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn empty_class_box_matches_mermaid() {
        // `classA` with no members: rect 81.8125 × 79, label at -19.5.
        let b = class_box(&class("classA", &[], &[]), Font::default());
        assert!((b.rect.2 - 81.8125).abs() < 1e-6, "{:?}", b.rect);
        assert!((b.rect.3 - 79.0).abs() < 1e-6);
        assert!((b.rect.1 + 39.5).abs() < 1e-6);
        assert!((b.groups[1].1 + 19.5).abs() < 1e-6);
        assert!((b.groups[2].1 - 23.5).abs() < 1e-6);
        assert!((b.groups[3].1 - 53.5).abs() < 1e-6);
        assert!((b.dividers[0] - 3.5).abs() < 1e-6);
        assert!((b.dividers[1] - 21.5).abs() < 1e-6);
    }

    #[test]
    fn member_and_method_box_matches_mermaid() {
        // `Class10 { int id; size() }`: rect half-height 64.5, groups -44.5 /
        // -1.5 / 41.5.
        let b = class_box(&class("Class10", &["int id"], &["size()"]), Font::default());
        assert!((b.rect.3 - 129.0).abs() < 1e-6, "{:?}", b.rect);
        assert!((b.groups[1].1 + 44.5).abs() < 1e-6);
        assert!((b.groups[2].1 + 1.5).abs() < 1e-6);
        assert!((b.groups[3].1 - 41.5).abs() < 1e-6);
    }
}
