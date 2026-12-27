//! Venn diagram layout: a port of mermaid 11.15's `vennRenderer.ts`.
//!
//! venn.js places the circles and their labels (see [`super::vennjs`]).
//! mermaid runs it twice: the diagram's own circles always keep a 15px
//! padding, while the `text` nodes and the circles of the hand-drawn look
//! follow `venn.padding`. The `text` nodes of an area go into a grid inside
//! the largest circle that fits around the area's middle.
//!
//! mermaid builds all this in an element that is not in the page, where text
//! has no width, so venn.js never wraps a label.

use super::treemap::{css_color, js_parse};
use super::vennjs::{self, js_max, js_min, Area, Circle, Circles, Names};
use super::xychart::js_num;
use crate::color::{is_color, is_dark, lighten, transparentize};
use crate::ir::{Look, VennDiagram, VennSubset, VennText};
use crate::parser::git::V8Random;
use crate::render::mindmap::css_number;
use crate::theme::ThemeVariables;
use crate::{Error, Result};

/// mermaid's sizes are for a diagram this wide.
const REFERENCE_WIDTH: f64 = 1600.0;
/// The padding venn.js draws its circles with.
const CHART_PADDING: f64 = 15.0;
/// The colours venn.js gives its circles (d3's `schemeCategory10`), which
/// show through where mermaid sets one the browser cannot read.
const CHART_COLORS: [&str; 10] = [
    "#1f77b4", "#ff7f0e", "#2ca02c", "#d62728", "#9467bd", "#8c564b", "#e377c2", "#7f7f7f",
    "#bcbd22", "#17becf",
];

/// A path rough.js drew.
#[derive(Debug, Clone, PartialEq)]
pub struct VennSketch {
    pub d: String,
    pub stroke: String,
    pub stroke_width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VennShape {
    Path { d: String, style: String },
    Sketch(Vec<VennSketch>),
}

/// A set's circle or an intersection, with its label.
#[derive(Debug, Clone, PartialEq)]
pub struct VennArea {
    pub class: String,
    /// `data-venn-sets`.
    pub sets: String,
    pub shape: VennShape,
    pub label: String,
    /// The label's position.
    pub at: (f64, f64),
    pub label_style: String,
}

/// A `text` node's box.
#[derive(Debug, Clone, PartialEq)]
pub struct VennNode {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: String,
    /// The `color` of its style, as the browser writes it.
    pub color: Option<String>,
    /// The grid cell it is in: x, y, width and height.
    pub cell: [f64; 4],
}

/// The `text` nodes of one area.
#[derive(Debug, Clone, PartialEq)]
pub struct VennNodes {
    /// The circle they are placed in.
    pub centre: (f64, f64),
    pub radius: f64,
    pub nodes: Vec<VennNode>,
}

/// A laid-out venn diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutVenn {
    pub theme_vars: ThemeVariables,
    pub title: String,
    pub title_style: String,
    pub use_max_width: bool,
    /// Whether to draw the outlines of the `text` nodes' grid.
    pub debug: bool,
    pub width: f64,
    pub height: f64,
    /// The scale of the font sizes and line widths.
    pub scale: f64,
    pub title_height: f64,
    pub areas: Vec<VennArea>,
    /// `None` where the diagram has no `text` nodes at all.
    pub nodes: Option<Vec<VennNodes>>,
}

/// An inline style as the browser keeps it: declarations it cannot read are
/// ignored, and one set again stays where it was.
#[derive(Debug, Clone, Default)]
struct Inline(Vec<(&'static str, String)>);

impl Inline {
    fn set(&mut self, property: &'static str, value: &str) -> &mut Self {
        if value.is_empty() {
            self.0.retain(|(p, _)| *p != property);
        } else if let Some(value) = css_value(property, value) {
            match self.0.iter_mut().find(|(p, _)| *p == property) {
                Some((_, v)) => *v = value,
                None => self.0.push((property, value)),
            }
        }
        self
    }

    fn write(&self) -> String {
        let declarations: Vec<String> = self.0.iter().map(|(p, v)| format!("{p}: {v};")).collect();
        declarations.join(" ")
    }
}

/// `value` as the browser writes it back, or `None` where it is not one
/// `property` takes.
fn css_value(property: &str, value: &str) -> Option<String> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "inherit" | "initial" | "unset" | "revert" | "revert-layer"
    ) {
        return Some(lower);
    }
    // A number and its unit.
    let digits = lower.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let number = digits
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && !digits.is_empty());
    let unit = &lower[digits.len()..];
    match property {
        "fill" | "stroke" | "color" => {
            let keyword = match lower.as_str() {
                "none" => property != "color",
                // khroma does not know these two.
                "currentcolor" | "steelblue" | "tomato" => true,
                _ => false,
            };
            (keyword || is_color(value)).then(|| css_color(value))
        }
        "fill-opacity" => match unit {
            "" => Some(css_number(number?)),
            "%" => Some(css_number(number? / 100.0)),
            _ => None,
        },
        "stroke-width" | "font-size" => {
            const UNITS: [&str; 17] = [
                "", "%", "px", "em", "rem", "ex", "ch", "pt", "pc", "in", "cm", "mm", "q", "vw",
                "vh", "vmin", "vmax",
            ];
            let number = number.filter(|v| *v >= 0.0 && UNITS.contains(&unit))?;
            Some(css_number(number) + unit)
        }
        _ => Some(value.to_string()),
    }
}

/// `buildStyleByKey`: the `style` statements, looked up by their targets.
struct Styles<'a>(&'a VennDiagram);

impl<'a> Styles<'a> {
    /// The last value given for `property` of `key` (names joined by `|`).
    fn get(&self, key: &str, property: &str) -> Option<&'a str> {
        self.0
            .styles
            .iter()
            .filter(|s| s.targets.join("|") == key)
            .flat_map(|s| &s.entries)
            .rev()
            .find(|(p, _)| p == property)
            .map(|(_, v)| v.as_str())
    }

    /// The same, where JavaScript takes it for true.
    fn truthy(&self, key: &str, property: &str) -> Option<&'a str> {
        self.get(key, property).filter(|v| !v.is_empty())
    }
}

/// `subsets` as venn.js takes them.
fn areas_of(subsets: &[&VennSubset], names: &Names) -> Vec<Area> {
    subsets
        .iter()
        .map(|s| Area {
            sets: s.sets.iter().filter_map(|n| names.number(n)).collect(),
            size: s.size,
        })
        .collect()
}

fn names_of(subsets: &[&VennSubset]) -> Names {
    Names::new(
        subsets
            .iter()
            .filter(|s| s.sets.len() == 1)
            .map(|s| s.sets[0].as_str()),
    )
}

/// A venn.js layout of some of the diagram's subsets.
struct Solution {
    areas: Vec<Area>,
    circles: Circles,
    centres: Vec<(f64, f64)>,
}

impl Solution {
    fn new(
        subsets: &[&VennSubset],
        (width, height): (f64, f64),
        padding: f64,
        rng: &mut V8Random,
    ) -> Result<Solution> {
        let names = names_of(subsets);
        let areas = areas_of(subsets, &names);
        let solution =
            vennjs::venn(&areas, &names, rng).map_err(|e| Error::Layout(format!("venn: {e}")))?;
        let circles = vennjs::normalize_solution(&solution, &names);
        let circles = vennjs::scale_solution(circles, width, height, padding);
        let centres = vennjs::text_centres(&circles, &areas);
        Ok(Solution {
            areas,
            circles,
            centres,
        })
    }

    /// The circles of area `i`.
    fn circles(&self, i: usize) -> Vec<Circle> {
        self.areas[i]
            .sets
            .iter()
            .map(|&s| vennjs::circle(&self.circles, s))
            .collect()
    }
}

/// `intersectionAreaPath`
fn area_path(circles: &[Circle]) -> String {
    let (_, arcs) = vennjs::intersection_area(circles);
    let n = js_num;
    match arcs[..] {
        [] => "M 0 0".to_string(),
        [arc] => {
            let Circle { x, y, radius: r } = arc.circle;
            let (d, r, left) = (n(r * 2.0), n(r), n(-r));
            format!(
                "\nM {} {} \nm {left} 0 \na {r} {r} 0 1 0 {d} 0 \na {r} {r} 0 1 0 {} 0",
                n(x),
                n(y),
                n(-arc.circle.radius * 2.0),
            )
        }
        [first, ..] => {
            let mut d = format!("\nM {} {}", n(first.p2.0), n(first.p2.1));
            for arc in arcs {
                let r = n(arc.circle.radius);
                let large = u8::from(arc.large);
                d += &format!(" \nA {r} {r} 0 {large} 1 {} {}", n(arc.p1.0), n(arc.p1.1));
            }
            d
        }
    }
}

/// What venn.js's `wrapText` leaves of a label: its words, one space apart
/// (a blank at the start stays).
fn wrap_text(label: &str) -> String {
    let mut words = label.split(|c: char| c.is_whitespace());
    let mut out = words.next().unwrap_or("").to_string();
    for word in words.filter(|w| !w.is_empty()) {
        out.push(' ');
        out.push_str(word);
    }
    out
}

/// The paths of a rough.js drawing.
fn sketch(drawable: &roughr::Drawable, o: &roughr::Options) -> VennShape {
    let mut paths = Vec::new();
    let fill = drawable.fill_path(None);
    if let Some(color) = o.fill.as_ref().filter(|_| !fill.is_empty()) {
        paths.push(VennSketch {
            d: fill,
            stroke: color.clone(),
            stroke_width: o.fill_weight,
        });
    }
    if o.stroke != roughr::Options::NONE {
        paths.push(VennSketch {
            d: drawable.stroke_path(None),
            stroke: o.stroke.clone(),
            stroke_width: o.stroke_width,
        });
    }
    VennShape::Sketch(paths)
}

/// Lay out a venn diagram.
pub fn layout(v: &VennDiagram) -> Result<LaidOutVenn> {
    if v.subsets.is_empty() {
        return Err(Error::Layout("venn: a diagram needs a set".into()));
    }
    let theme_vars = ThemeVariables::new(v.theme, v.theme_explicit, &v.theme_variables);
    let var = |name: &str| theme_vars.get(name);
    let hand_drawn = v.look == Look::HandDrawn;
    let styles = Styles(v);
    let scale = v.width / REFERENCE_WIDTH;
    let title_height = if v.title.is_empty() {
        0.0
    } else {
        48.0 * scale
    };
    let size = (v.width, v.height - title_height);

    // `Math.random`'s first value goes to Iconify, when the page loads.
    let mut rng = V8Random::new(1);
    rng.next_f64();
    // venn.js draws no set of size 0, nor its unions.
    let empty: Vec<&str> = v
        .subsets
        .iter()
        .filter(|s| s.size == 0.0 && s.sets.len() == 1)
        .map(|s| s.sets[0].as_str())
        .collect();
    let drawn: Vec<&VennSubset> = v
        .subsets
        .iter()
        .filter(|s| !s.sets.iter().any(|n| empty.contains(&n.as_str())))
        .collect();
    let chart = if drawn.is_empty() {
        None
    } else {
        Some(Solution::new(&drawn, size, CHART_PADDING, &mut rng)?)
    };
    let all: Vec<&VennSubset> = v.subsets.iter().collect();
    let inner = Solution::new(&all, size, v.padding, &mut rng)?;
    // The last subset of those with the same sets.
    let inner_area = |sets: &[String]| v.subsets.iter().rposition(|s| s.sets == sets);

    let theme_colors: Vec<&str> = (1..=8)
        .map(|i| var(&format!("venn{i}")))
        .filter(|c| !c.is_empty())
        .collect();
    let background = Some(var("background")).filter(|b| !b.is_empty());
    let dark = is_dark(background.unwrap_or("#f4f4f4"));
    let label_size = format!("{}px", js_num(48.0 * scale));
    let set_text_color = [
        var("vennSetTextColor"),
        var("primaryTextColor"),
        var("textColor"),
    ]
    .into_iter()
    .find(|c| !c.is_empty())
    .unwrap_or("");

    // venn.js colours each name once, in turn.
    let mut chart_colored: Vec<&str> = Vec::new();
    let mut circle_index = 0;
    let mut areas = Vec::new();
    for (i, subset) in drawn.iter().enumerate() {
        let Some(chart) = &chart else { break };
        let key = subset.sets.join("|");
        let path = area_path(&chart.circles(i));
        let label = drawn
            .iter()
            .rev()
            .filter(|s| s.sets == subset.sets)
            .find_map(|s| s.label.as_deref());
        let mut style = Inline::default();
        style.set("fill-opacity", "0");
        let mut label_style = Inline::default();
        let mut rough = roughr::Generator::new().default_options();
        rough.roughness = 0.7;
        rough.seed = v.hand_drawn_seed;
        rough.fill_weight = 2.0;
        let class;
        let shape;

        if let [name] = &subset.sets[..] {
            let nth = chart_colored
                .iter()
                .position(|n| n == name)
                .unwrap_or_else(|| {
                    chart_colored.push(name);
                    chart_colored.len() - 1
                });
            let chart_color = CHART_COLORS[nth % CHART_COLORS.len()];
            style.set("fill", chart_color).set("fill-opacity", ".25");
            label_style.set("fill", chart_color);

            let n = circle_index;
            circle_index += 1;
            class = format!("venn-circle venn-set-{}", n % 8);
            let theme_color = match theme_colors.len() {
                0 => var("primaryColor"),
                len => theme_colors[n % len],
            };
            let base = styles.truthy(&key, "fill").unwrap_or(theme_color);
            let stroke = styles.truthy(&key, "stroke").unwrap_or(base);
            let default_width = js_num(5.0 * scale);
            let stroke_width = styles
                .truthy(&key, "stroke-width")
                .unwrap_or(&default_width);
            shape = if hand_drawn {
                let c = inner_area(&subset.sets)
                    .and_then(|i| inner.circles(i).first().copied())
                    .unwrap_or_default();
                rough.fill = Some(transparentize(base, 0.7));
                rough.hachure_gap = 8.0;
                rough.hachure_angle = -41.0 + n as f64 * 60.0;
                rough.stroke = stroke.to_string();
                rough.stroke_width = js_parse(Some(stroke_width), true);
                let gen = roughr::Generator::new();
                sketch(&gen.circle(c.x, c.y, c.radius * 2.0, &rough), &rough)
            } else {
                style
                    .set("fill", base)
                    .set(
                        "fill-opacity",
                        styles.get(&key, "fill-opacity").unwrap_or("0.1"),
                    )
                    .set("stroke", stroke)
                    .set("stroke-width", stroke_width)
                    .set("stroke-opacity", "0.95");
                VennShape::Path {
                    d: path,
                    style: style.write(),
                }
            };
            let text_color = match styles.truthy(&key, "color") {
                Some(c) => c.to_string(),
                None => lighten(base, if dark { 30.0 } else { -30.0 }),
            };
            label_style
                .set("font-size", &label_size)
                .set("fill", &text_color);
        } else {
            class = "venn-intersection".to_string();
            let fill = styles.truthy(&key, "fill");
            shape = match fill {
                Some(fill) if hand_drawn => {
                    rough.fill = Some(transparentize(fill, 0.3));
                    rough.fill_style = "cross-hatch".to_string();
                    rough.hachure_gap = 6.0;
                    rough.hachure_angle = 60.0;
                    rough.stroke = roughr::Options::NONE.to_string();
                    sketch(&roughr::Generator::new().path(&path, &rough), &rough)
                }
                _ => {
                    if !hand_drawn {
                        let opacity = if fill.is_some() { "1" } else { "0" };
                        style
                            .set("fill-opacity", opacity)
                            .set("fill", styles.get(&key, "fill").unwrap_or("transparent"));
                    }
                    VennShape::Path {
                        d: path,
                        style: style.write(),
                    }
                }
            };
            label_style
                .set("fill", "#444")
                .set("font-size", &label_size)
                .set("fill", styles.get(&key, "color").unwrap_or(set_text_color));
        }
        let at = chart.centres[i];
        areas.push(VennArea {
            class,
            sets: subset.sets.join("_"),
            shape,
            label: wrap_text(label.unwrap_or(match &subset.sets[..] {
                [name] => name,
                _ => "",
            })),
            at: (at.0.floor(), at.1.floor()),
            label_style: label_style.write(),
        });
    }

    let nodes = (!v.texts.is_empty()).then(|| {
        let mut groups: Vec<(&[String], Vec<&VennText>)> = Vec::new();
        for t in &v.texts {
            match groups.iter_mut().find(|(sets, _)| *sets == t.sets) {
                Some((_, texts)) => texts.push(t),
                None => groups.push((&t.sets, vec![t])),
            }
        }
        groups
            .into_iter()
            .filter_map(|(sets, texts)| {
                let i = inner_area(sets)?;
                let labelled = v.subsets[i].label.is_some();
                let circles = inner.circles(i);
                Some(place_nodes(
                    inner.centres[i],
                    &circles,
                    labelled,
                    &texts,
                    scale,
                    &styles,
                ))
            })
            .collect()
    });

    let title_color = [var("vennTitleTextColor"), var("titleColor")]
        .into_iter()
        .find(|c| !c.is_empty())
        .unwrap_or("");
    let title_style = Inline::default().set("fill", title_color).write();
    Ok(LaidOutVenn {
        title: v.title.clone(),
        title_style,
        use_max_width: v.use_max_width,
        debug: v.use_debug_layout,
        width: v.width,
        height: v.height,
        scale,
        title_height,
        areas,
        nodes,
        theme_vars,
    })
}

/// The `text` nodes of the area around `centre`, the intersection of
/// `circles` (`renderTextNodes`).
fn place_nodes(
    centre: (f64, f64),
    circles: &[Circle],
    labelled: bool,
    texts: &[&VennText],
    scale: f64,
    styles: &Styles,
) -> VennNodes {
    let least = |f: &dyn Fn(&Circle) -> f64| circles.iter().map(f).fold(f64::INFINITY, js_min);
    let smallest = least(&|c| c.radius);
    let raw = least(&|c| c.radius - js_hypot(centre.0 - c.x, centre.1 - c.y));
    let mut radius = if raw.is_finite() {
        js_max(0.0, raw)
    } else {
        0.0
    };
    if radius == 0.0 && smallest.is_finite() {
        radius = smallest * 0.6;
    }

    let width = js_max(80.0 * scale, radius * 2.0 * 0.95);
    let height = js_max(60.0 * scale, radius * 2.0 * 0.95);
    let below_label = if labelled {
        js_min(32.0 * scale, radius * 0.25)
    } else {
        0.0
    };
    let offset = below_label + if texts.len() <= 2 { 30.0 * scale } else { 0.0 };
    let start_x = centre.0 - width / 2.0;
    let start_y = centre.1 - height / 2.0 + offset;
    let cols = (texts.len() as f64).sqrt().ceil().max(1.0);
    let rows = (texts.len() as f64 / cols).ceil().max(1.0);
    let (cell_w, cell_h) = (width / cols, height / rows);
    let nodes = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let col = i as f64 % cols;
            let row = (i as f64 / cols).floor();
            let x = start_x + cell_w * (col + 0.5);
            let y = start_y + cell_h * (row + 0.5);
            let (w, h) = (cell_w * 0.9, cell_h * 0.9);
            VennNode {
                x: x - w / 2.0,
                y: y - h / 2.0,
                width: w,
                height: h,
                text: t.label.clone(),
                color: styles
                    .truthy(&t.id, "color")
                    .and_then(|c| css_value("color", c)),
                cell: [
                    start_x + cell_w * col,
                    start_y + cell_h * row,
                    cell_w,
                    cell_h,
                ],
            }
        })
        .collect();
    VennNodes {
        centre,
        radius,
        nodes,
    }
}

/// V8's `Math.hypot` of two numbers, a compensated sum of scaled squares.
fn js_hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let max = js_max(a, b);
    if max == 0.0 || !max.is_finite() {
        return max;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}
