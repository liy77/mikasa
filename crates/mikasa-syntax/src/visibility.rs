//! Explicit visibility for project-local declarations. Bundled libraries use
//! their separately curated export contracts.
use crate::{
    ast::Span,
    import_aliases::declaration_name,
    program::{self, Program},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Visibility {
    Public,
    Crate,
    Private,
    #[default]
    Default,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub visibility: Visibility,
    pub span: Span,
}
#[derive(Clone, Debug, Default)]
pub struct ModuleVisibility {
    pub declarations: BTreeMap<String, Declaration>,
}
impl ModuleVisibility {
    pub fn is_exported(&self, name: &str, same_crate: bool) -> bool {
        self.declarations
            .get(name)
            .is_some_and(|d| match d.visibility {
                Visibility::Public => true,
                Visibility::Crate => same_crate,
                Visibility::Private | Visibility::Default => false,
            })
    }
    pub fn is_private(&self, name: &str) -> bool {
        self.declarations
            .get(name)
            .is_some_and(|d| matches!(d.visibility, Visibility::Private | Visibility::Default))
    }
}

pub fn scan(source: &str) -> ModuleVisibility {
    let parsed = program::parse_program(source);
    scan_program(&parsed)
}
pub fn scan_program(parsed: &Program) -> ModuleVisibility {
    let tokens: Vec<_> = Tokenizer::source_tokens(&parsed.source)
        .filter(|(t, r)| {
            r.start < r.end
                && !matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
        })
        .collect();
    let mut declarations: BTreeMap<_, _> = parsed
        .items
        .iter()
        .filter_map(declaration_name)
        .map(|(name, span)| {
            (
                name.to_owned(),
                Declaration {
                    visibility: Visibility::Default,
                    span,
                },
            )
        })
        .collect();
    let value = |j: usize| tokens.get(j).map(|(t, _)| t.value.as_str());
    let mut depth = 0usize;
    for k in 0..tokens.len() {
        match value(k) {
            Some("{") => {
                depth += 1;
                continue;
            }
            Some("}") => {
                depth = depth.saturating_sub(1);
                continue;
            }
            _ => {}
        }
        if depth != 0 {
            continue;
        }
        let name = match value(k) {
            Some("struct" | "class" | "enum" | "trait" | "type" | "const" | "static") => {
                value(k + 1)
            }
            Some("func") => {
                // Find the parameter-list opening outside generic arguments.
                // The function name immediately precedes it, or its own <...>.
                let mut angles = 0usize;
                let mut found = None;
                for j in k + 1..tokens.len() {
                    match value(j) {
                        Some("<") => angles += 1,
                        Some(">") => angles = angles.saturating_sub(1),
                        Some("(") if angles == 0 => {
                            let mut n = j.saturating_sub(1);
                            if value(n) == Some(">") {
                                let mut nested = 1usize;
                                while n > k + 1 && nested != 0 {
                                    n -= 1;
                                    match value(n) {
                                        Some(">") => nested += 1,
                                        Some("<") => nested -= 1,
                                        _ => {}
                                    }
                                }
                                n = n.saturating_sub(1);
                            }
                            found = value(n);
                            break;
                        }
                        Some("{" | "}" | ";") => break,
                        _ => {}
                    }
                }
                found
            }
            _ => None,
        };
        let Some(declaration) = name.and_then(|name| declarations.get_mut(name)) else {
            continue;
        };
        let mut i = k;
        while i > 0 && matches!(value(i - 1), Some("unsafe" | "async" | "codable")) {
            i -= 1;
        }
        declaration.visibility = if i >= 4
            && matches!(value(i - 4), Some("pub" | "public"))
            && value(i - 3) == Some("(")
            && value(i - 2) == Some("crate")
            && value(i - 1) == Some(")")
        {
            Visibility::Crate
        } else if i > 0 && matches!(value(i - 1), Some("pub" | "public")) {
            Visibility::Public
        } else if i > 0 && value(i - 1) == Some("private") {
            Visibility::Private
        } else {
            Visibility::Default
        };
    }
    ModuleVisibility { declarations }
}

/// Explicit restricted visibility inside classes, structs, trait/impl
/// members is not yet enforced by Astra's flattened object representation.
/// Reject rather than silently treating it as public. Function-body locals
/// aren't touched.
pub fn unsupported_member_visibility(source: &str) -> Option<Span> {
    let tokens: Vec<_> = Tokenizer::source_tokens(source)
        .filter(|(t, r)| {
            r.start < r.end
                && !matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
        })
        .collect();
    let value = |i: usize| tokens.get(i).map(|(t, _)| t.value.as_str());
    let mut depth = 0usize;
    let mut pending_members = false;
    let mut members = false;
    for (i, (_, range)) in tokens.iter().enumerate() {
        match value(i) {
            Some("class" | "struct" | "trait" | "impl" | "enum" | "actor") if depth == 0 => {
                pending_members = true
            }
            Some("func" | "fn" | "import" | "use" | ";") if depth == 0 => pending_members = false,
            Some("{") => {
                depth += 1;
                if depth == 1 {
                    members = pending_members;
                    pending_members = false;
                }
            }
            Some("}") => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    members = false;
                }
            }
            Some("private")
                if members
                    && depth == 1
                    && !matches!(value(i + 1), None | Some(":" | "(" | "=" | "," | "}" | ";"))
                    && matches!(tokens[i].0.kind, TokenKind::Identifier | TokenKind::Keyword) =>
            {
                return Some(Span::new(range.start as u32, range.end as u32))
            }
            Some("pub" | "public")
                if members
                    && depth == 1
                    && value(i + 1) == Some("(")
                    && value(i + 2) == Some("crate")
                    && value(i + 3) == Some(")") =>
            {
                return Some(Span::new(range.start as u32, tokens[i + 3].1.end as u32))
            }
            _ => {}
        }
    }
    None
}
pub const MEMBER_VISIBILITY_ERROR: &str = "private/pub(crate) member visibility is not supported in this Mikasa profile; use a private top-level declaration";

// The streaming Rust emitter already handles plain pub. Normalize its new
// top-level modifiers without changing byte offsets, then restore exact source
// visibility on the generated declarations (including legacy project emitters).
pub fn normalize_rust_source(source: &str) -> String {
    let tokens: Vec<_> = Tokenizer::source_tokens(source)
        .filter(|(t, r)| {
            r.start < r.end
                && !matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
        })
        .collect();
    let mut bytes = source.as_bytes().to_vec();
    let value = |i: usize| tokens.get(i).map(|(t, _)| t.value.as_str());
    let mut depth = 0usize;
    for (i, (_, range)) in tokens.iter().enumerate() {
        match value(i) {
            Some("{") => depth += 1,
            Some("}") => depth = depth.saturating_sub(1),
            Some("private")
                if depth == 0
                    && matches!(
                        value(i + 1),
                        Some(
                            "func"
                                | "struct"
                                | "class"
                                | "type"
                                | "enum"
                                | "trait"
                                | "async"
                                | "unsafe"
                        )
                    ) =>
            {
                bytes[range.clone()].fill(b' ');
            }
            Some("pub" | "public")
                if depth == 0
                    && value(i + 1) == Some("(")
                    && value(i + 2) == Some("crate")
                    && value(i + 3) == Some(")") =>
            {
                let start = tokens[i + 1].1.start;
                let end = tokens[i + 3].1.end;
                bytes[start..end].fill(b' ');
            }
            _ => {}
        }
    }
    // Only ASCII modifier/parenthesis bytes were replaced.
    String::from_utf8(bytes).unwrap_or_else(|_| source.to_owned())
}

pub fn enforce_rust_exports(source: &str, rust: &str) -> String {
    let info = scan(source);
    let tokens: Vec<_> = Tokenizer::source_tokens(rust)
        .filter(|(t, r)| {
            r.start < r.end
                && !matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
        })
        .collect();
    let value = |i: usize| tokens.get(i).map(|(t, _)| t.value.as_str());
    let mut edits = Vec::new();
    let mut depth = 0usize;
    for k in 0..tokens.len() {
        match value(k) {
            Some("{") => {
                depth += 1;
                continue;
            }
            Some("}") => {
                depth = depth.saturating_sub(1);
                continue;
            }
            _ => {}
        }
        if depth != 0 || !matches!(value(k), Some("fn" | "struct" | "enum" | "trait" | "type")) {
            continue;
        }
        let Some(declaration) = value(k + 1).and_then(|name| info.declarations.get(name)) else {
            continue;
        };
        let mut i = k;
        while i > 0 && matches!(value(i - 1), Some("unsafe" | "async" | "const")) {
            i -= 1;
        }
        let prefix = match declaration.visibility {
            Visibility::Public => "pub ",
            Visibility::Crate => "pub(crate) ",
            _ => "",
        };
        let insert = tokens[i].1.start;
        if i >= 4
            && value(i - 4) == Some("pub")
            && value(i - 3) == Some("(")
            && value(i - 2) == Some("crate")
            && value(i - 1) == Some(")")
        {
            edits.push((tokens[i - 4].1.start, insert, prefix));
        } else if i > 0 && value(i - 1) == Some("pub") {
            edits.push((tokens[i - 1].1.start, insert, prefix));
        } else if !prefix.is_empty() {
            edits.push((insert, insert, prefix));
        }
    }
    let mut out = rust.to_owned();
    for (start, end, replacement) in edits.into_iter().rev() {
        if out.is_char_boundary(start) && out.is_char_boundary(end) {
            out.replace_range(start..end, replacement);
        }
    }
    out
}

// A crate boundary is the closest project properties file. In a directory
// without a manifest, only sibling source files count as the same crate.
fn canonical_parent(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    if parent.as_os_str().is_empty() {
        Path::new(".").canonicalize().ok()
    } else {
        parent.canonicalize().ok()
    }
}
fn project_root(path: &Path) -> Option<PathBuf> {
    canonical_parent(path)?
        .ancestors()
        .find(|p| p.join("properties.kson").is_file())
        .map(Path::to_path_buf)
}
/// [`same_crate`], reporting every manifest it looks for so a cache can
/// notice when a crate boundary appears or disappears.
pub fn same_crate_probed(
    importer: &Path,
    imported: &Path,
    probe: &mut dyn FnMut(&Path) -> bool,
) -> bool {
    for file in [importer, imported] {
        let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        if let Some(parent) = canonical_parent(&file) {
            for dir in parent.ancestors() {
                if probe(&dir.join("properties.kson")) {
                    break;
                }
            }
        }
    }
    same_crate(importer, imported)
}

pub fn same_crate(importer: &Path, imported: &Path) -> bool {
    // Canonicalize actual files first to avoid symlinks forging visibility.
    let left = importer
        .canonicalize()
        .unwrap_or_else(|_| importer.to_path_buf());
    let right = imported
        .canonicalize()
        .unwrap_or_else(|_| imported.to_path_buf());
    match (project_root(&left), project_root(&right)) {
        (Some(a), Some(b)) => a == b,
        (None, None) => canonical_parent(&left)
            .zip(canonical_parent(&right))
            .is_some_and(|(a, b)| a == b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_rust_removes_implicit_promotion_and_preserves_crate_visibility() {
        let source = "pub func int exposed() { return 1 }\npub(crate) func int internal() { return 2 }\nprivate func int hidden() { return 3 }\nfunc int implicit() { return 4 }";
        let rust = "fn exposed() -> i64 { 1 }\npub fn internal() -> i64 { 2 }\npub fn hidden() -> i64 { 3 }\npub fn implicit() -> i64 { 4 }\n";
        let adjusted = enforce_rust_exports(source, rust);
        assert_eq!(adjusted, "pub fn exposed() -> i64 { 1 }\npub(crate) fn internal() -> i64 { 2 }\nfn hidden() -> i64 { 3 }\nfn implicit() -> i64 { 4 }\n");
        let normalized = normalize_rust_source(source);
        assert_eq!(source.len(), normalized.len());
        assert!(!normalized.contains("pub(crate)"));
        assert!(!normalized.contains("private"));
    }

    #[test]
    fn declaration_modifiers_are_distinct_and_default_private() {
        let source = "pub func int exposed() { return helper() }\npub(crate) func int crate_only() { return 1 }\nprivate func int explicit() { return 2 }\nfunc int helper() { return 3 }\npub struct Point { x: int }\nprivate type Alias = int\n";
        let p = program::parse_program(source);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let info = scan_program(&p);
        assert_eq!(info.declarations["exposed"].visibility, Visibility::Public);
        assert_eq!(
            info.declarations["crate_only"].visibility,
            Visibility::Crate
        );
        assert_eq!(
            info.declarations["explicit"].visibility,
            Visibility::Private
        );
        assert_eq!(info.declarations["helper"].visibility, Visibility::Default);
        assert_eq!(info.declarations["Point"].visibility, Visibility::Public);
        assert_eq!(info.declarations["Alias"].visibility, Visibility::Private);
        assert!(!info.is_exported("helper", true));
        assert!(!info.is_exported("explicit", true));
        assert!(info.is_exported("crate_only", true));
        assert!(!info.is_exported("crate_only", false));
        assert!(info.is_exported("exposed", false));
    }
}
