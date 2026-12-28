//! Packet diagram parser: a port of mermaid 11.15's Langium `packet`
//! grammar (`@mermaid-js/parser`) and of `packet/parser.ts`'s `populate`,
//! which checks the blocks and splits them into rows.
//!
//! The lexer is Chevrotain's as Langium builds it: at each position the
//! first token type that matches wins, the keywords first (longest first:
//! `packet-beta`, then `packet`, which only counts before whitespace, `%%`
//! or the end, then `-`, `+` and `:`), then the common terminals, `INT`,
//! `STRING` and `NEWLINE`.

use super::config;
use super::pie::{keyword, string};
use super::treemap::{common, Common};
use crate::ir::{PacketBlock, PacketDiagram, Theme};
use crate::layout::xychart::js_num;
use crate::{Error, Result};

/// mermaid stops adding rows once there are this many.
const MAX_PACKET_SIZE: usize = 10_000;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    AccDescr(String),
    AccTitle(String),
    Title(String),
    Packet,
    Minus,
    Plus,
    Colon,
    Int(f64),
    /// A `STRING`, as Langium's converter reads it.
    Str(String),
    Newline,
    Eof,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::AccDescr(_) => "accDescr".into(),
        Tok::AccTitle(_) => "accTitle".into(),
        Tok::Title(_) => "title".into(),
        Tok::Packet => "`packet`".into(),
        Tok::Minus => "`-`".into(),
        Tok::Plus => "`+`".into(),
        Tok::Colon => "`:`".into(),
        Tok::Int(_) => "a number".into(),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Newline => "a line break".into(),
        Tok::Eof => "the end of the input".into(),
    }
}

/// `INT`: `/0|[1-9][0-9]*(?!\.)/`, with the regex's backtracking.
pub(super) fn int_len(s: &str) -> usize {
    let b = s.as_bytes();
    match b.first() {
        Some(b'0') => 1,
        Some(b'1'..=b'9') => {
            let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
            if b.get(n) != Some(&b'.') {
                n
            } else {
                // Give back the last digit; the one before it is no `.`.
                n - 1
            }
        }
        _ => 0,
    }
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let (tok, len) = lex_one(&src[pos..]).ok_or_else(|| lex_error(src, pos))?;
        if let Some(t) = tok {
            toks.push(t);
        }
        pos += len;
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

/// The token at the start of `s` (`None` for a hidden one) and its length.
fn lex_one(s: &str) -> Option<(Option<Tok>, usize)> {
    let ws = s.len() - s.trim_start_matches([' ', '\t']).len();
    if ws > 0 {
        return Some((None, ws));
    }
    if s.starts_with("packet-beta") {
        return Some((Some(Tok::Packet), 11));
    }
    if keyword(s, "packet") {
        return Some((Some(Tok::Packet), 6));
    }
    for (c, t) in [('-', Tok::Minus), ('+', Tok::Plus), (':', Tok::Colon)] {
        if s.starts_with(c) {
            return Some((Some(t), 1));
        }
    }
    if let Some((c, len)) = common(s) {
        let t = match c {
            Common::AccDescr(v) => Tok::AccDescr(v),
            Common::AccTitle(v) => Tok::AccTitle(v),
            Common::Title(v) => Tok::Title(v),
        };
        return Some((Some(t), len));
    }
    let n = int_len(s);
    if n > 0 {
        return Some((Some(Tok::Int(s[..n].parse().unwrap_or(f64::NAN))), n));
    }
    if let Some((v, len)) = string(s) {
        return Some((Some(Tok::Str(v)), len));
    }
    if s.starts_with('\n') {
        return Some((Some(Tok::Newline), 1));
    }
    if s.starts_with("\r\n") {
        return Some((Some(Tok::Newline), 2));
    }
    if s.starts_with("%%") {
        return Some((None, s.find(['\n', '\r']).unwrap_or(s.len())));
    }
    None
}

fn lex_error(src: &str, pos: usize) -> Error {
    let line = src[..pos].matches('\n').count() + 1;
    let ch = src[pos..].chars().next().unwrap_or(' ');
    Error::Parse(format!(
        "packet: unexpected character `{ch}` on line {line}"
    ))
}

/// A `PacketBlock` as written.
struct RawBlock {
    start: Option<f64>,
    end: Option<f64>,
    bits: Option<f64>,
    label: String,
}

#[derive(Default)]
struct Ast {
    acc_descr: Option<String>,
    acc_title: Option<String>,
    title: Option<String>,
    blocks: Vec<RawBlock>,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.at).unwrap_or(&Tok::Eof)
    }

    fn bump(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.at < self.toks.len() {
            self.at += 1;
        }
        t
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }

    fn err<T>(&self, expected: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "packet: expected {expected} but found {}",
            describe(self.peek())
        )))
    }

    fn int(&mut self) -> Result<f64> {
        match *self.peek() {
            Tok::Int(v) => {
                self.bump();
                Ok(v)
            }
            _ => self.err("a number"),
        }
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<()> {
        if *self.peek() == Tok::Eof {
            return Ok(());
        }
        if !self.eat(&Tok::Newline) {
            return self.err("a line break");
        }
        while self.eat(&Tok::Newline) {}
        Ok(())
    }

    fn document(&mut self) -> Result<Ast> {
        while self.eat(&Tok::Newline) {}
        if !self.eat(&Tok::Packet) {
            return self.err("`packet`");
        }
        let mut ast = Ast::default();
        loop {
            match self.peek().clone() {
                Tok::AccDescr(v) => {
                    self.bump();
                    ast.acc_descr = Some(v);
                    self.eol()?;
                }
                Tok::AccTitle(v) => {
                    self.bump();
                    ast.acc_title = Some(v);
                    self.eol()?;
                }
                Tok::Title(v) => {
                    self.bump();
                    ast.title = Some(v);
                    self.eol()?;
                }
                // `PacketBlock: (start=INT ('-' end=INT)? | '+' bits=INT)
                // ':' label=STRING EOL`.
                Tok::Int(_) | Tok::Plus => {
                    let mut block = RawBlock {
                        start: None,
                        end: None,
                        bits: None,
                        label: String::new(),
                    };
                    if self.eat(&Tok::Plus) {
                        block.bits = Some(self.int()?);
                    } else {
                        block.start = Some(self.int()?);
                        if self.eat(&Tok::Minus) {
                            block.end = Some(self.int()?);
                        }
                    }
                    if !self.eat(&Tok::Colon) {
                        return self.err("`:`");
                    }
                    let Tok::Str(label) = self.peek().clone() else {
                        return self.err("a string");
                    };
                    self.bump();
                    block.label = label;
                    ast.blocks.push(block);
                    self.eol()?;
                }
                Tok::Newline => {
                    self.bump();
                }
                Tok::Eof => return Ok(ast),
                _ => return self.err("a statement"),
            }
        }
    }
}

/// `populate`: check that the blocks follow on from each other and split
/// them into rows of `bits_per_row` bits.
fn populate(blocks: Vec<RawBlock>, bits_per_row: f64) -> Result<Vec<Vec<PacketBlock>>> {
    let mut words: Vec<Vec<PacketBlock>> = Vec::new();
    let push_word = |words: &mut Vec<Vec<PacketBlock>>, word: Vec<PacketBlock>| {
        if !word.is_empty() {
            words.push(word);
        }
    };
    let mut last_bit = -1.0;
    let mut word = Vec::new();
    let mut row = 1.0;
    for RawBlock {
        start,
        end,
        bits,
        label,
    } in blocks
    {
        if let (Some(s), Some(e)) = (start, end) {
            if e < s {
                return Err(Error::Parse(format!(
                    "Packet block {} - {} is invalid. End must be greater than start.",
                    js_num(s),
                    js_num(e)
                )));
            }
        }
        let mut start = start.unwrap_or(last_bit + 1.0);
        if start != last_bit + 1.0 {
            return Err(Error::Parse(format!(
                "Packet block {} - {} is not contiguous. It should start from {}.",
                js_num(start),
                js_num(end.unwrap_or(start)),
                js_num(last_bit + 1.0)
            )));
        }
        if bits == Some(0.0) {
            return Err(Error::Parse(format!(
                "Packet block {} is invalid. Cannot have a zero bit field.",
                js_num(start)
            )));
        }
        let end = end.unwrap_or(start + bits.unwrap_or(1.0) - 1.0);
        last_bit = end;
        while word.len() as f64 <= bits_per_row + 1.0 && words.len() < MAX_PACKET_SIZE {
            // `getNextFittingBlock`: a block that runs past the row's end
            // is cut there, and the rest goes on to the next row.
            let row_end = row * bits_per_row - 1.0;
            let fits = end + 1.0 <= row * bits_per_row;
            let block_end = if fits { end } else { row_end };
            word.push(PacketBlock {
                start,
                end: block_end,
                label: label.clone(),
            });
            if block_end + 1.0 == row * bits_per_row {
                push_word(&mut words, std::mem::take(&mut word));
                row += 1.0;
            }
            if fits {
                break;
            }
            // The rest keeps its own end.
            start = row_end + 1.0;
        }
    }
    push_word(&mut words, word);
    Ok(words)
}

/// Parse a packet diagram. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram
/// text with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<PacketDiagram> {
    let text = super::state::preprocess(&source.replace("\r\n", "\n").replace('\r', "\n"));
    let toks = lex(&text)?;
    let ast = Parser { toks, at: 0 }.document()?;

    let entries = config::entries(original);
    let packet = |k: &str| config::get(&entries, &format!("packet.{k}")).map(str::trim);
    let num = |k: &str, default: f64| {
        packet(k)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(default)
    };
    let mut d = PacketDiagram {
        row_height: num("rowHeight", 32.0),
        bit_width: num("bitWidth", 32.0),
        bits_per_row: num("bitsPerRow", 32.0),
        show_bits: packet("showBits") != Some("false"),
        padding_x: num("paddingX", 5.0),
        padding_y: num("paddingY", 5.0),
        use_max_width: packet("useMaxWidth") == Some("true"),
        ..PacketDiagram::default()
    };
    d.words = populate(ast.blocks, d.bits_per_row)?;

    let sanitize = super::xychart::sanitize;
    // The frontmatter title is set before the parse; a non-empty `title`
    // statement replaces it.
    d.title = super::frontmatter_title(original)
        .map(|t| sanitize(&t))
        .unwrap_or_default();
    if let Some(t) = ast.title.filter(|t| !t.is_empty()) {
        d.title = sanitize(&t);
    }
    d.acc_title = ast
        .acc_title
        .filter(|t| !t.is_empty())
        .map(|t| sanitize(&t).trim_start().to_string());
    d.acc_descr = ast
        .acc_descr
        .filter(|t| !t.is_empty())
        .map(|t| super::treemap::acc_descr(&t));

    let theme = config::get(&entries, "theme").and_then(super::theme_from_str);
    d.theme_explicit = theme.is_some();
    d.theme = theme.unwrap_or(Theme::Default);
    for (k, v) in &entries {
        if let Some(key) = k.strip_prefix("themeVariables.") {
            if key.starts_with("packet.")
                || matches!(key, "primaryTextColor" | "background" | "mainBkg")
            {
                d.theme_overrides.push((key.to_string(), v.clone()));
            }
        }
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> Result<PacketDiagram> {
        parse(src, src)
    }

    fn spans(d: &PacketDiagram) -> Vec<Vec<(f64, f64)>> {
        d.words
            .iter()
            .map(|w| w.iter().map(|b| (b.start, b.end)).collect())
            .collect()
    }

    #[test]
    fn blocks_split_into_rows() {
        let d = p("packet\n  0-9: \"a\"\n  10-40: \"b\"\n  +60: \"c\"\n  101: 'd'\n").unwrap();
        assert_eq!(
            spans(&d),
            [
                vec![(0.0, 9.0), (10.0, 31.0)],
                vec![(32.0, 40.0), (41.0, 63.0)],
                vec![(64.0, 95.0)],
                vec![(96.0, 100.0), (101.0, 101.0)],
            ]
        );
        assert_eq!(d.words[1][1].label, "c");
        assert_eq!(d.words[3][1].label, "d");
    }

    #[test]
    fn headers_titles_and_config() {
        let d = p("packet-beta title T\n0: \"x\"").unwrap();
        assert_eq!(d.title, "T");
        assert!(d.show_bits);
        assert!(p("\n\npacket\n").unwrap().words.is_empty());
        assert!(p("packet %% c\n0: \"x\"").is_ok());
        assert!(p("packets\n0: \"x\"").is_err());
        let fm = "---\nconfig:\n  packet:\n    showBits: false\n    bitsPerRow: 8\n---\n";
        let body = "packet\n0-11: \"x\"";
        let d = parse(&format!("{fm}{body}"), body).unwrap();
        assert!(!d.show_bits);
        assert_eq!(spans(&d), [vec![(0.0, 7.0)], vec![(8.0, 11.0)]]);
    }

    #[test]
    fn lexes_ints_like_chevrotain() {
        assert_eq!(int_len("12"), 2);
        assert_eq!(int_len("05"), 1);
        assert_eq!(int_len("12."), 1);
        assert_eq!(int_len("1."), 0);
        assert_eq!(int_len("-1"), 0);
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for src in [
            "packet\n0-7: \"a\"\n9: \"b\"",
            "packet\n0-7: \"a\"\n8-4: \"b\"",
            "packet\n+0: \"a\"",
            "packet\n1: \"a\"",
            "packet\n0: a",
            "packet\n0 \"a\"",
            "packet\n0: \"a\" 1: \"b\"",
            "packet\n0.5: \"a\"",
        ] {
            assert!(p(src).is_err(), "{src:?} should not parse");
        }
    }
}
