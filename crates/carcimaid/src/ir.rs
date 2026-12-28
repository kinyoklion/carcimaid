//! The intermediate representation: a layout-independent description of a
//! parsed diagram. Parsing produces an [`Diagram`]; layout consumes it.

/// A parsed mermaid diagram. One variant per supported diagram type; new
/// diagram types are added as variants so the layout/render stages can
/// exhaustively dispatch on them.
#[derive(Debug, Clone, PartialEq)]
pub enum Diagram {
    /// `flowchart` / `graph` diagrams.
    Flowchart(Flowchart),
    /// `sequenceDiagram` diagrams.
    Sequence(SequenceDiagram),
    /// `classDiagram` / `classDiagram-v2` diagrams.
    Class(ClassDiagram),
    /// `stateDiagram` / `stateDiagram-v2` diagrams.
    State(StateDiagram),
    /// `gitGraph` diagrams.
    Git(GitDiagram),
    /// `erDiagram` diagrams.
    Er(ErDiagram),
    /// `xychart` / `xychart-beta` diagrams.
    XyChart(XyChart),
    /// `gantt` charts.
    Gantt(Gantt),
    /// `block` / `block-beta` diagrams.
    Block(BlockDiagram),
    /// `requirementDiagram` diagrams.
    Requirement(RequirementDiagram),
    /// `treemap` / `treemap-beta` diagrams.
    Treemap(Treemap),
    /// `mindmap` diagrams.
    Mindmap(Mindmap),
    Architecture(Architecture),
    /// `timeline` diagrams.
    Timeline(Timeline),
    /// `quadrantChart` diagrams.
    Quadrant(QuadrantChart),
    /// `radar-beta` charts.
    Radar(Radar),
    /// `pie` charts.
    Pie(PieChart),
    /// `kanban` boards.
    Kanban(Kanban),
    /// `sankey` / `sankey-beta` diagrams.
    Sankey(Sankey),
    /// `journey` diagrams (user journeys).
    Journey(Journey),
    /// C4 diagrams (`C4Context`, `C4Container`, `C4Component`, `C4Dynamic`,
    /// `C4Deployment`).
    C4(C4Diagram),
    /// `packet` / `packet-beta` diagrams.
    Packet(PacketDiagram),
    /// `venn-beta` diagrams.
    Venn(VennDiagram),
    /// `ishikawa` / `ishikawa-beta` (fishbone) diagrams.
    Ishikawa(IshikawaDiagram),
    /// `treeView-beta` diagrams.
    TreeView(TreeViewDiagram),
    /// Wardley maps (`wardley-beta`).
    Wardley(WardleyDiagram),
    /// Event models (`eventmodeling`).
    EventModel(EventModel),
    /// ZenUML sequence diagrams (`zenuml`).
    Zenuml(ZenumlDiagram),
}

impl Diagram {
    /// Apply a fallback colour [`Theme`] chosen by the caller. This is a
    /// *default*, not an override: callers are expected to invoke it only when
    /// the source did not select a theme itself (see
    /// [`crate::render_to_svg_with`]).
    ///
    /// Honoured for every diagram type carcimaid renders.
    pub fn set_default_theme(&mut self, theme: Theme) {
        match self {
            Diagram::Class(c) => c.theme = theme,
            Diagram::State(d) => d.theme = theme,
            Diagram::Git(g) => g.theme = theme,
            Diagram::Er(e) => e.theme = theme,
            Diagram::XyChart(x) => x.theme = theme,
            Diagram::Block(b) => b.theme = theme,
            Diagram::Requirement(r) => r.theme = theme,
            Diagram::Treemap(t) => t.theme = theme,
            Diagram::Mindmap(m) => m.theme = theme,
            Diagram::Architecture(a) => a.theme = theme,
            Diagram::Timeline(t) => t.theme = theme,
            // A theme the configuration names wins over the caller's default.
            Diagram::Flowchart(f) => {
                if !f.theme_explicit {
                    f.theme = theme;
                }
            }
            Diagram::Sequence(s) => {
                if !s.theme_explicit {
                    s.theme = theme;
                }
            }
            Diagram::Gantt(g) => {
                if !g.theme_explicit {
                    g.theme = theme;
                }
            }
            Diagram::Quadrant(q) => {
                if !q.theme_explicit {
                    q.theme = theme;
                }
            }
            Diagram::Radar(r) => {
                if !r.theme_explicit {
                    r.theme = theme;
                }
            }
            Diagram::Pie(p) => {
                if !p.theme_explicit {
                    p.theme = theme;
                }
            }
            Diagram::Kanban(k) => {
                if !k.theme_explicit {
                    k.theme = theme;
                }
            }
            Diagram::Sankey(d) => {
                if !d.theme_explicit {
                    d.theme = theme;
                }
            }
            Diagram::Journey(j) => {
                if !j.theme_explicit {
                    j.theme = theme;
                }
            }
            Diagram::C4(c) => {
                if !c.theme_explicit {
                    c.theme = theme;
                }
            }
            Diagram::Packet(p) => {
                if !p.theme_explicit {
                    p.theme = theme;
                }
            }
            Diagram::Venn(v) => {
                if !v.theme_explicit {
                    v.theme = theme;
                }
            }
            Diagram::Ishikawa(d) => {
                if !d.theme_explicit {
                    d.theme = theme;
                }
            }
            Diagram::TreeView(d) => {
                if !d.theme_explicit {
                    d.theme = theme;
                }
            }
            Diagram::Wardley(d) => {
                if !d.theme_explicit {
                    d.theme = theme;
                }
            }
            Diagram::EventModel(d) => {
                if !d.theme_explicit {
                    d.theme = theme;
                }
            }
            // ZenUML draws in its own fixed colours, whatever the theme.
            Diagram::Zenuml(_) => {}
        }
    }
}

/// Flow direction, mirroring mermaid's `TD`/`TB`/`BT`/`LR`/`RL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Top to bottom (mermaid `TD`/`TB`). The mermaid default.
    #[default]
    TopBottom,
    /// Bottom to top (`BT`).
    BottomTop,
    /// Left to right (`LR`).
    LeftRight,
    /// Right to left (`RL`).
    RightLeft,
}

/// The visual "look" of a diagram (mermaid frontmatter `look:`). Selects the
/// rough.js roughness used when rendering node shapes through `roughr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    /// mermaid's default clean look — rough.js roughness `0` (deterministic
    /// fill path = the exact shape vertices).
    #[default]
    Classic,
    /// The hand-drawn look — rough.js roughness `0.7`.
    HandDrawn,
}

impl Look {
    /// The rough.js `roughness` option for this look.
    pub fn roughness(self) -> f64 {
        match self {
            Look::Classic => 0.0,
            Look::HandDrawn => 0.7,
        }
    }
}

/// The layout engine a flowchart is laid out with (mermaid `config.layout`).
///
/// mermaid ships two layered layout engines for flowcharts: dagre (the
/// default) and ELK's `layered` algorithm (`layout: elk`, or the
/// `flowchart-elk` header). They produce different geometry *and* a different
/// SVG DOM, so the choice is carried through layout into rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutEngine {
    /// dagre — mermaid's default (`layout: dagre`).
    #[default]
    Dagre,
    /// ELK layered (`layout: elk`), see [`crate::layout::elk`].
    Elk,
}

/// ELK cycle-breaking strategy (`config.elk.cycleBreakingStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ElkCycleBreaking {
    /// ELK's default: Eades' greedy heuristic, ties broken by a seeded RNG.
    #[default]
    Greedy,
    /// Reverse the edges a depth-first search finds leading back.
    DepthFirst,
    /// Reverse every edge that points against the model (definition) order.
    ModelOrder,
    /// Like greedy, with ties broken by model order.
    GreedyModelOrder,
}

/// How much ELK respects the order nodes and edges are declared in
/// (`config.elk.considerModelOrder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ElkModelOrder {
    /// Order freely.
    None,
    /// Start from the declared order of nodes and edges, mermaid's default.
    #[default]
    NodesAndEdges,
    /// Prefer the declared order of edges where the two conflict.
    PreferEdges,
    /// Prefer the declared order of nodes where the two conflict.
    PreferNodes,
}

/// The `config.elk` options mermaid forwards to ELK.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ElkOptions {
    /// `mergeEdges`: edges into/out of a node share one port per side.
    pub merge_edges: bool,
    /// `cycleBreakingStrategy`.
    pub cycle_breaking: ElkCycleBreaking,
    /// `considerModelOrder`.
    pub model_order: ElkModelOrder,
    /// `forceNodeModelOrder`: never reorder nodes within a layer.
    pub force_node_model_order: bool,
}

/// The colour theme of a diagram (mermaid frontmatter `config.theme`). Selects
/// the [`Palette`] the renderer paints node/cluster/edge colours from. Defaults
/// to [`Theme::Default`] (mermaid's built-in default theme).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// mermaid's built-in default theme (purple nodes on white).
    #[default]
    Default,
    /// `theme: base` — the light beige/amber base theme.
    Base,
    /// `theme: forest` — greens.
    Forest,
    /// `theme: dark` — light-on-dark greys.
    Dark,
    /// `theme: neutral` — greyscale.
    Neutral,
}

/// The concrete colours a theme paints. The renderer pulls every default node,
/// cluster, edge, marker and text colour from here so a diagram's `config.theme`
/// selects mermaid's matching palette. Inline `classDef`/`style` colours still
/// win (they are emitted as inline `style` attributes, which override these
/// theme defaults) — only the *defaults* change per theme.
///
/// Values are the exact strings mermaid emits, probed from the mermaid CLI per
/// theme (`node fill/stroke`, `cluster fill/stroke`, `lineColor`, node text
/// colour and edge-label background). `line_color` is the form used in shape
/// presentation attributes (e.g. `#333333`); `line_color_css` is the (possibly
/// abbreviated) form mermaid writes into the `<style>` block (e.g. `#333`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette<'a> {
    /// Node shape fill (mermaid `mainBkg`/`nodeBkg`).
    pub node_bkg: &'a str,
    /// Node shape border (mermaid `nodeBorder`).
    pub node_border: &'a str,
    /// Cluster (subgraph) rect fill.
    pub cluster_bkg: &'a str,
    /// Cluster (subgraph) rect border.
    pub cluster_border: &'a str,
    /// Line/marker/fork colour, in shape presentation-attribute form.
    pub line_color: &'a str,
    /// Line/marker colour as mermaid writes it into the `<style>` block.
    pub line_color_css: &'a str,
    /// Node/label text colour (and the root `fill`), for the `<style>` block.
    pub text_color: &'a str,
    /// Edge-label background colour, for the `<style>` block.
    pub edge_label_bg: &'a str,
    /// The two `<stop>` colours of the `<linearGradient id="…-gradient">` that
    /// mermaid appends to the SVG for every *non-default* theme (used by the neo
    /// look's gradient stroke). `None` for the default theme, which emits no
    /// gradient element — matching mermaid and keeping default output identical.
    pub gradient_stops: Option<(&'a str, &'a str)>,
}

impl Theme {
    /// The [`Palette`] for this theme (colours probed from the mermaid CLI).
    pub fn palette(self) -> Palette<'static> {
        match self {
            // Default palette = the values carcimaid hardcoded before theme
            // support, so default-theme output stays byte-identical.
            Theme::Default => Palette {
                node_bkg: "#ECECFF",
                node_border: "#9370DB",
                cluster_bkg: "#ffffde",
                cluster_border: "#aaaa33",
                line_color: "#333333",
                line_color_css: "#333",
                text_color: "#333",
                edge_label_bg: "rgba(232,232,232,0.8)",
                gradient_stops: None,
            },
            Theme::Base => Palette {
                node_bkg: "#fff4dd",
                node_border: "hsl(40.5882352941, 60%, 83.3333333333%)",
                cluster_bkg: "hsl(220.5882352941, 100%, 98.3333333333%)",
                cluster_border: "hsl(220.5882352941, 60%, 88.3333333333%)",
                line_color: "#0b0b0b",
                line_color_css: "#0b0b0b",
                text_color: "#333",
                edge_label_bg: "hsl(-79.4117647059, 100%, 93.3333333333%)",
                gradient_stops: Some((
                    "hsl(40.5882352941, 60%, 83.3333333333%)",
                    "hsl(-79.4117647059, 60%, 83.3333333333%)",
                )),
            },
            Theme::Forest => Palette {
                node_bkg: "#cde498",
                node_border: "#13540c",
                cluster_bkg: "#cdffb2",
                cluster_border: "#6eaa49",
                line_color: "#000000",
                line_color_css: "#000000",
                text_color: "#000000",
                edge_label_bg: "#e8e8e8",
                gradient_stops: Some((
                    "hsl(78.1578947368, 18.4615384615%, 64.5098039216%)",
                    "hsl(98.961038961, 60%, 74.9019607843%)",
                )),
            },
            Theme::Dark => Palette {
                node_bkg: "#1f2020",
                node_border: "#ccc",
                cluster_bkg: "hsl(180, 1.5873015873%, 28.3529411765%)",
                cluster_border: "rgba(255, 255, 255, 0.25)",
                line_color: "lightgrey",
                line_color_css: "lightgrey",
                text_color: "#ccc",
                edge_label_bg: "hsl(0, 0%, 34.4117647059%)",
                gradient_stops: Some(("#cccccc", "hsl(180, 0%, 18.3529411765%)")),
            },
            Theme::Neutral => Palette {
                node_bkg: "#eee",
                node_border: "#999",
                cluster_bkg: "hsl(0, 0%, 98.9215686275%)",
                cluster_border: "#707070",
                line_color: "#666",
                line_color_css: "#666",
                text_color: "#000000",
                edge_label_bg: "white",
                gradient_stops: Some(("hsl(0, 0%, 83.3333333333%)", "hsl(0, 0%, 88.9215686275%)")),
            },
        }
    }

    /// The [`SeqPalette`] for this theme (sequence-diagram colours probed from
    /// the mermaid CLI). Distinct from [`Theme::palette`] because mermaid's
    /// sequence renderer draws from a different set of theme variables.
    pub fn seq_palette(self) -> SeqPalette {
        match self {
            // Default = the values the sequence `<style>` hardcoded before theme
            // support, so default-theme output stays byte-identical.
            Theme::Default => SeqPalette {
                text_color: "#333",
                actor_border: "#9370DB",
                actor_bkg: "#ECECFF",
                content_text: "black",
                signal_color: "#333",
                label_border: "#9370DB",
                note_border: "#aaaa33",
                note_bkg: "#fff5ad",
                note_text: "black",
                activation_bkg: "#f4f4f4",
                activation_border: "#666",
                seq_num_fill: "white",
            },
            Theme::Base => SeqPalette {
                text_color: "#333",
                actor_border: "hsl(40.5882352941, 60%, 83.3333333333%)",
                actor_bkg: "#fff4dd",
                content_text: "#333",
                signal_color: "#333",
                label_border: "hsl(40.5882352941, 60%, 83.3333333333%)",
                note_border: "hsl(52.6829268293, 60%, 73.9215686275%)",
                note_bkg: "#fff5ad",
                note_text: "#333",
                activation_bkg: "hsl(-79.4117647059, 100%, 93.3333333333%)",
                activation_border: "hsl(-79.4117647059, 100%, 83.3333333333%)",
                seq_num_fill: "#f4f4f4",
            },
            Theme::Forest => SeqPalette {
                text_color: "#000000",
                actor_border: "hsl(78.1578947368, 58.4615384615%, 54.5098039216%)",
                actor_bkg: "#cde498",
                content_text: "black",
                signal_color: "#333",
                label_border: "#326932",
                note_border: "#6eaa49",
                note_bkg: "#fff5ad",
                note_text: "black",
                activation_bkg: "#f4f4f4",
                activation_border: "#666",
                seq_num_fill: "white",
            },
            Theme::Dark => SeqPalette {
                text_color: "#ccc",
                actor_border: "#ccc",
                actor_bkg: "#1f2020",
                content_text: "lightgrey",
                signal_color: "lightgrey",
                label_border: "#ccc",
                note_border: "hsl(180, 0%, 18.3529411765%)",
                note_bkg: "hsl(180, 1.5873015873%, 28.3529411765%)",
                note_text: "rgb(183.8476190475, 181.5523809523, 181.5523809523)",
                activation_bkg: "hsl(180, 1.5873015873%, 28.3529411765%)",
                activation_border: "#ccc",
                seq_num_fill: "black",
            },
            Theme::Neutral => SeqPalette {
                text_color: "#000000",
                actor_border: "hsl(0, 0%, 83%)",
                actor_bkg: "#eee",
                content_text: "#333",
                signal_color: "#333",
                label_border: "hsl(0, 0%, 83%)",
                note_border: "#999",
                note_bkg: "#666",
                note_text: "#fff",
                activation_bkg: "#f4f4f4",
                activation_border: "#666",
                seq_num_fill: "white",
            },
        }
    }
}

/// The concrete colours a theme paints into a **sequence** diagram's `<style>`
/// block. mermaid's sequence renderer emits fixed presentation attributes on the
/// shapes (e.g. `fill="#eaeaea"` on actor boxes) that its themed stylesheet then
/// overrides — the values here are those stylesheet colours, probed per theme
/// from the mermaid CLI. Because carcimaid mirrors those same presentation
/// attributes (and the structural comparator ignores `<style>` text), changing
/// this palette repaints the diagram visually without affecting compliance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeqPalette {
    /// Root text `fill` (`#my-svg{…;fill:…}`).
    pub text_color: &'static str,
    /// Actor box / lifeline stroke (`actorBorder`, `actorLineColor`).
    pub actor_border: &'static str,
    /// Actor box / label box / actor-glyph fill (`actorBkg`).
    pub actor_bkg: &'static str,
    /// Actor, label, loop and section text `fill`.
    pub content_text: &'static str,
    /// Message lines, arrowheads, crosshead, message text and sequence-number
    /// text (`signalColor`/`signalTextColor`).
    pub signal_color: &'static str,
    /// Label-box border and loop-line stroke/fill (`labelBoxBorderColor`).
    pub label_border: &'static str,
    /// Note border (`noteBorderColor`).
    pub note_border: &'static str,
    /// Note fill (`noteBkgColor`).
    pub note_bkg: &'static str,
    /// Note text `fill` (`noteTextColor`).
    pub note_text: &'static str,
    /// Activation-bar fill (`activationBkgColor`).
    pub activation_bkg: &'static str,
    /// Activation-bar stroke (`activationBorderColor`).
    pub activation_border: &'static str,
    /// Sequence-number circle fill (`sequenceNumberColor`).
    pub seq_num_fill: &'static str,
}

/// A flowchart: a directed graph of [`Node`]s connected by [`Edge`]s, with
/// optional [`Subgraph`] groupings.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Flowchart {
    pub direction: Direction,
    /// Visual look (`look:` frontmatter). Selects rough.js roughness; defaults
    /// to [`Look::Classic`]. Parsed from the top-level `config.look` key.
    pub look: Look,
    /// Colour theme (`config.theme` frontmatter). Selects the [`Palette`];
    /// defaults to [`Theme::Default`].
    pub theme: Theme,
    /// Whether the diagram's own configuration names the theme (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, in source order. See
    /// [`crate::theme::ThemeVariables`].
    pub theme_variables: Vec<(String, String)>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub subgraphs: Vec<Subgraph>,
    /// Visible diagram title (from YAML frontmatter `title:`) — rendered as a
    /// `<text class="flowchartTitleText">` above the diagram.
    pub title: Option<String>,
    /// Accessibility title (`accTitle:`) — rendered as `<title>`.
    pub acc_title: Option<String>,
    /// Accessibility description (`accDescr:`/`accDescr { … }`) — as `<desc>`.
    pub acc_descr: Option<String>,
    /// `classDef <name> <props>` definitions: name → CSS declarations (`k:v`).
    pub class_defs: std::collections::HashMap<String, Vec<String>>,
    /// `linkStyle default <props>` declarations — applied to every edge (before
    /// any per-index [`Edge::link_style`]), with no `fill:none` of their own.
    pub link_style_default: Vec<String>,
    /// `config.flowchart.nodeSpacing` from YAML frontmatter → dagre `nodesep`
    /// (space between nodes in the same rank). `None` = mermaid default (50).
    pub node_spacing: Option<f64>,
    /// `config.flowchart.rankSpacing` from YAML frontmatter → dagre `ranksep`
    /// (space between ranks). `None` = mermaid default (50).
    pub rank_spacing: Option<f64>,
    /// Layout engine (`config.layout`, or the `flowchart-elk` header).
    pub layout: LayoutEngine,
    /// ELK options (`config.elk`), used when [`Flowchart::layout`] is ELK.
    pub elk: ElkOptions,
}

impl Flowchart {
    /// Index of the node with the given id, if present.
    pub fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// The id mermaid gives an edge without one of its own, `L_<from>_<to>_<n>`,
    /// where `earlier` are the edges before it. The first edge between two nodes
    /// is number 0, and each repeat `existing + 1` (so 0, 2, 3, …).
    pub fn default_edge_id(&self, from: usize, to: usize, earlier: &[Edge]) -> String {
        let ids = |from: usize, to: usize| (&self.nodes[from].id, &self.nodes[to].id);
        let (a, b) = ids(from, to);
        let repeats = earlier.iter().filter(|e| ids(e.from, e.to) == (a, b));
        let n = match repeats.count() {
            0 => 0,
            n => n + 1,
        };
        format!("L_{a}_{b}_{n}")
    }
}

/// A `subgraph … end` grouping (rendered as a dagre cluster). Membership is
/// recorded on each [`Node`] via [`Node::subgraph`]; nesting via [`Subgraph::parent`].
#[derive(Debug, Clone, PartialEq)]
pub struct Subgraph {
    /// Identifier (from `subgraph id[title]`, else derived from the title).
    pub id: String,
    /// Display title.
    pub title: String,
    /// Whether the title is a markdown string (``"`**bold**`"``).
    pub markdown: bool,
    /// Index into [`Flowchart::subgraphs`] of the enclosing subgraph, if nested.
    pub parent: Option<usize>,
    /// Explicit `direction` set inside the subgraph. `None` means mermaid picks
    /// one transposed from the parent (only for subgraphs it lays out separately).
    pub direction: Option<Direction>,
    /// Class names applied to the subgraph (`class`/`classDef`).
    pub classes: Vec<String>,
    /// Direct style declarations (`style <id> <props>`), as `k:v` strings.
    pub styles: Vec<String>,
}

/// The outline shape of a flowchart node, selected by mermaid's bracket syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NodeShape {
    /// One of the two hidden points mermaid routes a self-loop through.
    LoopPoint,
    /// `A[text]` — rectangle. The default when an id appears bare.
    #[default]
    Rectangle,
    /// `A(text)` — rounded rectangle.
    RoundedRectangle,
    /// `A{text}` — rhombus / decision.
    Rhombus,
    /// `A((text))` — circle.
    Circle,
    /// `A([text])` — stadium / pill.
    Stadium,
    /// `A{{text}}` — hexagon.
    Hexagon,
    /// `A[[text]]` — subroutine (rectangle with side bars).
    Subroutine,
    /// `A[/text/]` — parallelogram leaning right.
    Parallelogram,
    /// `A[\text\]` — parallelogram leaning left.
    LeanLeft,
    /// `A[/text\]` — trapezoid.
    Trapezoid,
    /// `A[\text/]` — inverted trapezoid.
    InvTrapezoid,
    /// `A[(text)]` — cylinder / database (rendered approximately for now).
    Cylinder,
    /// `@{shape: datastore}` — the open-ended data-store symbol: a plain
    /// rectangle drawn with only its top and bottom edges (via a
    /// `stroke-dasharray` of its own width/height). Distinct from [`Cylinder`].
    DataStore,
    /// `A>text]` — the "odd"/flag shape (a rectangle with a notched left edge).
    /// mermaid draws it as a bezier `<path>`; we approximate it as a rectangle.
    Odd,
    /// `@{shape: sm-circ}` — a small fixed-radius (r=7) filled start circle,
    /// rendered without a label.
    SmallCircle,
    /// `@{shape: dbl-circ}` — a double circle (outer + inner, gap 5).
    DoubleCircle,
    /// `@{shape: div-rect}` — a rectangle with a divider line near the top.
    DividedRect,
    /// `@{shape: lin-rect}` — a lined/shaded process (rect with a left bar).
    LinedProcess,
    /// `@{shape: win-pane}` — a window pane (rect split into quadrants).
    WindowPane,
    /// `@{shape: st-rect}` — stacked rectangles (offset outlines behind a rect).
    StackedRect,
    /// `@{shape: notch-rect}` (card) — a rectangle with a notched top-left corner.
    /// Rendered as an exact `<polygon>` (matches mermaid's insertPolygonShape).
    NotchedRect,
    /// `@{shape: notch-pent}` (trapezoidalPentagon) — a pentagon (loop limit).
    NotchedPentagon,
    /// `@{shape: tri}` (triangle) — an upward triangle (extract).
    Triangle,
    /// `@{shape: flip-tri}` (flippedTriangle) — a downward triangle.
    FlippedTriangle,
    /// `@{shape: sl-rect}` (slopedRect) — a rectangle with a sloped top edge.
    SlopedRect,
    /// `@{shape: curv-trap}` (curvedTrapezoid) — a display shape (rounded right).
    CurvedTrapezoid,
    /// `@{shape: f-circ}` (filledCircle) — a small (r=7) solid junction circle.
    FilledCircle,
    /// `@{shape: fr-circ}` (stateEnd) — a framed stop circle (outer + filled inner).
    FramedCircle,
    /// `@{shape: cross-circ}` (crossedCircle) — a circle with an X through it.
    CrossedCircle,
    /// `@{shape: delay}` (halfRoundedRectangle) — rectangle with a rounded right end.
    Delay,
    /// `@{shape: doc}` (waveEdgedRectangle) — a document (wavy bottom edge).
    Document,
    /// `@{shape: docs}` (multiWaveEdgedRectangle) — stacked documents.
    Documents,
    /// `@{shape: lin-doc}` (linedWaveEdgedRect) — a document with a left line.
    LinedDocument,
    /// `@{shape: tag-doc}` (taggedWaveEdgedRectangle) — a document with a corner tag.
    TaggedDocument,
    /// `@{shape: tag-rect}` (taggedRect) — a rectangle with a folded corner tag.
    TaggedRect,
    /// `@{shape: bow-rect}` (bowTieRect) — a rectangle with concave (bow-tie) sides.
    BowTieRect,
    /// `@{shape: flag}` (waveRectangle) — a paper-tape shape (wavy top and bottom).
    WaveRect,
    /// `@{shape: h-cyl}` (tiltedCylinder) — a horizontal cylinder.
    HorizontalCylinder,
    /// `@{shape: lin-cyl}` (linedCylinder) — a lined/disk cylinder.
    LinedCylinder,
    /// `@{shape: fork}` (forkJoin) — a thin filled fork/join bar.
    Fork,
    /// `@{shape: text}` — a borderless text block (rect with class "text").
    TextBlock,
    /// `@{shape: bang}` — an explosion/bang callout.
    Bang,
    /// `@{shape: cloud}` — a cloud.
    Cloud,
    /// `@{shape: hourglass}` (collate) — an hourglass (two triangles).
    Hourglass,
    /// `@{shape: bolt}` (com-link) — a lightning bolt.
    LightningBolt,
    /// `@{shape: brace}` (comment) — a left curly brace.
    BraceLeft,
    /// `@{shape: brace-r}` — a right curly brace.
    BraceRight,
    /// `@{shape: braces}` — curly braces on both sides.
    Braces,
}

/// A flowchart node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    /// The identifier used in the source (e.g. `A`).
    pub id: String,
    /// Display text. Defaults to the id when no label is given.
    pub label: String,
    /// Whether the label is a markdown string (``"`**bold**`"``).
    pub markdown: bool,
    pub shape: NodeShape,
    /// Index into [`Flowchart::subgraphs`] of the subgraph this node belongs to,
    /// if any (the subgraph in whose block the node first appeared).
    pub subgraph: Option<usize>,
    /// Class names applied to the node (`class`/`classDef`/`:::`).
    pub classes: Vec<String>,
    /// Direct style declarations (`style <id> <props>`), as `k:v` strings.
    pub styles: Vec<String>,
    /// When this "node" is actually a reference to a subgraph used as an edge
    /// endpoint (`X --> Y` where `X`/`Y` are subgraph names), the index of that
    /// subgraph. Such nodes are not rendered; the edge attaches to the cluster.
    pub subgraph_ref: Option<usize>,
    /// What a `click` statement attached to the node.
    pub click: NodeClick,
    /// The icon or image the node shows instead of its shape (`@{ icon: … }`,
    /// `@{ img: … }`).
    pub asset: Option<Box<Asset>>,
}

/// The icon or image of a node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Asset {
    /// `icon:` — an icon's name (`pack:name`).
    pub icon: Option<String>,
    /// `form:` — the outline drawn around an icon.
    pub form: IconForm,
    /// `img:` — an image's URL. A node with both shows the image.
    pub img: Option<String>,
    /// `pos: t` — the label goes above rather than below.
    pub label_on_top: bool,
    /// `w:` and `h:`.
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// `constraint: on` — keep an image's aspect ratio.
    pub constrained: bool,
}

/// The outline around an icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconForm {
    /// No outline.
    #[default]
    Plain,
    Square,
    Rounded,
    Circle,
}

/// The parts of a node's `click` statements that are drawn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeClick {
    /// Link URL; the node is wrapped in an `<a>` when set.
    pub link: Option<String>,
    /// The link's target (`_blank`, `_self`, `_parent`, `_top`), if given.
    pub target: Option<String>,
    /// Tooltip, drawn as the node group's `title` (with or without a link).
    pub tooltip: Option<String>,
}

/// The line style of an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EdgeStyle {
    /// `-->` / `---` solid line.
    #[default]
    Solid,
    /// `-.->` dotted line.
    Dotted,
    /// `==>` thick line.
    Thick,
    /// `~~~` — takes part in the layout, but is not drawn.
    Invisible,
}

/// How an edge's line bends through its waypoints: a d3 curve, or mermaid's own
/// `rounded`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    #[default]
    Basis,
    BumpX,
    BumpY,
    Cardinal,
    CatmullRom,
    Linear,
    MonotoneX,
    MonotoneY,
    Natural,
    Rounded,
    Step,
    StepAfter,
    StepBefore,
}

/// The speed of an edge's moving dashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeAnimation {
    Fast,
    Slow,
}

/// An arrowhead type at an edge end (mermaid's `>` / `x` / `o`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArrowType {
    /// No arrowhead (open end).
    #[default]
    None,
    /// `>` — the standard triangular arrow (`pointEnd`/`pointStart`).
    Point,
    /// `x` — a cross (`crossEnd`/`crossStart`).
    Cross,
    /// `o` — a circle (`circleEnd`/`circleStart`).
    Circle,
}

/// A directed (or plain) connection between two nodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Edge {
    /// Index into [`Flowchart::nodes`].
    pub from: usize,
    /// Index into [`Flowchart::nodes`].
    pub to: usize,
    /// Optional text label on the edge (`A -->|label| B` or `A -- label --> B`).
    pub label: Option<String>,
    /// Whether the label is a markdown string (``"`**bold**`"``).
    pub markdown: bool,
    pub style: EdgeStyle,
    /// Arrowhead at the `from` end (`<--`, `x--`, `o--`).
    pub arrow_start: ArrowType,
    /// Arrowhead at the `to` end (`-->`, `--x`, `--o`).
    pub arrow_end: ArrowType,
    /// `linkStyle` CSS declarations (`k:v`) applied to this edge.
    pub link_style: Vec<String>,
    /// Rank distance (dagre `minlen`) this edge spans, derived from the number
    /// of dashes/dots: `-->` is 1, `--->` is 2, `---->` is 3, etc. Extra
    /// dashes make an edge span more ranks, stretching the layout.
    pub min_len: usize,
    /// The edge's id: the one it was given (`A id@--> B`), or
    /// [`Flowchart::default_edge_id`] if `None`.
    pub id: Option<String>,
    /// Class names applied to the edge by its id.
    pub classes: Vec<String>,
    /// `id@{ curve: … }`.
    pub curve: Curve,
    /// `id@{ animate: true }` or `id@{ animation: … }`.
    pub animation: Option<EdgeAnimation>,
}

// ---------------------------------------------------------------------------
// Sequence diagrams (`sequenceDiagram`).
// ---------------------------------------------------------------------------

/// A parsed `sequenceDiagram`: an ordered list of [`Participant`]s and a flat,
/// ordered list of [`SeqEvent`]s (messages, notes, block boundaries,
/// activations), mirroring mermaid's linear message model — layout steps
/// vertically through the events in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SequenceDiagram {
    /// Visible title (`title:` line), if any.
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// Participants in first-seen (left-to-right) order.
    pub participants: Vec<Participant>,
    /// Indices of the participants as they were declared (or first used). One
    /// that is given a label later on is in here again. mermaid takes the
    /// neighbours that labels have to fit between from this order.
    pub declared: Vec<usize>,
    /// The ordered event stream.
    pub events: Vec<SeqEvent>,
    /// Participant `box` groupings (a labelled/coloured rect around a run of
    /// participants).
    pub boxes: Vec<SeqBox>,
    pub config: SequenceConfig,
    /// Colour theme (`config.theme` frontmatter, or the caller's default via
    /// [`crate::render_to_svg_with`]). Selects the [`SeqPalette`]; defaults to
    /// [`Theme::Default`].
    pub theme: Theme,
    /// Whether the diagram's own configuration names the theme (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, in source order. See
    /// [`crate::theme::ThemeVariables`].
    pub theme_variables: Vec<(String, String)>,
}

/// The `config.sequence` options carcimaid honours. An init directive can also
/// give them under `config`.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceConfig {
    /// Wrap labels that do not say `wrap:` or `nowrap:` themselves. The parser
    /// has applied this to every `wrap` in the diagram.
    pub wrap: bool,
    /// Draw the participants again at the foot of their lifelines.
    pub mirror_actors: bool,
    /// Number the messages even where `autonumber` does not.
    pub show_sequence_numbers: bool,
    /// Show the participants' link menus at once, instead of on a click.
    pub force_menus: bool,
}

impl Default for SequenceConfig {
    fn default() -> Self {
        SequenceConfig {
            wrap: false,
            mirror_actors: true,
            show_sequence_numbers: false,
            force_menus: false,
        }
    }
}

/// A `box … end` participant grouping.
#[derive(Debug, Clone, PartialEq)]
pub struct SeqBox {
    /// Display name (may be empty).
    pub name: String,
    /// Fill colour (CSS), or `None` for a transparent box.
    pub color: Option<String>,
    /// Wrap the name to the width of the box.
    pub wrap: bool,
}

impl SequenceDiagram {
    /// Index of the participant with id `id`, if declared.
    pub fn participant_index(&self, id: &str) -> Option<usize> {
        self.participants.iter().position(|p| p.id == id)
    }
}

/// What a sequence participant is drawn as: the `participant`/`actor` keyword,
/// or the `type` of its `@{ … }` block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParticipantKind {
    /// A labelled box.
    #[default]
    Participant,
    /// A stick figure.
    Actor,
    /// A circle joined to a bar on its left.
    Boundary,
    /// A circle with an arrowhead on it.
    Control,
    /// An underlined circle.
    Entity,
    /// An upright cylinder.
    Database,
    /// Two stacked boxes.
    Collections,
    /// A cylinder on its side.
    Queue,
}

impl ParticipantKind {
    /// Whether mermaid draws it as a figure with its label below, on top of the
    /// lifelines. The others are drawn behind everything, with their lifeline.
    pub fn is_figure(self) -> bool {
        matches!(
            self,
            ParticipantKind::Actor
                | ParticipantKind::Boundary
                | ParticipantKind::Control
                | ParticipantKind::Entity
        )
    }

    /// The kind mermaid calls `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "participant" => Self::Participant,
            "actor" => Self::Actor,
            "boundary" => Self::Boundary,
            "control" => Self::Control,
            "entity" => Self::Entity,
            "database" => Self::Database,
            "collections" => Self::Collections,
            "queue" => Self::Queue,
            _ => return None,
        })
    }

    /// mermaid's name for the kind (the `data-type` of what it draws).
    pub fn name(self) -> &'static str {
        match self {
            Self::Participant => "participant",
            Self::Actor => "actor",
            Self::Boundary => "boundary",
            Self::Control => "control",
            Self::Entity => "entity",
            Self::Database => "database",
            Self::Collections => "collections",
            Self::Queue => "queue",
        }
    }
}

/// A sequence participant (a lifeline).
#[derive(Debug, Clone, PartialEq)]
pub struct Participant {
    /// The identifier used in messages.
    pub id: String,
    /// Display label (the `as` alias, else the id).
    pub label: String,
    pub kind: ParticipantKind,
    /// Index into [`SequenceDiagram::boxes`] if this participant is inside a
    /// `box … end` grouping.
    pub box_idx: Option<usize>,
    /// `wrap:` on the label, or the `wrap` option — wrap it to the actor width (growing the
    /// box height) rather than widening the box to one line.
    pub wrap: bool,
    /// The entries of the participant's menu (`link`, `links`), as `(label,
    /// URL)`. The URLs are sanitized.
    pub links: Vec<(String, String)>,
    /// The CSS class that `properties` gives it in place of `actor`.
    pub class: Option<String>,
}

/// One entry in the sequence's ordered event stream.
#[derive(Debug, Clone, PartialEq)]
pub enum SeqEvent {
    Message(SeqMessage),
    Note(SeqNote),
    /// Turn a participant's activation bar on (`activate X` or `+` on a message).
    Activate(usize),
    /// Turn a participant's activation bar off (`deactivate X` or `-`).
    Deactivate(usize),
    /// A block boundary (loop/alt/opt/par/critical/break/rect). The linear
    /// start/else/end model matches mermaid's LINETYPE stream.
    Block(BlockBoundary),
    /// `autonumber [start [step]]` / `autonumber off` — shows or hides the
    /// numbers. Messages are counted either way; `start` and `step` change the
    /// count from here on.
    Autonumber {
        visible: bool,
        start: Option<f64>,
        step: Option<f64>,
    },
    /// `create [participant|actor] X` — the participant's box appears at the
    /// next message rather than the top.
    Create(usize),
    /// `destroy X` — the participant's lifeline ends (with an X) at the next
    /// message referencing it.
    Destroy(usize),
}

/// A message (arrow) between two participants.
#[derive(Debug, Clone, PartialEq)]
pub struct SeqMessage {
    /// Index into [`SequenceDiagram::participants`].
    pub from: usize,
    pub to: usize,
    pub text: String,
    pub arrow: SeqArrow,
    /// `+`/`-` activation suffix: activate the target / deactivate the source.
    pub activate: bool,
    pub deactivate: bool,
    /// `()` before the arrow: a central connection (circle) on the source's
    /// lifeline.
    pub central_from: bool,
    /// `()` after the arrow: a central connection on the target's lifeline.
    pub central_to: bool,
    /// `:wrap:`, or the `wrap` option — wrap the label to the arrow, or to the
    /// default participant width if that is more.
    pub wrap: bool,
}

/// A note attached to one or more participants.
#[derive(Debug, Clone, PartialEq)]
pub struct SeqNote {
    pub placement: NotePlacement,
    /// Participant indices the note spans (one for left/right of, one or two
    /// for `over`).
    pub actors: Vec<usize>,
    pub text: String,
    /// `:wrap:`, or the `wrap` option — wrap the text to the note width (vs one
    /// line).
    pub wrap: bool,
}

/// Where a note sits relative to its participant(s).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotePlacement {
    LeftOf,
    RightOf,
    Over,
}

/// A block-construct boundary marker in the event stream.
#[derive(Debug, Clone, PartialEq)]
pub enum BlockBoundary {
    LoopStart(String),
    /// The parser gives this for every `end`; it closes the innermost block.
    LoopEnd,
    AltStart(String),
    AltElse(String),
    AltEnd,
    OptStart(String),
    OptEnd,
    ParStart(String),
    ParAnd(String),
    ParEnd,
    CriticalStart(String),
    CriticalOption(String),
    BreakStart(String),
    /// `rect <color>` … `end` — a coloured background region.
    RectStart(String),
    RectEnd,
}

/// The visual style of a sequence message arrow (line pattern + head shape).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeqArrow {
    /// `->>` — solid line, filled arrowhead.
    SolidArrow,
    /// `-->>` — dotted line, filled arrowhead.
    DottedArrow,
    /// `->` — solid line, open (stick) arrowhead.
    SolidOpen,
    /// `-->` — dotted line, open arrowhead.
    DottedOpen,
    /// `-x` — solid line, cross head.
    SolidCross,
    /// `--x` — dotted line, cross head.
    DottedCross,
    /// `-)` — solid line, open half-arrow (async).
    SolidPoint,
    /// `--)` — dotted line, open half-arrow (async).
    DottedPoint,
    /// `<<->>` — solid line, filled heads both ends (bidirectional).
    BiSolid,
    /// `<<-->>` — dotted line, filled heads both ends (bidirectional).
    BiDotted,
    // Directional (solid-triangle) arrows: `-|\` top, `-|/` bottom, `/|-` and
    // `\|-` their reverse (head at source); `--|…`/`…|--` are the dotted forms.
    SolidTop,
    SolidBottom,
    SolidTopRev,
    SolidBottomRev,
    SolidTopDotted,
    SolidBottomDotted,
    SolidTopRevDotted,
    SolidBottomRevDotted,
    // Stick (open-line head) directional arrows: `-\` top, `-//` bottom, `//-`
    // and `\\-` their reverse; `--…`/`…--` the dotted forms.
    StickTop,
    StickBottom,
    StickTopRev,
    StickBottomRev,
    StickTopDotted,
    StickBottomDotted,
    StickTopRevDotted,
    StickBottomRevDotted,
}

impl SeqArrow {
    /// `true` for a reverse directional arrow (head at the source end).
    pub fn is_reverse(self) -> bool {
        matches!(
            self,
            SeqArrow::SolidTopRev
                | SeqArrow::SolidBottomRev
                | SeqArrow::SolidTopRevDotted
                | SeqArrow::SolidBottomRevDotted
                | SeqArrow::StickTopRev
                | SeqArrow::StickBottomRev
                | SeqArrow::StickTopRevDotted
                | SeqArrow::StickBottomRevDotted
        )
    }
    /// `true` for an arrow with a head at both ends.
    pub fn is_bidirectional(self) -> bool {
        matches!(self, SeqArrow::BiSolid | SeqArrow::BiDotted)
    }
    /// `true` if the line is dotted (rendered with a dash pattern).
    pub fn is_dotted(self) -> bool {
        matches!(
            self,
            SeqArrow::DottedArrow
                | SeqArrow::DottedOpen
                | SeqArrow::DottedCross
                | SeqArrow::DottedPoint
                | SeqArrow::BiDotted
                | SeqArrow::SolidTopDotted
                | SeqArrow::SolidBottomDotted
                | SeqArrow::SolidTopRevDotted
                | SeqArrow::SolidBottomRevDotted
                | SeqArrow::StickTopDotted
                | SeqArrow::StickBottomDotted
                | SeqArrow::StickTopRevDotted
                | SeqArrow::StickBottomRevDotted
        )
    }
}

// ---------------------------------------------------------------------------
// Class diagrams (`classDiagram`).
// ---------------------------------------------------------------------------

/// A parsed `classDiagram`. Mirrors the state of mermaid's `ClassDB` after
/// parsing: classes (in definition order), relations, notes, namespaces and the
/// hidden lollipop-interface nodes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassDiagram {
    /// `direction TB|BT|LR|RL` (default top-to-bottom).
    pub direction: Direction,
    /// The rough.js look (`look: handDrawn`).
    pub look: Look,
    /// Colour theme.
    pub theme: Theme,
    /// Visible title (frontmatter `title:`).
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// Classes in the order they were first referenced.
    pub classes: Vec<ClassNode>,
    /// Relations in definition order.
    pub relations: Vec<ClassRelation>,
    /// Notes in definition order (`note0`, `note1`, …).
    pub notes: Vec<ClassNote>,
    /// Namespaces in creation order (ancestors of a dotted name first).
    pub namespaces: Vec<ClassNamespace>,
    /// Lollipop interfaces (`Foo ()-- Bar`), in definition order.
    pub interfaces: Vec<ClassInterface>,
    /// `config.class.hierarchicalNamespaces` (default `true`).
    pub hierarchical_namespaces: bool,
    /// Declared with the `classDiagram-v2` header. mermaid registers that as a
    /// separate diagram type (`classDiagram` rather than `class`), which shows
    /// in the SVG's `aria-roledescription` and marker ids.
    pub v2: bool,
}

impl ClassDiagram {
    /// mermaid's diagram-type id: `class`, or `classDiagram` for the
    /// `classDiagram-v2` header.
    pub fn type_id(&self) -> &'static str {
        if self.v2 {
            "classDiagram"
        } else {
            "class"
        }
    }
}

impl ClassDiagram {
    /// Index of the class with id `id`.
    pub fn class_index(&self, id: &str) -> Option<usize> {
        self.classes.iter().position(|c| c.id == id)
    }
    /// Index of the namespace with (qualified) id `id`.
    pub fn namespace_index(&self, id: &str) -> Option<usize> {
        self.namespaces.iter().position(|n| n.id == id)
    }
}

/// One class box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassNode {
    /// The class id (its name without any generic suffix).
    pub id: String,
    /// The displayed title: the label (or id) plus `<T>` for a generic class.
    /// May contain `\n` line breaks.
    pub text: String,
    /// `<<annotation>>`s; only the first is drawn.
    pub annotations: Vec<String>,
    /// Attribute rows.
    pub members: Vec<ClassMember>,
    /// Method rows.
    pub methods: Vec<ClassMember>,
    /// CSS classes after `default` (from `cssClass`, `:::`, `link`, `click`).
    pub css_classes: Vec<String>,
    /// Inline style declarations (`style`, matching `classDef`s).
    pub styles: Vec<String>,
    /// The namespace this class was declared in.
    pub parent: Option<String>,
    /// The insertion counter mermaid appends to the DOM id.
    pub dom_counter: usize,
    /// `link`/`click … href` target URL.
    pub link: Option<String>,
    /// The link's `target`.
    pub link_target: Option<String>,
    /// Tooltip text.
    pub tooltip: Option<String>,
}

/// A rendered member/method row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassMember {
    /// The text drawn for the row (visibility, name, generics resolved).
    pub text: String,
    /// The classifier style: `font-style:italic;` (`*`), `text-decoration:underline;`
    /// (`$`) or empty.
    pub css_style: String,
}

/// The arrowhead at one end of a class relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClassArrow {
    /// No marker.
    #[default]
    None,
    /// `o` — hollow diamond.
    Aggregation,
    /// `<|` / `|>` — hollow triangle.
    Extension,
    /// `*` — filled diamond.
    Composition,
    /// `<` / `>` — open arrow.
    Dependency,
    /// `()` — lollipop circle.
    Lollipop,
}

impl ClassArrow {
    /// mermaid's marker name for this arrowhead (`aggregation`, …), or `None`.
    pub fn marker(self) -> Option<&'static str> {
        match self {
            ClassArrow::None => None,
            ClassArrow::Aggregation => Some("aggregation"),
            ClassArrow::Extension => Some("extension"),
            ClassArrow::Composition => Some("composition"),
            ClassArrow::Dependency => Some("dependency"),
            ClassArrow::Lollipop => Some("lollipop"),
        }
    }
}

/// A relation (edge) between two classes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassRelation {
    /// Source node id (a class id, or `interfaceN` for a lollipop).
    pub id1: String,
    /// Target node id.
    pub id2: String,
    /// Cardinality drawn near the source (`"1"`), empty when absent.
    pub title1: String,
    /// Cardinality drawn near the target, empty when absent.
    pub title2: String,
    /// Arrowhead at the source end.
    pub arrow_start: ClassArrow,
    /// Arrowhead at the target end.
    pub arrow_end: ClassArrow,
    /// `..` (dashed) rather than `--` (solid).
    pub dashed: bool,
    /// The relation label (`: label`).
    pub label: Option<String>,
}

/// A note, optionally attached to a class.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassNote {
    /// `noteN`.
    pub id: String,
    /// The class it annotates (`note for X`), if any.
    pub class: Option<String>,
    /// The note text (`\n` / `<br>` are line breaks).
    pub text: String,
    /// The namespace it was declared in.
    pub parent: Option<String>,
}

/// A namespace (drawn as a cluster).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassNamespace {
    /// Fully qualified id (`A.B.C`).
    pub id: String,
    /// Displayed label.
    pub label: String,
    /// Enclosing namespace id.
    pub parent: Option<String>,
    /// Declared by the user (not an auto-created dotted ancestor).
    pub explicit: bool,
}

/// A lollipop interface: a hidden, labelled node attached to a class.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClassInterface {
    /// `interfaceN`.
    pub id: String,
    /// The interface name.
    pub label: String,
}

// ---------------------------------------------------------------------------
// State diagrams (`stateDiagram` / `stateDiagram-v2`).
// ---------------------------------------------------------------------------

/// A parsed state diagram, in the form mermaid's `StateDB.getData()` hands
/// its unified renderer: a flat list of nodes (states, composite states and
/// concurrency regions as groups, notes and their wrapping groups) and edges
/// (transitions and note links), each carrying mermaid's ids and classes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StateDiagram {
    /// The root document's direction (`direction LR`, default top-to-bottom).
    pub direction: Direction,
    /// The rough.js look (`look: handDrawn`).
    pub look: Look,
    /// Colour theme.
    pub theme: Theme,
    /// Visible title (frontmatter `title:`).
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// Nodes in mermaid's insertion order.
    pub nodes: Vec<StateNode>,
    /// Edges in mermaid's insertion order.
    pub edges: Vec<StateEdge>,
    /// `click` / `href` links: (state id, url, tooltip), quotes kept.
    pub links: Vec<(String, String, String)>,
    /// `classDef`s, in definition order: name and style declarations.
    pub class_defs: Vec<(String, Vec<String>)>,
    /// The configured `look` as written, which mermaid echoes in `data-look`
    /// (`None`: `classic`).
    pub look_name: Option<String>,
    /// `config.state.nodeSpacing` / `rankSpacing`.
    pub node_spacing: Option<f64>,
    pub rank_spacing: Option<f64>,
}

/// How a state-diagram node is drawn (mermaid's shape names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StateShape {
    /// A plain state: `rect` with rounded corners (`roundedRect`).
    #[default]
    Rect,
    /// A state with a title and description rows (`rectWithTitle`).
    RectWithTitle,
    /// The `[*]` start pseudo-state (`stateStart`).
    Start,
    /// The `[*]` end pseudo-state (`stateEnd`).
    End,
    /// `<<fork>>` / `<<join>>` bars (`forkJoin`).
    ForkJoin,
    /// `<<choice>>` diamond.
    Choice,
    /// A note (`note`).
    Note,
    /// A composite state (cluster `roundedWithTitle`).
    Group,
    /// A concurrency region of a composite state (cluster `divider`).
    Divider,
    /// The invisible cluster wrapping a note (`noteGroup`).
    NoteGroup,
    /// One of the two invisible 0.1px waypoints (`labelRect`) mermaid's
    /// layout routes a self-transition through. Only the layout creates these.
    LoopPoint,
}

impl StateShape {
    /// Whether mermaid renders this as a cluster rather than a node.
    pub fn is_cluster(self) -> bool {
        matches!(
            self,
            StateShape::Group | StateShape::Divider | StateShape::NoteGroup
        )
    }
}

/// One node of a state diagram (a mermaid `NodeData`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StateNode {
    pub id: String,
    pub shape: StateShape,
    /// The label (title row for `RectWithTitle`).
    pub label: String,
    /// Description rows of a `RectWithTitle` state.
    pub description: Vec<String>,
    /// mermaid's `cssClasses` string (e.g. `" statediagram-state"`).
    pub css_classes: String,
    /// `style` declarations on the state.
    pub css_styles: Vec<String>,
    /// Declarations gathered from the `classDef`s the state uses.
    pub css_compiled_styles: Vec<String>,
    /// mermaid's DOM id (`state-<id>-<n>`).
    pub dom_id: String,
    /// The enclosing group's id.
    pub parent: Option<String>,
    /// A group's layout direction.
    pub dir: Option<Direction>,
    /// `padding` (8 for states and groups, 15 for notes, 16 for note groups).
    pub padding: f64,
}

/// One edge of a state diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StateEdge {
    /// mermaid's edge id (`edge<n>`, or `<from>-<to>` for a note link).
    pub id: String,
    pub start: String,
    pub end: String,
    pub label: String,
    /// A note link: dashed, no arrowhead.
    pub note: bool,
}

/// A git graph (`gitGraph`): commits on branches, as mermaid's `gitGraphAst`
/// records them once every statement has run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GitDiagram {
    /// `gitGraph LR:` / `TB:` / `BT:` (default left-to-right).
    pub direction: GitDirection,
    /// Colour theme.
    pub theme: Theme,
    /// Visible title (frontmatter `title:` or a `title` statement).
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// Commits in the order mermaid's commit map holds them (creation order;
    /// a reused id keeps its first slot).
    pub commits: Vec<GitCommit>,
    /// Branch names in drawing order (sorted by `order`, then creation).
    pub branches: Vec<String>,
    /// `config.gitGraph` options.
    pub config: GitConfig,
}

/// A git graph's direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitDirection {
    /// Left to right (the default).
    #[default]
    LR,
    /// Top to bottom.
    TB,
    /// Bottom to top.
    BT,
}

impl GitDirection {
    /// Whether branches run vertically (`TB` / `BT`).
    pub fn is_vertical(self) -> bool {
        self != GitDirection::LR
    }
}

/// mermaid's `commitType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitCommitType {
    #[default]
    Normal,
    Reverse,
    Highlight,
    Merge,
    CherryPick,
}

/// One commit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GitCommit {
    /// The commit id (`id:`, or `<seq>-<random hex>`).
    pub id: String,
    pub message: String,
    /// Creation order.
    pub seq: usize,
    /// What created it (a merge, a cherry-pick) or the `type:` given.
    pub kind: GitCommitType,
    /// A merge's `type:`, which decides its symbol.
    pub custom_type: Option<GitCommitType>,
    /// Whether a merge was given an `id:` (only then is it labelled).
    pub custom_id: bool,
    /// `tag:` values, in the order written.
    pub tags: Vec<String>,
    /// Parent ids: the previous head, then the merged / picked commit.
    pub parents: Vec<String>,
    /// The branch the commit was made on.
    pub branch: String,
}

/// The `config.gitGraph` options the renderer reads.
#[derive(Debug, Clone, PartialEq)]
pub struct GitConfig {
    pub show_branches: bool,
    pub show_commit_label: bool,
    pub rotate_commit_label: bool,
    pub parallel_commits: bool,
    pub title_top_margin: f64,
    pub diagram_padding: f64,
}

impl Default for GitConfig {
    fn default() -> Self {
        GitConfig {
            show_branches: true,
            show_commit_label: true,
            rotate_commit_label: true,
            parallel_commits: false,
            title_top_margin: 25.0,
            diagram_padding: 8.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Entity relationship diagrams (`erDiagram`).
// ---------------------------------------------------------------------------

/// An entity relationship diagram, as mermaid's `ErDB` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ErDiagram {
    /// `direction TB|BT|LR|RL` (default top to bottom).
    pub direction: Direction,
    /// Colour theme.
    pub theme: Theme,
    /// Visible title (frontmatter `title:`).
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// Entities in the order they were first named.
    pub entities: Vec<ErEntity>,
    /// Relationships in source order.
    pub relationships: Vec<ErRelationship>,
    /// `classDef`s in definition order.
    pub classes: Vec<ErClass>,
    /// `config.er.nodeSpacing` / `rankSpacing`.
    pub node_spacing: Option<f64>,
    pub rank_spacing: Option<f64>,
}

/// An entity: a box with its name and an attribute table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ErEntity {
    /// The entity's name as written (quotes removed).
    pub name: String,
    /// mermaid's node id, `entity-<name>-<n>`.
    pub id: String,
    /// The `name[alias]` display name, if any.
    pub alias: String,
    /// Attributes in source order.
    pub attributes: Vec<ErAttribute>,
    /// `default` followed by each `class` / `:::` class name.
    pub css_classes: String,
    /// `style` declarations.
    pub css_styles: Vec<String>,
}

impl ErEntity {
    /// The text drawn as the entity's name: its alias, if it has one.
    pub fn label(&self) -> &str {
        if self.alias.is_empty() {
            &self.name
        } else {
            &self.alias
        }
    }
}

/// One attribute row: `type name [PK, FK] ["comment"]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ErAttribute {
    pub ty: String,
    pub name: String,
    /// `PK` / `FK` / `UK` keys as written.
    pub keys: Vec<String>,
    pub comment: String,
}

/// The cardinality at one end of a relationship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
    OnlyOne,
    /// `u`: a parent in a multi-entity relationship. mermaid has no marker
    /// for it, so that end is drawn bare.
    MdParent,
}

impl Cardinality {
    /// The id stem of the marker mermaid draws for it.
    pub fn marker(self) -> Option<&'static str> {
        match self {
            Cardinality::ZeroOrOne => Some("zeroOrOne"),
            Cardinality::ZeroOrMore => Some("zeroOrMore"),
            Cardinality::OneOrMore => Some("oneOrMore"),
            Cardinality::OnlyOne => Some("onlyOne"),
            Cardinality::MdParent => None,
        }
    }
}

/// A relationship line between two entities (by id).
#[derive(Debug, Clone, PartialEq)]
pub struct ErRelationship {
    pub entity_a: String,
    pub entity_b: String,
    /// The label.
    pub role: String,
    /// The cardinality written next to entity A (drawn at the line's start).
    pub card_a: Cardinality,
    /// The cardinality written next to entity B (drawn at the line's end).
    pub card_b: Cardinality,
    /// `--` (solid) rather than `..` (dashed).
    pub identifying: bool,
}

/// A `classDef`: its declarations, and those that set a colour (which mermaid
/// also applies to the text).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ErClass {
    pub id: String,
    pub styles: Vec<String>,
    pub text_styles: Vec<String>,
}

/// An xychart, as mermaid's `xychartDb` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XyChart {
    /// Colour theme.
    pub theme: Theme,
    /// The chart title (`title` statement, else the frontmatter `title:`).
    pub title: String,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// `config.xyChart`, with the `xychart horizontal` header applied.
    pub config: XyChartConfig,
    /// `themeVariables.xyChart` overrides, by key (`titleColor`, …).
    pub theme_overrides: Vec<(String, String)>,
    pub x_axis: XyAxisData,
    pub y_axis: XyAxisData,
    /// Plots in source order (their index picks the palette colour).
    pub plots: Vec<XyPlot>,
}

/// mermaid's `XYChartConfig` (defaults from its config schema).
#[derive(Debug, Clone, PartialEq)]
pub struct XyChartConfig {
    pub width: f64,
    pub height: f64,
    pub title_font_size: f64,
    pub title_padding: f64,
    pub show_title: bool,
    pub show_data_label: bool,
    pub show_data_label_outside_bar: bool,
    pub x_axis: XyAxisConfig,
    pub y_axis: XyAxisConfig,
    /// `chartOrientation: horizontal`.
    pub horizontal: bool,
    pub plot_reserved_space_percent: f64,
}

impl Default for XyChartConfig {
    fn default() -> Self {
        XyChartConfig {
            width: 700.0,
            height: 500.0,
            title_font_size: 20.0,
            title_padding: 10.0,
            show_title: true,
            show_data_label: false,
            show_data_label_outside_bar: false,
            x_axis: XyAxisConfig::default(),
            y_axis: XyAxisConfig::default(),
            horizontal: false,
            plot_reserved_space_percent: 50.0,
        }
    }
}

/// mermaid's `XYChartAxisConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct XyAxisConfig {
    pub show_label: bool,
    pub label_font_size: f64,
    pub label_padding: f64,
    pub show_title: bool,
    pub title_font_size: f64,
    pub title_padding: f64,
    pub show_tick: bool,
    pub tick_length: f64,
    pub tick_width: f64,
    pub show_axis_line: bool,
    pub axis_line_width: f64,
}

impl Default for XyAxisConfig {
    fn default() -> Self {
        XyAxisConfig {
            show_label: true,
            label_font_size: 14.0,
            label_padding: 5.0,
            show_title: true,
            title_font_size: 16.0,
            title_padding: 5.0,
            show_tick: true,
            tick_length: 5.0,
            tick_width: 2.0,
            show_axis_line: true,
            axis_line_width: 2.0,
        }
    }
}

/// An axis: categories (a band scale) or a numeric range (a linear scale).
#[derive(Debug, Clone, PartialEq)]
pub enum XyAxisData {
    Band {
        title: String,
        categories: Vec<String>,
    },
    Linear {
        title: String,
        min: f64,
        max: f64,
    },
}

impl Default for XyAxisData {
    fn default() -> Self {
        XyAxisData::Band {
            title: String::new(),
            categories: Vec::new(),
        }
    }
}

impl XyAxisData {
    pub fn title(&self) -> &str {
        match self {
            XyAxisData::Band { title, .. } | XyAxisData::Linear { title, .. } => title,
        }
    }

    pub fn set_title(&mut self, t: String) {
        match self {
            XyAxisData::Band { title, .. } | XyAxisData::Linear { title, .. } => *title = t,
        }
    }
}

/// A point's x: a category name, or a number on a linear x axis.
#[derive(Debug, Clone, PartialEq)]
pub enum XyX {
    Category(String),
    Number(f64),
}

/// A `line` or `bar` plot.
#[derive(Debug, Clone, PartialEq)]
pub struct XyPlot {
    pub bar: bool,
    /// `(x, y)` pairs; a missing y (fewer values than categories) is NaN.
    pub data: Vec<(XyX, f64)>,
}

/// A gantt chart, as mermaid's `ganttDb` holds it once parsed. Tasks keep
/// their start and end as written: mermaid resolves them into dates when the
/// chart is drawn, and so does carcimaid's layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gantt {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the diagram's own configuration names the theme (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, in source order. See
    /// [`crate::theme::ThemeVariables`].
    pub theme_variables: Vec<(String, String)>,
    /// The chart title (`title` statement, else the frontmatter `title:`).
    pub title: String,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// `dateFormat`, as written after the keyword (mermaid trims it only
    /// where it parses with it).
    pub date_format: String,
    /// `axisFormat`, as written after the keyword.
    pub axis_format: String,
    /// `tickInterval`, as written after the keyword.
    pub tick_interval: Option<String>,
    /// `todayMarker`, as written after the keyword (`off` hides the line;
    /// anything else is its style).
    pub today_marker: String,
    /// `includes` dates, lowercased.
    pub includes: Vec<String>,
    /// `excludes` dates and day names, lowercased.
    pub excludes: Vec<String>,
    /// `inclusiveEndDates`.
    pub inclusive_end_dates: bool,
    /// `topAxis`.
    pub top_axis: bool,
    /// `weekday` (the first day of a `week` tick interval).
    pub weekday: String,
    /// `weekend` (`friday` or `saturday`: the first day `excludes weekends`
    /// skips).
    pub weekend: String,
    /// `displayMode` (frontmatter); `compact` packs tasks into shared rows.
    pub display_mode: String,
    /// Tasks in source order.
    pub tasks: Vec<GanttTask>,
    /// `config.gantt`.
    pub config: GanttConfig,
    /// The current time, in milliseconds since the Unix epoch. mermaid reads
    /// the clock for the today marker, for dates that leave out the day, and
    /// for `after`/`until` references that name no task. `None` reads the
    /// system clock at layout.
    pub now: Option<f64>,
}

/// A gantt task, as `ganttDb.addTask` records it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GanttTask {
    /// The section it is in (`""` before the first `section`).
    pub section: String,
    /// The task text, as written before the `:`.
    pub text: String,
    /// Its id: the one given, else `task<n>`.
    pub id: String,
    /// The id of the task before it, which a task without a start follows.
    pub prev_task_id: Option<String>,
    /// Where it starts: after the previous task, or a start expression (a
    /// date or `after <ids>`).
    pub start: Option<String>,
    /// Its end expression: a date, a duration or `until <ids>`.
    pub end: String,
    pub active: bool,
    pub done: bool,
    pub crit: bool,
    pub milestone: bool,
    pub vert: bool,
    /// Its position in the source.
    pub order: usize,
    /// Classes from `click` statements (`clickable`).
    pub classes: Vec<String>,
}

/// mermaid's `GanttDiagramConfig` (defaults from its config schema).
#[derive(Debug, Clone, PartialEq)]
pub struct GanttConfig {
    pub title_top_margin: f64,
    pub bar_height: f64,
    pub bar_gap: f64,
    pub top_padding: f64,
    pub right_padding: f64,
    pub left_padding: f64,
    pub grid_line_start_padding: f64,
    pub font_size: f64,
    pub section_font_size: f64,
    pub number_section_styles: f64,
    pub axis_format: String,
    pub tick_interval: Option<String>,
    pub top_axis: bool,
    pub display_mode: String,
    /// `useWidth`: the chart width. mermaid otherwise takes the width of the
    /// element the chart is drawn in, which on the mermaid CLI's page is
    /// 784px.
    pub width: f64,
}

impl Default for GanttConfig {
    fn default() -> Self {
        GanttConfig {
            title_top_margin: 25.0,
            bar_height: 20.0,
            bar_gap: 4.0,
            top_padding: 50.0,
            right_padding: 75.0,
            left_padding: 75.0,
            grid_line_start_padding: 35.0,
            font_size: 11.0,
            section_font_size: 11.0,
            number_section_styles: 4.0,
            axis_format: "%Y-%m-%d".into(),
            tick_interval: None,
            top_axis: false,
            display_mode: String::new(),
            width: 784.0,
        }
    }
}

/// A block diagram, as mermaid's `blockDB` holds it once the statements are
/// in: every block object it created (the root first), the hierarchy the
/// root's `children` describe, the edges and the `classDef`s.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockDiagram {
    /// Every block, index 0 being the root. A block named a second time
    /// leaves an object here that is not part of the hierarchy.
    pub blocks: Vec<BlockNode>,
    /// The edges, in source order.
    pub edges: Vec<BlockEdge>,
    /// `classDef`s, in the order they were first defined.
    pub class_defs: Vec<BlockClassDef>,
    /// Colour theme.
    pub theme: Theme,
}

/// One block of a [`BlockDiagram`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockNode {
    /// The block's id (generated for anonymous composites and spaces).
    pub id: String,
    /// Its label (the id when none was given; empty for composites).
    pub label: String,
    /// Its shape.
    pub kind: BlockKind,
    /// Child block indices, in layout order.
    pub children: Vec<usize>,
    /// `columns n` (`-1` for `auto`); `None` when never set.
    pub columns: Option<i64>,
    /// How many columns the block spans (`id:n`), 1 by default.
    pub width_in_columns: f64,
    /// A block arrow's directions, as written.
    pub directions: Vec<String>,
    /// `class` names applied to it.
    pub classes: Vec<String>,
    /// `style` declarations applied to it.
    pub styles: Vec<String>,
}

/// The shape of a [`BlockNode`] (mermaid's block `type`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlockKind {
    /// No shape given: a plain rectangle.
    #[default]
    Na,
    /// `space` filler.
    Space,
    /// `[ ]`
    Square,
    /// `( )`
    Round,
    /// `(( ))`
    Circle,
    /// `((( )))`
    DoubleCircle,
    /// `{ }`
    Diamond,
    /// `{{ }}`
    Hexagon,
    /// `([ ])`
    Stadium,
    /// `[[ ]]`
    Subroutine,
    /// `[( )]`
    Cylinder,
    /// `[/ /]`
    LeanRight,
    /// `[\ \]`
    LeanLeft,
    /// `[/ \]`
    Trapezoid,
    /// `[\ /]`
    InvTrapezoid,
    /// `> ]`
    RectLeftInvArrow,
    /// `<[ ]>(dirs)`
    BlockArrow,
    /// `block … end`
    Composite,
}

/// An arrow head on a [`BlockEdge`] end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlockArrowType {
    /// No arrow type (an edge's end without a head).
    #[default]
    None,
    /// `arrow_open`: an edge's start without a head.
    Open,
    /// `arrow_point`
    Point,
    /// `arrow_circle`
    Circle,
    /// `arrow_cross`
    Cross,
}

/// An edge between two blocks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockEdge {
    /// `<n>-<start>-<end>`, `n` counting repeats of the same pair.
    pub id: String,
    /// Source block id.
    pub start: String,
    /// Target block id.
    pub end: String,
    /// Label text (empty for none).
    pub label: String,
    /// `==` lines.
    pub thick: bool,
    /// `-.-` lines.
    pub dotted: bool,
    /// The head at the source.
    pub arrow_start: BlockArrowType,
    /// The head at the target.
    pub arrow_end: BlockArrowType,
}

/// A `classDef` of a block diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockClassDef {
    /// The class name.
    pub id: String,
    /// Its declarations.
    pub styles: Vec<String>,
    /// Its text declarations (`color` turned into `fill`).
    pub text_styles: Vec<String>,
}

/// A requirement diagram, as mermaid's `RequirementDB` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequirementDiagram {
    /// `direction TB|BT|LR|RL` (default top to bottom).
    pub direction: Direction,
    /// Colour theme.
    pub theme: Theme,
    /// Visible title (frontmatter `title:`).
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// Requirements in the order they were first defined.
    pub requirements: Vec<Requirement>,
    /// Elements in the order they were first defined.
    pub elements: Vec<RequirementElement>,
    /// Relationships in source order.
    pub relations: Vec<RequirementRelation>,
    /// `config.state.nodeSpacing` / `rankSpacing` (the requirement renderer
    /// reads the state diagram's settings).
    pub node_spacing: Option<f64>,
    pub rank_spacing: Option<f64>,
}

/// A requirement box: `requirement name { id: … text: … risk: … verifymethod: … }`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Requirement {
    pub name: String,
    /// The kind as drawn (`Requirement`, `Functional Requirement`, …).
    pub kind: String,
    pub id: String,
    pub text: String,
    /// `Low`, `Medium` or `High`, or empty.
    pub risk: String,
    /// `Analysis`, `Demonstration`, `Inspection` or `Test`, or empty.
    pub verify_method: String,
    /// `style` declarations, and those of its classes.
    pub css_styles: Vec<String>,
    /// `default` followed by each class name.
    pub classes: Vec<String>,
}

/// An element box: `element name { type: … docref: … }`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequirementElement {
    pub name: String,
    pub kind: String,
    pub doc_ref: String,
    pub css_styles: Vec<String>,
    pub classes: Vec<String>,
}

/// A relationship: `a - satisfies -> b` or `b <- copies - a`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RequirementRelation {
    /// `contains`, `copies`, `derives`, `satisfies`, `verifies`, `refines` or
    /// `traces`.
    pub kind: String,
    pub src: String,
    pub dst: String,
}

/// A treemap, as mermaid's `TreeMapDB` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Treemap {
    /// Colour theme.
    pub theme: Theme,
    /// Visible title (`title …`, or the frontmatter `title:`).
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: Option<String>,
    /// `accDescr`.
    pub acc_descr: Option<String>,
    /// The top-level items (mermaid's `outerNodes`), the children of the
    /// unnamed root.
    pub nodes: Vec<TreemapNode>,
    /// The `classDef`s, in the order they were first defined, with their
    /// declarations.
    pub class_defs: Vec<(String, Vec<String>)>,
    /// `config.treemap`.
    pub config: TreemapConfig,
}

/// A treemap item: a section (`"name"`, with children) or a leaf
/// (`"name": value`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreemapNode {
    pub name: String,
    /// A leaf's value as written (`NaN` where `parseFloat` finds no number).
    pub value: Option<f64>,
    /// A section's items; `None` for a leaf.
    pub children: Option<Vec<TreemapNode>>,
    /// The `:::class` it names.
    pub class_selector: Option<String>,
    /// The declarations of that class (`classDef`), when it has any.
    pub css_compiled_styles: Option<Vec<String>>,
}

/// mermaid's `TreemapDiagramConfig` (defaults from its config).
#[derive(Debug, Clone, PartialEq)]
pub struct TreemapConfig {
    /// `padding`: the gap between siblings.
    pub padding: f64,
    /// `diagramPadding`: the margin around the drawing.
    pub diagram_padding: f64,
    /// `showValues`.
    pub show_values: bool,
    /// `nodeWidth` (the drawing is ten of them wide).
    pub node_width: Option<f64>,
    /// `nodeHeight` (the drawing is ten of them high).
    pub node_height: Option<f64>,
    /// `valueFormat`, a d3-format specifier.
    pub value_format: String,
    /// `useMaxWidth`.
    pub use_max_width: bool,
}

impl Default for TreemapConfig {
    fn default() -> Self {
        TreemapConfig {
            padding: 10.0,
            diagram_padding: 8.0,
            show_values: true,
            node_width: Some(100.0),
            node_height: Some(40.0),
            value_format: ",".into(),
            use_max_width: true,
        }
    }
}

/// A mindmap, as mermaid's `MindmapDB` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mindmap {
    /// Colour theme.
    pub theme: Theme,
    /// The nodes in the order they were written (depth first, the root
    /// first). Each node's `id` is its index here.
    pub nodes: Vec<MindmapNode>,
    /// `config.mindmap`.
    pub config: MindmapConfig,
}

/// The shape a mindmap node is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MindmapShape {
    /// No delimiters (or `-)`/`(-`): a rounded box with a line under it.
    #[default]
    Default,
    /// `(text)`.
    RoundedRect,
    /// `[text]`.
    Rect,
    /// `((text))`.
    Circle,
    /// `)text(`, or `(text` closed by anything but `)`.
    Cloud,
    /// `))text((`.
    Bang,
    /// `{{text}}`.
    Hexagon,
}

/// A mindmap node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MindmapNode {
    /// The id it was written with (the description, when it has none).
    pub node_id: String,
    /// Its text.
    pub descr: String,
    pub shape: MindmapShape,
    /// Depth below the root (the root is 0).
    pub level: usize,
    /// The parent's index in [`Mindmap::nodes`] (`None` for the root).
    pub parent: Option<usize>,
    /// The children's indices, in order.
    pub children: Vec<usize>,
    /// `::icon(…)`.
    pub icon: Option<String>,
    /// `:::class …`.
    pub class: Option<String>,
}

/// mermaid's `MindmapDiagramConfig` (defaults from its config).
#[derive(Debug, Clone, PartialEq)]
pub struct MindmapConfig {
    /// `padding`: inside the nodes and around the drawing.
    pub padding: f64,
    /// `maxNodeWidth`: where labels wrap.
    pub max_node_width: f64,
    /// `useMaxWidth`. Off by default, as in the configuration carcimaid
    /// matches (mermaid's own default is on).
    pub use_max_width: bool,
}

impl Default for MindmapConfig {
    fn default() -> Self {
        MindmapConfig {
            padding: 10.0,
            max_node_width: 200.0,
            use_max_width: false,
        }
    }
}

/// An architecture diagram, as mermaid's `ArchitectureDB` holds it once
/// parsed and validated.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Architecture {
    /// Colour theme.
    pub theme: Theme,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// Groups, in the order JavaScript enumerates the DB's `groups` object
    /// (array-index ids ascending first, then the rest as declared).
    pub groups: Vec<ArchGroup>,
    /// Services and junctions, in the order JavaScript enumerates the DB's
    /// `nodes` object: services are all added before junctions, and
    /// array-index ids come first.
    pub nodes: Vec<ArchNode>,
    /// Edges, as declared.
    pub edges: Vec<ArchEdge>,
    /// `config.architecture`.
    pub config: ArchitectureConfig,
}

/// An architecture group.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArchGroup {
    pub id: String,
    pub icon: Option<String>,
    pub title: Option<String>,
    /// The parent group's id.
    pub parent: Option<String>,
}

/// What kind of architecture node a node is.
#[derive(Debug, Clone, PartialEq)]
pub enum ArchNodeKind {
    /// A service, with its icon (`(name)`) or icon text (`"text"`).
    Service {
        icon: Option<String>,
        icon_text: Option<String>,
        title: Option<String>,
    },
    Junction,
}

/// An architecture service or junction.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchNode {
    pub id: String,
    pub kind: ArchNodeKind,
    /// The parent group's id.
    pub parent: Option<String>,
}

/// A side of an architecture node: `L`, `R`, `T` or `B`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchDir {
    L,
    R,
    T,
    B,
}

impl ArchDir {
    /// `isArchitectureDirectionX`.
    pub fn is_x(self) -> bool {
        matches!(self, ArchDir::L | ArchDir::R)
    }
    pub fn as_char(self) -> char {
        match self {
            ArchDir::L => 'L',
            ArchDir::R => 'R',
            ArchDir::T => 'T',
            ArchDir::B => 'B',
        }
    }
}

/// An architecture edge.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchEdge {
    pub lhs: String,
    pub lhs_dir: ArchDir,
    /// `<`: an arrowhead at the left-hand end.
    pub lhs_into: bool,
    /// `{group}`: the edge leaves the left-hand node's group.
    pub lhs_group: bool,
    pub rhs: String,
    pub rhs_dir: ArchDir,
    pub rhs_into: bool,
    pub rhs_group: bool,
    pub title: Option<String>,
}

/// mermaid's `ArchitectureDiagramConfig` (defaults from its config).
#[derive(Debug, Clone, PartialEq)]
pub struct ArchitectureConfig {
    pub padding: f64,
    pub icon_size: f64,
    pub font_size: f64,
}

impl Default for ArchitectureConfig {
    fn default() -> Self {
        ArchitectureConfig {
            padding: 40.0,
            icon_size: 80.0,
            font_size: 16.0,
        }
    }
}

/// A timeline, as mermaid's `timelineDb` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timeline {
    /// Colour theme.
    pub theme: Theme,
    /// `look: neo`, which moves the title and marks the nodes.
    pub neo: bool,
    /// `timeline TD`: the vertical renderer.
    pub vertical: bool,
    /// The `title` statement's text (frontmatter titles are not read).
    pub title: Option<String>,
    /// The sections, in order (a name may repeat).
    pub sections: Vec<String>,
    /// The time periods, in order.
    pub tasks: Vec<TimelineTask>,
    pub config: TimelineConfig,
}

/// A time period and its events.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimelineTask {
    /// The section it was written under (`""` before the first section).
    pub section: String,
    /// Its text, as the lexer read it (trailing spaces included).
    pub task: String,
    /// Its events' texts.
    pub events: Vec<String>,
}

/// mermaid's `TimelineDiagramConfig` and the top-level options the
/// renderer reads.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineConfig {
    /// `timeline.leftMargin`.
    pub left_margin: f64,
    /// `timeline.padding`: around the drawing.
    pub padding: f64,
    /// `timeline.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches (mermaid's own default is on).
    pub use_max_width: bool,
    /// `timeline.disableMulticolor`.
    pub disable_multicolor: bool,
    /// The top-level `fontSize`, which only enters the node heights.
    pub font_size: f64,
    /// `themeVariables.fontSize`: the size the stylesheet draws (and the
    /// browser measures) text at.
    pub css_font_size: f64,
    /// `themeVariables.fontFamily`, when set.
    pub font_family: Option<String>,
}

impl Default for TimelineConfig {
    fn default() -> Self {
        TimelineConfig {
            left_margin: 150.0,
            padding: 50.0,
            use_max_width: false,
            disable_multicolor: false,
            font_size: 16.0,
            css_font_size: 16.0,
            font_family: None,
        }
    }
}

/// A quadrant chart, as mermaid's `quadrantDb` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuadrantChart {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself. mermaid only
    /// recomputes the derived theme variables (the point colour) from
    /// `themeVariables` overrides when it does.
    pub theme_explicit: bool,
    /// The diagram title (a `title` statement or the frontmatter's).
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// `quadrant-1` … `quadrant-4` texts, in that order.
    pub quadrants: [String; 4],
    pub x_axis_left: String,
    pub x_axis_right: String,
    pub y_axis_bottom: String,
    pub y_axis_top: String,
    /// The points, in source order.
    pub points: Vec<QuadrantPoint>,
    /// `classDef` styles by class name (a later definition replaces an
    /// earlier one).
    pub classes: Vec<(String, QuadrantStyles)>,
    pub config: QuadrantConfig,
    /// `themeVariables.quadrant*` overrides, by key (`quadrant1Fill`, …).
    pub theme_overrides: Vec<(String, String)>,
}

/// A data point.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuadrantPoint {
    pub text: String,
    /// Its `:::class`, or empty.
    pub class_name: String,
    /// The coordinates in `0..=1` (`NaN` for spellings JavaScript's
    /// `Number` rejects).
    pub x: f64,
    pub y: f64,
    pub styles: QuadrantStyles,
}

/// A point's or class's `radius`, `color`, `stroke-color` and
/// `stroke-width`, where given.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuadrantStyles {
    pub radius: Option<f64>,
    pub color: Option<String>,
    pub stroke_color: Option<String>,
    pub stroke_width: Option<String>,
}

/// mermaid's `QuadrantChartConfig` (defaults from its config schema).
#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantConfig {
    pub chart_width: f64,
    pub chart_height: f64,
    pub title_font_size: f64,
    pub title_padding: f64,
    pub quadrant_padding: f64,
    pub x_axis_label_padding: f64,
    pub y_axis_label_padding: f64,
    pub x_axis_label_font_size: f64,
    pub y_axis_label_font_size: f64,
    pub quadrant_label_font_size: f64,
    pub quadrant_text_top_padding: f64,
    pub point_text_padding: f64,
    pub point_label_font_size: f64,
    pub point_radius: f64,
    /// `xAxisPosition: bottom` (the default is `top`).
    pub x_axis_bottom: bool,
    /// `yAxisPosition: right` (the default is `left`).
    pub y_axis_right: bool,
    pub quadrant_internal_border_stroke_width: f64,
    pub quadrant_external_border_stroke_width: f64,
    /// `quadrantChart.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches (mermaid's own default is on).
    pub use_max_width: bool,
}

impl Default for QuadrantConfig {
    fn default() -> Self {
        QuadrantConfig {
            chart_width: 500.0,
            chart_height: 500.0,
            title_font_size: 20.0,
            title_padding: 10.0,
            quadrant_padding: 5.0,
            x_axis_label_padding: 5.0,
            y_axis_label_padding: 5.0,
            x_axis_label_font_size: 16.0,
            y_axis_label_font_size: 16.0,
            quadrant_label_font_size: 16.0,
            quadrant_text_top_padding: 5.0,
            point_text_padding: 5.0,
            point_label_font_size: 12.0,
            point_radius: 5.0,
            x_axis_bottom: false,
            y_axis_right: false,
            quadrant_internal_border_stroke_width: 1.0,
            quadrant_external_border_stroke_width: 2.0,
            use_max_width: false,
        }
    }
}

/// A radar chart, as mermaid's radar `db` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Radar {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself.
    pub theme_explicit: bool,
    /// The diagram title (a `title` statement or the frontmatter's).
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// The axes, in source order.
    pub axes: Vec<RadarAxis>,
    /// The curves, in source order.
    pub curves: Vec<RadarCurve>,
    /// `showLegend` (default on).
    pub show_legend: bool,
    /// `ticks`: the number of graticule rings (default 5).
    pub ticks: f64,
    /// `max`; `None` scales to the largest entry.
    pub max: Option<f64>,
    /// `min` (default 0).
    pub min: f64,
    /// `graticule polygon` (the default is `circle`).
    pub polygon: bool,
    pub config: RadarConfig,
    /// `themeVariables` overrides the radar stylesheet reads, by key
    /// (`cScale0`, `titleColor`, `radar.axisColor`, …).
    pub theme_overrides: Vec<(String, String)>,
}

/// A radar axis.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RadarAxis {
    pub name: String,
    /// The `["label"]`, else the name.
    pub label: String,
}

/// A radar curve.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RadarCurve {
    pub name: String,
    /// The `["label"]`, else the name.
    pub label: String,
    /// One value per axis for `axis value` entries, else the values as
    /// written.
    pub entries: Vec<f64>,
}

/// mermaid's `RadarDiagramConfig` (defaults from its config schema).
#[derive(Debug, Clone, PartialEq)]
pub struct RadarConfig {
    pub width: f64,
    pub height: f64,
    pub margin_top: f64,
    pub margin_right: f64,
    pub margin_bottom: f64,
    pub margin_left: f64,
    pub axis_scale_factor: f64,
    pub axis_label_factor: f64,
    pub curve_tension: f64,
    /// `radar.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches (mermaid's own default is on).
    pub use_max_width: bool,
}

impl Default for RadarConfig {
    fn default() -> Self {
        RadarConfig {
            width: 600.0,
            height: 600.0,
            margin_top: 50.0,
            margin_right: 50.0,
            margin_bottom: 50.0,
            margin_left: 50.0,
            axis_scale_factor: 1.0,
            axis_label_factor: 1.05,
            curve_tension: 0.17,
            use_max_width: false,
        }
    }
}

/// A pie chart (`pie`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PieChart {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself.
    pub theme_explicit: bool,
    /// The diagram title (a `title` statement or the frontmatter's).
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// `pie showData`: the legend shows each section's value.
    pub show_data: bool,
    /// The sections in source order, each label once (the first value
    /// given for a label wins).
    pub sections: Vec<PieSection>,
    /// `pie.textPosition`: where the percentages sit, as a fraction of the
    /// radius (default 0.75).
    pub text_position: f64,
    /// `pie.useMaxWidth`. Off by default, as in the configuration carcimaid
    /// matches (mermaid's own default is on).
    pub use_max_width: bool,
    /// `themeVariables` overrides the pie reads, by key (`pie1`,
    /// `pieOuterStrokeWidth`, `cScale0`, …).
    pub theme_overrides: Vec<(String, String)>,
}

/// A pie section.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PieSection {
    pub label: String,
    pub value: f64,
}

/// A packet diagram (`packet` / `packet-beta`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PacketDiagram {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself.
    pub theme_explicit: bool,
    /// The diagram title (a `title` statement or the frontmatter's).
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// The rows ("words"), each a run of blocks; a block that crosses the
    /// end of a row is split into one block per row.
    pub words: Vec<Vec<PacketBlock>>,
    /// `packet.rowHeight` (default 32).
    pub row_height: f64,
    /// `packet.bitWidth` (default 32).
    pub bit_width: f64,
    /// `packet.bitsPerRow` (default 32).
    pub bits_per_row: f64,
    /// `packet.showBits` (default on): the bit numbers above each block.
    pub show_bits: bool,
    /// `packet.paddingX` (default 5).
    pub padding_x: f64,
    /// `packet.paddingY` (default 5), before `showBits` adds its 10.
    pub padding_y: f64,
    /// `packet.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches (mermaid's own default is on).
    pub use_max_width: bool,
    /// `themeVariables` overrides the packet reads, by key
    /// (`packet.labelColor`, `primaryTextColor`, …).
    pub theme_overrides: Vec<(String, String)>,
}

/// A ZenUML diagram: its source as ZenUML's ANTLR lexer splits it, and the
/// parse tree its grammar (`sequenceParser.g4`) builds from that.
///
/// ZenUML lays the diagram out by walking this tree (who sends each message
/// is worked out from where it sits), so the tree itself is the model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZenumlDiagram {
    /// The code ZenUML parses: the diagram with the `zenuml` keyword taken off.
    pub code: Vec<char>,
    /// Every token, on every channel, in order; the last is `EOF`.
    pub tokens: Vec<ZenToken>,
    /// The parse tree's rule nodes; the root (`prog`) is node 0.
    pub nodes: Vec<ZenNode>,
    /// `sequence.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches (mermaid's own default is on).
    pub use_max_width: bool,
}

/// A ZenUML token.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZenToken {
    /// The token type, numbered as in ZenUML's generated lexer.
    pub ty: u8,
    /// 0 default, 1 hidden (white space), 2 comments, 3 modifiers.
    pub channel: u8,
    /// The first character's index in [`ZenumlDiagram::code`].
    pub start: usize,
    /// The last character's index (one before `start` for `EOF`).
    pub stop: usize,
    pub text: String,
}

/// A rule node of a ZenUML parse tree.
#[derive(Debug, Clone, PartialEq)]
pub struct ZenNode {
    pub rule: ZenRule,
    pub parent: Option<usize>,
    pub children: Vec<ZenChild>,
    /// The first and last token (indices into [`ZenumlDiagram::tokens`]).
    pub start: usize,
    pub stop: usize,
}

/// A child of a [`ZenNode`]: another rule node or a token, by index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZenChild {
    Node(usize),
    Token(usize),
}

/// The rules of ZenUML's grammar that become parse-tree nodes.
#[allow(missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZenRule {
    Prog,
    Title,
    Head,
    Group,
    StarterExp,
    Starter,
    Participant,
    Stereotype,
    Label,
    ParticipantType,
    Name,
    Width,
    Emoji,
    Block,
    Ret,
    ReturnAsyncMessage,
    Divider,
    DividerNote,
    Stat,
    Par,
    Opt,
    Critical,
    Section,
    Creation,
    Ref,
    CreationBody,
    Message,
    MessageBody,
    FromTo,
    Func,
    From,
    To,
    Signature,
    Invocation,
    Assignment,
    AsyncMessage,
    Content,
    Construct,
    Type,
    Assignee,
    MethodName,
    Parameters,
    Parameter,
    NamedParameter,
    Declaration,
    Tcf,
    TryBlock,
    CatchBlock,
    FinallyBlock,
    Alt,
    IfBlock,
    ElseIfBlock,
    ElseBlock,
    BraceBlock,
    Loop,
    Expr,
    Atom,
    ParExpr,
    Condition,
    InExpr,
    TextExpr,
}

/// A block of a packet row: bits `start` to `end`, both included.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PacketBlock {
    pub start: f64,
    pub end: f64,
    pub label: String,
}

/// A venn diagram (`venn-beta`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VennDiagram {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, for
    /// [`crate::theme::ThemeVariables`].
    pub theme_variables: Vec<(String, String)>,
    pub look: Look,
    /// `handDrawnSeed`: the seed of the hand-drawn look's sketches.
    pub hand_drawn_seed: i32,
    /// The diagram title (a `title` statement or the frontmatter's).
    pub title: String,
    /// The sets and their unions, in source order.
    pub subsets: Vec<VennSubset>,
    /// The `text` nodes, in source order.
    pub texts: Vec<VennText>,
    /// The `style` statements, in source order.
    pub styles: Vec<VennStyle>,
    /// `venn.width` (default 800).
    pub width: f64,
    /// `venn.height` (default 450).
    pub height: f64,
    /// `venn.padding` (default 8). As in mermaid, it only moves the `text`
    /// nodes and the hand-drawn circles.
    pub padding: f64,
    /// `venn.useMaxWidth` (default on).
    pub use_max_width: bool,
    /// `venn.useDebugLayout`: outline the areas `text` nodes are placed in.
    pub use_debug_layout: bool,
}

/// A `set` (one name) or a `union` of a venn diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VennSubset {
    /// The names of the sets, sorted.
    pub sets: Vec<String>,
    /// The size given, or 10 over the square of the number of sets.
    pub size: f64,
    pub label: Option<String>,
}

/// A `text` node inside a set or union.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VennText {
    /// The names of the sets it is in, sorted.
    pub sets: Vec<String>,
    pub id: String,
    /// What is shown: its label, or else its id.
    pub label: String,
}

/// A `style` statement of a venn diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VennStyle {
    /// The names of the sets (or the id of the `text` node), sorted.
    pub targets: Vec<String>,
    pub entries: Vec<(String, String)>,
}

/// An Ishikawa (fishbone, or cause-and-effect) diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IshikawaDiagram {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, for
    /// [`crate::theme::ThemeVariables`].
    pub theme_variables: Vec<(String, String)>,
    pub look: Look,
    /// `handDrawnSeed`: the seed of the hand-drawn look's sketches.
    pub hand_drawn_seed: i32,
    /// The top-level `fontSize` (default 16), which spaces the lines of a
    /// label. The stylesheet sets the size of the text itself.
    pub font_size: f64,
    /// `ishikawa.diagramPadding` (default 20).
    pub diagram_padding: f64,
    /// `ishikawa.useMaxWidth` (default on).
    pub use_max_width: bool,
    /// The effect, with its causes as children. A diagram of blank lines has
    /// none, and nothing is drawn.
    pub root: Option<IshikawaNode>,
}

/// The effect, or a cause of its parent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IshikawaNode {
    pub text: String,
    pub children: Vec<IshikawaNode>,
}

/// A tree view: names nested like the files of a directory.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeViewDiagram {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, for
    /// [`crate::theme::ThemeVariables`].
    pub theme_variables: Vec<(String, String)>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// `themeVariables.treeView.labelFontSize` (default `16px`), as CSS.
    pub label_font_size: String,
    /// `themeVariables.treeView.labelColor` (default `black`).
    pub label_color: String,
    /// `themeVariables.treeView.lineColor` (default `black`).
    pub line_color: String,
    /// `treeView.rowIndent` (default 10): the length of the line in front of a
    /// name.
    pub row_indent: f64,
    /// `treeView.paddingX` (default 5): the space on both sides of a name.
    pub padding_x: f64,
    /// `treeView.paddingY` (default 5): the space above and below a name.
    pub padding_y: f64,
    /// `treeView.lineThickness` (default 1).
    pub line_thickness: f64,
    /// `treeView.useMaxWidth` (default on).
    pub use_max_width: bool,
    /// The names in the order they are written, which is the order they are
    /// drawn in. The root (`/`), which mermaid adds, is not among them.
    pub nodes: Vec<TreeViewNode>,
}

/// A name in a tree view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeViewNode {
    /// How many nodes it is in, the root included. At most one more than that
    /// of the node before it.
    pub depth: usize,
    pub name: String,
}

/// A Wardley map: components by how visible they are to the user and how
/// evolved they are. Coordinates are percentages, `x` for the evolution (from
/// the left) and `y` for the visibility (from the bottom).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyDiagram {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, for
    /// [`crate::theme::ThemeVariables`], with those of its `wardley` as
    /// `wardley.axisColor`, …
    pub theme_variables: Vec<(String, String)>,
    /// Empty for none.
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// `size [width, height]`.
    pub size: Option<(f64, f64)>,
    /// The `evolution` stages, empty for mermaid's own.
    pub stages: Vec<WardleyStage>,
    /// Anchors, then components, then those of the pipelines.
    pub nodes: Vec<WardleyNode>,
    pub pipelines: Vec<WardleyPipeline>,
    pub links: Vec<WardleyLink>,
    pub trends: Vec<WardleyTrend>,
    /// Where `annotations` puts the box that lists the annotations.
    pub annotations_box: Option<(f64, f64)>,
    pub annotations: Vec<WardleyAnnotation>,
    pub notes: Vec<WardleyPlaced>,
    pub accelerators: Vec<WardleyPlaced>,
    pub deaccelerators: Vec<WardleyPlaced>,
}

/// A stage of the evolution axis.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyStage {
    pub name: String,
    /// Where it ends, from 0 to 1. Only used if every stage has one.
    pub boundary: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WardleyNodeKind {
    Anchor,
    #[default]
    Component,
    PipelineComponent,
}

/// How a component is sourced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WardleyStrategy {
    Build,
    Buy,
    Outsource,
    Market,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyNode {
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub kind: WardleyNodeKind,
    /// From the node to its label, in pixels right and down.
    pub label_offset: Option<(f64, f64)>,
    pub inertia: bool,
    pub strategy: Option<WardleyStrategy>,
    /// Whether it has a pipeline.
    pub pipeline_parent: bool,
}

/// The variants of a component, by their places in [`WardleyDiagram::nodes`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyPipeline {
    pub parent: usize,
    pub components: Vec<usize>,
}

/// Which ends of a link have an arrow head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WardleyFlow {
    Forward,
    Backward,
    Both,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyLink {
    /// Places in [`WardleyDiagram::nodes`].
    pub source: usize,
    pub target: usize,
    pub dashed: bool,
    pub label: Option<String>,
    pub flow: Option<WardleyFlow>,
}

/// `evolve`: where a node is moving to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyTrend {
    /// Its place in [`WardleyDiagram::nodes`].
    pub node: usize,
    pub target: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyAnnotation {
    pub number: f64,
    pub x: f64,
    pub y: f64,
    pub text: String,
}

/// A note, accelerator or deaccelerator.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyPlaced {
    pub x: f64,
    pub y: f64,
    pub text: String,
}

/// An event model: how information moves through a system over time, as a
/// row of frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventModel {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself (mermaid only
    /// computes derived colours from [`Self::theme_variables`] when it does).
    pub theme_explicit: bool,
    /// The configuration's `themeVariables`, for
    /// [`crate::theme::ThemeVariables`].
    pub theme_variables: Vec<(String, String)>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// `config.eventmodeling.padding`: the space around the diagram.
    pub padding: f64,
    pub use_max_width: bool,
    pub frames: Vec<EventFrame>,
}

/// What a frame of an [`EventModel`] shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EventEntity {
    #[default]
    Ui,
    Processor,
    ReadModel,
    Command,
    Event,
}

/// A time frame (`tf`) or reset frame (`rf`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventFrame {
    /// The digits it goes by. They need not be unique.
    pub name: String,
    pub entity: EventEntity,
    /// The name of what it shows, with its namespace.
    pub identifier: String,
    /// Whether nothing leads to it, whatever its sources.
    pub reset: bool,
    /// The names of the frames that lead to it (`->>`), empty for the last one
    /// before it in another swimlane.
    pub sources: Vec<String>,
    /// The example data under its name, without the braces.
    pub data: Option<EventData>,
}

/// The example data of an [`EventFrame`].
#[derive(Debug, Clone, PartialEq)]
pub enum EventData {
    /// Written in the frame itself.
    Inline(String),
    /// The contents of a `data` block.
    Block(String),
}

/// A kanban board (`kanban`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kanban {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself.
    pub theme_explicit: bool,
    /// Every node in the order written: the sections, each followed by its
    /// items. Ids need not be unique.
    pub nodes: Vec<KanbanNode>,
    pub config: KanbanConfig,
}

/// A section (column) or an item (card) of a kanban board.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KanbanNode {
    pub id: String,
    pub label: String,
    /// Its indentation.
    pub level: usize,
    /// The id of an item's section; `None` for a section.
    pub section: Option<String>,
    /// `@{ ticket: … }`.
    pub ticket: Option<String>,
    /// `@{ priority: … }`, as written.
    pub priority: Option<String>,
    /// `@{ assigned: … }`.
    pub assigned: Option<String>,
    /// `::icon(…)` or `@{ icon: … }`.
    pub icon: Option<String>,
}

/// `config.kanban` (and the `config.mindmap` keys mermaid's kanban renderer
/// reads).
#[derive(Debug, Clone, PartialEq)]
pub struct KanbanConfig {
    /// `kanban.sectionWidth` (default 200).
    pub section_width: f64,
    /// `kanban.ticketBaseUrl`: a ticket links to it, `#TICKET#` replaced.
    pub ticket_base_url: String,
    /// `mindmap.padding`, around the drawing (default 10).
    pub padding: f64,
    /// `mindmap.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches (mermaid's own default is on).
    pub use_max_width: bool,
}

impl Default for KanbanConfig {
    fn default() -> Self {
        KanbanConfig {
            section_width: 200.0,
            ticket_base_url: String::new(),
            padding: 10.0,
            use_max_width: false,
        }
    }
}

/// A sankey diagram (`sankey` / `sankey-beta`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sankey {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself.
    pub theme_explicit: bool,
    /// The node ids, in the order they first appear.
    pub nodes: Vec<String>,
    /// The links in source order.
    pub links: Vec<SankeyLink>,
    pub config: SankeyConfig,
}

/// A link: `source,target,value`, the ends as indices into
/// [`Sankey::nodes`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SankeyLink {
    pub source: usize,
    pub target: usize,
    pub value: f64,
}

/// How d3-sankey assigns nodes to columns (`sankey.nodeAlignment`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SankeyAlign {
    Left,
    Right,
    Center,
    /// The default: sinks go to the last column.
    #[default]
    Justify,
}

/// `config.sankey`.
#[derive(Debug, Clone, PartialEq)]
pub struct SankeyConfig {
    /// `sankey.width` (default 600).
    pub width: f64,
    /// `sankey.height` (default 400).
    pub height: f64,
    /// `sankey.linkColor`: `gradient` (the default), `source`, `target`,
    /// or any CSS colour.
    pub link_color: String,
    pub node_alignment: SankeyAlign,
    /// `sankey.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches.
    pub use_max_width: bool,
    /// `sankey.showValues` (default on).
    pub show_values: bool,
    pub prefix: String,
    pub suffix: String,
    /// `sankey.nodeWidth` (default 10).
    pub node_width: f64,
    /// `sankey.nodePadding` (default 12).
    pub node_padding: f64,
    /// `sankey.labelStyle: outlined` (the default is `legacy`).
    pub outlined_labels: bool,
    /// `sankey.nodeColors`, by node id.
    pub node_colors: Vec<(String, String)>,
}

impl Default for SankeyConfig {
    fn default() -> Self {
        SankeyConfig {
            width: 600.0,
            height: 400.0,
            link_color: "gradient".into(),
            node_alignment: SankeyAlign::Justify,
            use_max_width: false,
            show_values: true,
            prefix: String::new(),
            suffix: String::new(),
            node_width: 10.0,
            node_padding: 12.0,
            outlined_labels: false,
            node_colors: Vec::new(),
        }
    }
}

/// A user journey, as mermaid's `journeyDb` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Journey {
    /// Colour theme.
    pub theme: Theme,
    /// Whether the configuration names the theme itself.
    pub theme_explicit: bool,
    /// The title (`title` statement, else the frontmatter's), sanitised.
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// The tasks, in source order.
    pub tasks: Vec<JourneyTask>,
    pub config: JourneyConfig,
}

/// A task: `name: score: person, person`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JourneyTask {
    /// The section it was written under (`""` before the first section).
    pub section: String,
    /// Its text, as the lexer read it (trailing spaces included).
    pub task: String,
    /// `Number()` of the score field: `NaN` when it is not a number.
    pub score: f64,
    /// The people, trimmed, in the order written (repeats kept).
    pub people: Vec<String>,
}

/// How task and section labels are drawn (`journey.textPlacement`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum JourneyTextPlacement {
    /// The default: a `foreignObject` with a `<text>` fallback in a `switch`.
    #[default]
    Fo,
    /// `<text>` elements with a `tspan` per `<br>`-separated line.
    Tspan,
    /// `old`: one `<text>`, without line breaks.
    Old,
}

/// mermaid's `JourneyDiagramConfig`, as far as the renderer reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct JourneyConfig {
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub left_margin: f64,
    pub max_label_width: f64,
    /// The width and height of the task and section boxes.
    pub width: f64,
    pub height: f64,
    pub task_margin: f64,
    pub box_text_margin: f64,
    /// `taskFontSize` as written: a number, or a CSS size string.
    pub task_font_size: String,
    pub task_font_family: String,
    pub text_placement: JourneyTextPlacement,
    pub title_color: String,
    pub title_font_family: String,
    pub title_font_size: String,
    /// `journey.useMaxWidth`. Off by default, as in the configuration
    /// carcimaid matches (mermaid's own default is on).
    pub use_max_width: bool,
}

impl Default for JourneyConfig {
    fn default() -> Self {
        JourneyConfig {
            diagram_margin_x: 50.0,
            diagram_margin_y: 10.0,
            left_margin: 150.0,
            max_label_width: 360.0,
            width: 150.0,
            height: 50.0,
            task_margin: 50.0,
            box_text_margin: 5.0,
            task_font_size: "14".into(),
            task_font_family: r#""Open Sans", sans-serif"#.into(),
            text_placement: JourneyTextPlacement::Fo,
            title_color: String::new(),
            title_font_family: r#""trebuchet ms", verdana, arial, sans-serif"#.into(),
            title_font_size: "4ex".into(),
            use_max_width: false,
        }
    }
}

/// A C4 diagram, as mermaid's `c4Db` holds it once parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct C4Diagram {
    pub theme: Theme,
    /// Whether the configuration names the theme itself.
    pub theme_explicit: bool,
    /// The header keyword: `C4Context`, `C4Container`, `C4Component`,
    /// `C4Dynamic` or `C4Deployment`.
    pub c4_type: String,
    /// The title (`title` or `accTitle`, whichever came last), sanitised.
    pub title: Option<String>,
    pub acc_descr: Option<String>,
    /// The elements, in the order first declared.
    pub shapes: Vec<C4Shape>,
    /// The boundaries, in the order first declared, the implicit `global`
    /// one first.
    pub boundaries: Vec<C4Boundary>,
    /// The relationships, in the order first declared.
    pub rels: Vec<C4Rel>,
    /// `UpdateLayoutConfig`'s shapes per row (4 by default).
    pub shape_in_row: f64,
    /// `UpdateLayoutConfig`'s boundaries per row (2 by default).
    pub boundary_in_row: f64,
    pub config: C4Config,
}

/// A person, system, container or component.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct C4Shape {
    pub alias: String,
    /// Its kind: `person`, `external_system_db`, `container_queue`, ….
    pub type_c4_shape: String,
    pub label: String,
    /// The technology (containers and components); `None` when never set.
    pub techn: Option<String>,
    pub descr: Option<String>,
    /// A `$type` set on it.
    pub type_: Option<String>,
    /// Whether it has a sprite (which only reserves room for an image).
    pub sprite: bool,
    pub bg_color: Option<String>,
    pub font_color: Option<String>,
    pub border_color: Option<String>,
    /// The alias of the boundary it was declared in.
    pub parent_boundary: String,
    /// Whether its text may wrap (the top-level `wrap` setting).
    pub wrap: bool,
}

/// A boundary (`Boundary`, `Enterprise_Boundary`, `System_Boundary`,
/// `Container_Boundary`) or deployment node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct C4Boundary {
    pub alias: String,
    pub label: String,
    pub type_: Option<String>,
    pub descr: Option<String>,
    /// `node`, `nodeL` or `nodeR` for a deployment node.
    pub node_type: Option<String>,
    pub sprite: bool,
    pub bg_color: Option<String>,
    pub font_color: Option<String>,
    pub border_color: Option<String>,
    pub parent_boundary: String,
    pub wrap: bool,
}

/// A relationship between two elements.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct C4Rel {
    /// `rel`, `birel`, `rel_u`, `rel_d`, `rel_l`, `rel_r` or `rel_b`.
    pub type_: String,
    pub from: String,
    pub to: String,
    pub label: String,
    pub techn: Option<String>,
    pub descr: Option<String>,
    pub text_color: Option<String>,
    pub line_color: Option<String>,
    /// `parseInt` of the offsets `UpdateRelStyle` gave (`NaN` kept).
    pub offset_x: Option<f64>,
    pub offset_y: Option<f64>,
    pub wrap: bool,
}

/// A font of the C4 configuration (`<type>FontFamily`, `…FontSize`,
/// `…FontWeight`).
#[derive(Debug, Clone, PartialEq)]
pub struct C4Font {
    pub family: String,
    pub size: f64,
    pub weight: String,
}

/// How C4 labels are drawn (`c4.textPlacement`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum C4TextPlacement {
    /// The default: a `<text>` per `<br>`-separated line.
    #[default]
    Tspan,
    /// `fo`: a `foreignObject` with the `<text>`s as fallback in a `switch`.
    Fo,
    /// `old`: one `<text>`.
    Old,
}

/// mermaid's `C4DiagramConfig`, as far as the renderer reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct C4Config {
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub c4_shape_margin: f64,
    pub c4_shape_padding: f64,
    pub width: f64,
    pub height: f64,
    pub next_line_padding_x: f64,
    /// `c4.wrap`: whether elements that may wrap do.
    pub wrap: bool,
    pub text_placement: C4TextPlacement,
    /// `c4.useMaxWidth`. Off by default, as in the configuration carcimaid
    /// matches (mermaid's own default is on).
    pub use_max_width: bool,
    /// The fonts by name: each element kind, `boundary` and `message`.
    pub fonts: std::collections::BTreeMap<String, C4Font>,
    /// The fill and border colours of each element kind.
    pub colors: std::collections::BTreeMap<String, (String, String)>,
}

/// The C4 element kinds, with their default fill and border colours.
pub const C4_SHAPE_TYPES: [(&str, &str, &str); 20] = [
    ("person", "#08427B", "#073B6F"),
    ("external_person", "#686868", "#8A8A8A"),
    ("system", "#1168BD", "#3C7FC0"),
    ("system_db", "#1168BD", "#3C7FC0"),
    ("system_queue", "#1168BD", "#3C7FC0"),
    ("external_system", "#999999", "#8A8A8A"),
    ("external_system_db", "#999999", "#8A8A8A"),
    ("external_system_queue", "#999999", "#8A8A8A"),
    ("container", "#438DD5", "#3C7FC0"),
    ("container_db", "#438DD5", "#3C7FC0"),
    ("container_queue", "#438DD5", "#3C7FC0"),
    ("external_container", "#B3B3B3", "#A6A6A6"),
    ("external_container_db", "#B3B3B3", "#A6A6A6"),
    ("external_container_queue", "#B3B3B3", "#A6A6A6"),
    ("component", "#85BBF0", "#78A8D8"),
    ("component_db", "#85BBF0", "#78A8D8"),
    ("component_queue", "#85BBF0", "#78A8D8"),
    ("external_component", "#CCCCCC", "#BFBFBF"),
    ("external_component_db", "#CCCCCC", "#BFBFBF"),
    ("external_component_queue", "#CCCCCC", "#BFBFBF"),
];

impl Default for C4Config {
    fn default() -> Self {
        let mut fonts = std::collections::BTreeMap::new();
        let mut colors = std::collections::BTreeMap::new();
        let font = |size: f64| C4Font {
            family: r#""Open Sans", sans-serif"#.into(),
            size,
            weight: "normal".into(),
        };
        for (name, bg, border) in C4_SHAPE_TYPES {
            fonts.insert(name.to_string(), font(14.0));
            colors.insert(name.to_string(), (bg.to_string(), border.to_string()));
        }
        // Not element kinds, but fonts of the configuration all the same.
        fonts.insert("boundary".to_string(), font(14.0));
        fonts.insert("message".to_string(), font(12.0));
        C4Config {
            diagram_margin_x: 50.0,
            diagram_margin_y: 10.0,
            c4_shape_margin: 50.0,
            c4_shape_padding: 20.0,
            width: 216.0,
            height: 60.0,
            next_line_padding_x: 0.0,
            wrap: true,
            text_placement: C4TextPlacement::Tspan,
            use_max_width: false,
            fonts,
            colors,
        }
    }
}
