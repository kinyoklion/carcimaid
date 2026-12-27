//! The cleaning mermaid gives the URLs of links.

const BLANK: &str = "about:blank";

/// `@braintree/sanitize-url`, which mermaid passes links through: escapes are
/// decoded, and what could run a script becomes `about:blank`.
pub(crate) fn sanitize(url: &str) -> String {
    let mut url = decode_percent(url.trim());
    loop {
        let next = decode_references(&url);
        let next = remove_ignoring_case(next, &["&newline;", "&tab;"]);
        let next: String = next.chars().filter(|c| !is_control(*c)).collect();
        // Escapes written out, as in `java\nscript:`.
        let next = remove_ignoring_case(
            next,
            &[
                "\\n", "\\r", "\\t", "\\%6e", "\\%72", "\\%74", "%5cn", "%5cr", "%5ct", "%5c%6e",
                "%5c%72", "%5c%74",
            ],
        );
        let next = decode_percent(next.trim());
        // Every step only shortens the text, so this ends.
        if next == url {
            break;
        }
        url = next;
    }
    if url.is_empty() {
        return BLANK.to_string();
    }
    if url.starts_with(['.', '/']) {
        return url;
    }
    // Greedy: the "scheme" runs up to the last colon.
    let lower = url.to_ascii_lowercase();
    let colon = lower.rfind(':').map(|i| i + 1);
    let reference = lower.rfind("&colon;").map(|i| i + "&colon;".len());
    let Some(end) = colon.max(reference).filter(|_| !lower.starts_with(':')) else {
        return url;
    };
    let scheme = lower[..end].trim();
    let name = scheme.trim_start_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
    if ["javascript", "data", "vbscript"]
        .iter()
        .any(|s| name.starts_with(s))
    {
        return BLANK.to_string();
    }
    let url = url.replace('\\', "/");
    if scheme == "http:" || scheme == "https:" {
        return normalize(scheme, &url[scheme.len()..]);
    }
    url
}

/// The parts of `new URL(…).toString()` that show in ordinary web addresses.
fn normalize(scheme: &str, rest: &str) -> String {
    let rest = rest.trim_start_matches('/');
    let host_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(host_len);
    if host.is_empty() || host.contains([' ', '<', '>', '^', '|', '%', '[', ']']) {
        return BLANK.to_string();
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    let mut out = format!("{scheme}//{}{slash}", host.to_lowercase());
    for c in path.chars() {
        if c.is_ascii() && !matches!(c, ' ' | '"' | '<' | '>') {
            out.push(c);
        } else {
            for b in c.encode_utf8(&mut [0; 4]).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

fn is_control(c: char) -> bool {
    matches!(c, '\0'..='\x1f' | '\x7f'..='\u{9f}' | '\u{2000}'..='\u{200d}' | '\u{feff}')
}

/// `decodeURIComponent`, which leaves text with a malformed escape alone.
fn decode_percent(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut digit = || bytes.next().and_then(|b| (b as char).to_digit(16));
        let (Some(hi), Some(lo)) = (digit(), digit()) else {
            return s.to_string();
        };
        out.push((hi * 16 + lo) as u8);
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Decode `&#106;` references, with or without the `;`. Ones that are not
/// decimal are dropped.
fn decode_references(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("&#") {
        let body = &rest[i + 2..];
        let len = body
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(body.len());
        if len == 0 {
            out.push_str(&rest[..i + 2]);
            rest = body;
            continue;
        }
        out.push_str(&rest[..i]);
        out.extend(body[..len].parse().ok().and_then(char::from_u32));
        rest = &body[len..];
        rest = rest.strip_prefix(';').unwrap_or(rest);
    }
    out + rest
}

/// `s` without any of the (lower-case ASCII) `needles`.
fn remove_ignoring_case(mut s: String, needles: &[&str]) -> String {
    for needle in needles {
        while let Some(i) = s.to_ascii_lowercase().find(needle) {
            s.replace_range(i..i + needle.len(), "");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::sanitize;

    #[test]
    fn scripts_are_blanked() {
        for url in [
            "",
            "javascript:alert(1)",
            " JavaScript:alert(1)",
            "java\tscript:alert(1)",
            "java\\nscript:alert(1)",
            "&#106;avascript:alert(1)",
            "&#0000106;avascript&colon;alert(1)",
            "java&NewLine;script:alert(1)",
            "%6Aavascript:alert(1)",
            "%256Aavascript:alert(1)",
            "\u{200b}javascript:alert(1)",
            "data:text/html,x",
            "vbscript:x",
            "https://",
        ] {
            assert_eq!(sanitize(url), "about:blank", "{url:?}");
        }
    }

    #[test]
    fn addresses_are_normalized() {
        for (url, expected) in [
            ("https://Example.com", "https://example.com/"),
            ("HTTPS://example.com?a=b c", "https://example.com/?a=b%20c"),
            ("https://example.com/a%20b", "https://example.com/a%20b"),
            // With a second colon, mermaid's sanitizer leaves it at that.
            ("https://Example.com:80", "https://Example.com:80"),
            ("mailto:a@example.com", "mailto:a@example.com"),
            ("/docs/x", "/docs/x"),
            ("page.html", "page.html"),
            ("100%", "100%"),
        ] {
            assert_eq!(sanitize(url), expected, "{url:?}");
        }
    }
}
