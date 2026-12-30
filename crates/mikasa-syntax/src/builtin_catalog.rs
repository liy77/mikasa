//! Editor metadata from the bundled library declarations, not a second list
//! of module names or guessed signatures. This catalogue is advisory for
//! backend-dependent modules; portable and simple service exports are closed.
use crate::{
    ast::{self, AstNode, Param, Span},
    builtin_imports, portable_data, portable_std,
};
use once_cell::sync::Lazy;
use std::collections::BTreeMap;

include!(concat!(env!("OUT_DIR"), "/builtin_sources.rs"));

#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    pub signature: String,
    pub params: Option<Vec<Param>>,
    pub description: String,
    pub rust: bool,
}

/// Methods of a managed native class, derived from the bundled declaration.
/// Explicit static syntax is preserved; instance methods have implicit self.
#[derive(Debug, Clone)]
pub struct ManagedMethod {
    pub name: String,
    pub signature: String,
    pub params: Vec<Param>,
    pub return_type: Option<String>,
    pub is_static: bool,
}
#[derive(Debug, Clone)]
pub struct ManagedClass {
    pub methods: BTreeMap<String, ManagedMethod>,
    pub description: String,
}

#[derive(Debug, Default)]
pub struct Library {
    pub symbols: BTreeMap<String, Symbol>,
    pub classes: BTreeMap<String, ManagedClass>,
    pub closed_exports: bool,
}

impl Library {
    pub fn missing_export(&self, name: &str) -> Option<String> {
        if self.symbols.contains_key(name) || name.is_empty() {
            return None;
        }
        let hint = builtin_imports::suggest(name, self.symbols.keys().map(String::as_str));
        if !self.closed_exports && hint.is_none() {
            return None;
        }
        let mut message = format!("unknown Mikasa built-in export `{name}`");
        if let Some(hint) = hint {
            message.push_str(&format!("; did you mean `{hint}`?"));
        }
        Some(message)
    }
}

pub fn get(name: &str) -> Option<&'static Library> {
    LIBRARIES.get(builtin_imports::bundled_module(name).unwrap_or(name))
}

/// Every embedded library source of `module`, primary declarations first.
/// Lets the editor show members and open declarations that the summary
/// catalogue does not track.
pub fn sources(module: &str) -> Vec<String> {
    let module = builtin_imports::bundled_module(module).unwrap_or(module);
    let label_file = |contract: &SourceModule| {
        contract
            .label
            .strip_prefix("bundled std/")
            .filter(|file| source(file).is_some())
            .map(str::to_owned)
    };
    let mut files: Vec<String> = Vec::new();
    let mut push = |file: String| {
        if !files.contains(&file) && source(&file).is_some() {
            files.push(file);
        }
    };
    match module {
        "native_buffer" => label_file(&BUFFER_OBJECT).into_iter().for_each(&mut push),
        "native_math" => label_file(&GEOMETRY_MATH).into_iter().for_each(&mut push),
        _ => {}
    }
    for (owner, easy) in EASY_SERVICES {
        if *owner == module || (module == "native_ws" && *owner == "native_events") {
            label_file(easy).into_iter().for_each(&mut push);
        }
    }
    for contract in SERVICE_MODULES.iter().chain(NATIVE_MODULES) {
        if contract.name == module || (module == "json" && contract.name == "native_formats") {
            label_file(contract).into_iter().for_each(&mut push);
        }
    }
    let extras: &[&str] = match module {
        "url" => &["url_checked.mika"],
        "fs" => &["native_easy_io.mika", "fs_native.mika", "fs_portable.rs"],
        "time" => &["time_native.mika"],
        "json" => &[
            "native_easy_formats.mika",
            "json_native.mika",
            "json_checked.rs",
        ],
        "kv" => &["native_kv.mika"],
        "db" => &["native_db.mika"],
        "sync" => &["astra_native_sync.mika"],
        _ => &[],
    };
    let hosted = format!("native_{module}.mika");
    if source(&hosted).is_some() {
        push(hosted);
    }
    for extra in extras {
        push((*extra).to_owned());
    }
    let primary = match module {
        "mika" => "cstd",
        "kv" => "kv_store",
        "native_base64" => "native/base64",
        "zlib" => "native/zlib",
        "csv" => "native/csv",
        other => other,
    };
    push(format!("{primary}.mika"));
    push(format!("{primary}.rs"));
    if let Some(portable) = portable_std::module(module) {
        if let Some(file) = portable.label.strip_prefix("bundled std/") {
            push(file.to_owned());
        }
    }
    files
}

/// A bundled Mikasa source and the names it exports.
#[derive(Debug, Clone, Copy)]
pub struct Source {
    pub label: &'static str,
    pub source: &'static str,
    pub exports: &'static [&'static str],
}

/// The service sources registered for `module`, easy classes first.
pub fn service_sources(module: &str) -> Vec<Source> {
    let of = |m: &SourceModule| Source {
        label: m.label,
        source: m.source,
        exports: m.exports,
    };
    let mut out = Vec::new();
    match module {
        "native_buffer" => out.push(of(&BUFFER_OBJECT)),
        "native_math" => out.push(of(&GEOMETRY_MATH)),
        _ => {}
    }
    out.extend(
        EASY_SERVICES
            .iter()
            .filter(|(owner, _)| *owner == module)
            .map(|(_, m)| of(m)),
    );
    out.extend(SERVICE_MODULES.iter().filter(|m| m.name == module).map(of));
    out
}

/// Embedded contents of a file named by [`sources`].
pub fn source_text(file: &str) -> Option<&'static str> {
    source(file)
}

/// Class methods parsed from an embedded source.
pub fn class_methods(code: &str, class: Span, name: &str) -> BTreeMap<String, ManagedMethod> {
    managed_class_methods(code, class, name)
}

pub fn documentation(name: &str) -> String {
    let canonical = builtin_imports::bundled_module(name).unwrap_or(name);
    let backend = if canonical == "native_gpu" {
        "Astra shared GPU services: real DX12, Vulkan or Metal hardware only; adapter and device availability varies by OS. No CPU fallback. VM, owned VM, JIT and service-backed AOT."
    } else if canonical == "native_shared_int" {
        "Bounded managed i64 values: explicit RcInt owners, non-owning WeakInt tokens, CellInt, RefCellInt and IntBorrow leases; no raw pointers or generic Rust types. Mikasa Native and Astra VM."
    } else if canonical == "native_path" {
        "Lexical UTF-8 Path and managed PathBuf using host OS path syntax. Astra VM, owned VM, JIT, service-backed AOT and generated Rust text methods. No filesystem I/O or containment guarantee."
    } else if canonical == "native_cpu" {
        "Astra host CPU information in VM, owned VM, JIT and service-backed AOT. Affinity controls are available on supported Windows/Linux calling threads, deliberately disabled in the hosted AOT broker."
    } else if canonical == "native_pdf" {
        "Native PDF creation (text, drawings, images), trusted local PDF reading, metadata, extraction and plain page merge/split; shared class in Astra and Rust."
    } else if canonical == "native_image" {
        "PNG, JPEG (typed progressive and sampling), BMP, static GIF, lossless WebP, TIFF, QOI, bounded static SVG rasterization, metadata inspection; typed top-down RGBA8 Bitmap with checked stride, pixel and blit operations; bounded RGBA image manipulation, filters, masks and compositing; shared Image class on VM, owned VM, JIT, service-backed AOT and Rust. Buffer-specific methods and raw bank functions are Astra-only."
    } else if canonical == "native_process" {
        "Native Command and Child handles; real host processes and bounded capture. VM, owned VM, JIT, hosted AOT and Rust. No implicit shell."
    } else if canonical == "native_terminal" {
        "Terminal, Color, Style and Key: ANSI palette/RGB foreground and background, text styling, frames/tables/progress, bounded key events, menu and interactive RGB picker with scoped terminal restoration. Plain output for pipes. VM, owned VM, JIT, hosted AOT and Rust."
    } else if canonical == "asm" {
        "Native assembly for x86, x86-64, ARM32, Thumb, ARM64, RV32 and RV64. Assemble and validate WebAssembly core modules and components without executing code or resolving imports."
    } else if canonical == "native_uikit" {
        "Native AOT-first MocidaUI Window with typed menus, navigation, grids, controls and an installed renderer. SignalBridge reads/writes integer, boolean and UTF-8 signals by ID or name; open_mui loads trusted MUI documents. DesktopGlass is a separate click-through Windows overlay using mui-glass-host, not arbitrary HWND capture; other hosts return Unsupported (-13). Scene3D builds strict native Mocida GPU viewports with explicit planar/dynamic shadow profiles; directional depth-map PCF requires matching Win32/D3D12 renderer with map property support. Same API on VM, owned VM, JIT and generated Rust."
    } else if canonical == "native_schema" {
        "Bounded JSON schema validation, defaults, constraints and JSON Pointer error paths. Shared Astra hosted and Rust implementation."
    } else if canonical == "native_effect" {
        "EffectRuntime with native plans, cooperative fibers, contexts, transactions, queues, streams, metrics and spans. Explicit outcomes with defect handling, deferred checked integer/real task and sleep operations, ordered bounded collections, retry/cleanup, monotonic deadlines. Host plans use Astra tasks or Tokio. Fx specializes generic local plans with typed Mikasa closures and captures."
    } else if canonical == "native_container" {
        "ContainerEngine executes an explicitly selected Docker/Podman CLI and returns captured process results. VM, owned VM, JIT, service-backed AOT and Rust; the external container engine remains required."
    } else if canonical == "native_c" {
        "Trusted, explicitly declared C functions: mixed types, pointers, checked memory, callbacks and system libraries. VM, owned VM, optional JIT, service-backed AOT, and the generated Rust backend. Not a sandbox; never load untrusted libraries or guess a signature."
    } else if canonical == "native_tasks" {
        "Task and Promise objects use bounded native OS workers on Astra (VM, owned VM, JIT, service-backed AOT), and real Tokio tasks on the Rust backend. Arbitrary coroutine callbacks are not supported by the native worker runtime; Rust also provides Tokio async/await. The raw bank opcodes are Astra-only."
    } else if canonical == "native_ai" {
        "Model clients for Chat Completions, Responses, Anthropic and Gemini: conversations, pictures, tools, JSON objects, embeddings and streams, any number of them at once, with retries and backups. Mikasa Native, Astra VM, JIT and generated Rust."
    } else if canonical == "native_browser" {
        "Native Chromium/Edge automation over local CDP, with isolated browser profiles, Page/Locator classes, navigation, DOM actions and PNG screenshots. Requires an installed Chromium-based browser. VM, owned VM, JIT, hosted AOT and generated Rust."
    } else if canonical == "native_js" {
        "Run trusted JavaScript/TypeScript using installed Node.js, Bun or Deno selected by PATH or an absolute path; persistent local modules, checked JSON/scalar export calls, bounded capture and timeout. Native service-backed AOT, VM/owned VM, JIT and Rust; no shell, embedded JS engine, sandbox or implicit installation."
    } else if builtin_imports::is_service(canonical) {
        "Astra shared services: VM, owned VM, optional JIT, and service-backed native AOT. Not Rust transpilation or freestanding AOT."
    } else if NATIVE_MODULES.iter().any(|m| m.name == canonical) {
        "Direct Mikasa Native Linux x86-64 utility, not Rust transpilation or a portable VM library."
    } else if canonical == portable_data::NAME || portable_std::module(canonical).is_some() {
        "Bundled portable library. Backend-specific type restrictions may apply."
    } else {
        "Bundled library. Available operations and types depend on the selected backend."
    };
    format!("{backend}\n\n[Library reference](https://liy77.github.io/mikasa/docs/library-index/)")
}

static LIBRARIES: Lazy<BTreeMap<String, Library>> = Lazy::new(|| {
    let mut modules = BTreeMap::new();
    for spelling in builtin_imports::reserved_names() {
        let Some(module) = builtin_imports::resolve(&spelling) else {
            continue;
        };
        modules
            .entry(module.to_owned())
            .or_insert_with(|| build(module));
    }
    // Some loader contracts (native_kv) are selected through named imports
    // of a public module. Index them without reserving another @ alias.
    for contract in SERVICE_MODULES.iter().chain(NATIVE_MODULES) {
        modules
            .entry(contract.name.to_owned())
            .or_insert_with(|| build(contract.name));
    }
    modules
});

fn source(name: &str) -> Option<&'static str> {
    SOURCES
        .iter()
        .find_map(|(path, source)| (*path == name).then_some(*source))
}

fn add_contract(lib: &mut Library, contract: &SourceModule, allowed: &[&str], description: &str) {
    debug_assert!(
        !contract.label.is_empty(),
        "{} lacks source label",
        contract.name
    );
    add_mika(lib, contract.source, Some(allowed), description);
    for name in allowed {
        lib.symbols
            .entry((*name).into())
            .or_insert_with(|| named(name, description, false));
    }
}

fn build(module: &str) -> Library {
    let mut lib = Library::default();
    if let Some(contract) = SERVICE_MODULES
        .iter()
        .chain(NATIVE_MODULES)
        .find(|c| c.name == module)
    {
        let description = if module == "native_container" {
            "Managed native container adapter"
        } else if module == "native_c" {
            "Managed native C FFI"
        } else if module == "native_browser" {
            "Managed native Chromium browser adapter"
        } else if module == "native_js" {
            "Managed native JavaScript adapter"
        } else if matches!(module, "native_events" | "native_pubsub") {
            "Managed messaging service (text API also on Rust)"
        } else if builtin_imports::is_service(module) {
            "Astra shared service"
        } else {
            "Direct native Linux x86-64 utility"
        };
        add_contract(&mut lib, contract, contract.exports, description);
        if module == "native_c" {
            for name in [
                "c_void",
                "c_char",
                "c_schar",
                "c_uchar",
                "c_short",
                "c_ushort",
                "c_int",
                "c_uint",
                "c_long",
                "c_ulong",
                "c_longlong",
                "c_ulonglong",
                "c_float",
                "c_double",
                "CStr",
                "CString",
            ] {
                lib.symbols.insert(
                    name.into(),
                    named(
                        name,
                        "Target C ABI type or C string (Rust backend only; not a hosted FFI lane)",
                        true,
                    ),
                );
            }
        }

        if let Some((_, easy)) = EASY_SERVICES.iter().find(|(name, _)| *name == module) {
            // WebSocket explicitly re-exports the local event classes; their
            // definitions are supplied as a separate module by the loader.
            if module == "native_ws" {
                let (_, events) = EASY_SERVICES
                    .iter()
                    .find(|(name, _)| *name == "native_events")
                    .expect("event contract");
                let shared: Vec<_> = events
                    .exports
                    .iter()
                    .copied()
                    .filter(|name| easy.exports.contains(name))
                    .collect();
                add_contract(&mut lib, events, &shared, "Managed native event classes");
            }
            add_contract(
                &mut lib,
                easy,
                easy.exports,
                "Ergonomic Astra service adapter",
            );
        }
        if module == "native_math" {
            add_contract(
                &mut lib,
                &GEOMETRY_MATH,
                GEOMETRY_MATH.exports,
                "Managed native standalone binary64 geometry",
            );
        }
        if module == "native_buffer" {
            add_contract(
                &mut lib,
                &BUFFER_OBJECT,
                BUFFER_OBJECT.exports,
                "Checked Astra Buffer class",
            );
        }
        lib.closed_exports = true;
        return lib;
    }
    if module == portable_data::NAME {
        add_mika(
            &mut lib,
            portable_data::SOURCE,
            Some(portable_data::EXPORTS),
            "Portable Mikasa source",
        );
        lib.closed_exports = true;
        return lib;
    }
    if let Some(portable) = portable_std::module(module) {
        add_mika(
            &mut lib,
            portable.source,
            Some(portable.exports),
            "Portable Mikasa source",
        );
        // Exact export contract, including generic types whose declarations the
        // lightweight editor AST does not recognize.
        for &name in portable.exports {
            lib.symbols
                .entry(name.into())
                .or_insert_with(|| named(name, "Portable Mikasa export", false));
        }
        lib.closed_exports = true;
        return lib;
    }

    let primary = match module {
        "mika" => "cstd",
        "kv" => "kv_store",
        "native_base64" => "native/base64",
        "zlib" => "native/zlib",
        "csv" => "native/csv",
        _ => module,
    };
    let extras: &[(&str, Option<&[&str]>, &str)] = match module {
        "url" => &[(
            "url_checked.mika",
            Some(&[
                "url_percent_encode",
                "url_percent_decode",
                "url_percent_encode_bytes",
                "url_percent_decode_bytes",
            ]),
            "Strict portable URL percent codec",
        )],
        "fs" => &[
            ("fs_portable.rs", None, "Rust bounded filesystem API"),
            (
                "fs_native.mika",
                Some(&[
                    "join_path",
                    "read_text_bounded",
                    "list_sorted",
                    "write_text_atomic",
                ]),
                "Bounded Mikasa Native/JIT filesystem API",
            ),
            (
                "native_easy_io.mika",
                Some(&["File", "Fs", "FileInfo"]),
                "Managed native File class",
            ),
        ],
        "time" => &[(
            "time_native.mika",
            Some(&[
                "Duration",
                "Instant",
                "SystemTime",
                "duration_from_nanos",
                "duration_from_millis",
                "duration_from_secs",
                "duration_as_nanos",
                "duration_as_millis",
                "duration_as_secs",
                "duration_add",
                "duration_sub",
                "instant_now",
                "instant_elapsed",
                "instant_duration_since",
                "instant_add",
                "system_time_now",
                "system_time_since_epoch",
                "system_time_duration_since",
                "sleep_duration",
                "iso8601",
                "now_iso",
            ]),
            "Typed native time API",
        )],
        "json" => &[
            ("json_checked.rs", None, "Checked Rust JSON API"),
            ("json_native.mika", None, "Native checked JSON API"),
            (
                "native_easy_formats.mika",
                Some(&["Document"]),
                "Managed native Document class",
            ),
        ],
        "kv" => &[(
            "native_kv.mika",
            Some(&["KvStore"]),
            "Hosted native KV class",
        )],
        "db" => &[(
            "native_db.mika",
            Some(&["Db"]),
            "Hosted native SQLite and Postgres class",
        )],
        "sync" => &[(
            "astra_native_sync.mika",
            None,
            "Direct AOT synchronization subset",
        )],
        _ => &[],
    };
    if let Some(code) = source(&format!("{primary}.mika")) {
        add_mika(&mut lib, code, None, "Bundled Mikasa source");
    }
    // A new hosted module `native_foo.mika` is imported as `@foo`. Load that
    // file when the catalogue has no handwritten extras entry yet.
    if lib.symbols.is_empty() && lib.classes.is_empty() {
        let hosted = format!("native_{module}.mika");
        if hosted != format!("{primary}.mika") {
            if let Some(code) = source(&hosted) {
                add_mika(&mut lib, code, None, "Hosted native library");
            }
        }
    }
    if let Some(code) = source(&format!("{primary}.rs")) {
        add_rust(&mut lib, code, "Rust standard library");
        lib.closed_exports = false;
    }
    for (path, allowed, description) in extras {
        if let Some(code) = source(path) {
            if path.ends_with(".rs") {
                add_rust(&mut lib, code, description);
            } else {
                let native_sync_names = if module == "sync" {
                    native_sync_exports()
                } else {
                    vec![]
                };
                let allowed = if module == "sync" {
                    Some(native_sync_names.as_slice())
                } else {
                    *allowed
                };
                add_mika(&mut lib, code, allowed, description);
                if let Some(names) = allowed {
                    for name in names {
                        lib.symbols
                            .entry((*name).into())
                            .or_insert_with(|| named(name, description, false));
                    }
                }
            }
        }
    }
    if module == "json" {
        let contract = SERVICE_MODULES
            .iter()
            .find(|c| c.name == "native_formats")
            .expect("document contract");
        add_contract(
            &mut lib,
            contract,
            contract.exports,
            "Shared native document API",
        );
    }
    // The old declaration outline does not include enum/trait nodes, but these
    // are genuine public types of reflect's source library.
    if module == "reflect" {
        for name in ["Value", "Reflect"] {
            lib.symbols
                .entry(name.into())
                .or_insert_with(|| named(name, "Backend-dependent reflection type", false));
        }
    }
    if module == "http_guarded" {
        for name in ["get_text", "Response"] {
            lib.symbols
                .entry(name.into())
                .or_insert_with(|| named(name, "Origin-restricted guarded HTTP API", false));
        }
    }
    lib
}

fn native_sync_exports() -> Vec<&'static str> {
    let Some(code) = source("astra_native_sync.rs") else {
        return vec![];
    };
    let Some((_, tail)) = code.split_once("const EXPORTS: &[&str] = &[") else {
        return vec![];
    };
    let Some((exports, _)) = tail.split_once("];") else {
        return vec![];
    };
    exports
        .split('"')
        .enumerate()
        .filter_map(|(index, value)| (index % 2 == 1).then_some(value))
        .collect()
}
fn named(name: &str, description: &str, rust: bool) -> Symbol {
    Symbol {
        name: name.into(),
        signature: name.into(),
        params: None,
        description: description.into(),
        rust,
    }
}

fn add_mika(lib: &mut Library, code: &str, allowed: Option<&[&str]>, description: &str) {
    for declaration in ast::parse(code).nodes {
        let symbol = match declaration {
            AstNode::Function {
                name,
                params,
                return_type,
                span,
                body,
                ..
            } => {
                // Preserve the actual source signature, including generics and
                // parameter spelling; the declaration AST supplies parameter labels.
                let end = body.map_or(span.end, |body| body.start) as usize;
                let signature = code
                    .get(span.start as usize..end)
                    .map(|s| s.trim().trim_end_matches('{').trim().to_owned())
                    .filter(|s| !s.is_empty() && s.len() < 512)
                    .unwrap_or_else(|| {
                        let args = params
                            .iter()
                            .map(|p| {
                                format!("{}: {}", p.name, p.type_name.as_deref().unwrap_or("?"))
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!(
                            "func {} {}({args})",
                            return_type.as_deref().unwrap_or(""),
                            name
                        )
                    });
                let description = doc_comment(code, span.start as usize, description);
                Symbol {
                    name,
                    signature,
                    params: Some(params),
                    description,
                    rust: false,
                }
            }
            AstNode::Class { name, span, .. } => {
                if (description == "Astra shared service"
                    || description == "Ergonomic Astra service adapter"
                    || description.starts_with("Managed native ")
                    || description == "Checked Astra Buffer class")
                    && allowed.is_none_or(|names| names.contains(&name.as_str()))
                {
                    let methods = managed_class_methods(code, span, &name);
                    // Data-only classes (e.g. Layout) are real exported types.
                    lib.classes.insert(
                        name.clone(),
                        ManagedClass {
                            methods,
                            description: doc_comment(code, span.start as usize, description),
                        },
                    );
                }
                Symbol {
                    name: name.clone(),
                    signature: format!("class {name}"),
                    params: None,
                    description: description.into(),
                    rust: false,
                }
            }
            AstNode::Struct { name, .. } => named(&name, description, false),
            _ => continue,
        };
        if allowed.is_some_and(|names| !names.contains(&symbol.name.as_str()))
            || symbol.name.starts_with("__")
        {
            continue;
        }
        // Same exported spelling may have a backend-specific signature.
        lib.symbols
            .entry(symbol.name.clone())
            .and_modify(|existing| {
                if existing.signature != symbol.signature {
                    existing.description.push_str(&format!(
                        "\n\n{}:\n\n    {}",
                        symbol.description, symbol.signature
                    ));
                }
            })
            .or_insert(symbol);
    }
}

/// Collect method headers at class depth one from source token ranges. The
/// bundled class form permits implicit self and explicit static, neither of
/// which should be guessed from the first parameter. Parse each header as
/// an ordinary function after stripping its static marker; this also covers
/// primitive return keywords that the legacy class outline does not lift.
fn managed_class_methods(
    code: &str,
    class: Span,
    class_name: &str,
) -> BTreeMap<String, ManagedMethod> {
    use crate::tokenizer::{kind::TokenKind, tokenizer::Tokenizer};
    let mut depth = 0usize;
    let mut result = BTreeMap::new();
    let mut header_tokens = Vec::<(String, std::ops::Range<usize>)>::new();
    let mut region_start = class.start as usize;
    for (token, range) in Tokenizer::source_tokens(code) {
        if range.start < class.start as usize || range.end > class.end as usize {
            continue;
        }
        if matches!(
            token.kind,
            TokenKind::Whitespace | TokenKind::Newline | TokenKind::Comment | TokenKind::DocComment
        ) {
            continue;
        }
        match token.value.as_str() {
            "{" => {
                if depth == 1 {
                    // Find the matching parameter opener and the method name
                    // before it. This handles multiline signatures and an
                    // inline class opening without scanning method bodies.
                    let mut parens = 0usize;
                    let mut opener = None;
                    for (i, (word, _)) in header_tokens.iter().enumerate().rev() {
                        match word.as_str() {
                            ")" => parens += 1,
                            "(" if parens > 0 => {
                                parens -= 1;
                                if parens == 0 {
                                    opener = Some(i);
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(name_token) = opener
                        .and_then(|open| open.checked_sub(1))
                        .and_then(|name| header_tokens.get(name))
                    {
                        let line_start =
                            code[..name_token.1.start].rfind('\n').map_or(0, |i| i + 1);
                        let mut begin = region_start.max(line_start);
                        if let Some(semi) = code[begin..name_token.1.start].rfind(';') {
                            begin += semi + 1;
                        }
                        let header = code[begin..range.start].trim();
                        let static_tail = header
                            .strip_prefix("static")
                            .filter(|rest| rest.starts_with(char::is_whitespace));
                        let is_static = static_tail.is_some();
                        let signature = static_tail.map(str::trim_start).unwrap_or(header);
                        let fake = format!("func {signature} {{}}");
                        if let Some(AstNode::Function {
                            name,
                            params,
                            return_type,
                            ..
                        }) = ast::parse(&fake).nodes.into_iter().next()
                        {
                            if name == name_token.0 {
                                // A class-syntax constructor lowers to Class::new;
                                // it is not an instance method named after the class.
                                let constructor = !is_static
                                    && name == class_name
                                    && signature
                                        .strip_prefix(class_name)
                                        .is_some_and(|tail| tail.trim_start().starts_with('('));
                                let (name, signature, return_type, is_static) = if constructor {
                                    (
                                        "new".to_owned(),
                                        format!(
                                            "static {class_name} new{}",
                                            &signature[class_name.len()..]
                                        ),
                                        Some(class_name.to_owned()),
                                        true,
                                    )
                                } else {
                                    (name, header.to_owned(), return_type, is_static)
                                };
                                result.insert(
                                    name.clone(),
                                    ManagedMethod {
                                        name,
                                        signature,
                                        params,
                                        return_type,
                                        is_static,
                                    },
                                );
                            }
                        }
                    }
                    header_tokens.clear();
                } else if depth == 0 {
                    region_start = range.end;
                }
                depth += 1;
            }
            "}" => {
                depth = depth.saturating_sub(1);
                if depth == 1 {
                    region_start = range.end;
                    header_tokens.clear();
                }
            }
            _ if depth == 1 => header_tokens.push((token.value, range)),
            _ => {}
        }
    }
    result
}

fn doc_comment(source: &str, offset: usize, fallback: &str) -> String {
    let line_start = source[..offset.min(source.len())]
        .rfind('\n')
        .map_or(0, |p| p + 1);
    let mut comments = source[..line_start]
        .lines()
        .rev()
        .map(str::trim)
        .take_while(|line| line.starts_with("///"))
        .map(|line| line.trim_start_matches("///").trim())
        .collect::<Vec<_>>();
    comments.reverse();
    if comments.is_empty() {
        fallback.to_owned()
    } else {
        format!("{fallback}.\n\n{}", comments.join("\n"))
    }
}

fn rust_params(signature: &str) -> Option<Vec<Param>> {
    let mut depth = 0usize;
    let mut start = None;
    for (i, c) in signature.char_indices() {
        if c == '<' {
            depth += 1;
        } else if c == '>' && depth > 0 {
            depth -= 1;
        } else if c == '(' && depth == 0 {
            start = Some(i + 1);
            break;
        }
    }
    let begin = start?;
    let mut stack: Vec<char> = Vec::new();
    let mut params = Vec::new();
    let mut slot = begin;
    for (i, c) in signature[begin..].char_indices() {
        let i = i + begin;
        match c {
            '(' | '[' | '<' => stack.push(c),
            ')' | ']' | '>'
                if stack.last().is_some_and(|open| {
                    matches!((*open, c), ('(', ')') | ('[', ']') | ('<', '>'))
                }) =>
            {
                stack.pop();
            }
            ')' | ',' if stack.is_empty() => {
                let part = signature[slot..i].trim();
                if !part.is_empty() {
                    let (name, ty) = part.split_once(':')?;
                    let name = name.trim().strip_prefix("mut ").unwrap_or(name.trim());
                    if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                        return None;
                    }
                    params.push(Param {
                        name: name.into(),
                        type_name: Some(ty.trim().into()),
                        span: Span::default(),
                    });
                }
                if c == ')' {
                    return Some(params);
                }
                slot = i + 1;
            }
            _ => {}
        }
    }
    None
}

fn add_rust(lib: &mut Library, code: &str, description: &str) {
    let mut lines = code.lines().peekable();
    while let Some(line) = lines.next() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("pub fn ") {
            let name = rest
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let mut signature = line.to_owned();
            while !signature.contains('{') && signature.len() < 512 {
                let Some(next) = lines.next() else {
                    break;
                };
                signature.push(' ');
                signature.push_str(next.trim());
            }
            let signature = signature
                .split('{')
                .next()
                .unwrap_or(&signature)
                .trim()
                .to_owned();
            let params = rust_params(&signature);
            lib.symbols.entry(name.to_owned()).or_insert(Symbol {
                name: name.into(),
                signature,
                params,
                description: description.into(),
                rust: true,
            });
        } else if let Some(rest) = ["pub struct ", "pub enum ", "pub type ", "pub const "]
            .iter()
            .find_map(|p| line.strip_prefix(p))
        {
            let name = rest
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if !name.is_empty() {
                lib.symbols
                    .entry(name.into())
                    .or_insert_with(|| named(name, description, true));
            }
        } else if let Some(rest) = line.strip_prefix("pub use ") {
            // Re-exports have accurate names but no invented callable signature.
            let mut declaration = rest.to_owned();
            while !declaration.ends_with(';') && declaration.len() < 2048 {
                let Some(next) = lines.next() else {
                    break;
                };
                declaration.push(' ');
                declaration.push_str(next.trim());
            }
            let namespace = declaration
                .split_once("::{")
                .and_then(|(prefix, _)| prefix.rsplit("::").next());
            let inner = declaration
                .split_once('{')
                .and_then(|(_, tail)| tail.split_once('}').map(|(v, _)| v))
                .unwrap_or(&declaration);
            for part in inner.trim_end_matches(';').split(',') {
                let name = part
                    .trim()
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
                    .split(" as ")
                    .last()
                    .unwrap_or("")
                    .trim();
                let name = if name == "self" {
                    namespace.unwrap_or("")
                } else {
                    name
                };
                if !name.is_empty()
                    && name != "self"
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    lib.symbols
                        .entry(name.into())
                        .or_insert_with(|| named(name, description, true));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn container_classes_have_managed_methods() {
        let lib = get("@container").expect("container metadata");
        let engine = &lib.classes["ContainerEngine"];
        assert!(engine.methods["open"].is_static);
        assert!(engine.methods.contains_key("all_containers"));
        assert!(lib.classes["ContainerCommand"].methods.contains_key("arg"));
        assert!(lib.classes["ContainerResult"]
            .methods
            .contains_key("stdout_chunk"));
        assert!(lib
            .missing_export("ContainerEngin")
            .unwrap()
            .contains("did you mean"));
        assert!(documentation("@container").contains("Rust"));
    }

    #[test]
    fn c_scalar_ffi_classes_have_typed_method_metadata() {
        let lib = get("@c").unwrap();
        let methods = &lib.classes["CLibrary"].methods;
        assert!(methods["open_trusted"].is_static);
        for method in ["bind_i32", "bind_i64", "bind_f32", "bind_f64"] {
            assert!(methods.contains_key(method));
        }
        for class in ["CI32", "CI64", "CF32", "CF64"] {
            let methods = &lib.classes[class].methods;
            for method in ["call0", "call1", "call2", "call3", "close"] {
                assert!(methods.contains_key(method), "{class}.{method}");
            }
        }
        for name in [
            "c_void", "c_char", "c_int", "c_long", "c_double", "CStr", "CString",
        ] {
            assert!(lib.symbols[name].rust);
        }
        assert!(lib.missing_export("CLibray").unwrap().contains("CLibrary"));
        assert!(documentation("@c").contains("Not a sandbox"));
    }
    #[test]
    fn javascript_module_catalog_exposes_require_and_typed_calls() {
        let library = get("@js").expect("JavaScript module library");
        assert!(library.symbols.contains_key("require"));
        assert!(library.symbols.contains_key("require_with_timeout"));
        let runtime = &library.classes["JavaScript"];
        assert!(runtime.methods.contains_key("require"));
        assert!(runtime.methods.contains_key("runtime_name"));
        let module = &library.classes["JsModule"];
        for name in [
            "call_int",
            "call_number",
            "call_bool",
            "call_string",
            "get",
            "exports",
            "close",
        ] {
            assert!(module.methods.contains_key(name), "missing {name}");
        }
        let value = &library.classes["JsValue"];
        for name in [
            "as_int",
            "as_float",
            "as_bool",
            "as_string",
            "status",
            "error",
        ] {
            assert!(value.methods.contains_key(name), "missing {name}");
        }
    }

    #[test]
    fn javascript_catalog_has_real_class_methods_and_suggestions() {
        let library = get("@js").expect("registered JavaScript integration");
        let runtime = &library.classes["JavaScript"];
        assert!(runtime.methods["with_executable"].is_static);
        for method in [
            "eval",
            "eval_with_arg",
            "eval_json",
            "eval_bytes",
            "run_file",
            "close",
        ] {
            assert!(runtime.methods.contains_key(method), "missing {method}");
        }
        let result = &library.classes["JsResult"];
        for method in [
            "valid",
            "status",
            "stdout_text",
            "stdout_text_status",
            "stdout_bytes",
            "stderr_bytes",
        ] {
            assert!(result.methods.contains_key(method), "missing {method}");
        }
        assert!(library
            .missing_export("JavaScrip")
            .unwrap()
            .contains("JavaScript"));
    }

    #[test]
    fn class_syntax_constructor_is_static_new_in_builtin_metadata() {
        let glass = &get("@uikit").unwrap().classes["DesktopGlass"].methods;
        assert!(!glass.contains_key("DesktopGlass"));
        let create = &glass["new"];
        assert!(create.is_static);
        assert_eq!(create.return_type.as_deref(), Some("DesktopGlass"));
        assert_eq!(
            create
                .params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["x", "y", "width", "height"]
        );
        assert!(create.signature.contains("new("));
    }

    #[test]
    fn every_reserved_alias_has_metadata_and_service_exports_match_loader() {
        use std::collections::BTreeSet;
        for alias in builtin_imports::reserved_names() {
            let lib = get(&alias).expect("registered library metadata");
            assert!(!lib.symbols.is_empty(), "{alias} has no metadata");
            let canonical = builtin_imports::resolve(&alias).unwrap();
            assert!(
                std::ptr::eq(lib, get(canonical).unwrap()),
                "{alias} identity"
            );
        }
        for contract in SERVICE_MODULES.iter().chain(NATIVE_MODULES) {
            let lib = get(contract.name).unwrap();
            let mut expected: BTreeSet<_> = contract.exports.iter().copied().collect();
            if let Some((_, easy)) = EASY_SERVICES
                .iter()
                .find(|(name, _)| *name == contract.name)
            {
                expected.extend(easy.exports.iter().copied());
                for item in crate::program::parse_program(easy.source).items {
                    if let crate::program::Item::Class { name, members, .. } = item {
                        if easy.exports.contains(&name.as_str()) {
                            let expected_methods: BTreeSet<_> = members
                                .iter()
                                .filter_map(|member| match member {
                                    crate::program::ClassMember::Method { name, .. } => {
                                        Some(name.as_str())
                                    }
                                    crate::program::ClassMember::Constructor { .. } => Some("new"),
                                    _ => None,
                                })
                                .collect();
                            let actual = lib
                                .classes
                                .get(&name)
                                .unwrap_or_else(|| panic!("{}: missing {name}", contract.name));
                            assert_eq!(
                                actual
                                    .methods
                                    .keys()
                                    .map(String::as_str)
                                    .collect::<BTreeSet<_>>(),
                                expected_methods,
                                "{}.{name}",
                                contract.name
                            );
                        }
                    }
                }
                for node in ast::parse(easy.source).nodes {
                    if let AstNode::Class { name, .. } = node {
                        if easy.exports.contains(&name.as_str()) {
                            let class = lib.classes.get(&name).unwrap_or_else(|| {
                                panic!("{}: missing methods for {name}", contract.name)
                            });
                            for method in class.methods.values() {
                                assert!(method.signature.contains(&method.name));
                            }
                        } else {
                            assert!(!lib.classes.contains_key(&name));
                        }
                    }
                }
            }
            if contract.name == "native_math" {
                expected.extend(GEOMETRY_MATH.exports.iter().copied());
            }
            if contract.name == "native_buffer" {
                expected.extend(BUFFER_OBJECT.exports.iter().copied());
            }
            assert!(lib.closed_exports);
            assert_eq!(
                lib.symbols
                    .iter()
                    .filter(|(_, symbol)| !symbol.rust)
                    .map(|(name, _)| name.as_str())
                    .collect::<BTreeSet<_>>(),
                expected,
                "{}",
                contract.name
            );
            assert!(lib.missing_export("__private_non_export").is_some());
        }
        let pdf = get("@pdf").unwrap();
        let methods = &pdf.classes["PdfDocument"].methods;
        assert!(methods["create"].is_static && methods["open"].is_static);
        for name in [
            "add_page",
            "page_count",
            "text_color",
            "rect",
            "image",
            "metadata",
            "extract_text",
            "split",
            "merge",
            "save",
        ] {
            assert!(methods[name].signature.contains(name));
        }
        assert!(pdf
            .missing_export("PdfDocumnt")
            .unwrap()
            .contains("PdfDocument"));
        let image = get("@image").unwrap();
        let methods = &image.classes.get("Image").unwrap().methods;
        assert!(methods["create"].is_static);
        assert!(methods["resize"].signature.contains("resize"));
        for method in [
            "blur",
            "gaussian",
            "rotate",
            "rotate_with",
            "composite",
            "composite_with",
            "mask",
            "mask_at",
            "mask_alpha",
            "mask_alpha_at",
            "brightness",
            "contrast",
            "opacity",
            "sepia",
            "threshold",
            "pixelate",
            "sharpen",
            "tint",
            "contain",
            "contain_with",
            "cover",
            "cover_with",
            "save_bmp",
            "save_webp",
            "save_gif",
        ] {
            assert!(!methods[method].is_static, "Image::{method}");
            assert!(methods[method].signature.contains(method));
        }
        assert!(image.missing_export("Iamge").unwrap().contains("Image"));
        assert!(get("@ws")
            .unwrap()
            .classes
            .contains_key("EventSubscription"));
        assert!(get("@events")
            .unwrap()
            .classes
            .contains_key("EventSubscription"));
        assert!(get("@fs").unwrap().classes.contains_key("File"));
        assert!(!get("@fs").unwrap().symbols.contains_key("Process"));
        assert!(get("@json").unwrap().classes.contains_key("Document"));
        assert!(!get("@portable_data")
            .unwrap()
            .symbols
            .contains_key("portable_path_sep"));
    }

    #[test]
    fn schema_and_effect_class_methods_and_aliases() {
        let schema = get("@schema").unwrap();
        assert!(std::ptr::eq(schema, get("@zod").unwrap()));
        assert!(schema.classes["Schema"].methods["object"].is_static);
        for method in ["parse", "safe_parse", "close"] {
            assert!(!schema.classes["Schema"].methods[method].is_static);
        }
        assert!(schema.missing_export("Schmea").unwrap().contains("Schema"));
        let effect = get("@effect").unwrap();
        assert!(effect.classes["Effect"].methods["succeed"].is_static);
        for method in [
            "die",
            "sync",
            "try_sync",
            "sleep",
            "promise",
            "try_promise",
            "all",
            "all2",
            "all_pure",
            "race",
            "race_all",
            "catch",
            "timeout",
            "retry",
            "repeat",
            "repeat_while",
            "eventually",
            "for_each",
            "partition",
            "validate",
            "add_finalizer",
            "acquire_release",
            "scoped",
            "fail_plan",
            "succeed_plan",
            "die_plan",
        ] {
            assert!(
                effect.classes["Effect"].methods[method].is_static,
                "Effect::{method}"
            );
        }
        for method in [
            "map",
            "map_add",
            "map_multiply",
            "flat_map",
            "tap",
            "catch_all",
            "or_else",
            "is_defect",
            "is_failure",
        ] {
            assert!(
                !effect.classes["EffectResult"].methods[method].is_static,
                "EffectResult::{method}"
            );
        }
        for method in ["run", "run_pure", "timeout", "retry", "ensuring"] {
            assert!(
                !effect.classes["EffectPlan"].methods[method].is_static,
                "EffectPlan::{method}"
            );
        }
        assert!(effect.classes["EffectRuntime"].methods["open"].is_static);
        assert!(!effect.classes["EffectRuntime"].methods["fork_child"].is_static);
        assert!(effect.classes["EffectList"].methods["create"].is_static);
        assert!(!effect.classes["EffectBatch"].methods["value_at"].is_static);
        assert!(!effect.classes["RetryPolicy"].methods["delay_ms"].is_static);
        assert!(effect.classes["Deadline"].methods["after"].is_static);
    }

    #[test]
    fn text_messaging_methods_and_returns_visible_to_check_and_lsp() {
        let pubsub = get("@pubsub").unwrap();
        assert!(pubsub.symbols.contains_key("PubSubMessage"));
        assert!(pubsub.classes["Publisher"].methods.contains_key("address"));
        assert_eq!(
            pubsub.classes["Subscriber"].methods["next"]
                .return_type
                .as_deref(),
            Some("PubSubMessage")
        );
        assert_eq!(
            pubsub.classes["Subscriber"].methods["receive_text"]
                .return_type
                .as_deref(),
            Some("PubSubMessage")
        );
        for module in ["@events", "@ws"] {
            let lib = get(module).unwrap();
            assert!(lib.symbols.contains_key("EventText"));
            for method in ["next", "receive_text"] {
                assert_eq!(
                    lib.classes["EventSubscription"].methods[method]
                        .return_type
                        .as_deref(),
                    Some("EventText")
                );
            }
        }
        assert_eq!(
            get("@events").unwrap().classes["EventSubscription"].methods["next_text"]
                .return_type
                .as_deref(),
            Some("str")
        );
        assert_eq!(
            pubsub.classes["Subscriber"].methods["next_text"]
                .return_type
                .as_deref(),
            Some("str")
        );
        assert!(get("@buffer").unwrap().classes["Buffer"]
            .methods
            .contains_key("is_utf8"));
    }

    #[test]
    fn browser_classes_are_visible_to_check_and_lsp() {
        let lib = get("@browser").unwrap();
        assert!(lib.classes["Browser"].methods["launch"].is_static);
        for name in [
            "navigate",
            "wait_for_selector",
            "screenshot",
            "locator",
            "evaluate",
        ] {
            assert!(!lib.classes["Page"].methods[name].is_static);
        }
        for name in ["click", "type_text", "fill", "text", "attribute"] {
            assert!(!lib.classes["Locator"].methods[name].is_static);
        }
        assert!(lib.classes["BrowserValue"].methods.contains_key("json"));
        assert!(lib.missing_export("Browsr").unwrap().contains("Browser"));
    }

    #[test]
    fn uikit_class_methods_are_visible_to_check_and_lsp() {
        let lib = get("@uikit").unwrap();
        for name in [
            "Menu",
            "MenuItem",
            "SegmentedControl",
            "Segment",
            "NavBar",
            "NavItem",
            "GridView",
        ] {
            assert!(lib.classes[name].methods["new"].is_static);
        }
        let window = &lib.classes["Window"];
        assert!(window.methods["new"].is_static);
        for method in [
            "text",
            "capture",
            "show",
            "close",
            "begin_stack",
            "slider",
            "widget",
            "begin_container",
            "end_container",
            "poll_event",
            "event_value",
            "dropped_events",
            "checkbox",
            "progress",
            "spinner",
            "button_event",
            "slider_event",
            "begin_grid",
            "begin_scroll",
            "begin_list",
            "begin_tabs",
            "tab",
        ] {
            assert!(!window.methods[method].is_static);
        }
        assert!(lib.missing_export("Windo").unwrap().contains("Window"));
    }

    #[test]
    fn terminal_tui_methods_and_colors_are_visible_to_lsp() {
        let lib = get("@terminal").unwrap();
        for name in [
            "paint",
            "box_text",
            "table",
            "progress",
            "menu",
            "pick_color",
            "read_key",
        ] {
            assert!(!lib.classes["Terminal"].methods[name].is_static);
        }
        for name in ["rgb", "palette", "red", "orange"] {
            assert!(lib.classes["Color"].methods[name].is_static);
        }
        assert!(lib.classes["Style"].methods["of"].is_static);
        assert!(!lib.classes["Style"].methods["bg"].is_static);
        assert!(lib.classes["Key"].methods["enter"].is_static);
    }

    #[test]
    fn standalone_geometry_methods_are_visible_to_lsp() {
        let lib = get("@math").unwrap();
        assert!(lib.classes["Vec3F64"].methods["new"].is_static);
        assert!(!lib.classes["Vec3F64"].methods["normalized"].is_static);
        assert!(lib.classes["QuaternionF64"].methods["from_axis_half_angle"].is_static);
        assert!(!lib.classes["QuaternionF64"].methods["rotate"].is_static);
        assert!(lib.symbols.contains_key("transform_point_f64"));
        assert!(lib.symbols.contains_key("math_sqrt"));
    }

    #[test]
    fn bundled_registry_drives_metadata_and_safe_closest_match() {
        for (module, export) in [
            ("@std", "input"),
            ("@fs", "read"),
            ("@fs", "join_path"),
            ("@time", "instant_now"),
            ("@sync", "Arc"),
            ("@sync", "thread"),
            ("@sync", "mutex_lock"),
            ("@cmp", "min"),
            ("@mqtt", "mqtt_publish"),
            ("@udp", "udp_recv"),
            ("@atomic", "AtomicI64"),
        ] {
            let lib = get(module).unwrap();
            assert!(lib.symbols.contains_key(export), "{module}: {export}");
        }
        assert!(get("@cmp")
            .unwrap()
            .missing_export("mni")
            .unwrap()
            .contains("min"));
        assert!(get("@mqtt")
            .unwrap()
            .missing_export("mqtt_publsh")
            .unwrap()
            .contains("mqtt_publish"));
        assert!(builtin_imports::unknown_message("@qiuic").contains("@quic"));
        assert!(get("@sync")
            .unwrap()
            .missing_export("Arq")
            .unwrap()
            .contains("Arc"));
    }
}
