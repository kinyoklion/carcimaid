//! The boxes of a node that shows an icon or an image (mermaid's `icon`,
//! `iconSquare`, `iconRounded`, `iconCircle` and `imageSquare` shapes): the
//! picture's outline, with the label below or above it.

use super::er::Label;
use crate::ir::{Asset, IconForm};
use crate::text::Font;

/// Icon size without a `w` or `h`.
const ICON_SIZE: f64 = 48.0;
/// Image size without a `w` or `h`. mermaid loads the image to measure it, which
/// we cannot.
const IMAGE_SIZE: f64 = 100.0;
/// Between an icon and its square or rounded outline: half the flowchart's
/// `padding`.
const OUTLINE_PADDING: f64 = 7.5;
/// Between an icon and its circle.
const CIRCLE_PADDING: f64 = 20.0;
/// Between the picture and the label.
const LABEL_GAP: f64 = 8.0;

/// The measurements of a node with an [`Asset`].
#[derive(Debug, Clone)]
pub(crate) struct AssetBox {
    /// The size of the icon's outline, or of the image.
    pub body: (f64, f64),
    /// The width and height an icon is drawn at.
    pub icon_size: f64,
    /// The height of what is drawn for an icon.
    pub icon_height: f64,
    pub label: Label,
    /// The label's box, which has a background. Empty without a label.
    pub label_size: (f64, f64),
    gap: f64,
    label_on_top: bool,
}

impl AssetBox {
    pub fn new(asset: &Asset, label: &str, markdown: bool, font: Font, style: &str) -> AssetBox {
        let sides = (asset.width, asset.height);
        let icon_size = sides
            .0
            .unwrap_or(ICON_SIZE)
            .max(sides.1.unwrap_or(ICON_SIZE));
        let icon_height = unknown_icon_height(icon_size);
        let body = if asset.img.is_some() {
            // A label makes its image at least as wide as a label can be, unless
            // that would change the image's aspect ratio.
            let least = if label.is_empty() || asset.constrained {
                0.0
            } else {
                crate::label::WRAP
            };
            let width = sides.0.or(sides.1).unwrap_or(IMAGE_SIZE);
            let height = sides.1.or(sides.0).unwrap_or(IMAGE_SIZE);
            (width.max(least), height)
        } else {
            let side = match asset.form {
                IconForm::Plain => icon_size,
                IconForm::Square | IconForm::Rounded => icon_size + 2.0 * OUTLINE_PADDING,
                IconForm::Circle => {
                    icon_size.max(icon_height) * std::f64::consts::SQRT_2 + 2.0 * CIRCLE_PADDING
                }
            };
            (side, side)
        };
        let widest = if asset.img.is_some() {
            body.0
        } else {
            icon_size
        };
        let wrap = widest.max(crate::label::WRAP);
        let text = crate::label::node_within(label, markdown, wrap, font, style);
        let label_size = if text.lines.iter().all(Vec::is_empty) {
            (0.0, 0.0)
        } else {
            (text.width + 4.0, text.height_or(font.block_height(1)) + 4.0)
        };
        AssetBox {
            body,
            icon_size,
            icon_height,
            label: text,
            label_size,
            gap: if label.is_empty() { 0.0 } else { LABEL_GAP },
            label_on_top: asset.label_on_top,
        }
    }

    /// The size of the whole node.
    pub fn outer(&self) -> (f64, f64) {
        (
            self.body.0.max(self.label_size.0),
            self.body.1 + self.label_size.1 + self.gap,
        )
    }

    /// How far below the node's centre the picture's is.
    pub fn body_shift(&self) -> f64 {
        let shift = (self.label_size.1 + self.gap) / 2.0;
        if self.label_on_top {
            shift
        } else {
            -shift
        }
    }

    /// Where the label's group goes.
    pub fn label_shift(&self) -> (f64, f64) {
        let (w, h) = self.label_size;
        let half = self.outer().1 / 2.0;
        let x = if w == 0.0 {
            0.0
        } else {
            -w / 2.0 - self.label_left()
        };
        (x, if self.label_on_top { -half } else { half - h })
    }

    /// The left side of the label's box, within its group.
    pub fn label_left(&self) -> f64 {
        self.label.left - 2.0
    }

    /// The outline that edges end at, about the centre of a node that is `h`
    /// high; `None` if that is just the node's box.
    pub fn outline(&self, h: f64) -> Option<Vec<(f64, f64)>> {
        if self.gap == 0.0 {
            return None;
        }
        let (body, label) = (self.body.0 / 2.0, self.label_size.0 / 2.0);
        let (top, bottom) = (-h / 2.0, h / 2.0);
        Some(if self.label_on_top {
            let y = top + self.label_size.1 + self.gap;
            vec![
                (-label, top),
                (label, top),
                (label, y),
                (body, y),
                (body, bottom),
                (-body, bottom),
                (-body, y),
                (-label, y),
            ]
        } else {
            let y = top + self.body.1;
            vec![
                (-body, top),
                (body, top),
                (body, y),
                (label, y),
                // (mermaid halves this one twice.)
                (label / 2.0, bottom),
                (-label, bottom),
                (-label, y),
                (-body, y),
            ]
        })
    }
}

/// The height of the drawing of mermaid's unknown icon at `size`: a box with a
/// `?` in it, whose text box hangs over the lower edge.
fn unknown_icon_height(size: f64) -> f64 {
    let scale = size / 80.0;
    let baseline = 64.67 * scale;
    let descent = (0.236 * 67.75 * scale).round();
    size.max(baseline + descent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unknown_icon_is_as_high_as_in_a_browser() {
        for (size, height) in [(48.0, 48.802), (60.0, 60.5025), (30.0, 30.25125)] {
            assert!((unknown_icon_height(size) - height).abs() < 1e-3, "{size}");
        }
    }

    #[test]
    fn labels_add_to_the_box() {
        let mut asset = Asset {
            icon: Some("a:b".into()),
            ..Default::default()
        };
        assert_eq!(
            AssetBox::new(&asset, "", true, Font::default(), "").outer(),
            (48.0, 48.0)
        );
        let below = AssetBox::new(&asset, "x", true, Font::default(), "");
        assert_eq!(below.outer(), (48.0, 48.0 + 23.0 + 8.0));
        assert_eq!(below.body_shift(), -15.5);
        assert_eq!(below.label_shift().1, 16.5);
        asset.label_on_top = true;
        let above = AssetBox::new(&asset, "x", true, Font::default(), "");
        assert_eq!(above.body_shift(), 15.5);
        assert_eq!(above.label_shift().1, -39.5);
    }

    #[test]
    fn images_take_the_size_they_are_given() {
        let sized = |width, height| Asset {
            img: Some("x.png".into()),
            width,
            height,
            ..Default::default()
        };
        let body = |a: &Asset, label| AssetBox::new(a, label, true, Font::default(), "").body;
        let both = sized(Some(60.0), Some(40.0));
        assert_eq!(body(&both, ""), (60.0, 40.0));
        assert_eq!(body(&both, "x"), (200.0, 40.0));
        let constrained = Asset {
            constrained: true,
            ..both
        };
        assert_eq!(body(&constrained, "x"), (60.0, 40.0));
        assert_eq!(body(&sized(None, Some(40.0)), ""), (40.0, 40.0));
        assert_eq!(body(&sized(None, None), ""), (100.0, 100.0));
    }
}
