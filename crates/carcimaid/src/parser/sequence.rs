//! A pragmatic line-oriented parser for mermaid `sequenceDiagram` source.
//!
//! Like the flowchart parser this is a hand-written subset that grows with the
//! corpus. It handles participant/actor declarations (with `as` aliases),
//! messages (all arrow operators, with `+`/`-` activation suffixes and `()`
//! central connections), notes,
//! `activate`/`deactivate`, `autonumber`, `title`, `accTitle`/`accDescr`,
//! participant menus (`link`/`links`) and `properties`, and the block constructs
//! (`loop`/`alt`/`else`/`opt`/`par`/`and`/`critical`/`break`/`rect` … `end`).
//! Participants referenced by a message before declaration are auto-created,
//! matching mermaid.

use super::timeline::keyword_then;
use super::treemap::acc_descr;
use super::xychart::sanitize;
use crate::ir::{
    BlockBoundary, NotePlacement, Participant, ParticipantKind, SeqArrow, SeqEvent, SeqMessage,
    SeqNote, SequenceConfig, SequenceDiagram,
};
use crate::text::{decode_entities, encode_placeholders};
use crate::Result;

/// Parse a sequence diagram from full source (including its `sequenceDiagram`
/// header line).
pub fn parse(source: &str) -> Result<SequenceDiagram> {
    parse_with(source, SequenceConfig::default())
}

/// The options set in a diagram's configuration.
pub(crate) fn config(entries: &[(String, String)]) -> SequenceConfig {
    // In an init directive, `config` stands for the diagram type's own section.
    let own = |key: &str| {
        let is_own = |path: &str| {
            path.strip_prefix("sequence.")
                .or_else(|| path.strip_prefix("config."))
                == Some(key)
        };
        let entry = entries.iter().rfind(|(path, _)| is_own(path));
        entry.map(|(_, value)| value.as_str())
    };
    // mermaid lets the top-level settings win, but `wrap` only to turn it on.
    let top = |key| super::config::get(entries, key);
    SequenceConfig {
        wrap: top("wrap") == Some("true") || own("wrap") == Some("true"),
        mirror_actors: top("mirrorActors").or(own("mirrorActors")) != Some("false"),
        show_sequence_numbers: top("showSequenceNumbers").or(own("showSequenceNumbers"))
            == Some("true"),
        force_menus: top("forceMenus").or(own("forceMenus")) == Some("true"),
    }
}

/// Like [`parse`], with the diagram's configuration.
pub(crate) fn parse_with(source: &str, config: SequenceConfig) -> Result<SequenceDiagram> {
    let mut d = SequenceDiagram {
        config,
        ..Default::default()
    };
    let mut header_seen = false;

    // The `box` currently open (participants declared inside join it).
    let mut cur_box: Option<usize> = None;
    for raw in split_statements(source) {
        let stmt = raw.trim();
        if stmt.is_empty() {
            continue;
        }
        if !header_seen {
            header_seen = true;
            if stmt.split_whitespace().next() == Some("sequenceDiagram") {
                let rest = stmt["sequenceDiagram".len()..].trim();
                if rest.is_empty() {
                    continue;
                }
                parse_statement(rest, &mut d, &mut cur_box);
                continue;
            }
        }
        parse_statement(stmt, &mut d, &mut cur_box);
    }
    Ok(d)
}

/// Split source into statements on newlines and `;`, dropping `%%` comments.
/// Sequence syntax has no bracket-nested newlines to protect, so this is a
/// straightforward scan. Only a participant's `@{ … }` and `accDescr { … }` can
/// span lines.
fn split_statements(source: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // Whether the last statement has a brace that is still open.
    let mut in_braces = false;
    for line in source.lines() {
        // Strip a `%%` line comment (sequence has no inline `%%{}` directives
        // we need mid-line, so cut at the first `%%`).
        let line = match line.find("%%") {
            Some(i) => &line[..i],
            None => line,
        };
        // Sequence statements are newline-terminated (unlike flowchart, `;` is
        // not a separator — splitting on it would break `#lt;`-style entity
        // escapes and any label containing a semicolon).
        match out.last_mut() {
            Some(stmt) if in_braces => {
                stmt.push('\n');
                stmt.push_str(line);
            }
            _ => out.push(line.to_string()),
        }
        in_braces = out
            .last()
            .is_some_and(|stmt| opens_config(stmt) || opens_description(stmt));
    }
    out
}

/// Whether `stmt` declares a participant and ends inside its `@{ … }` block.
fn opens_config(stmt: &str) -> bool {
    let stmt = stmt.trim_start();
    let stmt = keyword(stmt, "create").unwrap_or(stmt);
    let declares = keyword(stmt, "participant").or_else(|| keyword(stmt, "actor"));
    declares
        .and_then(|body| body.split_once("@{"))
        .is_some_and(|(_, config)| !config.contains('}'))
}

/// Whether `stmt` ends inside an `accDescr { … }`.
fn opens_description(stmt: &str) -> bool {
    let stmt = stmt.trim_start();
    keyword_then(stmt, "accDescr", '{').is_some_and(|n| !stmt[n..].contains('}'))
}

/// Parse one statement into the diagram, dispatching on its leading keyword.
fn parse_statement(stmt: &str, d: &mut SequenceDiagram, cur_box: &mut Option<usize>) {
    // accessibility metadata
    let shown = |text: String| Some(decode_entities(&text)).filter(|t| !t.is_empty());
    if let Some(n) = keyword_then(stmt, "accTitle", ':') {
        d.acc_title = shown(sanitize(stmt[n..].trim()));
        return;
    }
    if let Some(n) = keyword_then(stmt, "accDescr", ':') {
        d.acc_descr = shown(acc_descr(stmt[n..].trim()));
        return;
    }
    if let Some(n) = keyword_then(stmt, "accDescr", '{') {
        let text = stmt[n..].split('}').next().unwrap_or_default();
        d.acc_descr = shown(acc_descr(text.trim()));
        return;
    }
    // `title: text` or `title text`
    if let Some(rest) = keyword(stmt, "title") {
        d.title = Some(rest.trim_start_matches(':').trim().to_string());
        return;
    }
    // `box [color] name` — open a participant grouping.
    if let Some(rest) = keyword(stmt, "box") {
        let (color, name) = parse_box_header(rest.trim());
        let (wrap, name) = split_wrap(&name, d.config.wrap);
        let name = name.to_string();
        d.boxes.push(crate::ir::SeqBox { name, color, wrap });
        *cur_box = Some(d.boxes.len() - 1);
        return;
    }
    // `end` closes an open box (else it's a block boundary, handled below).
    if stmt == "end" && cur_box.is_some() {
        *cur_box = None;
        return;
    }
    // participant / actor declarations
    if let Some(rest) = keyword(stmt, "participant") {
        declare_participant(rest, ParticipantKind::Participant, d, *cur_box);
        return;
    }
    if let Some(rest) = keyword(stmt, "actor") {
        declare_participant(rest, ParticipantKind::Actor, d, *cur_box);
        return;
    }
    if let Some(rest) = keyword(stmt, "create") {
        // `create participant X` / `create actor X` / `create X`
        let idx = if let Some(r) = keyword(rest, "participant") {
            declare_participant(r, ParticipantKind::Participant, d, *cur_box)
        } else if let Some(r) = keyword(rest, "actor") {
            declare_participant(r, ParticipantKind::Actor, d, *cur_box)
        } else {
            declare_participant(rest, ParticipantKind::Participant, d, *cur_box)
        };
        if let Some(i) = idx {
            d.events.push(SeqEvent::Create(i));
        }
        return;
    }
    if let Some(rest) = keyword(stmt, "destroy") {
        let i = ensure_participant(rest.trim(), d);
        d.events.push(SeqEvent::Destroy(i));
        return;
    }
    // activation
    if let Some(rest) = keyword(stmt, "activate") {
        let i = ensure_participant(rest.trim(), d);
        d.events.push(SeqEvent::Activate(i));
        return;
    }
    if let Some(rest) = keyword(stmt, "deactivate") {
        let i = ensure_participant(rest.trim(), d);
        d.events.push(SeqEvent::Deactivate(i));
        return;
    }
    // autonumber
    if stmt == "autonumber" || keyword(stmt, "autonumber").is_some() {
        let rest = keyword(stmt, "autonumber").unwrap_or("").trim();
        let mut args = rest.split_whitespace();
        let first = args.next();
        let start = first.and_then(sequence_number);
        // A start without a step counts in ones again.
        let step = start.map(|_| args.next().and_then(sequence_number).unwrap_or(1.0));
        d.events.push(SeqEvent::Autonumber {
            visible: first != Some("off"),
            start,
            step,
        });
        return;
    }
    // notes
    if let Some(rest) = keyword(stmt, "note").or_else(|| keyword(stmt, "Note")) {
        parse_note(rest, d);
        return;
    }
    // block constructs
    if let Some(b) = parse_block_boundary(stmt) {
        d.events.push(SeqEvent::Block(b));
        return;
    }
    // participant menus and properties
    for kw in ["links", "link", "properties", "details"] {
        if let Some(rest) = keyword(stmt, kw) {
            parse_actor_data(kw, rest, d);
            return;
        }
    }
    // Otherwise: a message.
    parse_message(stmt, d);
}

/// Parse the `X: data` of a `link`, `links`, `properties` or `details`
/// statement.
fn parse_actor_data(kw: &str, body: &str, d: &mut SequenceDiagram) {
    let Some((id, text)) = body.split_once(':') else {
        return;
    };
    if id.trim().is_empty() {
        return;
    }
    let i = ensure_participant(id, d);
    let p = &mut d.participants[i];
    // A `#` that starts no escape begins a comment, and a `;` ends the statement.
    let text = encode_placeholders(text);
    let text = text.split(['#', ';']).next().unwrap_or_default();
    let (_, text) = split_wrap(text, false);
    let text = sanitize(text)
        .replace("&equals;", "=")
        .replace("&amp;", "&");
    match kw {
        "link" => {
            let (label, url) = split_link(&text);
            add_link(p, label, &url);
        }
        "links" => {
            for (label, url) in parse_json_object(&text).unwrap_or_default() {
                if let Some(url) = url {
                    add_link(p, label, &url);
                }
            }
        }
        "properties" => {
            for (key, value) in parse_json_object(&text).unwrap_or_default() {
                if key == "class" {
                    p.class = value.filter(|c| !c.is_empty());
                }
            }
        }
        // `details` names an element of the page around the diagram, which has
        // the data. There is no page here.
        _ => {}
    }
}

/// Split `label @ url` as mermaid does, which takes the character before the
/// `@` for a space.
fn split_link(text: &str) -> (String, String) {
    let chars: Vec<char> = text.chars().collect();
    let at = chars.iter().position(|&c| c == '@');
    let (label_len, url_start) = match at {
        Some(at) if at > 0 => (at - 1, at + 1),
        // Its index arithmetic wraps around to the end of the text.
        Some(_) => (chars.len() - 1, 1),
        None => (chars.len().saturating_sub(2), 0),
    };
    let trimmed = |c: &[char]| c.iter().collect::<String>().trim().to_string();
    (trimmed(&chars[..label_len]), trimmed(&chars[url_start..]))
}

/// Put an entry in the participant's menu, or change the URL of the one with
/// that label.
fn add_link(p: &mut Participant, label: String, url: &str) {
    let url = crate::url::sanitize(&decode_entities(&decode_placeholders(url)));
    match p.links.iter_mut().find(|(l, _)| *l == label) {
        Some(link) => link.1 = url,
        None => p.links.push((label, url)),
    }
    // mermaid keeps them as the properties of an object.
    let labels: Vec<String> = p.links.iter().map(|(l, _)| l.clone()).collect();
    p.links = crate::layout::fcose::js_key_order(&labels)
        .into_iter()
        .map(|i| p.links[i].clone())
        .collect();
}

/// Undo [`encode_placeholders`].
fn decode_placeholders(s: &str) -> String {
    s.replace("\u{fb02}\u{b0}\u{b0}", "#")
        .replace("\u{fb02}\u{b0}", "#")
        .replace("\u{b6}\u{df}", ";")
}

/// The keys and values of a JSON object. A value that is not a string is `None`.
type JsonEntries = Vec<(String, Option<String>)>;

/// Parse a JSON object. Like mermaid, this takes nothing from text that is not proper JSON.
fn parse_json_object(text: &str) -> Option<JsonEntries> {
    let (entries, rest) = parse_json_entries(text.trim(), 0)?;
    rest.is_empty().then_some(entries)
}

/// Read the JSON object at the start of `text`; returns its entries and what
/// follows. `depth` is how many objects and arrays it is in.
fn parse_json_entries(text: &str, depth: usize) -> Option<(JsonEntries, &str)> {
    let mut rest = text.strip_prefix('{')?.trim_start();
    let mut out = Vec::new();
    if let Some(after) = rest.strip_prefix('}') {
        return Some((out, after));
    }
    loop {
        let (key, after) = parse_json_string(rest)?;
        rest = after.trim_start().strip_prefix(':')?.trim_start();
        let (value, after) = parse_json_value(rest, depth + 1)?;
        out.push((key, value));
        rest = after.trim_start();
        if let Some(after) = rest.strip_prefix('}') {
            return Some((out, after));
        }
        rest = rest.strip_prefix(',')?.trim_start();
    }
}

/// Read the JSON value at the start of `text`; returns it, if it is a string,
/// and what follows.
fn parse_json_value(text: &str, depth: usize) -> Option<(Option<String>, &str)> {
    // Keeps hostile input from overflowing the stack.
    const MAX_DEPTH: usize = 100;
    if depth > MAX_DEPTH {
        return None;
    }
    if text.starts_with('"') {
        let (value, rest) = parse_json_string(text)?;
        return Some((Some(value), rest));
    }
    if text.starts_with('{') {
        return Some((None, parse_json_entries(text, depth)?.1));
    }
    if let Some(items) = text.strip_prefix('[') {
        let mut rest = items.trim_start();
        if let Some(after) = rest.strip_prefix(']') {
            return Some((None, after));
        }
        loop {
            rest = parse_json_value(rest, depth + 1)?.1.trim_start();
            if let Some(after) = rest.strip_prefix(']') {
                return Some((None, after));
            }
            rest = rest.strip_prefix(',')?.trim_start();
        }
    }
    let end = text.find([',', '}', ']']).unwrap_or(text.len());
    let scalar = text[..end].trim_end();
    if !matches!(scalar, "true" | "false" | "null") {
        // Rust also reads `inf`, `NaN` and `+1`.
        let digits = scalar.strip_prefix('-').unwrap_or(scalar);
        if !digits.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        scalar.parse::<f64>().ok()?;
    }
    Some((None, &text[end..]))
}

/// Read the JSON string at the start of `text`; returns it and what follows.
fn parse_json_string(text: &str) -> Option<(String, &str)> {
    let mut chars = text.strip_prefix('"')?.chars();
    let mut units: Vec<u16> = Vec::new();
    loop {
        let c = match chars.next()? {
            '"' => return Some((String::from_utf16_lossy(&units), chars.as_str())),
            '\\' => match chars.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => {
                    let code = chars.as_str().get(..4)?;
                    units.push(u16::from_str_radix(code, 16).ok()?);
                    chars = chars.as_str()[4..].chars();
                    continue;
                }
                c @ ('"' | '\\' | '/') => c,
                _ => return None,
            },
            c => c,
        };
        units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
}

/// A block-boundary keyword (`loop`/`alt`/`else`/…/`end`), if this statement is
/// one. `rect <color>` opens a coloured region.
fn parse_block_boundary(stmt: &str) -> Option<BlockBoundary> {
    if stmt == "end" {
        // Layout matches it with the most recent open block.
        return Some(BlockBoundary::LoopEnd);
    }
    let word_end = stmt.find(|c: char| c.is_whitespace() || c == ':');
    let word = &stmt[..word_end.unwrap_or(stmt.len())];
    let start = match word {
        "loop" => BlockBoundary::LoopStart,
        "alt" => BlockBoundary::AltStart,
        "else" => BlockBoundary::AltElse,
        "opt" => BlockBoundary::OptStart,
        // mermaid draws both the same.
        "par" | "par_over" => BlockBoundary::ParStart,
        "and" => BlockBoundary::ParAnd,
        "critical" => BlockBoundary::CriticalStart,
        "option" => BlockBoundary::CriticalOption,
        "break" => BlockBoundary::BreakStart,
        "rect" => BlockBoundary::RectStart,
        _ => return None,
    };
    // Titles always wrap, so a `wrap:` in front makes no difference.
    let (_, title) = split_wrap(keyword(stmt, word)?, true);
    Some(start(title.to_string()))
}

/// Parse a `participant`/`actor` declaration body: `X`, `X as Alias`, either
/// with an `@{ … }` block after the id. `kind` is what the keyword declares and
/// `box_idx` the enclosing `box` grouping, if any. Returns the participant
/// index (or `None` for an empty body).
fn declare_participant(
    body: &str,
    kind: ParticipantKind,
    d: &mut SequenceDiagram,
    box_idx: Option<usize>,
) -> Option<usize> {
    let (id, alias, config) = match body.split_once("@{") {
        Some((id, rest)) => {
            let (config, after) = rest.split_once('}').unwrap_or((rest, ""));
            (id, split_as(after).map(|(_, alias)| alias), config)
        }
        None => match split_as(body) {
            Some((id, alias)) => (id, Some(alias), ""),
            None => (body, None, ""),
        },
    };
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    let config = super::flowchart::parse_metadata(config);
    let config = |key: &str| {
        let entry = config.iter().rfind(|(k, _)| k == key);
        entry.map(|(_, value)| value.as_str())
    };
    let kind = config("type")
        .and_then(ParticipantKind::from_name)
        .unwrap_or(kind);
    let (wrap, alias) = match alias {
        Some(alias) => {
            let (wrap, alias) = split_wrap(alias, d.config.wrap);
            (wrap, Some(alias))
        }
        None => (d.config.wrap, None),
    };
    // The block's `alias` only counts where there is no `as` label.
    let label = match alias {
        Some(a) if a != id => Some(a),
        _ => config("alias").filter(|a| !a.is_empty()).or(alias),
    };
    let i = match d.participant_index(id) {
        Some(i) => {
            // Without a label, declaring a known participant again only puts it
            // in a box.
            if let Some(label) = label {
                let p = &mut d.participants[i];
                p.label = label.to_string();
                p.kind = kind;
                p.wrap = wrap;
                d.declared.push(i);
            }
            i
        }
        None => {
            d.participants.push(Participant {
                id: id.to_string(),
                label: label.unwrap_or(id).to_string(),
                kind,
                box_idx: None,
                wrap,
                links: Vec::new(),
                class: None,
            });
            d.declared.push(d.participants.len() - 1);
            d.participants.len() - 1
        }
    };
    let p = &mut d.participants[i];
    p.box_idx = p.box_idx.or(box_idx);
    Some(i)
}

/// Ensure a participant with id `id` exists (auto-created on first message
/// reference), returning its index.
fn ensure_participant(id: &str, d: &mut SequenceDiagram) -> usize {
    let id = id.trim();
    if let Some(i) = d.participant_index(id) {
        return i;
    }
    d.participants.push(Participant {
        id: id.to_string(),
        label: id.to_string(),
        kind: ParticipantKind::Participant,
        box_idx: None,
        wrap: d.config.wrap,
        links: Vec::new(),
        class: None,
    });
    d.declared.push(d.participants.len() - 1);
    d.participants.len() - 1
}

/// Parse a `box` header: an optional leading colour (`rgb(...)`, `#hex`, or a
/// CSS colour name) followed by the box name.
fn parse_box_header(rest: &str) -> (Option<String>, String) {
    let first = rest.split_whitespace().next().unwrap_or("");
    let is_color = first.starts_with("rgb(")
        || first.starts_with("rgba(")
        || first.starts_with('#')
        || is_color_name(first);
    if is_color && !first.is_empty() {
        // rgb(...) may contain spaces; split at the closing paren if present.
        if let Some(close) = rest.find(')') {
            if rest[..close].contains('(') {
                let color = rest[..=close].to_string();
                return (Some(color), rest[close + 1..].trim().to_string());
            }
        }
        let name = rest[first.len()..].trim().to_string();
        (Some(first.to_string()), name)
    } else {
        (None, rest.to_string())
    }
}

/// A small set of CSS colour names used by `box`/`rect` in the corpus (plus
/// common ones). Not exhaustive — unknown words are treated as box names.
fn is_color_name(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "transparent"
            | "red"
            | "green"
            | "blue"
            | "purple"
            | "yellow"
            | "orange"
            | "pink"
            | "cyan"
            | "magenta"
            | "black"
            | "white"
            | "gray"
            | "grey"
            | "lightgreen"
            | "lightblue"
            | "lightgrey"
            | "lightgray"
            | "lightyellow"
            | "lightpink"
            | "aqua"
            | "teal"
            | "navy"
            | "olive"
            | "maroon"
            | "silver"
            | "gold"
            | "coral"
    )
}

/// Parse a `note` statement: `left of X: t` / `right of X: t` / `over X[,Y]: t`.
fn parse_note(rest: &str, d: &mut SequenceDiagram) {
    let rest = rest.trim();
    let (placement, after) = if let Some(r) = keyword(rest, "left of") {
        (NotePlacement::LeftOf, r)
    } else if let Some(r) = keyword(rest, "right of") {
        (NotePlacement::RightOf, r)
    } else if let Some(r) = keyword(rest, "over") {
        (NotePlacement::Over, r)
    } else {
        return;
    };
    let (actors_str, text) = after.split_once(':').unwrap_or((after, ""));
    let (wrap, text) = split_wrap(text, d.config.wrap);
    let actors: Vec<usize> = actors_str
        .split(',')
        .map(|a| ensure_participant(a.trim(), d))
        .collect();
    if actors.is_empty() {
        return;
    }
    d.events.push(SeqEvent::Note(SeqNote {
        placement,
        actors,
        text: text.to_string(),
        wrap,
    }));
}

/// Parse a message statement: `LHS [()]<arrow>[+/-][()] RHS : text`.
fn parse_message(stmt: &str, d: &mut SequenceDiagram) {
    let Some((op_start, op_end, arrow)) = find_arrow(stmt) else {
        return; // not a message we recognise; skip
    };
    // `()` next to the arrow, on either side, is a central connection.
    let from_str = stmt[..op_start].trim();
    let (from_str, central_from) = match from_str.strip_suffix("()") {
        Some(f) => (f.trim_end(), true),
        None => (from_str, false),
    };
    let mut rhs = &stmt[op_end..];

    // `+`/`-` activation suffix directly after the arrow, before the target.
    let (mut activate, mut deactivate) = (false, false);
    let rhs_trimmed = rhs.trim_start();
    if let Some(r) = rhs_trimmed.strip_prefix('+') {
        activate = true;
        rhs = r;
    } else if let Some(r) = rhs_trimmed.strip_prefix('-') {
        deactivate = true;
        rhs = r;
    }
    let mut central_to = false;
    if let Some(r) = rhs.trim_start().strip_prefix("()") {
        central_to = true;
        rhs = r;
    }

    let (to_str, text) = rhs.split_once(':').unwrap_or((rhs, ""));
    let to_str = to_str.trim();
    let (wrap, text) = split_wrap(text, d.config.wrap);
    if from_str.is_empty() || to_str.is_empty() {
        return;
    }
    let from = ensure_participant(from_str, d);
    let to = ensure_participant(to_str, d);
    d.events.push(SeqEvent::Message(SeqMessage {
        from,
        to,
        text: text.to_string(),
        arrow,
        activate,
        deactivate,
        central_from,
        central_to,
        wrap,
    }));
}

/// Take the `wrap:` or `nowrap:` in front of a label off it, and return whether
/// to wrap the label (`default` if it does not say).
fn split_wrap(text: &str, default: bool) -> (bool, &str) {
    let text = text.trim();
    let directive = text.strip_prefix(':').unwrap_or(text);
    if let Some(rest) = directive.strip_prefix("wrap:") {
        (true, rest.trim())
    } else if let Some(rest) = directive.strip_prefix("nowrap:") {
        (false, rest.trim())
    } else {
        (default, text)
    }
}

/// Locate the message arrow operator in `stmt`, returning
/// `(start, end, arrow)` byte offsets and the parsed [`SeqArrow`]. Operators
/// are matched longest-first at the earliest position (sequence ids cannot
/// contain `-`/`<`/`x`/`)`, so the first hit is unambiguous).
fn find_arrow(stmt: &str) -> Option<(usize, usize, SeqArrow)> {
    // (token, arrow) longest-first so a prefix (`->`) never shadows `->>`.
    const OPS: &[(&str, SeqArrow)] = &[
        ("<<-->>", SeqArrow::BiDotted),
        ("<<->>", SeqArrow::BiSolid),
        // Directional (solid-triangle) arrows, dotted forms first (longer).
        ("--|\\", SeqArrow::SolidTopDotted),
        ("--|/", SeqArrow::SolidBottomDotted),
        ("/|--", SeqArrow::SolidTopRevDotted),
        ("\\|--", SeqArrow::SolidBottomRevDotted),
        ("--\\\\", SeqArrow::StickTopDotted),
        ("--//", SeqArrow::StickBottomDotted),
        ("//--", SeqArrow::StickTopRevDotted),
        ("\\\\--", SeqArrow::StickBottomRevDotted),
        ("-|\\", SeqArrow::SolidTop),
        ("-|/", SeqArrow::SolidBottom),
        ("/|-", SeqArrow::SolidTopRev),
        ("\\|-", SeqArrow::SolidBottomRev),
        ("-\\\\", SeqArrow::StickTop),
        ("-//", SeqArrow::StickBottom),
        ("//-", SeqArrow::StickTopRev),
        ("\\\\-", SeqArrow::StickBottomRev),
        ("-->>", SeqArrow::DottedArrow),
        ("->>", SeqArrow::SolidArrow),
        ("--x", SeqArrow::DottedCross),
        ("--)", SeqArrow::DottedPoint),
        ("-->", SeqArrow::DottedOpen),
        ("-x", SeqArrow::SolidCross),
        ("-)", SeqArrow::SolidPoint),
        ("->", SeqArrow::SolidOpen),
    ];
    let mut best: Option<(usize, usize, SeqArrow)> = None;
    for &(tok, arrow) in OPS {
        if let Some(pos) = stmt.find(tok) {
            let better = match best {
                None => true,
                // Earlier position wins; at the same position the longer token
                // (found first in this longest-first list) already won.
                Some((bp, _, _)) => pos < bp,
            };
            if better {
                best = Some((pos, pos + tok.len(), arrow));
            }
        }
    }
    best
}

/// Split `X as Alias` at the ` as ` separator (whitespace-delimited, in any
/// case).
fn split_as(s: &str) -> Option<(&str, &str)> {
    let at = s
        .as_bytes()
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b" as "))?;
    Some((&s[..at], &s[at + 4..]))
}

/// A number as mermaid writes `autonumber`'s: digits with at most two decimals
/// (`10`, `10.1`, `.01`).
fn sequence_number(s: &str) -> Option<f64> {
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let (whole, decimals) = match s.split_once('.') {
        Some((whole, decimals)) if (1..=2).contains(&decimals.len()) => (whole, decimals),
        Some(_) => return None,
        None => (s, ""),
    };
    (digits(whole) && digits(decimals))
        .then(|| s.parse().ok())
        .flatten()
}

/// If `stmt` begins with keyword `kw` followed by whitespace or `:` (or is
/// exactly `kw`), return the remainder (trimmed of a leading separator).
fn keyword<'a>(stmt: &'a str, kw: &str) -> Option<&'a str> {
    let rest = stmt.strip_prefix(kw)?;
    if rest.is_empty() {
        return Some(rest);
    }
    let c = rest.chars().next().unwrap();
    if c.is_whitespace() || c == ':' {
        Some(rest.trim_start())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::SeqEvent;

    fn messages(d: &SequenceDiagram) -> Vec<&SeqMessage> {
        d.events
            .iter()
            .filter_map(|e| match e {
                SeqEvent::Message(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn basic_participants_and_messages() {
        let d = parse("sequenceDiagram\n    Alice->>John: Hello John\n    John-->>Alice: Great!\n")
            .unwrap();
        assert_eq!(d.participants.len(), 2);
        assert_eq!(d.participants[0].id, "Alice");
        assert_eq!(d.participants[1].id, "John");
        let m = messages(&d);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].arrow, SeqArrow::SolidArrow);
        assert_eq!(m[0].text, "Hello John");
        assert_eq!(m[1].arrow, SeqArrow::DottedArrow);
        assert_eq!(m[1].from, 1);
        assert_eq!(m[1].to, 0);
    }

    #[test]
    fn participant_alias_and_declaration_order() {
        let d = parse("sequenceDiagram\nparticipant J as John\nAlice->>J: Hi\n").unwrap();
        // J declared first, so it's index 0; Alice auto-created at index 1.
        assert_eq!(d.participants[0].id, "J");
        assert_eq!(d.participants[0].label, "John");
        assert_eq!(d.participants[1].id, "Alice");
    }

    #[test]
    fn participant_config() {
        let d = parse(concat!(
            "sequenceDiagram\n",
            "participant A@{ \"type\": \"database\" }\n",
            "participant B@{ type: queue, alias: Jobs }\n",
            "actor C@{ \"type\": \"control\", \"alias\": \"Inner\" } AS Outer\n",
            "participant D@{ \"alias\": \"type\" }\n",
            "actor E@{\n  type: entity\n  alias: Lines\n}\n",
            "participant F@{ \"type\": \"actor\" }\n",
        ))
        .unwrap();
        let got: Vec<_> = d
            .participants
            .iter()
            .map(|p| (p.id.as_str(), p.label.as_str(), p.kind))
            .collect();
        assert_eq!(
            got,
            [
                ("A", "A", ParticipantKind::Database),
                ("B", "Jobs", ParticipantKind::Queue),
                ("C", "Outer", ParticipantKind::Control),
                ("D", "type", ParticipantKind::Participant),
                ("E", "Lines", ParticipantKind::Entity),
                ("F", "F", ParticipantKind::Actor),
            ]
        );
    }

    #[test]
    fn wrap_option_and_directives() {
        let wraps = |head: &str| {
            let source = format!(
                "{head}\nsequenceDiagram\nbox Aqua wrap:Group\nparticipant A as nowrap:Ann\nend\n\
                 A->>B:x\nA->>B: wrap: x\nNote over A:nowrap: x\n"
            );
            let crate::ir::Diagram::Sequence(d) = crate::parser::parse(&source).unwrap() else {
                panic!("not a sequence diagram");
            };
            assert_eq!(d.boxes[0].name, "Group");
            assert!(d.boxes[0].wrap);
            assert_eq!(d.participants[0].label, "Ann");
            let mut out = vec![d.participants[0].wrap, d.participants[1].wrap];
            for e in &d.events {
                let (text, wrap) = match e {
                    SeqEvent::Message(m) => (&m.text, m.wrap),
                    SeqEvent::Note(n) => (&n.text, n.wrap),
                    _ => continue,
                };
                assert_eq!(text, "x");
                out.push(wrap);
            }
            out
        };
        assert_eq!(wraps(""), [false, false, false, true, false]);
        for head in [
            "%%{init: {'config': {'wrap': true }}}%%",
            "%%{init: {\"sequence\": {\"wrap\": true}}}%%",
            "%%{wrap}%%",
            "---\nconfig:\n  wrap: true\n---",
        ] {
            assert_eq!(wraps(head), [false, true, true, true, false], "{head}");
        }
    }

    #[test]
    fn mirror_actors_option() {
        let mirror = |path: &str, value: &str| {
            config(&[(path.to_string(), value.to_string())]).mirror_actors
        };
        assert!(config(&[]).mirror_actors);
        assert!(!mirror("config.mirrorActors", "false"));
        assert!(!mirror("sequence.mirrorActors", "false"));
        assert!(!mirror("mirrorActors", "false"));
        assert!(mirror("gantt.mirrorActors", "false"));
    }

    #[test]
    fn declaring_a_participant_again_needs_a_label_to_change_it() {
        let d = parse("sequenceDiagram\nactor A as Ann\nparticipant A\nB->>A: x\nactor B as Bob\n")
            .unwrap();
        let got: Vec<_> = d
            .participants
            .iter()
            .map(|p| (p.label.as_str(), p.kind))
            .collect();
        assert_eq!(
            got,
            [
                ("Ann", ParticipantKind::Actor),
                ("Bob", ParticipantKind::Actor)
            ]
        );
        assert_eq!(d.declared, [0, 1, 1]);
    }

    #[test]
    fn links_and_properties() {
        let d = parse(concat!(
            "sequenceDiagram\n",
            "link A: Wiki @ https://example.com/a@b\n",
            "link A: Home @ https://example.com # comment\n",
            "links A: {\"Wiki\": \"/w\", \"2\": \"/\\u0032\", \"n\": 1}\n",
            "links A: {'Bad': 'json'}\n",
            "link A: Bad @ javascript:alert(1)\n",
            "link A: Part @ /x#35;y\n",
            "properties B: {\"class\": \"svc\", \"n\": 1.5}\n",
            "details C: some-element\n",
        ))
        .unwrap();
        let ids: Vec<&str> = d.participants.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["A", "B", "C"]);
        let links: Vec<(&str, &str)> = d.participants[0]
            .links
            .iter()
            .map(|(l, u)| (l.as_str(), u.as_str()))
            .collect();
        assert_eq!(
            links,
            [
                ("2", "/2"),
                ("Wiki", "/w"),
                ("Home", "https://example.com/"),
                ("Bad", "about:blank"),
                ("Part", "/x#y"),
            ]
        );
        assert_eq!(d.participants[1].class.as_deref(), Some("svc"));
        assert!(d.events.is_empty());
    }

    #[test]
    fn malformed_links() {
        for (text, expected) in [
            ("a@b", ("", "b")),
            ("@b", ("@", "b")),
            ("abc", ("a", "abc")),
            ("", ("", "")),
        ] {
            let (label, url) = split_link(text);
            assert_eq!((label.as_str(), url.as_str()), expected, "{text:?}");
        }
        for text in [
            "",
            "{",
            "{\"a\"}",
            "{\"a\": \"b\",}",
            "{\"a\": \"b\"} x",
            "[]",
        ] {
            assert_eq!(parse_json_object(text), None, "{text:?}");
        }
        assert_eq!(parse_json_object(" {} "), Some(Vec::new()));
    }

    #[test]
    fn properties_with_nested_values() {
        let class = |json: &str| {
            let d = parse(&format!("sequenceDiagram\nproperties A: {json}\n")).unwrap();
            d.participants[0].class.clone()
        };
        for json in [
            r#"{"class": "svc", "tags": ["x", "y"], "o": {"k": 1}}"#,
            r#"{"tags": ["]", "a, }", {"class": "no"}, [], [1, null]], "class": "svc"}"#,
            r#"{"o": {"class": "no", "s": "}\"{"}, "e": {}, "class" : "svc" }"#,
        ] {
            assert_eq!(class(json).as_deref(), Some("svc"), "{json}");
        }
        let deep = format!(r#"{{"class": "svc", "a": {}"#, "[".repeat(100_000));
        for json in [
            r#"{"class": "svc", "tags": ["x",]}"#,
            r#"{"class": "svc", "tags": ["x"}"#,
            r#"{"class": "svc", "o": {"k"}}"#,
            r#"{"class": "svc", "o": {"k": 1}"#,
            r#"{"class": "svc", "n": -inf}"#,
            &deep,
        ] {
            assert_eq!(class(json), None, "{:.60}", json);
        }
    }

    #[test]
    fn accessibility_text() {
        let d = parse(concat!(
            "sequenceDiagram\naccTitle : A #lt; B\n",
            "accDescr {\n  one\n    two\n}\nA->>B: x\n",
        ))
        .unwrap();
        assert_eq!(d.acc_title.as_deref(), Some("A < B"));
        assert_eq!(d.acc_descr.as_deref(), Some("one\ntwo"));
        assert_eq!(d.events.len(), 1);
        let d = parse("sequenceDiagram\naccTitle:\naccDescr: d\n").unwrap();
        assert_eq!(d.acc_title, None);
        assert_eq!(d.acc_descr.as_deref(), Some("d"));
    }

    #[test]
    fn arrow_variants() {
        let d = parse(
            "sequenceDiagram\nA->>B: a\nA-->>B: b\nA->B: c\nA-->B: d\nA-xB: e\nA--xB: f\nA-)B: g\nA--)B: h\n",
        )
        .unwrap();
        let got: Vec<SeqArrow> = messages(&d).iter().map(|m| m.arrow).collect();
        assert_eq!(
            got,
            vec![
                SeqArrow::SolidArrow,
                SeqArrow::DottedArrow,
                SeqArrow::SolidOpen,
                SeqArrow::DottedOpen,
                SeqArrow::SolidCross,
                SeqArrow::DottedCross,
                SeqArrow::SolidPoint,
                SeqArrow::DottedPoint,
            ]
        );
    }

    #[test]
    fn activation_suffix() {
        let d = parse("sequenceDiagram\nAlice->>+John: hi\nJohn-->>-Alice: bye\n").unwrap();
        let m = messages(&d);
        assert!(m[0].activate && !m[0].deactivate);
        assert!(m[1].deactivate && !m[1].activate);
    }

    #[test]
    fn central_connections() {
        let d = parse(
            "sequenceDiagram\nA ()->>() B: a\nA->>()B: b\nB()-->>A: c\nA()--)()B: d\nA()<<-->>()B\nA->>B: f()\n",
        )
        .unwrap();
        let ids: Vec<&str> = d.participants.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["A", "B"]);
        let got: Vec<_> = messages(&d)
            .iter()
            .map(|m| (m.arrow, m.central_from, m.central_to))
            .collect();
        assert_eq!(
            got,
            vec![
                (SeqArrow::SolidArrow, true, true),
                (SeqArrow::SolidArrow, false, true),
                (SeqArrow::DottedArrow, true, false),
                (SeqArrow::DottedPoint, true, true),
                (SeqArrow::BiDotted, true, true),
                (SeqArrow::SolidArrow, false, false),
            ]
        );
    }

    #[test]
    fn note_and_title_and_autonumber() {
        let d = parse(
            "sequenceDiagram\ntitle: My Seq\nautonumber\nNote over Alice,Bob: hello\nAlice->>Bob: hi\n",
        )
        .unwrap();
        assert_eq!(d.title.as_deref(), Some("My Seq"));
        assert!(matches!(
            d.events[0],
            SeqEvent::Autonumber {
                visible: true,
                start: None,
                step: None
            }
        ));
        let note = d.events.iter().find_map(|e| match e {
            SeqEvent::Note(n) => Some(n),
            _ => None,
        });
        assert!(note.is_some());
        assert_eq!(note.unwrap().actors.len(), 2);
    }

    #[test]
    fn autonumber_arguments() {
        for (args, expected) in [
            ("", (true, None, None)),
            ("off", (false, None, None)),
            ("5", (true, Some(5.0), Some(1.0))),
            ("10.1 .01", (true, Some(10.1), Some(0.01))),
            ("0 0", (true, Some(0.0), Some(0.0))),
            ("inf", (true, None, None)),
            ("1.234", (true, None, None)),
            ("-1", (true, None, None)),
        ] {
            let d = parse(&format!("sequenceDiagram\nautonumber {args}\n")).unwrap();
            let (visible, start, step) = expected;
            let expected = SeqEvent::Autonumber {
                visible,
                start,
                step,
            };
            assert_eq!(d.events, [expected], "autonumber {args}");
        }
    }

    #[test]
    fn blocks() {
        let d = parse("sequenceDiagram\nloop every day\nA->>B: x\nend\n").unwrap();
        assert!(
            matches!(&d.events[0], SeqEvent::Block(BlockBoundary::LoopStart(l)) if l == "every day")
        );
        assert!(matches!(
            d.events.last(),
            Some(SeqEvent::Block(BlockBoundary::LoopEnd))
        ));
    }

    #[test]
    fn critical_break_and_par_over_blocks() {
        let d = parse(
            "sequenceDiagram\ncritical wrap: a\noption b\nend\nbreak c\nend\npar_over d\nend\n",
        )
        .unwrap();
        let blocks: Vec<_> = d
            .events
            .iter()
            .filter_map(|e| match e {
                SeqEvent::Block(b) => Some(b.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            blocks,
            [
                BlockBoundary::CriticalStart("a".into()),
                BlockBoundary::CriticalOption("b".into()),
                BlockBoundary::LoopEnd,
                BlockBoundary::BreakStart("c".into()),
                BlockBoundary::LoopEnd,
                BlockBoundary::ParStart("d".into()),
                BlockBoundary::LoopEnd,
            ]
        );
    }
}
