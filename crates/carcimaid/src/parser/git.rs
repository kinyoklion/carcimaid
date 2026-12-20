//! Parser for mermaid git graphs (`gitGraph`).
//!
//! mermaid 11 parses git graphs with a langium grammar (`gitGraph.langium` in
//! `@mermaid-js/parser`) and then replays the statements against `gitGraphAst`,
//! the database that tracks branches, the checked-out branch's head and the
//! commits. This module ports both: a lexer and recursive-descent parser for
//! the grammar, and [`GitDb`] for the database, including its error checks.
//!
//! A commit without an `id:` is named `<seq>-<7 hex digits>`, the digits drawn
//! from `Math.random`. The oracle runs Chromium with V8's `--random-seed=1`, so
//! [`V8Random`] replays V8's seeded generator to give the same names.

use std::collections::HashMap;

use crate::ir::{GitCommit, GitCommitType, GitDiagram, GitDirection};
use crate::{Error, Result};

/// The `config.gitGraph` options the parser needs.
#[derive(Debug, Clone)]
pub struct GitParseConfig {
    /// `mainBranchName` (default `main`).
    pub main_branch_name: String,
    /// `mainBranchOrder` (default `0`).
    pub main_branch_order: f64,
}

impl Default for GitParseConfig {
    fn default() -> Self {
        GitParseConfig {
            main_branch_name: "main".to_string(),
            main_branch_order: 0.0,
        }
    }
}

/// Parse a git graph body (frontmatter already stripped).
pub fn parse(source: &str, config: &GitParseConfig) -> Result<GitDiagram> {
    let source = preprocess(source);
    let toks = lex(&source)?;
    let mut p = Parser { toks, pos: 0 };
    let ast = p.document()?;

    let mut db = GitDb::new(config);
    for st in &ast.statements {
        db.apply(st)?;
    }
    let branches = db.branches_in_order();
    Ok(GitDiagram {
        direction: ast.dir.unwrap_or_default(),
        title: ast.title,
        acc_title: ast.acc_title,
        acc_descr: ast.acc_descr,
        commits: db.commits,
        branches,
        ..Default::default()
    })
}

/// mermaid's preprocessing: `%%{…}%%` directives and whole `%%` comment lines
/// are removed before the parser sees the text, and line endings normalised.
fn preprocess(source: &str) -> String {
    let source = source.replace("\r\n", "\n");
    let mut s = String::with_capacity(source.len());
    let mut rest = source.as_str();
    while let Some(i) = rest.find("%%{") {
        s.push_str(&rest[..i]);
        match rest[i..].find("}%%") {
            Some(j) => rest = &rest[i + j + 3..],
            None => rest = "",
        }
    }
    s.push_str(rest);
    // `cleanupComments`: /^\s*%%(?!{)[^\n]+\n?/gm
    let mut out = String::with_capacity(s.len());
    for line in s.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("%%") && !t.starts_with("%%{") && t.trim_end().len() > 2 {
            continue;
        }
        out.push_str(line);
    }
    out.trim_start().to_string()
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    /// A keyword (`commit`, `id:`, `LR`, …).
    Kw(&'static str),
    /// `STRING`, already unquoted and unescaped.
    Str(String),
    /// `REFERENCE`: a bare branch name.
    Ref(String),
    /// `INT`.
    Int(f64),
    Newline,
    AccTitle(String),
    AccDescr(String),
    Title(String),
    Eof,
}

/// The grammar's keywords, longest first (Chevrotain tries them in that order).
const KEYWORDS: &[&str] = &[
    "cherry-pick",
    "HIGHLIGHT",
    "checkout",
    "gitGraph:",
    "gitGraph",
    "REVERSE",
    "parent:",
    "branch",
    "commit",
    "NORMAL",
    "order:",
    "switch",
    "merge",
    "type:",
    "msg:",
    "tag:",
    "id:",
    "BT",
    "LR",
    "TB",
    ":",
];

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Length of a `REFERENCE` (`/\w([-\./\w]*[-\w])?/`) match at the start of `s`.
fn reference_len(s: &str) -> usize {
    let b = s.as_bytes();
    if b.is_empty() || !is_word(b[0] as char) {
        return 0;
    }
    let mut end = 1;
    let mut last_ok = 1;
    while end < b.len() {
        let c = b[end] as char;
        if is_word(c) || c == '-' {
            end += 1;
            last_ok = end;
        } else if c == '.' || c == '/' {
            end += 1;
        } else {
            break;
        }
    }
    last_ok
}

/// Length of an `INT` (`/0|[1-9][0-9]*(?!\.)/`) match at the start of `s`.
fn int_len(s: &str) -> usize {
    let b = s.as_bytes();
    if b.first() == Some(&b'0') {
        return 1;
    }
    let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if n == 0 {
        return 0;
    }
    // `(?!\.)` backtracks: drop digits until no `.` follows.
    let mut n = n;
    while n > 0 && b.get(n) == Some(&b'.') {
        n -= 1;
    }
    n
}

/// Length of a `STRING` match at the start of `s`.
fn string_len(s: &str) -> usize {
    let mut it = s.char_indices();
    let Some((_, q)) = it.next() else { return 0 };
    if q != '"' && q != '\'' {
        return 0;
    }
    let mut escaped = false;
    for (i, c) in it {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == q {
            return i + 1;
        }
    }
    0
}

/// langium's `convertString`: drop the quotes and resolve backslash escapes.
fn convert_string(raw: &str) -> String {
    let inner = &raw[1..raw.len() - 1];
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('b') => out.push('\u{8}'),
                Some('f') => out.push('\u{c}'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('v') => out.push('\u{b}'),
                Some('0') => out.push('\0'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The rest of the line from `s`, stopping before a `%%` comment.
pub(super) fn line_until_comment(s: &str) -> &str {
    let line = &s[..s.find(['\n', '\r']).unwrap_or(s.len())];
    match line.find("%%") {
        Some(i) => &line[..i],
        None => line,
    }
}

/// Collapse runs of two or more spaces/tabs to one space.
pub(super) fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            run += 1;
            if run == 1 {
                out.push(c);
            } else if run == 2 {
                out.pop();
                out.push(' ');
            }
        } else {
            run = 0;
            out.push(c);
        }
    }
    out
}

/// Try the common `accTitle` / `accDescr` / `title` terminals at `s`,
/// returning the token and its length.
fn common_terminal(s: &str) -> Option<(Tok, usize)> {
    if let Some(rest) = s.strip_prefix("accDescr") {
        let r = rest.trim_start_matches([' ', '\t']);
        if let Some(r) = r.strip_prefix(':') {
            let v = line_until_comment(r);
            let len = s.len() - r.len() + v.len();
            return Some((Tok::AccDescr(collapse_ws(v.trim())), len));
        }
        let r = rest.trim_start();
        if let Some(r) = r.strip_prefix('{') {
            let close = r.find('}')?;
            let body = &r[..close];
            let len = s.len() - r.len() + close + 1;
            // `.replace(/^\s*/gm, '').replace(/\s+$/gm, '')` and friends.
            let lines: Vec<String> = body
                .split('\n')
                .map(|l| collapse_ws(l.trim()))
                .filter(|l| !l.is_empty())
                .collect();
            return Some((Tok::AccDescr(lines.join("\n")), len));
        }
        return None;
    }
    if let Some(rest) = s.strip_prefix("accTitle") {
        let r = rest.trim_start_matches([' ', '\t']).strip_prefix(':')?;
        let v = line_until_comment(r);
        let len = s.len() - r.len() + v.len();
        return Some((Tok::AccTitle(collapse_ws(v.trim())), len));
    }
    if let Some(rest) = s.strip_prefix("title") {
        if rest.starts_with([' ', '\t']) {
            let v = line_until_comment(rest);
            return Some((Tok::Title(collapse_ws(v.trim())), 5 + v.len()));
        }
        return Some((Tok::Title(String::new()), 5));
    }
    None
}

fn lex(src: &str) -> Result<Vec<Tok>> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let rest = &src[i..];
        let c = rest.chars().next().unwrap_or(' ');
        // Hidden: whitespace and `%%` comments.
        if c == ' ' || c == '\t' {
            i += 1;
            continue;
        }
        if rest.starts_with("%%") {
            i += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if c == '\n' {
            toks.push(Tok::Newline);
            i += 1;
            continue;
        }
        if c == '\r' && rest[1..].starts_with('\n') {
            toks.push(Tok::Newline);
            i += 2;
            continue;
        }
        // Keywords, unless a terminal (`REFERENCE`) matches a longer run.
        if let Some(kw) = KEYWORDS.iter().find(|k| rest.starts_with(**k)) {
            let mut ok = true;
            if *kw == "gitGraph" {
                // `gitGraph(?:(?=%%)|(?!\S))`
                let after = &rest[kw.len()..];
                ok = after.is_empty()
                    || after.starts_with("%%")
                    || after.starts_with(char::is_whitespace);
            }
            if ok && reference_len(rest) <= kw.len() {
                toks.push(Tok::Kw(kw));
                i += kw.len();
                continue;
            }
        }
        if let Some((t, len)) = common_terminal(rest) {
            toks.push(t);
            i += len;
            continue;
        }
        let n = int_len(rest);
        if n > 0 {
            toks.push(Tok::Int(rest[..n].parse().unwrap_or(0.0)));
            i += n;
            continue;
        }
        let n = string_len(rest);
        if n > 0 {
            toks.push(Tok::Str(convert_string(&rest[..n])));
            i += n;
            continue;
        }
        let n = reference_len(rest);
        if n > 0 {
            toks.push(Tok::Ref(rest[..n].to_string()));
            i += n;
            continue;
        }
        return Err(Error::Parse(format!(
            "gitGraph: unexpected character {c:?} at offset {i}"
        )));
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// A parsed statement (the grammar's `Statement` alternatives).
#[derive(Debug, Clone)]
enum Stmt {
    Commit {
        id: Option<String>,
        message: Option<String>,
        tags: Vec<String>,
        kind: Option<GitCommitType>,
    },
    Branch {
        name: String,
        order: Option<f64>,
    },
    Merge {
        branch: String,
        id: Option<String>,
        tags: Vec<String>,
        kind: Option<GitCommitType>,
    },
    Checkout(String),
    CherryPick {
        id: Option<String>,
        tags: Vec<String>,
        parent: Option<String>,
    },
}

#[derive(Debug, Default)]
struct Ast {
    dir: Option<GitDirection>,
    title: Option<String>,
    acc_title: Option<String>,
    acc_descr: Option<String>,
    statements: Vec<Stmt>,
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos]
    }

    fn bump(&mut self) -> Tok {
        let t = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn err<T>(&self, what: &str) -> Result<T> {
        Err(Error::Parse(format!(
            "gitGraph: expected {what}, found {:?}",
            self.peek()
        )))
    }

    fn kw(&mut self, k: &str) -> bool {
        if matches!(self.peek(), Tok::Kw(x) if *x == k) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eol(&mut self) -> Result<()> {
        match self.peek() {
            Tok::Eof => Ok(()),
            Tok::Newline => {
                while matches!(self.peek(), Tok::Newline) {
                    self.bump();
                }
                Ok(())
            }
            _ => self.err("end of line"),
        }
    }

    fn string(&mut self) -> Result<String> {
        match self.bump() {
            Tok::Str(s) => Ok(s),
            t => Err(Error::Parse(format!(
                "gitGraph: expected a string, found {t:?}"
            ))),
        }
    }

    /// `(REFERENCE | STRING)`
    fn name(&mut self) -> Result<String> {
        match self.bump() {
            Tok::Str(s) | Tok::Ref(s) => Ok(s),
            t => Err(Error::Parse(format!(
                "gitGraph: expected a branch name, found {t:?}"
            ))),
        }
    }

    fn commit_type(&mut self) -> Result<GitCommitType> {
        match self.bump() {
            Tok::Kw("NORMAL") => Ok(GitCommitType::Normal),
            Tok::Kw("REVERSE") => Ok(GitCommitType::Reverse),
            Tok::Kw("HIGHLIGHT") => Ok(GitCommitType::Highlight),
            t => Err(Error::Parse(format!(
                "gitGraph: expected a commit type, found {t:?}"
            ))),
        }
    }

    fn document(&mut self) -> Result<Ast> {
        let mut ast = Ast::default();
        while matches!(self.peek(), Tok::Newline) {
            self.bump();
        }
        // ('gitGraph' | 'gitGraph' ':' | 'gitGraph:' | 'gitGraph' Direction ':')
        if self.kw("gitGraph:") {
        } else if self.kw("gitGraph") {
            let dir = match self.peek() {
                Tok::Kw("LR") => Some(GitDirection::LR),
                Tok::Kw("TB") => Some(GitDirection::TB),
                Tok::Kw("BT") => Some(GitDirection::BT),
                _ => None,
            };
            if let Some(d) = dir {
                self.bump();
                if !self.kw(":") {
                    return self.err("`:` after the direction");
                }
                ast.dir = Some(d);
            } else {
                self.kw(":");
            }
        } else {
            return self.err("`gitGraph`");
        }
        loop {
            match self.peek().clone() {
                Tok::Eof => break,
                Tok::Newline => {
                    self.bump();
                }
                Tok::AccTitle(v) => {
                    self.bump();
                    ast.acc_title = Some(v);
                    self.eol()?;
                }
                Tok::AccDescr(v) => {
                    self.bump();
                    ast.acc_descr = Some(v);
                    self.eol()?;
                }
                Tok::Title(v) => {
                    self.bump();
                    ast.title = Some(v);
                    self.eol()?;
                }
                _ => {
                    let st = self.statement()?;
                    ast.statements.push(st);
                }
            }
        }
        Ok(ast)
    }

    fn statement(&mut self) -> Result<Stmt> {
        let st = match self.bump() {
            Tok::Kw("commit") => {
                let (mut id, mut message, mut tags, mut kind) = (None, None, Vec::new(), None);
                loop {
                    if self.kw("id:") {
                        id = Some(self.string()?);
                    } else if self.kw("msg:") || matches!(self.peek(), Tok::Str(_)) {
                        // `'msg:'? message=STRING`
                        message = Some(self.string()?);
                    } else if self.kw("tag:") {
                        tags.push(self.string()?);
                    } else if self.kw("type:") {
                        kind = Some(self.commit_type()?);
                    } else {
                        break;
                    }
                }
                Stmt::Commit {
                    id,
                    message,
                    tags,
                    kind,
                }
            }
            Tok::Kw("branch") => {
                let name = self.name()?;
                let mut order = None;
                if self.kw("order:") {
                    match self.bump() {
                        Tok::Int(n) => order = Some(n),
                        t => {
                            return Err(Error::Parse(format!(
                                "gitGraph: expected a branch order, found {t:?}"
                            )))
                        }
                    }
                }
                Stmt::Branch { name, order }
            }
            Tok::Kw("merge") => {
                let branch = self.name()?;
                let (mut id, mut tags, mut kind) = (None, Vec::new(), None);
                loop {
                    if self.kw("id:") {
                        id = Some(self.string()?);
                    } else if self.kw("tag:") {
                        tags.push(self.string()?);
                    } else if self.kw("type:") {
                        kind = Some(self.commit_type()?);
                    } else {
                        break;
                    }
                }
                Stmt::Merge {
                    branch,
                    id,
                    tags,
                    kind,
                }
            }
            Tok::Kw("checkout") | Tok::Kw("switch") => Stmt::Checkout(self.name()?),
            Tok::Kw("cherry-pick") => {
                let (mut id, mut tags, mut parent) = (None, Vec::new(), None);
                loop {
                    if self.kw("id:") {
                        id = Some(self.string()?);
                    } else if self.kw("tag:") {
                        tags.push(self.string()?);
                    } else if self.kw("parent:") {
                        parent = Some(self.string()?);
                    } else {
                        break;
                    }
                }
                Stmt::CherryPick { id, tags, parent }
            }
            t => return Err(Error::Parse(format!("gitGraph: unexpected token {t:?}"))),
        };
        self.eol()?;
        Ok(st)
    }
}

// ---------------------------------------------------------------------------
// The database (`gitGraphAst.ts`)
// ---------------------------------------------------------------------------

/// V8's `Math.random` under `--random-seed`: xorshift128+ seeded through
/// MurmurHash3's finaliser, generated 64 values at a time into a cache that is
/// then read from the end (`MathRandom::RefillCache`).
#[derive(Debug, Clone)]
pub struct V8Random {
    s0: u64,
    s1: u64,
    cache: Vec<f64>,
}

impl V8Random {
    const CACHE_SIZE: usize = 64;

    pub fn new(seed: u64) -> Self {
        V8Random {
            s0: murmur3(seed),
            s1: murmur3(!seed),
            cache: Vec::new(),
        }
    }

    /// The next `Math.random()` value, in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        if self.cache.is_empty() {
            let mut fresh = Vec::with_capacity(Self::CACHE_SIZE);
            for _ in 0..Self::CACHE_SIZE {
                let mut s1 = self.s0;
                let s0 = self.s1;
                self.s0 = s0;
                s1 ^= s1 << 23;
                s1 ^= s1 >> 17;
                s1 ^= s0;
                s1 ^= s0 >> 26;
                self.s1 = s1;
                let bits = (self.s0 >> 12) | 0x3FF0_0000_0000_0000;
                fresh.push(f64::from_bits(bits) - 1.0);
            }
            // Popping from the end reads the cache last-to-first, as V8 does.
            self.cache = fresh;
        }
        self.cache.pop().unwrap_or(0.0)
    }
}

fn murmur3(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^= h >> 33;
    h
}

/// The seed the oracle passes V8 (`--random-seed=1`).
const RANDOM_SEED: u64 = 1;
/// `Math.random` calls mermaid makes before the git graph's first generated
/// id, so the ids line up with the oracle's.
const RANDOM_CALLS_BEFORE_PARSE: usize = 1;

struct GitDb {
    commits: Vec<GitCommit>,
    index: HashMap<String, usize>,
    head: Option<usize>,
    /// Branch name → (tip commit id, order), in creation order.
    branches: Vec<(String, Option<String>, Option<f64>)>,
    curr_branch: String,
    seq: usize,
    rng: V8Random,
}

impl GitDb {
    fn new(config: &GitParseConfig) -> Self {
        let mut rng = V8Random::new(RANDOM_SEED);
        for _ in 0..RANDOM_CALLS_BEFORE_PARSE {
            rng.next_f64();
        }
        GitDb {
            commits: Vec::new(),
            index: HashMap::new(),
            head: None,
            branches: vec![(
                config.main_branch_name.clone(),
                None,
                Some(config.main_branch_order),
            )],
            curr_branch: config.main_branch_name.clone(),
            seq: 0,
            rng,
        }
    }

    /// `random({ length: 7 })`.
    fn random_id(&mut self) -> String {
        const HEX: &[u8] = b"0123456789abcdef";
        (0..7)
            .map(|_| HEX[(self.rng.next_f64() * 16.0).floor() as usize] as char)
            .collect()
    }

    /// `seq + '-' + getID()`
    fn gen_id(&mut self) -> String {
        let r = self.random_id();
        format!("{}-{r}", self.seq)
    }

    fn branch_tip(&self, name: &str) -> Option<Option<String>> {
        self.branches
            .iter()
            .find(|b| b.0 == name)
            .map(|b| b.1.clone())
    }

    fn set_branch_tip(&mut self, name: &str, id: &str) {
        if let Some(b) = self.branches.iter_mut().find(|b| b.0 == name) {
            b.1 = Some(id.to_string());
        }
    }

    fn get(&self, id: &str) -> Option<&GitCommit> {
        self.index.get(id).map(|&i| &self.commits[i])
    }

    /// `commits.set(id, commit)`: a reused id keeps its original position in
    /// the map but takes the new value.
    fn insert(&mut self, c: GitCommit) -> usize {
        let i = match self.index.get(&c.id) {
            Some(&i) => {
                self.commits[i] = c;
                i
            }
            None => {
                self.commits.push(c);
                let i = self.commits.len() - 1;
                self.index.insert(self.commits[i].id.clone(), i);
                i
            }
        };
        self.head = Some(i);
        let (id, branch) = (self.commits[i].id.clone(), self.curr_branch.clone());
        self.set_branch_tip(&branch, &id);
        i
    }

    fn head_id(&self) -> Option<String> {
        self.head.map(|i| self.commits[i].id.clone())
    }

    fn apply(&mut self, st: &Stmt) -> Result<()> {
        match st {
            Stmt::Commit {
                id,
                message,
                tags,
                kind,
            } => {
                let id = match id.as_deref() {
                    Some(id) if !id.is_empty() => id.to_string(),
                    _ => self.gen_id(),
                };
                let c = GitCommit {
                    id,
                    message: message.clone().unwrap_or_default(),
                    seq: self.seq,
                    kind: kind.unwrap_or(GitCommitType::Normal),
                    custom_type: None,
                    custom_id: false,
                    tags: tags.clone(),
                    parents: self.head_id().into_iter().collect(),
                    branch: self.curr_branch.clone(),
                };
                self.seq += 1;
                self.insert(c);
            }
            Stmt::Branch { name, order } => {
                if self.branch_tip(name).is_some() {
                    return Err(Error::Parse(format!(
                        "Trying to create an existing branch. (Help: Either use a new name if you want create a new branch or try using \"checkout {name}\")"
                    )));
                }
                let tip = self.head_id();
                // The parser passes `order ?? 0`.
                self.branches
                    .push((name.clone(), tip, Some(order.unwrap_or(0.0))));
                self.checkout(name)?;
            }
            Stmt::Merge {
                branch,
                id,
                tags,
                kind,
            } => self.merge(branch, id.as_deref().unwrap_or(""), tags, *kind)?,
            Stmt::Checkout(name) => self.checkout(name)?,
            Stmt::CherryPick { id, tags, parent } => {
                self.cherry_pick(id.as_deref().unwrap_or(""), tags, parent.as_deref())?
            }
        }
        Ok(())
    }

    fn checkout(&mut self, name: &str) -> Result<()> {
        let Some(tip) = self.branch_tip(name) else {
            return Err(Error::Parse(format!(
                "Trying to checkout branch which is not yet created. (Help try using \"branch {name}\")"
            )));
        };
        self.curr_branch = name.to_string();
        self.head = tip.and_then(|id| self.index.get(&id).copied());
        Ok(())
    }

    fn merge(
        &mut self,
        other: &str,
        custom_id: &str,
        tags: &[String],
        kind: Option<GitCommitType>,
    ) -> Result<()> {
        let current_tip = self.branch_tip(&self.curr_branch).flatten();
        let other_tip = self.branch_tip(other).flatten();
        let current = current_tip.as_deref().and_then(|id| self.get(id));
        let other_commit = other_tip.as_deref().and_then(|id| self.get(id));
        if let (Some(c), Some(_)) = (current, other_commit) {
            if c.branch == other {
                return Err(Error::Parse(format!(
                    "Cannot merge branch '{other}' into itself."
                )));
            }
        }
        if self.curr_branch == other {
            return Err(Error::Parse(
                "Incorrect usage of \"merge\". Cannot merge a branch to itself".into(),
            ));
        }
        let Some(current) = current else {
            return Err(Error::Parse(format!(
                "Incorrect usage of \"merge\". Current branch ({})has no commits",
                self.curr_branch
            )));
        };
        if self.branch_tip(other).is_none() {
            return Err(Error::Parse(format!(
                "Incorrect usage of \"merge\". Branch to be merged ({other}) does not exist"
            )));
        }
        let Some(other_commit) = other_commit else {
            return Err(Error::Parse(format!(
                "Incorrect usage of \"merge\". Branch to be merged ({other}) has no commits"
            )));
        };
        if current.id == other_commit.id {
            return Err(Error::Parse(
                "Incorrect usage of \"merge\". Both branches have same head".into(),
            ));
        }
        if !custom_id.is_empty() && self.index.contains_key(custom_id) {
            return Err(Error::Parse(format!(
                "Incorrect usage of \"merge\". Commit with id:{custom_id} already exists, use different custom id"
            )));
        }
        let id = if custom_id.is_empty() {
            self.gen_id()
        } else {
            custom_id.to_string()
        };
        let parents = match self.head_id() {
            Some(h) => vec![h, other_tip.unwrap_or_default()],
            None => Vec::new(),
        };
        let c = GitCommit {
            id,
            message: format!("merged branch {other} into {}", self.curr_branch),
            seq: self.seq,
            kind: GitCommitType::Merge,
            custom_type: kind,
            custom_id: !custom_id.is_empty(),
            tags: tags.to_vec(),
            parents,
            branch: self.curr_branch.clone(),
        };
        self.seq += 1;
        self.insert(c);
        Ok(())
    }

    fn cherry_pick(
        &mut self,
        source_id: &str,
        tags: &[String],
        parent: Option<&str>,
    ) -> Result<()> {
        let Some(source) = self
            .get(source_id)
            .cloned()
            .filter(|_| !source_id.is_empty())
        else {
            return Err(Error::Parse(
                "Incorrect usage of \"cherryPick\". Source commit id should exist and provided"
                    .into(),
            ));
        };
        let parent = parent.filter(|p| !p.is_empty());
        if let Some(p) = parent {
            if !source.parents.iter().any(|x| x == p) {
                return Err(Error::Parse(
                    "Invalid operation: The specified parent commit is not an immediate parent of the cherry-picked commit."
                        .into(),
                ));
            }
        }
        if source.kind == GitCommitType::Merge && parent.is_none() {
            return Err(Error::Parse(
                "Incorrect usage of cherry-pick: If the source commit is a merge commit, an immediate parent commit must be specified."
                    .into(),
            ));
        }
        if source.branch == self.curr_branch {
            return Err(Error::Parse(
                "Incorrect usage of \"cherryPick\". Source commit is already on current branch"
                    .into(),
            ));
        }
        let tip = self.branch_tip(&self.curr_branch).flatten();
        if tip.as_deref().and_then(|id| self.get(id)).is_none() {
            return Err(Error::Parse(format!(
                "Incorrect usage of \"cherry-pick\". Current branch ({})has no commits",
                self.curr_branch
            )));
        }
        let id = self.gen_id();
        let tags = if tags.is_empty() {
            let suffix = if source.kind == GitCommitType::Merge {
                format!("|parent:{}", parent.unwrap_or(""))
            } else {
                String::new()
            };
            vec![format!("cherry-pick:{}{suffix}", source.id)]
        } else {
            tags.iter().filter(|t| !t.is_empty()).cloned().collect()
        };
        let parents = match self.head_id() {
            Some(h) => vec![h, source.id.clone()],
            None => Vec::new(),
        };
        let c = GitCommit {
            id,
            message: format!("cherry-picked {} into {}", source.message, self.curr_branch),
            seq: self.seq,
            kind: GitCommitType::CherryPick,
            custom_type: None,
            custom_id: false,
            tags,
            parents,
            branch: self.curr_branch.clone(),
        };
        self.seq += 1;
        self.insert(c);
        Ok(())
    }

    /// `getBranchesAsObjArray`: branches sorted (stably) by their order.
    fn branches_in_order(&self) -> Vec<String> {
        let mut v: Vec<(f64, &str)> = self
            .branches
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let order =
                    b.2.unwrap_or_else(|| format!("0.{i}").parse().unwrap_or(0.0));
                (order, b.0.as_str())
            })
            .collect();
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        v.into_iter().map(|(_, n)| n.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v8_random_matches_seeded_chromium() {
        // The first ids the oracle (`--random-seed=1`) gave
        // `commit / branch b / commit / checkout main / merge b`.
        let src = "gitGraph\ncommit\nbranch b\ncommit\ncheckout main\nmerge b\n";
        let d = parse(src, &GitParseConfig::default()).unwrap();
        let ids: Vec<&str> = d.commits.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["0-4ef028f", "1-6ac6247", "2-64e8b03"]);
    }

    #[test]
    fn parses_statements() {
        let src = "gitGraph TB:\n  commit id: \"A\" tag: \"v1\" type: HIGHLIGHT\n  branch feature/x order: 2\n  commit \"msg\"\n  checkout main\n  merge feature/x id: \"M\" type: REVERSE\n  branch rel\n  cherry-pick id: \"A\" parent: \"\"\n";
        let r = parse(src, &GitParseConfig::default());
        // Cherry-picking a commit from the current branch's history is an error
        // only if it is on the same branch: `A` is on main, rel is checked out.
        let d = r.unwrap();
        assert_eq!(d.direction, GitDirection::TB);
        assert_eq!(d.commits[0].tags, ["v1"]);
        assert_eq!(d.commits[0].kind, GitCommitType::Highlight);
        assert_eq!(d.commits[1].message, "msg");
        assert_eq!(d.commits[2].parents, ["A", d.commits[1].id.as_str()]);
        assert_eq!(d.commits[2].custom_type, Some(GitCommitType::Reverse));
        assert_eq!(d.commits[3].tags, ["cherry-pick:A"]);
        assert_eq!(d.branches, ["main", "rel", "feature/x"]);
    }

    #[test]
    fn rejects_merging_a_branch_into_itself() {
        let src = "gitGraph\ncommit\nmerge main\n";
        assert!(parse(src, &GitParseConfig::default()).is_err());
    }
}
