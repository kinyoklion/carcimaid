//! Entity relationship diagram layout.
//!
//! mermaid draws ER diagrams through its unified (dagre-wrapper) renderer:
//! entities are `erBox` nodes, relationships are edges with cardinality
//! markers at both ends, and a self-relationship is split through two hidden
//! waypoints like any self-loop. This sizes every entity box the way `erBox`
//! does (its labels are markdown, measured as mermaid's SVG text would be),
//! hands the graph to the shared dagre layout, and clips the edge routes to
//! the boxes as `insertEdge` does.

use std::collections::HashMap;

use crate::ir::{Edge, EdgeStyle, ErDiagram, ErEntity, Flowchart, Node, NodeShape};
use crate::layout::state::intersect_rect;
use crate::layout::LaidOutFlowchart;
use crate::text::Family;
use crate::theme::ThemeVariables;

/// `config.er.diagramPadding` (20) and `entityPadding` (15), each grown by a
/// quarter for SVG labels.
const PADDING: f64 = 25.0;
const TEXT_PADDING: f64 = 18.75;
/// `config.er.minEntityWidth`.
const MIN_ENTITY_WIDTH: f64 = 100.0;
/// The width mermaid wraps markdown labels at.
const WRAP: f64 = 200.0;
/// mermaid's ER spacing defaults (`nodeSpacing` / `rankSpacing`).
const NODE_SPACING: f64 = 140.0;
const RANK_SPACING: f64 = 80.0;

/// How a markdown word is emphasised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordType {
    Normal,
    Strong,
    Em,
}

/// A word of a label line.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub ty: WordType,
}

/// The font a label is drawn in (from its node's label styles).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    pub family: Family,
    pub size: f64,
    pub bold: bool,
}

impl Default for Font {
    fn default() -> Self {
        crate::text::Font::default().into()
    }
}

impl From<crate::text::Font> for Font {
    fn from(f: crate::text::Font) -> Self {
        Font {
            family: f.family,
            size: f.size,
            bold: false,
        }
    }
}

impl Font {
    pub(crate) fn face(&self) -> crate::text::Font {
        crate::text::Font {
            family: self.family,
            size: self.size,
        }
    }
}

/// A measured label: its lines of words and its text box.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub lines: Vec<Vec<Word>>,
    /// mermaid replaced the first row's words with their plain text (labels
    /// with `~generic~` types).
    pub raw_first: bool,
    /// The text box's left edge relative to the text origin.
    pub left: f64,
    pub width: f64,
    pub height: f64,
}

impl Label {
    /// The height, or `blank` for a label without text.
    pub(crate) fn height_or(&self, blank: f64) -> f64 {
        if self.height == 0.0 {
            blank
        } else {
            self.height
        }
    }
}

/// An entity's box geometry, relative to its centre.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityShape {
    /// No attributes: a plain rect with the name (`drawRect`).
    Plain {
        label: Label,
        width: f64,
        height: f64,
    },
    /// The name above an attribute table.
    Table(Table),
}

/// An entity with attributes.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub width: f64,
    pub height: f64,
    pub name: Label,
    /// The name row's height (text plus padding).
    pub name_height: f64,
    /// Each attribute row: its y offset below the name row, its height, and
    /// its type / name / keys / comment labels.
    pub rows: Vec<(f64, f64, [Label; 4])>,
    /// The type / name / keys / comment column widths.
    pub columns: [f64; 4],
    pub keys_present: bool,
    pub comment_present: bool,
}

impl EntityShape {
    pub fn size(&self) -> (f64, f64) {
        match self {
            EntityShape::Plain { width, height, .. } => (*width, *height),
            EntityShape::Table(t) => (t.width, t.height),
        }
    }
}

/// A laid-out entity, with the styles mermaid derived for it.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityBox {
    /// Index into `diagram.entities`.
    pub entity: usize,
    pub shape: EntityShape,
    /// `styles2String`'s node and label styles.
    pub node_style: String,
    pub label_style: String,
}

/// A relationship edge as drawn (a self-relationship becomes three).
#[derive(Debug, Clone, PartialEq)]
pub struct ErEdge {
    pub id: String,
    /// The label, `None` when empty.
    pub label: Option<Label>,
    pub marker_start: Option<&'static str>,
    pub marker_end: Option<&'static str>,
    pub dashed: bool,
}

/// A laid-out ER diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutEr {
    /// Node and edge geometry; node ids are mermaid's entity ids and the
    /// self-loop waypoint ids.
    pub chart: LaidOutFlowchart,
    pub diagram: ErDiagram,
    /// Node id → entity box (waypoints have none).
    pub boxes: HashMap<String, EntityBox>,
    /// The edges, indexed like the layout's edge `index`.
    pub edges: Vec<ErEdge>,
    /// Each layout edge's final route (indexed like `chart.edges`).
    pub routes: Vec<Vec<(f64, f64)>>,
}

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

/// Whether `c` counts as punctuation for emphasis flanking.
fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace())
}

/// mermaid's `markdownToLines` over `marked`'s inline lexer: `<br>` and
/// newlines break lines, `**` / `__` make words strong and `*` / `_` make
/// them emphasised (the innermost wins), and each piece of text splits into
/// words at spaces.
pub fn markdown_lines(text: &str) -> Vec<Vec<Word>> {
    let text = replace_br(text);
    if text.trim().is_empty() {
        // `marked` lexes a blank label as a `space` token, whose raw text
        // mermaid keeps as one word.
        return if text.is_empty() {
            vec![Vec::new()]
        } else {
            vec![vec![Word {
                text,
                ty: WordType::Normal,
            }]]
        };
    }
    // Collapse blank lines and strip each line's indentation (`dedent`,
    // then the paragraph's own trimming).
    let mut src = String::new();
    for l in text.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
        if !src.is_empty() {
            src.push('\n');
        }
        src.push_str(l);
    }
    let mut lines: Vec<Vec<Word>> = vec![Vec::new()];
    // Any block but a paragraph is one word: its source.
    let (blocks, src) = leading_blocks(&src);
    lines[0].extend(blocks.into_iter().map(|text| Word {
        text,
        ty: WordType::Normal,
    }));
    let pieces = emphasis(src);
    for (s, ty, html) in pieces {
        if html {
            lines.last_mut().unwrap().push(Word {
                text: s,
                ty: WordType::Normal,
            });
            continue;
        }
        for (i, line) in s.split('\n').enumerate() {
            if i > 0 {
                lines.push(Vec::new());
            }
            for w in line.split(' ').filter(|w| !w.is_empty()) {
                lines.last_mut().unwrap().push(Word {
                    text: w.replace("&#39;", "'"),
                    ty,
                });
            }
        }
    }
    lines
}

/// Split the headings, rules, lists and quotes at the start of `src` off the
/// paragraph after them. (Lists and quotes run on to the end.)
fn leading_blocks(mut src: &str) -> (Vec<String>, &str) {
    let mut blocks = Vec::new();
    while !src.is_empty() {
        let line = src.split('\n').next().unwrap_or(src);
        if is_heading(line) || is_rule(line) {
            blocks.push(line.to_string());
            src = src[line.len()..].trim_start_matches('\n');
        } else if line.starts_with('>') || is_list_item(line) {
            blocks.push(src.to_string());
            src = "";
        } else {
            break;
        }
    }
    (blocks, src)
}

fn is_heading(line: &str) -> bool {
    let text = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - text.len())) && (text.is_empty() || text.starts_with(' '))
}

fn is_rule(line: &str) -> bool {
    ['-', '*', '_'].iter().any(|&c| {
        line.chars().filter(|&x| x == c).count() >= 3 && line.chars().all(|x| x == c || x == ' ')
    })
}

fn is_list_item(line: &str) -> bool {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let marker = match digits {
        0 => line.starts_with(['-', '*', '+']),
        1..=9 => line[digits..].starts_with(['.', ')']),
        _ => false,
    };
    marker && (line.len() == digits + 1 || line[digits + 1..].starts_with(' '))
}

/// The length of the inline element at the start of `chars` that mermaid leaves
/// out of an SVG label altogether, if there is one: a code span, a link or
/// image, or struck-out text. `prev` is the character before it.
fn dropped_inline(chars: &[char], prev: Option<char>) -> Option<usize> {
    let run = |at: usize, c: char| chars[at..].iter().take_while(|&&x| x == c).count();
    let find = |from: usize, c: char| {
        let at = chars[from..].iter().position(|&x| x == c)?;
        Some(from + at)
    };
    match chars[0] {
        '`' if prev != Some('`') => {
            let n = run(0, '`');
            let mut i = n;
            while let Some(at) = find(i, '`') {
                let m = run(at, '`');
                if m == n {
                    return Some(at + m);
                }
                i = at + m;
            }
            None
        }
        '~' if prev != Some('~') => {
            let n = run(0, '~');
            if n > 2 || chars.get(n).is_none_or(|c| c.is_whitespace()) {
                return None;
            }
            let mut i = n;
            while let Some(at) = find(i, '~') {
                let m = run(at, '~');
                if m == n && !chars[at - 1].is_whitespace() {
                    return Some(at + m);
                }
                i = at + m;
            }
            None
        }
        '!' if chars.get(1) == Some(&'[') => dropped_inline(&chars[1..], None).map(|n| n + 1),
        '[' => {
            let close = find(1, ']')?;
            if chars.get(close + 1) != Some(&'(') {
                return None;
            }
            find(close + 2, ')').map(|end| end + 1)
        }
        'h' | 'w' if !prev.is_some_and(char::is_alphanumeric) => {
            let word: String = chars
                .iter()
                .take_while(|c| !c.is_whitespace() && **c != '<')
                .collect();
            let host = ["https://", "http://", "www."]
                .iter()
                .find_map(|p| word.strip_prefix(p))?;
            if !host.starts_with(char::is_alphanumeric) || !host.contains('.') {
                return None;
            }
            // Closing punctuation is not part of a bare URL.
            let url = word.trim_end_matches(|c: char| "?!.,:;*_'\"~)".contains(c));
            Some(url.chars().count())
        }
        _ => None,
    }
}

/// `<br>`, `<br/>`, `<br />` → newline.
fn replace_br(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("<br") {
        let after = &rest[i + 3..];
        let ws = after.len() - after.trim_start().len();
        let tail = &after[ws..];
        let end = if tail.starts_with("/>") {
            Some(ws + 2)
        } else if tail.starts_with('>') {
            Some(ws + 1)
        } else {
            None
        };
        out.push_str(&rest[..i]);
        match end {
            Some(n) => {
                out.push('\n');
                rest = &after[n..];
            }
            None => {
                out.push_str("<br");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// One run of text or of `*` / `_` delimiters.
struct Piece {
    text: String,
    ty: Option<WordType>,
    delim: Option<Delim>,
    /// An inline HTML tag, which mermaid keeps as one plain word.
    html: bool,
    /// A backslash escape (`\*`) or a [`dropped_inline`] element, which `marked`
    /// lexes as its own token and mermaid drops.
    escape: bool,
}

struct Delim {
    ch: char,
    count: usize,
    orig: usize,
    open: bool,
    close: bool,
    /// Whether it opened / closed an emphasis.
    opened: bool,
    closed: bool,
}

/// CommonMark's emphasis algorithm: the text split into runs, each with the
/// innermost emphasis around it. Neighbouring runs of the same kind merge
/// (`marked` merges adjacent text tokens).
fn emphasis(src: &str) -> Vec<(String, WordType, bool)> {
    let chars: Vec<char> = src.chars().collect();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '*' || c == '_' {
            let mut j = i;
            while j < chars.len() && chars[j] == c {
                j += 1;
            }
            let before = if i == 0 { None } else { Some(chars[i - 1]) };
            let after = chars.get(j).copied();
            let ws = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let punct = |c: Option<char>| c.is_some_and(is_punct);
            let left = !ws(after) && (!punct(after) || ws(before) || punct(before));
            let right = !ws(before) && (!punct(before) || ws(after) || punct(after));
            let (open, close) = if c == '*' {
                (left, right)
            } else {
                (
                    left && (!right || punct(before)),
                    right && (!left || punct(after)),
                )
            };
            pieces.push(Piece {
                text: String::new(),
                ty: None,
                delim: Some(Delim {
                    ch: c,
                    count: j - i,
                    orig: j - i,
                    open,
                    close,
                    opened: false,
                    closed: false,
                }),
                html: false,
                escape: false,
            });
            i = j;
        } else if let Some(n) = dropped_inline(&chars[i..], i.checked_sub(1).map(|p| chars[p])) {
            pieces.push(Piece {
                text: String::new(),
                ty: None,
                delim: None,
                html: false,
                escape: true,
            });
            i += n;
        } else if c == '\\' && chars.get(i + 1).is_some_and(char::is_ascii_punctuation) {
            pieces.push(Piece {
                text: String::new(),
                ty: None,
                delim: None,
                html: false,
                escape: true,
            });
            i += 2;
        } else if let Some(n) = html_tag(&chars[i..]) {
            pieces.push(Piece {
                text: chars[i..i + n].iter().collect(),
                ty: None,
                delim: None,
                html: true,
                escape: false,
            });
            i += n;
        } else {
            let mut j = i + 1;
            while j < chars.len()
                && chars[j] != '*'
                && chars[j] != '_'
                && dropped_inline(&chars[j..], Some(chars[j - 1])).is_none()
                && !(chars[j] == '<' && html_tag(&chars[j..]).is_some())
                && !(chars[j] == '\\' && chars.get(j + 1).is_some_and(char::is_ascii_punctuation))
            {
                j += 1;
            }
            pieces.push(Piece {
                text: chars[i..j].iter().collect(),
                ty: None,
                delim: None,
                html: false,
                escape: false,
            });
            i = j;
        }
    }
    // Process emphasis: match each closer with the nearest opener.
    let mut c = 0;
    while c < pieces.len() {
        let closes = pieces[c]
            .delim
            .as_ref()
            .is_some_and(|d| d.close && d.count > 0);
        if !closes {
            c += 1;
            continue;
        }
        let (ch, c_orig, c_open) = {
            let d = pieces[c].delim.as_ref().unwrap();
            (d.ch, d.orig, d.open)
        };
        let opener = (0..c).rev().find(|&o| {
            pieces[o].delim.as_ref().is_some_and(|d| {
                d.ch == ch
                    && d.open
                    && d.count > 0
                    && !((d.close || c_open)
                        && (d.orig + c_orig) % 3 == 0
                        && !(d.orig % 3 == 0 && c_orig % 3 == 0))
            })
        });
        let Some(o) = opener else {
            c += 1;
            continue;
        };
        let oc = pieces[o].delim.as_ref().unwrap().count;
        let cc = pieces[c].delim.as_ref().unwrap().count;
        let used = if oc >= 2 && cc >= 2 { 2 } else { 1 };
        let ty = if used == 2 {
            WordType::Strong
        } else {
            WordType::Em
        };
        for p in &mut pieces[o + 1..c] {
            // Delimiters in between can no longer match.
            if let Some(d) = &mut p.delim {
                d.open = false;
                d.close = false;
            }
            if p.ty.is_none() {
                p.ty = Some(ty);
            }
        }
        let d = pieces[o].delim.as_mut().unwrap();
        d.count -= used;
        d.opened = true;
        let d = pieces[c].delim.as_mut().unwrap();
        d.count -= used;
        d.closed = true;
        if pieces[c].delim.as_ref().unwrap().count == 0 {
            c += 1;
        }
    }
    let mut out: Vec<(String, WordType, bool)> = Vec::new();
    // Where one element ends and the next begins, text tokens do not merge.
    let boundary = || (String::new(), WordType::Normal, false);
    for p in pieces {
        if p.escape {
            // The escape token separates the text tokens around it.
            out.push(boundary());
            continue;
        }
        if p.delim.as_ref().is_some_and(|d| d.closed) {
            out.push(boundary());
        }
        let opened = p.delim.as_ref().is_some_and(|d| d.opened);
        let text = match &p.delim {
            Some(d) => d.ch.to_string().repeat(d.count),
            None => p.text,
        };
        if text.is_empty() {
            if opened {
                out.push(boundary());
            }
            continue;
        }
        if p.html {
            out.push((text, WordType::Normal, true));
            continue;
        }
        let ty = p.ty.unwrap_or(WordType::Normal);
        match out.last_mut() {
            Some((t, last, false)) if *last == ty && !t.is_empty() => t.push_str(&text),
            _ => out.push((text, ty, false)),
        }
        if opened {
            out.push(boundary());
        }
    }
    out
}

/// The length of the inline HTML tag `marked` would see at the start of
/// `chars` (`<tag …>`, `</tag>`), if any.
fn html_tag(chars: &[char]) -> Option<usize> {
    if chars.first() != Some(&'<') {
        return None;
    }
    let mut i = 1;
    if chars.get(i) == Some(&'/') {
        i += 1;
    }
    if !chars.get(i).is_some_and(char::is_ascii_alphabetic) {
        return None;
    }
    while let Some(&c) = chars.get(i) {
        match c {
            '>' => return Some(i + 1),
            '<' | '\n' => return None,
            _ => i += 1,
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Measuring
// ---------------------------------------------------------------------------

/// A line's pieces as drawn: each word in its own `tspan`, every word after
/// the first led by a space.
fn segments(line: &[Word]) -> impl Iterator<Item = (String, WordType)> + '_ {
    line.iter().enumerate().map(|(i, w)| {
        let t = if i == 0 {
            w.text.clone()
        } else {
            format!(" {}", w.text)
        };
        (t, w.ty)
    })
}

/// A line's `(left, right, advance)` in `font`.
///
/// Each word is its own `tspan`, and Chromium lays each one out a whole
/// number of layout units (1/64 px) wide, so the box's pen moves by the
/// rounded-up advance while the returned advance stays exact.
fn line_extent(line: &[Word], font: Font) -> (f64, f64, f64) {
    let (mut lo, mut hi, mut pen, mut box_pen) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for (t, ty) in segments(line) {
        let bold = font.bold || ty == WordType::Strong;
        let (l, h, a) = font.face().extent_styled(&t, bold);
        lo = lo.min(box_pen + l);
        hi = hi.max(box_pen + h);
        pen += a;
        box_pen += (a * 64.0).ceil() / 64.0;
    }
    (lo, hi.max(box_pen), pen)
}

/// The horizontal extent `(left, right)` of a label's rows drawn with
/// `text-anchor: middle`: each row is shifted left by half its width, as
/// its word tspans lay out (each a whole number of 1/64 px).
pub fn centered_extent(label: &Label, font: Font) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for l in &label.lines {
        if l.is_empty() {
            continue;
        }
        let (a, b, _) = line_extent(l, font);
        let laid_out: f64 = segments(l)
            .map(|(t, ty)| {
                let bold = font.bold || ty == WordType::Strong;
                let adv = font.face().extent_styled(&t, bold).2;
                (adv * 64.0).ceil() / 64.0
            })
            .sum();
        lo = lo.min(a - laid_out / 2.0);
        hi = hi.max(b - laid_out / 2.0);
    }
    if lo > hi {
        (0.0, 0.0)
    } else {
        (lo, hi)
    }
}

/// `getComputedTextLength` of a line.
fn line_advance(line: &[Word], font: Font) -> f64 {
    line_extent(line, font).2
}

/// mermaid's `splitLineToFitWidth`: words move to a new line once the line
/// would outgrow `width`, and a word too wide on its own is split by
/// characters.
pub(crate) fn fit(line: Vec<Word>, width: f64, font: Font) -> Vec<Vec<Word>> {
    if line_advance(&line, font) <= width {
        return vec![line];
    }
    let mut lines = Vec::new();
    let mut cur: Vec<Word> = Vec::new();
    let mut words: std::collections::VecDeque<Word> = line.into();
    while let Some(w) = words.pop_front() {
        if !cur.is_empty() {
            let mut cand = cur.clone();
            cand.push(w.clone());
            if line_advance(&cand, font) <= width {
                cur = cand;
            } else {
                lines.push(std::mem::take(&mut cur));
                words.push_front(w);
            }
            continue;
        }
        // On a line of its own, split the word: as many characters as fit (at
        // least one). Measuring only up to there keeps long words cheap.
        let chars: Vec<char> = w.text.chars().collect();
        let mut n = 0;
        while n < chars.len() {
            let head: String = chars[..=n].iter().collect();
            let probe = [Word {
                text: head,
                ty: w.ty,
            }];
            if line_advance(&probe, font) > width {
                break;
            }
            n += 1;
        }
        if n == chars.len() {
            cur.push(w);
            continue;
        }
        let n = n.max(1);
        lines.push(vec![Word {
            text: chars[..n].iter().collect(),
            ty: w.ty,
        }]);
        if n < chars.len() {
            words.push_front(Word {
                text: chars[n..].iter().collect(),
                ty: w.ty,
            });
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Measure label lines: the union of the rows' boxes, and the rows' height
/// as Chromium's `getBBox` reports it.
pub(crate) fn measure(lines: Vec<Vec<Word>>, raw_first: bool, font: Font) -> Label {
    let blank = lines
        .iter()
        .all(|l| l.iter().all(|w| w.text.trim().is_empty()));
    if blank {
        return Label {
            lines,
            raw_first,
            left: 0.0,
            width: 0.0,
            height: 0.0,
        };
    }
    let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
    for l in &lines {
        let (a, b, _) = line_extent(l, font);
        lo = lo.min(a);
        hi = hi.max(b);
    }
    // Blank rows count only between two others.
    let first = lines.iter().position(|l| !l.is_empty()).unwrap_or(0);
    let end = lines.iter().rposition(|l| !l.is_empty()).unwrap_or(0);
    let last: String = segments(&lines[end]).map(|(t, _)| t).collect();
    let height = font
        .face()
        .rows_height(end - first + 1, font.face().descent_overflow(&last));
    Label {
        lines,
        raw_first,
        left: lo,
        width: hi - lo,
        height,
    }
}

/// A markdown label wrapped at `width`.
pub fn label(text: &str, width: f64, font: Font) -> Label {
    let lines = markdown_lines(text)
        .into_iter()
        .flat_map(|l| fit(l, width, font))
        .collect::<Vec<_>>();
    let lines = if lines.is_empty() {
        vec![Vec::new()]
    } else {
        lines
    };
    measure(lines, false, font)
}

/// A markdown label whose words are rewritten by `decode` (after the
/// markdown, so a decoded `&lt;br&gt;` stays text rather than becoming a
/// line break) before it is wrapped and measured.
pub fn label_decoded(text: &str, width: f64, font: Font, decode: impl Fn(&str) -> String) -> Label {
    label_of(markdown_lines(text), width, font, decode)
}

/// `lines` as a label wrapped at `width`, their words rewritten by `decode`
/// first.
pub fn label_of(
    lines: Vec<Vec<Word>>,
    width: f64,
    font: Font,
    decode: impl Fn(&str) -> String,
) -> Label {
    let lines = lines
        .into_iter()
        .map(|l| {
            l.into_iter()
                .map(|mut w| {
                    w.text = decode(&w.text);
                    w
                })
                .collect::<Vec<_>>()
        })
        .flat_map(|l| fit(l, width, font))
        .collect::<Vec<_>>();
    let lines = if lines.is_empty() {
        vec![Vec::new()]
    } else {
        lines
    };
    measure(lines, false, font)
}

/// `text` as one row, unstyled and unsplit, which mermaid falls back to when
/// markdown leaves nothing of it.
pub fn raw_label(text: &str, font: Font) -> Label {
    let word = Word {
        text: text.to_string(),
        ty: WordType::Normal,
    };
    measure(vec![vec![word]], true, font)
}

/// The width mermaid wraps the text of a box at: what the text measures in the
/// default font, whatever the theme's, and some `room`. Only a much larger font
/// reaches it.
pub(crate) fn wrap_width(text: &str, room: f64) -> f64 {
    text.split('\n')
        .map(|l| crate::text::measure_width_hinted(l, 16.0).round())
        .fold(0.0, f64::max)
        + room
}

/// An `erBox` text (`addText`): `~generic~` types become `<generic>`, and
/// when they do, mermaid flattens the first row to its plain text.
fn box_text(text: &str, font: Font) -> Label {
    let generic = crate::parser::class::parse_generic_types(text);
    let width = wrap_width(&generic, 100.0);
    if generic == text {
        return label(text, width, font);
    }
    // mermaid escapes the `<` it made (`&lt;`) so markdown keeps it as text.
    let mut l = label(&generic.replace('<', "\u{e000}"), width, font);
    for w in l.lines.iter_mut().flatten() {
        w.text = w.text.replace('\u{e000}', "<");
    }
    {
        if let Some(first) = l.lines.first_mut() {
            let plain: String = segments(first).map(|(t, _)| t).collect();
            *first = vec![Word {
                text: plain,
                ty: WordType::Normal,
            }];
        }
        l = measure(l.lines, true, font);
    }
    l
}

/// An edge label (measured in the diagram's font, though drawn at 14px).
pub fn edge_label(text: &str, font: Font) -> Option<Label> {
    if text.is_empty() {
        return None;
    }
    let mut l = label(text, WRAP, font);
    if l.width > 0.0 {
        // The rows are centred (`text-anchor="middle"`).
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for line in &l.lines {
            let (a, b, pen) = line_extent(line, font);
            lo = lo.min(a - pen / 2.0);
            hi = hi.max(b - pen / 2.0);
        }
        l.left = lo;
        l.width = ((hi - lo) * 64.0).ceil() / 64.0;
    }
    Some(l)
}

/// The box dagre reserves for an edge label: its background rect.
pub fn edge_label_size(l: &Label) -> (f64, f64) {
    (l.width + 4.0, l.height + 4.0)
}

// ---------------------------------------------------------------------------
// Styles
// ---------------------------------------------------------------------------

/// mermaid's `styles2String` over an entity's class and `style`
/// declarations: deduplicated by property (later wins, first position kept)
/// and split into node and label styles.
pub fn styles(d: &ErDiagram, e: &ErEntity) -> (String, String) {
    let mut decls: Vec<String> = Vec::new();
    for class in e.css_classes.split(' ') {
        if let Some(c) = d.classes.iter().find(|c| c.id == class) {
            decls.extend(c.styles.iter().map(|s| s.trim().to_string()));
            decls.extend(c.text_styles.iter().map(|s| s.trim().to_string()));
        }
    }
    decls.extend(e.css_styles.iter().cloned());
    let mut map: Vec<(String, String)> = Vec::new();
    for decl in &decls {
        let mut parts = decl.split(':');
        let key = parts.next().unwrap_or("").trim().to_string();
        let value = parts
            .next()
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        match map.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = value,
            None => map.push((key, value)),
        }
    }
    let (mut node, mut label) = (Vec::new(), Vec::new());
    for (k, v) in map {
        let d = format!("{k}:{v} !important");
        if is_label_style(&k) {
            label.push(d);
        } else {
            node.push(d);
        }
    }
    (node.join(";"), label.join(";"))
}

/// mermaid's `isLabelStyle`.
fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
            | "hyphens"
    )
}

/// The font a label style selects in a diagram drawn in `base`. Only its size: every word's `tspan` sets
/// its own `font-weight`, so a bold label style does not reach the text.
fn font_of(label_style: &str, base: Font) -> Font {
    let mut f = base;
    for decl in label_style.split(';') {
        let mut kv = decl.splitn(2, ':');
        if kv.next().unwrap_or("").trim() != "font-size" {
            continue;
        }
        let v = kv.next().unwrap_or("").replace("!important", "");
        if let Ok(px) = v.trim().trim_end_matches("px").trim().parse::<f64>() {
            f.size = px;
        }
    }
    f
}

// ---------------------------------------------------------------------------
// Entity boxes
// ---------------------------------------------------------------------------

/// The `erBox` geometry of an entity.
pub fn entity_shape(e: &ErEntity, font: Font) -> EntityShape {
    let name = e.label();
    if e.attributes.is_empty() {
        // `drawRect` with 20px / 30px label padding and a minimum width.
        let min = (crate::text::measure_width_hinted(name, 16.0) + 2.0 * 20.0) < MIN_ENTITY_WIDTH;
        let width = if min { MIN_ENTITY_WIDTH } else { WRAP };
        let label = label(name, width, font);
        let w = (label.width + 40.0).max(if min { MIN_ENTITY_WIDTH } else { 0.0 });
        let h = label.height + 60.0;
        return EntityShape::Plain {
            label,
            width: w,
            height: h,
        };
    }
    let name_label = box_text(name, font);
    let name_height = name_label.height + TEXT_PADDING;
    let mut columns = [0.0_f64; 4];
    let mut rows = Vec::new();
    let mut y = 0.0;
    let (mut lo, mut hi) = (name_label.left, name_label.left + name_label.width);
    for a in &e.attributes {
        let cells = [
            box_text(&a.ty, font),
            box_text(&a.name, font),
            box_text(&a.keys.join(","), font),
            box_text(&a.comment, font),
        ];
        for (k, c) in cells.iter().enumerate() {
            columns[k] = columns[k].max(c.width + PADDING);
            if c.width > 0.0 {
                lo = lo.min(c.left);
                hi = hi.max(c.left + c.width);
            }
        }
        let h = cells.iter().map(|c| c.height).fold(0.0, f64::max) + TEXT_PADDING;
        rows.push((y, h, cells));
        y += h;
    }
    let mut sections = 4.0;
    let keys_present = columns[2] > PADDING;
    if !keys_present {
        columns[2] = 0.0;
        sections -= 1.0;
    }
    let comment_present = columns[3] > PADDING;
    if !comment_present {
        columns[3] = 0.0;
        sections -= 1.0;
    }
    let sum: f64 = columns.iter().sum();
    let diff = name_label.width + PADDING * 2.0 - sum;
    if diff > 0.0 {
        columns[0] += diff / sections;
        columns[1] += diff / sections;
        if columns[2] > 0.0 {
            columns[2] += diff / sections;
        }
        if columns[3] > 0.0 {
            columns[3] += diff / sections;
        }
    }
    let max_width: f64 = columns.iter().sum();
    let width = (hi - lo + PADDING * 2.0).max(max_width);
    let height = y + name_height;
    EntityShape::Table(Table {
        width,
        height,
        name: name_label,
        name_height,
        rows,
        columns,
        keys_present,
        comment_present,
    })
}

/// A point `(x, y)`.
pub type Point = (f64, f64);

/// The label translations of a table's cells: `(x, y)` of the name, then of
/// each row's four cells.
pub fn table_positions(t: &Table) -> ((f64, f64), Vec<[Point; 4]>) {
    let x = -t.width / 2.0;
    let y = -t.height / 2.0;
    let name = (-t.name.width / 2.0, y + TEXT_PADDING / 2.0);
    let [c0, c1, c2, _] = t.columns;
    let offsets = [0.0, c0, c0 + c1, c0 + c1 + c2];
    let rows = t
        .rows
        .iter()
        .map(|(ry, _, _)| {
            let ty = ry + y + t.name_height + TEXT_PADDING / 2.0;
            offsets.map(|o| (x + PADDING / 2.0 + o, ty))
        })
        .collect();
    (name, rows)
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// Lay out an ER diagram.
pub fn layout(d: &ErDiagram) -> LaidOutEr {
    let font: Font = ThemeVariables::new(&d.theming).font().into();
    let mut nodes: Vec<Node> = Vec::new();
    let mut sizes: Vec<(f64, f64)> = Vec::new();
    let mut boxes = HashMap::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let node = |id: &str| Node {
        id: id.to_string(),
        label: String::new(),
        markdown: false,
        shape: NodeShape::Rectangle,
        subgraph: None,
        classes: Vec::new(),
        styles: Vec::new(),
        subgraph_ref: None,
        ..Default::default()
    };
    for (i, e) in d.entities.iter().enumerate() {
        let (node_style, label_style) = styles(d, e);
        let shape = entity_shape(e, font_of(&label_style, font));
        at.insert(e.id.clone(), nodes.len());
        nodes.push(node(&e.id));
        sizes.push(shape.size());
        boxes.insert(
            e.id.clone(),
            EntityBox {
                entity: i,
                shape,
                node_style,
                label_style,
            },
        );
    }

    let mut edges = Vec::new();
    let mut er_edges = Vec::new();
    // `edges[k]` is drawn as `er_edges[k]`. An edge whose id is taken
    // replaces the earlier one where it stands, as graphlib's `setEdge` does:
    // a second self-relationship on an entity reuses the first one's
    // `<id>-cyclic-special-*` ids, so only the last of them is drawn.
    let mut add_edge = |edges: &mut Vec<Edge>, from: usize, to: usize, e: ErEdge| {
        let k = er_edges
            .iter()
            .position(|o: &ErEdge| o.id == e.id)
            .unwrap_or(er_edges.len());
        let edge = Edge {
            from,
            to,
            label: e.label.as_ref().map(|_| k.to_string()),
            markdown: false,
            style: EdgeStyle::Solid,
            arrow_start: crate::ir::ArrowType::None,
            arrow_end: crate::ir::ArrowType::None,
            link_style: Vec::new(),
            min_len: 1,
            ..Default::default()
        };
        if k == er_edges.len() {
            edges.push(edge);
            er_edges.push(e);
        } else {
            edges[k] = edge;
            er_edges[k] = e;
        }
    };
    for (i, r) in d.relationships.iter().enumerate() {
        let dashed = !r.identifying;
        let (a, b) = (at[&r.entity_a], at[&r.entity_b]);
        if r.entity_a != r.entity_b {
            add_edge(
                &mut edges,
                a,
                b,
                ErEdge {
                    id: format!("id_{}_{}_{i}", r.entity_a, r.entity_b),
                    label: edge_label(&r.role, font),
                    marker_start: r.card_a.marker(),
                    marker_end: r.card_b.marker(),
                    dashed,
                },
            );
            continue;
        }
        // A self-relationship: two waypoints and three edges.
        let s = &r.entity_a;
        let mut point = |k: u8| -> usize {
            let id = format!("{s}---{s}---{k}");
            if let Some(&n) = at.get(&id) {
                return n;
            }
            at.insert(id.clone(), nodes.len());
            nodes.push(node(&id));
            sizes.push((0.1, 0.1));
            nodes.len() - 1
        };
        let (p1, p2) = (point(1), point(2));
        add_edge(
            &mut edges,
            a,
            p1,
            ErEdge {
                id: format!("{s}-cyclic-special-1"),
                label: None,
                marker_start: r.card_a.marker(),
                marker_end: None,
                dashed,
            },
        );
        add_edge(
            &mut edges,
            p1,
            p2,
            ErEdge {
                id: format!("{s}-cyclic-special-mid"),
                label: edge_label(&r.role, font),
                marker_start: None,
                marker_end: None,
                dashed,
            },
        );
        add_edge(
            &mut edges,
            p2,
            a,
            ErEdge {
                id: format!("{s}-cyclic-special-2"),
                label: None,
                marker_start: None,
                marker_end: r.card_b.marker(),
                dashed,
            },
        );
    }

    let chart = Flowchart {
        direction: d.direction,
        theming: d.theming.clone(),
        nodes,
        edges,
        title: d.title.clone(),
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        node_spacing: Some(d.node_spacing.unwrap_or(NODE_SPACING)),
        rank_spacing: Some(d.rank_spacing.unwrap_or(RANK_SPACING)),
        ..Default::default()
    };
    // Each labelled edge carries its index as its layout label, so dagre
    // gets that edge's label box.
    let label_size = |key: &str, _: bool| {
        key.parse::<usize>()
            .ok()
            .and_then(|i| er_edges[i].label.as_ref())
            .map(edge_label_size)
            .unwrap_or((0.0, 0.0))
    };
    let mut laid = super::layout_flowchart_sized(
        &chart,
        &sizes,
        &super::SizedLayout {
            label_size: &label_size,
            extracted_shift: &|_| (0.0, 0.0),
            extracted_size: &|_, w, h| (w, h),
            lead_nodes: 0,
            extracted: None,
            order: None,
            sketched_cluster: None,
        },
    );

    // Routes: ends moved onto the boxes (`intersect.rect`).
    let mut routes = Vec::with_capacity(laid.edges.len());
    for e in &laid.edges {
        let pts = &e.points;
        let mut out = pts.clone();
        if pts.len() >= 3 {
            let inner = &pts[1..pts.len() - 1];
            let a = &laid.nodes[e.from];
            let b = &laid.nodes[e.to];
            out = Vec::with_capacity(inner.len() + 2);
            out.push(intersect_rect((a.cx, a.cy), a.width, a.height, inner[0]));
            out.extend_from_slice(inner);
            out.push(intersect_rect(
                (b.cx, b.cy),
                b.width,
                b.height,
                inner[inner.len() - 1],
            ));
        }
        routes.push(out);
    }

    // The viewBox: the bbox of nodes, routes and edge labels.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut add = |a: f64, b: f64, c: f64, e: f64| {
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(c);
        y1 = y1.max(e);
    };
    for n in &laid.nodes {
        add(
            n.cx - n.width / 2.0,
            n.cy - n.height / 2.0,
            n.cx + n.width / 2.0,
            n.cy + n.height / 2.0,
        );
    }
    // A table's empty key / comment labels still count where they sit,
    // which is past the box's right edge when the column is absent.
    for n in &laid.nodes {
        if let Some(EntityBox {
            shape: EntityShape::Table(t),
            ..
        }) = boxes.get(&n.id)
        {
            for cells in table_positions(t).1 {
                for (x, y) in cells {
                    add(n.cx + x, n.cy + y, n.cx + x, n.cy + y);
                }
            }
        }
    }
    for r in &routes {
        for &(x, y) in r {
            add(x, y, x, y);
        }
    }
    for (e, r) in laid.edges.iter().zip(&routes) {
        if let Some(l) = er_edges[e.index].label.as_ref() {
            let (lx, ly) = label_point(e, r);
            let (w, h) = edge_label_size(l);
            let (tx, ty) = label_shift(l, font.family);
            let bx = lx + tx + l.left - 2.0;
            let by = ly + ty + if l.width == 0.0 { -2.0 } else { -1.0 };
            add(bx, by, bx + w, by + h);
        }
    }
    if x0 <= x1 {
        let m = super::MARGIN;
        laid.origin_x = x0 - m;
        laid.origin_y = y0 - m;
        laid.width = x1 - x0 + 2.0 * m;
        laid.height = y1 - y0 + 2.0 * m;
    }

    LaidOutEr {
        chart: laid,
        diagram: d.clone(),
        boxes,
        edges: er_edges,
        routes,
    }
}

/// Where mermaid puts an edge's label: dagre's point, unless the route's
/// middle point is not on the drawn path (then the route's midpoint).
pub fn label_point(e: &crate::layout::PlacedEdge, route: &[(f64, f64)]) -> (f64, f64) {
    let d = crate::render::curve_basis(route);
    let mid = route[route.len() / 2];
    match e.dagre_label_pos {
        Some(p) if crate::render::class::label_coordinate_in_path(mid, &d) => p,
        _ => crate::layout::midpoint_by_length(route),
    }
}

/// The label group's translation: it centres the text's box, measured once
/// the label sits in the 14px `.edgeLabel .label`.
pub fn label_shift(l: &Label, family: Family) -> (f64, f64) {
    if l.width == 0.0 {
        return (0.0, 0.0);
    }
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for line in &l.lines {
        let (a, b, pen) = line_extent(
            line,
            Font {
                family,
                size: 14.0,
                bold: false,
            },
        );
        lo = lo.min(a - pen / 2.0);
        hi = hi.max(b - pen / 2.0);
    }
    let w = ((hi - lo) * 64.0).ceil() / 64.0;
    let x = -(lo + w / 2.0);
    let y = -(9.000000476837158 + 7.7 * (l.lines.len().max(1) as f64 - 1.0));
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Vec<(String, WordType)>> {
        markdown_lines(text)
            .into_iter()
            .map(|l| l.into_iter().map(|w| (w.text, w.ty)).collect())
            .collect()
    }

    #[test]
    fn emphasis_is_innermost() {
        use WordType::*;
        assert_eq!(
            words("_**last**Name_"),
            [[("last".to_string(), Strong), ("Name".to_string(), Em)]]
        );
        assert_eq!(
            words("ema*i*l"),
            [[
                ("ema".to_string(), Normal),
                ("i".to_string(), Em),
                ("l".to_string(), Normal)
            ]]
        );
        assert_eq!(words("***a b***")[0][1], ("b".to_string(), Strong));
        assert_eq!(
            words("PRIVATE_FINANCIAL_INSTITUTION"),
            [[("PRIVATE_FINANCIAL_INSTITUTION".to_string(), Normal)]]
        );
        assert_eq!(words("*id"), [[("*id".to_string(), Normal)]]);
    }

    #[test]
    fn breaks_lines() {
        let l = words("Only __99__ <br>characters are a<br>llowed");
        assert_eq!(l.len(), 3);
        assert_eq!(l[0][1], ("99".to_string(), WordType::Strong));
        assert_eq!(l[2][0].0, "llowed");
    }

    #[test]
    fn emphasis_ends_a_word() {
        use WordType::*;
        let w = |t: &str, ty| (t.to_string(), ty);
        assert_eq!(
            words("_+_swim_() : a_"),
            [[
                w("+", Em),
                w("swim", Em),
                w("()", Em),
                w(":", Em),
                w("a", Em)
            ]]
        );
        // A leftover delimiter is text again.
        assert_eq!(words("**a***b"), [[w("a", Strong), w("*b", Normal)]]);
    }

    #[test]
    fn only_paragraphs_and_text_are_laid_out() {
        let texts = |t: &str| -> Vec<Vec<String>> {
            let row = |r: Vec<(String, WordType)>| r.into_iter().map(|w| w.0).collect();
            words(t).into_iter().map(row).collect()
        };
        assert_eq!(texts("a [b](c) ~~d~~ `e` f"), [["a", "f"]]);
        assert_eq!(texts("see https://x.org/a_b, ok"), [["see", ",", "ok"]]);
        assert_eq!(texts("a ~b `c [d] é"), [["a", "~b", "`c", "[d]", "é"]]);
        assert_eq!(texts("# a b"), [["# a b"]]);
        assert_eq!(texts("- a b"), [["- a b"]]);
        assert_eq!(texts("1. *a*"), [["1. *a*"]]);
        assert_eq!(texts("-a b"), [["-a", "b"]]);
        assert_eq!(texts("**a** b"), [["a", "b"]]);
    }
}
