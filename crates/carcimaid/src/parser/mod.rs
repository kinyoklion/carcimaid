//! Parsing mermaid source text into the [`crate::ir`] diagram model.
//!
//! The top-level [`parse`] sniffs the diagram type from the first significant
//! line and dispatches to a per-type parser; types without one return
//! [`Error::Unsupported`].

use crate::ir::{Diagram, ElkModelOrder, ElkOptions, LayoutEngine, Look, Theme};
use crate::{Error, Result};

pub mod architecture;
pub mod block;
pub mod c4;
pub mod class;
mod config;
pub mod er;
pub mod eventmodeling;
pub mod flowchart;
pub mod gantt;
pub mod git;
pub mod ishikawa;
pub mod journey;
pub mod kanban;
pub mod mindmap;
pub mod packet;
pub mod pie;
pub mod quadrant;
pub mod radar;
pub mod requirement;
pub mod sankey;
pub mod sequence;
pub mod state;
pub mod timeline;
pub mod treemap;
pub mod treeview;
pub mod venn;
pub mod wardley;
pub mod xychart;
pub mod zenuml;
mod zenuml_chars;

/// mermaid's `cleanupText`: the attributes of HTML tags take single quotes, so
/// that they do not end a quoted label (`"<b class="x">…"`).
fn single_quote_attributes(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        let is_tag = rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let Some(end) = rest.find('>').filter(|_| is_tag) else {
            continue;
        };
        let mut tag = &rest[..end];
        rest = &rest[end..];
        while let Some(open) = tag.find("=\"") {
            let value = &tag[open + 2..];
            let Some(close) = value.find('"') else {
                break;
            };
            out.push_str(&tag[..open]);
            out.push_str("='");
            out.push_str(&value[..close]);
            out.push('\'');
            tag = &value[close + 1..];
        }
        out.push_str(tag);
    }
    out.push_str(rest);
    out
}

/// Parse mermaid source into a [`Diagram`].
pub fn parse(source: &str) -> Result<Diagram> {
    let title = frontmatter_title(source);
    let node_spacing = frontmatter_flowchart_num(source, "nodeSpacing");
    let rank_spacing = frontmatter_flowchart_num(source, "rankSpacing");
    let look = frontmatter_look(source).or_else(|| init_look(source));
    let look_name = frontmatter_look_name(source);
    let theme = config_theme(source);
    let config_entries = config::entries(source);
    let theme_variables = config::theme_variables(&config_entries);
    let layout = frontmatter_value(source, "layout")
        .or_else(|| init_value(source, "layout"))
        .and_then(|v| layout_from_str(&v));
    let elk = frontmatter_elk(source);
    let original = source.to_string();
    let source = &single_quote_attributes(strip_frontmatter(source));
    let header =
        first_keyword(source).ok_or_else(|| Error::Parse("empty diagram (no content)".into()))?;

    match header {
        "flowchart" | "graph" | "flowchart-elk" => {
            let mut f = flowchart::parse(source)?;
            f.title = title; // visible title from frontmatter
                             // `flowchart-elk` is mermaid's (deprecated) header alias for
                             // `flowchart` with `layout: elk`; an explicit `layout:` wins.
            f.layout = layout.unwrap_or(if header == "flowchart-elk" {
                LayoutEngine::Elk
            } else {
                LayoutEngine::Dagre
            });
            f.elk = elk;
            f.node_spacing = node_spacing;
            f.rank_spacing = rank_spacing;
            if let Some(lk) = look {
                f.look = lk;
            }
            if let Some(th) = theme {
                f.theme = th;
                f.theme_explicit = true;
            }
            f.theme_variables = theme_variables;
            Ok(Diagram::Flowchart(f))
        }
        "sequenceDiagram" => {
            let mut s = sequence::parse_with(source, sequence::config(&config_entries))?;
            if s.title.is_none() {
                s.title = title; // visible title from frontmatter
            }
            if let Some(th) = theme {
                s.theme = th;
                s.theme_explicit = true;
            }
            s.theme_variables = theme_variables;
            Ok(Diagram::Sequence(s))
        }
        "classDiagram" | "classDiagram-v2" => {
            let mut c = class::parse(source)?;
            c.title = title;
            if let Some(lk) = look {
                c.look = lk;
            }
            if let Some(th) = theme {
                c.theme = th;
            }
            if frontmatter_value(&original, "hierarchicalNamespaces").as_deref() == Some("false") {
                c.hierarchical_namespaces = false;
            }
            Ok(Diagram::Class(c))
        }
        "stateDiagram" | "stateDiagram-v2" => {
            let mut d = state::parse(source)?;
            d.title = title;
            d.look_name = look_name;
            if let Some(lk) = look {
                d.look = lk;
            }
            if let Some(th) = theme {
                d.theme = th;
            }
            Ok(Diagram::State(d))
        }
        "gitGraph" | "gitGraph:" => {
            let bool_opt = |key: &str| {
                frontmatter_value(&original, key)
                    .or_else(|| init_value(&original, key))
                    .and_then(|v| match v.as_str() {
                        "true" => Some(true),
                        "false" => Some(false),
                        _ => None,
                    })
            };
            let mut pc = git::GitParseConfig::default();
            if let Some(v) = frontmatter_value(&original, "mainBranchName")
                .or_else(|| init_value(&original, "mainBranchName"))
            {
                pc.main_branch_name = v;
            }
            if let Some(v) = frontmatter_value(&original, "mainBranchOrder")
                .or_else(|| init_value(&original, "mainBranchOrder"))
                .and_then(|v| v.parse().ok())
            {
                pc.main_branch_order = v;
            }
            let mut g = git::parse(source, &pc)?;
            if g.title.is_none() {
                g.title = title;
            }
            if let Some(th) = theme {
                g.theme = th;
            }
            let c = &mut g.config;
            for (key, slot) in [
                ("showBranches", &mut c.show_branches),
                ("showCommitLabel", &mut c.show_commit_label),
                ("rotateCommitLabel", &mut c.rotate_commit_label),
                ("parallelCommits", &mut c.parallel_commits),
            ] {
                if let Some(v) = bool_opt(key) {
                    *slot = v;
                }
            }
            Ok(Diagram::Git(g))
        }
        "erDiagram" => {
            let mut e = er::parse(source)?;
            e.title = title;
            if let Some(th) = theme {
                e.theme = th;
            }
            Ok(Diagram::Er(e))
        }
        "xychart" | "xychart-beta" => Ok(Diagram::XyChart(xychart::parse(&original, source)?)),
        "gantt" => Ok(Diagram::Gantt(gantt::parse(&original, source)?)),
        h if h == "block" || h.starts_with("block-beta") || h.starts_with("block:") => {
            Ok(Diagram::Block(block::parse(&original, source)?))
        }
        "requirementDiagram" => Ok(Diagram::Requirement(requirement::parse(&original, source)?)),
        // mermaid's detector is `/^\s*treemap/`; the grammar then accepts only
        // `treemap` and `treemap-beta`.
        h if h.starts_with("treemap") => Ok(Diagram::Treemap(treemap::parse(&original, source)?)),
        "mindmap" => Ok(Diagram::Mindmap(mindmap::parse(&original, source)?)),
        // mermaid's detector is `/^\s*architecture/`; the grammar then
        // accepts only `architecture-beta`.
        h if h.starts_with("architecture") => Ok(Diagram::Architecture(architecture::parse(
            &original, source,
        )?)),
        // mermaid's detector is `/^\s*timeline/`.
        h if h.starts_with("timeline") => {
            Ok(Diagram::Timeline(timeline::parse(&original, source)?))
        }
        // mermaid's detector is `/^\s*quadrantChart/`.
        h if h.starts_with("quadrantChart") => {
            Ok(Diagram::Quadrant(quadrant::parse(&original, source)?))
        }
        // mermaid's detector is `/^\s*radar-beta/`.
        h if h.starts_with("radar-beta") => Ok(Diagram::Radar(radar::parse(&original, source)?)),
        // mermaid's detector is `/^\s*pie/`; the grammar then wants `pie`
        // on its own.
        h if h.starts_with("pie") => Ok(Diagram::Pie(pie::parse(&original, source)?)),
        // mermaid's detector is `/^\s*kanban/`.
        h if h.starts_with("kanban") => Ok(Diagram::Kanban(kanban::parse(&original, source)?)),
        // mermaid's detector is `/^\s*sankey(-beta)?/`; the grammar then
        // wants `sankey` or `sankey-beta` and a line break.
        h if h.starts_with("sankey") => Ok(Diagram::Sankey(sankey::parse(&original, source)?)),
        // mermaid's detector is `/^\s*journey/`.
        h if h.starts_with("journey") => Ok(Diagram::Journey(journey::parse(&original, source)?)),
        // mermaid's detector is `/^\s*C4Context|C4Container|C4Component|C4Dynamic|C4Deployment/`;
        // the grammar then wants the keyword as a whole word.
        h if h.starts_with("C4") => Ok(Diagram::C4(c4::parse(&original, source)?)),
        // mermaid's detector is `/^\s*packet(-beta)?/`; the grammar then
        // wants `packet` on its own or `packet-beta`.
        h if h.starts_with("packet") => Ok(Diagram::Packet(packet::parse(&original, source)?)),
        // mermaid's detector is `/^\s*venn-beta/`; the grammar then wants it
        // as a whole word.
        h if h.starts_with("venn-beta") => Ok(Diagram::Venn(venn::parse(&original, source)?)),
        // mermaid's detector is `/^\s*ishikawa(-beta)?\b/i`.
        h if ishikawa::is_header(h) => Ok(Diagram::Ishikawa(ishikawa::parse(&original, source)?)),
        // mermaid's detector is `/^\s*treeView-beta/`; the grammar then wants it
        // as a whole word.
        h if h.starts_with("treeView-beta") => {
            Ok(Diagram::TreeView(treeview::parse(&original, source)?))
        }
        // mermaid's detector is `/^\s*wardley-beta/i`; the grammar then wants it
        // in lower case.
        h if h.to_ascii_lowercase().starts_with("wardley-beta") => {
            Ok(Diagram::Wardley(wardley::parse(&original, source)?))
        }
        // mermaid's detector is `/^\s*eventmodeling/`; the grammar then wants it
        // as a whole word.
        h if h.starts_with("eventmodeling") => Ok(Diagram::EventModel(eventmodeling::parse(
            &original, source,
        )?)),
        // mermaid's detector is `/^\s*zenuml/`.
        h if h.starts_with("zenuml") => Ok(Diagram::Zenuml(zenuml::parse(&original, source)?)),
        other => Err(Error::Unsupported(format!("diagram type `{other}`"))),
    }
}

/// Read a numeric value from the frontmatter `config.flowchart.<key>` block,
/// e.g. `nodeSpacing`/`rankSpacing`. We only need the `flowchart:` sub-map, so
/// this is a lightweight scan rather than a full YAML parse: find the
/// `flowchart:` line inside `config:`, then the first `  <key>: <num>` under it.
fn frontmatter_flowchart_num(source: &str, key: &str) -> Option<f64> {
    let mut lines = source.lines().skip_while(|l| l.trim().is_empty());
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut in_flowchart = false;
    for l in lines {
        let t = l.trim();
        if t == "---" {
            break;
        }
        // `flowchart:` opens the sub-map; any other top-level `config`/`x:` key
        // (no leading indent beyond the config block) closes it.
        if t == "flowchart:" {
            in_flowchart = true;
            continue;
        }
        if in_flowchart {
            if let Some(v) = t.strip_prefix(key).and_then(|r| r.trim().strip_prefix(':')) {
                return v.trim().parse().ok();
            }
        }
    }
    None
}

/// Read the top-level `config.look` from the frontmatter, mapping mermaid's
/// look names to a [`Look`]. `look:` is a sibling of `flowchart:` inside the
/// `config:` block; we don't need to know its exact nesting — any `look:` line
/// in the frontmatter is the diagram look (the `flowchart:` sub-map has no such
/// key), so a lightweight scan for the first `look:` line suffices.
fn frontmatter_look(source: &str) -> Option<Look> {
    look_from_str(&frontmatter_look_name(source)?)
}

/// The frontmatter's `look:` value as written (mermaid echoes it verbatim in
/// `data-look` attributes, e.g. `default`).
fn frontmatter_look_name(source: &str) -> Option<String> {
    let mut lines = source.lines().skip_while(|l| l.trim().is_empty());
    if lines.next()?.trim() != "---" {
        return None;
    }
    for l in lines {
        let t = l.trim();
        if t == "---" {
            break;
        }
        if let Some(v) = t.strip_prefix("look:") {
            return Some(v.trim().trim_matches(['"', '\'']).to_string());
        }
    }
    None
}

/// The value of the first `key:` line inside the frontmatter block (quotes
/// stripped), or `None` when absent. Like [`frontmatter_look`], a lightweight
/// line scan rather than a YAML parse — enough for scalar keys such as
/// `config.layout` whose names don't collide with other config keys.
fn frontmatter_value(source: &str, key: &str) -> Option<String> {
    let mut lines = source.lines().skip_while(|l| l.trim().is_empty());
    if lines.next()?.trim() != "---" {
        return None;
    }
    for l in lines {
        let t = l.trim();
        if t == "---" {
            break;
        }
        if let Some(v) = t.strip_prefix(key).and_then(|r| r.strip_prefix(':')) {
            let v = v.trim().trim_matches(['"', '\'']);
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Read a string value from a `%%{init: {...}}%%` directive (`"key": "v"` or
/// `'key': 'v'`). A best-effort substring scan, like [`init_look`].
fn init_value(source: &str, key: &str) -> Option<String> {
    for l in source.lines() {
        let t = l.trim();
        if !t.starts_with("%%{") {
            continue;
        }
        for q in ['"', '\''] {
            let needle = format!("{q}{key}{q}");
            if let Some(i) = t.find(&needle) {
                let rest = t[i + needle.len()..].trim_start().strip_prefix(':')?;
                let rest = rest.trim_start().trim_start_matches(['"', '\'']);
                let end = rest.find(['"', '\'', ',', '}']).unwrap_or(rest.len());
                return Some(rest[..end].trim().to_string());
            }
        }
    }
    None
}

/// Map a mermaid `layout` config value to a [`LayoutEngine`]. mermaid also
/// accepts the ELK sub-algorithm names (`elk.layered`, …); all of them map to
/// our ELK layered engine.
fn layout_from_str(v: &str) -> Option<LayoutEngine> {
    match v {
        "dagre" => Some(LayoutEngine::Dagre),
        v if v == "elk" || v.starts_with("elk.") => Some(LayoutEngine::Elk),
        _ => None,
    }
}

/// Read the `config.elk` options mermaid forwards to ELK from the frontmatter.
/// It drops `cycleBreakingStrategy`, which has no default value, as an unknown
/// key, so only a site-wide configuration can set that one.
fn frontmatter_elk(source: &str) -> ElkOptions {
    let mut opts = ElkOptions::default();
    if let Some(v) = frontmatter_value(source, "mergeEdges") {
        opts.merge_edges = v == "true";
    }
    if let Some(v) = frontmatter_value(source, "considerModelOrder") {
        opts.model_order = match v.as_str() {
            "NONE" => ElkModelOrder::None,
            "PREFER_EDGES" => ElkModelOrder::PreferEdges,
            "PREFER_NODES" => ElkModelOrder::PreferNodes,
            _ => ElkModelOrder::NodesAndEdges,
        };
    }
    if let Some(v) = frontmatter_value(source, "forceNodeModelOrder") {
        opts.force_node_model_order = v == "true";
    }
    opts
}

/// The theme the diagram's configuration names (`config.theme` in the
/// frontmatter, or a `%%{init}%%` directive, which wins). `None` when it names
/// none, or one carcimaid does not know.
pub(crate) fn config_theme(source: &str) -> Option<Theme> {
    config::get(&config::entries(source), "theme").and_then(theme_from_str)
}

/// Map a mermaid `theme` config value to a [`Theme`].
pub(crate) fn theme_from_str(v: &str) -> Option<Theme> {
    match v {
        "default" => Some(Theme::Default),
        "base" => Some(Theme::Base),
        "forest" => Some(Theme::Forest),
        "dark" => Some(Theme::Dark),
        "neutral" => Some(Theme::Neutral),
        _ => None,
    }
}

/// Read `look` from a `%%{init: {"look":"handDrawn"}}%%` directive line, if any.
/// This is a best-effort substring scan rather than a JSON parse.
fn init_look(source: &str) -> Option<Look> {
    for l in source.lines() {
        let t = l.trim();
        if t.starts_with("%%{") && t.contains("look") {
            if t.contains("handDrawn") {
                return Some(Look::HandDrawn);
            }
            if t.contains("classic") || t.contains("neo") {
                return Some(Look::Classic);
            }
        }
    }
    None
}

/// Map a mermaid `look` config value to a [`Look`] (`neo` is treated as the
/// clean/classic rendering, since we don't have a distinct neo look yet).
fn look_from_str(v: &str) -> Option<Look> {
    match v {
        "handDrawn" => Some(Look::HandDrawn),
        "classic" | "neo" => Some(Look::Classic),
        _ => None,
    }
}

/// Extract the `title:` from a leading YAML frontmatter block, if present.
fn frontmatter_title(source: &str) -> Option<String> {
    let mut lines = source.lines().skip_while(|l| l.trim().is_empty());
    if lines.next()?.trim() != "---" {
        return None;
    }
    for l in lines {
        if l.trim() == "---" {
            break;
        }
        if let Some(t) = l.trim().strip_prefix("title:") {
            return Some(t.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// Strip a leading YAML frontmatter block (`---` … `---`), which mermaid uses
/// for diagram `title`/`config`. The fences may carry surrounding whitespace.
/// Returns the source unchanged if no opening fence is present.
fn strip_frontmatter(source: &str) -> &str {
    let mut lines = source.lines();
    // Opening fence: the first non-blank line must be exactly `---`.
    let mut consumed = 0;
    loop {
        match lines.next() {
            Some(l) if l.trim().is_empty() => consumed += l.len() + 1,
            Some(l) if l.trim() == "---" => {
                consumed += l.len() + 1;
                break;
            }
            _ => return source,
        }
    }
    // Closing fence: the next line that is exactly `---`.
    for l in lines {
        consumed += l.len() + 1;
        if l.trim() == "---" {
            return source.get(consumed..).unwrap_or("");
        }
    }
    source
}

/// The first whitespace-delimited keyword of the first non-blank, non-comment
/// line — used to identify the diagram type.
fn first_keyword(source: &str) -> Option<&str> {
    source
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("%%"))
        .and_then(|l| l.split_whitespace().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_frontmatter_then_parses() {
        let src = "---\ntitle: My Chart\nconfig:\n  flowchart:\n    curve: linear\n---\nflowchart TD\n A --> B";
        let diagram = parse(src).unwrap();
        let Diagram::Flowchart(f) = diagram else {
            unreachable!()
        };
        assert_eq!(f.nodes.len(), 2);
    }

    #[test]
    fn parses_handdrawn_look() {
        let src = "---\nconfig:\n  look: handDrawn\n---\nflowchart TD\n A --> B";
        let Diagram::Flowchart(f) = parse(src).unwrap() else {
            unreachable!()
        };
        assert_eq!(f.look, Look::HandDrawn);
    }

    #[test]
    fn defaults_to_classic_look() {
        let Diagram::Flowchart(f) = parse("flowchart TD\n A --> B").unwrap() else {
            unreachable!()
        };
        assert_eq!(f.look, Look::Classic);
    }

    #[test]
    fn parses_theme_forest() {
        let src = "---\nconfig:\n  theme: forest\n---\nflowchart TD\n A --> B";
        let Diagram::Flowchart(f) = parse(src).unwrap() else {
            unreachable!()
        };
        assert_eq!(f.theme, Theme::Forest);
    }

    #[test]
    fn parses_theme_base_with_other_config() {
        let src = "---\ntitle: T\nconfig:\n  theme: base\n  flowchart:\n    curve: cardinal\n---\nflowchart LR\n A --> B";
        let Diagram::Flowchart(f) = parse(src).unwrap() else {
            unreachable!()
        };
        assert_eq!(f.theme, Theme::Base);
    }

    #[test]
    fn defaults_to_default_theme() {
        let Diagram::Flowchart(f) = parse("flowchart TD\n A --> B").unwrap() else {
            unreachable!()
        };
        assert_eq!(f.theme, Theme::Default);
    }

    fn layout_of(src: &str) -> LayoutEngine {
        let Diagram::Flowchart(f) = parse(src).unwrap() else {
            unreachable!()
        };
        f.layout
    }

    #[test]
    fn parses_layout_engine() {
        assert_eq!(layout_of("flowchart TD\n A --> B"), LayoutEngine::Dagre);
        assert_eq!(
            layout_of("---\nconfig:\n  layout: elk\n---\nflowchart TD\n A --> B"),
            LayoutEngine::Elk
        );
        assert_eq!(layout_of("flowchart-elk TD\n A --> B"), LayoutEngine::Elk);
        assert_eq!(
            layout_of("%%{init: {\"layout\": \"elk\"}}%%\nflowchart TD\n A --> B"),
            LayoutEngine::Elk
        );
        assert_eq!(
            layout_of("---\nconfig:\n  layout: dagre\n---\nflowchart-elk TD\n A --> B"),
            LayoutEngine::Dagre
        );
    }

    #[test]
    fn parses_elk_options() {
        let elk = |options: &str| {
            let src = format!(
                "---\nconfig:\n  layout: elk\n  elk:\n{options}---\nflowchart TD\n A --> B"
            );
            match parse(&src).unwrap() {
                Diagram::Flowchart(f) => f.elk,
                _ => unreachable!(),
            }
        };
        let opts = elk("    mergeEdges: true\n");
        assert!(opts.merge_edges);
        assert_eq!(opts.model_order, ElkModelOrder::NodesAndEdges);

        let opts = elk("    considerModelOrder: PREFER_NODES\n    forceNodeModelOrder: true\n");
        assert_eq!(opts.model_order, ElkModelOrder::PreferNodes);
        assert!(opts.force_node_model_order);

        // mermaid's sanitizer removes this one.
        let opts = elk("    cycleBreakingStrategy: MODEL_ORDER\n");
        assert_eq!(opts.cycle_breaking, crate::ir::ElkCycleBreaking::Greedy);
    }

    #[test]
    fn no_frontmatter_is_unchanged() {
        assert_eq!(
            strip_frontmatter("flowchart TD\n A --> B").lines().next(),
            Some("flowchart TD")
        );
    }

    #[test]
    fn tag_attributes_take_single_quotes() {
        assert_eq!(
            single_quote_attributes("n \"<a b=\"é\" c='d' e=\"\">x</a>\" <- \"y=\"z\""),
            "n \"<a b='é' c='d' e=''>x</a>\" <- \"y=\"z\""
        );
    }
}
