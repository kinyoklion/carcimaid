//! Nested diagram configuration, read from the frontmatter's `config:` block
//! and from `%%{init: …}%%` directives.
//!
//! Most diagram types only need a few scalar keys and scan for them line by
//! line (see the helpers in [`super`]). Some, like `xyChart`, nest options
//! (`xyChart.xAxis.labelFontSize`, `themeVariables.xyChart.titleColor`), so
//! this reads both sources into flat `dotted.path → value` entries. It is not
//! a full YAML or JSON parser: block mappings with scalar values, and JSON
//! objects (quoted or bare keys, either quote style) are enough for mermaid
//! configuration.

use crate::ir::{Look, Theme, Theming};

/// The configuration entries of `source`, as `(dotted path, scalar)` pairs:
/// frontmatter `config:` entries first (without the `config.` prefix), then
/// init-directive entries, so a later entry for the same path wins.
pub(crate) fn entries(source: &str) -> Vec<(String, String)> {
    let mut out = frontmatter_entries(source);
    for d in init_directives(source) {
        // `%%{wrap}%%` is short for the option of that name.
        if d.trim_matches(['{', '}']).trim() == "wrap" {
            out.push(("wrap".to_string(), "true".to_string()));
            continue;
        }
        let mut p = JsonParser {
            s: d.as_bytes(),
            pos: 0,
        };
        let mut obj = Vec::new();
        if p.value(String::new(), &mut obj).is_some() {
            for (k, v) in obj {
                // `%%{init: {...}}%%` and `%%{initialize: {...}}%%` carry the
                // config; other directive keys (`wrap`, …) are not config.
                for prefix in ["init.", "initialize."] {
                    if let Some(rest) = k.strip_prefix(prefix) {
                        out.push((rest.to_string(), v.clone()));
                    }
                }
            }
        }
    }
    out
}

/// The last value for `path` in `entries`.
pub(crate) fn get<'a>(entries: &'a [(String, String)], path: &str) -> Option<&'a str> {
    entries
        .iter()
        .rev()
        .find(|(k, _)| k == path)
        .map(|(_, v)| v.as_str())
}

/// What the configuration says about a diagram's appearance.
pub(crate) fn theming(entries: &[(String, String)]) -> Theming {
    let theme = get(entries, "theme").and_then(Theme::from_name);
    Theming {
        theme: theme.unwrap_or_default(),
        explicit: theme.is_some(),
        variables: theme_variables(entries),
        look: match get(entries, "look") {
            Some("handDrawn") => Look::HandDrawn,
            Some("neo") => Look::Neo,
            _ => Look::Classic,
        },
        css: get(entries, "themeCSS")
            .filter(|v| is_safe(v))
            .map(str::to_string),
    }
}

/// Whether mermaid's `sanitize` keeps a value.
fn is_safe(v: &str) -> bool {
    !v.contains(['<', '>']) && !v.contains("url(data:")
}

/// The `themeVariables` entries, as mermaid's `sanitizeDirective` leaves
/// them: a value with a character outside a small set (a `-`, say) becomes
/// empty, one with `<` or `>` and a name mermaid does not know are dropped. A
/// top-level `fontFamily` stands in for a missing `themeVariables.fontFamily`,
/// and is also given as `rootFontFamily`, for the stylesheet's `:root`.
fn theme_variables(entries: &[(String, String)]) -> Vec<(String, String)> {
    // Variables the theme classes and stylesheets use that are missing from
    // mermaid's default configuration, which is where it takes the names it
    // accepts from.
    const UNKNOWN: [&str; 37] = [
        "actor0",
        "actor1",
        "actor2",
        "actor3",
        "actor4",
        "actor5",
        "blockFillColor",
        "blockStrokeColor",
        "blockStrokeWidth",
        "branchLabelColor",
        "byteFontSize",
        "commitLineColor",
        "contrast",
        "critical",
        "darkTextColor",
        "done",
        "endByteColor",
        "erEdgeLabelBackground",
        "faceColor",
        "filterColor",
        "gitDarkMode",
        "leafFillColor",
        "leafStrokeColor",
        "leafStrokeWidth",
        "mainContrastColor",
        "nodeShadow",
        "nodeTextColor",
        "requirementEdgeLabelBackground",
        "rootLabelColor",
        "sectionFillColor",
        "sectionStrokeColor",
        "sectionStrokeWidth",
        "startByteColor",
        "stateBorder",
        "stateEdgeLabelBackground",
        "text",
        "valueColor",
    ];
    let clean = |v: &str| {
        let allowed = |c: char| c.is_ascii_alphanumeric() || " \"#%(),.;".contains(c);
        if v.chars().all(allowed) {
            v.trim().to_string()
        } else {
            String::new()
        }
    };
    let mut out: Vec<(String, String)> = Vec::new();
    for (k, v) in entries {
        let Some(name) = k.strip_prefix("themeVariables.") else {
            continue;
        };
        // `rootFontFamily` is ours (see above).
        let known = |n: &str| !UNKNOWN.contains(&n) && n != "rootFontFamily";
        if !name.split('.').all(known) || !is_safe(v) {
            continue;
        }
        // Only the variables themselves are checked, not those in objects.
        let value = if name.contains('.') {
            v.trim().to_string()
        } else {
            clean(v)
        };
        // A number, as JavaScript prints it.
        let value = match value.parse::<f64>() {
            Ok(n) if value.starts_with(|c: char| c.is_ascii_digit() || c == '.') => {
                crate::layout::xychart::js_num(n)
            }
            _ => value,
        };
        out.retain(|(n, _)| n != name);
        out.push((name.to_string(), value));
    }
    // mermaid fills this one in after its checks, so here a `-` is fine.
    let font = get(entries, "fontFamily")
        .filter(|v| !v.is_empty() && is_safe(v) && !v.contains(['{', '}']));
    if let Some(font) = font {
        if !out.iter().any(|(n, v)| n == "fontFamily" && !v.is_empty()) {
            out.retain(|(n, _)| n != "fontFamily");
            out.push(("fontFamily".to_string(), font.to_string()));
        }
        out.push(("rootFontFamily".to_string(), font.to_string()));
    }
    out
}

/// Frontmatter `config:` entries. Indentation decides nesting; a `key:` with
/// no value opens a mapping.
fn frontmatter_entries(source: &str) -> Vec<(String, String)> {
    let mut lines = source
        .lines()
        .skip_while(|l| l.trim().is_empty())
        .peekable();
    let mut out = Vec::new();
    if lines.next().map(str::trim) != Some("---") {
        return out;
    }
    // (indent, key) of the open mappings.
    let mut stack: Vec<(usize, String)> = Vec::new();
    while let Some(l) = lines.next() {
        if l.trim() == "---" {
            break;
        }
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let indent = l.len() - l.trim_start().len();
        let Some(colon) = t.find(':') else { continue };
        let key = t[..colon].trim().trim_matches(['"', '\'']).to_string();
        let value = t[colon + 1..].trim();
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        let path: Vec<&str> = stack
            .iter()
            .map(|(_, k)| k.as_str())
            .chain(std::iter::once(key.as_str()))
            .collect();
        let path = path.join(".");
        if value.is_empty() {
            stack.push((indent, key));
            continue;
        }
        if let Some(style) = value.strip_prefix(['|', '>']) {
            if style.chars().all(|c| matches!(c, '-' | '+' | '1'..='9')) {
                // A block scalar: the lines indented further.
                let mut text = String::new();
                let inside =
                    |l: &&str| l.trim().is_empty() || l.len() - l.trim_start().len() > indent;
                while let Some(l) = lines.next_if(inside) {
                    text.push_str(l.trim());
                    text.push(if value.starts_with('|') { '\n' } else { ' ' });
                }
                if let Some(p) = path.strip_prefix("config.") {
                    out.push((p.to_string(), text.trim_end().to_string()));
                }
                continue;
            }
        }
        if value.starts_with('{') {
            // A flow mapping (`themeVariables: {primaryColor: "#fff"}`), which
            // may run over several lines.
            let mut text = String::new();
            let mut open = flow_line(value, &mut text);
            while open > 0 {
                let Some(l) = lines.next_if(|l| l.trim() != "---") else {
                    break;
                };
                text.push('\n');
                open += flow_line(l, &mut text);
            }
            let mut p = JsonParser {
                s: text.as_bytes(),
                pos: 0,
            };
            let mut flow = Vec::new();
            if p.value(path.clone(), &mut flow).is_some() {
                out.extend(
                    flow.into_iter()
                        .filter_map(|(k, v)| Some((k.strip_prefix("config.")?.to_string(), v))),
                );
                continue;
            }
        }
        if let Some(p) = path.strip_prefix("config.") {
            out.push((p.to_string(), unquote(strip_comment(value))));
        }
    }
    out
}

/// Append a line of a flow mapping to `out`, without its comment, and return how
/// many more brackets it opens than it closes.
fn flow_line(line: &str, out: &mut String) -> i32 {
    let mut open = 0;
    let mut quote = None;
    let mut before = ' ';
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some('"') if c == '\\' => {
                out.push(c);
                out.extend(chars.next());
                continue;
            }
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '#' if before.is_whitespace() => break,
                '"' | '\'' => quote = Some(c),
                '{' | '[' => open += 1,
                '}' | ']' => open -= 1,
                _ => {}
            },
        }
        out.push(c);
        before = c;
    }
    open
}

/// A frontmatter value without the comment after it. A quoted one ends at its
/// closing quote, so a `#` inside the quotes is part of it.
fn strip_comment(v: &str) -> &str {
    if let Some(quote) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let mut chars = v.char_indices().skip(1).peekable();
        while let Some((i, c)) = chars.next() {
            if c == '\\' && quote == '"' {
                chars.next();
            } else if c == quote {
                // `''` is a quote within a single-quoted value.
                if quote == '\'' && chars.next_if(|(_, c)| *c == quote).is_some() {
                    continue;
                }
                return &v[..=i];
            }
        }
        return v;
    }
    match v.find(" #") {
        Some(i) => v[..i].trim_end(),
        None => v,
    }
}

fn unquote(v: &str) -> String {
    let b = v.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        return v[1..v.len() - 1].to_string();
    }
    v.to_string()
}

/// The bodies of the `%%{ … }%%` directives, wrapped in braces so each is a
/// JSON-ish object (`{init: {...}}`).
fn init_directives(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(i) = rest.find("%%{") {
        let after = &rest[i + 3..];
        let Some(j) = after.find("}%%") else { break };
        out.push(format!("{{{}}}", &after[..j]));
        rest = &after[j + 3..];
    }
    out
}

/// A forgiving JSON reader that flattens objects into dotted paths.
struct JsonParser<'a> {
    s: &'a [u8],
    pos: usize,
}

impl JsonParser<'_> {
    fn ws(&mut self) {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    /// Read a value at `path`, pushing its scalars into `out`.
    fn value(&mut self, path: String, out: &mut Vec<(String, String)>) -> Option<()> {
        self.ws();
        match self.peek()? {
            b'{' => {
                self.pos += 1;
                loop {
                    self.ws();
                    match self.peek()? {
                        b'}' => {
                            self.pos += 1;
                            return Some(());
                        }
                        b',' => {
                            self.pos += 1;
                            continue;
                        }
                        _ => {}
                    }
                    let key = self.key()?;
                    self.ws();
                    if self.peek()? != b':' {
                        return None;
                    }
                    self.pos += 1;
                    let p = if path.is_empty() {
                        key
                    } else {
                        format!("{path}.{key}")
                    };
                    self.value(p, out)?;
                }
            }
            b'[' => {
                self.pos += 1;
                let mut i = 0;
                loop {
                    self.ws();
                    match self.peek()? {
                        b']' => {
                            self.pos += 1;
                            return Some(());
                        }
                        b',' => {
                            self.pos += 1;
                            continue;
                        }
                        _ => {}
                    }
                    self.value(format!("{path}.{i}"), out)?;
                    i += 1;
                }
            }
            b'"' | b'\'' => {
                let v = self.string()?;
                out.push((path, v));
                Some(())
            }
            _ => {
                let start = self.pos;
                while self.pos < self.s.len() && !matches!(self.s[self.pos], b',' | b'}' | b']') {
                    self.pos += 1;
                }
                let v = std::str::from_utf8(&self.s[start..self.pos]).ok()?.trim();
                out.push((path, v.to_string()));
                Some(())
            }
        }
    }

    fn key(&mut self) -> Option<String> {
        match self.peek()? {
            b'"' | b'\'' => self.string(),
            _ => {
                let start = self.pos;
                while self.pos < self.s.len()
                    && (self.s[self.pos].is_ascii_alphanumeric()
                        || matches!(self.s[self.pos], b'_' | b'$' | b'-'))
                {
                    self.pos += 1;
                }
                (self.pos > start)
                    .then(|| String::from_utf8_lossy(&self.s[start..self.pos]).into_owned())
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        let q = self.peek()?;
        self.pos += 1;
        let mut v = Vec::new();
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == q {
                return Some(String::from_utf8_lossy(&v).into_owned());
            }
            if c == b'\\' {
                let e = self.peek()?;
                self.pos += 1;
                v.push(match e {
                    b'n' => b'\n',
                    b't' => b'\t',
                    other => other,
                });
                continue;
            }
            v.push(c);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_frontmatter() {
        let src = "---\nconfig:\n  theme: dark\n  xyChart:\n    width: 200\n    xAxis:\n      showLabel: false\n  themeVariables:\n    xyChart:\n      titleColor: \"#ff0000\"\n---\nxychart\n";
        let e = entries(src);
        assert_eq!(get(&e, "theme"), Some("dark"));
        assert_eq!(get(&e, "xyChart.width"), Some("200"));
        assert_eq!(get(&e, "xyChart.xAxis.showLabel"), Some("false"));
        assert_eq!(
            get(&e, "themeVariables.xyChart.titleColor"),
            Some("#ff0000")
        );
    }

    #[test]
    fn quoted_values_end_at_their_quote() {
        for (value, want) in [
            (r##""#ff0000" # brand red"##, "#ff0000"),
            ("'#0f0'  # it's green", "#0f0"),
            (r##""#00f"# no space"##, "#00f"),
            (r##""a # b""##, "a # b"),
            (r##"'say "x" # y' # "z""##, r##"say "x" # y"##),
            ("24px # big", "24px"),
        ] {
            let src = format!("---\nconfig:\n  themeVariables:\n    x: {value}\n---\nflowchart\n");
            let e = entries(&src);
            assert_eq!(get(&e, "themeVariables.x"), Some(want), "{value}");
        }
    }

    #[test]
    fn reads_init_directives() {
        let src = "%%{init: {\"xyChart\": {\"width\": 1000, \"xAxis\": {\"labelFontSize\": \"20\"}}, 'theme': 'forest'}}%%\nxychart\n";
        let e = entries(src);
        assert_eq!(get(&e, "xyChart.width"), Some("1000"));
        assert_eq!(get(&e, "xyChart.xAxis.labelFontSize"), Some("20"));
        assert_eq!(get(&e, "theme"), Some("forest"));
    }

    #[test]
    fn reads_flow_mappings() {
        let src = "---\nconfig:\n  theme: base\n  themeVariables: {primaryColor: \"#ff0000\", fontSize: 12px}\n---\nflowchart\n";
        let e = entries(src);
        assert_eq!(get(&e, "themeVariables.primaryColor"), Some("#ff0000"));
        assert_eq!(get(&e, "themeVariables.fontSize"), Some("12px"));
        // Over several lines, with comments.
        let src = "---\nconfig:\n  themeVariables: { # colours\n    primaryColor: '#ff0000', # it's red {\n    fontSize: \"24px\"\n  }\n  theme: base\n---\nflowchart\n";
        let e = entries(src);
        assert_eq!(get(&e, "themeVariables.primaryColor"), Some("#ff0000"));
        assert_eq!(get(&e, "themeVariables.fontSize"), Some("24px"));
        assert_eq!(get(&e, "theme"), Some("base"));
        // One that is never closed ends with the frontmatter.
        let e = entries("---\nconfig:\n  themeVariables: {\n    fontSize: 1px\n---\ntheme: dark\n");
        assert_eq!(get(&e, "theme"), None);
        let e = entries("---\nconfig: {theme: dark}\n---\nflowchart\n");
        assert_eq!(get(&e, "theme"), Some("dark"));
    }

    #[test]
    fn sanitises_theme_variables() {
        let e = |k: &str, v: &str| (k.to_string(), v.to_string());
        let vars = theme_variables(&[
            e("themeVariables.primaryColor", "#fff"),
            e("themeVariables.primaryColor", "rgb(1, 2, 3)"),
            e("themeVariables.fontFamily", "Open Sans, sans-serif"),
            e("themeVariables.lineColor", "red</style>"),
            e("themeVariables.contrast", "red"),
            e("themeVariables.xyChart.titleColor", "red"),
            e("themeVariables.packet.startByteColor", "red"),
        ]);
        assert_eq!(
            vars,
            [
                e("primaryColor", "rgb(1, 2, 3)"),
                e("fontFamily", ""),
                e("xyChart.titleColor", "red"),
            ]
        );
        assert_eq!(
            theme_variables(&[e("fontFamily", "Open Sans, sans-serif")]),
            [
                e("fontFamily", "Open Sans, sans-serif"),
                e("rootFontFamily", "Open Sans, sans-serif")
            ]
        );
    }

    #[test]
    fn reads_the_appearance() {
        let t = theming(&entries(
            "---\nconfig:\n  theme: redux-dark\n  look: neo\n  themeCSS: |\n    .a { fill: red }\n    .b { fill: blue }\n---\nx",
        ));
        assert_eq!(
            (t.theme, t.explicit, t.look),
            (Theme::ReduxDark, true, Look::Neo)
        );
        assert_eq!(
            t.css.as_deref(),
            Some(".a { fill: red }\n.b { fill: blue }")
        );
        let t = theming(&entries(
            "---\nconfig:\n  theme: nope\n  themeCSS: 'a > b {}'\n---\nx",
        ));
        assert_eq!(t, Theming::default());
    }
}
