//! The Mikasa **lexicon** — the single source of truth for the language's
//! lexical facts: type aliases and operator sets.
//!
//! Why this module exists
//! ----------------------
//! These facts were previously duplicated: the type-alias table lived in
//! `mikasa-parser/src/parser/utils.rs`, and the operator category arrays lived
//! as private `const`s inside the tokenizer. Anything that re-implements a
//! slice of Mikasa (the LSP, the new typed expression AST in [`crate::expr`],
//! the MUI parser) had to copy them and would silently drift.
//!
//! Now there is ONE definition. The tokenizer, the transpiler's `convert_type`,
//! and the expression AST all read from here, so adding an operator or a type
//! alias updates every consumer at once. A drift test in [`crate::expr`]
//! asserts the expression parser recognises every operator listed here.

// ===========================================================================
// Type aliases  (Mikasa spelling -> Rust spelling)
// ===========================================================================

/// Mikasa's built-in type aliases, in the exact order the transpiler applies
/// them. The first match wins (there are no overlaps, so order is cosmetic).
///
/// This is the authoritative table — `mikasa-parser`'s `convert_type` and the
/// typed AST's [`crate::expr::Type`] resolution both read it.
pub const MIKASA_TYPES: &[(&str, &str)] = &[
    ("int", "i64"),
    ("float", "f64"),
    ("uint", "u64"),
    ("int8", "i8"),
    ("int16", "i16"),
    ("int32", "i32"),
    ("int64", "i64"),
    ("uint8", "u8"),
    ("uint16", "u16"),
    ("uint32", "u32"),
    ("uint64", "u64"),
    ("float32", "f32"),
    ("float64", "f64"),
    ("string", "String"),
    ("void", "()"),
    ("json", "JsonValue"),
    ("xml", "XmlValue"),
    ("toml", "TomlValue"),
];

/// Resolve a Mikasa type spelling to its Rust spelling, honouring the trailing
/// `?` optional suffix (`int?` -> `Option<i64>`) and trailing `!` fallible
/// suffix (`int!` -> `Result<i64, Box<dyn std::error::Error>>`). Handles tuple
/// and reference types recursively: `(int, &mut int)` → `(i64, &mut i64)`.
/// Shared by the transpiler and the typed AST.
pub fn convert_type(value: &str) -> String {
    let (base, optional, fallible) = if let Some(b) = value.strip_suffix('?') {
        (b, true, false)
    } else if let Some(b) = value.strip_suffix('!') {
        (b, false, true)
    } else {
        (value, false, false)
    };

    if base == "auto" {
        return "_".to_string();
    }
    let kind = if let Some(referent) = base.strip_prefix('&') {
        let referent = referent.trim_start();
        let (lifetime, referent) = split_reference_lifetime(referent)
            .map_or(("", referent), |(name, rest)| (name, rest.trim_start()));
        let separator = if lifetime.is_empty() { "" } else { " " };
        if let Some(inner) = referent.strip_prefix("mut").filter(|rest| {
            rest.chars()
                .next()
                .is_some_and(|ch| ch.is_whitespace() || matches!(ch, '&' | '(' | '['))
        }) {
            format!(
                "&{lifetime}{separator}mut {}",
                convert_type(inner.trim_start())
            )
        } else {
            format!("&{lifetime}{separator}{}", convert_type(referent))
        }
    } else if base.starts_with('[') && base.ends_with(']') && !base.contains(';') {
        format!("[{}]", convert_type(base[1..base.len() - 1].trim()))
    } else if base.starts_with('(') && base.ends_with(')') {
        // Tuple type — recursively convert each element.
        let inner = &base[1..base.len() - 1];
        let parts = split_at_top_level_commas(inner);
        let converted: Vec<String> = parts
            .iter()
            .map(|p| convert_type(p.trim()))
            .filter(|p| !p.is_empty())
            .collect();
        format!("({})", converted.join(", "))
    } else if base.ends_with('>') && base.contains('<') {
        // Generic type — convert the head alias and recurse into each arg so
        // Mikasa aliases inside `<...>` are lowered too:
        // `Rc<RefCell<int>>` -> `Rc<RefCell<i64>>`, `Vec<string>` -> `Vec<String>`,
        // `Reflected<int>` -> `Reflected<i64>`.
        let lt = base.find('<').unwrap();
        let head = base[..lt].trim();
        let inner = &base[lt + 1..base.len() - 1];
        let mut head_kind = head.to_string();
        for (mikasa, rust) in MIKASA_TYPES {
            if head == *mikasa {
                head_kind = (*rust).to_string();
                break;
            }
        }
        let args: Vec<String> = split_at_top_level_commas(inner)
            .iter()
            .map(|p| convert_type(p.trim()))
            .filter(|p| !p.is_empty())
            .collect();
        format!("{}<{}>", head_kind, args.join(", "))
    } else {
        let mut kind = base.to_string();
        for (mikasa, rust) in MIKASA_TYPES {
            if base == *mikasa {
                kind = (*rust).to_string();
                break;
            }
        }
        kind
    };

    if optional {
        format!("Option<{kind}>")
    } else if fallible {
        format!("Result<{kind}, Box<dyn std::error::Error>>")
    } else {
        kind
    }
}

/// Separate a leading Rust-style lifetime token from the reference type.
pub fn split_reference_lifetime(value: &str) -> Option<(&str, &str)> {
    let rest = value.strip_prefix('\'')?;
    if !rest
        .chars()
        .next()
        .is_some_and(|c| c == '_' || c.is_alphabetic())
    {
        return None;
    }
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    (end != 0).then(|| value.split_at(1 + end))
}

/// Split `s` at commas that are not inside angle brackets, parens, or
/// square brackets. Used to parse tuple-type component lists.
fn split_at_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => {
                depth = depth.saturating_sub(1);
            }
            ',' if depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

// ===========================================================================
// Operators
// ===========================================================================
//
// These four arrays are consumed by the tokenizer's `symbol_token` (in the
// order it checks them: compound -> compare -> arithmetic -> range -> symbol)
// AND are exposed so the expression parser can verify it handles each one.
//
// The iteration *order/strategy* (e.g. range checked with `.rev()` so `..=`
// beats `..`) stays in the tokenizer; only the data lives here.

/// Multi-char operators that fuse into a single token: `::`, the compound
/// assignments, and the logical `&&` / `||`.
pub const COMPOUND_SIGNS: &[&str] = &["::", "-=", "+=", "/=", "*=", "%=", "&=", "^=", "|="];

/// Comparison operators (and the bare `<` / `>` that double as angle brackets).
pub const COMPARE_SIGNS: &[&str] = &["==", "!=", "<=", ">=", ">", "<"];

/// Arithmetic operators.
pub const ARITHMETIC_SIGNS: &[&str] = &["+", "-", "*", "/", "%"];

/// Range operators. Check `..=` before `..` when scanning.
pub const RANGE_SIGNS: &[&str] = &["..", "..="];

/// Single-char symbol operators (bitwise, logical-not, deref/ref, ternary `?`,
/// member `.`, assign `=`, type `:`).
pub const SYMBOL_OPERATORS: &[&str] = &["!", "&", "|", "^", "~", ":", "?", ".", "="];

/// Boolean literals.
pub const BOOL: &[&str] = &["true", "false"];

/// Logical operators that the tokenizer may emit either fused (`&&`) or, in
/// some contexts, as two single tokens (`&` `&`). Parsers must coalesce.
pub const LOGICAL_PAIRS: &[(&str, &str)] = &[("&", "&"), ("|", "|")];

#[cfg(test)]
mod generic_type_tests {
    use super::convert_type;

    #[test]
    fn converts_aliases_inside_generic_args() {
        assert_eq!(convert_type("Vec<int>"), "Vec<i64>");
        assert_eq!(convert_type("Rc<RefCell<int>>"), "Rc<RefCell<i64>>");
        assert_eq!(convert_type("Result<int, string>"), "Result<i64, String>");
        assert_eq!(convert_type("HashMap<string, int>"), "HashMap<String, i64>");
        // user types and Rust-native names pass through unchanged
        assert_eq!(convert_type("Reflected<Obj>"), "Reflected<Obj>");
        assert_eq!(convert_type("Signal<i32>"), "Signal<i32>");
    }

    #[test]
    fn converts_borrowed_aliases_without_treating_type_names_as_mut() {
        assert_eq!(convert_type("&int"), "&i64");
        assert_eq!(convert_type("&mut int"), "&mut i64");
        assert_eq!(convert_type("& mut int"), "&mut i64");
        assert_eq!(
            convert_type("Result<&mut int, string>"),
            "Result<&mut i64, String>"
        );
        assert_eq!(convert_type("&mut(int, bool)"), "&mut (i64, bool)");
        assert_eq!(convert_type("&mutant"), "&mutant");
        assert_eq!(convert_type("&'a str"), "&'a str");
    }
}
