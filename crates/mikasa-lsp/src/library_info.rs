//! Editor views of bundled library declarations: members, guide notes and
//! declaration locations recovered from the embedded standard library.

use dashmap::DashMap;
use mikasa_syntax::{
    ast::{self, AstNode, ClassMember, Param, Span},
    builtin_catalog::{self, ManagedClass, ManagedMethod},
    builtin_imports,
};
use once_cell::sync::Lazy;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

pub struct Declaration {
    pub file: String,
    pub code: &'static str,
    pub span: Span,
    pub kind: &'static str,
    pub fields: Vec<Param>,
    pub class: Option<ManagedClass>,
    pub comment: Option<String>,
    pub return_type: Option<String>,
}

type Index = BTreeMap<String, Declaration>;
static INDEXES: Lazy<DashMap<String, Arc<Index>>> = Lazy::new(DashMap::new);
static CLASSES: Lazy<DashMap<(String, String), Option<&'static ManagedClass>>> =
    Lazy::new(DashMap::new);

fn canonical(module: &str) -> &str {
    builtin_imports::bundled_module(module).unwrap_or(module)
}

pub fn index(module: &str) -> Arc<Index> {
    let key = canonical(module).to_owned();
    if let Some(found) = INDEXES.get(&key) {
        return found.clone();
    }
    let mut out = Index::new();
    for file in builtin_catalog::sources(&key) {
        let Some(code) = builtin_catalog::source_text(&file) else {
            continue;
        };
        if file.ends_with(".rs") {
            if let Some(lib) = builtin_catalog::get(&key) {
                for symbol in lib.symbols.values().filter(|s| s.rust) {
                    if out.contains_key(&symbol.name) {
                        continue;
                    }
                    if let Some(at) = code.find(&symbol.signature) {
                        out.insert(
                            symbol.name.clone(),
                            Declaration {
                                file: file.clone(),
                                code,
                                span: Span::new(at as u32, (at + symbol.signature.len()) as u32),
                                kind: "item",
                                fields: Vec::new(),
                                class: None,
                                comment: None,
                                return_type: None,
                            },
                        );
                    }
                }
            }
            continue;
        }
        let parsed = ast::parse(code);
        let mut impls: BTreeMap<String, BTreeMap<String, ManagedMethod>> = BTreeMap::new();
        for node in &parsed.nodes {
            if let AstNode::Impl {
                target,
                body: Some(body),
                ..
            } = node
            {
                if let Some(inner) = code.get(body.start as usize..body.end as usize) {
                    impls
                        .entry(target.clone())
                        .or_default()
                        .extend(impl_methods(target, inner));
                }
            }
        }
        for node in parsed.nodes {
            let (name, mut decl) = match node {
                AstNode::Function {
                    name,
                    span,
                    return_type,
                    ..
                } => (
                    name,
                    Declaration {
                        file: file.clone(),
                        code,
                        span,
                        kind: "function",
                        fields: Vec::new(),
                        class: None,
                        comment: declaration_comment(code, span.start as usize),
                        return_type,
                    },
                ),
                AstNode::Struct { name, fields, span } => (
                    name,
                    Declaration {
                        file: file.clone(),
                        code,
                        span,
                        kind: "struct",
                        fields,
                        class: None,
                        comment: declaration_comment(code, span.start as usize),
                        return_type: None,
                    },
                ),
                AstNode::Class {
                    name,
                    members,
                    span,
                    ..
                } => {
                    let fields = members
                        .into_iter()
                        .filter_map(|member| match member {
                            ClassMember::Field { name, span, .. } => {
                                // The outline can absorb a following modifier.
                                let rest = code.get(span.start as usize..)?.lines().next()?;
                                let type_name = rest
                                    .split_once(':')
                                    .map(|(_, t)| {
                                        t.split(';').next().unwrap_or(t).trim().to_owned()
                                    })
                                    .filter(|t| !t.is_empty());
                                Some(Param {
                                    name,
                                    type_name,
                                    span,
                                })
                            }
                            _ => None,
                        })
                        .collect();
                    let comment = declaration_comment(code, span.start as usize);
                    let methods = builtin_catalog::class_methods(code, span, &name);
                    (
                        name,
                        Declaration {
                            file: file.clone(),
                            code,
                            span,
                            kind: "class",
                            fields,
                            class: Some(ManagedClass {
                                methods,
                                description: comment.clone().unwrap_or_default(),
                            }),
                            comment,
                            return_type: None,
                        },
                    )
                }
                _ => continue,
            };
            if let Some(extra) = impls.remove(&name) {
                let class = decl.class.get_or_insert_with(|| ManagedClass {
                    methods: BTreeMap::new(),
                    description: decl.comment.clone().unwrap_or_default(),
                });
                class.methods.extend(extra);
            }
            out.entry(name).or_insert(decl);
        }
    }
    INDEXES.entry(key).or_insert(Arc::new(out)).clone()
}

/// Members of an `impl` block. A leading `self` marks an instance method.
fn impl_methods(target: &str, inner: &str) -> BTreeMap<String, ManagedMethod> {
    let body = inner
        .trim()
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or(inner);
    let mut out = BTreeMap::new();
    for node in ast::parse(body).nodes {
        let AstNode::Function {
            name,
            mut params,
            return_type,
            ..
        } = node
        else {
            continue;
        };
        let instance = params.first().is_some_and(|p| p.name == "self");
        if instance {
            params.remove(0);
        }
        let args = params
            .iter()
            .map(|p| match &p.type_name {
                Some(ty) => format!("{}: {ty}", p.name),
                None => p.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let rt = return_type.as_deref().unwrap_or("void");
        let rt = if rt == "Self" { target } else { rt };
        let prefix = if instance { "" } else { "static " };
        out.insert(
            name.clone(),
            ManagedMethod {
                signature: format!("{prefix}{rt} {name}({args})"),
                name,
                params,
                return_type: return_type.map(|rt| if rt == "Self" { target.into() } else { rt }),
                is_static: !instance,
            },
        );
    }
    out
}

/// Managed class members, including bundled records with `impl` blocks that
/// the summary catalogue leaves out.
pub fn class_of(module: &str, name: &str) -> Option<&'static ManagedClass> {
    let lib = builtin_catalog::get(module)?;
    if let Some(class) = lib.classes.get(name) {
        return Some(class);
    }
    if canonical(module) != "time" || !lib.symbols.contains_key(name) {
        return None;
    }
    let key = (canonical(module).to_owned(), name.to_owned());
    if let Some(found) = CLASSES.get(&key) {
        return *found;
    }
    let declarations = index(module);
    let class = declarations
        .get(name)
        .and_then(|decl| decl.class.as_ref())
        .filter(|class| !class.methods.is_empty())
        // Each bundled class is interned at most once for the server's life.
        .map(|class| &*Box::leak(Box::new(class.clone())));
    *CLASSES.entry(key).or_insert(class)
}

pub fn class_name(module: &str, class: &ManagedClass) -> Option<String> {
    let lib = builtin_catalog::get(module)?;
    if let Some((name, _)) = lib
        .classes
        .iter()
        .find(|(_, candidate)| std::ptr::eq(*candidate, class))
    {
        return Some(name.clone());
    }
    let owner = canonical(module);
    CLASSES.iter().find_map(|entry| {
        (entry.key().0 == owner && entry.value().is_some_and(|c| std::ptr::eq(c, class)))
            .then(|| entry.key().1.clone())
    })
}

/// Contiguous `///` or `//` lines directly above a declaration.
pub fn declaration_comment(code: &str, offset: usize) -> Option<String> {
    let offset = offset.min(code.len());
    let line_start = code[..offset].rfind('\n').map_or(0, |i| i + 1);
    let mut lines = Vec::new();
    for line in code[..line_start].lines().rev() {
        let line = line.trim();
        if lines.is_empty() && (line.starts_with("#[") || line.starts_with("@deprecated")) {
            continue;
        }
        let Some(text) = line.strip_prefix("//") else {
            break;
        };
        let text = text.strip_prefix('/').unwrap_or(text).trim();
        if text.is_empty() || text.chars().all(|c| matches!(c, '-' | '=' | '*' | '/')) {
            if lines.is_empty() {
                return None;
            }
            break;
        }
        if lines.len() == 12 {
            break;
        }
        lines.push(text.to_owned());
    }
    if lines.is_empty() {
        return None;
    }
    lines.reverse();
    Some(lines.join("\n"))
}

/// Materialize an embedded library source so an editor can open it.
pub fn cached_source(file: &str) -> Option<PathBuf> {
    let code = builtin_catalog::source_text(file)?;
    let root = std::env::var_os("MIKASA_PATH")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .map(|p| p.join("cache").join("lsp-std"))
        .unwrap_or_else(|| std::env::temp_dir().join("mikasa-lsp-std"));
    let path = root.join(file);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(code) {
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, code).ok()?;
    }
    Some(path)
}

struct Guide {
    route: &'static str,
    text: &'static str,
}

macro_rules! guide {
    ($route:literal, $file:literal) => {
        Guide {
            route: $route,
            text: include_str!(concat!("../../../docs/en/", $file, ".md")),
        }
    };
}

fn guides(module: &str) -> Vec<Guide> {
    match module {
        "@tcp" => return vec![guide!("tcp", "native_services_tcp")],
        "@udp" => return vec![guide!("udp", "native_services_udp")],
        "@json_native" => return vec![guide!("native-json-documents", "native-json-documents")],
        "@toml" => return vec![guide!("native-toml-documents", "native-toml-documents")],
        "@kson" => return vec![guide!("native-kson-documents", "native-kson-documents")],
        "@xml" => return vec![guide!("native-xml-documents", "native-xml-documents")],
        _ => {}
    }
    match canonical(module) {
        "native_buffer" => vec![guide!("native-buffer", "native_services_buffer")],
        "native_io" => vec![
            guide!("native-io", "native_services_io"),
            guide!("native-fs-classes", "native-fs-classes"),
        ],
        "fs" => vec![
            guide!("native-fs-classes", "native-fs-classes"),
            guide!("native-io", "native_services_io"),
            guide!("files", "portable-files"),
        ],
        "time" => vec![guide!("native-time", "native-time")],
        "native_js" => vec![guide!("native-js", "native-js")],
        "native_ai" => vec![guide!("native-ai", "native-ai")],
        "native_quic" => vec![
            guide!("native-quic-classes", "native-quic-classes"),
            guide!("quic", "native_services_quic"),
        ],
        "native_mqtt" => vec![guide!("mqtt", "native_services_mqtt")],
        "native_ws" => vec![guide!("ws", "native_services_ws")],
        "native_pubsub" => vec![guide!("pubsub", "native_services_pubsub")],
        "native_events" => vec![guide!("native-events", "native-events")],
        "native_tasks" => vec![guide!("async", "native_services_tasks")],
        "tcp" | "native_tcp" => vec![guide!("tcp", "native_services_tcp")],
        "udp" | "native_udp" => vec![guide!("udp", "native_services_udp")],
        "native_tls" => vec![
            guide!("native-tls-classes", "native-tls-classes"),
            guide!("tls", "native_services_tls"),
        ],
        "native_http" => vec![
            guide!("native-http-classes", "native-http-classes"),
            guide!("native-http", "native_services_http"),
        ],
        "http_guarded" => vec![guide!("http-guarded", "astra-guarded-http")],
        "native_net" => vec![guide!("native-net", "native_services_net")],
        "native_container" => vec![guide!("container", "native-container")],
        "native_path" => vec![guide!("native-path", "native-path")],
        "native_shared_int" => vec![guide!("native-shared-int", "native-shared-int")],
        "native_system" => vec![
            guide!("native-system", "native_services_system"),
            guide!("system-platform-classes", "system-platform-classes"),
        ],
        "native_cpu" => vec![guide!("native-cpu", "native-cpu")],
        "native_c" => vec![guide!("native-c-ffi", "native-c-ffi")],
        "native_gpu" => vec![guide!("native-gpu", "native_services_gpu")],
        "native_schema" => vec![guide!("native-schema", "native-schema")],
        "native_effect" => vec![guide!("native-effect", "native-effect")],
        "native_pdf" => vec![guide!("native-pdf", "native-pdf")],
        "native_browser" => vec![guide!("native-browser", "native-browser")],
        "native_image" => vec![guide!("native-image", "native-image")],
        "native_process" => vec![guide!("native-process", "native-process")],
        "native_terminal" => vec![guide!("native-terminal", "native-terminal")],
        "native_uikit" => vec![guide!("native-uikit", "native-uikit")],
        "native_data" => vec![guide!("native-data", "native_services_data")],
        "native_zlib_fast" => vec![guide!("zlib-fast", "native_services_zlib_fast")],
        "native_zip" => vec![guide!("zip", "native_services_zip")],
        "native_math" => vec![guide!("native-math", "native-math")],
        "native_formats" => vec![
            guide!("native-easy-formats", "native-easy-formats"),
            guide!("native-formats", "native-formats"),
        ],
        "json" | "json_native" => vec![
            guide!("native-json-documents", "native-json-documents"),
            guide!("native-easy-formats", "native-easy-formats"),
        ],
        "toml" => vec![guide!("native-toml-documents", "native-toml-documents")],
        "kson" => vec![guide!("native-kson-documents", "native-kson-documents")],
        "xml" => vec![guide!("native-xml-documents", "native-xml-documents")],
        "native_reflect" | "reflect" => vec![guide!("native-reflect", "native_reflect")],
        "sync" | "atomic" => vec![guide!("concurrency", "concurrency")],
        _ => vec![],
    }
}

fn curated(name: &str) -> Option<&'static str> {
    Some(match name {
        "Buffer" => "Managed binary storage. `Buffer::alloc` creates zeroed bytes, `Buffer::from` copies UTF-8 text and `Buffer::from_bytes` copies a `Vec<int>` (0..255). Release it with `free()`.",
        "Fs" => "Filesystem operations on host paths: read, write, append, copy, rename, remove and inspect files and directories.",
        "File" => "Managed streaming file handle for reading, writing and seeking binary `Buffer` data. Call `close()` once for each opened file.",
        "FileInfo" => "Filesystem metadata from `Fs::stat`: status `code`, `kind`, `size` and `modified_ns`.",
        "Process" => "Completed subprocess result: exit status and captured output.",
        "SystemTime" => "Wall-clock time stored as Unix nanoseconds. Use `SystemTime::now()` and `.since_epoch()`.",
        "Instant" => "Monotonic clock reading. Use `Instant::now()` and `.elapsed()`.",
        "Duration" => "Nonnegative length of time stored in nanoseconds.",
        "env_get_into" => "Reads environment variable `key` into `data` and returns the value's byte length, or a negative status.",
        "env_set_text" => "Sets environment variable `key` in this execution's environment overlay. Returns 0 on success.",
        "stdout_write_from" => "Writes the contents of `data` to standard output and returns the byte count.",
        "stdin_read_into" => "Reads standard input into `data` and returns the number of bytes read.",
        "write_file_buffer" => "Writes the contents of `data` to the file at `path`.",
        "file_open_path" => "Opens `path` with the given flags and returns a positive file handle or a negative status.",
        "file_read_into" => "Reads from an open file handle into `data` and returns the bytes read.",
        "file_write_from" => "Writes `data` to an open file handle and returns the bytes written.",
        _ => return None,
    })
}

fn clean_links(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        if let Some(close) = tail.find("](") {
            if !tail[..close].contains('[') {
                if let Some(end) = tail[close + 2..].find(')') {
                    out.push_str(&tail[..close]);
                    rest = &tail[close + 3 + end..];
                    continue;
                }
            }
        }
        out.push('[');
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn word_positions<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(word).filter_map(move |(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        (!before.is_some_and(is_ident) && !after.is_some_and(is_ident)).then_some(at)
    })
}

/// Paragraphs outside code fences, with the heading they belong to.
fn paragraphs(text: &str) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    let mut heading = "";
    let mut current = String::new();
    let mut fenced = false;
    let flush = |heading, current: &mut String, out: &mut Vec<_>| {
        if !current.is_empty() {
            out.push((heading, std::mem::take(current)));
        }
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            flush(heading, &mut current, &mut out);
            continue;
        }
        if fenced {
            continue;
        }
        if trimmed.starts_with('#') {
            flush(heading, &mut current, &mut out);
            heading = trimmed.trim_start_matches('#').trim();
        } else if trimmed.is_empty() {
            flush(heading, &mut current, &mut out);
        } else if trimmed.starts_with('|') || trimmed.starts_with("- ") {
            flush(heading, &mut current, &mut out);
            out.push((heading, trimmed.to_owned()));
        } else if !trimmed.starts_with("[Portugu") {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(trimmed);
        }
    }
    flush(heading, &mut current, &mut out);
    out
}

fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'.' && bytes.get(i + 1) == Some(&b' ') {
            out.push(text[start..=i].trim());
            start = i + 2;
        }
    }
    if start < text.len() {
        out.push(text[start..].trim());
    }
    out
}

/// One entry from a guide table row or bullet that documents `name`.
fn entry_note(line: &str, owner: Option<&str>, name: &str) -> Option<String> {
    let (subject, meaning) = if let Some(row) = line.strip_prefix('|') {
        let cells: Vec<_> = row
            .trim_end_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() < 2 {
            return None;
        }
        let at = cells[..cells.len() - 1].iter().position(|cell| {
            word_positions(cell, name).any(|i| {
                let before = cell[..i].trim_start();
                before.is_empty()
                    || before.ends_with('`')
                    || before.ends_with("::")
                    || before.ends_with('.')
                    || before.ends_with(", ")
                    || before.ends_with(',')
            })
        })?;
        (cells[at], *cells.last()?)
    } else if let Some(bullet) = line.strip_prefix("- ") {
        if let Some(bold) = bullet.strip_prefix("**") {
            let (subject, meaning) = bold.split_once("**")?;
            (subject, meaning.trim())
        } else {
            let (subject, meaning) = bullet.split_once("`: ")?;
            (subject, meaning.trim())
        }
    } else {
        return None;
    };
    let at = word_positions(subject, name).next()?;
    let prefix = &subject[..at];
    if let Some(qualified) = prefix.strip_suffix("::") {
        let ty = qualified
            .rsplit(|c: char| !is_ident(c))
            .next()
            .unwrap_or("");
        if owner != Some(ty) {
            return None;
        }
    }
    if prefix.ends_with('.') && owner.is_none() {
        return None;
    }
    let meaning = meaning.trim();
    if meaning.len() < 4
        || matches!(
            meaning,
            "Unit" | "int" | "bool" | "void" | "---" | "none" | "String"
        )
    {
        return None;
    }
    Some(clean_links(meaning))
}

type Notes = Arc<Vec<(String, String)>>;
static PARAGRAPHS: Lazy<DashMap<&'static str, Notes>> = Lazy::new(DashMap::new);

fn guide_paragraphs(guide: &Guide) -> Notes {
    PARAGRAPHS
        .entry(guide.route)
        .or_insert_with(|| {
            Arc::new(
                paragraphs(guide.text)
                    .into_iter()
                    .map(|(h, p)| (h.to_owned(), p))
                    .collect(),
            )
        })
        .clone()
}

fn describes(text: &str) -> bool {
    text.len() >= 20 && !text.starts_with('|') && !text.starts_with("- ")
}

fn excerpt(text: &str, name: &str) -> Option<String> {
    let parts = sentences(text);
    let at = parts
        .iter()
        .position(|s| word_positions(s, name).next().is_some())?;
    let mut out = parts[at].to_owned();
    for next in &parts[at + 1..] {
        if out.len() + next.len() > 320 {
            break;
        }
        out.push(' ');
        out.push_str(next);
    }
    (out.len() >= 25).then(|| clean_links(&out))
}

pub fn note(module: &str, name: &str) -> Option<String> {
    if matches!(
        canonical(module),
        "native_buffer" | "native_io" | "fs" | "time"
    ) {
        if let Some(text) = curated(name) {
            return Some(text.to_owned());
        }
    }
    for guide in guides(module) {
        let paras = guide_paragraphs(&guide);
        // A section titled after this symbol explains it.
        if name.chars().next().is_some_and(char::is_uppercase) {
            if let Some((_, text)) = paras.iter().find(|(heading, text)| {
                let heading = heading.trim_matches('`');
                (heading == name || heading.ends_with(&format!(" {name}"))) && describes(text)
            }) {
                if let Some(found) = excerpt(text, name).or_else(|| {
                    let first: Vec<_> = sentences(text).into_iter().take(2).collect();
                    Some(clean_links(&first.join(" ")))
                }) {
                    return Some(found);
                }
            }
        }
        for (_, line) in paras.iter() {
            if line.starts_with("- **") {
                if let Some(found) = entry_note(line, None, name) {
                    return Some(found);
                }
            }
        }
        for (_, line) in paras.iter() {
            if let Some(found) = entry_note(line, None, name) {
                if found.len() > 12 {
                    return Some(found);
                }
                return Some(format!("Result: {found}"));
            }
        }
    }
    None
}

pub fn method_note(module: &str, class: &str, method: &str) -> Option<String> {
    let qualified = format!("{class}::{method}");
    for guide in guides(module) {
        let paras = guide_paragraphs(&guide);
        let mut fallback = None;
        for (heading, line) in paras.iter() {
            let Some(found) = entry_note(line, Some(class), method) else {
                continue;
            };
            let heading_word = heading.trim_matches('`');
            if line.contains(&qualified) || word_positions(heading_word, class).next().is_some() {
                return Some(found);
            }
            // Unscoped bullets in a single-class guide.
            if line.starts_with("- ") && fallback.is_none() && heading_word == "Methods" {
                fallback = Some(found);
                continue;
            }
            if fallback.is_none()
                && line.starts_with('|')
                && line
                    .trim_start_matches('|')
                    .trim_start()
                    .split('(')
                    .next()
                    .is_some_and(|s| s.trim_matches('`').contains('.'))
            {
                let receiver = line
                    .trim_start_matches('|')
                    .trim_start()
                    .trim_start_matches('`')
                    .split('.')
                    .next()
                    .unwrap_or("");
                if receiver.len() >= 3 && class.to_lowercase().contains(receiver) {
                    fallback = Some(found);
                }
            }
        }
        if fallback.is_some() {
            return fallback;
        }
        // FileInfo.is_file style: whole row documents the group's methods.
        for (_, line) in paras.iter() {
            if line.starts_with('|') && line.contains(&format!("`{class}")) {
                continue;
            }
            if !line.starts_with('|') {
                continue;
            }
            let first = line.trim_start_matches('|').split('|').next().unwrap_or("");
            let first = first.trim().trim_matches('`');
            if let Some((receiver, _)) = first.split_once('.') {
                if receiver.len() >= 3
                    && class.to_lowercase().contains(&receiver.to_lowercase())
                    && word_positions(first, method).next().is_some()
                {
                    let last = line.trim_end_matches('|').rsplit('|').next()?.trim();
                    return Some(clean_links(last));
                }
            }
        }
    }
    None
}

pub fn module_summary(module: &str) -> Option<String> {
    let guide = guides(module).into_iter().next()?;
    let paras = guide_paragraphs(&guide);
    paras
        .iter()
        .find(|(_, text)| describes(text))
        .map(|(_, text)| {
            let mut out = String::new();
            for sentence in sentences(text) {
                if !out.is_empty() && out.len() + sentence.len() > 320 {
                    break;
                }
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(sentence);
            }
            clean_links(&out)
        })
}

pub fn reference(module: &str) -> String {
    let base = builtin_catalog::documentation(module);
    match guides(module).into_iter().next() {
        Some(guide) => base.replace(
            "https://liy77.github.io/mikasa/docs/library-index/",
            &format!("https://liy77.github.io/mikasa/docs/{}/", guide.route),
        ),
        None => base,
    }
}

/// Fields a library type exposes; managed handles stay internal.
pub fn public_fields<'a>(module: &str, decl: &'a Declaration) -> Vec<&'a Param> {
    let managed = decl.kind == "class" && builtin_imports::is_service(canonical(module))
        || (decl.kind == "class" && canonical(module) == "fs");
    decl.fields
        .iter()
        .filter(|f| {
            !(managed && (f.name.starts_with("handle") || f.name == "marker"))
                && !f.name.starts_with('_')
        })
        .collect()
}

/// Outline of a library type's fields and methods for hover.
pub fn type_outline(module: &str, name: &str) -> Option<String> {
    let declarations = index(module);
    let decl = declarations.get(name)?;
    if decl.kind == "function" || decl.kind == "item" {
        return None;
    }
    let mut out = format!("{} {name} {{\n", decl.kind);
    for field in public_fields(module, decl) {
        out.push_str(&format!(
            "    {}: {}\n",
            field.name,
            field.type_name.as_deref().unwrap_or("?")
        ));
    }
    if let Some(class) = class_of(module, name).or(decl.class.as_ref()) {
        let mut count = 0;
        let total = class.methods.len();
        for is_static in [true, false] {
            for method in class.methods.values().filter(|m| m.is_static == is_static) {
                if method.name.starts_with("__") {
                    continue;
                }
                if count == 40 {
                    break;
                }
                out.push_str(&format!("    {}\n", method.signature));
                count += 1;
            }
        }
        if count == 40 && total > count {
            out.push_str(&format!("    // … {} more\n", total - count));
        }
    }
    out.push('}');
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_types_expose_members_and_notes() {
        assert!(type_outline("@buffer", "Buffer")
            .unwrap()
            .contains("alloc("));
        let time = class_of("@time", "SystemTime").unwrap();
        assert!(time.methods["now"].is_static);
        assert!(!time.methods["since_epoch"].is_static);
        assert!(method_note("@io", "Fs", "mkdir")
            .unwrap()
            .contains("parents"));
        assert!(method_note("@buffer", "Buffer", "valid").is_some());
        assert_eq!(
            declaration_comment("// The bytes.\npub func f() {}", 15).as_deref(),
            Some("The bytes.")
        );
    }
}
