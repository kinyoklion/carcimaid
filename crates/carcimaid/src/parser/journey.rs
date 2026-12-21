//! User journey parser: a port of mermaid 11.15's jison `journey` grammar
//! and of `journeyDb`.
//!
//! The lexer is jison's (not flex): the rules are tried in order and the
//! first that matches wins. A task name runs up to the next `:`, `#`, `;`
//! or line break, and its data (`: score: people`) up to the next `#`, `;`
//! or line break. Line breaks separate nothing in the grammar: statements
//! simply follow one another. The keyword rules are case-insensitive.

use super::timeline::{boundary, is_space, keyword_line, keyword_then, run, starts_with_ci};
use super::{config, xychart::sanitize};
use crate::ir::{Journey, JourneyConfig, JourneyTask, JourneyTextPlacement, Theme};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Journey,
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Section(String),
    TaskName(String),
    /// `:` and what follows it on the line.
    TaskData(String),
    /// A lone `:` or a character no rule takes (`;`).
    Invalid(String),
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

fn lex(src: &str) -> Vec<Tok> {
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
                if s.starts_with("%%") && !s[2..].starts_with('{') {
                    // `\%%(?!\{)[^\n]*`: a comment.
                    (run(s, |c| c != '\n'), None)
                } else if first != '}' && rest.starts_with("%%") {
                    // `[^\}]\%\%[^\n]*`: a comment and the character before it.
                    let at = first.len_utf8() + 2;
                    (at + run(&s[at..], |c| c != '\n'), None)
                } else if first == '\n' {
                    (run(s, |c| c == '\n'), None)
                } else if is_space(first) {
                    (run(s, is_space), None)
                } else if first == '#' {
                    (run(s, |c| c != '\n'), None)
                } else if starts_with_ci(s, "journey") && boundary(s, 7) {
                    // jison appends `\b` to a rule ending in a word character.
                    (7, Some(Tok::Journey))
                } else if let Some((n, v)) = keyword_line(s, "title", &['#', ';']) {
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
                } else if let Some((n, v)) = keyword_line(s, "section", &['#', ':', ';']) {
                    (n, Some(Tok::Section(v.to_string())))
                } else {
                    let n = run(s, |c| !matches!(c, '#' | ':' | '\n' | ';'));
                    if n > 0 {
                        (n, Some(Tok::TaskName(s[..n].to_string())))
                    } else if first == ':' {
                        let m = run(&s[1..], |c| !matches!(c, '#' | '\n' | ';'));
                        if m > 0 {
                            (1 + m, Some(Tok::TaskData(s[1..1 + m].to_string())))
                        } else {
                            (1, Some(Tok::Invalid(":".into())))
                        }
                    } else {
                        let n = first.len_utf8();
                        (n, Some(Tok::Invalid(s[..n].to_string())))
                    }
                }
            }
        };
        if let Some(t) = tok {
            toks.push(t);
        }
        at += len;
    }
    toks
}

/// JavaScript's `Number(s)`.
pub(crate) fn js_number(s: &str) -> f64 {
    let t = s.trim_matches(is_space);
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if t.len() > 2 && t[..2].eq_ignore_ascii_case(prefix) {
            let digits = &t[2..];
            if !digits.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return digits.chars().fold(0.0, |v, c| {
                v * radix as f64 + c.to_digit(radix).unwrap_or(0) as f64
            });
        }
    }
    let unsigned = t.strip_prefix(['+', '-']).unwrap_or(t);
    if unsigned == "Infinity" {
        return if t.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    // StrDecimalLiteral: digits with at most one `.`, at least one digit,
    // then an optional exponent.
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(i) => (&unsigned[..i], Some(&unsigned[i + 1..])),
        None => (unsigned, None),
    };
    let mantissa_ok = mantissa.chars().filter(|&c| c == '.').count() <= 1
        && mantissa.chars().any(|c| c.is_ascii_digit())
        && mantissa.chars().all(|c| c.is_ascii_digit() || c == '.');
    let exponent_ok = exponent.is_none_or(|e| {
        let d = e.strip_prefix(['+', '-']).unwrap_or(e);
        !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())
    });
    if mantissa_ok && exponent_ok {
        t.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// `journeyDb.addTask`: the score and the people from the task's data
/// (`: 5: Me, Cat`), without its leading `:`.
fn task(section: &str, name: String, data: &str) -> JourneyTask {
    let pieces: Vec<&str> = data.split(':').collect();
    let score = js_number(pieces[0]);
    let people = match pieces.get(1) {
        Some(p) => p
            .split(',')
            .map(|s| s.trim_matches(is_space).to_string())
            .collect(),
        None => Vec::new(),
    };
    JourneyTask {
        section: section.to_string(),
        task: name,
        score,
        people,
    }
}

/// Parse a user journey. `original` is the full source (for its
/// configuration and frontmatter title), `source` the diagram text after
/// the frontmatter.
pub fn parse(original: &str, source: &str) -> Result<Journey> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n"));
    let mut toks = lex(&text).into_iter().peekable();
    if toks.next() != Some(Tok::Journey) {
        return Err(Error::Parse(
            "journey: expected the `journey` header".into(),
        ));
    }

    let mut j = Journey {
        title: super::frontmatter_title(original).map(|t| sanitize(&t)),
        ..Journey::default()
    };
    let mut section = String::new();
    while let Some(tok) = toks.next() {
        match tok {
            Tok::Title(t) => j.title = Some(sanitize(&t)),
            Tok::AccTitle(t) => {
                j.acc_title = Some(sanitize(t.trim()).trim_start().to_string());
            }
            Tok::AccDescr(d) => j.acc_descr = Some(super::gantt::acc_descr(&d)),
            Tok::Section(s) => section = s,
            Tok::TaskName(name) => match toks.next() {
                Some(Tok::TaskData(data)) => j.tasks.push(task(&section, name, &data)),
                other => {
                    return Err(Error::Parse(format!(
                        "journey: expected `: score` after the task {name:?}, found {other:?}"
                    )))
                }
            },
            other => return Err(Error::Parse(format!("journey: unexpected {other:?}"))),
        }
    }

    let entries = config::entries(original);
    let get = |k: &str| config::get(&entries, &format!("journey.{k}")).map(str::trim);
    let num = |k: &str| get(k).and_then(|v| v.parse::<f64>().ok());
    let mut c = JourneyConfig::default();
    for (key, slot) in [
        ("diagramMarginX", &mut c.diagram_margin_x),
        ("diagramMarginY", &mut c.diagram_margin_y),
        ("leftMargin", &mut c.left_margin),
        ("maxLabelWidth", &mut c.max_label_width),
        ("width", &mut c.width),
        ("height", &mut c.height),
        ("taskMargin", &mut c.task_margin),
        ("boxTextMargin", &mut c.box_text_margin),
    ] {
        if let Some(v) = num(key) {
            *slot = v;
        }
    }
    for (key, slot) in [
        ("taskFontSize", &mut c.task_font_size),
        ("taskFontFamily", &mut c.task_font_family),
        ("titleColor", &mut c.title_color),
        ("titleFontFamily", &mut c.title_font_family),
        ("titleFontSize", &mut c.title_font_size),
    ] {
        if let Some(v) = get(key) {
            *slot = v.to_string();
        }
    }
    c.text_placement = match get("textPlacement") {
        Some("tspan") => JourneyTextPlacement::Tspan,
        Some("old") => JourneyTextPlacement::Old,
        _ => JourneyTextPlacement::Fo,
    };
    if let Some(v) = get("useMaxWidth") {
        c.use_max_width = v == "true";
    }
    j.config = c;
    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    j.theme_explicit = theme.is_some();
    j.theme = theme.unwrap_or(Theme::Default);
    Ok(j)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Journey {
        parse(src, src).unwrap()
    }

    #[test]
    fn tasks_sections_and_title() {
        let j = p(
            "journey\ntitle  My day\nsection Go to work\n  Make tea: 5: Me\n  \
             Do work : 1: Me, Cat\n",
        );
        assert_eq!(j.title.as_deref(), Some(" My day"));
        assert_eq!(j.tasks.len(), 2);
        assert_eq!(j.tasks[0].section, "Go to work");
        assert_eq!(j.tasks[0].task, "Make tea");
        assert_eq!(j.tasks[0].score, 5.0);
        assert_eq!(j.tasks[1].task, "Do work ");
        assert_eq!(j.tasks[1].people, ["Me", "Cat"]);
    }

    #[test]
    fn task_data_like_journey_db() {
        let j = p("journey\nA: 3\nB: 4:\nC: x: P: Q\nD:  :R\n");
        assert!(j.tasks[0].people.is_empty());
        assert_eq!(j.tasks[1].people, [""]);
        assert!(j.tasks[2].score.is_nan());
        assert_eq!(j.tasks[2].people, ["P"]);
        assert_eq!(j.tasks[3].score, 0.0);
    }

    #[test]
    fn numbers_like_javascript() {
        assert_eq!(js_number(" 5 "), 5.0);
        assert_eq!(js_number("0x1f"), 31.0);
        assert_eq!(js_number("2.5e1"), 25.0);
        assert_eq!(js_number(".5"), 0.5);
        assert_eq!(js_number("-Infinity"), f64::NEG_INFINITY);
        assert!(js_number("inf").is_nan());
        assert!(js_number("5px").is_nan());
        assert!(js_number("1e").is_nan());
    }

    #[test]
    fn journey_is_a_keyword_only_as_a_whole_word() {
        let j = p("journey\n  journeying: 5: Me\n  journey_x: 3: Me\n  Journeys end: 1: Me\n");
        let names: Vec<_> = j.tasks.iter().map(|t| t.task.as_str()).collect();
        assert_eq!(names, ["journeying", "journey_x", "Journeys end"]);
    }

    #[test]
    fn comments_case_and_accessibility() {
        let j = p(
            "JOURNEY\n%% c\nTitle T # c\naccTitle: a\naccDescr {\n b\n  c\n}\n\
             SECTION S\nTask: 2: A # c\n",
        );
        assert_eq!(j.title.as_deref(), Some("T "));
        assert_eq!(j.acc_title.as_deref(), Some("a"));
        assert_eq!(j.acc_descr.as_deref(), Some("b\nc"));
        assert_eq!(j.tasks[0].section, "S");
        assert_eq!(j.tasks[0].people, ["A"]);
    }

    #[test]
    fn rejects_bad_input() {
        for src in [
            "journey\nTask\n",
            "journey\n: 5: Me\n",
            "journey\nTask; 5\n",
            "journey\njourney\n",
            "journey\nJourney home: 5: Me\n",
            "journey\njourney-x: 5: Me\n",
            "section S\n",
        ] {
            assert!(parse(src, src).is_err(), "{src:?}");
        }
    }

    #[test]
    fn reads_config() {
        let src = "---\nconfig:\n  theme: dark\n  journey:\n    leftMargin: 100\n    \
                   textPlacement: tspan\n    titleColor: \"#2900A5\"\n---\njourney\n";
        let j = parse(src, "journey\n").unwrap();
        assert_eq!(j.config.left_margin, 100.0);
        assert_eq!(j.config.text_placement, JourneyTextPlacement::Tspan);
        assert_eq!(j.config.title_color, "#2900A5");
        assert_eq!(j.theme, Theme::Dark);
    }
}
