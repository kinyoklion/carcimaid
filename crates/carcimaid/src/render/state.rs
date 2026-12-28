//! State-diagram SVG rendering.
//!
//! mermaid draws state diagrams through the same dagre-wrapper DOM as
//! flowcharts and class diagrams (`g.root` > clusters / edgePaths /
//! edgeLabels / nodes, extracted composite states nested), so this reuses
//! [`super::render_scope`] and supplies the state shapes: rounded states,
//! title-and-description states, start / end circles, fork / join bars,
//! choice diamonds, notes, and composite-state and concurrency-region
//! clusters.

use std::fmt::Write;

use super::{
    emit_drawable, escape, neo, num, offset_line_by, render_scope, round, scope_relative, Member,
    ScopeDraw, ID,
};
use crate::ir::{Look, Palette, StateNode, StateShape};
use crate::layout::class::namespace_key;
use crate::layout::state::{text_box, title_box, LaidOutState};
use crate::layout::{PlacedCluster, PlacedEdge, PlacedNode};
use crate::text::Font;
use crate::Background;

/// The title's baseline (`-titleTopMargin`).
const TITLE_Y: f64 = -25.0;
/// The title's font size (`.statediagramTitleText`).
const TITLE_FONT_SIZE: f64 = 18.0;
/// Ascent of 18px text as Chromium's `getBBox` reports it.
const TITLE_ASCENT: f64 = 17.0;
/// The viewBox padding around the content.
const VIEW_MARGIN: f64 = 8.0;

/// Render a laid-out state diagram.
pub fn to_svg(ls: &LaidOutState, background: &Background) -> String {
    let chart = &ls.chart;
    let mut s = String::new();
    let (ox, oy) = (chart.origin_x, chart.origin_y);
    let center_x = ox + chart.width / 2.0;
    let bottom = oy + chart.height;
    let (vx, vy, vw, vh) = match &chart.title {
        Some(t) => {
            let tw = crate::text::measure_width(t, TITLE_FONT_SIZE);
            let left = ox.min(center_x - tw / 2.0 - VIEW_MARGIN);
            let right = (ox + chart.width).max(center_x + tw / 2.0 + VIEW_MARGIN);
            let top = oy.min(TITLE_Y - TITLE_ASCENT - VIEW_MARGIN);
            (left, top, right - left, bottom - top)
        }
        None => (ox, oy, chart.width, chart.height),
    };
    let mut aria = String::new();
    if chart.acc_descr.is_some() {
        let _ = write!(aria, r#" aria-describedby="chart-desc-{ID}""#);
    }
    if chart.acc_title.is_some() {
        let _ = write!(aria, r#" aria-labelledby="chart-title-{ID}""#);
    }
    let _ = write!(
        s,
        concat!(
            r#"<svg id="{id}" width="{vw}" xmlns="http://www.w3.org/2000/svg" "#,
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" class="statediagram" "#,
            r#"height="{vh}" viewBox="{vx} {vy} {vw} {vh}" role="graphics-document document" "#,
            r#"aria-roledescription="stateDiagram"{aria}{bg}>"#,
        ),
        id = ID,
        vw = round(vw),
        vx = round(vx),
        vh = round(vh),
        vy = round(vy),
        aria = aria,
        bg = super::background_attr(background),
    );
    if let Some(t) = &chart.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &chart.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }
    let pal = chart.theme_vars.palette();
    s.push_str(&style_block(ls));

    let (rel_nodes, rel_edges, rel_clusters) = scope_relative(chart);
    // Nodes render in mermaid's per-scope insertion order; edge endpoints are
    // re-pointed at the reordered nodes.
    let mut perm: Vec<usize> = (0..rel_nodes.len()).collect();
    perm.sort_by_key(|&i| {
        ls.dom_rank
            .get(&rel_nodes[i].id)
            .copied()
            .unwrap_or(usize::MAX)
    });
    let mut new_index = vec![0; perm.len()];
    for (new, &old) in perm.iter().enumerate() {
        new_index[old] = new;
    }
    let rel_nodes: Vec<PlacedNode> = perm.iter().map(|&i| rel_nodes[i].clone()).collect();
    // Routes move into each edge's scope frame like its points did.
    let rel_edges: Vec<PlacedEdge> = rel_edges
        .into_iter()
        .zip(&chart.edges)
        .enumerate()
        .map(|(i, (mut e, abs))| {
            let (dx, dy) = (
                abs.points[0].0 - e.points[0].0,
                abs.points[0].1 - e.points[0].1,
            );
            e.points = ls.routes[i]
                .iter()
                .map(|&(x, y)| (x - dx, y - dy))
                .collect();
            if !e.from_cluster {
                e.from = new_index[e.from];
            }
            if !e.to_cluster {
                e.to = new_index[e.to];
            }
            e
        })
        .collect();

    s.push_str("<g>");
    if chart.look == Look::Neo {
        let _ = write!(
            s,
            concat!(
                r#"<defs><marker id="{id}_stateDiagram-barbEnd" refX="19" refY="7" markerWidth="20" "#,
                r#"markerHeight="14" markerUnits="strokeWidth" orient="auto">"#,
                r#"<path d="M 19,7 L11,14 L13,7 L11,0 Z"/></marker></defs>"#,
                r#"<defs><marker id="{id}_stateDiagram-barbEnd-margin" refX="17" refY="7" markerWidth="20" "#,
                r#"markerHeight="14" markerUnits="userSpaceOnUse" orient="auto">"#,
                r#"<path d="M 19,7 L11,14 L13,7 L11,0 Z" fill="{fill}"/></marker></defs>"#,
            ),
            id = ID,
            fill = escape(chart.theme_vars.get("transitionColor")),
        );
    } else {
        let _ = write!(
            s,
            concat!(
                r#"<defs><marker id="{id}_stateDiagram-barbEnd" refX="19" refY="7" markerWidth="20" "#,
                r#"markerHeight="14" markerUnits="userSpaceOnUse" orient="auto">"#,
                r#"<path d="M 19,7 L9,13 L14,7 L9,1 Z"/></marker></defs>"#,
            ),
            id = ID
        );
    }
    let draw = StateDraw {
        ls,
        pal: &pal,
        font: chart.theme_vars.font(),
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
    s.push_str("</g>");
    super::push_theme_defs(&mut s, &chart.theme_vars);
    if let Some(t) = &chart.title {
        let _ = write!(
            s,
            r#"<text text-anchor="middle" x="{}" y="{TITLE_Y}" class="statediagramTitleText">{}</text>"#,
            round(center_x),
            escape(t),
        );
    }
    s.push_str("</svg>");
    // Every `data-look` echoes the configured look.
    match ls.diagram.look_name.as_deref().unwrap_or(chart.look.name()) {
        "classic" => s,
        look => s.replace(
            r#"data-look="classic""#,
            &format!(r#"data-look="{}""#, escape(look)),
        ),
    }
}

/// mermaid's own rules for this diagram type (see [`crate::theme`]).
const STYLE: &str = include_str!("../../resources/style/state.css");

/// The state diagram's stylesheet, with the rules its `classDef`s add.
fn style_block(ls: &LaidOutState) -> String {
    let mut css = String::new();
    for (name, styles) in &ls.diagram.class_defs {
        // Diagram text must not escape its rule (or the `<style>` element):
        // only identifier class names and plain declarations go in.
        if !is_css_ident(name) {
            continue;
        }
        let styles: Vec<&String> = styles.iter().filter(|d| is_inert_decl(d)).collect();
        if styles.is_empty() {
            continue;
        }
        let decls: String = styles.iter().map(|d| format!("{d}!important;")).collect();
        for el in ["rect", "polygon", "ellipse", "circle", "path"] {
            let _ = write!(css, "#{ID} .{name} {el}{{{decls}}}");
        }
        let text: String = styles
            .iter()
            .filter_map(|d| d.strip_prefix("color:"))
            .map(|v| format!("fill:{v}!important;"))
            .collect();
        if !text.is_empty() {
            let _ = write!(css, "#{ID} .{name} tspan{{{text}}}");
        }
    }
    let css = ls.chart.theme_vars.stylesheet_with(STYLE, &css);
    format!("<style>{css}</style>")
}

/// Whether `name` is safe as a CSS class selector: letters, digits, `-`
/// and `_`, not starting with a digit.
pub(super) fn is_css_ident(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Whether a `classDef` declaration can go into the stylesheet as is: one
/// that could end the declaration, the rule or the `<style>` element
/// (`;`, `{`, `}`, `<`, `>`) or start a comment or escape is dropped.
pub(super) fn is_inert_decl(decl: &str) -> bool {
    !decl.contains(['<', '>', '{', '}', ';', '\\']) && !decl.contains("/*")
}

/// The state diagram's [`ScopeDraw`].
struct StateDraw<'a> {
    ls: &'a LaidOutState,
    pal: &'a Palette<'a>,
    font: Font,
}

impl ScopeDraw for StateDraw<'_> {
    fn member_rank(&self, member: Member<'_>) -> Option<usize> {
        match member {
            Member::Root(c) => self.rank_of(&namespace_key(&c.id)),
            Member::Node(n) => self.rank_of(&n.id),
        }
    }

    fn cluster(&self, s: &mut String, cluster: &PlacedCluster, _dom_id: &str) {
        let Some(n) = self.node_of(&cluster.id) else {
            return;
        };
        let dom_id = format!("{ID}-{}", escape(&n.dom_id));
        let (cx, cy, w, h) = (cluster.cx, cluster.cy, cluster.width, cluster.height);
        let (x, y) = (cx - w / 2.0, cy - h / 2.0);
        match n.shape {
            StateShape::NoteGroup => {
                let _ = write!(
                    s,
                    r#"<g class="note-cluster" id="{dom_id}"><rect x="{}" y="{}" width="{}" height="{}" fill="none"/></g>"#,
                    round(x),
                    round(y),
                    round(w),
                    round(h),
                );
            }
            StateShape::Divider => {
                let _ = write!(
                    s,
                    concat!(
                        r#"<g class="{}" id="{}" data-look="classic"><g>"#,
                        r#"<rect class="divider" x="{}" y="{}" width="{}" height="{}" data-look="classic"/>"#,
                        r#"</g></g>"#,
                    ),
                    escape(&n.css_classes),
                    dom_id,
                    round(x),
                    round(y),
                    round(w),
                    round(h),
                );
            }
            _ => {
                let (lines, tw, th) = text_box(&n.label, self.font);
                let _ = write!(
                    s,
                    concat!(
                        r#"<g class="{}" id="{}" data-id="{}" data-look="classic"><g>"#,
                        r#"<rect class="outer" x="{}" y="{}" width="{}" height="{}" data-look="classic"/>"#,
                        r#"</g><g class="cluster-label" transform="translate({}, {})"><g>"#,
                    ),
                    escape(&n.css_classes),
                    dom_id,
                    escape(&n.id),
                    round(x),
                    round(y),
                    round(w),
                    round(h),
                    round(cx - tw / 2.0),
                    round(y - 2.0),
                );
                text_el(s, &lines, false, "", "");
                let inner_y = cy - h / 2.0 + th + 2.0;
                let _ = write!(
                    s,
                    r#"</g></g><rect class="inner" x="{}" y="{}" width="{}" height="{}"/></g>"#,
                    round(x),
                    round(inner_y),
                    round(w),
                    round(h - th - 6.0),
                );
            }
        }
    }

    fn edge_path(&self, s: &mut String, edge: &PlacedEdge, _nodes: &[PlacedNode]) {
        let e = &self.ls.diagram.edges[self.ls.edge_of[edge.index]];
        let d = self.path(edge);
        let eid = escape(&e.id);
        let class = if e.note {
            "transition note-edge"
        } else {
            "transition"
        };
        let look = self.ls.chart.look;
        let dashes = if look == Look::Neo {
            neo::dash_style(&d, false, (0.0, 0.0))
        } else {
            String::new()
        };
        let marker = if self.has_marker(edge) {
            format!(
                r#" marker-end="url(#{ID}_stateDiagram-barbEnd{})""#,
                neo::margin(look)
            )
        } else {
            String::new()
        };
        let _ = write!(
            s,
            concat!(
                r#"<path d="{d}" id="{id}-{eid}" class=" edge-thickness-normal edge-pattern-solid {class}" "#,
                r#"style="{dashes}fill:none;;;fill:none" data-edge="true" data-et="edge" data-id="{eid}" "#,
                r#"data-look="classic"{marker}/>"#,
            ),
            d = d,
            id = ID,
            eid = eid,
            class = class,
            dashes = dashes,
            marker = marker,
        );
    }

    fn edge_labels(&self, s: &mut String, edges: &[&PlacedEdge], _nodes: &[PlacedNode]) {
        for edge in edges {
            let e = &self.ls.diagram.edges[self.ls.edge_of[edge.index]];
            let eid = escape(&e.id);
            if e.label.is_empty() {
                let _ = write!(
                    s,
                    r#"<g class="edgeLabel"><g class="label" data-id="{eid}" transform="translate(0, 0)">"#,
                );
                s.push_str(concat!(
                    r#"<text y="-10.1" text-anchor="middle"><tspan class="text-outer-tspan row" x="0" "#,
                    r#"y="-0.1em" dy="1.1em" text-anchor="middle"/></text></g></g>"#,
                ));
                continue;
            }
            // mermaid keeps dagre's label point unless the route was cut at a
            // cluster or its middle point is not on the drawn path.
            let points = &edge.points;
            let d = self.path(edge);
            let mid = points[points.len() / 2];
            let moved = self.ls.cut_at_cluster[edge.index]
                || !super::class::label_coordinate_in_path(mid, &d);
            let (lx, ly) = match edge.dagre_label_pos {
                Some(p) if !moved => p,
                _ => crate::layout::midpoint_by_length(points),
            };
            let (lines, _, th) = text_box(&e.label, self.font);
            let tw = crate::layout::state::edge_label_box(&e.label, self.font).0;
            let _ = write!(
                s,
                concat!(
                    r#"<g class="edgeLabel" transform="translate({}, {})">"#,
                    r#"<g class="label" data-id="{}" transform="translate(0.5, {})"><g>"#,
                    r#"<rect class="background" style="" x="{}" y="-1" width="{}" height="{}"/>"#,
                ),
                round(lx),
                round(ly),
                eid,
                round(-(1.0 + th / 2.0)),
                round(-tw / 2.0 - 2.5),
                round(tw + 4.0),
                round(th + 4.0),
            );
            text_el(s, &lines, true, "", "");
            s.push_str("</g></g></g>");
        }
    }

    fn node(&self, s: &mut String, node: &PlacedNode) {
        let Some(n) = self.node_of(&node.id) else {
            return;
        };
        let dom_id = format!("{ID}-{}", escape(&n.dom_id));
        let place = format!(
            r#" data-look="classic" transform="translate({}, {})""#,
            round(node.cx),
            round(node.cy)
        );
        let (node_style, label_style) = styles(n);
        match n.shape {
            StateShape::LoopPoint => {
                super::render_loop_point(s, &n.id, (node.cx, node.cy));
            }
            StateShape::Start => {
                let _ = write!(
                    s,
                    r#"<g class="node default" id="{dom_id}"{place}><circle class="state-start"{} r="7" width="14" height="14"/></g>"#,
                    self.ls.chart.theme_vars.dot_style(),
                );
            }
            StateShape::End => {
                let _ = write!(s, r#"<g class="node default" id="{dom_id}"{place}>"#);
                let gen = roughr::Generator::new();
                let mut o = self.options();
                o.stroke = self.pal.line_color.to_string();
                o.stroke_width = 2.0;
                let outer = gen.circle(0.0, 0.0, 14.0, &o);
                let st = r#" style="""#;
                let _ = write!(
                    s,
                    r#"<g class="outer-path"{}>"#,
                    self.ls.chart.theme_vars.dot_style()
                );
                emit_drawable(
                    s,
                    &outer,
                    false,
                    st,
                    Some(self.pal.node_bkg),
                    self.pal.line_color,
                    "2",
                    "0 0",
                );
                let inner_fill = self.pal.state_border;
                o.fill = Some(inner_fill.to_string());
                o.stroke = inner_fill.to_string();
                let inner = gen.circle(0.0, 0.0, 5.0, &o);
                s.push_str("<g>");
                emit_drawable(
                    s,
                    &inner,
                    false,
                    st,
                    Some(inner_fill),
                    inner_fill,
                    "2",
                    "0 0",
                );
                s.push_str("</g></g></g>");
            }
            StateShape::ForkJoin => {
                let _ = write!(
                    s,
                    r#"<g class="node {} " id="{dom_id}"{place}><g>"#,
                    escape(&n.css_classes)
                );
                let lr = matches!(
                    self.ls.node_dir.get(&n.id),
                    Some(crate::ir::Direction::LeftRight)
                );
                let (w, h) = if lr { (10.0, 70.0) } else { (70.0, 10.0) };
                let mut o = self.options();
                o.fill = Some(self.pal.line_color.to_string());
                o.stroke = self.pal.line_color.to_string();
                let rect = roughr::Generator::new().rectangle(-w / 2.0, -h / 2.0, w, h, &o);
                let st = format!(r#" style="{}""#, escape(&node_style));
                emit_drawable(
                    s,
                    &rect,
                    false,
                    &st,
                    Some(self.pal.line_color),
                    self.pal.line_color,
                    "1.3",
                    "0 0",
                );
                s.push_str("</g></g>");
            }
            StateShape::Choice => {
                let _ = write!(
                    s,
                    r#"<g class="node {} " id="{dom_id}"{place}><g>"#,
                    escape(&n.css_classes)
                );
                let o = self.options();
                let path = roughr::Generator::new().path("M0,14 L14,0 L0,-14 L-14,0 Z", &o);
                let st = format!(r#" style="{}""#, escape(&node_style));
                emit_drawable(
                    s,
                    &path,
                    false,
                    &st,
                    Some(self.pal.node_bkg),
                    self.pal.node_border,
                    "1.3",
                    "0 0",
                );
                s.push_str("</g></g>");
            }
            StateShape::Note => {
                let _ = write!(
                    s,
                    r#"<g class="node {} " id="{dom_id}"{place}>"#,
                    escape(&n.css_classes)
                );
                let (lines, tw, th) = text_box(&n.label, self.font);
                let (w, h) = (tw + n.padding * 2.0, th + n.padding * 2.0);
                let vars = &self.ls.chart.theme_vars;
                let (note_bkg, note_border) =
                    (vars.get("noteBkgColor"), vars.get("noteBorderColor"));
                let mut o = self.options();
                o.fill = Some(note_bkg.to_string());
                o.stroke = note_border.to_string();
                let rect = roughr::Generator::new().rectangle(-w / 2.0, -h / 2.0, w, h, &o);
                s.push_str(r#"<g class="basic label-container outer-path">"#);
                emit_drawable(
                    s,
                    &rect,
                    false,
                    r#" style="""#,
                    Some(note_bkg),
                    note_border,
                    "1.3",
                    "0 0",
                );
                let _ = write!(
                    s,
                    r#"</g><g class="label noteLabel" style="" transform="translate({}, {})"><g>"#,
                    round(-tw / 2.0 - self.font.rows_extent(&lines).0),
                    round(-th / 2.0 - 1.0),
                );
                text_el(s, &lines, false, "", "");
                s.push_str("</g></g></g>");
            }
            StateShape::RectWithTitle => {
                let b = title_box(&n.label, &n.description, self.font);
                let _ = write!(
                    s,
                    r#"<g class="node {}" id="{dom_id}"{place}><g>"#,
                    escape(&n.css_classes)
                );
                let (x, y, w, h) = b.rect;
                let _ = write!(
                    s,
                    concat!(
                        r#"<rect class="outer title-state" style="{}" x="{}" y="{}" width="{}" height="{}"/>"#,
                        r#"<line class="divider" x1="{}" x2="{}" y1="{}" y2="{}"/></g>"#,
                        r#"<g class="label" style="{}" transform="translate({}, {})"><g>"#,
                    ),
                    escape(&node_style),
                    round(x),
                    round(y),
                    round(w),
                    round(h),
                    round(x),
                    round(x + w),
                    round(b.divider_y),
                    round(b.divider_y),
                    escape(&node_style),
                    round(b.label.0),
                    round(b.label.1),
                );
                let tr = |p: (f64, f64)| {
                    format!(r#" transform="translate( {}, {})""#, num(p.0), num(p.1))
                };
                text_el(s, &b.title, false, &label_style, &tr(b.title_at));
                s.push_str("</g><g>");
                let size = format!(
                    r#" width="{}" height="{}"{}"#,
                    num(b.descr_size.0),
                    num(b.descr_size.1),
                    tr(b.descr_at)
                );
                text_el(s, &b.descr, false, &label_style, &size);
                s.push_str("</g></g></g>");
            }
            _ => {
                // A plain state: `roundedRect`.
                let (lines, tw, th) = text_box(&n.label, self.font);
                let (w, h) = (tw + n.padding * 2.0, th + n.padding * 2.0);
                let _ = write!(
                    s,
                    concat!(
                        r#"<g class="node {} " id="{}"{}>"#,
                        r#"<rect class="basic label-container" style="{}" rx="{r}" ry="{r}" x="{}" y="{}" width="{}" height="{}"/>"#,
                        r#"<g class="label" style="{}" transform="translate({}, {})"><g>"#,
                    ),
                    escape(&n.css_classes),
                    dom_id,
                    place,
                    escape(&node_style),
                    round(-w / 2.0),
                    round(-h / 2.0),
                    round(w),
                    round(h),
                    escape(&label_style),
                    round(-tw / 2.0),
                    round(-th / 2.0),
                    r = round(self.ls.chart.theme_vars.radius()),
                );
                text_el(s, &lines, false, &label_style, "");
                s.push_str("</g></g></g>");
            }
        }
    }
}

impl StateDraw<'_> {
    /// Whether the edge ends in an arrowhead.
    fn has_marker(&self, edge: &PlacedEdge) -> bool {
        self.ls.edge_marker[self.ls.edge_of[edge.index]]
    }

    /// The path an edge is drawn along: the `neo` arrowhead needs room.
    fn path(&self, edge: &PlacedEdge) -> String {
        let room = self.ls.chart.look == Look::Neo && self.has_marker(edge);
        super::curve_basis(&offset_line_by(&edge.points, None, room.then_some(5.5)))
    }

    fn rank_of(&self, key: &str) -> Option<usize> {
        self.ls.graph_rank.get(key).copied()
    }

    fn node_of(&self, id: &str) -> Option<&StateNode> {
        self.ls.index.get(id).map(|&i| &self.ls.diagram.nodes[i])
    }

    /// rough.js options for the classic look (roughness 0, solid fill).
    fn options(&self) -> roughr::Options {
        let mut o = super::rough_options(0.0, self.pal);
        o.fill_style = "solid".into();
        o
    }
}

/// mermaid's `styles2String`: a state's class and `style` declarations,
/// deduplicated by property (later wins, first position kept), split into
/// node and label styles.
fn styles(n: &StateNode) -> (String, String) {
    let mut map: Vec<(String, String)> = Vec::new();
    for decl in n.css_compiled_styles.iter().chain(&n.css_styles) {
        let mut parts = decl.split(':');
        let key = parts.next().unwrap_or("").trim().to_string();
        let value = parts
            .next()
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = value,
            None => map.push((key, value)),
        }
    }
    let (mut node, mut label) = (Vec::new(), Vec::new());
    for (k, v) in map {
        let d = format!("{k}:{v} !important");
        if is_label_style(&k) {
            label.push(d);
        } else {
            node.push(d);
        }
    }
    (node.join(";"), label.join(";"))
}

/// mermaid's `isLabelStyle`.
fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
            | "hyphens"
    )
}

/// A label's `<text>`: one `tspan.row` per line holding a `tspan` per word.
/// `style` is the label style (`color` painted as `fill`); `extra` is
/// appended to the `<text>` attributes.
fn text_el(s: &mut String, lines: &[Vec<String>], anchor: bool, style: &str, extra: &str) {
    let ta = if anchor {
        r#" text-anchor="middle""#
    } else {
        ""
    };
    let _ = write!(
        s,
        r#"<text y="-10.1"{ta} style="{}"{extra}>"#,
        escape(&style.replace("color:", "fill:"))
    );
    for (i, words) in lines.iter().enumerate() {
        let _ = write!(
            s,
            r#"<tspan class="text-outer-tspan row" x="0" y="{}em" dy="1.1em"{ta}>"#,
            // JS `lineIndex * 1.1 - 0.1`, printed in full (`4.300000000000001`).
            i as f64 * 1.1 - 0.1
        );
        for (j, word) in words.iter().enumerate() {
            if j > 0 {
                s.push(' ');
            }
            let _ = write!(
                s,
                r#"<tspan font-style="normal" class="text-inner-tspan" font-weight="normal">{}</tspan>"#,
                escape(word)
            );
        }
        s.push_str("</tspan>");
    }
    s.push_str("</text>");
}
