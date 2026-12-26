//! Nodes that show an icon or an image (`@{ icon: … }`, `@{ img: … }`).
//!
//! No icon packs come with carcimaid, nor with the mermaid CLI, so every icon is
//! drawn as mermaid draws one it does not know: a blue box with a `?`.

use super::sketch::{path_bounds, shifted, union, Bounds};
use super::{
    css_value, emit_drawable, emit_fill, escape_attr, hand_drawn_colors, render_label,
    render_no_label, rough_options, round, rounded_rect_path, style_attr,
};
use crate::ir::{Asset, IconForm, Palette};
use crate::layout::asset::AssetBox;
use crate::layout::state::{intersect_polygon, intersect_rect};
use crate::layout::{PlacedNode, Sketch};
use std::fmt::Write as _;

/// The `class` of the node's group.
pub(super) fn group_classes(asset: &Asset) -> &'static str {
    if asset.img.is_some() {
        "image-shape default"
    } else {
        "icon-shape default"
    }
}

fn boxes(node: &PlacedNode, asset: &Asset) -> AssetBox {
    AssetBox::new(
        asset,
        &node.label,
        node.markdown,
        node.font,
        &node.label_style,
    )
}

/// The outline of the picture, centred on it, and the box round the whole node.
fn drawables(
    b: &AssetBox,
    asset: &Asset,
    roughness: f64,
    pal: &Palette,
) -> (roughr::Drawable, roughr::Drawable) {
    let gen = roughr::Generator::new();
    let o = rough_options(roughness, pal);
    let rect = |(w, h): (f64, f64)| gen.rectangle(-w / 2.0, -h / 2.0, w, h, &o);
    let (w, h) = b.body;
    let rounded = |r| gen.path(&rounded_rect_path(-w / 2.0, -h / 2.0, w, h, r), &o);
    let body = match asset.form {
        _ if asset.img.is_some() => rect(b.body),
        IconForm::Plain => rect(b.body),
        IconForm::Square => rounded(0.1),
        IconForm::Rounded => rounded(5.0),
        IconForm::Circle => gen.circle(0.0, 0.0, w, &o),
    };
    (body, rect(b.outer()))
}

/// The contents of the node's group.
pub(super) fn render(
    s: &mut String,
    node: &PlacedNode,
    asset: &Asset,
    roughness: f64,
    pal: &Palette,
) {
    let b = boxes(node, asset);
    let (body, outer) = drawables(&b, asset, roughness, pal);
    let (fill, stroke, sw, dash) = hand_drawn_colors(&node.shape_style, pal);
    let is_image = asset.img.is_some();
    let class = match asset.form {
        IconForm::Rounded if !is_image => r#" class="icon-shape2""#,
        _ => "",
    };
    let _ = write!(
        s,
        r#"<g{class} transform="translate(0,{})">"#,
        round(b.body_shift())
    );
    if is_image {
        emit_drawable(s, &body, false, "", Some(&fill), &stroke, &sw, &dash);
    } else if asset.form == IconForm::Plain {
        emit_fill(s, &body, false, "", "none");
    } else {
        // An icon's outline is drawn in its fill colour.
        emit_drawable(s, &body, false, "", Some(&fill), &fill, &sw, &dash);
    }
    s.push_str("</g>");

    label(s, node, &b);

    let mut outer_box = String::from("<g>");
    let outer_fill = if is_image { "none" } else { "transparent" };
    emit_fill(&mut outer_box, &outer, false, "", outer_fill);
    outer_box.push_str("</g>");
    if let Some(url) = &asset.img {
        s.push_str(&outer_box);
        image(s, asset, url, &b);
    } else if asset.form == IconForm::Circle {
        icon(s, node, &b, pal);
        s.push_str(&outer_box);
    } else {
        s.push_str(&outer_box);
        icon(s, node, &b, pal);
    }
}

/// The label, over a background like an edge label's.
fn label(s: &mut String, node: &PlacedNode, b: &AssetBox) {
    let (x, y) = b.label_shift();
    let _ = write!(
        s,
        r#"<g class="label"{} transform="translate({},{})">"#,
        style_attr(&node.label_style),
        round(x),
        round(y),
    );
    let (w, h) = b.label_size;
    if w == 0.0 {
        s.push_str("<g>");
        render_no_label(s, false, "");
    } else {
        let _ = write!(
            s,
            r#"<g{}><rect class="background" style="stroke: none" x="{}" y="{}" width="{}" height="{}"/>"#,
            style_attr(&node.label_style.replace("color:", "fill:")),
            round(b.label_left()),
            round(super::drawn_font(node).box_top() - 2.0),
            round(w),
            round(h),
        );
        render_label(s, &b.label, false, "");
    }
    s.push_str("</g></g>");
}

fn icon(s: &mut String, node: &PlacedNode, b: &AssetBox, pal: &Palette) {
    let color = css_value(&node.shape_style, "stroke");
    let _ = write!(
        s,
        r#"<g transform="translate({},{})" style="color: {};"><g>"#,
        round(-b.icon_size / 2.0),
        round(b.body_shift() - b.icon_height / 2.0),
        escape_attr(color.as_deref().unwrap_or(pal.node_border)),
    );
    // (No icon's ids are renamed, as the unknown one has none.)
    super::architecture::icon_svg(s, "unknown", b.icon_size, &mut 0);
    s.push_str("</g></g>");
}

fn image(s: &mut String, asset: &Asset, url: &str, b: &AssetBox) {
    let (w, h) = b.body;
    // mermaid stretches an image to its box. Only do so for a box whose size was
    // asked for, rather than made up for want of the image's own.
    let stretch = asset.width.is_some() && asset.height.is_some() && !asset.constrained;
    let _ = write!(
        s,
        r#"<image href="{}" width="{}" height="{}"{} transform="translate({},{})"/>"#,
        escape_attr(url),
        round(w),
        round(h),
        if stretch {
            r#" preserveAspectRatio="none""#
        } else {
            ""
        },
        round(-w / 2.0),
        round(b.body_shift() - h / 2.0),
    );
}

/// The bounds of a node's icon about the node's centre.
pub(super) fn icon_bounds(node: &PlacedNode, asset: &Asset) -> Option<Bounds> {
    if asset.img.is_some() {
        return None;
    }
    let b = boxes(node, asset);
    let (x, y) = (b.icon_size / 2.0, b.icon_height / 2.0);
    Some(shifted((-x, -y, x, y), 0.0, b.body_shift()))
}

/// A hand-drawn node's size, which is that of the box round it, and bounds.
pub(super) fn measure(node: &PlacedNode, asset: &Asset, roughness: f64, pal: &Palette) -> Sketch {
    let b = boxes(node, asset);
    let (body, outer) = drawables(&b, asset, roughness, pal);
    let (w, h) = b.outer();
    let box_ =
        path_bounds(&outer.fill_path(None)).unwrap_or((-w / 2.0, -h / 2.0, w / 2.0, h / 2.0));
    let mut parts = vec![body.fill_path(None)];
    if asset.img.is_some() || asset.form != IconForm::Plain {
        parts.push(body.stroke_path(None));
    }
    let bounds = parts
        .iter()
        .filter_map(|d| path_bounds(d))
        .map(|p| shifted(p, 0.0, b.body_shift()))
        .fold(box_, union);
    Sketch {
        size: (box_.2 - box_.0, box_.3 - box_.1),
        bounds,
    }
}

/// mermaid's `node.intersect`: where an edge from `p` meets the node.
pub(super) fn intersect(node: &PlacedNode, asset: &Asset, p: (f64, f64)) -> (f64, f64) {
    let c = (node.cx, node.cy);
    let (w, h) = node.layout_size();
    let circle = asset.img.is_none() && asset.form == IconForm::Circle;
    match boxes(node, asset).outline(h).filter(|_| !circle) {
        Some(outline) => intersect_polygon(c, w, h, &outline, p),
        None => intersect_rect(c, w, h, p),
    }
}

#[cfg(test)]
mod tests {
    use crate::render_to_svg;

    #[test]
    fn images_are_only_stretched_to_a_given_size() {
        let svg = render_to_svg("flowchart LR\n a@{ img: \"x.png?a&b\", w: 60, h: 40 }").unwrap();
        assert!(svg.contains(
            r#"<image href="x.png?a&amp;b" width="60" height="40" preserveAspectRatio="none""#
        ));
        let svg = render_to_svg("flowchart LR\n a@{ img: x.png, w: 60 }").unwrap();
        assert!(svg.contains(r#"<image href="x.png" width="60" height="60" transform"#));
    }

    #[test]
    fn classes_come_only_with_what_needs_them() {
        let plain = render_to_svg("flowchart LR\n a e@--> b").unwrap();
        // (The stylesheet always has the rules for both, as mermaid's does.)
        let (_, drawn) = plain.split_once("</style>").unwrap();
        assert!(!drawn.contains("icon-shape") && !drawn.contains("edge-animation"));
        let svg = render_to_svg("flowchart LR\n a e@--> b@{ icon: x }\n e@{ animate: true }");
        let svg = svg.unwrap();
        assert!(svg.contains(r#"class="icon-shape default""#));
        assert!(svg.contains(".icon-shape .label"));
        assert!(svg.contains(r#" edge-animation-fast""#));
        assert!(svg.contains("@keyframes dash"));
    }
}
