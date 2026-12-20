//! Dates and times, as mermaid's gantt chart handles them.
//!
//! mermaid's gantt works on JavaScript `Date`s. It parses them with dayjs
//! (strict parsing against the chart's `dateFormat`, with the
//! `customParseFormat` plugin) and falls back on the browser's own `Date`
//! parser. It formats them with dayjs to test `excludes`, and with
//! d3-time-format for the axis. The axis ticks come from d3-time's intervals.
//! This ports the parts the gantt uses.
//!
//! A time is a JavaScript time value: milliseconds since the epoch, as `f64`,
//! NaN for an invalid date. Local time is UTC: the mermaid CLI's browser runs
//! in UTC, and carcimaid renders as it does.

use crate::layout::xychart::{js_round, tick_spec};

pub const SECOND: f64 = 1000.0;
pub const MINUTE: f64 = 60.0 * SECOND;
pub const HOUR: f64 = 60.0 * MINUTE;
pub const DAY: f64 = 24.0 * HOUR;
pub const WEEK: f64 = 7.0 * DAY;

// ---------------------------------------------------------------------------
// Calendar arithmetic
// ---------------------------------------------------------------------------

/// Days since 1970-01-01 of a proleptic Gregorian date (`m` in 1..=12).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date `(year, month 1..=12, day)` of a day number.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// ECMAScript's `TimeClip`.
fn time_clip(t: f64) -> f64 {
    if !t.is_finite() || t.abs() > 8.64e15 {
        f64::NAN
    } else {
        t.trunc() + 0.0
    }
}

/// ECMAScript's `MakeDate(MakeDay(y, mon, d), MakeTime(h, mi, s, ms))`,
/// clipped: out-of-range months and days roll over, as `Date`'s setters let
/// them.
pub fn make_time(y: f64, mon: f64, d: f64, h: f64, mi: f64, s: f64, ms: f64) -> f64 {
    let args = [y, mon, d, h, mi, s, ms];
    if args.iter().any(|v| !v.is_finite()) {
        return f64::NAN;
    }
    let [y, mon, d, h, mi, s, ms] = args.map(f64::trunc);
    let ym = y + (mon / 12.0).floor();
    if ym.abs() > 400_000.0 {
        return f64::NAN;
    }
    let mn = mon.rem_euclid(12.0);
    let day = days_from_civil(ym as i64, mn as i64 + 1, 1) as f64 + d - 1.0;
    time_clip(day * DAY + h * HOUR + mi * MINUTE + s * SECOND + ms)
}

/// `new Date(y, M, d, h, m, s, ms)` (and `Date.UTC`, the same here): a year
/// from 0 to 99 means 1900–1999.
pub fn new_date(y: f64, mon: f64, d: f64, h: f64, mi: f64, s: f64, ms: f64) -> f64 {
    let yt = y.trunc();
    let y = if (0.0..=99.0).contains(&yt) {
        1900.0 + yt
    } else {
        y
    };
    make_time(y, mon, d, h, mi, s, ms)
}

/// The local (= UTC) fields of a valid time value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fields {
    pub year: i64,
    /// 0-based, as `getMonth()`.
    pub month: i64,
    pub day: i64,
    pub hours: i64,
    pub minutes: i64,
    pub seconds: i64,
    pub ms: i64,
    /// 0 = Sunday, as `getDay()`.
    pub weekday: i64,
}

pub fn fields(t: f64) -> Fields {
    let days = (t / DAY).floor();
    let in_day = (t - days * DAY) as i64;
    let days = days as i64;
    let (year, month, day) = civil_from_days(days);
    Fields {
        year,
        month: month - 1,
        day,
        hours: in_day / 3_600_000,
        minutes: in_day / 60_000 % 60,
        seconds: in_day / 1000 % 60,
        ms: in_day % 1000,
        weekday: (days + 4).rem_euclid(7),
    }
}

/// Rebuild a time from fields, with `month`/`day` adjusted (they may roll
/// over).
fn with_fields(f: &Fields, year: i64, month: i64, day: i64) -> f64 {
    make_time(
        year as f64,
        month as f64,
        day as f64,
        f.hours as f64,
        f.minutes as f64,
        f.seconds as f64,
        f.ms as f64,
    )
}

/// The start of `t`'s day.
pub fn start_of_day(t: f64) -> f64 {
    (t / DAY).floor() * DAY
}

fn days_in_month(year: i64, month0: i64) -> i64 {
    let first = days_from_civil(year, month0 + 1, 1);
    let next = if month0 == 11 {
        days_from_civil(year + 1, 1, 1)
    } else {
        days_from_civil(year, month0 + 2, 1)
    };
    next - first
}

/// JavaScript's `ToNumber` on a string.
pub fn js_to_number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = t.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, |v| v as f64);
        }
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let ok = t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    if !ok || t.contains("inf") {
        return f64::NAN;
    }
    t.parse().unwrap_or(f64::NAN)
}

// ---------------------------------------------------------------------------
// dayjs
// ---------------------------------------------------------------------------

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// The en locale's ordinal: `1st`, `2nd`, `11th`, …
fn ordinal(n: i64) -> String {
    let s = ["th", "st", "nd", "rd"];
    let v = n % 100;
    let i = ((v - 20) % 10) as usize;
    let suffix = if i < 4 && (v - 20) % 10 >= 0 {
        s[i]
    } else if (v as usize) < 4 {
        s[v as usize]
    } else {
        s[0]
    };
    format!("[{n}{suffix}]")
}

/// dayjs's `Utils.s`: left-pad to `len` with `pad`.
fn pad_start(v: impl ToString, len: usize, pad: char) -> String {
    let s = v.to_string();
    if s.is_empty() || s.chars().count() >= len {
        return s;
    }
    let mut out: String = std::iter::repeat_n(pad, len - s.chars().count()).collect();
    out.push_str(&s);
    out
}

/// ISO week-numbering year and week of `t`.
fn iso_week(t: f64) -> (i64, i64) {
    let f = fields(t);
    let iso_wd = if f.weekday == 0 { 7 } else { f.weekday };
    let thursday = start_of_day(t) + (4 - iso_wd) as f64 * DAY;
    let tf = fields(thursday);
    let jan1 = make_time(tf.year as f64, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0);
    let week = ((thursday - jan1) / DAY).floor() as i64 / 7 + 1;
    (tf.year, week)
}

/// `dayjs(t).format(fmt)` with the advancedFormat plugin. `None` where dayjs
/// throws (week tokens without the weekOfYear plugin, zone names without the
/// timezone plugin).
pub fn dayjs_format(t: f64, fmt: &str) -> Option<String> {
    if t.is_nan() {
        return Some("Invalid Date".into());
    }
    let f = fields(t);
    // advancedFormat's pass.
    let chars: Vec<char> = fmt.chars().collect();
    let mut adv = String::new();
    let mut i = 0;
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        if chars[i] == '[' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == ']') {
                if end > 0 {
                    adv.extend(&chars[i..i + end + 2]);
                    i += end + 2;
                    continue;
                }
            }
        }
        let tokens: [&str; 17] = [
            "Q", "wo", "ww", "w", "WW", "W", "zzz", "z", "gggg", "GGGG", "Do", "X", "x", "kk", "k",
            "S", "",
        ];
        let tok = tokens
            .iter()
            .find(|t| !t.is_empty() && rest.starts_with(**t))
            .copied();
        match tok {
            Some(tok) => {
                let out = match tok {
                    "Q" => ((f.month + 1) as f64 / 3.0).ceil().to_string(),
                    "Do" => ordinal(f.day),
                    "GGGG" => iso_week(t).0.to_string(),
                    "W" => pad_start(iso_week(t).1, 1, '0'),
                    "WW" => pad_start(iso_week(t).1, 2, '0'),
                    "k" | "kk" => {
                        pad_start(if f.hours == 0 { 24 } else { f.hours }, tok.len(), '0')
                    }
                    "X" => (t / 1000.0).floor().to_string(),
                    "x" => crate::layout::xychart::js_num(t),
                    "S" => "S".into(),
                    _ => return None,
                };
                adv.push_str(&out);
                i += tok.chars().count();
            }
            None => {
                adv.push(chars[i]);
                i += 1;
            }
        }
    }
    // The core pass.
    let chars: Vec<char> = adv.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let h12 = |n: usize| pad_start(if f.hours % 12 == 0 { 12 } else { f.hours % 12 }, n, '0');
    while i < chars.len() {
        let c = chars[i];
        if c == '[' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == ']') {
                if end > 0 {
                    out.extend(&chars[i + 1..i + 1 + end]);
                    i += end + 2;
                    continue;
                }
            }
        }
        let max = match c {
            'Y' | 'M' | 'd' => 4,
            'D' | 'H' | 'h' | 'm' | 's' | 'Z' => 2,
            'a' | 'A' => 1,
            'S' if chars[i..].starts_with(&['S', 'S', 'S']) => 3,
            _ => 0,
        };
        if max == 0 {
            out.push(c);
            i += 1;
            continue;
        }
        let mut n = 1;
        while n < max && i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        let tok: String = chars[i..i + n].iter().collect();
        let v = match tok.as_str() {
            "YY" => {
                let y = f.year.to_string();
                y[y.len().saturating_sub(2)..].to_string()
            }
            "YYYY" => pad_start(f.year, 4, '0'),
            "M" => (f.month + 1).to_string(),
            "MM" => pad_start(f.month + 1, 2, '0'),
            "MMM" => MONTHS[f.month as usize][..3].to_string(),
            "MMMM" => MONTHS[f.month as usize].to_string(),
            "D" => f.day.to_string(),
            "DD" => pad_start(f.day, 2, '0'),
            "d" => f.weekday.to_string(),
            "dd" => WEEKDAYS[f.weekday as usize][..2].to_string(),
            "ddd" => WEEKDAYS[f.weekday as usize][..3].to_string(),
            "dddd" => WEEKDAYS[f.weekday as usize].to_string(),
            "H" => f.hours.to_string(),
            "HH" => pad_start(f.hours, 2, '0'),
            "h" => h12(1),
            "hh" => h12(2),
            "a" => if f.hours < 12 { "am" } else { "pm" }.into(),
            "A" => if f.hours < 12 { "AM" } else { "PM" }.into(),
            "m" => f.minutes.to_string(),
            "mm" => pad_start(f.minutes, 2, '0'),
            "s" => f.seconds.to_string(),
            "ss" => pad_start(f.seconds, 2, '0'),
            "SSS" => pad_start(f.ms, 3, '0'),
            "Z" => "+00:00".into(),
            // Tokens dayjs matches but has no case for print the zone.
            _ => "+0000".into(),
        };
        out.push_str(&v);
        i += n;
    }
    Some(out)
}

/// A dayjs parse token of a format.
enum ParseTok {
    Literal(usize),
    Expr(&'static str),
}

/// customParseFormat's `formattingTokens` split of a format.
fn parse_tokens(fmt: &str) -> Vec<ParseTok> {
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let is_sep = |c: char| "-_:/.,()".contains(c) || c.is_whitespace();
    while i < chars.len() {
        if chars[i] == '[' {
            // `\[[^[]*\]`: up to the last `]` before the next `[`.
            let run_end = chars[i + 1..]
                .iter()
                .position(|&c| c == '[')
                .map_or(chars.len(), |p| i + 1 + p);
            if let Some(close) = chars[i + 1..run_end].iter().rposition(|&c| c == ']') {
                let close = i + 1 + close;
                // The brackets are stripped; the content is literal.
                out.push(ParseTok::Literal(close - i - 1));
                i = close + 1;
                continue;
            }
        }
        if is_sep(chars[i]) {
            let start = i;
            while i < chars.len() && is_sep(chars[i]) {
                i += 1;
            }
            out.push(ParseTok::Literal(i - start));
            continue;
        }
        let rest: String = chars[i..].iter().collect();
        let count =
            |c: char, max: usize| chars[i..].iter().take(max).take_while(|&&x| x == c).count();
        let tok: Option<&'static str> = match chars[i] {
            'A' => Some("A"),
            'a' => Some("a"),
            'Q' => Some("Q"),
            'Y' if rest.starts_with("YYYY") => Some("YYYY"),
            'Y' => Some(if count('Y', 2) == 2 { "YY" } else { "Y" }),
            'w' => Some(if count('w', 2) == 2 { "ww" } else { "w" }),
            'M' => Some(["M", "MM", "MMM", "MMMM"][count('M', 4) - 1]),
            'D' if rest.starts_with("Do") => Some("Do"),
            'D' => Some(if count('D', 2) == 2 { "DD" } else { "D" }),
            'h' => Some(if count('h', 2) == 2 { "hh" } else { "h" }),
            'H' => Some(if count('H', 2) == 2 { "HH" } else { "H" }),
            'm' => Some(if count('m', 2) == 2 { "mm" } else { "m" }),
            's' => Some(if count('s', 2) == 2 { "ss" } else { "s" }),
            'S' => Some(["S", "SS", "SSS"][count('S', 3) - 1]),
            'z' => Some("z"),
            'Z' => Some(if count('Z', 2) == 2 { "ZZ" } else { "Z" }),
            _ => None,
        };
        match tok {
            Some(t) => {
                out.push(ParseTok::Expr(t));
                i += t.len();
            }
            // Characters no alternative matches are dropped.
            None => i += 1,
        }
    }
    out
}

/// The leftmost match of one of customParseFormat's token regexes in `s`, as
/// a char range.
fn token_match(tok: &str, s: &[char]) -> Option<(usize, usize)> {
    let digit = |i: usize| s.get(i).is_some_and(|c| c.is_ascii_digit());
    let digits_at = |i: usize, min: usize, max: usize| -> Option<usize> {
        let n = (0..max).take_while(|&k| digit(i + k)).count();
        (n >= min).then_some(n)
    };
    let word_char = |c: char| !("-_:/,()".contains(c) || c.is_whitespace() || c.is_ascii_digit());
    for i in 0..s.len() {
        let len = match tok {
            "S" | "Q" => digits_at(i, 1, 1),
            "SS" | "DD" | "MM" | "YY" => digits_at(i, 2, 2),
            "SSS" => digits_at(i, 3, 3),
            "YYYY" => digits_at(i, 4, 4),
            "s" | "ss" | "m" | "mm" | "H" | "HH" | "h" | "hh" | "D" | "M" | "w" | "ww" => {
                digits_at(i, 1, 2)
            }
            "Y" => {
                let sign = usize::from(matches!(s[i], '+' | '-'));
                digits_at(i + sign, 1, usize::MAX).map(|n| n + sign)
            }
            "Z" | "ZZ" => {
                if s[i] == 'Z' {
                    Some(1)
                } else if matches!(s[i], '+' | '-') && digit(i + 1) && digit(i + 2) {
                    let mut n = 3;
                    if s.get(i + n) == Some(&':') {
                        n += 1;
                    }
                    if digit(i + n) && digit(i + n + 1) {
                        n += 2;
                    } else if s.get(i + 3) == Some(&':') {
                        // `:?` matched but `(\d\d)?` did not: the colon
                        // stays in the match.
                    }
                    Some(n)
                } else {
                    None
                }
            }
            // matchWord: `\d*[^-_:/,()\s\d]+`.
            _ => {
                let d = (0..).take_while(|&k| digit(i + k)).count();
                let w = s[i + d..].iter().take_while(|&&c| word_char(c)).count();
                (w > 0).then_some(d + w)
            }
        };
        if let Some(n) = len {
            return Some((i, i + n));
        }
    }
    None
}

#[derive(Default)]
struct ParsedTime {
    year: Option<f64>,
    month: Option<f64>,
    day: Option<f64>,
    hours: Option<f64>,
    minutes: Option<f64>,
    seconds: Option<f64>,
    ms: Option<f64>,
    zone: Option<f64>,
    afternoon: Option<bool>,
    week: bool,
}

/// customParseFormat's `parseFormattedInput`: the time, NaN where it throws.
fn parse_formatted(input: &str, fmt: &str, now: f64) -> f64 {
    if fmt == "x" || fmt == "X" {
        let k = if fmt == "X" { 1000.0 } else { 1.0 };
        return time_clip(k * js_to_number(input));
    }
    let mut input: Vec<char> = input.chars().collect();
    let mut t = ParsedTime::default();
    let mut start = 0usize;
    for tok in parse_tokens(fmt) {
        let tok = match tok {
            ParseTok::Literal(n) => {
                start += n;
                continue;
            }
            ParseTok::Expr(t) => t,
        };
        let part = input.get(start..).unwrap_or(&[]);
        let Some((a, b)) = token_match(tok, part) else {
            return f64::NAN;
        };
        let value: String = part[a..b].iter().collect();
        let num = js_to_number(&value);
        match tok {
            "A" => t.afternoon = Some(value == "PM"),
            "a" => t.afternoon = Some(value == "pm"),
            "Q" => t.month = Some((num - 1.0) * 3.0 + 1.0),
            "S" => t.ms = Some(num * 100.0),
            "SS" => t.ms = Some(num * 10.0),
            "SSS" => t.ms = Some(num),
            "s" | "ss" => t.seconds = Some(num),
            "m" | "mm" => t.minutes = Some(num),
            "H" | "HH" | "h" | "hh" => t.hours = Some(num),
            "D" | "DD" => t.day = Some(num),
            "Do" => {
                let digits: String = value.chars().take_while(|c| c.is_ascii_digit()).collect();
                let mut day = js_to_number(&digits);
                for i in 1..=31 {
                    if ordinal(i).trim_matches(['[', ']']) == value {
                        day = i as f64;
                    }
                }
                t.day = Some(day);
            }
            "w" | "ww" => t.week = true,
            "M" | "MM" => t.month = Some(num),
            "MMM" | "MMMM" => {
                let idx = if tok == "MMM" {
                    MONTHS.iter().position(|m| m[..3] == value)
                } else {
                    MONTHS.iter().position(|m| *m == value)
                };
                let Some(idx) = idx else {
                    return f64::NAN;
                };
                let m = idx as f64 + 1.0;
                t.month = Some(if m % 12.0 == 0.0 { m } else { m % 12.0 });
            }
            "Y" | "YYYY" => t.year = Some(num),
            "YY" => t.year = Some(num + if num > 68.0 { 1900.0 } else { 2000.0 }),
            "Z" | "ZZ" => {
                let offset = if value == "Z" {
                    0.0
                } else {
                    let digits: Vec<f64> = value
                        .chars()
                        .filter(|c| c.is_ascii_digit())
                        .collect::<Vec<_>>()
                        .chunks(2)
                        .map(|c| js_to_number(&c.iter().collect::<String>()))
                        .collect();
                    let minutes = digits[0] * 60.0 + digits.get(1).copied().unwrap_or(0.0);
                    if minutes == 0.0 {
                        0.0
                    } else if value.starts_with('+') {
                        -minutes
                    } else {
                        minutes
                    }
                };
                t.zone = Some(offset);
            }
            // `z` needs the timezone plugin.
            _ => return f64::NAN,
        }
        // `input = input.replace(value, '')`: the first occurrence.
        let v: Vec<char> = value.chars().collect();
        if let Some(p) = input.windows(v.len()).position(|w| w == v.as_slice()) {
            input.drain(p..p + v.len());
        }
    }
    if let Some(pm) = t.afternoon {
        let h = t.hours.unwrap_or(f64::NAN);
        if pm {
            if h < 12.0 {
                t.hours = Some(h + 12.0);
            }
        } else if h == 12.0 {
            t.hours = Some(0.0);
        }
    }
    let truthy = |v: Option<f64>| v.filter(|v| *v != 0.0 && !v.is_nan());
    let nowf = fields(now);
    let (year, month) = (truthy(t.year), truthy(t.month));
    let d = truthy(t.day).unwrap_or(if year.is_none() && month.is_none() {
        nowf.day as f64
    } else {
        1.0
    });
    let y = year.unwrap_or(nowf.year as f64);
    let mut m = 0.0;
    if !(year.is_some() && month.is_none()) {
        m = match t.month {
            Some(v) if v > 0.0 => v - 1.0,
            _ => nowf.month as f64,
        };
    }
    let h = truthy(t.hours).unwrap_or(0.0);
    let mi = truthy(t.minutes).unwrap_or(0.0);
    let s = truthy(t.seconds).unwrap_or(0.0);
    let ms = truthy(t.ms).unwrap_or(0.0);
    if t.week {
        // `.week()` needs the weekOfYear plugin: it throws.
        return f64::NAN;
    }
    match t.zone {
        Some(offset) => new_date(y, m, d, h, mi, s, ms + offset * MINUTE),
        None => new_date(y, m, d, h, mi, s, ms),
    }
}

/// `dayjs(input, format, true)`: the time when it is valid (it parses, and
/// formats back to `input`), else `None`.
pub fn dayjs_strict(input: &str, fmt: &str, now: f64) -> Option<f64> {
    let t = parse_formatted(input, fmt, now);
    if t.is_nan() {
        return None;
    }
    (dayjs_format(t, fmt)? == input).then_some(t)
}

/// `dayjs(t).add(value, unit)` for the units mermaid's durations use (`y`,
/// `M`, `w`, `d`, `h`, `m`, `s`, `ms`).
pub fn dayjs_add(t: f64, value: f64, unit: &str) -> f64 {
    if t.is_nan() {
        return t;
    }
    let f = fields(t);
    match unit {
        "M" | "y" => {
            // Set the date to 1, move the month (or year), then clamp the
            // date to the new month's length.
            let (y, m) = if unit == "M" {
                (f.year as f64, f.month as f64 + value)
            } else {
                (f.year as f64 + value, f.month as f64)
            };
            let moved = make_time(y, m, 1.0, 0.0, 0.0, 0.0, 0.0);
            if moved.is_nan() {
                return moved;
            }
            let mf = fields(moved);
            let day = f.day.min(days_in_month(mf.year, mf.month));
            with_fields(&f, mf.year, mf.month, day)
        }
        "d" | "w" => {
            let k = if unit == "w" { 7.0 } else { 1.0 };
            let days = js_round(k * value);
            with_fields(&f, f.year, f.month, f.day + days as i64)
        }
        "h" => time_clip(t + value * HOUR),
        "m" => time_clip(t + value * MINUTE),
        "s" => time_clip(t + value * SECOND),
        _ => time_clip(t + value),
    }
}

/// dayjs's whole-year difference `dayjs(a).diff(dayjs(b), 'year')`.
pub fn dayjs_diff_years(a: f64, b: f64) -> f64 {
    fn month_diff(a: f64, b: f64) -> f64 {
        let (fa, fb) = (fields(a), fields(b));
        if fa.day < fb.day {
            return -month_diff(b, a);
        }
        let whole = ((fb.year - fa.year) * 12 + (fb.month - fa.month)) as f64;
        let anchor = dayjs_add(a, whole, "M");
        let c = b - anchor < 0.0;
        let anchor2 = dayjs_add(a, whole + if c { -1.0 } else { 1.0 }, "M");
        let r = -(whole
            + (b - anchor)
                / if c {
                    anchor - anchor2
                } else {
                    anchor2 - anchor
                });
        if r.is_nan() {
            0.0
        } else {
            r + 0.0
        }
    }
    let r = month_diff(a, b) / 12.0;
    if r < 0.0 {
        r.ceil() + 0.0
    } else {
        r.floor()
    }
}

// ---------------------------------------------------------------------------
// V8's Date parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum KwType {
    Month,
    AmPm,
    Zone,
    TimeSep,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum DTok {
    Number(i64, usize),
    Symbol(char),
    Space,
    Keyword(KwType, i64, usize),
    Unknown,
    End,
    Invalid,
}

impl DTok {
    fn is_sign(&self) -> bool {
        matches!(self, DTok::Symbol('+') | DTok::Symbol('-'))
    }
    fn fixed(&self, n: usize) -> Option<i64> {
        match self {
            DTok::Number(v, l) if *l == n => Some(*v),
            _ => None,
        }
    }
    fn is_z(&self) -> bool {
        matches!(self, DTok::Keyword(KwType::Zone, 0, 1))
    }
}

struct DScanner {
    chars: Vec<char>,
    pos: usize,
    next: DTok,
}

impl DScanner {
    fn new(s: &str) -> DScanner {
        let mut sc = DScanner {
            chars: s.chars().collect(),
            pos: 0,
            next: DTok::End,
        };
        sc.next = sc.scan();
        sc
    }

    fn scan(&mut self) -> DTok {
        let Some(&c) = self.chars.get(self.pos) else {
            return DTok::End;
        };
        if c.is_ascii_digit() {
            let start = self.pos;
            let mut n: i64 = 0;
            while let Some(d) = self.chars.get(self.pos).and_then(|c| c.to_digit(10)) {
                if self.pos - start < 9 {
                    n = n * 10 + d as i64;
                }
                self.pos += 1;
            }
            return DTok::Number(n, self.pos - start);
        }
        if matches!(c, ':' | '-' | '+' | '.' | ')') {
            self.pos += 1;
            return DTok::Symbol(c);
        }
        if c >= 'A' && !c.is_whitespace() {
            let mut prefix = String::new();
            let start = self.pos;
            while let Some(&c) = self.chars.get(self.pos) {
                if c < 'A' || c.is_whitespace() {
                    break;
                }
                if prefix.chars().count() < 3 {
                    prefix.push(char::from_u32(c as u32 | 0x20).unwrap_or(c));
                }
                self.pos += 1;
            }
            let len = self.pos - start;
            return keyword(&prefix, len);
        }
        if c.is_whitespace() {
            while self.chars.get(self.pos).is_some_and(|c| c.is_whitespace()) {
                self.pos += 1;
            }
            return DTok::Space;
        }
        if c == '(' {
            let mut balance = 0;
            loop {
                match self.chars.get(self.pos) {
                    Some(')') => balance -= 1,
                    Some('(') => balance += 1,
                    _ => {}
                }
                self.pos += 1;
                if balance <= 0 || self.pos >= self.chars.len() {
                    break;
                }
            }
            return DTok::Unknown;
        }
        self.pos += 1;
        DTok::Unknown
    }

    fn peek(&self) -> DTok {
        self.next
    }

    fn next(&mut self) -> DTok {
        let t = self.next;
        self.next = self.scan();
        t
    }

    fn skip(&mut self, c: char) -> bool {
        if self.next == DTok::Symbol(c) {
            self.next();
            true
        } else {
            false
        }
    }
}

fn keyword(prefix: &str, len: usize) -> DTok {
    const TABLE: [(&str, KwType, i64); 25] = [
        ("jan", KwType::Month, 1),
        ("feb", KwType::Month, 2),
        ("mar", KwType::Month, 3),
        ("apr", KwType::Month, 4),
        ("may", KwType::Month, 5),
        ("jun", KwType::Month, 6),
        ("jul", KwType::Month, 7),
        ("aug", KwType::Month, 8),
        ("sep", KwType::Month, 9),
        ("oct", KwType::Month, 10),
        ("nov", KwType::Month, 11),
        ("dec", KwType::Month, 12),
        ("am", KwType::AmPm, 0),
        ("pm", KwType::AmPm, 12),
        ("ut", KwType::Zone, 0),
        ("utc", KwType::Zone, 0),
        ("z", KwType::Zone, 0),
        ("gmt", KwType::Zone, 0),
        ("cdt", KwType::Zone, -5),
        ("cst", KwType::Zone, -6),
        ("edt", KwType::Zone, -4),
        ("est", KwType::Zone, -5),
        ("mdt", KwType::Zone, -6),
        ("mst", KwType::Zone, -7),
        ("pdt", KwType::Zone, -7),
    ];
    let extra = [("pst", KwType::Zone, -8), ("t", KwType::TimeSep, 0)];
    for (name, ty, v) in TABLE.iter().chain(extra.iter()) {
        if *name == prefix && (len <= 3 || *ty == KwType::Month) {
            return DTok::Keyword(*ty, *v, len);
        }
    }
    DTok::Keyword(KwType::Invalid, 0, len)
}

#[derive(Default)]
struct DayComp {
    comp: Vec<i64>,
    named_month: Option<i64>,
    iso: bool,
}

impl DayComp {
    fn add(&mut self, n: i64) -> bool {
        if self.comp.len() == 3 {
            return false;
        }
        self.comp.push(n);
        true
    }

    fn write(&self) -> Option<(i64, i64, i64)> {
        if self.comp.is_empty() {
            return None;
        }
        let mut c = self.comp.clone();
        while c.len() < 3 {
            c.push(1);
        }
        let is_day = |x: i64| (1..=31).contains(&x);
        let (mut year, month, day);
        match self.named_month {
            None => {
                if self.iso || !is_day(c[0]) {
                    (year, month, day) = (c[0], c[1], c[2]);
                } else {
                    (month, day, year) = (c[0], c[1], c[2]);
                }
            }
            Some(m) => {
                month = m;
                if self.comp.len() == 1 {
                    (day, year) = (c[0], 0);
                } else if !is_day(c[0]) {
                    (year, day) = (c[0], c[1]);
                } else {
                    (day, year) = (c[0], c[1]);
                }
            }
        }
        if !self.iso {
            if (0..=49).contains(&year) {
                year += 2000;
            } else if (50..=99).contains(&year) {
                year += 1900;
            }
        }
        if !(1..=12).contains(&month) || !is_day(day) {
            return None;
        }
        Some((year, month - 1, day))
    }
}

#[derive(Default)]
struct TimeComp {
    comp: Vec<i64>,
    hour_offset: Option<i64>,
}

impl TimeComp {
    fn add(&mut self, n: i64) -> bool {
        if self.comp.len() < 4 {
            self.comp.push(n);
            true
        } else {
            false
        }
    }
    fn add_final(&mut self, n: i64) -> bool {
        if !self.add(n) {
            return false;
        }
        while self.comp.len() < 4 {
            self.comp.push(0);
        }
        true
    }
    fn expecting(&self, n: i64) -> bool {
        match self.comp.len() {
            1 => (0..60).contains(&n),
            2 => (0..60).contains(&n),
            3 => (0..1000).contains(&n),
            _ => false,
        }
    }
    fn write(&self) -> Option<(i64, i64, i64, i64)> {
        let mut c = self.comp.clone();
        while c.len() < 4 {
            c.push(0);
        }
        let (mut h, mi, s, ms) = (c[0], c[1], c[2], c[3]);
        if let Some(off) = self.hour_offset {
            if !(0..=12).contains(&h) {
                return None;
            }
            h = h % 12 + off;
        }
        let ok = (0..24).contains(&h)
            && (0..60).contains(&mi)
            && (0..60).contains(&s)
            && (0..1000).contains(&ms);
        if !ok && (h != 24 || mi != 0 || s != 0 || ms != 0) {
            return None;
        }
        Some((h, mi, s, ms))
    }
}

#[derive(Default)]
struct TzComp {
    sign: Option<i64>,
    hour: Option<i64>,
    minute: Option<i64>,
}

impl TzComp {
    fn set(&mut self, offset_hours: i64) {
        self.sign = Some(if offset_hours < 0 { -1 } else { 1 });
        self.hour = Some(offset_hours.abs());
        self.minute = Some(0);
    }
    fn expecting(&self, n: i64) -> bool {
        self.hour.is_some() && self.minute.is_none() && (0..60).contains(&n)
    }
    fn is_utc(&self) -> bool {
        self.hour == Some(0) && self.minute == Some(0)
    }
    /// The offset in seconds, or `None` for local time.
    fn write(&self) -> Option<i64> {
        let sign = self.sign?;
        Some(sign * (self.hour.unwrap_or(0) * 3600 + self.minute.unwrap_or(0) * 60))
    }
}

fn read_ms(tok: DTok) -> i64 {
    let DTok::Number(mut n, len) = tok else {
        return -1;
    };
    match len {
        1 => n *= 100,
        2 => n *= 10,
        3 => {}
        _ => {
            let mut len = len.min(9);
            let mut factor = 1;
            while len > 3 {
                factor *= 10;
                len -= 1;
            }
            n /= factor;
        }
    }
    n
}

/// V8's ES5 ISO date-time parse; returns the first token it did not handle
/// (`End` when it parsed the whole string, `Invalid` on a hard failure).
fn parse_es5(sc: &mut DScanner, day: &mut DayComp, time: &mut TimeComp, tz: &mut TzComp) -> DTok {
    if sc.peek().is_sign() {
        let sign_tok = sc.next();
        let Some(year) = sc.peek().fixed(6) else {
            return sign_tok;
        };
        let sign = if sign_tok == DTok::Symbol('-') { -1 } else { 1 };
        if sign < 0 && year == 0 {
            return sign_tok;
        }
        sc.next();
        day.add(sign * year);
    } else if let Some(y) = sc.peek().fixed(4) {
        sc.next();
        day.add(y);
    } else {
        return sc.next();
    }
    if sc.skip('-') {
        match sc.peek().fixed(2) {
            Some(m) if (1..=12).contains(&m) => {
                sc.next();
                day.add(m);
            }
            _ => return sc.next(),
        }
        if sc.skip('-') {
            match sc.peek().fixed(2) {
                Some(d) if (1..=31).contains(&d) => {
                    sc.next();
                    day.add(d);
                }
                _ => return sc.next(),
            }
        }
    }
    if !matches!(sc.peek(), DTok::Keyword(KwType::TimeSep, _, _)) {
        if sc.peek() != DTok::End {
            return sc.next();
        }
    } else {
        sc.next();
        let Some(h) = sc.peek().fixed(2).filter(|h| (0..=24).contains(h)) else {
            return DTok::Invalid;
        };
        let h24 = h == 24;
        sc.next();
        time.add(h);
        if !sc.skip(':') {
            return DTok::Invalid;
        }
        let Some(mi) = sc.peek().fixed(2).filter(|m| (0..60).contains(m)) else {
            return DTok::Invalid;
        };
        if h24 && mi > 0 {
            return DTok::Invalid;
        }
        sc.next();
        time.add(mi);
        if sc.skip(':') {
            let Some(s) = sc.peek().fixed(2).filter(|s| (0..60).contains(s)) else {
                return DTok::Invalid;
            };
            if h24 && s > 0 {
                return DTok::Invalid;
            }
            sc.next();
            time.add(s);
            if sc.skip('.') {
                let DTok::Number(n, _) = sc.peek() else {
                    return DTok::Invalid;
                };
                if h24 && n > 0 {
                    return DTok::Invalid;
                }
                let t = sc.next();
                time.add(read_ms(t));
            }
        }
        if sc.peek().is_z() {
            sc.next();
            tz.set(0);
        } else if sc.peek().is_sign() {
            let sign = if sc.next() == DTok::Symbol('+') {
                1
            } else {
                -1
            };
            tz.sign = Some(sign);
            if let Some(hm) = sc.peek().fixed(4) {
                sc.next();
                let (h, m) = (hm / 100, hm % 100);
                if !(0..24).contains(&h) || !(0..60).contains(&m) {
                    return DTok::Invalid;
                }
                tz.hour = Some(h);
                tz.minute = Some(m);
            } else {
                let Some(h) = sc.peek().fixed(2).filter(|h| (0..24).contains(h)) else {
                    return DTok::Invalid;
                };
                sc.next();
                tz.hour = Some(h);
                if !sc.skip(':') {
                    return DTok::Invalid;
                }
                let Some(m) = sc.peek().fixed(2).filter(|m| (0..60).contains(m)) else {
                    return DTok::Invalid;
                };
                sc.next();
                tz.minute = Some(m);
            }
        }
        if sc.peek() != DTok::End {
            return DTok::Invalid;
        }
    }
    if tz.sign.is_none() && time.comp.is_empty() {
        tz.set(0);
    }
    day.iso = true;
    DTok::End
}

/// `new Date(string)` as V8 parses it (the ES5 ISO format, else its legacy
/// parser). NaN when it does not parse.
pub fn v8_parse(s: &str) -> f64 {
    let mut sc = DScanner::new(s);
    let mut day = DayComp::default();
    let mut time = TimeComp::default();
    let mut tz = TzComp::default();
    let mut tok = parse_es5(&mut sc, &mut day, &mut time, &mut tz);
    if tok == DTok::Invalid {
        return f64::NAN;
    }
    let mut has_number = !day.comp.is_empty();
    while tok != DTok::End {
        match tok {
            DTok::Number(n, _) => {
                has_number = true;
                if sc.skip(':') {
                    if sc.skip(':') {
                        if !time.comp.is_empty() {
                            return f64::NAN;
                        }
                        time.add(n);
                        time.add(0);
                    } else {
                        if !time.add(n) {
                            return f64::NAN;
                        }
                        if sc.peek() == DTok::Symbol('.') {
                            sc.next();
                        }
                    }
                } else if sc.skip('.') && time.expecting(n) {
                    time.add(n);
                    if !matches!(sc.peek(), DTok::Number(..)) {
                        return f64::NAN;
                    }
                    let ms = read_ms(sc.next());
                    if ms < 0 {
                        return f64::NAN;
                    }
                    time.add_final(ms);
                } else if tz.expecting(n) {
                    tz.minute = Some(n);
                } else if time.expecting(n) {
                    time.add_final(n);
                    let p = sc.peek();
                    if !(p == DTok::End || p == DTok::Space || p.is_z() || p.is_sign()) {
                        return f64::NAN;
                    }
                } else {
                    if !day.add(n) {
                        return f64::NAN;
                    }
                    sc.skip('-');
                }
            }
            DTok::Keyword(ty, v, _) => {
                if ty == KwType::AmPm && !time.comp.is_empty() {
                    time.hour_offset = Some(v);
                } else if ty == KwType::Month {
                    day.named_month = Some(v);
                    sc.skip('-');
                } else if ty == KwType::Zone && has_number {
                    tz.set(v);
                } else {
                    if has_number {
                        return f64::NAN;
                    }
                    if matches!(sc.peek(), DTok::Number(..)) {
                        return f64::NAN;
                    }
                }
            }
            t if t.is_sign() && (tz.is_utc() || !time.comp.is_empty()) => {
                tz.sign = Some(if t == DTok::Symbol('-') { -1 } else { 1 });
                let (mut n, mut len) = (0, 0);
                if let DTok::Number(v, l) = sc.peek() {
                    sc.next();
                    (n, len) = (v, l);
                }
                has_number = true;
                if sc.peek() == DTok::Symbol(':') {
                    tz.hour = Some(n);
                    tz.minute = None;
                } else if len == 1 || len == 2 {
                    tz.hour = Some(n);
                    tz.minute = Some(0);
                } else if len == 3 || len == 4 {
                    tz.hour = Some(n / 100);
                    tz.minute = Some(n % 100);
                } else {
                    return f64::NAN;
                }
            }
            t if (t.is_sign() || t == DTok::Symbol(')')) && has_number => return f64::NAN,
            _ => {}
        }
        tok = sc.next();
    }
    let (Some((y, m, d)), Some((h, mi, s, ms))) = (day.write(), time.write()) else {
        return f64::NAN;
    };
    let t = make_time(
        y as f64, m as f64, d as f64, h as f64, mi as f64, s as f64, ms as f64,
    );
    match tz.write() {
        Some(offset) => time_clip(t - offset as f64 * SECOND),
        None => t,
    }
}

// ---------------------------------------------------------------------------
// d3-time
// ---------------------------------------------------------------------------

/// A d3-time interval's base unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    Millisecond,
    Second,
    Minute,
    Hour,
    Day,
    /// Weeks starting on the given weekday (0 = Sunday).
    Week(i64),
    Month,
    Year,
}

/// A d3-time interval, `unit.every(step)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    pub unit: Unit,
    pub step: i64,
}

fn base_floor(unit: Unit, t: f64) -> f64 {
    if t.is_nan() {
        return t;
    }
    let f = fields(t);
    match unit {
        Unit::Millisecond => t,
        Unit::Second => t - f.ms as f64,
        Unit::Minute => t - f.ms as f64 - f.seconds as f64 * SECOND,
        Unit::Hour => t - f.ms as f64 - f.seconds as f64 * SECOND - f.minutes as f64 * MINUTE,
        Unit::Day => start_of_day(t),
        Unit::Week(i) => start_of_day(t) - ((f.weekday + 7 - i) % 7) as f64 * DAY,
        Unit::Month => make_time(f.year as f64, f.month as f64, 1.0, 0.0, 0.0, 0.0, 0.0),
        Unit::Year => make_time(f.year as f64, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0),
    }
}

fn base_offset(unit: Unit, t: f64, n: i64) -> f64 {
    if t.is_nan() {
        return t;
    }
    let nf = n as f64;
    match unit {
        Unit::Millisecond => time_clip(t + nf),
        Unit::Second => time_clip(t + nf * SECOND),
        Unit::Minute => time_clip(t + nf * MINUTE),
        Unit::Hour => time_clip(t + nf * HOUR),
        Unit::Day | Unit::Week(_) => {
            let f = fields(t);
            let k = if unit == Unit::Day { 1 } else { 7 };
            with_fields(&f, f.year, f.month, f.day + n * k)
        }
        Unit::Month => {
            let f = fields(t);
            with_fields(&f, f.year, f.month + n, f.day)
        }
        Unit::Year => {
            let f = fields(t);
            with_fields(&f, f.year + n, f.month, f.day)
        }
    }
}

/// `interval.count(start, end)` of a base interval.
fn base_count(unit: Unit, start: f64, end: f64) -> f64 {
    let (a, b) = (base_floor(unit, start), base_floor(unit, end));
    let n = match unit {
        Unit::Millisecond => b - a,
        Unit::Second => (b - a) / SECOND,
        Unit::Minute => (b - a) / MINUTE,
        Unit::Hour => (b - a) / HOUR,
        Unit::Day => (b - a) / DAY,
        Unit::Week(_) => (b - a) / WEEK,
        Unit::Month => {
            let (fa, fb) = (fields(a), fields(b));
            ((fb.month - fa.month) + (fb.year - fa.year) * 12) as f64
        }
        Unit::Year => (fields(b).year - fields(a).year) as f64,
    };
    n.floor()
}

impl Interval {
    pub fn new(unit: Unit) -> Interval {
        Interval { unit, step: 1 }
    }

    /// `unit.every(step)`; `None` where d3 returns null.
    pub fn every(unit: Unit, step: f64) -> Option<Interval> {
        let step = step.floor();
        if !step.is_finite() || step <= 0.0 {
            return None;
        }
        Some(Interval {
            unit,
            step: step as i64,
        })
    }

    /// Whether this is a filtered interval (`every(k)` with `k > 1`, other
    /// than milliseconds and years, which d3 builds directly).
    fn filtered(&self) -> bool {
        self.step > 1 && !matches!(self.unit, Unit::Millisecond | Unit::Year)
    }

    fn test(&self, t: f64) -> bool {
        let f = fields(t);
        let field = match self.unit {
            Unit::Second => Some(f.seconds),
            Unit::Minute => Some(f.minutes),
            Unit::Hour => Some(f.hours),
            Unit::Day => Some(f.day - 1),
            Unit::Month => Some(f.month),
            _ => None,
        };
        match field {
            Some(v) => v % self.step == 0,
            None => base_count(self.unit, 0.0, t) as i64 % self.step == 0,
        }
    }

    pub fn floor(&self, t: f64) -> f64 {
        if t.is_nan() {
            return t;
        }
        let k = self.step as f64;
        match self.unit {
            Unit::Millisecond if self.step > 1 => (t / k).floor() * k,
            Unit::Year if self.step > 1 => {
                let y = (fields(t).year as f64 / k).floor() * k;
                make_time(y, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0)
            }
            _ if self.filtered() => {
                let mut d = t;
                loop {
                    d = base_floor(self.unit, d);
                    if d.is_nan() || self.test(d) {
                        return d;
                    }
                    d -= 1.0;
                }
            }
            _ => base_floor(self.unit, t),
        }
    }

    pub fn offset(&self, t: f64, n: i64) -> f64 {
        match self.unit {
            Unit::Millisecond if self.step > 1 => time_clip(t + (n * self.step) as f64),
            Unit::Year if self.step > 1 => base_offset(Unit::Year, t, n * self.step),
            _ if self.filtered() => {
                let mut d = t;
                for _ in 0..n {
                    loop {
                        d = base_offset(self.unit, d, 1);
                        if d.is_nan() || self.test(d) {
                            break;
                        }
                    }
                }
                d
            }
            _ => base_offset(self.unit, t, n),
        }
    }

    pub fn ceil(&self, t: f64) -> f64 {
        let d = self.floor(t - 1.0);
        let d = self.offset(d, 1);
        self.floor(d)
    }

    /// `interval.range(start, stop)`.
    pub fn range(&self, start: f64, stop: f64) -> Vec<f64> {
        let mut out = Vec::new();
        let mut start = self.ceil(start);
        // Also empty when either end is NaN.
        if start.partial_cmp(&stop) != Some(std::cmp::Ordering::Less) {
            return out;
        }
        loop {
            let previous = start;
            out.push(previous);
            start = self.floor(self.offset(start, 1));
            if !(previous < start && start < stop) {
                break;
            }
        }
        out
    }
}

/// d3-array's `tickStep`.
fn tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let reverse = stop < start;
    let inc = if reverse {
        tick_spec(stop, start, count).2
    } else {
        tick_spec(start, stop, count).2
    };
    let v = if inc < 0.0 { 1.0 / -inc } else { inc };
    if reverse {
        -v
    } else {
        v
    }
}

/// d3-time's `timeTickInterval(start, stop, count)`.
pub fn tick_interval(start: f64, stop: f64, count: f64) -> Option<Interval> {
    use Unit::*;
    let table: [(Unit, f64, f64); 18] = [
        (Second, 1.0, SECOND),
        (Second, 5.0, 5.0 * SECOND),
        (Second, 15.0, 15.0 * SECOND),
        (Second, 30.0, 30.0 * SECOND),
        (Minute, 1.0, MINUTE),
        (Minute, 5.0, 5.0 * MINUTE),
        (Minute, 15.0, 15.0 * MINUTE),
        (Minute, 30.0, 30.0 * MINUTE),
        (Hour, 1.0, HOUR),
        (Hour, 3.0, 3.0 * HOUR),
        (Hour, 6.0, 6.0 * HOUR),
        (Hour, 12.0, 12.0 * HOUR),
        (Day, 1.0, DAY),
        (Day, 2.0, 2.0 * DAY),
        (Week(0), 1.0, WEEK),
        (Month, 1.0, 30.0 * DAY),
        (Month, 3.0, 90.0 * DAY),
        (Year, 1.0, 365.0 * DAY),
    ];
    let target = (stop - start).abs() / count;
    // bisector(step).right: the first entry whose step is > target.
    let i = table.partition_point(|&(_, _, step)| {
        step.partial_cmp(&target) != Some(std::cmp::Ordering::Greater)
    });
    if i == table.len() {
        let year = 365.0 * DAY;
        return Interval::every(Year, tick_step(start / year, stop / year, count));
    }
    if i == 0 {
        return Interval::every(Millisecond, tick_step(start, stop, count).max(1.0));
    }
    let (unit, step, _) = if target / table[i - 1].2 < table[i].2 / target {
        table[i - 1]
    } else {
        table[i]
    };
    Interval::every(unit, step)
}

/// d3-time's `timeTicks(start, stop, interval-or-count)`.
pub fn ticks(start: f64, stop: f64, interval: Option<Interval>) -> Vec<f64> {
    let reverse = stop < start;
    let (start, stop) = if reverse {
        (stop, start)
    } else {
        (start, stop)
    };
    let interval = interval.or_else(|| tick_interval(start, stop, 10.0));
    let mut out = interval.map_or_else(Vec::new, |i| i.range(start, stop + 1.0));
    if reverse {
        out.reverse();
    }
    out
}

// ---------------------------------------------------------------------------
// d3-time-format
// ---------------------------------------------------------------------------

/// d3-time-format's `pad`.
fn d3_pad(value: i64, fill: &str, width: usize) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let s = value.abs().to_string();
    if s.len() < width {
        format!("{sign}{}{s}", fill.repeat(width - s.len()))
    } else {
        format!("{sign}{s}")
    }
}

/// `timeFormat(specifier)(t)` in the en-US locale.
pub fn d3_format(spec: &str, t: f64) -> String {
    let chars: Vec<char> = spec.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        let Some(&c0) = chars.get(i) else {
            break;
        };
        let (pad, c) = match c0 {
            '-' => (Some(""), chars.get(i + 1).copied()),
            '_' => (Some(" "), chars.get(i + 1).copied()),
            '0' => (Some("0"), chars.get(i + 1).copied()),
            _ => (None, Some(c0)),
        };
        if pad.is_some() {
            i += 1;
        }
        let Some(c) = c else {
            break;
        };
        i += 1;
        let pad = pad.unwrap_or(if c == 'e' { " " } else { "0" });
        match format_directive(c, pad, t) {
            Some(s) => out.push_str(&s),
            None => out.push(c),
        }
    }
    out
}

fn format_directive(c: char, p: &str, t: f64) -> Option<String> {
    if t.is_nan() {
        // d3's formatters read NaN fields; padding a NaN gives "NaN".
        return Some("NaN".into());
    }
    let f = fields(t);
    let year_start = base_floor(Unit::Year, t);
    let thursday_of = |t: f64| {
        let wd = fields(t).weekday;
        let thu = Interval::new(Unit::Week(4));
        if wd >= 4 || wd == 0 {
            thu.floor(t)
        } else {
            thu.ceil(t)
        }
    };
    Some(match c {
        'a' => WEEKDAYS[f.weekday as usize][..3].to_string(),
        'A' => WEEKDAYS[f.weekday as usize].to_string(),
        'b' | 'h' => MONTHS[f.month as usize][..3].to_string(),
        'B' => MONTHS[f.month as usize].to_string(),
        'c' => d3_format("%x, %X", t),
        'd' => d3_pad(f.day, p, 2),
        'e' => d3_pad(f.day, p, 2),
        'f' => d3_pad(f.ms * 1000, p, 6),
        'g' => d3_pad(fields(thursday_of(t)).year % 100, p, 2),
        'G' => d3_pad(fields(thursday_of(t)).year % 10000, p, 4),
        'H' => d3_pad(f.hours, p, 2),
        'I' => d3_pad(if f.hours % 12 == 0 { 12 } else { f.hours % 12 }, p, 2),
        'j' => d3_pad(1 + base_count(Unit::Day, year_start, t) as i64, p, 3),
        'L' => d3_pad(f.ms, p, 3),
        'm' => d3_pad(f.month + 1, p, 2),
        'M' => d3_pad(f.minutes, p, 2),
        'p' => if f.hours >= 12 { "PM" } else { "AM" }.into(),
        'q' => (1 + f.month / 3).to_string(),
        'Q' => crate::layout::xychart::js_num(t),
        's' => crate::layout::xychart::js_num((t / 1000.0).floor()),
        'S' => d3_pad(f.seconds, p, 2),
        'u' => (if f.weekday == 0 { 7 } else { f.weekday }).to_string(),
        'U' => d3_pad(base_count(Unit::Week(0), year_start - 1.0, t) as i64, p, 2),
        'V' => {
            let d = thursday_of(t);
            let ys = base_floor(Unit::Year, d);
            let n = base_count(Unit::Week(4), ys, d) as i64 + i64::from(fields(ys).weekday == 4);
            d3_pad(n, p, 2)
        }
        'w' => f.weekday.to_string(),
        'W' => d3_pad(base_count(Unit::Week(1), year_start - 1.0, t) as i64, p, 2),
        'x' => d3_format("%-m/%-d/%Y", t),
        'X' => d3_format("%-I:%M:%S %p", t),
        'y' => d3_pad(f.year % 100, p, 2),
        'Y' => d3_pad(f.year % 10000, p, 4),
        'Z' => "+0000".into(),
        '%' => "%".into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i64, m: i64, d: i64) -> f64 {
        make_time(y as f64, (m - 1) as f64, d as f64, 0.0, 0.0, 0.0, 0.0)
    }

    fn iso(t: f64) -> String {
        let f = fields(t);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}",
            f.year,
            f.month + 1,
            f.day,
            f.hours,
            f.minutes,
            f.seconds,
            f.ms
        )
    }

    #[test]
    fn civil_round_trips() {
        for t in [0.0, -1.0, 1.5e12, -6.2e13, 2.5e14] {
            let f = fields(t);
            let back = make_time(
                f.year as f64,
                f.month as f64,
                f.day as f64,
                f.hours as f64,
                f.minutes as f64,
                f.seconds as f64,
                f.ms as f64,
            );
            assert_eq!(back, t);
        }
        assert_eq!(fields(0.0).weekday, 4);
    }

    #[test]
    fn v8_parses_like_the_oracle() {
        // Values checked with node in the oracle's image.
        let cases = [
            ("2019-09-1", "2019-09-01T00:00:00.000"),
            ("202-12-01", "0202-12-01T00:00:00.000"),
            ("0", "2000-01-01T00:00:00.000"),
            ("08-08-09-01:00", "2009-08-08T01:00:00.000"),
            ("2014-01-06", "2014-01-06T00:00:00.000"),
            ("1", "2001-01-01T00:00:00.000"),
            ("2014-01-06 10:00", "2014-01-06T10:00:00.000"),
            ("2019-9-01", "2019-09-01T00:00:00.000"),
            ("1/2/2014", "2014-01-02T00:00:00.000"),
            ("2014/01/02", "2014-01-02T00:00:00.000"),
            ("99-01-01", "1999-01-01T00:00:00.000"),
            ("000", "2000-01-01T00:00:00.000"),
            ("120", "0120-01-01T00:00:00.000"),
            ("1 1", "2001-01-01T00:00:00.000"),
            ("2014-01-06T10:00Z", "2014-01-06T10:00:00.000"),
        ];
        for (s, want) in cases {
            assert_eq!(iso(v8_parse(s)), want, "{s}");
        }
        for s in ["20", "12:00:00", "13-01-01", "abc", "2014-1-6T10:00"] {
            assert!(v8_parse(s).is_nan(), "{s}");
        }
    }

    #[test]
    fn dayjs_strict_parsing() {
        let now = date(2026, 12, 20) + 5.0 * HOUR;
        assert_eq!(
            dayjs_strict("2014-01-06", "YYYY-MM-DD", now),
            Some(date(2014, 1, 6))
        );
        assert_eq!(dayjs_strict("2019-09-1", "YYYY-MM-DD", now), None);
        assert_eq!(
            dayjs_strict("12:30:00", "HH:mm:ss", now),
            Some(date(2026, 12, 20) + 12.0 * HOUR + 30.0 * MINUTE)
        );
        assert_eq!(
            dayjs_strict("06", "ss", now),
            Some(date(2026, 12, 20) + 6000.0)
        );
        assert_eq!(dayjs_strict("0", "ss", now), None);
        assert_eq!(
            dayjs_strict("006", "SSS", now),
            Some(date(2026, 12, 20) + 6.0)
        );
        assert_eq!(dayjs_strict("120", "x", now), Some(120.0));
        assert_eq!(dayjs_strict("120", "X", now), Some(120_000.0));
        assert_eq!(dayjs_strict("000", "x", now), None);
        assert_eq!(
            dayjs_strict("2025-07-04 20:30:30", "YYYY-MM-DD HH:mm:ss", now),
            Some(date(2025, 7, 4) + 20.0 * HOUR + 30.0 * MINUTE + 30.0 * SECOND)
        );
        assert_eq!(dayjs_strict("1", "D", now), Some(date(2026, 12, 1)));
    }

    #[test]
    fn dayjs_add_clamps_months() {
        assert_eq!(dayjs_add(date(2014, 1, 31), 1.0, "M"), date(2014, 2, 28));
        assert_eq!(dayjs_add(date(2014, 1, 1), 1.5, "d"), date(2014, 1, 3));
        assert_eq!(dayjs_add(date(2014, 1, 1), 24.0, "h"), date(2014, 1, 2));
    }

    #[test]
    fn day_ticks_and_formats() {
        let t = ticks(date(2014, 1, 6), date(2014, 1, 23), None);
        assert_eq!(t.len(), 9);
        assert_eq!(d3_format(" %d/%m", t[0]), " 07/01");
        assert_eq!(d3_format("%m-%d %a", date(2021, 10, 7)), "10-07 Thu");
        assert_eq!(d3_format("%Y-%m-%d", date(2025, 7, 5)), "2025-07-05");
        assert_eq!(
            d3_format("%-d %e %j %U %W %V", date(2021, 1, 3)),
            "3  3 003 01 00 53"
        );
    }
}
