//! Treemap layout: a port of mermaid 11.15's treemap `renderer.ts` and of the
//! d3-hierarchy pieces it uses (`hierarchy().sum().sort()`, `treemap()` with
//! the squarified tiling, rounded).
//!
//! The renderer sizes its labels in the browser: a leaf's label shrinks from
//! 38px until it fits, a section's label is cut short with an ellipsis, and a
//! label or value that cannot fit is hidden. Those loops are replayed here
//! with the text measured as Chromium's `getComputedTextLength` reports it.
//! Changing a label's font size through d3's `style()` makes Chromium write
//! the `style` attribute back out in its own form (`fill: rgb(…);`), so the
//! inline styles are modelled as Chromium's declaration blocks
//! ([`InlineStyle`]).

use crate::ir::{Theme, Treemap, TreemapNode};
use crate::layout::xychart::js_round;
use crate::numfmt::Format;
use crate::text;
use crate::{Error, Result};

const SECTION_INNER_PADDING: f64 = 10.0;
const SECTION_HEADER_HEIGHT: f64 = 25.0;
/// The title's font size (`.treemapTitle`).
const TITLE_FONT_SIZE: f64 = 14.0;

/// A section (a node with children), drawn as a `g.treemapSection`.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The unnamed root, whose shapes are hidden.
    pub is_root: bool,
    pub fill: String,
    pub stroke: String,
    /// The section rect's `style`.
    pub rect_style: String,
    /// The label as drawn (cut short with `...` to fit).
    pub label: String,
    pub label_style: String,
    /// The formatted value (empty for 0).
    pub value: String,
    pub value_style: String,
}

/// A leaf, drawn as a `g.treemapLeafGroup`.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The group's `class`.
    pub class: String,
    pub fill: String,
    pub rect_style: String,
    pub label: String,
    pub label_style: String,
    pub value: String,
    pub value_y: f64,
    pub value_style: String,
}

/// A laid-out treemap.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutTreemap {
    pub theme: Theme,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// The title's `x` (half the drawing's width).
    pub title_x: f64,
    /// The drawing's offset below the title (30 with a title, else 0).
    pub title_height: f64,
    pub show_values: bool,
    pub use_max_width: bool,
    /// The `viewBox`: the drawing's bounding box with `diagramPadding`.
    pub view_box: (f64, f64, f64, f64),
    /// Sections in breadth-first order, the root first.
    pub sections: Vec<Section>,
    /// Leaves in depth-first order.
    pub leaves: Vec<Leaf>,
    /// Each `classDef`'s name and its declarations as the stylesheet carries
    /// them (`createCssStyles`, written back out by Chromium).
    pub class_css: Vec<(String, String)>,
}

// ---------------------------------------------------------------------------
// Theme colours
// ---------------------------------------------------------------------------

/// `themeVariables.cScale0..11`, `cScalePeer0..11` and `cScaleLabel0..11`,
/// as the oracle's stylesheet resolves them for each theme.
pub(crate) struct Scales {
    pub(crate) fill: [&'static str; 12],
    peer: [&'static str; 12],
    label: [&'static str; 12],
}

pub(crate) fn scales(theme: Theme) -> Scales {
    match theme {
        Theme::Default => Scales {
            fill: [
                "hsl(240, 100%, 76.2745098039%)",
                "hsl(60, 100%, 73.5294117647%)",
                "hsl(80, 100%, 76.2745098039%)",
                "hsl(270, 100%, 76.2745098039%)",
                "hsl(300, 100%, 76.2745098039%)",
                "hsl(330, 100%, 76.2745098039%)",
                "hsl(0, 100%, 76.2745098039%)",
                "hsl(30, 100%, 76.2745098039%)",
                "hsl(90, 100%, 76.2745098039%)",
                "hsl(150, 100%, 76.2745098039%)",
                "hsl(180, 100%, 76.2745098039%)",
                "hsl(210, 100%, 76.2745098039%)",
            ],
            peer: [
                "hsl(240, 100%, 61.2745098039%)",
                "hsl(60, 100%, 48.5294117647%)",
                "hsl(80, 100%, 56.2745098039%)",
                "hsl(270, 100%, 61.2745098039%)",
                "hsl(300, 100%, 61.2745098039%)",
                "hsl(330, 100%, 61.2745098039%)",
                "hsl(0, 100%, 61.2745098039%)",
                "hsl(30, 100%, 61.2745098039%)",
                "hsl(90, 100%, 61.2745098039%)",
                "hsl(150, 100%, 61.2745098039%)",
                "hsl(180, 100%, 61.2745098039%)",
                "hsl(210, 100%, 61.2745098039%)",
            ],
            label: [
                "#ffffff", "black", "black", "#ffffff", "black", "black", "black", "black",
                "black", "black", "black", "black",
            ],
        },
        Theme::Base => Scales {
            fill: [
                "hsl(40.5882352941, 100%, 68.3333333333%)",
                "hsl(-79.4117647059, 100%, 68.3333333333%)",
                "hsl(220.5882352941, 100%, 73.3333333333%)",
                "hsl(70.5882352941, 100%, 68.3333333333%)",
                "hsl(100.5882352941, 100%, 68.3333333333%)",
                "hsl(130.5882352941, 100%, 68.3333333333%)",
                "hsl(160.5882352941, 100%, 68.3333333333%)",
                "hsl(190.5882352941, 100%, 68.3333333333%)",
                "hsl(250.5882352941, 100%, 75%)",
                "hsl(310.5882352941, 100%, 68.3333333333%)",
                "hsl(340.5882352941, 100%, 68.3333333333%)",
                "hsl(10.5882352941, 100%, 68.3333333333%)",
            ],
            peer: [
                "hsl(40.5882352941, 100%, 58.3333333333%)",
                "hsl(-79.4117647059, 100%, 58.3333333333%)",
                "hsl(220.5882352941, 100%, 63.3333333333%)",
                "hsl(70.5882352941, 100%, 58.3333333333%)",
                "hsl(100.5882352941, 100%, 58.3333333333%)",
                "hsl(130.5882352941, 100%, 58.3333333333%)",
                "hsl(160.5882352941, 100%, 58.3333333333%)",
                "hsl(190.5882352941, 100%, 58.3333333333%)",
                "hsl(250.5882352941, 100%, 65%)",
                "hsl(310.5882352941, 100%, 58.3333333333%)",
                "hsl(340.5882352941, 100%, 58.3333333333%)",
                "hsl(10.5882352941, 100%, 58.3333333333%)",
            ],
            label: ["#333"; 12],
        },
        Theme::Dark => Scales {
            fill: [
                "#1f2020", "#0b0000", "#4d1037", "#3f5258", "#4f2f1b", "#6e0a0a", "#3b0048",
                "#995a01", "#154706", "#161722", "#00296f", "#01629c",
            ],
            peer: [
                "hsl(180, 1.5873015873%, 22.3529411765%)",
                "hsl(0, 100%, 12.1568627451%)",
                "hsl(321.6393442623, 65.5913978495%, 28.2352941176%)",
                "hsl(194.4, 16.5562913907%, 39.6078431373%)",
                "hsl(23.0769230769, 49.0566037736%, 30.7843137255%)",
                "hsl(0, 83.3333333333%, 33.5294117647%)",
                "hsl(289.1666666667, 100%, 24.1176470588%)",
                "hsl(35.1315789474, 98.7012987013%, 40.1960784314%)",
                "hsl(106.1538461538, 84.4155844156%, 25.0980392157%)",
                "hsl(235, 21.4285714286%, 20.9803921569%)",
                "hsl(217.8378378378, 100%, 31.7647058824%)",
                "hsl(202.4516129032, 98.7261146497%, 40.7843137255%)",
            ],
            label: ["lightgrey"; 12],
        },
        Theme::Forest => Scales {
            fill: [
                "hsl(78.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(98.961038961, 100%, 74.9019607843%)",
                "hsl(78.1578947368, 58.4615384615%, 74.5098039216%)",
                "hsl(108.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(138.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(168.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(198.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(228.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(288.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(348.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(18.1578947368, 58.4615384615%, 64.5098039216%)",
                "hsl(48.1578947368, 58.4615384615%, 64.5098039216%)",
            ],
            peer: [
                "hsl(78.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(98.961038961, 100%, 39.9019607843%)",
                "hsl(78.1578947368, 58.4615384615%, 44.5098039216%)",
                "hsl(108.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(138.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(168.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(198.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(228.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(288.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(348.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(18.1578947368, 58.4615384615%, 39.5098039216%)",
                "hsl(48.1578947368, 58.4615384615%, 39.5098039216%)",
            ],
            label: ["black"; 12],
        },
        Theme::Neutral => Scales {
            fill: [
                "#555", "#F4F4F4", "#555", "#BBB", "#777", "#999", "#DDD", "#FFF", "#DDD", "#BBB",
                "#999", "#777",
            ],
            peer: [
                "hsl(0, 0%, 23.3333333333%)",
                "hsl(0, 0%, 85.6862745098%)",
                "hsl(0, 0%, 23.3333333333%)",
                "hsl(0, 0%, 63.3333333333%)",
                "hsl(0, 0%, 36.6666666667%)",
                "hsl(0, 0%, 50%)",
                "hsl(0, 0%, 76.6666666667%)",
                "hsl(0, 0%, 90%)",
                "hsl(0, 0%, 76.6666666667%)",
                "hsl(0, 0%, 63.3333333333%)",
                "hsl(0, 0%, 50%)",
                "hsl(0, 0%, 36.6666666667%)",
            ],
            label: [
                "#F4F4F4", "#333", "#F4F4F4", "#333", "#333", "#333", "#333", "#333", "#333",
                "#333", "#333", "#333",
            ],
        },
    }
}

/// d3's `scaleOrdinal` with an implicit domain: each new key takes the next
/// colour, wrapping around the range.
struct Ordinal {
    range: Vec<&'static str>,
    domain: Vec<String>,
}

impl Ordinal {
    fn new(range: Vec<&'static str>) -> Ordinal {
        Ordinal {
            range,
            domain: Vec::new(),
        }
    }

    fn get(&mut self, key: &str) -> String {
        let i = match self.domain.iter().position(|k| k == key) {
            Some(i) => i,
            None => {
                self.domain.push(key.to_string());
                self.domain.len() - 1
            }
        };
        self.range[i % self.range.len()].to_string()
    }
}

// ---------------------------------------------------------------------------
// Inline styles
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct Decl {
    prop: String,
    value: String,
    important: bool,
}

/// An element's `style` attribute as Chromium holds it: the text as written
/// until a script changes a declaration, then the declaration block written
/// back out (`prop: value;`, colours as `rgb()`).
#[derive(Debug, Clone)]
struct InlineStyle {
    text: String,
    decls: Vec<Decl>,
    dirty: bool,
}

fn parse_decls(text: &str) -> Vec<Decl> {
    // Declarations end at a `;` outside parentheses.
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ';' if depth <= 0 => {
                parts.push(&text[start..i]);
                start = i + 1;
                depth = 0;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    let mut all = Vec::new();
    for part in parts {
        let Some((prop, value)) = part.split_once(':') else {
            continue;
        };
        let prop = prop.trim().to_ascii_lowercase();
        let mut value = value.trim();
        let mut important = false;
        if let Some(i) = value.rfind('!') {
            if value[i + 1..].trim().eq_ignore_ascii_case("important") {
                important = true;
                value = value[..i].trim_end();
            }
        }
        let valid_prop = !prop.is_empty()
            && prop
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '-' || c.is_ascii_digit());
        let balanced = value.matches('(').count() == value.matches(')').count();
        if !valid_prop || value.is_empty() || value.contains('!') || !balanced {
            continue;
        }
        all.push(Decl {
            prop,
            value: value.to_string(),
            important,
        });
    }
    // Chromium keeps one declaration per property (the last, an important
    // one over any other) and lists the normal ones before the important
    // ones, each in source order.
    let mut out = Vec::new();
    for important in [false, true] {
        for (i, d) in all.iter().enumerate() {
            if d.important != important {
                continue;
            }
            let later = all[i + 1..]
                .iter()
                .any(|e| e.prop == d.prop && (e.important || !d.important));
            let beaten = !d.important && all.iter().any(|e| e.prop == d.prop && e.important);
            if !later && !beaten {
                out.push(d.clone());
            }
        }
    }
    out
}

impl InlineStyle {
    fn new(text: String) -> InlineStyle {
        InlineStyle {
            decls: parse_decls(&text),
            text,
            dirty: false,
        }
    }

    /// `style.getPropertyValue(prop)`.
    fn get(&self, prop: &str) -> Option<&str> {
        self.decls
            .iter()
            .find(|d| d.prop == prop)
            .map(|d| d.value.as_str())
    }

    /// d3's `selection.style(prop, value)`: `setProperty` with no priority,
    /// or `removeProperty` for `None`. Setting what is already there changes
    /// nothing, and leaves the attribute as written.
    fn set(&mut self, prop: &str, value: Option<&str>) {
        match value {
            Some(v) => {
                let d = Decl {
                    prop: prop.to_string(),
                    value: v.to_string(),
                    important: false,
                };
                match self.decls.iter_mut().find(|d| d.prop == prop) {
                    Some(old) if *old == d => {}
                    Some(old) => {
                        *old = d;
                        self.dirty = true;
                    }
                    None => {
                        self.decls.push(d);
                        self.dirty = true;
                    }
                }
            }
            None => {
                if let Some(i) = self.decls.iter().position(|d| d.prop == prop) {
                    self.decls.remove(i);
                    self.dirty = true;
                }
            }
        }
    }

    fn is_hidden(&self) -> bool {
        self.get("display") == Some("none")
    }

    fn is_bold(&self, default: bool) -> bool {
        match self.get("font-weight") {
            Some(w) => matches!(w, "bold" | "bolder" | "600" | "700" | "800" | "900"),
            None => default,
        }
    }

    /// The attribute as serialized.
    fn attr(&self) -> String {
        if !self.dirty {
            return self.text.clone();
        }
        self.decls
            .iter()
            .map(|d| {
                let v = css_value(&d.prop, &d.value, ", ");
                let imp = if d.important { " !important" } else { "" };
                format!("{}: {v}{imp};", d.prop)
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// A declaration's value as Chromium serializes it: colours as `rgb()`,
/// a dash array's lengths separated by commas (`list_sep`).
fn css_value(prop: &str, value: &str, list_sep: &str) -> String {
    if is_color_prop(prop) {
        return css_color(value);
    }
    if prop == "stroke-dasharray" {
        let parts: Vec<&str> = value
            .split([',', ' ', '\t'])
            .filter(|p| !p.is_empty())
            .collect();
        return parts.join(list_sep);
    }
    value.to_string()
}

fn is_color_prop(prop: &str) -> bool {
    matches!(
        prop,
        "fill" | "stroke" | "color" | "background-color" | "stop-color" | "flood-color"
    )
}

/// A colour as Chromium serializes it: `#hex`, `rgb()` and `hsl()` become
/// `rgb(r, g, b)` (`rgba` with an alpha), keywords are lowercased.
pub(crate) fn css_color(v: &str) -> String {
    let rgba = |r: f64, g: f64, b: f64, a: f64| {
        let c = |x: f64| x.round().clamp(0.0, 255.0) as u8;
        if a >= 1.0 {
            format!("rgb({}, {}, {})", c(r), c(g), c(b))
        } else {
            // Chromium prints the alpha with two decimals when that reads
            // back as the same byte, else three.
            let byte = (a * 255.0).round();
            let two = (a * 100.0).round() / 100.0;
            let alpha = if (two * 255.0).round() == byte {
                two
            } else {
                (a * 1000.0).round() / 1000.0
            };
            format!(
                "rgba({}, {}, {}, {})",
                c(r),
                c(g),
                c(b),
                crate::layout::xychart::js_num(alpha)
            )
        }
    };
    let t = v.trim();
    if let Some(hex) = t.strip_prefix('#') {
        let digits: Vec<u32> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
        if digits.len() != hex.len() {
            return t.to_string();
        }
        let ch = |i: usize, n: usize| {
            if n == 1 {
                (digits[i] * 17) as f64
            } else {
                (digits[i] * 16 + digits[i + 1]) as f64
            }
        };
        return match digits.len() {
            3 => rgba(ch(0, 1), ch(1, 1), ch(2, 1), 1.0),
            4 => rgba(ch(0, 1), ch(1, 1), ch(2, 1), ch(3, 1) / 255.0),
            6 => rgba(ch(0, 2), ch(2, 2), ch(4, 2), 1.0),
            8 => rgba(ch(0, 2), ch(2, 2), ch(4, 2), ch(6, 2) / 255.0),
            _ => t.to_string(),
        };
    }
    let lower = t.to_ascii_lowercase();
    let args = |name: &str| -> Option<Vec<String>> {
        let inner = lower
            .strip_prefix(name)
            .map(str::trim_start)
            .and_then(|r| r.strip_prefix('('))
            .and_then(|r| r.strip_suffix(')'))?;
        Some(
            inner
                .split([',', '/', ' '])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
        )
    };
    let num = |s: &str| -> Option<f64> {
        match s.strip_suffix('%') {
            Some(p) => p.parse::<f64>().ok().map(|p| p / 100.0),
            None => s.parse().ok(),
        }
    };
    for name in ["rgba", "rgb"] {
        if let Some(a) = args(name) {
            if a.len() == 3 || a.len() == 4 {
                let ch = |s: &str| {
                    if s.ends_with('%') {
                        num(s).map(|p| p * 255.0)
                    } else {
                        num(s)
                    }
                };
                if let (Some(r), Some(g), Some(b)) = (ch(&a[0]), ch(&a[1]), ch(&a[2])) {
                    let alpha = a.get(3).and_then(|s| num(s)).unwrap_or(1.0);
                    return rgba(r, g, b, alpha.clamp(0.0, 1.0));
                }
            }
            return t.to_string();
        }
    }
    for name in ["hsla", "hsl"] {
        if let Some(a) = args(name) {
            if a.len() == 3 || a.len() == 4 {
                let h = a[0].trim_end_matches("deg").parse::<f64>().ok();
                let (s, l) = (num(&a[1]), num(&a[2]));
                if let (Some(h), Some(s), Some(l)) = (h, s, l) {
                    let (r, g, b) = hsl_to_rgb(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
                    let alpha = a.get(3).and_then(|s| num(s)).unwrap_or(1.0);
                    return rgba(r, g, b, alpha.clamp(0.0, 1.0));
                }
            }
            return t.to_string();
        }
    }
    lower
}

/// An `hsl()` colour's channels on the 0–255 scale, as Chromium computes
/// them: CSS Color 4's `hslToRgb`, with the hue and the channels kept in
/// single precision. That decides the way a channel that lands on a half
/// rounds, nearly always as Chromium has it.
fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let h = f64::from(h.rem_euclid(360.0) as f32);
    let f = |n: f64| {
        let k = (n + h / 30.0) % 12.0;
        let a = s * l.min(1.0 - l);
        let v = l - a * (-1.0_f64).max((k - 3.0).min(9.0 - k).min(1.0));
        f64::from(v as f32 * 255.0)
    };
    (f(0.0), f(8.0), f(4.0))
}

/// JavaScript's `parseInt(s, 10)` / `parseFloat(s)` of a CSS value.
pub(super) fn js_parse(s: Option<&str>, float: bool) -> f64 {
    let s = s.unwrap_or("").trim_start();
    let b = s.as_bytes();
    let mut i = usize::from(b.first().is_some_and(|&c| c == b'-' || c == b'+'));
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut end = i;
    if float && i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 || i > start {
            end = j;
        }
    }
    if end == start || &s[start..end] == "." {
        return f64::NAN;
    }
    s[..end].parse().unwrap_or(f64::NAN)
}

/// `styles2String({ cssCompiledStyles })`: the class's declarations split
/// into label (text) and node (shape) declarations, each `!important`.
struct ClassStyles {
    label: String,
    node: String,
    border: Vec<String>,
}

fn class_styles(css: Option<&[String]>) -> ClassStyles {
    // `styles2Map`: `key:value` split at the first two colons only; a later
    // key replaces the value but keeps the first one's place.
    let mut map: Vec<(String, Option<String>)> = Vec::new();
    for s in css.unwrap_or_default() {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or("").trim().to_string();
        let value = parts.next().map(|v| v.trim().to_string());
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = value,
            None => map.push((key, value)),
        }
    }
    let mut label = Vec::new();
    let mut node = Vec::new();
    let mut border = Vec::new();
    for (k, v) in &map {
        let joined = format!("{k}:{} !important", v.as_deref().unwrap_or(""));
        if is_label_style(k) {
            label.push(joined);
        } else {
            if k.contains("stroke") {
                border.push(joined.clone());
            }
            node.push(joined);
        }
    }
    ClassStyles {
        label: label.join(";"),
        node: node.join(";"),
        border,
    }
}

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

// ---------------------------------------------------------------------------
// Value format
// ---------------------------------------------------------------------------

/// The renderer's `valueFormat`, built from `config.treemap.valueFormat`.
enum ValueFormat {
    Plain(Format),
    /// `"$" + format(…)(value)`.
    Dollar(Option<Format>),
}

impl ValueFormat {
    fn new(spec: &str) -> ValueFormat {
        let spec = if spec.is_empty() { "," } else { spec };
        let comma = || Format::new(",").expect("`,` is a valid specifier");
        if spec == "$0,0" {
            ValueFormat::Dollar(Some(comma()))
        } else if spec.starts_with('$') && spec.contains(',') {
            // The precision is the first `.digits` anywhere in it.
            let precision = spec.find('.').and_then(|i| {
                let digits = spec[i + 1..]
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(spec.len() - i - 1);
                (digits > 0).then(|| &spec[i..i + 1 + digits])
            });
            let precision = precision.or_else(|| {
                // `/\.\d+/` takes the first `.` that has digits after it.
                spec.match_indices('.').find_map(|(i, _)| {
                    let n = spec[i + 1..]
                        .find(|c: char| !c.is_ascii_digit())
                        .unwrap_or(spec.len() - i - 1);
                    (n > 0).then(|| &spec[i..i + 1 + n])
                })
            });
            ValueFormat::Dollar(Format::new(&format!(",{}", precision.unwrap_or(""))))
        } else if let Some(rest) = spec.strip_prefix('$') {
            ValueFormat::Dollar(Format::new(rest))
        } else {
            ValueFormat::Plain(Format::new(spec).unwrap_or_else(comma))
        }
    }

    /// Format a value; an invalid `$…` specifier throws in mermaid, which
    /// fails the render, and so does a field too wide to pad to (see
    /// [`crate::numfmt::MAX_WIDTH`]).
    fn format(&self, v: f64) -> Result<String> {
        let formatted = match self {
            ValueFormat::Plain(f) => f.format(v),
            ValueFormat::Dollar(Some(f)) => f.format(v).map(|s| format!("${s}")),
            ValueFormat::Dollar(None) => None,
        };
        formatted.ok_or_else(|| Error::Parse("treemap: invalid valueFormat specifier".into()))
    }
}

// ---------------------------------------------------------------------------
// d3-hierarchy
// ---------------------------------------------------------------------------

struct HNode<'a> {
    data: &'a TreemapNode,
    /// The unnamed root has no data node of its own.
    is_root: bool,
    depth: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    value: f64,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// `Math.max`, which is `NaN` when either side is.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// JavaScript truthiness of a number.
fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

/// `treemapDice` (`horizontal`) or `treemapSlice` over `nodes`, whose values
/// sum to `value`.
fn dice_or_slice(
    h: &mut [HNode],
    nodes: &[usize],
    value: f64,
    (mut x0, mut y0, x1, y1): (f64, f64, f64, f64),
    horizontal: bool,
) {
    let span = if horizontal { x1 - x0 } else { y1 - y0 };
    let k = if truthy(value) { span / value } else { value };
    for &n in nodes {
        let node = &mut h[n];
        if horizontal {
            node.y0 = y0;
            node.y1 = y1;
            node.x0 = x0;
            x0 += node.value * k;
            node.x1 = x0;
        } else {
            node.x0 = x0;
            node.x1 = x1;
            node.y0 = y0;
            y0 += node.value * k;
            node.y1 = y0;
        }
    }
}

/// d3's `squarifyRatio` with the golden ratio.
fn squarify(h: &mut [HNode], parent: usize, mut x0: f64, mut y0: f64, x1: f64, y1: f64) {
    let ratio = (1.0 + 5f64.sqrt()) / 2.0;
    let nodes = h[parent].children.clone();
    let n = nodes.len();
    let mut value = h[parent].value;
    let (mut i0, mut i1) = (0, 0);
    while i0 < n {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let mut sum_value;
        loop {
            sum_value = h[nodes[i1]].value;
            i1 += 1;
            if truthy(sum_value) || i1 >= n {
                break;
            }
        }
        let (mut min_value, mut max_value) = (sum_value, sum_value);
        let alpha = js_max(dy / dx, dx / dy) / (value * ratio);
        let mut beta = sum_value * sum_value * alpha;
        let mut min_ratio = js_max(max_value / beta, beta / min_value);
        while i1 < n {
            let node_value = h[nodes[i1]].value;
            sum_value += node_value;
            if node_value < min_value {
                min_value = node_value;
            }
            if node_value > max_value {
                max_value = node_value;
            }
            beta = sum_value * sum_value * alpha;
            let new_ratio = js_max(max_value / beta, beta / min_value);
            if new_ratio > min_ratio {
                sum_value -= node_value;
                break;
            }
            min_ratio = new_ratio;
            i1 += 1;
        }
        let row = &nodes[i0..i1];
        // The row takes its share of the remaining rectangle: a band across
        // the top when that is taller than wide (`dice`), else down the left
        // (`slice`).
        if dx < dy {
            let top = y0;
            let bottom = if truthy(value) {
                y0 += dy * sum_value / value;
                y0
            } else {
                y1
            };
            dice_or_slice(h, row, sum_value, (x0, top, x1, bottom), true);
        } else {
            let left = x0;
            let right = if truthy(value) {
                x0 += dx * sum_value / value;
                x0
            } else {
                x1
            };
            dice_or_slice(h, row, sum_value, (left, y0, right, y1), false);
        }
        value -= sum_value;
        i0 = i1;
    }
}

/// Build the hierarchy under an unnamed root, sum and sort it, and lay it
/// out with d3's `treemap()` as the renderer configures it.
fn hierarchy<'a>(root: &'a TreemapNode, width: f64, height: f64, inner: f64) -> Vec<HNode<'a>> {
    let mut h: Vec<HNode<'a>> = Vec::new();
    fn add<'a>(
        h: &mut Vec<HNode<'a>>,
        data: &'a TreemapNode,
        parent: Option<usize>,
        depth: usize,
    ) -> usize {
        let i = h.len();
        h.push(HNode {
            data,
            is_root: parent.is_none(),
            depth,
            parent,
            children: Vec::new(),
            value: 0.0,
            x0: 0.0,
            y0: 0.0,
            x1: 0.0,
            y1: 0.0,
        });
        let kids: Vec<usize> = data
            .children
            .iter()
            .flatten()
            .map(|c| add(h, c, Some(i), depth + 1))
            .collect();
        // `sum`: the node's own value, then its children's, last first.
        let own = data.value.unwrap_or(0.0);
        let mut sum = if own.is_nan() { 0.0 } else { own };
        for &k in kids.iter().rev() {
            sum += h[k].value;
        }
        h[i].value = sum;
        h[i].children = kids;
        i
    }
    add(&mut h, root, None, 0);
    // `sort((a, b) => b.value - a.value)`, stable.
    for i in 0..h.len() {
        let mut kids = std::mem::take(&mut h[i].children);
        kids.sort_by(|&a, &b| {
            (h[b].value - h[a].value)
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        h[i].children = kids;
    }

    // `treemap()`: positionNode in pre-order, then round every node.
    h[0].x1 = width;
    h[0].y1 = height;
    let mut padding_stack = vec![0.0];
    let mut stack = vec![0];
    while let Some(i) = stack.pop() {
        let p = padding_stack[h[i].depth];
        let (mut x0, mut y0, mut x1, mut y1) = (h[i].x0 + p, h[i].y0 + p, h[i].x1 - p, h[i].y1 - p);
        if x1 < x0 {
            x0 = (x0 + x1) / 2.0;
            x1 = x0;
        }
        if y1 < y0 {
            y0 = (y0 + y1) / 2.0;
            y1 = y0;
        }
        (h[i].x0, h[i].y0, h[i].x1, h[i].y1) = (x0, y0, x1, y1);
        if !h[i].children.is_empty() {
            let p = inner / 2.0;
            let d = h[i].depth + 1;
            if padding_stack.len() <= d {
                padding_stack.resize(d + 1, 0.0);
            }
            padding_stack[d] = p;
            x0 += SECTION_INNER_PADDING - p;
            y0 += SECTION_HEADER_HEIGHT + SECTION_INNER_PADDING - p;
            x1 -= SECTION_INNER_PADDING - p;
            y1 -= SECTION_INNER_PADDING - p;
            if x1 < x0 {
                x0 = (x0 + x1) / 2.0;
                x1 = x0;
            }
            if y1 < y0 {
                y0 = (y0 + y1) / 2.0;
                y1 = y0;
            }
            squarify(&mut h, i, x0, y0, x1, y1);
            for &k in h[i].children.iter().rev() {
                stack.push(k);
            }
        }
    }
    for n in &mut h {
        n.x0 = js_round(n.x0);
        n.y0 = js_round(n.y0);
        n.x1 = js_round(n.x1);
        n.y1 = js_round(n.y1);
    }
    h
}

/// Pre-order (`eachBefore`) and breadth-first (`descendants`) orders.
fn pre_order(h: &[HNode]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut stack = vec![0];
    while let Some(i) = stack.pop() {
        out.push(i);
        stack.extend(h[i].children.iter().rev());
    }
    out
}

fn breadth_first(h: &[HNode]) -> Vec<usize> {
    let mut out = vec![0];
    let mut at = 0;
    while at < out.len() {
        let kids = h[out[at]].children.clone();
        out.extend(kids);
        at += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// A running `getBBox` union, in single precision as Chromium keeps it.
#[derive(Default)]
struct BBox(Option<(f64, f64, f64, f64)>);

impl BBox {
    fn add(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let f = |v: f64| v as f32 as f64;
        let (x0, y0, x1, y1) = (f(x0), f(y0), f(x1), f(y1));
        self.0 = Some(match self.0 {
            None => (x0, y0, x1, y1),
            Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
        });
    }
}

fn px(size: f64) -> String {
    format!("{}px", crate::layout::xychart::js_num(size))
}

/// Lay out a treemap.
pub fn layout(t: &Treemap) -> Result<LaidOutTreemap> {
    let c = &t.config;
    let title_height = if t.title.is_some() { 30.0 } else { 0.0 };
    let dim = |v: Option<f64>, default: f64| match v {
        Some(v) if truthy(v) => v * SECTION_INNER_PADDING,
        _ => default,
    };
    let width = dim(c.node_width, 960.0);
    let height = dim(c.node_height, 500.0);
    let format = ValueFormat::new(&c.value_format);
    let fmt = |v: f64| -> Result<String> {
        if truthy(v) {
            format.format(v)
        } else {
            Ok(String::new())
        }
    };

    // mermaid measures the labels while the SVG is drawn into the CLI's
    // 800px-wide page (784px inside the body's margins) at the viewBox's
    // size: `width="100%"` with `max-width`, and a height that follows the
    // aspect ratio, truncated to Blink's 1/64px layout units. The text is
    // shaped at that on-screen scale.
    let (svg_w, svg_h) = (width, height + title_height);
    let shown_w = if c.use_max_width {
        svg_w.min(784.0)
    } else {
        svg_w
    };
    let shown_h = (shown_w * svg_h / svg_w * 64.0).floor() / 64.0;
    let scale = (shown_w / svg_w).min(shown_h / svg_h) as f32;
    let measure = |t: &str, size: f64, bold: bool| text::computed_text_length(t, size, bold, scale);

    let sc = scales(t.theme);
    let mut fill_scale = Ordinal::new(std::iter::once("transparent").chain(sc.fill).collect());
    let mut peer_scale = Ordinal::new(std::iter::once("transparent").chain(sc.peer).collect());
    let mut label_scale = Ordinal::new(sc.label.to_vec());

    let root = TreemapNode {
        name: String::new(),
        children: Some(t.nodes.clone()),
        ..TreemapNode::default()
    };
    let h = hierarchy(&root, width, height, c.padding);
    // What `getBBox` unions, in the container's coordinates: the visible
    // shapes that have an area, and the section texts, which can poke out of
    // a narrow section. (A leaf's texts are shown only where they fit.)
    let mut boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut text_boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    fn add_rect(boxes: &mut Vec<(f64, f64, f64, f64)>, x0: f64, y0: f64, x1: f64, y1: f64) {
        if x1 - x0 > 0.0 && y1 - y0 > 0.0 {
            boxes.push((x0, y0, x1, y1));
        }
    }

    // Sections: the nodes with children, breadth first.
    let branch: Vec<usize> = breadth_first(&h)
        .into_iter()
        .filter(|&i| !h[i].children.is_empty())
        .collect();
    let mut sections: Vec<Section> = branch
        .iter()
        .map(|&i| {
            let n = &h[i];
            let styles = class_styles(n.data.css_compiled_styles.as_deref());
            Section {
                x: n.x0,
                y: n.y0,
                width: n.x1 - n.x0,
                height: n.y1 - n.y0,
                is_root: n.is_root,
                fill: fill_scale.get(&n.data.name),
                stroke: String::new(),
                rect_style: if n.is_root {
                    "display: none;".into()
                } else {
                    format!("{};{}", styles.node, styles.border.join(";"))
                },
                label: String::new(),
                label_style: String::new(),
                value: String::new(),
                value_style: String::new(),
            }
        })
        .collect();
    for (s, &i) in sections.iter_mut().zip(&branch) {
        s.stroke = peer_scale.get(&h[i].data.name);
    }
    // The labels' styles take their colours before the labels are fitted.
    let mut label_styles = Vec::new();
    for (s, &i) in sections.iter_mut().zip(&branch) {
        let n = &h[i];
        if n.is_root {
            s.label_style = "display: none;".into();
            label_styles.push(String::new());
            continue;
        }
        let ls = class_styles(n.data.css_compiled_styles.as_deref())
            .label
            .replacen("color:", "fill:", 1);
        let colour = label_scale.get(&n.data.name);
        s.label_style = format!(
            "dominant-baseline: middle; font-size: 12px; fill:{colour}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;{ls}"
        );
        label_styles.push(ls);
    }
    for (s, &i) in sections.iter_mut().zip(&branch) {
        let n = &h[i];
        // The section's label, cut short to leave room for its value.
        if !n.is_root {
            let style = InlineStyle::new(s.label_style.clone());
            let size = js_parse(style.get("font-size"), true);
            let bold = style.is_bold(true);
            let measure = |t: &str| measure(t, size, bold);
            let total = s.width;
            let space = if c.show_values && truthy(n.value) {
                (total - 10.0) - 30.0 - 10.0 - 6.0
            } else {
                total - 6.0 - 6.0
            };
            let available = js_max(15.0, space);
            let name: Vec<char> = n.data.name.chars().collect();
            let mut label = n.data.name.clone();
            if measure(&label) > available {
                let mut len = name.len();
                loop {
                    len -= 1;
                    if len == 0 {
                        label = if measure("...") > available {
                            String::new()
                        } else {
                            "...".into()
                        };
                        break;
                    }
                    label = format!("{}...", name[..len].iter().collect::<String>());
                    if measure(&label) <= available {
                        break;
                    }
                }
            }
            s.label = label;
            if !s.label.is_empty() {
                let (l, r, above, below) = text::svg_middle_text_box(&s.label, size, bold, scale);
                let (x, y) = (n.x0 + 6.0, n.y0 + SECTION_HEADER_HEIGHT / 2.0);
                text_boxes.push((x + l, y - above, x + r, y + below));
            }
        }
        if c.show_values {
            s.value = fmt(n.value)?;
            s.value_style = if n.is_root {
                "display: none;".into()
            } else {
                let colour = label_scale.get(&n.data.name);
                let ls = class_styles(n.data.css_compiled_styles.as_deref())
                    .label
                    .replacen("color:", "fill:", 1);
                format!(
                    "text-anchor: end; dominant-baseline: middle; font-size: 10px; fill:{colour}; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;{ls}"
                )
            };
        }
    }
    for (s, &i) in sections.iter().zip(&branch) {
        if s.is_root {
            continue;
        }
        let n = &h[i];
        add_rect(&mut boxes, n.x0, n.y0, n.x1, n.y0 + SECTION_HEADER_HEIGHT);
        add_rect(&mut boxes, n.x0, n.y0, n.x1, n.y1);
        if c.show_values && !s.value.is_empty() {
            // Anchored at its end, 10px inside the section's right side.
            let st = InlineStyle::new(s.value_style.clone());
            let size = js_parse(st.get("font-size"), true);
            let bold = st.is_bold(false);
            let advance = measure(&s.value, size, bold);
            let (l, r, above, below) = text::svg_middle_text_box(&s.value, size, bold, scale);
            let (x, y) = (
                n.x0 + s.width - 10.0 - advance,
                n.y0 + SECTION_HEADER_HEIGHT / 2.0,
            );
            text_boxes.push((x + l, y - above, x + r, y + below));
        }
    }
    boxes.append(&mut text_boxes);

    // Leaves, depth first.
    let leaf_ids: Vec<usize> = pre_order(&h)
        .into_iter()
        .filter(|&i| h[i].children.is_empty())
        .collect();
    let mut leaves: Vec<Leaf> = leaf_ids
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let n = &h[i];
            let parent_name = n.parent.map_or(&n.data.name, |p| &h[p].data.name);
            let class = format!(
                "treemapNode treemapLeafGroup leaf{k}{}x",
                n.data
                    .class_selector
                    .as_ref()
                    .map(|s| format!(" {s}"))
                    .unwrap_or_default()
            );
            Leaf {
                x: n.x0,
                y: n.y0,
                width: n.x1 - n.x0,
                height: n.y1 - n.y0,
                class,
                fill: fill_scale.get(parent_name),
                rect_style: class_styles(n.data.css_compiled_styles.as_deref()).node,
                label: n.data.name.clone(),
                label_style: String::new(),
                value: String::new(),
                value_y: (n.y1 - n.y0) / 2.0,
                value_style: String::new(),
            }
        })
        .collect();
    let leaf_label_extras: Vec<String> = leaf_ids
        .iter()
        .map(|&i| {
            class_styles(h[i].data.css_compiled_styles.as_deref())
                .label
                .replacen("color:", "fill:", 1)
        })
        .collect();
    for (l, ls) in leaves.iter_mut().zip(&leaf_label_extras) {
        let colour = label_scale.get(&l.label);
        l.label_style = format!(
            "text-anchor: middle; dominant-baseline: middle; font-size: 38px;fill:{colour};{ls}"
        );
    }
    let mut label_states = Vec::new();
    for l in leaves.iter_mut() {
        add_rect(&mut boxes, l.x, l.y, l.x + l.width, l.y + l.height);
        let mut st = InlineStyle::new(l.label_style.clone());
        fit_leaf_label(&mut st, &l.label, l.width, l.height, &measure);
        l.label_style = st.attr();
        label_states.push(st);
    }
    if c.show_values {
        for (((l, ls), st), &i) in leaves
            .iter_mut()
            .zip(&leaf_label_extras)
            .zip(&label_states)
            .zip(&leaf_ids)
        {
            l.value = fmt(h[i].value)?;
            let colour = label_scale.get(&l.label);
            let mut vs = InlineStyle::new(format!(
                "text-anchor: middle; dominant-baseline: hanging; font-size: 28px;fill:{colour};{ls}"
            ));
            if st.is_hidden() {
                vs.set("display", Some("none"));
            } else {
                let label_size = js_parse(st.get("font-size"), true);
                let size = 6f64.max(28f64.min(js_round(label_size * 0.6)));
                vs.set("font-size", Some(&px(size)));
                let top = l.height / 2.0 + label_size / 2.0 + 2.0;
                l.value_y = top;
                let w = measure(&l.value, size, vs.is_bold(false));
                if w > l.width - 8.0 || top + size > l.height - 4.0 || size < 6.0 {
                    vs.set("display", Some("none"));
                } else {
                    vs.set("display", None);
                }
            }
            l.value_style = vs.attr();
        }
    }

    let title_x = width / 2.0;
    let mut bbox = BBox::default();
    if let Some(title) = &t.title {
        let advance = measure(title, TITLE_FONT_SIZE, false);
        let (l, r, above, below) = text::svg_middle_text_box(title, TITLE_FONT_SIZE, false, scale);
        let (x, y) = (title_x - advance / 2.0, title_height / 2.0);
        bbox.add(x + l, y - above, x + r, y + below);
    }
    for (x0, y0, x1, y1) in boxes {
        bbox.add(x0, y0 + title_height, x1, y1 + title_height);
    }
    let pad = c.diagram_padding;
    let (x0, y0, x1, y1) = bbox.0.unwrap_or((0.0, 0.0, 0.0, 0.0));
    let w = (x1 as f32 - x0 as f32) as f64;
    let hgt = (y1 as f32 - y0 as f32) as f64;
    Ok(LaidOutTreemap {
        theme: t.theme,
        title: t.title.clone(),
        acc_title: t.acc_title.clone(),
        acc_descr: t.acc_descr.clone(),
        title_x,
        title_height,
        show_values: c.show_values,
        use_max_width: c.use_max_width,
        view_box: (x0 - pad, y0 - pad, w + pad * 2.0, hgt + pad * 2.0),
        sections,
        leaves,
        class_css: t
            .class_defs
            .iter()
            .map(|(id, styles)| (id.clone(), class_rule_body(styles)))
            .collect(),
    })
}

/// The declarations of a `classDef`'s rules (`.id rect { a !important; … }`)
/// as Chromium serializes them and stylis compacts them:
/// `fill:rgb(255, 0, 0)!important;`. Declarations that could break out of
/// the rule are left out.
fn class_rule_body(styles: &[String]) -> String {
    let safe: Vec<&str> = styles
        .iter()
        .map(String::as_str)
        .filter(|d| !d.contains(['<', '>', '{', '}', '\\']) && !d.contains("/*"))
        .collect();
    let text = safe
        .iter()
        .map(|d| format!("{d} !important"))
        .collect::<Vec<_>>()
        .join(";");
    parse_decls(&text)
        .iter()
        .map(|d| {
            // stylis drops the space Chromium puts after a list's commas.
            let v = css_value(&d.prop, &d.value, ",");
            format!("{}:{v}!important;", d.prop)
        })
        .collect()
}

/// The leaf label's `each()`: shrink the 38px label until it fits the leaf
/// (and leaves room for the value below it), or hide it.
fn fit_leaf_label(
    st: &mut InlineStyle,
    label: &str,
    width: f64,
    height: f64,
    measure: &dyn Fn(&str, f64, bool) -> f64,
) {
    let available_width = width - 8.0;
    let available_height = height - 8.0;
    if available_width < 10.0 || available_height < 10.0 {
        st.set("display", Some("none"));
        return;
    }
    let bold = st.is_bold(false);
    let measure = |size: f64| measure(label, size, bold);
    let mut size = js_parse(st.get("font-size"), false);
    let value_size = |s: f64| 6f64.max(28f64.min(js_round(s * 0.6)));
    while measure(size) > available_width && size > 8.0 {
        size -= 1.0;
        st.set("font-size", Some(&px(size)));
    }
    let mut prospective = value_size(size);
    let mut combined = size + 2.0 + prospective;
    while combined > available_height && size > 8.0 {
        size -= 1.0;
        prospective = value_size(size);
        if prospective < 6.0 && size == 8.0 {
            break;
        }
        st.set("font-size", Some(&px(size)));
        combined = size + 2.0 + prospective;
    }
    st.set("font-size", Some(&px(size)));
    if measure(size) > available_width || size < 8.0 || available_height < size {
        st.set("display", Some("none"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ties, as the oracle's Chromium rounds them.
    #[test]
    fn rounds_hsl_like_chromium() {
        for (hsl, rgb) in [
            (
                "hsl(-79.4117647059, 100%, 83.3333333333%)",
                "rgb(228, 170, 255)",
            ),
            (
                "hsl(-79.4117647059, 100%, 63.3333333333%)",
                "rgb(194, 68, 255)",
            ),
            (
                "hsl(-19.4117647059, 100%, 63.3333333333%)",
                "rgb(255, 68, 129)",
            ),
            ("hsl(228, 100%, 25%)", "rgb(0, 26, 128)"),
        ] {
            assert_eq!(css_color(hsl), rgb, "{hsl}");
        }
    }

    #[test]
    fn rewrites_a_changed_style_the_way_chromium_does() {
        let mut st = InlineStyle::new(
            "text-anchor: middle; dominant-baseline: hanging; font-size: 28px;fill:#ffffff;".into(),
        );
        st.set("font-size", Some("23px"));
        assert_eq!(
            st.attr(),
            "text-anchor: middle; dominant-baseline: hanging; font-size: 23px; fill: rgb(255, 255, 255);"
        );
        let mut st = InlineStyle::new(
            "text-anchor: middle; font-size: 28px;fill:black;fill:blue !important".into(),
        );
        assert_eq!(st.get("fill"), Some("blue"));
        st.set("font-size", Some("28px"));
        assert!(!st.dirty);
        st.set("display", Some("none"));
        assert_eq!(
            st.attr(),
            "text-anchor: middle; font-size: 28px; fill: blue !important; display: none;"
        );
    }

    #[test]
    fn splits_class_styles() {
        let s = class_styles(Some(&[
            "fill:red".into(),
            "color:blue".into(),
            "stroke:#FFD600".into(),
        ]));
        assert_eq!(s.node, "fill:red !important;stroke:#FFD600 !important");
        assert_eq!(s.label, "color:blue !important");
        assert_eq!(s.border, vec!["stroke:#FFD600 !important".to_string()]);
    }

    #[test]
    fn an_oversized_value_width_fails_the_render() {
        for spec in ["99999999999999999999", "020000000d", "$020000000d"] {
            let src = format!(
                "---\nconfig:\n  treemap:\n    valueFormat: \"{spec}\"\n---\ntreemap\n\"S\"\n    \"a\": 1\n"
            );
            assert!(crate::render_to_svg(&src).is_err(), "{spec}");
        }
        let ok = "---\nconfig:\n  treemap:\n    valueFormat: \"08d\"\n---\ntreemap\n\"a\": 1\n";
        assert!(crate::render_to_svg(ok).unwrap().contains(">00000001<"));
    }
}
