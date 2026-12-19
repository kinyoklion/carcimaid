//! Class-diagram SVG rendering.
//!
//! mermaid draws class diagrams through the same dagre-wrapper DOM as
//! flowcharts (`g.root` > clusters / edgePaths / edgeLabels / nodes), so this
//! reuses [`super::render_scope`] and the cluster renderer, and supplies the
//! class-specific pieces: `classBox` nodes, notes, hidden lollipop-interface
//! nodes, relation edges with their UML markers, and cardinality labels
//! (`edgeTerminals`).

use std::fmt::Write;

use super::{
    class_markers, curve_basis, emit_drawable, escape, hand_drawn_colors, render_cluster,
    render_scope, render_text, rough_options, round, scope_relative, ScopeDraw, ID,
};
use crate::ir::{ClassArrow, Palette, Theme};
use crate::layout::class::{
    note_lines, ClassRow, EdgeKind, LaidOutClass, NodeKind, NOTE_PADDING, TEXT_HEIGHT,
};
use crate::layout::{PlacedCluster, PlacedEdge, PlacedNode};
use crate::Background;

/// The title's baseline (`-titleTopMargin`).
const TITLE_Y: f64 = -25.0;
/// The title's font size: its `classDiagramTitleText` class has no CSS rule,
/// so it inherits the diagram's 16px.
const TITLE_FONT_SIZE: f64 = 16.0;
/// Ascent of 16px text as Chromium's `getBBox` reports it.
const TITLE_ASCENT: f64 = 15.0;
/// The viewBox padding around the content.
const VIEW_MARGIN: f64 = 8.0;

/// Render a laid-out class diagram.
pub fn to_svg(lc: &LaidOutClass, background: &Background) -> String {
    let chart = &lc.chart;
    let mut s = String::new();
    let (ox, oy) = (chart.origin_x, chart.origin_y);
    let center_x = ox + chart.width / 2.0;
    // mermaid's viewBox is the content's getBBox plus 8px; a title (centred
    // text at y = -25) joins that bbox.
    let bottom = oy + chart.height;
    let (vx, vy, vw, vh) = match &chart.title {
        Some(t) => {
            let tw = crate::text::measure_width(t, TITLE_FONT_SIZE);
            let left = ox.min(center_x - tw / 2.0 - VIEW_MARGIN);
            let right = (ox + chart.width).max(center_x + tw / 2.0 + VIEW_MARGIN);
            let top = oy.min(TITLE_Y - TITLE_ASCENT - VIEW_MARGIN);
            (
                round(left),
                round(top),
                round(right - left),
                round(bottom - top),
            )
        }
        None => (
            round(ox),
            round(oy),
            round(chart.width),
            round(chart.height),
        ),
    };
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
            r#"xmlns:xlink="http://www.w3.org/1999/xlink" class="classDiagram" "#,
            r#"height="{vh}" viewBox="{vx} {vy} {vw} {vh}" role="graphics-document document" "#,
            r#"aria-roledescription="{ty}"{aria}{bg}>"#,
        ),
        id = ID,
        vw = vw,
        vx = vx,
        vh = vh,
        vy = vy,
        aria = aria,
        ty = lc.diagram.type_id(),
        bg = super::background_attr(background),
    );
    if let Some(t) = &chart.acc_title {
        let _ = write!(s, r#"<title id="chart-title-{ID}">{}</title>"#, escape(t));
    }
    if let Some(d) = &chart.acc_descr {
        let _ = write!(s, r#"<desc id="chart-desc-{ID}">{}</desc>"#, escape(d));
    }

    let palette = chart.theme.palette();
    let pal = &palette;
    s.push_str(&style_block(lc, pal));

    let (rel_nodes, mut rel_edges, rel_clusters) = scope_relative(chart);
    // Nodes render in mermaid's per-scope insertion order. The sort is stable
    // and `render_scope` filters per scope, so ranks need only be scope-local;
    // edge endpoints are re-pointed at the reordered nodes.
    let mut perm: Vec<usize> = (0..rel_nodes.len()).collect();
    perm.sort_by_key(|&i| {
        lc.dom_rank
            .get(&rel_nodes[i].id)
            .copied()
            .unwrap_or(usize::MAX)
    });
    let mut new_index = vec![0; perm.len()];
    for (new, &old) in perm.iter().enumerate() {
        new_index[old] = new;
    }
    let rel_nodes: Vec<PlacedNode> = perm.iter().map(|&i| rel_nodes[i].clone()).collect();
    for e in &mut rel_edges {
        if !e.from_cluster {
            e.from = new_index[e.from];
        }
        if !e.to_cluster {
            e.to = new_index[e.to];
        }
    }
    s.push_str("<g>");
    s.push_str(&class_markers::block(ID, lc.diagram.type_id()));
    let draw = ClassDraw {
        lc,
        roughness: chart.look.roughness(),
        pal,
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

    let _ = write!(
        s,
        concat!(
            r#"<defs><filter id="{id}-drop-shadow" height="130%" width="130%">"#,
            r##"<feDropShadow dx="4" dy="4" stdDeviation="0" flood-opacity="0.06" flood-color="#000000"/>"##,
            r#"</filter></defs>"#,
            r#"<defs><filter id="{id}-drop-shadow-small" height="150%" width="150%">"#,
            r##"<feDropShadow dx="2" dy="2" stdDeviation="0" flood-opacity="0.06" flood-color="#000000"/>"##,
            r#"</filter></defs>"#,
        ),
        id = ID,
    );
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
            s0 = stop0,
            s1 = stop1,
        );
    }
    if let Some(t) = &chart.title {
        let _ = write!(
            s,
            r#"<text text-anchor="middle" x="{}" y="{TITLE_Y}" class="classDiagramTitleText">{}</text>"#,
            round(center_x),
            escape(t),
        );
    }
    s.push_str("</svg>");
    s
}

/// The class diagram's stylesheet: mermaid's class-diagram rules for the
/// elements we emit, coloured from the theme palette.
fn style_block(lc: &LaidOutClass, pal: &Palette) -> String {
    let note = lc.chart.theme.seq_palette();
    let css = format!(
        concat!(
            "SVGID{{font-family:\"trebuchet ms\",verdana,arial,sans-serif;font-size:16px;fill:{text};}}",
            "SVGID .edge-thickness-normal{{stroke-width:1px;}}",
            "SVGID .edge-thickness-thick{{stroke-width:3.5px;}}",
            "SVGID .edge-pattern-solid{{stroke-dasharray:0;}}",
            "SVGID .edge-thickness-invisible{{stroke-width:0;fill:none;}}",
            "SVGID .edge-pattern-dashed{{stroke-dasharray:3;}}",
            "SVGID .edge-pattern-dotted{{stroke-dasharray:2;}}",
            "SVGID .marker{{fill:{line};stroke:{line};}}",
            "SVGID .marker.cross{{stroke:{line};}}",
            "SVGID .cluster-label text{{fill:{text};}}",
            "SVGID .cluster rect{{fill:{cbkg};stroke:{cborder};stroke-width:1px;}}",
            "SVGID .cluster text{{fill:{text};}}",
            "SVGID .edgeLabel .label rect{{fill:{nbkg};}}",
            "SVGID .label text{{fill:{class_text};}}",
            "SVGID .noteLabel text{{fill:{note_text};}}",
            "SVGID .node rect,SVGID .node circle,SVGID .node ellipse,SVGID .node polygon,SVGID .node path{{fill:{nbkg};stroke:{nborder};stroke-width:1;}}",
            "SVGID .divider{{stroke:{nborder};stroke-width:1;}}",
            "SVGID g.clickable{{cursor:pointer;}}",
            "SVGID .relation{{stroke:{line};stroke-width:1;fill:none;}}",
            "SVGID [id$=\"-compositionStart\"],SVGID .composition{{fill:{line}!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-compositionEnd\"],SVGID .composition{{fill:{line}!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-dependencyStart\"],SVGID .dependency{{fill:{line}!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-dependencyEnd\"],SVGID .dependency{{fill:{line}!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-extensionStart\"],SVGID .extension{{fill:transparent!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-extensionEnd\"],SVGID .extension{{fill:transparent!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-aggregationStart\"],SVGID .aggregation{{fill:transparent!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-aggregationEnd\"],SVGID .aggregation{{fill:transparent!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-lollipopStart\"],SVGID .lollipop{{fill:{nbkg}!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID [id$=\"-lollipopEnd\"],SVGID .lollipop{{fill:{nbkg}!important;stroke:{line}!important;stroke-width:1;}}",
            "SVGID .edgeTerminals{{font-size:11px;line-height:initial;}}",
            "SVGID .classTitleText{{text-anchor:middle;font-size:18px;fill:{text};}}",
        ),
        text = pal.text_color,
        line = pal.line_color,
        nbkg = pal.node_bkg,
        nborder = pal.node_border,
        cbkg = pal.cluster_bkg,
        cborder = pal.cluster_border,
        note_text = note.note_text,
        class_text = class_text(lc.chart.theme),
    );
    format!("<style>{}</style>", css.replace("SVGID", &format!("#{ID}")))
}

/// A cardinality label: (is the source's, text, position).
type Terminal = (bool, String, (f64, f64));

/// mermaid's `classText` theme variable: the colour of class-box and label
/// text.
fn class_text(theme: Theme) -> &'static str {
    match theme {
        Theme::Default => "#131300",
        Theme::Dark => "#e0dfdf",
        Theme::Forest => "#321b67",
        Theme::Neutral => "#111111",
        Theme::Base => "#333",
    }
}

/// The class diagram's [`ScopeDraw`].
struct ClassDraw<'a> {
    lc: &'a LaidOutClass,
    roughness: f64,
    pal: &'a Palette,
}

impl ScopeDraw for ClassDraw<'_> {
    fn cluster(&self, s: &mut String, cluster: &PlacedCluster, dom_id: &str) {
        render_cluster(s, cluster, dom_id, self.roughness, self.pal, false);
    }

    fn edge_path(&self, s: &mut String, edge: &PlacedEdge, nodes: &[PlacedNode]) {
        self.render_edge_path(s, edge, nodes);
    }

    fn edge_labels(&self, s: &mut String, edges: &[&PlacedEdge], nodes: &[PlacedNode]) {
        // mermaid inserts the labels of all edges concurrently (`Promise.all`):
        // every edge's `edgeLabel` group lands first, then — one `await` later
        // each — the edges' first cardinality labels, then their second ones.
        for edge in edges {
            self.render_edge_label(s, edge, nodes);
        }
        let terminals: Vec<Vec<Terminal>> = edges.iter().map(|e| self.terminals(e)).collect();
        let rounds = terminals.iter().map(Vec::len).max().unwrap_or(0);
        for k in 0..rounds {
            for list in &terminals {
                if let Some((start, text, (x, y))) = list.get(k) {
                    render_terminal(s, *start, text, *x, *y);
                }
            }
        }
    }

    fn node(&self, s: &mut String, node: &PlacedNode) {
        match self.lc.kinds.get(&node.id) {
            Some(NodeKind::Class(i)) => self.render_class(s, node, *i),
            Some(NodeKind::Note(i)) => self.render_note(s, node, *i),
            Some(NodeKind::Interface(i)) => self.render_interface(s, node, *i),
            Some(NodeKind::Namespace(_)) => self.render_empty_namespace(s, node),
            None => {}
        }
    }
}

impl ClassDraw<'_> {
    fn edge_kind(&self, edge: &PlacedEdge) -> Option<EdgeKind> {
        self.lc.edge_kinds.get(edge.index).copied()
    }

    /// mermaid's edge id: `id_<from>_<to>_<n>` (n counts relations from 1) or
    /// `edgeNote<n>` for a note's link.
    fn edge_id(&self, edge: &PlacedEdge) -> String {
        match self.edge_kind(edge) {
            Some(EdgeKind::Note(i)) => format!("edgeNote{i}"),
            Some(EdgeKind::Relation(i)) => {
                let r = &self.lc.diagram.relations[i];
                format!("id_{}_{}_{}", r.id1, r.id2, i + 1)
            }
            None => format!("edge{}", edge.index),
        }
    }

    fn arrows(&self, edge: &PlacedEdge) -> (ClassArrow, ClassArrow) {
        match self.edge_kind(edge) {
            Some(EdgeKind::Relation(i)) => {
                let r = &self.lc.diagram.relations[i];
                (r.arrow_start, r.arrow_end)
            }
            _ => (ClassArrow::None, ClassArrow::None),
        }
    }

    /// The edge's clipped route and its path `d`.
    fn path(&self, edge: &PlacedEdge, nodes: &[PlacedNode]) -> (Vec<(f64, f64)>, String) {
        let points = clipped_points(edge, nodes);
        let (start, end) = self.arrows(edge);
        let d = curve_basis(&offset_line(&points, start, end));
        (points, d)
    }

    fn render_edge_path(&self, s: &mut String, edge: &PlacedEdge, nodes: &[PlacedNode]) {
        let (_, d) = self.path(edge, nodes);
        let (start, end) = self.arrows(edge);
        let (pattern, style) = match self.edge_kind(edge) {
            Some(EdgeKind::Note(_)) => ("dotted", "fill: none;;;fill: none"),
            Some(EdgeKind::Relation(i)) if self.lc.diagram.relations[i].dashed => ("dashed", ";;;"),
            _ => ("solid", ";;;"),
        };
        let mut markers = String::new();
        let ty = self.lc.diagram.type_id();
        if let Some(m) = start.marker() {
            let _ = write!(markers, r#" marker-start="url(#{ID}_{ty}-{m}Start)""#);
        }
        if let Some(m) = end.marker() {
            let _ = write!(markers, r#" marker-end="url(#{ID}_{ty}-{m}End)""#);
        }
        let eid = escape(&self.edge_id(edge));
        let _ = write!(
            s,
            concat!(
                r#"<path d="{d}" id="{id}-{eid}" class=" edge-thickness-normal edge-pattern-{pattern} relation" "#,
                r#"style="{style}" data-edge="true" data-et="edge" data-id="{eid}" data-look="classic"{markers}/>"#,
            ),
            d = d,
            id = ID,
            eid = eid,
            pattern = pattern,
            style = style,
            markers = markers,
        );
    }

    fn render_edge_label(&self, s: &mut String, edge: &PlacedEdge, nodes: &[PlacedNode]) {
        let eid = escape(&self.edge_id(edge));
        match &edge.label {
            Some(label) => {
                // mermaid keeps dagre's label point unless its (loose) check
                // that the route's middle point lies on the path fails; then
                // it uses the route's midpoint by length.
                let (points, d) = self.path(edge, nodes);
                let mid = points[points.len() / 2];
                let (lx, ly) = match edge.dagre_label_pos {
                    Some(p) if label_coordinate_in_path(mid, &d) => p,
                    _ => crate::layout::midpoint_by_length(&points),
                };
                let lines = crate::text::wrap_label(label, crate::text::WRAP_WIDTH, 16.0);
                let bg_w = lines
                    .iter()
                    .map(|l| crate::text::line_width(l, 16.0))
                    .fold(0.0_f64, f64::max)
                    + 4.0;
                let bg_h = 23.0 + (lines.len().max(1) as f64 - 1.0) * 17.6;
                let _ = write!(
                    s,
                    r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{eid}" transform="translate(0, {})"><g>"#,
                    round(lx),
                    round(ly),
                    round(-bg_h / 2.0 + 1.0),
                );
                let _ = write!(
                    s,
                    r#"<rect class="background" x="{}" y="-1" width="{}" height="{}"/>"#,
                    round(-bg_w / 2.0),
                    round(bg_w),
                    round(bg_h),
                );
                render_text(s, Some(label), true, "");
                s.push_str("</g></g></g>");
            }
            None => {
                let _ = write!(
                    s,
                    r#"<g class="edgeLabel"><g class="label" data-id="{eid}" transform="translate(0, 0)">"#,
                );
                render_text(s, None, true, "");
                s.push_str("</g></g>");
            }
        }
    }

    /// The cardinality labels of an edge, in insertion order: the source's
    /// (`startLabelRight`) then the target's (`endLabelLeft`). Each is
    /// `(is_start, text, position)`.
    fn terminals(&self, edge: &PlacedEdge) -> Vec<Terminal> {
        let Some(EdgeKind::Relation(i)) = self.edge_kind(edge) else {
            return Vec::new();
        };
        let r = &self.lc.diagram.relations[i];
        let mut out = Vec::new();
        if edge.points.len() < 2 {
            return out;
        }
        if !r.title1.is_empty() && r.title1 != "none" {
            out.push((
                true,
                r.title1.clone(),
                terminal_position(&edge.points, false),
            ));
        }
        if !r.title2.is_empty() && r.title2 != "none" {
            let mut rev = edge.points.clone();
            rev.reverse();
            out.push((false, r.title2.clone(), terminal_position(&rev, true)));
        }
        out
    }

    fn render_class(&self, s: &mut String, node: &PlacedNode, i: usize) {
        let c = &self.lc.diagram.classes[i];
        let b = &self.lc.boxes[i];
        let styles = c.styles.join(";");
        let mut classes = String::from("default");
        for cc in &c.css_classes {
            classes.push(' ');
            classes.push_str(cc);
        }
        let hand = self.roughness > 0.0;
        // A linked class is wrapped in `<a>`, which then takes the node's
        // `data-look` and position.
        let look = if hand { "handDrawn" } else { "classic" };
        let place = format!(
            r#" data-look="{look}" transform="translate({}, {})""#,
            round(node.cx),
            round(node.cy)
        );
        if let Some(link) = &c.link {
            let _ = write!(
                s,
                r#"<a xlink:href="{}" target="{}"{place}>"#,
                escape(link),
                escape(c.link_target.as_deref().unwrap_or("_blank")),
            );
        }
        let title = c
            .tooltip
            .as_ref()
            .map(|t| format!(r#" title="{}""#, escape(t)))
            .unwrap_or_default();
        let _ = write!(
            s,
            r#"<g class="{} {} " id="{ID}-classId-{}-{}"{}{}>"#,
            if hand { "rough-node" } else { "node" },
            escape(&classes),
            escape(&c.id),
            c.dom_counter,
            title,
            if c.link.is_some() { "" } else { &place },
        );
        // The rough.js box: fill path + outline.
        let (fill, stroke, sw, dash) = hand_drawn_colors(&styles, self.pal);
        let mut o = rough_options(self.roughness, self.pal);
        o.fill = Some(fill.clone());
        o.stroke = stroke.clone();
        let (x, y, w, h) = b.rect;
        let gen = roughr::Generator::new();
        let rect = gen.rectangle(x, y, w, h, &o);
        let st = format!(r#" style="{}""#, escape(&styles));
        s.push_str(r#"<g class="basic label-container outer-path">"#);
        emit_drawable(s, &rect, false, &st, Some(&fill), &stroke, &sw, &dash);
        s.push_str("</g>");

        let color = text_fill(&styles);
        let names = [
            "annotation-group",
            "label-group",
            "members-group",
            "methods-group",
        ];
        let rows: [Vec<&ClassRow>; 4] = [
            b.annotation.iter().collect(),
            b.label.iter().collect(),
            b.members.iter().collect(),
            b.methods.iter().collect(),
        ];
        for (k, name) in names.iter().enumerate() {
            let (gx, gy) = b.groups[k];
            let _ = write!(
                s,
                r#"<g class="{name} text" transform="translate({}, {})">"#,
                round(gx),
                round(gy)
            );
            for row in &rows[k] {
                render_row(s, row, k == 1, color.as_deref());
            }
            s.push_str("</g>");
        }
        for dy in &b.dividers {
            let line = gen.line(x, *dy, x + w, dy + 0.001, &o);
            let _ = write!(s, r#"<g class="divider" style="{}">"#, escape(&styles));
            emit_drawable(s, &line, false, &st, None, &stroke, &sw, &dash);
            s.push_str("</g>");
        }
        s.push_str("</g>");
        if c.link.is_some() {
            s.push_str("</a>");
        }
    }

    fn render_note(&self, s: &mut String, node: &PlacedNode, i: usize) {
        let note = &self.lc.diagram.notes[i];
        let np = self.lc.chart.theme.seq_palette();
        let _ = write!(
            s,
            r#"<g class="node undefined " id="{ID}-{}" data-look="classic" transform="translate({}, {})">"#,
            escape(&note.id),
            round(node.cx),
            round(node.cy),
        );
        let (_, tw, th) = note_lines(&note.text);
        let (w, h) = (tw + NOTE_PADDING * 2.0, th + NOTE_PADDING * 2.0);
        let mut o = rough_options(self.roughness, self.pal);
        o.fill = Some(np.note_bkg.to_string());
        o.stroke = np.note_border.to_string();
        let rect = roughr::Generator::new().rectangle(-w / 2.0, -h / 2.0, w, h, &o);
        let node_style = format!(
            "fill:{} !important;stroke:{} !important",
            np.note_bkg, np.note_border
        );
        let st = format!(r#" style="{}""#, escape(&node_style));
        s.push_str(r#"<g class="basic label-container outer-path">"#);
        emit_drawable(
            s,
            &rect,
            false,
            &st,
            Some(np.note_bkg),
            np.note_border,
            "1.3",
            "0 0",
        );
        s.push_str("</g>");
        let label_style = "text-align:left !important;white-space:nowrap !important";
        let _ = write!(
            s,
            r#"<g class="label noteLabel" style="{label_style}" transform="translate({}, {})"><g>"#,
            round(-tw / 2.0),
            round(-th / 2.0 - 1.0),
        );
        render_text(s, Some(&note.text), false, label_style);
        s.push_str("</g></g></g>");
    }

    /// A namespace with nothing in it: a plain labelled `rect` node.
    fn render_empty_namespace(&self, s: &mut String, node: &PlacedNode) {
        let _ = write!(
            s,
            r#"<g class="node undefined " id="{ID}-{}" data-look="classic" transform="translate({}, {})">"#,
            escape(&node.id),
            round(node.cx),
            round(node.cy),
        );
        let (w, h) = (node.width, node.height);
        let _ = write!(
            s,
            r#"<rect class="basic label-container" style="" x="{}" y="{}" width="{}" height="{}"/>"#,
            round(-w / 2.0),
            round(-h / 2.0),
            round(w),
            round(h),
        );
        let _ = write!(
            s,
            r#"<g class="label" style="" transform="translate(0, {})"><g>"#,
            round(-TEXT_HEIGHT / 2.0)
        );
        let label = match self.lc.kinds.get(&node.id) {
            Some(NodeKind::Namespace(i)) => {
                let ns = &self.lc.diagram.namespaces[*i];
                if self.lc.diagram.hierarchical_namespaces {
                    ns.label.clone()
                } else {
                    ns.id.clone()
                }
            }
            _ => node.id.clone(),
        };
        render_text(s, Some(&label), false, "");
        s.push_str("</g></g></g>");
    }

    fn render_interface(&self, s: &mut String, node: &PlacedNode, i: usize) {
        let it = &self.lc.diagram.interfaces[i];
        let _ = write!(
            s,
            r#"<g class="node undefined " id="{ID}-{}" data-look="classic" transform="translate({}, {})">"#,
            escape(&it.id),
            round(node.cx),
            round(node.cy),
        );
        let (w, h) = (node.width, node.height);
        let _ = write!(
            s,
            r#"<rect class="basic label-container" style="opacity:0; !important" x="{}" y="{}" width="{}" height="{}"/>"#,
            round(-w / 2.0),
            round(-h / 2.0),
            round(w),
            round(h),
        );
        let _ = write!(
            s,
            r#"<g class="label" style="" transform="translate(0, {})"><g>"#,
            round(-TEXT_HEIGHT / 2.0)
        );
        render_text(s, Some(&it.label), false, "");
        s.push_str("</g></g></g>");
    }
}

/// The `fill:` colour class rows get when the class style sets `color:`.
fn text_fill(styles: &str) -> Option<String> {
    styles.split(';').find_map(|d| {
        let (k, v) = d.split_once(':')?;
        (k.trim() == "color").then(|| format!("fill:{}", v.trim()))
    })
}

/// One `addText` row of a class box: `g.label` > `g` > `text` with one outer
/// `tspan` holding a `tspan` per word. Title rows (`bold`) blank the
/// `font-weight` attributes, as mermaid does for `font-weight: bolder` text.
fn render_row(s: &mut String, row: &ClassRow, bold: bool, color: Option<&str>) {
    let _ = write!(
        s,
        r#"<g class="label" style="{}" transform="translate(0,{})"><g><text y="-10.1" style="">"#,
        escape(&row.style),
        round(row.y),
    );
    let weight_outer = if bold { r#" font-weight="""# } else { "" };
    let weight_inner = if bold { "" } else { "normal" };
    let tstyle = color
        .map(|c| format!(r#" style="{}""#, escape(c)))
        .unwrap_or_default();
    let _ = write!(
        s,
        r#"<tspan class="text-outer-tspan row" x="0" y="-0.1em" dy="1.1em"{weight_outer}{tstyle}>"#,
    );
    for (j, word) in row.text.split(' ').enumerate() {
        let text = if j == 0 {
            word.to_string()
        } else {
            format!(" {word}")
        };
        let _ = write!(
            s,
            r#"<tspan font-style="normal" class="text-inner-tspan" font-weight="{weight_inner}"{tstyle}>{}</tspan>"#,
            escape(&text),
        );
    }
    s.push_str("</tspan></text></g></g>");
}

/// A cardinality label (`g.edgeTerminals`). mermaid nests the source label's
/// text inside `g.inner`, but leaves the target label's `g.inner` empty and
/// puts the text beside it.
fn render_terminal(s: &mut String, start: bool, text: &str, x: f64, y: f64) {
    let _ = write!(
        s,
        r#"<g class="edgeTerminals" transform="translate({}, {})">"#,
        round(x),
        round(y)
    );
    if start {
        s.push_str(r#"<g class="inner" transform="translate(0, -7.5)"><g>"#);
        render_text(s, Some(text), true, "");
        s.push_str("</g></g>");
    } else {
        s.push_str(r#"<g class="inner" transform="translate(0, -7.5)"/><g>"#);
        render_text(s, Some(text), true, "");
        s.push_str("</g>");
    }
    s.push_str("</g>");
}

/// mermaid `isLabelCoordinateInPath`: whether the rounded x or y of `p`
/// appears anywhere in `d` once its decimals are rounded away.
pub(crate) fn label_coordinate_in_path(p: (f64, f64), d: &str) -> bool {
    let mut sanitized = String::with_capacity(d.len());
    let mut rest = d;
    while !rest.is_empty() {
        let start = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        sanitized.push_str(&rest[..start]);
        rest = &rest[start..];
        let int_end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let after = &rest[int_end..];
        let frac_len = after
            .strip_prefix('.')
            .map(|f| f.find(|c: char| !c.is_ascii_digit()).unwrap_or(f.len()))
            .unwrap_or(0);
        if frac_len > 0 {
            let num: f64 = rest[..int_end + 1 + frac_len].parse().unwrap_or(0.0);
            let _ = write!(sanitized, "{}", js_round(num));
            rest = &rest[int_end + 1 + frac_len..];
        } else {
            sanitized.push_str(&rest[..int_end]);
            rest = &rest[int_end..];
        }
    }
    let x = js_round(p.0).to_string();
    let y = js_round(p.1).to_string();
    sanitized.contains(&x) || sanitized.contains(&y)
}

/// JavaScript `Math.round` (halves round up).
fn js_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

/// mermaid `calcTerminalLabelPosition` for `start_right` (`points` in path
/// order) or, with `end`, `end_left` (`points` reversed). Every class edge has
/// an arrow type string (even `"none"`), so the marker size is always 10.
fn terminal_position(points: &[(f64, f64)], end: bool) -> (f64, f64) {
    let marker = 10.0;
    let center = calculate_point(points, 25.0 + marker);
    let d = 10.0 + marker * 0.5;
    let p0 = points[0];
    let angle = (p0.1 - center.1).atan2(p0.0 - center.0);
    let mx = (p0.0 + center.0) / 2.0;
    let my = (p0.1 + center.1) / 2.0;
    if end {
        (angle.sin() * d + mx - 5.0, -angle.cos() * d + my - 5.0)
    } else {
        (angle.sin() * d + mx, -angle.cos() * d + my)
    }
}

/// mermaid `calculatePoint`: the point `dist` along the polyline.
fn calculate_point(points: &[(f64, f64)], dist: f64) -> (f64, f64) {
    let r5 = |v: f64| (v * 1e5).round() / 1e5;
    let mut remaining = dist;
    let mut prev: Option<(f64, f64)> = None;
    for &p in points {
        if let Some(q) = prev {
            let len = ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            if len == 0.0 {
                return q;
            }
            if len < remaining {
                remaining -= len;
            } else {
                let t = remaining / len;
                if t <= 0.0 {
                    return q;
                }
                if t >= 1.0 {
                    return p;
                }
                return (r5((1.0 - t) * q.0 + t * p.0), r5((1.0 - t) * q.1 + t * p.1));
            }
        }
        prev = Some(p);
    }
    *points.last().unwrap_or(&(0.0, 0.0))
}

/// The edge's route with its ends moved onto the endpoint boxes (mermaid's
/// `intersect.rect`, as every class-diagram shape uses).
fn clipped_points(edge: &PlacedEdge, nodes: &[PlacedNode]) -> Vec<(f64, f64)> {
    let pts = &edge.points;
    if pts.len() < 3 || edge.from_cluster || edge.to_cluster {
        return pts.clone();
    }
    let inner = &pts[1..pts.len() - 1];
    let mut out = Vec::with_capacity(inner.len() + 2);
    out.push(intersect_rect(&nodes[edge.from], inner[0]));
    out.extend_from_slice(inner);
    out.push(intersect_rect(&nodes[edge.to], inner[inner.len() - 1]));
    out
}

/// mermaid `intersect.rect`: where the ray from the node centre toward `p`
/// leaves the node's box.
fn intersect_rect(n: &PlacedNode, p: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (p.0 - n.cx, p.1 - n.cy);
    let (mut w, mut h) = (n.width / 2.0, n.height / 2.0);
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { h * dx / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { w * dy / dx };
    }
    (n.cx + sx, n.cy + sy)
}

/// mermaid's `markerOffsets`: how far a path is pulled back under a marker.
fn marker_offset(a: ClassArrow) -> Option<f64> {
    match a {
        ClassArrow::None => None,
        ClassArrow::Aggregation | ClassArrow::Extension | ClassArrow::Composition => Some(17.25),
        ClassArrow::Dependency => Some(6.0),
        ClassArrow::Lollipop => Some(13.5),
    }
}

/// Port of mermaid's `getLineFunctionsWithOffset`: the x/y accessors d3's line
/// generator calls for each point, shortening the ends under markers.
fn offset_line(data: &[(f64, f64)], start: ClassArrow, end: ClassArrow) -> Vec<(f64, f64)> {
    let n = data.len();
    if n < 2 {
        return data.to_vec();
    }
    let so = marker_offset(start);
    let eo = marker_offset(end);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_start_is_pulled_back() {
        // A vertical edge leaving downward with an extension marker at its
        // start: the first point moves 17.25px along the edge.
        let pts = offset_line(
            &[(95.359, 124.0), (95.359, 160.5), (95.359, 197.0)],
            ClassArrow::Extension,
            ClassArrow::None,
        );
        assert!((pts[0].1 - 141.25).abs() < 1e-9, "{pts:?}");
        assert!((pts[2].1 - 197.0).abs() < 1e-9);
    }
}
