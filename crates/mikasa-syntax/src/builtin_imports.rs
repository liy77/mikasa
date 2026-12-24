//! Reserved Mikasa library namespace. Source spellings map to stable
//! module identities so bytecode, capability checks and native ABI names
//! remain compatible. Bare imports retain their previous resolution rules.

/// Resolve a reserved @name to its stable module identity.
pub fn resolve(name: &str) -> Option<&str> {
    let name = name.strip_prefix('@')?;
    Some(match name {
        "std" | "mika" | "cstd" => "mika",
        "buffer" => "native_buffer",
        "net" | "tcp" | "udp" => "native_net",
        "io" => "native_io",
        "mqtt" => "native_mqtt",
        "pubsub" => "native_pubsub",
        "quic" => "native_quic",
        "tls" => "native_tls",
        "http" => "native_http",
        "ws" => "native_ws",
        "data" => "native_data",
        "xml" | "kson" | "toml" | "formats" | "json_native" => "native_formats",
        "system" => "native_system",
        "math" => "native_math",
        "base64" => "native_base64",
        "zip" => "native_zip",
        "zlib_fast" => "native_zlib_fast",
        // Distinguish the older APIs from the shared native services.
        "net_legacy" => "net",
        "ws_legacy" => "ws",
        "http_legacy" => "http",
        "fs" | "time" | "url" | "json" | "crypto" | "reflect" | "kv" | "pqc" | "csv_text"
        | "text_data" | "zlib_bytes" | "portable_data" | "atomic" | "sync" | "grep" | "awk"
        | "fd" | "du" | "jq" | "csv" | "zlib" | "http_guarded" => name,
        name if crate::portable_std::module(name).is_some() => name,
        _ => return None,
    })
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
            | "native_net"
            | "native_io"
            | "native_mqtt"
            | "native_pubsub"
            | "native_quic"
            | "native_tls"
            | "native_http"
            | "native_ws"
            | "native_data"
            | "native_formats"
            | "native_system"
            | "native_zip"
            | "native_zlib_fast"
            | "native_math"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::{parse_program, Item};
    #[test]
    fn reserved_paths_are_canonical_and_spans_remain_source_based() {
        for (name, expected) in [
            ("@std", "mika"),
            ("@quic", "native_quic"),
            ("@mqtt", "native_mqtt"),
            ("@pubsub", "native_pubsub"),
            ("@tcp", "native_net"),
            ("@udp", "native_net"),
            ("@http", "native_http"),
            ("@ws", "native_ws"),
            ("@ws_legacy", "ws"),
            ("ws", "ws"),
            ("@http_legacy", "http"),
            ("@net_legacy", "net"),
            ("@sync", "sync"),
            ("@cmp", "cmp"),
            ("@math", "native_math"),
            ("@base64", "native_base64"),
            ("@zip", "native_zip"),
            ("@zlib_fast", "native_zlib_fast"),
            ("native_quic", "native_quic"),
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
    }
}
