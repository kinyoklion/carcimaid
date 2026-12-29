//! Block diagram layout.
//!
//! A port of what mermaid 11's block renderer does once the database is
//! filled:
//!
//! 1. `calculateBlockSizes` draws every block once with the old
//!    `dagre-wrapper` shapes (`nodes.js`) to read its natural size off the
//!    node group's `getBBox`;
//! 2. `layout.ts` (`setBlockSizes`, `layoutBlocks`, `findBounds`) evens out
//!    sibling sizes and places the blocks on their parents' column grids;
//! 3. `insertBlocks` draws the blocks again at their places (rectangles,
//!    composites, hexagons and spanning block arrows stretched to the size
//!    the layout gave them), and `insertEdges` routes each edge through the
//!    midpoint of its blocks' centres, cut at both shapes' outlines
//!    (`intersect.*`) and drawn with d3's `curveBasis`.
//!
//! Text is measured as Chromium's `getBBox` reports it (see
//! [`crate::text`]); a label's rows are stacked in single-precision floats,
//! as Chromium lays them out, so multi-row heights carry float32 rounding.

use std::collections::HashMap;

use crate::ir::{BlockArrowType, BlockClassDef, BlockDiagram, BlockKind};
use crate::text::Font;
use crate::theme::ThemeVariables;
use crate::Result;

/// `config.block.padding` (and the layout's `padding`).
const PADDING: f64 = 8.0;

/// A laid-out block diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutBlock {
    pub theme_vars: ThemeVariables,
    pub class_defs: Vec<BlockClassDef>,
    /// The blocks, in drawing order (pre-order over the hierarchy, spaces
    /// left out).
    pub nodes: Vec<BlockShape>,
    pub edges: Vec<EdgePath>,
    /// The root `<svg>`'s `width` / `height`.
    pub width: f64,
    pub height: f64,
    /// `viewBox` as `(x, y, width, height)`.
    pub view_box: (f64, f64, f64, f64),
}

/// A drawn block: its `<g class="node …">` and contents.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockShape {
    pub id: String,
    /// The group's class after `node default ` (`classStr`).
    pub class: String,
    /// `transform="translate(x, y)"`.
    pub x: f64,
    pub y: f64,
    /// A cylinder's `label-offset-y`.
    pub label_offset_y: Option<f64>,
    pub shape: ShapeEl,
    pub label: Label,
    /// `style` on the label group (the block's `color:`/`text-align:`
    /// declarations).
    pub label_style: String,
}

/// The element(s) drawing a block's outline.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeEl {
    /// `<rect>`; `class` is `None` for the stadium (whose rect has none).
    Rect {
        class: Option<&'static str>,
        style: String,
        rx: f64,
        ry: f64,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    /// `<polygon class="label-container">` translated by `(tx, ty)`.
    Polygon {
        points: Vec<(f64, f64)>,
        tx: f64,
        ty: f64,
        style: String,
    },
    /// `<circle>` (rx/ry are always 0 here).
    Circle {
        style: String,
        r: f64,
        width: f64,
        height: f64,
    },
    /// Two circles in a `<g class="{class}">`.
    DoubleCircle {
        class: String,
        style: String,
        outer: (f64, f64, f64),
        inner: (f64, f64, f64),
    },
    /// The cylinder's `<path>`.
    Path {
        style: String,
        d: String,
        tx: f64,
        ty: f64,
    },
}

/// A label: rows of words, as `createText` lays them out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Label {
    pub rows: Vec<Vec<String>>,
    /// `getBBox` of the text, relative to the text's origin.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A drawn edge.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgePath {
    /// The path's `id` (without the diagram id prefix).
    pub id: String,
    pub d: String,
    pub thick: bool,
    pub dotted: bool,
    pub marker_start: Option<&'static str>,
    pub marker_end: Option<&'static str>,
    pub label: Option<EdgeLabel>,
}

/// An edge's label, at the midpoint of its blocks' centres.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeLabel {
    pub x: f64,
    pub y: f64,
    pub label: Label,
}

/// A block's `size` (centre and extent).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Size {
    width: f64,
    height: f64,
    x: f64,
    y: f64,
}

/// What the layout tracks per block object.
#[derive(Debug, Clone)]
struct Item {
    kind: BlockKind,
    children: Vec<usize>,
    columns: f64,
    width_in_columns: f64,
    size: Option<Size>,
}

/// Lay out a block diagram.
pub fn layout(d: &BlockDiagram) -> Result<LaidOutBlock> {
    let font = ThemeVariables::new(&d.theming).font();
    let mut items: Vec<Item> = d
        .blocks
        .iter()
        .map(|b| Item {
            kind: b.kind,
            children: b.children.clone(),
            columns: b.columns.map_or(-1.0, |c| c as f64),
            width_in_columns: b.width_in_columns,
            size: None,
        })
        .collect();
    // `blockDatabase`: an id names the first object created for it (a repeat
    // only updates that one).
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (i, b) in d.blocks.iter().enumerate() {
        index.entry(b.id.as_str()).or_insert(i);
    }
    let order = preorder(d);

    // `calculateBlockSizes`.
    let labels: Vec<Label> = d
        .blocks
        .iter()
        .map(|b| node_label(&b.label, b.kind != BlockKind::BlockArrow, font))
        .collect();
    for &i in &order {
        let b = &d.blocks[i];
        let geo = shape(b.kind, &labels[i], &b.directions, None, b.width_in_columns);
        let (x0, y0, x1, y1) = union_label(geo.bbox, &labels[i], font);
        items[i].size = Some(Size {
            width: f32r(x1 - x0),
            height: f32r(y1 - y0),
            x: 0.0,
            y: 0.0,
        });
    }

    // `layout(db)`.
    set_block_sizes(&mut items, 0, 0.0, 0.0);
    layout_blocks(&mut items, 0)?;
    let (min_x, min_y, max_x, max_y) = find_bounds(&items, 0, (0.0, 0.0, 0.0, 0.0));
    let bw = max_x - min_x;
    let bh = max_y - min_y;

    // `insertBlocks`.
    let mut nodes = Vec::new();
    let mut geoms: HashMap<usize, (Size, Geometry)> = HashMap::new();
    for &i in &order {
        let b = &d.blocks[i];
        if b.kind == BlockKind::Space {
            continue;
        }
        let size = items[i].size.unwrap_or_default();
        let geo = shape(
            b.kind,
            &labels[i],
            &b.directions,
            Some((size.width, size.height)),
            b.width_in_columns,
        );
        let (style, label_style) = styles_from(&b.styles);
        let class = if b.classes.is_empty() {
            "default".to_string()
        } else {
            b.classes.join(" ")
        } + " flowchart-label";
        nodes.push(BlockShape {
            id: b.id.clone(),
            class: class.clone(),
            x: size.x,
            y: size.y,
            label_offset_y: geo.label_offset_y,
            shape: geo.element(&style, &class),
            label: labels[i].clone(),
            label_style,
        });
        geoms.insert(i, (size, geo));
    }

    // `insertEdges`.
    let mut edges = Vec::new();
    for e in &d.edges {
        let (Some(&s), Some(&t)) = (index.get(e.start.as_str()), index.get(e.end.as_str())) else {
            continue;
        };
        let (Some(ss), Some(ts)) = (items[s].size, items[t].size) else {
            continue;
        };
        let mid = (ss.x + (ts.x - ss.x) / 2.0, ss.y + (ts.y - ss.y) / 2.0);
        // `insertEdge`: cut at both outlines when both blocks were drawn.
        let mut points = vec![(ss.x, ss.y), mid, (ts.x, ts.y)];
        if let (Some((sz_s, g_s)), Some((sz_t, g_t))) = (geoms.get(&s), geoms.get(&t)) {
            points = vec![
                g_s.intersect(sz_s.x, sz_s.y, mid),
                mid,
                g_t.intersect(sz_t.x, sz_t.y, mid),
            ];
        }
        let points: Vec<(f64, f64)> = points.into_iter().filter(|p| !p.1.is_nan()).collect();
        let offset = crate::render::offset_line_by(
            &points,
            marker_offset(e.arrow_start),
            marker_offset(e.arrow_end),
        );
        let label = (!e.label.is_empty()).then(|| EdgeLabel {
            x: mid.0,
            y: mid.1,
            label: edge_label(&e.label, font),
        });
        edges.push(EdgePath {
            id: e.id.clone(),
            d: crate::render::curve_basis(&offset),
            thick: e.thick,
            dotted: e.dotted,
            marker_start: marker_name(e.arrow_start),
            marker_end: marker_name(e.arrow_end),
            label,
        });
    }

    let magic = (0.125 * (bw / bh) + 0.5).floor().max(1.0);
    Ok(LaidOutBlock {
        theme_vars: ThemeVariables::new(&d.theming),
        class_defs: d.class_defs.clone(),
        nodes,
        edges,
        width: bw + 10.0,
        height: bh + magic + 10.0,
        view_box: (min_x - 5.0, min_y - 5.0, bw + 10.0, bh + 10.0),
    })
}

/// The blocks in `performOperations` order: each block, then its children.
fn preorder(d: &BlockDiagram) -> Vec<usize> {
    fn walk(d: &BlockDiagram, i: usize, out: &mut Vec<usize>) {
        for &c in &d.blocks[i].children {
            out.push(c);
            walk(d, c, out);
        }
    }
    let mut out = Vec::new();
    walk(d, 0, &mut out);
    out
}

/// Round to single precision, as Chromium's `getBBox` reports.
fn f32r(v: f64) -> f64 {
    v as f32 as f64
}

// ---------------------------------------------------------------------------
// layout.ts
// ---------------------------------------------------------------------------

/// `getMaxChildSize`.
fn max_child_size(items: &[Item], i: usize) -> (f64, f64) {
    let (mut mw, mut mh) = (0.0_f64, 0.0_f64);
    for &c in &items[i].children {
        let s = items[c].size.unwrap_or_default();
        if items[c].kind == BlockKind::Space {
            continue;
        }
        let nw = s.width / items[c].width_in_columns;
        if nw > mw {
            mw = nw;
        }
        if s.height > mh {
            mh = s.height;
        }
    }
    (mw, mh)
}

/// `setBlockSizes`.
fn set_block_sizes(items: &mut [Item], i: usize, sibling_w: f64, sibling_h: f64) {
    if !truthy(items[i].size.map_or(0.0, |s| s.width)) {
        items[i].size = Some(Size {
            width: sibling_w,
            height: sibling_h,
            x: 0.0,
            y: 0.0,
        });
    }
    let children = items[i].children.clone();
    if children.is_empty() {
        return;
    }
    for &c in &children {
        set_block_sizes(items, c, 0.0, 0.0);
    }
    let (max_w, max_h) = max_child_size(items, i);
    for &c in &children {
        let wic = items[c].width_in_columns;
        if let Some(s) = items[c].size.as_mut() {
            s.width = max_w * wic + PADDING * (wic - 1.0);
            s.height = max_h;
            s.x = 0.0;
            s.y = 0.0;
        }
    }
    for &c in &children {
        set_block_sizes(items, c, max_w, max_h);
    }
    let columns = items[i].columns;
    let num_items: f64 = children.iter().map(|&c| items[c].width_in_columns).sum();
    let mut x_size = children.len() as f64;
    if columns > 0.0 && columns < num_items {
        x_size = columns;
    }
    let y_size = (num_items / x_size).ceil();
    let mut width = x_size * (max_w + PADDING) + PADDING;
    let mut height = y_size * (max_h + PADDING) + PADDING;
    if width < sibling_w {
        width = sibling_w;
        height = sibling_h;
        let child_w = (sibling_w - x_size * PADDING - PADDING) / x_size;
        let child_h = (sibling_h - y_size * PADDING - PADDING) / y_size;
        for &c in &children {
            if let Some(s) = items[c].size.as_mut() {
                s.width = child_w;
                s.height = child_h;
                s.x = 0.0;
                s.y = 0.0;
            }
        }
    }
    let own_w = items[i].size.map_or(0.0, |s| s.width);
    if width < or_zero(own_w) {
        width = or_zero(own_w);
        let num = if columns > 0.0 {
            (children.len() as f64).min(columns)
        } else {
            children.len() as f64
        };
        if num > 0.0 {
            let child_w = (width - num * PADDING - PADDING) / num;
            for &c in &children {
                if let Some(s) = items[c].size.as_mut() {
                    s.width = child_w;
                }
            }
        }
    }
    items[i].size = Some(Size {
        width,
        height,
        x: 0.0,
        y: 0.0,
    });
}

/// JavaScript truthiness of a number.
fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

/// `v || 0`.
fn or_zero(v: f64) -> f64 {
    if truthy(v) {
        v
    } else {
        0.0
    }
}

/// `calculateBlockPosition`, as `(px, py)`.
fn block_position(columns: f64, position: f64) -> Result<(f64, f64)> {
    if columns == 0.0 || columns.fract() != 0.0 || !columns.is_finite() {
        return Err(crate::Error::Parse(
            "block: Columns must be an integer !== 0.".into(),
        ));
    }
    if position < 0.0 || position.fract() != 0.0 || !position.is_finite() {
        return Err(crate::Error::Parse(format!(
            "block: Position must be a non-negative integer.{position}"
        )));
    }
    if columns < 0.0 {
        return Ok((position, 0.0));
    }
    if columns == 1.0 {
        return Ok((0.0, position));
    }
    Ok((position % columns, (position / columns).floor()))
}

/// `layoutBlocks`.
fn layout_blocks(items: &mut [Item], i: usize) -> Result<()> {
    let columns = items[i].columns;
    let children = items[i].children.clone();
    if children.is_empty() {
        return Ok(());
    }
    // Each row's tallest block, and the rows' offsets.
    let mut row_heights: Vec<(f64, f64)> = Vec::new();
    {
        let mut col = 0.0;
        for &c in &children {
            let Some(s) = items[c].size else { continue };
            let (_, py) = block_position(columns, col)?;
            // `rowHeights.get(py) ?? 0`, raised to the child's height.
            match row_heights.iter_mut().find(|r| r.0 == py) {
                Some(r) if s.height > r.1 => r.1 = s.height,
                Some(_) => {}
                None if s.height > 0.0 => row_heights.push((py, s.height)),
                None => {}
            }
            let mut filled = items[c].width_in_columns;
            if columns > 0.0 {
                filled = filled.min(columns - col % columns);
            }
            col += filled;
        }
    }
    let mut rows: Vec<(f64, f64)> = row_heights.clone();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut row_offsets: Vec<(f64, f64)> = Vec::new();
    let mut offset = 0.0;
    for (row, h) in rows {
        row_offsets.push((row, offset));
        offset += h + PADDING;
    }

    let parent = items[i].size;
    let start_x = |p: Option<Size>| -> f64 {
        match p {
            Some(s) if truthy(s.x) => s.x + or_zero(-s.width / 2.0),
            _ => -PADDING,
        }
    };
    let mut col = 0.0;
    let mut starting_x = start_x(parent);
    let mut row_pos = 0.0;
    for &c in &children {
        let Some(size) = items[c].size else { continue };
        let (_, py) = block_position(columns, col)?;
        if py != row_pos {
            row_pos = py;
            starting_x = start_x(parent);
        }
        if let Some(p) = parent {
            let half = size.width / 2.0;
            let x = starting_x + PADDING + half;
            starting_x = x + half;
            let row_off = row_offsets.iter().find(|r| r.0 == py).map_or(0.0, |r| r.1);
            let row_h = row_heights
                .iter()
                .find(|r| r.0 == py)
                .map_or(size.height, |r| r.1);
            let y = p.y - p.height / 2.0 + row_off + row_h / 2.0 + PADDING;
            if let Some(s) = items[c].size.as_mut() {
                s.x = x;
                s.y = y;
            }
        }
        layout_blocks(items, c)?;
        let mut filled = items[c].width_in_columns;
        if columns > 0.0 {
            filled = filled.min(columns - col % columns);
        }
        col += filled;
    }
    Ok(())
}

/// `findBounds` (the root itself left out).
fn find_bounds(items: &[Item], i: usize, b: (f64, f64, f64, f64)) -> (f64, f64, f64, f64) {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = b;
    if let (Some(s), true) = (items[i].size, i != 0) {
        if s.x - s.width / 2.0 < min_x {
            min_x = s.x - s.width / 2.0;
        }
        if s.y - s.height / 2.0 < min_y {
            min_y = s.y - s.height / 2.0;
        }
        if s.x + s.width / 2.0 > max_x {
            max_x = s.x + s.width / 2.0;
        }
        if s.y + s.height / 2.0 > max_y {
            max_y = s.y + s.height / 2.0;
        }
    }
    for &c in &items[i].children {
        (min_x, min_y, max_x, max_y) = find_bounds(items, c, (min_x, min_y, max_x, max_y));
    }
    (min_x, min_y, max_x, max_y)
}

// ---------------------------------------------------------------------------
// Labels
// ---------------------------------------------------------------------------

/// `nonMarkdownToLines` after `createText`'s `<br>` normalisation: rows of
/// words, each word's `&amp;`/`&lt;`/`&gt;` decoded as `createText` does.
pub(crate) fn label_rows(text: &str) -> Vec<Vec<String>> {
    let mut lines = Vec::new();
    let mut rest = text;
    loop {
        // Split on `\n` (backslash-n), a newline, or `<br>` / `<br/>`.
        let mut cut: Option<(usize, usize)> = None;
        let lower = rest.to_ascii_lowercase();
        for (i, _) in rest.char_indices() {
            if rest[i..].starts_with("\\n") {
                cut = Some((i, 2));
            } else if rest[i..].starts_with('\n') {
                cut = Some((i, 1));
            } else if lower[i..].starts_with("<br") {
                let after = &rest[i + 3..];
                let w = after.len() - after.trim_start().len();
                let after2 = &after[w..];
                let n = if after2.starts_with("/>") {
                    Some(2)
                } else if after2.starts_with('>') {
                    Some(1)
                } else {
                    None
                };
                if let Some(n) = n {
                    cut = Some((i, 3 + w + n));
                }
            }
            if cut.is_some() {
                break;
            }
        }
        match cut {
            Some((i, n)) => {
                lines.push(words(&rest[..i]));
                rest = &rest[i + n..];
            }
            None => {
                lines.push(words(rest));
                return lines;
            }
        }
    }
}

/// `line.trim().match(/<[^>]+>|[^\s<>]+/g)`, decoded.
fn words(line: &str) -> Vec<String> {
    let line = line.trim();
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let s = &line[i..];
        if let Some(rest) = s.strip_prefix('<') {
            // A tag (`<[^>]+>`) is one word; a lone `<` is dropped.
            if let Some(end) = rest.find('>').filter(|&e| e > 0) {
                out.push(decode(&s[..end + 2]));
                i += end + 2;
                continue;
            }
            i += 1;
            continue;
        }
        let c = s.chars().next().unwrap_or(' ');
        if c.is_whitespace() || c == '>' {
            i += c.len_utf8();
            continue;
        }
        let n = s
            .find(|c: char| c.is_whitespace() || c == '<' || c == '>')
            .unwrap_or(s.len());
        out.push(decode(&s[..n]));
        i += n;
    }
    out
}

/// `decodeHTMLEntities`.
fn decode(w: &str) -> String {
    w.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The single-precision baseline of row `i` (`y = i·1.1 − 0.1em`,
/// `dy = 1.1em`) at a font size.
fn row_baseline(i: usize, size: f64) -> f32 {
    let em: f64 = crate::layout::xychart::js_num(i as f64 * 1.1 - 0.1)
        .parse()
        .unwrap_or(0.0);
    let y = em as f32 * size as f32;
    let dy = 1.1_f32 * size as f32;
    y + dy
}

/// Measure rows as `getBBox` reports a `<text>` holding them; `centered`
/// for `text-anchor: middle`.
fn measure(rows: Vec<Vec<String>>, centered: bool, font: Font) -> Label {
    let (ascent, descent) = font.ascent_descent();
    let mut top: Option<f32> = None;
    let mut bottom: f32 = 0.0;
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for (i, r) in rows.iter().enumerate() {
        if r.is_empty() {
            continue;
        }
        let line = r.join(" ");
        let base = row_baseline(i, font.size);
        top.get_or_insert(base - ascent as f32);
        bottom = base + (descent + font.descent_overflow(&line)) as f32;
        let (l, h, pen) = row_extent(r, font);
        let shift = if centered { pen / 2.0 } else { 0.0 };
        lo = lo.min(l - shift);
        hi = hi.max(h - shift);
    }
    let Some(top) = top else {
        return Label {
            rows,
            ..Label::default()
        };
    };
    let width = hi - lo;
    Label {
        rows,
        // Placed so the box's centre is the ink's: Chromium reports a
        // symmetric run's box centred exactly on its anchor.
        x: (lo + hi) / 2.0 - width / 2.0,
        y: top as f64,
        width,
        height: (bottom - top) as f64,
    }
}

/// A row's `(left, right, advance)`. Each word is its own `tspan` (every
/// one after the first led by a space), shaped on its own (no kerning
/// across words), and each one's advance is reported in 26.6 fixed point,
/// rounded up; ink reaching past the advance (an `L`'s foot) counts as is.
fn row_extent(words: &[String], font: Font) -> (f64, f64, f64) {
    let (mut lo, mut hi, mut pen) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (i, w) in words.iter().enumerate() {
        let seg = if i == 0 { w.clone() } else { format!(" {w}") };
        let (l, h, a) = font.extent(&seg);
        let a = (a * 64.0).ceil() / 64.0;
        lo = lo.min(pen + l);
        hi = hi.max(pen + h.max(a));
        pen += a;
    }
    (lo, hi, pen)
}

/// A block's label. Block arrows are measured before their group has the
/// `flowchart-label` class (whose stylesheet centres the text).
fn node_label(text: &str, centered: bool, font: Font) -> Label {
    measure(label_rows(&escape_stray(text)), centered, font)
}

/// An edge label (`text-anchor="middle"`).
fn edge_label(text: &str, font: Font) -> Label {
    measure(label_rows(&escape_stray(text)), true, font)
}

/// What DOMPurify's round trip (`sanitizeText`) does to a label's markup
/// characters: a `<` that does not open a tag, and a `>` outside one, are
/// text, and come back escaped (so they are drawn rather than dropped as
/// stray markup when the label is split into words).
fn escape_stray(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        match c {
            '<' => {
                let opens = rest[1..]
                    .chars()
                    .next()
                    .is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?'));
                match rest.find('>').filter(|_| opens) {
                    Some(end) => {
                        out.push_str(&rest[..=end]);
                        rest = &rest[end + 1..];
                        continue;
                    }
                    None => out.push_str("&lt;"),
                }
            }
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The natural size's box: the shape's `getBBox` unioned with the label's
/// (centred by the stylesheet by then, and shifted up by half its height).
fn union_label(b: Option<(f64, f64, f64, f64)>, l: &Label, font: Font) -> (f64, f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = match b {
        Some(b) => (b.0, b.1, b.0 + b.2, b.1 + b.3),
        // An empty rect (a composite's) adds nothing.
        None => (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
    };
    if l.width > 0.0 || l.height > 0.0 {
        let centred = centred_box(l, font);
        let ly = -l.height / 2.0 + l.y;
        x0 = x0.min(centred.0);
        x1 = x1.max(centred.1);
        y0 = y0.min(ly);
        y1 = y1.max(ly + l.height);
    }
    if x0 > x1 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    (x0, y0, x1, y1)
}

/// A label's horizontal extent once centred.
fn centred_box(l: &Label, font: Font) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for r in &l.rows {
        if r.is_empty() {
            continue;
        }
        let (a, b, pen) = row_extent(r, font);
        lo = lo.min(a - pen / 2.0);
        hi = hi.max(b - pen / 2.0);
    }
    (lo, hi)
}

/// `getStylesFromArray`: `(style, labelStyle)`.
fn styles_from(styles: &[String]) -> (String, String) {
    let (mut style, mut label) = (String::new(), String::new());
    for s in styles {
        if s.starts_with("color:") || s.starts_with("text-align:") {
            label.push_str(s);
            label.push(';');
        } else {
            style.push_str(s);
            style.push(';');
        }
    }
    (style, label)
}

// ---------------------------------------------------------------------------
// Shapes (dagre-wrapper `nodes.js`) and their intersections
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Outline {
    Rect {
        class: Option<&'static str>,
        rx: f64,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Polygon {
        points: Vec<(f64, f64)>,
        tx: f64,
        ty: f64,
    },
    Circle {
        r: f64,
        w: f64,
        h: f64,
    },
    DoubleCircle {
        outer: (f64, f64, f64),
        inner: (f64, f64, f64),
    },
    Cylinder {
        d: String,
        tx: f64,
        ty: f64,
        rx: f64,
        ry: f64,
    },
}

/// A shape as drawn: its outline, the shape element's `getBBox`, and the
/// size its `intersect` uses.
#[derive(Debug, Clone)]
struct Geometry {
    outline: Outline,
    /// `(x, y, width, height)` of the shape element in the node's frame;
    /// `None` for an empty rect, which `getBBox` leaves out of its group's
    /// box. (A polygon always counts, even a single point.)
    bbox: Option<(f64, f64, f64, f64)>,
    /// `node.width` / `node.height` after drawing.
    node_w: f64,
    node_h: f64,
    label_offset_y: Option<f64>,
}

impl Geometry {
    fn element(&self, style: &str, class: &str) -> ShapeEl {
        let style = style.to_string();
        match &self.outline {
            Outline::Rect {
                class: c,
                rx,
                x,
                y,
                w,
                h,
            } => ShapeEl::Rect {
                class: *c,
                style,
                rx: *rx,
                ry: *rx,
                x: *x,
                y: *y,
                width: *w,
                height: *h,
            },
            Outline::Polygon { points, tx, ty } => ShapeEl::Polygon {
                points: points.clone(),
                tx: *tx,
                ty: *ty,
                style,
            },
            Outline::Circle { r, w, h } => ShapeEl::Circle {
                style,
                r: *r,
                width: *w,
                height: *h,
            },
            Outline::DoubleCircle { outer, inner } => ShapeEl::DoubleCircle {
                class: class.to_string(),
                style,
                outer: *outer,
                inner: *inner,
            },
            Outline::Cylinder { d, tx, ty, .. } => ShapeEl::Path {
                style,
                d: d.clone(),
                tx: *tx,
                ty: *ty,
            },
        }
    }

    /// `node.intersect(point)` for the block centred at `(x, y)`.
    fn intersect(&self, x: f64, y: f64, p: (f64, f64)) -> (f64, f64) {
        let n = NodeBox {
            x,
            y,
            w: self.node_w,
            h: self.node_h,
        };
        match &self.outline {
            Outline::Rect { .. } => intersect_rect(&n, p),
            Outline::Polygon { points, .. } => intersect_polygon(&n, points, p),
            Outline::Circle { r, .. } => intersect_ellipse(&n, *r, *r, p),
            Outline::DoubleCircle { outer, .. } => intersect_ellipse(&n, outer.0, outer.0, p),
            Outline::Cylinder { rx, ry, .. } => {
                let mut pos = intersect_rect(&n, p);
                let dx = pos.0 - n.x;
                if *rx != 0.0
                    && (dx.abs() < n.w / 2.0
                        || (dx.abs() == n.w / 2.0 && (pos.1 - n.y).abs() > n.h / 2.0 - ry))
                {
                    let mut yy = ry * ry * (1.0 - (dx * dx) / (rx * rx));
                    if yy != 0.0 {
                        yy = yy.sqrt();
                    }
                    yy = ry - yy;
                    if p.1 - n.y > 0.0 {
                        yy = -yy;
                    }
                    pos.1 += yy;
                }
                pos
            }
        }
    }
}

/// Bounding box of polygon points drawn with `translate(tx, ty)`.
fn points_bbox(points: &[(f64, f64)], tx: f64, ty: f64) -> (f64, f64, f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in points {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    (x0 + tx, y0 + ty, f32r(x1 - x0), f32r(y1 - y0))
}

/// Draw a block's shape. `positioned` carries the size the layout gave the
/// block (`None` while measuring).
fn shape(
    kind: BlockKind,
    l: &Label,
    directions: &[String],
    positioned: Option<(f64, f64)>,
    width_in_columns: f64,
) -> Geometry {
    let pad = if kind == BlockKind::Composite {
        0.0
    } else {
        PADDING
    };
    let half = pad / 2.0;
    let (bw, bh) = (l.width, l.height);
    let polygon = |points: Vec<(f64, f64)>, w: f64, h: f64| {
        let (tx, ty) = (-w / 2.0, h / 2.0);
        let bbox = points_bbox(&points, tx, ty);
        Geometry {
            node_w: bbox.2,
            node_h: bbox.3,
            bbox: Some(bbox),
            outline: Outline::Polygon { points, tx, ty },
            label_offset_y: None,
        }
    };
    match kind {
        BlockKind::Diamond => {
            let w = bw + pad;
            let h = bh + pad;
            let s = w + h;
            polygon(
                vec![
                    (s / 2.0, 0.0),
                    (s, -s / 2.0),
                    (s / 2.0, -s),
                    (0.0, -s / 2.0),
                ],
                s,
                s,
            )
        }
        BlockKind::Hexagon => {
            let h = positioned.map_or(bh + pad, |p| p.1);
            let m = h / 4.0;
            let w = positioned.map_or(bw + 2.0 * m + pad, |p| p.0);
            polygon(
                vec![
                    (m, 0.0),
                    (w - m, 0.0),
                    (w, -h / 2.0),
                    (w - m, -h),
                    (m, -h),
                    (0.0, -h / 2.0),
                ],
                w,
                h,
            )
        }
        BlockKind::BlockArrow => {
            let h = bh + 2.0 * pad;
            let m = h / 2.0;
            let natural = bw + 2.0 * m + pad;
            let w = match positioned {
                Some((pw, _)) if width_in_columns > 1.0 && pw > natural => pw,
                _ => natural,
            };
            polygon(arrow_points(directions, bh, pad, w), w, h)
        }
        BlockKind::RectLeftInvArrow => {
            let w = bw + pad;
            let h = bh + pad;
            let mut g = polygon(
                vec![
                    (-h / 2.0, 0.0),
                    (w, 0.0),
                    (w, -h),
                    (-h / 2.0, -h),
                    (0.0, -h / 2.0),
                ],
                w,
                h,
            );
            g.node_w = w + h;
            g.node_h = h;
            g
        }
        BlockKind::LeanRight
        | BlockKind::LeanLeft
        | BlockKind::Trapezoid
        | BlockKind::InvTrapezoid => {
            let w = bw + pad;
            let h = bh + pad;
            let pts = match kind {
                BlockKind::LeanRight => vec![
                    (-2.0 * h / 6.0, 0.0),
                    (w - h / 6.0, 0.0),
                    (w + 2.0 * h / 6.0, -h),
                    (h / 6.0, -h),
                ],
                BlockKind::LeanLeft => vec![
                    (2.0 * h / 6.0, 0.0),
                    (w + h / 6.0, 0.0),
                    (w - 2.0 * h / 6.0, -h),
                    (-h / 6.0, -h),
                ],
                BlockKind::Trapezoid => vec![
                    (-2.0 * h / 6.0, 0.0),
                    (w + 2.0 * h / 6.0, 0.0),
                    (w - h / 6.0, -h),
                    (h / 6.0, -h),
                ],
                _ => vec![
                    (h / 6.0, 0.0),
                    (w - h / 6.0, 0.0),
                    (w + 2.0 * h / 6.0, -h),
                    (-2.0 * h / 6.0, -h),
                ],
            };
            polygon(pts, w, h)
        }
        BlockKind::Subroutine => {
            let w = bw + pad;
            let h = bh + pad;
            polygon(
                vec![
                    (0.0, 0.0),
                    (w, 0.0),
                    (w, -h),
                    (0.0, -h),
                    (0.0, 0.0),
                    (-8.0, 0.0),
                    (w + 8.0, 0.0),
                    (w + 8.0, -h),
                    (-8.0, -h),
                    (-8.0, 0.0),
                ],
                w,
                h,
            )
        }
        BlockKind::Circle => {
            let r = bw / 2.0 + half;
            let d = f32r(2.0 * r);
            Geometry {
                outline: Outline::Circle {
                    r,
                    w: bw + pad,
                    h: bh + pad,
                },
                bbox: Some((-r, -r, d, d)),
                node_w: d,
                node_h: d,
                label_offset_y: None,
            }
        }
        BlockKind::DoubleCircle => {
            let gap = 5.0;
            let r = bw / 2.0 + half + gap;
            let d = f32r(2.0 * r);
            Geometry {
                outline: Outline::DoubleCircle {
                    outer: (r, bw + pad + gap * 2.0, bh + pad + gap * 2.0),
                    inner: (bw / 2.0 + half, bw + pad, bh + pad),
                },
                bbox: Some((-r, -r, d, d)),
                node_w: d,
                node_h: d,
                label_offset_y: None,
            }
        }
        BlockKind::Stadium => {
            let h = bh + pad;
            let w = bw + h / 4.0 + pad;
            Geometry {
                outline: Outline::Rect {
                    class: None,
                    rx: h / 2.0,
                    x: -w / 2.0,
                    y: -h / 2.0,
                    w,
                    h,
                },
                bbox: Some((-w / 2.0, -h / 2.0, f32r(w), f32r(h))),
                node_w: f32r(w),
                node_h: f32r(h),
                label_offset_y: None,
            }
        }
        BlockKind::Cylinder => {
            let w = bw + pad;
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            let h = bh + ry + pad;
            let n = crate::layout::xychart::js_num;
            let d = format!(
                "M 0,{ry} a {rx},{ry} 0,0,0 {w} 0 a {rx},{ry} 0,0,0 {nw} 0 l 0,{h} a {rx},{ry} 0,0,0 {w} 0 l 0,{nh}",
                ry = n(ry),
                rx = n(rx),
                w = n(w),
                nw = n(-w),
                h = n(h),
                nh = n(-h),
            );
            let (tx, ty) = (-w / 2.0, -(h / 2.0 + ry));
            let bh_ = f32r(h + 2.0 * ry);
            Geometry {
                outline: Outline::Cylinder { d, tx, ty, rx, ry },
                bbox: Some((tx, ty, f32r(w), bh_)),
                node_w: f32r(w),
                node_h: bh_,
                label_offset_y: Some(ry),
            }
        }
        // `rect` (square, round, the default) and `composite`.
        _ => {
            let (tw, th, x, y) = match positioned {
                Some((pw, ph)) => (pw, ph, -pw / 2.0, -ph / 2.0),
                None => (bw + pad, bh + pad, -bw / 2.0 - half, -bh / 2.0 - half),
            };
            let class = if kind == BlockKind::Composite {
                "basic cluster composite label-container"
            } else {
                "basic label-container"
            };
            let rx = if kind == BlockKind::Round { 5.0 } else { 0.0 };
            let empty = tw == 0.0 || th == 0.0;
            Geometry {
                outline: Outline::Rect {
                    class: Some(class),
                    rx,
                    x,
                    y,
                    w: tw,
                    h: th,
                },
                bbox: (!empty).then_some((x, y, f32r(tw), f32r(th))),
                node_w: f32r(tw),
                node_h: f32r(th),
                label_offset_y: None,
            }
        }
    }
}

/// `getArrowPoints`: a block arrow's outline for its directions.
fn arrow_points(dirs: &[String], bh: f64, pad: f64, total_w: f64) -> Vec<(f64, f64)> {
    let mut set: Vec<&str> = Vec::new();
    for d in dirs {
        let add: Vec<&str> = match d.as_str() {
            "x" => vec!["right", "left"],
            "y" => vec!["up", "down"],
            other => vec![other],
        };
        for a in add {
            if !set.contains(&a) {
                set.push(a);
            }
        }
    }
    let has = |d: &str| set.contains(&d);
    let height = bh + 2.0 * pad;
    let mid = height / 2.0;
    let width = total_w;
    let p = pad / 2.0;
    let (r, l, u, dn) = (has("right"), has("left"), has("up"), has("down"));
    if r && l && u && dn {
        return vec![
            (0.0, 0.0),
            (mid, 0.0),
            (width / 2.0, 2.0 * p),
            (width - mid, 0.0),
            (width, 0.0),
            (width, -height / 3.0),
            (width + 2.0 * p, -height / 2.0),
            (width, -2.0 * height / 3.0),
            (width, -height),
            (width - mid, -height),
            (width / 2.0, -height - 2.0 * p),
            (mid, -height),
            (0.0, -height),
            (0.0, -2.0 * height / 3.0),
            (-2.0 * p, -height / 2.0),
            (0.0, -height / 3.0),
        ];
    }
    if r && l && u {
        return vec![
            (mid, 0.0),
            (width - mid, 0.0),
            (width, -height / 2.0),
            (width - mid, -height),
            (mid, -height),
            (0.0, -height / 2.0),
        ];
    }
    if r && l && dn {
        return vec![
            (0.0, 0.0),
            (mid, -height),
            (width - mid, -height),
            (width, 0.0),
        ];
    }
    if r && u && dn {
        return vec![
            (0.0, 0.0),
            (width, -mid),
            (width, -height + mid),
            (0.0, -height),
        ];
    }
    if l && u && dn {
        return vec![
            (width, 0.0),
            (0.0, -mid),
            (0.0, -height + mid),
            (width, -height),
        ];
    }
    if r && l {
        return vec![
            (mid, 0.0),
            (mid, -p),
            (width - mid, -p),
            (width - mid, 0.0),
            (width, -height / 2.0),
            (width - mid, -height),
            (width - mid, -height + p),
            (mid, -height + p),
            (mid, -height),
            (0.0, -height / 2.0),
        ];
    }
    if u && dn {
        return vec![
            (width / 2.0, 0.0),
            (0.0, -p),
            (mid, -p),
            (mid, -height + p),
            (0.0, -height + p),
            (width / 2.0, -height),
            (width, -height + p),
            (width - mid, -height + p),
            (width - mid, -p),
            (width, -p),
        ];
    }
    if r && u {
        return vec![(0.0, 0.0), (width, -mid), (0.0, -height)];
    }
    if r && dn {
        return vec![(0.0, 0.0), (width, 0.0), (0.0, -height)];
    }
    if l && u {
        return vec![(width, 0.0), (0.0, -mid), (width, -height)];
    }
    if l && dn {
        return vec![(width, 0.0), (0.0, 0.0), (width, -height)];
    }
    if r {
        return vec![
            (mid, -p),
            (mid, -p),
            (width - mid, -p),
            (width - mid, 0.0),
            (width, -height / 2.0),
            (width - mid, -height),
            (width - mid, -height + p),
            (mid, -height + p),
            (mid, -height + p),
        ];
    }
    if l {
        return vec![
            (mid, 0.0),
            (mid, -p),
            (width - mid, -p),
            (width - mid, -height + p),
            (mid, -height + p),
            (mid, -height),
            (0.0, -height / 2.0),
        ];
    }
    if u {
        return vec![
            (mid, -p),
            (mid, -height + p),
            (0.0, -height + p),
            (width / 2.0, -height),
            (width, -height + p),
            (width - mid, -height + p),
            (width - mid, -p),
        ];
    }
    if dn {
        return vec![
            (width / 2.0, 0.0),
            (0.0, -p),
            (mid, -p),
            (mid, -height + p),
            (width - mid, -height + p),
            (width - mid, -p),
            (width, -p),
        ];
    }
    vec![(0.0, 0.0)]
}

/// The node a shape's `intersect` sees: its centre and `getBBox` size.
struct NodeBox {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// `intersect-rect.js`.
fn intersect_rect(n: &NodeBox, p: (f64, f64)) -> (f64, f64) {
    let dx = p.0 - n.x;
    let dy = p.1 - n.y;
    let (mut w, mut h) = (n.w / 2.0, n.h / 2.0);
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
    (n.x + sx, n.y + sy)
}

/// `intersect-ellipse.js`.
fn intersect_ellipse(n: &NodeBox, rx: f64, ry: f64, p: (f64, f64)) -> (f64, f64) {
    let px = n.x - p.0;
    let py = n.y - p.1;
    let det = (rx * rx * py * py + ry * ry * px * px).sqrt();
    let mut dx = (rx * ry * px / det).abs();
    if p.0 < n.x {
        dx = -dx;
    }
    let mut dy = (rx * ry * py / det).abs();
    if p.1 < n.y {
        dy = -dy;
    }
    (n.x + dx, n.y + dy)
}

/// `intersect-polygon.js`.
fn intersect_polygon(n: &NodeBox, poly: &[(f64, f64)], p: (f64, f64)) -> (f64, f64) {
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    for &(x, y) in poly {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
    }
    let left = n.x - n.w / 2.0 - min_x;
    let top = n.y - n.h / 2.0 - min_y;
    let mut hits: Vec<(f64, f64)> = Vec::new();
    for i in 0..poly.len() {
        let p1 = poly[i];
        let p2 = poly[if i < poly.len() - 1 { i + 1 } else { 0 }];
        if let Some(h) = intersect_line(
            (n.x, n.y),
            p,
            (left + p1.0, top + p1.1),
            (left + p2.0, top + p2.1),
        ) {
            hits.push(h);
        }
    }
    if hits.is_empty() {
        return (n.x, n.y);
    }
    let dist = |q: (f64, f64)| ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt();
    // A stable sort by distance, as `Array.prototype.sort` is.
    hits.sort_by(|a, b| {
        dist(*a)
            .partial_cmp(&dist(*b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits[0]
}

/// `intersect-line.js`: where segments `p1p2` and `q1q2` cross, rounded
/// the way its integer-oriented algorithm rounds.
fn intersect_line(
    p1: (f64, f64),
    p2: (f64, f64),
    q1: (f64, f64),
    q2: (f64, f64),
) -> Option<(f64, f64)> {
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    if r3 != 0.0 && r4 != 0.0 && r3 * r4 > 0.0 {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    if r1 != 0.0 && r2 != 0.0 && r1 * r2 > 0.0 {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    let offset = (denom / 2.0).abs();
    let num = b1 * c2 - b2 * c1;
    let x = if num < 0.0 {
        (num - offset) / denom
    } else {
        (num + offset) / denom
    };
    let num = a2 * c1 - a1 * c2;
    let y = if num < 0.0 {
        (num - offset) / denom
    } else {
        (num + offset) / denom
    };
    Some((x, y))
}

/// `markerOffsets`: how far a path is pulled back under its marker.
fn marker_offset(a: BlockArrowType) -> Option<f64> {
    (a == BlockArrowType::Point).then_some(4.0)
}

/// The marker drawn for an arrow type (`arrow_open` and none draw none).
fn marker_name(a: BlockArrowType) -> Option<&'static str> {
    match a {
        BlockArrowType::Point => Some("point"),
        BlockArrowType::Circle => Some("circle"),
        BlockArrowType::Cross => Some("cross"),
        BlockArrowType::None | BlockArrowType::Open => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_stack_in_single_precision() {
        let two = measure(
            label_rows("First line<br>second line"),
            true,
            Font::default(),
        );
        assert_eq!(two.height, 36.599998474121094);
        let three = measure(label_rows("one\\ntwo\\nthree"), true, Font::default());
        assert_eq!(three.height, 54.19999694824219);
        let one = measure(label_rows("apa"), true, Font::default());
        assert_eq!((one.y, one.height), (1.0, 19.0));
    }

    #[test]
    fn stray_markup_is_text() {
        let rows = label_rows(&escape_stray("&amp; <b>x</b> < y >"));
        assert_eq!(rows, vec![vec!["&", "<b>", "x", "</b>", "<", "y", ">"]]);
    }

    #[test]
    fn labels_split_like_create_text() {
        assert_eq!(label_rows("&lt;tag&gt;  a"), vec![vec!["<tag>", "a"]]);
        assert_eq!(label_rows("   "), vec![Vec::<String>::new()]);
    }
}
