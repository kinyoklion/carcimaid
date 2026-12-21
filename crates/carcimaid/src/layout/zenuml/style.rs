//! Styling comments, emoji shortcodes and text measurement, as ZenUML does
//! them (`components/Comment/Comment.ts`, `utils/messageStyling.ts`,
//! `emoji/resolveEmoji.ts`, `positioning/WidthProviderFunc.ts`).

use super::tables::{CSS_COLORS, EMOJIS};
use super::tree::js_trim;
use crate::parser::zenuml::js_space;
use crate::text::serif_advance_width;

/// A CSS declaration list in insertion order (a JavaScript object's keys).
pub(crate) type Style = Vec<(String, String)>;

fn set(style: &mut Style, key: &str, value: &str) {
    match style.iter_mut().find(|(k, _)| k == key) {
        Some(e) => e.1 = value.to_string(),
        None => style.push((key.to_string(), value.to_string())),
    }
}

fn merge(a: &Style, b: &Style) -> Style {
    let mut out = a.clone();
    for (k, v) in b {
        set(&mut out, k, v);
    }
    out
}

/// `getStyle(values).textStyle`, already in SVG terms (`cssToSvgStyle`:
/// `color` becomes `fill`, names go kebab-case).
fn get_style(values: &[String]) -> Style {
    let mut s = Style::new();
    for v in values {
        if CSS_COLORS.contains(&v.as_str()) {
            set(&mut s, "fill", v);
        } else if matches!(v.as_str(), "italic" | "oblique") {
            set(&mut s, "font-style", v);
        } else if matches!(v.as_str(), "bold" | "bolder" | "lighter") {
            set(&mut s, "font-weight", v);
        } else if matches!(v.as_str(), "underline" | "overline" | "line-through") {
            set(&mut s, "text-decoration", v);
        }
    }
    s
}

fn emoji(name: &str) -> Option<&'static str> {
    EMOJIS.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// `getEmojiUnicode`: the emoji for a shortcode, or the shortcode itself.
pub(crate) fn emoji_unicode(name: &str) -> String {
    emoji(name).map_or_else(|| name.to_string(), str::to_string)
}

/// `resolveBracketContent(raw).emojis`.
fn bracket_emojis(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for value in raw.split(',').map(js_trim).filter(|s| !s.is_empty()) {
        if value.len() > 2 && value.starts_with(':') && value.ends_with(':') {
            out.push(value[1..value.len() - 1].to_string());
            continue;
        }
        if !get_style(&[value.to_string()]).is_empty() {
            continue;
        }
        if !value.contains('-') && emoji(value).is_some() {
            out.push(value.to_string());
        }
    }
    out
}

/// `resolveEmojiInText`: `[shortcode]`s that name emoji become the emoji.
pub(crate) fn resolve_emoji(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('[') {
        let after = &rest[i + 1..];
        match after.find(']') {
            Some(j) if j > 0 => {
                out.push_str(&rest[..i]);
                let emojis = bracket_emojis(&after[..j]);
                if emojis.is_empty() {
                    out.push_str(&rest[i..i + j + 2]);
                } else {
                    for e in emojis {
                        out.push_str(&emoji_unicode(&e));
                    }
                }
                rest = &after[j + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A comment as `CommentClass` reads it.
#[derive(Default, Debug)]
pub(crate) struct CommentInfo {
    pub text: String,
    pub comment_style: Style,
    pub message_style: Style,
}

/// `new CommentClass(raw)`: leading `<…>`, `(…)` and `[…]` groups on the
/// last line style the comment, the message, or both, and come off the text.
pub(crate) fn parse_comment(raw: &str) -> CommentInfo {
    let lines: Vec<&str> = js_trim(raw).split('\n').collect();
    let last = lines[lines.len() - 1];
    let (comment_only, message_only, common, text) = parse_line(last);
    let emojis = bracket_emojis(&common.join(", "));
    let for_style: Vec<String> = common
        .iter()
        .filter(|s| !(s.len() > 2 && s.starts_with(':') && s.ends_with(':')))
        .filter(|s| !emojis.contains(s))
        .cloned()
        .collect();
    let comment_style = get_style(&comment_only);
    let message_style = get_style(&message_only);
    let common_style = get_style(&for_style);
    let base = format!("{}\n{}", lines[..lines.len() - 1].join("\n"), text);
    let base = js_trim(&base).to_string();
    let prefix: String = emojis.iter().map(|e| emoji_unicode(e)).collect();
    let text = if !prefix.is_empty() && !base.is_empty() {
        format!("{prefix} {base}")
    } else if !prefix.is_empty() {
        prefix
    } else {
        base
    };
    CommentInfo {
        text,
        comment_style: merge(&common_style, &comment_style),
        message_style: merge(&common_style, &message_style),
    }
}

/// `parseLine`: the style groups at the start of a line and the rest.
fn parse_line(input: &str) -> (Vec<String>, Vec<String>, Vec<String>, String) {
    let c: Vec<char> = input.chars().collect();
    let (mut angle, mut round, mut square) = (Vec::new(), Vec::new(), Vec::new());
    let add = |v: &mut Vec<String>, s: &[char]| {
        if s.is_empty() {
            return;
        }
        for part in s.iter().collect::<String>().split(',') {
            let p = js_trim(part).to_string();
            if !v.contains(&p) {
                v.push(p);
            }
        }
    };
    let special = |ch: char| matches!(ch, '<' | '>' | '(' | ')' | '[' | ']') || js_space(ch);
    let mut last: Option<usize> = None;
    let mut p = 0;
    while p < c.len() {
        let close = match c[p] {
            '<' => Some('>'),
            '(' => Some(')'),
            '[' => Some(']'),
            _ => None,
        };
        if let Some(cl) = close {
            if let Some(k) = c[p + 1..].iter().position(|&x| x == cl) {
                let inner = &c[p + 1..p + 1 + k];
                match c[p] {
                    '<' => add(&mut angle, inner),
                    '(' => add(&mut round, inner),
                    _ => add(&mut square, inner),
                }
                p += k + 2;
                last = Some(p);
                continue;
            }
        }
        if !special(c[p]) {
            // A word outside the brackets ends the style groups.
            if last.is_some() {
                last = Some(p);
            }
            break;
        }
        p += 1;
    }
    let text: String = c[last.unwrap_or(0)..].iter().collect();
    (angle, round, square, text)
}

/// `styleToAttr`, unescaped.
pub(crate) fn style_attr(style: &Style) -> String {
    style
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// `WidthProviderOnCanvas`: the trimmed text's canvas width in
/// `16px Helvetica, Verdana, serif`, rounded.
pub(crate) fn canvas_width(text: &str) -> f64 {
    let w = serif_advance_width(js_trim(text), 16.0);
    (w + 0.5).floor()
}

/// `measureTextWithFont`: the trimmed text's canvas width at `size`.
pub(crate) fn font_width(text: &str, size: f64) -> f64 {
    let t = js_trim(text);
    if t.is_empty() {
        return 0.0;
    }
    serif_advance_width(t, size)
}
