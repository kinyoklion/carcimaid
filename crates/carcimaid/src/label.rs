//! Label text: how mermaid turns the source of a label into rows of words.
//!
//! mermaid passes a label through DOMPurify, decodes its `#…;` escapes, and then
//! splits it either as plain text (`nonMarkdownToLines`) or as markdown
//! (`markdownToLines`), depending on how it was written. In both cases the
//! SVG label shows HTML tags as text, each as a word of its own; only `<br>`
//! means anything.

use crate::layout::er::{self, Label, Word, WordType};
use crate::text::Font;

/// mermaid's `wrappingWidth`, the width node and edge labels wrap at.
pub const WRAP: f64 = crate::text::WRAP_WIDTH;

/// A label wrapped at `width`, measured with its rows starting at x = 0.
pub fn label(text: &str, markdown: bool, width: f64, font: Font) -> Label {
    label_of_clean(&decode_escapes(&sanitize(text)), markdown, width, font)
}

/// [`label`], once `text` is sanitized and its escapes are decoded.
fn label_of_clean(text: &str, markdown: bool, width: f64, font: Font) -> Label {
    let lines = if markdown {
        er::markdown_lines(text)
    } else {
        plain_lines(text)
    };
    er::label_of(lines, width, font.into(), decode_angles)
}

/// Like [`label`], for text drawn with `text-anchor: middle`: `left` and
/// `width` are those of the centred rows.
pub fn centered(text: &str, markdown: bool, width: f64, font: Font) -> Label {
    center(label(text, markdown, width, font), font)
}

fn center(mut l: Label, font: Font) -> Label {
    let (lo, hi) = er::centered_extent(&l, font.into());
    l.left = lo;
    l.width = ((hi - lo) * 64.0).ceil() / 64.0;
    l
}

/// A node's label (centred), given the diagram's font and the node's label
/// styles. mermaid sanitizes these again once the escapes are decoded.
pub fn node(text: &str, markdown: bool, font: Font, style: &str) -> Label {
    node_within(text, markdown, WRAP, font, style)
}

/// [`node`], for a node whose label wraps at `width`.
pub fn node_within(text: &str, markdown: bool, width: f64, font: Font, style: &str) -> Label {
    let text = sanitize(&decode_escapes(&sanitize(text)));
    // Only the size counts: each word sets its own weight.
    let (group, drawn) = node_fonts(font, style);
    let mut l = label_of_clean(&text, markdown, width, group);
    if drawn != group {
        l = er::measure(l.lines, l.raw_first, drawn.into());
    }
    center(l, drawn)
}

/// The fonts of a node label's group and of the text in it. mermaid puts the
/// label's styles on both, so a relative size counts twice in the text, but the
/// text is wrapped before it gets them.
fn node_fonts(font: Font, style: &str) -> (Font, Font) {
    let size = |parent: Font| Font {
        size: font_size(style, parent.size),
        ..parent
    };
    let group = size(font);
    (group, size(group))
}

/// The font a node label with these styles is drawn in, in a diagram drawn in
/// `font`.
pub fn node_font(font: Font, style: &str) -> Font {
    node_fonts(font, style).1
}

/// The `font-size` in px that `style` gives an element whose parent's is
/// `parent`.
fn font_size(style: &str, parent: f64) -> f64 {
    let value = style
        .split(';')
        .filter_map(|d| d.split_once(':'))
        .rfind(|(k, _)| k.trim() == "font-size")
        .map(|(_, v)| v.replace("!important", "").trim().to_ascii_lowercase());
    value
        .and_then(|v| css_size(&v, parent))
        .filter(|px| px.is_finite() && *px > 0.0)
        .unwrap_or(parent)
}

/// A lower-case CSS font size in px. As in the browser's SVG styles, a number
/// without a unit is in px.
fn css_size(value: &str, parent: f64) -> Option<f64> {
    let keyword = match value {
        "xx-small" => 9.0,
        "x-small" => 10.0,
        "small" => 13.0,
        "medium" => 16.0,
        "large" => 18.0,
        "x-large" => 24.0,
        "xx-large" => 32.0,
        "xxx-large" => 48.0,
        "smaller" => parent / 1.2,
        "larger" => parent * 1.2,
        _ => 0.0,
    };
    if keyword > 0.0 {
        return Some(keyword);
    }
    let unit_at = value
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(unit_at);
    let px = match unit {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 9.6 / 2.54,
        "em" => parent,
        "rem" => 16.0,
        "%" => parent / 100.0,
        _ => return None,
    };
    number.parse::<f64>().ok().map(|n| n * px)
}

/// mermaid's `nonMarkdownToLines`: rows end at newlines, literal `\n`s
/// (or `\N`s) and `<br>`s, and a row's words are its HTML tags and its runs of anything but
/// spaces and angle brackets.
fn plain_lines(text: &str) -> Vec<Vec<Word>> {
    let text = crate::text::replace_br(text)
        .replace("\\n", "\n")
        .replace("\\N", "\n");
    text.split('\n').map(plain_words).collect()
}

fn plain_words(line: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let len = match c {
            '<' => match rest[1..].find('>') {
                Some(n) if n > 0 => n + 2,
                _ => 0,
            },
            _ => rest
                .find(|c: char| c.is_whitespace() || c == '<' || c == '>')
                .unwrap_or(rest.len()),
        };
        if len == 0 {
            rest = &rest[c.len_utf8()..];
            continue;
        }
        words.push(Word {
            text: rest[..len].to_string(),
            ty: WordType::Normal,
        });
        rest = &rest[len..];
    }
    words
}

/// mermaid's `encodeEntities` and `decodeEntities`: `#lt;` stands for `&lt;`,
/// `#35;` for `&#35;`.
fn decode_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('#') {
        let body = &rest[at + 1..];
        let end = body
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(body.len());
        out.push_str(&rest[..at]);
        if end > 0 && body[end..].starts_with(';') {
            out.push('&');
            if body[..end].bytes().all(|b| b.is_ascii_digit()) {
                out.push('#');
            }
            out.push_str(&body[..=end]);
            rest = &body[end + 1..];
        } else {
            out.push('#');
            rest = body;
        }
    }
    out.push_str(rest);
    out
}

/// The character references mermaid decodes as it draws a word
/// (`decodeHTMLEntities`). It leaves any others as they are.
fn decode_angles(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Tags DOMPurify removes together with what is inside them.
const DROPPED_WITH_CONTENT: &[&str] = &[
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "plaintext",
    "script",
    "style",
    "template",
    "title",
    "xmp",
];

/// Tags without content or an end tag.
const VOID: &[&str] = &[
    "area", "br", "col", "hr", "img", "input", "source", "track", "wbr",
];

/// The other tags DOMPurify keeps (HTML ones; mermaid's own label syntax has
/// no use for inline SVG or MathML).
const KEPT: &[&str] = &[
    "a",
    "abbr",
    "acronym",
    "address",
    "article",
    "aside",
    "audio",
    "b",
    "bdi",
    "bdo",
    "big",
    "blink",
    "blockquote",
    "button",
    "canvas",
    "caption",
    "center",
    "cite",
    "code",
    "colgroup",
    "content",
    "data",
    "datalist",
    "dd",
    "decorator",
    "del",
    "details",
    "dfn",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "element",
    "em",
    "fieldset",
    "figcaption",
    "figure",
    "font",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "i",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "main",
    "map",
    "mark",
    "marquee",
    "menu",
    "menuitem",
    "meter",
    "nav",
    "nobr",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "picture",
    "pre",
    "progress",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "search",
    "section",
    "select",
    "shadow",
    "slot",
    "small",
    "spacer",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "video",
];

/// Attributes DOMPurify keeps, besides `data-*` and `aria-*`: the ones
/// that make sense on a label's tags.
const KEPT_ATTRS: &[&str] = &[
    "align", "alt", "bgcolor", "border", "class", "color", "cols", "colspan", "datetime", "dir",
    "face", "height", "hidden", "href", "id", "lang", "name", "rel", "role", "rows", "rowspan",
    "size", "src", "start", "style", "tabindex", "title", "type", "valign", "value", "width",
];

/// What DOMPurify makes of a label: known tags, normalized the way a browser
/// serializes them (lower case, double-quoted attributes, closed), with
/// everything else dropped. Text without a `<` is returned as is.
pub(crate) fn sanitize(s: &str) -> String {
    if !s.contains('<') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut open: Vec<String> = Vec::new();
    let mut rest = s;
    // DOMPurify puts the blanks at the start back, but the HTML parser drops any
    // after them until there is something to show.
    let text_at = |out: &str, first: bool, text: &str| -> usize {
        if first || !out.trim().is_empty() {
            return 0;
        }
        text.len() - text.trim_start_matches([' ', '\t', '\n', '\r']).len()
    };
    let mut first = true;
    while let Some(at) = rest.find('<') {
        let from = text_at(&out, first, &rest[..at]);
        push_text(&mut out, &rest[from..at]);
        first = false;
        rest = &rest[at..];
        if rest.starts_with("<!") || rest.starts_with("<?") {
            // A comment.
            let end = if rest.starts_with("<!--") { "-->" } else { ">" };
            rest = rest.find(end).map_or("", |i| &rest[i + end.len()..]);
            continue;
        }
        let closing = rest.starts_with("</");
        let body = &rest[if closing { 2 } else { 1 }..];
        if !body.starts_with(|c: char| c.is_ascii_alphabetic()) {
            push_text(&mut out, "<");
            rest = &rest[1..];
            continue;
        }
        let name_len = body
            .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .unwrap_or(body.len());
        let name = body[..name_len].to_ascii_lowercase();
        // A tag that never ends swallows the rest.
        let Some((attrs, after)) = parse_attrs(&body[name_len..]) else {
            rest = "";
            break;
        };
        rest = after;
        if name == "br" {
            out.push_str("<br>");
        } else if closing {
            if let Some(i) = open.iter().rposition(|o| *o == name) {
                for o in open.drain(i..).rev() {
                    out.push_str(&format!("</{o}>"));
                }
            }
        } else if DROPPED_WITH_CONTENT.contains(&name.as_str()) {
            let end = format!("</{name}");
            rest = match rest.to_ascii_lowercase().find(&end) {
                Some(i) => rest[i..].find('>').map_or("", |j| &rest[i + j + 1..]),
                None => "",
            };
        } else if VOID.contains(&name.as_str()) || KEPT.contains(&name.as_str()) {
            out.push('<');
            out.push_str(&name);
            push_attrs(&mut out, &name, &attrs);
            out.push('>');
            if !VOID.contains(&name.as_str()) {
                open.push(name);
            }
        }
    }
    let from = text_at(&out, first, rest);
    push_text(&mut out, &rest[from..]);
    for o in open.iter().rev() {
        out.push_str(&format!("</{o}>"));
    }
    out
}

fn decode_references(s: &str) -> String {
    crate::text::decode_html_entities(&s.replace("&nbsp;", "\u{a0}"))
}

/// Text as a browser serializes it.
fn push_text(out: &mut String, text: &str) {
    out.push_str(
        &decode_references(text)
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\u{a0}', "&nbsp;"),
    );
}

/// Parse a tag's attributes up to its `>`, returning them and what follows the
/// tag; `None` if it never ends.
fn parse_attrs(mut s: &str) -> Option<(Vec<(String, String)>, &str)> {
    let mut attrs: Vec<(String, String)> = Vec::new();
    loop {
        s = s.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if let Some(after) = s.strip_prefix('>') {
            return Some((attrs, after));
        }
        // An attribute may start with a stray `=`.
        let first = s.chars().next()?.len_utf8();
        let end =
            first + s[first..].find(|c: char| c.is_whitespace() || matches!(c, '/' | '>' | '='))?;
        let name = s[..end].to_ascii_lowercase();
        s = s[end..].trim_start();
        let mut value = "";
        if let Some(v) = s.strip_prefix('=') {
            let v = v.trim_start();
            if let Some(q) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                let close = v[1..].find(q)?;
                value = &v[1..1 + close];
                s = &v[close + 2..];
            } else {
                let end = v.find(|c: char| c.is_whitespace() || c == '>')?;
                value = &v[..end];
                s = &v[end..];
            }
        }
        if attrs.iter().all(|(n, _)| *n != name) {
            attrs.push((name, decode_references(value)));
        }
    }
}

fn push_attrs(out: &mut String, tag: &str, attrs: &[(String, String)]) {
    for (name, value) in attrs {
        let known = KEPT_ATTRS.contains(&name.as_str())
            || name.starts_with("data-")
            || name.starts_with("aria-");
        let safe = match name.as_str() {
            "href" | "src" => safe_url(value) || (tag == "img" && value.starts_with("data:")),
            _ => true,
        };
        if known && safe {
            let value = value
                .trim()
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('\u{a0}', "&nbsp;");
            out.push_str(&format!(r#" {name}="{value}""#));
        }
    }
}

/// Whether DOMPurify keeps a link to `url`: relative, or of a common scheme.
fn safe_url(url: &str) -> bool {
    let url: String = url.chars().filter(|c| !c.is_whitespace()).collect();
    match url.split_once(':') {
        Some((scheme, _)) if !scheme.contains(['/', '?', '#']) => matches!(
            scheme.to_ascii_lowercase().as_str(),
            "http"
                | "https"
                | "ftp"
                | "ftps"
                | "mailto"
                | "tel"
                | "callto"
                | "sms"
                | "cid"
                | "xmpp"
                | "matrix"
        ),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(l: &Label) -> Vec<Vec<String>> {
        let row = |r: &Vec<Word>| r.iter().map(|w| w.text.clone()).collect();
        l.lines.iter().map(row).collect()
    }

    fn plain(text: &str) -> Vec<Vec<String>> {
        rows(&label(text, false, f64::INFINITY, Font::default()))
    }

    #[test]
    fn plain_labels_break_and_split_like_mermaid() {
        assert_eq!(plain(r"one\ntwo<BR>three"), [["one"], ["two"], ["three"]]);
        // Blank rows are kept, but only count between two others.
        let l = label("a<br><br>b<br>", false, WRAP, Font::default());
        assert_eq!(
            l.lines.iter().map(Vec::len).collect::<Vec<_>>(),
            [1, 0, 1, 0]
        );
        assert!((l.height - 54.2).abs() < 1e-6, "{}", l.height);
        assert_eq!(
            plain("pre <b>bold</b>post"),
            [["pre", "<b>", "bold", "</b>", "post"]]
        );
        assert_eq!(plain("**x** `y`"), [["**x**", "`y`"]]);
        assert_eq!(plain("a < b > c"), [["a", "<", "b", ">", "c"]]);
    }

    #[test]
    fn tags_are_sanitized() {
        assert_eq!(sanitize("List<String> x"), "List x");
        assert_eq!(sanitize("<script>alert(1)</script>ok"), "ok");
        assert_eq!(sanitize("<B>a<br/>b"), "<b>a<br>b</b>");
        assert_eq!(sanitize("</b>close <"), "close &lt;");
        assert_eq!(
            sanitize("<i class='foo' onclick='x'>y</i>"),
            r#"<i class="foo">y</i>"#
        );
        assert_eq!(
            sanitize("<a href='javascript:x' target=_blank>y</a>"),
            "<a>y</a>"
        );
        assert_eq!(sanitize("a & b > c"), "a & b > c");
        // A no-break space stays one, spelled out, as mermaid prints it.
        assert_eq!(sanitize("a&nbsp;b&#160;c<br/>d"), "a&nbsp;b&nbsp;c<br>d");
        // Unfinished tags and odd characters.
        assert_eq!(sanitize("é<b"), "é");
        assert_eq!(sanitize("<b é='ü' =>ß"), "<b>ß</b>");
        assert_eq!(sanitize("a<!-- b -->c"), "ac");
    }

    #[test]
    fn escapes_do_not_become_markup() {
        assert_eq!(plain("#lt;b#gt;x &lt;T&gt;"), [["<b>x", "<T>"]]);
        assert_eq!(
            rows(&node("#lt;br#gt;", false, Font::default(), "")),
            [["<br>"]]
        );
        // mermaid shows any other escape's HTML form.
        assert_eq!(
            rows(&node("#35;1 #quot;", false, Font::default(), "")),
            [["&#35;1", "&quot;"]]
        );
    }

    #[test]
    fn font_sizes_are_read_like_css() {
        let size = |v: &str| font_size(&format!("color:red;font-size:{v} !important"), 20.0);
        for (value, px) in [
            ("30px", 30.0),
            (" 30 PX", 20.0),
            ("30", 30.0),
            ("15pt", 20.0),
            ("1.5em", 30.0),
            ("1.5rem", 24.0),
            ("150%", 30.0),
            ("large", 18.0),
            ("larger", 24.0),
            // Not sizes.
            ("-3px", 20.0),
            ("3 px", 20.0),
            ("1e999px", 20.0),
            ("huge", 20.0),
            ("", 20.0),
        ] {
            assert!((size(value) - px).abs() < 1e-9, "{value}: {}", size(value));
        }
        // Relative sizes count twice.
        let drawn = |size: f64, style: &str| {
            let font = Font {
                size,
                ..Font::default()
            };
            node_font(font, style).size
        };
        assert_eq!(drawn(16.0, "font-size:2em"), 64.0);
        assert_eq!(drawn(16.0, "font-weight:bold"), 16.0);
        // …and are relative to the diagram's font.
        assert_eq!(drawn(24.0, "font-size:50%"), 6.0);
        assert_eq!(drawn(24.0, "font-size:10px"), 10.0);
        assert_eq!(drawn(24.0, ""), 24.0);
    }

    #[test]
    fn markdown_labels_style_their_words() {
        let l = label(
            "**bold** and *it*<br>\\n __x__",
            true,
            WRAP,
            Font::default(),
        );
        let tys: Vec<Vec<WordType>> = l
            .lines
            .iter()
            .map(|r| r.iter().map(|w| w.ty).collect())
            .collect();
        use WordType::*;
        assert_eq!(tys, [vec![Strong, Normal, Em], vec![Normal, Strong]]);
        assert_eq!(rows(&l), [vec!["bold", "and", "it"], vec!["\\n", "x"]]);
    }
}
