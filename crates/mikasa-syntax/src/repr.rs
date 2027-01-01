//! Checked Rust representation attributes and a deliberately narrow portable
//! C-byte boundary. Astra's internal value slots are NOT a C ABI.
use crate::{
    ast::Span,
    expr::Type,
    program::{Item, Program, ProgramError},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer, tokens::Token},
};
use std::{collections::BTreeSet, fmt::Write, ops::Range};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Hint {
    C,
    Rust,
    Transparent,
    Align(u32),
    Packed(u32),
    Integer(String),
}

const INTEGER: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize",
];
const RESERVED_METHODS: &[&str] = &["repr_size", "repr_align", "repr_offset", "repr_bytes"];

pub fn is_repr(attribute: &str) -> bool {
    attribute
        .strip_prefix("#[")
        .and_then(|s| s.strip_suffix(']'))
        .is_some_and(|s| {
            let s = s.trim();
            s.strip_prefix("repr").is_some_and(|tail| {
                !tail
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_alphanumeric() || ch == '_' || ch == ':')
            })
        })
}

fn attribute(value: &str) -> Result<Vec<Hint>, String> {
    let rest = value
        .strip_prefix("#[")
        .and_then(|s| s.strip_suffix(']'))
        .ok_or("invalid repr attribute")?
        .trim()
        .strip_prefix("repr")
        .ok_or("invalid repr attribute")?
        .trim();
    let args = rest
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .ok_or("expected #[repr(C, ...)]")?;
    let mut out = Vec::new();
    let mut parts = args.split(',').peekable();
    while let Some(part) = parts.next() {
        let part = part.trim();
        if part.is_empty() && parts.peek().is_none() {
            break;
        }
        let hint=match part{
            "C"=>Hint::C,
            "Rust"=>Hint::Rust,
            "transparent"=>Hint::Transparent,
            "packed"=>Hint::Packed(1),
            p if INTEGER.contains(&p)=>Hint::Integer(p.to_owned()),
            p if p.starts_with("align")||p.starts_with("packed")=>{
                let (name,tail)=if let Some(t)=p.strip_prefix("align"){("align",t)}else{("packed",p.strip_prefix("packed").unwrap())};
                let value=tail.trim().strip_prefix('(').and_then(|s|s.strip_suffix(')')).and_then(|s|s.trim().parse::<u32>().ok()).filter(|v|v.is_power_of_two() && *v<=1<<29).ok_or("repr alignment must be a positive power of two at most 2^29")?;
                if name=="align"{Hint::Align(value)}else{Hint::Packed(value)}
            },
            _=>return Err(format!("unknown repr hint {part:?}; expected C, Rust, transparent, packed, align(N), or an integer width")),
        };
        out.push(hint);
    }
    if out.is_empty() {
        return Err("repr requires at least one representation hint".into());
    }
    Ok(out)
}

#[derive(Debug)]
struct Request {
    owner: String,
    kind: String,
    span: Span,
    ranges: Vec<Range<usize>>,
    hints: Vec<Hint>,
    // AST Type::Int collapses all Rust integer widths. Preserve the exact
    // source spelling so u8/i32/etc never masquerade as an eight-byte scalar.
    scalar_fields: Option<Vec<String>>,
}
impl Request {
    fn fail(&self, message: impl Into<String>) -> ProgramError {
        ProgramError {
            span: self.span,
            message: message.into(),
        }
    }
    fn has(&self, hint: &Hint) -> bool {
        self.hints.contains(hint)
    }
}
fn validate(req: &Request) -> Result<(), ProgramError> {
    let mut seen = BTreeSet::new();
    for hint in &req.hints {
        let key = match hint {
            Hint::C => "C",
            Hint::Rust => "Rust",
            Hint::Transparent => "transparent",
            Hint::Align(_) => "align",
            Hint::Packed(_) => "packed",
            Hint::Integer(_) => "integer",
        };
        if !seen.insert(key) {
            return Err(req.fail(format!("duplicate repr hint {key}")));
        }
    }
    if (req.has(&Hint::Rust) || req.has(&Hint::Transparent)) && req.hints.len() != 1 {
        return Err(
            req.fail("repr(Rust) and repr(transparent) cannot be combined with other hints")
        );
    }
    if seen.contains("packed") && seen.contains("align") {
        return Err(req.fail("repr(packed) and repr(align) cannot be combined"));
    }
    if req.kind != "enum" && seen.contains("integer") {
        return Err(req.fail("integer repr is only valid on enum declarations"));
    }
    if req.kind == "enum" && seen.contains("packed") {
        return Err(req.fail("packed repr requires a struct or class"));
    }
    Ok(())
}

fn scalar_field_names(
    source: &str,
    tokens: &[(Token, Range<usize>)],
    start: usize,
) -> Option<Vec<String>> {
    if tokens.get(start)?.0.value != "{" {
        return None;
    }
    let mut at = start + 1;
    let mut names = Vec::new();
    loop {
        let token = &tokens.get(at)?.0;
        if token.value == "}" {
            return Some(names);
        }
        if matches!(token.value.as_str(), "," | ";") {
            at += 1;
            continue;
        }
        let name = source.get(tokens.get(at)?.1.clone())?.trim();
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.is_empty() {
            return None;
        }
        if tokens.get(at + 1)?.0.value != ":" {
            return None;
        }
        let spelling = source.get(tokens.get(at + 2)?.1.clone())?.trim();
        if !matches!(spelling, "int" | "i64" | "bool" | "f64") {
            return None;
        }
        names.push(name.to_owned());
        at += 3;
    }
}

fn requests(source: &str) -> Result<Vec<Request>, ProgramError> {
    if !source.contains("repr") || !source.contains('#') {
        return Ok(vec![]);
    }
    let tokens: Vec<_> = Tokenizer::source_tokens(source)
        .filter(|(t, _)| {
            !matches!(
                t.kind,
                TokenKind::Whitespace
                    | TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
                    | TokenKind::Eof
            )
        })
        .collect();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut at = 0usize;
    while at < tokens.len() {
        let (token, _) = &tokens[at];
        if token.kind != TokenKind::Attribute {
            match token.kind {
                TokenKind::BraceStart => depth += 1,
                TokenKind::BraceEnd => depth = depth.saturating_sub(1),
                _ => {}
            }
            at += 1;
            continue;
        }
        let mut hints = Vec::new();
        let mut ranges = Vec::new();
        let mut next = at;
        while let Some((tok, r)) = tokens.get(next) {
            if tok.kind != TokenKind::Attribute {
                break;
            }
            if is_repr(&tok.value) {
                let span = Span::new(r.start as u32, r.end as u32);
                hints.extend(
                    attribute(&tok.value).map_err(|message| ProgramError { span, message })?,
                );
                ranges.push(r.clone());
            }
            next += 1;
        }
        if ranges.is_empty() {
            at = next;
            continue;
        }
        let span = Span::new(ranges[0].start as u32, ranges.last().unwrap().end as u32);
        let fail = |message: &str| ProgramError {
            span,
            message: message.into(),
        };
        if depth != 0 {
            return Err(fail(
                "repr is only supported on top-level type declarations",
            ));
        }
        while tokens
            .get(next)
            .is_some_and(|(t, _)| matches!(t.value.as_str(), "pub" | "public" | "codable"))
        {
            next += 1;
        }
        let kind = tokens
            .get(next)
            .map(|(t, _)| t.value.as_str())
            .unwrap_or("");
        if !matches!(kind, "struct" | "class" | "enum") {
            return Err(fail("repr is only valid on a struct, class or enum"));
        }
        let Some((name, _)) = tokens.get(next + 1) else {
            return Err(fail("repr requires a named type"));
        };
        let request = Request {
            owner: name.value.clone(),
            kind: kind.into(),
            span,
            ranges,
            hints,
            scalar_fields: (kind == "struct")
                .then(|| scalar_field_names(source, &tokens, next + 2))
                .flatten(),
        };
        validate(&request)?;
        out.push(request);
        at = next;
    }
    Ok(out)
}

pub fn has_explicit(source: &str) -> bool {
    source.contains("repr")
        && source.contains('#')
        && Tokenizer::source_tokens(source)
            .any(|(t, _)| t.kind == TokenKind::Attribute && is_repr(&t.value))
}

pub(crate) fn diagnostic(source: &str) -> Option<ProgramError> {
    requests(source).err()
}

/// The supported boundary is the fixed little-endian x86-64 C ABI for
/// ordinary value records consisting of the listed scalar fields.
struct Layout {
    owner: String,
    align: usize,
    size: usize,
    fields: Vec<LayoutField>,
}
struct LayoutField {
    name: String,
    offset: usize,
    width: usize,
    ty: Type,
}
fn pad(n: usize, a: usize) -> usize {
    n.div_ceil(a) * a
}
fn scalar(ty: &Type) -> Option<(usize, usize)> {
    match ty {
        Type::Bool => Some((1, 1)),
        Type::Int | Type::Float => Some((8, 8)),
        _ => None,
    }
}
fn layout(req: &Request, program: &Program) -> Result<Layout, ProgramError> {
    let unsupported = || {
        req.fail("Astra repr supports only non-generic named scalar structs with repr(C), repr(C, packed(N)), repr(C, align(N)), or repr(transparent); use --backend rust for other layouts")
    };
    if req.kind != "struct"
        || !(req.has(&Hint::C) || req.has(&Hint::Transparent))
        || req
            .hints
            .iter()
            .any(|h| matches!(h, Hint::Integer(_) | Hint::Rust))
    {
        return Err(unsupported());
    }
    let mut found = program.items.iter().filter_map(|item| match item {
        Item::Struct {
            name,
            fields,
            generics: None,
            ..
        } if name == &req.owner => Some(fields),
        _ => None,
    });
    let declared = found.next().ok_or_else(unsupported)?;
    if found.next().is_some()
        || declared.is_empty()
        || req.scalar_fields.as_ref().is_none_or(|fields| {
            fields.len() != declared.len() || fields.iter().zip(declared).any(|(a, b)| a != &b.name)
        })
    {
        return Err(unsupported());
    }
    if req.has(&Hint::Transparent) && declared.len() != 1 {
        return Err(req.fail("portable repr(transparent) requires exactly one scalar field"));
    }
    let packed = req.hints.iter().find_map(|h| {
        if let Hint::Packed(v) = h {
            Some(*v as usize)
        } else {
            None
        }
    });
    let minimum = req
        .hints
        .iter()
        .find_map(|h| {
            if let Hint::Align(v) = h {
                Some(*v as usize)
            } else {
                None
            }
        })
        .unwrap_or(1);
    if minimum > 256 || packed.is_some_and(|v| v > 256) {
        return Err(req.fail("portable repr alignment is limited to 256 bytes"));
    }
    let mut fields = vec![];
    let mut size = 0;
    let mut align = 1;
    let mut names = BTreeSet::new();
    for f in declared {
        let ty = f.ty.as_ref().ok_or_else(unsupported)?;
        let (width, a) = scalar(ty).ok_or_else(unsupported)?;
        if !names.insert(&f.name)
            || !f
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(unsupported());
        }
        let a = packed.map_or(a, |p| p.min(a));
        size = pad(size, a);
        fields.push(LayoutField {
            name: f.name.clone(),
            offset: size,
            width,
            ty: ty.clone(),
        });
        size += width;
        align = align.max(a);
    }
    align = align.max(minimum);
    size = pad(size, align);
    if size > 4096 {
        return Err(req.fail("portable repr byte layout exceeds 4096 bytes"));
    }
    for item in &program.items {
        if let Item::Impl {
            target,
            trait_name: None,
            items,
            ..
        } = item
        {
            if target==&req.owner && items.iter().any(|i|matches!(i,Item::Function{name,..}|Item::GenericFunction{name,..} if RESERVED_METHODS.contains(&name.as_str()))){
                return Err(req.fail("repr_size, repr_align, repr_offset and repr_bytes are reserved generated methods on portable repr structs"));
            }
        }
    }
    Ok(Layout {
        owner: req.owner.clone(),
        align,
        size,
        fields,
    })
}

impl Layout {
    fn methods(&self) -> String {
        let mut out=format!("\nimpl {} {{\n    func int repr_size() {{ return {} }}\n    func int repr_align() {{ return {} }}\n    func int repr_offset(field: &str) {{\n",self.owner,self.size,self.align);
        for f in &self.fields {
            writeln!(
                &mut out,
                "        if field == {:?} {{ return {} }}",
                f.name, f.offset
            )
            .unwrap();
        }
        out.push_str("        return -1\n    }\n    func Vec<int> repr_bytes(self) {\n        mut bytes: Vec<int> = []\n");
        let mut previous = 0;
        for (i, f) in self.fields.iter().enumerate() {
            let padding = f.offset - previous;
            if padding > 0 {
                writeln!(
                    &mut out,
                    "        for _padding in 0..{padding} {{ bytes.push(0) }}"
                )
                .unwrap();
            }
            if f.ty == Type::Bool {
                writeln!(
                    &mut out,
                    "        if self.{} {{ bytes.push(1) }} else {{ bytes.push(0) }}",
                    f.name
                )
                .unwrap();
            } else {
                let value = match &f.ty {
                    Type::Float => format!("native_math_to_bits64(self.{})", f.name),
                    _ => format!("self.{}", f.name),
                };
                writeln!(&mut out,"        mut word{i}: int = {value}\n        for _byte_index in 0..{} {{\n            mut byte = word{i} % 256\n            if byte < 0 {{ byte += 256 }}\n            bytes.push(byte)\n            word{i} = (word{i} - byte) / 256\n        }}",f.width).unwrap();
            }
            previous = f.offset + f.width;
        }
        let padding = self.size - previous;
        if padding > 0 {
            writeln!(
                &mut out,
                "        for _padding in 0..{padding} {{ bytes.push(0) }}"
            )
            .unwrap();
        }
        out.push_str("        return bytes\n    }\n}\n");
        out
    }
    fn rust_methods(&self) -> String {
        let mut out=format!("\n#[allow(non_snake_case, dead_code)]\nimpl {} {{\n    pub fn repr_size() -> i64 {{ ::core::mem::size_of::<Self>() as i64 }}\n    pub fn repr_align() -> i64 {{ ::core::mem::align_of::<Self>() as i64 }}\n    pub fn repr_offset(field: &str) -> i64 {{\n        match field {{\n",self.owner);
        for f in &self.fields {
            writeln!(
                &mut out,
                "            {:?} => ::core::mem::offset_of!(Self, {}) as i64,",
                f.name, f.name
            )
            .unwrap();
        }
        out.push_str("            _ => -1,\n        }\n    }\n    pub fn repr_bytes(&self) -> Vec<i64> {\n        let mut bytes = vec![0i64; ::core::mem::size_of::<Self>()];\n");
        for (i, f) in self.fields.iter().enumerate() {
            // Copy fields by value, including packed fields; never create an
            // unaligned reference. The returned padding is always zero.
            writeln!(
                &mut out,
                "        let offset{i} = ::core::mem::offset_of!(Self, {});",
                f.name
            )
            .unwrap();
            if f.ty == Type::Bool {
                writeln!(
                    &mut out,
                    "        bytes[offset{i}] = i64::from(self.{});",
                    f.name
                )
                .unwrap();
            } else {
                let value = if f.ty == Type::Float {
                    format!("self.{}.to_bits()", f.name)
                } else {
                    format!("self.{}", f.name)
                };
                writeln!(&mut out,"        let field{i} = {value};\n        for (i, byte) in field{i}.to_le_bytes().into_iter().enumerate() {{ bytes[offset{i}+i] = i64::from(byte); }}").unwrap();
            }
        }
        out.push_str("        bytes\n    }\n}\n");
        out
    }
}

/// Validate and expand portable representations, masking attribute bytes so
/// no derive pass or serialized AST can silently erase an unsupported layout.
pub fn expand_astra(program: &mut Program) -> Result<(), ProgramError> {
    let reqs = requests(&program.source)?;
    if reqs.is_empty() {
        return Ok(());
    }
    let mut generated = vec![];
    let mut masked = program.source.as_bytes().to_vec();
    for req in reqs {
        let layout = layout(&req, program)?;
        let methods = crate::program::parse_native_program(&layout.methods());
        if !methods.errors.is_empty() {
            return Err(req.fail(format!(
                "repr method lowering: {}",
                methods.errors[0].message
            )));
        }
        generated.extend(methods.items);
        for r in req.ranges {
            for b in &mut masked[r] {
                if *b != b'\r' && *b != b'\n' {
                    *b = b' ';
                }
            }
        }
    }
    program.source = String::from_utf8(masked).expect("attribute token is valid UTF-8");
    program.items.extend(generated);
    Ok(())
}

/// The methods of every represented type, as source to append to the program.
pub fn method_source(program: &Program) -> Result<String, ProgramError> {
    let mut out = String::new();
    for req in requests(&program.source)? {
        out.push_str(&layout(&req, program)?.methods());
    }
    Ok(out)
}

/// For the Rust backend, leave the actual representation attribute on the
/// emitted type. The portable methods are available for the same supported
/// x86-64 scalar records; Rust-only representations rely on rustc.
pub fn rust_methods(source: &str) -> Result<String, ProgramError> {
    let reqs = requests(source)?;
    if reqs.is_empty() {
        return Ok(String::new());
    }
    let program = crate::program::parse_program(source);
    let mut methods = String::new();
    for req in reqs {
        match layout(&req, &program) {
            Ok(layout) => methods.push_str(&layout.rust_methods()),
            Err(e) if e.message.contains("reserved generated methods") => return Err(e),
            Err(_) => {} // real Rust representation; no portable helpers
        }
    }
    Ok(methods)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_hints_and_placement() {
        for src in [
            "#[repr()] struct X {x:int}",
            "#[repr(foo)] struct X {x:int}",
            "#[repr(C, C)] struct X {x:int}",
            "#[repr(C)] #[repr(transparent)] struct X {x:int}",
            "#[repr(align(3))] struct X {x:int}",
            "#[repr(C)] func main() {}",
            "#[repr(u8)] struct X {x:int}",
            "func main() { #[repr(C)] struct X {x:int} }",
        ] {
            assert!(diagnostic(src).is_some(), "{src}");
        }
        assert!(diagnostic("// #[repr(foo)]\nprintln(\"#[repr(foo)]\")").is_none());
        assert!(diagnostic("#[repr(u16)] enum X { A, B }").is_none());
        for ty in ["u8", "i32", "f32"] {
            let mut p =
                crate::program::parse_program(&format!("#[repr(C)] struct X {{ n: {ty} }}"));
            assert!(expand_astra(&mut p).is_err());
        }
        assert!(diagnostic("#[repr(C)] #[repr(align(8))] struct X { x:int }").is_none());
    }
    #[test]
    fn actual_boundary_layout_and_generation() {
        for (attr, size, align, offset) in [
            ("C", 24, 8, 8),
            ("C,packed", 10, 1, 1),
            ("C,align(32)", 32, 32, 8),
        ] {
            let src =
                format!("#[repr({attr})]\nstruct Record {{ active:bool, value:int, end:bool }}");
            let p = crate::program::parse_program(&src);
            assert!(p.errors.is_empty(), "{:?}", p.errors);
            let l = layout(&requests(&src).unwrap()[0], &p).unwrap();
            assert_eq!((l.size, l.align, l.fields[1].offset), (size, align, offset));
            let mut p = p;
            expand_astra(&mut p).unwrap();
            assert!(!p.source.contains("repr("));
            assert!(p
                .items
                .iter()
                .any(|i| matches!(i,Item::Impl{target,..} if target=="Record")));
        }
    }
}
