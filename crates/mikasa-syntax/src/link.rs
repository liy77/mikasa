//! Declarative dynamic C links. Both backends lower the same closed grammar
//! to the trusted @c registry, not a linker directive or guessed foreign ABI.
#![forbid(unsafe_code)]

use crate::{
    ast::Span,
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

#[derive(Debug, Clone)]
pub struct LinkError {
    pub span: Span,
    pub message: String,
}
impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "link @ {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}
impl std::error::Error for LinkError {}
type Result<T> = std::result::Result<T, LinkError>;

/// First call in the body of a function that a system linker will provide. Its literal is
/// `symbol|result(arguments)`. Only object targets of the direct AOT compiler accept it.
pub const STATIC_LINK: &str = "__mika_static_link";

fn error(range: Range<usize>, message: impl Into<String>) -> LinkError {
    LinkError {
        span: Span::new(range.start as u32, range.end as u32),
        message: message.into(),
    }
}

#[derive(Debug)]
pub struct Lowered<'a> {
    pub source: Cow<'a, str>,
    ranges: Vec<(Range<usize>, Range<usize>, bool)>,
}
impl Lowered<'_> {
    pub fn generated(&self, span: Span) -> bool {
        self.ranges
            .iter()
            .any(|(out, _, generated)| *generated && out.contains(&(span.start as usize)))
    }
    pub fn original_span(&self, span: Span) -> Span {
        let map = |offset: u32, end: bool| -> u32 {
            let offset = offset as usize;
            let pos = if end {
                offset.saturating_sub(1)
            } else {
                offset
            };
            if let Some((out, original, generated)) =
                self.ranges.iter().find(|(o, _, _)| o.contains(&pos))
            {
                if *generated {
                    if end {
                        original.end as u32
                    } else {
                        original.start as u32
                    }
                } else {
                    (original.start + offset.saturating_sub(out.start).min(original.len())) as u32
                }
            } else {
                offset as u32
            }
        };
        Span::new(map(span.start, false), map(span.end, true))
    }
}

struct Tok<'a> {
    text: &'a str,
    kind: TokenKind,
    range: Range<usize>,
}
fn lex(source: &str) -> Vec<Tok<'_>> {
    Tokenizer::source_tokens(source)
        .filter_map(|(t, r)| {
            let text = source.get(r.clone())?.trim();
            // The lexer may consume an explicit semicolon together with the
            // following line break (notably CRLF). Preserve the terminator,
            // but never turn an implicit newline into a C declaration `;`.
            let kind = if t.kind == TokenKind::Newline && text == ";" {
                TokenKind::Semicolon
            } else {
                t.kind
            };
            if r.is_empty()
                || matches!(
                    kind,
                    TokenKind::Whitespace
                        | TokenKind::Newline
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Eof
                )
            {
                return None;
            }
            Some(Tok {
                text,
                kind,
                range: r,
            })
        })
        .collect()
}
fn attr_name(raw: &str) -> Option<(&str, &str)> {
    let rest = raw.strip_prefix("#[")?.trim_start();
    let n = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    Some((&rest[..n], &rest[n..]))
}
fn identifier(s: &str) -> bool {
    let mut bs = s.bytes();
    bs.next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bs.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && s.len() <= 255
}
fn declaration_name(s: &str) -> bool {
    identifier(s)
        && !s.starts_with("__mika_link_")
        && !matches!(
            s,
            "main"
                | "func"
                | "fn"
                | "mut"
                | "return"
                | "import"
                | "from"
                | "class"
                | "struct"
                | "enum"
                | "impl"
                | "trait"
                | "extern"
                | "if"
                | "else"
                | "while"
                | "for"
                | "self"
                | "true"
                | "false"
                | "int"
                | "i32"
                | "i64"
                | "f32"
                | "f64"
        )
}

struct Attr<'a> {
    rest: &'a str,
    at: Range<usize>,
}
impl Attr<'_> {
    fn eat(&mut self, text: &str) -> bool {
        self.rest = self.rest.trim_start();
        if let Some(rest) = self.rest.strip_prefix(text) {
            self.rest = rest;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, text: &str) -> Result<()> {
        if self.eat(text) {
            Ok(())
        } else {
            Err(error(
                self.at.clone(),
                format!("expected {text:?} in link attribute"),
            ))
        }
    }
    fn word(&mut self) -> Result<&str> {
        self.rest = self.rest.trim_start();
        let end = self
            .rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(self.rest.len());
        if end == 0 {
            return Err(error(self.at.clone(), "expected link attribute key"));
        }
        let word = &self.rest[..end];
        self.rest = &self.rest[end..];
        Ok(word)
    }
    fn string(&mut self) -> Result<String> {
        self.expect("\"")?;
        let mut value = String::new();
        let mut chars = self.rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => { self.rest=&self.rest[i+1..]; return Ok(value); }
                '\\' => match chars.next().map(|(_,c)|c) {
                    Some(c @ ('\\'|'"')) => value.push(c),
                    _=>return Err(error(self.at.clone(),"link strings accept only escaped quote/backslash; use a literal filesystem path")),
                },
                '$'|'\0' => return Err(error(self.at.clone(),"link strings cannot contain interpolation or NUL")),
                c if c.is_control() => return Err(error(self.at.clone(),"link string cannot contain control characters")),
                c => value.push(c),
            }
        }
        Err(error(self.at.clone(), "unterminated link string"))
    }
    fn finish(&mut self) -> Result<()> {
        self.expect("]")?;
        if self.rest.trim().is_empty() {
            Ok(())
        } else {
            Err(error(
                self.at.clone(),
                "unexpected text after link attribute",
            ))
        }
    }
}

/// Where a link block's functions live.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Path(String),
    System(String),
    /// Resolved by the platform linker when the object file is linked.
    Static(String),
}
fn link_source(t: &Tok<'_>) -> Result<Source> {
    let (_, rest) =
        attr_name(t.text).ok_or_else(|| error(t.range.clone(), "malformed link attribute"))?;
    let mut attr = Attr {
        rest,
        at: t.range.clone(),
    };
    attr.expect("(")?;
    let (mut path, mut kind, mut name) = (None, None, None);
    loop {
        let key = attr.word()?.to_owned();
        attr.expect("=")?;
        let value = attr.string()?;
        match key.as_str() {
            "path" if path.is_none() => path = Some(value),
            "kind" if kind.is_none() => kind = Some(value),
            "name" if name.is_none() => name = Some(value),
            "path" | "kind" | "name" => {
                return Err(error(
                    t.range.clone(),
                    format!("duplicate link key {key:?}"),
                ))
            }
            _ => {
                return Err(error(
                    t.range.clone(),
                    format!(
                        "unknown link key {key:?}; use path or name, and optional kind=\"dylib\""
                    ),
                ))
            }
        }
        if attr.eat(")") {
            break;
        }
        attr.expect(",")?;
        if attr.eat(")") {
            break;
        }
    }
    attr.finish()?;
    let fixed = kind.as_deref() == Some("static");
    if kind
        .as_deref()
        .is_some_and(|kind| !matches!(kind, "dylib" | "raw-dylib" | "static"))
    {
        return Err(error(
            t.range.clone(),
            "link kind must be \"dylib\", or \"static\" for an object target such as ios-arm64",
        ));
    }
    if fixed && name.is_none() {
        return Err(error(
            t.range.clone(),
            "kind=\"static\" takes the name of the library given to the linker, not a path",
        ));
    }
    if let Some(name) = name {
        if path.is_some() {
            return Err(error(t.range.clone(), "link takes path or name, not both"));
        }
        if name.is_empty()
            || name.len() > 64
            || name.starts_with(['.', '-'])
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+'))
        {
            return Err(error(t.range.clone(), "invalid system library name"));
        }
        return Ok(if fixed {
            Source::Static(name)
        } else {
            Source::System(name)
        });
    }
    let path = path.ok_or_else(|| {
        error(
            t.range.clone(),
            "link requires the absolute path of a trusted library, or the name of a system one",
        )
    })?;
    let b = path.as_bytes();
    let drive =
        b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\');
    if path.len() > 4096 || !(path.starts_with('/') || drive) {
        return Err(error(
            t.range.clone(),
            "link requires an absolute POSIX or Windows drive path",
        ));
    }
    Ok(Source::Path(path))
}
fn link_name(t: &Tok<'_>) -> Result<String> {
    let Some(("link_name", rest)) = attr_name(t.text) else {
        return Err(error(
            t.range.clone(),
            "unknown attribute in C link declaration; only #[link_name=\"symbol\"] is supported",
        ));
    };
    let mut attr = Attr {
        rest,
        at: t.range.clone(),
    };
    attr.expect("=")?;
    let value = attr.string()?;
    attr.finish()?;
    if !identifier(&value) {
        return Err(error(
            t.range.clone(),
            "link_name must be an explicit ASCII C export name",
        ));
    }
    Ok(value)
}
struct Cursor<'a, 's> {
    tokens: &'a [Tok<'s>],
    pos: usize,
    anchor: Range<usize>,
}
impl<'a, 's> Cursor<'a, 's> {
    fn peek(&self) -> Option<&'a Tok<'s>> {
        self.tokens.get(self.pos)
    }
    fn take(&mut self) -> Result<&'a Tok<'s>> {
        let t = self
            .peek()
            .ok_or_else(|| error(self.anchor.clone(), "unterminated extern \"C\" link block"))?;
        self.pos += 1;
        Ok(t)
    }
    fn eat(&mut self, text: &str) -> bool {
        if self.peek().is_some_and(|t| t.text == text) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, text: &str) -> Result<()> {
        let t = self.take()?;
        if t.text == text {
            Ok(())
        } else {
            Err(error(
                t.range.clone(),
                format!("expected {text:?} in extern \"C\" link block"),
            ))
        }
    }
    fn name(&mut self) -> Result<String> {
        let t = self.take()?;
        if declaration_name(t.text) {
            Ok(t.text.to_owned())
        } else {
            Err(error(
                t.range.clone(),
                "invalid Mikasa name in foreign declaration",
            ))
        }
    }
    /// A C type. `long` and `char` stay names: their width and sign are the host's.
    fn lane(&mut self) -> Result<String> {
        let t = self.take()?;
        if t.text.starts_with('*') {
            // `*const T` and `*mut T`: the tokenizer may keep the star with the word.
            let word = t.text.trim_start_matches('*').trim();
            if word.is_empty() {
                let qualifier = self.take()?;
                if !matches!(qualifier.text, "const" | "mut") {
                    return Err(error(qualifier.range.clone(), "expected *const or *mut"));
                }
            } else if !matches!(word, "const" | "mut") {
                return Err(error(t.range.clone(), "expected *const or *mut"));
            }
            // What it points to does not change how it travels.
            if self.peek().is_some_and(|t| t.text.starts_with('*')) {
                self.lane()?;
            } else {
                let to = self.take()?;
                if !identifier(to.text) {
                    return Err(error(
                        to.range.clone(),
                        "expected the type a pointer points to",
                    ));
                }
            }
            return Ok("ptr".to_owned());
        }
        let lane = match t.text {
            // UTF-8 text ended by a zero byte; only static links carry it.
            "str" => "str",
            "i32" | "c_int" => "i32",
            "i64" | "c_longlong" => "i64",
            "f32" | "c_float" => "f32",
            "f64" | "c_double" => "f64",
            "void" | "c_void" => "void",
            "bool" => "bool",
            "i8" | "c_schar" => "i8",
            "u8" | "c_uchar" => "u8",
            "c_char" => "char",
            "i16" | "c_short" => "i16",
            "u16" | "c_ushort" => "u16",
            "u32" | "c_uint" => "u32",
            "u64" | "c_ulonglong" => "u64",
            "c_long" => "long",
            "c_ulong" => "ulong",
            "isize" => "isize",
            "usize" => "usize",
            _ => {
                return Err(error(
                    t.range.clone(),
                    "unknown C type; use a fixed-width integer, f32, f64, bool, void, a c_ name or a *const/*mut pointer (structs go by pointer)",
                ))
            }
        };
        Ok(lane.to_owned())
    }
}
fn native_type(lane: &str) -> &str {
    match lane {
        "f32" | "f64" | "bool" | "void" | "str" => lane,
        _ => "int",
    }
}
fn method_lane(lane: &str) -> &str {
    match lane {
        "i32" => "i32",
        "i64" => "i64",
        "f32" => "f32",
        _ => "f64",
    }
}
struct Decl {
    name: String,
    symbol: String,
    lane: String,
    args: Vec<String>,
    types: Vec<String>,
    at: Range<usize>,
}
fn declaration(c: &mut Cursor<'_, '_>) -> Result<Decl> {
    let start = c.peek().map_or(c.anchor.start, |t| t.range.start);
    let alias = if c.peek().is_some_and(|t| t.kind == TokenKind::Attribute) {
        Some(link_name(c.take()?)?)
    } else {
        None
    };
    let rust_style = c.eat("fn");
    let declared_return = if rust_style {
        None
    } else {
        c.expect("func")?;
        Some(c.lane()?)
    };
    let name = c.name()?;
    c.expect("(")?;
    let mut args = Vec::new();
    let mut arg_types = Vec::new();
    if !c.eat(")") {
        loop {
            let arg = c.name()?;
            if args.contains(&arg) {
                return Err(error(
                    start..c.peek().map_or(start, |t| t.range.end),
                    "duplicate foreign parameter name",
                ));
            }
            c.expect(":")?;
            arg_types.push(c.lane()?);
            args.push(arg);
            if args.len() > 16 {
                return Err(error(
                    start..c.peek().map_or(start, |t| t.range.end),
                    "a C function takes at most 16 arguments",
                ));
            }
            if c.eat(")") {
                break;
            }
            c.expect(",")?;
            if c.eat(")") {
                break;
            }
        }
    }
    let lane = if let Some(ty) = declared_return {
        ty
    } else if c.peek().is_some_and(|t| t.text == ";") {
        "void".to_owned()
    } else {
        if !c.eat("->") {
            c.expect("-")?;
            c.expect(">")?;
        }
        c.lane()?
    };
    if arg_types.iter().any(|arg| arg == "void") {
        return Err(error(
            start..c.peek().map_or(start, |t| t.range.end),
            "void is only a result type; use *mut c_void for an address",
        ));
    }
    c.expect(";")?;
    let end = c.tokens[c.pos - 1].range.end;
    Ok(Decl {
        symbol: alias.unwrap_or_else(|| name.clone()),
        name,
        lane,
        args,
        types: arg_types,
        at: start..end,
    })
}

fn c_import_exists(tokens: &[Tok<'_>], wanted: &str) -> bool {
    // Named imports use the same textual @c or canonical module spelling.
    for t in tokens
        .windows(2)
        .enumerate()
        .filter_map(|(i, w)| (w[0].text == "import" && w[1].text == "{").then_some(i))
    {
        let Some(end) = tokens[t + 2..]
            .iter()
            .position(|t| t.text == "}")
            .map(|n| t + 2 + n)
        else {
            continue;
        };
        if !tokens[t + 2..end].iter().any(|t| t.text == wanted) {
            continue;
        }
        if tokens.get(end + 1).is_none_or(|t| t.text != "from") {
            continue;
        }
        if tokens
            .get(end + 2)
            .is_some_and(|t| matches!(t.text, "@c" | "native_c"))
            || (tokens.get(end + 2).is_some_and(|t| t.text == "@")
                && tokens.get(end + 3).is_some_and(|t| t.text == "c"))
        {
            return true;
        }
    }
    false
}

impl Decl {
    /// The first four types with up to three equal arguments keep their direct route.
    fn direct(&self) -> bool {
        matches!(self.lane.as_str(), "i32" | "i64" | "f32" | "f64")
            && self.args.len() <= 3
            && self.types.iter().all(|t| *t == self.lane)
    }
    fn signature(&self) -> String {
        format!("{}({})", self.lane, self.types.join(","))
    }
    /// The Mikasa function that makes the call.
    fn wrapper(&self, source: &Source) -> String {
        let ty = native_type(&self.lane);
        let params = self
            .args
            .iter()
            .zip(&self.types)
            .map(|(a, t)| format!("{a}: {}", native_type(t)))
            .collect::<Vec<_>>()
            .join(", ");
        let open = match source {
            Source::Path(path) => format!("open_linked({path:?})"),
            Source::System(name) => format!("open_system({name:?})"),
            Source::Static(_) => {
                let nothing = match self.lane.as_str() {
                    "void" => "",
                    "bool" => "    return false\n",
                    "f32" | "f64" => "    return 0.0\n",
                    "str" => "    return \"\"\n",
                    _ => "    return 0\n",
                };
                return format!(
                    "func {ty} {}({params}) {{\n    {STATIC_LINK}(\"{}|{}\")\n{nothing}}}\n",
                    self.name,
                    self.symbol,
                    self.signature()
                );
            }
        };
        let mut out = format!(
            "func {ty} {}({params}) {{\n    __mika_link_lib = CLibrary::{open}\n",
            self.name
        );
        if self.direct() {
            out.push_str(&format!(
                "    __mika_link_fn = __mika_link_lib.bind_linked_{}({:?},{})\n    return __mika_link_fn.call{}({})\n}}\n",
                method_lane(&self.lane), self.symbol, self.args.len(), self.args.len(), self.args.join(", ")
            ));
            return out;
        }
        out.push_str(&format!(
            "    __mika_link_fn = __mika_link_lib.bind_linked({:?},{:?})\n",
            self.symbol,
            self.signature()
        ));
        let mut words = Vec::new();
        for (i, (arg, lane)) in self.args.iter().zip(&self.types).enumerate() {
            words.push(match lane.as_str() {
                "f32" | "f64" => format!("CBits::of_{lane}({arg})"),
                "bool" => {
                    out.push_str(&format!(
                        "    mut __mika_link_bit{i} = 0\n    if {arg} {{ __mika_link_bit{i} = 1 }}\n"
                    ));
                    format!("__mika_link_bit{i}")
                }
                _ => arg.clone(),
            });
        }
        let last = if words.is_empty() {
            0
        } else {
            (words.len() - 1) % 3 + 1
        };
        let (first, rest) = words.split_at(words.len() - last);
        for three in first.chunks(3) {
            out.push_str(&format!("    __mika_link_fn.push({})\n", three.join(",")));
        }
        let call = format!("__mika_link_fn.call{last}({})", rest.join(","));
        out.push_str(&match self.lane.as_str() {
            "void" => format!("    _done = {call}\n}}\n"),
            "bool" => format!("    return {call} == 1\n}}\n"),
            "f32" | "f64" => format!("    return CBits::to_{}({call})\n}}\n", self.lane),
            _ => format!("    return {call}\n}}\n"),
        });
        out
    }
}

pub fn lower_source(source: &str) -> Result<Lowered<'_>> {
    if !source.contains("link") && !source.contains("extern") {
        return Ok(Lowered {
            source: Cow::Borrowed(source),
            ranges: Vec::new(),
        });
    }
    let tokens = lex(source);
    let mut out = String::new();
    let mut ranges = Vec::new();
    let mut copied = 0;
    let mut i = 0;
    let mut depth = 0usize;
    let mut linked_names = BTreeSet::new();
    let mut signatures: BTreeMap<(Source, String), String> = BTreeMap::new();
    let mut ordinary = BTreeMap::<String, Range<usize>>::new();
    let mut have_import = c_import_exists(&tokens, "CLibrary");
    let mut have_bits = c_import_exists(&tokens, "CBits");
    while i < tokens.len() {
        let t = &tokens[i];
        if t.kind == TokenKind::Attribute
            && attr_name(t.text).is_some_and(|(name, _)| name == "link_name")
        {
            return Err(error(
                t.range.clone(),
                "#[link_name] is only allowed on a declaration inside a C link block",
            ));
        }
        if t.kind == TokenKind::Attribute
            && attr_name(t.text).is_some_and(|(name, _)| name == "link")
        {
            if depth != 0 {
                return Err(error(
                    t.range.clone(),
                    "#[link] is only allowed on a top-level extern \"C\" block",
                ));
            }
            if i > 0
                && tokens[i - 1].kind == TokenKind::Attribute
                && attr_name(tokens[i - 1].text).is_none_or(|(name, _)| name != "config")
            {
                return Err(error(
                    tokens[i - 1].range.clone(),
                    "only #[config] can precede a #[link] block",
                ));
            }
            let source_library = link_source(t)?;
            let mut c = Cursor {
                tokens: &tokens,
                pos: i + 1,
                anchor: t.range.clone(),
            };
            c.eat("unsafe");
            c.expect("extern")?;
            // On the supported 64-bit hosts "system" is the C ABI.
            if !c.eat("\"system\"") {
                c.expect("\"C\"")?;
            }
            c.expect("{")?;
            let mut declarations = Vec::new();
            while !c.eat("}") {
                let d = declaration(&mut c)?;
                if !linked_names.insert(d.name.clone()) {
                    return Err(error(d.at.clone(), "duplicate linked function name"));
                }
                if !matches!(source_library, Source::Static(_))
                    && d.types.iter().chain([&d.lane]).any(|t| t == "str")
                {
                    return Err(error(
                        d.at.clone(),
                        "str crosses only a kind=\"static\" link; pass *const c_char instead",
                    ));
                }
                let key = (source_library.clone(), d.symbol.clone());
                let signature = d.signature();
                if signatures
                    .insert(key, signature.clone())
                    .is_some_and(|s| s != signature)
                {
                    return Err(error(
                        d.at.clone(),
                        "conflicting declarations for the same linked C symbol",
                    ));
                }
                declarations.push(d);
            }
            if declarations.is_empty() {
                return Err(error(
                    t.range.clone(),
                    "link block requires at least one C function declaration",
                ));
            }
            let end = tokens[c.pos - 1].range.end;
            if copied < t.range.start {
                let start = out.len();
                out.push_str(&source[copied..t.range.start]);
                ranges.push((start..out.len(), copied..t.range.start, false));
            }
            let fixed = matches!(source_library, Source::Static(_));
            if !have_import && !fixed {
                let start = out.len();
                out.push_str("import { CLibrary } from @c\n");
                ranges.push((start..out.len(), t.range.clone(), true));
                have_import = true;
            }
            let floats = |d: &Decl| {
                !d.direct()
                    && d.types
                        .iter()
                        .chain([&d.lane])
                        .any(|t| t == "f32" || t == "f64")
            };
            if !have_bits && !fixed && declarations.iter().any(floats) {
                let start = out.len();
                out.push_str("import { CBits } from @c\n");
                ranges.push((start..out.len(), t.range.clone(), true));
                have_bits = true;
            }
            for d in declarations {
                let start = out.len();
                out.push_str(&d.wrapper(&source_library));
                ranges.push((start..out.len(), d.at, true));
            }
            copied = end;
            i = c.pos;
            continue;
        }
        if t.text == "extern" && tokens.get(i + 2).is_some_and(|n| n.text == "{") {
            return Err(error(
                t.range.clone(),
                "extern blocks require #[link(path=\"absolute library path\")] and the C ABI",
            ));
        }
        if t.text == "{" {
            depth += 1;
        }
        if t.text == "}" {
            depth = depth.saturating_sub(1);
        }
        if depth == 0 && matches!(t.text, "func" | "fn") {
            // Ordinary function name immediately before its opening paren.
            for j in i + 1..(i + 8).min(tokens.len()) {
                if tokens[j].text == "(" && j > i + 1 {
                    ordinary.insert(tokens[j - 1].text.to_owned(), tokens[j - 1].range.clone());
                    break;
                }
                if matches!(tokens[j].text, "{" | ";" | "}") {
                    break;
                }
            }
        }
        i += 1;
    }
    for name in linked_names {
        if let Some(at) = ordinary.get(&name) {
            return Err(error(
                at.clone(),
                format!("linked function {name:?} conflicts with a local declaration"),
            ));
        }
    }
    if copied == 0 {
        return Ok(Lowered {
            source: Cow::Borrowed(source),
            ranges: Vec::new(),
        });
    }
    if copied < source.len() {
        let start = out.len();
        out.push_str(&source[copied..]);
        ranges.push((start..out.len(), copied..source.len(), false));
    }
    Ok(Lowered {
        source: Cow::Owned(out),
        ranges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_block_lowers_to_checked_cached_calls() {
        let src = r#"import { CLibrary } from @c
#[link(path="/tmp/example.so",kind="dylib")]
extern "C" {
    #[link_name="actual"]
    func i32 add(x:i32,y:i32);
    fn square(x:f64) -> f64;
}
func main(){println(add(20,22))}"#;
        let lowered = lower_source(src).unwrap();
        assert_eq!(lowered.source.matches("import { CLibrary }").count(), 1);
        assert!(lowered.source.contains("func int add(x: int, y: int)"));
        assert!(lowered.source.contains("bind_linked_i32(\"actual\",2)"));
        assert!(lowered.source.contains("bind_linked_f64(\"square\",1)"));
        assert!(lowered
            .source
            .contains("CLibrary::open_linked(\"/tmp/example.so\")"));
        let at = lowered.source.find("bind_linked_i32").unwrap() as u32;
        let mapped = lowered.original_span(Span::new(at, at + 3));
        assert!(src[mapped.start as usize..mapped.end as usize].contains("func i32 add"));
    }

    #[test]
    fn c_aliases_lower_only_exact_supported_lanes() {
        let src = r#"#[link(path="/tmp/example.so")]
extern "C" {
    func c_int add(x:c_int,y:i32);
    func c_longlong large(x:c_longlong);
    func c_float single(x:f32);
    func c_double square(x:c_double);
}"#;
        let lowered = lower_source(src).unwrap().source;
        for name in ["i32", "i64", "f32", "f64"] {
            assert!(lowered.contains(&format!("bind_linked_{name}")));
        }
        for ty in ["c_wchar", "String", "*c_void", "*mut", "&i32"] {
            let src = format!(r#"#[link(path="/tmp/example.so")] extern "C" {{ func {ty} f(); }}"#);
            assert!(lower_source(&src).is_err(), "{ty}");
        }
    }

    #[test]
    fn mixed_signatures_pointers_and_system_names_use_the_general_route() {
        let src = r#"#[link(name="user32",kind="raw-dylib")]
extern "system" {
    func i32 GetWindowTextW(window: *mut c_void, text: *mut u16, size: c_int);
    fn post(window: isize, message: u32, a: usize, b: isize) -> bool;
    fn scale(x: f32, y: f64, on: bool, names: *const *const c_char) -> f64;
    fn touch(at: *mut c_void);
}"#;
        let out = lower_source(src).unwrap().source.into_owned();
        for part in [
            "import { CBits } from @c",
            "CLibrary::open_system(\"user32\")",
            "func int GetWindowTextW(window: int, text: int, size: int)",
            "bind_linked(\"GetWindowTextW\",\"i32(ptr,ptr,i32)\")",
            "func bool post(window: int, message: int, a: int, b: int)",
            "\"bool(isize,u32,usize,isize)\"",
            "__mika_link_fn.push(window,message,a)",
            "__mika_link_fn.call1(b) == 1",
            "\"f64(f32,f64,bool,ptr)\"",
            "CBits::to_f64(",
            "func void touch(at: int)",
        ] {
            assert!(out.contains(part), "{part}: {out}");
        }
    }

    #[test]
    fn explicit_link_terminators_are_preserved_with_crlf() {
        let source = "#[link(path=\"C:/fixture.dll\")]\r\nextern \"C\" {\r\n    func i32 add(x:i32,y:i32);\r\n    #[link_name=\"actual\"]\r\n    fn square(x:f64) -> f64;\r\n}\r\nfunc main(){println(add(20,22))}\r\n";
        for sample in [source.to_owned(), source.replace("\r\n", "\n")] {
            let lowered = lower_source(&sample).unwrap();
            assert!(lowered.source.contains("func int add(x: int, y: int)"));
            assert!(lowered.source.contains("bind_linked_f64(\"actual\",1)"));
            assert!(lower_source(&sample.replace(';', "")).is_err());
        }
    }

    #[test]
    fn static_links_name_the_symbol_without_a_dynamic_library() {
        let src = r#"#[link(name="host",kind="static")]
extern "C" {
    func str shown(at: i32, text: str);
    func void done();
}
func main() { }"#;
        let lowered = lower_source(src).unwrap();
        assert!(!lowered.source.contains("CLibrary"));
        assert!(lowered
            .source
            .contains("func str shown(at: int, text: str) {"));
        assert!(lowered
            .source
            .contains(r#"__mika_static_link("shown|str(i32,str)")"#));
        assert!(lowered
            .source
            .contains(r#"__mika_static_link("done|void()")"#));
    }

    #[test]
    fn invalid_link_blocks_are_not_silently_ignored() {
        for bad in [
            r#"#[link(path="/tmp/m.a",kind="static")] extern "C" {func f64 sin(x:f64);}"#,
            r#"#[link(name="m")] extern "C" {func i64 f(x:str);}"#,
            r#"#[link(name="../evil")] extern "C" {func f64 sin(x:f64);}"#,
            r#"#[link(name="m",path="/tmp/lib.so")] extern "C" {func f64 sin(x:f64);}"#,
            r#"#[link(path="relative.so")] extern "C" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so",kind="static")] extern "C" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so",bogus="x")] extern "C" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so")] extern "stdcall" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f(x:void);}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f(a:i32,b:i32,c:i32,d:i32,e:i32,f:i32,g:i32,h:i32,i:i32,j:i32,k:i32,l:i32,m:i32,n:i32,o:i32,p:i32,q:i32);}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {#[unknown] func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so")] func int f(){return 0}"#,
            r#"#[link_name="actual"] func int f(){return 0}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f();fn y()}"#,
            r#"extern "C" {func i32 f();}"#,
            r#"func main(){#[link(path="/tmp/lib.so")] extern "C" {func i32 f();}}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f();func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {#[link_name="f"] func i32 a();#[link_name="f"] func i64 b();}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f();} func int f(){return 1}"#,
        ] {
            assert!(lower_source(bad).is_err(), "{bad}");
        }
        for sample in [
            r#"// #[link(path="/tmp/x")] extern "C" {}"#,
            r#"func main(){println("extern C #[link]")}"#,
        ] {
            assert_eq!(lower_source(sample).unwrap().source, sample);
        }
    }

    #[test]
    fn links_are_selected_before_target_specific_lowering_and_indexed_for_editor() {
        let source = r#"
#[config(target_os="windows")]
#[link(path="C:/fixture.dll")]
unsafe extern "C" { fn f(a:i32) -> i32; }
#[config(target_os="linux")]
#[link(path="/tmp/fixture.so")]
extern "C" { func i32 f(a:i32); }
func main(){println(f(42))}
"#;
        for (os, family, expected) in [
            ("windows", "windows", "C:/fixture.dll"),
            ("linux", "unix", "/tmp/fixture.so"),
        ] {
            let selected = crate::config::filter_source(
                source,
                crate::config::ConfigTarget::new(os, "x86_64", family, "native"),
            )
            .unwrap();
            let lowered = lower_source(&selected).unwrap();
            assert!(lowered.source.contains(expected));
            assert_eq!(lowered.source.matches("func int f(").count(), 1);
            let ast = crate::ast::parse(&selected);
            assert!(ast.errors.is_empty(), "{:?}", ast.errors);
            assert!(ast.nodes.iter().any(|node|matches!(node,crate::ast::AstNode::Function{name,body:None,return_type:Some(ty),..} if name=="f" && ty=="int")));
            assert!(crate::program::parse_native_program(&selected)
                .errors
                .is_empty());
            assert!(crate::program::parse_diagnostics(&selected)
                .errors
                .is_empty());
            assert!(crate::capabilities::parse_for_check(&selected)
                .errors
                .is_empty());
        }
    }
}
