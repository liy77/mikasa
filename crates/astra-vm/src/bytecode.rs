//! `.ast` / `.loy` format: the AST (`Program`) plus any embedded wasm modules,
//! serialized into a platform-independent binary artifact — "compile once, run
//! on any `astra`".
//!
//! Layout: `magic(8)` + `fmt_ver: u16 LE` + bincode(`astra_ver: String`) +
//! bincode(payload). For `fmt_ver == 1` the payload is just `Vec<Item>` (legacy,
//! still loadable). For `fmt_ver == 2` it is a [`Payload`] = `Vec<Item>` +
//! `Vec<WasmModule>`: the AST stays interpreted; the wasm carries imported Rust
//! (`.rs`) compiled to `wasm32`, so the artifact is self-contained and needs no
//! rustc to run. Data only (no native code) → the same file runs everywhere.
//! The separate v3 checked package embeds source, not a trusted ownership proof.
//! v4 extends the v2 AST with an append-only contract statement, v5 with type invariants.
//!
//! Magic: new artifacts write `ASTRABC\0`. Older `ALLOYBC\0` files still load.

use mikasa_syntax::expr::Stmt;
use mikasa_syntax::program::{ClassMember, Item, Program};
use serde::{Deserialize, Serialize};

/// Magic written by current `astra build`.
pub const MAGIC: &[u8; 8] = b"ASTRABC\0";
/// Legacy magic from when the product was branded Alloy — still accepted by [`load`].
pub const MAGIC_LEGACY: &[u8; 8] = b"ALLOYBC\0";
/// Highest format version supported. v1 = AST only; v2 = AST + embedded
/// wasm modules; v3 = checked ownership source envelope; v4 = contracts; v5 = type invariants.
const CONTRACT_VERSION: u16 = 4;
pub const FMT_VERSION: u16 = 5;

const ASTRA_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Imported Rust (`.rs`) compiled to wasm and embedded in the `.loy`. `names`
/// are the exported symbols this module provides (the imported function names).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmModule {
    pub names: Vec<String>,
    pub bytes: Vec<u8>,
}

/// The v2 `.loy` payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Payload {
    items: Vec<Item>,
    wasm: Vec<WasmModule>,
}

/// Serializes a `Program`'s items + embedded wasm modules into `.loy` bytes.
pub fn compile(items: &[Item], wasm: &[WasmModule]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    let version: u16 = if has_invariants(items) {
        FMT_VERSION
    } else if has_contracts(items) {
        CONTRACT_VERSION
    } else {
        2
    };
    out.extend_from_slice(&version.to_le_bytes());
    let ver = bincode::serialize(ASTRA_VERSION).unwrap_or_default();
    out.extend_from_slice(&ver);
    let payload = Payload {
        items: items
            .iter()
            .filter(|item| !matches!(item, Item::Test { .. }))
            .cloned()
            .collect(),
        wasm: wasm.to_vec(),
    };
    let body = bincode::serialize(&payload).unwrap_or_default();
    out.extend_from_slice(&body);
    out
}

pub(crate) fn has_contracts(items: &[Item]) -> bool {
    let has_metadata = |body: &mikasa_syntax::expr::Block| {
        body.stmts
            .iter()
            .any(|s| matches!(s, Stmt::Contracts { .. }))
    };
    items.iter().any(|item| match item {
        Item::Function { body, .. } | Item::GenericFunction { body, .. } => has_metadata(body),
        Item::Impl { items, .. } | Item::Trait { items, .. } => has_contracts(items),
        Item::Class { members, .. } => members.iter().any(|member| match member {
            ClassMember::Method { body, .. } | ClassMember::Constructor { body, .. } => {
                has_metadata(body)
            }
            ClassMember::Field(_) => false,
        }),
        Item::Stmt(Stmt::Contracts { .. }) => true,
        _ => false,
    })
}

pub(crate) fn has_invariants(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::InvariantStruct(_) => true,
        Item::Impl { items, .. } | Item::Trait { items, .. } => has_invariants(items),
        _ => false,
    })
}

/// Reject source-only builtins before an artifact build or replay.
pub fn check_portable_imports(items: &[Item]) -> Result<(), String> {
    if let Some((module, _)) = crate::rust_only_concurrency::find_import(items) {
        return Err(crate::rust_only_concurrency::diagnostic(module));
    }
    if crate::stdlib_pqc::imports(items) {
        return Err(crate::stdlib_pqc::SOURCE_ONLY.into());
    }
    Ok(())
}

/// `true` if the bytes start with a known Astra / legacy Alloy artifact magic.
pub fn is_bytecode(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && (&bytes[..8] == MAGIC || &bytes[..8] == MAGIC_LEGACY)
}

/// Verifies the magic + version and deserializes the program + embedded wasm.
/// Never panics: returns `Err` with a clear message on any inconsistency.
pub fn load(bytes: &[u8]) -> Result<(Program, Vec<WasmModule>), String> {
    if !is_bytecode(bytes) {
        return Err("invalid .ast/.loy file (magic missing)".into());
    }
    if crate::owned_artifact::looks_owned(bytes) {
        return Err("checked ownership bytecode artifact requires 'run --owned'".into());
    }
    if bytes.len() < 10 {
        return Err("truncated .ast/.loy file".into());
    }
    let ver = u16::from_le_bytes([bytes[8], bytes[9]]);
    if ver == 0 || ver > FMT_VERSION {
        return Err(format!(
            "artifact generated by a newer Astra (format v{ver}, runtime supports up to v{FMT_VERSION})"
        ));
    }
    let mut rest = &bytes[10..];
    // skip the generator version string.
    let _gen_ver: String =
        bincode_take(&mut rest).map_err(|e| format!("corrupted artifact: {e}"))?;
    let (items, wasm) = if ver == 1 {
        // Legacy: payload is just Vec<Item>.
        let items: Vec<Item> =
            bincode::deserialize(rest).map_err(|e| format!("corrupted artifact: {e}"))?;
        (items, Vec::new())
    } else {
        let payload: Payload =
            bincode::deserialize(rest).map_err(|e| format!("corrupted artifact: {e}"))?;
        (payload.items, payload.wasm)
    };
    check_portable_imports(&items)?;
    if ver < FMT_VERSION && has_invariants(&items) {
        return Err("type invariant metadata requires Astra bytecode format v5".into());
    }
    if ver < CONTRACT_VERSION && has_contracts(&items) {
        return Err("contract metadata requires Astra bytecode format v4".into());
    }
    Ok((
        Program {
            items,
            errors: Vec::new(),
            source: String::new(),
        },
        wasm,
    ))
}

/// Deserializes a value from the start of `buf` and advances `buf` past it.
fn bincode_take<T: serde::de::DeserializeOwned + serde::Serialize>(
    buf: &mut &[u8],
) -> Result<T, bincode::Error> {
    use bincode::Options;
    // Measure how much was consumed by re-serializing the read value (bincode 1
    // doesn't expose the cursor directly; the default config is deterministic).
    let opts = bincode::options()
        .with_fixint_encoding()
        .allow_trailing_bytes();
    let value: T = opts.deserialize(buf)?;
    let consumed = bincode::options()
        .with_fixint_encoding()
        .serialized_size(&value)? as usize;
    *buf = &buf[consumed..];
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::program::parse_program;

    #[test]
    fn round_trip() {
        let prog = parse_program("func int add(a: int, b: int) { return a + b }\nadd(2, 3)\n");
        let bytes = compile(&prog.items, &[]);
        assert!(is_bytecode(&bytes));
        assert_eq!(&bytes[..8], MAGIC);
        let (loaded, wasm) = load(&bytes).expect("load ok");
        assert_eq!(loaded.items.len(), prog.items.len());
        assert!(wasm.is_empty());
    }

    #[test]
    fn only_contract_artifacts_use_v4() {
        let ordinary = parse_program("func int id(x: int) { return x }");
        assert!(ordinary.errors.is_empty());
        let v2 = compile(&ordinary.items, &[]);
        assert_eq!(&v2[8..10], &2u16.to_le_bytes());
        load(&v2).expect("ordinary v2 still loads");

        let checked =
            parse_program("func int id(x: int) ensures { result == old(x) } { return x }");
        assert!(checked.errors.is_empty(), "{:?}", checked.errors);
        let mut v4 = compile(&checked.items, &[]);
        assert_eq!(&v4[8..10], &4u16.to_le_bytes());
        load(&v4).expect("contract metadata survives v4 round trip");
        let mut looks_owned = v4.clone();
        looks_owned[8..10].copy_from_slice(&3u16.to_le_bytes());
        assert!(load(&looks_owned).unwrap_err().contains("run --owned"));
        v4[8..10].copy_from_slice(&2u16.to_le_bytes());
        assert!(load(&v4)
            .unwrap_err()
            .contains("requires Astra bytecode format v4"));
    }

    #[test]
    fn still_executes_v1_legacy_loy() {
        let source = parse_program("func int main() { return 19 }");
        assert!(source.errors.is_empty());
        let mut bytes = MAGIC_LEGACY.to_vec();
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend(bincode::serialize(ASTRA_VERSION).unwrap());
        bytes.extend(bincode::serialize(&source.items).unwrap());
        let (prog, wasm) = load(&bytes).expect("v1 legacy AST should still decode");
        assert!(wasm.is_empty());
        assert_eq!(
            crate::interp::Interpreter::new()
                .run_program(&prog)
                .unwrap(),
            crate::value::Value::Int(19)
        );
    }

    #[test]
    fn loads_legacy_alloy_magic() {
        let prog = parse_program("func main() {}\n");
        let mut bytes = compile(&prog.items, &[]);
        bytes[..8].copy_from_slice(MAGIC_LEGACY);
        assert!(is_bytecode(&bytes));
        load(&bytes).expect("legacy magic still loads");
    }

    #[test]
    fn round_trip_with_wasm() {
        let prog = parse_program("func main() {}\n");
        let modules = vec![WasmModule {
            names: vec!["add".into()],
            bytes: vec![0, 1, 2, 3],
        }];
        let bytes = compile(&prog.items, &modules);
        let (_, wasm) = load(&bytes).expect("load ok");
        assert_eq!(wasm.len(), 1);
        assert_eq!(wasm[0].names, vec!["add".to_string()]);
        assert_eq!(wasm[0].bytes, vec![0, 1, 2, 3]);
    }

    #[test]
    fn rejects_garbage_and_bad_version() {
        assert!(!is_bytecode(b"not bytecode"));
        assert!(load(b"not bytecode at all").is_err());
        let mut bytes = compile(&[], &[]);
        bytes[8] = 99; // corrupt the version
        assert!(load(&bytes).is_err());
    }
}
