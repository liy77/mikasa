//! Astra's native stdlib: Rust implementations of the functions that
//! `std/*.crs` modules expose. When a program does `import { f } from mod`,
//! the interpreter registers `f` and resolves calls here.
//!
//! Covered here (pure Rust, no external deps): `fs`, `time`, `url`, `net`, `ws`.
//! The `json`/`crypto`/`http` modules (which need crates) are in
//! [`crate::stdlib_ext`].
//!
//! `cstd` is **not** reimplemented here — it's interpreted from `std/cstd.crs`
//! (the single source of truth, shared with cforge; see `loader::merge_cstd`).
//! Native-only `cstd` helpers: `run`, `list_dir`, `append_file`, `rand_int`,
//! plus process pipes (`proc_*`) and literal PATH lookup (`which`).

use crate::error::RuntimeError;
use crate::value::Value;
use mikasa_syntax::ast::Span;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, OnceLock};
use std::thread;

#[path = "../../../std/fs_portable.rs"]
pub(crate) mod fs_portable;
mod kv;
#[path = "../../../std/path_lookup.rs"]
mod path_lookup;

/// Resolves `module::name(args)`. Returns `None` if the module/function is
/// not known to this layer (the caller then tries other paths / errors).
pub fn dispatch(
    module: &str,
    name: &str,
    args: &[Value],
    span: Span,
) -> Option<Result<Value, RuntimeError>> {
    #[cfg(not(feature = "lean"))]
    if crate::stdlib_pqc::is_module(module) {
        return Some(crate::stdlib_pqc::dispatch(name, args, span));
    }
    // `cstd` is special: its logic lives in `std/cstd.crs` (the single source,
    // shared with cforge) and is merged + interpreted by the loader. Only the
    // native-only `cstd` functions (see `CSTD_NATIVE` in loader) are implemented
    // here; everything else returns `None` so the dispatcher falls through to
    // the interpreted Mikasa definition.
    if mikasa_syntax::ext::is_stdlib(module) {
        return cstd(name, args, span);
    }
    if module == "reflect" {
        return Some(match (name, args) {
            ("of", [value]) => Ok(crate::reflect::of(value)),
            _ => Err(RuntimeError::new("reflect::of expects one value", span)),
        });
    }
    let r = match module {
        "fs" => fs(name, args, span),
        "time" => time(name, args, span),
        #[cfg(not(feature = "lean"))]
        "kv" => kv::dispatch(name, args, span),
        #[cfg(not(feature = "lean"))]
        "url" => url(name, args, span),
        #[cfg(not(feature = "lean"))]
        "net" => net(name, args, span),
        #[cfg(not(feature = "lean"))]
        "ws" => ws(name, args, span),
        _ => return None,
    };
    Some(r)
}

/// Override effectful leaves before considering any host dispatch. Returning
/// an error for an unsupported operation in a substituted module is
/// intentional: tests must not quietly touch the real filesystem or clock.
pub(crate) fn dispatch_scoped(
    services: &mut crate::test_services::TestServices,
    module: &str,
    name: &str,
    args: &[Value],
    span: Span,
) -> Option<Result<Value, RuntimeError>> {
    let fail = |detail| RuntimeError::new(detail, span);
    let path = |i| arg_str(args, i, span);
    let num = |i| arg_int(args, i, span);
    let blocked = || {
        fail(format!(
            "{module}::{name} is not available with test services"
        ))
    };
    let result = match module {
        "pqc" => Err(blocked()),
        "fs" => scoped_fs(services, name, args, span),
        "kv" => Err(blocked()),
        "time" => (|| {
            let clock = |result: Result<i64, String>| result.map(Value::Int).map_err(fail);
            match name {
                "now_ms" => clock(services.wall(1_000_000)),
                "now_secs" => clock(services.wall(1_000_000_000)),
                "now_nanos" => clock(services.wall(1)),
                "mono_ms" => clock(services.mono_ms()),
                "sleep_ms" | "sleep_secs" => {
                    let scale = if name == "sleep_ms" {
                        1_000_000
                    } else {
                        1_000_000_000
                    };
                    services
                        .advance(i128::from(num(0)?) * scale)
                        .map_err(fail)?;
                    Ok(Value::Unit)
                }
                "iso8601" | "now_iso" => {
                    let secs = if name == "iso8601" && !args.is_empty() {
                        num(0)?
                    } else {
                        services.wall(1_000_000_000).map_err(fail)?
                    };
                    Ok(Value::Str(iso_from_epoch(secs)))
                }
                _ => Err(blocked()),
            }
        })(),
        "http" if name == "download" => Err(blocked()),
        _ if mikasa_syntax::ext::is_stdlib(module) => {
            // Actual subprocesses and host PATH lookup would bypass the
            // virtual filesystem; neither is available in this test profile.
            if name == "run" || name == "which" || name.starts_with("proc_") {
                return Some(Err(blocked()));
            }
            let result = match name {
                "list_dir" => (|| {
                    Ok(vec_of_strings(
                        services.children(&path(0)?, true).unwrap_or_default(),
                    ))
                })(),
                "append_file" | "write_file" => (|| {
                    services
                        .write(&path(0)?, path(1)?.as_bytes(), name == "append_file")
                        .map_err(fail)?;
                    Ok(Value::Unit)
                })(),
                "read_file" => (|| Ok(Value::Str(services.text(&path(0)?).map_err(fail)?)))(),
                "exists" | "is_file" | "is_dir" => scoped_fs(services, name, args, span),
                "now_ms" | "sleep_ms" => {
                    return dispatch_scoped(services, "time", name, args, span)
                }
                "rand_int" => (|| Ok(Value::Int(services.rand_int(num(0)?, num(1)?))))(),
                _ => return None,
            };
            result
        }
        _ => return None,
    };
    Some(result)
}

/// Shared pure functions are callable during tests; effectful paths use the fixture
/// when one is active. A scoped error is final and never falls through to the host.
fn portable_fs(
    services: Option<&mut crate::test_services::TestServices>,
    name: &str,
    args: &[Value],
    span: Span,
) -> Option<Result<Value, RuntimeError>> {
    use Value::{Int, Str, Unit};

    let expected = |args| {
        Err(RuntimeError::new(
            format!("fs::{name} expects {args}"),
            span,
        ))
    };
    let result = match (name, args) {
        ("join_path", [Str(base), Str(relative), Str(style)]) => {
            fs_portable::join_path(base, relative, style).map(Str)
        }
        ("read_text_bounded", [Str(path), Int(max)]) => match services {
            Some(svc) => svc.read_text_bounded(path, *max).map(Str),
            None => fs_portable::read_text_bounded(path, *max).map(Str),
        },
        ("list_sorted", [Str(path), Int(max)]) => match services {
            Some(svc) => svc.list_sorted(path, *max).map(vec_of_strings),
            None => fs_portable::list_sorted(path, *max).map(vec_of_strings),
        },
        ("write_text_atomic", [Str(path), Str(text)]) => match services {
            Some(svc) => svc.write_text_atomic(path, text).map(|()| Unit),
            None => fs_portable::write_text_atomic(path, text).map(|()| Unit),
        },
        ("join_path", _) => return Some(expected("(string, string, string)")),
        ("read_text_bounded" | "list_sorted", _) => return Some(expected("(string, int)")),
        ("write_text_atomic", _) => return Some(expected("(string, string)")),
        _ => return None,
    };
    Some(Ok(match result {
        Ok(value) => Value::ok(value),
        Err(code) => Value::err(Str(code)),
    }))
}

fn scoped_fs(
    services: &mut crate::test_services::TestServices,
    name: &str,
    args: &[Value],
    span: Span,
) -> Result<Value, RuntimeError> {
    let path = |i| arg_str(args, i, span);
    if let Some(result) = portable_fs(Some(services), name, args, span) {
        return result;
    }
    let err = |detail| RuntimeError::new(detail, span);
    Ok(match name {
        "read" | "read_lines" => Value::Str(services.text(&path(0)?).unwrap_or_default()),
        "write" | "append" => Value::Bool(
            services
                .write(&path(0)?, path(1)?.as_bytes(), name == "append")
                .is_ok(),
        ),
        "exists" => Value::Bool(services.exists(&path(0)?)),
        "is_file" => Value::Bool(services.is_file(&path(0)?)),
        "is_dir" => Value::Bool(services.is_dir(&path(0)?)),
        "mkdir" => Value::Bool(services.mkdir(&path(0)?).is_ok()),
        "remove_file" | "remove_dir" => {
            Value::Bool(services.remove(&path(0)?, name == "remove_dir").is_ok())
        }
        "copy" => Value::Bool(services.copy(&path(0)?, &path(1)?).is_ok()),
        "rename" => Value::Bool(services.rename(&path(0)?, &path(1)?).is_ok()),
        "size" => Value::Int(
            services
                .info(&path(0)?)
                .map(|(_, _, size)| size)
                .unwrap_or(-1),
        ),
        "list" => vec_of_strings(services.children(&path(0)?, false).unwrap_or_default()),
        "fs_children" => vec_of_strings(services.children(&path(0)?, true).map_err(err)?),
        "fs_entry" => {
            let (kind, name, len) = services.info(&path(0)?).map_err(err)?;
            Value::Tuple(vec![
                Value::Str(kind.into()),
                Value::Str(name),
                Value::Int(len),
            ])
        }
        _ => {
            return Err(err(format!(
                "fs::{name} is not available with test services"
            )))
        }
    })
}

/// Set of modules handled by this layer (for import registration).
pub fn handles(module: &str) -> bool {
    mikasa_syntax::ext::is_stdlib(module)
        || matches!(
            module,
            "fs" | "time" | "url" | "net" | "ws" | "reflect" | "kv" | "pqc"
        )
}

// --- helpers de extração de argumentos ------------------------------------

fn arg_str(args: &[Value], i: usize, span: Span) -> Result<String, RuntimeError> {
    match args.get(i) {
        Some(v) => Ok(v.to_string()),
        None => Err(RuntimeError::new(format!("argument {i} missing"), span)),
    }
}

fn arg_int(args: &[Value], i: usize, span: Span) -> Result<i64, RuntimeError> {
    match args.get(i) {
        Some(Value::Int(n)) => Ok(*n),
        Some(other) => Err(RuntimeError::new(
            format!("argument {i} must be int, got {}", other.type_name()),
            span,
        )),
        None => Err(RuntimeError::new(format!("argument {i} missing"), span)),
    }
}

fn arg_str_vec(args: &[Value], i: usize, span: Span) -> Result<Vec<String>, RuntimeError> {
    match args.get(i) {
        Some(Value::Vec(v)) => {
            let mut out = Vec::new();
            for item in v.borrow().iter() {
                match item {
                    Value::Str(s) => out.push(s.clone()),
                    other => {
                        return Err(RuntimeError::new(
                            format!(
                                "argument {i} must be Vec<String>, got {}",
                                other.type_name()
                            ),
                            span,
                        ))
                    }
                }
            }
            Ok(out)
        }
        Some(other) => Err(RuntimeError::new(
            format!(
                "argument {i} must be Vec<String>, got {}",
                other.type_name()
            ),
            span,
        )),
        None => Err(RuntimeError::new(format!("argument {i} missing"), span)),
    }
}

fn vec_of_strings(items: Vec<String>) -> Value {
    Value::Vec(std::rc::Rc::new(std::cell::RefCell::new(
        items.into_iter().map(Value::Str).collect(),
    )))
}

struct ProcEntry {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout_rx: Receiver<String>,
    stderr_rx: Receiver<String>,
}

fn proc_table() -> &'static Mutex<HashMap<i64, ProcEntry>> {
    static TABLE: OnceLock<Mutex<HashMap<i64, ProcEntry>>> = OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_proc_id() -> i64 {
    static NEXT: AtomicI64 = AtomicI64::new(1);
    NEXT.fetch_add(1, Ordering::SeqCst)
}

fn spawn_line_reader<R: std::io::Read + Send + 'static>(reader: R) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let buf = BufReader::new(reader);
        for line in buf.lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    rx
}

// ===========================================================================
// cstd
// ===========================================================================

fn cstd(name: &str, args: &[Value], span: Span) -> Option<Result<Value, RuntimeError>> {
    // Only the functions whose `std/cstd.crs` bodies use Rust-std builder /
    // iterator chains the interpreter can't walk live here. Everything else is
    // `None` → resolved from the merged Mikasa source (single source of truth).
    let r = match name {
        "split_once" | "split_words" | "strip_prefix" | "strip_suffix" => {
            return Some(cstd_text(name, args, span));
        }
        // `std::process::Command::new("sh").args(["-c", cmd]).output()`
        "run" => {
            let cmd = match arg_str(args, 0, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            let (shell, flag) = if cfg!(windows) {
                ("cmd", "/C")
            } else {
                ("sh", "-c")
            };
            match std::process::Command::new(shell)
                .args([flag, &cmd])
                .output()
            {
                Ok(o) => Value::Str(String::from_utf8_lossy(&o.stdout).into_owned()),
                Err(_) => Value::Str(String::new()),
            }
        }
        // `std::fs::read_dir(path).filter_map(...).map(...).collect()`
        "list_dir" => {
            let p = match arg_str(args, 0, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            match std::fs::read_dir(&p) {
                Ok(it) => vec_of_strings(
                    it.filter_map(|e| e.ok())
                        .map(|e| e.path().display().to_string())
                        .collect(),
                ),
                Err(_) => vec_of_strings(Vec::new()),
            }
        }
        // `std::fs::OpenOptions::new().create(true).append(true).open(path)...`
        "append_file" => {
            let p = match arg_str(args, 0, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            let c = match arg_str(args, 1, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            let res = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)
                .and_then(|mut f| f.write_all(c.as_bytes()));
            if let Err(e) = res {
                return Some(Err(RuntimeError::new(
                    format!("append_file({p}): {e}"),
                    span,
                )));
            }
            Value::Unit
        }
        // xorshift PRNG — the body uses `<<` / `>>` shifts the AST parser
        // doesn't lower yet, so it stays native.
        "rand_int" => {
            let min = match arg_int(args, 0, span) {
                Ok(n) => n,
                Err(e) => return Some(Err(e)),
            };
            let max = match arg_int(args, 1, span) {
                Ok(n) => n,
                Err(e) => return Some(Err(e)),
            };
            let mut x: u64 = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0xCAFEBABE);
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let span_u: u64 = (max - min).max(1) as u64;
            Value::Int(min + (x % span_u) as i64)
        }
        // Long-lived child process with line-oriented pipes.
        "proc_spawn" => {
            let program = match arg_str(args, 0, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            let argv = match arg_str_vec(args, 1, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            let cwd = match arg_str(args, 2, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            let mut cmd = Command::new(&program);
            cmd.args(&argv)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if !cwd.is_empty() {
                cmd.current_dir(&cwd);
            }
            // Piped children get a hidden console of their own: what they or
            // their shells write to the console must not reach the caller's.
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
            match cmd.spawn() {
                Ok(mut child) => {
                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    let stdin = child.stdin.take();
                    let stdout_rx = match stdout {
                        Some(out) => spawn_line_reader(out),
                        None => mpsc::channel().1,
                    };
                    let stderr_rx = match stderr {
                        Some(err) => spawn_line_reader(err),
                        None => mpsc::channel().1,
                    };
                    let id = next_proc_id();
                    proc_table().lock().unwrap().insert(
                        id,
                        ProcEntry {
                            child,
                            stdin,
                            stdout_rx,
                            stderr_rx,
                        },
                    );
                    Value::Int(id)
                }
                Err(e) => {
                    return Some(Err(RuntimeError::new(
                        format!("proc_spawn({program}): {e}"),
                        span,
                    )));
                }
            }
        }
        "proc_write_line" => {
            let handle = match arg_int(args, 0, span) {
                Ok(n) => n,
                Err(e) => return Some(Err(e)),
            };
            let line = match arg_str(args, 1, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            let mut table = proc_table().lock().unwrap();
            let Some(entry) = table.get_mut(&handle) else {
                return Some(Ok(Value::Bool(false)));
            };
            let ok = if let Some(stdin) = entry.stdin.as_mut() {
                writeln!(stdin, "{line}")
                    .and_then(|_| stdin.flush())
                    .is_ok()
            } else {
                false
            };
            Value::Bool(ok)
        }
        "proc_try_stdout" => {
            let handle = match arg_int(args, 0, span) {
                Ok(n) => n,
                Err(e) => return Some(Err(e)),
            };
            let table = proc_table().lock().unwrap();
            let Some(entry) = table.get(&handle) else {
                return Some(Ok(Value::Str(String::new())));
            };
            match entry.stdout_rx.try_recv() {
                Ok(line) => Value::Str(line),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => {
                    Value::Str(String::new())
                }
            }
        }
        "proc_try_stderr" => {
            let handle = match arg_int(args, 0, span) {
                Ok(n) => n,
                Err(e) => return Some(Err(e)),
            };
            let table = proc_table().lock().unwrap();
            let Some(entry) = table.get(&handle) else {
                return Some(Ok(Value::Str(String::new())));
            };
            match entry.stderr_rx.try_recv() {
                Ok(line) => Value::Str(line),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => {
                    Value::Str(String::new())
                }
            }
        }
        "proc_alive" => {
            let handle = match arg_int(args, 0, span) {
                Ok(n) => n,
                Err(e) => return Some(Err(e)),
            };
            let mut table = proc_table().lock().unwrap();
            let Some(entry) = table.get_mut(&handle) else {
                return Some(Ok(Value::Bool(false)));
            };
            match entry.child.try_wait() {
                Ok(None) => Value::Bool(true),
                Ok(Some(_)) | Err(_) => Value::Bool(false),
            }
        }
        "proc_kill" => {
            let handle = match arg_int(args, 0, span) {
                Ok(n) => n,
                Err(e) => return Some(Err(e)),
            };
            let mut table = proc_table().lock().unwrap();
            let Some(mut entry) = table.remove(&handle) else {
                return Some(Ok(Value::Int(-1)));
            };
            let _ = entry.child.kill();
            match entry.child.wait() {
                Ok(status) => Value::Int(status.code().unwrap_or(-1) as i64),
                Err(_) => Value::Int(-1),
            }
        }
        "which" => {
            let name = match arg_str(args, 0, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            Value::Str(path_lookup::lookup_path_program(&name))
        }
        // Trailing args from `astra run <file> [--] …` (empty when unset / none).
        "args" => {
            let list = if crate::script_args::is_set() {
                crate::script_args::get()
            } else {
                // Outside `astra run`, mimic `std::env::args().skip(1)`.
                std::env::args().skip(1).collect()
            };
            vec_of_strings(list)
        }
        // `env(name)` — prefer over shelling out to `printenv`.
        "env" => {
            let key = match arg_str(args, 0, span) {
                Ok(c) => c,
                Err(e) => return Some(Err(e)),
            };
            Value::Str(std::env::var(&key).unwrap_or_default())
        }
        _ => return None,
    };
    Some(Ok(r))
}

// Pure, literal text operations corresponding to std/cstd.mika. Do not
// stringify non-text arguments; the Rust backend requires &str here too.
fn cstd_text(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    let optional_string = |text: Option<&str>| {
        text.map(|s| Value::some(Value::Str(s.to_owned())))
            .unwrap_or_else(Value::none)
    };
    Ok(match (name, args) {
        ("split_words", [Value::Str(text)]) => {
            let words = text
                .split_whitespace()
                .map(|word| Value::Str(word.to_owned()))
                .collect();
            Value::Vec(std::rc::Rc::new(std::cell::RefCell::new(words)))
        }
        ("split_once", [Value::Str(text), Value::Str(sep)]) => text
            .split_once(sep.as_str())
            .map(|(first, rest)| {
                Value::some(Value::Tuple(vec![
                    Value::Str(first.to_owned()),
                    Value::Str(rest.to_owned()),
                ]))
            })
            .unwrap_or_else(Value::none),
        ("strip_prefix", [Value::Str(text), Value::Str(prefix)]) => {
            optional_string(text.strip_prefix(prefix.as_str()))
        }
        ("strip_suffix", [Value::Str(text), Value::Str(suffix)]) => {
            optional_string(text.strip_suffix(suffix.as_str()))
        }
        _ => {
            let expected = if name == "split_words" {
                "one string"
            } else {
                "two strings"
            };
            return Err(RuntimeError::new(
                format!("{name} expects {expected}"),
                span,
            ));
        }
    })
}

// ===========================================================================
// fs
// ===========================================================================

fn fs(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    if let Some(result) = portable_fs(None, name, args, span) {
        return result;
    }
    let path = |i| arg_str(args, i, span);
    match name {
        // Strict OS primitives for std/walk.mika. Unlike the historical
        // list/size API, these must not silently hide incomplete results.
        "fs_entry" => {
            let p = path(0)?;
            // A trailing slash would otherwise dereference a symlink root.
            let entry = std::path::Path::new(&p).components().as_path();
            let meta = std::fs::symlink_metadata(entry)
                .map_err(|e| RuntimeError::new(format!("fs_entry: {p}: {e}"), span))?;
            #[cfg(windows)]
            let skip = {
                use std::os::windows::fs::MetadataExt;
                // Also skip directory junctions and other reparse points.
                meta.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let skip = meta.file_type().is_symlink();
            let (kind, size) = if !skip && meta.is_file() {
                let n = i64::try_from(meta.len()).map_err(|_| {
                    RuntimeError::new(format!("fs_entry: {p}: byte length exceeds int"), span)
                })?;
                ("file", n)
            } else if !skip && meta.is_dir() {
                ("directory", 0)
            } else {
                ("other", 0)
            };
            let name = std::path::Path::new(&p)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            Ok(Value::Tuple(vec![
                Value::Str(kind.into()),
                Value::Str(name.into()),
                Value::Int(size),
            ]))
        }
        "fs_children" => {
            let p = path(0)?;
            let fail = |e| RuntimeError::new(format!("fs_children: {p}: {e}"), span);
            let mut paths = Vec::new();
            for entry in std::fs::read_dir(&p).map_err(fail)? {
                let entry = entry.map_err(fail)?.path();
                paths.push(entry.into_os_string().into_string().map_err(|_| {
                    RuntimeError::new(format!("fs_children: {p}: non-UTF-8 path"), span)
                })?);
            }
            Ok(vec_of_strings(paths))
        }
        "read" | "read_lines" => Ok(Value::Str(
            std::fs::read_to_string(path(0)?).unwrap_or_default(),
        )),
        "write" => Ok(Value::Bool(std::fs::write(path(0)?, path(1)?).is_ok())),
        "append" => {
            let p = path(0)?;
            let data = path(1)?;
            let r = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .and_then(|mut f| f.write_all(data.as_bytes()));
            Ok(Value::Bool(r.is_ok()))
        }
        "exists" => Ok(Value::Bool(std::path::Path::new(&path(0)?).exists())),
        "is_file" => Ok(Value::Bool(std::path::Path::new(&path(0)?).is_file())),
        "is_dir" => Ok(Value::Bool(std::path::Path::new(&path(0)?).is_dir())),
        "mkdir" => Ok(Value::Bool(std::fs::create_dir_all(path(0)?).is_ok())),
        "remove_file" => Ok(Value::Bool(std::fs::remove_file(path(0)?).is_ok())),
        "remove_dir" => Ok(Value::Bool(std::fs::remove_dir_all(path(0)?).is_ok())),
        "copy" => Ok(Value::Bool(std::fs::copy(path(0)?, path(1)?).is_ok())),
        "rename" => Ok(Value::Bool(std::fs::rename(path(0)?, path(1)?).is_ok())),
        "size" => Ok(Value::Int(
            std::fs::metadata(path(0)?)
                .map(|m| m.len() as i64)
                .unwrap_or(-1),
        )),
        "list" => {
            let mut names = Vec::new();
            if let Ok(rd) = std::fs::read_dir(path(0)?) {
                for e in rd.flatten() {
                    names.push(e.file_name().to_string_lossy().into_owned());
                }
            }
            names.sort();
            Ok(vec_of_strings(names))
        }
        _ => Err(RuntimeError::new(
            format!("fs::{name} not implemented"),
            span,
        )),
    }
}

// ===========================================================================
// time
// ===========================================================================

fn unix_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn time(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    match name {
        "now_ms" | "mono_ms" => Ok(Value::Int(unix_millis())),
        "now_secs" => Ok(Value::Int(unix_millis() / 1000)),
        "now_nanos" => Ok(Value::Int(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as i64)
                .unwrap_or(0),
        )),
        "sleep_ms" => {
            let ms = arg_int(args, 0, span)?;
            std::thread::sleep(std::time::Duration::from_millis(ms.max(0) as u64));
            Ok(Value::Unit)
        }
        "sleep_secs" => {
            let s = arg_int(args, 0, span)?;
            std::thread::sleep(std::time::Duration::from_secs(s.max(0) as u64));
            Ok(Value::Unit)
        }
        "iso8601" | "now_iso" => {
            // Simplified ISO8601 in UTC from epoch seconds.
            let secs = if name == "iso8601" && !args.is_empty() {
                arg_int(args, 0, span)?
            } else {
                unix_millis() / 1000
            };
            Ok(Value::Str(iso_from_epoch(secs)))
        }
        _ => Err(RuntimeError::new(
            format!("time::{name} not implemented"),
            span,
        )),
    }
}

/// Formats epoch seconds (UTC) as `YYYY-MM-DDTHH:MM:SSZ` (Howard
/// Hinnant's civil-date algorithm).
fn iso_from_epoch(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

// ===========================================================================
// url
// ===========================================================================

fn url(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    match name {
        "encode" | "encode_component" => Ok(Value::Str(percent_encode(&arg_str(args, 0, span)?))),
        "decode" => Ok(Value::Str(percent_decode(&arg_str(args, 0, span)?))),
        "join" => {
            let base = arg_str(args, 0, span)?;
            let path = arg_str(args, 1, span)?;
            let joined = format!(
                "{}/{}",
                base.trim_end_matches('/'),
                path.trim_start_matches('/')
            );
            Ok(Value::Str(joined))
        }
        "query2" if args.len() == 4 => {
            // The documented form of std/url.mika; a blank key is skipped.
            let mut pairs = Vec::new();
            for at in [0, 2] {
                let k = arg_str(args, at, span)?;
                let v = arg_str(args, at + 1, span)?;
                if !k.is_empty() {
                    pairs.push(format!("{}={}", percent_encode(&k), percent_encode(&v)));
                }
            }
            Ok(Value::Str(pairs.join("&")))
        }
        "query2" => {
            // query2(k1, v1) → "k1=v1" (minimal encoded form).
            let k = arg_str(args, 0, span)?;
            let v = arg_str(args, 1, span)?;
            Ok(Value::Str(format!(
                "{}={}",
                percent_encode(&k),
                percent_encode(&v)
            )))
        }
        _ => Err(RuntimeError::new(
            format!("url::{name} not implemented"),
            span,
        )),
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            // Byte-oriented decoding: malformed percent escapes may contain
            // UTF-8, so slicing the string at arbitrary byte offsets can panic.
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ===========================================================================
// net
// ===========================================================================

fn net(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    match name {
        "resolve" => {
            let host = arg_str(args, 0, span)?;
            let addrs = format!("{host}:0")
                .to_socket_addrs()
                .map(|it| it.map(|a| a.ip().to_string()).collect::<Vec<_>>())
                .unwrap_or_default();
            Ok(vec_of_strings(addrs))
        }
        "local_ip" => {
            // UDP trick: connecting to an external host reveals the local route IP.
            let ip = std::net::UdpSocket::bind("0.0.0.0:0")
                .and_then(|s| {
                    s.connect("8.8.8.8:80")?;
                    s.local_addr()
                })
                .map(|a| a.ip().to_string())
                .unwrap_or_else(|_| "127.0.0.1".into());
            Ok(Value::Str(ip))
        }
        "is_port_open" => {
            let host = arg_str(args, 0, span)?;
            let port = arg_int(args, 1, span)?;
            let ok = format!("{host}:{port}")
                .to_socket_addrs()
                .ok()
                .and_then(|mut it| it.next())
                .map(|addr| TcpStream::connect_timeout(&addr, Duration::from_millis(800)).is_ok())
                .unwrap_or(false);
            Ok(Value::Bool(ok))
        }
        "tcp_request" => {
            let addr = arg_str(args, 0, span)?;
            let payload = arg_str(args, 1, span)?;
            let resp = (|| -> std::io::Result<String> {
                let mut s = TcpStream::connect(&addr)?;
                s.set_read_timeout(Some(Duration::from_secs(3)))?;
                s.write_all(payload.as_bytes())?;
                let mut buf = String::new();
                let _ = s.read_to_string(&mut buf);
                Ok(buf)
            })();
            match resp {
                Ok(s) => Ok(Value::Str(s)),
                Err(e) => Err(RuntimeError::new(format!("tcp_request failed: {e}"), span)),
            }
        }
        _ => Err(RuntimeError::new(
            format!("net::{name} not implemented"),
            span,
        )),
    }
}

// ===========================================================================
// ws — minimal WebSocket client (RFC 6455) over ws:// (plain TcpStream).
// Graceful degradation: with no server, `request` returns "" and `send` returns
// false (instead of an error), so the program keeps running.
// ===========================================================================

fn ws(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    let url = arg_str(args, 0, span)?;
    let msg = arg_str(args, 1, span)?;
    match name {
        "request" => Ok(Value::Str(
            ws_exchange(&url, &msg, true).unwrap_or_default(),
        )),
        "send" => Ok(Value::Bool(ws_exchange(&url, &msg, false).is_some())),
        _ => Err(RuntimeError::new(
            format!("ws::{name} not implemented"),
            span,
        )),
    }
}

/// Connects, performs the handshake, sends a text frame and (if `want_reply`) reads
/// the response. Returns `Some(payload)` on success, `None` on any failure.
fn ws_exchange(url: &str, msg: &str, want_reply: bool) -> Option<String> {
    use std::net::TcpStream;
    use std::time::Duration;

    let rest = url.strip_prefix("ws://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = authority.split(':').next().unwrap_or(authority);

    let mut stream = TcpStream::connect(authority).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .ok()?;

    let handshake = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(handshake.as_bytes()).ok()?;

    let mut buf = [0u8; 1024];
    let n = stream.read(&mut buf).ok()?;
    if !String::from_utf8_lossy(&buf[..n]).contains("101") {
        return None;
    }

    // Masked text frame (client MUST mask).
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    let payload = msg.as_bytes();
    let mut frame = vec![0x81u8];
    if payload.len() < 126 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    stream.write_all(&frame).ok()?;

    if !want_reply {
        return Some(String::new());
    }

    let n = stream.read(&mut buf).ok()?;
    if n < 2 {
        return Some(String::new());
    }
    let len0 = (buf[1] & 0x7F) as usize;
    let (len, off) = if len0 < 126 {
        (len0, 2)
    } else if len0 == 126 {
        (u16::from_be_bytes([buf[2], buf[3]]) as usize, 4)
    } else {
        return Some(String::new());
    };
    let end = (off + len).min(n);
    Some(String::from_utf8_lossy(&buf[off..end]).into_owned())
}
