//! Kanban layout: a port of mermaid 11.15's `kanbanRenderer.ts` with the
//! two shapes it draws, `kanbanSection` (a cluster) and `kanbanItem`.
//!
//! The sections stand side by side, `sectionWidth` wide with a 5px gap, the
//! first centred on `x = sectionWidth`. Each section's items are stacked
//! from just under the tallest section title, 5px apart, and the section's
//! box then grows to hold them. Labels are measured as `createText` lays
//! them out (`htmlLabels: false`, markdown), and every box the renderer
//! reads back with `getBBox` is kept in single precision, as Chromium does.

use crate::ir::{Kanban, KanbanNode};
use crate::layout::er::{self, Label};
use crate::text::Font;
use crate::theme::ThemeVariables;

/// `getBBox` values are single precision.
fn f32r(v: f64) -> f64 {
    v as f32 as f64
}

/// A number written into an attribute, as Blink reads it back: the
/// nearest float.
fn attr(v: f64) -> f64 {
    f32r(v)
}

/// An attribute box (`x, y, width, height`) as Blink reads it back.
fn attr_rect(r: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    (attr(r.0), attr(r.1), attr(r.2), attr(r.3))
}

/// The renderer's `padding`.
const PADDING: f64 = 10.0;

/// A measured `createText` label.
#[derive(Debug, Clone, PartialEq)]
pub struct KanbanLabel {
    pub label: Label,
    /// Its `getBBox` (`x, y, width, height` in the label's frame): the text,
    /// or its background when it has one.
    pub bbox: (f64, f64, f64, f64),
    /// Whether the text has a background rect (an item with an icon).
    pub background: bool,
    /// The label group's translation.
    pub at: (f64, f64),
}

impl KanbanLabel {
    fn is_empty(&self) -> bool {
        self.bbox.2 == 0.0 && self.bbox.3 == 0.0
    }
}

/// A section: a cluster with its title on top.
#[derive(Debug, Clone, PartialEq)]
pub struct KanbanSection {
    /// The section's id (for the group's `id`).
    pub id: String,
    /// Its number, from 1 (the `section-<n>` class).
    pub number: usize,
    /// The rect: `x, y, width, height`.
    pub rect: (f64, f64, f64, f64),
    pub label: KanbanLabel,
}

/// An item (card), drawn around its centre.
#[derive(Debug, Clone, PartialEq)]
pub struct KanbanItem {
    pub id: String,
    pub center: (f64, f64),
    pub width: f64,
    pub height: f64,
    pub title: KanbanLabel,
    pub ticket: KanbanLabel,
    pub assigned: KanbanLabel,
    /// The ticket's link (with a `ticketBaseUrl`).
    pub link: Option<String>,
    /// The priority bar, if the item has a priority: its colour (none for
    /// `Medium` and unknown priorities) and its `x, y1, y2`.
    pub priority: Option<(Option<&'static str>, f64, f64, f64)>,
}

/// A laid-out kanban board.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutKanban {
    pub theme_vars: ThemeVariables,
    pub sections: Vec<KanbanSection>,
    pub items: Vec<KanbanItem>,
    pub view_box: (f64, f64, f64, f64),
    pub use_max_width: bool,
}

pub fn layout(d: &Kanban) -> LaidOutKanban {
    let theme_vars = ThemeVariables::new(&d.theming);
    let font = theme_vars.font();
    let width = d.config.section_width;
    // `getData`: each section, then every node that names it as its
    // section. The renderer then takes a section's items as every such
    // node again (so sections sharing an id share their items).
    let sections: Vec<&KanbanNode> = d.nodes.iter().filter(|n| n.section.is_none()).collect();
    let mut data: Vec<&KanbanNode> = Vec::new();
    for s in &sections {
        data.push(s);
        data.extend(
            d.nodes
                .iter()
                .filter(|n| n.section.as_deref() == Some(s.id.as_str())),
        );
    }

    let mut out_sections = Vec::new();
    let mut max_label_height: f64 = 25.0;
    for (i, s) in sections.iter().enumerate() {
        let cnt = (i + 1) as f64;
        let x = width * cnt + ((cnt - 1.0) * PADDING) / 2.0;
        let mut label = measure(&s.label, width, false, font);
        label.at = (x - label.bbox.2 / 2.0, -width * 3.0 / 2.0);
        max_label_height = max_label_height.max(label.bbox.3);
        out_sections.push(KanbanSection {
            id: s.id.clone(),
            number: i + 1,
            rect: (x - width / 2.0, -width * 3.0 / 2.0, width, width * 3.0),
            label,
        });
    }

    let mut items = Vec::new();
    for (sec, s) in out_sections.iter_mut().zip(&sections) {
        let top = -width * 3.0 / 2.0 + max_label_height;
        let mut y = top;
        let x = sec.rect.0 + width / 2.0;
        for n in data
            .iter()
            .filter(|n| n.section.as_deref() == Some(s.id.as_str()))
        {
            let mut item = item(n, width - 1.5 * PADDING, &d.config.ticket_base_url, font);
            let h = item.bbox_height;
            item.item.center = (x, y + h / 2.0);
            y = item.item.center.1 + h / 2.0 + PADDING / 2.0;
            items.push(item.item);
        }
        sec.rect.3 = (y - top + 3.0 * PADDING).max(50.0) + (max_label_height - 25.0);
    }

    let view_box = view_box(&out_sections, &items, d.config.padding);
    LaidOutKanban {
        theme_vars,
        sections: out_sections,
        items,
        view_box,
        use_max_width: d.config.use_max_width,
    }
}

struct Measured {
    item: KanbanItem,
    /// The item group's `getBBox` height.
    bbox_height: f64,
}

/// `kanbanItem`: the card for `n`, `width` wide.
fn item(n: &KanbanNode, width: f64, ticket_base_url: &str, font: Font) -> Measured {
    // The labels wrap 10px short of the card's width.
    let wrap = width - 10.0;
    let mut title = measure(&n.label, wrap, n.icon.is_some(), font);
    let ticket_text = n.ticket.as_deref().unwrap_or("");
    let mut ticket = measure(ticket_text, wrap, false, font);
    let mut assigned = measure(n.assigned.as_deref().unwrap_or(""), wrap, false, font);
    let link = (!ticket_text.is_empty() && !ticket_base_url.is_empty())
        .then(|| ticket_base_url.replacen("#TICKET#", ticket_text, 1));

    let padding = 10.0;
    let label_padding_x = 10.0;
    let bh = title.bbox.3;
    let height_adj = ticket.bbox.3.max(assigned.bbox.3) / 2.0;
    let total_height = (bh + 2.0 * PADDING).max(0.0) + height_adj;
    let x = -width / 2.0;
    let y = -total_height / 2.0;
    title.at = (padding - width / 2.0, -height_adj - bh / 2.0);
    ticket.at = (padding - width / 2.0, -height_adj + bh / 2.0);
    assigned.at = (
        padding + width / 2.0 - assigned.bbox.2 - 2.0 * label_padding_x,
        -height_adj + bh / 2.0,
    );

    // `rx` is 5: the bar stops 2px short of each end.
    let priority = n.priority.as_deref().map(|p| {
        let colour = match p {
            "Very High" => Some("red"),
            "High" => Some("orange"),
            "Low" => Some("blue"),
            "Very Low" => Some("lightblue"),
            _ => None,
        };
        (colour, x + 2.0, y + 2.0, y + total_height - 2.0)
    });

    let bbox = item_box(width, total_height, [&title, &ticket, &assigned]);
    Measured {
        bbox_height: bbox.rect().map_or(0.0, |r| r.3),
        item: KanbanItem {
            id: n.id.clone(),
            center: (0.0, 0.0),
            width,
            height: total_height,
            title,
            ticket,
            assigned,
            link,
            priority,
        },
    }
}

/// `createText` for `text`, wrapped at `wrap`, with a background behind it
/// when `background` is set (and there is text).
fn measure(text: &str, wrap: f64, background: bool, font: Font) -> KanbanLabel {
    let text = text
        .replace("<br>", "<br/>")
        .replace("<br />", "<br/>")
        .replace("<br/ >", "<br/>");
    // `createText` restores mermaid's `#…;` placeholders before the
    // markdown, so `#lt;` shows as `<`; `&amp;`, `&lt;` and `&gt;` are
    // then decoded once.
    let label = er::label_decoded(&text, wrap, font.into(), |w| {
        crate::layout::mindmap::unescape_markup(&crate::parser::state::decode_placeholders(w))
    });
    let empty = label.lines.iter().all(|l| l.is_empty());
    let background = background && !text.is_empty();
    let text_box = if empty {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            label.left,
            font.box_top(),
            label.width,
            rows_height(&label, font),
        )
    };
    let bbox = if background {
        (
            text_box.0 - 2.0,
            text_box.1 - 2.0,
            text_box.2 + 4.0,
            text_box.3 + 4.0,
        )
    } else {
        text_box
    };
    KanbanLabel {
        label,
        bbox: (bbox.0, bbox.1, f32r(bbox.2), f32r(bbox.3)),
        background,
        at: (0.0, 0.0),
    }
}

/// The height of a label's rows as Chromium unions them: row `i` sits on
/// the baseline `y + dy` (`(1.1i - 0.1)em` and `1.1em`), each in single
/// precision, from the first row's top to the last row's bottom.
pub(crate) fn rows_height(label: &Label, font: Font) -> f64 {
    let (asc, desc) = font.ascent_descent();
    let rows = label.lines.len().max(1);
    // How far the last row's glyphs reach below the font's descent.
    let overflow = label.height - (asc + desc + (rows as f64 - 1.0) * 1.1 * font.size);
    let overflow = overflow.round();
    let baseline = |i: usize| {
        let size = font.size as f32;
        (i as f64 * 1.1 - 0.1) as f32 * size + 1.1 * size
    };
    let top = baseline(0) - asc as f32;
    let bottom = baseline(rows - 1) + (desc + overflow) as f32;
    (bottom - top) as f64
}

/// A `getBBox()` as Chromium keeps it: a single-precision `RectF` (`x`,
/// `y`, `width`, `height`); `None` is nothing drawn.
#[derive(Default, Clone, Copy, Debug)]
struct BBox(Option<(f32, f32, f32, f32)>);

impl BBox {
    /// A box from attribute values (`x, y, width, height`).
    fn attrs(r: (f64, f64, f64, f64)) -> BBox {
        let (x, y, w, h) = attr_rect(r);
        BBox(Some((x as f32, y as f32, w as f32, h as f32)))
    }

    fn union(&mut self, other: BBox) {
        let Some((ox, oy, ow, oh)) = other.0 else {
            return;
        };
        self.0 = Some(match self.0 {
            None => (ox, oy, ow, oh),
            Some((x, y, w, h)) => {
                let (rx, ry) = (x.min(ox), y.min(oy));
                let (rr, rb) = ((x + w).max(ox + ow), (y + h).max(oy + oh));
                (rx, ry, rr - rx, rb - ry)
            }
        });
    }

    /// The box moved by a `translate(dx, dy)` written into an attribute.
    fn translate(self, (dx, dy): (f64, f64)) -> BBox {
        let (dx, dy) = (attr(dx) as f32, attr(dy) as f32);
        BBox(self.0.map(|(x, y, w, h)| (x + dx, y + dy, w, h)))
    }

    fn rect(&self) -> Option<(f64, f64, f64, f64)> {
        self.0
            .map(|(x, y, w, h)| (x as f64, y as f64, w as f64, h as f64))
    }
}

/// A label group's box: its text (if any), translated.
fn label_box(l: &KanbanLabel) -> BBox {
    if l.is_empty() {
        return BBox::default();
    }
    let (x, y, w, h) = l.bbox;
    BBox(Some((x as f32, y as f32, w as f32, h as f32))).translate(l.at)
}

/// An item group's box, around its centre: the rect and the labels.
fn item_box(width: f64, height: f64, labels: [&KanbanLabel; 3]) -> BBox {
    let mut b = BBox::attrs((-width / 2.0, -height / 2.0, width, height));
    for l in labels {
        b.union(label_box(l));
    }
    b
}

/// `setupGraphViewbox`: the drawing's `getBBox` grown by the padding.
fn view_box(
    sections: &[KanbanSection],
    items: &[KanbanItem],
    padding: f64,
) -> (f64, f64, f64, f64) {
    let mut b = BBox::default();
    for s in sections {
        let mut sb = BBox::attrs(s.rect);
        sb.union(label_box(&s.label));
        b.union(sb);
    }
    for it in items {
        let ib = item_box(it.width, it.height, [&it.title, &it.ticket, &it.assigned]);
        b.union(ib.translate(it.center));
    }
    match b.rect() {
        None => (-padding, -padding, 2.0 * padding, 2.0 * padding),
        Some((x, y, w, h)) => (
            x - padding,
            y - padding,
            w + padding * 2.0,
            h + padding * 2.0,
        ),
    }
}
