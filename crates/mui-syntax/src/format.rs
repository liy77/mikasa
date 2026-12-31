//! Source formatter for MUI (`.mui`) documents.
//!
//! The parser drops comments, so the formatter works on its own token tree and
//! copies comments and literals unchanged. It only moves whitespace. Before
//! returning, it parses both texts and compares them: a layout that would
//! change the document is replaced by one that keeps every original line
//! break, and when that also differs the source is refused.

use std::fmt;

const INDENT: usize = 2;
const MAX_WIDTH: usize = 120;
const MAX_DEPTH: usize = 200;
const INF: usize = usize::MAX / 4;

/// Why a document was left untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatError {
    /// One-based line, or 0 when the problem has no single position.
    pub line: usize,
    pub message: String,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: {}", self.line, self.message)
        } else {
            f.write_str(&self.message)
        }
    }
}

impl std::error::Error for FormatError {}

/// Format a MUI document. The result parses to the same document and is
/// stable under further formatting.
pub fn format(source: &str) -> Result<String, FormatError> {
    let (bom, body) = match source.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", source),
    };
    let crlf = body.find('\n').is_some_and(|i| body[..i].ends_with('\r'));
    let text = body.replace("\r\n", "\n");
    let tree = build(lex(&text)?)?;

    let before = shape(&text);
    let mut chosen = None;
    for mode in [Mode::Full, Mode::Lines, Mode::Indent] {
        let once = render(&tree, mode);
        if once == text {
            chosen = Some(once);
            break;
        }
        if shape(&once) != before {
            continue;
        }
        let again = build(lex(&once)?)?;
        if render(&again, mode) == once {
            chosen = Some(once);
            break;
        }
    }
    let Some(out) = chosen else {
        return Err(FormatError {
            line: 0,
            message: "formatting would change how this document is parsed".into(),
        });
    };
    let out = if crlf { out.replace('\n', "\r\n") } else { out };
    Ok(format!("{bom}{out}"))
}

// ── Equivalence ─────────────────────────────────────────────────────────────

/// The parsed document without positions. Statement separators that only
/// exist because a block now spans several lines are ignored.
fn shape(source: &str) -> String {
    let debug = format!("{:?}", crate::parse(source));
    let mut out = String::with_capacity(debug.len());
    let mut rest = debug.as_str();
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("Span { start: ") {
            if let Some(end) = rest.find('}') {
                rest = &rest[end + 1..];
                continue;
            }
        }
        if c == '"' {
            let bytes = rest.as_bytes();
            let mut i = 1;
            while i < bytes.len() && bytes[i] != b'"' {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
            let end = (i + 1).min(rest.len());
            let literal = &rest[..end];
            if out.ends_with("raw: ") && !out.ends_with("cond_raw: ") {
                out.push_str(&normalize_body(literal));
            } else {
                out.push_str(literal);
            }
            rest = &rest[end..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Drop separators next to a brace in a handler. The tokenizer adds or omits
/// them depending on the whitespace around the brace.
fn normalize_body(literal: &str) -> String {
    let inner = &literal[1..literal.len() - 1];
    let words: Vec<&str> = inner.split(' ').collect();
    let mut kept: Vec<&str> = Vec::with_capacity(words.len());
    for (i, word) in words.iter().enumerate() {
        let separator = matches!(*word, ";\\n" | ",\\n");
        if separator {
            let next = words[i + 1..]
                .iter()
                .find(|w| !matches!(**w, ";\\n" | ",\\n"));
            if next.is_none_or(|w| *w == "}") || kept.last().is_none_or(|w| matches!(*w, "{" | "}"))
            {
                continue;
            }
        }
        kept.push(word);
    }
    format!("\"{}\"", kept.join(" "))
}

// ── Lexer ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Num,
    Str,
    Color,
    Op,
    Line,
    Block,
    Group,
}

#[derive(Debug, Clone)]
struct Node<'a> {
    kind: Kind,
    /// Token text, or the opening delimiter of a group.
    text: &'a str,
    close: &'a str,
    /// Line breaks before this node.
    nl: usize,
    /// Whether whitespace preceded this node.
    gap: bool,
    line: usize,
    /// Line breaks before the closing delimiter.
    close_nl: usize,
    kids: Vec<Node<'a>>,
    /// Width on one line, or `INF`.
    width: usize,
    ctx: Ctx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ctx {
    /// Top level of the file.
    Root,
    /// Element children.
    Children,
    /// `App() { key: value }`.
    Config,
    /// Statements of a handler, effect or function.
    Code,
    /// `match x { a => b }`.
    Match,
    /// `import { A, B }`.
    Import,
    /// `${expr}`.
    Slot,
    /// Arguments of an element or parameters of a view.
    Args,
    /// Arguments of a call, a parenthesized expression or an array.
    Expr,
}

impl Node<'_> {
    fn is(&self, t: &str) -> bool {
        matches!(self.kind, Kind::Op | Kind::Word) && self.text == t
    }
    fn comment(&self) -> bool {
        matches!(self.kind, Kind::Line | Kind::Block)
    }
    fn group(&self, open: &str) -> bool {
        self.kind == Kind::Group && self.text == open
    }
    fn word(&self) -> bool {
        self.kind == Kind::Word
    }
    fn operand(&self) -> bool {
        match self.kind {
            Kind::Word => !is_keyword(self.text),
            Kind::Num | Kind::Str | Kind::Color => true,
            Kind::Group => true,
            Kind::Op => matches!(self.text, "++" | "--"),
            _ => false,
        }
    }
    fn element_name(&self) -> bool {
        self.word() && self.text.chars().next().is_some_and(char::is_uppercase)
    }
}

fn is_keyword(w: &str) -> bool {
    matches!(
        w,
        "if" | "else"
            | "elif"
            | "while"
            | "for"
            | "in"
            | "match"
            | "return"
            | "mut"
            | "let"
            | "and"
            | "or"
            | "not"
            | "await"
            | "yield"
            | "case"
            | "when"
            | "guard"
            | "defer"
            | "import"
            | "from"
            | "as"
    )
}

fn is_binary(op: &str) -> bool {
    matches!(
        op,
        "=" | "=="
            | "!="
            | "==="
            | "!=="
            | "<"
            | ">"
            | "<="
            | ">="
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "&&"
            | "||"
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "=>"
            | "->"
            | "??"
            | "??="
            | "**"
            | "<<="
            | ">>="
            | "|="
            | "&="
            | "^="
            | "^"
    )
}

const OPS: &[&str] = &[
    "...", "..=", "===", "!==", "<<=", ">>=", "??=", "**=", "::", "=>", "->", "==", "!=", "<=",
    ">=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "|=", "&=", "^=", "??", "..", "**",
];

fn error(line: usize, message: impl Into<String>) -> FormatError {
    FormatError {
        line,
        message: message.into(),
    }
}

fn word_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn word_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn lex(src: &str) -> Result<Vec<Node<'_>>, FormatError> {
    let b = src.as_bytes();
    let mut out: Vec<Node> = Vec::new();
    let (mut i, mut line, mut nl, mut gap) = (0usize, 1usize, 0usize, false);
    while i < b.len() {
        let c = src[i..].chars().next().unwrap_or('\0');
        if c.is_whitespace() {
            if c == '\n' {
                nl += 1;
                line += 1;
            }
            gap = true;
            i += c.len_utf8();
            continue;
        }
        let start = i;
        let rest = &src[i..];
        let next = b.get(i + 1).copied().unwrap_or(0);
        let kind;
        if rest.starts_with("//") {
            i += rest.find('\n').unwrap_or(rest.len());
            kind = Kind::Line;
        } else if let Some(body) = rest.strip_prefix("/*") {
            let end = body
                .find("*/")
                .ok_or_else(|| error(line, "unterminated block comment"))?;
            i += end + 4;
            kind = Kind::Block;
        } else if c == '"' {
            i += 1;
            loop {
                match b.get(i) {
                    None => return Err(error(line, "unterminated string")),
                    Some(b'\\') => i += 2,
                    Some(b'"') => {
                        i += 1;
                        break;
                    }
                    Some(_) => i += 1,
                }
            }
            kind = Kind::Str;
        } else if let Some(len) = raw_string(rest) {
            i += len;
            kind = Kind::Str;
        } else if c == '\'' {
            let mut chars = rest.char_indices().skip(1);
            let first = chars.next().map(|(_, c)| c);
            let len = match first {
                Some('\\') => rest[2..].find(['\'', '\n']).map(|k| k + 2).and_then(|k| {
                    let k = if k == 2 {
                        rest[3..].find(['\'', '\n']).map(|k| k + 3)
                    } else {
                        Some(k)
                    }?;
                    (b[start + k] == b'\'').then_some(k + 1)
                }),
                Some(ch) if ch != '\'' && ch != '\n' => {
                    chars.next().and_then(|(k, q)| (q == '\'').then_some(k + 1))
                }
                _ => None,
            };
            if let Some(len) = len {
                i += len;
                kind = Kind::Str;
            } else {
                i += 1;
                i += rest[1..]
                    .find(|c: char| !word_char(c))
                    .unwrap_or(rest.len() - 1);
                kind = Kind::Word;
            }
        } else if c == '#' && rest.starts_with("#[") {
            let mut depth = 0;
            let mut j = i + 1;
            let mut quoted = false;
            loop {
                match b.get(j) {
                    None => return Err(error(line, "unterminated attribute")),
                    Some(b'"') => quoted = !quoted,
                    Some(b'[') if !quoted => depth += 1,
                    Some(b']') if !quoted => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
            kind = Kind::Str;
        } else if c == '#' && (next.is_ascii_alphanumeric() || next == b'_') {
            i += 1 + rest[1..]
                .find(|c: char| !word_char(c))
                .unwrap_or(rest.len() - 1);
            kind = Kind::Color;
        } else if c.is_ascii_digit() {
            i += 1;
            while i < b.len() {
                let d = b[i];
                let exponent = matches!(d, b'+' | b'-')
                    && matches!(b[i - 1], b'e' | b'E')
                    && b.get(i + 1).is_some_and(u8::is_ascii_digit)
                    && src[start..i - 1]
                        .bytes()
                        .all(|x| x.is_ascii_digit() || x == b'.' || x == b'_');
                let fraction = d == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit);
                if d.is_ascii_alphanumeric() || d == b'_' || exponent || fraction {
                    i += 1;
                } else {
                    break;
                }
            }
            kind = Kind::Num;
        } else if word_start(c) {
            i += rest.find(|c: char| !word_char(c)).unwrap_or(rest.len());
            kind = Kind::Word;
        } else if c == '$' && next == b'{' {
            i += 2;
            kind = Kind::Op;
        } else if c == '/'
            && next != b' '
            && next != b'='
            && !out
                .iter()
                .rev()
                .find(|n| !n.comment())
                .is_some_and(|n| n.operand() || matches!(n.text, ")" | "]" | "}"))
        {
            // A regex literal in value position.
            let mut j = i + 1;
            let mut end = None;
            while j < b.len() && b[j] != b'\n' {
                match b[j] {
                    b'\\' => j += 1,
                    b'/' => {
                        end = Some(j + 1);
                        break;
                    }
                    _ => {}
                }
                j += 1;
            }
            if let Some(mut end) = end {
                while b.get(end).is_some_and(u8::is_ascii_alphabetic) {
                    end += 1;
                }
                i = end;
                kind = Kind::Str;
            } else {
                i += 1;
                kind = Kind::Op;
            }
        } else if rest.starts_with("?.") && !b.get(i + 2).is_some_and(u8::is_ascii_digit) {
            i += 2;
            kind = Kind::Op;
        } else {
            i += OPS
                .iter()
                .find(|op| rest.starts_with(**op))
                .map_or(c.len_utf8(), |op| op.len());
            kind = Kind::Op;
        }
        let mut text = &src[start..i];
        if kind == Kind::Line {
            text = text.trim_end();
        }
        out.push(Node {
            kind,
            text,
            close: "",
            nl,
            gap,
            line,
            close_nl: 0,
            kids: Vec::new(),
            width: text.chars().count(),
            ctx: Ctx::Root,
        });
        line += text.bytes().filter(|&x| x == b'\n').count();
        nl = 0;
        gap = false;
    }
    Ok(out)
}

fn raw_string(rest: &str) -> Option<usize> {
    let after = rest.strip_prefix("br").or_else(|| rest.strip_prefix('r'))?;
    let hashes = after.bytes().take_while(|&b| b == b'#').count();
    let body = after[hashes..].strip_prefix('"')?;
    let end = format!("\"{}", "#".repeat(hashes));
    let len = body.find(&end)?;
    Some(rest.len() - body.len() + len + end.len())
}

// ── Tree ────────────────────────────────────────────────────────────────────

fn build(tokens: Vec<Node<'_>>) -> Result<Vec<Node<'_>>, FormatError> {
    let mut stack: Vec<Node> = Vec::new();
    let mut root = Vec::new();
    for mut t in tokens {
        if t.kind == Kind::Op {
            let close = match t.text {
                "(" => ")",
                "[" => "]",
                "{" | "${" => "}",
                _ => "",
            };
            if !close.is_empty() {
                if stack.len() >= MAX_DEPTH {
                    return Err(error(t.line, "nesting is too deep"));
                }
                t.kind = Kind::Group;
                t.close = close;
                stack.push(t);
                continue;
            }
            if matches!(t.text, ")" | "]" | "}") {
                match stack.pop() {
                    Some(mut g) if g.close == t.text => {
                        g.close_nl = t.nl;
                        t = g;
                    }
                    Some(g) => {
                        return Err(error(
                            t.line,
                            format!(
                                "`{}` closes the `{}` opened on line {}",
                                t.text, g.text, g.line
                            ),
                        ))
                    }
                    None => return Err(error(t.line, format!("unexpected `{}`", t.text))),
                }
            }
        }
        match stack.last_mut() {
            Some(g) => g.kids.push(t),
            None => root.push(t),
        }
    }
    if let Some(g) = stack.pop() {
        return Err(error(g.line, format!("`{}` is never closed", g.text)));
    }
    classify(&mut root, Ctx::Root);
    measure(&mut root);
    Ok(root)
}

fn classify(nodes: &mut [Node], ctx: Ctx) {
    let mut head = 0usize;
    for i in 0..nodes.len() {
        if i > 0 {
            let (p, n) = (&nodes[i - 1], &nodes[i]);
            let continues = (p.kind == Kind::Op && (is_binary(p.text) || p.is(":")))
                || (n.kind == Kind::Op && (is_binary(n.text) || n.is(".")))
                || (n.group("{") && !p.group("{"));
            if (n.nl > 0 && !continues) || p.is(";") || p.is(",") {
                head = i;
            }
        }
        if nodes[i].kind != Kind::Group {
            continue;
        }
        let stmt = &nodes[head..i];
        let first = stmt.iter().find(|n| !n.comment());
        let lead = first.filter(|n| n.word()).map_or("", |n| n.text);
        let prev = stmt.iter().rev().find(|n| !n.comment());
        let structural = matches!(ctx, Ctx::Root | Ctx::Children);
        let inner = match nodes[i].text {
            "${" => Ctx::Slot,
            "(" => {
                let element = match prev {
                    Some(p) if p.word() => {
                        (structural && stmt.len() == 1 && !is_keyword(p.text))
                            || (ctx == Ctx::Root && lead == "view")
                            || (ctx == Ctx::Match && p.element_name())
                    }
                    _ => false,
                };
                if element {
                    Ctx::Args
                } else {
                    Ctx::Expr
                }
            }
            "[" => Ctx::Expr,
            _ => {
                let control = stmt
                    .iter()
                    .rev()
                    .take_while(|n| !n.group("{"))
                    .find(|n| n.word() && matches!(n.text, "if" | "for" | "while" | "match"))
                    .map(|n| n.text);
                let after_value = prev.is_some_and(|p| p.is(":") || p.is("=") || p.is(","));
                if lead == "import" && structural {
                    Ctx::Import
                } else if control == Some("match") {
                    Ctx::Match
                } else if ctx == Ctx::Root && matches!(lead, "App" | "app") {
                    Ctx::Config
                } else if ctx == Ctx::Match && prev.is_some_and(|p| p.is("=>")) {
                    // Decided below from the contents.
                    if looks_structural(&nodes[i].kids) {
                        Ctx::Children
                    } else {
                        Ctx::Code
                    }
                } else if !structural || after_value || matches!(lead, "effect" | "mut") {
                    Ctx::Code
                } else if ctx == Ctx::Root {
                    if lead == "view" || first.is_some_and(Node::element_name) {
                        Ctx::Children
                    } else {
                        Ctx::Code
                    }
                } else if stmt.iter().any(|n| n.is("="))
                    || matches!(lead, "func" | "fn" | "while" | "loop" | "on")
                {
                    Ctx::Code
                } else {
                    Ctx::Children
                }
            }
        };
        nodes[i].ctx = inner;
        classify(&mut nodes[i].kids, inner);
    }
}

fn looks_structural(nodes: &[Node]) -> bool {
    let mut it = nodes.iter().filter(|n| !n.comment());
    match (it.next(), it.next()) {
        (Some(a), Some(b)) => a.element_name() && (b.group("(") || b.group("{")),
        _ => false,
    }
}

// ── Spacing ─────────────────────────────────────────────────────────────────

/// Per-list state needed to decide the space between two neighbours.
#[derive(Default, Clone)]
struct Flow {
    ternary: usize,
    /// Inside `|a, b|`.
    params: bool,
    /// The previous node closed `|a, b|`.
    closed_params: bool,
    /// The previous node was a prefix operator.
    prefix: bool,
    /// Inside a hyphenated keyword such as `anchor: top-left`.
    anchor: bool,
    /// Inside `Type<...>`.
    generic: usize,
    closed_generic: bool,
}

/// Decide spacing for `nodes[i]`, advancing `flow`.
fn space_before(nodes: &[Node], i: usize, ctx: Ctx, flow: &mut Flow) -> bool {
    let n = &nodes[i];
    if i == 0 {
        advance(nodes, i, ctx, flow);
        return false;
    }
    let p = &nodes[i - 1];
    let space = spacing(nodes, i, p, n, ctx, flow);
    advance(nodes, i, ctx, flow);
    space
}

fn is_prefix(nodes: &[Node], i: usize, flow: &Flow) -> bool {
    let n = &nodes[i];
    if n.kind != Kind::Op {
        return false;
    }
    if n.is("!") {
        // `name!(...)` is a macro call.
        return !is_macro(nodes, i);
    }
    if n.is("~") {
        return true;
    }
    if !matches!(n.text, "-" | "+" | "*" | "&") {
        return false;
    }
    if flow.closed_params {
        return true;
    }
    match nodes[..i].iter().rev().find(|p| !p.comment()) {
        None => true,
        Some(p) => !p.operand() || p.group("{") && matches!(p.ctx, Ctx::Code | Ctx::Children),
    }
}

fn is_macro(nodes: &[Node], i: usize) -> bool {
    nodes[i].is("!")
        && !nodes[i].gap
        && i > 0
        && nodes[i - 1].word()
        && !is_keyword(nodes[i - 1].text)
        && nodes.get(i + 1).is_some_and(|n| n.kind == Kind::Group)
}

fn advance(nodes: &[Node], i: usize, ctx: Ctx, flow: &mut Flow) {
    let n = &nodes[i];
    let prefix = is_prefix(nodes, i, flow);
    flow.closed_params = false;
    flow.closed_generic = false;
    if n.kind == Kind::Op {
        match n.text {
            "|" if flow.params => {
                flow.params = false;
                flow.closed_params = true;
            }
            "|" => {
                let opens = match i.checked_sub(1).map(|k| &nodes[k]) {
                    None => ctx == Ctx::Code,
                    Some(p) => {
                        ctx != Ctx::Match
                            && p.kind == Kind::Op
                            && matches!(p.text, "," | "=" | ":" | "=>")
                            || p.is("move")
                    }
                };
                if opens && nodes[i + 1..].iter().any(|m| m.is("|")) {
                    flow.params = true;
                }
            }
            "?" => flow.ternary += 1,
            ":" if flow.ternary > 0 => flow.ternary -= 1,
            ":" => {
                flow.anchor = i > 0
                    && (nodes[i - 1].is("anchor")
                        || matches!(ctx, Ctx::Args | Ctx::Config) && hyphenated(&nodes[i + 1..]))
            }
            "," | ";" => {
                flow.ternary = 0;
                flow.anchor = false;
            }
            "<" if opens_generic(nodes, i, ctx) => flow.generic += 1,
            ">" if flow.generic > 0 => {
                flow.generic -= 1;
                flow.closed_generic = flow.generic == 0;
            }
            _ => {}
        }
    }
    flow.prefix = prefix;
}

/// `top-left`, `ease-in-out`: bare words joined by hyphens, alone as a value.
fn hyphenated(nodes: &[Node]) -> bool {
    let len = nodes
        .iter()
        .enumerate()
        .take_while(|(i, n)| !n.is(",") && !n.comment() && (*i == 0 || n.nl == 0))
        .count();
    len >= 3
        && len % 2 == 1
        && nodes[..len].iter().enumerate().all(|(i, n)| {
            (i == 0 || !n.gap)
                && if i % 2 == 1 {
                    n.is("-")
                } else {
                    n.word() && n.text.chars().all(|c| c.is_ascii_lowercase())
                }
        })
}

fn opens_generic(nodes: &[Node], i: usize, ctx: Ctx) -> bool {
    if i == 0 || !nodes[i].is("<") || !nodes[i - 1].word() || nodes[i].gap {
        return false;
    }
    let typed = ctx == Ctx::Args && i >= 2 && nodes[i - 2].is(":");
    let named = nodes[i - 1].element_name()
        || matches!(nodes[i - 1].text, "list" | "map" | "array" | "dict" | "vec");
    (typed || named)
        && nodes[i + 1..]
            .iter()
            .take_while(|n| n.word() || n.is(",") || n.is("<") || n.is(">") || n.is("::"))
            .any(|n| n.is(">"))
}

fn spacing(nodes: &[Node], i: usize, p: &Node, n: &Node, ctx: Ctx, flow: &Flow) -> bool {
    if p.comment() || n.comment() {
        return true;
    }
    let (po, no) = (p.kind == Kind::Op, n.kind == Kind::Op);
    if n.is(";") && ctx == Ctx::Code {
        // Handlers conventionally write `a = 1 ; b = 2`.
        return n.gap;
    }
    if no && matches!(n.text, "," | ";") {
        return false;
    }
    if po && matches!(p.text, "," | ";") {
        return true;
    }
    if flow.params {
        return !(p.is("|") || n.is("|"));
    }
    if flow.closed_params {
        return true;
    }
    if (po && matches!(p.text, "." | "::" | "?." | ".." | "..=" | "..."))
        || (no && matches!(n.text, "." | "::" | "?." | ".." | "..="))
    {
        return no && n.is("...") || po && p.is("..") && n.group("{");
    }
    if is_macro(nodes, i) || is_macro(nodes, i - 1) {
        return false;
    }
    if n.is(":") {
        return flow.ternary > 0;
    }
    if p.is(":") {
        return true;
    }
    if n.is("?") {
        return true;
    }
    if p.is("?") {
        return true;
    }
    if no && matches!(n.text, "++" | "--") {
        return !p.operand();
    }
    if flow.generic > 0 || opens_generic(nodes, i, ctx) {
        return false;
    }
    if flow.closed_generic && n.group("(") {
        return false;
    }
    if flow.anchor && (p.is("-") || n.is("-")) {
        return false;
    }
    if flow.prefix {
        // Keep `- -x` and `! =` from fusing into another operator.
        return no && fuses(p.text, n.text);
    }
    if is_prefix(nodes, i, flow) {
        return true;
    }
    if (po && (is_binary(p.text) || p.is("|"))) || (no && (is_binary(n.text) || n.is("|"))) {
        return true;
    }
    if n.group("(") {
        return match p.kind {
            Kind::Word => is_keyword(p.text),
            Kind::Group => p.group("{"),
            _ => n.gap || po,
        };
    }
    if n.group("[") {
        return !(p.word() && !is_keyword(p.text) || p.group("(") || p.group("["));
    }
    if n.group("{") {
        return !(po && !is_binary(p.text) && !n.gap);
    }
    if po || no {
        // Macros, `$name`, `@module` and anything unfamiliar keep their shape.
        return n.gap;
    }
    // Two values side by side.
    if !n.gap
        && (p.kind == Kind::Num
            || n.kind == Kind::Num
            || p.kind == Kind::Str && n.word()
            || p.word() && n.kind == Kind::Str)
    {
        return false;
    }
    true
}

fn fuses(a: &str, b: &str) -> bool {
    let joined = format!("{a}{b}");
    OPS.iter()
        .any(|op| joined.starts_with(op) && op.len() > a.len())
        || joined.starts_with("//")
        || joined.starts_with("/*")
}

// ── Measuring ───────────────────────────────────────────────────────────────

/// Whether a break between two neighbours carries meaning inside a list.
fn significant(nodes: &[Node], i: usize) -> bool {
    let n = &nodes[i];
    if n.nl == 0 || i == 0 {
        return false;
    }
    let p = &nodes[i - 1];
    !(p.is(",") || n.is(",") || p.is(":"))
}

fn measure(nodes: &mut [Node]) {
    for n in nodes.iter_mut() {
        if n.kind == Kind::Line || n.kind != Kind::Group && n.text.contains('\n') {
            n.width = INF;
        }
        if n.kind != Kind::Group {
            continue;
        }
        let inner = n.ctx;
        measure(&mut n.kids);
        let mut w = n.text.len() + 1;
        if n.kids.is_empty() {
            n.width = w;
            continue;
        }
        if n.text == "{" {
            w += 2;
        }
        let mut flow = Flow::default();
        let forced = match inner {
            Ctx::Children | Ctx::Config | Ctx::Match => true,
            Ctx::Code => n.close_nl > 0 || n.kids.iter().any(|k| k.nl > 0),
            _ => (1..n.kids.len()).any(|i| significant(&n.kids, i)),
        };
        if forced {
            w = INF;
        }
        for i in 0..n.kids.len() {
            if space_before(&n.kids, i, inner, &mut flow) {
                w += 1;
            }
            w = (w + n.kids[i].width).min(INF);
        }
        n.width = w;
    }
}

// ── Printer ─────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Reflow lists and blocks.
    Full,
    /// Keep every original line break.
    Lines,
    /// Keep every original line break and the spacing inside lines.
    Indent,
}

fn render(tree: &[Node], mode: Mode) -> String {
    let mut p = Printer {
        out: String::new(),
        col: 0,
        mode,
        pending: None,
    };
    p.statements(tree, Ctx::Root, 0);
    let mut out = p.out.trim_end().to_string();
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

struct Printer {
    out: String,
    col: usize,
    mode: Mode,
    /// A line break owed before the next token: (indent, blank line).
    pending: Option<(usize, bool)>,
}

impl Printer {
    fn newline(&mut self, indent: usize, blank: bool) {
        if self.out.is_empty() {
            return;
        }
        self.pending = Some((indent, blank));
        self.col = indent * INDENT;
    }

    fn put(&mut self, text: &str, space: bool) {
        if let Some((indent, blank)) = self.pending.take() {
            self.out.push('\n');
            if blank {
                self.out.push('\n');
            }
            for _ in 0..indent * INDENT {
                self.out.push(' ');
            }
        } else if space {
            self.out.push(' ');
            self.col += 1;
        }
        self.out.push_str(text);
        self.col = match text.rfind('\n') {
            Some(k) => text[k + 1..].chars().count(),
            None => self.col + text.chars().count(),
        };
    }

    fn flat(&mut self, n: &Node, space: bool) {
        if n.kind != Kind::Group {
            self.put(n.text, space);
            return;
        }
        self.put(n.text, space);
        let pad = n.text == "{" && !n.kids.is_empty();
        self.flat_seq(&n.kids, n.ctx, pad);
        self.put(n.close, pad);
    }

    fn flat_seq(&mut self, nodes: &[Node], ctx: Ctx, lead: bool) {
        let mut flow = Flow::default();
        for i in 0..nodes.len() {
            let space = space_before(nodes, i, ctx, &mut flow);
            self.flat(&nodes[i], if i == 0 { lead } else { space });
        }
    }

    fn gap(&self, nodes: &[Node], i: usize, ctx: Ctx, flow: &mut Flow) -> bool {
        let space = space_before(nodes, i, ctx, flow);
        if self.mode == Mode::Indent {
            nodes[i].gap
        } else {
            space
        }
    }

    /// Statements of a block whose contents start on the current line.
    fn statements(&mut self, nodes: &[Node], ctx: Ctx, indent: usize) {
        let mut flow = Flow::default();
        let mut last_code: Option<usize> = None;
        let mut line_indent = indent;
        for i in 0..nodes.len() {
            let n = &nodes[i];
            let mut space = self.gap(nodes, i, ctx, &mut flow);
            if i > 0 {
                let p = &nodes[i - 1];
                let prev = last_code.map(|k| &nodes[k]);
                let continues = !n.comment()
                    && prev.is_some_and(|q| {
                        q.kind == Kind::Op
                            && (is_binary(q.text) || matches!(q.text, ":" | "." | "?"))
                            || n.kind == Kind::Op
                                && (is_binary(n.text) && !n.is("-") || matches!(n.text, "." | "?."))
                    });
                let mut brk = n.nl > 0 || p.kind == Kind::Line;
                if self.mode == Mode::Full && matches!(ctx, Ctx::Root | Ctx::Children) {
                    // A break before `else` or `{` changes the parse, so it stays.
                    if !brk
                        && n.element_name()
                        && (p.group(")") && p.ctx == Ctx::Args || p.group("{"))
                        && nodes.get(i + 1).is_some_and(|m| m.kind == Kind::Group)
                    {
                        brk = true;
                    }
                }
                if brk {
                    line_indent = if continues { indent + 1 } else { indent };
                    self.newline(line_indent, n.nl > 1);
                    if !continues && !n.comment() {
                        flow = Flow::default();
                        space = self.gap(nodes, i, ctx, &mut flow);
                    }
                }
            }
            let tail = tail_width(nodes, i);
            self.node(n, space, line_indent, tail);
            if !n.comment() {
                last_code = Some(i);
            }
        }
    }

    fn node(&mut self, n: &Node, space: bool, indent: usize, tail: usize) {
        if n.kind != Kind::Group {
            self.put(n.text, space);
            return;
        }
        if self.mode != Mode::Full {
            self.kept(n, space, indent);
            return;
        }
        if n.kids.is_empty() {
            self.put(n.text, space);
            self.put(n.close, false);
            return;
        }
        let fits = self.col + usize::from(space) + n.width + tail <= MAX_WIDTH;
        if !fits && matches!(n.ctx, Ctx::Expr | Ctx::Slot) && n.width < INF {
            // Only a list of several values gains from one value per line.
            let items = split_items(&n.kids);
            let wide = items.iter().any(|r| seq_width(&n.kids[r.clone()]) > 24);
            if items.len() < 2 || !(wide || n.text == "[" && items.len() > 8) {
                self.flat(n, space);
                return;
            }
        }
        match n.ctx {
            Ctx::Children | Ctx::Config | Ctx::Match => self.block(n, space, indent),
            Ctx::Code => {
                if fits {
                    self.flat(n, space);
                } else {
                    self.block(n, space, indent);
                }
            }
            _ => {
                if fits {
                    self.flat(n, space);
                } else {
                    self.list(n, space, indent, tail);
                }
            }
        }
    }

    fn block(&mut self, n: &Node, space: bool, indent: usize) {
        self.put(n.text, space);
        let mut kids = &n.kids[..];
        // Handler parameters and a comment after the brace stay on its line.
        let mut head = 0;
        if n.ctx == Ctx::Code && kids[0].is("|") {
            if let Some(end) = kids[1..].iter().position(|k| k.is("|")) {
                if kids[..end + 2].iter().all(|k| k.nl == 0 && !k.comment()) {
                    head = end + 2;
                }
            }
        }
        if kids
            .get(head)
            .is_some_and(|k| k.kind == Kind::Line && k.nl == 0)
        {
            head += 1;
        }
        self.flat_seq(&kids[..head], n.ctx, true);
        kids = &kids[head..];
        if !kids.is_empty() {
            self.newline(indent + 1, false);
            self.statements(kids, n.ctx, indent + 1);
        }
        self.newline(indent, false);
        self.put(n.close, false);
    }

    fn list(&mut self, n: &Node, space: bool, indent: usize, tail: usize) {
        let items = split_items(&n.kids);
        let comments = n.kids.iter().any(Node::comment);
        let forced = (1..n.kids.len()).any(|i| significant(&n.kids, i));

        // Keep `f(a, { ... })` and `(long expression)` on the opening line.
        if !comments && !forced && n.ctx != Ctx::Import {
            if let Some(last) = items.last() {
                let body = &n.kids[last.clone()];
                let end = &body[body.len() - 1];
                let hugs = end.kind == Kind::Group
                    && !end.kids.is_empty()
                    && (body.len() == 1
                        || body.len() == 3 && body[0].word() && body[1].is(":")
                        || n.ctx == Ctx::Expr && end.group("{"));
                let lead: usize = n.kids[..last.start].iter().map(|k| k.width + 1).sum();
                let head: usize = body[..body.len() - 1].iter().map(|k| k.width + 1).sum();
                let room = self.col + lead + head + 4 <= MAX_WIDTH;
                let single = items.len() == 1;
                let comma = last.end < n.kids.len();
                let hug = if single {
                    end.group("{") || end.width >= INF || n.ctx == Ctx::Expr
                } else {
                    end.group("{") && !comma && (n.ctx == Ctx::Expr || lead + head <= 40)
                };
                if hugs && room && hug {
                    self.put(n.text, space);
                    let mut flow = Flow::default();
                    let stop = last.end - 1;
                    for i in 0..stop {
                        let s = space_before(&n.kids, i, n.ctx, &mut flow);
                        self.flat(&n.kids[i], s);
                    }
                    let s = space_before(&n.kids, stop, n.ctx, &mut flow);
                    self.node(end, s, indent, tail + 1 + usize::from(comma));
                    self.flat_seq(&n.kids[last.end..], n.ctx, false);
                    self.put(n.close, false);
                    return;
                }
            }
            if items.len() == 1 && n.ctx != Ctx::Slot {
                let body = &n.kids[items[0].clone()];
                let nested = body.iter().any(|k| k.width >= INF);
                let fits_alone = (indent + 1) * INDENT + seq_width(body) <= MAX_WIDTH;
                if nested
                    || !fits_alone
                        && (n.ctx == Ctx::Expr || body.len() > 3 || body[0].kind == Kind::Str)
                {
                    self.put(n.text, space);
                    let mut flow = Flow::default();
                    for i in 0..n.kids.len() {
                        let s = space_before(&n.kids, i, n.ctx, &mut flow);
                        let t = tail_width(&n.kids, i) + 1;
                        self.node(&n.kids[i], s, indent, t);
                    }
                    self.put(n.close, false);
                    return;
                }
            }
            if n.ctx == Ctx::Slot {
                self.put(n.text, space);
                let mut flow = Flow::default();
                for i in 0..n.kids.len() {
                    let s = space_before(&n.kids, i, n.ctx, &mut flow);
                    self.node(&n.kids[i], s, indent, 1);
                }
                self.put(n.close, false);
                return;
            }
        }

        self.put(n.text, space);
        let kids = &n.kids;
        let mut i = 0;
        if kids[0].kind == Kind::Line && kids[0].nl == 0 {
            self.put(kids[0].text, true);
            i = 1;
        }
        let inner = indent + 1;
        // Short plain values share lines instead of taking one each.
        let fill = n.text == "["
            && !comments
            && !forced
            && items.len() > 8
            && items.iter().all(|r| {
                let body = &kids[r.clone()];
                seq_width(body) <= 16 && body.iter().all(|k| k.kind != Kind::Group)
            });
        let mut flow = Flow::default();
        let mut starts: Vec<Option<usize>> = vec![None; kids.len()];
        for r in &items {
            starts[r.start] = Some(if fill { seq_width(&kids[r.clone()]) } else { 0 });
        }
        let mut line_indent = inner;
        let mut first = true;
        while i < kids.len() {
            let k = &kids[i];
            let mut s = space_before(kids, i, n.ctx, &mut flow);
            let prev_line = i > 0 && kids[i - 1].kind == Kind::Line;
            let own_comment = k.comment() && k.nl > 0;
            let after_own =
                i > 0 && kids[i - 1].kind == Kind::Block && kids[i - 1].nl > 0 && k.nl > 0;
            if first {
                self.newline(inner, false);
                first = false;
            } else if own_comment || after_own || prev_line && k.comment() {
                self.newline(inner, k.nl > 1);
            } else if let Some(width) = starts[i] {
                if !(fill && self.col + width + 2 <= MAX_WIDTH) {
                    self.newline(inner, k.nl > 1);
                }
                line_indent = inner;
                flow = Flow::default();
                s = space_before(kids, i, n.ctx, &mut flow);
            } else if prev_line || !k.comment() && significant(kids, i) {
                line_indent = inner + 1;
                self.newline(line_indent, false);
            }
            let t = tail_width(kids, i);
            self.node(k, s, line_indent, t);
            i += 1;
        }
        self.newline(indent, false);
        self.put(n.close, false);
    }

    /// A group laid out with its original line breaks.
    fn kept(&mut self, n: &Node, space: bool, indent: usize) {
        self.put(n.text, space);
        let broken = n.close_nl > 0 || n.kids.iter().any(|k| k.nl > 0);
        let pad = n.text == "{" && !n.kids.is_empty();
        let inner = if broken { indent + 1 } else { indent };
        if let Some(k) = n.kids.first() {
            if k.nl > 0 {
                self.newline(inner, false);
            } else {
                let lead = if self.mode == Mode::Indent {
                    k.gap
                } else {
                    pad || k.comment()
                };
                if lead {
                    self.put("", true);
                }
            }
        }
        self.statements(&n.kids, n.ctx, inner);
        if n.close_nl > 0 || n.kids.last().is_some_and(|k| k.kind == Kind::Line) {
            self.newline(indent, false);
        }
        let close_pad = if self.mode == Mode::Indent {
            false
        } else {
            pad
        };
        self.put(n.close, close_pad);
    }
}

fn seq_width(nodes: &[Node]) -> usize {
    let mut flow = Flow::default();
    let mut w = 0;
    for i in 0..nodes.len() {
        if space_before(nodes, i, Ctx::Expr, &mut flow) {
            w += 1;
        }
        w = (w + nodes[i].width).min(INF);
    }
    w
}

/// Width that must follow `nodes[i]` on the same line.
fn tail_width(nodes: &[Node], i: usize) -> usize {
    let mut w = 0;
    for n in &nodes[i + 1..] {
        if n.nl > 0 || n.comment() {
            break;
        }
        if n.is(",") || n.is(";") {
            return w + 1;
        }
        if n.group("{") {
            return w + 2;
        }
        if n.is("else") || n.is("elif") {
            return w + 7;
        }
        w = (w + n.width + 1).min(INF);
        if w > MAX_WIDTH {
            return w;
        }
    }
    w
}

/// Ranges of the items of a list, without their separators and comments.
fn split_items(kids: &[Node]) -> Vec<std::ops::Range<usize>> {
    let mut items = Vec::new();
    let mut start: Option<usize> = None;
    let mut end = 0;
    for (i, k) in kids.iter().enumerate() {
        if k.comment() {
            continue;
        }
        if k.is(",") {
            if let Some(s) = start.take() {
                items.push(s..end);
            }
            continue;
        }
        if let Some(s) = start {
            let p = &kids[end - 1];
            let continues = p.kind == Kind::Op
                && (is_binary(p.text) || matches!(p.text, ":" | "." | "?"))
                || k.kind == Kind::Op
                    && (is_binary(k.text) || matches!(k.text, "." | "?." | ":" | "?"));
            if k.nl > 0 && !continues {
                items.push(s..end);
                start = Some(i);
            }
        } else {
            start = Some(i);
        }
        end = i + 1;
    }
    if let Some(s) = start {
        items.push(s..end);
    }
    items
}
