//! SVG emission from a laid-out diagram.
//!
//! The output is aligned to the DOM that mermaid's flowchart renderer produces
//! when run with `htmlLabels: false` (SVG `<text>` labels rather than HTML
//! `foreignObject`s), because the project's compliance target is a *structural*
//! diff against the mermaid CLI. The hierarchy mirrors mermaid:
//!
//! ```text
//! svg.flowchart
//!   style
//!   g                         (wrapper)
//!     marker × 12             (arrowheads)
//!     g.root
//!       g.clusters
//!       g.edgePaths > path.flowchart-link
//!       g.edgeLabels > g.edgeLabel > g.label > … > text
//!       g.nodes > g.node > shape.label-container + g.label > … > text
//!   defs (drop-shadow filter)
//!   defs (drop-shadow-small filter)
//! ```
//!
//! ELK layouts (`layout: elk`) follow mermaid's ELK renderer instead, which
//! appends flat groups straight onto the `<svg>` after the filter defs:
//!
//! ```text
//! svg.flowchart
//!   style
//!   g > marker × 12
//!   defs × 2
//!   g.subgraphs > g.subgraph > g.cluster
//!   g.nodes > g.node …
//!   g.edges.edgePaths > path.flowchart-link   (rounded orthogonal routes)
//!   g.edgeLabels > g.edgeLabel …
//! ```
//!
//! Geometry is still produced by the placeholder layout, so numeric
//! coordinates do not yet match mermaid — but the *structure* does, which is
//! what the structural comparator keys on first. See `ATTRIBUTION.md`.

mod architecture;
mod asset;
mod block;
mod c4;
pub(crate) mod class;
mod class_markers;
mod curve;
mod er;
mod eventmodeling;
mod gantt;
mod git;
mod ishikawa;
mod journey;
mod kanban;
mod markers;
pub(crate) mod mindmap;
mod packet;
mod pie;
mod quadrant;
mod radar;
mod requirement;
mod sankey;
mod seq_defs;
mod sequence;
pub(crate) mod sketch;
mod state;
mod timeline;
mod treemap;
mod treeview;
mod venn;
mod wardley;
mod xychart;
mod zenuml;

use crate::ir::{ArrowType, NodeShape, Palette};
use crate::layout::er::{Label, Word, WordType};
use crate::layout::{LaidOut, LaidOutFlowchart, PlacedCluster, PlacedEdge, PlacedNode};
use crate::text::Font;
use crate::Background;
use std::fmt::Write;

/// Diagram id prefix. mermaid generates a per-render id (`my-svg`, etc.); the
/// exact value is irrelevant to structural comparison (ids are ignored) but it
/// must be internally consistent between markers and the edges that reference
/// them. We use `my-svg` to match the id the mermaid CLI assigns by default, so
/// `marker-end="url(#...)"` references compare equal.
pub(crate) const ID: &str = "my-svg";

/// Vertical space reserved above the diagram for a visible title.
const TITLE_SPACE: f64 = 50.0;
/// Font size of the visible title (mermaid `.flowchartTitleText`).
const TITLE_FONT_SIZE: f64 = 18.0;
/// Diagram margin used when a title widens the viewBox.
const TITLE_MARGIN: f64 = 8.0;

/// Render a laid-out diagram to an SVG document string.
pub fn to_svg(diagram: &LaidOut, background: &Background) -> String {
    render(diagram, background, false)
}

/// [`to_svg`], changed where librsvg would draw mermaid's SVG wrong. See
/// [`crate::RenderOptions::librsvg`].
pub fn to_librsvg_svg(diagram: &LaidOut, background: &Background) -> String {
    plain_dash_arrays(&render(diagram, background, true))
}

/// `svg` without `!important` on its `stroke-dasharray` declarations: librsvg
/// ignores the whole declaration otherwise. The animated edges' rule (`9,5`)
/// keeps it, as it would lose to a later rule without. So does a value with a
/// backslash (`style A stroke-dasharray:9\,5` leaves `9\ !important`, as in
/// mermaid): it is no valid pattern, and shortened, it would escape the `;`.
fn plain_dash_arrays(svg: &str) -> String {
    const NAME: &str = "stroke-dasharray:";
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find(NAME) {
        let (head, tail) = rest.split_at(i + NAME.len());
        out.push_str(head);
        let end = tail.find([';', '}', '"', '<']).unwrap_or(tail.len());
        let value = &tail[..end];
        match value.trim_end().strip_suffix("!important") {
            Some(v) if v != "9,5" && !v.contains('\\') => out.push_str(v.trim_end()),
            _ => out.push_str(value),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn render(diagram: &LaidOut, background: &Background, librsvg: bool) -> String {
    match diagram {
        LaidOut::Flowchart(f) => flowchart_svg(f, background),
        LaidOut::Sequence(s) => sequence::to_svg(s, background),
        LaidOut::Class(c) => class::to_svg(c, background),
        LaidOut::State(d) => state::to_svg(d, background),
        LaidOut::Git(g) => git::to_svg(g, background),
        LaidOut::Er(e) => er::to_svg(e, background),
        LaidOut::XyChart(x) => xychart::to_svg(x, background),
        LaidOut::Gantt(g) => gantt::to_svg(g, background),
        LaidOut::Block(b) => block::to_svg(b, background),
        LaidOut::Requirement(r) => requirement::to_svg(r, background),
        LaidOut::Treemap(t) => treemap::to_svg(t, background),
        LaidOut::Mindmap(m) => mindmap::to_svg(m, background),
        LaidOut::Architecture(a) => architecture::to_svg(a, background),
        LaidOut::Timeline(t) => timeline::to_svg(t, background, librsvg),
        LaidOut::Quadrant(q) => quadrant::to_svg(q, background),
        LaidOut::Radar(r) => radar::to_svg(r, background),
        LaidOut::Pie(p) => pie::to_svg(p, background),
        LaidOut::Kanban(k) => kanban::to_svg(k, background),
        LaidOut::Sankey(d) => sankey::to_svg(d, background, librsvg),
        LaidOut::Journey(j) => journey::to_svg(j, background, librsvg),
        LaidOut::C4(c) => c4::to_svg(c, background, librsvg),
        LaidOut::Packet(p) => packet::to_svg(p, background),
        LaidOut::Venn(v) => venn::to_svg(v, background),
        LaidOut::Ishikawa(i) => ishikawa::to_svg(i, background),
        LaidOut::TreeView(t) => treeview::to_svg(t, background),
        LaidOut::Wardley(w) => wardley::to_svg(w, background),
        LaidOut::EventModel(e) => eventmodeling::to_svg(e, background),
        LaidOut::Zenuml(z) => zenuml::to_svg(z, background),
    }
}

/// The SVG root's `style` attribute for a given background, including a single
/// leading space so it can be concatenated directly after the preceding
/// attribute. `Background::Default` reproduces mermaid's `background-color:
/// white;` exactly (keeping default output byte-identical); `Transparent`
/// omits the attribute entirely (leaving `rgba(0,0,0,0)`).
pub(crate) fn background_attr(background: &Background) -> String {
    match background {
        Background::Default => r#" style="background-color: white;""#.to_string(),
        Background::Transparent => String::new(),
        Background::Color(c) => format!(r#" style="background-color: {};""#, escape(c)),
    }
}

fn flowchart_svg(chart: &LaidOutFlowchart, background: &Background) -> String {
    let mut s = String::new();
    // Content bounding box (origin + size) computed by layout, including edge
    // overflow beyond the node band.
    let (ox, oy) = (chart.origin_x, chart.origin_y);
    let center_x = ox + chart.width / 2.0;
    // A visible title reserves TITLE_SPACE above the diagram (viewBox top shifts
    // up, height grows) and, when it's wider than the content, widens and
    // re-centres the viewBox — mermaid's viewBox is the getBBox of content plus
    // the centred title text (font-size 18) ± an 8px margin.
    let title_space = if chart.title.is_some() {
        TITLE_SPACE
    } else {
        0.0
    };
    let vh = round(chart.height + title_space);
    let vy = round(oy - title_space);
    let (vx, vw) = match &chart.title {
        Some(t) => {
            let tw = crate::text::measure_width(t, TITLE_FONT_SIZE);
            let left = ox.min(center_x - tw / 2.0 - TITLE_MARGIN);
            let right = (ox + chart.width).max(center_x + tw / 2.0 + TITLE_MARGIN);
            (round(left), round(right - left))
        }
        None => (round(ox), round(chart.width)),
    };
    // Accessibility metadata references (only present when acc* were given).
    let mut aria = String::new();
    if chart.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    if chart.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{id}" width="{vw}" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" class="flowchart" "#,
            r#"height="{vh}" viewBox="{vx} {vy} {vw} {vh}" role="graphics-document document" "#,
            r#"aria-roledescription="flowchart-v2"{aria}{bg}>"#,
        ),
        id = ID,
        vw = vw,
        vx = vx,
        vh = vh,
        vy = vy,
        aria = aria,
        bg = background_attr(background),
    );

    // <title>/<desc> from accTitle/accDescr, before <style> (mermaid's order).
    if let Some(t) = &chart.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &chart.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }

    // 1. <style> — mermaid's stylesheet with the theme's colours. Crucially it
    //    centres node labels (`text-anchor:middle`) and gives edge labels a
    //    background; without it our labels are left-anchored (off-centre). The
    //    comparator ignores <style> text, so this adds no structural diff.
    let palette = chart.theme_vars.palette();
    let pal = &palette;
    let font = chart.theme_vars.font();
    let _ = write!(s, "<style>{}</style>", chart.theme_vars.stylesheet(STYLE));

    // 2. wrapper <g> with markers + the (possibly nested) g.root tree.
    let (rel_nodes, rel_edges, rel_clusters) = scope_relative(chart);

    let elk = chart.engine == crate::ir::LayoutEngine::Elk;
    s.push_str("<g>");
    s.push_str(&markers::block(ID));
    if !elk {
        let draw = FlowDraw {
            ranks: &chart.member_rank,
            roughness: chart.look.roughness(),
            pal,
            font,
        };
        render_scope(
            &mut s,
            &draw,
            &rel_nodes,
            &rel_edges,
            &rel_clusters,
            &chart.scope_offsets,
            None,
            (0.0, 0.0),
        );
    }
    // Colour-matched markers for stroke-coloured edges (one per id, first-seen
    // order) — mermaid appends these after g.root.
    let mut seen: Vec<String> = Vec::new();
    for e in &chart.edges {
        let Some(c) = e.stroke.as_deref() else {
            continue;
        };
        let c = match chart.look {
            crate::ir::Look::Classic => c.to_string(),
            crate::ir::Look::HandDrawn => sketched_marker_color(c),
        };
        for (side, kind) in [("Start", e.arrow_start), ("End", e.arrow_end)] {
            let Some(name) = marker_name(kind) else {
                continue;
            };
            let marker = format!("{name}{side}_{}", markers::color_slug(&c));
            if !seen.contains(&marker) {
                s.push_str(&markers::colored(ID, name, side, &c));
                seen.push(marker);
            }
        }
    }
    s.push_str("</g>"); // close wrapper g

    // 3. drop-shadow filter defs (verbatim mermaid).
    let _ = write!(
        s,
        concat!(
            r#"<defs><filter id="{id}-drop-shadow" height="130%" width="130%">"#,
            r##"<feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"/>"##,
            r#"</filter></defs>"#,
            r#"<defs><filter id="{id}-drop-shadow-small" height="150%" width="150%">"#,
            r##"<feDropShadow dx="2" dy="2" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"/>"##,
            r#"</filter></defs>"#,
        ),
        id = ID,
        flood = if chart.theme == crate::ir::Theme::Dark {
            "#FFFFFF"
        } else {
            "#000000"
        },
    );

    // 3b. Non-default themes append a `<linearGradient>` (the neo-look gradient
    //     stroke) after the defs and before the title — mermaid emits it for
    //     every theme except default, so matching it keeps themed diagrams from
    //     showing a spurious "missing element" diff.
    if let Some((stop0, stop1)) = pal.gradient_stops {
        let _ = write!(
            s,
            concat!(
                r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" "#,
                r#"x1="0%" y1="0%" x2="100%" y2="0%">"#,
                r#"<stop offset="0%" stop-color="{s0}" stop-opacity="1"/>"#,
                r#"<stop offset="100%" stop-color="{s1}" stop-opacity="1"/></linearGradient>"#,
            ),
            id = ID,
            s0 = escape(stop0),
            s1 = escape(stop1),
        );
    }

    // 3c. ELK: the diagram groups follow the defs as direct svg children.
    if elk {
        render_elk_groups(&mut s, chart, chart.look.roughness(), pal, font);
    }

    // 4. Visible title (last svg child), horizontally centred above the diagram.
    if let Some(t) = &chart.title {
        let _ = write!(
            s,
            r#"<text text-anchor="middle" x="{}" y="-25" class="flowchartTitleText">{}</text>"#,
            round(center_x),
            escape(t),
        );
    }

    s.push_str("</svg>");
    s
}

/// The diagram's nodes, edges and clusters shifted into the local frame of the
/// layout scope each belongs to. Extracted subgraphs render inside a translated
/// `g.root`, so each element's absolute coordinates are made relative to its
/// scope; the group transform re-applies the offset (matching mermaid's DOM
/// exactly). Clusters come back sorted into mermaid's render order.
pub(crate) fn scope_relative(
    chart: &LaidOutFlowchart,
) -> (Vec<PlacedNode>, Vec<PlacedEdge>, Vec<PlacedCluster>) {
    //    Extracted subgraphs render inside a translated g.root, so shift each
    //    element's absolute coordinates into its scope's local frame; the group
    //    transform re-applies the offset (matching mermaid's DOM exactly).
    let off = |h: Option<usize>| h.map(|s| chart.scope_offsets[s]).unwrap_or((0.0, 0.0));
    let rel_nodes: Vec<PlacedNode> = chart
        .nodes
        .iter()
        .map(|n| {
            let (dx, dy) = off(n.home);
            PlacedNode {
                cx: n.cx - dx,
                cy: n.cy - dy,
                ..n.clone()
            }
        })
        .collect();
    let rel_edges: Vec<PlacedEdge> = chart
        .edges
        .iter()
        .map(|e| {
            let (dx, dy) = off(e.home);
            let shift = |points: &[(f64, f64)]| -> Vec<(f64, f64)> {
                points.iter().map(|&(x, y)| (x - dx, y - dy)).collect()
            };
            PlacedEdge {
                points: shift(&e.points),
                cut: e.cut.as_deref().map(shift),
                label_pos: e.label_pos.map(|(x, y)| (x - dx, y - dy)),
                dagre_label_pos: e.dagre_label_pos.map(|(x, y)| (x - dx, y - dy)),
                ..e.clone()
            }
        })
        .collect();
    let mut rel_clusters: Vec<PlacedCluster> = chart
        .clusters
        .iter()
        .map(|c| {
            let (dx, dy) = off(if c.extracted {
                Some(c.sg_index)
            } else {
                c.home
            });
            PlacedCluster {
                cx: c.cx - dx,
                cy: c.cy - dy,
                ..c.clone()
            }
        })
        .collect();
    rel_clusters.sort_by_key(|c| c.order);
    (rel_nodes, rel_edges, rel_clusters)
}

/// mermaid's flowchart stylesheet, its colours left as `${variable}`s. Scoped
/// to the diagram id so it doesn't leak. Node/edge/label styling lives here, as
/// in mermaid (which is why label centering is not a `text-anchor` attribute).
/// Presentation attributes lose to its rules; inline `style=` (classDef
/// colours) still wins, so styled nodes keep their fill. The comparator ignores
/// <style> text, so it affects visual fidelity but not the structural diff.
const STYLE: &str = include_str!("../resources/flowchart/style.css");

/// How a diagram type draws the members of a layout scope. Flowcharts and
/// class diagrams share mermaid's dagre-wrapper DOM (`g.root` > clusters,
/// edgePaths, edgeLabels, nodes, with extracted subgraphs nested) but draw
/// their nodes, edges and labels differently.
pub(crate) trait ScopeDraw {
    /// One cluster (subgraph / namespace) box with its title.
    fn cluster(&self, s: &mut String, cluster: &PlacedCluster, dom_id: &str);
    /// One edge's path.
    fn edge_path(&self, s: &mut String, edge: &PlacedEdge, nodes: &[PlacedNode]);
    /// The `edgeLabels` group's contents for a scope's edges.
    fn edge_labels(&self, s: &mut String, edges: &[&PlacedEdge], nodes: &[PlacedNode]);
    /// One node.
    fn node(&self, s: &mut String, node: &PlacedNode);
    /// Where an extracted subgraph's nested `g.root` and a node fall in their
    /// scope's `nodes` group, when the two are interleaved (mermaid inserts
    /// both in `graph.nodes()` order). `None` keeps the nested roots ahead of
    /// all the nodes.
    fn member_rank(&self, _member: Member<'_>) -> Option<usize> {
        None
    }
}

/// A member of a scope's `nodes` group, for [`ScopeDraw::member_rank`].
#[derive(Clone, Copy)]
pub(crate) enum Member<'a> {
    /// An extracted subgraph's nested `g.root`.
    Root(&'a PlacedCluster),
    /// A node.
    Node(&'a PlacedNode),
}

/// The flowchart's [`ScopeDraw`].
struct FlowDraw<'a> {
    ranks: &'a std::collections::HashMap<String, usize>,
    roughness: f64,
    pal: &'a Palette<'a>,
    font: Font,
}

impl ScopeDraw for FlowDraw<'_> {
    fn cluster(&self, s: &mut String, cluster: &PlacedCluster, dom_id: &str) {
        let title = cluster.title_label();
        render_cluster(s, cluster, dom_id, self.roughness, self.pal, &title);
    }
    fn edge_path(&self, s: &mut String, edge: &PlacedEdge, nodes: &[PlacedNode]) {
        render_edge_path(s, edge, nodes, self.roughness);
    }
    fn edge_labels(&self, s: &mut String, edges: &[&PlacedEdge], _nodes: &[PlacedNode]) {
        for edge in edges {
            render_edge_label(s, edge, self.font);
        }
    }
    fn node(&self, s: &mut String, node: &PlacedNode) {
        render_node(s, node, self.roughness, self.pal);
    }
    fn member_rank(&self, member: Member<'_>) -> Option<usize> {
        let rank = match member {
            Member::Root(c) => self.ranks.get(&crate::layout::class::namespace_key(&c.id)),
            Member::Node(n) => self.ranks.get(&n.id),
        };
        rank.copied()
    }
}

/// Emit one layout scope's `g.root` (clusters, edgePaths, edgeLabels, nodes).
/// `owner` is `None` for the diagram root, or a subgraph index for a separately
/// laid-out (extracted) subgraph. Extracted child subgraphs are emitted as
/// nested `g.root` groups inside this scope's `nodes` group, mirroring mermaid.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_scope(
    s: &mut String,
    draw: &dyn ScopeDraw,
    nodes: &[PlacedNode],
    edges: &[PlacedEdge],
    clusters: &[PlacedCluster],
    scope_offsets: &[(f64, f64)],
    owner: Option<usize>,
    parent_off: (f64, f64),
) {
    // A nested (extracted-subgraph) g.root carries the offset that positions its
    // (otherwise local) contents; the root g.root has no transform.
    match owner {
        Some(sg) => {
            let (ax, ay) = scope_offsets[sg];
            let _ = write!(
                s,
                r#"<g class="root" transform="translate({}, {})">"#,
                round(ax - parent_off.0),
                round(ay - parent_off.1)
            );
        }
        None => s.push_str(r#"<g class="root">"#),
    }
    let my_off = owner.map(|sg| scope_offsets[sg]).unwrap_or((0.0, 0.0));

    // mermaid emits subgraphs (cluster rects and, below, nested groups) in
    // reverse definition order; leaf nodes stay in definition order.
    s.push_str(r#"<g class="clusters">"#);
    for cluster in clusters {
        // An extracted subgraph draws its own rect in its own scope; an inline
        // cluster draws in the scope it belongs to.
        let here = if cluster.extracted {
            Some(cluster.sg_index) == owner
        } else {
            cluster.home == owner
        };
        if here {
            let dom_id = format!("{ID}-{}", escape(&cluster.id));
            draw.cluster(s, cluster, &dom_id);
        }
    }
    s.push_str("</g>");

    s.push_str(r#"<g class="edgePaths">"#);
    for edge in edges.iter().filter(|e| e.home == owner) {
        draw.edge_path(s, edge, nodes);
    }
    s.push_str("</g>");

    s.push_str(r#"<g class="edgeLabels">"#);
    let here: Vec<&PlacedEdge> = edges.iter().filter(|e| e.home == owner).collect();
    draw.edge_labels(s, &here, nodes);
    s.push_str("</g>");

    s.push_str(r#"<g class="nodes">"#);
    // Nested extracted subgraphs come *first* unless the drawer interleaves
    // them: mermaid walks `graph.nodes()` in dagre insertion order and, for a
    // flowchart, its renderer registers cluster nodes ahead of the plain
    // vertices, so each nested `g.root` lands before its siblings.
    // (Clusters are pre-sorted into mermaid's reverse-definition order.)
    let mut members: Vec<Member> = clusters
        .iter()
        .filter(|c| c.extracted && c.home == owner)
        .map(Member::Root)
        .chain(nodes.iter().filter(|n| n.home == owner).map(Member::Node))
        .collect();
    // A stable sort, so members without a rank keep their places.
    members.sort_by_key(|m| draw.member_rank(*m).unwrap_or(0));
    for m in members {
        match m {
            Member::Root(cluster) => render_scope(
                s,
                draw,
                nodes,
                edges,
                clusters,
                scope_offsets,
                Some(cluster.sg_index),
                my_off,
            ),
            Member::Node(node) => draw.node(s, node),
        }
    }
    s.push_str("</g>");

    s.push_str("</g>"); // close g.root
}

/// mermaid's ELK renderer DOM: flat `subgraphs`, `nodes`, `edges edgePaths`
/// and `edgeLabels` groups. Clusters and nodes come pre-ordered by layout (in
/// the order mermaid inserts them), edges in definition order.
fn render_elk_groups(
    s: &mut String,
    chart: &LaidOutFlowchart,
    roughness: f64,
    pal: &Palette,
    font: Font,
) {
    let mut clusters: Vec<&PlacedCluster> = chart.clusters.iter().collect();
    clusters.sort_by_key(|c| c.order);
    s.push_str(r#"<g class="subgraphs">"#);
    for c in clusters {
        s.push_str(r#"<g class="subgraph">"#);
        // mermaid's ELK renderer passes the whole cluster *object* as the id,
        // so every ELK cluster group is literally `id="[object Object]"`.
        render_cluster(s, c, "[object Object]", roughness, pal, &c.title_label());
        s.push_str("</g>");
    }
    s.push_str("</g>");
    s.push_str(r#"<g class="nodes">"#);
    for node in &chart.nodes {
        render_node(s, node, roughness, pal);
    }
    s.push_str("</g>");
    s.push_str(r#"<g class="edges edgePaths">"#);
    for edge in &chart.edges {
        render_elk_edge_path(s, edge, roughness);
    }
    s.push_str("</g>");
    s.push_str(r#"<g class="edgeLabels">"#);
    for edge in &chart.edges {
        // mermaid follows an unlabelled edge's label with a bare group holding
        // only a dimensionless background rect; it draws nothing, so it is
        // omitted (like the other placeholder rects, see render_node).
        render_edge_label(s, edge, font);
    }
    s.push_str("</g>");
}

/// An ELK edge: the (already clipped) orthogonal route, pulled back at the
/// arrowheads and drawn with mermaid's `rounded` corners.
fn render_elk_edge_path(s: &mut String, edge: &PlacedEdge, roughness: f64) {
    let pts = crate::layout::elk::marker_offsets(&edge.points, edge.arrow_start, edge.arrow_end);
    let d = crate::layout::elk::rounded_path(&pts, false);
    if is_hand_drawn(roughness) {
        emit_sketched_edge(s, edge, &sketch::line(&d));
        return;
    }
    let marker = edge_markers(edge, edge.stroke.as_deref());
    let style = if edge.style.is_empty() {
        ";".to_string()
    } else {
        edge.style.clone()
    };
    let _ = write!(
        s,
        concat!(
            r#"<path d="{d}" id="{id}-{eid}" class="{cls}{anim}" style="{st}" "#,
            r#"data-edge="true" data-et="edge" data-id="{eid}" data-look="classic"{marker}/>"#,
        ),
        d = d,
        id = ID,
        eid = edge_id(edge),
        cls = edge_classes(edge.edge_style),
        anim = animation_class(edge),
        st = escape(&style),
        marker = marker,
    );
}

/// Draw a cluster's box and its `title`.
fn render_cluster(
    s: &mut String,
    cluster: &PlacedCluster,
    dom_id: &str,
    roughness: f64,
    pal: &Palette,
    title: &Label,
) {
    let x = cluster.cx - cluster.width / 2.0;
    let y = cluster.cy - cluster.height / 2.0;
    let label_cls = if is_hand_drawn(roughness) {
        // Theme cluster colours are baked as presentation attributes; the
        // subgraph's own `style` rides along as an `!important` inline override,
        // exactly as mermaid emits it. The group carries no transform: the rough
        // paths are already in the scope's coordinates.
        let _ = write!(
            s,
            r#"<g class="cluster{} " id="{}" data-look="handDrawn"><g>"#,
            class_suffix(&cluster.classes),
            dom_id,
        );
        let drawable = sketch::cluster((x, y), cluster.width, cluster.height, roughness, pal);
        // A hachure fill paints as a stroke, so mermaid renames the subgraph's
        // `fill`. It draws these lines at a fixed weight of 3.
        let fill_style = match css_value(&cluster.shape_style, "fill") {
            Some(f) => format!("stroke:{f} !important"),
            None => String::new(),
        };
        let (_, _, sw, dash) = hand_drawn_colors(&cluster.shape_style, pal);
        let _ = write!(
            s,
            r#"<path d="{}" stroke="{}" stroke-width="3" fill="none" stroke-dasharray="0 0" style="{}"/>"#,
            drawable.fill_path(None),
            escape(pal.cluster_bkg),
            escape(&fill_style),
        );
        let _ = write!(
            s,
            r#"<path d="{}" stroke="{}" stroke-width="{sw}" fill="none" stroke-dasharray="{dash}" style="{}"/>"#,
            drawable.stroke_path(None),
            escape(pal.cluster_border),
            escape(&border_style(&cluster.shape_style)),
        );
        s.push_str("</g>");
        "cluster-label "
    } else {
        let _ = write!(
            s,
            r#"<g class="cluster{}" id="{}" data-look="classic"><rect{} x="{}" y="{}" width="{}" height="{}"/>"#,
            class_suffix(&cluster.classes),
            dom_id,
            style_attr(&cluster.shape_style),
            round(x),
            round(y),
            round(cluster.width),
            round(cluster.height),
        );
        "cluster-label"
    };
    // The label sits centred at the top of the cluster box.
    let label_x = cluster.cx - title.width / 2.0;
    let _ = write!(
        s,
        r#"<g class="{}" transform="translate({}, {})"><g>"#,
        label_cls,
        round(label_x),
        round(y),
    );
    // mermaid also emits a dimensionless `<rect class="background">` here; it
    // draws nothing and SVG consumers warn about it, so we omit it (the
    // compliance diff drops such rects from the oracle side too).
    render_label(s, title, false, "");
    s.push_str("</g></g></g>");
}

/// The declarations of a `;`-separated style that concern the stroke (mermaid's
/// `borderStyles`), for a hand-drawn cluster's outline.
fn border_style(style: &str) -> String {
    style
        .split(';')
        .filter(|decl| {
            decl.split_once(':')
                .is_some_and(|(k, _)| k.contains("stroke"))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// One of a self-loop's hidden points (mermaid's `labelRect`): a 0.1px rect and
/// an empty label.
pub(crate) fn render_loop_point(s: &mut String, id: &str, (cx, cy): (f64, f64)) {
    let _ = write!(
        s,
        concat!(
            r#"<g class="label edgeLabel" id="{}" transform="translate({}, {})">"#,
            r#"<rect width="0.1" height="0.1"/><g class="label" style="" transform="translate(0, 0)">"#,
            r#"<rect/><g><rect class="background" style="stroke: none"/><text y="-10.1" style="">"#,
            r#"<tspan class="text-outer-tspan row" x="0" y="-0.1em" dy="1.1em"/></text></g></g></g>"#,
        ),
        escape(id),
        round(cx),
        round(cy),
    );
}

fn render_node(s: &mut String, node: &PlacedNode, roughness: f64, pal: &Palette) {
    if node.shape == NodeShape::LoopPoint {
        render_loop_point(s, &node.id, (node.cx, node.cy));
        return;
    }
    // The hand-drawn look uses mermaid's rough-node group (`rough-node default`,
    // `data-look="handDrawn"`); the classic look uses the flat `node default`
    // group. mermaid emits a trailing space after `default` for rough nodes.
    // The state circles are plain nodes in either look.
    let state = matches!(node.shape, NodeShape::SmallCircle | NodeShape::FramedCircle);
    let (classes, look) = if let Some(asset) = &node.asset {
        // These groups do not name the node's classes, in either look.
        let look = match is_hand_drawn(roughness) {
            true => "handDrawn",
            false => "classic",
        };
        (asset::group_classes(asset).to_string(), look)
    } else if is_hand_drawn(roughness) && state {
        ("node default".to_string(), "handDrawn")
    } else if is_hand_drawn(roughness) {
        (
            format!("rough-node default {} ", node.classes.join(" ")),
            "handDrawn",
        )
    } else {
        (
            format!("node default{}", class_suffix(&node.classes)),
            "classic",
        )
    };
    let place = format!(
        r#" data-look="{look}" transform="translate({}, {})""#,
        round(node.cx),
        round(node.cy),
    );
    // A linked node is wrapped in `<a>`, which then takes the node's
    // `data-look` and position.
    if let Some(link) = &node.click.link {
        let _ = write!(s, r#"<a xlink:href="{}""#, escape_attr(link));
        if let Some(target) = &node.click.target {
            let _ = write!(s, r#" target="{}""#, escape_attr(target));
        }
        let _ = write!(s, "{place}>");
    }
    let _ = write!(
        s,
        r#"<g class="{classes}" id="{ID}-flowchart-{}-0""#,
        escape(&node.id),
    );
    if let Some(tip) = &node.click.tooltip {
        let _ = write!(s, r#" title="{}""#, escape_attr(tip));
    }
    if node.click.link.is_none() {
        s.push_str(&place);
    }
    s.push('>');
    render_node_body(s, node, roughness, pal);
    s.push_str("</g>");
    if node.click.link.is_some() {
        s.push_str("</a>");
    }
}

/// The contents of a node's group: its shape and label.
fn render_node_body(s: &mut String, node: &PlacedNode, roughness: f64, pal: &Palette) {
    if let Some(asset) = &node.asset {
        asset::render(s, node, asset, roughness, pal);
        return;
    }
    render_shape(s, node, roughness, pal);
    // Icon shapes (fork/join, the state start/stop/junction circles, the crossed
    // circle, lightning bolt) are fixed-size glyphs that mermaid draws
    // with *no* label: their handlers set `node.label = ""` and never call
    // `labelHelper`, so the node group has no `g.label` child at all. Emit the
    // shape and stop, matching the oracle DOM.
    if is_labelless(node.shape) {
        return;
    }
    let (label_x, sep, label_y) = label_shift(node);
    // Label styles (color/font) sit on the g.label; the <text> gets them with
    // `color:` rewritten to `fill:` (see render_text), matching mermaid.
    let _ = write!(
        s,
        r#"<g class="label"{} transform="translate({}{sep}{})"><g>"#,
        style_attr(&node.label_style),
        round(label_x),
        round(label_y),
    );
    // mermaid's label also carries a bare `<rect/>` placeholder and a
    // dimensionless `<rect class="background">`. Neither draws anything and
    // SVG consumers (e.g. usvg) warn about width-less rects, so both are
    // omitted (the compliance diff drops them from the oracle side too).
    // An hourglass keeps its label group, but empty.
    if node.shape == NodeShape::Hourglass {
        render_no_label(s, false, &node.label_style);
    } else {
        render_label(s, &node_label(node), false, &node.label_style);
    }
    s.push_str("</g></g>");
    // A hand-drawn data store's top and bottom edges follow its label.
    if node.shape == NodeShape::DataStore && is_hand_drawn(roughness) {
        sketch::data_store_edges(s, node, roughness, pal);
    }
}

/// The ` style="…"` attribute for an inline style, or empty when unstyled.
fn style_attr(style: &str) -> String {
    if style.is_empty() {
        String::new()
    } else {
        format!(r#" style="{}""#, escape(style))
    }
}

/// A trailing class-list suffix (` foo bar`) for the group's `class` attribute,
/// or empty. mermaid appends applied class names after the base classes.
fn class_suffix(classes: &[String]) -> String {
    if classes.is_empty() {
        String::new()
    } else {
        format!(" {}", classes.join(" "))
    }
}

/// Emit the node's outline shape, centred at the group origin.
fn render_shape(s: &mut String, node: &PlacedNode, roughness: f64, pal: &Palette) {
    let (hw, hh) = (node.width / 2.0, node.height / 2.0);
    let st = style_attr(&node.shape_style);
    // Per-node hand-drawn colours (classDef/`style` fill/stroke, or theme
    // defaults). Baked into the rough paths for the hand-drawn look.
    let (hd_fill, hd_stroke, hd_sw, hd_dash) = hand_drawn_colors(&node.shape_style, pal);
    let colors = (&*hd_fill, &*hd_stroke, &*hd_sw, &*hd_dash);
    let hd = is_hand_drawn(roughness);
    let gen = roughr::Generator::new();
    let o = rough_options(roughness, pal);
    // The options for a detail that is filled solid in either look.
    let mut solid = o.clone();
    solid.fill_style = "solid".to_string();
    let emit = |s: &mut String, drawable: &roughr::Drawable, evenodd: bool| {
        emit_look_drawable(s, drawable, evenodd, &st, roughness, colors);
    };
    // The shapes mermaid sketches from a list of points, in both looks.
    let trace = |s: &mut String| {
        emit(s, &gen.path(&path_from_points(&outline(node)), &o), false);
    };
    match node.shape {
        // Drawn by `render_loop_point`.
        NodeShape::LoopPoint => {}
        NodeShape::Rectangle | NodeShape::DataStore if hd => {
            let drawable = gen.rectangle(-hw, -hh, node.width, node.height, &o);
            let _ = write!(s, r#"<g class="basic label-container"{}>"#, own_style(node));
            if node.shape == NodeShape::DataStore {
                emit_fill(s, &drawable, false, "", &hd_fill);
            } else {
                emit(s, &drawable, false);
            }
            s.push_str("</g>");
        }
        NodeShape::Rectangle | NodeShape::DataStore => {
            // DataStore (`@{shape: datastore}`) is the same rect but with its
            // vertical sides dashed away: a `stroke-dasharray` of the rect's own
            // width/height draws only the top and bottom edges.
            let dash = if matches!(node.shape, NodeShape::DataStore) {
                format!(
                    r#" stroke-dasharray="{} {}""#,
                    round(node.width),
                    round(node.height)
                )
            } else {
                String::new()
            };
            let _ = write!(
                s,
                r#"<rect class="basic label-container"{st} x="{}" y="{}" width="{}" height="{}"{dash}/>"#,
                round(-hw),
                round(-hh),
                round(node.width),
                round(node.height),
            );
        }
        // The stadium is *not* a `<rect rx>` in either look: mermaid's `stadium`
        // shape samples a point list and hands it to rough.js (roughness 0 for
        // the classic look), so the oracle DOM is a
        // `<g class="basic label-container outer-path">` holding the fill +
        // stroke paths. Only the rounded rectangle stays a `<rect>`.
        //
        // The other shapes here are drawn the same way, around their own points.
        NodeShape::Stadium
        | NodeShape::NotchedPentagon
        | NodeShape::Delay
        | NodeShape::SlopedRect
        | NodeShape::CurvedTrapezoid
        | NodeShape::Hourglass
        | NodeShape::Document
        | NodeShape::Odd
        | NodeShape::BowTieRect
        | NodeShape::WaveRect
        | NodeShape::Triangle
        | NodeShape::FlippedTriangle
        | NodeShape::LightningBolt => {
            s.push_str(&outline_group(node));
            trace(s);
            s.push_str("</g>");
        }
        NodeShape::RoundedRectangle if hd => {
            let d = rounded_rect_path(-hw, -hh, node.width, node.height, 5.0);
            let _ = write!(s, r#"<g class="basic label-container"{}>"#, own_style(node));
            emit(s, &gen.path(&d, &o), false);
            s.push_str("</g>");
        }
        NodeShape::RoundedRectangle => {
            let _ = write!(
                s,
                r#"<rect class="basic label-container"{st} x="{}" y="{}" rx="5" ry="5" width="{}" height="{}"/>"#,
                round(-hw),
                round(-hh),
                round(node.width),
                round(node.height),
            );
        }
        NodeShape::Circle if hd => {
            let _ = write!(s, r#"<g class="basic label-container"{}>"#, own_style(node));
            emit(s, &gen.circle(0.0, 0.0, node.width, &o), false);
            s.push_str("</g>");
        }
        NodeShape::Circle => {
            // Centred at the node group's origin (the group is already
            // translated to the node centre), matching mermaid's `cx=0 cy=0`.
            let _ = write!(
                s,
                r#"<circle class="basic label-container"{st} cx="0" cy="0" r="{}"/>"#,
                round(node.width / 2.0),
            );
        }
        NodeShape::Rhombus
        | NodeShape::Hexagon
        | NodeShape::Parallelogram
        | NodeShape::LeanLeft
        | NodeShape::Trapezoid
        | NodeShape::InvTrapezoid
        | NodeShape::NotchedRect
            if hd =>
        {
            let (tx, ty) = polygon_shift(node);
            // mermaid sets the node's own style, then the resolved one over it.
            let style = if node.shape_style.is_empty() {
                own_style(node)
            } else {
                style_attr(&node.shape_style)
            };
            let _ = write!(s, r#"<g transform="translate({tx}, {ty})"{style}>"#);
            trace(s);
            s.push_str("</g>");
        }
        NodeShape::Rhombus => {
            // mermaid `question`: a square diamond of side `side`, points laid
            // out in [0,side]×[-side,0] then translated to centre it.
            let side = node.width;
            let _ = write!(
                s,
                r#"<polygon class="label-container"{st} points="{},0 {},{} {},{} 0,{}" transform="translate({}, {})"/>"#,
                round(side / 2.0),
                round(side),
                round(-side / 2.0),
                round(side / 2.0),
                round(-side),
                round(-side / 2.0),
                round(-side / 2.0 + 0.5),
                round(side / 2.0),
            );
        }
        // Exact `<polygon>`s (insertPolygonShape).
        NodeShape::Hexagon
        | NodeShape::Parallelogram
        | NodeShape::LeanLeft
        | NodeShape::Trapezoid
        | NodeShape::InvTrapezoid
        | NodeShape::NotchedRect => {
            let (tx, ty) = polygon_shift(node);
            emit_polygon(s, &outline(node), tx, ty, &st);
        }
        NodeShape::Subroutine if hd => {
            // The outer rectangle, then the right and left bars (inset 8px) as
            // siblings.
            let _ = write!(s, r#"<g class="basic label-container"{}>"#, own_style(node));
            let rect = gen.rectangle(-hw, -hh, node.width, node.height, &o);
            emit(s, &rect, false);
            s.push_str("</g>");
            for x in [hw - 8.0, 8.0 - hw] {
                emit_sketch_line(s, &gen.line(x, -hh, x, hh, &o), colors);
            }
        }
        NodeShape::Subroutine => {
            let (tx, ty) = polygon_shift(node);
            emit_polygon(s, &outline(node), tx, ty, &st);
        }
        NodeShape::Cylinder if hd => {
            let w = node.width;
            let (rx, ry) = (w / 2.0, crate::layout::cylinder_ry(w));
            let h = node.height - 2.0 * ry; // the body, without the caps
            let nw = -w;
            let outer = format!(
                "M0,{ry} M{w},{ry} a{rx},{ry} 0,0,0 {nw},0 l0,{h} a{rx},{ry} 0,0,0 {w},0 l0,{nh}",
                nh = -h,
            );
            let front = format!("M{},{} a{rx},{ry} 0,0,0 {w},0", -rx, -h / 2.0);
            let _ = write!(
                s,
                r#"<g class="basic label-container"{} label-offset-y="{ry}" transform="translate({}, {})">"#,
                own_style(node),
                -rx,
                -hh,
            );
            emit(s, &gen.path(&outer, &o), false);
            s.push_str("</g>");
            emit_sketch_line(s, &gen.path(&front, &o), colors);
        }
        NodeShape::Cylinder => {
            // mermaid's `[(db)]` is a 3D cylinder path: full top ellipse (two
            // arcs), body sides, and the bottom front ellipse arc. `ry` is the
            // cap radius; the body height is the total minus the two caps.
            let w = node.width;
            let ry = crate::layout::cylinder_ry(w);
            let rx = w / 2.0;
            let body = node.height - 2.0 * ry;
            let _ = write!(
                s,
                concat!(
                    r#"<path{st} d="M0,{ry} a{rx},{ry} 0,0,0 {w},0 a{rx},{ry} 0,0,0 {nw},0 "#,
                    r#"l0,{body} a{rx},{ry} 0,0,0 {w},0 l0,{nbody}" "#,
                    r#"class="basic label-container outer-path" label-offset-y="{ry}" "#,
                    r#"transform="translate({tx}, {ty})"/>"#,
                ),
                st = st,
                ry = round(ry),
                rx = round(rx),
                w = round(w),
                nw = round(-w),
                body = round(body),
                nbody = round(-body),
                tx = round(-w / 2.0),
                ty = round(-node.height / 2.0),
            );
        }
        // mermaid's `solidStateFill`: hachure and outline in the line colour.
        NodeShape::SmallCircle if hd => {
            let mut o = gen.default_options();
            o.roughness = roughness;
            o.fill = Some(pal.line_color.to_string());
            o.hachure_angle = 120.0;
            o.hachure_gap = 4.0;
            o.fill_weight = 2.0;
            o.seed = 1;
            let circle = gen.circle(0.0, 0.0, 14.0, &o);
            let _ = write!(
                s,
                concat!(
                    r#"<g class="state-start" r="7" width="14" height="14">"#,
                    r#"<path d="{}" stroke="{c}" stroke-width="2" fill="none"/>"#,
                    r#"<path d="{}" stroke="{c}" stroke-width="1" fill="none"/></g>"#,
                ),
                circle.fill_path(None),
                circle.stroke_path(None),
                c = escape(pal.line_color),
            );
        }
        // Small start circle: fixed r=7, no label. mermaid emits width/height too.
        NodeShape::SmallCircle => {
            let _ = write!(
                s,
                r#"<circle class="state-start"{st} r="7" width="14" height="14"/>"#,
            );
        }
        // Two concentric rough circles, less rough than the other shapes.
        NodeShape::DoubleCircle if hd => {
            let _ = write!(
                s,
                r#"<g class="default{} "{}>"#,
                class_suffix(&node.classes),
                own_style(node)
            );
            let mut o = o.clone();
            o.roughness = 0.2;
            for (r, sw) in [(hw, "2.5"), (hw - 5.0, "1.5")] {
                s.push_str("<g>");
                let circle = gen.circle(0.0, 0.0, 2.0 * r, &o);
                emit_drawable(
                    s,
                    &circle,
                    false,
                    "",
                    Some(&hd_fill),
                    &hd_stroke,
                    sw,
                    &hd_dash,
                );
                s.push_str("</g>");
            }
            s.push_str("</g>");
        }
        // Double circle: a `<g>` holding an outer and an inner circle (gap 5).
        NodeShape::DoubleCircle => {
            let outer = node.width / 2.0;
            let _ = write!(
                s,
                concat!(
                    r#"<g class="basic label-container"{st}>"#,
                    r#"<circle class="outer-circle"{st} r="{outer}" cx="0" cy="0"/>"#,
                    r#"<circle class="inner-circle"{st} r="{inner}" cx="0" cy="0"/></g>"#,
                ),
                st = st,
                outer = round(outer),
                inner = round(outer - 5.0),
            );
        }
        // Divided rectangle: mermaid renders it via rough.js `rc.polygon` — a
        // fill path plus a sketch stroke path, both emitted through `roughr`
        // (matching mermaid's dividedRectangle handler). The polygon traces the
        // outline and doubles back along the divider line near the top.
        NodeShape::DividedRect => {
            let w = node.width;
            let h_inner = node.height / 1.2;
            let off = h_inner * 0.2;
            let x = -w / 2.0;
            let y = -h_inner / 2.0 - off / 2.0;
            let pts = [
                [x, y + off],
                [-x, y + off],
                [-x, -y],
                [x, -y],
                [x, y],
                [-x, y],
                [-x, y + off],
            ];
            let drawable = gen.polygon(&pts, &o);
            let _ = write!(s, r#"<g class="basic label-container outer-path">"#);
            emit(s, &drawable, true);
            s.push_str("</g>");
        }
        // Lined/shaded process: mermaid `rc.polygon` — a rectangle plus a left
        // bar (the polygon doubles back along the divider). rc.polygon sets
        // `fill-rule="evenodd"`.
        NodeShape::LinedProcess => {
            let frame = 8.0;
            let total_w = node.width;
            let h = node.height;
            let w = total_w - frame;
            let x = frame - total_w / 2.0;
            let y = -h / 2.0;
            let pts = [
                [x, y],
                [x + w, y],
                [x + w, y + h],
                [x - frame, y + h],
                [x - frame, y],
                [x, y],
                [x, y + h],
            ];
            let drawable = gen.polygon(&pts, &o);
            let _ = write!(
                s,
                r#"<g class="basic label-container outer-path"{}>"#,
                style_attr(&node.style_text)
            );
            emit(s, &drawable, true);
            s.push_str("</g>");
        }
        // Window pane: mermaid renders it via rough.js `rc.path` with a single
        // `d` holding three subpaths — the outer rectangle plus the horizontal
        // and vertical divider lines (the quadrant cross). `roughr` produces the
        // fill (outer rectangle) and the stroke (rectangle + cross). Wrapped in a
        // `<g translate(5,5)>` (rectOffset/2), matching the windowPane handler.
        NodeShape::WindowPane => {
            let ro = 10.0;
            let w = node.width - ro;
            let h = node.height - ro;
            let x = -w / 2.0;
            let y = -h / 2.0;
            let path_d = format!(
                "M{},{} L{},{} L{},{} L{},{} L{},{} M{},{} L{},{} M{},{} L{},{}",
                x - ro,
                y - ro,
                x + w,
                y - ro,
                x + w,
                y + h,
                x - ro,
                y + h,
                x - ro,
                y - ro,
                x - ro,
                y,
                x + w,
                y,
                x,
                y - ro,
                x,
                y + h,
            );
            let drawable = gen.path(&path_d, &o);
            let _ = write!(
                s,
                r#"<g transform="translate(5, 5)" class="basic label-container outer-path">"#
            );
            emit(s, &drawable, false);
            s.push_str("</g>");
        }
        // Stacked rectangle / multi-process: mermaid draws an outer and an inner
        // `rc.path`, each collapsed to one element via `mergePaths` for the
        // classic look. The dagre bbox overflows the body by `rectOffset` (5) on
        // each side, so recover `w = node.width - 10`, `h = node.height - 10`.
        NodeShape::StackedRect => {
            let ro = 5.0;
            let (x, y) = (-hw + ro, -hh + ro);
            let inner = [
                [x, y + ro],
                [-x - ro, y + ro],
                [-x - ro, -y],
                [-x, -y],
                [-x, y],
                [x, y],
            ];
            s.push_str(r#"<g class="basic label-container outer-path">"#);
            for pts in [&outline(node)[..], &inner[..]] {
                let drawable = gen.path(&path_from_points(pts), &o);
                if hd {
                    s.push_str("<g>");
                    emit(s, &drawable, false);
                    s.push_str("</g>");
                } else {
                    emit_merged(s, &drawable, &st, pal);
                }
            }
            s.push_str("</g>");
        }
        // Filled junction circle (filledCircle, r=7, no label): mermaid
        // `rc.circle` (solid), both paths styled `fill: nodeBorder !important`.
        NodeShape::FilledCircle => {
            let drawable = gen.circle(0.0, 0.0, node.width, &solid);
            s.push_str("<g>");
            let fc_style = format!(r#" style="fill: {} !important;""#, escape(pal.node_border));
            emit_drawable(
                s,
                &drawable,
                false,
                &fc_style,
                Some(&hd_fill),
                &hd_stroke,
                &hd_sw,
                &hd_dash,
            );
            s.push_str("</g>");
        }
        // Framed stop circle (stateEnd): an outer `rc.circle` (stroke = line
        // colour, width 2) and a filled inner `rc.circle` (fill/stroke =
        // node border). Inner is nested in its own `<g>`.
        NodeShape::FramedCircle => {
            let outer = gen.circle(0.0, 0.0, node.width, &o);
            // The inner disc is solid in both looks.
            let inner = gen.circle(0.0, 0.0, node.width * 5.0 / 14.0, &solid);
            s.push_str(if hd {
                "<g>"
            } else {
                r#"<g class="outer-path">"#
            });
            emit_drawable(
                s,
                &outer,
                false,
                &st,
                Some(&hd_fill),
                pal.line_color,
                "2",
                &hd_dash,
            );
            s.push_str("<g>");
            emit_drawable(
                s,
                &inner,
                false,
                &st,
                Some(pal.node_border),
                pal.node_border,
                "2",
                &hd_dash,
            );
            s.push_str("</g></g>");
        }
        // Crossed circle (crossedCircle, r=30, no label): a `rc.circle` with an X
        // (`rc.path`) drawn across it; the line's fill is empty. Inner line is
        // nested in its own `<g>`.
        NodeShape::CrossedCircle => {
            let r = node.width / 2.0;
            let circle = gen.circle(0.0, 0.0, node.width, &o);
            // mermaid's createLine: two diagonals through the ±45° points.
            let a = r * (0.5_f64).sqrt();
            let line_d = format!(
                "M {},{} L {},{}\n                   M {},{} L {},{}",
                -a, a, a, -a, a, a, -a, -a
            );
            let line = gen.path(&line_d, &o);
            s.push_str(r#"<g class="outer-path">"#);
            emit(s, &circle, false);
            s.push_str("<g>");
            emit(s, &line, false);
            s.push_str("</g></g>");
        }
        // Lined document (linedWaveEdgedRect): rectangle with a wavy bottom edge
        // plus a left divider line, all traced by a single mermaid `rc.polygon`
        // (the polygon doubles back up the divider). `fill-rule="evenodd"`.
        NodeShape::LinedDocument => {
            s.push_str(&outline_group(node));
            emit(s, &gen.polygon(&outline(node), &o), true);
            s.push_str("</g>");
        }
        // Tagged document (taggedWaveEdgedRectangle) and tagged rectangle
        // (taggedRect): the outline in a nested `<g>`, then a folded-corner tag
        // that is solid in both looks.
        NodeShape::TaggedDocument | NodeShape::TaggedRect => {
            let tag = if node.shape == NodeShape::TaggedDocument {
                let (w, h) = (node.width / 1.1, node.height / 1.25);
                let (tag_w, tag_h) = (0.2 * w, 0.2 * h);
                let x = -w / 2.0 + w / 2.0 * 0.1;
                let y = -h * 1.125 / 2.0 - tag_h * 0.4;
                let mut tag: Vec<[f64; 2]> = vec![
                    [x + w - tag_w, (y + h) * 1.3],
                    [x + w, y + h - tag_h],
                    [x + w, (y + h) * 0.9],
                ];
                tag.extend(full_sine_wave_points(
                    x + w,
                    (y + h) * 1.25,
                    x + w - tag_w,
                    (y + h) * 1.3,
                    -h * 0.02,
                    0.5,
                ));
                tag
            } else {
                let tag = 0.2 * node.height; // TAG_RATIO * totalHeight
                vec![[hw - tag, hh], [hw, hh], [hw, hh - tag]]
            };
            s.push_str(&outline_group(node));
            s.push_str("<g>");
            trace(s);
            s.push_str("</g>");
            emit(s, &gen.path(&path_from_points(&tag), &solid), false);
            s.push_str("</g>");
        }
        // Stacked documents (multiWaveEdgedRectangle): an outer wave-edged
        // "stack" outline plus an inner document in its own `<g>`.
        NodeShape::Documents => {
            let ro = 10.0;
            let outer = outline(node);
            let (x, y) = (-node.width / 2.0 + ro, outer[0][1] - ro);
            let last_y = outer[outer.len() - 10][1];
            let inner = [
                [x, y + ro],
                [-x - ro, y + ro],
                [-x - ro, last_y - ro],
                [-x, last_y - ro],
                [-x, y],
                [x, y],
            ];
            s.push_str(&outline_group(node));
            trace(s);
            s.push_str("<g>");
            emit(s, &gen.path(&path_from_points(&inner), &o), false);
            s.push_str("</g></g>");
        }
        NodeShape::HorizontalCylinder if hd => {
            let h = node.height;
            let (rx, ry) = (crate::layout::cylinder_ry(h), h / 2.0);
            let w = node.width - 2.0 * rx; // the body, without the caps
            let (nw, nh) = (-w, -h);
            let outer = format!(
                "M0,0 M{w},0 a{rx},{ry} 0,0,0 0,{nh} l{nw},0 a{rx},{ry} 0,0,0 0,{h} l{w},0"
            );
            let end = format!("M{},{} a{rx},{ry} 0,0,0 0,{h}", w / 2.0, -ry);
            let _ = write!(
                s,
                r#"<g class="basic label-container"{} label-offset-x="{rx}" transform="translate({}, {ry} )">"#,
                own_style(node),
                -w / 2.0,
            );
            emit(s, &gen.path(&outer, &o), false);
            s.push_str("</g>");
            emit_sketch_line(s, &gen.path(&end, &o), colors);
        }
        // Horizontal cylinder: a cylinder lying on its side (elliptical ends).
        NodeShape::HorizontalCylinder => {
            let rx = hh / 2.5;
            let body = node.width - 2.0 * rx;
            let _ = write!(
                s,
                concat!(
                    r#"<path{st} class="basic label-container outer-path" d="M{nx},{nhh} "#,
                    r#"a{rx},{hh} 0 0 0 0,{hgt} l{body},0 a{rx},{hh} 0 0 0 0,{nhgt} "#,
                    r#"l{nbody},0 M{x2},{nhh} a{rx},{hh} 0 0 1 0,{hgt}"/>"#,
                ),
                st = st,
                nx = round(-hw),
                nhh = round(-hh),
                rx = round(rx),
                hh = round(hh),
                hgt = round(2.0 * hh),
                nhgt = round(-2.0 * hh),
                body = round(body),
                nbody = round(-body),
                x2 = round(-hw + body),
            );
        }
        // Lined (disk) cylinder: a vertical cylinder with an inner top-cap line.
        NodeShape::LinedCylinder if hd => {
            let w = node.width;
            let (rx, ry) = (w / 2.0, crate::layout::cylinder_ry(w));
            let h = node.height - 2.0 * ry; // the body, without the caps
            let nw = -w;
            let outer = format!(
                "M0,{ry} M{w},{ry} a{rx},{ry} 0,0,0 {nw},0 l0,{h} a{rx},{ry} 0,0,0 {w},0 l0,{nh} \
                 M0,{line} a{rx},{ry} 0,0,0 {w},0",
                nh = -h,
                line = ry + h * 0.1,
            );
            let front = format!("M{},{} a{rx},{ry} 0,0,0 {w},0", -rx, -h / 2.0);
            let _ = write!(
                s,
                r#"<g class="basic label-container"{} label-offset-y="{ry}" transform="translate({}, {})">"#,
                own_style(node),
                -rx,
                -hh,
            );
            emit(s, &gen.path(&outer, &o), false);
            s.push_str(r#"</g><g class="line">"#);
            emit(s, &gen.path(&front, &o), false);
            s.push_str("</g>");
        }
        NodeShape::LinedCylinder => {
            let w = node.width;
            let ry = crate::layout::cylinder_ry(w);
            let rx = w / 2.0;
            let body = node.height - 2.0 * ry;
            let _ = write!(
                s,
                concat!(
                    r#"<path{st} d="M0,{ry} a{rx},{ry} 0,0,0 {w},0 a{rx},{ry} 0,0,0 {nw},0 "#,
                    r#"l0,{body} a{rx},{ry} 0,0,0 {w},0 l0,{nbody}" "#,
                    r#"class="basic label-container outer-path" transform="translate({tx}, {ty})"/>"#,
                    r#"<path{st} d="M{tx},{cap} a{rx},{ry} 0,0,0 {w},0" transform="translate(0, {ty})"/>"#,
                ),
                st = st,
                ry = round(ry),
                rx = round(rx),
                w = round(w),
                nw = round(-w),
                body = round(body),
                nbody = round(-body),
                tx = round(-w / 2.0),
                ty = round(-node.height / 2.0),
                cap = round(2.0 * ry),
            );
        }
        // Fork/join: a thin solid bar (no label), mermaid `rc.rectangle` filled
        // and stroked in the theme line colour. The shape `<g>` carries no class
        // in the classic look.
        NodeShape::Fork => {
            let drawable = gen.rectangle(-hw, -hh, node.width, node.height, &o);
            s.push_str("<g>");
            let line = pal.line_color;
            let st = if hd { "" } else { &*st };
            emit_drawable(s, &drawable, false, st, Some(line), line, &hd_sw, &hd_dash);
            s.push_str("</g>");
        }
        // Text block: a borderless rectangle (label only).
        NodeShape::TextBlock => {
            let _ = write!(
                s,
                r#"<rect class="text"{st} rx="0" ry="0" x="{nx}" y="{ny}" width="{w}" height="{h}"/>"#,
                st = st,
                nx = round(-hw),
                ny = round(-hh),
                w = round(2.0 * hw),
                h = round(2.0 * hh),
            );
        }
        NodeShape::Bang | NodeShape::Cloud if hd => {
            let (tw, th) = label_box(node);
            let (d, w, h) = if node.shape == NodeShape::Bang {
                let (w, h) = (tw + 75.0, th + 60.0);
                (crate::layout::mindmap::bang_path(w, w, h), w, h)
            } else {
                let (w, h) = (tw + 15.0, th + 15.0);
                (crate::layout::mindmap::cloud_path(w, h), w, h)
            };
            let _ = write!(
                s,
                r#"<g class="basic label-container"{} transform="translate({}, {})">"#,
                own_style(node),
                -w / 2.0,
                -h / 2.0,
            );
            emit(s, &gen.path(&d, &o), false);
            s.push_str("</g>");
        }
        // Bang / cloud: approximated as an ellipse blob (element + size match).
        NodeShape::Bang | NodeShape::Cloud => {
            let _ = write!(
                s,
                concat!(
                    r#"<path{st} class="basic label-container outer-path" d="M{nx},0 "#,
                    r#"a{hw},{hh} 0 1 0 {w},0 a{hw},{hh} 0 1 0 {nw},0 Z"/>"#,
                ),
                st = st,
                nx = round(-hw),
                hw = round(hw),
                hh = round(hh),
                w = round(2.0 * hw),
                nw = round(-2.0 * hw),
            );
        }
        // Curly braces (curlyBraceLeft / Right / curlyBraces): stroke-only brace
        // outline(s) plus an invisible (stroke-opacity 0) rectangle hit-area,
        // all mermaid `rc.path` with `fill: none`. Wrapper `<g class="text">`.
        NodeShape::BraceLeft | NodeShape::BraceRight | NodeShape::Braces => {
            let (w, h, r) = brace_body(node);
            let shift = match node.shape {
                NodeShape::BraceLeft => r,
                NodeShape::BraceRight => -r,
                _ => r - r / 4.0,
            };
            let _ = write!(
                s,
                r#"<g class="text" transform="translate({}, 0)">"#,
                round(shift)
            );
            let brace = |s: &mut String, d: &str, attr: &str| {
                let _ = write!(s, "<g{attr}>");
                let drawable = gen.path(d, &o);
                let st = if hd { "" } else { &*st };
                emit_drawable(s, &drawable, false, st, None, &hd_stroke, &hd_sw, &hd_dash);
                s.push_str("</g>");
            };
            // A brace's path stays open.
            let open = |pts: &[[f64; 2]]| path_from_points(pts).replace('Z', "");
            if node.shape == NodeShape::BraceRight {
                brace(s, &open(&right_brace_points(w, h, r)), "");
            }
            if node.shape == NodeShape::Braces {
                brace(s, &open(&double_brace_right_points(w, h, r)), "");
            }
            if node.shape != NodeShape::BraceRight {
                brace(s, &open(&left_brace_points(w, h, r)), "");
            }
            let rect = path_from_points(&outline(node));
            brace(s, &rect, r#" stroke-opacity="0""#);
            s.push_str("</g>");
        }
    }
}

/// The body size and corner radius of a curly-brace shape. The dagre bbox adds
/// the brace arcs' extent to the body: 10 for one brace, 12.5 for both.
fn brace_body(node: &PlacedNode) -> (f64, f64, f64) {
    let arcs = if node.shape == NodeShape::Braces {
        12.5
    } else {
        10.0
    };
    let h = node.height - 10.0;
    (node.width - arcs, h, (h * 0.1).max(5.0))
}

/// `curlyBraceLeft`'s brace.
fn left_brace_points(w: f64, h: f64, r: f64) -> Vec<[f64; 2]> {
    let arc = generate_circle_points;
    let mut p = arc(w / 2.0, -h / 2.0, r, 30, -90.0, 0.0);
    p.push([-w / 2.0 - r, r]);
    p.extend(arc(w / 2.0 + r * 2.0, -r, r, 20, -180.0, -270.0));
    p.extend(arc(w / 2.0 + r * 2.0, r, r, 20, -90.0, -180.0));
    p.push([-w / 2.0 - r, -h / 2.0]);
    p.extend(arc(w / 2.0, h / 2.0, r, 20, 0.0, 90.0));
    p
}

/// `curlyBraceRight`'s brace.
fn right_brace_points(w: f64, h: f64, r: f64) -> Vec<[f64; 2]> {
    let arc = generate_circle_points_pos;
    let mut p = arc(w / 2.0, -h / 2.0, r, 20, -90.0, 0.0);
    p.push([w / 2.0 + r, -r]);
    p.extend(arc(w / 2.0 + r * 2.0, -r, r, 20, -180.0, -270.0));
    p.extend(arc(w / 2.0 + r * 2.0, r, r, 20, -90.0, -180.0));
    p.push([w / 2.0 + r, h / 2.0]);
    p.extend(arc(w / 2.0, h / 2.0, r, 20, 0.0, 90.0));
    p
}

/// The right-hand brace of `curlyBraces`.
fn double_brace_right_points(w: f64, h: f64, r: f64) -> Vec<[f64; 2]> {
    let arc = generate_circle_points;
    let mut p = arc(-w / 2.0 + r + r / 2.0, -h / 2.0, r, 20, -90.0, -180.0);
    p.push([w / 2.0 - r / 2.0, r]);
    p.extend(arc(-w / 2.0 - r / 2.0, -r, r, 20, 0.0, 90.0));
    p.extend(arc(-w / 2.0 - r / 2.0, r, r, 20, -90.0, 0.0));
    p.push([w / 2.0 - r / 2.0, -r]);
    p.extend(arc(-w / 2.0 + r + r / 2.0, h / 2.0, r, 30, -180.0, -270.0));
    p
}

/// The points mermaid draws a shape from, in the coordinates it draws them in.
/// It also cuts edges at this outline. Empty for shapes that are not drawn from
/// points.
fn outline(node: &PlacedNode) -> Vec<[f64; 2]> {
    let (nw, nh) = (node.width, node.height);
    let (hw, hh) = (nw / 2.0, nh / 2.0);
    match node.shape {
        // `question`: a square diamond of side `node.width`.
        NodeShape::Rhombus => vec![[hw, 0.0], [nw, -hw], [hw, -nw], [0.0, -hw]],
        NodeShape::Hexagon => {
            let m = nh / 4.0;
            vec![
                [m, 0.0],
                [nw - m, 0.0],
                [nw, -hh],
                [nw - m, -nh],
                [m, -nh],
                [0.0, -hh],
            ]
        }
        // Slanted shapes: recover the inner width (dagre width minus the h/2
        // overflow on each side), and lay points out around it.
        NodeShape::Parallelogram => {
            let w = nw - nh;
            vec![[-hh, 0.0], [w, 0.0], [w + hh, -nh], [0.0, -nh]]
        }
        NodeShape::LeanLeft => {
            let w = nw - nh;
            vec![[0.0, 0.0], [w + hh, 0.0], [w, -nh], [-hh, -nh]]
        }
        NodeShape::Trapezoid => {
            let w = nw - nh;
            vec![[-hh, 0.0], [w + hh, 0.0], [w, -nh], [0.0, -nh]]
        }
        NodeShape::InvTrapezoid => {
            let w = nw - nh;
            vec![[0.0, 0.0], [w, 0.0], [w + hh, -nh], [-hh, -nh]]
        }
        // Two 8px frames either side of the inner rectangle.
        NodeShape::Subroutine => {
            let w = nw - 16.0;
            vec![
                [0.0, 0.0],
                [w, 0.0],
                [w, -nh],
                [0.0, -nh],
                [0.0, 0.0],
                [-8.0, 0.0],
                [w + 8.0, 0.0],
                [w + 8.0, -nh],
                [-8.0, -nh],
                [-8.0, 0.0],
            ]
        }
        // `card`: a 12px notch cut from the top-left corner.
        NodeShape::NotchedRect => {
            let n = 12.0;
            vec![
                [n, -nh],
                [nw, -nh],
                [nw, 0.0],
                [0.0, 0.0],
                [0.0, -nh + n],
                [n, -nh],
            ]
        }
        // `trapezoidalPentagon` (loop limit).
        NodeShape::NotchedPentagon => vec![
            [-hw * 0.8, -hh],
            [hw * 0.8, -hh],
            [hw, -hh * 0.6],
            [hw, hh],
            [-hw, hh],
            [-hw, -hh * 0.6],
        ],
        // The triangles' base equals their height.
        NodeShape::Triangle => vec![[0.0, 0.0], [nh, 0.0], [hh, -nh]],
        NodeShape::FlippedTriangle => vec![[0.0, -nh], [nh, -nh], [hh, 0.0]],
        // The drawn height spans 1.5·h; the shape body uses h.
        NodeShape::SlopedRect => {
            let h = nh / 1.5;
            let y = -h / 2.0;
            vec![[-hw, y], [-hw, y + h], [hw, y + h], [hw, y - h / 2.0]]
        }
        // Trapezoid with a sampled arc on the right, in [0,w]×[0,h].
        NodeShape::CurvedTrapezoid => {
            let rw = nw - hh;
            let tw = nh / 4.0;
            let mut pts = vec![[rw, 0.0], [tw, 0.0], [0.0, hh], [tw, nh], [rw, nh]];
            pts.extend(generate_circle_points(-rw, -hh, hh, 50, 270.0, 90.0));
            pts
        }
        // `rect_left_inv_arrow`: a rectangle with a notched left edge. The dagre
        // bbox is `w + h/4` (the notch overflows left by h/4).
        NodeShape::Odd => {
            let x = -(nw - nh / 4.0) / 2.0;
            let notch = -hh / 2.0;
            vec![
                [x + notch, -hh],
                [x, 0.0],
                [x + notch, hh],
                [-x, hh],
                [-x, -hh],
            ]
        }
        // `halfRoundedRectangle`: the right edge is a sampled semicircle.
        NodeShape::Delay => {
            let mut pts = vec![[-hw, -hh], [hw - hh, -hh]];
            pts.extend(generate_circle_points(-hw + hh, 0.0, hh, 50, 90.0, 270.0));
            pts.extend([[hw - hh, hh], [-hw, hh]]);
            pts
        }
        // Both end caps are 50-point samples, so rough.js sketches one segment
        // per point rather than two arcs.
        NodeShape::Stadium => {
            let r = hh;
            let mut pts = vec![[-hw + r, -hh], [hw - r, -hh]];
            pts.extend(generate_circle_points(-hw + r, 0.0, r, 50, 90.0, 270.0));
            pts.push([hw - r, hh]);
            pts.extend(generate_circle_points(hw - r, 0.0, r, 50, 270.0, 450.0));
            pts
        }
        // The document family has a sampled sine wave for its bottom edge. It
        // is `h + h/8` tall, and the wave dips another `h/8` below that.
        NodeShape::Document | NodeShape::LinedDocument | NodeShape::TaggedDocument => {
            let h = nh / 1.25;
            let amp = h / 8.0;
            let bottom = (h + amp) / 2.0;
            let wave = full_sine_wave_points(-hw, bottom, hw, bottom, amp, 0.8);
            let mut pts = Vec::with_capacity(60);
            if node.shape == NodeShape::LinedDocument {
                pts.push([-hw, -bottom]);
            }
            pts.push([-hw, bottom]);
            pts.extend(wave);
            pts.extend([[hw, -bottom], [-hw, -bottom]]);
            if node.shape == NodeShape::LinedDocument {
                // The outline overflows the body by 5% each side; the divider
                // follows the body's left edge.
                let x = -hw / 1.1;
                pts.extend([[x, -bottom], [x, bottom * 1.1], [x, -bottom]]);
            }
            pts
        }
        // The dagre bbox is `w + 20` wide and `19h/16 + 20` tall (the outline
        // overflows by rectOffset=10 and the wave dips waveAmp below).
        NodeShape::Documents => {
            let ro = 10.0;
            let w = nw - 20.0;
            let h = (nh - 20.0) * 16.0 / 19.0;
            let amp = h / 8.0;
            let final_h = h + amp / 2.0;
            let (x, y) = (-w / 2.0, -final_h / 2.0);
            let bottom = y + final_h + ro;
            let wave = full_sine_wave_points(x - ro, bottom, x + w - ro, bottom, amp, 0.8);
            let last_y = wave[wave.len() - 1][1];
            let mut pts = vec![[x - ro, y + ro], [x - ro, bottom]];
            pts.extend(wave);
            pts.extend([
                [x + w - ro, last_y - ro],
                [x + w, last_y - ro],
                [x + w, last_y - 2.0 * ro],
                [x + w + ro, last_y - 2.0 * ro],
                [x + w + ro, y - ro],
                [x + ro, y - ro],
                [x + ro, y],
                [x, y],
                [x, y + ro],
            ]);
            pts
        }
        NodeShape::TaggedRect => vec![[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]],
        // The outer outline of the stack, offset by 5 per sheet.
        NodeShape::StackedRect => {
            let ro = 5.0;
            let (x, y) = (-hw + ro, -hh + ro);
            vec![
                [x - ro, y + ro],
                [x - ro, -y + ro],
                [-x - ro, -y + ro],
                [-x - ro, -y],
                [-x, -y],
                [-x, -y - ro],
                [-x + ro, -y - ro],
                [-x + ro, y - ro],
                [x + ro, y - ro],
                [x + ro, y],
                [x, y],
                [x, y + ro],
            ]
        }
        NodeShape::WindowPane => {
            let ro = 10.0;
            let (x, y) = (-hw + ro / 2.0, -hh + ro / 2.0);
            vec![[x - ro, y - ro], [x - ro, -y], [-x, -y], [-x, y - ro]]
        }
        // Concave sides, sampled. The dagre box width is `w + sagitta`.
        NodeShape::BowTieRect => {
            let rx = crate::layout::cylinder_ry(nh);
            let x = (nw - rx) / 2.0;
            let mut pts = vec![[x, -hh], [-x, -hh]];
            pts.extend(generate_arc_points(-x, -hh, -x, hh, rx, hh, false));
            pts.push([x, hh]);
            pts.extend(generate_arc_points(x, hh, x, -hh, rx, hh, true));
            pts
        }
        // Wavy top and bottom edges: `1.25·h` between them, each dipping `h/8`
        // either way.
        NodeShape::WaveRect => {
            let h = nh / 1.5;
            let (amp, y) = (h / 8.0, h * 1.25 / 2.0);
            let mut pts = vec![[-hw, y]];
            pts.extend(full_sine_wave_points(-hw, y, hw, y, amp, 1.0));
            pts.push([hw, -y]);
            pts.extend(full_sine_wave_points(hw, -y, -hw, -y, amp, -1.0));
            pts
        }
        // Two triangles meeting at the centre.
        NodeShape::Hourglass => vec![[0.0, 0.0], [nw, 0.0], [0.0, nh], [nw, nh]],
        // A zig-zag, twice as tall as mermaid's `height`.
        NodeShape::LightningBolt => {
            let gap = 7.0;
            vec![
                [nw, 0.0],
                [0.0, hh + gap / 2.0],
                [nw - 2.0 * gap, hh + gap / 2.0],
                [0.0, nh],
                [nw, hh - gap / 2.0],
                [2.0 * gap, hh - gap / 2.0],
            ]
        }
        // The braces' hit areas.
        NodeShape::BraceLeft => {
            let (w, h, r) = brace_body(node);
            let arc = generate_circle_points;
            let mut p = vec![[w / 2.0, -h / 2.0 - r], [-w / 2.0, -h / 2.0 - r]];
            p.extend(arc(w / 2.0, -h / 2.0, r, 20, -90.0, 0.0));
            p.push([-w / 2.0 - r, -r]);
            p.extend(arc(w / 2.0 + w * 0.1, -r, r, 20, -180.0, -270.0));
            p.extend(arc(w / 2.0 + w * 0.1, r, r, 20, -90.0, -180.0));
            p.push([-w / 2.0 - r, h / 2.0]);
            p.extend(arc(w / 2.0, h / 2.0, r, 20, 0.0, 90.0));
            p.extend([[-w / 2.0, h / 2.0 + r], [w / 2.0, h / 2.0 + r]]);
            p
        }
        NodeShape::BraceRight => {
            let (w, h, r) = brace_body(node);
            let mut p = vec![[-w / 2.0, -h / 2.0 - r], [w / 2.0, -h / 2.0 - r]];
            p.extend(right_brace_points(w, h, r));
            p.extend([[w / 2.0, h / 2.0 + r], [-w / 2.0, h / 2.0 + r]]);
            p
        }
        NodeShape::Braces => {
            let (w, h, r) = brace_body(node);
            let arc = generate_circle_points;
            let mut p = vec![[w / 2.0, -h / 2.0 - r], [-w / 2.0, -h / 2.0 - r]];
            p.extend(arc(w / 2.0, -h / 2.0, r, 20, -90.0, 0.0));
            p.push([-w / 2.0 - r, -r]);
            p.extend(arc(w / 2.0 + r * 2.0, -r, r, 20, -180.0, -270.0));
            p.extend(arc(w / 2.0 + r * 2.0, r, r, 20, -90.0, -180.0));
            p.push([-w / 2.0 - r, h / 2.0]);
            p.extend(arc(w / 2.0, h / 2.0, r, 20, 0.0, 90.0));
            p.push([-w / 2.0, h / 2.0 + r]);
            p.push([w / 2.0 - r - r / 2.0, h / 2.0 + r]);
            p.extend(double_brace_right_points(w, h, r));
            p
        }
        _ => Vec::new(),
    }
}

/// The `translate` that centres a polygon laid out from its bottom-left corner.
fn polygon_shift(node: &PlacedNode) -> (f64, f64) {
    let (w, h) = (node.width, node.height);
    let x = match node.shape {
        NodeShape::Parallelogram
        | NodeShape::LeanLeft
        | NodeShape::Trapezoid
        | NodeShape::InvTrapezoid => -(w - h) / 2.0,
        NodeShape::Subroutine => -(w - 16.0) / 2.0,
        NodeShape::Rhombus => -w / 2.0 + 0.5,
        _ => -w / 2.0,
    };
    (x, h / 2.0)
}

/// The opening tag of the group mermaid draws an [`outline`] in.
fn outline_group(node: &PlacedNode) -> String {
    let (w, h) = (node.width, node.height);
    let class = match node.shape {
        NodeShape::Triangle | NodeShape::FlippedTriangle | NodeShape::LightningBolt => "outer-path",
        NodeShape::WaveRect => "basic label-container",
        // mermaid has two spaces here.
        NodeShape::SlopedRect => "basic label-container  outer-path",
        _ => "basic label-container outer-path",
    };
    // mermaid spaces its `translate`s differently from shape to shape.
    let (x, sep, y) = match node.shape {
        NodeShape::Triangle | NodeShape::FlippedTriangle => (-h / 2.0, ", ", h / 2.0),
        NodeShape::SlopedRect => (0.0, ", ", h / 1.5 / 4.0),
        NodeShape::CurvedTrapezoid | NodeShape::Hourglass => (-w / 2.0, ", ", -h / 2.0),
        NodeShape::Document | NodeShape::LinedDocument | NodeShape::TaggedDocument => {
            (0.0, ",", -h / 1.25 / 16.0)
        }
        NodeShape::Documents => (0.0, ",", -(h - 20.0) / 19.0),
        NodeShape::Odd => (h / 8.0, ",", 0.0),
        NodeShape::BowTieRect => (crate::layout::cylinder_ry(h) / 2.0, ", ", 0.0),
        NodeShape::LightningBolt => (-w / 2.0, ",", -h / 2.0),
        _ => return format!(r#"<g class="{class}">"#),
    };
    format!(
        r#"<g class="{class}" transform="translate({}{sep}{})">"#,
        round(x),
        round(y)
    )
}

/// The box of a node's label as drawn, relative to the node's centre: it can
/// be larger than the shape (a circle is only sized for its label's width). For
/// an icon, which can overhang its node, the icon's box.
pub(crate) fn label_bounds(node: &PlacedNode) -> Option<(f64, f64, f64, f64)> {
    if let Some(asset) = &node.asset {
        return asset::icon_bounds(node, asset);
    }
    if is_labelless(node.shape) || node.shape == NodeShape::Hourglass {
        return None;
    }
    let label = node_label(node);
    // Blank rows above the text only push it down.
    let blank = label.lines.iter().position(|l| !l.is_empty())?;
    if label.width == 0.0 {
        return None;
    }
    let (x, _, y) = label_shift(node);
    let x = x + label.left;
    let font = drawn_font(node);
    let y = y + font.box_top() + blank as f64 * 1.1 * font.size;
    Some((x, y, x + label.width, y + label.height))
}

/// The box of a subgraph's title as drawn. It can be larger than the subgraph's
/// box if that is empty. Only the ELK layout needs it.
#[cfg(feature = "elk")]
pub(crate) fn title_bounds(cluster: &PlacedCluster) -> Option<(f64, f64, f64, f64)> {
    let title = cluster.title_label();
    if title.width == 0.0 {
        return None;
    }
    let (x, y) = (
        cluster.cx - title.width / 2.0,
        // The first baseline is 1em down; the text's box starts an ascent
        // above it.
        cluster.cy - cluster.height / 2.0 + cluster.font.size - cluster.font.ascent_descent().0,
    );
    Some((x, y, x + title.width, y + title.height))
}

fn node_label(node: &PlacedNode) -> Label {
    crate::label::node(&node.label, node.markdown, node.font, &node.label_style)
}

/// The font a node's label is drawn in: the diagram's, at the node's own size.
pub(crate) fn drawn_font(node: &PlacedNode) -> Font {
    crate::label::node_font(node.font, &node.label_style)
}

/// The size of a node label's text.
fn label_box(node: &PlacedNode) -> (f64, f64) {
    let l = node_label(node);
    (l.width, l.height_or(node.font.block_height(1)))
}

/// Where a node's label group goes. It is offset up by half the label block's
/// height, so the (possibly multi-line) text is vertically centred; shapes whose
/// text belongs off-centre place it themselves. The middle value separates the
/// `translate`'s numbers, which mermaid does differently for some shapes.
fn label_shift(node: &PlacedNode) -> (f64, &'static str, f64) {
    let (tw, th) = label_box(node);
    let (w, h) = (node.width, node.height);
    let top = -th / 2.0;
    // Shapes that place the label also subtract where its box starts (1px down
    // for the default font).
    let start = drawn_font(node).box_top();
    let at = top - start;
    let sep = match node.shape {
        NodeShape::BraceLeft
        | NodeShape::BraceRight
        | NodeShape::Braces
        | NodeShape::Document
        | NodeShape::LinedDocument
        | NodeShape::TaggedDocument => ",",
        _ => ", ",
    };
    let (x, y) = match node.shape {
        NodeShape::Hourglass => (0.0, 0.0),
        NodeShape::Bang | NodeShape::Cloud => (-tw / 2.0, top),
        NodeShape::BraceLeft => {
            let (_, _, r) = brace_body(node);
            (r - 7.5, at)
        }
        NodeShape::BraceRight | NodeShape::Braces => (0.0, at),
        NodeShape::Cylinder => (0.0, at + 10.0),
        NodeShape::HorizontalCylinder => (-crate::layout::cylinder_ry(h), at),
        NodeShape::LinedCylinder => (0.0, at + crate::layout::cylinder_ry(w)),
        NodeShape::DividedRect => (0.0, at + h / 1.2 * 0.1),
        NodeShape::Document => (0.0, at - h / 1.25 / 8.0),
        NodeShape::LinedDocument => (w / 1.1 * 0.025, at - h / 1.25 / 16.0),
        NodeShape::TaggedDocument => (0.0, at - h / 1.25 / 16.0),
        NodeShape::Documents => (-10.0, at + 10.0 - (h - 20.0) / 19.0),
        NodeShape::Triangle => (0.0, h / 2.0 - th - 15.0 + start),
        NodeShape::FlippedTriangle => (0.0, -h / 2.0 + 7.5 + start),
        NodeShape::WindowPane => (5.0, at + 5.0),
        NodeShape::StackedRect => (-5.0, at + 5.0),
        NodeShape::LinedProcess => (4.0, at),
        NodeShape::SlopedRect => (0.0, -h / 1.5 / 4.0 + 15.0 - start),
        NodeShape::Odd => (h / 8.0, at),
        _ if tw == 0.0 => (0.0, 0.0),
        _ => (0.0, top),
    };
    (x, sep, y)
}

/// The ` style` attribute mermaid gives a hand-drawn shape's group: the node's
/// own `style` declarations as written (class styles only colour the paths).
fn own_style(node: &PlacedNode) -> String {
    format!(r#" style="{}""#, escape(&node.style_text))
}

/// Only the outline of a hand-drawn shape, in its own group.
fn emit_sketch_line(
    s: &mut String,
    drawable: &roughr::Drawable,
    (_, stroke, sw, dash): (&str, &str, &str, &str),
) {
    s.push_str("<g>");
    emit_drawable(s, drawable, false, "", None, stroke, sw, dash);
    s.push_str("</g>");
}

/// The classic-look `roughr` options for a node shape: solid fill in the theme
/// node colour, theme border stroke, and the given `roughness` (0 for the
/// classic look — its fill path is then the exact shape vertices). Mirrors
/// mermaid's `userNodeOverrides(node, {})` + `roughness=0; fillStyle="solid"`.
fn rough_options(roughness: f64, pal: &Palette) -> roughr::Options {
    let gen = roughr::Generator::new();
    let mut o = gen.default_options();
    o.roughness = roughness;
    o.fill = Some(pal.node_bkg.to_string());
    // Classic (roughness 0) fills solid — the fill path is then the exact shape
    // vertices, matching mermaid. The hand-drawn look (roughness > 0) fills with
    // rough.js's hachure (parallel sketch lines), matching mermaid's handDrawn.
    o.fill_style = if roughness > 0.0 { "hachure" } else { "solid" }.to_string();
    o.stroke = pal.node_border.to_string();
    o.bowing = 1.0;
    o.seed = 1;
    // Match mermaid's `userNodeOverrides` so the hachure (hand-drawn fill) has
    // the same line spacing/weight as the oracle. Without these, roughr's
    // default hachureGap (~4) equals the 4px line width, so the sketch lines
    // touch and merge into a solid fill instead of reading as hand-drawn.
    o.fill_weight = 4.0;
    o.hachure_gap = 5.2;
    o.hachure_angle = -41.0;
    o.stroke_width = 1.3;
    o
}

/// `true` when the given roughness selects the hand-drawn look (roughness > 0).
fn is_hand_drawn(roughness: f64) -> bool {
    roughness > 0.0
}

/// Look up a CSS property value in a `;`-separated decl string like
/// `"fill:#888 !important;stroke:#001f3f !important"`, stripping any
/// `!important`/whitespace. Returns `None` when the property is absent.
fn css_value(style: &str, prop: &str) -> Option<String> {
    for decl in style.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        if k.trim() == prop {
            return Some(v.replace("!important", "").trim().to_string());
        }
    }
    None
}

/// The resolved (fill, stroke, stroke-width, stroke-dasharray) a hand-drawn
/// shape should paint, taken from the node's inline shape style (classDef /
/// `style` colours) and falling back to the theme node colours. mermaid bakes
/// these into the rough paths (the fill colour draws the hachure lines, the
/// stroke the outline) rather than onto the group's `style`, so per-node values
/// need threading into the drawable emission here. `stroke-dasharray` defaults
/// to `"0 0"` (solid), matching mermaid's rough stroke paths.
fn hand_drawn_colors(shape_style: &str, pal: &Palette) -> (String, String, String, String) {
    let fill = css_value(shape_style, "fill").unwrap_or_else(|| pal.node_bkg.to_string());
    let stroke = css_value(shape_style, "stroke").unwrap_or_else(|| pal.node_border.to_string());
    let sw = css_value(shape_style, "stroke-width")
        .map(|w| w.trim_end_matches("px").trim().to_string())
        .unwrap_or_else(|| "1.3".to_string());
    // mermaid hands rough.js two numbers, repeating a single one.
    let dash = css_value(shape_style, "stroke-dasharray").unwrap_or_default();
    let mut dash = dash.split_whitespace().map(|n| n.parse().unwrap_or(0.0));
    let on: f64 = dash.next().unwrap_or(0.0);
    let dash = format!("{on} {}", dash.next().unwrap_or(on));
    (fill, stroke, sw, dash)
}

/// Emit a rough drawable for a hand-drawn shape with explicit resolved colours
/// (the hachure fill colour, the outline stroke, and its width).
fn emit_hd_drawable(
    s: &mut String,
    drawable: &roughr::Drawable,
    evenodd: bool,
    fill: &str,
    stroke: &str,
    sw: &str,
    dash: &str,
) {
    emit_drawable(s, drawable, evenodd, "", Some(fill), stroke, sw, dash);
}

/// `true` for the fixed-size icon shapes mermaid renders with no label text.
/// Their handlers (`forkJoin`, `stateStart`, `filledCircle`, `stateEnd`,
/// `crossedCircle`, `lightningBolt`) blank the label and skip
/// `labelHelper`, so the node group emits no `g.label` child.
fn is_labelless(shape: NodeShape) -> bool {
    matches!(
        shape,
        NodeShape::Fork
            | NodeShape::LoopPoint
            | NodeShape::SmallCircle
            | NodeShape::FilledCircle
            | NodeShape::FramedCircle
            | NodeShape::CrossedCircle
            | NodeShape::LightningBolt
    )
}

/// mermaid's `createRoundedRectPathD`, used by the hand-drawn rounded rectangle
/// and cluster.
fn rounded_rect_path(x: f64, y: f64, w: f64, h: f64, r: f64) -> String {
    // Same command sequence and start point as mermaid's: it starts on the *top
    // edge* after the corner radius and runs clockwise. rough.js samples the
    // path in order, so a different start point (or winding) yields a different
    // `d` even at roughness 0.
    format!(
        "M{xr},{y} H{xwr} A{r},{r} 0 0 1 {xw},{yr} V{yhr} \
         A{r},{r} 0 0 1 {xwr},{yh} H{xr} A{r},{r} 0 0 1 {x},{yhr} V{yr} \
         A{r},{r} 0 0 1 {xr},{y} Z",
        xr = x + r,
        xwr = x + w - r,
        xw = x + w,
        yr = y + r,
        yhr = y + h - r,
        yh = y + h,
    )
}

/// Emit a node-fill drawable choosing colours by look. Both looks bake the
/// node's own fill/stroke/stroke-width into the rough paths — mermaid's
/// `userNodeOverrides` feeds them to rough.js for *every* shape regardless of
/// look. The looks differ only in the inline `style` attribute: mermaid's shape
/// handlers guard it with `if (cssStyles && node.look !== 'handDrawn')`, so the
/// classic look repeats the declarations as a `style` attr and the hand-drawn
/// look carries none.
///
/// For an *unstyled* node both branches resolve to the theme node colours,
/// width `1.3`, dash `0 0`, so only *styled* nodes are affected.
#[allow(clippy::too_many_arguments)]
fn emit_look_drawable(
    s: &mut String,
    drawable: &roughr::Drawable,
    evenodd: bool,
    st: &str,
    roughness: f64,
    hd: (&str, &str, &str, &str),
) {
    if is_hand_drawn(roughness) {
        emit_hd_drawable(s, drawable, evenodd, hd.0, hd.1, hd.2, hd.3);
    } else {
        emit_drawable(s, drawable, evenodd, st, Some(hd.0), hd.1, hd.2, hd.3);
    }
}

/// Emit a `roughr` [`Drawable`] as mermaid's rough shape DOM: a fill `<path>`
/// followed by a stroke `<path>`. `evenodd` adds `fill-rule="evenodd"` to the
/// fill path (rc.polygon sets it; rc.path does not). `st` is the paths' ` style`
/// attribute (empty when unstyled). When `fill` is
/// `Some`, a fill `<path>` is emitted (even if the drawable has no fill area, in
/// which case its `d` is empty — matching rough.js, which still emits the element
/// whenever `options.fill` is set); when `None`, no fill element is emitted
/// (rough.js creates none for `fill: "none"`). `sw` is the stroke-width attribute.
///
/// [`Drawable`]: roughr::Drawable
#[allow(clippy::too_many_arguments)]
fn emit_drawable(
    s: &mut String,
    drawable: &roughr::Drawable,
    evenodd: bool,
    st: &str,
    fill: Option<&str>,
    stroke: &str,
    sw: &str,
    dash: &str,
) {
    if let Some(fc) = fill {
        emit_fill(s, drawable, evenodd, st, fc);
    }
    let stroke_d = drawable.stroke_path(None);
    let (stroke, sw) = (escape(stroke), escape(sw));
    let _ = write!(
        s,
        r##"<path d="{stroke_d}" stroke="{stroke}" stroke-width="{sw}" fill="none" stroke-dasharray="{dash}"{st}/>"##,
    );
}

/// Only the fill of a drawable, in the colour `fc` (see [`emit_drawable`]).
fn emit_fill(s: &mut String, drawable: &roughr::Drawable, evenodd: bool, st: &str, fc: &str) {
    let fill_d = drawable.fill_path(None);
    let fc = escape(fc);
    if drawable.options.fill_style == "hachure" {
        // Hand-drawn look: the fill is a hachure sketch (parallel lines),
        // so it renders as a *stroke* in the fill colour with no area fill.
        // fill-rule is irrelevant (fill="none") and mermaid omits it.
        let _ = write!(
            s,
            r##"<path d="{fill_d}" stroke="{fc}" stroke-width="4" fill="none" stroke-dasharray="0 0"{st}/>"##,
        );
    } else {
        let rule = if evenodd {
            r#" fill-rule="evenodd""#
        } else {
            ""
        };
        let _ = write!(
            s,
            r##"<path d="{fill_d}" stroke="none" stroke-width="0" fill="{fc}"{rule}{st}/>"##,
        );
    }
}

/// Emit a `roughr` [`Drawable`] as mermaid's `mergePaths` output: a `<g>` holding
/// a single `<path>` whose `d` is the fill path followed by the stroke path, with
/// the fill and stroke attributes merged onto that one element (used by the
/// stacked-rectangle / multi-process handler for the classic look).
///
/// [`Drawable`]: roughr::Drawable
fn emit_merged(s: &mut String, drawable: &roughr::Drawable, st: &str, pal: &Palette) {
    let fill = drawable.fill_path(None);
    let stroke = drawable.stroke_path(None);
    let d = if fill.is_empty() {
        stroke
    } else {
        format!("{fill} {stroke}")
    };
    let _ = write!(
        s,
        r##"<g><path d="{d}" fill="{fill_c}" fill-opacity="1" stroke="{stroke_c}" stroke-width="1.3" stroke-opacity="1"{st}/></g>"##,
        fill_c = escape(pal.node_bkg),
        stroke_c = escape(pal.node_border),
    );
}

/// Port of mermaid's base `generateCirclePoints`: sample `n` points on a circle
/// arc (degrees), **negating** each coordinate (mermaid's base variant pushes
/// `{-x, -y}`). Used by delay / curved-trapezoid / notched-pentagon families.
fn generate_circle_points(
    cx: f64,
    cy: f64,
    r: f64,
    n: usize,
    start_deg: f64,
    end_deg: f64,
) -> Vec<[f64; 2]> {
    let start = start_deg * std::f64::consts::PI / 180.0;
    let end = end_deg * std::f64::consts::PI / 180.0;
    let step = (end - start) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let a = start + i as f64 * step;
            [-(cx + r * a.cos()), -(cy + r * a.sin())]
        })
        .collect()
}

/// Non-negating circle-point sampler (mermaid's `generateCirclePoints` variant
/// used by the right curly brace, which pushes `{x, y}` rather than `{-x, -y}`).
fn generate_circle_points_pos(
    cx: f64,
    cy: f64,
    r: f64,
    n: usize,
    start_deg: f64,
    end_deg: f64,
) -> Vec<[f64; 2]> {
    let start = start_deg * std::f64::consts::PI / 180.0;
    let end = end_deg * std::f64::consts::PI / 180.0;
    let step = (end - start) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let a = start + i as f64 * step;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// Port of mermaid's `generateArcPoints`: sample 20 points along the elliptical
/// arc between `(x1,y1)` and `(x2,y2)` with radii `rx,ry`. Used by bow-tie rect.
fn generate_arc_points(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    rx: f64,
    ry: f64,
    clockwise: bool,
) -> Vec<[f64; 2]> {
    let num = 20;
    let mid_x = (x1 + x2) / 2.0;
    let mid_y = (y1 + y2) / 2.0;
    let angle = (y2 - y1).atan2(x2 - x1);
    let dx = (x2 - x1) / 2.0;
    let dy = (y2 - y1) / 2.0;
    let distance = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
    let scaled = (1.0 - distance * distance).max(0.0).sqrt();
    let sign = if clockwise { -1.0 } else { 1.0 };
    let center_x = mid_x + scaled * ry * angle.sin() * sign;
    let center_y = mid_y - scaled * rx * angle.cos() * sign;
    let start = ((y1 - center_y) / ry).atan2((x1 - center_x) / rx);
    let end = ((y2 - center_y) / ry).atan2((x2 - center_x) / rx);
    let mut range = end - start;
    if clockwise && range < 0.0 {
        range += 2.0 * std::f64::consts::PI;
    }
    if !clockwise && range > 0.0 {
        range -= 2.0 * std::f64::consts::PI;
    }
    (0..num)
        .map(|i| {
            let t = i as f64 / (num as f64 - 1.0);
            let a = start + t * range;
            [center_x + rx * a.cos(), center_y + ry * a.sin()]
        })
        .collect()
}

/// Port of mermaid's `generateFullSineWavePoints`: sample `50` steps of a sine
/// wave from `(x1,y1)` to `(x2,y2)` with the given `amplitude` and cycle count.
fn full_sine_wave_points(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    amplitude: f64,
    num_cycles: f64,
) -> Vec<[f64; 2]> {
    let steps = 50;
    let dx = x2 - x1;
    let dy = y2 - y1;
    let cycle_len = dx / num_cycles;
    let freq = 2.0 * std::f64::consts::PI / cycle_len;
    let mid_y = y1 + dy / 2.0;
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let x = x1 + t * dx;
            let y = mid_y + amplitude * (freq * (x - x1)).sin();
            [x, y]
        })
        .collect()
}

/// Port of mermaid's `createPathFromPoints`: an `M`/`L` polyline through `pts`,
/// closed with `Z`. Full precision (no rounding), matching mermaid's input to
/// rough.js.
fn path_from_points(pts: &[[f64; 2]]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(d, "{}{},{} ", if i == 0 { "M" } else { "L" }, p[0], p[1]);
    }
    d.push('Z');
    d
}

/// Emit a `<polygon class="label-container">` from `points` with a translate and
/// an optional inline style attribute.
fn emit_polygon(s: &mut String, points: &[[f64; 2]], tx: f64, ty: f64, style: &str) {
    let _ = write!(s, r#"<polygon class="label-container"{style} points=""#);
    for (i, [x, y]) in points.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        let _ = write!(s, "{},{}", round(*x), round(*y));
    }
    // No space after the comma: matches mermaid's insertPolygonShape output.
    let _ = write!(
        s,
        r#"" transform="translate({},{})"/>"#,
        round(tx),
        round(ty)
    );
}

/// The edge's id, escaped so it is always a valid XML attribute value.
fn edge_id(edge: &PlacedEdge) -> String {
    escape(&edge.id)
}

/// Arrow inset: mermaid shortens the path at the arrow end by this many px so
/// the arrowhead marker sits flush against the target node border.
pub(crate) const ARROW_INSET: f64 = 4.0;

/// A flowchart edge's route, cut at its nodes' outlines.
pub(crate) fn edge_route(edge: &PlacedEdge, nodes: &[PlacedNode]) -> Vec<(f64, f64)> {
    if let Some(cut) = &edge.cut {
        return cut.clone();
    }
    let mut points = edge.points.clone();
    // Clip the endpoints to the actual node shapes (dagre routes to the node's
    // bounding box; non-rect shapes are inset, so an unclipped edge detaches
    // from a diamond/circle/etc.). mermaid does the same via shape intersection.
    // But it leaves an edge with a (separately laid out) subgraph at either end
    // as dagre routed it.
    if points.len() >= 2 && !edge.from_cluster && !edge.to_cluster {
        if let Some(p) = clip_to_shape(&nodes[edge.from], points[1]) {
            points[0] = p;
        }
        let n = points.len();
        if let Some(p) = clip_to_shape(&nodes[edge.to], points[n - 2]) {
            points[n - 1] = p;
        }
    }
    points
}

/// The path data drawn for a flowchart edge along `points` (its
/// [`edge_route`]).
pub(crate) fn edge_path_data(edge: &PlacedEdge, mut points: Vec<(f64, f64)>) -> String {
    if edge.curve == crate::ir::Curve::Rounded {
        let points = crate::layout::elk::marker_offsets(&points, edge.arrow_start, edge.arrow_end);
        return crate::layout::elk::rounded_path(&points, false);
    }
    // Arrowheads shorten the path at each end so the marker sits flush; mermaid
    // makes no room for crosses and circles.
    let start = edge.arrow_start == ArrowType::Point;
    let end = edge.arrow_end == ArrowType::Point;
    // One point can be all that is left of an edge between a subgraph and a node
    // inside it. With no direction to shorten it in, mermaid moves it right.
    if let [p] = &mut points[..] {
        if start || end {
            p.0 += ARROW_INSET;
        }
    }
    if end {
        clip_end(&mut points, ARROW_INSET);
    }
    if start {
        points.reverse();
        clip_end(&mut points, ARROW_INSET);
        points.reverse();
    }
    curve::path(edge.curve, &points)
}

fn render_edge_path(s: &mut String, edge: &PlacedEdge, nodes: &[PlacedNode], roughness: f64) {
    let route = edge_route(edge, nodes);
    if is_hand_drawn(roughness) {
        emit_sketched_edge(s, edge, &sketch::edge_path(edge, &route));
        return;
    }
    let d = edge_path_data(edge, route);
    let _ = write!(
        s,
        concat!(
            r#"<path id="{id}-{eid}" "#,
            r#"class="{cls}{anim}"{st} "#,
            r#"d="{d}" data-edge="true" data-et="edge" data-id="{eid}" data-look="classic"{marker}/>"#,
        ),
        id = ID,
        eid = edge_id(edge),
        cls = edge_classes(edge.edge_style),
        anim = animation_class(edge),
        st = style_attr(&edge.style),
        d = d,
        marker = edge_markers(edge, edge.stroke.as_deref()),
    );
}

/// An edge's ` marker-start` and ` marker-end` attributes.
fn edge_markers(edge: &PlacedEdge, color: Option<&str>) -> String {
    format!(
        "{}{}",
        marker_ref("Start", edge.arrow_start, color),
        marker_ref("End", edge.arrow_end, color),
    )
}

/// The colour a hand-drawn edge's markers are made for: mermaid passes the
/// whole declaration, not just its value.
fn sketched_marker_color(stroke: &str) -> String {
    format!("stroke:{stroke}")
}

/// A hand-drawn edge, along the sketched path `d`.
fn emit_sketched_edge(s: &mut String, edge: &PlacedEdge, d: &str) {
    let color = edge.stroke.as_deref().map(sketched_marker_color);
    let _ = write!(
        s,
        concat!(
            r##"<path d="{d}" stroke="#000" stroke-width="1" fill="none" id="{id}-{eid}" "##,
            r#"class="{cls} transition{anim}" style="{st}" "#,
            r#"data-edge="true" data-et="edge" data-id="{eid}" data-look="handDrawn"{marker}/>"#,
        ),
        d = d,
        id = ID,
        eid = edge_id(edge),
        cls = edge_classes(edge.edge_style),
        anim = animation_class(edge),
        st = escape(&edge.style),
        marker = edge_markers(edge, color.as_deref()),
    );
}

/// The `class` attribute for an edge path, matching mermaid: the first
/// `edge-thickness-*`/`edge-pattern-*` pair reflects the edge's own style, then
/// a default `edge-thickness-normal edge-pattern-solid` pair, then
/// `flowchart-link`. The paired classes drive stroke width / dash pattern via
/// the stylesheet (`.edge-thickness-thick{stroke-width:3.5px}`, etc.).
fn edge_classes(style: crate::ir::EdgeStyle) -> &'static str {
    use crate::ir::EdgeStyle::{Dotted, Invisible, Solid, Thick};
    match style {
        Solid => " edge-thickness-normal edge-pattern-solid edge-thickness-normal edge-pattern-solid flowchart-link",
        Dotted => " edge-thickness-normal edge-pattern-dotted edge-thickness-normal edge-pattern-solid flowchart-link",
        Thick => " edge-thickness-thick edge-pattern-solid edge-thickness-normal edge-pattern-solid flowchart-link",
        Invisible => " edge-thickness-invisible edge-pattern-solid",
    }
}

/// The class that moves an animated edge's dashes, with a space before it.
fn animation_class(edge: &PlacedEdge) -> &'static str {
    match edge.animation {
        Some(crate::ir::EdgeAnimation::Fast) => " edge-animation-fast",
        Some(crate::ir::EdgeAnimation::Slow) => " edge-animation-slow",
        None => "",
    }
}

/// The base marker name for an arrow type, or `None` for no arrowhead.
fn marker_name(kind: ArrowType) -> Option<&'static str> {
    match kind {
        ArrowType::None => None,
        ArrowType::Point => Some("point"),
        ArrowType::Cross => Some("cross"),
        ArrowType::Circle => Some("circle"),
    }
}

/// The ` marker-start`/` marker-end` attribute for an arrow end, or empty.
fn marker_ref(side: &str, kind: ArrowType, color: Option<&str>) -> String {
    let Some(name) = marker_name(kind) else {
        return String::new();
    };
    let suffix = color.map_or(String::new(), |c| format!("_{}", markers::color_slug(c)));
    let attr = if side == "Start" {
        "marker-start"
    } else {
        "marker-end"
    };
    format!(r#" {attr}="url(#{ID}_flowchart-v2-{name}{side}{suffix})""#)
}

/// Where the ray from a rounded-rect's centre toward `toward` crosses its
/// outline (radius `r` corners). On the straight edges this is the rect border;
/// in a corner it is the quarter-circle arc.
fn clip_rounded_rect(c: (f64, f64), w: f64, h: f64, r: f64, toward: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (toward.0 - c.0, toward.1 - c.1);
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let (hw, hh) = (w / 2.0, h / 2.0);
    // Sharp-rect intersection first.
    let tx = if dx != 0.0 { hw / dx.abs() } else { f64::MAX };
    let ty = if dy != 0.0 { hh / dy.abs() } else { f64::MAX };
    let t = tx.min(ty);
    let (px, py) = (dx * t, dy * t);
    // Inner rectangle whose corners are the arc centres.
    let (ix, iy) = (hw - r, hh - r);
    if px.abs() > ix && py.abs() > iy {
        // Corner region: intersect the ray with the corner arc's circle.
        let corner = (ix * px.signum(), iy * py.signum());
        // |t*d - corner| = r  ->  quadratic in t; take the far (exit) root.
        let a = dx * dx + dy * dy;
        let b = -2.0 * (dx * corner.0 + dy * corner.1);
        let cc = corner.0 * corner.0 + corner.1 * corner.1 - r * r;
        let disc = b * b - 4.0 * a * cc;
        if disc >= 0.0 {
            let t = (-b + disc.sqrt()) / (2.0 * a);
            return (c.0 + dx * t, c.1 + dy * t);
        }
    }
    (c.0 + px, c.1 + py)
}

/// The point where the ray from a node's centre toward `toward` crosses the
/// node's actual shape boundary. `None` for rectangular shapes (dagre already
/// routes to the rect border, matching mermaid).
pub(crate) fn clip_to_shape(node: &PlacedNode, toward: (f64, f64)) -> Option<(f64, f64)> {
    if let Some(asset) = &node.asset {
        return Some(asset::intersect(node, asset, toward));
    }
    if node.sketch.is_some() {
        return Some(sketch::intersect(node, toward));
    }
    let c = (node.cx, node.cy);
    if let NodeShape::Circle | NodeShape::DoubleCircle = node.shape {
        let (dx, dy) = (toward.0 - c.0, toward.1 - c.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            return None;
        }
        let r = node.width / 2.0;
        return Some((c.0 + dx / len * r, c.1 + dy / len * r));
    }
    // Stadium (pill) has fully-rounded ends; a diagonal edge would otherwise end
    // at the bounding-box corner, outside the shape. Clip to the rounded outline.
    if let NodeShape::Stadium = node.shape {
        return Some(clip_rounded_rect(
            c,
            node.width,
            node.height,
            node.height / 2.0,
            toward,
        ));
    }
    // Vertical cylinders: dagre routes to the (full-height) bounding rect, but the
    // top/bottom are elliptical caps, so an edge aimed near a cap ends above/below
    // the drawn outline. Port mermaid's cylinder `intersect`: rect intersection,
    // then push the endpoint onto the cap ellipse in the cap region.
    if let NodeShape::Cylinder | NodeShape::LinedCylinder = node.shape {
        let (hw, hh) = (node.width / 2.0, node.height / 2.0);
        let ry = crate::layout::cylinder_ry(node.width);
        let (dx, dy) = (toward.0 - c.0, toward.1 - c.1);
        if dx == 0.0 && dy == 0.0 {
            return None;
        }
        // intersect.rect: crossing of the ray with the node's bounding rectangle.
        let (mut sw, mut sh) = (hw, hh);
        let (sx, sy);
        if dy.abs() * hw > dx.abs() * hh {
            if dy < 0.0 {
                sh = -sh;
            }
            sx = if dy == 0.0 { 0.0 } else { sh * dx / dy };
            sy = sh;
        } else {
            if dx < 0.0 {
                sw = -sw;
            }
            sx = sw;
            sy = if dx == 0.0 { 0.0 } else { sw * dy / dx };
        }
        let y = sy + cylinder_cut((sx, sy), (hw, hh), (hw, ry), dy > 0.0);
        return Some((c.0 + sx, c.1 + y));
    }
    let poly = shape_boundary(node)?;
    // Find where segment centre→toward crosses a polygon edge.
    for w in poly.windows(2) {
        if let Some(p) = segment_intersect(c, toward, w[0], w[1]) {
            return Some(p);
        }
    }
    // (windows misses the closing edge) check last→first too.
    if let (Some(&a), Some(&b)) = (poly.last(), poly.first()) {
        segment_intersect(c, toward, a, b)
    } else {
        None
    }
}

/// How far mermaid moves an edge's end from a cylinder's bounding box onto the
/// ellipse of its cap. `at` is the end relative to the centre and `half` the
/// box's half size, each along the cap and then along the body; `radii` are the
/// cap's. `far` is whether the edge leaves toward the positive end of the body.
fn cylinder_cut(at: (f64, f64), half: (f64, f64), radii: (f64, f64), far: bool) -> f64 {
    let (r, cap) = radii;
    // Allow for rounding: `at` may be a hair inside the side it lies on.
    let on_side = at.0.abs() >= half.0 - 1e-9;
    let on_cap = !on_side || at.1.abs() > half.1 - cap;
    if r == 0.0 || !on_cap {
        return 0.0;
    }
    let mut v = cap * cap * (1.0 - at.0 * at.0 / (r * r));
    if v > 0.0 {
        v = v.sqrt();
    }
    v = cap - v;
    if far {
        -v
    } else {
        v
    }
}

/// Absolute polygon vertices of a node's outline (matching render_shape), or
/// `None` for rectangular shapes.
fn shape_boundary(node: &PlacedNode) -> Option<Vec<(f64, f64)>> {
    if !matches!(
        node.shape,
        NodeShape::Rhombus
            | NodeShape::Hexagon
            | NodeShape::Parallelogram
            | NodeShape::LeanLeft
            | NodeShape::Trapezoid
            | NodeShape::InvTrapezoid
    ) {
        return None;
    }
    let (tx, ty) = polygon_shift(node);
    Some(
        outline(node)
            .iter()
            .map(|p| (p[0] + tx + node.cx, p[1] + ty + node.cy))
            .collect(),
    )
}

/// Intersection point of segments p1→p2 and p3→p4, if they cross.
fn segment_intersect(
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    p4: (f64, f64),
) -> Option<(f64, f64)> {
    let d = (p2.0 - p1.0) * (p4.1 - p3.1) - (p2.1 - p1.1) * (p4.0 - p3.0);
    if d.abs() < 1e-9 {
        return None;
    }
    let t = ((p3.0 - p1.0) * (p4.1 - p3.1) - (p3.1 - p1.1) * (p4.0 - p3.0)) / d;
    let u = ((p3.0 - p1.0) * (p2.1 - p1.1) - (p3.1 - p1.1) * (p2.0 - p1.0)) / d;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some((p1.0 + t * (p2.0 - p1.0), p1.1 + t * (p2.1 - p1.1)))
    } else {
        None
    }
}

/// Move the last waypoint toward the previous one by `inset` px, so the
/// arrowhead fits — matching mermaid's path shortening at the arrow end.
fn clip_end(points: &mut [(f64, f64)], inset: f64) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let (x1, y1) = points[n - 1];
    let (x0, y0) = points[n - 2];
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt();
    if len > inset {
        let t = (len - inset) / len;
        points[n - 1] = (x0 + dx * t, y0 + dy * t);
    }
}

/// Emit the edge label. mermaid's structure differs for labelled vs unlabelled
/// edges (see the comments below), so we mirror both exactly.
fn render_edge_label(s: &mut String, edge: &PlacedEdge, font: Font) {
    let eid = edge_id(edge);
    match &edge.label {
        Some(label) => {
            // Labelled: g.edgeLabel positioned at the dagre-computed label
            // centre > g.label[data-id] (offset up half a line) > g >
            //           (sized rect.background + text).
            let (lx, ly) = edge.label_pos.unwrap_or((0.0, 0.0));
            let (bg_w, bg_h) = crate::layout::edge_label_size(label, edge.markdown, font);
            // The text's box plus 2px all round: -1 for the default font.
            let bg_y = font.box_top() - 2.0;
            let _ = write!(
                s,
                r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{eid}" transform="translate(0, {})"><g>"#,
                round(lx),
                round(ly),
                round(-bg_h / 2.0 - bg_y), // -10.5 for a single 23px line
            );
            // A `color:` paints the label: the background rect carries
            // `color:X !important`, the text `fill:X !important` (render_text maps
            // color→fill), matching mermaid.
            let label_style = &edge.label_style;
            let _ = write!(
                s,
                r#"<rect class="background"{} x="{}" y="{}" width="{}" height="{}"/>"#,
                style_attr(label_style),
                round(-bg_w / 2.0),
                round(bg_y),
                round(bg_w),
                round(bg_h),
            );
            let label = crate::layout::edge_label(label, edge.markdown, font);
            render_label(s, &label, true, label_style);
            s.push_str("</g></g></g>");
        }
        None => {
            // Unlabelled: an empty g.edgeLabel. mermaid adds a sibling g holding
            // only a dimensionless background rect; it draws nothing and SVG
            // consumers warn about it, so it is omitted (the compliance diff
            // drops it from the oracle side too).
            let _ = write!(
                s,
                r#"<g class="edgeLabel"><g class="label" data-id="{eid}" transform="translate(0, 0)">"#,
            );
            render_no_label(s, true, "");
            s.push_str("</g></g>");
        }
    }
}

/// Emit mermaid's nested label structure: a `<text>` containing one
/// `<tspan.text-outer-tspan.row>` per line, each holding one
/// `<tspan.text-inner-tspan>` per word. mermaid starts every word but the first
/// with its space (` word`); we write the space between the tspans instead (as
/// do the other renderers with such labels), because librsvg drops spaces at
/// either end of a tspan and would run the words together. `anchor` adds `text-anchor="middle"` (edge
/// labels) on the `<text>` and each row.
fn render_label(s: &mut String, label: &Label, anchor: bool, style: &str) {
    let ta = if anchor {
        r#" text-anchor="middle""#
    } else {
        ""
    };
    // On the SVG <text>, mermaid applies label styles with `color:` as `fill:`.
    let st = style_attr(&style.replace("color:", "fill:"));
    let _ = write!(s, r#"<text y="-10.1"{ta}{st}>"#);
    for (i, words) in label.lines.iter().enumerate() {
        // Unrounded, as mermaid prints it (row 4 is `4.300000000000001em`).
        let y = i as f64 * 1.1 - 0.1;
        let _ = write!(
            s,
            r#"<tspan class="text-outer-tspan row" x="0" y="{y}em" dy="1.1em"{ta}>"#,
        );
        render_words(s, words, "normal", "");
        s.push_str("</tspan>");
    }
    s.push_str("</text>");
}

/// A label row's words, each in a `tspan` with the extra attributes `attrs`.
/// `weight` is the `font-weight` of words that are not bold.
fn render_words(s: &mut String, words: &[Word], weight: &str, attrs: &str) {
    for (j, w) in words.iter().enumerate() {
        if j > 0 {
            s.push(' ');
        }
        let _ = write!(
            s,
            r#"<tspan font-style="{}" class="text-inner-tspan" font-weight="{}"{attrs}>{}</tspan>"#,
            if w.ty == WordType::Em {
                "italic"
            } else {
                "normal"
            },
            // (A blank weight is mermaid's, for every word of a bold title.)
            if w.ty == WordType::Strong && !weight.is_empty() {
                "bold"
            } else {
                weight
            },
            escape(&w.text),
        );
    }
}

/// A `<text>` with a single empty row: mermaid's shape for an absent label.
fn render_no_label(s: &mut String, anchor: bool, style: &str) {
    let empty = Label {
        lines: vec![Vec::new()],
        raw_first: false,
        left: 0.0,
        width: 0.0,
        height: 0.0,
    };
    render_label(s, &empty, anchor, style);
}

/// Port of mermaid's `getLineFunctionsWithOffset`: the x/y accessors d3's line
/// generator calls for each point, shortening the ends under markers by their
/// `markerOffsets` (`so` at the start, `eo` at the end; `None` for none).
pub(crate) fn offset_line_by(
    data: &[(f64, f64)],
    so: Option<f64>,
    eo: Option<f64>,
) -> Vec<(f64, f64)> {
    let n = data.len();
    if n < 2 {
        let inset = so.or(eo).unwrap_or(0.0);
        return data.iter().map(|p| (p.0 + inset, p.1)).collect();
    }
    let delta = |a: (f64, f64), b: (f64, f64)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        ((dy / dx).atan(), dx, dy)
    };
    let (first, last) = (data[0], data[n - 1]);
    let dir_right = first.0 >= last.0; // `left` when first.x < last.x
    let dir_up = first.1 >= last.1; // `down` when first.y < last.y
    data.iter()
        .enumerate()
        .map(|(i, &d)| {
            // x
            let mut ox = 0.0;
            match (so, eo) {
                (Some(off), _) if i == 0 => {
                    let (angle, dx, _) = delta(data[0], data[1]);
                    ox = off * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                }
                (_, Some(off)) if i == n - 1 => {
                    let (angle, dx, _) = delta(data[n - 1], data[n - 2]);
                    ox = off * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                }
                _ => {}
            }
            let diff_end = (d.0 - last.0).abs();
            let diff_y_end = (d.1 - last.1).abs();
            let diff_start = (d.0 - first.0).abs();
            let diff_y_start = (d.1 - first.1).abs();
            if let Some(eh) = eo {
                if diff_end < eh && diff_end > 0.0 && diff_y_end < eh {
                    let mut adj = eh + 1.0 - diff_end;
                    adj *= if dir_right { -1.0 } else { 1.0 };
                    ox -= adj;
                }
            }
            if let Some(sh) = so {
                if diff_start < sh && diff_start > 0.0 && diff_y_start < sh {
                    let mut adj = sh + 1.0 - diff_start;
                    adj *= if dir_right { -1.0 } else { 1.0 };
                    ox += adj;
                }
            }
            // y
            let mut oy = 0.0;
            match (so, eo) {
                (Some(off), _) if i == 0 => {
                    let (angle, _, dy) = delta(data[0], data[1]);
                    oy = off * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
                }
                (_, Some(off)) if i == n - 1 => {
                    let (angle, _, dy) = delta(data[n - 1], data[n - 2]);
                    oy = off * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
                }
                _ => {}
            }
            let diff_end = (d.1 - last.1).abs();
            let diff_x_end = (d.0 - last.0).abs();
            let diff_start = (d.1 - first.1).abs();
            let diff_x_start = (d.0 - first.0).abs();
            if let Some(eh) = eo {
                if diff_end < eh && diff_end > 0.0 && diff_x_end < eh {
                    let mut adj = eh + 1.0 - diff_end;
                    adj *= if dir_up { -1.0 } else { 1.0 };
                    oy -= adj;
                }
            }
            if let Some(sh) = so {
                if diff_start < sh && diff_start > 0.0 && diff_x_start < sh {
                    let mut adj = sh + 1.0 - diff_start;
                    adj *= if dir_up { -1.0 } else { 1.0 };
                    oy += adj;
                }
            }
            (d.0 + ox, d.1 + oy)
        })
        .collect()
}

/// Render a path through `points` as a B-spline, matching d3's `curveBasis`
/// (mermaid's default flowchart edge curve). Reproduces d3's open-basis curve
/// lifecycle exactly so the emitted `M…L…C…C…L…` matches mermaid's `d`.
pub(crate) fn curve_basis(points: &[(f64, f64)]) -> String {
    let n = points.len();
    if n == 0 {
        return String::new();
    }
    if n == 1 {
        return format!("M{},{}Z", num(points[0].0), num(points[0].1));
    }
    if n == 2 {
        return format!(
            "M{},{}L{},{}",
            num(points[0].0),
            num(points[0].1),
            num(points[1].0),
            num(points[1].1)
        );
    }

    let mut d = String::new();
    let (mut x0, mut y0) = (f64::NAN, f64::NAN);
    let (mut x1, mut y1) = (f64::NAN, f64::NAN);
    let bezier = |d: &mut String, x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64| {
        let _ = write!(
            d,
            "C{},{},{},{},{},{}",
            num((2.0 * x0 + x1) / 3.0),
            num((2.0 * y0 + y1) / 3.0),
            num((x0 + 2.0 * x1) / 3.0),
            num((y0 + 2.0 * y1) / 3.0),
            num((x0 + 4.0 * x1 + x) / 6.0),
            num((y0 + 4.0 * y1 + y) / 6.0),
        );
    };

    for (i, &(x, y)) in points.iter().enumerate() {
        match i {
            0 => {
                let _ = write!(d, "M{},{}", num(x), num(y));
            }
            1 => {}
            2 => {
                let _ = write!(
                    d,
                    "L{},{}",
                    num((5.0 * x0 + x1) / 6.0),
                    num((5.0 * y0 + y1) / 6.0)
                );
                bezier(&mut d, x0, y0, x1, y1, x, y);
            }
            _ => bezier(&mut d, x0, y0, x1, y1, x, y),
        }
        x0 = x1;
        x1 = x;
        y0 = y1;
        y1 = y;
    }
    // Curve end: emit the final bezier and line segment (d3 basis lineEnd).
    bezier(&mut d, x0, y0, x1, y1, x1, y1);
    let _ = write!(d, "L{},{}", num(x1), num(y1));
    d
}

/// Format a coordinate like d3-path/mermaid: round to 3 decimals, trim trailing
/// zeros and a trailing dot.
pub(crate) fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let mut s = format!("{r:.3}");
    if s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if s == "-0" {
        s = "0".to_string();
    }
    s
}

/// Round to a stable precision so node/shape output is deterministic.
fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// [`escape`] for an attribute value that may span lines: XML parsers turn a
/// literal line break in an attribute into a space.
fn escape_attr(s: &str) -> String {
    escape(s).replace('\n', "&#xa;")
}

#[cfg(test)]
mod tests {
    use super::plain_dash_arrays;
    use crate::{render_to_svg, render_to_svg_with, Background, RenderOptions, Theme};

    /// Theme values are written into attributes and the stylesheet, where a quote
    /// or an `&` must not break the XML.
    #[test]
    fn theme_values_are_escaped() {
        let vars = [
            "mainBkg",
            "nodeBorder",
            "clusterBkg",
            "clusterBorder",
            "lineColor",
            "textColor",
            "edgeLabelBackground",
            "gradientStart",
            "gradientStop",
            "actorBorder",
            "actorBkg",
            "primaryColor",
            "taskBkgColor",
            "fontSize",
        ]
        .map(|v| format!("    {v}: 'red\"x'\n"))
        .concat();
        let shapes = "rect stadium subroutine cylinder circle diamond hexagon lean-r odd trap-t \
                      sm-circ f-circ fr-circ cross-circ fork hourglass bolt bang cloud doc docs \
                      lin-cyl curv-trap flag brace braces delay h-cyl notch-rect tri text"
            .split_whitespace()
            .enumerate()
            .map(|(i, s)| format!("n{i}@{{ shape: {s}, label: \"x\" }}\n"))
            .collect::<String>();
        let flowchart = format!(
            "flowchart TD\n{shapes}subgraph S\na([x]) -->|y| b\nend\ni@{{ icon: \"a:b\" }}\n"
        );
        for look in ["classic", "handDrawn"] {
            for diagram in [
                flowchart.as_str(),
                "sequenceDiagram\nactor A\nparticipant B\nA->>B: x\nNote over A: y\n",
                "gantt\ndateFormat YYYY-MM-DD\nsection S\nt :a, 2024-01-01, 2d\n",
            ] {
                let src = format!(
                    "---\nconfig:\n  look: {look}\n  theme: base\n  fontFamily: 'A & \"B\"'\n  \
                     themeVariables:\n{vars}---\n{diagram}"
                );
                let svg = render_to_svg(&src).unwrap();
                let doc = roxmltree::Document::parse(&svg).unwrap_or_else(|e| panic!("{e}: {svg}"));
                let style = doc.descendants().find(|n| n.has_tag_name("style"));
                let css = style.unwrap().text().unwrap();
                assert!(css.contains(r#"--mermaid-font-family:A & "B";"#), "{css}");
                assert!(css.contains("red\"x"), "{css}");
                let attributes = doc.descendants().flat_map(|n| n.attributes());
                let used = attributes.filter(|a| a.value().contains("red\"x")).count();
                assert!(used > 0 || diagram.starts_with("gantt"), "{diagram}");
            }
        }
    }

    #[test]
    fn colored_markers_are_named_after_the_stroke_as_written() {
        let svg = render_to_svg(
            "flowchart LR\n a --> b\n a --o c\n a --> d\n \
             linkStyle 0,1 color:orange, stroke: orange\n linkStyle 2 stroke:#D50000,stroke:red",
        )
        .unwrap();
        for (marker, paint) in [
            ("pointEnd__orange", r#" stroke=" orange" fill=" orange"/>"#),
            ("circleEnd__orange", r#" stroke=" orange"/>"#),
            (
                "pointEnd__D50000",
                r##" stroke="#D50000" fill="#D50000"/>"##,
            ),
        ] {
            let id = format!("my-svg_flowchart-v2-{marker}");
            assert_eq!(svg.matches(&format!(r#"id="{id}""#)).count(), 1, "{id}");
            assert!(svg.contains(&format!(r#"marker-end="url(#{id})""#)), "{id}");
            let def = &svg[svg.find(&format!(r#"id="{id}""#)).unwrap()..];
            let def = &def[..def.find("</marker>").unwrap()];
            assert!(def.ends_with(paint), "{def}");
        }
        // A rule for these would beat the attributes, and compliance ignores CSS.
        let css = &svg[svg.find("<style>").unwrap()..svg.find("</style>").unwrap()];
        assert!(css.contains(".marker{fill:"));
        assert!(!css.contains("arrowMarkerPath"), "{css}");
    }

    fn with_bg(src: &str, background: Background) -> String {
        render_to_svg_with(
            src,
            &RenderOptions {
                background,
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn renders_mermaid_aligned_structure() {
        let svg = render_to_svg("flowchart TD\n A[Start] --> B[End]").unwrap();
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains(r#"class="flowchart""#));
        assert!(svg.contains(r#"aria-roledescription="flowchart-v2""#));
        assert!(svg.contains(r#"<g class="nodes">"#));
        assert!(svg.contains(r#"<g class="edgePaths">"#));
        assert!(svg.contains("flowchart-link"));
        assert!(svg.contains("flowchart-v2-pointEnd"));
        assert!(svg.contains("text-inner-tspan"));
        assert!(!svg.contains("foreignObject"));
        assert!(svg.ends_with("</svg>"));
    }

    #[test]
    fn click_nodes_are_wrapped_in_links() {
        let src = "flowchart TD\n A --> B\n click A \"x?a=1&b=2\" \"line 1\nline 2\" _blank\n click B cb \"tip\"";
        let svg = render_to_svg(src).unwrap();
        assert_eq!(svg.matches("<a ").count(), 1);
        assert_eq!(svg.matches("</a>").count(), 1);
        let a = &svg[svg.find("<a ").unwrap()..];
        assert!(a.starts_with(
            r#"<a xlink:href="x?a=1&amp;b=2" target="_blank" data-look="classic" transform="translate("#
        ));
        // The link carries the position; the group inside it does not.
        assert!(a.contains(
            r#"><g class="node default clickable" id="my-svg-flowchart-A-0" title="line 1&#xa;line 2"><"#
        ));
        assert!(svg.contains(
            r#"<g class="node default clickable" id="my-svg-flowchart-B-0" title="tip" data-look="classic" transform="#
        ));
    }

    #[test]
    fn state_cycles_are_errors_not_crashes() {
        assert!(render_to_svg("stateDiagram-v2\nstate A {\n  A\n}").is_err());
        assert!(render_to_svg("stateDiagram-v2\nstate A {\n state B {\n  A\n }\n}").is_err());
    }

    #[test]
    fn state_class_defs_cannot_inject_markup_or_rules() {
        let svg = render_to_svg(
            "stateDiagram-v2\nclassDef k fill:red;}</style><script>alert(5)</script>\n\
             classDef ok fill:#f00,color:white\nclass C k\nclass D ok\nC --> D",
        )
        .unwrap();
        assert!(!svg.to_lowercase().contains("<script"));
        assert_eq!(svg.matches("</style>").count(), 1);
        let style = &svg[svg.find("<style>").unwrap()..svg.find("</style>").unwrap()];
        assert!(
            !style.contains(".k "),
            "unsafe classDef reached the stylesheet"
        );
        assert!(style.contains(".ok rect{fill:#f00!important;color:white!important;}"));
        assert!(style.contains(".ok tspan{fill:white!important;}"));
    }

    #[test]
    fn renders_state_diagrams() {
        let svg = render_to_svg(
            "stateDiagram-v2\n[*] --> Still\nStill --> Moving : push\nMoving --> Moving : coast\n\
             state Moving {\n  [*] --> Rolling\n}\nMoving --> [*]",
        )
        .unwrap();
        assert!(svg.contains(r#"class="statediagram""#));
        assert!(svg.contains(r#"aria-roledescription="stateDiagram""#));
        assert!(svg.contains(r#"<circle class="state-start""#));
        assert!(svg.contains("statediagram-cluster"));
        assert!(svg.contains("my-svg_stateDiagram-barbEnd"));
        // A self-transition is routed through two invisible waypoints.
        assert!(svg.contains(r#"id="Moving---Moving---1""#));
        assert!(svg.contains("Moving-cyclic-special-mid"));
        assert!(svg.contains(">push</tspan>"));
        assert!(svg.ends_with("</svg>"));
    }

    /// The root tag up to and including the first `>`.
    fn root_tag(svg: &str) -> &str {
        &svg[..svg.find('>').unwrap() + 1]
    }

    #[test]
    fn emits_no_dimensionless_rects() {
        // A rect without width/height draws nothing, and SVG consumers such as
        // usvg warn about every one (issue #7): node labels, unlabelled edges,
        // and cluster titles must not emit mermaid's placeholder rects.
        let svg = render_to_svg(
            "flowchart LR\n subgraph S[Group]\n A[one] --> B{two}\n end\n B -- yes --> C[three]",
        )
        .unwrap();
        for rect in svg.split("<rect").skip(1) {
            let tag = &rect[..rect.find('>').unwrap()];
            assert!(
                tag.contains("width=") && tag.contains("height="),
                "dimensionless rect: <rect{tag}>"
            );
        }
    }

    #[test]
    fn default_options_are_byte_identical() {
        // The compliance corpus is diffed against the default render, so
        // `RenderOptions::default()` must reproduce `render_to_svg` exactly.
        for src in [
            "flowchart TD\n A[Start] --> B[End]",
            "sequenceDiagram\n A->>B: hi",
        ] {
            let default = render_to_svg(src).unwrap();
            let explicit = render_to_svg_with(src, &RenderOptions::default()).unwrap();
            assert_eq!(default, explicit);
            assert!(default.contains("background-color: white;"));
        }
    }

    #[test]
    fn background_variants_touch_only_the_root() {
        for src in [
            "flowchart TD\n A[Start] --> B[End]",
            "sequenceDiagram\n A->>B: hi",
        ] {
            let default = with_bg(src, Background::Default);
            let transparent = with_bg(src, Background::Transparent);
            let colored = with_bg(src, Background::Color("#1e1e1e".into()));

            // Transparent drops the root background-color entirely.
            assert!(!root_tag(&transparent).contains("background-color"));
            // Color substitutes the caller's value.
            assert!(root_tag(&colored).contains("background-color: #1e1e1e;"));

            // Everything after the root `<svg …>` tag is untouched.
            let body = |s: &str| s[s.find('>').unwrap()..].to_string();
            assert_eq!(body(&default), body(&transparent));
            assert_eq!(body(&default), body(&colored));
        }
    }

    #[test]
    fn theme_option_repaints_flowchart_default() {
        let src = "flowchart TD\n A[Start] --> B[End]";
        // The default (light) theme paints the purple node border #9370DB.
        let light = render_to_svg(src).unwrap();
        assert!(light.contains("#9370DB"));

        let dark = render_to_svg_with(
            src,
            &RenderOptions {
                theme: Some(Theme::Dark),
                ..Default::default()
            },
        )
        .unwrap();
        // Dark theme repaints from its palette (node bkg #1f2020) and drops the
        // default-theme purple.
        assert!(dark.contains("#1f2020"));
        assert!(!dark.contains("#9370DB"));
    }

    fn for_librsvg(src: &str) -> String {
        let options = RenderOptions {
            librsvg: true,
            ..Default::default()
        };
        render_to_svg_with(src, &options).unwrap()
    }

    #[test]
    fn librsvg_option_writes_journey_labels_as_text() {
        let src = "%%{init: {\"theme\": \"dark\"}}%%\njourney\n section Go to work\n  Make a very long pot of tea: 5: Me";
        assert!(render_to_svg(src).unwrap().contains("<foreignObject"));
        let svg = for_librsvg(src);
        assert!(!svg.contains("<foreignObject") && !svg.contains("<switch"));
        // In the label colour, not the box's, which their class gives them.
        assert!(svg.contains("fill: #ccc;\"><tspan x=\"225\" dy=\"0\">Go to work</tspan>"));
        // Wrapped to the box, as HTML is.
        assert!(svg.contains(">Make a very long</tspan>"));
        assert!(svg.contains(">pot of tea</tspan>"));
    }

    #[test]
    fn librsvg_option_writes_c4_labels_as_text() {
        let src =
            "%%{init: {\"c4\": {\"textPlacement\": \"fo\"}}}%%\nC4Context\n Person(a, \"Ann\")";
        assert!(render_to_svg(src).unwrap().contains("<foreignObject"));
        let svg = for_librsvg(src);
        assert!(!svg.contains("<foreignObject") && !svg.contains("<switch"));
        assert!(svg.contains(">Ann</tspan>"));
    }

    #[test]
    fn librsvg_option_offsets_timeline_rows_once() {
        let src = "timeline\n 2002 : one";
        let text = "alignment-baseline=\"middle\" dominant-baseline=\"middle\" text-anchor=\"middle\"><tspan x=\"0\" dy=\"1em\">2002";
        assert!(render_to_svg(src)
            .unwrap()
            .contains(&format!("<text dy=\"1em\" {text}")));
        assert!(for_librsvg(src).contains(&format!("<text {text}")));
    }

    #[test]
    fn librsvg_option_keeps_sankey_labels_on_one_line() {
        let src = "sankey\na,b,10\n";
        assert!(render_to_svg(src).unwrap().contains(">a\n10</text>"));
        assert!(for_librsvg(src).contains(">a 10</text>"));
    }

    #[test]
    fn librsvg_option_keeps_dashes() {
        let src = "flowchart TD\n A:::d --> B\n classDef d stroke-dasharray:5 5,stroke:red";
        assert!(render_to_svg(src)
            .unwrap()
            .contains("stroke-dasharray:5 5 !important"));
        let svg =
            for_librsvg("flowchart TD\n A:::d\n classDef d stroke-dasharray:9\\,5,stroke:red");
        assert!(svg.contains("style=\"stroke-dasharray:9,5;stroke:red !important\""));
        // No escape in `style`: the declaration is broken, but not the next.
        let svg = for_librsvg("flowchart TD\n A\n style A stroke-dasharray:9\\,5,stroke:red");
        assert!(svg.contains("stroke-dasharray:9\\ !important;stroke:red !important"));
        let svg = for_librsvg(src);
        assert!(!svg.contains("stroke-dasharray:5 5 !important"));
        assert!(svg.contains("stroke-dasharray:5 5"));
        assert!(svg.contains("stroke:red !important"));
        assert_eq!(
            plain_dash_arrays("a{stroke-dasharray:9,5!important;}b{stroke-dasharray:2!important}"),
            "a{stroke-dasharray:9,5!important;}b{stroke-dasharray:2}"
        );
    }

    /// Labels split into a tspan per word keep the spaces outside of the
    /// tspans, where librsvg does not drop them.
    #[test]
    fn words_are_separated_between_tspans() {
        for src in [
            "flowchart TD\n A[Start here] -->|go on| B[End now]",
            "flowchart LR\n subgraph s [Start here]\n  A\n end",
            "stateDiagram-v2\n A: Start here",
            "classDiagram\n class A {\n  Start here\n }",
            "erDiagram\n A ||--o{ B : \"Start here\"",
            "requirementDiagram\n requirement r {\n  id: 1\n  text: Start here\n }",
            "mindmap\n root(Start here)",
            "kanban\n todo[Start here]",
            "block-beta\n a[\"Start here\"]",
        ] {
            let svg = render_to_svg(src).unwrap();
            assert!(svg.contains(">Start</tspan> <tspan"), "{src}\n{svg}");
            for word in svg.split("class=\"text-inner-tspan\"").skip(1) {
                let text = &word[word.find('>').unwrap() + 1..word.find('<').unwrap()];
                assert_eq!(text, text.trim(), "{src}");
            }
        }
    }

    #[test]
    fn theme_option_repaints_sequence_style_only() {
        let src = "sequenceDiagram\n A->>B: hi";
        let default = render_to_svg(src).unwrap();
        let dark = render_to_svg_with(
            src,
            &RenderOptions {
                theme: Some(Theme::Dark),
                ..Default::default()
            },
        )
        .unwrap();
        // The dark <style> carries the theme…
        assert!(dark.contains(".actor{stroke:#ccc;fill:#1f2020;stroke-width:1;}"));
        // …but the structural body (everything outside <style>) is unchanged,
        // so the compliance corpus is preserved.
        let strip = |s: &str| {
            let a = s.find("<style>").unwrap();
            let b = s.find("</style>").unwrap() + "</style>".len();
            format!("{}{}", &s[..a], &s[b..])
        };
        assert_eq!(strip(&default), strip(&dark));
    }

    #[test]
    fn theme_variables_repaint_flowchart_sequence_and_gantt() {
        for (body, variable, rule) in [
            (
                "flowchart TD\n A --> B",
                "mainBkg",
                ".node polygon,#my-svg .node path{fill:#123456;",
            ),
            (
                "sequenceDiagram\n A->>B: hi",
                "actorBkg",
                ".actor{stroke:hsl(",
            ),
            (
                "gantt\n dateFormat YYYY-MM-DD\n Job :2024-01-01, 1d",
                "taskBkgColor",
                "fill:#123456;stroke:",
            ),
        ] {
            let plain = render_to_svg(body).unwrap();
            assert!(!plain.contains("#123456"));
            let directive = format!(
                "%%{{init: {{\"theme\": \"base\", \"themeVariables\": {{\"{variable}\": \"#123456\"}}}}}}%%\n{body}"
            );
            let frontmatter = format!(
                "---\nconfig:\n  theme: base\n  themeVariables:\n    {variable}: '#123456'\n---\n{body}"
            );
            let svg = render_to_svg(&directive).unwrap();
            assert!(svg.contains("#123456") && svg.contains(rule), "{body}");
            assert_eq!(svg, render_to_svg(&frontmatter).unwrap());
        }
    }

    #[test]
    fn init_directive_selects_the_theme() {
        for body in [
            "flowchart TD\n A --> B",
            "sequenceDiagram\n A->>B: hi",
            "classDiagram\n class A",
            "stateDiagram-v2\n A --> B",
            "gitGraph\n commit",
            "erDiagram\n A ||--o{ B : has",
        ] {
            let directive = format!("%%{{init: {{\"theme\": \"forest\"}}}}%%\n{body}");
            let frontmatter = format!("---\nconfig:\n  theme: forest\n---\n{body}");
            let svg = render_to_svg(&directive).unwrap();
            assert_eq!(svg, render_to_svg(&frontmatter).unwrap(), "{body}");
            assert_ne!(svg, render_to_svg(body).unwrap(), "{body}");
            // …and wins over the caller's default.
            let dark = RenderOptions {
                theme: Some(Theme::Dark),
                ..Default::default()
            };
            assert_eq!(svg, render_to_svg_with(&directive, &dark).unwrap());
        }
    }

    #[test]
    fn theme_variables_lie_over_the_theme_option() {
        // Nothing names a theme, so the overrides change only themselves.
        let src =
            "%%{init: {\"themeVariables\": {\"mainBkg\": \"#123456\"}}}%%\nflowchart TD\n A --> B";
        let dark = RenderOptions {
            theme: Some(Theme::Dark),
            ..Default::default()
        };
        let svg = render_to_svg_with(src, &dark).unwrap();
        assert!(svg.contains("fill:#123456;stroke:#ccc;"));
    }

    #[test]
    fn theme_font_sizes_flowchart_nodes() {
        let node = |vars: &str| {
            let src = format!(
                "%%{{init: {{\"theme\": \"base\", \"themeVariables\": {{{vars}}}}}}}%%\nflowchart TD\n A[Start here]"
            );
            let svg = render_to_svg(&src).unwrap();
            let rect = &svg[svg.find("label-container").unwrap()..];
            let attr = |name: &str| -> f64 {
                let v = &rect[rect.find(&format!(" {name}=\"")).unwrap() + name.len() + 3..];
                v[..v.find('"').unwrap()].parse().unwrap()
            };
            (attr("width"), attr("height"))
        };
        // Sizes the oracle gives the same node.
        let close = |(w, h): (f64, f64), (rw, rh): (f64, f64)| {
            assert!((w - rw).abs() < 0.1 && h == rh, "{w}x{h}, not {rw}x{rh}");
        };
        close(node(""), (140.23, 49.0));
        close(node("\"fontSize\": \"24px\""), (180.36, 58.0));
        close(node("\"fontFamily\": \"Open Sans\""), (134.1, 52.0));
        close(node("\"fontFamily\": \"monospace\""), (156.34, 49.0));
    }

    #[test]
    fn frontmatter_theme_wins_over_option() {
        // The consumer default is Dark, but the source explicitly asks for
        // forest — the explicit frontmatter choice must win.
        let src = "---\nconfig:\n  theme: forest\n---\nflowchart TD\n A[Start] --> B[End]";
        let svg = render_to_svg_with(
            src,
            &RenderOptions {
                theme: Some(Theme::Dark),
                ..Default::default()
            },
        )
        .unwrap();
        // Forest node border #13540c present; dark node bkg #1f2020 absent.
        assert!(svg.contains("#13540c"));
        assert!(!svg.contains("#1f2020"));
    }
}
