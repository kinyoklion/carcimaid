//! What ZenUML reads off its parse tree: ports of the methods `@zenuml/core`
//! adds to the ANTLR contexts (`From`, `Owner`, `Origin`, `SignatureText`,
//! `getComment`, …) and of the listeners it walks the tree with
//! (`ToCollector` for participants, `MessageCollector`, `FrameBuilder`).

use crate::ir::{ZenChild, ZenRule, ZenumlDiagram};
use crate::parser::zenuml::{js_space, COLOR, COMMENT_CHANNEL, DEFAULT_CHANNEL, ID};

/// The name ZenUML gives the implicit sender of messages that have none.
pub(crate) const STARTER: &str = "_STARTER_";

/// JavaScript truthiness for an optional string.
pub(crate) fn truthy(s: &Option<String>) -> bool {
    s.as_deref().is_some_and(|s| !s.is_empty())
}

/// `a || b` for optional strings.
pub(crate) fn or(a: Option<String>, b: impl FnOnce() -> Option<String>) -> Option<String> {
    if truthy(&a) {
        a
    } else {
        b()
    }
}

/// JavaScript's `String.prototype.trim`.
pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// ZenUML's `formatText`: line breaks and runs of white space become one
/// space, none is kept around `,;.` or after `(` or before `(` and `)`, none
/// at the end, and one pair of surrounding double quotes goes.
pub(crate) fn format_text(text: &str) -> String {
    // .replace(/[\n\r]/g, " ").replace(/\s+/g, " ")
    let mut a: Vec<char> = Vec::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        if js_space(c) {
            if !in_space {
                a.push(' ');
            }
            in_space = true;
        } else {
            a.push(c);
            in_space = false;
        }
    }
    // .replace(/\s*([,;.])\s*/g, "$1")
    let mut b: Vec<char> = Vec::with_capacity(a.len());
    let mut i = 0;
    while i < a.len() {
        let c = a[i];
        if matches!(c, ',' | ';' | '.') {
            while b.last() == Some(&' ') {
                b.pop();
            }
            b.push(c);
            i += 1;
            while i < a.len() && a[i] == ' ' {
                i += 1;
            }
            continue;
        }
        b.push(c);
        i += 1;
    }
    // .replace(/\s*(\()\s*|\s*(\))/g, "$1$2")
    let mut d: Vec<char> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '(' || c == ')' {
            while d.last() == Some(&' ') {
                d.pop();
            }
            d.push(c);
            i += 1;
            if c == '(' {
                while i < b.len() && b[i] == ' ' {
                    i += 1;
                }
            }
            continue;
        }
        d.push(c);
        i += 1;
    }
    // .replace(/\s+$/g, "")
    while d.last() == Some(&' ') {
        d.pop();
    }
    // .replace(/^"(.*)"$/, "$1")
    if d.len() >= 2 && d[0] == '"' && d[d.len() - 1] == '"' {
        d = d[1..d.len() - 1].to_vec();
    }
    d.into_iter().collect()
}

/// Read access to a parsed diagram, with ZenUML's context methods.
pub(crate) struct Tree<'a> {
    pub d: &'a ZenumlDiagram,
}

/// The tree walker's events.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Walk {
    Enter,
    Exit,
}

impl<'a> Tree<'a> {
    pub fn new(d: &'a ZenumlDiagram) -> Self {
        Tree { d }
    }

    pub fn rule(&self, n: usize) -> ZenRule {
        self.d.nodes[n].rule
    }

    pub fn parent(&self, n: usize) -> Option<usize> {
        self.d.nodes[n].parent
    }

    /// The first child rule node of kind `rule` (ANTLR's `ctx.rule()`).
    pub fn child(&self, n: usize, rule: ZenRule) -> Option<usize> {
        self.children(n, rule).into_iter().next()
    }

    /// Every child rule node of kind `rule` (ANTLR's `ctx.rule()` for lists).
    pub fn children(&self, n: usize, rule: ZenRule) -> Vec<usize> {
        self.d.nodes[n]
            .children
            .iter()
            .filter_map(|c| match *c {
                ZenChild::Node(k) if self.d.nodes[k].rule == rule => Some(k),
                _ => None,
            })
            .collect()
    }

    /// The first child token of type `ty`.
    pub fn token(&self, n: usize, ty: u8) -> Option<usize> {
        self.d.nodes[n].children.iter().find_map(|c| match *c {
            ZenChild::Token(t) if self.d.tokens[t].ty == ty => Some(t),
            _ => None,
        })
    }

    /// `prog.block()?.stat()`, `braceBlock.block()?.stat()` and the like: the
    /// statements of a `block` node.
    pub fn stats(&self, block: usize) -> Vec<usize> {
        self.children(block, ZenRule::Stat)
    }

    /// The `block` inside a context's `braceBlock` (`ctx.braceBlock()?.block()`).
    pub fn brace_block(&self, n: usize) -> Option<usize> {
        self.child(n, ZenRule::BraceBlock)
            .and_then(|b| self.child(b, ZenRule::Block))
    }

    /// The source text a node covers, hidden tokens included
    /// (`tokenStream.getText(ctx.getSourceInterval())`).
    pub fn source(&self, n: usize) -> String {
        let node = &self.d.nodes[n];
        let start = self.d.tokens[node.start].start;
        let stop_tok = &self.d.tokens[node.stop];
        let stop = if stop_tok.ty == crate::parser::zenuml::EOF {
            stop_tok.start
        } else {
            stop_tok.stop + 1
        };
        if stop <= start {
            return String::new();
        }
        self.d.code[start..stop.min(self.d.code.len())]
            .iter()
            .collect()
    }

    /// ANTLR's `ctx.getText()`: the node's tokens' text, hidden ones left out.
    pub fn text(&self, n: usize) -> String {
        let mut out = String::new();
        for c in &self.d.nodes[n].children {
            match *c {
                ZenChild::Token(t) => {
                    if self.d.tokens[t].ty != crate::parser::zenuml::EOF {
                        out.push_str(&self.d.tokens[t].text)
                    }
                }
                ZenChild::Node(k) => out.push_str(&self.text(k)),
            }
        }
        out
    }

    pub fn token_text(&self, t: usize) -> &str {
        &self.d.tokens[t].text
    }

    /// `ctx.getFormattedText()`; `parameters` format their parameters one by one.
    pub fn formatted(&self, n: usize) -> String {
        if self.rule(n) == ZenRule::Parameters {
            return self.format_parameters(n);
        }
        format_text(&self.source(n))
    }

    fn format_parameters(&self, n: usize) -> String {
        self.children(n, ZenRule::Parameter)
            .into_iter()
            .map(|p| {
                if let Some(np) = self.child(p, ZenRule::NamedParameter) {
                    let id = self.token(np, ID).map(|t| self.token_text(t)).unwrap_or("");
                    let value = self
                        .child(np, ZenRule::Expr)
                        .map(|e| self.formatted(e))
                        .unwrap_or_default();
                    return format!("{id}={value}");
                }
                if let Some(decl) = self.child(p, ZenRule::Declaration) {
                    let ty = self
                        .child(decl, ZenRule::Type)
                        .map(|t| self.text(t))
                        .unwrap_or_default();
                    let id = self
                        .token(decl, ID)
                        .map(|t| self.token_text(t))
                        .unwrap_or("");
                    return format!("{ty} {id}");
                }
                if let Some(e) = self.child(p, ZenRule::Expr) {
                    return self.formatted(e);
                }
                self.formatted(p)
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    /// `ctx.getComment()`: the `//` comments between the previous
    /// default-channel token and the node, each without its `//`, one per line.
    pub fn comment(&self, n: usize) -> String {
        let index = if self.rule(n) == ZenRule::BraceBlock {
            self.d.nodes[n].stop
        } else {
            self.d.nodes[n].start
        };
        let mut prev = index as isize - 1;
        while prev >= 0 && self.d.tokens[prev as usize].channel != DEFAULT_CHANNEL {
            prev -= 1;
        }
        if prev == index as isize - 1 {
            return String::new();
        }
        let from = (prev + 1) as usize;
        self.d.tokens[from..index]
            .iter()
            .filter(|t| t.channel == COMMENT_CHANNEL)
            .map(|t| t.text.chars().skip(2).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Walk a subtree depth first, the way ANTLR's `ParseTreeWalker` calls a
    /// listener's `enter…`/`exit…` methods.
    pub fn walk(&self, n: usize, f: &mut dyn FnMut(Walk, usize)) {
        f(Walk::Enter, n);
        for c in &self.d.nodes[n].children {
            if let ZenChild::Node(k) = *c {
                self.walk(k, f);
            }
        }
        f(Walk::Exit, n);
    }

    // ---- prog -------------------------------------------------------------

    /// `ProgContext.Starter()`: the `@Starter(x)` participant.
    pub fn starter(&self) -> Option<String> {
        let head = self.child(0, ZenRule::Head)?;
        let exp = self.child(head, ZenRule::StarterExp)?;
        let st = self.child(exp, ZenRule::Starter)?;
        Some(self.formatted(st))
    }

    /// `TitleContext.content()`.
    pub fn title(&self) -> Option<String> {
        let t = self.child(0, ZenRule::Title)?;
        let children = &self.d.nodes[t].children;
        if children.len() < 2 {
            return Some(String::new());
        }
        let text = match children[1] {
            ZenChild::Token(k) => self.token_text(k).to_string(),
            ZenChild::Node(k) => self.text(k),
        };
        Some(js_trim(&text).to_string())
    }

    /// The root block (`prog.block()`).
    pub fn root_block(&self) -> Option<usize> {
        self.child(0, ZenRule::Block)
    }

    // ---- ancestry ---------------------------------------------------------

    /// `ClosestAncestorStat()`: the node itself if a `stat`, else the nearest
    /// `stat` above it.
    pub fn closest_stat(&self, n: usize) -> Option<usize> {
        let mut cur = Some(n);
        while let Some(c) = cur {
            if self.rule(c) == ZenRule::Stat {
                return Some(c);
            }
            cur = self.parent(c);
        }
        None
    }

    /// `Origin()`: who sends a statement's messages — the receiver of the
    /// innermost message or creation it sits in, else the `@Starter`.
    pub fn origin(&self, n: usize) -> Option<String> {
        match self.rule(n) {
            ZenRule::Prog => self.starter(),
            ZenRule::Stat => {
                let mut ctx = self.parent(n);
                while let Some(c) = ctx {
                    match self.rule(c) {
                        ZenRule::Prog => return self.starter(),
                        ZenRule::Message | ZenRule::Creation => {
                            let receiver = self.owner(c);
                            if truthy(&receiver) {
                                return receiver;
                            }
                        }
                        _ => {}
                    }
                    ctx = self.parent(c);
                }
                None
            }
            _ => {
                // ParserRuleContext.Origin: the nearest stat or prog above.
                let mut ctx = self.parent(n);
                while let Some(c) = ctx {
                    if matches!(self.rule(c), ZenRule::Stat | ZenRule::Prog) {
                        return self.origin(c);
                    }
                    ctx = self.parent(c);
                }
                None
            }
        }
    }

    fn stat_origin_of(&self, n: usize) -> Option<String> {
        self.closest_stat(n).and_then(|s| self.origin(s))
    }

    /// `to.name()?.getFormattedText() || to.getFormattedText()`, likewise `from`.
    fn party(&self, n: Option<usize>) -> Option<String> {
        let n = n?;
        or(
            self.child(n, ZenRule::Name).map(|k| self.formatted(k)),
            || Some(self.formatted(n)),
        )
    }

    /// The first message or creation at or above `ctx`'s owner.
    fn owner_from_ancestor(&self, ctx: Option<usize>) -> Option<String> {
        let mut cur = ctx;
        while let Some(c) = cur {
            if matches!(self.rule(c), ZenRule::Creation | ZenRule::Message) {
                return self.owner(c);
            }
            cur = self.parent(c);
        }
        None
    }

    /// `Owner()`: who receives a message, creation or return.
    pub fn owner(&self, n: usize) -> Option<String> {
        match self.rule(n) {
            ZenRule::Creation => {
                let ctor = self.constructor(n);
                if !truthy(&ctor) {
                    return Some("Missing Constructor".into());
                }
                let ty = ctor.unwrap_or_default();
                match self.creation_assignee(n) {
                    Some(a) if !a.is_empty() => Some(format!("{a}:{ty}")),
                    _ => Some(ty),
                }
            }
            ZenRule::Message => {
                let to = self
                    .child(n, ZenRule::MessageBody)
                    .and_then(|b| self.child(b, ZenRule::FromTo))
                    .and_then(|ft| self.child(ft, ZenRule::To));
                or(self.party(to), || self.owner_from_ancestor(self.parent(n)))
            }
            ZenRule::AsyncMessage | ZenRule::ReturnAsyncMessage => {
                or(self.party(self.child(n, ZenRule::To)), || {
                    self.owner_from_ancestor(self.parent(n))
                })
            }
            ZenRule::Ret => or(self.return_to(n), || {
                self.owner_from_ancestor(self.parent(n))
            }),
            _ => None,
        }
    }

    /// `ProvidedFrom()`: a message's explicit sender.
    pub fn provided_from(&self, n: usize) -> Option<String> {
        match self.rule(n) {
            ZenRule::Message => {
                let from = self
                    .child(n, ZenRule::MessageBody)
                    .and_then(|b| self.child(b, ZenRule::FromTo))
                    .and_then(|ft| self.child(ft, ZenRule::From));
                self.party(from)
            }
            ZenRule::AsyncMessage | ZenRule::ReturnAsyncMessage => {
                self.party(self.child(n, ZenRule::From))
            }
            _ => None,
        }
    }

    /// `From()`: who sends a message, creation or return.
    pub fn from(&self, n: usize) -> Option<String> {
        match self.rule(n) {
            ZenRule::Message | ZenRule::AsyncMessage | ZenRule::ReturnAsyncMessage => {
                or(self.provided_from(n), || self.stat_origin_of(n))
            }
            ZenRule::Creation => {
                if self
                    .parent(n)
                    .is_some_and(|p| self.rule(p) == ZenRule::Stat)
                {
                    self.stat_origin_of(n)
                } else {
                    None
                }
            }
            ZenRule::Ret => {
                let a = self
                    .child(n, ZenRule::AsyncMessage)
                    .and_then(|m| self.from(m));
                or(a, || {
                    let r = self
                        .child(n, ZenRule::ReturnAsyncMessage)
                        .and_then(|m| self.from(m));
                    or(r, || self.stat_origin_of(n))
                })
            }
            _ => None,
        }
    }

    /// `RetContext.ReturnTo()`: where a return goes.
    pub fn return_to(&self, n: usize) -> Option<String> {
        let async_to = self
            .child(n, ZenRule::AsyncMessage)
            .and_then(|m| self.child(m, ZenRule::To))
            .or_else(|| {
                self.child(n, ZenRule::ReturnAsyncMessage)
                    .and_then(|m| self.child(m, ZenRule::To))
            });
        let async_to = self.party(async_to);
        if truthy(&async_to) {
            return async_to;
        }
        let stat = self.parent(n)?;
        let block = self.parent(stat)?;
        let block_parent = self.parent(block)?;
        if self.rule(block_parent) == ZenRule::Prog {
            return self.starter();
        }
        let mut ctx = Some(block_parent);
        while let Some(c) = ctx {
            match self.rule(c) {
                ZenRule::Message | ZenRule::Creation => break,
                ZenRule::Prog => return self.starter(),
                _ => ctx = self.parent(c),
            }
        }
        let c = ctx?;
        if self.rule(c) == ZenRule::Message {
            let from = self
                .child(c, ZenRule::MessageBody)
                .and_then(|b| self.child(b, ZenRule::FromTo))
                .and_then(|ft| self.child(ft, ZenRule::From));
            let named = from
                .and_then(|f| self.child(f, ZenRule::Name))
                .map(|k| self.formatted(k));
            return or(named, || {
                or(from.map(|f| self.formatted(f)), || self.stat_origin_of(c))
            });
        }
        self.stat_origin_of(c)
    }

    fn constructor(&self, creation: usize) -> Option<String> {
        let body = self.child(creation, ZenRule::CreationBody)?;
        let c = self.child(body, ZenRule::Construct)?;
        Some(self.formatted(c))
    }

    /// `CreationContext.Assignee()`.
    pub fn creation_assignee(&self, creation: usize) -> Option<String> {
        let body = self.child(creation, ZenRule::CreationBody)?;
        let a = self.child(body, ZenRule::Assignment)?;
        let assignee = self.child(a, ZenRule::Assignee)?;
        Some(self.formatted(assignee))
    }

    /// `Assignment()` of a message or creation: `(assignee, type)`, when the
    /// assignee is not empty.
    pub fn assignment(&self, n: usize) -> Option<(String, String)> {
        let body = match self.rule(n) {
            ZenRule::Message => self.child(n, ZenRule::MessageBody)?,
            ZenRule::Creation => self.child(n, ZenRule::CreationBody)?,
            _ => return None,
        };
        let a = self.child(body, ZenRule::Assignment)?;
        let assignee = self
            .child(a, ZenRule::Assignee)
            .map(|k| self.formatted(k))
            .unwrap_or_default();
        let ty = self
            .child(a, ZenRule::Type)
            .map(|k| self.formatted(k))
            .unwrap_or_default();
        (!assignee.is_empty()).then_some((assignee, ty))
    }

    /// `SignatureText()`: a message's label.
    pub fn signature_text(&self, n: usize) -> String {
        match self.rule(n) {
            ZenRule::Message => self
                .child(n, ZenRule::MessageBody)
                .and_then(|b| self.child(b, ZenRule::Func))
                .map(|f| {
                    self.children(f, ZenRule::Signature)
                        .into_iter()
                        .map(|s| self.formatted(s))
                        .collect::<Vec<_>>()
                        .join(".")
                })
                .unwrap_or_default(),
            ZenRule::AsyncMessage | ZenRule::ReturnAsyncMessage => self
                .child(n, ZenRule::Content)
                .map(|c| self.formatted(c))
                .unwrap_or_default(),
            ZenRule::Creation => {
                let params = self
                    .child(n, ZenRule::CreationBody)
                    .and_then(|b| self.child(b, ZenRule::Parameters))
                    .map(|p| self.format_parameters(p))
                    .unwrap_or_default();
                let text = if params.is_empty() {
                    "create".to_string()
                } else {
                    params
                };
                format!("«{text}»")
            }
            ZenRule::Ret => {
                let content = |m: Option<usize>| {
                    m.and_then(|m| self.child(m, ZenRule::Content))
                        .map(|c| self.formatted(c))
                };
                content(self.child(n, ZenRule::AsyncMessage))
                    .or_else(|| content(self.child(n, ZenRule::ReturnAsyncMessage)))
                    .or_else(|| self.child(n, ZenRule::Expr).map(|e| self.formatted(e)))
                    .unwrap_or_default()
            }
            _ => String::new(),
        }
    }

    // ---- collectors -------------------------------------------------------

    /// `Participants(ctx)`: the participants `ToCollector` finds under `n`.
    pub fn participants(&self, n: usize) -> Participants {
        let mut p = Participants::default();
        let mut blind = false;
        let mut group: Option<String> = None;
        self.walk(n, &mut |ev, k| match (ev, self.rule(k)) {
            (Walk::Enter, ZenRule::Participant) => {
                if blind {
                    return;
                }
                let ty = self
                    .child(k, ZenRule::ParticipantType)
                    .map(|t| self.formatted(t).replacen('@', "", 1));
                let name = or(
                    self.child(k, ZenRule::Name).map(|x| self.formatted(x)),
                    || Some("Missing `Participant`".into()),
                )
                .unwrap_or_default();
                let stereotype = self
                    .child(k, ZenRule::Stereotype)
                    .and_then(|s| self.child(s, ZenRule::Name))
                    .map(|x| self.formatted(x));
                let emoji = self.emoji_name(k);
                let label = self
                    .child(k, ZenRule::Label)
                    .and_then(|l| self.child(l, ZenRule::Name))
                    .map(|x| self.formatted(x));
                let color = self.token(k, COLOR).map(|t| self.token_text(t).to_string());
                p.add(
                    &name,
                    Options {
                        ty,
                        stereotype,
                        emoji,
                        group: group.clone(),
                        label,
                        color,
                        ..Options::default()
                    },
                );
            }
            (Walk::Enter, ZenRule::From | ZenRule::To) => {
                if blind {
                    return;
                }
                let name = or(
                    self.child(k, ZenRule::Name).map(|x| self.formatted(x)),
                    || Some(self.formatted(k)),
                )
                .unwrap_or_default();
                let emoji = self.emoji_name(k);
                p.add(
                    &name,
                    Options {
                        emoji,
                        ..Options::default()
                    },
                );
            }
            (Walk::Enter, ZenRule::Starter) => {
                p.add(
                    &self.formatted(k),
                    Options {
                        starter: true,
                        ..Options::default()
                    },
                );
            }
            (Walk::Enter, ZenRule::Creation) => {
                if blind {
                    return;
                }
                let name = self.owner(k).unwrap_or_default();
                let has_ctor = self
                    .child(k, ZenRule::CreationBody)
                    .and_then(|b| self.child(b, ZenRule::Construct))
                    .is_some();
                let labelled = p.get(&name).is_some_and(|x| truthy(&x.label));
                let assignee = if has_ctor && !labelled {
                    self.creation_assignee(k)
                } else {
                    None
                };
                p.add(
                    &name,
                    Options {
                        assignee,
                        ..Options::default()
                    },
                );
            }
            (Walk::Enter, ZenRule::Ref) => {
                for name in self.children(k, ZenRule::Name).into_iter().skip(1) {
                    p.add(&self.text(name), Options::default());
                }
            }
            (Walk::Enter, ZenRule::Parameters | ZenRule::Condition) => blind = true,
            (Walk::Exit, ZenRule::Parameters | ZenRule::Condition) => blind = false,
            (Walk::Enter, ZenRule::Group) => {
                group = self.child(k, ZenRule::Name).map(|x| self.formatted(x));
            }
            (Walk::Exit, ZenRule::Group) => group = None,
            (Walk::Enter, ZenRule::Ret) => {
                if self.child(k, ZenRule::AsyncMessage).is_some() {
                    return;
                }
                let from = self.from(k);
                if truthy(&from) {
                    p.add(from.as_deref().unwrap_or(""), Options::default());
                }
                let to = self.return_to(k);
                if truthy(&to) {
                    p.add(to.as_deref().unwrap_or(""), Options::default());
                }
            }
            _ => {}
        });
        p
    }

    /// `ctx.emoji?.()?.name?.()?.getFormattedText()`.
    fn emoji_name(&self, n: usize) -> Option<String> {
        let e = self.child(n, ZenRule::Emoji)?;
        let name = self.child(e, ZenRule::Name)?;
        Some(self.formatted(name))
    }

    /// `AllMessages(ctx)`: the messages `MessageCollector` finds under `n`.
    pub fn messages(&self, n: usize) -> Vec<Message> {
        let mut out = Vec::new();
        let mut blind = false;
        self.walk(n, &mut |ev, k| {
            let kind = match (ev, self.rule(k)) {
                (Walk::Enter, ZenRule::Message) => MessageKind::Sync,
                (Walk::Enter, ZenRule::AsyncMessage) => MessageKind::Async,
                (Walk::Enter, ZenRule::Creation) => MessageKind::Creation,
                (Walk::Enter, ZenRule::ReturnAsyncMessage) => MessageKind::Return,
                (Walk::Enter, ZenRule::Ret) => {
                    if self.child(k, ZenRule::AsyncMessage).is_some()
                        || self.child(k, ZenRule::ReturnAsyncMessage).is_some()
                    {
                        return;
                    }
                    MessageKind::Return
                }
                (Walk::Enter, ZenRule::Parameters) => {
                    blind = true;
                    return;
                }
                (Walk::Exit, ZenRule::Parameters) => {
                    blind = false;
                    return;
                }
                _ => return,
            };
            if blind {
                return;
            }
            let from = self.from(k);
            let to = self.owner(k);
            let mut signature = self.signature_text(k);
            if from == to {
                if let Some((assignee, ty)) = self.assignment(k) {
                    let text = [assignee, ty]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(":");
                    signature = format!("{text} = {signature}");
                }
            }
            out.push(Message {
                from,
                to,
                signature,
                kind,
            });
        });
        out
    }

    /// `getLocalParticipantNames(ctx)`.
    pub fn local_participants(&self, n: usize) -> Vec<String> {
        let mut v = vec![or(self.origin(n), || Some(STARTER.into())).unwrap_or_default()];
        v.extend(self.participants(n).names());
        v
    }

    /// `FrameBuilder.getFrame(ctx)`: the first fragment under `n` (by its
    /// children) and the fragments nested in it.
    pub fn frame(&self, n: usize, ordered: &[String]) -> Option<Frame> {
        let mut root: Option<usize> = None;
        let mut frames: Vec<(String, String, Vec<usize>)> = Vec::new();
        let mut parents: Vec<usize> = Vec::new();
        let is_fragment = |r: ZenRule| {
            matches!(
                r,
                ZenRule::Tcf
                    | ZenRule::Opt
                    | ZenRule::Par
                    | ZenRule::Alt
                    | ZenRule::Loop
                    | ZenRule::Section
                    | ZenRule::Critical
                    | ZenRule::Ref
            )
        };
        let mut root_set = false;
        for c in &self.d.nodes[n].children {
            let ZenChild::Node(k) = *c else { continue };
            self.walk(k, &mut |ev, x| {
                if !is_fragment(self.rule(x)) {
                    return;
                }
                match ev {
                    Walk::Enter => {
                        let local = self.local_participants(x);
                        let left = ordered
                            .iter()
                            .find(|p| local.contains(p))
                            .cloned()
                            .unwrap_or_default();
                        let right = ordered
                            .iter()
                            .rev()
                            .find(|p| local.contains(p))
                            .cloned()
                            .unwrap_or_default();
                        let id = frames.len();
                        frames.push((left, right, Vec::new()));
                        if !root_set {
                            root_set = true;
                            root = Some(id);
                        }
                        if let Some(&p) = parents.last() {
                            frames[p].2.push(id);
                        }
                        parents.push(id);
                    }
                    Walk::Exit => {
                        parents.pop();
                    }
                }
            });
        }
        Some(materialize(&frames, root?))
    }
}

/// A fragment's horizontal extent for `FrameBorder`, with its nested fragments.
pub(crate) struct Frame {
    pub left: String,
    pub right: String,
    pub children: Vec<Frame>,
}

fn materialize(frames: &[(String, String, Vec<usize>)], id: usize) -> Frame {
    let (left, right, children) = &frames[id];
    Frame {
        left: left.clone(),
        right: right.clone(),
        children: children.iter().map(|&c| materialize(frames, c)).collect(),
    }
}

/// `FrameBorder(frame)`: the padding fragments need on each side, 10px per
/// level of nesting along that side.
pub(crate) fn frame_border(frame: Option<&Frame>) -> (f64, f64) {
    fn longest(f: &Frame, left: bool) -> f64 {
        if f.children.is_empty() {
            return 1.0;
        }
        let mut max = 0.0f64;
        for c in &f.children {
            if (left && c.left != f.left) || (!left && c.right != f.right) {
                continue;
            }
            max = max.max(longest(c, left));
        }
        max + 1.0
    }
    match frame {
        None => (0.0, 0.0),
        Some(f) => (10.0 * longest(f, true), 10.0 * longest(f, false)),
    }
}

/// The kinds of message `MessageCollector` records.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MessageKind {
    Sync,
    Async,
    Creation,
    Return,
}

/// An `OwnableMessage`.
#[derive(Clone, Debug)]
pub(crate) struct Message {
    pub from: Option<String>,
    pub to: Option<String>,
    pub signature: String,
    pub kind: MessageKind,
}

/// The options `Participants.Add` merges into a participant.
#[derive(Default, Clone)]
pub(crate) struct Options {
    pub starter: bool,
    pub ty: Option<String>,
    pub stereotype: Option<String>,
    pub emoji: Option<String>,
    pub group: Option<String>,
    pub label: Option<String>,
    pub color: Option<String>,
    pub assignee: Option<String>,
}

/// A participant as `Participants` keeps it.
#[derive(Default, Clone, Debug)]
pub(crate) struct ParticipantInfo {
    pub name: String,
    pub starter: bool,
    pub ty: Option<String>,
    pub stereotype: Option<String>,
    pub emoji: Option<String>,
    pub group: Option<String>,
    pub label: Option<String>,
    pub color: Option<String>,
    pub assignee: Option<String>,
}

/// `a ||= b`.
fn or_assign(a: &mut Option<String>, b: &Option<String>) {
    if !truthy(a) {
        *a = b.clone();
    }
}

/// The participants in the order they first appear.
#[derive(Default)]
pub(crate) struct Participants {
    list: Vec<ParticipantInfo>,
}

impl Participants {
    pub fn add(&mut self, name: &str, o: Options) {
        if name.is_empty() {
            return;
        }
        let i = match self.list.iter().position(|p| p.name == name) {
            Some(i) => i,
            None => {
                self.list.push(ParticipantInfo {
                    name: name.to_string(),
                    ..ParticipantInfo::default()
                });
                self.list.len() - 1
            }
        };
        let p = &mut self.list[i];
        or_assign(&mut p.stereotype, &o.stereotype);
        or_assign(&mut p.group, &o.group);
        p.starter = p.starter || o.starter;
        or_assign(&mut p.label, &o.label);
        or_assign(&mut p.ty, &o.ty);
        or_assign(&mut p.color, &o.color);
        or_assign(&mut p.assignee, &o.assignee);
        or_assign(&mut p.emoji, &o.emoji);
    }

    pub fn get(&self, name: &str) -> Option<&ParticipantInfo> {
        self.list.iter().find(|p| p.name == name)
    }

    pub fn names(&self) -> Vec<String> {
        self.list.iter().map(|p| p.name.clone()).collect()
    }

    pub fn into_list(self) -> Vec<ParticipantInfo> {
        self.list
    }
}
