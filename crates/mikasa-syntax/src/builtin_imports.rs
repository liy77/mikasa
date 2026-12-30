//! Reserved Mikasa library namespace. Source spellings map to stable
//! module identities so bytecode, capability checks and native ABI names
//! remain compatible. Source code must name a built-in library with `@`.

include!(concat!(env!("OUT_DIR"), "/builtin_libraries.rs"));

/// Alias spellings whose public name is not the bundled file or service name.
/// New libraries are discovered from `std/` and the Astra service table, so the
/// parser, `mikasa check` and `mikasa-lsp` see them without a second manual list.
pub const RESERVED: &[(&str, &str)] = &[
    ("std", "mika"),
    ("mika", "mika"),
    ("cstd", "mika"),
    ("buffer", "native_buffer"),
    ("c", "native_c"),
    ("net", "native_net"),
    ("tcp", "native_net"),
    ("udp", "native_net"),
    ("container", "native_container"),
    ("containers", "native_container"),
    ("schema", "native_schema"),
    ("zod", "native_schema"),
    ("effect", "native_effect"),
    ("io", "native_io"),
    ("env", "native_io"),
    ("js", "native_js"),
    ("ai", "native_ai"),
    ("browser", "native_browser"),
    ("mqtt", "native_mqtt"),
    ("quic", "native_quic"),
    ("tls", "native_tls"),
    ("http", "native_http"),
    ("data", "native_data"),
    ("system", "native_system"),
    ("os", "native_system"),
    ("path", "native_path"),
    ("string", "str"),
    ("pubsub", "native_pubsub"),
    ("events", "native_events"),
    ("uikit", "native_uikit"),
    ("process", "native_process"),
    ("command", "native_process"),
    ("terminal", "native_terminal"),
    ("cpu", "native_cpu"),
    ("arch", "native_cpu"),
    ("gpu", "native_gpu"),
    ("image", "native_image"),
    ("pdf", "native_pdf"),
    ("async", "native_tasks"),
    ("task", "native_tasks"),
    ("future", "native_tasks"),
    ("tasks", "native_tasks"),
    ("zip", "native_zip"),
    ("zlib_fast", "native_zlib_fast"),
    ("math", "native_math"),
    ("xml", "native_formats"),
    ("kson", "native_formats"),
    ("toml", "native_formats"),
    ("formats", "native_formats"),
    ("json_native", "native_formats"),
    ("base64", "native_base64"),
    ("net_legacy", "net"),
    ("http_legacy", "http"),
    ("fs", "fs"),
    ("time", "time"),
    ("url", "url"),
    ("ws", "native_ws"),
    ("ws_legacy", "ws"),
    ("json", "json"),
    ("crypto", "crypto"),
    ("reflect", "reflect"),
    ("kv", "kv"),
    ("db", "db"),
    ("pqc", "pqc"),
    ("csv_text", "csv_text"),
    ("text_data", "text_data"),
    ("zlib_bytes", "zlib_bytes"),
    ("portable_data", "portable_data"),
    ("atomic", "atomic"),
    ("borrow", "native_shared_int"),
    ("rc", "native_shared_int"),
    ("cell", "native_shared_int"),
    // Without this entry the generated short name resolves to a module
    // that no loader implements.
    ("shared_int", "native_shared_int"),
    ("sync", "sync"),
    ("thread", "sync"),
    ("mpsc", "sync"),
    ("grep", "grep"),
    ("awk", "awk"),
    ("fd", "fd"),
    ("du", "du"),
    ("jq", "jq"),
    ("csv", "csv"),
    ("zlib", "zlib"),
    ("http_guarded", "http_guarded"),
];

/// Native Cargo adapters are explicitly installed project modules, not built-ins.
/// Only ASCII package aliases are accepted; never interpret path components.
pub fn cargo_adapter_alias(name: &str) -> Option<&str> {
    let alias = name.strip_prefix("@cargo/")?;
    (!alias.is_empty()
        && alias.len() <= 64
        && alias.as_bytes()[0].is_ascii_alphabetic()
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(alias)
}

/// Resolve a reserved @name to its stable module identity.
pub fn resolve(name: &str) -> Option<&str> {
    let name = name.strip_prefix('@')?;
    RESERVED
        .iter()
        .chain(GENERATED_LIBRARIES.iter())
        .find_map(|(alias, module)| (*alias == name).then_some(*module))
        .or_else(|| crate::portable_std::module(name).map(|lib| lib.name))
}

/// Every supported reserved spelling; portable modules are included directly
/// from their library registry.
pub fn reserved_names() -> impl Iterator<Item = String> {
    RESERVED
        .iter()
        .chain(GENERATED_LIBRARIES.iter())
        .map(|(alias, _)| *alias)
        .chain(crate::portable_std::LIBRARIES.iter().map(|lib| lib.name))
        .map(|alias| format!("@{alias}"))
}

/// The `@` spelling a bare built-in import should have used, such as `@fs`
/// for `fs`. Rust's own `std`, `core` and `alloc` roots stay as they are.
pub fn required_spelling(path: &str) -> Option<String> {
    let path = path.trim().trim_matches(['"', '\'']);
    if path.is_empty() || path.starts_with('@') {
        return None;
    }
    let root = path.split("::").next().unwrap_or(path);
    if matches!(root, "std" | "core" | "alloc") {
        return None;
    }
    let module = match root {
        "pubsub" => "native_pubsub",
        "native_kv" => "kv",
        "native_db" => "db",
        _ => bundled_module(root)?,
    };
    let alias = RESERVED
        .iter()
        .chain(GENERATED_LIBRARIES.iter())
        .find_map(|(alias, identity)| (*identity == module).then_some(*alias))
        .unwrap_or(module);
    Some(format!("@{alias}"))
}

/// Whether `path` is a bare utility name that may still name a sibling file.
pub fn is_bare_utility(path: &str) -> bool {
    is_fallback_utility(path.trim().trim_matches(['"', '\'']))
}

pub const BARE_PREFIX: &str = "Mikasa built-in library ";

/// The error for importing a built-in library without its `@` prefix.
pub fn bare_message(path: &str) -> Option<String> {
    let spelling = required_spelling(path)?;
    let path = path.trim().trim_matches(['"', '\'']);
    Some(format!(
        "{BARE_PREFIX}`{path}` must be imported with `@`; use `from {spelling}`"
    ))
}

/// Editor/check identity for built-ins. It deliberately does NOT
/// turn bare Rust std, legacy net/http, or arbitrary external paths into @names.
pub fn bundled_module(name: &str) -> Option<&str> {
    if name.starts_with('@') {
        return resolve(name);
    }
    match name {
        "cstd" => Some("mika"),
        "tcp" | "udp" => Some("native_net"),
        "io" => Some("native_io"),
        "mqtt" => Some("native_mqtt"),
        "quic" => Some("native_quic"),
        "tls" => Some("native_tls"),
        _ => RESERVED
            .iter()
            .chain(GENERATED_LIBRARIES.iter())
            .find_map(|(_, module)| (*module == name).then_some(*module))
            .or_else(|| crate::portable_std::module(name).map(|lib| lib.name)),
    }
}

/// A unique, close spelling only. Avoid misleading suggestions for short
/// identifiers, large distances, or ties. Adjacent transpositions count as one.
pub fn suggest<'a>(name: &str, choices: impl IntoIterator<Item = &'a str>) -> Option<String> {
    if name.len() < 3 || name.len() > 128 || !name.is_ascii() {
        return None;
    }
    let max = if name.len() >= 8 { 2 } else { 1 };
    let mut best = None;
    let mut score = max + 1;
    let mut tied = false;
    for choice in choices {
        if choice == name || !choice.is_ascii() || choice.len().abs_diff(name.len()) > max {
            continue;
        }
        let a = name.as_bytes();
        let b = choice.as_bytes();
        // Adjacent transpositions need only two preceding rows. The bounds
        // above cap candidate length at 128 + 2. Avoid a matrix per symbol
        // on editor and CLI diagnostics for libraries with many exports.
        let mut older = [0usize; 131];
        let mut prev = [0usize; 131];
        let mut row = [0usize; 131];
        for (j, value) in prev[..=b.len()].iter_mut().enumerate() {
            *value = j;
        }
        for i in 1..=a.len() {
            row[0] = i;
            for j in 1..=b.len() {
                let mut d = (prev[j] + 1)
                    .min(row[j - 1] + 1)
                    .min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d = d.min(older[j - 2] + 1);
                }
                row[j] = d;
            }
            std::mem::swap(&mut older, &mut prev);
            std::mem::swap(&mut prev, &mut row);
        }
        let d = prev[b.len()];
        if d < score {
            score = d;
            best = Some(choice);
            tied = false;
        } else if d == score && best != Some(choice) {
            tied = true;
        }
    }
    if !tied && score <= max {
        best.map(str::to_owned)
    } else {
        None
    }
}

pub fn unknown_message(name: &str) -> String {
    let mut message = format!("unknown Mikasa built-in library {name:?}");
    let names = reserved_names().collect::<Vec<_>>();
    if let Some(hint) = suggest(name, names.iter().map(String::as_str)) {
        message.push_str(&format!("; did you mean `{hint}`?"));
    }
    message
}

/// Legacy bare utilities intentionally permit sibling-file shadowing.
pub fn is_fallback_utility(module: &str) -> bool {
    matches!(
        module,
        "grep" | "awk" | "fd" | "du" | "jq" | "csv" | "native_base64" | "zlib"
    )
}

/// Shared services require Astra rather than Rust transpilation.
pub fn is_service(module: &str) -> bool {
    matches!(
        module,
        "native_buffer"
            | "native_c"
            | "native_net"
            | "native_container"
            | "native_schema"
            | "native_effect"
            | "native_io"
            | "native_js"
            | "native_ai"
            | "native_browser"
            | "native_mqtt"
            | "native_pubsub"
            | "native_events"
            | "native_process"
            | "native_terminal"
            | "native_uikit"
            | "native_cpu"
            | "native_gpu"
            | "native_image"
            | "native_pdf"
            | "native_tasks"
            | "native_quic"
            | "native_tls"
            | "native_http"
            | "native_ws"
            | "native_data"
            | "native_formats"
            | "native_system"
            | "native_path"
            | "native_zip"
            | "native_zlib_fast"
            | "native_math"
            | "native_shared_int"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{parse_program, Item};
    #[test]
    fn suggestions_handle_long_candidates_swaps_and_ties() {
        let max_name = "a".repeat(128);
        let longer = "a".repeat(130);
        assert_eq!(suggest(&max_name, [longer.as_str()]), Some(longer));
        assert_eq!(
            suggest("MenuItme", ["MenuItem"]).as_deref(),
            Some("MenuItem")
        );
        assert_eq!(suggest("NavBar", ["NaxBar", "NagBar"]), None);
    }

    #[test]
    fn reserved_paths_are_canonical_and_spans_remain_source_based() {
        for (name, expected) in [
            ("@std", "mika"),
            ("@c", "native_c"),
            ("@quic", "native_quic"),
            ("@mqtt", "native_mqtt"),
            ("@pubsub", "native_pubsub"),
            ("@tcp", "native_net"),
            ("@udp", "native_net"),
            ("@http", "native_http"),
            ("@ws", "native_ws"),
            ("@ws_legacy", "ws"),
            ("@http_legacy", "http"),
            ("@net_legacy", "net"),
            ("@sync", "sync"),
            ("@cmp", "cmp"),
            ("@math", "native_math"),
            ("@base64", "native_base64"),
            ("@zip", "native_zip"),
            ("@zlib_fast", "native_zlib_fast"),
        ] {
            let src = format!("import {{ x }} from {name}\nfunc main() {{}}\n");
            let p = parse_program(&src);
            assert!(p.errors.is_empty(), "{name}: {:?}", p.errors);
            assert!(
                matches!(&p.items[0], Item::Import { path, .. } if path == expected || (is_fallback_utility(expected) && path == name)),
                "{name}: {:?}",
                p.items
            );
            let checked = crate::capabilities::parse_for_check(&src);
            assert!(checked.errors.is_empty(), "{name}: {:?}", checked.errors);
            assert!(
                matches!(&checked.items[0], Item::Import { path, span, .. }
                if path == expected && span.start == 0 && src[..span.end as usize].contains(name)),
                "{name}: {:?}",
                checked.items
            );
        }
        let p = parse_program("import { x } from @unregistered\n");
        assert!(p
            .errors
            .iter()
            .any(|e| e.message.contains("unknown Mikasa built-in library")));
        assert_eq!(resolve("@unknown"), None);
        assert_eq!(resolve("std"), None);
        assert_eq!(resolve("@db"), Some("db"));
        assert!(reserved_names().any(|name| name == "@db"));
        assert!(reserved_names().any(|name| name == "@kv"));
    }

    #[test]
    fn bare_builtin_imports_are_rejected() {
        for (bare, wanted) in [
            ("mika", "@std"),
            ("cstd", "@std"),
            ("fs", "@fs"),
            ("\"crypto\"", "@crypto"),
            ("time", "@time"),
            ("http", "@http_legacy"),
            ("native_quic", "@quic"),
            ("sync::mpsc", "@sync"),
            ("cmp", "@cmp"),
        ] {
            let p = parse_program(&format!("import {{ x }} from {bare}\n"));
            assert!(
                p.errors
                    .iter()
                    .any(|e| e.message.contains(&format!("`from {wanted}`"))),
                "{bare}: {:?}",
                p.errors
            );
        }
        for other in ["std", "std::fs", "alloc", "helper", "./fs.mika", "grep"] {
            let p = parse_program(&format!("import {{ x }} from {other}\n"));
            assert!(p.errors.is_empty(), "{other}: {:?}", p.errors);
        }
    }
}
