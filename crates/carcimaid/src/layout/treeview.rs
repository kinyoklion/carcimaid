//! Tree view layout: a port of mermaid 11.15's `treeView/renderer.ts`.
//!
//! Every name is a row under the one before it, indented by its depth. A
//! short horizontal line leads to each name, and a vertical one runs down from
//! each name with children to the last of them.

use crate::ir::TreeViewDiagram;
use crate::text::Font;
use crate::theme::ThemeVariables;

/// What is drawn, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum TreeViewItem {
    Label {
        x: f64,
        /// The row's middle.
        y: f64,
        name: String,
    },
    /// From x, y to x, y.
    Line([f64; 4]),
}

/// A laid-out tree view.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutTreeView {
    pub theme_vars: ThemeVariables,
    pub label_font_size: String,
    pub label_color: String,
    pub line_color: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub line_thickness: f64,
    pub use_max_width: bool,
    pub width: f64,
    pub height: f64,
    pub items: Vec<TreeViewItem>,
}

/// The size `getBBox` gives a label: runs of blanks are drawn as one space,
/// and not at all at its ends. (mermaid measures before it decodes the
/// placeholders of entity escapes, so they count as they are.)
fn label_size(font: &Font, name: &str) -> (f64, f64) {
    let words = name
        .split([' ', '\t', '\n'])
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if words.is_empty() {
        return (0.0, 0.0);
    }
    let (left, right, _) = font.run_box(&words, false);
    let (ascent, descent) = font.ascent_descent();
    (
        f64::from((right - left) as f32),
        ascent + descent + font.descent_overflow(&words),
    )
}

/// A node whose children are being placed.
struct Open {
    x: f64,
    /// Where its row ends.
    bottom: f64,
    /// The middle of its last child's row.
    last_child: Option<f64>,
}

/// Lay out a tree view.
pub fn layout(d: &TreeViewDiagram) -> LaidOutTreeView {
    let theme_vars = ThemeVariables::new(d.theme, d.theme_explicit, &d.theme_variables);
    let font = theme_vars.font().sized(&d.label_font_size);
    let mut items = Vec::with_capacity(d.nodes.len() * 3 + 2);
    let (mut width, mut height) = (0.0, 0.0);
    // The line down a node's children, once they are all placed.
    let close = |items: &mut Vec<TreeViewItem>, node: Open| {
        if let Some(end) = node.last_child {
            let x = node.x + d.padding_x;
            let end = end + d.line_thickness / 2.0;
            items.push(TreeViewItem::Line([x, node.bottom, x, end]));
        }
    };

    let mut open: Vec<Open> = Vec::new();
    let nodes = d.nodes.iter().map(|n| (n.depth, n.name.as_str()));
    for (depth, name) in std::iter::once((0, "/")).chain(nodes) {
        for node in open.drain(depth..).rev() {
            close(&mut items, node);
        }
        let x = depth as f64 * (d.row_indent + d.padding_x);
        let (w, h) = label_size(&font, name);
        let (w, h) = (w + d.padding_x * 2.0, h + d.padding_y * 2.0);
        let middle = height + h / 2.0;
        items.push(TreeViewItem::Label {
            x: x + d.padding_x,
            y: middle,
            name: name.to_string(),
        });
        items.push(TreeViewItem::Line([x - d.row_indent, middle, x, middle]));
        if let Some(parent) = open.last_mut() {
            parent.last_child = Some(middle);
        }
        width = f64::max(width, x + w);
        open.push(Open {
            x,
            bottom: height + h,
            last_child: None,
        });
        height += h;
    }
    for node in open.into_iter().rev() {
        close(&mut items, node);
    }

    LaidOutTreeView {
        theme_vars,
        label_font_size: d.label_font_size.clone(),
        label_color: d.label_color.clone(),
        line_color: d.line_color.clone(),
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        line_thickness: d.line_thickness,
        use_max_width: d.use_max_width,
        width,
        height,
        items,
    }
}
