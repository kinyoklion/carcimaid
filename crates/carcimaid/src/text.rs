//! Text measurement.
//!
//! mermaid measures label text in a browser using the font stack
//! `"trebuchet ms", verdana, arial, sans-serif` at 16px. In the headless
//! Chromium used by the mermaid CLI, none of those proprietary families are
//! installed, so the whole stack resolves to **DejaVu Sans**. We therefore
//! measure with the very same font (vendored under `resources/`) via
//! [`ttf_parser`], summing glyph advance widths, so our node/label sizes match
//! mermaid's. See `ATTRIBUTION.md` for the font license.

use std::sync::OnceLock;
use ttf_parser::Face;

/// The font mermaid's headless Chromium resolves the default stack to.
const FONT: &[u8] = include_bytes!("../resources/DejaVuSans.ttf");
/// Its bold face, which `font-weight: bolder` text (class-diagram titles)
/// resolves to.
const FONT_BOLD: &[u8] = include_bytes!("../resources/DejaVuSans-Bold.ttf");

fn face() -> &'static Face<'static> {
    static FACE: OnceLock<Face<'static>> = OnceLock::new();
    FACE.get_or_init(|| Face::parse(FONT, 0).expect("vendored DejaVuSans.ttf is valid"))
}

fn bold_face() -> &'static Face<'static> {
    static FACE: OnceLock<Face<'static>> = OnceLock::new();
    FACE.get_or_init(|| Face::parse(FONT_BOLD, 0).expect("vendored DejaVuSans-Bold.ttf is valid"))
}

/// DejaVu Serif: ZenUML measures its text on a canvas in
/// `Helvetica, Verdana, serif`, and Chromium, which takes neither of the
/// first two from fontconfig's DejaVu Sans substitute, lands on `serif`.
const FONT_SERIF: &[u8] = include_bytes!("../resources/DejaVuSerif.ttf");

fn serif_face() -> &'static Face<'static> {
    static FACE: OnceLock<Face<'static>> = OnceLock::new();
    FACE.get_or_init(|| Face::parse(FONT_SERIF, 0).expect("vendored DejaVuSerif.ttf is valid"))
}

/// Open Sans, which the oracle's image installs: C4 diagrams ask for
/// `"Open Sans", sans-serif`, and get it.
const OPEN_SANS: &[u8] = include_bytes!("../resources/OpenSans-Regular.ttf");
/// Its bold face.
const OPEN_SANS_BOLD: &[u8] = include_bytes!("../resources/OpenSans-Bold.ttf");

fn open_sans_face(bold: bool) -> &'static Face<'static> {
    static REGULAR: OnceLock<Face<'static>> = OnceLock::new();
    static BOLD: OnceLock<Face<'static>> = OnceLock::new();
    if bold {
        BOLD.get_or_init(|| {
            Face::parse(OPEN_SANS_BOLD, 0).expect("vendored OpenSans-Bold.ttf is valid")
        })
    } else {
        REGULAR.get_or_init(|| {
            Face::parse(OPEN_SANS, 0).expect("vendored OpenSans-Regular.ttf is valid")
        })
    }
}

/// A ligature: the glyphs it replaces and the glyph it becomes.
type Ligature = (Vec<ttf_parser::GlyphId>, ttf_parser::GlyphId);

/// The ligatures HarfBuzz forms by default in Latin text: the `liga`
/// feature of the font's `latn` script (DejaVu Sans: `ff`, `fi`, `fl`,
/// `ffi` and `ffl`), in the order the font lists them, which is the order
/// they are tried in.
fn ligatures(face: &'static Face<'static>) -> &'static [Ligature] {
    static REGULAR: OnceLock<Vec<Ligature>> = OnceLock::new();
    static BOLD: OnceLock<Vec<Ligature>> = OnceLock::new();
    static OPEN: OnceLock<Vec<Ligature>> = OnceLock::new();
    static OPEN_BOLD: OnceLock<Vec<Ligature>> = OnceLock::new();
    static SERIF: OnceLock<Vec<Ligature>> = OnceLock::new();
    let cell = if std::ptr::eq(face, bold_face()) {
        &BOLD
    } else if std::ptr::eq(face, serif_face()) {
        &SERIF
    } else if std::ptr::eq(face, open_sans_face(false)) {
        &OPEN
    } else if std::ptr::eq(face, open_sans_face(true)) {
        &OPEN_BOLD
    } else {
        &REGULAR
    };
    cell.get_or_init(|| read_ligatures(face))
}

fn read_ligatures(face: &Face<'static>) -> Vec<Ligature> {
    use ttf_parser::gsub::SubstitutionSubtable;
    use ttf_parser::Tag;
    let mut out = Vec::new();
    let Some(gsub) = face.tables().gsub else {
        return out;
    };
    let Some(lang) = gsub
        .scripts
        .find(Tag::from_bytes(b"latn"))
        .and_then(|s| s.default_language)
    else {
        return out;
    };
    let mut lookups: Vec<u16> = lang
        .feature_indices
        .into_iter()
        .filter_map(|i| gsub.features.get(i))
        .filter(|f| f.tag == Tag::from_bytes(b"liga"))
        .flat_map(|f| f.lookup_indices.into_iter())
        .collect();
    lookups.sort_unstable();
    for index in lookups {
        let Some(lookup) = gsub.lookups.get(index) else {
            continue;
        };
        for sub in lookup.subtables.into_iter::<SubstitutionSubtable>() {
            let SubstitutionSubtable::Ligature(l) = sub else {
                continue;
            };
            for g in 0..face.number_of_glyphs() {
                let first = ttf_parser::GlyphId(g);
                let Some(set) = l.coverage.get(first).and_then(|i| l.ligature_sets.get(i)) else {
                    continue;
                };
                for lig in set {
                    let mut seq = vec![first];
                    seq.extend(lig.components);
                    out.push((seq, lig.glyph));
                }
            }
        }
    }
    out
}

/// `text`'s glyphs with the default ligatures formed (`None` for a
/// character the font lacks).
fn shape(face: &'static Face<'static>, text: &str) -> Vec<Option<ttf_parser::GlyphId>> {
    let glyphs: Vec<Option<ttf_parser::GlyphId>> =
        text.chars().map(|c| face.glyph_index(c)).collect();
    let ligs = ligatures(face);
    if ligs.is_empty() {
        return glyphs;
    }
    let mut out = Vec::with_capacity(glyphs.len());
    let mut i = 0;
    while i < glyphs.len() {
        let formed = ligs.iter().find(|(seq, _)| {
            glyphs.len() - i >= seq.len()
                && seq.iter().zip(&glyphs[i..]).all(|(a, b)| Some(*a) == *b)
        });
        match formed {
            Some((seq, glyph)) => {
                out.push(Some(*glyph));
                i += seq.len();
            }
            None => {
                out.push(glyphs[i]);
                i += 1;
            }
        }
    }
    out
}

/// The typefaces carcimaid can measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// DejaVu Sans, which the default stack resolves to.
    Sans,
    /// DejaVu Serif.
    Serif,
    /// Any fixed-width face, with DejaVu Sans Mono's advance.
    Mono,
    /// Open Sans.
    OpenSans,
}

/// The font a diagram's labels are drawn in: `themeVariables.fontFamily` and
/// `themeVariables.fontSize`, as far as text measurement is concerned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    pub family: Family,
    /// The size in px.
    pub size: f64,
}

impl Default for Font {
    fn default() -> Self {
        Font {
            family: Family::Sans,
            size: 16.0,
        }
    }
}

impl Font {
    /// The font the CSS values `font-family` and `font-size` select.
    ///
    /// Families are matched by name against the fonts we can measure. The
    /// others are skipped, as the browser skips a font it does not have, but
    /// for names that say they are fixed-width: measuring those as such is
    /// right wherever the font is installed. A list that names no font we know
    /// ends at DejaVu Sans, as in the reference renderer. A size CSS would reject (`20`,
    /// without a unit) leaves the default of 16px.
    pub fn from_css(family: &str, size: &str) -> Font {
        let family = family
            .split(',')
            .find_map(|name| {
                let name = name.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
                match name.as_str() {
                    "dejavu sans" | "sans-serif" | "system-ui" | "ui-sans-serif" => {
                        Some(Family::Sans)
                    }
                    // What the default stack starts with: not installed, and
                    // substituted with DejaVu Sans.
                    "trebuchet ms" | "verdana" | "arial" => Some(Family::Sans),
                    "dejavu serif" | "serif" | "ui-serif" => Some(Family::Serif),
                    "open sans" => Some(Family::OpenSans),
                    n if ["mono", "courier", "consolas", "menlo"]
                        .iter()
                        .any(|m| n.contains(m)) =>
                    {
                        Some(Family::Mono)
                    }
                    _ => None,
                }
            })
            .unwrap_or(Family::Sans);
        Font {
            family,
            size: css_px(size).unwrap_or(16.0),
        }
    }

    /// `text`'s box relative to its origin: see [`text_extent`].
    pub fn extent(&self, text: &str) -> (f64, f64, f64) {
        let face = match self.family {
            Family::Sans => face(),
            Family::Serif => serif_face(),
            Family::OpenSans => open_sans_face(false),
            Family::Mono => {
                // DejaVu Sans Mono advances 1233 of its 2048 units per
                // character; wide scripts come from a fallback font, 1em each.
                let em = |c| {
                    if c >= '\u{2e80}' {
                        1.0
                    } else {
                        1233.0 / 2048.0
                    }
                };
                let advance = text.chars().map(em).sum::<f64>() * self.size;
                return (0.0, advance, advance);
            }
        };
        extent(face, text, self.size, false)
    }

    /// [`Font::extent`], in the bold face when `bold` (for the fonts we have
    /// one of).
    pub fn extent_styled(&self, text: &str, bold: bool) -> (f64, f64, f64) {
        match self.family {
            Family::Sans if bold => extent(bold_face(), text, self.size, false),
            Family::OpenSans if bold => extent(open_sans_face(true), text, self.size, false),
            _ => self.extent(text),
        }
    }

    /// How far below a row's origin its text box starts: the baseline is 1em
    /// down, and the box its ascent above that (1px for the default font).
    pub fn box_top(&self) -> f64 {
        self.size - self.ascent_descent().0
    }

    /// The width of `text`: see [`measure_width`].
    pub fn width(&self, text: &str) -> f64 {
        let (lo, hi, _) = self.extent(text);
        ((hi - lo) * 64.0).ceil() / 64.0
    }

    /// [`width`](Self::width) as [`measure_width_hinted`] measures.
    pub fn width_hinted(&self, text: &str) -> f64 {
        // Only the default font's advances are rounded there.
        if self.family != Family::Sans {
            return self.width(text);
        }
        measure(self.face(), text, self.size, true)
    }

    /// The width of the widest of `lines`.
    pub fn lines_width(&self, lines: &[Vec<String>]) -> f64 {
        lines
            .iter()
            .map(|l| self.width(&l.join(" ")))
            .fold(0.0_f64, f64::max)
    }

    /// `label` wrapped at mermaid's label width: see [`wrap_label`].
    pub fn wrap(&self, label: &str) -> Vec<Vec<String>> {
        wrap_with(label, WRAP_WIDTH, &|t| self.width(t))
    }

    /// The width of `lines` that all start at the same x: see [`rows_extent`].
    pub fn rows_width(&self, lines: &[Vec<String>]) -> f64 {
        self.rows_extent(lines).1
    }

    /// The box of `lines` that all start at the same x: see [`rows_extent`].
    pub fn rows_extent(&self, lines: &[Vec<String>]) -> (f64, f64) {
        extent_of_rows(lines, &|t| self.extent(t))
    }

    /// The width of centred `lines`: see [`centered_rows_width`].
    pub fn centered_rows_width(&self, lines: &[Vec<String>]) -> f64 {
        width_of_centered_rows(lines, &|t| self.extent(t))
    }

    /// `label` wrapped by its advance: see [`wrap_label_advance`].
    pub fn wrap_advance(&self, label: &str, max_width: f64) -> Vec<Vec<String>> {
        wrap_with(label, max_width, &|t| self.extent(t).2)
    }

    /// The font's ascent and descent, each rounded to a whole pixel (see
    /// [`ascent_descent`]).
    pub fn ascent_descent(&self) -> (f64, f64) {
        let face = self.face();
        let scale = self.size / face.units_per_em() as f64;
        (
            (face.ascender() as f64 * scale).round(),
            (-(face.descender() as f64) * scale).round(),
        )
    }

    /// How far `text`'s ink reaches below its box, in whole pixels. For the
    /// default font see [`descent_overflow`]. In other families, Chromium's margin is
    /// smaller: measured over their faces from 12px to 24px, ink has to pass
    /// the descent by about a fifth of a pixel to count.
    pub fn descent_overflow(&self, text: &str) -> f64 {
        self.descent_overflow_styled(text, false)
    }

    /// [`descent_overflow`](Self::descent_overflow) of text that is bold when
    /// `bold`.
    pub fn descent_overflow_styled(&self, text: &str, bold: bool) -> f64 {
        let hinted = self.family == Family::Sans
            && self.size.fract() == 0.0
            && (10.0..=24.0).contains(&self.size);
        if bold || (hinted && *self != Font::default()) {
            // Which of the glyphs with the font's full descender poke out at a
            // size is down to its hinting: measured from 10px to 24px.
            let size = self.size as u32;
            let reach = |c: char| match (c, bold) {
                ('_', false) => matches!(size, 10 | 15..=19 | 21 | 22),
                ('|', false) => matches!(size, 10 | 14 | 19 | 21 | 22),
                ('_', true) => matches!(size, 10 | 12..=14 | 19),
                ('|', true) => matches!(size, 10 | 14..=16 | 19 | 21..=23),
                ('{' | '}', true) => size == 10,
                _ => false,
            };
            return if text.contains(reach) { 1.0 } else { 0.0 };
        }
        let margin = if *self == Font::default() { 0.5 } else { -0.2 };
        let ordinary = match self.family {
            Family::Sans | Family::Mono => ORDINARY_DESCENT,
            Family::Serif | Family::OpenSans => 0.0,
        };
        overflow(self.face(), text, self.size, margin, ordinary)
    }

    /// The face the vertical metrics come from.
    fn face(&self) -> &'static Face<'static> {
        match self.family {
            // DejaVu Sans Mono shares DejaVu Sans's vertical metrics.
            Family::Sans | Family::Mono => face(),
            Family::Serif => serif_face(),
            Family::OpenSans => open_sans_face(false),
        }
    }

    /// `text`'s box as Chromium's `getBBox` takes it, in the bold face when
    /// `bold`, relative to where it starts: `(left, right, advance)`. The
    /// advance is rounded up to 1/64px, and the right edge is the advance or
    /// the glyphs' ink where that reaches further (see
    /// [`computed_text_length`] for the size it is shaped at).
    pub fn run_box(&self, text: &str, bold: bool) -> (f64, f64, f64) {
        let shaped = Font {
            size: screen_font_size(self.size, 1.0),
            ..*self
        };
        let (l, r, advance) = shaped.extent_styled(text, bold);
        let advance = (advance * 64.0).ceil() / 64.0;
        (l.min(0.0), r.max(advance), advance)
    }

    /// `text`'s length as `getComputedTextLength` gives it, and the height of
    /// its box, in an SVG drawn at `scale` (see [`computed_text_length`]).
    pub fn scaled_run(&self, text: &str, scale: f32) -> (f64, f64) {
        let shaped = Font {
            size: screen_font_size(self.size, scale),
            ..*self
        };
        let advance = (shaped.extent(text).2 * 64.0).ceil() / 64.0;
        let (ascent, descent) = shaped.ascent_descent();
        (
            f64::from(advance as f32 / scale),
            f64::from((ascent + descent) as f32 * scale.recip()),
        )
    }

    /// The font's x-height, rounded to a whole pixel (see [`x_height`]).
    pub fn x_height(&self) -> f64 {
        let f = self.face();
        // Not every font's OS/2 table has it (see [`x_height`]).
        let units = f.x_height().map(f64::from).or_else(|| {
            let g = f.glyph_index('x')?;
            Some(f64::from(f.glyph_bounding_box(g)?.y_max))
        });
        (units.unwrap_or(0.0) * self.size / f64::from(f.units_per_em())).round()
    }

    /// The font of an element in this one whose own `font-size` is the CSS
    /// value `size`: this one's size where CSS would reject the value.
    pub fn sized(self, size: &str) -> Font {
        let v = size.trim().to_ascii_lowercase();
        let relative = |unit: &str| {
            let n: f64 = v.strip_suffix(unit)?.parse().ok()?;
            (n > 0.0 && n.is_finite()).then_some(n)
        };
        let px = match v.as_str() {
            "xx-small" => 9.0,
            "x-small" => 10.0,
            "small" => 13.0,
            "medium" => 16.0,
            "large" => 18.0,
            "x-large" => 24.0,
            "xx-large" => 32.0,
            "xxx-large" => 48.0,
            "smaller" => self.size / 1.2,
            "larger" => self.size * 1.2,
            _ if v.ends_with('%') => relative("%").map_or(self.size, |n| self.size * n / 100.0),
            _ if v.ends_with("em") && !v.ends_with("rem") => {
                relative("em").map_or(self.size, |n| self.size * n)
            }
            _ => css_px(&v).unwrap_or(self.size),
        };
        Font { size: px, ..self }
    }

    /// The height of a block of `lines` rows: the first row's box, and 1.1em
    /// for each one after it.
    pub fn block_height(&self, lines: usize) -> f64 {
        self.rows_height(lines, 0.0)
    }

    /// [`Font::block_height`] when the last row's ink reaches `overflow` below
    /// its box, as Chromium adds it up: row `i` is on the baseline `y + dy`
    /// (`(1.1i - 0.1)em` and `1.1em`), in single precision. At sizes other than
    /// the default the sum misses the round number by a little, which can
    /// decide whether an edge ends inside the box it was routed to.
    pub fn rows_height(&self, lines: usize, overflow: f64) -> f64 {
        let (ascent, descent) = self.ascent_descent();
        let last = lines.max(1) - 1;
        if self.size == Font::default().size {
            return ascent + descent + last as f64 * self.size * 1.1 + overflow;
        }
        let size = self.size as f32;
        let baseline = |i: usize| (i as f64 * 1.1 - 0.1) as f32 * size + 1.1_f32 * size;
        let bottom = baseline(last) + (descent + overflow) as f32;
        (bottom - (baseline(0) - ascent as f32)) as f64
    }
}

/// An absolute CSS length in px (`em`s and percentages of the 16px default).
fn css_px(v: &str) -> Option<f64> {
    let v = v.trim();
    let split = v.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let n: f64 = v[..split].parse().ok()?;
    let px = match v[split..].to_ascii_lowercase().as_str() {
        "px" => n,
        "pt" => n * 4.0 / 3.0,
        "em" | "rem" => n * 16.0,
        "%" => n * 0.16,
        _ => return None,
    };
    (px > 0.0 && px.is_finite()).then_some(px)
}

/// Width of `text` rendered at `font_size` px, in px — what mermaid reads off
/// the laid-out label with `getBBox()`.
///
/// This is *not* the advance sum. Chromium's SVG text bounding box is the union
/// of the advance box `[0, total_advance]` with each glyph's raster bounds, and
/// the raster bounds are grid-fitted: FreeType floors the glyph's `xMin` and
/// ceils its `xMax` to whole pixels *before* the glyph is placed at its (still
/// fractional) pen position. Two consequences, both visible in the oracle:
///
/// * A label starting with `T` is 1px wider than its advances, because `T`'s
///   ink starts 6 font units left of the origin and that floors to a whole
///   pixel. Likewise a trailing `f` or `k`, whose ink overshoots the advance.
/// * Interior glyphs never matter — their grid-fitted box stays inside the
///   advance box — so only the ends of the run move the width.
///
/// Finally Chromium reports the result in 26.6 fixed point, so the width is
/// rounded up to a multiple of 1/64 px.
///
/// Pair kerning is applied too (HarfBuzz honours DejaVu Sans's kern pairs, and
/// `Ta` alone is -2.65px at 16px), and so are the default Latin ligatures
/// (`ff` is narrower than two `f`s).
pub fn measure_width(text: &str, font_size: f64) -> f64 {
    measure(face(), text, font_size, false)
}

/// Like [`measure_width`], in the bold face (DejaVu Sans Bold), for text drawn
/// with `font-weight: bolder` such as class-diagram class names.
pub fn measure_width_bold(text: &str, font_size: f64) -> f64 {
    measure(bold_face(), text, font_size, false)
}

/// The size of a line of bold text as `utils.calculateTextDimensions` takes it:
/// rounded to whole pixels. Unlike the regular face's (see
/// [`measure_width_hinted`]), the bold face's advances stay fractional there.
pub(crate) fn bold_line_size(text: &str, font_size: f64) -> (f64, f64) {
    let (lo, hi, _) = extent(bold_face(), text, font_size, false);
    let (ascent, descent) = ascent_descent(font_size);
    // Ink has to pass the descent to count, but for `|`, which hinting makes
    // longer.
    let below = overflow(bold_face(), text, font_size, 0.0, 0.0);
    let below = below.max(f64::from(u8::from(text.contains('|'))));
    // The browser's width is in 1/64ths of a pixel, rounded up.
    let width = ((hi - lo) * 64.0).ceil() / 64.0;
    (width.round(), ascent + descent + below)
}

/// Like [`measure_width`], but with each advance and kern value rounded to a
/// whole pixel first.
///
/// mermaid measures sequence-diagram text with `utils.calculateTextDimensions`,
/// which lays the `<text>` out in a throwaway `<svg>` appended to `document.body`
/// rather than inside the diagram. Chromium shapes that one with integer
/// advances (no subpixel text positioning), so `i` measures 4px rather than
/// 4.445px and the `Tw` kern lands on -3px rather than -2.648px. The ink
/// grid-fitting is the same, so a leading `T` still adds its 1px.
pub fn measure_width_hinted(text: &str, font_size: f64) -> f64 {
    measure(face(), text, font_size, true)
}

fn measure(face: &'static Face<'static>, text: &str, font_size: f64, hinted: bool) -> f64 {
    let (lo, hi, _) = extent(face, text, font_size, hinted);
    ((hi - lo) * 64.0).ceil() / 64.0
}

/// `text`'s box relative to its origin as `(left, right, advance)`: the advance
/// box unioned with each glyph's grid-fitted ink (see [`measure_width`]).
pub fn text_extent(text: &str, font_size: f64) -> (f64, f64, f64) {
    extent(face(), text, font_size, false)
}

/// Like [`text_extent`], in the bold face when `bold`.
pub fn text_extent_styled(text: &str, font_size: f64, bold: bool) -> (f64, f64, f64) {
    extent(
        if bold { bold_face() } else { face() },
        text,
        font_size,
        false,
    )
}

/// Width of a multi-row label: the union of its rows' boxes. Every row starts
/// at x = 0, but a row whose first glyph's ink reaches left of the origin
/// (`T`) pushes the whole label's left edge out, so the union can be wider
/// than the widest row.
pub fn rows_width(rows: &[Vec<String>], font_size: f64) -> f64 {
    rows_extent(rows, font_size).1
}

/// A multi-row label's box as `(left, width)`: `left` is the box's x
/// relative to the rows' origin (negative when ink reaches left of it).
pub fn rows_extent(rows: &[Vec<String>], font_size: f64) -> (f64, f64) {
    extent_of_rows(rows, &|t| extent(face(), t, font_size, false))
}

/// A text's box: see [`text_extent`].
type Extent<'a> = &'a dyn Fn(&str) -> (f64, f64, f64);

fn extent_of_rows(rows: &[Vec<String>], extent: Extent) -> (f64, f64) {
    let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
    for r in rows {
        let (l, h, _) = extent(&r.join(" "));
        lo = lo.min(l);
        hi = hi.max(h);
    }
    (lo, ((hi - lo) * 64.0).ceil() / 64.0)
}

/// Like [`rows_width`] for `text-anchor="middle"` text, where each row is
/// centred on its own advance before the boxes are unioned.
pub fn centered_rows_width(rows: &[Vec<String>], font_size: f64) -> f64 {
    width_of_centered_rows(rows, &|t| extent(face(), t, font_size, false))
}

fn width_of_centered_rows(rows: &[Vec<String>], extent: Extent) -> f64 {
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for r in rows {
        let (l, h, pen) = extent(&r.join(" "));
        lo = lo.min(l - pen / 2.0);
        hi = hi.max(h - pen / 2.0);
    }
    if lo > hi {
        return 0.0;
    }
    ((hi - lo) * 64.0).ceil() / 64.0
}

/// The horizontal extent `(left, right)` of `text`'s box relative to its
/// origin (the advance box unioned with each glyph's grid-fitted ink), and
/// the advance.
fn extent(
    face: &'static Face<'static>,
    text: &str,
    font_size: f64,
    hinted: bool,
) -> (f64, f64, f64) {
    let upem = face.units_per_em() as f64;
    let scale = font_size / upem;
    // Whole-pixel snapping goes through 26.6 fixed point the way FreeType does:
    // the scaled advance is first rounded to a 1/64px grid, then `FT_PIX_ROUND`
    // (add 32, truncate to a multiple of 64) takes it to a whole pixel. The two
    // steps are not the same as rounding once — an advance of 8.4921875px
    // (`?`) becomes 543.5/64, rounds *up* to 544/64 = 8.5, and so lands on 9px
    // rather than the 8px a single round would give. `K` is the other glyph in
    // ASCII where this shows.
    let snap = |v: f64| {
        if hinted {
            (((v * 64.0 + 0.5).floor() + 32.0) / 64.0).floor()
        } else {
            v
        }
    };
    let mut pen: f64 = 0.0;
    let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
    let mut prev: Option<ttf_parser::GlyphId> = None;
    for glyph in shape(face, text) {
        if let (Some(l), Some(r)) = (prev, glyph) {
            pen += snap(kerning(face, l, r) as f64 * scale);
        }
        let advance = match glyph.and_then(|g| face.glyph_hor_advance(g)) {
            Some(a) => a as f64,
            // Glyphs DejaVu lacks (notably CJK) render full-width (1em) in the
            // fonts the mermaid CLI falls back to (Noto Sans CJK), so measure
            // them as one em rather than a space.
            None => upem,
        };
        if let Some(bbox) = glyph.and_then(|g| face.glyph_bounding_box(g)) {
            lo = lo.min(pen + (bbox.x_min as f64 * scale).floor());
            hi = hi.max(pen + (bbox.x_max as f64 * scale).ceil());
        }
        pen += snap(advance * scale);
        prev = glyph;
    }
    hi = hi.max(pen);
    (lo, hi, pen)
}

/// Pair kerning between two glyphs, in font units.
///
/// DejaVu Sans carries both a legacy `kern` table and a GPOS `kern` feature with
/// the same pair values, so the simpler `kern` table reproduces what HarfBuzz
/// resolves for these labels. Cross-stream (vertical) and variable subtables are
/// skipped; the rest accumulate, per the OpenType `kern` spec.
fn kerning(face: &Face<'static>, left: ttf_parser::GlyphId, right: ttf_parser::GlyphId) -> i16 {
    let Some(table) = face.tables().kern else {
        return 0;
    };
    table
        .subtables
        .into_iter()
        .filter(|s| s.horizontal && !s.variable)
        .filter_map(|s| s.glyphs_kerning(left, right))
        .sum()
}

/// The `getBBox()` width of `text` in Open Sans at `font_size` (bold when
/// `bold`), as mermaid's `calculateTextDimensions` reads it.
///
/// Unlike DejaVu Sans (see [`measure_width_hinted`]), Open Sans keeps its
/// fractional advances there (it is hinted by ttfautohint, whose light
/// hinting leaves them alone); the ink at the ends counts as in
/// [`measure_width`]. Fitted against 114 widths the oracle reports, this
/// misses 6, each by a pixel: Chromium's advances for a few glyphs (`w`,
/// `y`, `r`) run a hundredth of a pixel or so past the font's.
pub fn open_sans_width(text: &str, font_size: f64, bold: bool) -> f64 {
    measure(open_sans_face(bold), text, font_size, false)
}

/// The `getBBox()` height of a row of Open Sans text at `font_size`: the
/// font's ascent and descent, each rounded to a whole pixel (17 + 5 = 22px
/// at 16px).
pub fn open_sans_row_height(font_size: f64, bold: bool) -> f64 {
    let face = open_sans_face(bold);
    let scale = font_size / face.units_per_em() as f64;
    (face.ascender() as f64 * scale).round() + (-(face.descender() as f64) * scale).round()
}

/// mermaid's default flowchart label wrapping width (config `wrappingWidth`).
pub const WRAP_WIDTH: f64 = 200.0;

/// Wrap `label` into lines of words. Explicit newlines are honoured as forced
/// line breaks; within each segment, words are greedily wrapped so each line's
/// measured width stays within `max_width` (matching mermaid). A single word
/// wider than `max_width` occupies its own line. Returns lines, each a list of
/// words (without inter-word spaces); blank segments are dropped.
pub fn wrap_label(label: &str, max_width: f64, font_size: f64) -> Vec<Vec<String>> {
    wrap_with(label, max_width, &|t| measure_width(t, font_size))
}

/// Like [`wrap_label`], fitting lines by their advance width (SVG
/// `getComputedTextLength`, which mermaid's SVG-label `createText` checks)
/// rather than their bounding box, so ink overhanging the ends (a leading
/// `T`) does not push a line over.
pub fn wrap_label_advance(label: &str, max_width: f64, font_size: f64) -> Vec<Vec<String>> {
    wrap_with(label, max_width, &|t| advance_width(t, font_size))
}

/// What a canvas's `measureText(text).width` reports for `text` in DejaVu
/// Serif at `font_size`: the advance, kerning and ligatures included.
pub fn serif_advance_width(text: &str, font_size: f64) -> f64 {
    extent(serif_face(), text, font_size, false).2
}

/// The advance width of `text`: the pen's travel, kerning included.
pub fn advance_width(text: &str, font_size: f64) -> f64 {
    extent(face(), text, font_size, false).2
}

/// `getComputedTextLength()` of `text` at `font_size` in an SVG drawn at
/// `scale` (its screen pixels per user unit), as Chromium reports it.
///
/// Chromium shapes SVG text at its on-screen size and divides the result
/// back, so the scale shows through the rounding along the way: Blink floors
/// the screen font size to 1/100px (`FontDescription::EffectiveFontSize`),
/// Skia hands FreeType that size truncated to 26.6 fixed point, the run's
/// advance is rounded up to 1/64px, and the division is in single
/// precision. At a scale of 1 and a whole-pixel size this is just the
/// advance rounded up to 1/64px.
pub fn computed_text_length(text: &str, font_size: f64, bold: bool, scale: f32) -> f64 {
    let advance = advance_width_styled(text, screen_font_size(font_size, scale), bold);
    (((advance * 64.0).ceil() / 64.0) as f32 / scale) as f64
}

/// The size FreeType shapes `font_size` text at in an SVG drawn at `scale`
/// (see [`computed_text_length`]), in screen pixels.
fn screen_font_size(font_size: f64, scale: f32) -> f64 {
    let screen = font_size as f32 * scale;
    let effective = (screen * 100.0).floor() / 100.0;
    (effective * 64.0) as i32 as f64 / 64.0
}

/// The box Chromium's `getBBox` gives `text` drawn with
/// `dominant-baseline: middle` at `font_size` in an SVG drawn at `scale`, as
/// `(left, right, above, below)` relative to the text's start and its `y`.
///
/// The row is the screen font's ascent and descent, each rounded to a whole
/// pixel, with the alphabetic baseline half the (rounded) x-height below
/// `y`; sideways it is the advance unioned with the glyphs' grid-fitted ink.
pub fn svg_middle_text_box(
    text: &str,
    font_size: f64,
    bold: bool,
    scale: f32,
) -> (f64, f64, f64, f64) {
    let f = if bold { bold_face() } else { face() };
    let size = screen_font_size(font_size, scale);
    let em = f.units_per_em() as f64;
    let ascent = (f.ascender() as f64 * size / em).round();
    let descent = (-(f.descender() as f64) * size / em).round();
    // DejaVu's OS/2 table predates `sxHeight`, so Skia takes the x-height
    // from the `x` glyph's top.
    let x_units = f.x_height().map(f64::from).or_else(|| {
        let g = f.glyph_index('x')?;
        Some(f64::from(f.glyph_bounding_box(g)?.y_max))
    });
    let x_height = (x_units.unwrap_or(0.0) * size / em).round();
    let (l, r, pen) = extent(f, text, size, false);
    let right = (r.max(pen) * 64.0).ceil() / 64.0;
    let unscale = |v: f64| (v as f32 / scale) as f64;
    (
        unscale(l.min(0.0)),
        unscale(right),
        unscale(ascent - x_height / 2.0),
        unscale(descent + x_height / 2.0),
    )
}

/// The font's x-height at `font_size`, rounded to a whole pixel as Skia
/// reports it (9px at 16px): what Chromium resolves CSS `ex` units with.
pub fn x_height(font_size: f64) -> f64 {
    let f = face();
    let em = f.units_per_em() as f64;
    // DejaVu's OS/2 table predates `sxHeight`, so Skia takes the x-height
    // from the `x` glyph's top.
    let x_units = f.x_height().map(f64::from).or_else(|| {
        let g = f.glyph_index('x')?;
        Some(f64::from(f.glyph_bounding_box(g)?.y_max))
    });
    (x_units.unwrap_or(0.0) * font_size / em).round()
}

/// Like [`advance_width`], in the bold face when `bold`.
pub fn advance_width_styled(text: &str, font_size: f64, bold: bool) -> f64 {
    let f = if bold { bold_face() } else { face() };
    extent(f, text, font_size, false).2
}

fn wrap_with(label: &str, max_width: f64, measure: &dyn Fn(&str) -> f64) -> Vec<Vec<String>> {
    let mut lines: Vec<Vec<String>> = Vec::new();
    let label = replace_br(label);
    for segment in label.split('\n') {
        let mut cur: Vec<String> = Vec::new();
        for word in segment.split_whitespace() {
            let candidate = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", cur.join(" "), word)
            };
            if measure(&candidate) <= max_width {
                cur.push(word.to_string());
                continue;
            }
            // The word doesn't fit on the current line: flush it first.
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            // A word longer than the whole line is broken at character level
            // (matching mermaid); the last chunk stays open for following words.
            if measure(word) > max_width {
                let mut chunks = break_word(word, max_width, measure);
                let last = chunks.pop().unwrap_or_default();
                for chunk in chunks {
                    lines.push(vec![chunk]);
                }
                cur.push(last);
            } else {
                cur.push(word.to_string());
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

/// Break a single over-long word into consecutive character chunks that each fit
/// within `max_width` (mermaid's break-word behaviour for unbreakable tokens).
fn break_word(word: &str, max_width: f64, measure: &dyn Fn(&str) -> f64) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut cur = String::new();
    for ch in word.chars() {
        if !cur.is_empty() && measure(&format!("{cur}{ch}")) > max_width {
            chunks.push(std::mem::take(&mut cur));
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
}

/// `<br>` in its spellings (`lineBreakRegex`, `/<br\s*\/?>/gi`): the
/// length of the one `s` starts with.
fn line_break(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 3 || !b[0..3].eq_ignore_ascii_case(b"<br") {
        return None;
    }
    let mut i = 3;
    while i < b.len() && (b[i] as char).is_ascii_whitespace() {
        i += 1;
    }
    if b.get(i) == Some(&b'/') {
        i += 1;
    }
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

/// `text.split(common.lineBreakRegex)`.
pub(crate) fn split_breaks(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < text.len() {
        if let Some(n) = line_break(&text[i..]) {
            out.push(&text[start..i]);
            i += n;
            start = i;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(&text[start..]);
    out
}

/// mermaid's `breakString`: a word too wide for `max` cut into hyphenated pieces.
fn break_string(word: &str, max: f64, width: &dyn Fn(&str) -> f64) -> (Vec<String>, String) {
    let chars: Vec<char> = word.chars().collect();
    let mut lines = Vec::new();
    let mut current = String::new();
    for (i, c) in chars.iter().enumerate() {
        let next = format!("{current}{c}");
        if width(&next) >= max {
            lines.push(if i + 1 == chars.len() {
                next
            } else {
                format!("{next}-")
            });
            current.clear();
        } else {
            current = next;
        }
    }
    (lines, current)
}

/// mermaid's `wrapLabel`, which sequence and C4 diagrams use: the words of
/// `label` packed into lines under `max` by the `width` of each, a word that is
/// too wide by itself being cut with hyphens. A label with a `<br>` in it is
/// only split there.
///
/// The space after a word does not count, as Chromium drops it, so a line can
/// come out wider than `max` by up to one space.
pub(crate) fn wrap_label_hyphenated(
    label: &str,
    max: f64,
    width: &dyn Fn(&str) -> f64,
) -> Vec<String> {
    let rows = split_breaks(label);
    if label.is_empty() || rows.len() > 1 {
        return rows.into_iter().map(str::to_string).collect();
    }
    let words: Vec<&str> = label.split(' ').filter(|w| !w.is_empty()).collect();
    let mut completed: Vec<String> = Vec::new();
    let mut next = String::new();
    for (i, word) in words.iter().enumerate() {
        let word_length = width(&format!("{word} "));
        let next_length = width(&next);
        if word_length > max {
            let (pieces, remaining) = break_string(word, max, width);
            completed.push(std::mem::take(&mut next));
            completed.extend(pieces);
            next = remaining;
        } else if next_length + word_length >= max {
            completed.push(std::mem::replace(&mut next, word.to_string()));
        } else if next.is_empty() {
            next = word.to_string();
        } else {
            next = format!("{next} {word}");
        }
        if i + 1 == words.len() {
            completed.push(next.clone());
        }
    }
    completed.retain(|l| !l.is_empty());
    completed
}

/// Replace the `#name;` escapes in `text` with the placeholders mermaid's
/// `encodeEntities` puts there before it parses a diagram. It measures labels
/// with these still in them.
pub(crate) fn encode_placeholders(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('#') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let name_len = after
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map(|(j, _)| j)
            .unwrap_or(after.len());
        if name_len > 0 && after[name_len..].starts_with(';') {
            let name = &after[..name_len];
            let digits = name.trim_start_matches('+');
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                out.push_str("\u{fb02}\u{b0}\u{b0}");
            } else {
                out.push_str("\u{fb02}\u{b0}");
            }
            out.push_str(name);
            out.push_str("\u{b6}\u{df}");
            rest = &after[name_len + 1..];
        } else {
            out.push('#');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Replace HTML line breaks (`<br>`, `<br/>`, `<br />`, any case) with `\n` so
/// they act as forced line breaks, matching mermaid's label handling.
pub(crate) fn replace_br(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        if lower[i..].starts_with("<br") {
            // Must be a real <br…> tag: after "br" comes `>`, `/`, or whitespace.
            let after = &lower[i + 3..];
            let is_tag = after.starts_with('>')
                || after.starts_with('/')
                || after.starts_with(char::is_whitespace);
            if is_tag {
                if let Some(gt) = s[i..].find('>') {
                    out.push('\n');
                    i += gt + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Measured width of a wrapped line (its words joined by single spaces).
pub fn line_width(words: &[String], font_size: f64) -> f64 {
    measure_width(&words.join(" "), font_size)
}

/// Decode mermaid's `#…;` entity escapes in label text (`#lt;`→`<`,
/// `#gt;`→`>`, `#quot;`→`"`, `#amp;`→`&`, named HTML entities, and numeric
/// `#NNN;` base-10 char codes). Unknown codes are left as-is. mermaid lets
/// authors escape characters this way (e.g. `#quot;`, `#35;` for `#`).
pub fn decode_entities(s: &str) -> String {
    if !s.contains('#') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if bytes[i] == b'#' {
            // Find the terminating `;` within a short window.
            if let Some(rel) = s[i + 1..].find(';') {
                let code = &s[i + 1..i + 1 + rel];
                if let Some(c) = entity_char(code) {
                    out.push(c);
                    i += 1 + rel + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Decode HTML character references (`&lt;`, `&amp;`, `&#60;`, `&#x3c;`, …)
/// as a browser does when text is set as HTML. Unknown references are kept.
pub fn decode_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let decoded = rest[1..].find(';').and_then(|end| {
            let body = &rest[1..1 + end];
            let c = match body.strip_prefix('#') {
                Some(hex) if hex.starts_with(['x', 'X']) => u32::from_str_radix(&hex[1..], 16)
                    .ok()
                    .and_then(char::from_u32),
                Some(dec) => dec.parse::<u32>().ok().and_then(char::from_u32),
                None if body.chars().all(|c| c.is_ascii_alphanumeric()) => entity_char(body),
                None => None,
            }?;
            Some((c, end + 2))
        });
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Resolve a mermaid entity body (without the `#`/`;`) to a character.
fn entity_char(code: &str) -> Option<char> {
    if let Ok(n) = code.parse::<u32>() {
        return char::from_u32(n); // base-10 numeric, e.g. `#35;` -> '#'
    }
    Some(match code {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "semi" => ';',
        "percnt" => '%',
        "infin" => '∞',
        "colon" => ':',
        "nbsp" => ' ',
        "hash" | "num" => '#',
        "equals" => '=',
        _ => return None,
    })
}

/// The font's ascent and descent at `font_size`, each rounded to a whole
/// pixel the way Chromium's `getBBox` reports a text row (15 + 4 = 19px at
/// 16px, 9 + 2 = 11px at 10px).
pub fn ascent_descent(font_size: f64) -> (f64, f64) {
    let face = face();
    let scale = font_size / face.units_per_em() as f64;
    (
        (face.ascender() as f64 * scale).round(),
        (-(face.descender() as f64) * scale).round(),
    )
}

/// Line height in px at `font_size`, from the font's ascent/descent/line-gap.
pub fn line_height(font_size: f64) -> f64 {
    let face = face();
    let scale = font_size / face.units_per_em() as f64;
    let h = face.ascender() as f64 - face.descender() as f64 + face.line_gap() as f64;
    h * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_font_from_css() {
        let of = |family, size| Font { family, size };
        let default = "\"trebuchet ms\", verdana, arial, sans-serif";
        for (family, size, want) in [
            (default, "16px", Font::default()),
            ("Fira Code, monospace", "24px", of(Family::Mono, 24.0)),
            ("'Open Sans'", "12pt", of(Family::OpenSans, 16.0)),
            ("Cantarell", "20", Font::default()),
            ("", "", Font::default()),
            ("DejaVu Sans Mono", "1.5em", of(Family::Mono, 24.0)),
        ] {
            assert_eq!(Font::from_css(family, size), want, "{family} {size}");
        }
    }

    #[test]
    fn resolves_nested_font_sizes() {
        let font = Font::from_css("serif", "20px");
        for (css, px) in [
            ("11.5px", 11.5),
            ("1.5em", 30.0),
            ("1.5rem", 24.0),
            (" 80% ", 16.0),
            ("Small", 13.0),
            ("30", 20.0),
            ("-1em", 20.0),
            ("", 20.0),
        ] {
            assert_eq!(font.sized(css), Font { size: px, ..font }, "{css}");
        }
    }

    #[test]
    fn descenders_reach_below_the_box_only_when_mermaid_says_so() {
        let of = |family, size| Font { family, size };
        for (font, text, want) in [
            (Font::default(), "a_b", 1.0),
            (Font::default(), "gjpqy", 0.0),
            (of(Family::Serif, 16.0), "gjy_|", 0.0),
            (of(Family::Serif, 14.0), "gjy", 0.0),
            (of(Family::Serif, 14.0), "a_b", 1.0),
            (of(Family::Serif, 18.0), "gjy", 0.0),
            (of(Family::Sans, 18.0), "gjpqy", 0.0),
            (of(Family::Sans, 20.0), "a_b", 0.0),
            (of(Family::OpenSans, 18.0), "gjy_|", 0.0),
            (of(Family::Mono, 20.0), "a_b", 0.0),
        ] {
            assert_eq!(font.descent_overflow(text), want, "{font:?} {text}");
        }
    }

    #[test]
    fn default_font_measures_as_the_free_functions_do() {
        let f = Font::default();
        assert_eq!(f.width("Start here"), measure_width("Start here", 16.0));
        assert_eq!(f.block_height(1), 19.0);
        assert_eq!(f.block_height(2), 19.0 + 17.6);
    }

    #[test]
    fn wraps_with_hyphens_as_mermaid_does() {
        let wrap = |s: &str, max: f64| wrap_label_hyphenated(s, max, &|t| t.len() as f64);
        assert_eq!(wrap("one two three", 100.0), ["one two three"]);
        assert_eq!(wrap("a<br/>b c<br>", 1.0), ["a", "b c", ""]);
        assert_eq!(wrap("to abcdefgh x", 4.0), ["to", "abcd-", "efgh", "x"]);
        assert_eq!(wrap("", 4.0), [""]);
    }

    #[test]
    fn encodes_entity_escapes() {
        assert_eq!(
            encode_placeholders("#lt; #35; #no # x;"),
            "\u{fb02}\u{b0}lt\u{b6}\u{df} \u{fb02}\u{b0}\u{b0}35\u{b6}\u{df} #no # x;"
        );
    }

    #[test]
    fn wraps_to_width_and_splits_words() {
        // A short label stays on one line, one word per token.
        let one = wrap_label("Is it ready?", WRAP_WIDTH, 16.0);
        assert_eq!(one, vec![vec!["Is", "it", "ready?"]]);
        // A long label wraps into multiple lines, each within the width.
        let many = wrap_label(
            "This is a fairly long label that should wrap",
            WRAP_WIDTH,
            16.0,
        );
        assert!(many.len() >= 2, "expected wrapping, got {many:?}");
        for line in &many {
            assert!(line_width(line, 16.0) <= WRAP_WIDTH || line.len() == 1);
        }
    }

    #[test]
    fn widths_are_positive_and_ordered() {
        let a = measure_width("i", 16.0);
        let b = measure_width("W", 16.0);
        assert!(a > 0.0 && b > a, "expected W wider than i: {a} vs {b}");
        // Only a full descender reaches out of its row.
        for size in [8.0, 10.0, 16.0, 19.0, 30.0] {
            assert_eq!(descent_overflow("gypjç", size), 0.0, "{size}");
        }
        assert_eq!(descent_overflow("a_b", 16.0), 1.0);
        // Empty string measures to zero.
        assert_eq!(measure_width("", 16.0), 0.0);
    }
}

#[cfg(test)]
mod decode_tests {
    #[test]
    fn decodes_html_entities() {
        assert_eq!(
            super::decode_html_entities("&lt;&lt;interface&gt;&gt; &#35;&#x41; &bogus; a&b"),
            "<<interface>> #A &bogus; a&b"
        );
    }

    #[test]
    fn bold_lines_measure_like_the_oracle() {
        for (text, size) in [
            ("<b>E0</b>", (104.0, 19.0)),
            ("<b>CartUI</b>", (139.0, 19.0)),
            ("n_n", (31.0, 19.0)),
            ("n|n", (29.0, 20.0)),
            ("", (0.0, 19.0)),
        ] {
            assert_eq!(super::bold_line_size(text, 16.0), size, "{text}");
        }
    }

    #[test]
    fn decodes_mermaid_entities() {
        assert_eq!(super::decode_entities("using #lt;br#gt;"), "using <br>");
        assert_eq!(super::decode_entities("#35;x#quot;"), "#x\"");
        assert_eq!(super::decode_entities("plain"), "plain");
    }
}

/// The furthest below the baseline, in em, that a glyph can reach without
/// counting as one of the font's full descenders (see [`descent_overflow`]).
const ORDINARY_DESCENT: f64 = 3.5 / 16.0;

/// How far the ink of `text` reaches below the row box mermaid's `getBBox`
/// gives a label (19px at 16px: the rounded 15px ascent plus 4px descent), in
/// whole pixels.
///
/// Chromium unions the line box with the glyphs' rasterised bounds, which
/// carry about half a pixel of antialiasing margin. Ordinary descenders
/// (`g`, `p`: 3.3px) stay inside the descent at every size; a glyph reaching
/// the font's full descender (`_`, `|`: 3.77px) pokes a pixel out, so a label
/// ending in such a row measures 20px rather than 19px. (At other sizes whether
/// it does depends on the font's hinting, which this does not model.)
pub fn descent_overflow(text: &str, font_size: f64) -> f64 {
    overflow(face(), text, font_size, 0.5, ORDINARY_DESCENT)
}

fn overflow(face: &Face, text: &str, font_size: f64, margin: f64, ordinary: f64) -> f64 {
    let scale = font_size / face.units_per_em() as f64;
    let descent = (-(face.descender() as f64) * scale).round();
    text.chars()
        .filter_map(|ch| face.glyph_index(ch))
        .filter_map(|g| face.glyph_bounding_box(g))
        .map(|b| -(b.y_min as f64))
        .filter(|depth| *depth > ordinary * face.units_per_em() as f64)
        .map(|depth| ((depth * scale + margin).ceil() - descent).max(0.0))
        .fold(0.0, f64::max)
}

#[cfg(test)]
mod open_sans_tests {
    use super::*;

    #[test]
    fn open_sans_measures_like_the_oracle() {
        // Widths the oracle's C4 diagrams imply, once rounded.
        for (t, size, w) in [
            ("«person»", 12.0, 51.0),
            ("«external_system»", 12.0, 103.0),
            ("Uses", 12.0, 27.0),
            ("«system»", 12.0, 52.0),
            (
                "A customer of the bank, with personal bank accounts.",
                14.0,
                350.0,
            ),
            (
                "The internal Microsoft Exchange e-mail system.",
                14.0,
                307.0,
            ),
        ] {
            assert_eq!(open_sans_width(t, size, false).round(), w, "{t:?}");
        }
        assert_eq!(open_sans_row_height(16.0, true), 22.0);
        assert_eq!(open_sans_row_height(14.0, false), 19.0);
        assert_eq!(open_sans_row_height(12.0, false), 17.0);
    }
}
