//! Event modeling parser: a port of mermaid 11.15's Langium `EventModeling`
//! grammar (`@mermaid-js/parser`).
//!
//! The lexer is Chevrotain's as Langium builds it. White space and comments
//! (`%%`, `//` and `/* */`) are hidden, line breaks included, and a word is a
//! keyword wherever it is, so `text` or `data` cannot name an entity.
//!
//! The grammar has `title`, `accTitle` and `accDescr` statements, but the token
//! for names comes before theirs, and wins. Only with the blanks in front of
//! them, which their tokens may start with, do they come first: they have to
//! follow something on the same line. On a line of their own mermaid rejects
//! them, as the line break takes the blanks with it, and so does this. mermaid
//! also forgets to take the keyword off their text.

use super::config;
use super::pie::keyword;
use super::treemap::{common, Common};
use crate::ir::{EventData, EventEntity, EventFrame, EventModel, Theme};
use crate::{Error, Result};

const HEADER: &str = "eventmodeling";

const ENTITIES: [(&str, EventEntity); 9] = [
    ("rmo", EventEntity::ReadModel),
    ("readmodel", EventEntity::ReadModel),
    ("ui", EventEntity::Ui),
    ("cmd", EventEntity::Command),
    ("command", EventEntity::Command),
    ("evt", EventEntity::Event),
    ("event", EventEntity::Event),
    ("pcr", EventEntity::Processor),
    ("processor", EventEntity::Processor),
];

/// The languages data can be said to be in, which change nothing.
const DATA_TYPES: [&str; 8] = [
    "json", "jsobj", "figma", "salt", "uri", "md", "html", "text",
];

/// The other keywords that are words.
const WORDS: [&str; 11] = [
    "tf",
    "timeframe",
    "rf",
    "resetframe",
    "entity",
    "data",
    "note",
    "gwt",
    "given",
    "when",
    "then",
];

const SYMBOLS: [&str; 5] = ["->>", "[[", "]]", "`", "."];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok<'a> {
    /// A keyword or a symbol.
    Keyword(&'a str),
    /// `EM_ID`.
    Name(&'a str),
    /// `EM_FID`: up to three digits.
    Frame(&'a str),
    /// `EM_DATA_INLINE`, with its quotes or braces.
    Inline(&'a str),
    /// `EM_DATA_BLOCK`, with its braces.
    Block(&'a str),
    /// `EM_ACC_DESCR`, `EM_ACC_TITLE` or `EM_TITLE`, all of it.
    AccDescr(&'a str),
    AccTitle(&'a str),
    Title,
    Eof,
}

fn describe(t: Tok) -> String {
    match t {
        Tok::Keyword(s) | Tok::Name(s) | Tok::Frame(s) => format!("`{s}`"),
        Tok::Inline(_) => "inline data".into(),
        Tok::Block(_) => "a data block".into(),
        Tok::AccDescr(_) => "accDescr".into(),
        Tok::AccTitle(_) => "accTitle".into(),
        Tok::Title => "title".into(),
        Tok::Eof => "the end of the input".into(),
    }
}

/// `EM_DATA_INLINE`: `/\{(.*)\}|"(.*)"|'(.*)'/`.
fn inline_len(s: &str) -> Option<usize> {
    let close = match s.chars().next()? {
        '{' => '}',
        q @ ('"' | '\'') => q,
        _ => return None,
    };
    let line = &s[1..];
    let line = &line[..line
        .find(['\n', '\r', '\u{2028}', '\u{2029}'])
        .unwrap_or(line.len())];
    Some(1 + line.rfind(close)? + 1)
}

/// `/[\t ]*\n(?:[\S\s]*?\n)?` and then `close` with `(?:\n|(?!\S))/` after it:
/// the length of a block up to the first line that starts with `close`. The
/// regex would rather have lines in between, so where the very next line closes
/// the block, that only counts if no other line does.
fn block_len(s: &str, close: &str) -> Option<usize> {
    let blanks = s.len() - s.trim_start_matches([' ', '\t']).len();
    let body = blanks + s[blanks..].starts_with('\n').then_some(1)?;
    let end_at = |at: usize| {
        let after = s[at..].strip_prefix(close)?;
        let end = at + close.len();
        if after.starts_with('\n') {
            return Some(end + 1);
        }
        (after.is_empty() || after.starts_with(char::is_whitespace)).then_some(end)
    };
    s[body..]
        .match_indices('\n')
        .find_map(|(i, _)| end_at(body + i + 1))
        .or_else(|| end_at(body))
}

/// The token at the start of `s` (`None` for a hidden one) and its length.
fn lex_one(s: &str) -> Option<(Option<Tok<'_>>, usize)> {
    let blanks = s.len() - s.trim_start().len();
    if s.starts_with([' ', '\t']) {
        if let Some((c, len)) = common(s) {
            let t = match c {
                Common::AccDescr(_) => Tok::AccDescr(&s[..len]),
                Common::AccTitle(_) => Tok::AccTitle(&s[..len]),
                Common::Title(_) => Tok::Title,
            };
            return Some((Some(t), len));
        }
    }
    if blanks > 0 {
        return Some((None, blanks));
    }
    let word = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    if word > 0 && !s.starts_with(|c: char| c.is_ascii_digit()) {
        let w = &s[..word];
        let is_keyword = keyword(s, HEADER)
            || WORDS.contains(&w)
            || DATA_TYPES.contains(&w)
            || ENTITIES.iter().any(|(k, _)| *k == w);
        let t = if is_keyword {
            Tok::Keyword(w)
        } else {
            Tok::Name(w)
        };
        return Some((Some(t), word));
    }
    if let Some(k) = SYMBOLS.iter().find(|k| s.starts_with(**k)) {
        return Some((Some(Tok::Keyword(k)), k.len()));
    }
    let digits = s.bytes().take(3).take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        return Some((Some(Tok::Frame(&s[..digits])), digits));
    }
    if let Some(n) = inline_len(s) {
        return Some((Some(Tok::Inline(&s[..n])), n));
    }
    if let Some(n) = s.strip_prefix('{').and_then(|b| block_len(b, "}")) {
        return Some((Some(Tok::Block(&s[..=n])), n + 1));
    }
    // Frontmatter is hidden wherever it is.
    if let Some(n) = s.strip_prefix("---").and_then(|b| block_len(b, "---")) {
        return Some((None, n + 3));
    }
    if s.starts_with("%%") || s.starts_with("//") {
        return Some((None, s.find('\n').unwrap_or(s.len())));
    }
    let comment = s.strip_prefix("/*")?;
    Some((None, comment.find("*/")? + 4))
}

fn lex(src: &str) -> Result<Vec<Tok<'_>>> {
    let mut toks = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let Some((tok, len)) = lex_one(&src[pos..]) else {
            let line = src[..pos].matches('\n').count() + 1;
            let ch = src[pos..].chars().next().unwrap_or(' ');
            return Err(Error::Parse(format!(
                "eventmodeling: unexpected character `{ch}` on line {line}"
            )));
        };
        toks.extend(tok);
        pos += len;
    }
    Ok(toks)
}

/// A frame as written, before its data block is looked up.
struct RawFrame<'a> {
    frame: EventFrame,
    reference: Option<&'a str>,
}

struct Parser<'a> {
    toks: Vec<Tok<'a>>,
    at: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Tok<'a> {
        self.toks.get(self.at).copied().unwrap_or(Tok::Eof)
    }

    fn unexpected<T>(&self, wanted: &str) -> Result<T> {
        let found = describe(self.peek());
        Err(Error::Parse(format!(
            "eventmodeling: expected {wanted} but found {found}"
        )))
    }

    fn eat(&mut self, k: &str) -> bool {
        let found = self.peek() == Tok::Keyword(k);
        self.at += usize::from(found);
        found
    }

    fn expect(&mut self, k: &str) -> Result<()> {
        if self.eat(k) {
            return Ok(());
        }
        self.unexpected(&format!("`{k}`"))
    }

    fn name(&mut self) -> Result<&'a str> {
        let Tok::Name(n) = self.peek() else {
            return self.unexpected("a name");
        };
        self.at += 1;
        Ok(n)
    }

    /// `QualifiedName`.
    fn qualified_name(&mut self) -> Result<String> {
        let mut name = self.name()?.to_string();
        while self.eat(".") {
            name.push('.');
            name.push_str(self.name()?);
        }
        Ok(name)
    }

    fn frame_name(&mut self) -> Result<&'a str> {
        let Tok::Frame(n) = self.peek() else {
            return self.unexpected("a frame number");
        };
        self.at += 1;
        Ok(n)
    }

    /// `EmModelEntityType`, if there is one.
    fn entity(&mut self) -> Option<EventEntity> {
        let Tok::Keyword(k) = self.peek() else {
            return None;
        };
        let (_, entity) = ENTITIES.iter().find(|(name, _)| *name == k)?;
        self.at += 1;
        Some(*entity)
    }

    /// The `` `json` `` in front of data. Whether there was one.
    fn data_type(&mut self) -> Result<bool> {
        if !self.eat("`") {
            return Ok(false);
        }
        match self.peek() {
            Tok::Keyword(k) if DATA_TYPES.contains(&k) => self.at += 1,
            _ => return self.unexpected("a data type"),
        }
        self.expect("`")?;
        Ok(true)
    }

    /// `EmDataBlock`.
    fn data_block(&mut self) -> Result<&'a str> {
        self.data_type()?;
        let Tok::Block(b) = self.peek() else {
            return self.unexpected("a data block");
        };
        self.at += 1;
        Ok(b)
    }

    /// `EmTimeFrame` or `EmResetFrame`, after its keyword.
    fn frame(&mut self, reset: bool) -> Result<RawFrame<'a>> {
        let name = self.frame_name()?.to_string();
        let Some(entity) = self.entity() else {
            return self.unexpected("an entity type");
        };
        let identifier = self.qualified_name()?;
        let mut sources = Vec::new();
        while self.eat("->>") {
            sources.push(self.frame_name()?.to_string());
        }
        let mut reference = None;
        if self.eat("[[") {
            reference = Some(self.name()?);
            self.expect("]]")?;
        }
        let typed = self.data_type()?;
        let data = match self.peek() {
            Tok::Inline(d) => {
                self.at += 1;
                Some(EventData::Inline(inside(d, "{")))
            }
            _ if typed => return self.unexpected("inline data"),
            _ => None,
        };
        Ok(RawFrame {
            frame: EventFrame {
                name,
                entity,
                identifier,
                reset,
                sources,
                data,
            },
            reference,
        })
    }

    /// `EmGwtStatement+`.
    fn statements(&mut self) -> Result<()> {
        if self.entity().is_none() {
            return self.unexpected("an entity type");
        }
        self.name()?;
        while self.entity().is_some() {
            self.name()?;
        }
        Ok(())
    }

    /// The grammar's `EventModel`.
    fn document(&mut self, d: &mut EventModel) -> Result<()> {
        self.expect(HEADER)?;
        let mut frames = Vec::new();
        let mut blocks = Vec::new();
        while self.peek() != Tok::Eof {
            if self.eat("tf") || self.eat("timeframe") {
                frames.push(self.frame(false)?);
            } else if self.eat("rf") || self.eat("resetframe") {
                frames.push(self.frame(true)?);
            } else if self.eat("data") {
                blocks.push((self.name()?, self.data_block()?));
            } else if self.eat("entity") {
                // This and the next two are read, but not drawn.
                self.qualified_name()?;
            } else if self.eat("note") {
                self.frame_name()?;
                self.data_block()?;
            } else if self.eat("gwt") {
                self.frame_name()?;
                self.expect("given")?;
                self.statements()?;
                if self.eat("when") {
                    self.statements()?;
                }
                self.expect("then")?;
                self.statements()?;
            } else {
                match self.peek() {
                    Tok::AccDescr(v) => d.acc_descr = Some(super::treemap::acc_descr(v)),
                    Tok::AccTitle(v) => {
                        let v = super::xychart::sanitize(v);
                        d.acc_title = Some(v.trim_start().to_string());
                    }
                    // Not drawn.
                    Tok::Title => {}
                    _ => return self.unexpected("a statement"),
                }
                self.at += 1;
            }
        }
        let with_block = |raw: RawFrame| {
            let mut frame = raw.frame;
            // A block that is not there leaves the inline data.
            let block = blocks.iter().find(|(n, _)| Some(*n) == raw.reference);
            if let Some((_, b)) = block {
                frame.data = Some(EventData::Block(inside(b, "{\n")));
            }
            frame
        };
        d.frames = frames.into_iter().map(with_block).collect();
        Ok(())
    }
}

/// What mermaid shows of a piece of data: what is after the first `open` and
/// before the last `}`, less one more character, which is meant to be the blank
/// or line break there. (Where there is no `open`, JavaScript's -1 makes this
/// start one character early, and where there is no `}` nothing is left.)
fn inside(data: &str, open: &str) -> String {
    let start = data.find(open).map_or(open.len() - 1, |i| i + open.len());
    let body = data.get(start..).unwrap_or("");
    let body = &body[..body.rfind('}').unwrap_or(0)];
    let mut chars = body.chars();
    match chars.next_back() {
        // Half of a surrogate pair is left.
        Some(c) if c.len_utf16() == 2 => format!("{}\u{fffd}", chars.as_str()),
        _ => chars.as_str().to_string(),
    }
}

/// Parse an event model. `original` is the full source (frontmatter and
/// directives included, for the configuration); `source` is the diagram text
/// with the frontmatter stripped.
pub fn parse(original: &str, source: &str) -> Result<EventModel> {
    let text = source.replace("\r\n", "\n").replace('\r', "\n");
    let text = super::ishikawa::remove_comments(&super::state::remove_directives(&text));
    let text = super::state::encode_entities(text.trim_start());
    let toks = lex(&text)?;

    let entries = config::entries(original);
    let get = |k: &str| config::get(&entries, k).map(str::trim);
    let theme = get("theme").and_then(super::theme_from_str);
    let mut d = EventModel {
        theme: theme.unwrap_or(Theme::Default),
        theme_explicit: theme.is_some(),
        theme_variables: config::theme_variables(&entries),
        padding: get("eventmodeling.padding")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(30.0),
        use_max_width: get("eventmodeling.useMaxWidth") != Some("false"),
        ..EventModel::default()
    };
    Parser { toks, at: 0 }.document(&mut d)?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(body: &str) -> Result<EventModel> {
        let s = format!("eventmodeling\n{body}");
        parse(&s, &s)
    }

    fn data(body: &str) -> Option<EventData> {
        p(body).unwrap().frames.swap_remove(0).data
    }

    #[test]
    fn reads_frames() {
        let d = p("tf 1 ui A resetframe 02command B . C->>1->>333").unwrap();
        assert_eq!(d.frames.len(), 2);
        let f = &d.frames[1];
        assert_eq!((&*f.name, f.entity), ("02", EventEntity::Command));
        assert_eq!((&*f.identifier, f.reset), ("B.C", true));
        assert_eq!(f.sources, ["1", "333"]);
        assert!(p("").unwrap().frames.is_empty());
    }

    #[test]
    fn hides_comments() {
        let d = p("tf 01 // c\n /* tf\n 02 */ ui %% c\n---\nx\n---\nA").unwrap();
        assert_eq!(d.frames.len(), 1);
        assert!(p("/* open").is_err());
    }

    #[test]
    fn inline_data_loses_its_last_character() {
        let inline = |s: &str| {
            let Some(EventData::Inline(d)) = data(&format!("tf 1 ui A {s}")) else {
                unreachable!()
            };
            d
        };
        assert_eq!(inline("{ a: {b} }"), " a: {b}");
        assert_eq!(inline("`json`{ab}"), "a");
        assert_eq!(inline("{a\u{1f600}}"), "a\u{fffd}");
        assert_eq!(inline("{}"), "");
        assert_eq!(inline("'text'"), "");
        assert_eq!(inline("\"x { y } z\""), " y");
    }

    #[test]
    fn data_blocks_replace_inline_data() {
        let block = |s: &str| Some(EventData::Block(s.to_string()));
        assert_eq!(
            data("tf 1 ui A [[D]] { x }\ndata D `md` {\n  a\n }\n}\ndata D {\n}"),
            block("  a\n }")
        );
        assert_eq!(data("tf 1 ui A [[D]]\ndata D\n{\n}"), block(""));
        // An empty block runs on to the end of the next one.
        assert_eq!(
            data("tf 1 ui A [[D]]\ndata D {\n}\ndata E {\n e\n}\n"),
            block("}\ndata E {\n e")
        );
        // The blanks after the brace hide it from mermaid.
        assert_eq!(data("tf 1 ui A [[D]]\ndata D { \n a\n}"), block(" \n a"));
        assert_eq!(
            data("tf 1 ui A [[E]] { x }"),
            Some(EventData::Inline(" x".into()))
        );
    }

    #[test]
    fn reads_what_is_not_drawn() {
        let d = p("entity A.B\nnote 01 `md` {\n # x\n}\ngwt 1 given evt A cmd B when ui C then rmo D\ntf 1 ui A");
        assert_eq!(d.unwrap().frames.len(), 1);
    }

    #[test]
    fn titles_follow_something_on_their_line() {
        let s = "eventmodeling title T\ntf 1 ui A accTitle: B  c\ntf 2 ui D\taccDescr {\n e\n}";
        let d = parse(s, s).unwrap();
        assert_eq!(d.frames.len(), 2);
        assert_eq!(d.acc_title.as_deref(), Some("accTitle: B  c"));
        assert_eq!(d.acc_descr.as_deref(), Some("\taccDescr {\ne\n}"));
        assert!(p("tf 1 ui A\n  accTitle: B").is_err());
    }

    #[test]
    fn rejects_what_mermaid_rejects() {
        for body in [
            "title T",
            "accTitle: T",
            "tf 1 ui text",
            "tf 1 ui data.A",
            "tf 1234 ui A",
            "tf a ui A",
            "tf 1 view A",
            "tf 1 ui",
            "tf 1 ui A-B",
            "tf 1 ui A {\n a\n}",
            "tf 1 ui A `yaml`{ a }",
            "tf 1 ui A `json`",
            "tf 1 ui A { a } ->> 2",
            "data D { a: 1 }",
            "gwt 1 given evt B",
            "# c",
        ] {
            assert!(p(body).is_err(), "{body:?} should not parse");
        }
        for s in ["eventmodelingx", "eventmodeling-beta"] {
            assert!(crate::parser::parse(s).is_err());
        }
    }
}
