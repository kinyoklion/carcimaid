//! Packet diagram layout: a port of mermaid 11.15's `packet/renderer.ts`.
//!
//! Every row is `bitsPerRow` bits of `bitWidth` pixels, so nothing depends
//! on the text: each block is a box as wide as its bits (less `paddingX`),
//! the rows are `rowHeight + paddingY` apart (`showBits` adds 10 to the
//! padding, for the bit numbers above the boxes), and the title sits in one
//! more row below them.

use super::xychart::js_num;
use crate::ir::{PacketDiagram, Theme};

/// A bit number above a block.
#[derive(Debug, Clone, PartialEq)]
pub struct PacketBitNumber {
    pub x: f64,
    pub y: f64,
    /// `start` or `end`.
    pub class: &'static str,
    /// `start`, `middle` or `end`.
    pub anchor: &'static str,
    pub text: String,
}

/// A drawn block: its box, its label at the box's centre and its bit
/// numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct PacketBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub label: String,
    pub bits: Vec<PacketBitNumber>,
}

/// A laid-out packet diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutPacket {
    pub theme: Theme,
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub use_max_width: bool,
    pub width: f64,
    pub height: f64,
    /// The blocks of each row.
    pub rows: Vec<Vec<PacketBox>>,
    /// The title's centre.
    pub title_x: f64,
    pub title_y: f64,
    /// The packet rules of the stylesheet.
    pub css: String,
}

/// Lay out a packet diagram.
pub fn layout(p: &PacketDiagram) -> LaidOutPacket {
    let padding_y = p.padding_y + if p.show_bits { 10.0 } else { 0.0 };
    let total_row_height = p.row_height + padding_y;
    let height = total_row_height * (p.words.len() as f64 + 1.0)
        - if p.title.is_empty() {
            p.row_height
        } else {
            0.0
        };
    let width = p.bit_width * p.bits_per_row + 2.0;

    let rows = p
        .words
        .iter()
        .enumerate()
        .map(|(row, word)| {
            let y = row as f64 * total_row_height + padding_y;
            word.iter()
                .map(|b| {
                    let x = b.start % p.bits_per_row * p.bit_width + 1.0;
                    let w = (b.end - b.start + 1.0) * p.bit_width - p.padding_x;
                    let mut bits = Vec::new();
                    if p.show_bits {
                        let single = b.end == b.start;
                        bits.push(PacketBitNumber {
                            x: x + if single { w / 2.0 } else { 0.0 },
                            y: y - 2.0,
                            class: "start",
                            anchor: if single { "middle" } else { "start" },
                            text: js_num(b.start),
                        });
                        if !single {
                            bits.push(PacketBitNumber {
                                x: x + w,
                                y: y - 2.0,
                                class: "end",
                                anchor: "end",
                                text: js_num(b.end),
                            });
                        }
                    }
                    PacketBox {
                        x,
                        y,
                        width: w,
                        height: p.row_height,
                        label: b.label.clone(),
                        bits,
                    }
                })
                .collect()
        })
        .collect();

    LaidOutPacket {
        theme: p.theme,
        title: p.title.clone(),
        acc_title: p.acc_title.clone(),
        acc_descr: p.acc_descr.clone(),
        use_max_width: p.use_max_width,
        width,
        height,
        rows,
        title_x: width / 2.0,
        title_y: height - total_row_height / 2.0,
        css: stylesheet(p),
    }
}

fn override_of<'a>(p: &'a PacketDiagram, key: &str) -> Option<&'a str> {
    p.theme_overrides
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// A configuration value as it lands in the stylesheet: numbers the way
/// JavaScript prints them, anything else verbatim.
fn css_value(v: &str) -> String {
    let t = v.trim();
    match t.parse::<f64>() {
        Ok(n) if !t.is_empty() && !t.starts_with(['+', 'i', 'I', 'n', 'N']) => js_num(n),
        _ => t.to_string(),
    }
}

/// The keys of `themeVariables.packet` that survive mermaid's
/// `sanitizeDirective`, which drops every key its default configuration
/// does not use somewhere (`blockFillColor`, `byteFontSize`, …).
const KEPT_KEYS: [&str; 4] = ["labelColor", "labelFontSize", "titleColor", "titleFontSize"];

/// The packet rules of mermaid's stylesheet (`packet/styles.ts`), with the
/// `packet` theme variables merged over its defaults.
fn stylesheet(p: &PacketDiagram) -> String {
    let user: Vec<(&str, String)> = p
        .theme_overrides
        .iter()
        .filter_map(|(k, v)| {
            let key = k.strip_prefix("packet.")?;
            KEPT_KEYS.contains(&key).then(|| (key, css_value(v)))
        })
        .collect();
    let has_user = p
        .theme_overrides
        .iter()
        .any(|(k, _)| k.starts_with("packet."));
    // The dark and forest themes set `packet` from their text and background
    // colours; a `packet` in the theme variables replaces it whole.
    let theme: Vec<(&str, String)> = match p.theme {
        Theme::Dark | Theme::Forest if !has_user => {
            let text = override_of(p, "primaryTextColor").map_or_else(
                || {
                    if p.theme == Theme::Dark {
                        "#e0dfdf"
                    } else {
                        "#321b67"
                    }
                    .to_string()
                },
                css_value,
            );
            let (bg_key, bg_default) = if p.theme == Theme::Dark {
                ("background", "#333")
            } else {
                ("mainBkg", "#cde498")
            };
            let fill = override_of(p, bg_key).map_or_else(|| bg_default.to_string(), css_value);
            [
                "startByteColor",
                "endByteColor",
                "labelColor",
                "titleColor",
                "blockStrokeColor",
            ]
            .into_iter()
            .map(|k| (k, text.clone()))
            .chain([("blockFillColor", fill)])
            .collect()
        }
        _ => user,
    };
    let get = |key: &str, default: &str| {
        theme
            .iter()
            .rev()
            .find(|(k, _)| *k == key)
            .map_or_else(|| default.to_string(), |(_, v)| v.clone())
    };
    let id = crate::render::ID;
    format!(
        concat!(
            "#{id} .packetByte{{font-size:{bfs};}}",
            "#{id} .packetByte.start{{fill:{sbc};}}",
            "#{id} .packetByte.end{{fill:{ebc};}}",
            "#{id} .packetLabel{{fill:{lc};font-size:{lfs};}}",
            "#{id} .packetTitle{{fill:{tc};font-size:{tfs};}}",
            "#{id} .packetBlock{{stroke:{bsc};stroke-width:{bsw};fill:{bfc};}}",
        ),
        id = id,
        bfs = get("byteFontSize", "10px"),
        sbc = get("startByteColor", "black"),
        ebc = get("endByteColor", "black"),
        lc = get("labelColor", "black"),
        lfs = get("labelFontSize", "12px"),
        tc = get("titleColor", "black"),
        tfs = get("titleFontSize", "14px"),
        bsc = get("blockStrokeColor", "black"),
        bsw = get("blockStrokeWidth", "1"),
        bfc = get("blockFillColor", "#efefef"),
    )
}
