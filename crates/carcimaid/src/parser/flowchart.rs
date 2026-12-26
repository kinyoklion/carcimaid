//! A pragmatic parser for mermaid `flowchart` / `graph` source.
//!
//! This is deliberately a hand-written subset that grows as the compliance
//! corpus exercises more syntax. It currently handles: the direction header,
//! node definitions with the common shape brackets, edge chains
//! (`A --> B --> C`), the edge operators and their labels and ids, `@{ … }`
//! metadata, `&` groups, subgraphs, and the styling and `click` statements.
//!
//! What it does not know is skipped rather than reported, so partially-supported
//! diagrams still produce output.

use std::collections::HashMap;

use super::class::quoted_args;
use crate::ir::{
    ArrowType, Asset, Curve, Direction, Edge, EdgeAnimation, EdgeStyle, Flowchart, IconForm, Node,
    NodeShape, Subgraph,
};
use crate::Result;

/// Parse a flowchart from full source (including its header line).
pub fn parse(source: &str) -> Result<Flowchart> {
    let mut chart = Flowchart::default();

    // Stack of enclosing subgraph indices (for nesting). The top is the current
    // subgraph that newly-defined nodes are assigned to.
    let mut stack: Vec<usize> = Vec::new();
    // The ids each open subgraph's statements mention, and the subgraphs that
    // have been closed (see `close_subgraph`).
    let mut mentions: Vec<Vec<String>> = Vec::new();
    let mut closed = Closed::default();
    let mut header_seen = false;
    // Tooltips by node id. mermaid looks these up when drawing, so (unlike the
    // link) a tooltip applies even if the node is defined after its `click`.
    let mut tooltips: HashMap<String, String> = HashMap::new();

    for stmt in split_statements(source) {
        let stmt = stmt.trim();
        if stmt.is_empty() {
            continue;
        }
        if !header_seen {
            // Header: `flowchart TD` / `graph LR` — take only the direction.
            header_seen = true;
            if let Some(dir) = stmt.split_whitespace().nth(1) {
                chart.direction = parse_direction(dir).unwrap_or_default();
            }
            continue;
        }
        // Accessibility metadata renders as <title>/<desc>, not as a node.
        if let Some(rest) = stmt.strip_prefix("accTitle") {
            chart.acc_title = Some(rest.trim().trim_start_matches(':').trim().to_string());
            continue;
        }
        if let Some(rest) = stmt.strip_prefix("accDescr") {
            let rest = rest.trim();
            let text = if let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}'))
            {
                inner.trim() // multi-line `accDescr { … }`
            } else {
                rest.trim_start_matches(':').trim()
            };
            chart.acc_descr = Some(text.to_string());
            continue;
        }
        if let Some(rest) = subgraph_header(stmt) {
            let (id, (title, markdown)) = parse_subgraph_header(rest);
            chart.subgraphs.push(Subgraph {
                id: id.unwrap_or_default(),
                title,
                markdown,
                parent: None,
                direction: None,
                classes: Vec::new(),
                styles: Vec::new(),
            });
            stack.push(chart.subgraphs.len() - 1);
            mentions.push(Vec::new());
        } else if stmt == "end" {
            close_subgraph(&mut chart, &mut stack, &mut mentions, &mut closed);
        } else if let Some(dir) = stmt
            .strip_prefix("direction")
            .filter(|r| r.starts_with(char::is_whitespace))
        {
            // `direction XX` inside a subgraph sets that subgraph's direction. A
            // top-level `direction` does NOT override the header (mermaid keeps
            // the header direction for the root), so it is ignored here.
            if let (Some(&top), Some(d)) = (stack.last(), parse_direction(dir.trim())) {
                chart.subgraphs[top].direction = Some(d);
            }
        } else if let Some(rest) = strip_kw(stmt, "classDef") {
            parse_class_def(rest, &mut chart);
        } else if let Some(rest) = strip_kw(stmt, "class") {
            parse_class_apply(rest, &mut chart);
        } else if let Some(rest) = strip_kw(stmt, "style") {
            parse_style(rest, &mut chart);
        } else if let Some(rest) = strip_kw(stmt, "linkStyle") {
            parse_link_style(rest, &mut chart);
        } else if let Some(rest) = strip_kw(stmt, "click") {
            parse_click(rest, &mut chart, &mut tooltips);
        } else if is_directive_stmt(stmt) {
            // A directive keyword with nothing after it is not a node/edge;
            // skip it so it doesn't become a phantom node.
        } else {
            parse_statement(stmt, &mut chart, mentions.last_mut());
        }
    }
    while !stack.is_empty() {
        close_subgraph(&mut chart, &mut stack, &mut mentions, &mut closed);
    }
    closed.assign_members(&mut chart);

    for node in &mut chart.nodes {
        node.click.tooltip = tooltips.remove(&node.id);
        if let Some(asset) = &node.asset {
            if asset.icon.is_some() || asset.img.is_some() {
                // It replaces the shape, and its box is a rectangle.
                node.shape = NodeShape::Rectangle;
            } else {
                node.asset = None;
            }
        }
    }
    resolve_subgraph_refs(&mut chart);
    Ok(chart)
}

/// The subgraphs closed so far, by index, and the one each member id is in.
#[derive(Default)]
struct Closed {
    order: Vec<usize>,
    owner: HashMap<String, usize>,
}

/// Close the innermost open subgraph. As in mermaid, this is when it gets its
/// place among the subgraphs, its number if it needs one as an id, and its
/// members: whatever its statements mention that no other closed one has.
fn close_subgraph(
    chart: &mut Flowchart,
    stack: &mut Vec<usize>,
    mentions: &mut Vec<Vec<String>>,
    closed: &mut Closed,
) {
    let (Some(s), Some(members)) = (stack.pop(), mentions.pop()) else {
        return;
    };
    let sg = &mut chart.subgraphs[s];
    if sg.id.is_empty() {
        sg.id = format!("subGraph{}", closed.order.len());
    }
    for id in members {
        closed.owner.entry(id).or_insert(s);
    }
    if let Some(outer) = mentions.last_mut() {
        outer.push(sg.id.clone());
    }
    closed.order.push(s);
}

impl Closed {
    /// Put every node and subgraph in its subgraph, and the subgraphs in the
    /// order they were closed. A subgraph's id among another's members nests it
    /// there, wherever its own block is. Blocks with the same id are one
    /// subgraph, titled by the first to close.
    fn assign_members(self, chart: &mut Flowchart) {
        let mut blocks: Vec<Option<Subgraph>> = std::mem::take(&mut chart.subgraphs)
            .into_iter()
            .map(Some)
            .collect();
        // Which subgraph each block became.
        let mut at = vec![0; blocks.len()];
        let mut by_id: HashMap<String, usize> = HashMap::new();
        for &old in &self.order {
            let Some(block) = blocks[old].take() else {
                continue;
            };
            let next = chart.subgraphs.len();
            at[old] = *by_id.entry(block.id.clone()).or_insert(next);
            if at[old] == next {
                chart.subgraphs.push(block);
            } else {
                let first = &mut chart.subgraphs[at[old]];
                first.classes.extend(block.classes);
                first.styles.extend(block.styles);
            }
        }
        let owner = |id: &str| self.owner.get(id).map(|&s| at[s]);
        for n in &mut chart.nodes {
            n.subgraph = owner(&n.id);
        }
        for sg in &mut chart.subgraphs {
            sg.parent = None;
        }
        for s in 0..chart.subgraphs.len() {
            // Subgraphs cannot contain each other (mermaid reports an error).
            let parent = owner(&chart.subgraphs[s].id);
            let mut outer = parent;
            while let Some(o) = outer.filter(|&o| o != s) {
                outer = chart.subgraphs[o].parent;
            }
            if outer.is_none() {
                chart.subgraphs[s].parent = parent;
            }
        }
    }
}

/// Mark any node whose id matches a subgraph id as a subgraph reference. This
/// happens when a subgraph name is used as an edge endpoint (`X --> Y`): the
/// edge is parsed before the `subgraph X`/`subgraph Y` blocks, so `ensure_node`
/// creates a phantom node for it. mermaid renders no node in that case — the
/// edge attaches to the cluster — so we flag the node and let layout/render
/// treat the endpoint as the subgraph. (A subgraph id shadows a node id.)
fn resolve_subgraph_refs(chart: &mut Flowchart) {
    let sg_by_id: HashMap<String, usize> = chart
        .subgraphs
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.clone(), i))
        .collect();
    for node in &mut chart.nodes {
        if let Some(&s) = sg_by_id.get(&node.id) {
            node.subgraph_ref = Some(s);
        }
    }
}

/// Split source into statements. A statement ends at `;` or a newline, but only
/// at bracket depth 0 and outside quotes — so multi-line quoted labels (and
/// `accDescr { … }` blocks) stay intact. `%%` starts a line comment.
fn split_statements(source: &str) -> Vec<String> {
    let mut stmts = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut in_quote = false;
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quote {
            cur.push(c);
            if c == '"' {
                in_quote = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_quote = true;
                cur.push(c);
            }
            '%' if depth == 0 && chars.peek() == Some(&'%') => {
                // Comment to end of line.
                while chars.peek().is_some_and(|&n| n != '\n') {
                    chars.next();
                }
            }
            '[' | '(' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ']' | ')' | '}' => {
                depth -= 1;
                cur.push(c);
            }
            ';' | '\n' if depth <= 0 => stmts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    stmts.push(cur);
    stmts
}

/// If `stmt` opens a subgraph, return the text after the `subgraph` keyword.
fn subgraph_header(stmt: &str) -> Option<&str> {
    let rest = stmt.strip_prefix("subgraph")?;
    // Must be followed by whitespace or end (avoid matching an id like `subgraphX`).
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        Some(rest.trim())
    } else {
        None
    }
}

/// A statement that is a styling/interaction directive rather than a node or
/// edge (matched on its first whitespace-delimited keyword).
fn is_directive_stmt(stmt: &str) -> bool {
    matches!(
        stmt.split_whitespace().next(),
        Some("direction" | "classDef" | "class" | "style" | "linkStyle" | "click")
    )
}

/// If `stmt` begins with keyword `kw` followed by whitespace, return the rest.
fn strip_kw<'a>(stmt: &'a str, kw: &str) -> Option<&'a str> {
    stmt.strip_prefix(kw)
        .filter(|r| r.starts_with(char::is_whitespace))
        .map(str::trim)
}

/// Split a comma-separated CSS declaration list into trimmed `k:v` strings,
/// dropping empties and stray `!important` markers (added back at render time).
fn split_css(props: &str) -> Vec<String> {
    props
        .split(',')
        .map(|p| {
            p.replace("!important", "")
                .trim()
                .trim_end_matches(';')
                .trim()
                .to_string()
        })
        .filter(|p| !p.is_empty())
        .collect()
}

/// `classDef <names> <props>` — one or more comma-separated class names sharing
/// a CSS declaration list. Here `\,` is a comma within a value; mermaid knows no
/// such escape in `style` and `linkStyle`.
fn parse_class_def(rest: &str, chart: &mut Flowchart) {
    let Some((names, props)) = rest.split_once(char::is_whitespace) else {
        return;
    };
    let decls: Vec<String> = split_css(&props.replace("\\,", "\0"))
        .iter()
        .map(|d| d.replace('\0', ","))
        .collect();
    for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        chart
            .class_defs
            .entry(name.to_string())
            .or_default()
            .extend(decls.iter().cloned());
    }
}

/// `class <ids> <className>` — apply a class to one or more nodes/subgraphs.
fn parse_class_apply(rest: &str, chart: &mut Flowchart) {
    let Some((ids, name)) = rest.rsplit_once(char::is_whitespace) else {
        return;
    };
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    for id in ids.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        add_class(chart, id, name);
    }
}

/// `style <id> <props>` — direct inline styles on a node or subgraph.
fn parse_style(rest: &str, chart: &mut Flowchart) {
    let Some((id, props)) = rest.split_once(char::is_whitespace) else {
        return;
    };
    let decls = split_css(props);
    if let Some(idx) = chart.node_index(id.trim()) {
        // mermaid repeats a hand-drawn node's declarations as written, so keep
        // the space after each comma.
        let written = props.trim_start().split(',').map(|p| {
            let p = p.replace("!important", "");
            p.trim_end().trim_end_matches(';').trim_end().to_string()
        });
        chart.nodes[idx]
            .styles
            .extend(written.filter(|p| !p.trim().is_empty()));
    } else if let Some(sg) = chart.subgraphs.iter_mut().find(|s| s.id == id.trim()) {
        sg.styles.extend(decls);
    }
}

/// `linkStyle <default|indices> <props>` — style specific edges (by 0-based
/// index) or all edges (`default`). `interpolate ...` clauses are ignored.
fn parse_link_style(rest: &str, chart: &mut Flowchart) {
    let Some((spec, props)) = rest.split_once(char::is_whitespace) else {
        return;
    };
    // Drop a trailing `interpolate <fn>` clause if present before the props.
    let props = props.strip_prefix("interpolate").map_or(props, |r| {
        r.trim_start()
            .split_once(char::is_whitespace)
            .map_or("", |(_, p)| p)
    });
    // Keep the spaces around each declaration: mermaid names an edge's coloured
    // markers after its stroke as written.
    let decls: Vec<String> = props
        .trim_start()
        .split(',')
        .map(|p| p.replace("!important", ""))
        .filter(|p| !p.trim().is_empty())
        .collect();
    if decls.is_empty() {
        return;
    }
    if spec.trim() == "default" {
        // Applies to every edge; kept separate so a per-index linkStyle appends
        // to it rather than replacing it (mermaid concatenates default + index).
        chart.link_style_default = decls;
    } else {
        for idx in spec
            .split(',')
            .filter_map(|i| i.trim().parse::<usize>().ok())
        {
            if let Some(e) = chart.edges.get_mut(idx) {
                e.link_style = decls.clone();
            }
        }
    }
}

/// `click <ids> …` — attach a link or a callback to one or more nodes:
///
/// - `[href] "url" ["tooltip"] [_blank|_self|_parent|_top]`
/// - `callback ["tooltip"]`
/// - `call callback(args) ["tooltip"]`
///
/// Either form adds the `clickable` class. A static SVG has nothing to call, so
/// a callback leaves only the class and the tooltip. URLs are kept as written,
/// as mermaid does with `securityLevel: loose`.
fn parse_click(rest: &str, chart: &mut Flowchart, tooltips: &mut HashMap<String, String>) {
    let Some((ids, action)) = rest.split_once(char::is_whitespace) else {
        return;
    };
    let action = action.trim();
    let url_args = strip_kw(action, "href").or_else(|| action.starts_with('"').then_some(action));
    let decode = |s: &String| crate::text::decode_entities(s);
    let (link, tooltip) = if let Some(args) = url_args {
        let strs = quoted_args(args);
        let link = strs.first().map(|u| decode(u).trim().to_string());
        // The target is the bare word after the last string.
        let target = args
            .rsplit('"')
            .next()
            .map(str::trim)
            .filter(|t| matches!(*t, "_blank" | "_self" | "_parent" | "_top"))
            .map(str::to_string);
        let link = link.filter(|u| !u.is_empty());
        (Some((link, target)), strs.get(1).map(decode))
    } else {
        // Skip a call's arguments, whose strings are not the tooltip.
        let after = match strip_kw(action, "call") {
            Some(call) => call.split_once(')').map_or("", |(_, after)| after),
            None => action,
        };
        (None, quoted_args(after).first().map(decode))
    };
    for id in ids.split(',') {
        if let Some(idx) = chart.node_index(id) {
            if let Some((link, target)) = &link {
                chart.nodes[idx].click.link = link.clone();
                chart.nodes[idx].click.target = target.clone();
            }
        }
        add_class(chart, id, "clickable");
        if let Some(tip) = &tooltip {
            tooltips.insert(id.to_string(), tip.clone());
        }
    }
}

/// Add a class name to a node (or subgraph) and an edge by id.
fn add_class(chart: &mut Flowchart, id: &str, name: &str) {
    if let Some(edge) = edge_with_id(chart, id) {
        if !edge.classes.iter().any(|c| c == name) {
            edge.classes.push(name.to_string());
        }
    }
    if let Some(idx) = chart.node_index(id) {
        if !chart.nodes[idx].classes.iter().any(|c| c == name) {
            chart.nodes[idx].classes.push(name.to_string());
        }
    } else if let Some(sg) = chart.subgraphs.iter_mut().find(|s| s.id == id) {
        if !sg.classes.iter().any(|c| c == name) {
            sg.classes.push(name.to_string());
        }
    }
}

/// Parse a subgraph header body into (id, title). Forms: `` (anonymous),
/// `Title`, `id[Title]`, `"Title"`. Anonymous subgraphs have no id (yet).
fn parse_subgraph_header(body: &str) -> (Option<String>, LabelText) {
    let body = body.trim();
    if body.is_empty() {
        return (None, Default::default());
    }
    if let Some(open) = body.find('[').filter(|_| !body.starts_with('"')) {
        if let Some(inner) = body[open..]
            .strip_prefix('[')
            .and_then(|r| r.strip_suffix(']'))
        {
            let id = body[..open].trim().to_string();
            return (Some(id), label_text(inner));
        }
    }
    let (t, markdown) = label_text(body);
    // No `id[Title]` split, so the parser hands `addSubGraph` the same token for
    // both. mermaid then treats a title containing whitespace as "no id given"
    // and synthesises one — a multi-word title is never usable as a node id.
    if t.contains(char::is_whitespace) {
        return (None, (t, markdown));
    }
    (Some(t.clone()), (t, markdown))
}

fn parse_direction(token: &str) -> Option<Direction> {
    match token {
        "TD" | "TB" => Some(Direction::TopBottom),
        "BT" => Some(Direction::BottomTop),
        "LR" => Some(Direction::LeftRight),
        "RL" => Some(Direction::RightLeft),
        _ => None,
    }
}

/// Parse a single statement: either a bare node definition or an edge chain.
///
/// Each endpoint may be an `&`-separated group (`A & B --> C & D`), which
/// expands to the cross-product of edges between adjacent groups.
///
/// The ids of the nodes are added to `mentions`, if in a subgraph.
fn parse_statement(stmt: &str, chart: &mut Flowchart, mentions: Option<&mut Vec<String>>) {
    let (endpoints, ops) = split_chain(stmt);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for ep in &endpoints {
        let mut group = Vec::new();
        for token in split_group(ep) {
            let ep = parse_endpoint(&token);
            // On its own, `id@{ … }` can be about an edge.
            match edge_with_id(chart, &ep.id).filter(|_| ops.is_empty()) {
                Some(edge) => set_edge_metadata(edge, &ep.metadata),
                None => group.push(ensure_node(chart, ep)),
            }
        }
        groups.push(group);
    }

    if let Some(mentions) = mentions {
        mentions.extend(groups.iter().flatten().map(|&n| chart.nodes[n].id.clone()));
    }

    if ops.is_empty() {
        // Bare node definition(s), e.g. `A[Start]` or `A & B`.
        return;
    }

    for (i, op) in ops.iter().enumerate() {
        for (j, &from) in groups[i].iter().enumerate() {
            for (k, &to) in groups[i + 1].iter().enumerate() {
                // Of the edges between two groups, the id is for the one from
                // the last node of the first to the first of the second. The
                // first edge to use an id keeps it.
                let own_id = op
                    .id
                    .as_ref()
                    .filter(|_| j + 1 == groups[i].len() && k == 0)
                    .filter(|id| edge_with_id(chart, id).is_none());
                let id = own_id
                    .cloned()
                    .unwrap_or_else(|| chart.default_edge_id(from, to, &chart.edges));
                chart.edges.push(Edge {
                    from,
                    to,
                    label: op.label.clone(),
                    markdown: op.markdown,
                    style: op.style,
                    arrow_start: op.start,
                    arrow_end: op.end,
                    link_style: Vec::new(),
                    min_len: op.length,
                    id: Some(id),
                    ..Default::default()
                });
            }
        }
    }
}

fn edge_with_id<'a>(chart: &'a mut Flowchart, id: &str) -> Option<&'a mut Edge> {
    chart.edges.iter_mut().find(|e| e.id.as_deref() == Some(id))
}

/// Apply the `@{ … }` metadata of an edge.
fn set_edge_metadata(edge: &mut Edge, metadata: &[(String, String)]) {
    for (key, value) in metadata {
        match (key.as_str(), value.as_str()) {
            ("animate", "true") => edge.animation = edge.animation.or(Some(EdgeAnimation::Fast)),
            ("animation", "fast") => edge.animation = Some(EdgeAnimation::Fast),
            ("animation", "slow") => edge.animation = Some(EdgeAnimation::Slow),
            ("curve", name) => edge.curve = map_curve(name),
            _ => {}
        }
    }
}

/// The curve called `name`; mermaid draws any other name as `basis`.
fn map_curve(name: &str) -> Curve {
    match name {
        "bumpX" => Curve::BumpX,
        "bumpY" => Curve::BumpY,
        "cardinal" => Curve::Cardinal,
        "catmullRom" => Curve::CatmullRom,
        "linear" => Curve::Linear,
        "monotoneX" => Curve::MonotoneX,
        "monotoneY" => Curve::MonotoneY,
        "natural" => Curve::Natural,
        "rounded" => Curve::Rounded,
        "step" => Curve::Step,
        "stepAfter" => Curve::StepAfter,
        "stepBefore" => Curve::StepBefore,
        _ => Curve::Basis,
    }
}

/// Split an endpoint into `&`-separated node tokens, respecting bracket/quote
/// nesting so an `&` inside a label is not treated as a separator.
fn split_group(endpoint: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut in_quote = false;
    for c in endpoint.chars() {
        match c {
            '"' => {
                in_quote = !in_quote;
                cur.push(c);
            }
            '[' | '(' | '{' if !in_quote => {
                depth += 1;
                cur.push(c);
            }
            ']' | ')' | '}' if !in_quote => {
                depth -= 1;
                cur.push(c);
            }
            '&' if depth == 0 && !in_quote => {
                if !cur.trim().is_empty() {
                    parts.push(cur.trim().to_string());
                }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts
}

/// A parsed edge operator with its optional label.
struct EdgeOp {
    style: EdgeStyle,
    start: ArrowType,
    end: ArrowType,
    label: Option<String>,
    /// Whether the label is a markdown string.
    markdown: bool,
    /// Rank span (dagre `minlen`) from the dash/dot count; see [`Edge::min_len`].
    length: usize,
    /// The edge's own id (`A id@--> B`).
    id: Option<String>,
}

/// Split a statement into endpoint strings and the operators between them,
/// respecting bracket/quote nesting so operator glyphs inside labels are
/// ignored. Returns (endpoint_strings, operators) where
/// `endpoint_strings.len() == operators.len() + 1` for a well-formed chain.
fn split_chain(stmt: &str) -> (Vec<String>, Vec<EdgeOp>) {
    let mut endpoints = Vec::new();
    let mut ops = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut in_quote = false;
    // An `id@` seen before the operator to come.
    let mut id = None;

    // `i` is always a byte offset on a char boundary: we only ever advance by
    // a whole char's UTF-8 length or by an (ASCII) operator's byte length.
    let mut i = 0;
    while i < stmt.len() {
        let c = stmt[i..].chars().next().unwrap();
        let clen = c.len_utf8();
        if in_quote {
            cur.push(c);
            if c == '"' {
                in_quote = false;
            }
            i += clen;
            continue;
        }
        match c {
            '"' => {
                in_quote = true;
                cur.push(c);
                i += clen;
            }
            '[' | '(' | '{' => {
                depth += 1;
                cur.push(c);
                i += clen;
            }
            ']' | ')' | '}' => {
                depth -= 1;
                cur.push(c);
                i += clen;
            }
            '@' if depth == 0 && edge_id_start(&cur, &stmt[i + 1..]).is_some() => {
                let start = edge_id_start(&cur, &stmt[i + 1..]).unwrap_or_default();
                id = Some(cur.split_off(start));
                i = stmt.len() - stmt[i + 1..].trim_start().len();
            }
            _ if depth == 0 => {
                // `o`/`x` start arrows are only valid at a token boundary, else
                // they'd match the trailing letter of an id like `foo-->` / `box-->`.
                let boundary = cur.chars().last().is_none_or(char::is_whitespace);
                if let Some((len, style, start, end, mid, length)) =
                    detect_link(&stmt[i..], boundary)
                {
                    endpoints.push(cur.trim().to_string());
                    cur = String::new();
                    i += len;
                    // Label: the `-- text -->` middle text, else a `|label|`
                    // immediately after the operator.
                    let label = if mid.is_some() {
                        mid
                    } else {
                        let rest = stmt[i..].trim_start();
                        if let Some(after_bar) = rest.strip_prefix('|') {
                            let consumed = stmt.len() - rest.len();
                            if let Some(bar) = find_unquoted(after_bar, "|") {
                                i = consumed + 1 + bar + 1;
                                Some(after_bar[..bar].trim().to_string())
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    };
                    let (label, markdown) = label.map(|l| label_text(&l)).unwrap_or_default();
                    ops.push(EdgeOp {
                        style,
                        start,
                        end,
                        label: (!label.is_empty()).then_some(label),
                        markdown,
                        length,
                        id: id.take(),
                    });
                } else {
                    // The odd/flag shape `id>text]` opens with `>` and closes
                    // with `]`; count it as a bracket so the trailing `]` keeps
                    // `depth` balanced and doesn't hide a following link operator.
                    if c == '>' {
                        depth += 1;
                    }
                    cur.push(c);
                    i += clen;
                }
            }
            _ => {
                cur.push(c);
                i += clen;
            }
        }
    }
    endpoints.push(cur.trim().to_string());
    (endpoints, ops)
}

/// Where in `before` the id of an edge starts, if `before` and `after` are what
/// surrounds the `@` of `A id@--> B`: a word of its own, right before a link.
fn edge_id_start(before: &str, after: &str) -> Option<usize> {
    let (space, c) = before
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .filter(|(space, _)| !before[..*space].trim().is_empty())?;
    let start = space + c.len_utf8();
    let is_id = start < before.len() && detect_link(after.trim_start(), true).is_some();
    is_id.then_some(start)
}

/// Detect an edge link at the start of `s`, returning its byte length, style,
/// start/end arrow types, any `-- text --` middle label, and the edge's rank
/// span (`minlen`). Handles solid (`--`), thick (`==`), and dotted (`-.-`)
/// links, optional start arrows (`<`/`x`/`o`), optional end arrows
/// (`>`/`x`/`o`), and inline middle text. The rank span follows mermaid's
/// `destructEndLink`: dotted links span their dot count, solid/thick links span
/// `dashes - 1` (so `-->` is 1, `--->` 2, `---->` 3, …), clamped to at least 1.
fn detect_link(
    s: &str,
    boundary: bool,
) -> Option<(
    usize,
    EdgeStyle,
    ArrowType,
    ArrowType,
    Option<String>,
    usize,
)> {
    let b = s.as_bytes();
    let mut i = 0;

    // Invisible link, which has no arrows and spans ranks like `---` does.
    let tildes = b.iter().take_while(|&&c| c == b'~').count();
    if tildes >= 3 {
        let none = ArrowType::None;
        return Some((tildes, EdgeStyle::Invisible, none, none, None, tildes - 2));
    }

    // Optional start arrow. `x`/`o` are only arrows at a token boundary (else
    // they'd match the last letter of an id like `foo-->`); `<` always is.
    let start = match b.first().copied() {
        Some(b'<') => {
            i = 1;
            ArrowType::Point
        }
        Some(b'x') if boundary && matches!(b.get(1), Some(b'-') | Some(b'=')) => {
            i = 1;
            ArrowType::Cross
        }
        Some(b'o') if boundary && matches!(b.get(1), Some(b'-') | Some(b'=')) => {
            i = 1;
            ArrowType::Circle
        }
        _ => ArrowType::None,
    };
    let end_arrow = |p: usize| -> Option<(ArrowType, usize)> {
        match b.get(p).copied() {
            Some(b'>') => Some((ArrowType::Point, p + 1)),
            Some(b'x') => Some((ArrowType::Cross, p + 1)),
            Some(b'o') => Some((ArrowType::Circle, p + 1)),
            _ => None,
        }
    };

    // Dotted link. mermaid's shaft is `-?\.+-` (leading dash optional, dots
    // repeatable), so `-.->`, `.->`, `<.->`, and longer `-..->` all parse. The
    // rank span is the dot count.
    let dotted =
        b.get(i) == Some(&b'.') || (b.get(i) == Some(&b'-') && b.get(i + 1) == Some(&b'.'));
    if dotted {
        if b.get(i) == Some(&b'-') {
            i += 1; // optional leading dash
        }
        let dots_start = i;
        while b.get(i) == Some(&b'.') {
            i += 1;
        }
        let dots = i - dots_start; // >= 1
                                   // Immediate closing dash + optional arrow: `-.->`, `.-`, `<.->`, …
        if b.get(i) == Some(&b'-') {
            i += 1; // closing dash
            let (end, j) = end_arrow(i).unwrap_or((ArrowType::None, i));
            return Some((j, EdgeStyle::Dotted, start, end, None, dots));
        }
        // Middle text: `-. text .-> ` / `. text .->` — text up to the closing
        // dot run, then a dash and optional arrow.
        if let Some(rel) = find_unquoted(&s[i..], ".-") {
            let text = s[i..i + rel].trim().to_string();
            let cd_start = i + rel;
            let mut j = cd_start;
            while b.get(j) == Some(&b'.') {
                j += 1;
            }
            let cdots = j - cd_start; // >= 1
            j += 1; // closing dash of ".-"
            let (end, j2) = end_arrow(j).unwrap_or((ArrowType::None, j));
            return Some((
                j2,
                EdgeStyle::Dotted,
                start,
                end,
                (!text.is_empty()).then_some(text),
                cdots,
            ));
        }
        return None;
    }

    // Solid (`-`) or thick (`=`).
    let line = match b.get(i).copied() {
        Some(b'=') => b'=',
        Some(b'-') => b'-',
        _ => return None,
    };
    let style = if line == b'=' {
        EdgeStyle::Thick
    } else {
        EdgeStyle::Solid
    };
    let open_start = i;
    while b.get(i) == Some(&line) {
        i += 1;
    }
    if i - open_start < 2 && start == ArrowType::None {
        return None; // a lone `-`/`=` is not a link
    }
    // Rank span from the shaft's dash/equals count (mermaid: `dashes - 1`),
    // clamped to at least 1 so a normal `-->` keeps dagre's default `minlen`.
    let span = |dashes: usize| dashes.saturating_sub(1).max(1);
    // Immediate end arrow: `-->`, `==>`, `--x`, `<-->`, …
    if let Some((end, j)) = end_arrow(i) {
        return Some((j, style, start, end, None, span(i - open_start)));
    }
    // Middle text: text up to the next line run, then that run + optional arrow.
    // Per mermaid, the edge length comes from this *closing* run (`--->`), not
    // the opening `--` of a `-- text -->` link.
    let close = if line == b'=' { "==" } else { "--" };
    if let Some(rel) = find_unquoted(&s[i..], close) {
        let text = s[i..i + rel].trim().to_string();
        if !text.is_empty() {
            let close_start = i + rel;
            let mut j = close_start;
            while b.get(j) == Some(&line) {
                j += 1;
            }
            let (end, j2) = end_arrow(j).unwrap_or((ArrowType::None, j));
            return Some((j2, style, start, end, Some(text), span(j - close_start)));
        }
    }
    // Bare open link (`---`, `====`, …). With no arrowhead, mermaid's
    // `destructEndLink` still strips one trailing char, so the shaft is one
    // shorter than the dash run: `---` spans 1 rank, `----` 2, etc.
    Some((
        i,
        style,
        start,
        ArrowType::None,
        None,
        (i - open_start).saturating_sub(2).max(1),
    ))
}

/// Ensure the node `endpoint` names exists in the chart, returning its index.
/// If the endpoint carries a shape/label, it updates the existing node.
fn ensure_node(chart: &mut Flowchart, endpoint: Endpoint) -> usize {
    let Endpoint {
        id,
        shape,
        label,
        class,
        metadata,
    } = endpoint;
    let idx = chart.node_index(&id).unwrap_or_else(|| {
        chart.nodes.push(Node {
            label: id.clone(),
            id,
            ..Default::default()
        });
        chart.nodes.len() - 1
    });
    let node = &mut chart.nodes[idx];
    if let Some((label, markdown)) = label {
        node.label = label;
        node.markdown = markdown;
    }
    // A later `id@{ shape: … }` (or a re-declaration with a bracket form)
    // retargets the shape without touching the label.
    if let Some(shape) = shape {
        node.shape = shape;
    }
    set_node_metadata(node, metadata);
    // Inline `id:::className` class assignment.
    if let Some(class) = class {
        if !node.classes.contains(&class) {
            node.classes.push(class);
        }
    }
    idx
}

/// Apply the `@{ … }` metadata of a node.
fn set_node_metadata(node: &mut Node, metadata: Vec<(String, String)>) {
    let mut asset = node.asset.take().unwrap_or_default();
    let mut labelled = false;
    let mut pictured = false;
    for (key, text) in metadata {
        // mermaid skips empty values.
        if text.is_empty() {
            continue;
        }
        let number = || {
            text.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.0)
        };
        match key.as_str() {
            "shape" => node.shape = map_shape(&text),
            "label" | "title" => {
                labelled = !text.trim().is_empty();
                // Labels given this way are always markdown.
                (node.label, node.markdown) = (text, true);
            }
            "icon" => (asset.icon, pictured) = (Some(text), true),
            "img" => (asset.img, pictured) = (Some(text), true),
            "form" => {
                asset.form = match text.as_str() {
                    "square" => IconForm::Square,
                    "rounded" => IconForm::Rounded,
                    "circle" => IconForm::Circle,
                    _ => IconForm::Plain,
                }
            }
            "pos" => asset.label_on_top = text == "t",
            "w" => asset.width = number(),
            "h" => asset.height = number(),
            "constraint" => asset.constrained = text == "on",
            _ => {}
        }
    }
    // A picture stands for itself: its node's id is not shown as a label.
    if pictured && !labelled && node.label == node.id {
        node.label.clear();
    }
    if *asset != Asset::default() {
        node.asset = Some(asset);
    }
}

/// Split a trailing `:::className` (inline class assignment) at bracket depth 0,
/// returning the node id/shape spec and the class name (if any).
fn split_class(endpoint: &str) -> (&str, Option<String>) {
    let mut depth = 0i32;
    let mut i = 0;
    while i < endpoint.len() {
        let c = endpoint[i..].chars().next().unwrap();
        match c {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth -= 1,
            ':' if depth == 0 && endpoint[i..].starts_with(":::") => {
                let class = endpoint[i + 3..].trim();
                return (
                    endpoint[..i].trim(),
                    (!class.is_empty()).then(|| class.to_string()),
                );
            }
            _ => {}
        }
        i += c.len_utf8();
    }
    (endpoint, None)
}

/// Map a mermaid v11 shape name/alias to a [`NodeShape`]. Unknown shapes fall
/// back to a rectangle. (Shapes we don't model exactly reuse the closest one.)
fn map_shape(name: &str) -> NodeShape {
    match name {
        "circle" | "circ" => NodeShape::Circle,
        "rounded" | "event" => NodeShape::RoundedRectangle,
        "stadium" | "pill" | "terminal" => NodeShape::Stadium,
        "diam" | "diamond" | "decision" | "question" => NodeShape::Rhombus,
        "hex" | "hexagon" | "prepare" => NodeShape::Hexagon,
        "subproc" | "subprocess" | "subroutine" | "framed-rectangle" | "fr-rect" => {
            NodeShape::Subroutine
        }
        "cyl" | "cylinder" | "database" | "db" => NodeShape::Cylinder,
        // The data-store symbol renders as an open-ended (dashed-side) rect, not
        // a 3D cylinder — mermaid emits `<rect stroke-dasharray="w h">`.
        "datastore" | "das" => NodeShape::DataStore,
        "sm-circ" | "small-circle" => NodeShape::SmallCircle,
        "dbl-circ" | "double-circle" => NodeShape::DoubleCircle,
        "div-rect" | "div-proc" | "divided-rectangle" | "divided-process" => NodeShape::DividedRect,
        "lin-rect" | "lined-rectangle" | "lined-process" | "lin-proc" | "shaded-process" => {
            NodeShape::LinedProcess
        }
        "win-pane" | "window-pane" | "internal-storage" => NodeShape::WindowPane,
        "st-rect" | "procs" | "processes" | "stacked-rectangle" => NodeShape::StackedRect,
        "notch-rect" | "card" | "notched-rectangle" => NodeShape::NotchedRect,
        "notch-pent" | "loop-limit" | "notched-pentagon" => NodeShape::NotchedPentagon,
        "tri" | "extract" | "triangle" => NodeShape::Triangle,
        "flip-tri" | "manual-file" | "flipped-triangle" => NodeShape::FlippedTriangle,
        "sl-rect" | "manual-input" | "sloped-rectangle" => NodeShape::SlopedRect,
        "curv-trap" | "curved-trapezoid" | "display" => NodeShape::CurvedTrapezoid,
        "f-circ" | "junction" | "filled-circle" => NodeShape::FilledCircle,
        "fr-circ" | "stop" | "framed-circle" => NodeShape::FramedCircle,
        "cross-circ" | "summary" | "crossed-circle" => NodeShape::CrossedCircle,
        "odd" | "paper-tape" => NodeShape::Odd,
        "delay" | "half-rounded-rectangle" => NodeShape::Delay,
        "doc" | "document" => NodeShape::Document,
        "docs" | "documents" | "st-doc" | "stacked-document" => NodeShape::Documents,
        "lin-doc" | "lined-document" => NodeShape::LinedDocument,
        "tag-doc" | "tagged-document" => NodeShape::TaggedDocument,
        "tag-rect" | "tagged-rectangle" | "tag-proc" | "tagged-process" => NodeShape::TaggedRect,
        "bow-rect" | "bow-tie-rectangle" | "stored-data" => NodeShape::BowTieRect,
        "flag" => NodeShape::WaveRect,
        "h-cyl" | "horizontal-cylinder" => NodeShape::HorizontalCylinder,
        "lin-cyl" | "lined-cylinder" | "disk" => NodeShape::LinedCylinder,
        "fork" | "join" => NodeShape::Fork,
        "text" => NodeShape::TextBlock,
        "bang" => NodeShape::Bang,
        "cloud" => NodeShape::Cloud,
        "hourglass" | "collate" => NodeShape::Hourglass,
        "bolt" | "com-link" | "lightning-bolt" => NodeShape::LightningBolt,
        "brace" | "comment" | "brace-l" => NodeShape::BraceLeft,
        "brace-r" => NodeShape::BraceRight,
        "braces" => NodeShape::Braces,
        "lean-r" | "lean-right" | "in-out" | "lin-r" => NodeShape::Parallelogram,
        "lean-l" | "lean-left" | "out-in" | "lin-l" => NodeShape::LeanLeft,
        "trap-b" | "trapezoid" | "trapezoid-bottom" | "manual" => NodeShape::Trapezoid,
        "trap-t" | "inv-trapezoid" | "trapezoid-top" | "priority" => NodeShape::InvTrapezoid,
        _ => NodeShape::Rectangle, // rect/rectangle/box/proc/process/… and unknowns
    }
}

/// Parse the body of a v11 `@{ … }` metadata block, e.g.
/// `shape: datastore, label: "Datastore"`, with its entries on one line or on
/// one line each.
pub(super) fn parse_metadata(inner: &str) -> Vec<(String, String)> {
    let mut parts = vec![String::new()];
    let mut quote = None;
    let mut escaped = false;
    for c in inner.chars() {
        match (c, quote) {
            (',' | '\n', None) => {
                parts.push(String::new());
                continue;
            }
            ('"' | '\'', None) => {
                // A quote inside a bare word is part of it.
                let part = parts.last().map_or("", |p| p.trim_end());
                if part.is_empty() || part.ends_with(':') {
                    quote = Some(c);
                }
            }
            (_, Some(_)) if escaped => escaped = false,
            ('\\', Some('"')) => escaped = true,
            (_, Some(q)) if c == q => quote = None,
            _ => {}
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    let entries = parts.iter().filter_map(|part| part.split_once(':'));
    entries
        .map(|(key, value)| (parse_scalar(key.trim()), parse_scalar(value.trim())))
        .collect()
}

/// A YAML scalar's value.
fn parse_scalar(raw: &str) -> String {
    let within = |q: char| raw.strip_prefix(q).and_then(|r| r.strip_suffix(q));
    if raw.starts_with('"') {
        yaml_unescape(unquote(raw))
    } else if let Some(inner) = within('\'') {
        inner.replace("''", "'")
    } else {
        raw.to_string()
    }
}

/// Split a node token at its `@{ … }` block, if it has one, into what is before
/// it, the block's body and what is after it.
fn split_metadata(token: &str) -> Option<(&str, &str, &str)> {
    let mut depth = 0i32;
    let mut in_quote = false;
    for (i, c) in token.char_indices() {
        match c {
            '"' => in_quote = !in_quote,
            _ if in_quote => {}
            '@' if depth == 0 && token[i + 1..].starts_with('{') => {
                let rest = &token[i + 2..];
                let end = rest.rfind('}').unwrap_or(rest.len());
                return Some((&token[..i], &rest[..end], rest.get(end + 1..).unwrap_or("")));
            }
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// What one mention of a node (or `id@{ … }` of an edge) says about it.
#[derive(Default)]
struct Endpoint {
    id: String,
    /// `None` when the token carries no shape brackets — a later mention must
    /// not reset an earlier shape.
    shape: Option<NodeShape>,
    label: Option<LabelText>,
    class: Option<String>,
    /// The entries of its `@{ … }` block.
    metadata: Vec<(String, String)>,
}

fn parse_endpoint(token: &str) -> Endpoint {
    let token = token.trim();
    let (named, body, after) = split_metadata(token).unwrap_or((token, "", ""));
    let (id, shape, label, class) = parse_shape(named);
    Endpoint {
        id,
        shape,
        label,
        class: class.or_else(|| split_class(after).1),
        metadata: parse_metadata(body),
    }
}

/// Parse a node token without metadata into (id, shape, label, class).
fn parse_shape(endpoint: &str) -> (String, Option<NodeShape>, Option<LabelText>, Option<String>) {
    let (endpoint, class) = split_class(endpoint.trim());
    // Odd/flag shape `id>text]`: a `>` opener (before any normal bracket) with a
    // `]` closer. mermaid renders it as a notched-left path; we approximate it.
    if let Some(gt) = endpoint.find('>') {
        if endpoint.ends_with(']') && !endpoint[..gt].contains(['[', '(', '{']) {
            let id = endpoint[..gt].trim().to_string();
            let inner = &endpoint[gt + 1..endpoint.len() - 1];
            return (id, Some(NodeShape::Odd), Some(label_text(inner)), class);
        }
    }
    // Find where the shape bracket (if any) begins.
    let open = endpoint.find(['[', '(', '{']);
    let Some(open) = open else {
        return (endpoint.to_string(), None, None, class);
    };

    let id = endpoint[..open].trim().to_string();
    let rest = &endpoint[open..];
    // Longer delimiters are checked before shorter ones. The
    // `[/…/]`, `[/…\]`, `[\…\]`, `[\…/]` forms share an opener, so the closer
    // disambiguates.
    let strip = |pre: &str, suf: &str| rest.strip_prefix(pre).and_then(|r| r.strip_suffix(suf));
    let (shape, inner) = if let Some(inner) = strip("(((", ")))") {
        (NodeShape::DoubleCircle, inner)
    } else if let Some(inner) = strip("((", "))") {
        (NodeShape::Circle, inner)
    } else if let Some(inner) = strip("{{", "}}") {
        (NodeShape::Hexagon, inner)
    } else if let Some(inner) = strip("([", "])") {
        (NodeShape::Stadium, inner)
    } else if let Some(inner) = strip("[[", "]]") {
        (NodeShape::Subroutine, inner)
    } else if let Some(inner) = strip("[(", ")]") {
        (NodeShape::Cylinder, inner)
    } else if let Some(inner) = strip("[/", "/]") {
        (NodeShape::Parallelogram, inner)
    } else if let Some(inner) = strip("[/", "\\]") {
        (NodeShape::Trapezoid, inner)
    } else if let Some(inner) = strip("[\\", "\\]") {
        (NodeShape::LeanLeft, inner)
    } else if let Some(inner) = strip("[\\", "/]") {
        (NodeShape::InvTrapezoid, inner)
    } else if let Some(inner) = strip("[", "]") {
        (NodeShape::Rectangle, inner)
    } else if let Some(inner) = strip("(", ")") {
        (NodeShape::RoundedRectangle, inner)
    } else if let Some(inner) = strip("{", "}") {
        (NodeShape::Rhombus, inner)
    } else {
        // Unbalanced/unknown bracketing — treat the whole token as an id.
        return (endpoint.to_string(), None, None, class);
    };

    (id, Some(shape), Some(label_text(inner)), class)
}

/// A label's text, and whether it is a markdown string.
type LabelText = (String, bool);

/// A label as written: bare, quoted, or a markdown string (``"`…`"``).
fn label_text(s: &str) -> LabelText {
    let s = s.trim();
    let markdown = s
        .strip_prefix("\"`")
        .and_then(|s| s.strip_suffix("`\""))
        .filter(|s| !s.is_empty() && !s.contains(['`', '"']));
    match markdown {
        Some(text) => (text.trim().to_string(), true),
        None => (unquote(s).trim().to_string(), false),
    }
}

/// Resolve the backslash escapes of a double-quoted YAML string.
fn yaml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, false) => out.push(c),
            _ => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) if !c.is_alphanumeric() => out.push(c),
                Some(c) => out.extend(['\\', c]),
                None => out.push('\\'),
            },
        }
    }
    out
}

/// The offset of `pat` in `s`, looking past quoted strings.
fn find_unquoted(s: &str, pat: &str) -> Option<usize> {
    let mut in_quote = false;
    for (i, c) in s.char_indices() {
        if c == '"' {
            in_quote = !in_quote;
        } else if !in_quote && s[i..].starts_with(pat) {
            return Some(i);
        }
    }
    // An unbalanced quote does not hide the rest.
    if in_quote {
        s.find(pat)
    } else {
        None
    }
}

/// Strip a single pair of surrounding double quotes from a label, if present.
fn unquote(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_direction_and_simple_edge() {
        let chart = parse("flowchart LR\n  A[Start] --> B{Choice}").unwrap();
        assert_eq!(chart.direction, Direction::LeftRight);
        assert_eq!(chart.nodes.len(), 2);
        assert_eq!(chart.nodes[0].id, "A");
        assert_eq!(chart.nodes[0].label, "Start");
        assert_eq!(chart.nodes[0].shape, NodeShape::Rectangle);
        assert_eq!(chart.nodes[1].shape, NodeShape::Rhombus);
        assert_eq!(chart.edges.len(), 1);
        assert_eq!(chart.edges[0].arrow_end, ArrowType::Point);
    }

    #[test]
    fn edge_length_from_dash_count() {
        // `-->` spans 1 rank, each extra dash/equals adds one; dotted spans its
        // dot count; the closing run of a `-- text -->` link sets the length.
        let chart = parse(
            "graph TD\n C -->|L1| E1\n C -- L2 ---> E2\n C ----> E3\n C -----> E4\n C ======> E5\n C -.-> E6\n C --- E7\n C ---- E8",
        )
        .unwrap();
        let lens: Vec<usize> = chart.edges.iter().map(|e| e.min_len).collect();
        // Arrowed: `dashes - 1`. Bare (`---`, `----`): one shorter, `dashes - 2`.
        assert_eq!(lens, vec![1, 2, 3, 4, 5, 1, 1, 2]);
    }

    #[test]
    fn parses_dotted_links_without_leading_dash() {
        // mermaid's dotted shaft `-?\.+-` makes the leading dash optional, so
        // `.->` and `<.->` are edges, not node text.
        let chart = parse("graph TD\n R1 .-> R2\n R2 <.-> C").unwrap();
        assert_eq!(chart.nodes.len(), 3, "R1/R2/C are nodes, not phantom text");
        assert_eq!(chart.edges.len(), 2);
        assert!(chart.edges.iter().all(|e| e.style == EdgeStyle::Dotted));
        assert_eq!(chart.edges[1].arrow_start, ArrowType::Point);
        assert_eq!(chart.edges[1].arrow_end, ArrowType::Point);
    }

    #[test]
    fn parses_edge_label_and_chain() {
        let chart = parse("flowchart TD\n A --> B -->|next| C").unwrap();
        assert_eq!(chart.nodes.len(), 3);
        assert_eq!(chart.edges.len(), 2);
        assert_eq!(chart.edges[1].label.as_deref(), Some("next"));
    }

    #[test]
    fn multiline_quoted_label_is_one_node() {
        // A label spanning several physical lines must be one node, not several.
        let chart = parse("flowchart LR\n a[\"\nline one\nline two\n\"] --> b").unwrap();
        assert_eq!(chart.nodes.len(), 2);
        assert_eq!(chart.nodes[0].id, "a");
        assert!(
            chart.nodes[0].label.contains("line one") && chart.nodes[0].label.contains("line two")
        );
    }

    #[test]
    fn captures_acc_and_frontmatter_title() {
        // accTitle/accDescr captured; frontmatter title set by the dispatcher.
        let d = crate::parser::parse(
            "---\ntitle: My Chart\n---\nflowchart LR\n accTitle: Acc T\n accDescr: Acc D\n A --> B",
        )
        .unwrap();
        let crate::ir::Diagram::Flowchart(f) = d else {
            unreachable!()
        };
        assert_eq!(f.title.as_deref(), Some("My Chart"));
        assert_eq!(f.acc_title.as_deref(), Some("Acc T"));
        assert_eq!(f.acc_descr.as_deref(), Some("Acc D"));
        assert_eq!(f.nodes.len(), 2);
    }

    #[test]
    fn skips_accessibility_metadata() {
        let chart =
            parse("flowchart LR\n accTitle: A title\n accDescr: A description\n A --> B").unwrap();
        let ids: Vec<_> = chart.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["A", "B"]);
    }

    #[test]
    fn parses_v11_at_metadata_shape_and_label() {
        let chart = parse(
            "flowchart LR\n DataStore@{shape: datastore, label: \"Datastore\"} --> B@{shape: circle}",
        )
        .unwrap();
        assert_eq!(chart.nodes[0].id, "DataStore");
        assert_eq!(chart.nodes[0].label, "Datastore");
        assert_eq!(chart.nodes[0].shape, NodeShape::DataStore);
        assert_eq!(chart.nodes[1].shape, NodeShape::Circle);
    }

    #[test]
    fn parses_polygon_shapes() {
        use NodeShape::*;
        let chart = parse(
            "flowchart TD\n a{{H}} --> b[[S]]\n b --> c[/P/]\n c --> d[/T\\]\n d --> e[\\L\\]\n e --> f[\\I/]\n f --> g[(C)]",
        )
        .unwrap();
        let shapes: Vec<_> = chart
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.shape))
            .collect();
        assert_eq!(
            shapes,
            [
                ("a", Hexagon),
                ("b", Subroutine),
                ("c", Parallelogram),
                ("d", Trapezoid),
                ("e", LeanLeft),
                ("f", InvTrapezoid),
                ("g", Cylinder),
            ]
        );
        // Labels are extracted without the delimiters.
        assert_eq!(chart.nodes[0].label, "H");
        assert_eq!(chart.nodes[6].label, "C");
    }

    #[test]
    fn class_def_escaped_commas() {
        let c =
            parse("flowchart TD\n A:::d\n classDef d stroke-dasharray:9\\,5,stroke:red").unwrap();
        assert_eq!(c.class_defs["d"], ["stroke-dasharray:9,5", "stroke:red"]);
    }

    #[test]
    fn dotted_and_thick_styles() {
        let chart = parse("graph TD\n A -.-> B\n B ==> C").unwrap();
        assert_eq!(chart.edges[0].style, EdgeStyle::Dotted);
        assert_eq!(chart.edges[1].style, EdgeStyle::Thick);
    }

    #[test]
    fn skips_directives_and_inline_class() {
        let chart = parse(
            "graph TD\n classDef default fill:#a34,stroke:#000\n hello --> default\n style hello fill:#f00\n click hello \"http://x\"",
        )
        .unwrap();
        // Only the two real nodes exist; no phantom `classDef`/`style`/`click`.
        let ids: Vec<_> = chart.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["hello", "default"]);
    }

    #[test]
    fn click_links_and_callbacks() {
        let chart = parse(concat!(
            "graph TD\n A --> B --> C --> D --> E --> F --> G\n",
            " click A \"http://x/?a=1;b\" \"open in _self tab\" _blank\n",
            " click B href \"#here\" _self\n",
            " click C cb \"tip c\"\n",
            " click D call cb(\"arg\", 1) \"tip d\"\n",
            " click E,F \"u\" \"both\"\n",
            " click G \" \"\n",
        ))
        .unwrap();
        let get = |id: &str| {
            let n = &chart.nodes[chart.node_index(id).unwrap()];
            assert_eq!(n.classes, ["clickable"], "{id}");
            (
                n.click.link.as_deref(),
                n.click.target.as_deref(),
                n.click.tooltip.as_deref(),
            )
        };
        assert_eq!(chart.nodes.len(), 7);
        assert_eq!(
            get("A"),
            (
                Some("http://x/?a=1;b"),
                Some("_blank"),
                Some("open in _self tab")
            )
        );
        assert_eq!(get("B"), (Some("#here"), Some("_self"), None));
        assert_eq!(get("C"), (None, None, Some("tip c")));
        assert_eq!(get("D"), (None, None, Some("tip d")));
        assert_eq!(get("E"), (Some("u"), None, Some("both")));
        assert_eq!(get("F"), get("E"));
        assert_eq!(get("G"), (None, None, None));
    }

    #[test]
    fn click_before_its_node_only_sets_the_tooltip() {
        let chart = parse("graph TD\n click A \"u\" \"tip\"\n A --> B").unwrap();
        let a = &chart.nodes[0];
        assert_eq!(a.click.link, None);
        assert_eq!(a.click.tooltip.as_deref(), Some("tip"));
        assert!(a.classes.is_empty());
    }

    #[test]
    fn strips_inline_class_suffix() {
        let chart = parse("flowchart TD\n A:::foo --> B[label]:::bar").unwrap();
        assert_eq!(chart.node_index("A"), Some(0));
        assert_eq!(chart.nodes[1].id, "B");
        assert_eq!(chart.nodes[1].label, "label");
    }

    #[test]
    fn parses_subgraph_membership() {
        let chart = parse("flowchart TB\n subgraph One\n a1 --> a2\n end\n a2 --> b1").unwrap();
        assert_eq!(chart.subgraphs.len(), 1);
        assert_eq!(chart.subgraphs[0].id, "One");
        let sg = chart
            .node_index("a1")
            .map(|i| chart.nodes[i].subgraph)
            .unwrap();
        assert_eq!(sg, Some(0));
        // b1 is defined outside the subgraph.
        let b1 = chart
            .node_index("b1")
            .map(|i| chart.nodes[i].subgraph)
            .unwrap();
        assert_eq!(b1, None);
    }

    #[test]
    fn subgraphs_claim_members_as_they_close() {
        let chart = parse(
            "flowchart TB\n subgraph Two words\n a\n subgraph in\n a --> b\n end\n end\n \
             subgraph out\n late\n end\n subgraph late\n c\n end",
        )
        .unwrap();
        let sg = |id: &str| chart.subgraphs.iter().position(|s| s.id == id);
        // Listed, and numbered, in the order they close.
        assert_eq!(
            [sg("in"), sg("subGraph1"), sg("out"), sg("late")],
            [Some(0), Some(1), Some(2), Some(3)]
        );
        // The inner one closes first, so `a` is its.
        let a = chart.node_index("a").unwrap();
        assert_eq!(chart.nodes[a].subgraph, sg("in"));
        // Nested by its block, and by its id alone.
        assert_eq!(chart.subgraphs[0].parent, sg("subGraph1"));
        assert_eq!(chart.subgraphs[3].parent, sg("out"));
    }

    #[test]
    fn subgraphs_with_one_id_are_one() {
        let chart = parse(
            "flowchart TB\n subgraph A[One]\n x\n subgraph A[Two]\n y\n end\n end\n \
             subgraph B\n A\n end\n subgraph A\n B\n end",
        )
        .unwrap();
        let ids: Vec<&str> = chart.subgraphs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["A", "B"]);
        assert_eq!(chart.subgraphs[0].title, "Two");
        for id in ["x", "y"] {
            assert_eq!(chart.nodes[chart.node_index(id).unwrap()].subgraph, Some(0));
        }
        // They contain each other, so only one of them can be nested.
        let parents = chart.subgraphs.iter().filter(|s| s.parent.is_some());
        assert_eq!(parents.count(), 1);
    }

    #[test]
    fn subgraph_with_bracket_title() {
        let chart = parse("flowchart TB\n subgraph s1[My Title]\n a\n end").unwrap();
        assert_eq!(chart.subgraphs[0].id, "s1");
        assert_eq!(chart.subgraphs[0].title, "My Title");
    }

    #[test]
    fn expands_ampersand_node_groups() {
        // `A & B --> C & D` is the cross-product of edges.
        let chart = parse("flowchart TD\n A & B --> C & D").unwrap();
        assert_eq!(chart.nodes.len(), 4);
        assert_eq!(chart.edges.len(), 4); // A-C, A-D, B-C, B-D
        let ids: Vec<_> = chart.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["A", "B", "C", "D"]);
    }

    #[test]
    fn handles_multibyte_utf8_labels() {
        // Regression: byte-indexed scanning used to panic on non-ASCII labels.
        let chart = parse("flowchart TD\n a[\"提交\"] --> b[\"完成\"]").unwrap();
        assert_eq!(chart.nodes.len(), 2);
        assert_eq!(chart.nodes[0].label, "提交");
        assert_eq!(chart.nodes[1].label, "完成");
        assert_eq!(chart.edges.len(), 1);
    }

    #[test]
    fn ignores_operator_glyphs_inside_labels() {
        let chart = parse("flowchart TD\n A[a --> b] --> B").unwrap();
        assert_eq!(chart.nodes.len(), 2);
        assert_eq!(chart.nodes[0].label, "a --> b");
        assert_eq!(chart.edges.len(), 1);
    }

    #[test]
    fn reads_markdown_strings_and_quoted_labels() {
        let f = parse(
            "flowchart TD\n subgraph one [\"`**T** x`\"]\n a[\"`**b** [x]`\"] -- \"q -- r\" --> b[`c`]\n end\n \
             b -->|\"`*i* | j`\"| c@{ label: \"x\\ny, \\\"z\\\"\" }\n c -. \"d\" .-> d == \"\" ==> e",
        )
        .unwrap();
        let sg = &f.subgraphs[0];
        assert_eq!((sg.title.as_str(), sg.markdown), ("**T** x", true));
        let node = |i: usize| (f.nodes[i].label.as_str(), f.nodes[i].markdown);
        assert_eq!(node(0), ("**b** [x]", true));
        assert_eq!(node(1), ("`c`", false));
        // `@{ label }` is always markdown, and its string is YAML.
        assert_eq!(node(2), ("x\ny, \"z\"", true));
        let edge = |i: usize| (f.edges[i].label.as_deref(), f.edges[i].markdown);
        assert_eq!(edge(0), (Some("q -- r"), false));
        assert_eq!(edge(1), (Some("*i* | j"), true));
        assert_eq!(edge(2), (Some("d"), false));
        assert_eq!(edge(3), (None, false));
    }

    #[test]
    fn invisible_links() {
        let f = parse("flowchart LR\n A ~~~ B ~~~~|x| C\n D~~~A").unwrap();
        let ids: Vec<&str> = f.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["A", "B", "C", "D"]);
        assert!(f.edges.iter().all(|e| e.style == EdgeStyle::Invisible));
        let lens: Vec<usize> = f.edges.iter().map(|e| e.min_len).collect();
        assert_eq!(lens, [1, 2, 1]);
        assert_eq!(f.edges[1].label.as_deref(), Some("x"));
    }

    #[test]
    fn edge_ids() {
        let f = parse(
            "flowchart LR\n A[x] e1@--> B e2@-- hi --> C\n A & B e3@x--x C & D\n A e1@ ==> B\n \
             me@home --> A",
        )
        .unwrap();
        let ids: Vec<&str> = f.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["A", "B", "C", "D", "me@home"]);
        assert_eq!(f.nodes[0].label, "x");
        let ids: Vec<&str> = f.edges.iter().filter_map(|e| e.id.as_deref()).collect();
        assert_eq!(
            ids,
            [
                "e1",
                "e2",
                "L_A_C_0",
                "L_A_D_0",
                // Of a group, the last to the first. (B --> C is there already.)
                "e3",
                "L_B_D_0",
                // An id is only used once.
                "L_A_B_2",
                "L_me@home_A_0",
            ]
        );
        assert_eq!(f.edges[1].label.as_deref(), Some("hi"));
        assert_eq!(f.edges[4].arrow_start, ArrowType::Cross);
        assert_eq!(f.edges[6].style, EdgeStyle::Thick);
    }

    #[test]
    fn edge_metadata_and_classes() {
        let f = parse(
            "flowchart LR\n A e1@--> B --> C --> D\n e1@{ curve: stepAfter, animate: true }\n \
             L_B_C_0@{ animation: slow }\n L_C_D_0@{ animate: false }\n class e1,A hot",
        )
        .unwrap();
        assert_eq!(f.nodes.len(), 4);
        assert_eq!(f.edges[0].curve, Curve::StepAfter);
        let animations: Vec<_> = f.edges.iter().map(|e| e.animation).collect();
        assert_eq!(
            animations,
            [Some(EdgeAnimation::Fast), Some(EdgeAnimation::Slow), None]
        );
        assert_eq!(f.edges[0].classes, ["hot"]);
        assert_eq!(f.nodes[0].classes, ["hot"]);
    }

    #[test]
    fn double_circles() {
        let f = parse("flowchart LR\n A(((text))) --> B((x))").unwrap();
        assert_eq!(f.nodes[0].shape, NodeShape::DoubleCircle);
        assert_eq!(f.nodes[0].label, "text");
        assert_eq!(f.nodes[1].shape, NodeShape::Circle);
    }

    #[test]
    fn icons_and_images() {
        let f = parse(concat!(
            "flowchart LR\n",
            " a@{ icon: \"fa:user\", form: \"square\", pos: \"t\", h: 60 }\n",
            " b@{\n  img: 'https://x.org/a,b.png'\n  label: \"It's\"\n  w: 80\n  constraint: \"on\"\n }\n",
            " c[Kept]:::k@{ icon: x }\n",
            " d[\"an @{ in quotes }\"]@{ w: 3 }\n",
        ))
        .unwrap();
        let asset = |i: usize| f.nodes[i].asset.clone().map(|a| *a);
        let expected = Asset {
            icon: Some("fa:user".into()),
            form: IconForm::Square,
            label_on_top: true,
            height: Some(60.0),
            ..Default::default()
        };
        assert_eq!(asset(0), Some(expected));
        // An icon's node does not show its id.
        assert_eq!(f.nodes[0].label, "");
        let expected = Asset {
            img: Some("https://x.org/a,b.png".into()),
            width: Some(80.0),
            constrained: true,
            ..Default::default()
        };
        assert_eq!(asset(1), Some(expected));
        assert_eq!(f.nodes[1].label, "It's");
        assert_eq!(f.nodes[2].label, "Kept");
        assert_eq!(f.nodes[2].classes, ["k"]);
        // Keys can be quoted either way, and a size has to be finite.
        let quoted =
            parse("flowchart LR\n a@{ 'icon': x, \"form\": 'circle', 'w': inf, h: 1e400 }");
        let quoted = quoted.unwrap().nodes[0].asset.clone().map(|a| *a);
        let expected = Asset {
            icon: Some("x".into()),
            form: IconForm::Circle,
            ..Default::default()
        };
        assert_eq!(quoted, Some(expected));
        // A size alone changes nothing.
        assert_eq!(asset(3), None);
        assert_eq!(f.nodes[3].label, "an @{ in quotes }");
    }
}
