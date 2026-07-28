//! The arrowhead `<marker>` definitions mermaid's flowchart-v2 renderer emits.
//!
//! These are reproduced verbatim from mermaid's output (the full set of 12 is
//! always emitted, regardless of which arrowheads a diagram uses) so that the
//! structural comparison matches mermaid element-for-element. The only
//! substitution is the diagram id prefix in each marker's `id`.

/// All 12 marker elements, with `{ID}` substituted for the diagram id prefix.
pub fn block(id: &str) -> String {
    TEMPLATE.replace("{ID}", id)
}

/// A colour-matched `point` arrow marker variant (`side` = "Start" or "End") for
/// a stroke-coloured edge — the default point arrow with the colour applied and
/// an id suffixed by the colour, as mermaid emits for `linkStyle stroke:<colour>`.
pub fn colored_point(id: &str, side: &str, color: &str) -> String {
    // Start/end share geometry apart from refX (mermaid keeps refX=5 for both
    // colour variants; only orientation differs, handled by `orient="auto"`).
    let (refx, d) = if side == "Start" {
        ("4.5", "M 0 5 L 10 10 L 10 0 z")
    } else {
        ("5", "M 0 0 L 10 5 L 0 10 z")
    };
    let slug = color_slug(color);
    format!(
        concat!(
            r#"<marker id="{id}_flowchart-v2-point{side}_{slug}" class="marker flowchart-v2" "#,
            r#"viewBox="0 0 10 10" refX="{refx}" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" "#,
            r#"markerHeight="8" orient="auto"><path d="{d}" class="arrowMarkerPath" "#,
            r#"style="stroke-width: 1; stroke-dasharray: 1, 0;" stroke="{color}" fill="{color}"/></marker>"#,
        ),
        id = id,
        side = side,
        color = color,
        slug = slug,
        refx = refx,
        d = d,
    )
}

/// The colour as it appears inside a marker `id`. mermaid builds the id from the
/// stroke colour with every non-alphanumeric character replaced by `_`, so
/// `#D50000` becomes `_D50000` — an `id` may not contain `#`, which would make
/// the `url(#…)` reference unresolvable.
pub fn color_slug(color: &str) -> String {
    color
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

const TEMPLATE: &str = concat!(
    r#"<marker id="{ID}_flowchart-v2-pointEnd" class="marker flowchart-v2" viewBox="0 0 10 10" refX="5" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="8" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-pointStart" class="marker flowchart-v2" viewBox="0 0 10 10" refX="4.5" refY="5" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="8" orient="auto"><path d="M 0 5 L 10 10 L 10 0 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-pointEnd-margin" class="marker flowchart-v2" viewBox="0 0 11.5 14" refX="11.5" refY="7" markerUnits="userSpaceOnUse" markerWidth="10.5" markerHeight="14" orient="auto"><path d="M 0 0 L 11.5 7 L 0 14 z" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-pointStart-margin" class="marker flowchart-v2" viewBox="0 0 11.5 14" refX="1" refY="7" markerUnits="userSpaceOnUse" markerWidth="11.5" markerHeight="14" orient="auto"><polygon points="0,7 11.5,14 11.5,0" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-circleEnd" class="marker flowchart-v2" viewBox="0 0 10 10" refX="11" refY="5" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-circleStart" class="marker flowchart-v2" viewBox="0 0 10 10" refX="-1" refY="5" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-circleEnd-margin" class="marker flowchart-v2" viewBox="0 0 10 10" refY="5" refX="12.25" markerUnits="userSpaceOnUse" markerWidth="14" markerHeight="14" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-circleStart-margin" class="marker flowchart-v2" viewBox="0 0 10 10" refX="-2" refY="5" markerUnits="userSpaceOnUse" markerWidth="14" markerHeight="14" orient="auto"><circle cx="5" cy="5" r="5" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-crossEnd" class="marker cross flowchart-v2" viewBox="0 0 11 11" refX="12" refY="5.2" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><path d="M 1,1 l 9,9 M 10,1 l -9,9" class="arrowMarkerPath" style="stroke-width: 2; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-crossStart" class="marker cross flowchart-v2" viewBox="0 0 11 11" refX="-1" refY="5.2" markerUnits="userSpaceOnUse" markerWidth="11" markerHeight="11" orient="auto"><path d="M 1,1 l 9,9 M 10,1 l -9,9" class="arrowMarkerPath" style="stroke-width: 2; stroke-dasharray: 1, 0;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-crossEnd-margin" class="marker cross flowchart-v2" viewBox="0 0 15 15" refX="17.7" refY="7.5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 1,1 L 14,14 M 1,14 L 14,1" class="arrowMarkerPath" style="stroke-width: 2.5;"/></marker>"#,
    r#"<marker id="{ID}_flowchart-v2-crossStart-margin" class="marker cross flowchart-v2" viewBox="0 0 15 15" refX="-3.5" refY="7.5" markerUnits="userSpaceOnUse" markerWidth="12" markerHeight="12" orient="auto"><path d="M 1,1 L 14,14 M 1,14 L 14,1" class="arrowMarkerPath" style="stroke-width: 2.5; stroke-dasharray: 1, 0;"/></marker>"#,
);
