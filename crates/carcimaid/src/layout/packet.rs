//! Packet diagram layout: a port of mermaid 11.15's `packet/renderer.ts`.
//!
//! Every row is `bitsPerRow` bits of `bitWidth` pixels, so nothing depends
//! on the text: each block is a box as wide as its bits (less `paddingX`),
//! the rows are `rowHeight + paddingY` apart (`showBits` adds 10 to the
//! padding, for the bit numbers above the boxes), and the title sits in one
//! more row below them.

use super::xychart::js_num;
use crate::ir::PacketDiagram;
use crate::theme::ThemeVariables;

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
    pub theme_vars: ThemeVariables,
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
        theme_vars: ThemeVariables::new(&p.theming),
        title: p.title.clone(),
        acc_title: p.acc_title.clone(),
        acc_descr: p.acc_descr.clone(),
        use_max_width: p.use_max_width,
        width,
        height,
        rows,
        title_x: width / 2.0,
        title_y: height - total_row_height / 2.0,
    }
}
