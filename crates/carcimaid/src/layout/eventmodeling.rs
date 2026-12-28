//! Event modeling layout: a port of mermaid 11.15's `eventmodeling/db.ts` and
//! of the geometry in its `renderer.ts`.
//!
//! The frames are boxes in a row, each a little to the right of the one before
//! it, in the swimlane of what they show. mermaid means the frames of a
//! namespace to share a swimlane, but never notes which namespace a swimlane is
//! for, so each frame with a namespace gets one of its own.

use std::collections::BTreeMap;

use crate::ir::{EventData, EventEntity, EventFrame, EventModel};
use crate::text::{self, Font};
use crate::theme::ThemeVariables;

const LANE_MIN_HEIGHT: f64 = 70.0;
/// The space in a swimlane around its boxes.
pub const LANE_PADDING: f64 = 15.0;
const LANE_GAP: f64 = 10.0;
/// The space in a box around its text.
pub const BOX_PADDING: f64 = 10.0;
/// How far a box reaches back over the one before it.
const BOX_OVERLAP: f64 = 90.0;
/// The narrowest and widest a box's text can be, and the least and most high.
const BOX_WIDTH: (f64, f64) = (80.0, 450.0);
const BOX_HEIGHT: (f64, f64) = (80.0, 750.0);
/// Where the first box starts, after the swimlanes' labels.
const START_X: f64 = 250.0;
/// Where a swimlane's label is.
pub const LABEL_AT: f64 = 30.0;
/// What a box's text is wrapped at.
pub const TEXT_WIDTH: f64 = 430.0;
/// The size mermaid measures a box's text at, whatever it is drawn at.
const TEXT_SIZE: f64 = 16.0;

/// A swimlane.
#[derive(Debug, Clone, PartialEq)]
pub struct EventLane {
    pub label: String,
    pub y: f64,
    pub height: f64,
    /// Where its last box ends.
    right: f64,
}

/// A frame's box.
#[derive(Debug, Clone, PartialEq)]
pub struct EventBox {
    pub entity: EventEntity,
    /// The key of its swimlane.
    lane: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Its text, as HTML.
    pub html: String,
}

/// A laid-out event model.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidOutEventModel {
    pub theme_vars: ThemeVariables,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub use_max_width: bool,
    /// `x`, `y`, width and height.
    pub view_box: [f64; 4],
    /// The swimlanes' width.
    pub lane_width: f64,
    pub lanes: Vec<EventLane>,
    pub boxes: Vec<EventBox>,
    /// The arrows, from x, y to x, y.
    pub relations: Vec<[f64; 4]>,
}

/// A line's size as `calculateTextDimensions` finds it: in bold, rounded, with
/// white space collapsed as SVG text does.
fn line_size(line: &str) -> (f64, f64) {
    let line = line.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    text::bold_line_size(&line, TEXT_SIZE)
}

fn wrap(label: &str) -> String {
    text::wrap_label_hyphenated(label, TEXT_WIDTH, &|s| line_size(s).0).join("<br/>")
}

/// `calculateTextProps`: a box's text, and the size mermaid takes it to have.
/// It measures the HTML as if it were text, tags and all, and then makes up for
/// that by taking a third of the width where there is data.
fn text_of(frame: &EventFrame) -> (String, f64, f64) {
    // `extractName`: a namespace is only one where there is a single dot.
    let name = split_namespace(&frame.identifier).map_or(&*frame.identifier, |(_, name)| name);
    let name = wrap(name);
    let Some(data) = &frame.data else {
        let html = format!("<b>{name}</b>");
        let (width, height) = size_of(&html);
        return (html, width, height);
    };
    let (text, end) = match data {
        EventData::Inline(t) => (t, ""),
        EventData::Block(t) => (t, "<br/>"),
    };
    let data = wrap(&crate::label::sanitize(text)).replace(' ', "&nbsp;") + end;
    let html = |data: &str| {
        format!(
            concat!(
                r#"<b>{name}</b><br/><br/><code style="text-align: left; "#,
                r#"display: block;max-width:{width}px">{data}</code>"#,
            ),
            name = name,
            width = TEXT_WIDTH,
            data = data,
        )
    };
    let (width, height) = size_of(&html(&data));
    // The no-break spaces also went between the attributes of tags, which are
    // tags no more. mermaid leaves such SVGs malformed; this drops the tags.
    (html(&crate::label::sanitize(&data)), width / 3.0, height)
}

/// `calculateTextDimensions` of some HTML.
fn size_of(html: &str) -> (f64, f64) {
    text::split_breaks(html)
        .into_iter()
        .map(line_size)
        .fold((0.0, 0.0), |(w, h), line| (w.max(line.0), h + line.1))
}

fn split_namespace(identifier: &str) -> Option<(&str, &str)> {
    identifier
        .split_once('.')
        .filter(|(_, name)| !name.contains('.'))
}

/// `calculateSwimlaneProps`: the key of a frame's swimlane, by which they are
/// ordered, and its label if it is new.
fn lane_of(frame: &EventFrame, lanes: &BTreeMap<usize, EventLane>) -> (usize, String) {
    let (first, label, prefix) = match frame.entity {
        EventEntity::Ui | EventEntity::Processor => (0, "UI/Automation", "UI/A: "),
        EventEntity::Command | EventEntity::ReadModel => (100, "Command/Read Model", "C/RM: "),
        EventEntity::Event => (200, "Events", "Stream: "),
    };
    match split_namespace(&frame.identifier) {
        Some((namespace, _)) => {
            let last = lanes.range(first..first + 100).next_back();
            let key = last.map_or(first, |(k, _)| *k) + 1;
            (key, format!("{prefix}{namespace}"))
        }
        None => (first, label.to_string()),
    }
}

/// Lay out an event model.
pub fn layout(d: &EventModel) -> LaidOutEventModel {
    let mut lanes: BTreeMap<usize, EventLane> = BTreeMap::new();
    let mut boxes: Vec<EventBox> = Vec::with_capacity(d.frames.len());
    // The boxes each relation joins.
    let mut joined: Vec<(usize, usize)> = Vec::new();
    let mut right: f64 = 0.0;

    for (i, frame) in d.frames.iter().enumerate() {
        let (html, w, h) = text_of(frame);
        let size = |v: f64, (min, max): (f64, f64)| {
            (v + 2.0 * BOX_PADDING).min(max).max(min) + 2.0 * BOX_PADDING
        };
        let (width, height) = (size(w, BOX_WIDTH), size(h, BOX_HEIGHT));

        let (key, label) = lane_of(frame, &lanes);
        let x = match boxes.last() {
            None => START_X,
            Some(b) if b.lane == key => lanes[&key].right + BOX_PADDING,
            Some(b) => b.x + b.width + BOX_PADDING - BOX_OVERLAP + BOX_PADDING,
        };
        // Those there were before this one count without their padding.
        right = lanes
            .values()
            .map(|l| l.right)
            .fold(x + width + BOX_PADDING, f64::max);
        let lane = lanes.entry(key).or_insert(EventLane {
            label,
            y: 0.0,
            height: LANE_MIN_HEIGHT + 2.0 * LANE_PADDING,
            right: 0.0,
        });
        lane.right = x + width;
        lane.height = lane.height.max(height + 2.0 * LANE_PADDING);
        boxes.push(EventBox {
            entity: frame.entity,
            lane: key,
            x,
            y: 0.0,
            width,
            height,
            html,
        });

        if frame.reset {
            continue;
        }
        // A frame goes by its name, so it is the first with that name that is
        // joined.
        let find = |name: &str| d.frames[..=i].iter().position(|f| f.name == name);
        let Some(target) = find(&frame.name) else {
            continue;
        };
        if frame.sources.is_empty() {
            let other = |b: &EventBox| b.lane != boxes[target].lane;
            joined.extend(boxes[..i].iter().rposition(other).map(|s| (s, target)));
        } else {
            for f in d.frames.iter().filter(|f| frame.sources.contains(&f.name)) {
                joined.extend(find(&f.name).map(|s| (s, target)));
            }
        }
    }

    let mut y = 0.0;
    for lane in lanes.values_mut() {
        lane.y = y;
        y += lane.height + LANE_GAP;
    }
    for b in &mut boxes {
        b.y = lanes[&b.lane].y + LANE_PADDING;
    }
    let relation = |(source, target): (usize, usize)| {
        let (s, t) = (&boxes[source], &boxes[target]);
        let upwards = s.y > t.y;
        [
            s.x + s.width * 2.0 / 3.0,
            if upwards { s.y } else { s.y + s.height },
            t.x + t.width / 3.0,
            if upwards { t.y + t.height } else { t.y },
        ]
    };
    let relations = joined.into_iter().map(relation).collect();

    let theme_vars = ThemeVariables::new(d.theme, d.theme_explicit, &d.theme_variables);
    let lanes: Vec<EventLane> = lanes.into_values().collect();
    let lane_width = right + LANE_PADDING;
    LaidOutEventModel {
        view_box: view_box(&theme_vars.font(), &lanes, lane_width, d.padding),
        theme_vars,
        acc_title: d.acc_title.clone(),
        acc_descr: d.acc_descr.clone(),
        use_max_width: d.use_max_width,
        lane_width,
        lanes,
        boxes,
        relations,
    }
}

/// `setupGraphViewbox`: the box of everything drawn, which is the swimlanes'
/// but for labels that reach out of them, with `padding` around it.
fn view_box(font: &Font, lanes: &[EventLane], lane_width: f64, padding: f64) -> [f64; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (ascent, descent) = font.ascent_descent();
    for lane in lanes {
        let (left, right, _) = font.run_box(&lane.label, true);
        let baseline = lane.y + LABEL_AT;
        x0 = x0.min(LABEL_AT + left);
        x1 = x1.max(lane_width).max(LABEL_AT + right);
        y0 = y0.min(baseline - ascent);
        y1 = y1.max(lane.y + lane.height).max(baseline + descent);
    }
    // The browser keeps these as single-precision numbers.
    let single = |v: f64| f64::from(v as f32);
    [
        single(x0) - padding,
        single(y0) - padding,
        single(x1 - x0) + 2.0 * padding,
        single(y1 - y0) + 2.0 * padding,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay(body: &str) -> LaidOutEventModel {
        let s = format!("eventmodeling\n{body}");
        let Ok(crate::ir::Diagram::EventModel(d)) = crate::parser::parse(&s) else {
            unreachable!()
        };
        layout(&d)
    }

    fn labels(l: &LaidOutEventModel) -> Vec<&str> {
        l.lanes.iter().map(|l| &*l.label).collect()
    }

    #[test]
    fn every_namespaced_frame_has_its_own_swimlane() {
        let l = lay("tf 1 evt S.A\ntf 2 evt S.B\ntf 3 ui C\ntf 4 cmd a.b.c\ntf 5 pcr D");
        assert_eq!(
            labels(&l),
            [
                "UI/Automation",
                "Command/Read Model",
                "Stream: S",
                "Stream: S"
            ]
        );
        assert_eq!(l.boxes[1].html, "<b>B</b>");
        assert_eq!(l.boxes[3].html, "<b>a.b.c</b>");
    }

    #[test]
    fn boxes_overlap_but_in_their_own_swimlane() {
        let l = lay("tf 1 ui A\ntf 2 cmd B\ntf 3 rmo C");
        let at: Vec<_> = l.boxes.iter().map(|b| (b.x, b.y, b.width)).collect();
        assert_eq!(
            at,
            [
                (250.0, 15.0, 135.0),
                (315.0, 155.0, 135.0),
                (460.0, 155.0, 134.0)
            ]
        );
        assert_eq!(l.lane_width, 619.0);
        assert_eq!(l.view_box, [-30.0, -30.0, 679.0, 330.0]);
    }

    #[test]
    fn joins_frames() {
        let joined = |body: &str| {
            let l = lay(body);
            let place = |x: f64, of: fn(&EventBox) -> f64| {
                l.boxes
                    .iter()
                    .position(|b| (of(b) - x).abs() < 0.01)
                    .unwrap()
            };
            let ends = |r: &[f64; 4]| {
                (
                    place(r[0], |b| b.x + b.width * 2.0 / 3.0),
                    place(r[2], |b| b.x + b.width / 3.0),
                )
            };
            l.relations.iter().map(ends).collect::<Vec<_>>()
        };
        // The last one in another swimlane, however far back.
        assert_eq!(
            joined("tf 1 ui A\ntf 2 cmd B\ntf 3 cmd C"),
            [(0, 1), (0, 2)]
        );
        assert_eq!(joined("tf 1 evt A\ntf 2 evt B"), []);
        // Reset frames have no arrow, nor do sources that come later.
        assert_eq!(joined("tf 1 ui A\nrf 2 cmd B\nrf 3 evt C ->> 1"), []);
        assert_eq!(
            joined("tf 1 ui A\ntf 2 cmd B ->> 3\ntf 3 evt C ->> 2 ->> 1"),
            [(0, 2), (1, 2)]
        );
        // Frames of one name are all taken for the first.
        assert_eq!(
            joined("tf 1 ui A\ntf 2 cmd B\ntf 2 evt C"),
            [(0, 1), (0, 1)]
        );
    }

    #[test]
    fn empty_models_are_only_padding() {
        assert_eq!(lay("").view_box, [-30.0, -30.0, 60.0, 60.0]);
    }

    #[test]
    fn shows_data() {
        let html = |data: &str| {
            let html = lay(&format!("tf 1 ui A {data}")).boxes.remove(0).html;
            let (_, code) = html.split_once("430px\">").unwrap();
            code.strip_suffix("</code>").unwrap().to_string()
        };
        assert_eq!(html("{ a  b: 'c' }"), "a&nbsp;b:&nbsp;'c'");
        assert_eq!(
            html("{ <b>x</b> & <script>y</script>z }"),
            "<b>x</b>&nbsp;&amp;&nbsp;z"
        );
        assert_eq!(html("{ <a href=\"/x\">y</a> <img src=\"z\"> }"), "y&nbsp;");
        // mermaid cannot measure a blank first line, and draws nothing.
        assert_eq!(html("[[D]]\ndata D {\n\n  a\n}"), "\n&nbsp;a<br>");
    }
}
