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

fn link_path(t: &Tok<'_>) -> Result<String> {
    let (_, rest) =
        attr_name(t.text).ok_or_else(|| error(t.range.clone(), "malformed link attribute"))?;
    let mut attr = Attr {
        rest,
        at: t.range.clone(),
    };
    attr.expect("(")?;
    let (mut path, mut kind) = (None, None);
    loop {
        let key = attr.word()?.to_owned();
        attr.expect("=")?;
        let value = attr.string()?;
        match key.as_str() {
            "path" if path.is_none() => path = Some(value),
            "kind" if kind.is_none() => kind = Some(value),
            "path" | "kind" => {
                return Err(error(
                    t.range.clone(),
                    format!("duplicate link key {key:?}"),
                ))
            }
            "name" => {
                return Err(error(
                    t.range.clone(),
                    "portable dynamic link requires path, not a linker search name",
                ))
            }
            _ => {
                return Err(error(
                    t.range.clone(),
                    format!("unknown link key {key:?}; use path and optional kind=\"dylib\""),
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
    if kind.as_deref().is_some_and(|kind| kind != "dylib") {
        return Err(error(
            t.range.clone(),
            "only kind=\"dylib\" is supported; direct native AOT has no static linker",
        ));
    }
    let path = path.ok_or_else(|| {
        error(
            t.range.clone(),
            "link requires an explicit absolute trusted library path",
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
    Ok(path)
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
    fn lane(&mut self) -> Result<String> {
        let t = self.take()?;
        // These four C names have fixed ABI widths on the supported registry
        // hosts. In particular, c_long and c_char intentionally aren't guessed.
        match t.text {
            "i32" | "c_int" => Ok("i32".to_owned()),
            "i64" | "c_longlong" => Ok("i64".to_owned()),
            "f32" | "c_float" => Ok("f32".to_owned()),
            "f64" | "c_double" => Ok("f64".to_owned()),
            _ => Err(error(
                t.range.clone(),
                "foreign declarations require explicit homogeneous i32, i64, f32 or f64 C types (c_int, c_longlong, c_float, c_double); pointers, void and other ABI types require the Rust-backed route",
            )),
        }
    }
}
fn native_type(lane: &str) -> &str {
    if matches!(lane, "i32" | "i64") {
        "int"
    } else {
        lane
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
            if args.len() > 3 {
                return Err(error(
                    start..c.peek().map_or(start, |t| t.range.end),
                    "C link arity must be 0 through 3",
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
    } else {
        if !c.eat("->") {
            c.expect("-")?;
            c.expect(">")?;
        }
        c.lane()?
    };
    if arg_types.iter().any(|arg| arg != &lane) {
        return Err(error(
            start..c.peek().map_or(start, |t| t.range.end),
            "mixed C signatures are not supported; use a trusted homogeneous scalar wrapper",
        ));
    }
    c.expect(";")?;
    let end = c.tokens[c.pos - 1].range.end;
    Ok(Decl {
        symbol: alias.unwrap_or_else(|| name.clone()),
        name,
        lane,
        args,
        at: start..end,
    })
}

fn c_import_exists(tokens: &[Tok<'_>]) -> bool {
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
        if !tokens[t + 2..end].iter().any(|t| t.text == "CLibrary") {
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
    let mut signatures: BTreeMap<(String, String), (String, usize)> = BTreeMap::new();
    let mut ordinary = BTreeMap::<String, Range<usize>>::new();
    let mut have_import = c_import_exists(&tokens);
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
            let path = link_path(t)?;
            let mut c = Cursor {
                tokens: &tokens,
                pos: i + 1,
                anchor: t.range.clone(),
            };
            c.eat("unsafe");
            c.expect("extern")?;
            c.expect("\"C\"")?;
            c.expect("{")?;
            let mut declarations = Vec::new();
            while !c.eat("}") {
                let d = declaration(&mut c)?;
                if !linked_names.insert(d.name.clone()) {
                    return Err(error(d.at.clone(), "duplicate linked function name"));
                }
                let key = (path.clone(), d.symbol.clone());
                let signature = (d.lane.clone(), d.args.len());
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
            if !have_import {
                let start = out.len();
                out.push_str("import { CLibrary } from @c\n");
                ranges.push((start..out.len(), t.range.clone(), true));
                have_import = true;
            }
            for d in declarations {
                let start = out.len();
                let ty = native_type(&d.lane);
                let params = d
                    .args
                    .iter()
                    .map(|a| format!("{a}: {ty}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let args = d.args.join(", ");
                out.push_str(&format!("func {ty} {}({params}) {{\n    __mika_link_lib = CLibrary::open_linked({path:?})\n    __mika_link_fn = __mika_link_lib.bind_linked_{}({:?},{})\n    return __mika_link_fn.call{}({args})\n}}\n",d.name,method_lane(&d.lane),d.symbol,d.args.len(),d.args.len()));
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
        for ty in ["c_void", "c_char", "c_long", "c_uint", "*mut c_void"] {
            let src = format!(r#"#[link(path="/tmp/example.so")] extern "C" {{ func {ty} f(); }}"#);
            assert!(lower_source(&src).is_err());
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
    fn invalid_link_blocks_are_not_silently_ignored() {
        for bad in [
            r#"#[link(name="m",kind="static")] extern "C" {func f64 sin(x:f64);}"#,
            r#"#[link(path="relative.so")] extern "C" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so",kind="static")] extern "C" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so",bogus="x")] extern "C" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so")] extern "system" {func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f(x:i64);}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f(x:i32,y:i32,z:i32,w:i32);}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {#[unknown] func i32 f();}"#,
            r#"#[link(path="/tmp/lib.so")] func int f(){return 0}"#,
            r#"#[link_name="actual"] func int f(){return 0}"#,
            r#"#[link(path="/tmp/lib.so")] extern "C" {func i32 f();fn y();}"#,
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
