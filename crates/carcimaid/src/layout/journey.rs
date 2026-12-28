//! User journey layout: a port of mermaid 11.15's `journeyRenderer.ts`.
//!
//! Everything sits at fixed offsets from the configuration. Only the actor
//! legend reads the text: a name wider than `maxLabelWidth` is wrapped (and
//! a word wider than that broken with a hyphen), and a legend row wider
//! than half the left margin pushes the whole diagram right by its width.
//! Widths are what Chromium's `getBoundingClientRect()` reports for the
//! 16px legend text.

use crate::ir::{Journey, JourneyConfig};
use crate::text::Font;
use crate::theme::ThemeVariables;

/// `journey.actorColours`' default.
const ACTOR_COLOURS: [&str; 6] = [
    "#8FBC8F", "#7CFC00", "#00FFFF", "#20B2AA", "#B0E0E6", "#FFFFE0",
];

/// `journey.sectionFills`' default. The renderer reads the fills when its
/// module loads, so a configured list never reaches it.
const SECTION_FILLS: [&str; 7] = [
    "#191970", "#8B008B", "#4B0082", "#2F4F4F", "#800000", "#8B4513", "#00008B",
];

/// The bottom of the task lines, and of the drawing's bounds (`300 + 5 * 30`).
pub const MAX_HEIGHT: f64 = 450.0;

/// An actor in the legend.
#[derive(Debug, Clone, PartialEq)]
pub struct JourneyActor {
    pub name: String,
    /// Its index among the sorted actors (`actor-<n>`).
    pub position: usize,
    pub colour: &'static str,
    /// The legend circle's centre `y`.
    pub cy: f64,
    /// The legend text's rows, with their `y`.
    pub rows: Vec<(f64, String)>,
}

/// A section's box over its run of tasks.
#[derive(Debug, Clone, PartialEq)]
pub struct JourneySection {
    pub x: f64,
    pub width: f64,
    pub fill: &'static str,
    /// The colour class number (`section-type-<n>`).
    pub num: usize,
    pub text: String,
}

/// A task's column: its line, face, box, people and label.
#[derive(Debug, Clone, PartialEq)]
pub struct JourneyTaskBox {
    pub x: f64,
    pub score: f64,
    pub fill: &'static str,
    pub num: usize,
    pub text: String,
    /// The people's actors, in the order written.
    pub people: Vec<(usize, &'static str, String)>,
}

/// An element of the drawing after the legend, in document order.
#[derive(Debug, Clone, PartialEq)]
pub enum JourneyItem {
    Section(JourneySection),
    Task(JourneyTaskBox),
}

/// A laid-out user journey.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutJourney {
    pub theme_vars: ThemeVariables,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: JourneyConfig,
    pub actors: Vec<JourneyActor>,
    pub items: Vec<JourneyItem>,
    /// The tasks' top (`height * 2 + diagramMarginY`).
    pub task_y: f64,
    /// The left margin, legend included: where the sections start.
    pub left_margin: f64,
    pub title: Option<String>,
    /// The `width` and `height` the SVG is sized to before the title's
    /// room is added.
    pub width: f64,
    pub height: f64,
    /// The bounds' left edge: the viewBox's `x`.
    pub start_x: f64,
}

/// The `getBoundingClientRect()` width of legend text.
fn width(s: &str, font: Font) -> f64 {
    // SVG text drops leading and trailing white space and collapses runs.
    let mut shown = String::with_capacity(s.len());
    for w in s.split([' ', '\t', '\n', '\r']).filter(|w| !w.is_empty()) {
        if !shown.is_empty() {
            shown.push(' ');
        }
        shown.push_str(w);
    }
    if shown.is_empty() {
        return 0.0;
    }
    font.width(&shown)
}

/// `drawActorLegend`'s wrapping of a name at `max`.
fn wrap(person: &str, max: f64, font: Font) -> Vec<String> {
    let width = |s: &str| width(s, font);
    if width(person) <= max {
        return vec![person.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in person.split(' ') {
        let test = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if width(&test) > max {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            current = word.to_string();
            if width(word) > max {
                let mut broken = String::new();
                for c in word.chars() {
                    broken.push(c);
                    if width(&format!("{broken}-")) > max {
                        broken.pop();
                        lines.push(format!("{broken}-"));
                        broken = c.to_string();
                    }
                }
                current = broken;
            }
        } else {
            current = test;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// `<br>` in its spellings (`lineBreakRegex`, `/<br\s*\/?>/gi`): the
/// length of the one `s` starts with.
pub fn line_break(s: &str) -> Option<usize> {
    if !(s.len() >= 3 && s.is_char_boundary(3) && s[..3].eq_ignore_ascii_case("<br")) {
        return None;
    }
    let mut at = 3 + s[3..]
        .char_indices()
        .find(|&(_, c)| !c.is_whitespace())
        .map_or(s.len() - 3, |(i, _)| i);
    if s[at..].starts_with('/') {
        at += 1;
    }
    s[at..].starts_with('>').then_some(at + 1)
}

/// `text.split(lineBreakRegex)`.
pub fn split_breaks(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < s.len() {
        if let Some(n) = line_break(&s[i..]) {
            out.push(&s[start..i]);
            i += n;
            start = i;
        } else {
            i += s[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(&s[start..]);
    out
}

/// JavaScript's default `sort()` order: by UTF-16 code units.
fn utf16_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Lay out a user journey.
pub fn layout(j: &Journey) -> LaidOutJourney {
    let conf = &j.config;
    let theme_vars = ThemeVariables::new(&j.theming);
    let font = theme_vars.font();

    // `getActors`: everyone named, once, sorted.
    let mut names: Vec<&str> = j
        .tasks
        .iter()
        .flat_map(|t| t.people.iter().map(String::as_str))
        .collect();
    names.sort_by(|a, b| utf16_cmp(a, b));
    names.dedup();

    // `drawActorLegend`.
    let mut actors = Vec::new();
    let mut max_width = 0f64;
    let mut y = 60.0;
    for (position, name) in names.iter().enumerate() {
        let lines = wrap(name, conf.max_label_width, font);
        let mut rows = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let shown = split_breaks(line).join(" ");
            let w = width(&shown, font);
            if w > max_width && w > conf.left_margin - w {
                max_width = w;
            }
            rows.push((y + 7.0 + i as f64 * 20.0, shown));
        }
        actors.push(JourneyActor {
            name: name.to_string(),
            position,
            colour: ACTOR_COLOURS[position % ACTOR_COLOURS.len()],
            cy: y,
            rows,
        });
        y += (lines.len() as f64 * 20.0).max(20.0);
    }
    let left_margin = conf.left_margin + max_width;

    // The bounds: the legend's corner, then each task's column.
    let (start_x, start_y) = (0f64, 0f64);
    let mut stop_x = left_margin;
    let mut stop_y = actors.len() as f64 * 50.0;

    // `drawTasks`.
    let task_y = conf.height * 2.0 + conf.diagram_margin_y;
    let mut items = Vec::new();
    let mut last_section = "";
    let mut section_number = 0;
    let (mut fill, mut num) = ("#CCC", 0);
    for (i, task) in j.tasks.iter().enumerate() {
        let x = i as f64 * conf.task_margin + i as f64 * conf.width + left_margin;
        if last_section != task.section {
            fill = SECTION_FILLS[section_number % SECTION_FILLS.len()];
            num = section_number % SECTION_FILLS.len();
            let count = j.tasks[i..]
                .iter()
                .take_while(|t| t.section == task.section)
                .count() as f64;
            items.push(JourneyItem::Section(JourneySection {
                x,
                width: conf.width * count + conf.diagram_margin_x * (count - 1.0),
                fill,
                num,
                text: task.section.clone(),
            }));
            last_section = &task.section;
            section_number += 1;
        }
        let people = task
            .people
            .iter()
            .filter_map(|p| {
                let a = actors.iter().find(|a| &a.name == p)?;
                Some((a.position, a.colour, p.clone()))
            })
            .collect();
        items.push(JourneyItem::Task(JourneyTaskBox {
            x,
            score: task.score,
            fill,
            num,
            text: task.task.clone(),
            people,
        }));
        // `bounds.insert(x, y, x + diagramMarginX + taskMargin, 450)`.
        stop_x = stop_x.max(x + conf.diagram_margin_x + conf.task_margin);
        stop_y = stop_y.max(MAX_HEIGHT);
    }

    let height = stop_y - start_y + 2.0 * conf.diagram_margin_y;
    let width = left_margin + stop_x + 2.0 * conf.diagram_margin_x;
    LaidOutJourney {
        theme_vars,
        acc_title: j.acc_title.clone(),
        acc_descr: j.acc_descr.clone(),
        config: conf.clone(),
        actors,
        items,
        task_y,
        left_margin,
        title: j.title.clone().filter(|t| !t.is_empty()),
        width,
        height,
        start_x,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_line_breaks() {
        assert_eq!(split_breaks("a<br>b<BR />c<br/>d"), ["a", "b", "c", "d"]);
        assert_eq!(split_breaks("a<br x>b"), ["a<br x>b"]);
        assert_eq!(split_breaks(""), [""]);
    }

    #[test]
    fn wraps_and_hyphenates() {
        assert_eq!(wrap("Short", 100.0, Font::default()), ["Short"]);
        let lines = wrap("Supercalifragilisticexpialidocious", 100.0, Font::default());
        assert_eq!(lines, ["Supercalifr-", "agilisticexp-", "ialidocious"]);
    }
}
