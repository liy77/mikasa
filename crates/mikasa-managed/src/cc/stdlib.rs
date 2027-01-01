//! Bundled Mikasa library sources compiled alongside the program.

use mikasa_syntax::builtin_catalog::{self, Source};
use mikasa_syntax::{portable_data, portable_std};

fn file(name: &'static str, exports: &'static [&'static str]) -> Option<Source> {
    Some(Source {
        label: name,
        source: builtin_catalog::source_text(name)?,
        exports,
    })
}

/// Sources that define the exports of `module`. An empty export list means
/// every top-level declaration that is not private.
pub fn sources(module: &str) -> Vec<Source> {
    let mut out = builtin_catalog::service_sources(module);
    match module {
        "native_ws" => out.extend(
            builtin_catalog::service_sources("native_events")
                .into_iter()
                .take(1),
        ),
        "fs" => {
            if let Some(io) = builtin_catalog::service_sources("native_io").first() {
                out.push(Source {
                    exports: &["File", "Fs", "FileInfo"],
                    ..*io
                });
            }
        }
        "native_uikit" => out.push(Source {
            label: "bundled managed/uihost.mika",
            source: include_str!("uihost.mika"),
            exports: &["UiHost", "HostGlass"],
        }),
        "kv" => out.extend(builtin_catalog::service_sources("native_kv")),
        "db" => out.extend(builtin_catalog::service_sources("native_db")),
        "json" => out.extend(builtin_catalog::service_sources("native_formats")),
        "time" => out.extend(file("time_native.mika", &[])),
        "url" => out.extend(file(
            "url_checked.mika",
            &[
                "url_percent_encode",
                "url_percent_decode",
                "url_percent_encode_bytes",
                "url_percent_decode_bytes",
            ],
        )),
        "portable_data" => out.push(Source {
            label: "portable_data.mika",
            source: portable_data::SOURCE,
            exports: portable_data::EXPORTS,
        }),
        "http_guarded" => out.push(Source {
            label: "bundled managed/guarded.mika",
            source: include_str!("guarded.mika"),
            exports: &["get_text", "Response"],
        }),
        // Ahead of the service source, whose `Fx` classes are empty markers.
        "effect" | "native_effect" => out.insert(
            0,
            Source {
                label: "bundled managed/fx.mika",
                source: include_str!("fx.mika"),
                exports: &["Fx", "FxPlan", "FxFn", "FxBox"],
            },
        ),
        "csv" => out.extend(file("native/csv.mika", &[])),
        "zlib" => out.extend(file("native/zlib.mika", &[])),
        "native_base64" => out.extend(file("native/base64.mika", &[])),
        "grep" => out.extend(file("grep.mika", &[])),
        "awk" => out.extend(file("awk.mika", &[])),
        "fd" => out.extend(file("fd.mika", &[])),
        "du" => out.extend(file("du.mika", &[])),
        "jq" => out.extend(file("jq.mika", &[])),
        other => {
            if let Some(l) = portable_std::module(other) {
                out.push(Source {
                    label: l.label,
                    source: l.source,
                    exports: l.exports,
                });
            }
        }
    }
    out
}

/// Sources a library needs internally.
pub fn deps(module: &str) -> Vec<Source> {
    let mut out = Vec::new();
    if module.starts_with("native_") || matches!(module, "fs" | "kv" | "db" | "json" | "crypto") {
        out.extend(
            builtin_catalog::service_sources("native_buffer")
                .into_iter()
                .take(1),
        );
    }
    let easy = |m: &str| builtin_catalog::service_sources(m).into_iter().take(1);
    match module {
        "native_http" => out.extend(easy("native_tls")),
        "native_ws" => out.extend(easy("native_events")),
        "native_container" => out.extend(easy("native_io")),
        "native_effect" => out.extend(easy("native_tasks")),
        "fd" | "du" => out.extend(file("walk.mika", &[])),
        _ => {}
    }
    out
}

pub fn exports(s: &Source, name: &str) -> bool {
    if s.exports.is_empty() {
        !name.starts_with("__")
    } else {
        s.exports.contains(&name)
    }
}

/// Library types implemented directly by the runtime.
pub fn runtime_type(module: &str, name: &str) -> bool {
    match module {
        "atomic" => name.starts_with("Atomic") || name == "Ordering",
        "sync" => matches!(
            name,
            "Arc"
                | "Weak"
                | "Mutex"
                | "RwLock"
                | "MutexGuard"
                | "RwLockReadGuard"
                | "RwLockWriteGuard"
                | "OnceLock"
                | "Sender"
                | "Receiver"
                | "SyncSender"
                | "JoinHandle"
                | "mpsc"
                | "thread"
                | "Thread"
                | "Barrier"
                | "BarrierWaitResult"
                | "Condvar"
                | "Once"
                | "LockResult"
                | "PoisonError"
                | "TryLockError"
                | "TryLockResult"
                | "TryRecvError"
                | "TrySendError"
        ),
        "json" => name == "JsonValue",
        _ => false,
    }
}
