//! The colour arithmetic mermaid derives its theme variables with: a port of
//! the parts of [khroma](https://github.com/fabiospampinato/khroma) 2.1 its
//! theme classes call (`adjust`, `darken`, `lighten`, `invert`, `rgba`).
//!
//! The results are strings in the form khroma writes them, so a derived
//! colour is the one mermaid puts into its stylesheet, digit for digit: `hsl()`
//! once a hue, saturation or lightness was changed, else `#rrggbb` when the
//! channels are whole numbers and `rgb()` when they are not.
//!
//! khroma throws on a colour it cannot parse, and mermaid then draws nothing.
//! Here such a colour is passed through unchanged.

/// A parsed colour, in the space it was written in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Color {
    Rgb([f64; 3], f64),
    Hsl([f64; 3], f64),
}

impl Color {
    fn parse(s: &str) -> Option<Color> {
        parse_hex(s)
            .or_else(|| parse_rgb(s))
            .or_else(|| parse_hsl(s))
            .or_else(|| keyword(s))
    }

    fn rgb(self) -> ([f64; 3], f64) {
        match self {
            Color::Rgb(c, a) => (c, a),
            Color::Hsl(c, a) => (hsl_to_rgb(c), a),
        }
    }

    fn hsl(self) -> ([f64; 3], f64) {
        match self {
            Color::Rgb(c, a) => (rgb_to_hsl(c), a),
            Color::Hsl(c, a) => (c, a),
        }
    }

    fn write(self) -> String {
        match self {
            Color::Hsl([h, s, l], a) => {
                let (h, s, l) = (num(h), num(s), num(l));
                if a < 1.0 {
                    format!("hsla({h}, {s}%, {l}%, {a})")
                } else {
                    format!("hsl({h}, {s}%, {l}%)")
                }
            }
            Color::Rgb([r, g, b], a) if a < 1.0 => {
                format!("rgba({}, {}, {}, {})", num(r), num(g), num(b), num(a))
            }
            Color::Rgb(c, _) if c.iter().all(|v| v.fract() == 0.0) => {
                format!("#{:02x}{:02x}{:02x}", c[0] as u8, c[1] as u8, c[2] as u8)
            }
            Color::Rgb([r, g, b], _) => format!("rgb({}, {}, {})", num(r), num(g), num(b)),
        }
    }
}

/// khroma's `adjust(color, {h, s, l})`.
pub(crate) fn adjust(color: &str, dh: f64, ds: f64, dl: f64) -> String {
    let Some(c) = Color::parse(color) else {
        return color.to_string();
    };
    let ([h, s, l], a) = c.hsl();
    let hue = if dh == 0.0 { h } else { (h + dh) % 360.0 };
    Color::Hsl(
        [hue, (s + ds).clamp(0.0, 100.0), (l + dl).clamp(0.0, 100.0)],
        a,
    )
    .write()
}

/// khroma's `adjust(color, {r, g, b})`.
pub(crate) fn adjust_rgb(color: &str, by: [f64; 3]) -> String {
    let Some(c) = Color::parse(color) else {
        return color.to_string();
    };
    let (c, a) = c.rgb();
    let c = std::array::from_fn(|i| (c[i] + by[i]).clamp(0.0, 255.0));
    Color::Rgb(c, a).write()
}

/// khroma's `lighten` (`darken` with a negative `amount`). A colour it leaves
/// as it was, already white or black, keeps its spelling.
pub(crate) fn lighten(color: &str, amount: f64) -> String {
    let Some(c) = Color::parse(color) else {
        return color.to_string();
    };
    let ([h, s, l], a) = c.hsl();
    let next = (l + amount).clamp(0.0, 100.0);
    if next == l {
        return color.to_string();
    }
    Color::Hsl([h, s, next], a).write()
}

/// khroma's `transparentize`.
pub(crate) fn transparentize(color: &str, amount: f64) -> String {
    let (c, a) = match Color::parse(color) {
        Some(c) => (c, c.rgb().1),
        None => return color.to_string(),
    };
    let next = (a - amount).clamp(0.0, 1.0);
    if next == a {
        return color.to_string();
    }
    match c {
        Color::Rgb(c, _) => Color::Rgb(c, next),
        Color::Hsl(c, _) => Color::Hsl(c, next),
    }
    .write()
}

/// khroma's `isDark`: whether the relative luminance is under a half.
pub(crate) fn is_dark(color: &str) -> bool {
    let Some(c) = Color::parse(color) else {
        return false;
    };
    let [r, g, b] = c.rgb().0.map(|v| {
        let n = v / 255.0;
        if n > 0.03928 {
            ((n + 0.055) / 1.055).powf(2.4)
        } else {
            n / 12.92
        }
    });
    round10(0.2126 * r + 0.7152 * g + 0.0722 * b) < 0.5
}

/// Whether `color` is written in a form this module reads.
pub(crate) fn is_color(color: &str) -> bool {
    Color::parse(color).is_some()
}

/// khroma's `invert`.
pub(crate) fn invert(color: &str) -> String {
    match Color::parse(color) {
        Some(c) => {
            let (rgb, a) = c.rgb();
            Color::Rgb(rgb.map(|v| (255.0 - v).clamp(0.0, 255.0)), a).write()
        }
        None => color.to_string(),
    }
}

/// `color` with its alpha replaced, as mermaid's flowchart `fade` writes it.
pub(crate) fn fade(color: &str, alpha: f64) -> String {
    match Color::parse(color) {
        Some(c) => Color::Rgb(c.rgb().0.map(round10), alpha).write(),
        None => color.to_string(),
    }
}

/// `color` the way a browser serialises it in an inline `style`: `rgb(r, g,
/// b)` or `rgba(…)` with whole channels. Names stay names.
pub(crate) fn css_serialize(color: &str) -> String {
    let c = parse_hex(color)
        .or_else(|| parse_rgb(color))
        .or_else(|| parse_hsl(color));
    let Some(c) = c else {
        return color.to_ascii_lowercase();
    };
    let ([r, g, b], a) = c.rgb();
    // Computed colours are often exactly halfway (221.5), give or take the
    // arithmetic's error; the browser rounds those up.
    let [r, g, b] = [r, g, b].map(|v| (v + 1e-6).round());
    if a < 1.0 {
        // The shortest of two or three decimals that keeps the 8-bit alpha.
        let byte = (a * 255.0).round();
        let two = (a * 100.0).round() / 100.0;
        let shown = if (two * 255.0).round() == byte {
            two
        } else {
            (a * 1000.0).round() / 1000.0
        };
        format!("rgba({r}, {g}, {b}, {shown})")
    } else {
        format!("rgb({r}, {g}, {b})")
    }
}

/// khroma rounds to ten decimals, halves up as `Math.round` does.
fn round10(v: f64) -> f64 {
    (v * 1e10 + 0.5).floor() / 1e10
}

fn num(v: f64) -> f64 {
    round10(v) + 0.0
}

fn parse_hex(s: &str) -> Option<Color> {
    let h = s.strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digits: Vec<f64> = h
        .chars()
        .filter_map(|c| c.to_digit(16))
        .map(f64::from)
        .collect();
    let v: Vec<f64> = match digits.len() {
        3 | 4 => digits.iter().map(|d| d * 17.0).collect(),
        6 | 8 => digits.chunks(2).map(|p| p[0] * 16.0 + p[1]).collect(),
        _ => return None,
    };
    let a = v.get(3).map_or(1.0, |a| a / 255.0);
    Some(Color::Rgb([v[0], v[1], v[2]], a))
}

/// The arguments of `name(…)` or `namea(…)`, separated by commas, spaces or
/// a slash.
fn args<'a>(s: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let open = s.find('(')?;
    let f = s[..open].to_ascii_lowercase();
    if f != name && f.strip_suffix('a') != Some(name) {
        return None;
    }
    let v: Vec<&str> = s[open + 1..]
        .strip_suffix(')')?
        .split([',', '/', ' '])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    (v.len() == 3 || v.len() == 4).then_some(v)
}

/// A number, or a percentage scaled so that 100% is `full`.
fn number(s: &str, full: f64) -> Option<f64> {
    match s.strip_suffix('%') {
        Some(p) => Some(p.parse::<f64>().ok()? * full / 100.0),
        None => s.parse().ok(),
    }
}

fn alpha(s: Option<&&str>) -> Option<f64> {
    s.map_or(Some(1.0), |a| Some(number(a, 1.0)?.clamp(0.0, 1.0)))
}

fn parse_rgb(s: &str) -> Option<Color> {
    let v = args(s, "rgb")?;
    let c = |i: usize| Some(number(v[i], 255.0)?.clamp(0.0, 255.0));
    Some(Color::Rgb([c(0)?, c(1)?, c(2)?], alpha(v.get(3))?))
}

fn parse_hsl(s: &str) -> Option<Color> {
    let v = args(s, "hsl")?;
    let hue = [
        ("deg", 1.0),
        ("grad", 0.9),
        ("rad", 180.0 / std::f64::consts::PI),
        ("turn", 360.0),
    ]
    .iter()
    .find_map(|(unit, k)| Some(v[0].strip_suffix(unit)?.parse::<f64>().ok()? * k))
    .or_else(|| v[0].parse().ok())?;
    let pct = |i: usize| {
        Some(
            v[i].strip_suffix('%')?
                .parse::<f64>()
                .ok()?
                .clamp(0.0, 100.0),
        )
    };
    Some(Color::Hsl(
        [hue % 360.0, pct(1)?, pct(2)?],
        alpha(v.get(3))?,
    ))
}

fn hsl_to_rgb([h, s, l]: [f64; 3]) -> [f64; 3] {
    if s == 0.0 {
        return [l * 2.55; 3];
    }
    let (h, s, l) = (h / 360.0, s / 100.0, l / 100.0);
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        (l + s) - (l * s)
    };
    let p = 2.0 * l - q;
    let channel = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 1.0 / 2.0 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [h + 1.0 / 3.0, h, h - 1.0 / 3.0].map(|t| channel(t) * 255.0)
}

fn rgb_to_hsl(c: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = c.map(|v| v / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if max == min {
        return [0.0, 0.0, l * 100.0];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s * 100.0, l * 100.0]
}

/// The CSS colour names, as khroma lists them.
#[rustfmt::skip]
const KEYWORDS: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff), ("beige", 0xf5f5dc), ("bisque", 0xffe4c4),
    ("black", 0x000000), ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00), ("chocolate", 0xd2691e),
    ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c), ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9), ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f), ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080),
    ("green", 0x008000), ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c), ("indigo", 0x4b0082), ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90), ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("lime", 0x00ff00),
    ("limegreen", 0x32cd32), ("linen", 0xfaf0e6), ("magenta", 0xff00ff), ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371), ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc), ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead), ("navy", 0x000080), ("oldlace", 0xfdf5e6),
    ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("orange", 0xffa500), ("orangered", 0xff4500),
    ("orchid", 0xda70d6), ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093), ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb), ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399),
    ("red", 0xff0000), ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513), ("salmon", 0xfa8072), ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee), ("sienna", 0xa0522d), ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd), ("slategray", 0x708090),
    ("slategrey", 0x708090), ("snow", 0xfffafa), ("springgreen", 0x00ff7f), ("tan", 0xd2b48c),
    ("teal", 0x008080), ("thistle", 0xd8bfd8), ("turquoise", 0x40e0d0), ("violet", 0xee82ee),
    ("wheat", 0xf5deb3), ("white", 0xffffff), ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

fn keyword(s: &str) -> Option<Color> {
    let s = s.to_ascii_lowercase();
    if s == "transparent" {
        return Some(Color::Rgb([0.0; 3], 0.0));
    }
    let (_, v) = KEYWORDS.iter().find(|(name, _)| *name == s)?;
    let [_, r, g, b] = v.to_be_bytes().map(f64::from);
    Some(Color::Rgb([r, g, b], 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_colours_as_khroma_does() {
        assert_eq!(
            adjust("#fff4dd", -120.0, 0.0, 0.0),
            "hsl(-79.4117647059, 100%, 93.3333333333%)"
        );
        assert_eq!(invert("#f4f4f4"), "#0b0b0b");
        assert_eq!(
            invert("hsl(220.5882352941, 100%, 98.3333333333%)"),
            "rgb(8.5000000002, 5.7500000001, 0)"
        );
        assert_eq!(lighten("white", 10.0), "white");
        assert_eq!(fade("#1d2021", 0.5), "rgba(29, 32, 33, 0.5)");
    }

    #[test]
    fn fades_and_judges_colours_as_khroma_does() {
        assert_eq!(
            transparentize("hsl(60, 100%, 63.5%)", 0.7),
            "hsla(60, 100%, 63.5%, 0.30000000000000004)"
        );
        assert_eq!(transparentize("gold", 0.7), "rgba(255, 215, 0, 0.3)");
        assert_eq!(
            transparentize("rgba(0, 0, 255, 0.5)", 0.3),
            "rgba(0, 0, 255, 0.2)"
        );
        assert!(is_dark("#333") && is_dark("red"));
        assert!(!is_dark("white") && !is_dark("#f4f4f4"));
    }

    #[test]
    fn passes_through_what_it_cannot_parse() {
        assert_eq!(lighten("var(--x)", 10.0), "var(--x)");
        assert_eq!(invert(""), "");
        assert_eq!(adjust("#12345", 1.0, 1.0, 1.0), "#12345");
    }

    #[test]
    fn serialises_inline_colours_like_a_browser() {
        assert_eq!(css_serialize("#9370DB"), "rgb(147, 112, 219)");
        assert_eq!(css_serialize("Red"), "red");
        assert_eq!(css_serialize("#ffffff80"), "rgba(255, 255, 255, 0.5)");
        assert_eq!(
            css_serialize("hsl(40.5882352941, 60%, 83.3333333333%)"),
            "rgb(238, 222, 187)"
        );
    }
}
