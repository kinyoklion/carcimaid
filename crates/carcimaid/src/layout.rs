//! Geometry assignment. Consumes an [`ir::Diagram`] and produces a laid-out
//! diagram with concrete coordinates ready for rendering.
//!
//! Flowchart layout delegates to the [`dagre`] crate — a Rust port of the same
//! dagre algorithm mermaid uses — driven with mermaid's parameters (nodesep /
//! ranksep 50, margin 8, network-simplex ranking). With our DejaVu-based node
//! sizes as input, this reproduces mermaid's node coordinates, edge waypoints,
//! and overall dimensions. See `ATTRIBUTION.md` for the dagre/font references.

use std::collections::HashMap;

use crate::ir::{ArrowType, Diagram, Direction, Edge, Flowchart, LayoutEngine};
use crate::ir::{Look, Node, NodeShape};
use crate::text::Font;
use crate::theme::ThemeVariables;
use crate::Result;

use dagre::graph::{Graph, GraphOptions};
use dagre::layout::layout as dagre_layout;
use dagre::layout::types::{EdgeLabel, LayoutOptions, NodeLabel, RankDir};

pub mod architecture;
pub(crate) mod asset;
pub mod block;
pub mod c4;
pub mod class;
pub mod cose;
pub mod elk;
pub mod er;
pub mod eventmodeling;
pub mod fcose;
pub mod gantt;
pub mod git;
pub(crate) mod graphlib;
pub mod ishikawa;
pub mod journey;
pub mod kanban;
pub mod mindmap;
pub mod packet;
pub mod pie;
pub mod quadrant;
pub mod radar;
pub mod requirement;
pub mod sankey;
pub mod sequence;
pub mod skpath;
pub mod state;
pub mod timeline;
pub mod treemap;
pub mod treeview;
pub mod venn;
mod vennjs;
pub mod wardley;
pub mod xychart;
pub mod zenuml;

/// A laid-out diagram: geometry plus enough of the model to render.
#[derive(Debug, Clone, PartialEq)]
pub enum LaidOut {
    Flowchart(LaidOutFlowchart),
    Sequence(sequence::LaidOutSequence),
    Class(Box<class::LaidOutClass>),
    State(Box<state::LaidOutState>),
    Git(Box<git::LaidOutGit>),
    Er(Box<er::LaidOutEr>),
    XyChart(Box<xychart::LaidOutXyChart>),
    Gantt(Box<gantt::LaidOutGantt>),
    Block(Box<block::LaidOutBlock>),
    Requirement(Box<requirement::LaidOutRequirement>),
    Treemap(Box<treemap::LaidOutTreemap>),
    Mindmap(Box<mindmap::LaidOutMindmap>),
    Architecture(Box<architecture::LaidOutArchitecture>),
    Timeline(Box<timeline::LaidOutTimeline>),
    Quadrant(Box<quadrant::LaidOutQuadrant>),
    Radar(Box<radar::LaidOutRadar>),
    Pie(Box<pie::LaidOutPie>),
    Kanban(Box<kanban::LaidOutKanban>),
    Sankey(Box<sankey::LaidOutSankey>),
    Journey(Box<journey::LaidOutJourney>),
    C4(Box<c4::LaidOutC4>),
    Packet(Box<packet::LaidOutPacket>),
    Venn(Box<venn::LaidOutVenn>),
    Ishikawa(Box<ishikawa::LaidOutIshikawa>),
    TreeView(Box<treeview::LaidOutTreeView>),
    Wardley(Box<wardley::LaidOutWardley>),
    EventModel(Box<eventmodeling::LaidOutEventModel>),
    Zenuml(Box<zenuml::LaidOutZenuml>),
}

/// A flowchart with concrete geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutFlowchart {
    pub direction: Direction,
    /// Top-left of the content bounding box (viewBox origin before any title).
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: f64,
    pub height: f64,
    pub nodes: Vec<PlacedNode>,
    pub edges: Vec<PlacedEdge>,
    pub clusters: Vec<PlacedCluster>,
    /// Visual look (propagated from [`crate::ir::Flowchart::look`]); selects the
    /// rough.js roughness the renderer uses for node shapes.
    pub look: crate::ir::Look,
    /// The theme's variables with the diagram's `themeVariables` applied.
    pub theme_vars: ThemeVariables,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// Absolute render offset of each subgraph's scope (indexed by subgraph).
    /// Separately-laid-out subgraphs render inside a translated `g.root`; node
    /// coordinates are absolute, so the renderer subtracts this to get the
    /// group-relative coordinates mermaid emits. `(0,0)` for inline subgraphs.
    pub scope_offsets: Vec<(f64, f64)>,
    /// Where each node, and each extracted subgraph (by its
    /// [`class::namespace_key`]), comes in its scope's `nodes` group. Empty if
    /// the subgraphs come first and the nodes are already in order.
    pub member_rank: HashMap<String, usize>,
    /// The engine that produced this layout; ELK layouts render with mermaid's
    /// ELK DOM (flat `subgraphs`/`nodes`/`edges` groups, rounded edges).
    pub engine: LayoutEngine,
}

/// A subgraph cluster with concrete geometry (its bounding box).
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedCluster {
    pub id: String,
    pub title: String,
    /// Whether the title is a markdown string.
    pub markdown: bool,
    /// The width the title wraps at (see [`title_label`]).
    pub title_wrap: f64,
    /// The font the title is drawn in.
    pub font: Font,
    /// Center of the cluster box.
    pub cx: f64,
    pub cy: f64,
    pub width: f64,
    pub height: f64,
    /// Index of this subgraph (for scope recursion in the renderer).
    pub sg_index: usize,
    /// Whether this subgraph is laid out separately (transposed direction). Such
    /// clusters render as a nested `g.root` under their parent scope's nodes.
    pub extracted: bool,
    /// The enclosing extracted subgraph (render scope), or `None` for the root.
    pub home: Option<usize>,
    /// mermaid render order: reverse of definition order among siblings, parents
    /// before children (a children-reversed DFS of the subgraph tree).
    pub order: usize,
    /// Inline `style` for the cluster rect (resolved from `style`/`class`).
    pub shape_style: String,
    /// Class names applied (added to the cluster group's `class` attribute).
    pub classes: Vec<String>,
}

/// A node with a center position and a box size.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedNode {
    pub id: String,
    pub label: String,
    /// Whether the label is a markdown string.
    pub markdown: bool,
    /// The font the label is drawn in.
    pub font: Font,
    pub shape: NodeShape,
    /// Whether it is drawn in the `neo` look, which pads most shapes its own
    /// way.
    pub neo: bool,
    /// Center of the node box.
    pub cx: f64,
    pub cy: f64,
    pub width: f64,
    pub height: f64,
    /// What the node measures as drawn by hand (`None` in the classic look).
    pub sketch: Option<Sketch>,
    /// The enclosing extracted subgraph (render scope), or `None` for the root.
    pub home: Option<usize>,
    /// The node's own `style` declarations as written, joined with commas.
    pub style_text: String,
    /// Inline `style` for the node shape (resolved from `style`/`class`).
    pub shape_style: String,
    /// Inline `style` for the node label text (color/font).
    pub label_style: String,
    /// Class names applied (added to the node group's `class` attribute).
    pub classes: Vec<String>,
    /// Link and tooltip from `click` statements.
    pub click: crate::ir::NodeClick,
    /// The icon or image drawn instead of the shape.
    pub asset: Option<Box<crate::ir::Asset>>,
}

impl PlacedCluster {
    /// The title, wrapped as it is drawn.
    pub(crate) fn title_label(&self) -> er::Label {
        crate::label::label(&self.title, self.markdown, self.title_wrap, self.font)
    }
}

impl PlacedNode {
    /// The size the node was laid out at.
    pub(crate) fn layout_size(&self) -> (f64, f64) {
        self.sketch.map_or((self.width, self.height), |s| s.size)
    }
}

/// The measurements of a node in the hand-drawn look, whose sketched lines
/// overshoot the shape. mermaid lays the diagram out with these.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sketch {
    /// Width and height of the drawn shape.
    pub size: (f64, f64),
    /// Left, top, right and bottom of the drawn shape, from the node's centre.
    pub bounds: (f64, f64, f64, f64),
}

/// An edge routed as a polyline through `points` (dagre's waypoints, from the
/// source border through any bend points to the target border).
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedEdge {
    pub from: usize,
    pub to: usize,
    /// The edge's id: its own, [`Flowchart::default_edge_id`], or that of a
    /// self-loop's part.
    pub id: String,
    /// When an endpoint names a subgraph (`X --> Y`), the edge attaches to that
    /// cluster rather than a node; `from`/`to` are then meaningless. dagre has
    /// already clipped the route to the (rectangular) cluster border.
    pub from_cluster: bool,
    pub to_cluster: bool,
    pub label: Option<String>,
    /// Whether the label is a markdown string.
    pub markdown: bool,
    pub points: Vec<(f64, f64)>,
    /// What is left of the route of an edge to or from a subgraph that is not
    /// laid out separately: dagre routes it to a node inside, and it is then
    /// cut where it meets the subgraph's box.
    pub cut: Option<Vec<(f64, f64)>>,
    /// Arrowhead type at the `from`/`to` ends.
    pub arrow_start: crate::ir::ArrowType,
    pub arrow_end: crate::ir::ArrowType,
    /// The edge's line style (solid/dotted/thick), which selects its
    /// `edge-thickness-*`/`edge-pattern-*` classes.
    pub edge_style: crate::ir::EdgeStyle,
    /// Dagre-computed label position (center), if the edge has a label.
    pub label_pos: Option<(f64, f64)>,
    /// Where dagre put the edge's label node (its centre), labelled or not.
    pub dagre_label_pos: Option<(f64, f64)>,
    /// Inline `style` for the edge path (resolved from `linkStyle`), or empty.
    pub style: String,
    /// Edge stroke colour (from `linkStyle`), which selects colour-matched
    /// markers. `None` for the default ones. It is as written, since mermaid
    /// names the markers after it, spaces included.
    pub stroke: Option<String>,
    /// Inline `style` for the edge label (color/font), or empty.
    pub label_style: String,
    pub curve: crate::ir::Curve,
    pub animation: Option<crate::ir::EdgeAnimation>,
    /// The enclosing extracted subgraph (render scope), or `None` for the root.
    pub home: Option<usize>,
    /// Index of the source edge in the input graph's edge list.
    pub index: usize,
}

// --- mermaid layout parameters (its flowchart defaults). ---
const NODE_SEP: f64 = 50.0;
const RANK_SEP: f64 = 50.0;
const EDGE_SEP: f64 = 20.0;
const MARGIN: f64 = 8.0;
/// mermaid's subgraph `padding`, used to widen a cluster to fit its title.
const CLUSTER_PADDING: f64 = 8.0;

/// Lay out a diagram.
pub fn layout(diagram: &Diagram) -> Result<LaidOut> {
    match diagram {
        Diagram::Flowchart(f) => Ok(LaidOut::Flowchart(match f.layout {
            LayoutEngine::Dagre => layout_flowchart(f),
            // Without the `elk` feature (the port of ELK), the default layout.
            #[cfg(feature = "elk")]
            LayoutEngine::Elk if !f.nodes.is_empty() => elk::layout_flowchart(f),
            LayoutEngine::Elk => layout_flowchart(f),
        })),
        Diagram::Sequence(s) => Ok(LaidOut::Sequence(sequence::layout(s))),
        Diagram::Class(c) => Ok(LaidOut::Class(Box::new(class::layout(c)))),
        Diagram::State(d) => Ok(LaidOut::State(Box::new(state::layout(d)))),
        Diagram::Git(g) => Ok(LaidOut::Git(Box::new(git::layout(g)))),
        Diagram::Er(e) => Ok(LaidOut::Er(Box::new(er::layout(e)))),
        Diagram::XyChart(x) => Ok(LaidOut::XyChart(Box::new(xychart::layout(x)))),
        Diagram::Gantt(g) => Ok(LaidOut::Gantt(Box::new(gantt::layout(g)?))),
        Diagram::Block(b) => Ok(LaidOut::Block(Box::new(block::layout(b)?))),
        Diagram::Requirement(r) => Ok(LaidOut::Requirement(Box::new(requirement::layout(r)))),
        Diagram::Treemap(t) => Ok(LaidOut::Treemap(Box::new(treemap::layout(t)?))),
        Diagram::Mindmap(m) => Ok(LaidOut::Mindmap(Box::new(mindmap::layout(m)))),
        Diagram::Architecture(a) => Ok(LaidOut::Architecture(Box::new(architecture::layout(a)))),
        Diagram::Timeline(t) => Ok(LaidOut::Timeline(Box::new(timeline::layout(t)))),
        Diagram::Quadrant(q) => Ok(LaidOut::Quadrant(Box::new(quadrant::layout(q)))),
        Diagram::Radar(r) => Ok(LaidOut::Radar(Box::new(radar::layout(r)))),
        Diagram::Pie(p) => Ok(LaidOut::Pie(Box::new(pie::layout(p)))),
        Diagram::Kanban(k) => Ok(LaidOut::Kanban(Box::new(kanban::layout(k)))),
        Diagram::Sankey(d) => Ok(LaidOut::Sankey(Box::new(sankey::layout(d)?))),
        Diagram::Journey(j) => Ok(LaidOut::Journey(Box::new(journey::layout(j)))),
        Diagram::C4(c) => Ok(LaidOut::C4(Box::new(c4::layout(c)?))),
        Diagram::Packet(p) => Ok(LaidOut::Packet(Box::new(packet::layout(p)))),
        Diagram::Venn(v) => Ok(LaidOut::Venn(Box::new(venn::layout(v)?))),
        Diagram::Ishikawa(i) => Ok(LaidOut::Ishikawa(Box::new(ishikawa::layout(i)))),
        Diagram::TreeView(t) => Ok(LaidOut::TreeView(Box::new(treeview::layout(t)))),
        Diagram::Wardley(w) => Ok(LaidOut::Wardley(Box::new(wardley::layout(w)))),
        Diagram::EventModel(e) => Ok(LaidOut::EventModel(Box::new(eventmodeling::layout(e)))),
        Diagram::Zenuml(z) => Ok(LaidOut::Zenuml(Box::new(zenuml::layout(z)))),
    }
}

/// Node box size from the label's measured text width plus shape-dependent
/// padding, derived empirically from mermaid's output (plain rect +60, rounded
/// +30). Other shapes are approximated pending dedicated shape sizing.
fn node_size(
    label: &er::Label,
    shape: NodeShape,
    dir: Direction,
    font: Font,
    look: Look,
) -> (f64, f64) {
    // The widest line drives node width and the line count drives its height
    // (19px for one line of the default font, and 1.1em = 17.6px for each more).
    let text_w = label.width;
    // The label's height comes from `getBBox`, in single precision. Too small to
    // see, but a hachure's scan lines round it either way.
    let text_h = f64::from(label.height_or(font.block_height(1)) as f32);
    if look == Look::Neo {
        if let Some(size) = neo_node_size(text_w, text_h, shape) {
            return size;
        }
    }
    // Single-line box heights 49 (bbox.height + 2 * padding) and 34 for polygon
    // shapes (bbox.height + padding), with the default font.
    let node_h = text_h + 30.0;
    let poly_h = text_h + 15.0;

    match shape {
        // DataStore is a plain rectangle (dashed sides at render time), so it is
        // sized exactly like one.
        NodeShape::Rectangle | NodeShape::DataStore => (text_w + 60.0, node_h),
        NodeShape::RoundedRectangle => (text_w + 30.0, node_h),
        // Rhombus (mermaid `question`): a square diamond of side s = w + h.
        // Empirically the additive offset over our measured text width is 49 for
        // a single line; extra lines grow it. The box is s × s.
        NodeShape::Rhombus => {
            let s = text_w + node_h;
            (s, s)
        }
        // Circle: 2r = text width + padding(15); box is 2r × 2r. (Only the
        // text's width counts, however many lines it has.)
        NodeShape::Circle => {
            let s = text_w + 15.0;
            (s, s)
        }
        // Polygon shapes: box height 34 (bbox.height + padding) for a single
        // line; widths calibrated per shape (bbox.width + shape padding). See
        // render::render_shape for the matching point geometry.
        NodeShape::Hexagon => {
            let h = poly_h;
            (text_w + h / 2.0 + 15.0, h) // w = bbox.w + 2*(h/4) + pad
        }
        NodeShape::Subroutine => {
            let h = poly_h;
            (text_w + 16.0 + 15.0, h) // + 2*FRAME_WIDTH(8) + pad
        }
        // Slanted shapes overflow their label box by h/2 on each side, so the
        // dagre box (and viewBox/centering) must include that: width = label
        // width + pad + h. The renderer recovers the inner width as width - h.
        NodeShape::Parallelogram | NodeShape::LeanLeft => {
            let h = poly_h;
            (text_w + 15.0 + h, h)
        }
        // Trapezoid (mermaid `trapezoid`): pad 15, h = bbox.h + 15 = 34; the
        // slant adds h/2 each side so dagre width = (bbox + 15) + h.
        NodeShape::Trapezoid => {
            let h = poly_h;
            (text_w + 15.0 + h, h)
        }
        // Inverted trapezoid (mermaid `inv_trapezoid`): pad 30 (labelPaddingX*2),
        // h = bbox.h + 30 = 49; dagre width = (bbox + 30) + h.
        NodeShape::InvTrapezoid => {
            let h = node_h;
            (text_w + 30.0 + h, h)
        }
        // Odd/flag shape: rectangle body plus a left notch ~h/2 deep. Approximated
        // as a rect; height matches the polygon family (34 for one line).
        // Odd/flag (mermaid `rect_left_inv_arrow`): rect (bbox + pad 15) with a
        // left notch of depth h/4; dagre width = (bbox + 15) + h/4. The renderer
        // recovers the inner width as width - h/4.
        NodeShape::Odd => {
            let h = poly_h;
            (text_w + 15.0 + h / 4.0, h)
        }
        // Small start circle: fixed r=7, no label. Box 14×14.
        NodeShape::SmallCircle => (14.0, 14.0),
        // Double circle: outer radius = text_w/2 + padding(15); box = diameter.
        NodeShape::DoubleCircle => {
            let d = text_w + 30.0;
            (d, d)
        }
        // Divided rectangle: width = text_w + padding(15); the box height is the
        // label box (bbox.h + padding) grown by 20% for the divider strip.
        NodeShape::DividedRect => (text_w + 15.0, 1.2 * poly_h),
        // Lined/shaded process: rect + a left frame bar. width = text_w + 2·pad +
        // 2·FRAME_WIDTH(8); height = bbox.h + 2·pad.
        NodeShape::LinedProcess => (text_w + 46.0, node_h),
        // Window pane / stacked rect: width/height = bbox + 2·pad + rectOffset(10).
        NodeShape::WindowPane | NodeShape::StackedRect => (text_w + 40.0, text_h + 40.0),
        // Notched rectangle (card): width = bbox + pad(15) + NOTCH_SIZE(12);
        // height = bbox.h + pad. Exact `<polygon>`.
        NodeShape::NotchedRect => (text_w + 27.0, poly_h),
        // Notched pentagon: width/height = bbox + 2·pad(15).
        NodeShape::NotchedPentagon => (text_w + 30.0, node_h),
        // Triangle / flipped triangle: mermaid w = bbox + pad(15); h = w + bbox.h.
        // The drawn triangle base (tw) equals h, so the visual box is h×h.
        NodeShape::Triangle | NodeShape::FlippedTriangle => {
            let h = text_w + poly_h;
            (h, h)
        }
        // Sloped rectangle: width = bbox + 2·pad; the drawn height spans 1.5·h.
        NodeShape::SlopedRect => (text_w + 30.0, 1.5 * node_h),
        // Curved trapezoid (display): width = (bbox + 2·pad)·1.25; height = bbox + 2·pad.
        NodeShape::CurvedTrapezoid => ((text_w + 30.0) * 1.25, node_h),
        // Fixed-size markers (no label): junction r=7, stop 14, crossed r=30.
        NodeShape::FilledCircle | NodeShape::FramedCircle => (14.0, 14.0),
        NodeShape::CrossedCircle => (60.0, 60.0),
        // Delay: rect + rounded right end. w/h = bbox + 2·pad.
        NodeShape::Delay => (text_w + 30.0, node_h),
        // Document family: the wavy bottom adds 25% height. lin/tag overflow the
        // body by 5% each side.
        NodeShape::Document => (text_w + 30.0, node_h * 1.25),
        NodeShape::LinedDocument | NodeShape::TaggedDocument => {
            ((text_w + 30.0) * 1.1, node_h * 1.25)
        }
        // Stacked documents: extra width/height for the offset stack.
        NodeShape::Documents => (text_w + 50.0, (node_h + 15.0) * 19.0 / 16.0 + 20.0),
        // Tagged rect: bbox + 2·pad + tag fold (TAG_RATIO·h).
        NodeShape::TaggedRect => (text_w + 30.0 + 0.2 * node_h, node_h),
        // Bow-tie rect: bbox + 2·pad + arc sagitta; height = bbox + pad.
        NodeShape::BowTieRect => (text_w + 30.0 + cylinder_ry(poly_h), poly_h),
        // Wave rectangle (flag): wavy top+bottom grows height 1.5×.
        NodeShape::WaveRect => (text_w + 30.0, poly_h * 1.5),
        // Text block: borderless rect, bbox + pad.
        NodeShape::TextBlock => (text_w + 15.0, poly_h),
        // Horizontal cylinder (mermaid `tiltedCylinder`): labelPadding = pad/2 =
        // 7.5. h = bbox.h + 7.5; the end caps (radius rx = ry/(2.5 + h/50) with
        // ry = h/2, i.e. cylinder_ry(h)) add rx to the body plus another rx of
        // overhang, so dagre width = (bbox + 7.5 + rx) + rx = bbox + 7.5 + 3·rx.
        NodeShape::HorizontalCylinder => {
            let h = text_h + 7.5;
            let rx = cylinder_ry(h);
            (text_w + 7.5 + 3.0 * rx, h)
        }
        // Lined (disk) cylinder (mermaid `linedCylinder`): w = bbox + 2·pad(30);
        // ry = cylinder_ry(w); h = bbox.h + 2·pad(30) + 3·ry (top + bottom caps).
        NodeShape::LinedCylinder => {
            let w = text_w + 30.0;
            let ry = cylinder_ry(w);
            (w, text_h + 30.0 + 3.0 * ry)
        }
        // Fork/join bar: a fixed rectangle whose orientation follows the graph
        // direction (mermaid `forkJoin`): 10×70 in LR, 70×10 otherwise.
        NodeShape::Fork => {
            if matches!(dir, Direction::LeftRight) {
                (10.0, 70.0)
            } else {
                (70.0, 10.0)
            }
        }
        NodeShape::LoopPoint => (0.1, 0.1),
        NodeShape::Hourglass => (30.0, 30.0),
        NodeShape::LightningBolt => (35.0, 70.0),
        // Bang (mermaid `bang`): explosion. w = bbox + 10·halfPadding(75),
        // h = bbox.h + 8·halfPadding(60); the drawn arcs overshoot the box by
        // 0.15 each side, so the rendered extent (= dagre size) is 1.25× both.
        NodeShape::Bang => {
            let ew = (text_w + 75.0).max(text_w + 20.0);
            let eh = (text_h + 60.0).max(text_h + 20.0);
            (1.25 * ew, 1.25 * eh)
        }
        // Cloud (mermaid `cloud`): w = bbox + pad(15), h = bbox.h + pad(15). The
        // rounded lobes bulge out non-linearly; a linear fit of the rendered
        // extent (valid for single-line labels) reproduces mermaid's box.
        NodeShape::Cloud => {
            let w = text_w + 15.0;
            (0.747 * w + 43.33, 0.4806 * w + poly_h)
        }
        // Curly braces (mermaid `curlyBrace*`): stroke-only brace(s) around a
        // body of bbox + pad(15); the brace arcs add ~2·radius (10) of extent
        // for a single brace, ~2.5·radius (12.5) for both. Height = body + 2·r.
        NodeShape::BraceLeft | NodeShape::BraceRight => {
            let r = brace_radius(poly_h);
            (text_w + 15.0 + 2.0 * r, poly_h + 2.0 * r)
        }
        NodeShape::Braces => {
            let r = brace_radius(poly_h);
            (text_w + 15.0 + 2.5 * r, poly_h + 2.0 * r)
        }
        // Stadium (mermaid `stadium`): a pill. h = bbox.h + pad(15) = 34;
        // w = bbox + h/4 + pad(15). The semicircular caps stay within w.
        NodeShape::Stadium => {
            let h = poly_h;
            (text_w + h / 4.0 + 15.0 - 2.0 * stadium_inset(h), h)
        }
        // Cylinder (`[(db)]`): a 3D database shape. mermaid sizes it
        // w = text + padding(15); ry = (w/2)/(2.5 + w/50); the drawn height is
        // the label bbox (19 for one line, +17.6 per extra) plus padding(15)
        // plus 3·ry (the top and bottom ellipse caps). See render::render_shape.
        NodeShape::Cylinder => {
            let w = text_w + 15.0;
            let ry = cylinder_ry(w);
            (w, poly_h + 3.0 * ry)
        }
    }
}

/// How far a stadium `h` tall falls short of its width at each end: mermaid
/// draws the caps through 50 points, none of them at the very end.
pub(crate) fn stadium_inset(h: f64) -> f64 {
    h / 2.0 * (1.0 - (std::f64::consts::PI / 98.0).cos())
}

/// A curly brace's corner radius, for a body `h` tall.
pub(crate) fn brace_radius(h: f64) -> f64 {
    (h * 0.1).max(5.0)
}

/// [`node_size`] in the `neo` look, of a label `tw` wide and `th` high. `None`
/// for the shapes that measure as in the classic look.
fn neo_node_size(tw: f64, th: f64, shape: NodeShape) -> Option<(f64, f64)> {
    Some(match shape {
        NodeShape::Rectangle | NodeShape::Delay | NodeShape::NotchedPentagon => {
            (tw + 32.0, th + 24.0)
        }
        NodeShape::Stadium => {
            let h = th + 24.0;
            (tw + h / 4.0 + 40.0 - 2.0 * stadium_inset(h), h)
        }
        NodeShape::Odd => {
            let h = th + 24.0;
            (tw + 42.0 + h / 4.0, h)
        }
        NodeShape::Hexagon => {
            let h = th + 70.0;
            (tw + 2.0 * h / NEO_HEXAGON_SLOPE + 32.0, h)
        }
        NodeShape::NotchedRect => (tw + 56.0, th + 48.0),
        NodeShape::Circle => (tw + 64.0, tw + 64.0),
        NodeShape::DoubleCircle => (tw + 32.0, tw + 32.0),
        NodeShape::Subroutine => (tw + 44.0, th + 12.0),
        NodeShape::Triangle | NodeShape::FlippedTriangle => {
            let h = tw + 30.0 + th;
            (h, h)
        }
        NodeShape::StackedRect => (tw + 52.0, th + 44.0),
        NodeShape::WindowPane => (tw + 42.0, th + 34.0),
        NodeShape::LinedProcess => (tw + 40.0, th + 24.0),
        NodeShape::DividedRect => (tw + 16.0, 1.2 * (th + 16.0)),
        NodeShape::Cylinder => {
            let w = tw + 24.0;
            (w, th + 24.0 + 3.0 * cylinder_ry(w))
        }
        NodeShape::LinedCylinder => {
            let w = tw + 32.0;
            (w, th + 48.0 + 3.0 * cylinder_ry(w))
        }
        NodeShape::HorizontalCylinder => {
            let h = th + 12.0;
            (tw + 12.0 + 3.0 * cylinder_ry(h), h)
        }
        NodeShape::BraceLeft => {
            let h = th + 12.0;
            let r = brace_radius(h);
            (tw + 18.0 + 2.0 * r, h + 2.0 * r)
        }
        NodeShape::BraceRight | NodeShape::Braces => {
            let h = th + 24.0;
            let r = brace_radius(h);
            let arcs = if shape == NodeShape::Braces { 2.5 } else { 2.0 };
            (tw + 36.0 + arcs * r, h + 2.0 * r)
        }
        NodeShape::Parallelogram | NodeShape::LeanLeft | NodeShape::Trapezoid => {
            let h = th + 15.0;
            (tw + 30.0 + h, h)
        }
        NodeShape::InvTrapezoid => {
            let h = th + 30.0;
            (tw + 60.0 + h, h)
        }
        NodeShape::SlopedRect => (tw + 32.0, 1.5 * (th + 24.0)),
        NodeShape::CurvedTrapezoid => ((tw + 32.0) * 1.25, th + 24.0),
        NodeShape::TaggedRect => {
            let h = th + 24.0;
            (tw + 32.0 + 0.2 * h, h)
        }
        NodeShape::BowTieRect => {
            let h = th + 12.0;
            (tw + 32.0 + cylinder_ry(h), h)
        }
        NodeShape::WaveRect => (tw + 32.0, 1.5 * (th + 20.0)),
        // The waves of the documents are twice as high.
        NodeShape::Document => (tw + 32.0, 1.5 * (th + 24.0)),
        NodeShape::LinedDocument => (1.1 * (tw + 32.0), 1.5 * (th + 24.0)),
        NodeShape::Documents => (tw + 52.0, 1.375 * (th + 36.0) + 20.0),
        _ => return None,
    })
}

/// How many times as tall a `neo` hexagon is as its slanted sides are wide.
pub(crate) const NEO_HEXAGON_SLOPE: f64 = 3.5;

/// The elliptical cap radius `ry` of a cylinder of total width `w`, matching
/// mermaid's `rx / (2.5 + w/50)` with `rx = w/2`.
pub fn cylinder_ry(w: f64) -> f64 {
    (w / 2.0) / (2.5 + w / 50.0)
}

fn rank_dir(dir: Direction) -> RankDir {
    match dir {
        Direction::TopBottom => RankDir::TB,
        Direction::BottomTop => RankDir::BT,
        Direction::LeftRight => RankDir::LR,
        Direction::RightLeft => RankDir::RL,
    }
}

// --- Subgraph direction (mermaid's separately-laid-out subgraphs). ---
// mermaid lays a subgraph out on its own — with a transposed/explicit direction
// — only when no edge crosses its boundary ("no external connections"); those
// get `ranksep += 25` and a padded cluster box. Subgraphs an edge enters/leaves
// stay inline in the parent's compound layout (the default path below), which
// already matches mermaid. This mirrors mermaid's dagre-wrapper `extractor` +
// `recursiveRender`.
const SUBGRAPH_RANKSEP_INC: f64 = 25.0;
/// Direction a separately-laid-out subgraph uses: explicit, else transposed
/// from the parent (`TB -> LR`, anything else -> `TB`).
fn subgraph_dir(sg: &crate::ir::Subgraph, parent: Direction) -> Direction {
    sg.direction
        .unwrap_or(if matches!(parent, Direction::TopBottom) {
            Direction::LeftRight
        } else {
            Direction::TopBottom
        })
}

/// The subgraphs containing `node`, innermost first.
fn node_ancestors(chart: &Flowchart, n: usize) -> Vec<usize> {
    let mut v = Vec::new();
    let mut cur = chart.nodes[n].subgraph;
    while let Some(sg) = cur {
        v.push(sg);
        cur = chart.subgraphs[sg].parent;
    }
    v
}

/// Which subgraphs are laid out separately: those with no edge having exactly
/// one endpoint as an interior descendant node (no boundary-crossing edge).
pub(crate) fn compute_extracted(chart: &Flowchart) -> Vec<bool> {
    let mut ext = vec![true; chart.subgraphs.len()];
    for e in &chart.edges {
        let (fa, ta) = (node_ancestors(chart, e.from), node_ancestors(chart, e.to));
        for (sg, ext) in ext.iter_mut().enumerate() {
            if fa.contains(&sg) != ta.contains(&sg) {
                *ext = false;
            }
        }
    }
    ext
}

/// Deepest extracted subgraph containing node `n` (its layout "home"), or `None`.
fn home_node(chart: &Flowchart, ext: &[bool], n: usize) -> Option<usize> {
    node_ancestors(chart, n).into_iter().find(|&sg| ext[sg])
}

/// The scope (owner) an edge endpoint is placed in. For a subgraph-reference
/// endpoint (an edge naming a subgraph) that is the scope holding its collapsed
/// cluster node; otherwise the node's own home scope.
fn endpoint_home(chart: &Flowchart, ext: &[bool], n: usize) -> Option<usize> {
    match chart.nodes[n].subgraph_ref {
        Some(s) => home_sg(chart, ext, s),
        None => home_node(chart, ext, n),
    }
}

/// The dagre node key an edge endpoint attaches to: the collapsed `s{sg}` node
/// for an extracted subgraph reference, the `c{sg}` cluster for a non-extracted
/// one, else the ordinary `n{node}`.
fn endpoint_key(chart: &Flowchart, ext: &[bool], n: usize) -> String {
    match chart.nodes[n].subgraph_ref {
        Some(s) if ext[s] => format!("s{s}"),
        Some(s) => format!("c{s}"),
        None => format!("n{n}"),
    }
}

/// mermaid's cluster render order: a DFS of the subgraph tree visiting siblings
/// in reverse definition order, parents before children. Returns a rank per
/// subgraph (lower renders first).
fn render_order(chart: &Flowchart) -> Vec<usize> {
    fn dfs(chart: &Flowchart, parent: Option<usize>, rank: &mut Vec<usize>, next: &mut usize) {
        let mut children: Vec<usize> = (0..chart.subgraphs.len())
            .filter(|&s| chart.subgraphs[s].parent == parent)
            .collect();
        children.reverse();
        for c in children {
            rank[c] = *next;
            *next += 1;
            dfs(chart, Some(c), rank, next);
        }
    }
    let mut rank = vec![0usize; chart.subgraphs.len()];
    let mut next = 0;
    dfs(chart, None, &mut rank, &mut next);
    rank
}

/// Deepest extracted subgraph strictly containing subgraph `s`, or `None`.
fn home_sg(chart: &Flowchart, ext: &[bool], s: usize) -> Option<usize> {
    let mut cur = chart.subgraphs[s].parent;
    while let Some(sg) = cur {
        if ext[sg] {
            return Some(sg);
        }
        cur = chart.subgraphs[sg].parent;
    }
    None
}

/// A routed edge of a [`Scope`]: (edge index, route, dagre's label-node
/// centre).
type ScopeEdge = (usize, Vec<(f64, f64)>, Option<(f64, f64)>);

/// Geometry of one layout scope (the root or a separately-laid-out subgraph), in
/// its own dagre frame. For an extracted subgraph, `own_*` is its cluster box
/// (from the compound layout) — the size/centre a parent uses to place it.
#[derive(Default)]
struct Scope {
    nodes: Vec<(usize, f64, f64)>,
    clusters: Vec<(usize, f64, f64, f64, f64)>,
    edges: Vec<ScopeEdge>,
    own_cx: f64,
    own_cy: f64,
    own_w: f64,
    own_h: f64,
}

/// Lay out one scope with dagre. An extracted subgraph is laid out as a compound
/// graph *with itself as the enclosing cluster* (mermaid re-inserts the subgraph
/// into its own sub-graph), so dagre yields the exact cluster box and the +25
/// ranksep border spacing. Inline (non-extracted) child subgraphs are ordinary
/// compound clusters; extracted child subgraphs are collapsed to a node sized to
/// their own cluster box, then their contents merged back in at that position.
/// `offsets[s]` records each extracted child's placement offset in this frame.
#[allow(clippy::too_many_arguments)]
fn layout_scope(
    chart: &Flowchart,
    sizes: &[(f64, f64)],
    opts: &SizedLayout,
    ext: &[bool],
    owner: Option<usize>,
    dir: Direction,
    ranksep: f64,
    offsets: &mut Vec<(f64, f64)>,
) -> Scope {
    // Recursively lay out extracted child subgraphs; their own cluster box is the
    // collapsed-node size in this scope.
    let mut sub: HashMap<usize, Scope> = HashMap::new();
    for s in 0..chart.subgraphs.len() {
        if home_sg(chart, ext, s) == owner && ext[s] {
            let sdir = subgraph_dir(&chart.subgraphs[s], dir);
            let sc = layout_scope(
                chart,
                sizes,
                opts,
                ext,
                Some(s),
                sdir,
                ranksep + SUBGRAPH_RANKSEP_INC,
                offsets,
            );
            sub.insert(s, sc);
        }
    }

    let mut g: Graph<NodeLabel, EdgeLabel> = Graph::with_options(GraphOptions {
        directed: true,
        multigraph: true,
        compound: true,
    });

    // An extracted subgraph is its own enclosing cluster in this layout.
    if let Some(o) = owner {
        g.set_node(format!("c{o}"), Some(NodeLabel::default()));
    }
    // Add subgraph cluster nodes *before* the plain nodes, in reverse definition
    // order — matching mermaid's flowchart renderer, which sets subgraph nodes
    // first (looping `subGraphs` from the end) and then the vertices. dagre's
    // initial ordering breaks rank ties by insertion order, so this decides the
    // cross-axis stacking of disconnected pieces (e.g. an edge-less subgraph
    // sits *before* the connected chain, not after it).
    let add_node = |g: &mut Graph<NodeLabel, EdgeLabel>, n: usize| {
        if chart.nodes[n].subgraph_ref.is_none() && home_node(chart, ext, n) == owner {
            let (w, h) = sizes[n];
            g.set_node(
                format!("n{n}"),
                Some(NodeLabel {
                    width: w,
                    height: h,
                    ..Default::default()
                }),
            );
        }
    };
    let add_sub = |g: &mut Graph<NodeLabel, EdgeLabel>, s: usize| {
        if ext[s] {
            let c = &sub[&s];
            g.set_node(
                format!("s{s}"),
                Some(NodeLabel {
                    width: opts.extracted_box(s, c).0,
                    height: opts.extracted_box(s, c).1,
                    ..Default::default()
                }),
            );
        } else {
            g.set_node(format!("c{s}"), Some(NodeLabel::default()));
        }
    };
    if let Some(rank) = opts.order {
        // An explicit insertion order (the diagram's own graph order).
        let mut members: Vec<Member> = (0..chart.nodes.len())
            .filter(|&n| chart.nodes[n].subgraph_ref.is_none() && home_node(chart, ext, n) == owner)
            .map(Member::Node)
            .chain(
                (0..chart.subgraphs.len())
                    .filter(|&s| home_sg(chart, ext, s) == owner)
                    .map(Member::Sub),
            )
            .collect();
        members.sort_by_key(|&m| rank(m));
        for m in members {
            match m {
                Member::Node(n) => add_node(&mut g, n),
                Member::Sub(s) => add_sub(&mut g, s),
            }
        }
    } else {
        for n in 0..opts.lead_nodes {
            add_node(&mut g, n);
        }
        for s in (0..chart.subgraphs.len()).rev() {
            if home_sg(chart, ext, s) == owner {
                add_sub(&mut g, s);
            }
        }
        // (A subgraph-reference node stands in for a subgraph; the cluster node
        // carries it.)
        for n in opts.lead_nodes..chart.nodes.len() {
            add_node(&mut g, n);
        }
    }
    // Compound parent of a member: its enclosing subgraph when that is this
    // scope's own cluster, or an inline sub-cluster of this scope.
    let parent_key = |parent: Option<usize>| match parent {
        Some(p) if Some(p) == owner => Some(format!("c{p}")),
        Some(p) if home_sg(chart, ext, p) == owner && !ext[p] => Some(format!("c{p}")),
        _ => None,
    };
    for n in 0..chart.nodes.len() {
        if chart.nodes[n].subgraph_ref.is_some() {
            continue;
        }
        if home_node(chart, ext, n) == owner {
            if let Some(pk) = parent_key(chart.nodes[n].subgraph) {
                g.set_parent(&format!("n{n}"), Some(&pk));
            }
        }
    }
    for s in 0..chart.subgraphs.len() {
        if home_sg(chart, ext, s) != owner {
            continue;
        }
        let key = if ext[s] {
            format!("s{s}")
        } else {
            format!("c{s}")
        };
        if let Some(pk) = parent_key(chart.subgraphs[s].parent) {
            g.set_parent(&key, Some(&pk));
        }
    }
    for (i, e) in chart.edges.iter().enumerate() {
        if endpoint_home(chart, ext, e.from) == owner && endpoint_home(chart, ext, e.to) == owner {
            let (lw, lh) = match &e.label {
                Some(l) => (opts.label_size)(l, e.markdown),
                None => (0.0, 0.0),
            };
            g.set_edge(
                endpoint_key(chart, ext, e.from),
                endpoint_key(chart, ext, e.to),
                Some(EdgeLabel {
                    width: lw,
                    height: lh,
                    minlen: e.min_len.max(1) as i32,
                    // mermaid sets `labelpos: 'c'` on every edge.
                    labelpos: dagre::layout::types::LabelPos::Center,
                    ..Default::default()
                }),
                Some(i.to_string().as_str()),
            );
        }
    }

    dagre_layout(
        &mut g,
        Some(LayoutOptions {
            rankdir: rank_dir(dir),
            nodesep: chart.node_spacing.unwrap_or(NODE_SEP),
            ranksep,
            edgesep: EDGE_SEP,
            marginx: MARGIN,
            marginy: MARGIN,
            tie_keep_first: true,
            ..Default::default()
        }),
    );

    let mut out = Scope::default();
    for n in 0..chart.nodes.len() {
        if chart.nodes[n].subgraph_ref.is_some() {
            continue;
        }
        if home_node(chart, ext, n) == owner {
            let node = g.node(&format!("n{n}"));
            out.nodes.push((
                n,
                node.and_then(|x| x.x).unwrap_or(0.0),
                node.and_then(|x| x.y).unwrap_or(0.0),
            ));
        }
    }
    for s in 0..chart.subgraphs.len() {
        if home_sg(chart, ext, s) != owner {
            continue;
        }
        if ext[s] {
            let node = g.node(&format!("s{s}"));
            let px = node.and_then(|x| x.x).unwrap_or(0.0);
            let py = node.and_then(|x| x.y).unwrap_or(0.0);
            // Merge the child's contents in this frame, aligning its own cluster
            // centre to where dagre placed the collapsed node.
            let c = &sub[&s];
            let (_, _, sx, sy) = opts.extracted_box(s, c);
            let (ox, oy) = (px - c.own_cx + sx, py - c.own_cy + sy);
            offsets[s] = (ox, oy);
            for &(ni, x, y) in &c.nodes {
                out.nodes.push((ni, x + ox, y + oy));
            }
            for &(s2, cx, cy, w, h) in &c.clusters {
                out.clusters.push((s2, cx + ox, cy + oy, w, h));
            }
            for (e2, pts, lp) in &c.edges {
                out.edges.push((
                    *e2,
                    pts.iter().map(|&(x, y)| (x + ox, y + oy)).collect(),
                    lp.map(|(x, y)| (x + ox, y + oy)),
                ));
            }
        } else {
            let node = g.node(&format!("c{s}"));
            out.clusters.push((
                s,
                node.and_then(|x| x.x).unwrap_or(0.0),
                node.and_then(|x| x.y).unwrap_or(0.0),
                node.map(|x| x.width).unwrap_or(0.0),
                node.map(|x| x.height).unwrap_or(0.0),
            ));
        }
    }
    for (i, e) in chart.edges.iter().enumerate() {
        if endpoint_home(chart, ext, e.from) == owner && endpoint_home(chart, ext, e.to) == owner {
            let (fk, tk) = (
                endpoint_key(chart, ext, e.from),
                endpoint_key(chart, ext, e.to),
            );
            if let Some(el) = g.edge(&fk, &tk, Some(&i.to_string())) {
                let pts: Vec<(f64, f64)> = el.points.iter().map(|p| (p.x, p.y)).collect();
                if !pts.is_empty() {
                    let lp = el.x.zip(el.y);
                    out.edges.push((i, pts, lp));
                }
            }
        }
    }

    // For an extracted subgraph, record its own cluster box (dagre gives it
    // directly) and emit its rect.
    if let Some(o) = owner {
        let node = g.node(&format!("c{o}"));
        out.own_cx = node.and_then(|x| x.x).unwrap_or(0.0);
        out.own_cy = node.and_then(|x| x.y).unwrap_or(0.0);
        out.own_w = node.map(|x| x.width).unwrap_or(0.0);
        out.own_h = node.map(|x| x.height).unwrap_or(0.0);
        out.clusters
            .push((o, out.own_cx, out.own_cy, out.own_w, out.own_h));
    }
    out
}

/// The width a subgraph's title wraps at, given the width its contents need: a
/// plain title stays on one row and a markdown one wraps at that width.
fn title_wrap(chart: &Flowchart, s: usize, width: f64) -> f64 {
    if chart.subgraphs[s].markdown {
        width
    } else {
        f64::INFINITY
    }
}

/// How wide a flowchart's subgraph is drawn, given the width its contents need:
/// mermaid widens it (about its centre) to fit its title.
fn titled_width(chart: &Flowchart, s: usize, width: f64, font: Font) -> f64 {
    let sg = &chart.subgraphs[s];
    if sg.title.is_empty() {
        return width.max(CLUSTER_PADDING);
    }
    let title = crate::label::label(&sg.title, sg.markdown, title_wrap(chart, s, width), font);
    width.max(title.width + CLUSTER_PADDING)
}

/// A flowchart edge's label.
pub(crate) fn edge_label(label: &str, markdown: bool, font: Font) -> er::Label {
    crate::label::centered(label, markdown, crate::label::WRAP, font)
}

/// The box a flowchart edge label occupies: its background rect, i.e. the text
/// plus 2px padding on each side. Layout reserves exactly this.
pub(crate) fn edge_label_size(label: &str, markdown: bool, font: Font) -> (f64, f64) {
    let l = edge_label(label, markdown, font);
    (l.width + 4.0, l.height.max(font.block_height(1)) + 4.0)
}

/// The theme variables a flowchart is drawn with.
fn theme_vars(chart: &Flowchart) -> ThemeVariables {
    ThemeVariables::new(&chart.theming)
}

/// Which of the three edges that stand in for a self-loop one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopPart {
    /// From the node to the first hidden point: has the loop's start arrow.
    First,
    /// Between the hidden points: has the loop's label.
    Mid,
    /// From the second hidden point back: has the loop's end arrow.
    Last,
}

/// Split each self-loop the way mermaid's dagre wrapper does, into three edges
/// through two hidden points that sit beside the node. Returns what each edge
/// was: its index in `chart`, and which part it is if it was a loop.
pub(crate) fn split_self_loops(chart: &Flowchart) -> (Flowchart, Vec<(usize, Option<LoopPart>)>) {
    let mut out = chart.clone();
    out.edges.clear();
    let mut origin = Vec::new();
    // Where each looped node's edges start in `out`.
    let mut loops: HashMap<usize, usize> = HashMap::new();
    for (i, e) in chart.edges.iter().enumerate() {
        if e.from != e.to {
            let id = Some(edge_id(chart, i));
            out.edges.push(Edge { id, ..e.clone() });
            origin.push((i, None));
            continue;
        }
        let node = &chart.nodes[e.from];
        // Every loop of a node uses the same ids, so the last one replaces the
        // others.
        let at = *loops.entry(e.from).or_insert_with(|| {
            for k in [1, 2] {
                out.nodes.push(Node {
                    id: format!("{0}---{0}---{k}", node.id),
                    shape: NodeShape::LoopPoint,
                    subgraph: match node.subgraph_ref {
                        Some(s) => chart.subgraphs[s].parent,
                        None => node.subgraph,
                    },
                    label: String::new(),
                    markdown: false,
                    classes: Vec::new(),
                    styles: Vec::new(),
                    subgraph_ref: None,
                    ..Default::default()
                });
            }
            let point = out.nodes.len() - 2;
            for (from, to) in [(e.from, point), (point, point + 1), (point + 1, e.from)] {
                out.edges.push(Edge {
                    from,
                    to,
                    ..e.clone()
                });
                origin.push((i, None));
            }
            out.edges.len() - 3
        });
        for (k, (part, name)) in [
            (LoopPart::First, "1"),
            (LoopPart::Mid, "mid"),
            (LoopPart::Last, "2"),
        ]
        .into_iter()
        .enumerate()
        {
            let arrow = |at: LoopPart, a: ArrowType| if part == at { a } else { ArrowType::None };
            let old = &out.edges[at + k];
            out.edges[at + k] = Edge {
                from: old.from,
                to: old.to,
                label: e.label.clone().filter(|_| part == LoopPart::Mid),
                arrow_start: arrow(LoopPart::First, e.arrow_start),
                arrow_end: arrow(LoopPart::Last, e.arrow_end),
                id: Some(format!("{}-cyclic-special-{name}", node.id)),
                ..e.clone()
            };
            origin[at + k] = (i, Some(part));
        }
    }
    (out, origin)
}

/// A flowchart's graph as mermaid hands it to dagre.
struct Prepared {
    /// The chart with its self-loops split and its edges re-pointed from
    /// subgraphs to nodes inside.
    chart: Flowchart,
    /// Which subgraphs are laid out separately.
    extracted: Vec<bool>,
    /// The subgraphs each edge is to be cut at, at its start and its end.
    cuts: Vec<(Option<usize>, Option<usize>)>,
    /// The order of things within each scope.
    order: class::Replay,
}

/// The separately laid out subgraphs that stand for `from` and `to` in the
/// innermost layout scope that has both, where that is not the node itself.
fn shared_scope_ends(
    chart: &Flowchart,
    ext: &[bool],
    from: usize,
    to: usize,
) -> (Option<usize>, Option<usize>) {
    // The scopes around a node, innermost first (without the root).
    let scopes = |n: usize| {
        std::iter::successors(endpoint_home(chart, ext, n), |&s| home_sg(chart, ext, s))
            .collect::<Vec<_>>()
    };
    let (a, b) = (scopes(from), scopes(to));
    let shared = a.iter().rev().zip(b.iter().rev());
    let shared = shared.take_while(|(x, y)| x == y).count();
    let end = |scopes: &[usize]| scopes.iter().rev().nth(shared).copied();
    (end(&a), end(&b))
}

/// Replay what mermaid does to a flowchart's graph before laying it out.
fn prepare(chart: &Flowchart) -> Prepared {
    use graphlib::{adjust, GraphEdge};
    let (mut chart, origin) = split_self_loops(chart);
    let sg_at: HashMap<String, usize> = chart
        .subgraphs
        .iter()
        .enumerate()
        .map(|(s, sg)| (sg.id.clone(), s))
        .collect();
    // A node and a subgraph of one id are one node of mermaid's graph.
    let parent_id = |p: Option<usize>| p.map(|p| chart.subgraphs[p].id.as_str());
    let subgraphs = chart.subgraphs.iter().rev();
    let nodes: Vec<(&str, Option<&str>)> = subgraphs
        .map(|sg| (sg.id.as_str(), parent_id(sg.parent)))
        .chain(
            chart
                .nodes
                .iter()
                .filter(|n| n.subgraph_ref.is_none())
                .map(|n| (n.id.as_str(), parent_id(n.subgraph))),
        )
        .collect();
    let edges: Vec<GraphEdge> = chart
        .edges
        .iter()
        .zip(&origin)
        .map(|(e, (_, part))| {
            let (from, to) = (&chart.nodes[e.from], &chart.nodes[e.to]);
            let cut = |n: &Node, at| {
                (*part == Some(at) && n.subgraph_ref.is_some()).then(|| n.id.clone())
            };
            GraphEdge {
                v: from.id.clone(),
                w: to.id.clone(),
                from_cluster: cut(from, LoopPart::First),
                to_cluster: cut(to, LoopPart::Last),
            }
        })
        .collect();
    let adjusted = adjust(&nodes, &edges);

    let separate: HashMap<&str, bool> = adjusted
        .clusters
        .iter()
        .map(String::as_str)
        .zip(adjusted.extracted.iter().copied())
        .collect();
    // (A subgraph with nothing in it is not a cluster.)
    let extracted: Vec<bool> = chart
        .subgraphs
        .iter()
        .map(|sg| separate.get(&*sg.id).copied().unwrap_or(true))
        .collect();

    let key = |id: &str| {
        if sg_at.contains_key(id) {
            class::namespace_key(id)
        } else {
            id.to_string()
        }
    };
    let mut g = class::MiniGraph::default();
    g.dir = chart.direction;
    for (id, parent) in nodes {
        g.set_node(&key(id));
        if let Some(p) = parent {
            g.set_parent(&key(id), &key(p));
        }
    }
    for (_, e) in &adjusted.edges {
        g.set_edge(&key(&e.v), &key(&e.w));
    }
    let own_dir = |s: usize| chart.subgraphs[s].direction;
    let order = class::replay_extraction(g, &chart, &extracted, Some(&own_dir));

    let mut node_at: HashMap<String, usize> = HashMap::new();
    for (i, n) in chart.nodes.iter().enumerate() {
        node_at.entry(n.id.clone()).or_insert(i);
    }
    let (mut edges, mut cuts) = (Vec::new(), Vec::new());
    for (i, e) in adjusted.edges {
        let mut end = |chart: &mut Flowchart, id: &str| {
            *node_at.entry(id.to_string()).or_insert_with(|| {
                // A subgraph no edge named until now.
                chart.nodes.push(Node {
                    id: id.to_string(),
                    subgraph_ref: sg_at.get(id).copied(),
                    label: String::new(),
                    markdown: false,
                    shape: NodeShape::Rectangle,
                    subgraph: None,
                    classes: Vec::new(),
                    styles: Vec::new(),
                    ..Default::default()
                });
                chart.nodes.len() - 1
            })
        };
        let (mut from, mut to) = (end(&mut chart, &e.v), end(&mut chart, &e.w));
        // Re-pointing can leave an end inside a subgraph that is laid out
        // separately from the other end (mermaid then fails). No layout has both,
        // so attach the edge to that subgraph instead.
        let (outer_from, outer_to) = shared_scope_ends(&chart, &extracted, from, to);
        if let Some(s) = outer_from {
            let id = chart.subgraphs[s].id.clone();
            from = end(&mut chart, &id);
        }
        if let Some(s) = outer_to {
            let id = chart.subgraphs[s].id.clone();
            to = end(&mut chart, &id);
        }
        edges.push(Edge {
            from,
            to,
            ..chart.edges[i].clone()
        });
        let at = |id: Option<String>| id.and_then(|id| sg_at.get(&id).copied());
        cuts.push((at(e.from_cluster), at(e.to_cluster)));
    }
    chart.edges = edges;
    for (sg, dir) in chart.subgraphs.iter_mut().zip(&order.dirs) {
        sg.direction = dir.or(sg.direction);
    }
    Prepared {
        chart,
        extracted,
        cuts,
        order,
    }
}

fn layout_flowchart(chart: &Flowchart) -> LaidOutFlowchart {
    let vars = theme_vars(chart);
    let font = vars.font();
    let prepared = prepare(chart);
    let chart = &prepared.chart;
    let rank_of = |m: Member| {
        let ranks = &prepared.order.graph_rank;
        let rank = match m {
            Member::Node(n) => ranks.get(&chart.nodes[n].id),
            Member::Sub(s) => ranks.get(&class::namespace_key(&chart.subgraphs[s].id)),
        };
        rank.copied().unwrap_or(usize::MAX)
    };
    // Our node sizes (used both as dagre input and as the rendered box sizes).
    let sizes = node_sizes(chart, font);
    let sketches = sketch_nodes(chart, &sizes, font);
    let laid_out_sizes: Vec<(f64, f64)> = match &sketches {
        Some(sketches) => sketches.iter().map(|s| s.size).collect(),
        None => sizes.clone(),
    };
    let palette = vars.palette();
    let sketched_cluster =
        |c, w, h| crate::render::sketch::cluster_bounds(c, w, h, chart.theming.look, &palette);
    let mut laid = layout_flowchart_sized(
        chart,
        &laid_out_sizes,
        &SizedLayout {
            label_size: &|l: &str, markdown| edge_label_size(l, markdown, font),
            extracted_shift: &|_| (0.0, 0.0),
            extracted_size: &|s, w, h| (titled_width(chart, s, w, font), h),
            lead_nodes: 0,
            extracted: Some(&prepared.extracted),
            order: Some(&rank_of),
            sketched_cluster: sketches.as_ref().map(|_| &sketched_cluster as _),
        },
    );
    for c in &mut laid.clusters {
        c.font = font;
        c.width = titled_width(chart, c.sg_index, c.width, font);
        if let Some(&r) = prepared.order.rank.get(&class::namespace_key(&c.id)) {
            c.order = r;
        }
    }
    for n in &mut laid.nodes {
        n.font = font;
    }
    if let Some(sketches) = &sketches {
        // The nodes were placed at their sketched sizes, but are drawn at their
        // own.
        for n in &mut laid.nodes {
            if let Some(i) = chart.node_index(&n.id) {
                (n.width, n.height) = sizes[i];
                n.sketch = Some(sketches[i]);
            }
        }
    }
    cut_edges(&mut laid, &prepared.cuts);
    laid.member_rank = prepared.order.graph_rank;
    place_labels(&mut laid, font);
    laid
}

/// A length of a drawn box as Chromium reports it: in single precision, and
/// the shorter of two that are equally close.
fn single(v: f64) -> f64 {
    let near = v as f32;
    let below = f32::from_bits(near.to_bits().wrapping_sub(1));
    if v > 0.0 && f64::from(near) - v == v - f64::from(below) {
        return f64::from(below);
    }
    f64::from(near)
}

/// Cut the edges that were re-pointed from a subgraph where they meet its box.
fn cut_edges(laid: &mut LaidOutFlowchart, cuts: &[(Option<usize>, Option<usize>)]) {
    let palette = laid.theme_vars.palette();
    let boxes: HashMap<usize, (f64, f64, f64, f64)> = laid
        .clusters
        .iter()
        .map(|c| {
            let (mut w, mut h) = (c.width, c.height);
            if laid.look == Look::HandDrawn {
                let at = (c.cx, c.cy);
                let b = crate::render::sketch::cluster_bounds(at, w, h, laid.look, &palette);
                (w, h) = (b.2 - b.0, b.3 - b.1);
            }
            (c.sg_index, (c.cx, c.cy, single(w), single(h)))
        })
        .collect();
    for e in &mut laid.edges {
        let (from, to) = cuts[e.index];
        let at = |s: Option<usize>| s.and_then(|s| boxes.get(&s).copied());
        let mut route = None;
        if let Some(to) = at(to) {
            route = Some(graphlib::cut_path(&e.points, to));
        }
        if let Some(from) = at(from) {
            let mut r = route.unwrap_or_else(|| crate::render::edge_route(e, &laid.nodes));
            r.reverse();
            r = graphlib::cut_path(&r, from);
            r.reverse();
            route = Some(r);
        }
        e.cut = route;
    }
}

/// Each node's box size, before any sketching.
fn node_sizes(chart: &Flowchart, font: Font) -> Vec<(f64, f64)> {
    let size = |n: &Node| {
        let style = node_style(chart, n).label;
        match &n.asset {
            Some(asset) => asset::AssetBox::new(asset, &n.label, n.markdown, font, &style).outer(),
            None => {
                let label = crate::label::node(&n.label, n.markdown, font, &style);
                node_size(&label, n.shape, chart.direction, font, chart.theming.look)
            }
        }
    };
    chart.nodes.iter().map(size).collect()
}

/// Each node's measurements in the hand-drawn look (`None` in the classic look),
/// given their box sizes.
fn sketch_nodes(chart: &Flowchart, sizes: &[(f64, f64)], font: Font) -> Option<Vec<Sketch>> {
    if chart.theming.look != Look::HandDrawn {
        return None;
    }
    let vars = theme_vars(chart);
    let palette = vars.palette();
    let measure = |(i, &(w, h))| {
        let node = PlacedNode {
            font,
            ..placed_node(chart, i, 0.0, 0.0, w, h, None)
        };
        crate::render::sketch::measure(&node, chart.theming.look, &palette)
    };
    Some(sizes.iter().enumerate().map(measure).collect())
}

/// Put each edge label where mermaid does: at dagre's label point, unless the
/// route's middle point is not on the drawn path (then at the route's midpoint
/// by length). The boxes of all labels, and of clusters widened to fit theirs,
/// count toward the diagram's bounds.
fn place_labels(laid: &mut LaidOutFlowchart, font: Font) {
    // The check compares rounded coordinates, so it has to see the ones that
    // are drawn: relative to the edge's own scope.
    let (nodes, edges, _) = crate::render::scope_relative(laid);
    let (mut x0, mut y0) = (laid.origin_x + MARGIN, laid.origin_y + MARGIN);
    let (mut x1, mut y1) = (
        laid.origin_x + laid.width - MARGIN,
        laid.origin_y + laid.height - MARGIN,
    );
    let sketched = laid.look == Look::HandDrawn && !laid.nodes.is_empty();
    if sketched {
        (x0, y0, x1, y1) = crate::render::sketch::extent(laid);
    }
    for c in &laid.clusters {
        x0 = x0.min(c.cx - c.width / 2.0);
        x1 = x1.max(c.cx + c.width / 2.0);
    }
    for n in &laid.nodes {
        if let Some(b) = crate::render::label_bounds(n) {
            x0 = x0.min(n.cx + b.0);
            y0 = y0.min(n.cy + b.1);
            x1 = x1.max(n.cx + b.2);
            y1 = y1.max(n.cy + b.3);
        }
    }
    for (e, rel) in laid.edges.iter_mut().zip(&edges) {
        if e.label.is_none() && !sketched {
            continue;
        }
        let (dx, dy) = e.home.map_or((0.0, 0.0), |s| laid.scope_offsets[s]);
        let route = crate::render::edge_route(rel, &nodes);
        let d = if sketched {
            let d = crate::render::sketch::edge_path(rel, &route);
            let b = crate::render::sketch::edge_bounds(&d);
            x0 = x0.min(b.0 + dx);
            y0 = y0.min(b.1 + dy);
            x1 = x1.max(b.2 + dx);
            y1 = y1.max(b.3 + dy);
            d
        } else {
            crate::render::edge_path_data(rel, route.clone())
        };
        let Some(label) = &e.label else { continue };
        let mid = route[route.len() / 2];
        let (rx, ry) = match rel.dagre_label_pos {
            Some(p)
                if rel.cut.is_none() && crate::render::class::label_coordinate_in_path(mid, &d) =>
            {
                p
            }
            _ => midpoint_by_length(&route),
        };
        let (x, y) = (rx + dx, ry + dy);
        e.label_pos = Some((x, y));
        let (w, h) = edge_label_size(label, e.markdown, font);
        x0 = x0.min(x - w / 2.0);
        y0 = y0.min(y - h / 2.0);
        x1 = x1.max(x + w / 2.0);
        y1 = y1.max(y + h / 2.0);
    }
    laid.origin_x = x0 - MARGIN;
    laid.origin_y = y0 - MARGIN;
    laid.width = x1 - x0 + 2.0 * MARGIN;
    laid.height = y1 - y0 + 2.0 * MARGIN;
}

/// Diagram-specific knobs for [`layout_flowchart_sized`].
pub(crate) struct SizedLayout<'a> {
    /// The (width, height) dagre reserves for an edge label (and whether that is
    /// a markdown string).
    pub label_size: &'a dyn Fn(&str, bool) -> (f64, f64),
    /// Extra offset of a separately laid-out subgraph's contents from where
    /// its cluster box centres on the collapsed node. mermaid positions one at
    /// `node.x + diff - width/2`, where `diff` is `-padding` of its cluster;
    /// with a flowchart's 8px padding that cancels the 8px graph margin, but
    /// e.g. class namespaces (16px) end up `8 - padding` to the left. Given
    /// the subgraph's index.
    pub extracted_shift: &'a dyn Fn(usize) -> (f64, f64),
    /// The size a separately laid-out subgraph takes in its parent's layout,
    /// given its index and its cluster box's size. mermaid sizes it by its
    /// rendered group's bounding box, which a title can grow.
    pub extracted_size: &'a dyn Fn(usize, f64, f64) -> (f64, f64),
    /// How many leading `chart.nodes` dagre receives *before* the subgraph
    /// clusters (the rest follow them).
    pub lead_nodes: usize,
    /// Which subgraphs are laid out separately, when the diagram decides
    /// that itself (default: [`compute_extracted`]).
    pub extracted: Option<&'a [bool]>,
    /// The order nodes and subgraphs are added to each scope's dagre graph,
    /// as a sort key (default: `lead_nodes`, then the subgraphs in reverse,
    /// then the other nodes).
    pub order: Option<&'a dyn Fn(Member) -> usize>,
    /// Measures a cluster's box in the hand-drawn look, which then sizes a
    /// separately laid-out subgraph instead of `extracted_size`.
    pub sketched_cluster: Option<SketchedCluster<'a>>,
}

impl SizedLayout<'_> {
    /// The size a separately laid-out subgraph takes in its parent's layout, and
    /// how far its contents move from centring its cluster box there.
    fn extracted_box(&self, s: usize, c: &Scope) -> (f64, f64, f64, f64) {
        let (sx, sy) = (self.extracted_shift)(s);
        let Some(sketch) = self.sketched_cluster else {
            let (w, h) = (self.extracted_size)(s, c.own_w, c.own_h);
            return (single(w), single(h), sx, sy);
        };
        // mermaid puts the scope's (8, 8), its graph margin, at the corner of
        // the collapsed node, whatever part of the sketch lies beyond it.
        // The cluster itself is widened about its centre to fit its title.
        let (drawn_w, _) = (self.extracted_size)(s, c.own_w, c.own_h);
        let (x0, y0, x1, y1) = sketch((c.own_cx, c.own_cy), drawn_w, c.own_h);
        let (w, h) = (x1 - x0, y1 - y0);
        (
            w,
            h,
            sx + c.own_cx - MARGIN - w / 2.0 + (drawn_w - c.own_w) / 2.0,
            sy + c.own_cy - MARGIN - h / 2.0,
        )
    }
}

/// The bounds of a sketched cluster box, given its centre, width and height.
type SketchedCluster<'a> = &'a dyn Fn((f64, f64), f64, f64) -> (f64, f64, f64, f64);

/// A member of a layout scope: a node or a subgraph (by index).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Member {
    Node(usize),
    Sub(usize),
}

/// Lay out a flowchart-shaped graph with dagre using caller-supplied node box
/// sizes. Diagram types rendered through mermaid's unified (dagre-wrapper)
/// renderer — class diagrams — size their own nodes and reuse this.
pub(crate) fn layout_flowchart_sized(
    chart: &Flowchart,
    sizes: &[(f64, f64)],
    opts: &SizedLayout,
) -> LaidOutFlowchart {
    if chart.nodes.is_empty() {
        return LaidOutFlowchart {
            direction: chart.direction,
            origin_x: 0.0,
            origin_y: 0.0,
            width: MARGIN * 2.0,
            height: MARGIN * 2.0,
            nodes: Vec::new(),
            edges: Vec::new(),
            clusters: Vec::new(),
            look: chart.theming.look,
            theme_vars: theme_vars(chart),
            title: chart.title.clone(),
            acc_title: chart.acc_title.clone(),
            acc_descr: chart.acc_descr.clone(),
            scope_offsets: Vec::new(),
            member_rank: HashMap::new(),
            engine: chart.layout,
        };
    }

    let sizes: Vec<_> = sizes.iter().map(|s| (single(s.0), single(s.1))).collect();
    let sizes = &sizes[..];
    let ext = match opts.extracted {
        Some(e) => e.to_vec(),
        None => compute_extracted(chart),
    };
    let order = render_order(chart);
    // Per-subgraph render offset (relative to the parent scope), filled in by
    // layout, then composed to absolute offsets below.
    let mut offsets = vec![(0.0, 0.0); chart.subgraphs.len()];
    let scope = layout_scope(
        chart,
        sizes,
        opts,
        &ext,
        None,
        chart.direction,
        chart.rank_spacing.unwrap_or(RANK_SEP),
        &mut offsets,
    );
    // Compose parent-relative offsets into absolute scope offsets: a subgraph's
    // absolute offset is its own relative offset plus its parent scope's.
    let mut scope_offsets = vec![(0.0, 0.0); chart.subgraphs.len()];
    for s in 0..chart.subgraphs.len() {
        let mut acc = offsets[s];
        let mut cur = home_sg(chart, &ext, s);
        while let Some(p) = cur {
            acc.0 += offsets[p].0;
            acc.1 += offsets[p].1;
            cur = home_sg(chart, &ext, p);
        }
        scope_offsets[s] = acc;
    }

    let nodes: Vec<PlacedNode> = scope
        .nodes
        .iter()
        .map(|&(i, cx, cy)| {
            let (w, h) = sizes[i];
            placed_node(chart, i, cx, cy, w, h, home_node(chart, &ext, i))
        })
        .collect();
    // PlacedEdge endpoints index into `nodes`, whose order follows scope traversal.
    let mut node_at = vec![0usize; chart.nodes.len()];
    for (pi, &(i, ..)) in scope.nodes.iter().enumerate() {
        node_at[i] = pi;
    }

    let edges: Vec<PlacedEdge> = scope
        .edges
        .iter()
        .map(|(i, points, dagre_label)| {
            let e = &chart.edges[*i];
            let label_pos = e.label.as_ref().map(|_| midpoint_by_length(points));
            let mut pe = placed_edge(
                chart,
                *i,
                points.clone(),
                label_pos,
                endpoint_home(chart, &ext, e.from),
            );
            pe.dagre_label_pos = *dagre_label;
            if !pe.from_cluster {
                pe.from = node_at[e.from];
            }
            if !pe.to_cluster {
                pe.to = node_at[e.to];
            }
            pe
        })
        .collect();

    let clusters: Vec<PlacedCluster> = scope
        .clusters
        .iter()
        .map(|&(s, cx, cy, w, h)| {
            let mut c = placed_cluster(chart, s, cx, cy, w, h, order[s]);
            c.extracted = ext[s];
            c.home = home_sg(chart, &ext, s);
            c
        })
        .collect();

    // Content bounding box = union of node boxes, cluster boxes, and every edge
    // waypoint. Edges (curved back-edges especially) can extend beyond the node
    // band, so the viewBox must include them or they get clipped — this is what
    // mermaid's getBBox-based viewBox captures.
    let (mut min_x, mut min_y) = (f64::MAX, f64::MAX);
    let (mut max_x, mut max_y) = (f64::MIN, f64::MIN);
    let mut expand = |x: f64, y: f64| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for n in &nodes {
        expand(n.cx - n.width / 2.0, n.cy - n.height / 2.0);
        expand(n.cx + n.width / 2.0, n.cy + n.height / 2.0);
    }
    for c in &clusters {
        expand(c.cx - c.width / 2.0, c.cy - c.height / 2.0);
        expand(c.cx + c.width / 2.0, c.cy + c.height / 2.0);
    }
    for e in &edges {
        for &(x, y) in &e.points {
            expand(x, y);
        }
    }
    let origin_x = min_x - MARGIN;
    let origin_y = min_y - MARGIN;
    let width = (max_x - min_x) + 2.0 * MARGIN;
    let height = (max_y - min_y) + 2.0 * MARGIN;

    LaidOutFlowchart {
        direction: chart.direction,
        origin_x,
        origin_y,
        width,
        height,
        nodes,
        edges,
        clusters,
        look: chart.theming.look,
        theme_vars: theme_vars(chart),
        title: chart.title.clone(),
        acc_title: chart.acc_title.clone(),
        acc_descr: chart.acc_descr.clone(),
        scope_offsets,
        member_rank: HashMap::new(),
        engine: LayoutEngine::Dagre,
    }
}

fn node_style(chart: &Flowchart, n: &Node) -> crate::style::Resolved {
    crate::style::resolve(&chart.class_defs, &n.classes, &n.styles, true)
}

/// A [`PlacedNode`] for chart node `i` (styles resolved) at the given box.
fn placed_node(
    chart: &Flowchart,
    i: usize,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
    home: Option<usize>,
) -> PlacedNode {
    let n = &chart.nodes[i];
    let st = node_style(chart, n);
    PlacedNode {
        id: n.id.clone(),
        label: n.label.clone(),
        markdown: n.markdown,
        font: Font::default(),
        shape: n.shape,
        neo: chart.theming.look == Look::Neo,
        cx,
        cy,
        width: w,
        height: h,
        sketch: None,
        home,
        style_text: n.styles.join(","),
        shape_style: st.shape,
        label_style: st.label,
        classes: n.classes.clone(),
        click: n.click.clone(),
        asset: n.asset.clone(),
    }
}

/// A [`PlacedCluster`] for subgraph `s` (styles resolved) at the given box,
/// laid out inline (not extracted) in the root scope.
fn placed_cluster(
    chart: &Flowchart,
    s: usize,
    cx: f64,
    cy: f64,
    w: f64,
    h: f64,
    order: usize,
) -> PlacedCluster {
    let sg = &chart.subgraphs[s];
    let st = crate::style::resolve(&chart.class_defs, &sg.classes, &sg.styles, false);
    PlacedCluster {
        id: sg.id.clone(),
        title: sg.title.clone(),
        markdown: sg.markdown,
        title_wrap: title_wrap(chart, s, w),
        font: Font::default(),
        cx,
        cy,
        width: w,
        height: h,
        sg_index: s,
        extracted: false,
        home: None,
        order,
        shape_style: st.shape,
        classes: sg.classes.clone(),
    }
}

/// The id chart edge `i` is drawn with (see [`PlacedEdge::id`]).
fn edge_id(chart: &Flowchart, i: usize) -> String {
    let e = &chart.edges[i];
    if let Some(id) = &e.id {
        return id.clone();
    }
    chart.default_edge_id(e.from, e.to, &chart.edges[..i])
}

/// A [`PlacedEdge`] for chart edge `i` routed through `points`, with its
/// `linkStyle` resolved. `from`/`to` are left at 0 for the caller to set.
fn placed_edge(
    chart: &Flowchart,
    i: usize,
    points: Vec<(f64, f64)>,
    label_pos: Option<(f64, f64)>,
    home: Option<usize>,
) -> PlacedEdge {
    let e = &chart.edges[i];
    // Resolve linkStyle. The effective declarations are the global
    // `linkStyle default` decls followed, for an edge with its own
    // per-index linkStyle, by those decls plus `fill:none` (mermaid only
    // adds fill:none to an edge's own style, not to the default).
    let mut decls = chart.link_style_default.clone();
    if !e.link_style.is_empty() {
        decls.extend(e.link_style.iter().cloned());
        decls.push("fill:none".into());
    }
    let label_style = crate::style::resolve(&chart.class_defs, &e.classes, &decls, false).label;
    // Classes given to the edge's id style its label, and come before the
    // linkStyle on its path. But a hand-drawn path does not get them.
    if chart.theming.look != Look::HandDrawn {
        let defs = e.classes.iter().filter_map(|c| chart.class_defs.get(c));
        let class_decls: Vec<String> = defs.flatten().cloned().collect();
        decls.splice(0..0, class_decls);
    }
    // The arrowheads take the first `stroke:`, though the line itself is drawn
    // with the last. For a hand-drawn edge, mermaid misses one with a space
    // before it.
    let stroke = decls
        .iter()
        .map(|d| match chart.theming.look {
            Look::Classic | Look::Neo => d.trim_start(),
            Look::HandDrawn => d,
        })
        .filter_map(|d| d.strip_prefix("stroke:"))
        .find(|v| !v.trim().is_empty())
        .map(str::to_string);
    let style = decls.join(";");
    PlacedEdge {
        index: i,
        from: 0,
        to: 0,
        id: edge_id(chart, i),
        from_cluster: chart.nodes[e.from].subgraph_ref.is_some(),
        to_cluster: chart.nodes[e.to].subgraph_ref.is_some(),
        label: e.label.clone(),
        markdown: e.markdown,
        points,
        cut: None,
        arrow_start: e.arrow_start,
        arrow_end: e.arrow_end,
        edge_style: e.style,
        label_pos,
        dagre_label_pos: None,
        style,
        stroke,
        label_style,
        curve: e.curve,
        animation: e.animation,
        home,
    }
}

/// The point at 50% of a polyline's arc length — where mermaid places edge labels.
pub(crate) fn midpoint_by_length(points: &[(f64, f64)]) -> (f64, f64) {
    match points {
        [] => (0.0, 0.0),
        [p] => *p,
        _ => {
            let seg =
                |a: (f64, f64), b: (f64, f64)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            let total: f64 = points.windows(2).map(|w| seg(w[0], w[1])).sum();
            let mut remaining = total / 2.0;
            for w in points.windows(2) {
                let d = seg(w[0], w[1]);
                if d >= remaining {
                    let t = if d > 0.0 { remaining / d } else { 0.0 };
                    return (
                        w[0].0 + (w[1].0 - w[0].0) * t,
                        w[0].1 + (w[1].1 - w[0].1) * t,
                    );
                }
                remaining -= d;
            }
            *points.last().unwrap()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    fn flowchart(src: &str) -> LaidOutFlowchart {
        match layout(&parser::parse(src).unwrap()).unwrap() {
            LaidOut::Flowchart(f) => f,
            _ => unreachable!("expected a flowchart"),
        }
    }

    #[test]
    fn rhombus_and_circle_are_square() {
        let f = flowchart("flowchart TD\n A{Ready} --> B((Go))");
        for n in &f.nodes {
            assert!(
                (n.width - n.height).abs() < 1e-9,
                "{} not square: {}x{}",
                n.id,
                n.width,
                n.height
            );
        }
    }

    #[test]
    fn styled_font_sizes_size_the_node() {
        // mermaid's circle has a radius of 99.13 (flowchart-v2_033).
        let f = flowchart(
            "flowchart TD\n a((I am a circle)):::larger\n b[x]\n style b font-size:10px\n \
             classDef larger font-size:30px",
        );
        assert!((f.nodes[0].width / 2.0 - 99.13).abs() < 0.1);
        assert!(f.nodes[1].height < 49.0);
    }

    #[test]
    fn labelled_edges_reserve_the_label_box() {
        // Positions from mermaid's own render of corpus/flowchart/decision.mmd.
        let f = flowchart(
            "flowchart TD\n A[Start] --> B{Is it ready?}\n B -->|yes| C[Ship it]\n \
             B -->|no| D[Keep working]\n D --> B",
        );
        let near =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1;
        let node = |id: &str| {
            f.nodes
                .iter()
                .find(|n| n.id == id)
                .map(|n| (n.cx, n.cy))
                .unwrap()
        };
        assert!(near(node("B"), (181.96, 175.48)), "{:?}", node("B"));
        assert!(near(node("C"), (63.36, 341.45)), "{:?}", node("C"));
        assert!(near((f.width, f.height), (344.81, 373.95)));
        let label = |t: &str| {
            let e = f.edges.iter().find(|e| e.label.as_deref() == Some(t));
            e.unwrap().label_pos.unwrap()
        };
        assert!(near(label("yes"), (63.36, 280.45)), "{:?}", label("yes"));
        assert!(near(label("no"), (181.96, 280.45)), "{:?}", label("no"));
    }

    #[test]
    fn bounds_include_edge_labels() {
        // The wrapped label is taller than the nodes on either side of it.
        let f = flowchart(
            "flowchart LR\n A -->|a label long enough that it has to wrap onto \
             several lines, which makes it taller than the two nodes are| B",
        );
        let e = &f.edges[0];
        let (_, h) = edge_label_size(e.label.as_deref().unwrap(), false, Font::default());
        assert!(h > f.nodes[0].height);
        assert!((f.height - (h + 2.0 * MARGIN)).abs() < 1e-6, "{}", f.height);
    }

    #[test]
    fn bounds_include_text_outside_its_shape() {
        // mermaid's viewBox is `0.5 -15.04 110.36 334.32`.
        let f = flowchart(
            "flowchart TD\n a((one<br>two<br>three<br>four<br>five)) --> \
             b{{x<br>y}} --> c{a<br>b<br>c}",
        );
        assert!((f.origin_y + 15.04).abs() < 0.1, "{}", f.origin_y);
        assert!((f.height - 334.32).abs() < 0.1, "{}", f.height);
    }

    #[test]
    fn subgraphs_fit_their_titles() {
        let f = flowchart(
            "flowchart TD\n subgraph one [\"Authentication and user management service\"]\n \
             a\n end",
        );
        assert!((f.clusters[0].width - 375.3).abs() < 0.1);
        assert!((f.width - 391.3).abs() < 0.1, "{}", f.width);
    }

    #[test]
    fn simple_chain_matches_mermaid_coordinates() {
        // mermaid renders `A[Start] --> B[Middle] --> C[End]` with all three
        // nodes centred on x=64.43 at y=32.5/131.5/230.5, viewBox 128.86x263.
        let f = flowchart("flowchart TD\n A[Start] --> B[Middle] --> C[End]");
        assert_eq!(f.nodes.len(), 3);
        let approx = |a: f64, b: f64| (a - b).abs() < 0.5;
        for n in &f.nodes {
            assert!(approx(n.cx, 64.43), "cx={} expected ~64.43", n.cx);
        }
        assert!(approx(f.nodes[0].cy, 32.5), "{}", f.nodes[0].cy);
        assert!(approx(f.nodes[1].cy, 131.5), "{}", f.nodes[1].cy);
        assert!(approx(f.nodes[2].cy, 230.5), "{}", f.nodes[2].cy);
        assert!(
            approx(f.width, 128.86) && approx(f.height, 263.0),
            "{}x{}",
            f.width,
            f.height
        );
    }

    #[test]
    fn self_loops_run_through_hidden_points() {
        let f = flowchart("flowchart TD\n A <-->|retry| A\n A --> B");
        let ids: Vec<&str> = f.edges.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "A-cyclic-special-1",
                "A-cyclic-special-mid",
                "A-cyclic-special-2",
                "L_A_B_0"
            ]
        );
        // The first part has the start arrow, the middle the label, and the last
        // the end arrow.
        let (none, point) = (ArrowType::None, ArrowType::Point);
        let arrows: Vec<_> = f
            .edges
            .iter()
            .map(|e| (e.arrow_start, e.arrow_end))
            .collect();
        assert_eq!(arrows[..3], [(point, none), (none, none), (none, point)]);
        let labels: Vec<_> = f.edges.iter().map(|e| e.label.as_deref()).collect();
        assert_eq!(labels, [None, Some("retry"), None, None]);
        let points = f.nodes.iter().filter(|n| n.shape == NodeShape::LoopPoint);
        assert_eq!(points.count(), 2);
    }

    #[test]
    fn a_nodes_last_self_loop_replaces_the_others() {
        let f = flowchart("flowchart TD\n A -->|one| A\n A -->|two| A");
        assert_eq!(f.edges.len(), 3);
        assert_eq!(f.edges[1].label.as_deref(), Some("two"));
    }

    #[test]
    fn edges_stop_at_the_subgraph_they_name() {
        let f =
            flowchart("flowchart TB\n subgraph S\n a --> b\n end\n x --> S\n y --> b\n S --> z");
        let s = &f.clusters[0];
        let edge = |id: &str| f.edges.iter().find(|e| e.id == id).unwrap();
        let on_border = |(x, y): (f64, f64)| {
            let (dx, dy) = ((x - s.cx).abs(), (y - s.cy).abs());
            let (w, h) = (s.width / 2.0, s.height / 2.0);
            (dx - w).abs() < 1e-6 && dy <= h + 1e-6 || (dy - h).abs() < 1e-6 && dx <= w + 1e-6
        };
        let into = edge("L_x_S_0").cut.as_ref().unwrap();
        assert!(on_border(*into.last().unwrap()), "{into:?}");
        let out = edge("L_S_z_0").cut.as_ref().unwrap();
        assert!(on_border(out[0]), "{out:?}");
        assert!(edge("L_y_b_0").cut.is_none());
    }

    #[test]
    fn odd_subgraph_graphs_lay_out() {
        for src in [
            // Containing each other, or themselves (errors in mermaid).
            "subgraph A\n B\n end\n subgraph B\n A\n end\n A --> B",
            "subgraph A\n A\n end\n A --> A",
            // Two with one id.
            "subgraph A\n x\n end\n subgraph A\n y\n end\n x --> A\n A --> A",
            // Empty ones, and one that is not closed.
            "subgraph A\n end\n A --> A\n A --> b",
            "subgraph A\n x --> y\n A --> x",
            // An edge between a subgraph and one inside it.
            "subgraph A\n subgraph B\n x\n end\n end\n A --> B\n B --> A\n A --> x",
            // One inside another with its id, directly or not.
            "subgraph A\n subgraph A\n x --> y\n end\n end",
            "subgraph A[One]\n subgraph A[Two]\n x\n end\n end\n A --> x",
            "subgraph A\n x\n end\n subgraph A\n A --> y\n end",
            "subgraph A\n x\n end\n subgraph B\n A --> y\n end\n subgraph A\n B\n end",
            "subgraph A\n subgraph B\n subgraph A\n x\n end\n end\n end\n B --> A",
        ] {
            for layout in ["dagre", "elk"] {
                for look in ["classic", "handDrawn"] {
                    let config = format!("---\nconfig:\n  layout: {layout}\n  look: {look}\n---\n");
                    let svg = crate::render_to_svg(&format!("{config}flowchart TB\n {src}"));
                    let svg = svg.unwrap();
                    // (Past the stylesheet, whose animations are `infinite`.)
                    let (_, drawn) = svg.split_once("</style>").unwrap();
                    assert!(!drawn.contains("NaN") && !drawn.contains("inf"), "{src}");
                }
            }
        }
    }

    #[test]
    fn edges_into_separate_subgraphs_are_kept() {
        for src in [
            // corpus/flowchart/mermaid/flowchart-v2_084.mmd: `bsub` is re-pointed
            // into `esub`, which nothing else connects to.
            "a\n subgraph bsub\n subgraph dsub\n da\n end\n subgraph esub\n subgraph gsub\n \
             ga\n end\n end\n end\n bsub --> a\n da --> a",
            "a\n subgraph b\n subgraph c\n x\n end\n subgraph d\n y\n end\n end\n \
             a --> b\n b --> a\n x --> a\n b --> b",
        ] {
            let source = format!("flowchart TB\n {src}");
            let Diagram::Flowchart(chart) = parser::parse(&source).unwrap() else {
                unreachable!()
            };
            let mut want: Vec<String> = split_self_loops(&chart)
                .0
                .edges
                .into_iter()
                .filter_map(|e| e.id)
                .collect();
            let mut got: Vec<String> = flowchart(&source).edges.into_iter().map(|e| e.id).collect();
            want.sort();
            got.sort();
            assert_eq!(got, want, "{src}");
        }
    }
}
