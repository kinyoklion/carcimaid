//! Parser for mermaid gantt charts.
//!
//! A hand-written port of mermaid 11's `gantt.jison` lexer and grammar, with
//! the bookkeeping `ganttDb` does as statements are reduced: the settings
//! (`dateFormat`, `excludes`, …), sections, tasks with their tags and ids,
//! and the classes `click` statements give them. Task dates are resolved
//! later, by the layout, as mermaid resolves them when it draws the chart.
//!
//! The lexer follows jison's semantics: rules are tried in order and the
//! first one that matches wins (not the longest), the whole lexer is
//! case-insensitive, the `click`, `href`, `callback*` and `acc_*` start
//! conditions are exclusive, and a rule whose pattern ends in a word
//! character only matches at a word boundary (jison appends `\b` to it).

use super::config;
use crate::ir::{Gantt, GanttConfig, GanttTask};
use crate::{Error, Result};

/// Parse a gantt chart. `source` is the full text (frontmatter and
/// directives included, for the configuration); `body` is the chart after
/// the frontmatter.
pub fn parse(source: &str, body: &str) -> Result<Gantt> {
    let entries = config::entries(source);
    let mut chart = Gantt {
        config: read_config(&entries),
        title: super::frontmatter_title(source)
            .map(|t| title_text(&t))
            .unwrap_or_default(),
        weekday: "sunday".into(),
        weekend: "saturday".into(),
        ..Gantt::default()
    };
    if let Some(th) = config::get(&entries, "theme").and_then(super::theme_from_str) {
        chart.theme = th;
        chart.theme_explicit = true;
    }
    chart.theme_variables = config::theme_variables(&entries);
    if let Some(mode) = super::frontmatter_value(source, "displayMode") {
        chart.display_mode = mode;
    }
    let body = super::xychart::preprocess(body);
    let toks = Lexer::new(&body).tokens()?;
    let mut p = Parser {
        toks,
        pos: 0,
        db: Db {
            chart,
            current_section: String::new(),
            task_count: 0,
            last_task_id: None,
        },
    };
    p.start()?;
    Ok(p.db.chart)
}

/// `config.gantt` (frontmatter or init directive) over mermaid's defaults.
fn read_config(e: &[(String, String)]) -> GanttConfig {
    let mut c = GanttConfig::default();
    let num = |key: &str, slot: &mut f64| {
        if let Some(v) = config::get(e, &format!("gantt.{key}"))
            .map(crate::datetime::js_to_number)
            .filter(|v| v.is_finite())
        {
            *slot = v;
        }
    };
    num("titleTopMargin", &mut c.title_top_margin);
    num("barHeight", &mut c.bar_height);
    num("barGap", &mut c.bar_gap);
    num("topPadding", &mut c.top_padding);
    num("rightPadding", &mut c.right_padding);
    num("leftPadding", &mut c.left_padding);
    num("gridLineStartPadding", &mut c.grid_line_start_padding);
    num("fontSize", &mut c.font_size);
    num("sectionFontSize", &mut c.section_font_size);
    num("numberSectionStyles", &mut c.number_section_styles);
    num("useWidth", &mut c.width);
    if let Some(v) = config::get(e, "gantt.axisFormat") {
        c.axis_format = v.to_string();
    }
    if let Some(v) = config::get(e, "gantt.tickInterval") {
        c.tick_interval = Some(v.to_string());
    }
    if let Some(v) = config::get(e, "gantt.topAxis") {
        c.top_axis = v == "true";
    }
    if let Some(v) = config::get(e, "gantt.displayMode") {
        c.display_mode = v.to_string();
    }
    c
}

/// `commonDb.setDiagramTitle`: sanitised (leading whitespace is kept).
fn title_text(t: &str) -> String {
    super::xychart::sanitize(t)
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Gantt,
    Nl,
    Eof,
    DateFormat(String),
    InclusiveEndDates,
    TopAxis,
    AxisFormat(String),
    TickInterval(String),
    Includes(String),
    Excludes(String),
    TodayMarker(String),
    Weekday(String),
    Weekend(String),
    Title(String),
    AccTitle,
    AccTitleValue(String),
    AccDescr,
    AccDescrValue(String),
    AccDescrMultiline(String),
    Section(String),
    TaskTxt(String),
    TaskData(String),
    Click(String),
    Href(String),
    CallbackName(String),
    CallbackArgs(String),
    /// A token the grammar has no place for (`date`, `accDescription`, a
    /// lone `:`, an invalid character).
    Stray(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Initial,
    Click,
    Href,
    CallbackName,
    CallbackArgs,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

struct Lexer<'a> {
    s: &'a str,
    pos: usize,
    stack: Vec<State>,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The length of a case-insensitive ASCII literal at the start of `s`.
fn lit(s: &str, l: &str) -> Option<usize> {
    let b = s.as_bytes();
    (b.len() >= l.len() && b[..l.len()].eq_ignore_ascii_case(l.as_bytes())).then_some(l.len())
}

/// The length of a run of characters matching `f` at the start of `s`.
fn run(s: &str, f: impl Fn(char) -> bool) -> usize {
    s.char_indices()
        .find(|&(_, c)| !f(c))
        .map_or(s.len(), |(i, _)| i)
}

/// One whitespace character (`\s`) at the start of `s`.
fn one_space(s: &str) -> Option<usize> {
    s.chars()
        .next()
        .filter(|c| c.is_whitespace())
        .map(char::len_utf8)
}

/// JavaScript's `substr(n)`: the text after its first `n` characters (the
/// keyword and the one whitespace character after it).
fn substr(s: &str, n: usize) -> String {
    s.chars().skip(n).collect()
}

/// `<keyword>\s[^…]+`: the keyword, one whitespace character, then at least
/// one character not in `stop`.
fn keyword_value(s: &str, kw: &str, stop: &[char]) -> Option<usize> {
    let k = lit(s, kw)?;
    let sp = one_space(&s[k..])?;
    let v = run(&s[k + sp..], |c| !stop.contains(&c));
    (v > 0).then_some(k + sp + v)
}

impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Lexer<'a> {
        Lexer {
            s,
            pos: 0,
            stack: vec![State::Initial],
        }
    }

    fn state(&self) -> State {
        *self.stack.last().unwrap_or(&State::Initial)
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    fn tokens(mut self) -> Result<Vec<Tok>> {
        let mut out = Vec::new();
        loop {
            let t = self.next()?;
            let eof = t == Tok::Eof;
            out.push(t);
            if eof {
                return Ok(out);
            }
        }
    }

    /// Consume `n` bytes and return them.
    fn take(&mut self, n: usize) -> &'a str {
        let t = &self.s[self.pos..self.pos + n];
        self.pos += n;
        t
    }

    fn next(&mut self) -> Result<Tok> {
        loop {
            let rest = &self.s[self.pos..];
            if rest.is_empty() {
                return Ok(Tok::Eof);
            }
            if let Some(t) = self.rule(rest)? {
                return Ok(t);
            }
        }
    }

    /// Match one rule at the start of `rest`; `Ok(None)` when it was skipped
    /// (whitespace, comments, state changes).
    fn rule(&mut self, rest: &'a str) -> Result<Option<Tok>> {
        match self.state() {
            State::Click => {
                if let Some(c) = rest.chars().next().filter(|c| c.is_whitespace()) {
                    self.take(c.len_utf8());
                    self.pop();
                    return Ok(None);
                }
                let n = run(rest, |c| !c.is_whitespace());
                return Ok(Some(Tok::Click(self.take(n).to_string())));
            }
            State::Href => {
                if rest.starts_with('"') {
                    self.take(1);
                    self.pop();
                    return Ok(None);
                }
                let n = run(rest, |c| c != '"');
                return Ok(Some(Tok::Href(self.take(n).to_string())));
            }
            State::CallbackName => {
                if let Some(inner) = rest.strip_prefix('(') {
                    let ws = run(inner, char::is_whitespace);
                    if inner[ws..].starts_with(')') {
                        self.take(2 + ws);
                        self.pop();
                    } else {
                        self.take(1);
                        self.pop();
                        self.stack.push(State::CallbackArgs);
                    }
                    return Ok(None);
                }
                let n = run(rest, |c| c != '(');
                return Ok(Some(Tok::CallbackName(self.take(n).to_string())));
            }
            State::CallbackArgs => {
                if rest.starts_with(')') {
                    self.take(1);
                    self.pop();
                    return Ok(None);
                }
                let n = run(rest, |c| c != ')');
                return Ok(Some(Tok::CallbackArgs(self.take(n).to_string())));
            }
            State::AccTitle | State::AccDescr => {
                let title = self.state() == State::AccTitle;
                let n = run(rest, |c| c != '\n');
                let v = self.take(n).to_string();
                self.pop();
                return Ok(Some(if title {
                    Tok::AccTitleValue(v)
                } else {
                    Tok::AccDescrValue(v)
                }));
            }
            State::AccDescrMultiline => {
                if rest.starts_with('}') {
                    self.take(1);
                    self.pop();
                    return Ok(None);
                }
                let n = run(rest, |c| c != '}');
                return Ok(Some(Tok::AccDescrMultiline(self.take(n).to_string())));
            }
            State::Initial => {}
        }

        if rest.starts_with("%%{") {
            return Err(Error::Parse("gantt: unterminated directive".into()));
        }
        // accTitle\s*":"\s* / accDescr\s*":"\s* / accDescr\s*"{"\s*
        for (kw, open, state) in [
            ("accTitle", ':', State::AccTitle),
            ("accDescr", ':', State::AccDescr),
            ("accDescr", '{', State::AccDescrMultiline),
        ] {
            if let Some(k) = lit(rest, kw) {
                let ws = run(&rest[k..], char::is_whitespace);
                if rest[k + ws..].starts_with(open) {
                    let ws2 = run(&rest[k + ws + 1..], char::is_whitespace);
                    self.take(k + ws + 1 + ws2);
                    self.stack.push(state);
                    return Ok(match state {
                        State::AccTitle => Some(Tok::AccTitle),
                        State::AccDescr => Some(Tok::AccDescr),
                        _ => None,
                    });
                }
            }
        }
        // Comments: `%%[^\n]*`, `[^\}]\%+[^\n]*`, `\%+[^\n]*[\n]*`.
        if rest.starts_with("%%") {
            let n = run(rest, |c| c != '\n');
            self.take(n);
            return Ok(None);
        }
        let mut cs = rest.chars();
        if let (Some(c0), Some('%')) = (cs.next(), cs.next()) {
            if c0 != '}' {
                let n = c0.len_utf8() + run(&rest[c0.len_utf8()..], |c| c != '\n');
                self.take(n);
                return Ok(None);
            }
        }
        if rest.starts_with('%') {
            let n = run(rest, |c| c != '\n');
            let m = run(&rest[n..], |c| c == '\n');
            self.take(n + m);
            return Ok(None);
        }
        if rest.starts_with('\n') {
            let n = run(rest, |c| c == '\n');
            self.take(n);
            return Ok(Some(Tok::Nl));
        }
        let ws = run(rest, char::is_whitespace);
        if ws > 0 {
            self.take(ws);
            return Ok(None);
        }
        // href[\s]+["] / call[\s]+ / click[\s]+
        if let Some(k) = lit(rest, "href") {
            let ws = run(&rest[k..], char::is_whitespace);
            if ws > 0 && rest[k + ws..].starts_with('"') {
                self.take(k + ws + 1);
                self.stack.push(State::Href);
                return Ok(None);
            }
        }
        for (kw, state) in [("call", State::CallbackName), ("click", State::Click)] {
            if let Some(k) = lit(rest, kw) {
                let ws = run(&rest[k..], char::is_whitespace);
                if ws > 0 {
                    self.take(k + ws);
                    self.stack.push(state);
                    return Ok(None);
                }
            }
        }
        // Literal keywords, which only match at a word boundary.
        let bounded = |n: usize| -> Option<usize> {
            let after = rest[n..].chars().next();
            (!after.is_some_and(is_word)).then_some(n)
        };
        if let Some(n) = lit(rest, "gantt").and_then(bounded) {
            self.take(n);
            return Ok(Some(Tok::Gantt));
        }
        let stop = ['#', '\n', ';'];
        if let Some(n) = keyword_value(rest, "dateFormat", &stop) {
            return Ok(Some(Tok::DateFormat(substr(self.take(n), 11))));
        }
        if let Some(n) = lit(rest, "inclusiveEndDates").and_then(bounded) {
            self.take(n);
            return Ok(Some(Tok::InclusiveEndDates));
        }
        if let Some(n) = lit(rest, "topAxis").and_then(bounded) {
            self.take(n);
            return Ok(Some(Tok::TopAxis));
        }
        type Make = fn(String) -> Tok;
        let valued: [(&str, usize, Make); 4] = [
            ("axisFormat", 11, Tok::AxisFormat),
            ("tickInterval", 13, Tok::TickInterval),
            ("includes", 9, Tok::Includes),
            ("excludes", 9, Tok::Excludes),
        ];
        for (kw, skip, make) in valued {
            if let Some(n) = keyword_value(rest, kw, &stop) {
                return Ok(Some(make(substr(self.take(n), skip))));
            }
        }
        if let Some(n) = keyword_value(rest, "todayMarker", &['\n', ';']) {
            return Ok(Some(Tok::TodayMarker(substr(self.take(n), 12))));
        }
        for (kw, days, weekend) in [
            (
                "weekday",
                &[
                    "monday",
                    "tuesday",
                    "wednesday",
                    "thursday",
                    "friday",
                    "saturday",
                    "sunday",
                ][..],
                false,
            ),
            ("weekend", &["friday", "saturday"][..], true),
        ] {
            if let Some(k) = lit(rest, kw) {
                let ws = run(&rest[k..], char::is_whitespace);
                if ws > 0 {
                    for day in days {
                        if let Some(n) = lit(&rest[k + ws..], day).and_then(|n| bounded(k + ws + n))
                        {
                            self.take(n);
                            let day = day.to_string();
                            return Ok(Some(if weekend {
                                Tok::Weekend(day)
                            } else {
                                Tok::Weekday(day)
                            }));
                        }
                    }
                }
            }
        }
        // \d\d\d\d"-"\d\d"-"\d\d
        let b = rest.as_bytes();
        let d = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
        let date = (0..4).all(d)
            && b.get(4) == Some(&b'-')
            && d(5)
            && d(6)
            && b.get(7) == Some(&b'-')
            && d(8)
            && d(9);
        if date && bounded(10).is_some() {
            return Ok(Some(Tok::Stray(self.take(10).to_string())));
        }
        if let Some(n) = keyword_value(rest, "title", &['\n']) {
            return Ok(Some(Tok::Title(substr(self.take(n), 6))));
        }
        if let Some(n) = keyword_value(rest, "accDescription", &stop) {
            return Ok(Some(Tok::Stray(self.take(n).to_string())));
        }
        if let Some(n) = keyword_value(rest, "section", &['\n']) {
            return Ok(Some(Tok::Section(substr(self.take(n), 8))));
        }
        let n = run(rest, |c| c != ':' && c != '\n');
        if n > 0 {
            return Ok(Some(Tok::TaskTxt(self.take(n).to_string())));
        }
        if let Some(data) = rest.strip_prefix(':') {
            let n = run(data, |c| !stop.contains(&c));
            if n > 0 {
                return Ok(Some(Tok::TaskData(self.take(1 + n).to_string())));
            }
            return Ok(Some(Tok::Stray(self.take(1).to_string())));
        }
        let c = rest.chars().next().map_or(1, char::len_utf8);
        Ok(Some(Tok::Stray(self.take(c).to_string())))
    }
}

// ---------------------------------------------------------------------------
// Grammar and ganttDb
// ---------------------------------------------------------------------------

struct Db {
    chart: Gantt,
    current_section: String,
    task_count: usize,
    last_task_id: Option<String>,
}

const TAGS: [&str; 5] = ["active", "done", "crit", "milestone", "vert"];

impl Db {
    /// `ganttDb.addTask(descr, data)`.
    fn add_task(&mut self, descr: &str, data: &str) -> Result<()> {
        let ds = data.strip_prefix(':').unwrap_or(data);
        let mut parts: Vec<String> = ds.split(',').map(str::to_string).collect();
        let mut task = GanttTask {
            section: self.current_section.clone(),
            text: descr.to_string(),
            prev_task_id: self.last_task_id.clone(),
            order: self.chart.tasks.len(),
            ..GanttTask::default()
        };
        // getTaskTags: leading tags, in any order and repeated.
        loop {
            let mut found = false;
            for tag in TAGS {
                let Some(first) = parts.first() else {
                    return Err(Error::Parse(format!("gantt: task `{descr}` has no data")));
                };
                if first.trim() == tag && !first.trim_start().is_empty() {
                    let flag = match tag {
                        "active" => &mut task.active,
                        "done" => &mut task.done,
                        "crit" => &mut task.crit,
                        "milestone" => &mut task.milestone,
                        _ => &mut task.vert,
                    };
                    *flag = true;
                    parts.remove(0);
                    found = true;
                }
            }
            if !found {
                break;
            }
        }
        let parts: Vec<&str> = parts.iter().map(|p| p.trim()).collect();
        let mut auto_id = || {
            self.task_count += 1;
            format!("task{}", self.task_count)
        };
        match parts.as_slice() {
            [end] => {
                task.id = auto_id();
                task.end = end.to_string();
            }
            [start, end] => {
                task.id = auto_id();
                task.start = Some(start.to_string());
                task.end = end.to_string();
            }
            [id, start, end] => {
                task.id = id.to_string();
                task.start = Some(start.to_string());
                task.end = end.to_string();
            }
            _ => {
                return Err(Error::Parse(format!(
                    "gantt: task `{descr}` has {} fields",
                    parts.len()
                )))
            }
        }
        self.last_task_id = Some(task.id.clone());
        self.chart.tasks.push(task);
        Ok(())
    }

    /// `setClass(ids, 'clickable')`, as `setLink` and `setClickEvent` do.
    fn set_clickable(&mut self, ids: &str) {
        for id in ids.split(',') {
            if let Some(t) = self.chart.tasks.iter_mut().rev().find(|t| t.id == id) {
                t.classes.push("clickable".into());
            }
        }
    }
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    db: Db,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        self.pos += 1;
        t
    }

    fn error(&self, what: &str) -> Error {
        Error::Parse(format!("gantt: {what} at token {:?}", self.peek()))
    }

    fn start(&mut self) -> Result<()> {
        if self.bump() != Tok::Gantt {
            return Err(self.error("expected `gantt`"));
        }
        loop {
            match self.bump() {
                Tok::Eof => return Ok(()),
                Tok::Nl => {}
                t => self.statement(t)?,
            }
        }
    }

    fn statement(&mut self, t: Tok) -> Result<()> {
        let c = &mut self.db.chart;
        match t {
            Tok::DateFormat(v) => c.date_format = v,
            Tok::InclusiveEndDates => c.inclusive_end_dates = true,
            // mermaid's grammar calls `yy.TopAxis()`, which ganttDb does not
            // define: the statement fails to parse.
            Tok::TopAxis => return Err(Error::Parse("gantt: yy.TopAxis is not a function".into())),
            Tok::AxisFormat(v) => c.axis_format = v,
            Tok::TickInterval(v) => c.tick_interval = Some(v),
            Tok::Includes(v) => c.includes = split_dates(&v),
            Tok::Excludes(v) => c.excludes = split_dates(&v),
            Tok::TodayMarker(v) => c.today_marker = v,
            Tok::Weekday(v) => c.weekday = v,
            Tok::Weekend(v) => c.weekend = v,
            Tok::Title(v) => c.title = title_text(&v),
            Tok::AccTitle => match self.bump() {
                Tok::AccTitleValue(v) => {
                    self.db.chart.acc_title = Some(super::xychart::sanitize(v.trim()))
                }
                _ => return Err(self.error("expected an accTitle value")),
            },
            Tok::AccDescr => match self.bump() {
                Tok::AccDescrValue(v) => self.db.chart.acc_descr = Some(acc_descr(&v)),
                _ => return Err(self.error("expected an accDescr value")),
            },
            Tok::AccDescrMultiline(v) => c.acc_descr = Some(acc_descr(&v)),
            Tok::Section(v) => self.db.current_section = v,
            Tok::TaskTxt(descr) => match self.bump() {
                Tok::TaskData(data) => self.db.add_task(&descr, &data)?,
                _ => return Err(self.error("expected task data")),
            },
            Tok::Click(ids) => {
                // click callbackname [callbackargs] [href]
                // click href [callbackname [callbackargs]]
                let mut any = false;
                match self.peek().clone() {
                    Tok::CallbackName(_) => {
                        self.bump();
                        self.db.set_clickable(&ids);
                        if matches!(self.peek(), Tok::CallbackArgs(_)) {
                            self.bump();
                        }
                        if matches!(self.peek(), Tok::Href(_)) {
                            self.bump();
                            self.db.set_clickable(&ids);
                        }
                        any = true;
                    }
                    Tok::Href(_) => {
                        self.bump();
                        self.db.set_clickable(&ids);
                        if matches!(self.peek(), Tok::CallbackName(_)) {
                            self.bump();
                            self.db.set_clickable(&ids);
                            if matches!(self.peek(), Tok::CallbackArgs(_)) {
                                self.bump();
                            }
                        }
                        any = true;
                    }
                    _ => {}
                }
                if !any {
                    return Err(self.error("expected `href` or `call` after `click`"));
                }
            }
            other => return Err(Error::Parse(format!("gantt: unexpected token {other:?}"))),
        }
        Ok(())
    }
}

/// `commonDb.setAccDescription`: sanitised, with each line's leading
/// whitespace removed (`/\n\s+/g` → `\n`).
pub(crate) fn acc_descr(v: &str) -> String {
    let s = super::xychart::sanitize(v.trim());
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek().is_some_and(|c| c.is_whitespace()) {
            while chars.peek().is_some_and(|c| c.is_whitespace()) {
                chars.next();
            }
        }
    }
    out
}

/// `setIncludes` / `setExcludes`: lowercased and split on whitespace and
/// commas.
fn split_dates(v: &str) -> Vec<String> {
    // `split(/[\s,]+/)`: each run of separators splits once, so empty strings
    // only appear at the ends.
    let sep = |c: char| c.is_whitespace() || c == ',';
    let lower = v.to_lowercase();
    let mut out = vec![String::new()];
    let mut in_sep = false;
    for c in lower.chars() {
        if sep(c) {
            if !in_sep {
                out.push(String::new());
            }
            in_sep = true;
        } else {
            in_sep = false;
            if let Some(last) = out.last_mut() {
                last.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Gantt {
        parse(src, src).unwrap()
    }

    #[test]
    fn parses_tasks_and_settings() {
        let g = p("gantt\n  title A Gantt\n  dateFormat  YYYY-MM-DD\n  excludes weekdays 2014-01-10\n  section S1\n  A task :a1, 2014-01-01, 30d\n  Next :after a1  , 20d\n  section S2\n  Crit :crit, done, 24h\n");
        assert_eq!(g.title, "A Gantt");
        assert_eq!(g.date_format, " YYYY-MM-DD");
        assert_eq!(g.excludes, vec!["weekdays", "2014-01-10"]);
        assert_eq!(g.tasks.len(), 3);
        let t = &g.tasks[1];
        assert_eq!(t.text, "Next ");
        assert_eq!(t.id, "task1");
        assert_eq!(t.start.as_deref(), Some("after a1"));
        assert_eq!(t.end, "20d");
        assert_eq!(t.prev_task_id.as_deref(), Some("a1"));
        let t = &g.tasks[2];
        assert!(t.crit && t.done && !t.active);
        assert_eq!(t.section, "S2");
        assert_eq!(t.start, None);
        assert_eq!(t.prev_task_id.as_deref(), Some("task1"));
    }

    #[test]
    fn hashes_and_semicolons_end_values() {
        let g = p("gantt\n  title #; Hash #;!\n  section #;S\n  #;A task :a1, 2014-01-01, 30d\n");
        assert_eq!(g.title, "#; Hash #;!");
        assert_eq!(g.tasks[0].section, "#;S");
        assert_eq!(g.tasks[0].text, "#;A task ");
    }

    #[test]
    fn clicks_mark_tasks_clickable() {
        let g = p("gantt\n  a :cl1, 2014-01-07, 3d\n  b :cl2, after cl1, 3d\n  click cl1 href \"https://example.com/\"\n  click cl2 call cb(\"x\", y) href \"z\"\n");
        assert_eq!(g.tasks[0].classes, vec!["clickable"]);
        assert_eq!(g.tasks[1].classes, vec!["clickable", "clickable"]);
    }

    #[test]
    fn values_follow_any_whitespace() {
        let g = p("gantt\n  title\u{a0}A\n  dateFormat\u{a0}YYYY-MM-DD\n  section\u{3000}S\n  a :a1, 2014-01-01, 1d\n");
        assert_eq!(g.title, "A");
        assert_eq!(g.date_format, "YYYY-MM-DD");
        assert_eq!(g.tasks[0].section, "S");
    }

    #[test]
    fn excludes_split_on_runs() {
        assert_eq!(
            split_dates("\tweekends, 2021-10-01,2021-10-04"),
            vec!["", "weekends", "2021-10-01", "2021-10-04"]
        );
    }

    #[test]
    fn stray_tokens_are_errors() {
        assert!(parse("gantt\n  2014-01-01 x: 1d\n", "gantt\n  2014-01-01 x: 1d\n").is_err());
        assert!(parse("gantt\n  a :\n", "gantt\n  a :\n").is_err());
    }
}
