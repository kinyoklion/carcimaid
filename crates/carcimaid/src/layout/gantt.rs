//! Gantt chart layout.
//!
//! A port of what mermaid 11's `ganttDb.getTasks` and `ganttRenderer.js` do
//! when the chart is drawn: resolve each task's start and end into dates
//! (repeating the pass while tasks wait on others, as mermaid does), stretch
//! ends over `excludes`, then place the rows, bars, labels, axis, excluded
//! days and today marker on a d3 time scale.

use std::collections::HashMap;

use crate::datetime::{
    self, dayjs_add, dayjs_diff_years, dayjs_format, dayjs_strict, start_of_day, Interval, Unit,
    DAY, HOUR, MINUTE, SECOND, WEEK,
};
use crate::ir::{Gantt, Theme};
use crate::layout::xychart::{js_num, js_round};
use crate::text::Font;
use crate::theme::ThemeVariables;
use crate::{Error, Result};

/// A laid-out gantt chart.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutGantt {
    pub theme: Theme,
    /// The theme's variables with the chart's `themeVariables` applied.
    pub theme_vars: ThemeVariables,
    pub title: String,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub width: f64,
    pub height: f64,
    /// The excluded-day rects; `None` when mermaid draws no group for them.
    pub excludes: Option<Vec<ExcludeRect>>,
    pub bottom_axis: Axis,
    pub top_axis: Option<Axis>,
    /// The row backgrounds, one per distinct row.
    pub rows: Vec<RowRect>,
    /// The tasks, in drawing order.
    pub tasks: Vec<TaskShape>,
    pub section_titles: Vec<SectionTitle>,
    pub today: Option<TodayLine>,
    pub title_x: f64,
    pub title_y: f64,
    /// `fontSize`, `sectionFontSize` and `barHeight`, which the labels carry.
    pub font_size: f64,
    pub section_font_size: f64,
    pub bar_height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExcludeRect {
    /// The first excluded day, `YYYY-MM-DD`.
    pub date: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub origin: String,
}

/// A d3 time axis: `axisBottom` (or `axisTop`) with mermaid's tick styling.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub x: f64,
    pub y: f64,
    pub top: bool,
    pub domain: String,
    /// `(position, label)` of each tick.
    pub ticks: Vec<(f64, String)>,
    pub tick_size: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RowRect {
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub class: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaskShape {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub origin: String,
    pub class: String,
    pub text: String,
    pub text_x: f64,
    pub text_y: f64,
    pub text_class: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SectionTitle {
    pub rows: Vec<String>,
    pub y: f64,
    pub dy: String,
    pub class: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TodayLine {
    pub x: f64,
    pub y1: f64,
    pub y2: f64,
    pub style: Option<String>,
}

/// A task as `getTasks` leaves it: resolved times (`None` where mermaid's
/// are `undefined`).
#[derive(Debug, Clone, Default)]
struct Resolved {
    start: Option<f64>,
    end: Option<f64>,
    render_end: Option<f64>,
    processed: bool,
    manual_end: bool,
}

/// The current time: the chart's, else the system clock.
fn now(g: &Gantt) -> f64 {
    g.now.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_millis() as f64)
    })
}

/// `getStartDate` / `getEndDate` / `checkTaskDates`, over the chart.
struct Resolver<'a> {
    g: &'a Gantt,
    now: f64,
    by_id: HashMap<&'a str, usize>,
    tasks: Vec<Resolved>,
}

/// The ids of an `after`/`until` reference: `^<kw>\s+([\d\w- ]+)`.
fn reference_ids<'s>(s: &'s str, kw: &str) -> Option<&'s str> {
    let rest = s.strip_prefix(kw)?;
    let ws = rest.len() - rest.trim_start().len();
    if ws == 0 {
        return None;
    }
    let after = &rest[ws..];
    let n = after
        .char_indices()
        .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ' '))
        .map_or(after.len(), |(i, _)| i);
    if n > 0 {
        return Some(&after[..n]);
    }
    // `\s+` gives back a trailing space for the ids to match.
    (ws >= 2 && rest[..ws].ends_with(' ')).then_some(" ")
}

impl Resolver<'_> {
    fn date_format(&self) -> &str {
        self.g.date_format.trim()
    }

    fn today_midnight(&self) -> f64 {
        start_of_day(self.now)
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    fn start_date(&self, s: &str) -> Result<Option<f64>> {
        let s = s.trim();
        let fmt = self.date_format();
        if (fmt == "x" || fmt == "X") && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(Some(datetime::js_to_number(s)));
        }
        if let Some(ids) = reference_ids(s, "after") {
            let mut latest: Option<usize> = None;
            for id in ids.split(' ') {
                if let Some(i) = self.find(id) {
                    let later = match (self.tasks[i].end, latest.and_then(|l| self.tasks[l].end)) {
                        (Some(a), Some(b)) => a > b,
                        _ => false,
                    };
                    if latest.is_none() || later {
                        latest = Some(i);
                    }
                }
            }
            return Ok(match latest {
                Some(i) => self.tasks[i].end,
                None => Some(self.today_midnight()),
            });
        }
        if let Some(t) = dayjs_strict(s, fmt, self.now) {
            return Ok(Some(t));
        }
        let t = datetime::v8_parse(s);
        let year = if t.is_nan() {
            0
        } else {
            datetime::fields(t).year
        };
        if t.is_nan() || !(-10000..=10000).contains(&year) {
            return Err(Error::Parse(format!("gantt: Invalid date:{s}")));
        }
        Ok(Some(t))
    }

    fn end_date(&self, prev: f64, s: &str) -> Option<f64> {
        let s = s.trim();
        if let Some(ids) = reference_ids(s, "until") {
            let mut earliest: Option<usize> = None;
            for id in ids.split(' ') {
                if let Some(i) = self.find(id) {
                    let earlier = match (
                        self.tasks[i].start,
                        earliest.and_then(|e| self.tasks[e].start),
                    ) {
                        (Some(a), Some(b)) => a < b,
                        _ => false,
                    };
                    if earliest.is_none() || earlier {
                        earliest = Some(i);
                    }
                }
            }
            return match earliest {
                Some(i) => self.tasks[i].start,
                None => Some(self.today_midnight()),
            };
        }
        if let Some(t) = dayjs_strict(s, self.date_format(), self.now) {
            return Some(if self.g.inclusive_end_dates {
                dayjs_add(t, 1.0, "d")
            } else {
                t
            });
        }
        let mut end = prev;
        if let Some((v, unit)) = parse_duration(s) {
            let moved = dayjs_add(prev, v, unit);
            if !moved.is_nan() {
                end = moved;
            }
        }
        Some(end)
    }

    /// `checkTaskDates`: stretch the end over excluded days.
    fn check_task_dates(&mut self, i: usize) -> Result<()> {
        let g = self.g;
        if g.excludes.is_empty() || self.tasks[i].manual_end {
            return Ok(());
        }
        let (Some(start), Some(end)) = (self.tasks[i].start, self.tasks[i].end) else {
            return Ok(());
        };
        let mut start = dayjs_add(start, 1.0, "d");
        let mut end = end;
        let max_end = dayjs_add(end, 10000.0, "d");
        let mut invalid = false;
        let mut render_end = None;
        while start <= end {
            if !invalid {
                render_end = Some(end);
            }
            invalid = is_invalid_date(g, start)?;
            if invalid {
                end = dayjs_add(end, 1.0, "d");
                if end > max_end {
                    return Err(Error::Parse(
                        "gantt: Failed to find a valid date that was not excluded by `excludes` after 10,000 iterations.".into(),
                    ));
                }
            }
            start = dayjs_add(start, 1.0, "d");
        }
        self.tasks[i].end = Some(end);
        self.tasks[i].render_end = render_end;
        Ok(())
    }

    /// `compileTasks`' `compileTask(pos)`.
    fn compile(&mut self, i: usize) -> Result<bool> {
        let task = &self.g.tasks[i];
        match &task.start {
            None => {
                let prev = task
                    .prev_task_id
                    .as_deref()
                    .and_then(|id| self.find(id))
                    .ok_or_else(|| {
                        Error::Parse(format!(
                            "gantt: task `{}` has no start and no task before it",
                            task.text
                        ))
                    })?;
                self.tasks[i].start = self.tasks[prev].end;
            }
            Some(data) => {
                if let Some(t) = self.start_date(data)? {
                    self.tasks[i].start = Some(t);
                }
            }
        }
        if let Some(start) = self.tasks[i].start {
            self.tasks[i].end = self.end_date(start, &task.end);
            if self.tasks[i].end.is_some() {
                self.tasks[i].processed = true;
                self.tasks[i].manual_end =
                    dayjs_strict(task.end.trim(), "YYYY-MM-DD", self.now).is_some();
                self.check_task_dates(i)?;
            }
        }
        Ok(self.tasks[i].processed)
    }

    /// `getTasks`: compile passes until every task resolves (at most 11).
    fn resolve(&mut self) -> Result<()> {
        let pass = |r: &mut Self| -> Result<bool> {
            let mut all = true;
            for i in 0..r.g.tasks.len() {
                let p = r.compile(i)?;
                all = all && p;
            }
            Ok(all)
        };
        let mut all = pass(self)?;
        let mut n = 0;
        while !all && n < 10 {
            all = pass(self)?;
            n += 1;
        }
        Ok(())
    }
}

/// `parseDuration`: `^(\d+(?:\.\d+)?)([Mdhmswy]|ms)$`.
fn parse_duration(s: &str) -> Option<(f64, &'static str)> {
    let s = s.trim();
    let int = s.bytes().take_while(u8::is_ascii_digit).count();
    if int == 0 {
        return None;
    }
    let mut n = int;
    if s[n..].starts_with('.') {
        let frac = s[n + 1..].bytes().take_while(u8::is_ascii_digit).count();
        if frac > 0 {
            n += 1 + frac;
        }
    }
    let unit = match &s[n..] {
        "M" => "M",
        "d" => "d",
        "h" => "h",
        "m" => "m",
        "s" => "s",
        "w" => "w",
        "y" => "y",
        "ms" => "ms",
        _ => return None,
    };
    s[..n].parse().ok().map(|v| (v, unit))
}

/// `ganttDb.isInvalidDate`.
fn is_invalid_date(g: &Gantt, t: f64) -> Result<bool> {
    let bad_format = || Error::Parse(format!("gantt: cannot format dates as `{}`", g.date_format));
    let formatted = dayjs_format(t, g.date_format.trim()).ok_or_else(bad_format)?;
    let date_only = dayjs_format(t, "YYYY-MM-DD").ok_or_else(bad_format)?;
    let has = |list: &[String], s: &str| list.iter().any(|x| x == s);
    if has(&g.includes, &formatted) || has(&g.includes, &date_only) {
        return Ok(false);
    }
    let wd = datetime::fields(t).weekday;
    let iso_wd = if wd == 0 { 7 } else { wd };
    let weekend_start = if g.weekend == "friday" { 5 } else { 6 };
    if has(&g.excludes, "weekends") && (iso_wd == weekend_start || iso_wd == weekend_start + 1) {
        return Ok(true);
    }
    let day_name = dayjs_format(t, "dddd").unwrap_or_default().to_lowercase();
    if has(&g.excludes, &day_name) {
        return Ok(true);
    }
    Ok(has(&g.excludes, &formatted) || has(&g.excludes, &date_only))
}

/// A d3 `scaleTime().domain([d0, d1]).rangeRound([0, r1])`.
#[derive(Debug, Clone, Copy)]
struct TimeScale {
    d0: f64,
    d1: f64,
    r1: f64,
}

impl TimeScale {
    fn at(&self, t: Option<f64>) -> f64 {
        let Some(t) = t else {
            return f64::NAN;
        };
        let b = self.d1 - self.d0;
        let n = if b.is_nan() {
            f64::NAN
        } else if b != 0.0 {
            (t - self.d0) / b
        } else {
            0.5
        };
        js_round(self.r1 * n)
    }
}

/// The width `getBBox` reports for a task label: SVG collapses its
/// whitespace, and the box is the advance (rounded up to Blink's 1/64px
/// layout unit) unioned with the glyphs' ink.
fn bbox_width(text: &str, font: Font) -> f64 {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return 0.0;
    }
    let (lo, hi, adv) = font.extent(&collapsed);
    hi.max((adv * 64.0).ceil() / 64.0) - lo
}

/// Object-key order: keys that are array indices first, ascending, then the
/// rest in insertion order.
fn js_key_order(keys: &[String]) -> Vec<String> {
    let index = |k: &str| -> Option<u32> {
        let ok = !k.is_empty()
            && k.bytes().all(|b| b.is_ascii_digit())
            && (k == "0" || !k.starts_with('0'));
        ok.then(|| k.parse::<u64>().ok())
            .flatten()
            .filter(|&v| v < u32::MAX as u64)
            .map(|v| v as u32)
    };
    let mut ints: Vec<(u32, String)> = keys
        .iter()
        .filter_map(|k| index(k).map(|v| (v, k.clone())))
        .collect();
    ints.sort_by_key(|(v, _)| *v);
    let mut out: Vec<String> = ints.into_iter().map(|(_, k)| k).collect();
    out.extend(keys.iter().filter(|k| index(k).is_none()).cloned());
    out
}

/// The custom tick interval: `^([1-9]\d*)(millisecond|second|minute|hour|day|week|month)$`.
fn custom_interval(spec: &str, weekday: &str, d0: f64, d1: f64) -> Option<Interval> {
    let digits = spec.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || spec.starts_with('0') {
        return None;
    }
    let every: f64 = spec[..digits].parse().ok()?;
    let (unit, ms) = match &spec[digits..] {
        "millisecond" => (Unit::Millisecond, 1.0),
        "second" => (Unit::Second, SECOND),
        "minute" => (Unit::Minute, MINUTE),
        "hour" => (Unit::Hour, HOUR),
        "day" => (Unit::Day, DAY),
        "week" => {
            let days = [
                "sunday",
                "monday",
                "tuesday",
                "wednesday",
                "thursday",
                "friday",
                "saturday",
            ];
            let i = days.iter().position(|d| *d == weekday).unwrap_or(0);
            (Unit::Week(i as i64), WEEK)
        }
        "month" => (Unit::Month, 365.0 * DAY / 12.0),
        _ => return None,
    };
    // getEstimatedTickCount: too many ticks fall back on d3's own.
    let estimated = if d0 > d1 {
        f64::INFINITY
    } else {
        ((d1 - d0) / (every * ms)).ceil()
    };
    if estimated > 10000.0 {
        return None;
    }
    Interval::every(unit, every)
}

pub fn layout(g: &Gantt) -> Result<LaidOutGantt> {
    let conf = &g.config;
    let now = now(g);
    let theme_vars = ThemeVariables::new(g.theme, g.theme_explicit, &g.theme_variables);
    // The labels' size is an attribute from `gantt.fontSize`; only their
    // family is the theme's.
    let label_font = Font {
        size: conf.font_size,
        ..theme_vars.font()
    };
    let mut by_id = HashMap::new();
    for (i, t) in g.tasks.iter().enumerate() {
        by_id.insert(t.id.as_str(), i);
    }
    let mut r = Resolver {
        g,
        now,
        by_id,
        tasks: vec![Resolved::default(); g.tasks.len()],
    };
    r.resolve()?;
    let res = r.tasks;

    let w = conf.width;
    let n_tasks = g.tasks.len() as f64;
    let gap = conf.bar_height + conf.bar_gap;

    // Categories (sections) in the order tasks name them.
    let mut categories: Vec<String> = Vec::new();
    for t in &g.tasks {
        if !categories.contains(&t.section) {
            categories.push(t.section.clone());
        }
    }
    let mut orders: Vec<f64> = g.tasks.iter().map(|t| t.order as f64).collect();
    let mut category_heights: Vec<(String, f64)> = Vec::new();
    let mut h = 2.0 * conf.top_padding;
    if g.display_mode == "compact" || conf.display_mode == "compact" {
        let mut sections: Vec<String> = Vec::new();
        for t in &g.tasks {
            if !sections.contains(&t.section) {
                sections.push(t.section.clone());
            }
        }
        let mut intersections = 0.0;
        for sec in js_key_order(&sections) {
            let members: Vec<usize> = (0..g.tasks.len())
                .filter(|&i| g.tasks[i].section == sec)
                .collect();
            // getMaxIntersections.
            let mut sorted = members.clone();
            let start = |i: usize| res[i].start.unwrap_or(f64::NAN);
            let cmp = |a: &usize, b: &usize| {
                let d = start(*a) - start(*b);
                let d = if d == 0.0 || d.is_nan() {
                    orders[*a] - orders[*b]
                } else {
                    d
                };
                d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
            };
            insertion_sort(&mut sorted, cmp);
            let mut timeline = vec![f64::NEG_INFINITY; members.len()];
            let mut max_j = 0;
            for &i in &sorted {
                for (j, slot) in timeline.iter_mut().enumerate() {
                    if res[i].start.is_some_and(|s| s >= *slot) {
                        *slot = res[i].end.unwrap_or(f64::NAN);
                        orders[i] = j as f64 + intersections;
                        max_j = max_j.max(j);
                        break;
                    }
                }
            }
            let height = max_j as f64 + 1.0;
            intersections += height;
            h += height * gap;
            category_heights.push((sec, height));
        }
    } else {
        h += n_tasks * gap;
        let keys = js_key_order(&categories);
        for k in keys {
            let n = g.tasks.iter().filter(|t| t.section == k).count() as f64;
            category_heights.push((k, n));
        }
    }

    // The time scale.
    let d0 =
        res.iter()
            .filter_map(|t| t.start)
            .fold(f64::NAN, |m, v| if m.is_nan() || v < m { v } else { m });
    let d1 =
        res.iter()
            .filter_map(|t| t.end)
            .fold(f64::NAN, |m, v| if m.is_nan() || v > m { v } else { m });
    let ts = TimeScale {
        d0,
        d1,
        r1: w - conf.left_padding - conf.right_padding,
    };

    // Draw order: by start time, then `vert` tasks last.
    let mut draw: Vec<usize> = (0..g.tasks.len()).collect();
    insertion_sort(&mut draw, |a, b| match (res[*a].start, res[*b].start) {
        (Some(x), Some(y)) if x > y => std::cmp::Ordering::Greater,
        (Some(x), Some(y)) if x < y => std::cmp::Ordering::Less,
        _ => std::cmp::Ordering::Equal,
    });
    draw.sort_by_key(|&i| g.tasks[i].vert);

    let sec_num = |section: &str| -> f64 {
        categories
            .iter()
            .position(|c| c == section)
            .map_or(0.0, |i| i as f64 % conf.number_section_styles)
    };
    let pad = conf.left_padding;

    let excludes = exclude_rects(g, &res, &draw, &ts, gap, h)?;

    // Axes.
    let axis_format = if !g.axis_format.is_empty() {
        g.axis_format.clone()
    } else if g.date_format == "D" {
        "%d".into()
    } else {
        conf.axis_format.clone()
    };
    let tick_spec = g
        .tick_interval
        .clone()
        .or_else(|| conf.tick_interval.clone())
        .unwrap_or_default();
    let interval = custom_interval(&tick_spec, &g.weekday, d0, d1);
    let tick_size = -h + conf.top_padding + conf.grid_line_start_padding;
    let ticks: Vec<(f64, String)> = datetime::ticks(d0, d1, interval)
        .into_iter()
        .map(|t| (ts.at(Some(t)), datetime::d3_format(&axis_format, t)))
        .collect();
    let axis = |top: bool, y: f64| {
        let k = if top { -1.0 } else { 1.0 };
        let (r0, r1) = (0.5, ts.r1 + 0.5);
        let outer = k * tick_size;
        let domain = if tick_size != 0.0 {
            format!(
                "M{},{}V0.5H{}V{}",
                js_num(r0),
                js_num(outer),
                js_num(r1),
                js_num(outer)
            )
        } else {
            format!("M{},0.5H{}", js_num(r0), js_num(r1))
        };
        Axis {
            x: pad,
            y,
            top,
            domain,
            ticks: ticks.clone(),
            tick_size,
        }
    };
    let bottom_axis = axis(false, h - 50.0);
    let top_axis = conf.top_axis.then(|| axis(true, conf.top_padding));

    // Row backgrounds: one per distinct order, in draw order.
    let mut rows = Vec::new();
    let mut seen: Vec<f64> = Vec::new();
    for &i in &draw {
        if seen.contains(&orders[i]) {
            continue;
        }
        seen.push(orders[i]);
        rows.push(RowRect {
            y: orders[i] * gap + conf.top_padding - 2.0,
            width: w - conf.right_padding / 2.0,
            height: gap,
            class: format!(
                "section section{}",
                js_num(
                    categories
                        .iter()
                        .position(|c| *c == g.tasks[i].section)
                        .map_or(0.0, |p| p as f64 % conf.number_section_styles)
                )
            ),
        });
    }

    // Tasks.
    let bar = conf.bar_height;
    let mut tasks = Vec::new();
    for &i in &draw {
        let t = &g.tasks[i];
        let rt = &res[i];
        let order = orders[i];
        let (sx, ex) = (ts.at(rt.start), ts.at(rt.end));
        let render_ex = ts.at(rt.render_end.or(rt.end));
        let x = if t.milestone {
            sx + pad + 0.5 * (ex - sx) - 0.5 * bar
        } else {
            sx + pad
        };
        let y = if t.vert {
            conf.grid_line_start_padding
        } else {
            order * gap + conf.top_padding
        };
        let width = if t.milestone {
            bar
        } else if t.vert {
            0.08 * bar
        } else {
            render_ex - sx
        };
        let height = if t.vert {
            n_tasks * (conf.bar_height + conf.bar_gap) + conf.bar_height * 2.0
        } else {
            bar
        };
        let origin = format!(
            "{}px {}px",
            js_num(sx + pad + 0.5 * (ex - sx)),
            js_num(order * gap + conf.top_padding + 0.5 * bar)
        );
        let class_str = t.classes.join(" ");
        let sn = js_num(sec_num(&t.section));
        let mut task_class = String::new();
        if t.active {
            task_class = if t.crit { " activeCrit" } else { " active" }.into();
        } else if t.done {
            task_class = if t.crit { " doneCrit" } else { " done" }.into();
        } else if t.crit {
            task_class = " crit".into();
        }
        if task_class.is_empty() {
            task_class = " task".into();
        }
        if t.milestone {
            task_class = format!(" milestone {task_class}");
        }
        if t.vert {
            task_class = format!(" vert {task_class}");
        }
        let class = format!("task{task_class}{sn} {class_str}");

        // The label.
        let text_width = bbox_width(&t.text, label_font);
        let text_x = {
            let (mut start_x, mut end_x) = (sx, render_ex);
            if t.milestone {
                start_x += 0.5 * (ex - sx) - 0.5 * bar;
                end_x = start_x + bar;
            }
            if t.vert {
                sx + pad
            } else if text_width > end_x - start_x {
                if end_x + text_width + 1.5 * conf.left_padding > w {
                    start_x + pad - 5.0
                } else {
                    end_x + pad + 5.0
                }
            } else {
                (end_x - start_x) / 2.0 + start_x + pad
            }
        };
        let text_y = if t.vert {
            conf.grid_line_start_padding + n_tasks * (conf.bar_height + conf.bar_gap) + 60.0
        } else {
            order * gap + conf.bar_height / 2.0 + (conf.font_size / 2.0 - 2.0) + conf.top_padding
        };
        let text_class = {
            let start_x = sx;
            let end_x = if t.milestone { start_x + bar } else { ex };
            let mut ty = String::new();
            if t.active {
                ty = if t.crit {
                    format!("activeCritText{sn}")
                } else {
                    format!("activeText{sn}")
                };
            }
            if t.done {
                ty += &if t.crit {
                    format!(" doneCritText{sn}")
                } else {
                    format!(" doneText{sn}")
                };
            } else if t.crit {
                ty += &format!(" critText{sn}");
            }
            if t.milestone {
                ty += " milestoneText";
            }
            if t.vert {
                ty += " vertText";
            }
            let tw = js_num(text_width);
            if text_width > end_x - start_x {
                if end_x + text_width + 1.5 * conf.left_padding > w {
                    format!("{class_str} taskTextOutsideLeft taskTextOutside{sn} {ty}")
                } else {
                    format!("{class_str} taskTextOutsideRight taskTextOutside{sn} {ty} width-{tw}")
                }
            } else {
                format!("{class_str} taskText taskText{sn} {ty} width-{tw}")
            }
        };
        tasks.push(TaskShape {
            id: t.id.clone(),
            x,
            y,
            width,
            height,
            origin,
            class,
            text: t.text.clone(),
            text_x,
            text_y,
            text_class,
        });
    }

    // Section titles.
    let mut section_titles = Vec::new();
    let mut prev_gap = 0.0;
    for (i, (name, rows_n)) in category_heights.iter().enumerate() {
        let y = if i > 0 {
            prev_gap += category_heights[i - 1].1;
            rows_n * gap / 2.0 + prev_gap * gap + conf.top_padding
        } else {
            rows_n * gap / 2.0 + conf.top_padding
        };
        let rows = split_breaks(name);
        let dy = -((rows.len() as f64) - 1.0) / 2.0;
        let class = match categories.iter().position(|c| c == name) {
            Some(p) => format!(
                "sectionTitle sectionTitle{}",
                js_num(p as f64 % conf.number_section_styles)
            ),
            None => "sectionTitle".into(),
        };
        section_titles.push(SectionTitle {
            rows,
            y,
            dy: format!("{}em", js_num(dy)),
            class,
        });
    }

    let today = (g.today_marker != "off").then(|| TodayLine {
        x: ts.at(Some(now)) + pad,
        y1: conf.title_top_margin,
        y2: h - conf.title_top_margin,
        style: (!g.today_marker.is_empty()).then(|| g.today_marker.replace(',', ";")),
    });

    Ok(LaidOutGantt {
        theme: g.theme,
        theme_vars,
        title: g.title.clone(),
        acc_title: g.acc_title.clone(),
        acc_descr: g.acc_descr.clone(),
        width: w,
        height: h,
        excludes,
        bottom_axis,
        top_axis,
        rows,
        tasks,
        section_titles,
        today,
        title_x: w / 2.0,
        title_y: conf.title_top_margin,
        font_size: conf.font_size,
        section_font_size: conf.section_font_size,
        bar_height: conf.bar_height,
    })
}

/// `drawExcludeDays`: runs of excluded days between the first start and the
/// last end. `None` when mermaid draws no group.
fn exclude_rects(
    g: &Gantt,
    res: &[Resolved],
    draw: &[usize],
    ts: &TimeScale,
    gap: f64,
    h: f64,
) -> Result<Option<Vec<ExcludeRect>>> {
    let conf = &g.config;
    if g.excludes.is_empty() && g.includes.is_empty() {
        return Ok(None);
    }
    let mut min: Option<f64> = None;
    let mut max: Option<f64> = None;
    for &i in draw {
        if let Some(s) = res[i].start {
            if min.is_none_or(|m| s < m) {
                min = Some(s);
            }
        }
        if let Some(e) = res[i].end {
            if max.is_none_or(|m| e > m) {
                max = Some(e);
            }
        }
    }
    let (Some(min), Some(max)) = (min, max) else {
        return Ok(None);
    };
    if dayjs_diff_years(max, min) > 5.0 {
        return Ok(None);
    }
    let mut ranges: Vec<(f64, f64)> = Vec::new();
    let mut range: Option<(f64, f64)> = None;
    let mut d = min;
    while d <= max {
        if is_invalid_date(g, d)? {
            range = Some(match range {
                None => (d, d),
                Some((s, _)) => (s, d),
            });
        } else if let Some(r) = range.take() {
            ranges.push(r);
        }
        d = dayjs_add(d, 1.0, "d");
    }
    let pad = conf.left_padding;
    let rects = ranges
        .iter()
        .enumerate()
        .map(|(i, &(start, end))| {
            let s0 = start_of_day(start);
            let e1 = start_of_day(end) + DAY - 1.0;
            let (xs, xe) = (ts.at(Some(start)), ts.at(Some(end)));
            ExcludeRect {
                date: dayjs_format(start, "YYYY-MM-DD").unwrap_or_default(),
                x: ts.at(Some(s0)) + pad,
                y: conf.grid_line_start_padding,
                width: ts.at(Some(e1)) - ts.at(Some(s0)),
                height: h - conf.top_padding - conf.grid_line_start_padding,
                origin: format!(
                    "{}px {}px",
                    js_num(xs + pad + 0.5 * (xe - xs)),
                    js_num(i as f64 * gap + 0.5 * h)
                ),
            }
        })
        .collect();
    Ok(Some(rects))
}

/// mermaid's `lineBreakRegex` split: `<br>`, `<br/>`, `<br />`, any case.
fn split_breaks(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let lower = s.to_ascii_lowercase();
    let mut i = 0;
    while i < s.len() {
        if lower[i..].starts_with("<br") {
            let rest = &s[i + 3..];
            let ws = rest.len() - rest.trim_start().len();
            let after = &rest[ws..];
            let close = if after.starts_with("/>") {
                Some(2)
            } else if after.starts_with('>') {
                Some(1)
            } else {
                None
            };
            if let Some(c) = close {
                out.push(std::mem::take(&mut cur));
                i += 3 + ws + c;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        cur.push(ch);
        i += ch.len_utf8();
    }
    out.push(cur);
    out
}

/// A stable insertion sort with a comparator that need not be a total
/// order (where it is, it agrees with any stable sort).
fn insertion_sort<T: Copy>(v: &mut [T], mut cmp: impl FnMut(&T, &T) -> std::cmp::Ordering) {
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && cmp(&v[j - 1], &v[j]) == std::cmp::Ordering::Greater {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_parse_like_mermaid() {
        assert_eq!(parse_duration("30d"), Some((30.0, "d")));
        assert_eq!(parse_duration("0.024s"), Some((0.024, "s")));
        assert_eq!(parse_duration("30ms"), Some((30.0, "ms")));
        assert_eq!(parse_duration("5min"), None);
        assert_eq!(parse_duration("d"), None);
    }

    #[test]
    fn object_keys_put_indices_first() {
        let keys: Vec<String> = ["2024", "x", "1", "01"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(js_key_order(&keys), vec!["1", "2024", "x", "01"]);
    }

    #[test]
    fn line_breaks_split_section_names() {
        assert_eq!(
            split_breaks("A<br>b<BR />c<br\t/>d"),
            vec!["A", "b", "c", "d"]
        );
    }
}
