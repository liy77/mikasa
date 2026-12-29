//! Precise Mikasa -> Rust. Statements end at line breaks; `func RET name(...)` is a function;
//! `x = e`, `mut x = e` and `x: T = e` introduce bindings; the last bare expression of a block
//! is its value. Everything else is Rust syntax and is copied through untouched, together with
//! every comment and the original layout: the output only differs where Mikasa differs.

use crate::lexer::{is_all_caps, is_keyword, lex, Kind, Token};
use std::collections::HashSet;

#[derive(Debug)]
pub struct Error {
    pub message: String,
    pub line: usize,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

#[derive(Clone, Debug)]
enum Node {
    Tok(usize),
    Group {
        open: usize,
        close: usize,
        children: Vec<Node>,
    },
}

impl Node {
    fn first(&self) -> usize {
        match self {
            Node::Tok(i) => *i,
            Node::Group { open, .. } => *open,
        }
    }
    fn last(&self) -> usize {
        match self {
            Node::Tok(i) => *i,
            Node::Group { close, .. } => *close,
        }
    }
}

pub fn to_rust(src: &str) -> Result<String, Error> {
    let tokens = lex(src).map_err(|e| Error {
        message: e.message,
        line: e.line,
    })?;
    let mut pos = 0;
    let nodes = build(&tokens, &mut pos, None)?;
    let mut t = Translator {
        src,
        tokens: &tokens,
        edits: Vec::new(),
        errors: Vec::new(),
        tests: HashSet::new(),
    };
    t.items(&nodes);
    if let Some(e) = t.errors.drain(..).next() {
        return Err(e);
    }
    Ok(t.apply())
}

/// The Rust path behind a Mikasa library name (`@atomic` -> `std::sync::atomic`).
fn library(name: &str) -> Option<&'static str> {
    Some(match name {
        "atomic" => "std::sync::atomic",
        "sync" => "std::sync",
        "mpsc" => "std::sync::mpsc",
        "ffi" | "c" => "std::ffi",
        "path" => "std::path",
        "time" => "std::time",
        "collections" => "std::collections",
        "fs" => "std::fs",
        "io" => "std::io",
        "thread" => "std::thread",
        "process" => "std::process",
        "env" => "std::env",
        "fmt" => "std::fmt",
        "mem" => "std::mem",
        "ptr" => "std::ptr",
        "cmp" => "std::cmp",
        "net" => "std::net",
        "os" => "std::os",
        "rc" => "std::rc",
        "cell" => "std::cell",
        "hash" => "std::hash",
        "iter" => "std::iter",
        "str" => "std::str",
        "string" => "std::string",
        "borrow" => "std::borrow",
        "ops" => "std::ops",
        "any" => "std::any",
        "num" => "std::num",
        "error" => "std::error",
        "char" => "std::char",
        "slice" => "std::slice",
        "vec" => "std::vec",
        "convert" => "std::convert",
        "marker" => "std::marker",
        "panic" => "std::panic",
        "array" => "std::array",
        "alloc" => "std::alloc",
        "arch" => "std::arch",
        "ascii" => "std::ascii",
        "backtrace" => "std::backtrace",
        "default" => "std::default",
        "future" => "std::future",
        "hint" => "std::hint",
        "option" => "std::option",
        "pin" => "std::pin",
        "primitive" => "std::primitive",
        "result" => "std::result",
        "task" => "std::task",
        _ => return None,
    })
}

/// A string literal holding `text`, for assertion messages.
// Used once the contract handlers land.
#[allow(dead_code)]
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `old(expr)` in an `ensures` clause: each becomes a value captured on entry.
// Used once the `ensures` handler lands.
#[allow(dead_code)]
fn take_olds(cond: &str, olds: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(cond.len());
    let mut rest = cond;
    while let Some(at) = rest.find("old(") {
        let word_before = rest[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c == '_' || c.is_ascii_alphanumeric());
        if word_before {
            out.push_str(&rest[..at + 4]);
            rest = &rest[at + 4..];
            continue;
        }
        let inner = &rest[at + 4..];
        let mut depth = 1;
        let mut end = None;
        for (i, c) in inner.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..at]);
        out.push_str(&format!("__old_{}", olds.len()));
        olds.push(inner[..end].trim().to_string());
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    out
}

// Used once the `test` handler lands.
#[allow(dead_code)]
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "unnamed".into()
    } else {
        out
    }
}

fn build(tokens: &[Token], pos: &mut usize, closer: Option<&str>) -> Result<Vec<Node>, Error> {
    let mut out = Vec::new();
    while *pos < tokens.len() {
        let tok = &tokens[*pos];
        match tok.kind {
            Kind::Open => {
                let open = *pos;
                let want = match tok.text.as_str() {
                    "(" => ")",
                    "[" => "]",
                    _ => "}",
                };
                *pos += 1;
                let children = build(tokens, pos, Some(want))?;
                if *pos >= tokens.len() {
                    return Err(Error {
                        message: format!("unclosed `{}`", tok.text),
                        line: tok.line,
                    });
                }
                out.push(Node::Group {
                    open,
                    close: *pos,
                    children,
                });
                *pos += 1;
            }
            Kind::Close => {
                if closer == Some(tok.text.as_str()) {
                    return Ok(out);
                }
                return Err(Error {
                    message: format!("unexpected `{}`", tok.text),
                    line: tok.line,
                });
            }
            _ => {
                out.push(Node::Tok(*pos));
                *pos += 1;
            }
        }
    }
    if closer.is_some() {
        return Err(Error {
            message: "unexpected end of file".into(),
            line: tokens.last().map_or(1, |t| t.line),
        });
    }
    Ok(out)
}

/// Tokens that, at the start of a line, continue the statement above.
const CONTINUE_START: &[&str] = &[
    ".", "?", "else", "=>", "&&", "||", "as", "+", "-", "/", "%", "==", "!=", "<", ">", "<=", ">=",
    "..", "..=", "where", "->", "=", "+=", "-=", "*=", "/=", "%=", "^=", "&=", "|=", "<<=", ">>=",
    "^",
];

/// Tokens that, at the end of a line, leave the statement open.
const CONTINUE_END: &[&str] = &[
    "+", "-", "*", "/", "%", "&&", "||", "==", "!=", "<", "<=", ">=", "=", "+=", "-=", "*=", "/=",
    "%=", "^=", "&=", "|=", "<<=", ">>=", "->", "=>", ",", ".", "::", "as", "&", ":", "^", "..",
    "..=", "!", "#",
];

/// Keywords that begin a construct whose block may start on the next line.
const BLOCK_HEADS: &[&str] = &[
    "func", "fn", "impl", "trait", "struct", "enum", "union", "mod", "extern", "if", "while",
    "for", "loop", "match", "unsafe", "else", "async", "pub", "const", "static",
];

const ITEM_HEADS: &[&str] = &[
    "func", "struct", "enum", "union", "impl", "trait", "mod", "use", "import", "static", "type",
];

/// Contract clauses between a function's signature and its body.
const CLAUSES: &[&str] = &["requires", "ghost", "ensures"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pending {
    None,
    Block,
    Cond { let_mode: bool, seen_eq: bool },
    For { seen_in: bool },
    Match,
}

struct Translator<'a> {
    src: &'a str,
    tokens: &'a [Token],
    /// (byte offset, bytes to delete, text to insert)
    edits: Vec<(usize, usize, String)>,
    errors: Vec<Error>,
    /// Function names already given to `test "..."` blocks.
    #[allow(dead_code)]
    tests: HashSet<String>,
}

impl<'a> Translator<'a> {
    fn tok(&self, i: usize) -> &Token {
        &self.tokens[i]
    }

    fn text(&self, n: &Node) -> &str {
        match n {
            Node::Tok(i) => &self.tokens[*i].text,
            Node::Group { open, .. } => &self.tokens[*open].text,
        }
    }

    fn is_tok(&self, n: &Node, text: &str) -> bool {
        matches!(n, Node::Tok(i) if self.tokens[*i].text == text)
    }

    fn is_group(&self, n: &Node, open: &str) -> bool {
        matches!(n, Node::Group { open: o, .. } if self.tokens[*o].text == open)
    }

    fn apply(mut self) -> String {
        self.edits.sort_by_key(|e| e.0);
        let mut out = String::with_capacity(self.src.len() + 1024);
        let mut at = 0;
        for (pos, del, ins) in &self.edits {
            if *pos < at {
                continue;
            }
            out.push_str(&self.src[at..*pos]);
            out.push_str(ins);
            at = pos + del;
        }
        out.push_str(&self.src[at..]);
        out
    }

    fn insert(&mut self, pos: usize, text: &str) {
        self.edits.push((pos, 0, text.to_string()));
    }

    fn ensure_semi(&mut self, stmt: &[Node]) {
        if let Some(last) = stmt.last() {
            if !self.is_tok(last, ";") {
                let end = self.tok(last.last()).end;
                self.insert(end, ";");
            }
        }
    }

    /// Splits the nodes of one level into statements.
    fn split(&self, nodes: &'_ [Node]) -> Vec<std::ops::Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        let mut i = 0;
        while i < nodes.len() {
            if self.is_tok(&nodes[i], ";") {
                out.push(start..i + 1);
                start = i + 1;
                i += 1;
                continue;
            }
            if i > start && self.boundary(&nodes[start..i], &nodes[i]) {
                out.push(start..i);
                start = i;
            }
            i += 1;
        }
        if start < nodes.len() {
            out.push(start..nodes.len());
        }
        out
    }

    fn only_attrs(&self, stmt: &[Node]) -> bool {
        let mut k = 0;
        let mut any = false;
        while k < stmt.len() {
            if self.is_tok(&stmt[k], "#") {
                let mut j = k + 1;
                if j < stmt.len() && self.is_tok(&stmt[j], "!") {
                    return false;
                }
                if j < stmt.len() && self.is_group(&stmt[j], "[") {
                    j += 1;
                    k = j;
                    any = true;
                    continue;
                }
            }
            return false;
        }
        any
    }

    fn head_keyword(&self, stmt: &[Node]) -> Option<String> {
        let k = self.skip_attrs(stmt);
        let mut k = k;
        while k < stmt.len() {
            let t = self.text(&stmt[k]).to_string();
            if t == "pub" {
                k += 1;
                if k < stmt.len() && self.is_group(&stmt[k], "(") {
                    k += 1;
                }
                continue;
            }
            if matches!(stmt[k], Node::Tok(_)) {
                return Some(t);
            }
            return None;
        }
        None
    }

    fn boundary(&self, stmt: &[Node], next: &Node) -> bool {
        // A named import may put the braces, `from`, or library on another line.
        if self.head_keyword(stmt).as_deref() == Some("import")
            && matches!(self.text(next), "{" | "from" | "@")
        {
            return false;
        }
        if self.head_keyword(stmt).as_deref() == Some("import")
            && stmt
                .last()
                .is_some_and(|n| self.is_tok(n, "@") || self.is_tok(n, "from"))
        {
            return false;
        }
        let first = self.tok(next.first());
        if !first.line_start {
            return false;
        }
        // A contract and its body belong to the same function even on
        // separate lines. A completed function must still end its statement.
        if self.head_keyword(stmt).as_deref() == Some("func")
            && (CLAUSES.contains(&first.text.as_str()) || self.is_group(next, "{"))
            && stmt.iter().enumerate().all(|(i, node)| {
                !self.is_group(node, "{") || (i > 0 && CLAUSES.contains(&self.text(&stmt[i - 1])))
            })
        {
            return false;
        }
        if self.only_attrs(stmt) {
            return false;
        }
        // The import list and its `from` clause can each start on a new line.
        if self.head_keyword(stmt).as_deref() == Some("import")
            && (self.is_group(next, "{")
                || self.is_tok(next, "from")
                || stmt
                    .last()
                    .is_some_and(|n| self.is_tok(n, "from") || self.is_tok(n, "@")))
        {
            return false;
        }
        let last = self.tok(stmt[stmt.len() - 1].last());
        let glob = last.text == "*" && stmt.len() >= 2 && self.is_tok(&stmt[stmt.len() - 2], "::");
        if matches!(stmt[stmt.len() - 1], Node::Tok(_))
            && CONTINUE_END.contains(&last.text.as_str())
            && !glob
        {
            return false;
        }
        if matches!(next, Node::Tok(_)) && CONTINUE_START.contains(&first.text.as_str()) {
            return false;
        }
        // A closing `}` that ends a line ends the statement, whatever the next line's indent.
        if self.is_group(&stmt[stmt.len() - 1], "{") && !self.is_group(next, "{") {
            return true;
        }
        let start = self.tok(stmt[self.skip_attrs(stmt).min(stmt.len() - 1)].first());
        if self.is_group(next, "{") {
            let has_brace = stmt.iter().any(|n| self.is_group(n, "{"));
            let head = self.head_keyword(stmt).unwrap_or_default();
            let last_text = last.text.as_str();
            let closure = matches!(stmt[stmt.len() - 1], Node::Tok(_))
                && matches!(last_text, "|" | "||" | "move");
            if !has_brace && (BLOCK_HEADS.contains(&head.as_str()) || closure) {
                return false;
            }
            // `} else if a\n    && b\n{` and `x = match long\n    .chain()\n{`: the block belongs to
            // the construct opened after the last block.
            let tail = stmt
                .iter()
                .rposition(|n| self.is_group(n, "{"))
                .map_or(0, |p| p + 1);
            if stmt[tail..]
                .iter()
                .any(|n| matches!(n, Node::Tok(_)) && BLOCK_HEADS.contains(&self.text(n)))
            {
                return false;
            }
        }
        first.indent <= start.indent
    }

    fn skip_attrs(&self, stmt: &[Node]) -> usize {
        let mut k = 0;
        while k + 1 < stmt.len() && self.is_tok(&stmt[k], "#") {
            let mut j = k + 1;
            if self.is_tok(&stmt[j], "!") {
                j += 1;
            }
            if j < stmt.len() && self.is_group(&stmt[j], "[") {
                k = j + 1;
            } else {
                break;
            }
        }
        k
    }

    fn items(&mut self, nodes: &[Node]) {
        for range in self.split(nodes) {
            let stmt = nodes[range].to_vec();
            self.item(&stmt, true);
        }
    }

    /// Whether the statement (after attributes) is an item, and its head keyword.
    fn item_head(&self, stmt: &[Node]) -> Option<String> {
        let mut k = self.skip_attrs(stmt);
        while k < stmt.len() {
            let t = self.text(&stmt[k]).to_string();
            match t.as_str() {
                "pub" => {
                    k += 1;
                    if k < stmt.len() && self.is_group(&stmt[k], "(") {
                        k += 1;
                    }
                }
                "async" | "default" => k += 1,
                "unsafe" => {
                    if k + 1 < stmt.len() && self.is_group(&stmt[k + 1], "{") {
                        return None;
                    }
                    k += 1;
                }
                "const" => {
                    if k + 1 < stmt.len() && self.is_group(&stmt[k + 1], "{") {
                        return None;
                    }
                    if k + 1 < stmt.len()
                        && matches!(
                            self.text(&stmt[k + 1]),
                            "func" | "unsafe" | "extern" | "async"
                        )
                    {
                        k += 1;
                    } else {
                        return Some("const".into());
                    }
                }
                "extern" => {
                    let n1 = stmt
                        .get(k + 1)
                        .map(|n| self.text(n).to_string())
                        .unwrap_or_default();
                    if n1 == "crate" {
                        return Some("extern_crate".into());
                    }
                    let mut j = k + 1;
                    if j < stmt.len()
                        && matches!(stmt[j], Node::Tok(i) if self.tokens[i].kind == Kind::Literal)
                    {
                        j += 1;
                    }
                    if j < stmt.len() && self.is_group(&stmt[j], "{") {
                        return Some("extern_block".into());
                    }
                    k = j;
                }
                "macro_rules" => return Some("macro_rules".into()),
                _ => {
                    if ITEM_HEADS.contains(&t.as_str()) && matches!(stmt[k], Node::Tok(_)) {
                        return Some(t);
                    }
                    return None;
                }
            }
        }
        None
    }

    // Named std imports resolve through rustc, with no reimplemented API. In
    // particular @uikit in Precise is the linked Mocida Rust host API, not
    // the Astra renderer process protocol; Cargo must provide mui-runtime.
    fn named_library_import(&mut self, stmt: &[Node]) {
        let Some(k) = stmt.iter().position(|n| self.is_tok(n, "import")) else {
            return;
        };
        let line = self.tok(stmt[k].first()).line;
        let fail = |this: &mut Self, message: &str| {
            this.errors.push(Error {
                line,
                message: message.into(),
            });
        };
        let rest = &stmt[k + 1..];
        let rest = if rest.last().is_some_and(|n| self.is_tok(n, ";")) {
            &rest[..rest.len() - 1]
        } else {
            rest
        };
        let [Node::Group { children, open, .. }, from, at, lib] = rest else {
            fail(self, "expected named import: import { Name } from @library");
            return;
        };
        if self.tok(*open).text != "{" || !self.is_tok(from, "from") || !self.is_tok(at, "@") {
            fail(self, "expected named import: import { Name } from @library");
            return;
        }
        let (rust_path, exports): (&str, Option<&[&str]>) = match self.text(lib) {
            "uikit" => (
                "mui_runtime::native",
                Some(&["desktop_glass", "SignalBridge"]),
            ),
            // The engine of @http (crates/mikasa-http); Cargo must provide it too.
            "http" => (
                "mikasa_http",
                Some(&["HttpRequest", "HttpResponse", "HttpStream"]),
            ),
            // Optional authenticated P2P transport for precise projects.
            "quic" => ("mikasa_quic", Some(&["QuicPeer", "PeerEvent"])),
            // The engine of @ai (crates/mikasa-ai), likewise.
            "ai" => (
                "mikasa_ai",
                Some(&["AiClient", "AiEvent", "AiRequest", "AiResult", "AiStream"]),
            ),
            name => match library(name) {
                Some(path) => (path, None),
                None => {
                    fail(
                        self,
                        "unsupported Precise builtin import; use an explicit Rust use path",
                    );
                    return;
                }
            },
        };
        let mut names = children.as_slice();
        let mut count = 0;
        while !names.is_empty() {
            let name = self.text(&names[0]);
            if !matches!(names[0], Node::Tok(i) if self.tok(i).kind == Kind::Ident)
                || exports.is_some_and(|allowed| !allowed.contains(&name))
            {
                fail(
                    self,
                    &format!("unsupported Precise export {name} from @{}", self.text(lib)),
                );
                return;
            }
            count += 1;
            names = &names[1..];
            if names.first().is_some_and(|n| self.is_tok(n, "as")) {
                if !matches!(names.get(1), Some(Node::Tok(i)) if self.tok(*i).kind == Kind::Ident) {
                    fail(self, "expected named import alias");
                    return;
                }
                names = &names[2..];
            }
            if !names.is_empty() {
                if !self.is_tok(&names[0], ",") {
                    fail(self, "expected comma in named import");
                    return;
                }
                names = &names[1..];
            }
        }
        if count == 0 {
            fail(self, "empty named import");
            return;
        }
        let import = self.tok(stmt[k].first());
        self.edits.push((
            import.start,
            import.end - import.start,
            format!("use ::{rust_path}::"),
        ));
        // Individual token edits preserve comments even in multiline imports.
        for n in [from, at, lib] {
            let t = self.tok(n.first());
            self.edits.push((t.start, t.end - t.start, String::new()));
        }
        self.ensure_semi(stmt);
    }

    fn item(&mut self, stmt: &[Node], top: bool) {
        let head = self.item_head(stmt);
        match head.as_deref() {
            Some("func") => self.func(stmt),
            Some("impl") | Some("trait") => {
                if let Some(Node::Group { children, .. }) =
                    stmt.iter().rev().find(|n| self.is_group(n, "{"))
                {
                    let children = children.clone();
                    self.items(&children);
                }
            }
            Some("mod") => match stmt.last() {
                Some(Node::Group { children, open, .. }) if self.tokens[*open].text == "{" => {
                    let children = children.clone();
                    self.items(&children);
                }
                _ => self.ensure_semi(stmt),
            },
            Some("extern_block") | Some("macro_rules") => {}
            Some("struct") | Some("enum") | Some("union") => {
                if !stmt.last().is_some_and(|n| self.is_group(n, "{")) {
                    self.ensure_semi(stmt);
                }
            }
            Some("import") => {
                let Some(k) = stmt.iter().position(|n| self.is_tok(n, "import")) else {
                    return;
                };
                let end =
                    stmt.len() - usize::from(stmt.last().is_some_and(|n| self.is_tok(n, ";")));
                if end == k + 5 && self.is_tok(&stmt[k + 3], "@") {
                    self.named_library_import(stmt);
                } else {
                    self.import(stmt);
                }
            }
            Some("use") | Some("type") | Some("extern_crate") => self.ensure_semi(stmt),
            Some("const") | Some("static") => {
                if let Some(eq) = stmt.iter().position(|n| self.is_tok(n, "=")) {
                    let rest = stmt[eq + 1..].to_vec();
                    self.expr(&rest, None);
                }
                self.ensure_semi(stmt);
            }
            _ => {
                if top {
                    let k = self.skip_attrs(stmt);
                    if k < stmt.len() && self.is_tok(&stmt[k], "#") {
                        return;
                    }
                    // Item-level macro invocations: `name!(...)` / `name![...]`.
                    if stmt.len() >= k + 3
                        && matches!(stmt[k], Node::Tok(_))
                        && self.is_tok(&stmt[k + 1], "!")
                        && !stmt.last().is_some_and(|n| self.is_group(n, "{"))
                    {
                        self.ensure_semi(stmt);
                    }
                }
            }
        }
    }

    /// `import { names } from @library` becomes a Rust use tree.
    fn import(&mut self, stmt: &[Node]) {
        let Some(k) = stmt.iter().position(|n| self.is_tok(n, "import")) else {
            return;
        };
        let fail = |this: &mut Self, message: &str| {
            this.errors.push(Error {
                message: message.into(),
                line: this.tok(stmt[k].first()).line,
            });
        };
        let end = if stmt.last().is_some_and(|n| self.is_tok(n, ";")) {
            stmt.len() - 1
        } else {
            stmt.len()
        };
        if k + 3 >= end || !self.is_group(&stmt[k + 1], "{") || !self.is_tok(&stmt[k + 2], "from") {
            fail(self, "expected `import { ... } from library`");
            return;
        }
        let group = &stmt[k + 1];
        let group_start = self.tok(group.first()).start;
        let group_end = self.tok(group.last()).end;
        if syn::parse_str::<syn::ItemUse>(&format!("use {};", &self.src[group_start..group_end]))
            .is_err()
        {
            fail(self, "invalid import list");
            return;
        }
        let path = &stmt[k + 3..end];
        let (at_library, path) = if path.first().is_some_and(|n| self.is_tok(n, "@")) {
            (true, &path[1..])
        } else {
            (false, path)
        };
        if path.is_empty()
            || path.iter().enumerate().any(|(i, n)| {
                if i % 2 == 0 {
                    !matches!(n, Node::Tok(t) if self.tokens[*t].kind == Kind::Ident)
                } else {
                    !self.is_tok(n, "::") && !self.is_tok(n, ".")
                }
            })
            || path.len() % 2 == 0
        {
            fail(self, "invalid import library path");
            return;
        }
        let root = self.text(&path[0]);
        let base = if at_library || (path.len() == 1 && library(root).is_some()) {
            match library(root) {
                Some(base) => base.to_string(),
                None => {
                    fail(self, &format!("unknown library `@{root}`"));
                    return;
                }
            }
        } else {
            root.to_string()
        };
        let mut rust_path = base;
        for n in path.iter().skip(2).step_by(2) {
            rust_path.push_str("::");
            rust_path.push_str(self.text(n));
        }
        let import_tok = self.tok(stmt[k].first());
        self.edits.push((
            import_tok.start,
            import_tok.end - import_tok.start,
            format!("use {rust_path}::"),
        ));
        // Delete only tokens, leaving intervening comments and whitespace intact.
        for node in &stmt[k + 2..end] {
            let token = self.tok(node.first());
            self.edits
                .push((token.start, token.end - token.start, String::new()));
        }
        if end == stmt.len() {
            self.insert(group_end, ";");
        }
    }

    /// Synchronous scalar contracts. The closure captures every return path,
    /// including explicit early returns, before checking the postconditions.
    /// Keep the original body in place so its normal translation still runs.
    fn contracts(&mut self, clauses: &[Node], body: &Node, ret: &str) {
        let mut entry = String::new();
        let mut exit = String::new();
        let mut ghosts = HashSet::new();
        let error = |node: &Node, message: &str| Error {
            line: self.tokens[node.first()].line,
            message: message.to_owned(),
        };
        for pair in clauses.chunks(2) {
            let [name, block @ Node::Group { children, .. }] = pair else {
                self.errors
                    .push(error(&pair[0], "expected a contract block"));
                return;
            };
            if !self.is_group(block, "{") || children.is_empty() {
                self.errors
                    .push(error(name, "expected a nonempty contract clause"));
                return;
            }
            let text = self.src[self.tok(block.first()).end..self.tok(block.last()).start].trim();
            match self.text(name) {
                "requires" => entry.push_str(&format!("assert!(({text}), \"requires failed\"); ")),
                "ghost" => {
                    if children.len() < 3
                        || !self.is_tok(&children[1], "=")
                        || self.text(&children[0]) == "result"
                        || !ghosts.insert(self.text(&children[0]).to_owned())
                    {
                        self.errors.push(error(
                            name,
                            "expected a unique ghost binding: name = expression",
                        ));
                        return;
                    }
                    entry.push_str(&format!("let {text}; "));
                }
                "ensures" => exit.push_str(&format!("assert!(({text}), \"ensures failed\"); ")),
                _ => {
                    self.errors
                        .push(error(name, "unexpected clause after function signature"));
                    return;
                }
            }
        }
        if self.tokens[body.first()..=body.last()]
            .iter()
            .any(|t| ghosts.contains(&t.text))
        {
            self.errors.push(error(
                body,
                "ghost bindings are only available in contracts",
            ));
            return;
        }
        let start = self.tok(clauses[0].first()).start;
        if !exit.is_empty() {
            let ty = if ret.is_empty() || ret == "void" {
                "()"
            } else {
                ret
            };
            entry.push_str(&format!("let result: {ty} = (|| -> {ty} {{ "));
            self.insert(
                self.tok(body.last()).start,
                &format!("}})(); {exit} result "),
            );
        }
        self.edits.push((
            start,
            self.tok(body.first()).end - start,
            format!("{{ {entry}"),
        ));
    }

    /// `func RET name<G>(params) where ... { body }` -> `fn name<G>(params) -> RET where ... { body }`.
    fn func(&mut self, stmt: &[Node]) {
        let Some(f) = stmt.iter().position(|n| self.is_tok(n, "func")) else {
            return;
        };
        let body = stmt.iter().rposition(|n| self.is_group(n, "{"));
        let limit = stmt
            .iter()
            .enumerate()
            .skip(f + 1)
            .find(|(_, n)| self.is_tok(n, "where") || self.is_tok(n, ";"))
            .map(|(i, _)| i)
            .or(body)
            .unwrap_or(stmt.len());
        let Some(params) = (f + 1..limit).rev().find(|&i| self.is_group(&stmt[i], "(")) else {
            return;
        };
        let mut name = params - 1;
        if self.is_tok(&stmt[name], ">") {
            let mut depth = 0i32;
            let mut j = name;
            loop {
                if self.is_tok(&stmt[j], ">") {
                    depth += 1;
                } else if self.is_tok(&stmt[j], "<") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                if j == f + 1 {
                    break;
                }
                j -= 1;
            }
            name = j - 1;
        }
        let func_tok = self.tok(stmt[f].first()).clone();
        let name_tok = self.tok(stmt[name].first()).clone();
        let ret = if name > f + 1 {
            let a = self.tok(stmt[f + 1].first()).start;
            let b = self.tok(stmt[name - 1].last()).end;
            self.src[a..b].to_string()
        } else {
            String::new()
        };
        self.edits.push((
            func_tok.start,
            name_tok.start - func_tok.start,
            "fn ".into(),
        ));
        if !ret.is_empty() && ret != "void" {
            let close = self.tok(stmt[params].last()).end;
            self.insert(close, &format!(" -> {ret}"));
        }
        match body {
            Some(b) if b > params => {
                if let Some(start) =
                    (params + 1..b).find(|&i| CLAUSES.contains(&self.text(&stmt[i])))
                {
                    self.contracts(&stmt[start..b], &stmt[b], &ret);
                }
                if let Node::Group { children, .. } = &stmt[b] {
                    let children = children.clone();
                    self.block(&children, Some(func_tok.start));
                }
            }
            _ => self.ensure_semi(stmt),
        }
    }

    /// Identifiers seen from the start of the innermost function up to `upto`.
    fn seen(&self, func_start: Option<usize>, upto: usize) -> HashSet<&str> {
        let from = func_start.unwrap_or(0);
        self.tokens
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                t.kind == Kind::Ident
                    && t.start >= from
                    && t.start < upto
                    && !crate::lexer::is_path_segment(self.tokens, *i)
            })
            .map(|(_, t)| t.text.as_str())
            .collect()
    }

    fn block(&mut self, nodes: &[Node], func_start: Option<usize>) {
        let ranges = self.split(nodes);
        let count = ranges.len();
        for (idx, range) in ranges.into_iter().enumerate() {
            let stmt = nodes[range].to_vec();
            self.statement(&stmt, func_start, idx + 1 == count);
        }
    }

    fn statement(&mut self, stmt: &[Node], func_start: Option<usize>, last: bool) {
        let k = self.skip_attrs(stmt);
        if k >= stmt.len() {
            return;
        }
        if self.item_head(stmt).is_some() {
            self.item(stmt, false);
            return;
        }
        let first = &stmt[k];
        let first_text = self.text(first).to_string();
        let first_kind = self.tok(first.first()).kind;
        let mut binding = false;
        if first_text == "auto"
            && stmt
                .get(k + 1)
                .is_some_and(|n| matches!(n, Node::Tok(i) if self.tokens[*i].kind == Kind::Ident))
        {
            let name = if stmt.get(k + 1).is_some_and(|n| self.is_tok(n, "mut")) {
                k + 2
            } else {
                k + 1
            };
            if stmt
                .get(name)
                .is_some_and(|n| matches!(n, Node::Tok(i) if self.tokens[*i].kind == Kind::Ident))
                && stmt.get(name + 1).is_some_and(|n| self.is_tok(n, "="))
            {
                let token = self.tok(first.first());
                self.edits
                    .push((token.start, token.end - token.start, "let".into()));
                binding = true;
            }
        } else if first_text == "let" {
            binding = true;
        } else if first_text == "mut"
            && stmt
                .get(k + 1)
                .is_some_and(|n| matches!(n, Node::Tok(i) if self.tokens[*i].kind == Kind::Ident))
        {
            let at = self.tok(first.first()).start;
            self.insert(at, "let ");
            binding = true;
        } else if first_kind == Kind::Ident
            && !is_keyword(&first_text)
            && matches!(first, Node::Tok(_))
        {
            let next = stmt.get(k + 1);
            if next.is_some_and(|n| self.is_tok(n, ":")) {
                let at = self.tok(first.first()).start;
                self.insert(at, "let ");
                binding = true;
            } else if next.is_some_and(|n| self.is_tok(n, "=")) {
                let at = self.tok(first.first()).start;
                let declared = self.seen(func_start, at).contains(first_text.as_str());
                if !declared && !is_all_caps(&first_text) {
                    self.insert(at, "let ");
                    binding = true;
                }
            }
        }
        let body = stmt[k..].to_vec();
        if binding {
            // Braces before the binding's `=` belong to its pattern.
            if let Some(eq) = body.iter().position(|n| self.is_tok(n, "=")) {
                let rest = body[eq + 1..].to_vec();
                self.expr(&rest, func_start);
            }
            self.ensure_semi(stmt);
            return;
        }
        self.expr(&body, func_start);
        if self.is_tok(stmt.last().unwrap(), ";") {
            return;
        }
        if self.block_like(&body) || last {
            return;
        }
        self.ensure_semi(stmt);
    }

    fn block_like(&self, body: &[Node]) -> bool {
        let Some(first) = body.first() else {
            return false;
        };
        if !body.last().is_some_and(|n| self.is_group(n, "{")) {
            return false;
        }
        if self.is_group(first, "{") {
            return body.len() == 1;
        }
        let t = self.text(first);
        if matches!(t, "if" | "match" | "loop" | "while" | "for") {
            return true;
        }
        if matches!(t, "unsafe" | "const") && body.len() == 2 {
            return true;
        }
        if self.tok(first.first()).kind == Kind::Lifetime
            && body.get(1).is_some_and(|n| self.is_tok(n, ":"))
        {
            return true;
        }
        false
    }

    /// Walks an expression, translating the blocks nested in it.
    fn expr(&mut self, nodes: &[Node], func_start: Option<usize>) {
        let mut pending = Pending::None;
        let mut i = 0;
        while i < nodes.len() {
            let n = &nodes[i];
            match n {
                Node::Tok(t) => {
                    let text = self.tokens[*t].text.clone();
                    match text.as_str() {
                        "if" | "while" => {
                            let let_mode = nodes.get(i + 1).is_some_and(|n| self.is_tok(n, "let"));
                            pending = Pending::Cond {
                                let_mode,
                                seen_eq: false,
                            };
                        }
                        "=" => {
                            if let Pending::Cond { let_mode: true, .. } = pending {
                                pending = Pending::Cond {
                                    let_mode: true,
                                    seen_eq: true,
                                };
                            }
                        }
                        // `for<'a>` in a type is not a loop.
                        "for" if !nodes.get(i + 1).is_some_and(|n| self.is_tok(n, "<")) => {
                            pending = Pending::For { seen_in: false };
                        }
                        "in" => {
                            if let Pending::For { .. } = pending {
                                pending = Pending::For { seen_in: true };
                            }
                        }
                        "match" => pending = Pending::Match,
                        // `unsafe extern "C" fn(...)` and `impl Trait` are types, not blocks.
                        "fn" | "extern" | "impl" | "dyn" if pending == Pending::Block => {
                            pending = Pending::None;
                        }
                        "loop" | "unsafe" | "else" | "async" | "try"
                            if !(text == "else"
                                && nodes.get(i + 1).is_some_and(|n| self.is_tok(n, "if"))) =>
                        {
                            pending = Pending::Block;
                        }
                        _ => {}
                    }
                }
                Node::Group { open, children, .. } => {
                    let delim = self.tokens[*open].text.clone();
                    let children = children.clone();
                    if delim != "{" {
                        if delim == "(" || delim == "[" {
                            // Function arguments, tuples, arrays and macro inputs are expressions.
                            if !(i > 0
                                && self.is_tok(&nodes[i - 1], "!")
                                && delim == "["
                                && self.attr_bracket(nodes, i))
                            {
                                self.expr(&children, func_start);
                            }
                        }
                        i += 1;
                        continue;
                    }
                    let prev = if i > 0 { Some(&nodes[i - 1]) } else { None };
                    let prev_text = prev.map(|p| self.text(p).to_string()).unwrap_or_default();
                    let prev_kind = prev.map(|p| self.tok(p.last()).kind);
                    let kind = match pending {
                        Pending::Cond {
                            let_mode: true,
                            seen_eq: false,
                        } => "pattern",
                        Pending::For { seen_in: false } => "pattern",
                        Pending::Cond { .. } | Pending::For { .. } | Pending::Block => "block",
                        Pending::Match => "match",
                        Pending::None => {
                            if prev_text == "!" {
                                "macro"
                            } else if matches!(prev_text.as_str(), "=>" | "|" | "||" | "move") {
                                "block"
                            } else if prev.is_some_and(|p| matches!(p, Node::Tok(_)))
                                && (prev_kind == Some(Kind::Ident) && !is_keyword(&prev_text)
                                    || prev_text == ">"
                                    || prev_text == "Self")
                            {
                                if self.closure_return_type(nodes, i) {
                                    "block"
                                } else {
                                    "struct"
                                }
                            } else {
                                "block"
                            }
                        }
                    };
                    match kind {
                        "block" => {
                            pending = Pending::None;
                            self.block(&children, func_start);
                        }
                        "match" => {
                            pending = Pending::None;
                            self.match_body(&children, func_start);
                        }
                        "struct" => self.expr(&children, func_start),
                        _ => {}
                    }
                }
            }
            i += 1;
        }
    }

    fn attr_bracket(&self, nodes: &[Node], i: usize) -> bool {
        i >= 2 && self.is_tok(&nodes[i - 1], "!") && self.is_tok(&nodes[i - 2], "#")
    }

    /// `|args| -> Type { ... }`: a closure body, not a struct literal.
    fn closure_return_type(&self, nodes: &[Node], i: usize) -> bool {
        let mut j = i;
        let mut depth = 0i32;
        while j > 0 {
            j -= 1;
            let t = self.text(&nodes[j]);
            match t {
                ">" => depth += 1,
                "<" => depth -= 1,
                "->" if depth == 0 => {
                    return (0..j)
                        .rev()
                        .any(|k| matches!(self.text(&nodes[k]), "|" | "||"));
                }
                "=" | ";" | "=>" => return false,
                "," if depth == 0 => return false,
                _ => {}
            }
        }
        false
    }

    fn match_body(&mut self, nodes: &[Node], func_start: Option<usize>) {
        let mut i = 0;
        while i < nodes.len() {
            // Pattern (and guard) up to `=>`.
            let mut guard_from = None;
            while i < nodes.len() && !self.is_tok(&nodes[i], "=>") {
                if self.is_tok(&nodes[i], "if") && guard_from.is_none() {
                    guard_from = Some(i + 1);
                }
                i += 1;
            }
            if let Some(g) = guard_from {
                let guard = nodes[g..i].to_vec();
                self.expr(&guard, func_start);
            }
            if i >= nodes.len() {
                break;
            }
            i += 1;
            if i < nodes.len() && self.is_group(&nodes[i], "{") {
                if let Node::Group { children, .. } = &nodes[i] {
                    let children = children.clone();
                    self.block(&children, func_start);
                }
                i += 1;
                if i < nodes.len() && self.is_tok(&nodes[i], ",") {
                    i += 1;
                }
                continue;
            }
            let start = i;
            while i < nodes.len() && !self.is_tok(&nodes[i], ",") {
                i += 1;
            }
            let arm = nodes[start..i].to_vec();
            self.expr(&arm, func_start);
            if i < nodes.len() {
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod scalar_contract_tests {
    use super::to_rust;

    #[test]
    fn early_returns_are_checked_and_adjacent_functions_stay_separate() {
        let code = to_rust("pub func i64 index(n: i64)\n requires { n >= 0 }\n ghost { limit = n + 1 }\n ensures { result < limit }\n{\n if n == 0 { return 0 }\n return n\n}\nfunc i64 next() { return 3 }").unwrap();
        assert!(code.contains("let limit = n + 1;"));
        assert!(code.contains("requires failed"));
        assert!(code.contains("ensures failed"));
        assert!(code.contains("fn next() -> i64"));
        assert!(code.find("return n").unwrap() < code.find("ensures failed").unwrap());
        syn::parse_file(&code).unwrap();
    }

    #[test]
    fn ghost_cannot_be_used_as_a_runtime_value() {
        assert!(to_rust("func i64 f(x: i64) ghost { before = x } { return before }").is_err());
        assert!(to_rust("func i64 f(x: i64) requires {} { return x }").is_err());
    }
}
