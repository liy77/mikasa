//! Direct native counterparts of the legacy text, URL, filesystem and utility
//! libraries, and the lowering of `Vec<str>` they rely on.
//!
//! A vector of text becomes a `Vec<int>` of pinned text handles. Only the
//! operations rewritten here can read or write those handles; anything else
//! that would observe a handle as a number is refused.
use crate::native::Target;
use crate::native_contract::ast_walk::{
    self, any_in, bind, block, call, callee, ident, int, method, not,
};
use crate::native_contract::order;
use crate::native_contract::{
    NATIVE_BOOL_TEXT, NATIVE_FS_LIST, NATIVE_FS_NAMES_GET, NATIVE_FS_NAMES_LEN, NATIVE_FS_OP,
    NATIVE_FS_READ, NATIVE_FS_STATUS, NATIVE_HOST_OP, NATIVE_HOST_TEXT, NATIVE_INT_TEXT,
    NATIVE_TEXT_CUT, NATIVE_TEXT_JOIN_BYTES, NATIVE_TEXT_PACK, NATIVE_TEXT_UNPACK,
};
use mikasa_syntax::{
    ast::Span,
    expr::{AssignOp, BinOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, Type, UnOp},
    program::{parse_program, ClassMember, ImportKind, Item, Param, Program},
};
use std::collections::{HashMap, HashSet};

const SOURCE: &str = include_str!("../../../../std/library_native.mika");
/// The record behind the `(str, str)` of `split_once`.
pub(crate) const PAIR: &str = "__mk_pair";
const JSON_SOURCE: &str = include_str!("../../../../std/library_native_json.mika");
const PREFIX: &str = "__mk_";
/// The loader leaves this import for the functions it would otherwise merge.
pub(crate) const MARKER: &str = "<native library>";

/// `(module, export, implementation, returns a vector of text)`.
const EXPORTS: &[(&str, &str, &str, bool)] = &[
    ("std", "trim", "__mk_trim", false),
    ("std", "split", "__mk_split", true),
    ("std", "split_words", "__mk_words", true),
    ("std", "join", "__mk_std_join", false),
    ("std", "to_int", "__mk_std_to_int", false),
    ("std", "to_float", "__mk_std_to_float", false),
    ("std", "read_file", "__mk_std_read_file", false),
    ("std", "write_file", "__mk_std_write_file", false),
    ("std", "append_file", "__mk_std_append_file", false),
    ("std", "env", "__mk_std_env", false),
    ("std", "now_ms", "__mk_std_now_ms", false),
    ("std", "sleep_ms", "__mk_std_sleep_ms", false),
    ("std", "exit", "__mk_std_exit", false),
    ("std", "die", "__mk_std_die", false),
    ("std", "panic_if", "__mk_std_panic_if", false),
    ("std", "readln", "__mk_std_readln", false),
    ("std", "input", "__mk_std_input", false),
    ("std", "read_int", "__mk_std_read_int", false),
    ("std", "read_float", "__mk_std_read_float", false),
    ("std", "strip_prefix", "__mk_std_strip_prefix", false),
    ("std", "strip_suffix", "__mk_std_strip_suffix", false),
    ("std", "split_once", "__mk_std_split_once", false),
    ("std", "rand_int", "__mk_std_rand_int", false),
    ("std", "which", "__mk_std_which", false),
    ("std", "run", "__mk_std_run", false),
    ("std", "proc_spawn", "__mk_std_proc_spawn", false),
    ("std", "proc_write_line", "__mk_std_proc_write_line", false),
    ("std", "proc_try_stdout", "__mk_std_proc_try_stdout", false),
    ("std", "proc_try_stderr", "__mk_std_proc_try_stderr", false),
    ("std", "proc_alive", "__mk_std_proc_alive", false),
    ("std", "proc_kill", "__mk_std_proc_kill", false),
    ("std", "exists", "__mk_fs_exists", false),
    ("std", "is_file", "__mk_fs_is_file", false),
    ("std", "is_dir", "__mk_fs_is_dir", false),
    ("std", "list_dir", "__mk_std_list_dir", true),
    ("std", "args", "__mk_std_args", true),
    ("url", "encode", "__mk_url_encode", false),
    ("url", "encode_component", "__mk_url_encode", false),
    ("url", "decode", "__mk_url_decode", false),
    ("url", "query2", "__mk_url_query2", false),
    ("url", "join", "__mk_url_join", false),
    ("crypto", "base64_encode", "__mk_base64_encode", false),
    ("crypto", "base64_decode", "__mk_base64_decode", false),
    ("crypto", "hex_encode", "__mk_hex_encode", false),
    ("crypto", "hex_decode", "__mk_hex_decode", false),
    ("fs", "read", "__mk_fs_read", false),
    ("fs", "read_lines", "__mk_fs_read", false),
    ("fs", "write", "__mk_fs_write", false),
    ("fs", "append", "__mk_fs_append", false),
    ("fs", "exists", "__mk_fs_exists", false),
    ("fs", "is_file", "__mk_fs_is_file", false),
    ("fs", "is_dir", "__mk_fs_is_dir", false),
    ("fs", "mkdir", "__mk_fs_mkdir", false),
    ("fs", "remove_file", "__mk_fs_remove_file", false),
    ("fs", "remove_dir", "__mk_fs_remove_dir", false),
    ("fs", "copy", "__mk_fs_copy", false),
    ("fs", "rename", "__mk_fs_rename", false),
    ("fs", "size", "__mk_fs_size", false),
    ("fs", "list", "__mk_fs_list", true),
    ("grep", "grep", "__mk_grep", true),
    ("grep", "grep_select", "__mk_grep_select", true),
    ("awk", "awk", "__mk_awk", true),
    ("awk", "awk_field", "__mk_awk_field", false),
    ("fd", "fd", "__mk_fd", true),
    ("fd", "fd_all", "__mk_fd_all", true),
    ("du", "du", "__mk_du", false),
    ("jq", "jq", "__mk_jq", true),
    ("jq", "jq_raw", "__mk_jq_raw", true),
    ("json", "get", "__mk_json_get", false),
    ("json", "get_int", "__mk_json_get_int", false),
    ("json", "get_bool", "__mk_json_get_bool", false),
    ("json", "has", "__mk_json_has", false),
    ("json", "len", "__mk_json_len", false),
    ("json", "minify", "__mk_json_minify", false),
    ("json", "json_compact", "__mk_json_minify", false),
    ("json", "json_raw", "__mk_json_unquote", false),
];

const SEALED: &[(&str, &str)] = &[
    ("__mk_host_cut", NATIVE_TEXT_CUT),
    ("__mk_host_text", NATIVE_TEXT_JOIN_BYTES),
    ("__mk_host_pack", NATIVE_TEXT_PACK),
    ("__mk_host_unpack", NATIVE_TEXT_UNPACK),
    ("__mk_host_fs", NATIVE_FS_OP),
    ("__mk_host_read", NATIVE_FS_READ),
    ("__mk_host_status", NATIVE_FS_STATUS),
    ("__mk_host_list", NATIVE_FS_LIST),
    ("__mk_host_count", NATIVE_FS_NAMES_LEN),
    ("__mk_host_name", NATIVE_FS_NAMES_GET),
    ("__mk_host_op", NATIVE_HOST_OP),
    ("__mk_host_answer", NATIVE_HOST_TEXT),
    ("__mk_host_now_ms", "<native time now ms>"),
    ("__mk_host_sleep_ms", "<native time sleep ms>"),
    // The backends find these two by name, so no source may spell them.
    ("__mk_int_text", NATIVE_INT_TEXT),
    ("__mk_bool_text", NATIVE_BOOL_TEXT),
];

fn export(
    module: &str,
    name: &str,
) -> Option<&'static (&'static str, &'static str, &'static str, bool)> {
    EXPORTS.iter().find(|e| e.0 == module && e.1 == name)
}

/// Whether the loader should leave `name` of `module` for this linker.
pub(crate) fn provides(module: &str, name: &str) -> bool {
    export(module, name).is_some()
}

pub(crate) fn exports(module: &str) -> Vec<String> {
    EXPORTS
        .iter()
        .filter(|e| e.0 == module)
        .map(|e| e.1.to_owned())
        .collect()
}

/// The marker import for what a glob of `@std` brings. Such names give way
/// to declarations and to names imported one by one.
pub(crate) fn glob_marker(span: Span) -> Item {
    marker("std*", &exports("std"), span)
}

/// The marker import for exports the loader withheld.
pub(crate) fn marker(module: &str, names: &[String], span: Span) -> Item {
    Item::Import {
        kind: ImportKind::Items(names.iter().map(|n| format!("{module}::{n}")).collect()),
        path: MARKER.into(),
        span,
    }
}

fn error(at: Span, message: impl std::fmt::Display) -> String {
    format!("native text @ {}..{}: {message}", at.start, at.end)
}

fn function_name(item: &Item) -> Option<&str> {
    match item {
        Item::Function { name, .. } | Item::GenericFunction { name, .. } => Some(name),
        _ => None,
    }
}

/// Whether the loader left codecs of `@crypto` for this linker.
pub(super) fn has_codecs(program: &Program) -> bool {
    program.items.iter().any(|item| {
        matches!(item, Item::Import { kind: ImportKind::Items(names), path, .. }
            if path == MARKER && names.iter().any(|n| n.starts_with("crypto::")))
    })
}

/// What [`claim`] took out of the imports.
#[derive(Default, Clone)]
pub(super) struct Claimed {
    exports: Vec<(&'static str, &'static str, &'static str, bool)>,
    /// Exports of a glob import, bound only where the program calls them.
    globbed: Vec<(&'static str, &'static str, &'static str, bool)>,
    pub(super) json: bool,
}

/// Take the supported exports out of the imports before the other linkers run.
pub(super) fn claim(program: &mut Program, locked: bool) -> Result<Claimed, String> {
    let mut claimed = Claimed::default();
    let mut kept = Vec::with_capacity(program.items.len());
    for mut item in std::mem::take(&mut program.items) {
        let Item::Import {
            kind: ImportKind::Items(names),
            path,
            ..
        } = &mut item
        else {
            kept.push(item);
            continue;
        };
        let module = path.trim_matches(['\'', '"']).to_owned();
        let before = names.len();
        if module == MARKER {
            for entry in names.drain(..) {
                if let Some(name) = entry.strip_prefix("std*::") {
                    let found = export("std", name).ok_or("invalid native library import")?;
                    claimed.globbed.push(*found);
                    continue;
                }
                let found = entry
                    .split_once("::")
                    .and_then(|(module, name)| export(module, name))
                    .ok_or("invalid native library import")?;
                claimed.exports.push(*found);
            }
        } else if matches!(module.as_str(), "url" | "fs" | "json") {
            names.retain(|name| match export(&module, name) {
                Some(found) => {
                    claimed.exports.push(*found);
                    false
                }
                None => true,
            });
        }
        if names.len() == before || !names.is_empty() {
            kept.push(item);
        }
    }
    // The loader keeps the `@std` import beside the functions it merged.
    for item in &mut kept {
        if let Item::Import {
            kind: ImportKind::Items(names),
            path,
            ..
        } = item
        {
            if mikasa_syntax::ext::is_stdlib(path) {
                names.retain(|name| !claimed.exports.iter().any(|e| e.0 == "std" && e.1 == name));
            }
        }
    }
    if claimed.exports.iter().any(|e| e.0 == "std") {
        kept.retain(|item| {
            !matches!(item, Item::Import { kind: ImportKind::Items(names), path, .. }
                if names.is_empty() && mikasa_syntax::ext::is_stdlib(path))
        });
    }
    program.items = kept;
    let mut globbed = std::mem::take(&mut claimed.globbed);
    if !globbed.is_empty() {
        let mut called = HashSet::new();
        each_body(&program.items, &mut |body| {
            collect_calls(body, &mut called);
        });
        globbed.retain(|e| {
            called.contains(e.1)
                && !claimed.exports.iter().any(|other| other.1 == e.1)
                && !program.items.iter().any(|item| match item {
                    Item::Import {
                        kind: ImportKind::Items(names),
                        ..
                    } => names.iter().any(|n| n == e.1),
                    _ => function_name(item) == Some(e.1),
                })
        });
        claimed.exports.extend(globbed);
    }
    if claimed.exports.is_empty() {
        return Ok(claimed);
    }
    if locked {
        let module = claimed.exports[0].0;
        return Err(format!(
            "{module} bundled source is not supported by native source locks"
        ));
    }
    let mut seen = HashMap::new();
    for &(module, name, implementation, _) in &claimed.exports {
        if seen
            .insert(name, implementation)
            .is_some_and(|other| other != implementation)
        {
            return Err(format!(
                "{module} host library: `{name}` is imported from two libraries"
            ));
        }
        if program
            .items
            .iter()
            .any(|item| function_name(item) == Some(name))
        {
            return Err(format!(
                "{module} host library: cannot shadow import `{name}`"
            ));
        }
    }
    claimed.json = claimed.exports.iter().any(|e| matches!(e.0, "json" | "jq"));
    Ok(claimed)
}

fn parse(source: &str) -> Result<Vec<Item>, String> {
    let parsed = parse_program(source);
    if !parsed.errors.is_empty() {
        return Err(format!(
            "invalid bundled native library source: {:?}",
            parsed.errors
        ));
    }
    Ok(parsed.items)
}

fn is_probe(name: &str) -> bool {
    matches!(name, "__mk_json_found" | "__mk_json_missing")
}

pub(super) fn json_probes() -> Result<Vec<Item>, String> {
    let mut items = parse(JSON_SOURCE)?;
    items.retain(|item| function_name(item).is_some_and(is_probe));
    Ok(items)
}

/// Bind the claimed exports and lower vectors of text. Runs after the other linkers.
pub(super) fn link(
    program: &mut Program,
    claimed: Claimed,
    target: Target,
) -> Result<bool, String> {
    if claimed.exports.is_empty() {
        return Ok(false);
    }
    if let Some(name) = reserved(program) {
        return Err(format!("reserved function name `{name}`"));
    }
    if claimed.exports.iter().any(|e| e.1 == "split_once") {
        // The pair it returns needs the broader lowering of values.
        return Err(format!("{NEEDS_VALUES} `split_once`"));
    }
    add(program, claimed, target, true)?;
    Ok(true)
}

/// A refusal that only [`lower_values`] can lift.
pub(super) const NEEDS_VALUES: &str = "native value lowering is needed for";

fn collect_calls(body: &Block, out: &mut HashSet<String>) {
    fn walk(e: &Expr, out: &mut HashSet<String>) {
        if let Some(name) = callee(e) {
            out.insert(name.to_owned());
        }
        ast_walk::children(e, &mut |child| walk(child, out));
    }
    ast_walk::block_children(body, &mut |e| walk(e, out));
}

fn bundled(claimed: &Claimed) -> Result<Vec<Item>, String> {
    let mut library = parse(SOURCE)?;
    library.extend(parse(
        "func str __mk_std_join(parts: Vec<int>, separator: str) { return __mk_join(&parts, separator) }",
    )?);
    if claimed.json {
        library.extend(parse(JSON_SOURCE)?);
        library.retain(|item| !function_name(item).is_some_and(is_probe));
    }
    Ok(library)
}

/// Whether a program that reaches `name` uses the host runtime.
fn uses_host(library: &[Item], name: &str) -> bool {
    reach(library.to_vec(), vec![name.to_owned()]).is_ok_and(|items| {
        items
            .iter()
            .any(|item| function_name(item) == Some("__mk_host_op"))
    })
}

/// The last attempt for a refused program: lower every builtin method and
/// value form this module knows. `hosted` programs run beside the service
/// gateway, where the host runtime is unavailable.
pub(super) fn lower_values(
    program: &mut Program,
    claimed: Claimed,
    target: Target,
    hosted: bool,
) -> Result<(), String> {
    if let Some(name) = reserved(program) {
        return Err(format!("reserved function name `{name}`"));
    }
    let mut library = bundled(&claimed)?;
    if claimed.json {
        super::json::follow(program, &mut library)?;
    }
    if hosted {
        // Failures beside the gateway stop the way the other libraries do.
        library.retain(|item| function_name(item) != Some("__mk_std_stop"));
        library.extend(parse(
            "func void __mk_std_stop(reason: str) { __mk_fail(reason) }",
        )?);
    }
    let mut imports = Vec::new();
    for &(_, name, implementation, texts) in &claimed.exports {
        if hosted && uses_host(&library, implementation) {
            return Err(format!(
                "`{name}` of @std cannot run beside the native service gateway"
            ));
        }
        imports.push(crate::native_contract::values::Import {
            name,
            target: implementation,
            texts,
            takes_texts: match implementation {
                "__mk_std_join" => Some(0),
                "__mk_std_proc_spawn" => Some(1),
                _ => None,
            },
        });
    }
    let mut roots = crate::native_contract::values::lower(program, &mut library, &imports, hosted)?;
    roots.push("__mk_int_text".into());
    roots.push("__mk_bool_text".into());
    let mut chosen = reach(library, roots)?;
    if hosted
        && chosen
            .iter()
            .any(|item| function_name(item) == Some("__mk_host_op"))
    {
        return Err("host operations cannot run beside the native service gateway".into());
    }
    seal(&mut chosen, target)?;
    seal(&mut program.items, target)?;
    program.items.extend(chosen);
    Ok(())
}

fn reserved(program: &Program) -> Option<&str> {
    program
        .items
        .iter()
        .filter_map(function_name)
        .find(|name| name.starts_with(PREFIX) && !is_probe(name))
}

/// Whether [`lower_values`] is worth a try.
pub(super) fn may_lower_values(program: &Program) -> bool {
    reserved(program).is_none()
        && !program
            .items
            .iter()
            .any(|item| function_name(item).is_some_and(|n| n.starts_with("__mkv")))
}

/// Whether [`extend`] could accept a program the other paths refused.
pub(super) fn may_extend(program: &Program) -> bool {
    reserved(program).is_none()
        && (declares_text_vectors(program)
            || uses_method(program, &|m| {
                m == "to_string" || TEXT_METHODS.iter().any(|t| t.0 == m)
            }))
}

/// Lower the text operations of a refused program. True when it declares
/// vectors of text, so the new diagnostic describes it better.
pub(super) fn extend(program: &mut Program, target: Target) -> Result<bool, String> {
    let vectors = declares_text_vectors(program);
    let methods = vectors
        || uses_method(program, &|m| {
            TEXT_METHODS.iter().any(|t| {
                t.0 == m
                    && !matches!(
                        m,
                        "contains" | "is_empty" | "count" | "find" | "slice" | "replace"
                    )
            })
        });
    add(program, Claimed::default(), target, methods)?;
    Ok(vectors)
}

/// Lower every text operation, for programs of the extended lowering.
pub(super) fn extend_fully(program: &mut Program, target: Target) -> Result<(), String> {
    if let Some(name) = reserved(program) {
        return Err(format!("reserved function name `{name}`"));
    }
    add(program, Claimed::default(), target, true)
}

fn add(
    program: &mut Program,
    claimed: Claimed,
    target: Target,
    vectors: bool,
) -> Result<(), String> {
    let mut imports = HashMap::new();
    for &(_, name, implementation, _) in &claimed.exports {
        imports.insert(name.to_owned(), implementation);
    }
    let scalars = uses_method(program, &|m| m == "to_string");
    let mut library = bundled(&claimed)?;
    if claimed.json {
        super::json::follow(program, &mut library)?;
    }
    let mut roots: Vec<String> = imports.values().map(|s| (*s).to_owned()).collect();
    if scalars {
        roots.push("__mk_int_text".into());
        roots.push("__mk_bool_text".into());
    }
    if vectors {
        let mut lower = Lower::new(program, &library, &claimed, imports);
        lower.program(program)?;
        roots.extend(lower.used);
    }
    let mut chosen = reach(library, roots)?;
    seal(&mut chosen, target)?;
    program.items.extend(chosen);
    Ok(())
}

fn each_body(items: &[Item], visit: &mut dyn FnMut(&Block)) {
    for item in items {
        match item {
            Item::Function { body, .. } | Item::GenericFunction { body, .. } => visit(body),
            Item::Impl { items, .. } => each_body(items, visit),
            Item::Class { members, .. } => {
                for member in members {
                    if let ClassMember::Constructor { body, .. }
                    | ClassMember::Method { body, .. } = member
                    {
                        visit(body);
                    }
                }
            }
            Item::Stmt(stmt) => visit(&block(vec![stmt.clone()], stmt.span())),
            _ => {}
        }
    }
}

fn uses_method(program: &Program, test: &dyn Fn(&str) -> bool) -> bool {
    let mut found = false;
    each_body(&program.items, &mut |body| {
        found = found || any_in(body, &|e| method_call(e).is_some_and(|(_, m, _)| test(m)));
    });
    found
}

fn declares_text_vectors(program: &Program) -> bool {
    program.items.iter().any(|item| match item {
        Item::Function {
            params,
            return_type,
            body,
            ..
        } => {
            if return_type.as_ref().is_some_and(is_texts)
                || params
                    .iter()
                    .any(|p| p.ty.as_ref().is_some_and(|t| is_texts(t) || texts_ref(t).is_some()))
            {
                return true;
            }
            let mut found = false;
            let mut copy = body.clone();
            let _ = ast_walk::each_stmt_mut(&mut copy, &mut |stmt| {
                if let Stmt::Let { ty, value, .. } = stmt {
                    found |= ty.as_ref().is_some_and(is_texts)
                        || value.as_ref().is_some_and(|v| {
                            matches!(&v.kind, E::Array(items)
                                if items.first().is_some_and(|i| matches!(i.kind, E::Literal(Literal::Str(_)))))
                        });
                }
                Ok(())
            });
            found
        }
        _ => false,
    })
}

/// The functions reachable from `roots`, in source order.
fn reach(mut library: Vec<Item>, mut roots: Vec<String>) -> Result<Vec<Item>, String> {
    let mut seen = HashSet::new();
    while let Some(name) = roots.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if name == "__mk_lower" || name == "__mk_upper" {
            let upper = name == "__mk_upper";
            library.extend(parse(&case_source(upper))?);
        }
        let body = library.iter().find_map(|item| match item {
            Item::Function { name: n, body, .. } if *n == name => Some(body),
            _ => None,
        });
        let body = body.ok_or_else(|| format!("missing bundled native function `{name}`"))?;
        let mut copy = body.clone();
        ast_walk::rewrite_block(&mut copy, &mut |e| {
            if let Some(next) = callee(e).filter(|n| n.starts_with(PREFIX)) {
                roots.push(next.to_owned());
            }
            Ok(())
        })?;
    }
    library.retain(|item| function_name(item).is_some_and(|n| seen.contains(n)));
    Ok(library)
}

fn seal(items: &mut [Item], target: Target) -> Result<(), String> {
    for item in items {
        let Item::Function { name, body, .. } = item else {
            continue;
        };
        if name == "__mk_host_windows" {
            if let Some(Stmt::Return {
                value: Some(value), ..
            }) = body.stmts.last_mut()
            {
                value.kind = E::Literal(Literal::Bool(target == Target::WindowsX64));
            }
        }
        let rename = |name: &mut String| {
            if let Some((_, sealed)) = SEALED.iter().find(|(open, _)| open == name) {
                *name = (*sealed).into();
            }
        };
        if !name.starts_with("__mk_host_") {
            rename(name);
        }
        ast_walk::rewrite_block(body, &mut |e| {
            if let E::Call { callee, .. } = &mut e.kind {
                if let E::Ident(called) = &mut callee.kind {
                    rename(called);
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

// ---------------------------------------------------------------- case mapping

/// Unicode case mapping generated from the tables of the compiler's own
/// standard library, so both backends fold the same characters.
fn case_source(upper: bool) -> String {
    let map = |c: char| -> Vec<char> {
        if upper {
            c.to_uppercase().collect()
        } else {
            c.to_lowercase().collect()
        }
    };
    // (first, last, stride, delta)
    let mut runs: Vec<(i64, i64, i64, i64)> = Vec::new();
    let mut special = String::new();
    for c in (128..=0x10ffff).filter_map(char::from_u32) {
        let mapped = map(c);
        if mapped == [c] {
            continue;
        }
        let code = c as i64;
        if let [one] = mapped.as_slice() {
            let delta = *one as i64 - code;
            if let Some(run) = runs.last_mut() {
                let gap = code - run.1;
                if run.3 == delta && (gap == run.2 || (run.0 == run.1 && gap <= 2)) {
                    run.1 = code;
                    run.2 = gap;
                    continue;
                }
            }
            runs.push((code, code, 1, delta));
        } else {
            let mut bytes = Vec::new();
            for m in mapped {
                let mut buffer = [0; 4];
                bytes.extend(
                    m.encode_utf8(&mut buffer)
                        .bytes()
                        .map(|b| format!("out.push({b})")),
                );
            }
            special.push_str(&format!(
                "    if code == {code} {{\n        {}\n        return out\n    }}\n",
                bytes.join("\n        ")
            ));
        }
    }
    let tag = if upper { "upper" } else { "lower" };
    let mut source = String::new();
    let mut dispatch = String::new();
    for (n, chunk) in runs.chunks(24).enumerate() {
        source.push_str(&format!("func int __mk_{tag}_{n}(code: int) {{\n"));
        for (first, last, stride, delta) in chunk {
            let test = if first == last {
                format!("code == {first}")
            } else if *stride == 1 {
                format!("code >= {first} && code <= {last}")
            } else {
                format!("code >= {first} && code <= {last} && (code - {first}) % 2 == 0")
            };
            let delta = if *delta < 0 {
                format!("0 - {}", -delta)
            } else {
                delta.to_string()
            };
            source.push_str(&format!("    if {test} {{ return code + ({delta}) }}\n"));
        }
        source.push_str("    return code\n}\n");
        dispatch.push_str(&format!(
            "    if code <= {} {{ return __mk_{tag}_{n}(code) }}\n",
            chunk[chunk.len() - 1].1
        ));
    }
    let (low, high, shift) = if upper {
        (97, 122, "0 - 32")
    } else {
        (65, 90, "32")
    };
    // Capital sigma ends a word as a final sigma.
    let sigma = if upper {
        String::new()
    } else {
        source.push_str(
            "func bool __mk_cased(code: int) {\n    if code < 128 { return (code >= 65 && code <= 90) || (code >= 97 && code <= 122) }\n    return __mk_lower_map(code) != code || (code >= 945 && code <= 969) || (code >= 1072 && code <= 1119) || (code >= 223 && code <= 255 && code != 247)\n}\n",
        );
        "        if code == 931 && before && (at + width == size || !__mk_cased(__mk_scalar(text, at + width))) { mapped = 962 }\n".into()
    };
    let track = if upper {
        ""
    } else {
        "        before = __mk_cased(code)\n"
    };
    let init = if upper {
        ""
    } else {
        "    mut before = false\n"
    };
    source.push_str(&format!(
        r#"func int __mk_{tag}_map(code: int) {{
    if code < 128 {{
        if code >= {low} && code <= {high} {{ return code + ({shift}) }}
        return code
    }}
{dispatch}    return code
}}

func Vec<int> __mk_{tag}_special(code: int) {{
    mut out: Vec<int> = []
{special}    return out
}}

func str __mk_{tag}(text: str) {{
    mut out: Vec<int> = []
    size = text.byte_len()
    mut at = 0
{init}    while at < size {{
        lead = text.byte_at(at)
        if lead < 128 {{
            out.push(__mk_{tag}_map(lead))
{ascii_track}            at += 1
            continue
        }}
        width = __mk_width(lead)
        code = __mk_scalar(text, at)
        mut mapped = __mk_{tag}_map(code)
{sigma}{track}        if mapped != code {{
            __mk_encode(&mut out, mapped)
        }} else {{
            extra = __mk_{tag}_special(code)
            if extra.len() == 0 {{
                for i in 0..width {{ out.push(text.byte_at(at + i)) }}
            }}
            for i in 0..extra.len() {{ out.push(extra[i]) }}
        }}
        at += width
    }}
    return __mk_host_text(out)
}}
"#,
        ascii_track = if upper {
            ""
        } else {
            "            before = __mk_cased(lead)\n"
        }
    ));
    source
}

// ---------------------------------------------------------------- lowering

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Text,
    Texts,
    Other,
}

fn is_texts(ty: &Type) -> bool {
    matches!(ty, Type::Vec(item) if **item == Type::Str)
}

/// `Some(exclusive)` for a reference to a vector of text.
fn texts_ref(ty: &Type) -> Option<bool> {
    let Type::Named(name, args) = ty else {
        return None;
    };
    let rest = name.strip_prefix('&')?.trim_start();
    let (exclusive, rest) = match rest.strip_prefix("mut ") {
        Some(rest) => (true, rest.trim_start()),
        None => (false, rest),
    };
    let inner = if rest == "Vec" {
        matches!(args.as_slice(), [Type::Str])
    } else {
        matches!(
            rest.replace(' ', "").as_str(),
            "Vec<str>" | "Vec<String>" | "Vec<string>"
        )
    };
    inner.then_some(exclusive)
}

fn is_text(ty: &Type) -> bool {
    match ty {
        Type::Str => true,
        Type::Named(name, args) if args.is_empty() => {
            matches!(name.as_str(), "&str" | "&String" | "String" | "string")
        }
        _ => false,
    }
}

fn kind_of(ty: &Type) -> Kind {
    if is_texts(ty) || texts_ref(ty).is_some() {
        Kind::Texts
    } else if is_text(ty) {
        Kind::Text
    } else {
        Kind::Other
    }
}

fn handles() -> Type {
    Type::Vec(Box::new(Type::Int))
}

fn erase(ty: &mut Type) {
    if is_texts(ty) {
        *ty = handles();
    } else if let Some(exclusive) = texts_ref(ty) {
        let spelled = if exclusive {
            "&mut Vec<int>"
        } else {
            "&Vec<int>"
        };
        *ty = Type::Named(spelled.into(), vec![]);
    }
}

fn method_call(e: &Expr) -> Option<(&Expr, &str, &[Expr])> {
    match &e.kind {
        E::Call {
            callee,
            args,
            turbofish: None,
        } => match &callee.kind {
            E::Member {
                base,
                field,
                optional: false,
            } => Some((base, field, args)),
            _ => None,
        },
        _ => None,
    }
}

fn bare(e: &Expr) -> Option<&str> {
    match &e.kind {
        E::Ident(name) => Some(name),
        _ => None,
    }
}

fn pack(e: Expr) -> Expr {
    let at = e.span;
    call(NATIVE_TEXT_PACK, vec![e], at)
}

fn unpack(e: Expr) -> Expr {
    let at = e.span;
    call(NATIVE_TEXT_UNPACK, vec![e], at)
}

fn share(e: Expr) -> Expr {
    let at = e.span;
    Expr::new(
        E::Unary {
            op: UnOp::Ref,
            expr: Box::new(e),
        },
        at,
    )
}

/// Text methods: (method, arity, implementation, result).
const TEXT_METHODS: &[(&str, usize, &str, Kind)] = &[
    ("trim", 0, "__mk_trim", Kind::Text),
    ("trim_start", 0, "__mk_trim_start", Kind::Text),
    ("trim_end", 0, "__mk_trim_end", Kind::Text),
    ("to_lowercase", 0, "__mk_lower", Kind::Text),
    ("to_uppercase", 0, "__mk_upper", Kind::Text),
    ("contains", 1, "__mk_contains", Kind::Other),
    ("starts_with", 1, "__mk_starts_with", Kind::Other),
    ("ends_with", 1, "__mk_ends_with", Kind::Other),
    ("find", 1, "__mk_find", Kind::Other),
    ("replace", 2, "__mk_replace", Kind::Text),
    ("is_empty", 0, "__mk_empty", Kind::Other),
    ("count", 0, "__mk_count", Kind::Other),
    ("slice", 2, "__mk_slice", Kind::Text),
    ("slice", 1, "__mk_rest", Kind::Text),
    ("char_at", 1, "__mk_char_at", Kind::Text),
    ("split", 1, "__mk_split", Kind::Texts),
    ("lines", 0, "__mk_lines", Kind::Texts),
    ("chars", 0, "__mk_chars", Kind::Texts),
];

/// Methods that read a vector of text through a shared borrow.
const TEXTS_METHODS: &[(&str, usize, &str, Kind)] = &[
    ("join", 1, "__mk_join", Kind::Text),
    ("sorted", 0, "__mk_sorted", Kind::Texts),
    ("reversed", 0, "__mk_reversed", Kind::Texts),
    ("rev", 0, "__mk_reversed", Kind::Texts),
    ("take", 1, "__mk_take", Kind::Texts),
    ("skip", 1, "__mk_skip", Kind::Texts),
    ("clone", 0, "__mk_copy", Kind::Texts),
    ("to_string", 0, "__mk_show", Kind::Text),
];

fn lookup(
    table: &'static [(&'static str, usize, &'static str, Kind)],
    name: &str,
    arity: usize,
) -> Option<(&'static str, Kind)> {
    table
        .iter()
        .find(|m| m.0 == name && m.1 == arity)
        .map(|m| (m.2, m.3))
}

struct Signature {
    params: Vec<Kind>,
    result: Kind,
    target: Option<&'static str>,
}

struct Lower {
    functions: HashMap<String, Signature>,
    fields: HashMap<String, Kind>,
    own_methods: HashSet<String>,
    used: HashSet<String>,
    scopes: Vec<HashMap<String, Kind>>,
    result: Kind,
    next: usize,
    /// Inside an operand that may not run, or runs once per iteration.
    lazy: bool,
    /// Bindings of the statements outside any function.
    top: HashMap<String, Kind>,
    before: Vec<Stmt>,
    scalars: order::Scalars,
}

/// Methods are called through a receiver or a path, which this pass does not
/// check, so their signatures cannot carry vectors of text.
fn refuse_method_texts(params: &[Param], result: Option<&Type>, at: Span) -> Result<(), String> {
    let carries = |ty: &Type| kind_of(ty) == Kind::Texts;
    if result.is_some_and(carries) || params.iter().any(|p| p.ty.as_ref().is_some_and(carries)) {
        return Err(error(
            at,
            "methods cannot take or return Vec<str> in direct native; use a function",
        ));
    }
    Ok(())
}

/// Whether `body` may change the vector `name` or hand it to someone who can.
fn may_change(body: &Block, name: &str) -> bool {
    let is = |e: &Expr| bare(e) == Some(name);
    let mut found = any_in(body, &|e| match &e.kind {
        E::Assign { target, .. } => {
            is(target) || matches!(&target.kind, E::Index { base, .. } if is(base))
        }
        E::Unary {
            op: UnOp::RefMut,
            expr,
        } => is(expr),
        E::Call { callee, args, .. } => {
            let mutates = matches!(&callee.kind, E::Member { base, field, .. }
                if is(base) && matches!(field.as_str(), "push" | "pop" | "clear" | "truncate"));
            let reads = ast_walk::callee(e)
                .is_some_and(|n| matches!(n, "print" | "println" | "eprint" | "eprintln"));
            mutates || (!reads && args.iter().any(is))
        }
        _ => false,
    });
    let mut copy = body.clone();
    let _ = ast_walk::each_stmt_mut(&mut copy, &mut |stmt| {
        found |= matches!(stmt, Stmt::Let { name: bound, .. } if bound == name);
        Ok(())
    });
    found
}

fn collect_methods(items: &[Item], out: &mut HashSet<String>) {
    for item in items {
        if let Item::Impl { items, .. } = item {
            out.extend(items.iter().filter_map(function_name).map(str::to_owned));
        }
    }
}

impl Lower {
    fn new(
        program: &Program,
        library: &[Item],
        claimed: &Claimed,
        imports: HashMap<String, &'static str>,
    ) -> Self {
        let mut functions = HashMap::new();
        let mut fields: HashMap<String, Kind> = HashMap::new();
        for item in &program.items {
            match item {
                Item::Function {
                    name,
                    params,
                    return_type,
                    ..
                }
                | Item::GenericFunction {
                    name,
                    params,
                    return_type,
                    ..
                } => {
                    functions.insert(
                        name.clone(),
                        Signature {
                            params: params
                                .iter()
                                .map(|p| p.ty.as_ref().map_or(Kind::Other, kind_of))
                                .collect(),
                            result: return_type.as_ref().map_or(Kind::Other, kind_of),
                            target: None,
                        },
                    );
                }
                Item::Struct { fields: list, .. } => {
                    for field in list {
                        let kind = match field.ty.as_ref().map(kind_of) {
                            Some(Kind::Text) => Kind::Text,
                            _ => Kind::Other,
                        };
                        let known = fields.entry(field.name.clone()).or_insert(kind);
                        if *known != kind {
                            *known = Kind::Other;
                        }
                    }
                }
                _ => {}
            }
        }
        for (name, target) in imports {
            let vectors = claimed.exports.iter().any(|e| e.2 == target && e.3);
            let result = library.iter().find_map(|item| match item {
                Item::Function {
                    name, return_type, ..
                } if name == target => return_type.as_ref(),
                _ => None,
            });
            functions.insert(
                name,
                Signature {
                    params: if target == "__mk_std_join" {
                        vec![Kind::Texts, Kind::Text]
                    } else if target == "__mk_std_proc_spawn" {
                        vec![Kind::Text, Kind::Texts, Kind::Text]
                    } else {
                        vec![]
                    },
                    result: if vectors {
                        Kind::Texts
                    } else {
                        result.map_or(Kind::Other, kind_of)
                    },
                    target: Some(target),
                },
            );
        }
        let mut own_methods = HashSet::new();
        collect_methods(&program.items, &mut own_methods);
        let mut scalars = order::Scalars::of(&program.items);
        scalars.insert(NATIVE_TEXT_UNPACK.into());
        for item in library {
            if let Item::Function {
                name,
                return_type: Some(Type::Int | Type::Bool | Type::Str),
                ..
            } = item
            {
                scalars.insert(name.clone());
            }
        }
        Self {
            functions,
            fields,
            own_methods,
            used: HashSet::new(),
            scopes: vec![],
            result: Kind::Other,
            next: 0,
            lazy: false,
            top: HashMap::new(),
            before: Vec::new(),
            scalars,
        }
    }

    fn program(&mut self, program: &mut Program) -> Result<(), String> {
        let mut items = Vec::with_capacity(program.items.len());
        for mut item in std::mem::take(&mut program.items) {
            self.item(&mut item)?;
            items.extend(self.before.drain(..).map(Item::Stmt));
            items.push(item);
        }
        program.items = items;
        Ok(())
    }

    fn item(&mut self, item: &mut Item) -> Result<(), String> {
        match item {
            Item::Function {
                params,
                return_type,
                body,
                ..
            }
            | Item::GenericFunction {
                params,
                return_type,
                body,
                ..
            } => self.function(params, return_type, body),
            Item::Impl { items, .. } => {
                for item in items {
                    if let Item::Function {
                        params,
                        return_type,
                        span,
                        ..
                    }
                    | Item::GenericFunction {
                        params,
                        return_type,
                        span,
                        ..
                    } = item
                    {
                        refuse_method_texts(params, return_type.as_ref(), *span)?;
                    }
                    self.item(item)?;
                }
                Ok(())
            }
            Item::Class { members, .. } => {
                for member in members.iter() {
                    match member {
                        ClassMember::Constructor { params, span, .. } => {
                            refuse_method_texts(params, None, *span)?
                        }
                        ClassMember::Method {
                            params,
                            return_type,
                            span,
                            ..
                        } => refuse_method_texts(params, return_type.as_ref(), *span)?,
                        ClassMember::Field(_) => {}
                    }
                }
                Ok(())
            }
            Item::Stmt(stmt) => {
                let at = stmt.span();
                let mut only = block(vec![stmt.clone()], at);
                self.scopes = vec![std::mem::take(&mut self.top)];
                self.result = Kind::Other;
                self.lazy = false;
                self.block(&mut only)?;
                self.top = self.scopes.pop().unwrap_or_default();
                *stmt = only.stmts.pop().expect("one statement");
                self.before = only.stmts;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn function(
        &mut self,
        params: &mut [Param],
        result: &mut Option<Type>,
        body: &mut Block,
    ) -> Result<(), String> {
        let mut scope = HashMap::new();
        for param in params {
            let kind = param.ty.as_ref().map_or(Kind::Other, kind_of);
            scope.insert(param.name.clone(), kind);
            if let Some(ty) = &mut param.ty {
                erase(ty);
            }
        }
        self.result = result.as_ref().map_or(Kind::Other, kind_of);
        if let Some(ty) = result {
            erase(ty);
        }
        self.scopes = vec![scope];
        self.lazy = false;
        if self.result == Kind::Texts {
            if let Some(tail) = body.tail.take() {
                let at = tail.span;
                body.stmts.push(Stmt::Return {
                    value: Some(*tail),
                    span: at,
                });
            }
        }
        self.block(body)
    }

    fn local(&self, name: &str) -> Option<Kind> {
        self.scopes.iter().rev().find_map(|s| s.get(name)).copied()
    }

    fn declare(&mut self, name: &str, kind: Kind) {
        self.scopes
            .last_mut()
            .expect("function scope")
            .insert(name.to_owned(), kind);
    }

    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("__mk_t{}", self.next)
    }

    fn helper(&mut self, name: &str, args: Vec<Expr>, at: Span) -> Expr {
        self.used.insert(name.to_owned());
        call(name, args, at)
    }

    fn text_method(&self, base: &Expr, name: &str, arity: usize) -> Option<(&'static str, Kind)> {
        let found = lookup(TEXT_METHODS, name, arity)?;
        match self.kind(base) {
            Kind::Text => Some(found),
            // Methods only text has, when no user type declares them.
            Kind::Other
                if !self.own_methods.contains(name)
                    && !matches!(
                        name,
                        "contains" | "is_empty" | "count" | "find" | "slice" | "replace"
                    )
                    && !matches!(base.kind, E::Literal(_)) =>
            {
                Some(found)
            }
            _ => None,
        }
    }

    fn kind(&self, e: &Expr) -> Kind {
        if let Some((base, name, args)) = method_call(e) {
            return match self.kind(base) {
                Kind::Texts => lookup(TEXTS_METHODS, name, args.len()).map_or(Kind::Other, |m| m.1),
                _ if name == "to_string" && args.is_empty() => Kind::Text,
                _ => self
                    .text_method(base, name, args.len())
                    .map_or(Kind::Other, |m| m.1),
            };
        }
        match &e.kind {
            E::Literal(Literal::Str(_)) => Kind::Text,
            E::Ident(name) => self.local(name).unwrap_or(Kind::Other),
            E::Member { field, .. } => self.fields.get(field).copied().unwrap_or(Kind::Other),
            E::Call { .. } => callee(e)
                .and_then(|name| self.functions.get(name))
                .map_or(Kind::Other, |f| f.result),
            E::Index { base, .. } if self.kind(base) == Kind::Texts => Kind::Text,
            E::Array(items) if items.first().is_some_and(|i| self.kind(i) == Kind::Text) => {
                Kind::Texts
            }
            E::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
            } if self.kind(lhs) == Kind::Text || self.kind(rhs) == Kind::Text => Kind::Text,
            E::Ternary { then, els, .. } => match self.kind(then) {
                Kind::Other => self.kind(els),
                kind => kind,
            },
            E::Block(body) => body.tail.as_deref().map_or(Kind::Other, |t| self.kind(t)),
            E::Unary {
                op: UnOp::Ref | UnOp::RefMut | UnOp::Deref,
                expr,
            } => self.kind(expr),
            _ => Kind::Other,
        }
    }

    fn scoped(&mut self, body: &mut Block) -> Result<(), String> {
        self.scopes.push(HashMap::new());
        let outer = std::mem::replace(&mut self.lazy, false);
        let done = self.block(body);
        self.lazy = outer;
        self.scopes.pop();
        done
    }

    fn block(&mut self, body: &mut Block) -> Result<(), String> {
        let mut out = Vec::with_capacity(body.stmts.len());
        for stmt in std::mem::take(&mut body.stmts) {
            self.stmt(stmt, &mut out)?;
        }
        if let Some(tail) = &mut body.tail {
            if self.mutates(tail) {
                // The last line of a block may still be a mutation.
                let mut last = (**tail).clone();
                self.statement(&mut last, &mut out)?;
                out.push(Stmt::Expr(last));
                body.tail = None;
            } else {
                self.expr(tail, &mut out)?;
            }
        }
        body.stmts = out;
        Ok(())
    }

    fn mutates(&self, e: &Expr) -> bool {
        match &e.kind {
            E::Assign { target, .. } => {
                self.kind(target) == Kind::Texts
                    || matches!(&target.kind, E::Index { base, .. } if self.kind(base) == Kind::Texts)
            }
            _ => method_call(e).is_some_and(|(base, name, _)| {
                matches!(name, "push" | "pop" | "clear" | "truncate")
                    && self.kind(base) == Kind::Texts
            }),
        }
    }

    fn finish(&mut self, steps: order::Sequence, operands: Vec<&mut Expr>, out: &mut Vec<Stmt>) {
        let next = &mut self.next;
        steps.finish(
            operands,
            out,
            &mut || {
                *next += 1;
                format!("__mk_t{next}")
            },
            &self.scalars,
        );
    }

    /// Lower operands left to right, keeping that order when one moves out.
    fn sequence(
        &mut self,
        mut operands: Vec<&mut Expr>,
        out: &mut Vec<Stmt>,
    ) -> Result<(), String> {
        let mut steps = order::Sequence::default();
        for operand in operands.iter_mut() {
            let mut moved = Vec::new();
            self.expr(operand, &mut moved)?;
            steps.push(moved);
        }
        self.finish(steps, operands, out);
        Ok(())
    }

    /// A borrowed vector followed by the arguments of the call that reads it.
    fn borrowed(
        &mut self,
        base: &Expr,
        args: Vec<Expr>,
        out: &mut Vec<Stmt>,
    ) -> Result<Vec<Expr>, String> {
        let mut steps = order::Sequence::default();
        let mut moved = Vec::new();
        let mut all = vec![self.borrow(base, &mut moved)?];
        steps.push(moved);
        all.extend(args);
        for arg in &mut all[1..] {
            let mut moved = Vec::new();
            self.expr(arg, &mut moved)?;
            steps.push(moved);
        }
        self.finish(steps, all.iter_mut().collect(), out);
        Ok(all)
    }

    fn lazily(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Result<(), String> {
        let outer = std::mem::replace(&mut self.lazy, true);
        let done = self.expr(e, out);
        self.lazy = outer;
        done
    }

    fn stmt(&mut self, mut stmt: Stmt, out: &mut Vec<Stmt>) -> Result<(), String> {
        match &mut stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                let declared = ty.as_ref().map(kind_of);
                let existing = self.local(name);
                let inferred = value.as_ref().map_or(Kind::Other, |v| self.kind(v));
                let kind = declared.unwrap_or(match existing {
                    Some(Kind::Texts) => Kind::Texts,
                    _ => inferred,
                });
                if let Some(value) = value {
                    if kind == Kind::Texts {
                        if declared.is_none() && existing.is_none() {
                            *ty = Some(handles());
                        }
                        self.vector(value, out)?;
                    } else {
                        self.expr(value, out)?;
                    }
                }
                if let Some(ty) = ty {
                    erase(ty);
                }
                if declared.is_some() || existing.is_none() {
                    self.declare(name, kind);
                }
            }
            Stmt::Return {
                value: Some(value), ..
            } => {
                if self.result == Kind::Texts {
                    self.vector(value, out)?;
                } else {
                    self.expr(value, out)?;
                }
            }
            Stmt::Expr(value) => self.statement(value, out)?,
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                self.expr(cond, out)?;
                self.scopes.push(HashMap::new());
                if let Some(pattern) = let_pattern {
                    self.pattern(pattern);
                }
                let done = self.scoped(then);
                self.scopes.pop();
                done?;
                if let Some(els) = els {
                    let mut inner = Vec::new();
                    let taken = std::mem::replace(
                        &mut **els,
                        Stmt::Break {
                            span: Span::default(),
                        },
                    );
                    let at = taken.span();
                    self.stmt(taken, &mut inner)?;
                    **els = if inner.len() == 1 {
                        inner.pop().expect("one statement")
                    } else {
                        Stmt::BlockStmt(block(inner, at))
                    };
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                self.lazily(cond, out)?;
                self.scopes.push(HashMap::new());
                if let Some(pattern) = let_pattern {
                    self.pattern(pattern);
                }
                let done = self.scoped(body);
                self.scopes.pop();
                done?;
            }
            Stmt::For {
                pattern,
                iter,
                body,
                span,
            } => {
                if self.kind(iter) == Kind::Texts {
                    let at = *span;
                    let Pattern::Ident(name) = pattern.clone() else {
                        return Err(error(at, "a loop over Vec<str> binds one name"));
                    };
                    let source = self.borrow(iter, out)?;
                    let mut source = match source.kind {
                        E::Unary { expr, .. } => *expr,
                        other => Expr::new(other, at),
                    };
                    // The loop walks the elements present when it started.
                    if bare(&source).is_some_and(|v| may_change(body, v)) {
                        let copy = self.helper("__mk_skip", vec![share(source), int(0, at)], at);
                        let slot = self.fresh();
                        out.push(bind(&slot, Some(handles()), copy, false, at));
                        source = ident(&slot, at);
                    }
                    let index = self.fresh();
                    *iter = Expr::new(
                        E::Range {
                            start: Box::new(int(0, at)),
                            end: Box::new(method(source.clone(), "len", vec![], at)),
                            inclusive: false,
                        },
                        at,
                    );
                    *pattern = Pattern::Ident(index.clone());
                    self.scopes.push(HashMap::new());
                    self.declare(&name, Kind::Text);
                    let done = self.scoped(body);
                    self.scopes.pop();
                    done?;
                    let element = unpack(ast_walk::index(source, ident(&index, at), at));
                    body.stmts.insert(0, bind(&name, None, element, false, at));
                } else {
                    self.expr(iter, out)?;
                    self.scopes.push(HashMap::new());
                    self.pattern(pattern);
                    let done = self.scoped(body);
                    self.scopes.pop();
                    done?;
                }
            }
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond, out)?;
                self.scoped(els)?;
            }
            Stmt::Loop { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => self.scoped(body)?,
            other => ast_walk::stmt_children_mut(other, &mut |e| self.lazily(e, out))?,
        }
        out.push(stmt);
        Ok(())
    }

    fn pattern(&mut self, pattern: &Pattern) {
        match pattern {
            Pattern::Ident(name) => self.declare(name, Kind::Other),
            Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
                for inner in elems {
                    self.pattern(inner);
                }
            }
            Pattern::Bind(name, inner) => {
                self.declare(name, Kind::Other);
                self.pattern(inner);
            }
            _ => {}
        }
    }

    /// A statement may mutate a vector of text.
    fn statement(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = e.span;
        if let E::Assign { target, op, value } = &mut e.kind {
            if let E::Index { base, index } = &mut target.kind {
                if self.kind(base) == Kind::Texts {
                    if *op != AssignOp::Plain {
                        return Err(error(at, "assign a whole text to an element of Vec<str>"));
                    }
                    self.place(base)?;
                    self.expr(index, out)?;
                    self.expr(value, out)?;
                    **value = pack((**value).clone());
                    return Ok(());
                }
            } else if self.kind(target) == Kind::Texts {
                if *op != AssignOp::Plain {
                    return Err(error(at, "unsupported assignment to Vec<str>"));
                }
                self.place(target)?;
                return self.vector(value, out);
            }
        }
        if let Some((base, name, args)) = method_call(e) {
            if self.kind(base) == Kind::Texts {
                match (name, args.len()) {
                    ("push", 1) => {
                        self.place(base)?;
                        let base = base.clone();
                        let mut value = args[0].clone();
                        self.expr(&mut value, out)?;
                        *e = method(base, "push", vec![pack(value)], at);
                        return Ok(());
                    }
                    ("clear", 0) | ("pop", 0) | ("truncate", 1) => {
                        self.place(base)?;
                        let (base, name, mut args) = (base.clone(), name.to_owned(), args.to_vec());
                        for arg in &mut args {
                            self.expr(arg, out)?;
                        }
                        *e = method(base, &name, args, at);
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }
        self.expr(e, out)
    }

    fn place(&self, e: &Expr) -> Result<(), String> {
        if bare(e).is_some() {
            Ok(())
        } else {
            Err(error(e.span, "bind this Vec<str> to a local first"))
        }
    }

    /// A shared borrow of a vector, storing a temporary one before the statement.
    fn borrow(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Result<Expr, String> {
        let at = e.span;
        let e = match &e.kind {
            E::Unary {
                op: UnOp::Ref,
                expr,
            } => expr.as_ref(),
            _ => e,
        };
        if bare(e).is_some() {
            return Ok(share(e.clone()));
        }
        if self.lazy {
            return Err(error(
                at,
                "bind this Vec<str> to a local before a conditional or loop operand",
            ));
        }
        let mut value = e.clone();
        self.vector(&mut value, out)?;
        let slot = self.fresh();
        out.push(bind(&slot, Some(handles()), value, false, at));
        Ok(share(ident(&slot, at)))
    }

    /// Lower an expression that produces an owned vector of text.
    fn vector(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = e.span;
        if let Some((base, name, args)) = method_call(e) {
            let (base, name, args) = (base.clone(), name.to_owned(), args.to_vec());
            if self.kind(&base) == Kind::Texts {
                if let Some((helper, Kind::Texts)) = lookup(TEXTS_METHODS, &name, args.len()) {
                    let all = self.borrowed(&base, args, out)?;
                    *e = self.helper(helper, all, at);
                    return Ok(());
                }
            } else if let Some((helper, Kind::Texts)) = self.text_method(&base, &name, args.len()) {
                let mut all = vec![base];
                all.extend(args);
                self.sequence(all.iter_mut().collect(), out)?;
                *e = self.helper(helper, all, at);
                return Ok(());
            }
            return Err(error(
                at,
                format!("`{name}` does not produce a Vec<str> here"),
            ));
        }
        let kind = self.kind(e);
        match &mut e.kind {
            E::Array(items) => {
                self.sequence(items.iter_mut().collect(), out)?;
                for item in items {
                    *item = pack(item.clone());
                }
                Ok(())
            }
            E::Ident(_) if kind == Kind::Texts => Ok(()),
            E::Unary {
                op: UnOp::Ref | UnOp::RefMut,
                expr,
            } if self.kind(expr) == Kind::Texts => self.place(expr),
            E::Call { callee, args, .. }
                if args.is_empty()
                    && matches!(&callee.kind, E::Path { segments } if segments.as_slice() == ["Vec", "new"]) =>
            {
                Ok(())
            }
            E::Call { .. } if kind == Kind::Texts => self.invoke(e, out),
            _ => Err(error(at, "expected a Vec<str>")),
        }
    }

    fn invoke(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Result<(), String> {
        let name = callee(e).unwrap_or_default().to_owned();
        let (params, target) = match self.functions.get(&name) {
            Some(f) => (f.params.clone(), f.target),
            None => (vec![], None),
        };
        let output = matches!(name.as_str(), "print" | "println" | "eprint" | "eprintln");
        let at = e.span;
        let E::Call { callee, args, .. } = &mut e.kind else {
            return Ok(());
        };
        if let Some(target) = target {
            **callee = ident(target, at);
        }
        let mut steps = order::Sequence::default();
        for (i, arg) in args.iter_mut().enumerate() {
            let mut moved = Vec::new();
            let out = &mut moved;
            if params.get(i) == Some(&Kind::Texts) {
                self.vector(arg, out)?;
            } else if output && self.kind(arg) == Kind::Texts {
                let span = arg.span;
                let source = self.borrow(arg, out)?;
                *arg = self.helper("__mk_show", vec![source], span);
            } else if !(name == "drop" && self.kind(arg) == Kind::Texts) {
                if target.is_some() {
                    if let E::Unary {
                        op: UnOp::Ref,
                        expr,
                    } = &arg.kind
                    {
                        *arg = (**expr).clone();
                    }
                }
                self.expr(arg, out)?;
            }
            steps.push(moved);
        }
        self.finish(steps, args.iter_mut().collect(), out);
        Ok(())
    }

    fn expr(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = e.span;
        if self.kind(e) == Kind::Texts {
            return Err(error(
                at,
                "this use of Vec<str> is not supported in direct native",
            ));
        }
        if let Some((base, name, args)) = method_call(e) {
            let (base, name, args) = (base.clone(), name.to_owned(), args.to_vec());
            if self.kind(&base) == Kind::Texts {
                if let Some((helper, _)) = lookup(TEXTS_METHODS, &name, args.len()) {
                    let all = self.borrowed(&base, args, out)?;
                    *e = self.helper(helper, all, at);
                    return Ok(());
                }
                let renamed = match (name.as_str(), args.len()) {
                    ("len" | "count", 0) => "len",
                    ("is_empty", 0) => "is_empty",
                    _ => {
                        return Err(error(
                            at,
                            format!(
                                "Vec<str> method `{name}` is not supported here in direct native"
                            ),
                        ))
                    }
                };
                let source = match self.borrow(&base, out)?.kind {
                    E::Unary { expr, .. } => *expr,
                    other => Expr::new(other, at),
                };
                *e = method(source, renamed, vec![], at);
                return Ok(());
            }
            if name == "unwrap" && args.is_empty() {
                if let Some((inner, "pop", [])) = method_call(&base) {
                    if self.kind(inner) == Kind::Texts {
                        self.place(inner)?;
                        *e = unpack(e.clone());
                        return Ok(());
                    }
                }
            }
            if let Some((helper, _)) = self.text_method(&base, &name, args.len()) {
                let mut all = vec![base];
                all.extend(args);
                self.sequence(all.iter_mut().collect(), out)?;
                *e = self.helper(helper, all, at);
                return Ok(());
            }
        }
        match &mut e.kind {
            E::Index { base, index } if self.kind(base) == Kind::Texts => {
                let source = match self.borrow(base, out)?.kind {
                    E::Unary { expr, .. } => *expr,
                    other => Expr::new(other, at),
                };
                self.expr(index, out)?;
                *e = unpack(ast_walk::index(source, (**index).clone(), at));
            }
            E::Call { callee, .. } if bare(callee).is_some() => self.invoke(e, out)?,
            E::Binary { op, lhs, rhs } => {
                let op = *op;
                if matches!(op, BinOp::Eq | BinOp::Ne)
                    && (self.kind(lhs) == Kind::Texts || self.kind(rhs) == Kind::Texts)
                {
                    let left = self.borrow(lhs, out)?;
                    let right = self.borrow(rhs, out)?;
                    let same = self.helper("__mk_same", vec![left, right], at);
                    *e = if op == BinOp::Eq { same } else { not(same, at) };
                    return Ok(());
                }
                if matches!(op, BinOp::And | BinOp::Or) {
                    self.expr(lhs, out)?;
                    self.lazily(rhs, out)?;
                } else {
                    self.sequence(vec![lhs, rhs], out)?;
                }
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond, out)?;
                self.lazily(then, out)?;
                self.lazily(els, out)?;
            }
            E::If { cond, then, els } => {
                self.expr(cond, out)?;
                self.lazily(then, out)?;
                if let Some(els) = els {
                    self.lazily(els, out)?;
                }
            }
            E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs, out)?;
                self.lazily(rhs, out)?;
            }
            E::Closure { body, .. } => self.lazily(body, out)?,
            E::Block(body) => self.scoped(body)?,
            E::Match { scrutinee, arms } => {
                self.expr(scrutinee, out)?;
                for arm in arms {
                    self.scopes.push(HashMap::new());
                    self.pattern(&arm.pattern);
                    let mut done = Ok(());
                    if let Some(guard) = &mut arm.guard {
                        done = self.lazily(guard, out);
                    }
                    if done.is_ok() {
                        done = if matches!(arm.body.kind, E::Block(_)) {
                            self.expr(&mut arm.body, out)
                        } else {
                            let outer = std::mem::replace(&mut self.lazy, true);
                            let done = self.statement(&mut arm.body, out);
                            self.lazy = outer;
                            done
                        };
                    }
                    self.scopes.pop();
                    done?;
                }
            }
            E::Array(items) | E::Tuple(items) => self.sequence(items.iter_mut().collect(), out)?,
            E::Literal(Literal::Str(text)) => {
                let parts = text
                    .parts
                    .iter_mut()
                    .filter_map(|part| match part {
                        mikasa_syntax::expr::StrPart::Expr(inner) => Some(inner.as_mut()),
                        _ => None,
                    })
                    .collect();
                self.sequence(parts, out)?;
            }
            E::StructLit {
                fields,
                spread: None,
                ..
            } => self.sequence(fields.iter_mut().map(|(_, v)| v).collect(), out)?,
            E::Call { callee, args, .. } => {
                self.expr(callee, out)?;
                self.sequence(args.iter_mut().collect(), out)?;
            }
            E::Range { start, end, .. } => self.sequence(vec![start, end], out)?,
            _ => ast_walk::children_mut(e, &mut |child| self.expr(child, out))?,
        }
        Ok(())
    }
}
