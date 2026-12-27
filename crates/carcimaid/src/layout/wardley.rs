//! Wardley map layout: a port of mermaid 11.15's `wardleyRenderer.ts`, up to
//! writing the elements out.
//!
//! The map gives every node its place, so there is little to lay out: the
//! boxes around pipelines (which take the place of the node they belong to),
//! the ends of links and trends at the edges of the nodes, and the box that
//! lists the annotations, which is as wide as its text.

use super::xychart::{js_num, PAGE_WIDTH};
use crate::fdlibm::atan2;
use crate::ir::{
    WardleyDiagram, WardleyFlow, WardleyNodeKind, WardleyPlaced, WardleyStage, WardleyStrategy,
};
use crate::text::Font;
use crate::theme::ThemeVariables;

// The defaults of mermaid's `wardley-beta` options. It drops them from a
// diagram's own configuration, so they are what every map is drawn with.
const SIZE: (f64, f64) = (900.0, 600.0);
pub const PADDING: f64 = 48.0;
pub const NODE_RADIUS: f64 = 6.0;
const NODE_LABEL_OFFSET: f64 = 8.0;

/// The size of the square that stands for a node with a pipeline.
pub const SQUARE: f64 = NODE_RADIUS * 1.6;

const STAGES: [&str; 4] = ["Genesis", "Custom Built", "Product", "Commodity"];

/// The colours of `getTheme`.
#[derive(Debug, Clone, PartialEq)]
pub struct Colors {
    pub background: String,
    pub axis: String,
    pub axis_text: String,
    pub component_fill: String,
    pub component_stroke: String,
    pub component_label: String,
    pub link: String,
    pub evolution: String,
}

/// Text with its anchor.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub x: f64,
    pub y: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    /// Where the line in front of it is, except for the first stage.
    pub line: Option<f64>,
    pub center: f64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// From x, y to x, y.
    pub line: [f64; 4],
    pub dashed: bool,
    pub flow: Option<WardleyFlow>,
    /// The label and its angle in degrees.
    pub label: Option<(Label, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub x: f64,
    pub y: f64,
    pub kind: WardleyNodeKind,
    pub strategy: Option<WardleyStrategy>,
    pub pipeline_parent: bool,
    /// The bar that marks inertia: its x, and its ends.
    pub inertia: Option<(f64, f64, f64)>,
    pub label: Label,
}

/// The list of annotations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnnotationsBox {
    /// Its x, y, width and height, unless it is empty.
    pub rect: Option<[f64; 4]>,
    pub lines: Vec<Label>,
}

/// A laid-out Wardley map.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutWardley {
    pub colors: Colors,
    pub width: f64,
    pub height: f64,
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub stages: Vec<Stage>,
    /// The boxes around pipelines (x, y, width, height), if there are any
    /// pipelines.
    pub pipelines: Vec<[f64; 4]>,
    /// The lines from each component of a pipeline to the next.
    pub pipeline_links: Vec<[f64; 4]>,
    pub links: Vec<Link>,
    pub trends: Vec<[f64; 4]>,
    pub nodes: Vec<Node>,
    pub annotations: Vec<Label>,
    pub annotations_box: Option<AnnotationsBox>,
    pub notes: Vec<Label>,
    pub accelerators: Vec<Label>,
    pub deaccelerators: Vec<Label>,
}

/// `getTheme`, whose fallbacks only show where the configuration has some of
/// the `wardley` colours and names a theme.
fn colors(vars: &ThemeVariables) -> Colors {
    let find = |name: &str| vars.find(&format!("wardley.{name}"));
    let of = |name: &str, fallback: &str| find(name).unwrap_or(fallback).to_string();
    let text = vars.get("primaryTextColor");
    Colors {
        background: of("backgroundColor", vars.get("background")),
        axis: of("axisColor", "#000"),
        axis_text: of("axisTextColor", text),
        component_fill: of("componentFill", "#fff"),
        component_stroke: of("componentStroke", "#000"),
        component_label: of("componentLabelColor", text),
        link: of("linkStroke", "#000"),
        evolution: of("evolutionStroke", "#dc3545"),
    }
}

fn stages(stages: &[WardleyStage], chart_width: f64) -> Vec<Stage> {
    let named: Vec<(&str, Option<f64>)> = if stages.is_empty() {
        STAGES.map(|name| (name, None)).to_vec()
    } else {
        stages.iter().map(|s| (&*s.name, s.boundary)).collect()
    };
    let share = 1.0 / named.len() as f64;
    let bounded = named.iter().all(|(_, boundary)| boundary.is_some());
    let mut previous = 0.0;
    let stage = |(i, (name, boundary)): (usize, &(&str, Option<f64>))| {
        let (start, end) = match boundary {
            Some(end) if bounded => (std::mem::replace(&mut previous, *end), *end),
            _ => (i as f64 * share, (i + 1) as f64 * share),
        };
        let start = PADDING + start * chart_width;
        let end = PADDING + end * chart_width;
        Stage {
            line: (i > 0).then_some(start),
            center: (start + end) / 2.0,
            name: name.to_string(),
        }
    };
    named.iter().enumerate().map(stage).collect()
}

/// The point `radius` from `from` on the way to `to`.
fn towards(from: (f64, f64), to: (f64, f64), radius: f64) -> (f64, f64) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let distance = (dx * dx + dy * dy).sqrt();
    (
        from.0 + (dx / distance) * radius,
        from.1 + (dy / distance) * radius,
    )
}

/// A link's label: beside its middle, along it, and never upside down.
fn link_label(from: (f64, f64), to: (f64, f64), text: String) -> (Label, f64) {
    const OFFSET: f64 = 8.0;
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let distance = (dx * dx + dy * dy).sqrt();
    let mut angle = atan2(dy, dx) * 180.0 / std::f64::consts::PI;
    if !(-90.0..=90.0).contains(&angle) {
        angle += 180.0;
    }
    let label = Label {
        x: (from.0 + to.0) / 2.0 + dy / distance * OFFSET,
        y: (from.1 + to.1) / 2.0 + -dx / distance * OFFSET,
        text,
    };
    (label, angle)
}

/// How large the page shows a map: it has less room than the default one is
/// wide. The height that leaves is in whole 1/64px, which makes the map a
/// little smaller still.
fn page_scale(width: f64, height: f64) -> f32 {
    if width <= PAGE_WIDTH {
        return 1.0;
    }
    let scale = PAGE_WIDTH / width;
    let shown_height = (height * scale * 64.0).floor() / 64.0;
    if height > 0.0 {
        scale.min(shown_height / height) as f32
    } else {
        scale as f32
    }
}

/// The box with the texts of `annotations`, at `x`, `y` or as near to it as the
/// map has room.
fn annotations_box(
    annotations: &[(f64, &str)],
    (x, y): (f64, f64),
    (width, height): (f64, f64),
    font: &Font,
) -> AnnotationsBox {
    const BOX_PADDING: f64 = 10.0;
    const LINE_HEIGHT: f64 = 16.0;
    let mut sorted: Vec<_> = annotations.iter().filter(|(_, t)| !t.is_empty()).collect();
    if sorted.is_empty() {
        return AnnotationsBox::default();
    }
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let texts: Vec<String> = sorted
        .iter()
        .map(|(number, text)| format!("{}. {text}", js_num(*number)))
        .collect();

    let scale = page_scale(width, height);
    let (mut text_width, mut text_height) = (0.0, 0.0);
    for text in &texts {
        let shown = text.split([' ', '\t', '\n']).filter(|w| !w.is_empty());
        let (w, h) = font.scaled_run(&shown.collect::<Vec<_>>().join(" "), scale);
        text_width = f64::max(text_width, w);
        text_height = f64::max(text_height, h);
    }
    let box_width = text_width + BOX_PADDING * 2.0 + 105.0;
    let box_height = texts.len() as f64 * LINE_HEIGHT + BOX_PADDING * 2.0 + text_height / 2.0;
    let x = PADDING.max(x.min(width - PADDING - box_width));
    let y = PADDING.max(y.min(height - PADDING - box_height));
    let line = |(i, text)| Label {
        x: x + BOX_PADDING,
        y: y + BOX_PADDING + (i + 1) as f64 * LINE_HEIGHT,
        text,
    };
    AnnotationsBox {
        rect: Some([x, y, box_width, box_height]),
        lines: texts.into_iter().enumerate().map(line).collect(),
    }
}

/// Lay out a Wardley map.
pub fn layout(d: &WardleyDiagram) -> LaidOutWardley {
    let (width, height) = d.size.unwrap_or(SIZE);
    let chart_width = width - PADDING * 2.0;
    let chart_height = height - PADDING * 2.0;
    let project = |x: f64, y: f64| {
        (
            PADDING + (x / 100.0) * chart_width,
            height - PADDING - (y / 100.0) * chart_height,
        )
    };
    let placed = |p: &WardleyPlaced| {
        let (x, y) = project(p.x, p.y);
        let text = p.text.clone();
        Label { x, y, text }
    };

    let mut at: Vec<(f64, f64)> = d.nodes.iter().map(|n| project(n.x, n.y)).collect();
    let mut pipelines = Vec::with_capacity(d.pipelines.len());
    let mut pipeline_links = Vec::new();
    // The pipelines each component is in.
    let mut members = std::collections::HashSet::new();
    for p in &d.pipelines {
        const BOX_PADDING: f64 = 15.0;
        const BOX_HEIGHT: f64 = NODE_RADIUS * 4.0;
        let mut sorted = p.components.clone();
        sorted.sort_by(|a, b| d.nodes[*a].x.total_cmp(&d.nodes[*b].x));
        for pair in sorted.windows(2) {
            let (a, b) = (at[pair[0]], at[pair[1]]);
            pipeline_links.push([a.0, a.1, b.0, b.1]);
        }
        let (mut min, mut max, mut y) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
        for &c in &p.components {
            min = min.min(at[c].0);
            max = max.max(at[c].0);
            y = at[c].1;
            members.insert((p.parent, c));
        }
        let top = y - BOX_HEIGHT / 2.0;
        at[p.parent] = ((min + max) / 2.0, top - SQUARE / 6.0);
        pipelines.push([
            min - BOX_PADDING,
            top,
            max - min + BOX_PADDING * 2.0,
            BOX_HEIGHT,
        ]);
    }

    let radius = |i: usize| {
        if d.nodes[i].pipeline_parent {
            SQUARE / std::f64::consts::SQRT_2
        } else {
            NODE_RADIUS
        }
    };
    let links = d
        .links
        .iter()
        // A pipeline's own components need no link to it.
        .filter(|l| !members.contains(&(l.target, l.source)))
        .map(|l| {
            let (from, to) = (at[l.source], at[l.target]);
            let (x1, y1) = towards(from, to, radius(l.source));
            let (x2, y2) = towards(to, from, radius(l.target));
            Link {
                line: [x1, y1, x2, y2],
                dashed: l.dashed,
                flow: l.flow,
                label: l.label.clone().map(|text| link_label(from, to, text)),
            }
        })
        .collect();

    let trends = d
        .trends
        .iter()
        .map(|t| {
            // Its arrow stops short of where the node would be.
            const SHORTEN: f64 = NODE_RADIUS + 2.0;
            let (x, y) = at[t.node];
            let (mut tx, mut ty) = project(t.target, d.nodes[t.node].y);
            let (dx, dy) = (tx - x, ty - y);
            let distance = (dx * dx + dy * dy).sqrt();
            if distance > SHORTEN {
                tx -= (dx / distance) * SHORTEN;
                ty -= (dy / distance) * SHORTEN;
            }
            [x, y, tx, ty]
        })
        .collect();

    let nodes = d
        .nodes
        .iter()
        .zip(&at)
        .map(|(n, &(x, y))| {
            let far = if n.strategy.is_some() { 10.0 } else { 0.0 };
            let (dx, dy) = n.label_offset.unwrap_or(match n.kind {
                WardleyNodeKind::Anchor => (0.0, -3.0),
                _ => (NODE_LABEL_OFFSET + far, -NODE_LABEL_OFFSET - far),
            });
            let half = if n.pipeline_parent {
                SQUARE / 2.0
            } else {
                NODE_RADIUS
            };
            let mut inertia_offset = half + 15.0;
            if n.strategy.is_some() {
                inertia_offset += NODE_RADIUS + 10.0;
            }
            Node {
                x,
                y,
                kind: n.kind,
                strategy: n.strategy,
                pipeline_parent: n.pipeline_parent,
                inertia: n
                    .inertia
                    .then_some((x + inertia_offset, y - half, y + half)),
                label: Label {
                    x: x + dx,
                    y: y + dy,
                    text: n.label.clone(),
                },
            }
        })
        .collect();

    let vars = ThemeVariables::new(d.theme, d.theme_explicit, &d.theme_variables);
    // Without a stylesheet the text is in the font of the element around the
    // `<svg>`, which only the configuration's own `fontFamily` sets.
    let font = Font::from_css(vars.get("rootFontFamily"), "11px");
    let listed: Vec<_> = d.annotations.iter().map(|a| (a.number, &*a.text)).collect();
    LaidOutWardley {
        colors: colors(&vars),
        width,
        height,
        title: d.title.clone(),
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        stages: stages(&d.stages, chart_width),
        pipelines,
        pipeline_links,
        links,
        trends,
        nodes,
        annotations: d
            .annotations
            .iter()
            .map(|a| {
                let (x, y) = project(a.x, a.y);
                let text = js_num(a.number);
                Label { x, y, text }
            })
            .collect(),
        annotations_box: d
            .annotations_box
            .filter(|_| !listed.is_empty())
            .map(|(x, y)| annotations_box(&listed, project(x, y), (width, height), &font)),
        notes: d.notes.iter().map(placed).collect(),
        accelerators: d.accelerators.iter().map(placed).collect(),
        deaccelerators: d.deaccelerators.iter().map(placed).collect(),
    }
}
