//! Git-graph layout.
//!
//! mermaid's git renderer (`gitGraphRenderer.ts`) places everything itself:
//! branches get evenly spaced lanes, commits step along them in creation
//! order, and arrows bend between lanes. It measures text with `getBBox` as it
//! goes, and the viewBox is the bounding box of what it drew. So this module
//! ports the renderer as one piece: it builds the SVG element tree (an
//! [`El`] per element, in mermaid's DOM order) and computes each element's
//! bounding box the way Chromium does, which gives the title position and
//! the viewBox. [`crate::render::git`] only serialises the tree.

use std::collections::HashMap;

use crate::ir::{GitCommit, GitCommitType, GitDiagram, GitDirection};
use crate::text::Font;
use crate::theme::ThemeVariables;

/// `LAYOUT_OFFSET`
const LAYOUT_OFFSET: f64 = 10.0;
/// `COMMIT_STEP`
const COMMIT_STEP: f64 = 40.0;
/// `PX`, `PY`: tag and label paddings.
const PX: f64 = 4.0;
const PY: f64 = 2.0;
/// `THEME_COLOR_LIMIT`: branch colours cycle through this many classes.
const THEME_COLOR_LIMIT: usize = 8;
/// `defaultPos`: where vertical layouts start.
const DEFAULT_POS: f64 = 30.0;
/// What `redux` themes add to a branch label's width, and to its height
/// (`labelPaddingX`, `REDUX_BRANCH_LABEL_PADDING_Y`).
const REDUX_PADDING: (f64, f64) = (16.0, 12.0);
/// `.gitTitleText` font size.
const TITLE_FONT: f64 = 18.0;

/// An axis-aligned box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }
    }

    fn from_points(pts: &[(f64, f64)]) -> Option<Rect> {
        let mut it = pts.iter();
        let &(x, y) = it.next()?;
        let mut r = Rect {
            x0: x,
            y0: y,
            x1: x,
            y1: y,
        };
        for &(x, y) in it {
            r.x0 = r.x0.min(x);
            r.y0 = r.y0.min(y);
            r.x1 = r.x1.max(x);
            r.y1 = r.y1.max(y);
        }
        Some(r)
    }

    fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
        match (a, b) {
            (Some(a), Some(b)) => Some(Rect {
                x0: a.x0.min(b.x0),
                y0: a.y0.min(b.y0),
                x1: a.x1.max(b.x1),
                y1: a.y1.max(b.y1),
            }),
            (a, None) => a,
            (None, b) => b,
        }
    }
}

/// A 2-D affine transform `[a b c d e f]` (SVG matrix order).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine([f64; 6]);

impl Affine {
    fn translate(x: f64, y: f64) -> Affine {
        Affine([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// `rotate(deg, cx, cy)`.
    fn rotate(deg: f64, cx: f64, cy: f64) -> Affine {
        let (s, c) = deg.to_radians().sin_cos();
        Affine::translate(cx, cy)
            .then(Affine([c, s, -s, c, 0.0, 0.0]))
            .then(Affine::translate(-cx, -cy))
    }

    /// `self` followed (inner) by `o`: the matrix product `self × o`, as in a
    /// `transform` list where `o` is written after `self`.
    fn then(self, o: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = o.0;
        Affine([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }

    fn apply(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    fn map_rect(&self, r: Rect) -> Rect {
        let pts = [
            self.apply((r.x0, r.y0)),
            self.apply((r.x1, r.y0)),
            self.apply((r.x0, r.y1)),
            self.apply((r.x1, r.y1)),
        ];
        Rect::from_points(&pts).unwrap_or(r)
    }
}

/// One SVG element of the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct El {
    pub tag: &'static str,
    /// Attributes in the order mermaid sets them.
    pub attrs: Vec<(&'static str, String)>,
    /// Text content (escaped on output).
    pub text: Option<String>,
    pub children: Vec<El>,
    /// The element's own bounding box (shapes and text). Groups leave it
    /// `None` and take the union of their children.
    pub shape_box: Option<Rect>,
    /// The element's `transform`, mirrored from its attribute.
    pub transform: Option<Affine>,
}

impl El {
    fn new(tag: &'static str) -> El {
        El {
            tag,
            attrs: Vec::new(),
            text: None,
            children: Vec::new(),
            shape_box: None,
            transform: None,
        }
    }

    /// Set an attribute, keeping its first position if it was already set
    /// (as `setAttribute` does).
    fn attr(&mut self, name: &'static str, value: impl Into<String>) -> &mut El {
        let value = value.into();
        match self.attrs.iter_mut().find(|(n, _)| *n == name) {
            Some(a) => a.1 = value,
            None => self.attrs.push((name, value)),
        }
        self
    }

    fn with(mut self, name: &'static str, value: impl Into<String>) -> El {
        self.attr(name, value);
        self
    }

    /// `getBBox()`: the box in the element's own user space.
    fn bbox(&self) -> Option<Rect> {
        if self.shape_box.is_some() {
            return self.shape_box;
        }
        self.children
            .iter()
            .fold(None, |acc, c| Rect::union(acc, c.bbox_in_parent()))
    }

    /// The box as the parent sees it (through this element's transform).
    fn bbox_in_parent(&self) -> Option<Rect> {
        let b = self.bbox()?;
        Some(match self.transform {
            Some(t) => t.map_rect(b),
            None => b,
        })
    }
}

/// A laid-out git graph: the element tree under the root `<svg>`.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutGit {
    pub theme_vars: ThemeVariables,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    /// The root's children after `<style>`, in DOM order.
    pub elements: Vec<El>,
    /// `viewBox` as (x, y, width, height); `width`/`height` attrs match it.
    pub view_box: (f64, f64, f64, f64),
}

/// Format a number as JavaScript's `String(number)` does.
pub fn js(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.fract() == 0.0 && v.abs() < 1e21 {
        return format!("{}", v as i64);
    }
    format!("{v}")
}

/// A font, and whether it is drawn bold.
#[derive(Debug, Clone, Copy)]
struct Face {
    font: Font,
    bold: bool,
}

/// How the theme draws a git graph, where that is not up to its stylesheet.
#[derive(Debug, Clone)]
struct Look {
    /// The branch labels, and those labels as they are first measured, before
    /// the class that makes them bold.
    branch: Face,
    branch_plain: Face,
    /// `.commit-label`
    commit: Face,
    /// `.tag-label`
    tag: Face,
    title: Font,
    /// The `redux` themes have smaller commits and larger, square labels.
    redux: bool,
    /// They cycle through more colours, and with `colorful` keep the first one
    /// for the first branch.
    colorful: bool,
    /// The colour of a cherry-pick's drawing.
    cherry: &'static str,
    /// The branch labels' shadow (`look: neo`).
    shadow: Option<String>,
}

impl Look {
    fn new(vars: &ThemeVariables) -> Look {
        let theme = vars.theme();
        let base = vars.font();
        let redux = theme.is_redux();
        let sized = |name: &str| Font::from_css(vars.get("fontFamily"), vars.get(name));
        let bold = vars
            .get("noteFontWeight")
            .parse()
            .is_ok_and(|w: f64| w >= 600.0)
            || vars.get("noteFontWeight") == "bold";
        let plain = |font| Face { font, bold: false };
        Look {
            branch: Face {
                font: base,
                bold: redux && bold,
            },
            branch_plain: plain(base),
            commit: Face {
                font: sized("commitLabelFontSize"),
                bold: (redux || theme.is_neo()) && bold,
            },
            tag: plain(sized("tagLabelFontSize")),
            title: Font {
                size: TITLE_FONT,
                ..base
            },
            redux,
            colorful: theme.is_colorful(),
            cherry: if theme.is_dark() { "#000000" } else { "#fff" },
            shadow: (vars.look() == crate::ir::Look::Neo).then(|| {
                if redux {
                    format!("filter:url(#{}-drop-shadow)", crate::render::ID)
                } else {
                    format!("filter:{}", vars.get("dropShadow"))
                }
            }),
        }
    }

    /// `calcColorIndex`
    fn color(&self, index: usize, limit: usize) -> usize {
        if self.colorful && index > 0 {
            (index - 1) % (limit - 1) + 1
        } else {
            index % limit
        }
    }

    /// The first value, or in the `redux` themes the second.
    fn size(&self, normal: f64, redux: f64) -> f64 {
        if self.redux {
            redux
        } else {
            normal
        }
    }
}

/// A text row's box in `f`: `(left, top, width, height)` relative to the
/// origin and baseline.
fn row_box(text: &str, f: Face) -> (f64, f64, f64, f64) {
    let (lo, hi, _) = f.font.extent_styled(text, f.bold);
    let (asc, desc) = f.font.ascent_descent();
    let overflow = if f.bold {
        0.0
    } else {
        f.font.descent_overflow(text)
    };
    let w = ((hi - lo) * 64.0).ceil() / 64.0;
    // Ink reaching the font's full descender (`_`) adds a pixel.
    (lo, -asc, w, asc + desc + overflow)
}

/// `drawText`: a `<text>` of `tspan.row`s, one per line, each `dy="1em"`.
/// Returns the element and its bounding box.
fn draw_text(txt: &str, f: Face) -> (El, Rect) {
    let rows = split_rows(txt);
    let mut text = El::new("text");
    let mut b: Option<Rect> = None;
    for (i, row) in rows.iter().enumerate() {
        let row = row.trim();
        let mut t = El::new("tspan")
            .with("xml:space", "preserve")
            .with("dy", "1em")
            .with("x", "0")
            .with("class", "row");
        t.text = Some(row.to_string());
        text.children.push(t);
        let (lo, top, w, h) = row_box(row, f);
        let base = f.font.size * (i + 1) as f64;
        b = Rect::union(b, Some(Rect::new(lo, base + top, w, h)));
    }
    let b = b.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    text.shape_box = Some(b);
    (text, b)
}

/// `txt.split(/\\n|\n|<br\s*\/?>/gi)`
fn split_rows(txt: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let mut cur = String::new();
    let lower = txt.to_ascii_lowercase();
    let mut i = 0;
    while i < txt.len() {
        let rest = &txt[i..];
        if rest.starts_with("\\n") {
            rows.push(std::mem::take(&mut cur));
            i += 2;
            continue;
        }
        if rest.starts_with('\n') {
            rows.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        if lower[i..].starts_with("<br") {
            let r = &lower[i + 3..];
            let ws = r.len() - r.trim_start().len();
            let r2 = &r[ws..];
            let close = if r2.starts_with("/>") {
                Some(2)
            } else if r2.starts_with('>') {
                Some(1)
            } else {
                None
            };
            if let Some(c) = close {
                rows.push(std::mem::take(&mut cur));
                i += 3 + ws + c;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap_or(' ');
        cur.push(ch);
        i += ch.len_utf8();
    }
    rows.push(cur);
    rows
}

/// The bounding box of a horizontal text run at (`x`, baseline `y`).
fn text_box(text: &str, f: Face, x: f64, y: f64) -> Rect {
    let (lo, top, w, h) = row_box(text, f);
    Rect::new(x + lo, y + top, w, h)
}

/// `getBBox().width` / `.height` of a single text row.
fn text_wh(text: &str, f: Face) -> (f64, f64) {
    let (_, _, w, h) = row_box(text, f);
    (w, h)
}

#[derive(Debug, Clone, Copy)]
struct CommitPosition {
    x: f64,
    y: f64,
    pos_with_offset: f64,
}

struct Renderer<'a> {
    look: Look,
    d: &'a GitDiagram,
    dir: GitDirection,
    /// branch → (pos, index)
    branch_pos: HashMap<&'a str, (f64, usize)>,
    commit_pos: HashMap<&'a str, (f64, f64)>,
    by_id: HashMap<&'a str, &'a GitCommit>,
    lanes: Vec<f64>,
    max_pos: f64,
}

fn symbol_type(c: &GitCommit) -> GitCommitType {
    c.custom_type.unwrap_or(c.kind)
}

fn class_type(c: &GitCommit) -> &'static str {
    match symbol_type(c) {
        GitCommitType::Normal => "commit-normal",
        GitCommitType::Reverse => "commit-reverse",
        GitCommitType::Highlight => "commit-highlight",
        GitCommitType::Merge => "commit-merge",
        GitCommitType::CherryPick => "commit-cherry-pick",
    }
}

impl<'a> Renderer<'a> {
    fn vertical(&self) -> bool {
        self.dir.is_vertical()
    }

    fn bpos(&self, branch: &str) -> f64 {
        self.branch_pos.get(branch).map(|b| b.0).unwrap_or(0.0)
    }

    fn bindex(&self, branch: &str) -> usize {
        self.branch_pos.get(branch).map(|b| b.1).unwrap_or(0)
    }

    fn find_closest_parent(&self, parents: &[String]) -> Option<&'a str> {
        let bt = self.dir == GitDirection::BT;
        let mut target = if bt { f64::INFINITY } else { 0.0 };
        let mut closest = None;
        for p in parents {
            let Some(c) = self.by_id.get(p.as_str()) else {
                continue;
            };
            let Some(&(x, y)) = self.commit_pos.get(c.id.as_str()) else {
                continue;
            };
            let v = if self.vertical() { y } else { x };
            if (bt && v <= target) || (!bt && v >= target) {
                closest = Some(c.id.as_str());
                target = v;
            }
        }
        closest
    }

    fn find_closest_parent_bt(&self, parents: &[String]) -> Option<&'a str> {
        let mut closest = None;
        let mut max = f64::INFINITY;
        for p in parents {
            let Some(c) = self.by_id.get(p.as_str()) else {
                continue;
            };
            let y = self
                .commit_pos
                .get(c.id.as_str())
                .map(|p| p.1)
                .unwrap_or(f64::NAN);
            if y <= max {
                closest = Some(c.id.as_str());
                max = y;
            }
        }
        closest
    }

    fn set_parallel_bt_pos(&mut self, sorted: &[&'a GitCommit], default_pos: f64) {
        let mut cur = default_pos;
        let mut max_position = default_pos;
        let mut roots = Vec::new();
        for c in sorted {
            if !c.parents.is_empty() {
                let parent = self.find_closest_parent(&c.parents);
                let pp = parent
                    .and_then(|p| self.commit_pos.get(p))
                    .map(|p| p.1)
                    .unwrap_or(0.0);
                cur = pp + COMMIT_STEP;
                max_position = cur.max(max_position);
            } else {
                roots.push(*c);
            }
            let x = self.bpos(&c.branch);
            self.commit_pos
                .insert(c.id.as_str(), (x, cur + LAYOUT_OFFSET));
        }
        cur = max_position;
        for c in roots {
            let x = self.bpos(&c.branch);
            self.commit_pos
                .insert(c.id.as_str(), (x, cur + default_pos));
        }
        for c in sorted {
            if !c.parents.is_empty() {
                let parent = self.find_closest_parent_bt(&c.parents);
                let py = parent
                    .and_then(|p| self.commit_pos.get(p))
                    .map(|p| p.1)
                    .unwrap_or(0.0);
                cur = py - COMMIT_STEP;
                if cur <= max_position {
                    max_position = cur;
                }
                let x = self.bpos(&c.branch);
                self.commit_pos
                    .insert(c.id.as_str(), (x, cur - LAYOUT_OFFSET));
            }
        }
    }

    fn calculate_position(&self, c: &GitCommit) -> f64 {
        let own = self
            .commit_pos
            .get(c.id.as_str())
            .copied()
            .unwrap_or((0.0, 0.0));
        if !c.parents.is_empty() {
            if let Some(p) = self.find_closest_parent(&c.parents) {
                let pp = self.commit_pos.get(p).copied().unwrap_or((0.0, 0.0));
                return match self.dir {
                    GitDirection::TB => pp.1 + COMMIT_STEP,
                    GitDirection::BT => own.1 - COMMIT_STEP,
                    GitDirection::LR => pp.0 + COMMIT_STEP,
                };
            }
            0.0
        } else {
            match self.dir {
                GitDirection::TB => DEFAULT_POS,
                GitDirection::BT => own.1 - COMMIT_STEP,
                GitDirection::LR => 0.0,
            }
        }
    }

    fn commit_position(&self, c: &GitCommit, pos: f64, parallel: bool) -> CommitPosition {
        let pos_with_offset = if self.dir == GitDirection::BT && parallel {
            pos
        } else {
            pos + LAYOUT_OFFSET
        };
        let branch_y = self.bpos(&c.branch);
        if self.vertical() {
            CommitPosition {
                x: branch_y,
                y: pos_with_offset,
                pos_with_offset,
            }
        } else {
            CommitPosition {
                x: pos_with_offset,
                y: branch_y + self.look.size(-2.0, REDUX_PADDING.1 / 2.0 + 1.0),
                pos_with_offset,
            }
        }
    }

    /// `drawCommits`. With `draw` false it only records positions.
    fn draw_commits(&mut self, draw: bool) -> (El, El) {
        let mut bullets = El::new("g").with("class", "commit-bullets");
        let mut labels = El::new("g").with("class", "commit-labels");
        let mut pos = if self.vertical() { DEFAULT_POS } else { 0.0 };
        let parallel = self.d.config.parallel_commits;
        let mut sorted: Vec<&'a GitCommit> = self.d.commits.iter().collect();
        sorted.sort_by_key(|c| c.seq);
        if self.dir == GitDirection::BT {
            if parallel {
                self.set_parallel_bt_pos(&sorted, pos);
            }
            sorted.reverse();
        }
        for c in sorted {
            if parallel {
                pos = self.calculate_position(c);
            }
            let cp = self.commit_position(c, pos, parallel);
            if draw {
                let index = self.bindex(&c.branch);
                self.draw_bullet(&mut bullets, c, cp, index);
                self.draw_label(&mut labels, c, cp, pos);
                self.draw_tags(&mut labels, c, cp, pos);
            }
            let p = if self.vertical() {
                (cp.x, cp.pos_with_offset)
            } else {
                (cp.pos_with_offset, cp.y)
            };
            self.commit_pos.insert(c.id.as_str(), p);
            pos = if self.dir == GitDirection::BT && parallel {
                pos + COMMIT_STEP
            } else {
                pos + COMMIT_STEP + LAYOUT_OFFSET
            };
            if pos > self.max_pos {
                self.max_pos = pos;
            }
        }
        (bullets, labels)
    }

    fn draw_bullet(&self, g: &mut El, c: &GitCommit, p: CommitPosition, index: usize) {
        let look = &self.look;
        let ci = look.color(index, THEME_COLOR_LIMIT);
        let type_class = class_type(c);
        let circle = |cx: f64, cy: f64, r: f64| {
            let mut e = El::new("circle")
                .with("cx", js(cx))
                .with("cy", js(cy))
                .with("r", js(r));
            e.shape_box = Some(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r));
            e
        };
        match symbol_type(c) {
            GitCommitType::Highlight => {
                for (off, size, class) in [
                    (
                        look.size(10.0, 7.0),
                        look.size(20.0, 14.0),
                        format!("commit {} commit-highlight{ci} {type_class}-outer", c.id),
                    ),
                    (
                        look.size(6.0, 4.0),
                        look.size(12.0, 8.0),
                        format!("commit {} commit{ci} {type_class}-inner", c.id),
                    ),
                ] {
                    let (x, y) = (p.x - off, p.y - off);
                    let mut e = El::new("rect")
                        .with("x", js(x))
                        .with("y", js(y))
                        .with("width", js(size))
                        .with("height", js(size))
                        .with("class", class);
                    e.shape_box = Some(Rect::new(x, y, size, size));
                    g.children.push(e);
                }
            }
            GitCommitType::CherryPick => {
                let class = format!("commit {} {type_class}", c.id);
                g.children
                    .push(circle(p.x, p.y, look.size(10.0, 7.0)).with("class", class.clone()));
                for dx in [-3.0, 3.0] {
                    g.children.push(
                        circle(p.x + dx, p.y + 2.0, look.size(2.75, 2.5))
                            .with("fill", look.cherry)
                            .with("class", class.clone()),
                    );
                }
                for dx in [3.0, -3.0] {
                    let (x1, y1, x2, y2) = (p.x + dx, p.y + 1.0, p.x, p.y - 5.0);
                    let mut e = El::new("line")
                        .with("x1", js(x1))
                        .with("y1", js(y1))
                        .with("x2", js(x2))
                        .with("y2", js(y2))
                        .with("stroke", look.cherry)
                        .with("class", class.clone());
                    e.shape_box = Rect::from_points(&[(x1, y1), (x2, y2)]);
                    g.children.push(e);
                }
            }
            sym => {
                g.children.push(
                    circle(p.x, p.y, look.size(10.0, 7.0))
                        .with("class", format!("commit {} commit{ci}", c.id)),
                );
                if sym == GitCommitType::Merge {
                    g.children.push(
                        circle(p.x, p.y, look.size(6.0, 5.0))
                            .with("class", format!("commit {type_class} {} commit{ci}", c.id)),
                    );
                }
                if sym == GitCommitType::Reverse {
                    let k = look.size(5.0, 4.0);
                    let d = format!(
                        "M {},{}L{},{}M{},{}L{},{}",
                        js(p.x - k),
                        js(p.y - k),
                        js(p.x + k),
                        js(p.y + k),
                        js(p.x - k),
                        js(p.y + k),
                        js(p.x + k),
                        js(p.y - k)
                    );
                    let mut e = El::new("path")
                        .with("d", d)
                        .with("class", format!("commit {type_class} {} commit{ci}", c.id));
                    e.shape_box = Some(Rect::new(p.x - k, p.y - k, 2.0 * k, 2.0 * k));
                    g.children.push(e);
                }
            }
        }
    }

    fn draw_label(&self, g: &mut El, c: &GitCommit, p: CommitPosition, pos: f64) {
        let cfg = &self.d.config;
        let labelled = c.kind != GitCommitType::CherryPick
            && ((c.custom_id && c.kind == GitCommitType::Merge) || c.kind != GitCommitType::Merge)
            && cfg.show_commit_label;
        if !labelled {
            return;
        }
        let mut wrapper = El::new("g");
        let mut bkg = El::new("rect").with("class", "commit-label-bkg");
        let mut text = El::new("text")
            .with("x", js(pos))
            .with("y", js(p.y + 25.0))
            .with("class", "commit-label");
        text.text = Some(c.id.clone());
        let (w, h) = text_wh(&c.id, self.look.commit);
        bkg.attr("x", js(p.pos_with_offset - w / 2.0 - PY))
            .attr("y", js(p.y + 13.5))
            .attr("width", js(w + 2.0 * PY))
            .attr("height", js(h + 2.0 * PY));
        let (mut bx, mut by) = (p.pos_with_offset - w / 2.0 - PY, p.y + 13.5);
        let (mut tx, mut ty) = (p.pos_with_offset - w / 2.0, p.y + 25.0);
        if self.vertical() {
            bx = p.x - (w + 4.0 * PX + 5.0);
            by = p.y - 12.0;
            tx = p.x - (w + 4.0 * PX);
            ty = p.y + h - 12.0;
            bkg.attr("x", js(bx)).attr("y", js(by));
            text.attr("x", js(tx)).attr("y", js(ty));
        } else {
            text.attr("x", js(tx));
        }
        bkg.shape_box = Some(Rect::new(bx, by, w + 2.0 * PY, h + 2.0 * PY));
        text.shape_box = Some(text_box(&c.id, self.look.commit, tx, ty));
        if cfg.rotate_commit_label {
            if self.vertical() {
                let t = format!("rotate(-45, {}, {})", js(p.x), js(p.y));
                let m = Affine::rotate(-45.0, p.x, p.y);
                text.attr("transform", t.clone());
                text.transform = Some(m);
                bkg.attr("transform", t);
                bkg.transform = Some(m);
            } else {
                let r_x = -7.5 - ((w + 10.0) / 25.0) * 9.5;
                let r_y = 10.0 + (w / 25.0) * 8.5;
                wrapper.attr(
                    "transform",
                    format!(
                        "translate({}, {}) rotate(-45, {}, {})",
                        js(r_x),
                        js(r_y),
                        js(pos),
                        js(p.y)
                    ),
                );
                wrapper.transform =
                    Some(Affine::translate(r_x, r_y).then(Affine::rotate(-45.0, pos, p.y)));
            }
        }
        wrapper.children.push(bkg);
        wrapper.children.push(text);
        g.children.push(wrapper);
    }

    fn draw_tags(&self, g: &mut El, c: &GitCommit, p: CommitPosition, pos: f64) {
        if c.tags.is_empty() {
            return;
        }
        let mut y_offset = 0.0;
        let mut max_w: f64 = 0.0;
        let mut max_h: f64 = 0.0;
        // (polygon index, hole index, text index, yOffset, text width)
        let mut placed = Vec::new();
        for tag in c.tags.iter().rev() {
            let (w, h) = text_wh(tag, self.look.tag);
            max_w = max_w.max(w);
            max_h = max_h.max(h);
            let start = g.children.len();
            g.children.push(El::new("polygon"));
            g.children.push(El::new("circle"));
            let mut t = El::new("text")
                .with("y", js(p.y - 16.0 - y_offset))
                .with("class", "tag-label");
            t.text = Some(tag.clone());
            let tx = p.pos_with_offset - w / 2.0;
            t.attr("x", js(tx));
            t.shape_box = Some(text_box(tag, self.look.tag, tx, p.y - 16.0 - y_offset));
            g.children.push(t);
            placed.push((start, y_offset, tag.clone()));
            y_offset += 20.0;
        }
        for (start, y_offset, tag) in placed {
            let h2 = max_h / 2.0;
            let ly = p.y - 19.2 - y_offset;
            let pts = [
                (pos - max_w / 2.0 - PX / 2.0, ly + PY),
                (pos - max_w / 2.0 - PX / 2.0, ly - PY),
                (p.pos_with_offset - max_w / 2.0 - PX, ly - h2 - PY),
                (p.pos_with_offset + max_w / 2.0 + PX, ly - h2 - PY),
                (p.pos_with_offset + max_w / 2.0 + PX, ly + h2 + PY),
                (p.pos_with_offset - max_w / 2.0 - PX, ly + h2 + PY),
            ];
            let points = format!(
                "\n      {},{}  \n      {},{}\n      {},{}\n      {},{}\n      {},{}\n      {},{}",
                js(pts[0].0),
                js(pts[0].1),
                js(pts[1].0),
                js(pts[1].1),
                js(pts[2].0),
                js(pts[2].1),
                js(pts[3].0),
                js(pts[3].1),
                js(pts[4].0),
                js(pts[4].1),
                js(pts[5].0),
                js(pts[5].1)
            );
            {
                let poly = &mut g.children[start];
                poly.attr("class", "tag-label-bkg").attr("points", points);
                poly.shape_box = Rect::from_points(&pts);
            }
            let (hx, hy) = (pos - max_w / 2.0 + PX / 2.0, ly);
            {
                let hole = &mut g.children[start + 1];
                hole.attr("cy", js(hy))
                    .attr("cx", js(hx))
                    .attr("r", "1.5")
                    .attr("class", "tag-hole");
                hole.shape_box = Some(Rect::new(hx - 1.5, hy - 1.5, 3.0, 3.0));
            }
            if self.vertical() {
                let y_origin = pos + y_offset;
                let x = p.x;
                let pts = [
                    (x, y_origin + 2.0),
                    (x, y_origin - 2.0),
                    (x + LAYOUT_OFFSET, y_origin - h2 - 2.0),
                    (x + LAYOUT_OFFSET + max_w + 4.0, y_origin - h2 - 2.0),
                    (x + LAYOUT_OFFSET + max_w + 4.0, y_origin + h2 + 2.0),
                    (x + LAYOUT_OFFSET, y_origin + h2 + 2.0),
                ];
                let points = format!(
                    "\n        {},{}\n        {},{}\n        {},{}\n        {},{}\n        {},{}\n        {},{}",
                    js(pts[0].0),
                    js(pts[0].1),
                    js(pts[1].0),
                    js(pts[1].1),
                    js(pts[2].0),
                    js(pts[2].1),
                    js(pts[3].0),
                    js(pts[3].1),
                    js(pts[4].0),
                    js(pts[4].1),
                    js(pts[5].0),
                    js(pts[5].1)
                );
                let rot = format!("rotate(45, {},{})", js(x), js(pos));
                let m = |t: f64| Affine::translate(t, t).then(Affine::rotate(45.0, x, pos));
                {
                    let poly = &mut g.children[start];
                    poly.attr("class", "tag-label-bkg")
                        .attr("points", points)
                        .attr("transform", format!("translate(12,12) {rot}"));
                    poly.shape_box = Rect::from_points(&pts);
                    poly.transform = Some(m(12.0));
                }
                {
                    let (hx, hy) = (x + PX / 2.0, y_origin);
                    let hole = &mut g.children[start + 1];
                    hole.attr("cx", js(hx))
                        .attr("cy", js(hy))
                        .attr("transform", format!("translate(12,12) {rot}"));
                    hole.shape_box = Some(Rect::new(hx - 1.5, hy - 1.5, 3.0, 3.0));
                    hole.transform = Some(m(12.0));
                }
                {
                    let (tx, ty) = (x + 5.0, y_origin + 3.0);
                    let t = &mut g.children[start + 2];
                    t.attr("x", js(tx))
                        .attr("y", js(ty))
                        .attr("transform", format!("translate(14,14) {rot}"));
                    t.shape_box = Some(text_box(&tag, self.look.tag, tx, ty));
                    t.transform = Some(m(14.0));
                }
            }
        }
    }

    fn should_reroute(&self, a: &GitCommit, b: &GitCommit, p1: (f64, f64), p2: (f64, f64)) -> bool {
        let b_furthest = if self.vertical() {
            p1.0 < p2.0
        } else {
            p1.1 < p2.1
        };
        let branch = if b_furthest { &b.branch } else { &a.branch };
        self.d
            .commits
            .iter()
            .any(|x| x.seq > a.seq && x.seq < b.seq && &x.branch == branch)
    }

    fn find_lane(&mut self, y1: f64, y2: f64, depth: usize) -> f64 {
        let candidate = y1 + (y1 - y2).abs() / 2.0;
        if depth > 5 {
            return candidate;
        }
        if self.lanes.iter().all(|l| (l - candidate).abs() >= 10.0) {
            self.lanes.push(candidate);
            return candidate;
        }
        let diff = (y1 - y2).abs();
        self.find_lane(y1, y2 - diff / 5.0, depth + 1)
    }

    fn draw_arrow(&mut self, g: &mut El, a: &GitCommit, b: &GitCommit) {
        let (Some(&p1), Some(&p2)) = (
            self.commit_pos.get(a.id.as_str()),
            self.commit_pos.get(b.id.as_str()),
        ) else {
            return;
        };
        let reroute = self.should_reroute(a, b, p1, p2);
        let merge_side = b.kind == GitCommitType::Merge && b.parents.first() != Some(&a.id);
        let mut color = self.bindex(&b.branch);
        if merge_side {
            color = self.bindex(&a.branch);
        }
        let (x1, y1, x2, y2) = (p1.0, p1.1, p2.0, p2.1);
        let n = js;
        let line_def: String;
        let mut pts: Vec<(f64, f64)> = vec![(x1, y1), (x2, y2)];
        if reroute {
            let arc = "A 10 10, 0, 0, 0,";
            let arc2 = "A 10 10, 0, 0, 1,";
            let r = 10.0;
            let off = 10.0;
            let line_y = if y1 < y2 {
                self.find_lane(y1, y2, 0)
            } else {
                self.find_lane(y2, y1, 0)
            };
            let line_x = if x1 < x2 {
                self.find_lane(x1, x2, 0)
            } else {
                self.find_lane(x2, x1, 0)
            };
            match self.dir {
                GitDirection::TB => {
                    if x1 < x2 {
                        line_def = format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x - r),
                            n(y1),
                            n(line_x),
                            n(y1 + off),
                            n(line_x),
                            n(y2 - r),
                            n(line_x + off),
                            n(y2),
                            n(x2),
                            n(y2)
                        );
                        pts.extend([
                            (line_x - r, y1),
                            (line_x, y1 + off),
                            (line_x, y2 - r),
                            (line_x + off, y2),
                        ]);
                    } else {
                        color = self.bindex(&a.branch);
                        line_def = format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x + r),
                            n(y1),
                            n(line_x),
                            n(y1 + off),
                            n(line_x),
                            n(y2 - r),
                            n(line_x - off),
                            n(y2),
                            n(x2),
                            n(y2)
                        );
                        pts.extend([
                            (line_x + r, y1),
                            (line_x, y1 + off),
                            (line_x, y2 - r),
                            (line_x - off, y2),
                        ]);
                    }
                }
                GitDirection::BT => {
                    if x1 < x2 {
                        line_def = format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x - r),
                            n(y1),
                            n(line_x),
                            n(y1 - off),
                            n(line_x),
                            n(y2 + r),
                            n(line_x + off),
                            n(y2),
                            n(x2),
                            n(y2)
                        );
                        pts.extend([
                            (line_x - r, y1),
                            (line_x, y1 - off),
                            (line_x, y2 + r),
                            (line_x + off, y2),
                        ]);
                    } else {
                        color = self.bindex(&a.branch);
                        line_def = format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(line_x + r),
                            n(y1),
                            n(line_x),
                            n(y1 - off),
                            n(line_x),
                            n(y2 + r),
                            n(line_x - off),
                            n(y2),
                            n(x2),
                            n(y2)
                        );
                        pts.extend([
                            (line_x + r, y1),
                            (line_x, y1 - off),
                            (line_x, y2 + r),
                            (line_x - off, y2),
                        ]);
                    }
                }
                GitDirection::LR => {
                    if y1 < y2 {
                        line_def = format!(
                            "M {} {} L {} {} {arc} {} {} L {} {} {arc2} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(x1),
                            n(line_y - r),
                            n(x1 + off),
                            n(line_y),
                            n(x2 - r),
                            n(line_y),
                            n(x2),
                            n(line_y + off),
                            n(x2),
                            n(y2)
                        );
                        pts.extend([
                            (x1, line_y - r),
                            (x1 + off, line_y),
                            (x2 - r, line_y),
                            (x2, line_y + off),
                        ]);
                    } else {
                        color = self.bindex(&a.branch);
                        line_def = format!(
                            "M {} {} L {} {} {arc2} {} {} L {} {} {arc} {} {} L {} {}",
                            n(x1),
                            n(y1),
                            n(x1),
                            n(line_y + r),
                            n(x1 + off),
                            n(line_y),
                            n(x2 - r),
                            n(line_y),
                            n(x2),
                            n(line_y - off),
                            n(x2),
                            n(y2)
                        );
                        pts.extend([
                            (x1, line_y + r),
                            (x1 + off, line_y),
                            (x2 - r, line_y),
                            (x2, line_y - off),
                        ]);
                    }
                }
            }
        } else {
            let arc = "A 20 20, 0, 0, 0,";
            let arc2 = "A 20 20, 0, 0, 1,";
            let r = 20.0;
            let off = 20.0;
            let straight = format!("M {} {} L {} {}", n(x1), n(y1), n(x2), n(y2));
            // (corner, arc flag, end of the arc) for the one-bend paths.
            let bend = |c: (f64, f64), arc: &str, e: (f64, f64)| {
                (
                    format!(
                        "M {} {} L {} {} {arc} {} {} L {} {}",
                        n(x1),
                        n(y1),
                        n(c.0),
                        n(c.1),
                        n(e.0),
                        n(e.1),
                        n(x2),
                        n(y2)
                    ),
                    [c, e],
                )
            };
            let mut def = None;
            match self.dir {
                GitDirection::TB => {
                    if x1 < x2 {
                        def = Some(if merge_side {
                            bend((x1, y2 - r), arc, (x1 + off, y2))
                        } else {
                            bend((x2 - r, y1), arc2, (x2, y1 + off))
                        });
                    }
                    if x1 > x2 {
                        def = Some(if merge_side {
                            bend((x1, y2 - r), arc2, (x1 - off, y2))
                        } else {
                            bend((x2 + r, y1), arc, (x2, y1 + off))
                        });
                    }
                }
                GitDirection::BT => {
                    if x1 < x2 {
                        def = Some(if merge_side {
                            bend((x1, y2 + r), arc2, (x1 + off, y2))
                        } else {
                            bend((x2 - r, y1), arc, (x2, y1 - off))
                        });
                    }
                    if x1 > x2 {
                        def = Some(if merge_side {
                            bend((x1, y2 + r), arc, (x1 - off, y2))
                        } else {
                            bend((x2 + r, y1), arc2, (x2, y1 - off))
                        });
                    }
                }
                GitDirection::LR => {
                    if y1 < y2 {
                        def = Some(if merge_side {
                            bend((x2 - r, y1), arc2, (x2, y1 + off))
                        } else {
                            bend((x1, y2 - r), arc, (x1 + off, y2))
                        });
                    }
                    if y1 > y2 {
                        def = Some(if merge_side {
                            bend((x2 - r, y1), arc, (x2, y1 - off))
                        } else {
                            bend((x1, y2 + r), arc2, (x1 + off, y2))
                        });
                    }
                }
            }
            let same = if self.vertical() { x1 == x2 } else { y1 == y2 };
            match def {
                Some((d, extra)) if !same => {
                    line_def = d;
                    pts.extend(extra);
                }
                _ => line_def = straight,
            }
        }
        let mut e = El::new("path").with("d", line_def).with(
            "class",
            format!("arrow arrow{}", self.look.color(color, THEME_COLOR_LIMIT)),
        );
        e.shape_box = Rect::from_points(&pts);
        g.children.push(e);
    }

    fn draw_branches(&mut self) -> El {
        let rotate = self.d.config.rotate_commit_label;
        let rot_off = if rotate { 30.0 } else { 0.0 };
        let look = self.look.clone();
        let limit = if look.redux { 12 } else { THEME_COLOR_LIMIT };
        let (px, py) = if look.redux {
            REDUX_PADDING
        } else {
            (0.0, 0.0)
        };
        let radius = js(look.size(4.0, 0.0));
        let mut g = El::new("g");
        for (index, name) in self.d.branches.iter().enumerate() {
            let ci = look.color(index, limit);
            let pos = self.bpos(name);
            let spine = if self.vertical() {
                pos
            } else {
                pos + look.size(-2.0, REDUX_PADDING.1 / 2.0 + 1.0)
            };
            let (x1, y1, x2, y2) = match self.dir {
                GitDirection::TB => (pos, DEFAULT_POS, pos, self.max_pos),
                GitDirection::BT => (pos, self.max_pos, pos, DEFAULT_POS),
                GitDirection::LR => (0.0, spine, self.max_pos, spine),
            };
            let mut line = El::new("line")
                .with("x1", js(x1))
                .with("y1", js(y1))
                .with("x2", js(x2))
                .with("y2", js(y2))
                .with("class", format!("branch branch{ci}"));
            line.shape_box = Rect::from_points(&[(x1, y1), (x2, y2)]);
            g.children.push(line);
            self.lanes.push(spine);

            let (text, tb) = draw_text(name, look.branch);
            let (w, h) = (tb.x1 - tb.x0, tb.y1 - tb.y0);
            let mut bkg = El::new("rect");
            if look.shadow.is_some() {
                bkg.attr("data-look", "neo");
            }
            let mut bkg = bkg
                .with("class", format!("branchLabelBkg label{ci}"))
                .with("style", look.shadow.clone().unwrap_or_default())
                .with("rx", radius.clone())
                .with("ry", radius.clone());
            let (mut bx, mut by) = (-w - 4.0 - rot_off, -h / 2.0 + 10.0);
            bkg.attr("x", js(bx))
                .attr("y", js(by))
                .attr("width", js(w + 18.0 + px))
                .attr("height", js(h + 4.0 + py));
            let (mut lx, mut ly) = (-w - 14.0 - rot_off + px / 2.0, spine - h / 2.0 - 2.0);
            let mut shift = None;
            match self.dir {
                GitDirection::TB => {
                    bx = pos - w / 2.0 - 10.0;
                    by = 0.0;
                    lx = pos - w / 2.0 - 5.0;
                    ly = 0.0;
                    if look.redux {
                        shift = Some((-px / 2.0 - 3.0, -py - 10.0));
                        ly = -py * 2.0 + 7.0;
                    }
                }
                GitDirection::BT => {
                    bx = pos - w / 2.0 - 10.0;
                    by = self.max_pos;
                    lx = pos - w / 2.0 - 5.0;
                    ly = self.max_pos;
                    if look.redux {
                        shift = Some((-px / 2.0 - 3.0, py + 10.0));
                        ly = self.max_pos + py * 2.0 + 4.0;
                    }
                }
                GitDirection::LR => shift = Some((-19.0, spine - 12.0 - py / 2.0)),
            }
            if let Some((tx, ty)) = shift {
                bkg.attr("transform", format!("translate({}, {})", js(tx), js(ty)));
                bkg.transform = Some(Affine::translate(tx, ty));
            }
            if self.vertical() {
                bkg.attr("x", js(bx)).attr("y", js(by));
            }
            bkg.shape_box = Some(Rect::new(bx, by, w + 18.0 + px, h + 4.0 + py));
            g.children.push(bkg);

            let mut label = El::new("g")
                .with("class", format!("label branch-label{ci}"))
                .with("transform", format!("translate({}, {})", js(lx), js(ly)));
            label.transform = Some(Affine::translate(lx, ly));
            label.children.push(text);
            let mut branch_label = El::new("g").with("class", "branchLabel");
            branch_label.children.push(label);
            g.children.push(branch_label);
        }
        g
    }
}

/// Lay out (and draw) a git graph.
pub fn layout(d: &GitDiagram) -> LaidOutGit {
    let theme_vars = ThemeVariables::new(&d.theming);
    let mut r = Renderer {
        look: Look::new(&theme_vars),
        d,
        dir: d.direction,
        branch_pos: HashMap::new(),
        commit_pos: HashMap::new(),
        by_id: d.commits.iter().map(|c| (c.id.as_str(), c)).collect(),
        lanes: Vec::new(),
        max_pos: 0.0,
    };

    // Branch lanes, spaced by the label widths in vertical layouts.
    let mut pos = 0.0;
    for (index, name) in d.branches.iter().enumerate() {
        let (_, b) = draw_text(name, r.look.branch_plain);
        r.branch_pos.insert(name.as_str(), (pos, index));
        pos +=
            50.0 + if d.config.rotate_commit_label {
                40.0
            } else {
                0.0
            } + if r.vertical() {
                (b.x1 - b.x0) / 2.0
            } else {
                0.0
            };
    }

    let mut elements = vec![El::new("g")];
    let (b0, l0) = r.draw_commits(false);
    elements.push(b0);
    elements.push(l0);
    if d.config.show_branches {
        let g = r.draw_branches();
        elements.push(g);
    }
    let mut arrows = El::new("g").with("class", "commit-arrows");
    for c in &d.commits {
        for p in &c.parents {
            if let Some(a) = r.by_id.get(p.as_str()).copied() {
                r.draw_arrow(&mut arrows, a, c);
            }
        }
    }
    elements.push(arrows);
    let (b1, l1) = r.draw_commits(true);
    elements.push(b1);
    elements.push(l1);

    let bounds = |els: &[El]| {
        els.iter()
            .fold(None, |acc, e| Rect::union(acc, e.bbox_in_parent()))
            .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
    };
    if let Some(title) = d.title.as_deref().filter(|t| !t.is_empty()) {
        let b = bounds(&elements);
        let x = b.x0 + (b.x1 - b.x0) / 2.0;
        let y = -d.config.title_top_margin;
        let (lo, hi, adv) = r.look.title.extent(title);
        let (asc, desc) = r.look.title.ascent_descent();
        let left = x - adv / 2.0 + lo;
        let w = ((hi - lo) * 64.0).ceil() / 64.0;
        let mut t = El::new("text")
            .with("text-anchor", "middle")
            .with("x", js(x))
            .with("y", js(y))
            .with("class", "gitTitleText");
        t.text = Some(title.to_string());
        t.shape_box = Some(Rect::new(left, y - asc, w, asc + desc));
        elements.push(t);
    }
    let b = bounds(&elements);
    let pad = d.config.diagram_padding;
    LaidOutGit {
        theme_vars,
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        elements,
        view_box: (
            b.x0 - pad,
            b.y0 - pad,
            b.x1 - b.x0 + 2.0 * pad,
            b.y1 - b.y0 + 2.0 * pad,
        ),
    }
}
