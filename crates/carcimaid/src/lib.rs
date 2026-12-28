//! carcimaid — a pure-Rust renderer that turns [mermaid] diagrams into SVG.
//!
//! The pipeline is staged so each diagram type plugs into shared infrastructure:
//!
//! ```text
//!   text ──▶ parse ──▶ IR (diagram model) ──▶ layout ──▶ render ──▶ SVG
//! ```
//!
//! - [`parser`] turns mermaid source text into a typed diagram model.
//! - [`ir`] is that typed model: layout-independent description of a diagram.
//! - [`layout`] assigns geometry (positions, sizes, edge routes).
//! - [`render`] emits SVG from a laid-out diagram.
//!
//! [mermaid]: https://github.com/mermaid-js/mermaid
//!
//! ## Attribution
//!
//! carcimaid is developed for behavioural compliance with mermaid. See
//! `ATTRIBUTION.md` at the repository root for the grammar, layout algorithm,
//! and example corpus it derives from, all used under their original licenses.

mod color;
mod datetime;
pub mod error;
mod fdlibm;
pub mod ir;
mod label;
pub mod layout;
mod numfmt;
pub mod parser;
pub mod render;
pub mod style;
pub mod text;
pub mod theme;
mod url;

pub use error::{Error, Result};
pub use ir::Theme;

/// The background painted behind a rendered diagram.
///
/// This controls only the SVG root element's `background-color`; it has no
/// effect on the diagram's own fills, strokes, or geometry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Background {
    /// mermaid's default — an opaque white background.
    #[default]
    Default,
    /// No background fill; the SVG root is left transparent (`rgba(0,0,0,0)`),
    /// so whatever sits behind the SVG shows through.
    Transparent,
    /// A caller-supplied CSS colour (e.g. `"black"`, `"#1e1e1e"`, `"rgb(...)"`).
    Color(String),
}

/// Caller-supplied overrides for a render.
///
/// Defaults reproduce [`render_to_svg`] exactly (opaque white background, theme
/// taken from the diagram's own frontmatter). Set only the fields you want to
/// change and leave the rest with `..Default::default()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderOptions {
    /// The SVG root background. See [`Background`].
    pub background: Background,
    /// Colour theme to use *in place of the built-in default*. `None` keeps the
    /// current behaviour: the diagram renders in whatever theme its own
    /// frontmatter (`config.theme`) or `%%{init}%%` directive selects, falling
    /// back to [`Theme::Default`] (light).
    ///
    /// When `Some`, the given theme becomes the default for diagrams that do
    /// not pick one themselves; a diagram's explicit `theme` still
    /// wins (matching mermaid's precedence of a diagram's config over the global
    /// `initialize()` theme).
    ///
    /// Honoured for flowcharts, sequence, class, state, git, ER, block,
    /// requirement, architecture, sankey, user journey and C4 diagrams,
    /// xycharts, gantt charts, treemaps, mindmaps, timelines, quadrant
    /// charts, radar charts, pie charts, kanban boards, packet diagrams,
    /// venn diagrams, Ishikawa diagrams, tree views, Wardley maps and
    /// event models.
    pub theme: Option<Theme>,
    /// The time to render as "now". `None` reads the system clock.
    ///
    /// Only gantt charts read the clock, as mermaid's do: for the today
    /// marker, for dates whose format leaves out the day (`HH:mm`), and for
    /// `after`/`until` references to tasks that do not exist. Set it to render
    /// such charts reproducibly.
    pub now: Option<std::time::SystemTime>,
    /// Depart from mermaid's SVG where librsvg would draw it wrong. Off by
    /// default: the output then no longer matches mermaid's element for
    /// element, though a browser draws it (nearly) the same.
    ///
    /// Changes journey and `textPlacement: fo` C4 labels (SVG text instead of
    /// `foreignObject`), timeline labels (no `dy` on the text as well as on
    /// its rows), sankey labels (a space instead of a line break before the
    /// value) and dash patterns (not `!important`).
    ///
    /// Text icons in architecture diagrams (`service a "Text"`) are still
    /// `foreignObject`s, which librsvg does not draw.
    pub librsvg: bool,
}

/// Render mermaid source text to an SVG string.
///
/// This is the top-level convenience entry point that runs the full pipeline.
/// It is intentionally thin so callers that need intermediate stages (e.g. the
/// compliance harness) can drive [`parser`], [`layout`], and [`render`] directly.
///
/// Equivalent to [`render_to_svg_with`] with [`RenderOptions::default`], and its
/// output is byte-for-byte the historical default.
pub fn render_to_svg(source: &str) -> Result<String> {
    render_to_svg_with(source, &RenderOptions::default())
}

/// Render mermaid source text to an SVG string with explicit [`RenderOptions`].
///
/// Only the overrides in `options` differ from [`render_to_svg`].
pub fn render_to_svg_with(source: &str, options: &RenderOptions) -> Result<String> {
    let mut diagram = parser::parse(source)?;
    // A consumer-supplied theme is a *default*: it applies only when the source
    // didn't select a theme itself, so an explicit `theme` in its configuration
    // still wins (mermaid resolves that over the global initialize theme).
    if let Some(theme) = options.theme {
        if parser::config_theme(source).is_none() {
            diagram.set_default_theme(theme);
        }
    }
    if let (Some(now), ir::Diagram::Gantt(g)) = (options.now, &mut diagram) {
        g.now = Some(match now.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_millis() as f64,
            Err(e) => -(e.duration().as_millis() as f64),
        });
    }
    let laid_out = layout::layout(&diagram)?;
    Ok(if options.librsvg {
        render::to_librsvg_svg(&laid_out, &options.background)
    } else {
        render::to_svg(&laid_out, &options.background)
    })
}
