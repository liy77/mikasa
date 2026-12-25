//! Import resolution for Astra.
//!
//! - `import { f } from cstd|http|fs|...` → native stdlib (resolved at runtime).
//! - `import { f } from mod` with a sibling `mod.mika` / `mod.crs` → parsed and
//!   **merged** into the program (recursive, with cycle guard).
//! - `import { f } from mod` with a sibling `mod.rs` → collected as
//!   [`RsImport`] for the wasm bridge (plain `pub fn` or `extern "C"`). The
//!   legacy [`LoadOutcome::NeedsCforge`] path remains for callers that don't
//!   collect Rust imports.

use crate::bytecode;
use mikasa_syntax::program::{parse_program, ImportKind, Item, Program};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The `cstd` module source — the single source of truth, shared with cforge.
/// Bundled so Astra interprets the *same* code instead of duplicating it.
const CSTD_SRC: &str = include_str!("../../../std/cstd.mika");

/// `cstd` functions whose bodies use Rust-std builder/iterator chains (or `<<`
/// shifts) the interpreter can't walk — these stay implemented natively in
/// [`crate::stdlib`] and are NOT merged from the source.
const CSTD_NATIVE: &[&str] = &[
    "run",
    "list_dir",
    "append_file",
    "rand_int",
    // Long-lived process pipes (stdout/stderr line queues + stdin write).
    "proc_spawn",
    "proc_write_line",
    "proc_try_stdout",
    "proc_try_stderr",
    "proc_alive",
    "proc_kill",
    "which",
    // `astra run file -- …` trailing argv (native so we don't walk `.skip().collect()`).
    "args",
    // `std::env::var(...).unwrap_or_default()` — Result methods aren't walked yet.
    "env",
];

pub enum LoadOutcome {
    /// Program ready to interpret (local imports merged; native stdlib).
    Program(Program),
    /// There is a `.rs` import (module `name`, file `path`): use cforge.
    NeedsCforge { module: String, rs_path: PathBuf },
}

/// An `import { a, b } from foo` resolved to a sibling `foo.rs` — to be run via
/// embedded wasm (see [`crate::wasm`]) instead of delegating to cforge.
pub struct RsImport {
    pub names: Vec<String>,
    pub rs_path: PathBuf,
}

impl RsImport {
    pub fn instantiate(&self) -> Result<Rc<RefCell<crate::wasm::WasmRuntime>>, String> {
        let runtime = crate::wasm::WasmRuntime::from_rs_named(&self.rs_path, &self.names)
            .map_err(|e| format!("could not run {} via wasm ({e})", self.rs_path.display()))?;
        if let Some(missing) = self.names.iter().find(|name| !runtime.exports(name)) {
            return Err(format!(
                "`{missing}` from {} is not exported after wrap",
                self.rs_path.display()
            ));
        }
        Ok(Rc::new(RefCell::new(runtime)))
    }
}

/// The fully-resolved input to run: the (Mikasa) program, plus the Rust to run
/// via wasm — either as `.rs` files still to compile ([`RsImport`]) or as
/// already-compiled modules embedded in a `.loy` ([`bytecode::WasmModule`]).
pub struct Resolved {
    pub program: Program,
    pub rs_imports: Vec<RsImport>,
    pub wasm_modules: Vec<bytecode::WasmModule>,
}

/// Like [`resolve_source`], but instead of bailing to `NeedsCforge` at the first
/// `.rs` import, it **collects** the Rust imports so the caller can run them via
/// embedded wasm. For a `.loy`, surfaces the embedded wasm modules directly.
pub fn resolve_runnable_wasm(path: &Path) -> Result<Resolved, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    if bytecode::is_bytecode(&bytes) {
        let (program, wasm_modules) = bytecode::load(&bytes)?;
        return Ok(Resolved {
            program,
            rs_imports: Vec::new(),
            wasm_modules,
        });
    }
    let src = String::from_utf8(bytes).map_err(|_| "file is not UTF-8 or .loy".to_string())?;
    resolve_source_wasm(&src, path)
}

/// Resolve imports from a source buffer as if it were read from `path`.
pub fn resolve_source_wasm(src: &str, path: &Path) -> Result<Resolved, String> {
    let mut rs_imports = Vec::new();
    let LoadOutcome::Program(program) = collect_source(src, path, Some(&mut rs_imports))? else {
        unreachable!("Rust imports are collected by this entry point");
    };
    Ok(Resolved {
        program,
        rs_imports,
        wasm_modules: Vec::new(),
    })
}

/// Is a module part of the native stdlib (resolved at runtime)?
fn is_stdlib(module: &str) -> bool {
    crate::stdlib::handles(module) || crate::stdlib_ext::handles(module)
}

/// Loads a file for execution: `.loy` bytecode (already self-contained) or
/// `.crs` source with local imports resolved.
pub fn load_runnable(path: &Path) -> Result<LoadOutcome, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    if bytecode::is_bytecode(&bytes) {
        let (prog, _wasm) = bytecode::load(&bytes)?;
        return Ok(LoadOutcome::Program(prog));
    }
    let src = String::from_utf8(bytes).map_err(|_| "file is not UTF-8 or .loy".to_string())?;
    resolve_source(&src, path)
}

/// Parses `src` (from `path`) and recursively merges local `.crs` imports.
/// Stops at the first `.rs` import found.
pub fn resolve_source(src: &str, path: &Path) -> Result<LoadOutcome, String> {
    collect_source(src, path, None)
}

fn collect_source(
    src: &str,
    path: &Path,
    rs_imports: Option<&mut Vec<RsImport>>,
) -> Result<LoadOutcome, String> {
    let prog = parse_source(src, path)?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let mut merged = Vec::new();
    let mut visited = HashSet::new();
    if let Ok(canon) = path.canonicalize() {
        visited.insert(canon);
    }
    if let Some(rs) = collect(prog.items, base, &mut merged, &mut visited, rs_imports)? {
        return Ok(rs);
    }
    Ok(LoadOutcome::Program(Program {
        items: merged,
        ..prog
    }))
}

fn parse_source(src: &str, path: &Path) -> Result<Program, String> {
    let prog = parse_program(src);
    if !prog.errors.is_empty() {
        let msg = prog
            .errors
            .iter()
            .map(|e| format!("{}: syntax error: {}", path.display(), e.message))
            .collect::<Vec<_>>()
            .join("\n");
        return Err(msg);
    }
    Ok(prog)
}

/// Appends `items` to `out`, resolving local imports. Returns
/// `Some(NeedsCforge)` if it encounters a `.rs`.
fn collect(
    items: Vec<Item>,
    base: &Path,
    out: &mut Vec<Item>,
    visited: &mut HashSet<PathBuf>,
    mut rs_imports: Option<&mut Vec<RsImport>>,
) -> Result<Option<LoadOutcome>, String> {
    for item in items {
        if let Item::Import {
            path: module, kind, ..
        } = &item
        {
            // item imports with a simple module (not path/url, not "./x.rs")
            let module = module.trim_matches('"').trim_matches('\'');

            // `import("file.mika")` — merge that source file (dynamic file import).
            if matches!(kind, ImportKind::File) {
                let path = mikasa_syntax::file_import::resolve_import_path(base, module)?;
                let canon = path.canonicalize().unwrap_or_else(|_| path.clone());
                if visited.insert(canon) {
                    let sub_src = std::fs::read_to_string(&path).map_err(|e| {
                        format!("import({module:?}): could not read {}: {e}", path.display())
                    })?;
                    let sub = parse_source(&sub_src, &path)?;
                    let sub_base = path.parent().unwrap_or(base).to_path_buf();
                    if let Some(rs) = collect(
                        sub.items,
                        &sub_base,
                        out,
                        visited,
                        rs_imports.as_deref_mut(),
                    )? {
                        return Ok(Some(rs));
                    }
                }
                // Don't keep the `import("…")` item — contents are already merged.
                continue;
            }

            if is_stdlib(module) {
                // `cstd` is interpreted from its Mikasa source (single source of
                // truth) — merge the imported functions so the interpreter runs
                // them. The few native-only ones (CSTD_NATIVE) resolve through
                // the stdlib dispatch instead and are skipped here.
                if mikasa_syntax::ext::is_stdlib(module) {
                    if let Item::Import { kind, .. } = &item {
                        merge_cstd(kind, out);
                    }
                }
                out.push(item);
                continue;
            }
            // `import ... from "./foo.rs"` / `from foo` with sibling `foo.rs`.
            let rs_candidate = sibling(base, module, "rs");
            if let Some(rs) = &rs_candidate {
                if rs.is_file() {
                    // In wasm mode, collect the Rust import (the caller compiles
                    // it to wasm — wrapping plain `pub fn` when needed).
                    match (rs_imports.as_deref_mut(), kind) {
                        (Some(acc), ImportKind::Items(names)) => {
                            acc.push(RsImport {
                                names: names.clone(),
                                rs_path: rs.clone(),
                            });
                            out.push(item);
                            continue;
                        }
                        (Some(acc), ImportKind::Glob | ImportKind::Alias(_)) => {
                            let names = crate::wasm::list_wrappable_fns(rs)
                                .map_err(|e| format!("import * from {module}: {e}"))?;
                            if names.is_empty() {
                                return Err(format!(
                                    "import * from {module}: no wrappable pub fn \
                                     with a supported Astra wasm signature in {}",
                                    rs.display()
                                ));
                            }
                            acc.push(RsImport {
                                names,
                                rs_path: rs.clone(),
                            });
                            out.push(item);
                            continue;
                        }
                        _ => {
                            return Ok(Some(LoadOutcome::NeedsCforge {
                                module: module.to_string(),
                                rs_path: rs.clone(),
                            }));
                        }
                    }
                }
            }
            // `.mika` first (recommended), then the legacy `.crs`.
            let crs_candidate = mikasa_syntax::ext::SOURCE_EXTS
                .iter()
                .find_map(|ext| sibling(base, module, ext));
            if let Some(crs) = crs_candidate {
                if crs.is_file() {
                    let canon = crs.canonicalize().unwrap_or(crs.clone());
                    if visited.insert(canon) {
                        let sub_src = std::fs::read_to_string(&crs)
                            .map_err(|e| format!("could not read {}: {e}", crs.display()))?;
                        let sub = parse_source(&sub_src, &crs)?;
                        let sub_base = crs.parent().unwrap_or(base).to_path_buf();
                        if let Some(rs) = collect(
                            sub.items,
                            &sub_base,
                            out,
                            visited,
                            rs_imports.as_deref_mut(),
                        )? {
                            return Ok(Some(rs));
                        }
                    }
                    // keep the import (harmless; the items were already merged)
                    out.push(item);
                    continue;
                }
            }
            // unknown module (e.g. Rust path in a signature) — preserve it.
            out.push(item);
        } else {
            out.push(item);
        }
    }
    Ok(None)
}

/// Merges the requested `cstd` functions (from the bundled [`CSTD_SRC`]) into
/// `out`. Honours the import list (`import { a, b } from cstd` brings only `a`,
/// `b`; `import * from cstd` brings all), skips the natively-handled functions
/// ([`CSTD_NATIVE`]), and never adds a name already present (so user definitions
/// and repeat imports don't duplicate). The source's own parse errors (the
/// native-only functions use constructs the AST parser can't lower) are ignored
/// — those items simply aren't merged.
fn merge_cstd(kind: &ImportKind, out: &mut Vec<Item>) {
    let wanted: Option<&[String]> = match kind {
        ImportKind::Items(names) => Some(names),
        ImportKind::Glob | ImportKind::Alias(_) | ImportKind::File => None, // None = take all eligible
    };
    let prog = parse_program(CSTD_SRC);
    for it in prog.items {
        let Item::Function { name, .. } = &it else {
            continue;
        };
        if CSTD_NATIVE.contains(&name.as_str()) {
            continue;
        }
        if let Some(names) = wanted {
            if !names.iter().any(|n| n == name) {
                continue;
            }
        }
        let already = out
            .iter()
            .any(|o| matches!(o, Item::Function { name: n, .. } if n == name));
        if already {
            continue;
        }
        out.push(it);
    }
}

/// Resolves `<base>/<module>.<ext>`. Accepts `module` as a simple name or a
/// relative path (`./foo`, `foo/bar`), with or without the extension already in the name.
fn sibling(base: &Path, module: &str, ext: &str) -> Option<PathBuf> {
    let m = module.trim_start_matches("./");
    if m.is_empty() || m.contains("::") {
        return None; // Rust path (std::num::…), not a local file
    }
    let p = base.join(m);
    if p.extension().and_then(|e| e.to_str()) == Some(ext) {
        Some(p)
    } else {
        Some(p.with_extension(ext))
    }
}
