//! Stylesheets the way mermaid's CSS preprocessor (stylis) writes them:
//! filling in the templates of `resources/style`, and scoping a diagram's own
//! `themeCSS` to its `<svg>`.

use super::expr::{at_index, truthy};
use crate::color::css_serialize;

/// The selector everything is scoped to.
const ROOT: &str = "#my-svg";

/// How deep the rules of a `themeCSS` may nest.
const MAX_DEPTH: usize = 32;

/// How many bytes of selectors a `themeCSS` may expand to. Nested rules
/// multiply theirs, so a short text could otherwise fill the memory.
const MAX_SELECTORS: usize = 1 << 20;

/// Append `template` to `out` with its `${…}` filled in by `eval`.
///
/// `${expression}` is a value; a declaration whose value comes out empty is
/// left out, and so is a rule left without any. `${if expression}…${else}…${end}`
/// chooses, and `${each 12}…${end}` (or `${each 1 12}`) repeats what is between
/// with `#` standing for the index in its expressions.
pub(super) fn fill_in(template: &str, eval: &dyn Fn(&str) -> Option<String>, out: &mut String) {
    let mut rest = template;
    while let Some(i) = rest.find("${") {
        push(&rest[..i], out);
        let (marker, after) = rest[i + 2..]
            .split_once('}')
            .unwrap_or((&rest[i + 2..], ""));
        rest = after;
        if let Some(range) = marker.strip_prefix("each ") {
            let (body, _, after) = block(rest);
            rest = after;
            let (from, to) = range.split_once(' ').unwrap_or(("0", range));
            for n in from.parse().unwrap_or(0)..to.parse().unwrap_or(0) {
                fill_in(body, &|e| eval(&at_index(e, n)), out);
            }
        } else if let Some(condition) = marker.strip_prefix("if ") {
            let (yes, no, after) = block(rest);
            rest = after;
            let holds = eval(condition).is_some_and(|v| truthy(&v));
            fill_in(if holds { yes } else { no }, eval, out);
        } else {
            // As JavaScript prints it.
            let value = eval(marker).unwrap_or_else(|| "undefined".to_string());
            // What follows a `;` would be a declaration of its own.
            let value = value.split(';').next().unwrap_or("");
            let value = tighten_commas(value);
            if value.is_empty() {
                let start = out.rfind(['{', ';', '}']).map_or(0, |p| p + 1);
                out.truncate(start);
                let skip = rest.find(['}', ';']).unwrap_or(rest.len());
                rest = rest[skip..].strip_prefix(';').unwrap_or(&rest[skip..]);
            } else {
                out.push_str(&value);
            }
        }
    }
    push(rest, out);
}

/// Append `text`; where it closes a rule that has no declarations, the rule
/// goes instead.
fn push(text: &str, out: &mut String) {
    match text.strip_prefix('}') {
        Some(after) if out.ends_with('{') => {
            let end = out.len() - 1;
            let start = out[..end].rfind(['{', '}']).map_or(0, |p| p + 1);
            out.truncate(start);
            out.push_str(after);
        }
        _ => out.push_str(text),
    }
}

/// Split what follows an `${if …}` or `${each …}` into its body, the part
/// after its `${else}`, and what follows its `${end}`.
fn block(s: &str) -> (&str, &str, &str) {
    let (mut depth, mut at, mut other) = (0, 0, None);
    while let Some(i) = s[at..].find("${") {
        let start = at + i;
        let marker = &s[start + 2..];
        at = start + 2;
        if marker.starts_with("if ") || marker.starts_with("each ") {
            depth += 1;
        } else if marker.starts_with("else}") && depth == 0 {
            other = Some(start);
        } else if marker.starts_with("end}") {
            if depth == 0 {
                let after = &s[start + "${end}".len()..];
                return match other {
                    Some(o) => (&s[..o], &s[o + "${else}".len()..start], after),
                    None => (&s[..start], "", after),
                };
            }
            depth -= 1;
        }
    }
    debug_assert!(false, "a block without an end");
    (s, "", "")
}

/// `a, b(c, d)` as stylis writes it: `a,b(c, d)`.
fn tighten_commas(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut depth = 0;
    let mut after_comma = false;
    for c in v.trim().chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ' ' if after_comma && depth == 0 => continue,
            _ => {}
        }
        after_comma = c == ',';
        out.push(c);
    }
    out
}

/// The rules of a diagram's `themeCSS`, each limited to the diagram.
///
/// mermaid has the browser parse them first, which this only imitates as far
/// as it changes what is written: colours, quotes and spacing. A declaration
/// the browser would drop as invalid stays here, for the viewer to drop.
/// Nothing is left of a text beyond [`MAX_DEPTH`] or [`MAX_SELECTORS`].
pub(super) fn scope(source: &str) -> String {
    let mut out = String::new();
    // mermaid replaces a text whose braces do not match with nothing.
    let mut depth = 0i32;
    for c in source.chars() {
        depth += i32::from(c == '{') - i32::from(c == '}');
        if depth < 0 || depth > MAX_DEPTH as i32 {
            return out;
        }
    }
    if depth == 0 {
        let mut room = MAX_SELECTORS;
        let root = [ROOT.to_string()];
        if rules(&without_comments(source), &root, 0, &mut room, &mut out).is_none() {
            out.clear();
        }
    }
    out
}

fn without_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        out.push(' ');
        rest = rest[i + 2..].split_once("*/").map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out
}

/// The byte offset of the first of `stops` in `s` outside quotes, parentheses
/// and square brackets.
fn find_outside(s: &str, stops: &[char]) -> Option<usize> {
    let (mut quote, mut depth, mut escaped) = (None, 0, false);
    for (i, c) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, c) {
            (_, '\\') => escaped = true,
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, _) if depth == 0 && stops.contains(&c) => return Some(i),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            _ => {}
        }
    }
    None
}

fn split_outside(s: &str, at: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = s;
    while let Some(i) = find_outside(rest, &[at]) {
        parts.push(&rest[..i]);
        rest = &rest[i + at.len_utf8()..];
    }
    parts.push(rest);
    parts
}

/// The text up to the brace that closes the block `s` starts in, and the rest.
fn braces(s: &str) -> (&str, &str) {
    let mut depth = 1;
    let mut at = 0;
    while let Some(i) = find_outside(&s[at..], &['{', '}']) {
        let here = at + i;
        depth += if s[here..].starts_with('{') { 1 } else { -1 };
        if depth == 0 {
            return (&s[..here], &s[here + 1..]);
        }
        at = here + 1;
    }
    (s, "")
}

/// Take `bytes` of the `room` left for selectors, if there is that much.
fn spend(room: &mut usize, bytes: usize) -> Option<()> {
    *room = room.checked_sub(bytes)?;
    Some(())
}

/// Append the rules of a block, with the declarations it holds itself first.
/// `None` if they nest too deep or their selectors take more than `room`.
fn rules(
    source: &str,
    parents: &[String],
    depth: usize,
    room: &mut usize,
    out: &mut String,
) -> Option<()> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut own = String::new();
    let mut nested = String::new();
    let mut rest = source;
    while let Some(i) = find_outside(rest, &['{', ';']) {
        let prelude = rest[..i].trim();
        let opens = rest[i..].starts_with('{');
        rest = &rest[i + 1..];
        if !opens {
            own.push_str(&declaration(prelude));
            continue;
        }
        let (body, after) = braces(rest);
        rest = after;
        let Some(at_rule) = prelude.strip_prefix('@') else {
            let mut selectors = Vec::new();
            let own: Vec<String> = split_outside(prelude, ',')
                .into_iter()
                .map(selector)
                .collect();
            for parent in parents {
                for s in &own {
                    let repeats = s.matches('&').count().max(1);
                    spend(room, s.len() + repeats * parent.len())?;
                    selectors.push(if s.contains('&') {
                        s.replace('&', parent)
                    } else {
                        format!("{parent} {s}")
                    });
                }
            }
            rules(body, &selectors, depth + 1, room, &mut nested)?;
            continue;
        };
        let (name, query) = at_rule
            .split_once(|c: char| c.is_whitespace() || c == '(')
            .map_or((at_rule, ""), |(n, _)| (n, at_rule[n.len()..].trim()));
        let mut inner = String::new();
        match name {
            "keyframes" => {
                let mut frames = body;
                while let Some((stops, after)) = frames.split_once('{') {
                    let (body, after) = braces(after);
                    let declarations: String = body.split(';').map(declaration).collect();
                    let stops: Vec<&str> = stops
                        .split(',')
                        .map(|s| match s.trim() {
                            "from" => "0%",
                            "to" => "100%",
                            s => s,
                        })
                        .collect();
                    inner.push_str(&format!("{}{{{declarations}}}", stops.join(",")));
                    frames = after;
                }
            }
            "media" | "supports" | "layer" | "scope" | "container" | "starting-style" => {
                rules(body, parents, depth + 1, room, &mut inner)?;
            }
            // The others cannot be limited to the diagram.
            _ => {}
        }
        if !inner.is_empty() {
            let space = if query.is_empty() { "" } else { " " };
            nested.push_str(&format!("@{name}{space}{query}{{{inner}}}"));
        }
    }
    own.push_str(&declaration(rest));
    // Declarations outside any rule belong to none.
    if !own.is_empty() && parents != [ROOT] {
        spend(room, parents.iter().map(|p| p.len() + 1).sum())?;
        out.push_str(&format!("{}{{{own}}}", parents.join(",")));
    }
    out.push_str(&nested);
    Some(())
}

/// `a > b  .c` as `a>b .c`.
fn selector(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s.trim();
    while let Some(i) = find_outside(rest, &[' ', '\n', '\t', '\r', '>', '+', '~']) {
        out.push_str(&rest[..i]);
        let after = rest[i..].trim_start();
        rest = match after.chars().next() {
            Some(c @ ('>' | '+' | '~')) => {
                out.push(c);
                after[1..].trim_start()
            }
            _ => {
                out.push(' ');
                after
            }
        };
    }
    out.push_str(rest);
    out
}

/// A declaration as the browser writes it back, or nothing if it is not one.
fn declaration(s: &str) -> String {
    let Some((name, value)) = s.split_once(':') else {
        return String::new();
    };
    let name = name.trim();
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let (value, important) = match value.trim().rsplit_once('!') {
        Some((v, i)) if i.trim().eq_ignore_ascii_case("important") => (v.trim(), "!important"),
        _ => (value.trim(), ""),
    };
    if name.is_empty() || !name.chars().all(is_name) || value.is_empty() {
        return String::new();
    }
    if name.starts_with("--") {
        return format!("{name}:{value}{important};");
    }
    let mut words = Vec::new();
    for list in split_outside(value, ',') {
        let items: Vec<String> = split_outside(list.trim(), ' ')
            .into_iter()
            .filter(|w| !w.is_empty())
            .map(word)
            .collect();
        words.push(items.join(" "));
    }
    let name = name.to_ascii_lowercase();
    format!("{name}:{}{important};", words.join(","))
}

/// One word of a value: colours become `rgb(…)`, quotes double, and a number
/// starting with its point gets a zero.
fn word(w: &str) -> String {
    let lower = w.to_ascii_lowercase();
    if w.starts_with('#') || ["rgb", "hsl"].iter().any(|f| lower.starts_with(f)) {
        return css_serialize(w);
    }
    if let Some(inner) = w.strip_prefix('\'').and_then(|w| w.strip_suffix('\'')) {
        if !inner.contains('"') {
            return format!("\"{inner}\"");
        }
    }
    let target = w.strip_prefix("url(").and_then(|u| u.strip_suffix(')'));
    if let Some(target) = target.filter(|t| !t.starts_with('"')) {
        return format!("url(\"{}\")", target.trim_matches('\''));
    }
    if w.starts_with('.') {
        return format!("0{w}");
    }
    w.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_templates() {
        let eval = |e: &str| match e {
            "font" => Some("a, b(c, d)".to_string()),
            "empty" => Some(String::new()),
            "yes" => Some("1".to_string()),
            "c1" => Some("one".to_string()),
            "c2" => Some("two".to_string()),
            _ => None,
        };
        for (template, want) in [
            ("a{b:${font};c:1;}", "a{b:a,b(c, d);c:1;}"),
            ("a{b:${empty}!important;c:1;}d{e:f;}", "a{c:1;}d{e:f;}"),
            ("a{b:1;}c{d:${empty};}e{f:1;}", "a{b:1;}e{f:1;}"),
            ("a{b:${nope};}", "a{b:undefined;}"),
            ("${each 1 3}.x${c#}{}${end}y", ".xone{}.xtwo{}y"),
            ("${if yes}A${if nope}B${else}C${end}${else}D${end}E", "ACE"),
        ] {
            let mut out = String::new();
            fill_in(template, &eval, &mut out);
            assert_eq!(out, want, "{template}");
        }
    }

    /// What mermaid 11.15.0 in Chromium makes of the same `themeCSS`.
    #[test]
    fn scopes_rules() {
        for (css, want) in [
            (
                ".node rect { fill: red; stroke:#FF0000 !important }",
                "#my-svg .node rect{fill:red;stroke:rgb(255, 0, 0)!important;}",
            ),
            (
                ".a,.b>c{color:rgba(1,2,3,.5);font-family:'Fira Code',monospace}",
                r#"#my-svg .a,#my-svg .b>c{color:rgba(1, 2, 3, 0.5);font-family:"Fira Code",monospace;}"#,
            ),
            (
                "@media (min-width: 100px){ .node rect{fill:#abc} g{opacity:.5} }",
                "@media (min-width: 100px){#my-svg .node rect{fill:rgb(170, 187, 204);}#my-svg g{opacity:0.5;}}",
            ),
            ("@import url('x.css'); .x{fill:blue}", "#my-svg .x{fill:blue;}"),
            (".a{} .b{fill:red}", "#my-svg .b{fill:red;}"),
            (
                "@keyframes k{from{opacity:0}50%{opacity:.5}to{opacity:1}}",
                "@keyframes k{0%{opacity:0;}50%{opacity:0.5;}100%{opacity:1;}}",
            ),
            (
                "/* x */ #foo .bar::before{content:\"x;\"}",
                r##"#my-svg #foo .bar::before{content:"x;";}"##,
            ),
            (
                ".a:not(.b) , .c + .d ~ .e {fill:red}",
                "#my-svg .a:not(.b),#my-svg .c+.d~.e{fill:red;}",
            ),
            ("@font-face{font-family:x} .z{fill:red}", "#my-svg .z{fill:red;}"),
            (".a{ fill: blue; .b{fill:red} }", "#my-svg .a{fill:blue;}#my-svg .a .b{fill:red;}"),
            (
                "g { stroke-dasharray: 5, 5; fill: url(#g) }",
                "#my-svg g{stroke-dasharray:5,5;fill:url(\"#g\");}",
            ),
            (".a{fill:red}}  .b{fill:red}", ""),
            ("fill: red; .a", ""),
        ] {
            assert_eq!(scope(css), want, "{css}");
        }
    }

    #[test]
    fn limits_nesting() {
        let nest = |rule: &str, n: usize| rule.repeat(n) + "fill:red" + &"}".repeat(n);
        assert!(scope(&nest(".a{", MAX_DEPTH)).ends_with(".a{fill:red;}"));
        assert_eq!(scope(&nest(".a{", MAX_DEPTH + 1)), "");
        assert_eq!(scope(&nest("@media print{", 100_000)), "");
        // A few levels of a list are fine; more would multiply without end.
        assert_eq!(scope(&nest(".a,.b{", 4)).matches(',').count(), 15);
        assert_eq!(scope(&nest(".a,.b{", 30)), "");
        assert_eq!(scope(&nest("& &{", 30)), "");
        // So would many rules below a long list.
        let list = vec![".a"; 2_000].join(",");
        for child in [".b{fill:red}", "@media print{fill:red}"] {
            assert_eq!(scope(&format!("{list}{{{}}}", child.repeat(2_000))), "");
        }
        // Without nesting there is no limit.
        assert!(scope(&".b{fill:red}".repeat(5_000)).len() > 100_000);
    }
}
