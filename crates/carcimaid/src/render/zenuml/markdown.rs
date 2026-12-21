//! The little of `marked` ZenUML's comment renderer relies on
//! (`markdownToSvgLines` in `svg/components/comment.ts`): paragraphs and
//! fenced code blocks, and inside paragraphs code spans, strong and
//! emphasis, with every line break a break (`breaks: true`). Anything else
//! marked would turn into a token the renderer does not know comes out as
//! its source text, which is what the renderer does with those tokens too.

/// Text content as the browser serializes it.
fn text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\u{a0}', "&nbsp;")
}

/// The comment's lines, each as serialized SVG content.
pub(super) fn svg_lines(src: &str) -> Vec<String> {
    let src = src.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = src.split('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim_matches(' ').is_empty() {
            i += 1;
            continue;
        }
        if let Some((indent, fence)) = fence_open(line) {
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() {
                if is_fence_close(lines[i], &fence) {
                    i += 1;
                    break;
                }
                code.push(strip_indent(lines[i], indent));
                i += 1;
            }
            blocks.push(Block::Code(code.join("\n")));
            continue;
        }
        let mut para = Vec::new();
        while i < lines.len()
            && !lines[i].trim_matches(' ').is_empty()
            && fence_open(lines[i]).is_none()
        {
            para.push(lines[i]);
            i += 1;
        }
        blocks.push(Block::Paragraph(para.join("\n")));
    }

    let mut out: Vec<String> = vec![String::new()];
    let n = blocks.len();
    for (k, b) in blocks.iter().enumerate() {
        match b {
            Block::Code(code) => {
                for (j, l) in code.split('\n').enumerate() {
                    if j > 0 {
                        out.push(String::new());
                    }
                    let last = out.len() - 1;
                    out[last].push_str(&format!(
                        r#"<tspan font-family="monospace">{}</tspan>"#,
                        text(l)
                    ));
                }
            }
            Block::Paragraph(p) => {
                let inline = inline_lines(p);
                let last = out.len() - 1;
                out[last].push_str(&inline[0]);
                out.extend(inline[1..].iter().cloned());
            }
        }
        if k + 1 < n {
            out.push(String::new());
        }
    }
    out
}

enum Block {
    Paragraph(String),
    Code(String),
}

/// An opening code fence: its indentation and its marker run.
fn fence_open(line: &str) -> Option<(usize, String)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let ch = rest.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let run = rest.chars().take_while(|&c| c == ch).count();
    if run < 3 {
        return None;
    }
    if ch == '`' && rest[run..].contains('`') {
        return None;
    }
    Some((indent, rest[..run].to_string()))
}

fn is_fence_close(line: &str, fence: &str) -> bool {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let rest = line[indent..].trim_end_matches([' ', '\t']);
    let ch = fence.chars().next().unwrap_or('`');
    !rest.is_empty() && rest.chars().all(|c| c == ch) && rest.len() >= fence.len()
}

fn strip_indent(line: &str, indent: usize) -> &str {
    if indent == 0 {
        return line;
    }
    let lead = line.len() - line.trim_start_matches(' ').len();
    &line[lead.min(indent)..]
}

/// marked's `escape(text, true)`, which code span text goes through.
fn marked_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// A paragraph's inline content, split at its line breaks.
fn inline_lines(p: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let c: Vec<char> = p.chars().collect();
    let mut plain = String::new();
    let flush = |plain: &mut String, lines: &mut Vec<String>| {
        if !plain.is_empty() {
            let last = lines.len() - 1;
            lines[last].push_str(&text(plain));
            plain.clear();
        }
    };
    let mut i = 0;
    while i < c.len() {
        // Line break: spaces then a newline not followed by only white space.
        if c[i] == ' ' || c[i] == '\n' {
            let mut j = i;
            while j < c.len() && c[j] == ' ' {
                j += 1;
            }
            if j < c.len() && c[j] == '\n' && c[j + 1..].iter().any(|ch| !ch.is_whitespace()) {
                flush(&mut plain, &mut lines);
                lines.push(String::new());
                i = j + 1;
                continue;
            }
        }
        if c[i] == '\\' && i + 1 < c.len() && c[i + 1].is_ascii_punctuation() {
            plain.push(c[i]);
            plain.push(c[i + 1]);
            i += 2;
            continue;
        }
        if c[i] == '`' {
            let run = c[i..].iter().take_while(|&&ch| ch == '`').count();
            if let Some(end) = find_backtick_run(&c, i + run, run) {
                let mut code: String = c[i + run..end]
                    .iter()
                    .collect::<String>()
                    .replace('\n', " ");
                if code.contains(|ch| ch != ' ')
                    && code.starts_with(' ')
                    && code.ends_with(' ')
                    && code.len() >= 2
                {
                    code = code[1..code.len() - 1].to_string();
                }
                flush(&mut plain, &mut lines);
                let last = lines.len() - 1;
                lines[last].push_str(&text(&marked_escape(&code)));
                i = end + run;
                continue;
            }
            plain.extend(&c[i..i + run]);
            i += run;
            continue;
        }
        if c[i] == '*' || c[i] == '_' {
            let d = c[i];
            let strong = c.get(i + 1) == Some(&d);
            let w = if strong { 2 } else { 1 };
            let left_ok = d == '*' || i == 0 || !c[i - 1].is_alphanumeric();
            if left_ok {
                if let Some(end) = find_closer(&c, i + w, d, w) {
                    let inner: String = c[i + w..end].iter().collect();
                    flush(&mut plain, &mut lines);
                    let content = inline_lines(&inner).join("");
                    let tag = if strong {
                        r#"<tspan font-weight="bold">"#
                    } else {
                        r#"<tspan font-style="italic">"#
                    };
                    let last = lines.len() - 1;
                    lines[last].push_str(&format!("{tag}{content}</tspan>"));
                    i = end + w;
                    continue;
                }
            }
        }
        plain.push(c[i]);
        i += 1;
    }
    flush(&mut plain, &mut lines);
    lines
}

fn find_backtick_run(c: &[char], from: usize, run: usize) -> Option<usize> {
    let mut i = from;
    while i < c.len() {
        if c[i] == '`' {
            let r = c[i..].iter().take_while(|&&ch| ch == '`').count();
            if r == run {
                return Some(i);
            }
            i += r;
        } else {
            i += 1;
        }
    }
    None
}

/// The closing delimiter of an emphasis opened just before `from`.
fn find_closer(c: &[char], from: usize, d: char, w: usize) -> Option<usize> {
    if from >= c.len() || c[from].is_whitespace() || c[from] == d {
        return None;
    }
    let mut i = from + 1;
    while i + w <= c.len() {
        let is_run = c[i..i + w].iter().all(|&ch| ch == d) && c.get(i + w) != Some(&d);
        if is_run && !c[i - 1].is_whitespace() {
            let right_ok = d == '*' || c.get(i + w).is_none_or(|ch| !ch.is_alphanumeric());
            if right_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::svg_lines;

    #[test]
    fn fenced_code_keeps_its_lines() {
        let lines = svg_lines("```\n GET a&b\n x\n ```");
        assert_eq!(
            lines,
            vec![
                r#"<tspan font-family="monospace"> GET a&amp;b</tspan>"#,
                r#"<tspan font-family="monospace"> x</tspan>"#,
            ]
        );
    }

    #[test]
    fn inline_styles_and_breaks() {
        assert_eq!(
            svg_lines("a **b** `c`\nd *e*"),
            vec![
                r#"a <tspan font-weight="bold">b</tspan> c"#,
                r#"d <tspan font-style="italic">e</tspan>"#
            ]
        );
    }
}
