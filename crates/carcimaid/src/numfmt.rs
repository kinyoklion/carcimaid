//! Number formatting: d3-format's `format(specifier)` (v3, the `en-US`
//! default locale mermaid uses) and the JavaScript `Number` methods it builds
//! on (`toFixed`, `toExponential`, `toPrecision`).
//!
//! The JavaScript methods round the number's *exact* binary value, half up
//! (the spec picks the larger candidate on a tie), so they are computed from
//! the exact decimal expansion rather than with Rust's formatting, which
//! rounds ties to even.

use crate::layout::xychart::js_num;

/// The exact decimal digits of a positive finite `x` (no trailing zeros) and
/// the exponent of the first one: `x = d0.d1d2… × 10^exp`.
fn exact_digits(x: f64) -> (Vec<u8>, i32) {
    // A double's exact expansion has at most 767 significant digits.
    let s = format!("{:.800e}", x);
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let mut digits: Vec<u8> = mant
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }
    (digits, exp.parse().unwrap_or(0))
}

/// The shortest round-tripping digits of a positive finite `x`, as
/// JavaScript prints them, and the exponent of the first one.
fn shortest_digits(x: f64) -> (Vec<u8>, i32) {
    let s = format!("{:e}", x);
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let digits = mant
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    (digits, exp.parse().unwrap_or(0))
}

/// `digits` (exponent `exp`) rounded half up to `n >= 1` significant digits,
/// padded with zeros to exactly `n`.
fn round_sig(digits: &[u8], exp: i32, n: usize) -> (Vec<u8>, i32) {
    let mut out: Vec<u8> = digits.iter().copied().take(n).collect();
    out.resize(n, 0);
    let up = digits.get(n).is_some_and(|&d| d >= 5);
    if !up {
        return (out, exp);
    }
    for d in out.iter_mut().rev() {
        if *d == 9 {
            *d = 0;
        } else {
            *d += 1;
            return (out, exp);
        }
    }
    // Every digit carried: 99.9 → 100.
    out.insert(0, 1);
    out.pop();
    (out, exp + 1)
}

fn digit_string(d: &[u8]) -> String {
    d.iter().map(|&d| (b'0' + d) as char).collect()
}

/// `Number.prototype.toFixed(p)` (`p` in `0..=100`).
pub fn to_fixed(x: f64, p: usize) -> String {
    if !x.is_finite() || x.abs() >= 1e21 {
        return js_num(x);
    }
    let neg = x < 0.0;
    let a = x.abs();
    // The integer `round(a × 10^p)`, as digits.
    let int_digits: Vec<u8> = if a == 0.0 {
        vec![0]
    } else {
        let (digits, exp) = exact_digits(a);
        let keep = exp + 1 + p as i32;
        if keep < 0 {
            vec![0]
        } else if keep == 0 {
            vec![u8::from(digits[0] >= 5)]
        } else {
            let (r, e) = round_sig(&digits, exp, keep as usize);
            // A carry added a digit in front (e grew by one).
            let mut v = r;
            if e > exp {
                v.push(0);
            }
            v
        }
    };
    let mut s = digit_string(&int_digits);
    if p > 0 {
        if s.len() <= p {
            s = format!("{}{s}", "0".repeat(p + 1 - s.len()));
        }
        s.insert(s.len() - p, '.');
    }
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

fn exponential(digits: &[u8], exp: i32) -> String {
    let mut s = digit_string(&digits[..1]);
    if digits.len() > 1 {
        s.push('.');
        s.push_str(&digit_string(&digits[1..]));
    }
    let sign = if exp < 0 { '-' } else { '+' };
    format!("{s}e{sign}{}", exp.abs())
}

/// `Number.prototype.toExponential(p)`; `None` is the argument left out
/// (as many digits as it takes to round-trip).
pub fn to_exponential(x: f64, p: Option<usize>) -> String {
    if !x.is_finite() {
        return js_num(x);
    }
    let neg = x < 0.0;
    let a = x.abs();
    let s = if a == 0.0 {
        let n = p.unwrap_or(0);
        exponential(&vec![0; n + 1], 0)
    } else {
        let (digits, exp) = match p {
            Some(p) => {
                let (d, e) = exact_digits(a);
                round_sig(&d, e, p + 1)
            }
            None => shortest_digits(a),
        };
        exponential(&digits, exp)
    };
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

/// `Number.prototype.toPrecision(p)` (`p` in `1..=100`).
pub fn to_precision(x: f64, p: usize) -> String {
    if !x.is_finite() {
        return js_num(x);
    }
    let neg = x < 0.0;
    let a = x.abs();
    let s = if a == 0.0 {
        if p > 1 {
            format!("0.{}", "0".repeat(p - 1))
        } else {
            "0".to_string()
        }
    } else {
        let (d, e) = exact_digits(a);
        let (digits, exp) = round_sig(&d, e, p);
        let ds = digit_string(&digits);
        if exp < -6 || exp >= p as i32 {
            exponential(&digits, exp)
        } else if exp == p as i32 - 1 {
            ds
        } else if exp >= 0 {
            let k = exp as usize + 1;
            format!("{}.{}", &ds[..k], &ds[k..])
        } else {
            format!("0.{}{ds}", "0".repeat((-(exp + 1)) as usize))
        }
    };
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

/// `Math.round(x).toString(radix)` for the integer types (`b`, `o`, `x`).
fn radix_string(x: f64, radix: u32) -> String {
    let r = (x + 0.5).floor();
    if !r.is_finite() || r.abs() >= 2f64.powi(64) {
        return js_num(r);
    }
    let mut n = r.abs() as u64;
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(std::char::from_digit((n % radix as u64) as u32, radix).unwrap_or('0'));
        n /= radix as u64;
    }
    if r < 0.0 {
        out.push('-');
    }
    out.iter().rev().collect()
}

/// d3-format's `formatDecimalParts`: the significant digits and exponent of
/// `x` at `p` significant digits (`None`: as many as round-trip).
fn decimal_parts(x: f64, p: Option<usize>) -> Option<(String, i32)> {
    if !x.is_finite() || x == 0.0 {
        return None;
    }
    let s = to_exponential(x, p.map(|p| p.saturating_sub(1)));
    let i = s.find('e')?;
    let coefficient = &s[..i];
    let c = if coefficient.len() > 1 {
        format!("{}{}", &coefficient[..1], &coefficient[2..])
    } else {
        coefficient.to_string()
    };
    Some((c, s[i + 1..].parse().ok()?))
}

/// d3-format's `formatRounded`.
fn format_rounded(x: f64, p: usize) -> String {
    let Some((c, e)) = decimal_parts(x, Some(p)) else {
        return js_num(x);
    };
    if e < 0 {
        format!("0.{}{c}", "0".repeat((-e - 1) as usize))
    } else if c.len() as i32 > e + 1 {
        format!("{}.{}", &c[..(e + 1) as usize], &c[(e + 1) as usize..])
    } else {
        format!("{c}{}", "0".repeat((e + 1) as usize - c.len()))
    }
}

/// d3-format's `formatPrefixAuto`: the digits and the SI prefix exponent.
fn format_prefix_auto(x: f64, p: usize) -> (String, Option<i32>) {
    let Some((c, e)) = decimal_parts(x, Some(p)) else {
        return (to_precision(x, p), None);
    };
    let pe = (e as f64 / 3.0).floor().clamp(-8.0, 8.0) as i32 * 3;
    let i = e - pe + 1;
    let n = c.len() as i32;
    let s = if i == n {
        c
    } else if i > n {
        format!("{c}{}", "0".repeat((i - n) as usize))
    } else if i > 0 {
        format!("{}.{}", &c[..i as usize], &c[i as usize..])
    } else {
        let more = decimal_parts(x, Some((p as i32 + i - 1).max(0) as usize))
            .map(|(c, _)| c)
            .unwrap_or_default();
        format!("0.{}{more}", "0".repeat((-i) as usize))
    };
    (s, Some(pe))
}

/// d3-format's `formatTrim`: drop insignificant trailing zeros (`1.2000k` →
/// `1.2k`).
fn format_trim(s: &str) -> String {
    let b = s.as_bytes();
    let (mut i0, mut i1): (isize, isize) = (-1, 0);
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'.' => {
                i0 = i as isize;
                i1 = i as isize;
            }
            b'0' => {
                if i0 == 0 {
                    i0 = i as isize;
                }
                i1 = i as isize;
            }
            c => {
                if !(b'1'..=b'9').contains(&c) {
                    break;
                }
                if i0 > 0 {
                    i0 = 0;
                }
            }
        }
        i += 1;
    }
    if i0 > 0 {
        format!("{}{}", &s[..i0 as usize], &s[(i1 + 1) as usize..])
    } else {
        s.to_string()
    }
}

/// d3-format's `formatGroup` for the `en-US` locale: commas every three
/// digits, the output no wider than `width` (characters).
fn group(value: &str, width: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut i = chars.len();
    let mut t: Vec<String> = Vec::new();
    let mut length = 0;
    let mut g = 3;
    while i > 0 && g > 0 {
        if length + g + 1 > width {
            g = width.saturating_sub(length).max(1);
        }
        let start = i.saturating_sub(g);
        t.push(chars[start..i].iter().collect());
        i = start;
        length += g + 1;
        if length > width {
            break;
        }
        g = 3;
    }
    t.reverse();
    t.join(",")
}

/// A parsed d3-format specifier:
/// `[[fill]align][sign][symbol][0][width][,][.precision][~][type]`.
#[derive(Debug, Clone, PartialEq)]
struct Spec {
    fill: char,
    align: char,
    sign: char,
    symbol: Option<char>,
    zero: bool,
    width: Option<usize>,
    comma: bool,
    precision: Option<usize>,
    trim: bool,
    ty: Option<char>,
}

const ALIGNS: [char; 4] = ['<', '>', '=', '^'];

/// The part of the specifier after `[[fill]align]`.
fn parse_rest(s: &[char], fill: char, align: char) -> Option<Spec> {
    let mut i = 0;
    let mut spec = Spec {
        fill,
        align,
        sign: '-',
        symbol: None,
        zero: false,
        width: None,
        comma: false,
        precision: None,
        trim: false,
        ty: None,
    };
    if let Some(&c) = s.get(i).filter(|c| matches!(c, '+' | '-' | '(' | ' ')) {
        spec.sign = c;
        i += 1;
    }
    if let Some(&c) = s.get(i).filter(|c| matches!(c, '$' | '#')) {
        spec.symbol = Some(c);
        i += 1;
    }
    if s.get(i) == Some(&'0') {
        spec.zero = true;
        i += 1;
    }
    let start = i;
    while s.get(i).is_some_and(char::is_ascii_digit) {
        i += 1;
    }
    if i > start {
        let w: String = s[start..i].iter().collect();
        spec.width = Some(w.parse().unwrap_or(usize::MAX));
    }
    if s.get(i) == Some(&',') {
        spec.comma = true;
        i += 1;
    }
    if s.get(i) == Some(&'.') && s.get(i + 1).is_some_and(char::is_ascii_digit) {
        i += 1;
        let start = i;
        while s.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        let p: String = s[start..i].iter().collect();
        spec.precision = Some(p.parse().unwrap_or(usize::MAX));
    }
    if s.get(i) == Some(&'~') {
        spec.trim = true;
        i += 1;
    }
    if let Some(&c) = s.get(i).filter(|c| c.is_ascii_alphabetic() || **c == '%') {
        spec.ty = Some(c);
        i += 1;
    }
    (i == s.len()).then_some(spec)
}

fn parse_spec(specifier: &str) -> Option<Spec> {
    let s: Vec<char> = specifier.chars().collect();
    // The regex tries a fill and an align first, then an align alone, then
    // neither, backtracking when the rest does not match.
    if s.len() >= 2 && ALIGNS.contains(&s[1]) {
        if let Some(spec) = parse_rest(&s[2..], s[0], s[1]) {
            return Some(spec);
        }
    }
    if s.first().is_some_and(|c| ALIGNS.contains(c)) {
        if let Some(spec) = parse_rest(&s[1..], ' ', s[0]) {
            return Some(spec);
        }
    }
    parse_rest(&s, ' ', '>')
}

/// The widest field [`Format::format`] pads to. d3 pads to any width it can
/// build a string for (it throws a `RangeError` past JavaScript's maximum
/// string length), but a field this wide is already far past any use, and a
/// wider one would let a short specifier make an enormous label.
pub const MAX_WIDTH: usize = 1024;

/// A number formatter, d3's `format(specifier)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    spec: Spec,
}

impl Format {
    /// `d3.format(specifier)`; `None` where d3 throws (`invalid format`).
    pub fn new(specifier: &str) -> Option<Format> {
        let mut spec = parse_spec(specifier)?;
        const TYPES: &str = "%bcdefgoprsXx";
        match spec.ty {
            Some('n') => {
                spec.comma = true;
                spec.ty = Some('g');
            }
            Some(t) if TYPES.contains(t) => {}
            _ => {
                if spec.precision.is_none() {
                    spec.precision = Some(12);
                }
                spec.trim = true;
                spec.ty = Some('g');
            }
        }
        if spec.zero || (spec.fill == '0' && spec.align == '=') {
            spec.zero = true;
            spec.fill = '0';
            spec.align = '=';
        }
        let ty = spec.ty.unwrap_or('g');
        spec.precision = Some(match spec.precision {
            None => 6,
            Some(p) if "gprs".contains(ty) => p.clamp(1, 21),
            Some(p) => p.min(20),
        });
        Some(Format { spec })
    }

    /// Format `value`; `None` when the specifier's width is over
    /// [`MAX_WIDTH`] and the value would need padding past it.
    pub fn format(&self, value: f64) -> Option<String> {
        let spec = &self.spec;
        let ty = spec.ty.unwrap_or('g');
        let p = spec.precision.unwrap_or(6);
        let mut prefix = match spec.symbol {
            Some('$') => "$".to_string(),
            Some('#') if "boxX".contains(ty) => format!("0{}", ty.to_ascii_lowercase()),
            _ => String::new(),
        };
        let mut suffix = if spec.symbol != Some('$') && "%p".contains(ty) {
            "%".to_string()
        } else {
            String::new()
        };
        let mut v: String;
        if ty == 'c' {
            suffix = js_num(value) + &suffix;
            v = String::new();
        } else {
            let mut negative = value < 0.0 || (value == 0.0 && value.is_sign_negative());
            let a = value.abs();
            let mut si = None;
            v = if value.is_nan() {
                "NaN".to_string()
            } else {
                match ty {
                    '%' => to_fixed(a * 100.0, p),
                    'b' => radix_string(a, 2),
                    'd' => {
                        let r = (a + 0.5).floor();
                        if r >= 1e21 {
                            let (d, e) = exact_digits(r);
                            let mut s = digit_string(&d);
                            s.push_str(&"0".repeat((e + 1) as usize - d.len()));
                            s
                        } else {
                            js_num(r)
                        }
                    }
                    'e' => to_exponential(a, Some(p)),
                    'f' => to_fixed(a, p),
                    'g' => to_precision(a, p),
                    'o' => radix_string(a, 8),
                    'p' => format_rounded(a * 100.0, p),
                    'r' => format_rounded(a, p),
                    's' => {
                        let (s, e) = format_prefix_auto(a, p);
                        si = e;
                        s
                    }
                    'X' => radix_string(a, 16).to_uppercase(),
                    'x' => radix_string(a, 16),
                    _ => js_num(a),
                }
            };
            if spec.trim {
                v = format_trim(&v);
            }
            if negative && v.parse::<f64>().is_ok_and(|n| n == 0.0) && spec.sign != '+' {
                negative = false;
            }
            let sign = if negative {
                if spec.sign == '(' {
                    "(".to_string()
                } else {
                    "\u{2212}".to_string()
                }
            } else if spec.sign == '-' || spec.sign == '(' {
                String::new()
            } else {
                spec.sign.to_string()
            };
            prefix = sign + &prefix;
            const PREFIXES: [&str; 17] = [
                "y", "z", "a", "f", "p", "n", "\u{b5}", "m", "", "k", "M", "G", "T", "P", "E", "Z",
                "Y",
            ];
            let si_suffix = match (ty, si) {
                ('s', Some(e)) if !value.is_nan() => PREFIXES[(8 + e / 3) as usize],
                _ => "",
            };
            suffix = format!(
                "{si_suffix}{suffix}{}",
                if negative && spec.sign == '(' {
                    ")"
                } else {
                    ""
                }
            );
            if "defgprs%".contains(ty) {
                if let Some(i) = v.find(|c: char| !c.is_ascii_digit()) {
                    let rest = if v[i..].starts_with('.') {
                        format!(".{}", &v[i + 1..])
                    } else {
                        v[i..].to_string()
                    };
                    suffix = rest + &suffix;
                    v.truncate(i);
                }
            }
        }
        if spec.comma && !spec.zero {
            v = group(&v, usize::MAX);
        }
        let len = |s: &str| s.encode_utf16().count();
        let length = len(&prefix) + len(&v) + len(&suffix);
        let width = spec.width.unwrap_or(0);
        if length < width && width > MAX_WIDTH {
            return None;
        }
        let mut padding = if length < width {
            spec.fill.to_string().repeat(width - length)
        } else {
            String::new()
        };
        if spec.comma && spec.zero {
            let w = if padding.is_empty() {
                usize::MAX
            } else {
                width - len(&suffix)
            };
            v = group(&format!("{padding}{v}"), w);
            padding.clear();
        }
        Some(match spec.align {
            '<' => format!("{prefix}{v}{suffix}{padding}"),
            '=' => format!("{prefix}{padding}{v}{suffix}"),
            '^' => {
                let pc: Vec<char> = padding.chars().collect();
                let half = pc.len() / 2;
                let (l, r): (String, String) =
                    (pc[..half].iter().collect(), pc[half..].iter().collect());
                format!("{l}{prefix}{v}{suffix}{r}")
            }
            _ => format!("{padding}{prefix}{v}{suffix}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(spec: &str, v: f64) -> String {
        Format::new(spec).unwrap().format(v).unwrap()
    }

    #[test]
    fn refuses_oversized_widths() {
        let width = |spec: &str| Format::new(spec).unwrap().format(1.0);
        assert_eq!(width("99999999999999999999"), None);
        assert_eq!(width("01000000d"), None);
        assert_eq!(width("1025"), None);
        assert_eq!(width("1024").map(|s| s.len()), Some(MAX_WIDTH));
    }

    #[test]
    fn js_number_methods_round_half_up() {
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(1.005, 2), "1.00"); // 1.00499999999999989…
        assert_eq!(to_fixed(0.0, 2), "0.00");
        assert_eq!(to_fixed(0.004, 2), "0.00");
        assert_eq!(to_fixed(0.005, 2), "0.01"); // 0.005000000000000000104…
        assert_eq!(to_fixed(99.995, 2), "100.00"); // 99.9949999999999974…
        assert_eq!(to_fixed(99.5, 0), "100");
        assert_eq!(to_exponential(1234567.0, Some(2)), "1.23e+6");
        assert_eq!(to_exponential(0.0000123, Some(2)), "1.23e-5");
        assert_eq!(to_exponential(1e9, Some(2)), "1.00e+9");
        assert_eq!(to_exponential(123.0, None), "1.23e+2");
        assert_eq!(to_precision(0.35, 12), "0.350000000000");
        assert_eq!(to_precision(1250345.0, 12), "1250345.00000");
        assert_eq!(to_precision(1e21, 12), "1.00000000000e+21");
        assert_eq!(to_precision(0.0000001, 3), "1.00e-7");
    }

    #[test]
    fn formats_like_d3() {
        assert_eq!(f(",", 1250345.0), "1,250,345");
        assert_eq!(f(",", 0.35), "0.35");
        assert_eq!(f(",", 700000.0), "700,000");
        assert_eq!(f(".1%", 0.35), "35.0%");
        assert_eq!(f(".2f", 0.0567), "0.06");
        assert_eq!(f(".2f", 19.99), "19.99");
        assert_eq!(f(",.2f", 1250345.75), "1,250,345.75");
        assert_eq!(f(",.0f", 1234567.0), "1,234,567");
        assert_eq!(f(".2e", 1234567.0), "1.23e+6");
        assert_eq!(f("", 1.5), "1.5");
        assert_eq!(f("d", 1.5), "2");
        assert_eq!(f("s", 1500.0), "1.50000k");
        assert_eq!(f("~s", 1500.0), "1.5k");
        assert_eq!(f(".3s", 0.0015), "1.50m");
        assert_eq!(f("08.2f", 4.56789), "00004.57");
        assert_eq!(f("^9", 42.0), "   42    ");
        assert_eq!(f("*<6d", 42.0), "42****");
        assert_eq!(f("+d", 42.0), "+42");
        assert_eq!(f("x", 255.0), "ff");
        assert_eq!(f("#x", 255.0), "0xff");
        assert_eq!(f("b", 5.0), "101");
        assert_eq!(f("r", 1234.5678), "1234.57");
        assert_eq!(f(".2r", 0.0123), "0.012");
        assert_eq!(f("012,d", 1234567.0), "0,001,234,567");
        assert_eq!(f("$,.2f", 3.5), "$3.50");
        assert_eq!(f("n", 1234.5), "1,234.50");
        assert!(Format::new("invalid").is_none());
        assert!(Format::new("$0,0").is_none());
    }
}
