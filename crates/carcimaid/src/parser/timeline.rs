//! Timeline parser: a port of mermaid 11.15's jison `timeline` grammar and of
//! `timelineDb`.
//!
//! The lexer is jison's (not flex): in the current start condition the rules
//! are tried in order and the first that matches wins, so a `#` starts a
//! comment wherever a token could start, and a period runs up to the next
//! `:` or `#`. Every rule is case-insensitive.

use crate::ir::{Theme, Timeline, TimelineConfig, TimelineTask};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    /// `timeline`, `timeline LR` (`Some(false)`) or `timeline TD`
    /// (`Some(true)`).
    Header(Option<bool>),
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Section(String),
    Period(String),
    Event(String),
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

/// JavaScript's `\s`.
pub(super) fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// The byte length of the longest prefix of `s` whose chars satisfy `f`.
pub(super) fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.char_indices()
        .find(|&(_, c)| !f(c))
        .map_or(s.len(), |(i, _)| i)
}

/// Whether `s` starts with the ASCII keyword `kw`, ignoring case.
pub(super) fn starts_with_ci(s: &str, kw: &str) -> bool {
    s.len() >= kw.len() && s.is_char_boundary(kw.len()) && s[..kw.len()].eq_ignore_ascii_case(kw)
}

/// Whether a word boundary (`\b`) follows a word character at byte `at`.
pub(super) fn boundary(s: &str, at: usize) -> bool {
    !s[at..]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The length of `kw\s*<punct>\s*` at the start of `s` (`accTitle\s*:\s*`).
pub(super) fn keyword_then(s: &str, kw: &str, punct: char) -> Option<usize> {
    if !starts_with_ci(s, kw) {
        return None;
    }
    let mut at = kw.len();
    at += run(&s[at..], is_space);
    if !s[at..].starts_with(punct) {
        return None;
    }
    at += punct.len_utf8();
    Some(at + run(&s[at..], is_space))
}

/// `timeline[ \t]+LR\b` (or `TD`): the header's length.
fn header_with(s: &str, dir: &str) -> Option<usize> {
    if !starts_with_ci(s, "timeline") {
        return None;
    }
    let gap = run(&s[8..], |c| c == ' ' || c == '\t');
    let at = 8 + gap;
    (gap > 0 && starts_with_ci(&s[at..], dir) && boundary(s, at + 2)).then_some(at + 2)
}

/// `kw\s[^…\n]+` (the title and section rules): the token's length and
/// its text after the keyword's first space (mermaid's `substr`).
pub(super) fn keyword_line<'a>(s: &'a str, kw: &str, stop: &[char]) -> Option<(usize, &'a str)> {
    if !starts_with_ci(s, kw) {
        return None;
    }
    let c = s[kw.len()..].chars().next().filter(|&c| is_space(c))?;
    let at = kw.len() + c.len_utf8();
    let n = run(&s[at..], |c| c != '\n' && !stop.contains(&c));
    (n > 0).then(|| (at + n, &s[at..at + n]))
}

/// `:\s(?:[^:\n]|:(?!\s))+`: an event's length and its text after the
/// `:` and the space.
fn event(s: &str) -> Option<(usize, &str)> {
    let mut it = s.char_indices().peekable();
    if it.next()?.1 != ':' {
        return None;
    }
    let (i, c) = it.next()?;
    if !is_space(c) {
        return None;
    }
    let start = i + c.len_utf8();
    let mut end = None;
    while let Some((i, c)) = it.next() {
        match c {
            '\n' => break,
            ':' if it.peek().is_some_and(|&(_, n)| is_space(n)) => break,
            _ => end = Some(i + c.len_utf8()),
        }
    }
    end.map(|e| (e, &s[start..e]))
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut state = State::Initial;
    let mut at = 0;
    while at < src.len() {
        let s = &src[at..];
        let (len, tok) = match state {
            State::AccTitle | State::AccDescr => {
                let n = run(s, |c| c != '\n');
                let v = s[..n].to_string();
                let tok = if state == State::AccTitle {
                    Tok::AccTitle(v)
                } else {
                    Tok::AccDescr(v)
                };
                state = State::Initial;
                (n, Some(tok))
            }
            State::AccDescrMultiline => {
                if s.starts_with('}') {
                    state = State::Initial;
                    (1, None)
                } else {
                    let n = run(s, |c| c != '}');
                    (n, Some(Tok::AccDescr(s[..n].to_string())))
                }
            }
            State::Initial => {
                let mut chars = s.chars();
                let first = chars.next().unwrap_or('\0');
                let rest = chars.as_str();
                if first == '%' && !rest.starts_with('{') {
                    // `%(?!\{)[^\n]*`: a comment.
                    (run(s, |c| c != '\n'), None)
                } else if first != '}' && rest.starts_with("%%") {
                    // `[^\}]%%[^\n]*`: a comment and the character before it.
                    let at = first.len_utf8() + 2;
                    (at + run(&s[at..], |c| c != '\n'), None)
                } else if first == '\n' {
                    (run(s, |c| c == '\n'), None)
                } else if is_space(first) {
                    (run(s, is_space), None)
                } else if first == '#' {
                    (run(s, |c| c != '\n'), None)
                } else if let Some(n) = header_with(s, "LR") {
                    (n, Some(Tok::Header(Some(false))))
                } else if let Some(n) = header_with(s, "TD") {
                    (n, Some(Tok::Header(Some(true))))
                } else if starts_with_ci(s, "timeline") && boundary(s, 8) {
                    (8, Some(Tok::Header(None)))
                } else if let Some((n, v)) = keyword_line(s, "title", &[]) {
                    (n, Some(Tok::Title(v.to_string())))
                } else if let Some(n) = keyword_then(s, "accTitle", ':') {
                    state = State::AccTitle;
                    (n, None)
                } else if let Some(n) = keyword_then(s, "accDescr", ':') {
                    state = State::AccDescr;
                    (n, None)
                } else if let Some(n) = keyword_then(s, "accDescr", '{') {
                    state = State::AccDescrMultiline;
                    (n, None)
                } else if let Some((n, v)) = keyword_line(s, "section", &[':']) {
                    (n, Some(Tok::Section(v.to_string())))
                } else if let Some((n, v)) = event(s) {
                    (n, Some(Tok::Event(v.to_string())))
                } else {
                    let n = run(s, |c| !matches!(c, '#' | ':' | '\n'));
                    if n == 0 {
                        return Err(Error::Parse(format!(
                            "timeline: lexical error at {:?}",
                            s.chars().take(10).collect::<String>()
                        )));
                    }
                    (n, Some(Tok::Period(s[..n].to_string())))
                }
            }
        };
        if let Some(t) = tok {
            toks.push(t);
        }
        // Only the value states match nothing, and they have moved on.
        at += len;
    }
    Ok(toks)
}

/// Parse a timeline. `original` is the full source (for its configuration),
/// `source` the diagram text after the frontmatter.
pub fn parse(original: &str, source: &str) -> Result<Timeline> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n").replace('\r', "\n"));
    let mut toks = lex(&text)?.into_iter();
    let vertical = match toks.next() {
        Some(Tok::Header(dir)) => dir == Some(true),
        other => {
            return Err(Error::Parse(format!(
                "timeline: expected the `timeline` header, found {other:?}"
            )))
        }
    };

    let mut t = Timeline {
        vertical,
        ..Timeline::default()
    };
    let mut section = String::new();
    for tok in toks {
        match tok {
            Tok::Header(_) => {
                return Err(Error::Parse(
                    "timeline: unexpected `timeline` keyword".into(),
                ))
            }
            Tok::Title(title) => t.title = Some(super::xychart::sanitize(&title)),
            Tok::AccTitle(_) | Tok::AccDescr(_) => {}
            Tok::Section(name) => {
                section = name.clone();
                t.sections.push(name);
            }
            Tok::Period(task) => t.tasks.push(TimelineTask {
                section: section.clone(),
                task,
                events: Vec::new(),
            }),
            Tok::Event(e) => match t.tasks.last_mut() {
                Some(task) => task.events.push(e),
                None => {
                    return Err(Error::Parse(
                        "timeline: an event before the first time period".into(),
                    ))
                }
            },
        }
    }

    let entries = super::config::entries(original);
    let get = |k: &str| super::config::get(&entries, k).map(str::trim);
    // A size written as `16`, `"16"` or `16px`.
    let size =
        |k: &str| get(k).and_then(|v| v.strip_suffix("px").unwrap_or(v).trim().parse::<f64>().ok());
    let mut config = TimelineConfig::default();
    if let Some(v) = size("timeline.leftMargin") {
        config.left_margin = v;
    }
    if let Some(v) = size("timeline.padding") {
        config.padding = v;
    }
    if let Some(v) = get("timeline.useMaxWidth") {
        config.use_max_width = v == "true";
    }
    if let Some(v) = get("timeline.disableMulticolor") {
        config.disable_multicolor = v == "true";
    }
    if let Some(v) = size("fontSize") {
        config.font_size = v;
    }
    if let Some(v) = size("themeVariables.fontSize") {
        config.css_font_size = v;
    }
    config.font_family = get("themeVariables.fontFamily").map(str::to_string);
    t.config = config;
    t.theme = get("theme")
        .and_then(super::theme_from_str)
        .unwrap_or(Theme::Default);
    t.neo = get("look") == Some("neo");
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Timeline {
        parse(src, src).unwrap()
    }

    #[test]
    fn periods_events_and_sections() {
        let t =
            p("timeline\ntitle My day\nsection Work\n  1930 : a : b\n       : c\n  1940 : d:e\n");
        assert_eq!(t.title.as_deref(), Some("My day"));
        assert_eq!(t.sections, ["Work"]);
        assert_eq!(t.tasks.len(), 2);
        assert_eq!(t.tasks[0].task, "1930 ");
        assert_eq!(t.tasks[0].events, ["a ", "b", "c"]);
        assert_eq!(t.tasks[1].events, ["d:e"]);
        assert_eq!(t.tasks[1].section, "Work");
        assert!(!t.vertical);
    }

    #[test]
    fn direction_comments_and_case() {
        let t = p("timeline TD\n%% note\nTITLE  T\nC# lang : x\nSection  S\n2002 : y\n");
        assert!(t.vertical);
        assert_eq!(t.title.as_deref(), Some(" T"));
        assert_eq!(t.tasks[0].task, "C");
        assert!(t.tasks[0].events.is_empty());
        assert_eq!(t.sections, [" S"]);
    }

    #[test]
    fn accessibility_is_read_but_not_kept() {
        let t = p("timeline\naccTitle: a\naccDescr {\n b\n}\n2002 : x\n");
        assert_eq!(t.tasks.len(), 1);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse("timeline\n: x\n", "timeline\n: x\n").is_err());
        assert!(parse("timeline\na :b\n", "timeline\na :b\n").is_err());
        assert!(parse("timeline\ntimeline\n", "timeline\ntimeline\n").is_err());
    }
}
