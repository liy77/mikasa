//! Running imported Rust (`.rs`) inside Astra via WebAssembly.
//!
//! The interpreter can't execute Rust directly. Instead of delegating the whole
//! program to `cforge` (the old `NeedsCforge` path), Astra compiles each
//! imported `.rs` to a **`wasm32-unknown-unknown`** module once (cached by
//! content hash under `~/.astra/cache`), then runs it with an embedded
//! [`wasmi`] interpreter. Mikasa stays tree-walked (instant); only the Rust
//! leaves cross into wasm. This keeps `.ast` / `.loy` portable — wasm is itself
//! a platform-independent bytecode.
//!
//! **Supported ABI:** integer and floating scalars, UTF-8 strings,
//! `Vec<i64>`/`Vec<i32>`/`Vec<u8>`/`Vec<f64>`/`Vec<f32>`/`Vec<bool>`/
//! `Vec<String>`, `Option<i64>` and
//! `Result<i64, String>`.
//! Rich values cross guest linear memory through explicit length prefixes. The `.rs` may
//! export `#[no_mangle] pub extern "C"` directly, **or** declare ordinary
//! `pub fn` — Astra auto-generates an export-wrapper cdylib (with a tiny bump
//! allocator) so idiomatic Rust modules work from `.mika`.
//! An explicitly imported Cargo package is a separate path: it supplies its
//! own Wasm ABI exports and is built using its locked dependencies.
//!
//! Spec: `docs/superpowers/specs/2026-06-22-alloy-wasm-interop-design.md`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use wasmi::{Engine, Instance, Linker, Memory, Module, Store, Val, ValType, F32, F64};

mod call_cache;
mod cargo_bridge;
pub use cargo_bridge::compile_cargo_to_wasm;
pub(crate) use cargo_bridge::load_cargo_wasm;

/// A compiled+instantiated `.rs` module, ready to call.
pub struct WasmRuntime {
    store: Store<()>,
    instance: Instance,
    exports: call_cache::ExportCache,
    abi: call_cache::Abi,
    memory: Option<Memory>,
    params: Vec<Val>,
    results: Vec<Val>,
    scratch_next: usize,
}

impl WasmRuntime {
    /// Compiles a standalone Rust file and instantiates it.
    pub fn from_rs(rs_path: &Path) -> Result<Self, String> {
        Self::from_rs_named(rs_path, &[])
    }

    /// Like [`Self::from_rs`], but ensures every `name` is a callable export —
    /// generating an `extern "C"` wrapper around plain `pub fn` when needed.
    pub fn from_rs_named(rs_path: &Path, names: &[String]) -> Result<Self, String> {
        let bytes = compile_rs_to_wasm_named(rs_path, names)?;
        Self::from_wasm(&bytes)
    }

    /// Instantiates an in-memory wasm module.
    pub fn from_wasm(wasm: &[u8]) -> Result<Self, String> {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).map_err(|e| format!("invalid wasm: {e}"))?;
        Self::from_module(&module)
    }

    fn from_module(module: &Module) -> Result<Self, String> {
        let engine = module.engine();
        let mut store = Store::new(engine, ());
        let linker = <Linker<()>>::new(engine);
        let instance = linker
            .instantiate_and_start(&mut store, module)
            .map_err(|e| format!("wasm link/start failed: {e}"))?;
        let abi = call_cache::Abi::new(instance, &store);
        let memory = instance.get_memory(&store, "memory");
        Ok(Self {
            store,
            instance,
            exports: call_cache::ExportCache::default(),
            abi,
            memory,
            params: Vec::new(),
            results: Vec::new(),
            scratch_next: 64,
        })
    }

    fn memory(&self) -> Result<Memory, String> {
        self.memory
            .ok_or_else(|| "wasm module has no exported `memory`".to_string())
    }

    // Allocate first; only acquire the memory slice after the guest call,
    // because the allocator can grow linear memory and invalidate old slices.
    fn allocate(&mut self, len: usize) -> Result<(i32, i32), String> {
        let len = i32::try_from(len).map_err(|_| "wasm argument exceeds i32 length".to_string())?;
        let ptr = if let Some(func) = &self.abi.alloc {
            let arg = match func.signature.params().first() {
                Some(ValType::I32) => Val::I32(len),
                Some(ValType::I64) => Val::I64(i64::from(len)),
                _ => return Err("wasm allocator has unsupported signature".into()),
            };
            match func.call(&mut self.store, &mut self.results, "__astra_alloc", &[arg])? {
                Some(Val::I32(n)) => n,
                Some(Val::I64(n)) => {
                    i32::try_from(n).map_err(|_| "wasm allocator returned invalid address")?
                }
                _ => return Err("wasm allocator returned no address".into()),
            }
        } else {
            let start = self.scratch_next;
            self.scratch_next = start
                .checked_add(len as usize)
                .and_then(|n| n.checked_add(7))
                .map(|n| n & !7)
                .ok_or("wasm scratch allocation overflow")?;
            i32::try_from(start).map_err(|_| "wasm scratch address exceeds i32")?
        };
        if ptr < 0 || (ptr == 0 && len != 0) {
            return Err("wasm allocation failed".into());
        }
        Ok((ptr, len))
    }

    fn writable(&mut self, ptr: i32, len: i32) -> Result<&mut [u8], String> {
        let memory = self.memory()?;
        let data = memory.data_mut(&mut self.store);
        let start = ptr as usize;
        let end = start
            .checked_add(len as usize)
            .ok_or("wasm write address overflow")?;
        let limit = data.len();
        data.get_mut(start..end)
            .ok_or_else(|| format!("wasm memory too small for write ({end} > {limit})"))
    }

    /// Write bytes into guest memory via `__astra_alloc` (or at offset 64 as fallback).
    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<(i32, i32), String> {
        let region @ (ptr, len) = self.allocate(bytes.len())?;
        self.writable(ptr, len)?.copy_from_slice(bytes);
        Ok(region)
    }

    fn read_slice(&self, ptr: i32, len: i32) -> Result<&[u8], String> {
        if ptr < 0 || len < 0 {
            return Err("wasm memory read has negative address or length".into());
        }
        let data = self.memory()?.data(&self.store);
        let start = ptr as usize;
        let end = start
            .checked_add(len as usize)
            .ok_or("wasm read address overflow")?;
        data.get(start..end)
            .ok_or_else(|| format!("wasm memory read OOB ({end} > {})", data.len()))
    }

    /// Reads owned bytes from guest memory at `ptr`.
    pub fn read_bytes(&mut self, ptr: i32, len: i32) -> Result<Vec<u8>, String> {
        self.read_slice(ptr, len).map(<[u8]>::to_vec)
    }

    fn write_array<T>(
        &mut self,
        values: &[T],
        encode: impl Fn(&T) -> [u8; 8],
    ) -> Result<(i32, i32), String> {
        let size = values
            .len()
            .checked_mul(8)
            .ok_or("wasm vector byte length overflow")?;
        let (ptr, len) = self.allocate(size)?;
        let (chunks, _) = self.writable(ptr, len)?.as_chunks_mut::<8>();
        for (dest, value) in chunks.iter_mut().zip(values) {
            *dest = encode(value);
        }
        Ok((ptr, len / 8))
    }

    fn write_strings(&mut self, values: &[String]) -> Result<(i32, i32), String> {
        let size = values.iter().try_fold(0usize, |size, word| {
            size.checked_add(4)
                .and_then(|s| s.checked_add(word.len()))
                .ok_or("wasm string vector byte length overflow")
        })?;
        let (ptr, len) = self.allocate(size)?;
        let mut bytes = self.writable(ptr, len)?;
        for word in values {
            // The full buffer already fits in i32, so each word fits in u32.
            let (prefix, rest) = bytes.split_at_mut(4);
            prefix.copy_from_slice(&(word.len() as u32).to_le_bytes());
            let (dest, rest) = rest.split_at_mut(word.len());
            dest.copy_from_slice(word.as_bytes());
            bytes = rest;
        }
        Ok((ptr, len))
    }

    /// `true` if the module exports a callable function named `name`.
    pub fn exports(&self, name: &str) -> bool {
        self.instance.get_func(&self.store, name).is_some()
    }

    /// Calls an exported function with raw `i64` args, returning its result
    /// cast to `i64` (or `0` for unit). Prefer [`Self::call`] for typed args.
    pub fn call_i64(&mut self, name: &str, args: &[i64]) -> Result<i64, String> {
        let export = self.exports.resolve(&self.store, self.instance, name)?;
        let mut params = std::mem::take(&mut self.params);
        params.extend(args.iter().copied().map(Val::I64));
        let result = export.call(&mut self.store, &mut self.results, name, &params);
        params.clear();
        self.params = params;
        call_cache::result_as_i64(name, result?)
    }

    /// Calls an export, marshaling host args to its Wasm parameter types and
    /// lifting the result. Reusable buffers are returned even after a trap.
    pub fn call(&mut self, name: &str, args: &[WasmArg]) -> Result<WasmRet, String> {
        self.scratch_next = 64;
        // The wrapped guest resets its bump arena before each call. No guest
        // pointer or borrowed slice survives a call to that reset helper.
        if let Some(reset) = &self.abi.reset {
            let value = reset.call(&mut self.store, &mut self.results, "__astra_reset", &[])?;
            call_cache::result_as_i64("__astra_reset", value)?;
        }
        let function = self.exports.resolve(&self.store, self.instance, name)?;
        let mut params = std::mem::take(&mut self.params);
        let result = self
            .marshal(name, args, function.signature.params(), &mut params)
            .and_then(|()| function.call(&mut self.store, &mut self.results, name, &params));
        params.clear();
        self.params = params;
        self.lift(name, result?)
    }

    fn marshal(
        &mut self,
        name: &str,
        args: &[WasmArg],
        signature: &[ValType],
        values: &mut Vec<Val>,
    ) -> Result<(), String> {
        for arg in args {
            let (ptr, len) = match arg {
                WasmArg::Str(s) => self.write_bytes(s.as_bytes())?,
                WasmArg::VecI64(v) => self.write_array(v, |x| x.to_le_bytes())?,
                WasmArg::VecFloat(v) => self.write_array(v, |x| x.to_le_bytes())?,
                WasmArg::VecBool(v) => self.write_array(v, |x| i64::from(*x).to_le_bytes())?,
                WasmArg::VecString(v) => self.write_strings(v)?,
                WasmArg::OptionI64(value) => {
                    values.push(Val::I32(i32::from(value.is_some())));
                    values.push(Val::I64(value.unwrap_or(0)));
                    continue;
                }
                WasmArg::ResultI64String(value) => {
                    match value {
                        Ok(n) => {
                            values.extend([Val::I32(0), Val::I64(*n), Val::I32(0), Val::I32(0)])
                        }
                        Err(s) => {
                            let (ptr, len) = self.write_bytes(s.as_bytes())?;
                            values.extend([Val::I32(1), Val::I64(0), Val::I32(ptr), Val::I32(len)]);
                        }
                    }
                    continue;
                }
                other => {
                    let want = signature.get(values.len()).copied().unwrap_or(ValType::I64);
                    values.push(
                        marshal_arg(want, other)
                            .map_err(|e| format!("wasm call `{name}` arg: {e}"))?,
                    );
                    continue;
                }
            };
            values.extend([Val::I32(ptr), Val::I32(len)]);
        }
        if values.len() != signature.len() {
            return Err(format!(
                "wasm call `{name}`: expects {} wasm params, got {} after marshaling",
                signature.len(),
                values.len()
            ));
        }
        Ok(())
    }

    fn lift(&mut self, name: &str, raw: Option<Val>) -> Result<WasmRet, String> {
        if let Some(ret) = &self.abi.return_helpers {
            let kind = ret
                .kind
                .as_ref()
                .and_then(|f| {
                    let value = f
                        .call(&mut self.store, &mut self.results, "__astra_ret_kind", &[])
                        .ok()?;
                    call_cache::result_as_i64("__astra_ret_kind", value).ok()
                })
                .unwrap_or(0);
            if kind == 3 {
                return Err("wasm return value exceeds the wrapper arena".into());
            }
            let value = match kind {
                1 | 2 | 7 | 8 | 9 | 10 => {
                    let ptr =
                        ret.ptr
                            .call(&mut self.store, &mut self.results, "__astra_ret_ptr", &[])?;
                    let len =
                        ret.len
                            .call(&mut self.store, &mut self.results, "__astra_ret_len", &[])?;
                    let ptr = i32::try_from(call_cache::result_as_i64("__astra_ret_ptr", ptr)?)
                        .map_err(|_| "wasm return pointer exceeds i32")?;
                    let len = i32::try_from(call_cache::result_as_i64("__astra_ret_len", len)?)
                        .map_err(|_| "wasm return length exceeds i32")?;
                    let byte_len = if matches!(kind, 2 | 9 | 10) {
                        len.checked_mul(8).ok_or("wasm vector length overflow")?
                    } else {
                        len
                    };
                    let bytes = self.read_slice(ptr, byte_len)?;
                    Some(match kind {
                        1 => WasmRet::Str(
                            std::str::from_utf8(bytes)
                                .map_err(|e| format!("wasm string ret not utf-8: {e}"))?
                                .to_owned(),
                        ),
                        2 => WasmRet::VecI64(
                            bytes
                                .as_chunks::<8>()
                                .0
                                .iter()
                                .copied()
                                .map(i64::from_le_bytes)
                                .collect(),
                        ),
                        7 => WasmRet::ResultI64String(Err(std::str::from_utf8(bytes)
                            .map_err(|e| format!("wasm error ret not utf-8: {e}"))?
                            .to_owned())),
                        8 => WasmRet::VecString(decode_strings(bytes)?),
                        9 => WasmRet::VecFloat(
                            bytes
                                .as_chunks::<8>()
                                .0
                                .iter()
                                .copied()
                                .map(f64::from_le_bytes)
                                .collect(),
                        ),
                        10 => WasmRet::VecBool(
                            bytes
                                .as_chunks::<8>()
                                .0
                                .iter()
                                .copied()
                                .map(|x| i64::from_le_bytes(x) != 0)
                                .collect(),
                        ),
                        _ => unreachable!("matched rich byte returns"),
                    })
                }
                4 => Some(WasmRet::OptionI64(None)),
                5 | 6 => {
                    let num = ret
                        .num
                        .as_ref()
                        .ok_or("wasm export `__astra_ret_num` not found")?
                        .call(&mut self.store, &mut self.results, "__astra_ret_num", &[])?;
                    let num = call_cache::result_as_i64("__astra_ret_num", num)?;
                    Some(if kind == 5 {
                        WasmRet::OptionI64(Some(num))
                    } else {
                        WasmRet::ResultI64String(Ok(num))
                    })
                }
                _ => None,
            };
            if let Some(value) = value {
                // Legacy return markers are optional; tolerate a missing or
                // trapping clear just as the existing ABI did.
                if let Some(clear) = &ret.clear {
                    let _ =
                        clear.call(&mut self.store, &mut self.results, "__astra_ret_clear", &[]);
                }
                return Ok(value);
            }
        }

        Ok(match raw {
            None => WasmRet::Unit,
            Some(Val::I64(n)) => WasmRet::Int(n),
            Some(Val::I32(n)) => WasmRet::Int(n as i64),
            Some(Val::F64(n)) => WasmRet::Float(n.to_float()),
            Some(Val::F32(n)) => WasmRet::Float(n.to_float() as f64),
            Some(other) => return Err(format!("wasm call `{name}`: unsupported result {other:?}")),
        })
    }
}

/// Host-side value passed into a wasm export.
#[derive(Debug, Clone)]
pub enum WasmArg {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    VecI64(Vec<i64>),
    VecFloat(Vec<f64>),
    VecBool(Vec<bool>),
    VecString(Vec<String>),
    OptionI64(Option<i64>),
    ResultI64String(Result<i64, String>),
}

/// Host-side value returned from a wasm export.
#[derive(Debug, Clone, PartialEq)]
pub enum WasmRet {
    Unit,
    Int(i64),
    Float(f64),
    Str(String),
    VecI64(Vec<i64>),
    VecFloat(Vec<f64>),
    VecBool(Vec<bool>),
    VecString(Vec<String>),
    OptionI64(Option<i64>),
    ResultI64String(Result<i64, String>),
}

fn marshal_arg(want: ValType, got: &WasmArg) -> Result<Val, String> {
    match (want, got) {
        (ValType::I64, WasmArg::Int(n)) => Ok(Val::I64(*n)),
        (ValType::I64, WasmArg::Bool(b)) => Ok(Val::I64(*b as i64)),
        (ValType::I64, WasmArg::Float(f)) => Ok(Val::I64(*f as i64)),
        (ValType::I32, WasmArg::Int(n)) => Ok(Val::I32(*n as i32)),
        (ValType::I32, WasmArg::Bool(b)) => Ok(Val::I32(*b as i32)),
        (ValType::I32, WasmArg::Float(f)) => Ok(Val::I32(*f as i32)),
        (ValType::F64, WasmArg::Float(f)) => Ok(Val::F64(F64::from_float(*f))),
        (ValType::F64, WasmArg::Int(n)) => Ok(Val::F64(F64::from_float(*n as f64))),
        (ValType::F32, WasmArg::Float(f)) => Ok(Val::F32(F32::from_float(*f as f32))),
        (ValType::F32, WasmArg::Int(n)) => Ok(Val::F32(F32::from_float(*n as f32))),
        (want, got) => Err(format!("cannot pass {got:?} as {want:?}")),
    }
}

#[cfg(test)]
fn encode_strings(values: &[String]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    for value in values {
        let len = u32::try_from(value.len()).map_err(|_| "string exceeds u32 length")?;
        bytes.extend_from_slice(&len.to_le_bytes());
        bytes.extend_from_slice(value.as_bytes());
    }
    Ok(bytes)
}

fn decode_strings(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut values = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        let end = at.checked_add(4).ok_or("string vector length overflow")?;
        let header: [u8; 4] = bytes
            .get(at..end)
            .ok_or("truncated string vector length")?
            .try_into()
            .unwrap();
        let len = u32::from_le_bytes(header) as usize;
        at = end;
        let end = at
            .checked_add(len)
            .ok_or("string vector element overflow")?;
        let raw = bytes
            .get(at..end)
            .ok_or("truncated string vector element")?;
        values.push(
            String::from_utf8(raw.to_vec())
                .map_err(|e| format!("invalid UTF-8 in string vector: {e}"))?,
        );
        at = end;
    }
    Ok(values)
}

/// Compiles a single `.rs` file to a `wasm32-unknown-unknown` cdylib.
/// When `names` is non-empty, ensures those symbols are exported — wrapping
/// plain `pub fn` as needed.
pub fn compile_rs_to_wasm(rs_path: &Path) -> Result<Vec<u8>, String> {
    compile_rs_to_wasm_named(rs_path, &[])
}

/// Like [`compile_rs_to_wasm`], but wraps plain `pub fn` so every `name` is a
/// wasm export.
pub fn compile_rs_to_wasm_named(rs_path: &Path, names: &[String]) -> Result<Vec<u8>, String> {
    let src =
        std::fs::read(rs_path).map_err(|e| format!("could not read {}: {e}", rs_path.display()))?;
    let src_str = String::from_utf8_lossy(&src);

    // Plain `pub fn` cannot be exported directly. Avoid compiling the same
    // source twice when a wrapper is certain to be needed.
    if names.is_empty() {
        return compile_bytes_cached(&src, rs_path, None);
    }
    let mut already_exported = std::collections::HashSet::new();
    if src_str.contains("#[no_mangle]") || src_str.contains("#[unsafe(no_mangle)]") {
        let direct = compile_bytes_cached(&src, rs_path, None)?;
        if let Ok(rt) = WasmRuntime::from_wasm(&direct) {
            for name in names {
                if rt.exports(name) {
                    already_exported.insert(name.as_str());
                }
            }
            if already_exported.len() == names.len() {
                return Ok(direct);
            }
        }
    }

    // Ergonomics path: generate an `extern "C"` wrapper around plain `pub fn`.
    let sigs = scan_pub_fns(&src_str);
    let mut missing = Vec::new();
    let mut wrap_fns = Vec::new();
    for name in names {
        if already_exported.contains(name.as_str()) {
            continue;
        }
        match sigs.iter().find(|s| s.name == *name) {
            Some(sig) if sig.wasm_compatible() => wrap_fns.push(sig.clone()),
            Some(_) => {
                return Err(format!(
                    "`{name}` in {} uses types Astra's wasm bridge can't wrap yet \
                     (supported: numeric scalars, String/&str, numeric/string Vec, \
                     Option<i64>, Result<i64,String>)",
                    rs_path.display()
                ));
            }
            None => missing.push(name.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "could not find pub fn {} in {}",
            missing.join(", "),
            rs_path.display()
        ));
    }

    let wrapper = generate_wrapper(rs_path, &wrap_fns)?;
    compile_bytes_cached(wrapper.as_bytes(), rs_path, Some("wrap"))
}

/// Lists every `pub fn` name in `rs_path` that the wasm bridge can wrap.
/// Used for `import * from foo` when `foo.rs` is the sibling.
pub fn list_wrappable_fns(rs_path: &Path) -> Result<Vec<String>, String> {
    let src = std::fs::read_to_string(rs_path)
        .map_err(|e| format!("could not read {}: {e}", rs_path.display()))?;
    Ok(scan_pub_fns(&src)
        .into_iter()
        .filter(|s| s.wasm_compatible())
        .map(|s| s.name)
        .collect())
}

fn compile_bytes_cached(src: &[u8], rs_path: &Path, tag: Option<&str>) -> Result<Vec<u8>, String> {
    let mut key_bytes = src.to_vec();
    key_bytes.extend_from_slice(b"\0astra-wasm-abi-v6\0opt-level=2\0");
    key_bytes.extend_from_slice(rustc_identity().as_bytes());
    if let Some(t) = tag {
        key_bytes.extend_from_slice(b"\0tag:");
        key_bytes.extend_from_slice(t.as_bytes());
        // Absolute path feeds the `#[path = …]` wrapper — include it so a move
        // of the `.rs` doesn't reuse a stale wrapper pointing at the old place.
        key_bytes.extend_from_slice(b"\0path:");
        key_bytes.extend_from_slice(rs_path.to_string_lossy().as_bytes());
    }
    let hash = fnv1a(&key_bytes);
    let cache = cache_dir()?;
    let cached = cache.join(format!("{hash:016x}.wasm"));
    if let Ok(bytes) = std::fs::read(&cached) {
        return Ok(bytes);
    }

    let _ = std::fs::create_dir_all(&cache);
    // rustc derives the crate name from the source filename — use `_` not `.`
    // so names stay legal (`0391….wrap` was rejected).
    let src_file = if tag.is_some() {
        let p = cache.join(format!("{hash:016x}_wrap.rs"));
        std::fs::write(&p, src)
            .map_err(|e| format!("could not write wrapper {}: {e}", p.display()))?;
        p
    } else {
        rs_path.to_path_buf()
    };

    let tmp = cache.join(format!("{hash:016x}.wasm.tmp"));
    let mut cmd = std::process::Command::new(rustc_program());
    cmd.args([
        "--edition",
        "2021",
        "--target",
        "wasm32-unknown-unknown",
        "--crate-type",
        "cdylib",
        "-C",
        "opt-level=2",
        "-o",
    ])
    .arg(&tmp);
    if tag.is_some() {
        // Stable crate name independent of the hash filename.
        cmd.args(["--crate-name", "astra_rs_wrap"]);
    }
    let status = cmd
        .arg(&src_file)
        .status()
        .map_err(|e| format!("failed to launch rustc (is it installed?): {e}"))?;
    if !status.success() {
        return Err(format!(
            "rustc failed to compile {} to wasm",
            rs_path.display()
        ));
    }
    let bytes = std::fs::read(&tmp)
        .map_err(|e| format!("rustc produced no wasm for {}: {e}", rs_path.display()))?;
    let _ = std::fs::rename(&tmp, &cached);
    Ok(bytes)
}

fn rustc_program() -> String {
    std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into())
}

fn rustc_identity() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let program = rustc_program();
        let version = std::process::Command::new(&program)
            .arg("--version")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        format!("{program}\0{version}")
    })
}

/// ABI kind for wrapper / marshaling decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scalar {
    I64,
    I32,
    I8,
    I16,
    U8,
    U16,
    U32,
    U64,
    Isize,
    Usize,
    Bool,
    F64,
    F32,
    Unit,
    /// UTF-8 `&str` — wasm ABI `(ptr, len)`.
    StrRef,
    StrBorrowed,
    /// UTF-8 owned `String` — wasm ABI `(ptr, len)`.
    Str,
    /// `Vec<i64>` — wasm ABI is `(ptr: i32, len: i32)` of little-endian i64s.
    VecI64,
    VecRefI64,
    VecI32,
    VecRefI32,
    VecU8,
    VecRefU8,
    VecF64,
    VecRefF64,
    VecF32,
    VecRefF32,
    VecBool,
    VecRefBool,
    VecString,
    VecRefString,
    OptionI64,
    ResultI64String,
}

impl Scalar {
    fn parse(ty: &str) -> Option<Self> {
        let normalized = ty
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>();
        match normalized.as_str() {
            "" | "()" => Some(Self::Unit),
            "i64" => Some(Self::I64),
            "i32" => Some(Self::I32),
            "i8" => Some(Self::I8),
            "i16" => Some(Self::I16),
            "u8" => Some(Self::U8),
            "u16" => Some(Self::U16),
            "u32" => Some(Self::U32),
            "u64" => Some(Self::U64),
            "isize" => Some(Self::Isize),
            "usize" => Some(Self::Usize),
            "bool" => Some(Self::Bool),
            "f64" => Some(Self::F64),
            "f32" => Some(Self::F32),
            "String" => Some(Self::Str),
            "&String" => Some(Self::StrBorrowed),
            "&str" => Some(Self::StrRef),
            "Vec<i64>" | "Vec::<i64>" => Some(Self::VecI64),
            "&Vec<i64>" | "&[i64]" => Some(Self::VecRefI64),
            "Vec<i32>" | "Vec::<i32>" => Some(Self::VecI32),
            "&Vec<i32>" | "&[i32]" => Some(Self::VecRefI32),
            "Vec<u8>" | "Vec::<u8>" => Some(Self::VecU8),
            "&Vec<u8>" | "&[u8]" => Some(Self::VecRefU8),
            "Vec<f64>" | "Vec::<f64>" => Some(Self::VecF64),
            "&Vec<f64>" | "&[f64]" => Some(Self::VecRefF64),
            "Vec<f32>" | "Vec::<f32>" => Some(Self::VecF32),
            "&Vec<f32>" | "&[f32]" => Some(Self::VecRefF32),
            "Vec<bool>" | "Vec::<bool>" => Some(Self::VecBool),
            "&Vec<bool>" | "&[bool]" => Some(Self::VecRefBool),
            "Vec<String>" | "Vec::<String>" => Some(Self::VecString),
            "&Vec<String>" | "&[String]" => Some(Self::VecRefString),
            "Option<i64>" => Some(Self::OptionI64),
            "Result<i64,String>" => Some(Self::ResultI64String),
            _ => None,
        }
    }

    fn is_fat(&self) -> bool {
        matches!(
            self,
            Self::Str
                | Self::StrRef
                | Self::StrBorrowed
                | Self::VecI64
                | Self::VecRefI64
                | Self::VecI32
                | Self::VecRefI32
                | Self::VecU8
                | Self::VecRefU8
                | Self::VecF64
                | Self::VecRefF64
                | Self::VecF32
                | Self::VecRefF32
                | Self::VecBool
                | Self::VecRefBool
                | Self::VecString
                | Self::VecRefString
        )
    }

    fn wasm_param(self) -> &'static str {
        match self {
            Self::I64 | Self::U64 | Self::Isize | Self::Usize | Self::U32 | Self::Bool => "i64",
            Self::I32
            | Self::I8
            | Self::I16
            | Self::U8
            | Self::U16
            | Self::Str
            | Self::StrRef
            | Self::StrBorrowed
            | Self::VecI64
            | Self::VecRefI64
            | Self::VecI32
            | Self::VecRefI32
            | Self::VecU8
            | Self::VecRefU8
            | Self::VecF64
            | Self::VecRefF64
            | Self::VecF32
            | Self::VecRefF32
            | Self::VecBool
            | Self::VecRefBool
            | Self::VecString
            | Self::VecRefString => "i32",
            Self::OptionI64 | Self::ResultI64String => "i32",
            Self::F64 => "f64",
            Self::F32 => "f32",
            Self::Unit => "i64",
        }
    }

    fn wasm_ret(self) -> Option<&'static str> {
        match self {
            Self::Unit
            | Self::Str
            | Self::StrRef
            | Self::StrBorrowed
            | Self::VecI64
            | Self::VecRefI64
            | Self::VecI32
            | Self::VecRefI32
            | Self::VecU8
            | Self::VecRefU8
            | Self::VecF64
            | Self::VecRefF64
            | Self::VecF32
            | Self::VecRefF32
            | Self::VecBool
            | Self::VecRefBool
            | Self::VecString
            | Self::VecRefString => None,
            Self::OptionI64 | Self::ResultI64String => None,
            Self::I64 | Self::U64 | Self::Isize | Self::Usize | Self::U32 | Self::Bool => {
                Some("i64")
            }
            Self::I32 | Self::I8 | Self::I16 | Self::U8 | Self::U16 => Some("i32"),
            Self::F64 => Some("f64"),
            Self::F32 => Some("f32"),
        }
    }
}

#[derive(Debug, Clone)]
struct FnSig {
    name: String,
    params: Vec<Scalar>,
    ret: Scalar,
}

impl FnSig {
    fn wasm_compatible(&self) -> bool {
        self.params.iter().all(|p| *p != Scalar::Unit)
    }

    fn needs_alloc_runtime(&self) -> bool {
        self.params
            .iter()
            .any(|p| p.is_fat() || matches!(p, Scalar::OptionI64 | Scalar::ResultI64String))
            || self.ret.is_fat()
            || matches!(self.ret, Scalar::OptionI64 | Scalar::ResultI64String)
    }
}

/// Lightweight scan for top-level `pub fn` / `pub extern "C" fn` signatures.
/// Skips bodies; not a full Rust parser — good enough for the scalar interop
/// surface Astra supports today.
fn scan_pub_fns(src: &str) -> Vec<FnSig> {
    let stripped = strip_rust_comments(src);
    let bytes = stripped.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        // Match `pub` at a token boundary.
        if !at_ident(bytes, i, b"pub") {
            i += 1;
            continue;
        }
        let mut j = i + 3;
        j = skip_ws(bytes, j);
        // optional `unsafe`
        if at_ident(bytes, j, b"unsafe") {
            j = skip_ws(bytes, j + 6);
        }
        // optional `extern "C"` / `extern 'C'`
        if at_ident(bytes, j, b"extern") {
            j = skip_ws(bytes, j + 6);
            if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                let quote = bytes[j];
                j += 1;
                while j < bytes.len() && bytes[j] != quote {
                    j += 1;
                }
                if j < bytes.len() {
                    j += 1;
                }
                j = skip_ws(bytes, j);
            }
        }
        if !at_ident(bytes, j, b"fn") {
            i += 1;
            continue;
        }
        j = skip_ws(bytes, j + 2);
        let Some((name, next)) = read_ident(bytes, j) else {
            i += 1;
            continue;
        };
        j = skip_ws(bytes, next);
        if j >= bytes.len() || bytes[j] != b'(' {
            i += 1;
            continue;
        }
        let Some((params_src, after_params)) = read_balanced(bytes, j, b'(', b')') else {
            i += 1;
            continue;
        };
        j = skip_ws(bytes, after_params);
        let mut ret = Scalar::Unit;
        if j < bytes.len() && bytes[j] == b'-' && j + 1 < bytes.len() && bytes[j + 1] == b'>' {
            j = skip_ws(bytes, j + 2);
            let ty_end = j;
            let mut k = j;
            // type token until `{` `;` or `where`
            while k < bytes.len() {
                if bytes[k] == b'{' || bytes[k] == b';' {
                    break;
                }
                if at_ident(bytes, k, b"where") {
                    break;
                }
                k += 1;
            }
            let ty = stripped[ty_end..k].trim();
            match Scalar::parse(ty) {
                Some(s) => ret = s,
                None => {
                    // Unsupported return type — record as incompatible.
                    out.push(FnSig {
                        name,
                        params: vec![Scalar::Unit],
                        ret: Scalar::Unit,
                    });
                    i = k.max(i + 1);
                    continue;
                }
            }
            j = k;
        }
        let mut params = Vec::new();
        let mut ok = true;
        for part in split_top_level_commas(&params_src) {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            // `self` / `&self` — methods aren't wrappable at the cdylib root.
            if part == "self" || part.starts_with("&self") || part.starts_with("&mut self") {
                ok = false;
                break;
            }
            let ty = part.rsplit(':').next().unwrap_or("").trim();
            match Scalar::parse(ty) {
                Some(s) if s != Scalar::Unit => params.push(s),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            out.push(FnSig { name, params, ret });
        } else {
            out.push(FnSig {
                name,
                params: vec![Scalar::Unit],
                ret: Scalar::Unit,
            });
        }
        i = j.max(i + 1);
    }
    out
}

fn split_top_level_commas(src: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, ch) in src.char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&src[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&src[start..]);
    parts
}

fn generate_wrapper(rs_path: &Path, fns: &[FnSig]) -> Result<String, String> {
    let abs = rs_path
        .canonicalize()
        .unwrap_or_else(|_| rs_path.to_path_buf());
    // Escape for a Rust string literal in `#[path = "…"]`.
    let path_lit = abs
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let mut out = String::new();
    out.push_str("// Generated by Astra — export wrapper for plain `pub fn` Rust modules.\n");
    out.push_str("#![allow(dead_code, unused_imports, static_mut_refs)]\n");
    out.push_str(&format!("#[path = \"{path_lit}\"]\nmod __astra_rs;\n\n"));

    let needs_alloc = fns.iter().any(|f| f.needs_alloc_runtime());
    if needs_alloc {
        out.push_str(
            r#"static mut __ASTRA_HEAP: [u8; 1 << 20] = [0; 1 << 20];
static mut __ASTRA_BUMP: usize = 64;
static mut __ASTRA_RET_PTR: i32 = 0;
static mut __ASTRA_RET_LEN: i32 = 0;
static mut __ASTRA_RET_NUM: i64 = 0;
static mut __ASTRA_RET_KIND: i32 = 0; // 0=none 1=str 2=vec_i64 3=alloc_error 4/5=Option 6/7=Result

#[no_mangle]
pub extern "C" fn __astra_alloc(n: i32) -> i32 {
    unsafe {
        if n < 0 { return 0; }
        let n = n as usize;
        let off = __ASTRA_BUMP;
        let Some(end) = off.checked_add(n).and_then(|v| v.checked_add(7)).map(|v| v & !7) else { return 0; };
        if end > __ASTRA_HEAP.len() { return 0; }
        __ASTRA_BUMP = end;
        // Return absolute linear-memory address so host Memory writes match.
        __ASTRA_HEAP.as_mut_ptr().add(off) as i32
    }
}
#[no_mangle]
pub extern "C" fn __astra_reset() -> i32 {
    unsafe { __ASTRA_BUMP = 64; __ASTRA_RET_KIND = 0; }
    0
}
#[no_mangle]
pub extern "C" fn __astra_ret_ptr() -> i32 { unsafe { __ASTRA_RET_PTR } }
#[no_mangle]
pub extern "C" fn __astra_ret_len() -> i32 { unsafe { __ASTRA_RET_LEN } }
#[no_mangle]
pub extern "C" fn __astra_ret_kind() -> i32 { unsafe { __ASTRA_RET_KIND } }
#[no_mangle]
pub extern "C" fn __astra_ret_num() -> i64 { unsafe { __ASTRA_RET_NUM } }
#[no_mangle]
pub extern "C" fn __astra_ret_clear() -> i32 { unsafe { __ASTRA_RET_KIND = 0; 0 } }

fn __astra_read_str(ptr: i32, len: i32) -> String {
    // `ptr` is a wasm linear-memory address (same index the host writes).
    let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    String::from_utf8_lossy(slice).into_owned()
}
fn __astra_store_str(s: &str) {
    let bytes = s.as_bytes();
    let ptr = __astra_alloc(bytes.len() as i32);
    if ptr == 0 { unsafe { __ASTRA_RET_KIND = 3; } return; }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        __ASTRA_RET_PTR = ptr;
        __ASTRA_RET_LEN = bytes.len() as i32;
        __ASTRA_RET_KIND = 1;
    }
}
fn __astra_read_vec_i64(ptr: i32, len: i32) -> Vec<i64> {
    let nbytes = (len as usize) * 8;
    let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, nbytes) };
    slice.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect()
}
fn __astra_store_vec_i64(v: &[i64]) {
    let nbytes = v.len() * 8;
    let ptr = __astra_alloc(nbytes as i32);
    if ptr == 0 { unsafe { __ASTRA_RET_KIND = 3; } return; }
    unsafe {
        let dst = ptr as *mut u8;
        for (i, n) in v.iter().enumerate() {
            let b = n.to_le_bytes();
            std::ptr::copy_nonoverlapping(b.as_ptr(), dst.add(i * 8), 8);
        }
        __ASTRA_RET_PTR = ptr;
        __ASTRA_RET_LEN = v.len() as i32;
        __ASTRA_RET_KIND = 2;
    }
}
fn __astra_read_vec_str(ptr: i32, len: i32) -> Vec<String> {
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + 4 <= bytes.len() {
        let n = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 4;
        if n > bytes.len() - at { break; }
        out.push(String::from_utf8_lossy(&bytes[at..at + n]).into_owned());
        at += n;
    }
    out
}
fn __astra_store_vec_str(values: &[String]) {
    let mut bytes = Vec::new();
    for value in values {
        let Ok(len) = u32::try_from(value.len()) else { unsafe { __ASTRA_RET_KIND = 3; } return; };
        bytes.extend_from_slice(&len.to_le_bytes());
        bytes.extend_from_slice(value.as_bytes());
    }
    let Ok(len) = i32::try_from(bytes.len()) else { unsafe { __ASTRA_RET_KIND = 3; } return; };
    let ptr = __astra_alloc(len);
    if ptr == 0 { unsafe { __ASTRA_RET_KIND = 3; } return; }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        __ASTRA_RET_PTR = ptr;
        __ASTRA_RET_LEN = len;
        __ASTRA_RET_KIND = 8;
    }
}
fn __astra_read_vec_f64(ptr: i32, len: i32) -> Vec<f64> {
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, (len as usize) * 8) };
    bytes.chunks_exact(8).map(|chunk| f64::from_le_bytes(chunk.try_into().unwrap())).collect()
}
fn __astra_store_vec_f64(values: &[f64]) {
    let Ok(len) = i32::try_from(values.len()) else { unsafe { __ASTRA_RET_KIND = 3; } return; };
    let mut bytes = Vec::with_capacity(values.len() * 8);
    for value in values { bytes.extend_from_slice(&value.to_le_bytes()); }
    let ptr = __astra_alloc(bytes.len() as i32);
    if ptr == 0 { unsafe { __ASTRA_RET_KIND = 3; } return; }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        __ASTRA_RET_PTR = ptr;
        __ASTRA_RET_LEN = len;
        __ASTRA_RET_KIND = 9;
    }
}
fn __astra_read_vec_bool(ptr: i32, len: i32) -> Vec<bool> {
    __astra_read_vec_i64(ptr, len).into_iter().map(|n| n != 0).collect()
}
fn __astra_store_vec_bool(values: &[bool]) {
    let ints: Vec<i64> = values.iter().map(|b| i64::from(*b)).collect();
    __astra_store_vec_i64(&ints);
    unsafe { if __ASTRA_RET_KIND == 2 { __ASTRA_RET_KIND = 10; } }
}

"#,
        );
        // Export linear memory so the host can write string/vec args.
        out.push_str("#[no_mangle]\npub static mut memory: [u8; 0] = [];\n\n");
        // Actually wasm32 cdylib exports memory automatically from rustc —
        // remove the fake static; rustc always exports `memory`.
        // Keep bump heap only.
        // (Leave note — rustc wasm32-unknown-unknown cdylib exports memory.)
    }

    for f in fns {
        out.push_str("#[no_mangle]\n");
        out.push_str("pub extern \"C\" fn ");
        out.push_str(&f.name);
        out.push('(');
        let mut abi_i = 0;
        let mut first = true;
        for p in &f.params {
            if *p == Scalar::OptionI64 {
                if !first {
                    out.push_str(", ");
                }
                out.push_str(&format!("a{abi_i}_tag: i32, a{abi_i}_val: i64"));
                first = false;
                abi_i += 1;
            } else if *p == Scalar::ResultI64String {
                if !first {
                    out.push_str(", ");
                }
                out.push_str(&format!(
                    "a{abi_i}_tag: i32, a{abi_i}_val: i64, a{abi_i}_ptr: i32, a{abi_i}_len: i32"
                ));
                first = false;
                abi_i += 1;
            } else if p.is_fat() {
                if !first {
                    out.push_str(", ");
                }
                out.push_str(&format!("a{abi_i}_ptr: i32, a{abi_i}_len: i32"));
                first = false;
                abi_i += 1;
            } else {
                if !first {
                    out.push_str(", ");
                }
                out.push_str(&format!("a{abi_i}: {}", p.wasm_param()));
                first = false;
                abi_i += 1;
            }
        }
        out.push(')');
        if let Some(r) = f.ret.wasm_ret() {
            out.push_str(&format!(" -> {r}"));
        }
        out.push_str(" {\n");
        // Reconstruct Rust args.
        let mut call = format!("__astra_rs::{}(", f.name);
        for (i, p) in f.params.iter().enumerate() {
            if i > 0 {
                call.push_str(", ");
            }
            match p {
                Scalar::Bool => call.push_str(&format!("a{i} != 0")),
                Scalar::I64 => call.push_str(&format!("a{i}")),
                Scalar::I32 => call.push_str(&format!("a{i} as i32")),
                Scalar::I8 => call.push_str(&format!("a{i} as i8")),
                Scalar::I16 => call.push_str(&format!("a{i} as i16")),
                Scalar::U8 => call.push_str(&format!("a{i} as u8")),
                Scalar::U16 => call.push_str(&format!("a{i} as u16")),
                Scalar::U32 => call.push_str(&format!("a{i} as u32")),
                Scalar::U64 => call.push_str(&format!("a{i} as u64")),
                Scalar::Isize => call.push_str(&format!("a{i} as isize")),
                Scalar::Usize => call.push_str(&format!("a{i} as usize")),
                Scalar::F64 => call.push_str(&format!("a{i}")),
                Scalar::F32 => call.push_str(&format!("a{i} as f32")),
                Scalar::Str => call.push_str(&format!("__astra_read_str(a{i}_ptr, a{i}_len)")),
                Scalar::StrRef => {
                    call.push_str(&format!("__astra_read_str(a{i}_ptr, a{i}_len).as_str()"))
                }
                Scalar::StrBorrowed => {
                    call.push_str(&format!("&__astra_read_str(a{i}_ptr, a{i}_len)"))
                }
                Scalar::VecI64 => {
                    call.push_str(&format!("__astra_read_vec_i64(a{i}_ptr, a{i}_len)"))
                }
                Scalar::VecRefI64 => {
                    call.push_str(&format!("&__astra_read_vec_i64(a{i}_ptr, a{i}_len)"))
                }
                Scalar::VecI32 => call.push_str(&format!("__astra_read_vec_i64(a{i}_ptr, a{i}_len).into_iter().map(|n| n as i32).collect::<Vec<_>>()")),
                Scalar::VecRefI32 => call.push_str(&format!("&__astra_read_vec_i64(a{i}_ptr, a{i}_len).into_iter().map(|n| n as i32).collect::<Vec<_>>()")),
                Scalar::VecU8 => call.push_str(&format!("__astra_read_vec_i64(a{i}_ptr, a{i}_len).into_iter().map(|n| n as u8).collect::<Vec<_>>()")),
                Scalar::VecRefU8 => call.push_str(&format!("&__astra_read_vec_i64(a{i}_ptr, a{i}_len).into_iter().map(|n| n as u8).collect::<Vec<_>>()")),
                Scalar::VecF64 => call.push_str(&format!("__astra_read_vec_f64(a{i}_ptr, a{i}_len)")),
                Scalar::VecRefF64 => call.push_str(&format!("&__astra_read_vec_f64(a{i}_ptr, a{i}_len)")),
                Scalar::VecF32 => call.push_str(&format!("__astra_read_vec_f64(a{i}_ptr, a{i}_len).into_iter().map(|n| n as f32).collect::<Vec<_>>()")),
                Scalar::VecRefF32 => call.push_str(&format!("&__astra_read_vec_f64(a{i}_ptr, a{i}_len).into_iter().map(|n| n as f32).collect::<Vec<_>>()")),
                Scalar::VecBool => call.push_str(&format!("__astra_read_vec_bool(a{i}_ptr, a{i}_len)")),
                Scalar::VecRefBool => call.push_str(&format!("&__astra_read_vec_bool(a{i}_ptr, a{i}_len)")),
                Scalar::VecString => {
                    call.push_str(&format!("__astra_read_vec_str(a{i}_ptr, a{i}_len)"))
                }
                Scalar::VecRefString => {
                    call.push_str(&format!("&__astra_read_vec_str(a{i}_ptr, a{i}_len)"))
                }
                Scalar::OptionI64 => call.push_str(&format!("if a{i}_tag == 0 {{ None }} else {{ Some(a{i}_val) }}")),
                Scalar::ResultI64String => call.push_str(&format!("if a{i}_tag == 0 {{ Ok(a{i}_val) }} else {{ Err(__astra_read_str(a{i}_ptr, a{i}_len)) }}")),
                Scalar::Unit => {}
            }
        }
        call.push(')');
        match f.ret {
            Scalar::Unit => {
                out.push_str(&format!("    {call};\n"));
            }
            Scalar::Bool => {
                out.push_str(&format!("    if {call} {{ 1 }} else {{ 0 }}\n"));
            }
            Scalar::I64 | Scalar::U64 | Scalar::Isize | Scalar::Usize | Scalar::U32 => {
                out.push_str(&format!("    {call} as i64\n"));
            }
            Scalar::I32 | Scalar::I8 | Scalar::I16 | Scalar::U8 | Scalar::U16 => {
                out.push_str(&format!("    {call} as i32\n"));
            }
            Scalar::F64 => {
                out.push_str(&format!("    {call}\n"));
            }
            Scalar::F32 => {
                out.push_str(&format!("    {call} as f32\n"));
            }
            Scalar::Str | Scalar::StrRef | Scalar::StrBorrowed => {
                out.push_str(&format!("    let __s = {call};\n"));
                out.push_str("    __astra_store_str(__s.as_ref());\n");
            }
            Scalar::VecI64 | Scalar::VecRefI64 => {
                out.push_str(&format!("    let __v = {call};\n"));
                out.push_str("    __astra_store_vec_i64(&__v);\n");
            }
            Scalar::VecI32 | Scalar::VecRefI32 | Scalar::VecU8 | Scalar::VecRefU8 => {
                out.push_str(&format!("    let __v = {call};\n"));
                out.push_str("    __astra_store_vec_i64(&__v.iter().map(|n| *n as i64).collect::<Vec<_>>());\n");
            }
            Scalar::VecF64 | Scalar::VecRefF64 => {
                out.push_str(&format!("    let __v = {call};\n"));
                out.push_str("    __astra_store_vec_f64(&__v);\n");
            }
            Scalar::VecF32 | Scalar::VecRefF32 => {
                out.push_str(&format!("    let __v = {call};\n"));
                out.push_str("    __astra_store_vec_f64(&__v.iter().map(|n| *n as f64).collect::<Vec<_>>());\n");
            }
            Scalar::VecBool | Scalar::VecRefBool => {
                out.push_str(&format!("    let __v = {call};\n"));
                out.push_str("    __astra_store_vec_bool(&__v);\n");
            }
            Scalar::VecString | Scalar::VecRefString => {
                out.push_str(&format!("    let __v = {call};\n"));
                out.push_str("    __astra_store_vec_str(&__v);\n");
            }
            Scalar::OptionI64 => {
                out.push_str(&format!("    match {call} {{\n"));
                out.push_str(
                    "        Some(n) => unsafe { __ASTRA_RET_NUM = n; __ASTRA_RET_KIND = 5; },\n",
                );
                out.push_str("        None => unsafe { __ASTRA_RET_KIND = 4; },\n    }\n");
            }
            Scalar::ResultI64String => {
                out.push_str(&format!("    match {call} {{\n"));
                out.push_str(
                    "        Ok(n) => unsafe { __ASTRA_RET_NUM = n; __ASTRA_RET_KIND = 6; },\n",
                );
                out.push_str("        Err(s) => { __astra_store_str(&s); unsafe { if __ASTRA_RET_KIND == 1 { __ASTRA_RET_KIND = 7; } } },\n    }\n");
            }
        }
        out.push_str("}\n\n");
    }
    // Strip the fake memory static if we accidentally left a marker — we don't emit it above.
    Ok(out.replace("#[no_mangle]\npub static mut memory: [u8; 0] = [];\n\n", ""))
}

fn strip_rust_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            out.push(' ');
            out.push(' ');
            i += 2;
            while i < b.len() && b[i] != b'\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            out.push(' ');
            out.push(' ');
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                out.push(if b[i] == b'\n' { '\n' } else { ' ' });
                i += 1;
            }
            if i + 1 < b.len() {
                out.push(' ');
                out.push(' ');
                i += 2;
            }
            continue;
        }
        if b[i] == b'"' {
            out.push('"');
            i += 1;
            while i < b.len() {
                out.push(b[i] as char);
                if b[i] == b'\\' && i + 1 < b.len() {
                    out.push(b[i + 1] as char);
                    i += 2;
                    continue;
                }
                if b[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn at_ident(bytes: &[u8], i: usize, word: &[u8]) -> bool {
    if i + word.len() > bytes.len() {
        return false;
    }
    if &bytes[i..i + word.len()] != word {
        return false;
    }
    let before_ok = i == 0 || !is_ident_byte(bytes[i - 1]);
    let after = i + word.len();
    let after_ok = after >= bytes.len() || !is_ident_byte(bytes[after]);
    before_ok && after_ok
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn read_ident(bytes: &[u8], i: usize) -> Option<(String, usize)> {
    if i >= bytes.len() || !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        return None;
    }
    let mut j = i + 1;
    while j < bytes.len() && is_ident_byte(bytes[j]) {
        j += 1;
    }
    Some((String::from_utf8_lossy(&bytes[i..j]).into_owned(), j))
}

fn read_balanced(bytes: &[u8], start: usize, open: u8, close: u8) -> Option<(String, usize)> {
    if start >= bytes.len() || bytes[start] != open {
        return None;
    }
    let mut depth = 0i32;
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == open {
            depth += 1;
        } else if bytes[i] == close {
            depth -= 1;
            if depth == 0 {
                let inner = String::from_utf8_lossy(&bytes[start + 1..i]).into_owned();
                return Some((inner, i + 1));
            }
        }
        i += 1;
    }
    None
}

/// `~/.astra/cache` (created lazily), overridable via `ASTRA_CACHE_DIR`.
fn cache_dir() -> Result<PathBuf, String> {
    if let Ok(dir) = std::env::var("ASTRA_CACHE_DIR").or_else(|_| std::env::var("ALLOY_CACHE_DIR"))
    {
        return Ok(PathBuf::from(dir));
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "no HOME/USERPROFILE to locate the Astra cache".to_string())?;
    Ok(PathBuf::from(home).join(".astra").join("cache"))
}

/// FNV-1a 64-bit — a tiny, dependency-free content hash for cache keys.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instantiate_and_call_i64() {
        let wasm = wat::parse_str(
            r#"(module
                 (func (export "add") (param i64 i64) (result i64)
                   local.get 0 local.get 1 i64.add)
                 (func (export "noop")))"#,
        )
        .expect("wat");
        let mut rt = WasmRuntime::from_wasm(&wasm).expect("instantiate");
        assert!(rt.exports("add"));
        assert!(!rt.exports("missing"));
        assert_eq!(rt.call_i64("add", &[20, 22]).unwrap(), 42);
        assert_eq!(rt.call_i64("noop", &[]).unwrap(), 0);
        assert!(rt.call_i64("missing", &[]).is_err());
    }

    #[test]
    fn call_marshals_f64() {
        let wasm = wat::parse_str(
            r#"(module
                 (func (export "twice") (param f64) (result f64)
                   local.get 0 local.get 0 f64.add))"#,
        )
        .expect("wat");
        let mut rt = WasmRuntime::from_wasm(&wasm).expect("instantiate");
        match rt.call("twice", &[WasmArg::Float(1.5)]).unwrap() {
            WasmRet::Float(v) => assert!((v - 3.0).abs() < 1e-9),
            other => panic!("expected float, got {other:?}"),
        }
    }

    #[test]
    fn repeated_calls_reset_guest_argument_arena() {
        let wasm = wat::parse_str(
            r#"(module
                 (memory (export "memory") 1)
                 (global $next (mut i32) (i32.const 64))
                 (func (export "__astra_reset") (result i32)
                   i32.const 64 global.set $next i32.const 0)
                 (func (export "__astra_alloc") (param i64) (result i32)
                   (local $old i32)
                   global.get $next local.tee $old
                   local.get 0 i32.wrap_i64 i32.add global.set $next
                   local.get $old)
                 (func (export "first_byte") (param i32 i32) (result i32)
                   local.get 0 i32.load8_u))"#,
        )
        .unwrap();
        let mut rt = WasmRuntime::from_wasm(&wasm).unwrap();
        for _ in 0..1000 {
            assert!(matches!(
                rt.call("first_byte", &[WasmArg::Str("abc".into())])
                    .unwrap(),
                WasmRet::Int(97)
            ));
        }
        assert_eq!(rt.call_i64("__astra_alloc", &[1]).unwrap(), 67);
    }

    #[test]
    fn invalid_guest_memory_range_is_an_error() {
        let wasm = wat::parse_str(r#"(module (memory (export "memory") 1))"#).unwrap();
        let mut rt = WasmRuntime::from_wasm(&wasm).unwrap();
        assert!(rt.read_bytes(-1, 1).is_err());
        assert!(rt.read_bytes(1, -1).is_err());
    }

    #[test]
    fn direct_wasm_arguments_use_distinct_scratch_ranges() {
        let wasm = wat::parse_str(
            r#"(module
            (memory (export "memory") 1)
            (func (export "firsts") (param i32 i32 i32 i32) (result i32)
                local.get 0 i32.load8_u
                local.get 2 i32.load8_u
                i32.add))"#,
        )
        .unwrap();
        let mut rt = WasmRuntime::from_wasm(&wasm).unwrap();
        assert_eq!(
            rt.call(
                "firsts",
                &[WasmArg::Str("a".into()), WasmArg::Str("b".into())]
            )
            .unwrap(),
            WasmRet::Int(195)
        );
    }

    #[test]
    fn cache_key_is_content_addressed() {
        assert_eq!(fnv1a(b"abc"), fnv1a(b"abc"));
        assert_ne!(fnv1a(b"abc"), fnv1a(b"abd"));
    }

    #[test]
    fn string_vector_codec_rejects_truncation_and_preserves_unicode() {
        let values = vec!["olá".to_string(), "".to_string(), "😀".to_string()];
        let encoded = encode_strings(&values).unwrap();
        assert_eq!(decode_strings(&encoded).unwrap(), values);
        assert!(decode_strings(&encoded[..encoded.len() - 1]).is_err());
    }

    #[test]
    fn scans_plain_and_extern_fns() {
        let src = r#"
            // comment with pub fn fake() {}
            pub fn fib(n: i64) -> i64 { n }
            #[no_mangle]
            pub extern "C" fn add(a: i64, b: i64) -> i64 { a + b }
            pub fn flag(b: bool) -> bool { b }
            pub fn bad(s: String) -> String { s }
        "#;
        let sigs = scan_pub_fns(src);
        let names: Vec<_> = sigs.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"fib"));
        assert!(names.contains(&"add"));
        assert!(names.contains(&"flag"));
        assert!(names.contains(&"bad"));
        assert!(sigs
            .iter()
            .find(|s| s.name == "fib")
            .unwrap()
            .wasm_compatible());
        assert!(sigs
            .iter()
            .find(|s| s.name == "add")
            .unwrap()
            .wasm_compatible());
        assert!(sigs
            .iter()
            .find(|s| s.name == "flag")
            .unwrap()
            .wasm_compatible());
        assert!(
            sigs.iter()
                .find(|s| s.name == "bad")
                .unwrap()
                .wasm_compatible(),
            "String should be wrappable via ptr+len"
        );
        assert!(!names.contains(&"fake"));
    }

    #[test]
    fn wrapper_casts_bool() {
        let sig = FnSig {
            name: "flag".into(),
            params: vec![Scalar::Bool],
            ret: Scalar::Bool,
        };
        let w = generate_wrapper(Path::new("math.rs"), &[sig]).unwrap();
        assert!(w.contains("pub extern \"C\" fn flag(a0: i64) -> i64"));
        assert!(w.contains("a0 != 0"));
        assert!(w.contains("if __astra_rs::flag"));
    }

    #[test]
    fn wrapper_runs_common_rust_numeric_and_borrowed_types() {
        let path = std::env::temp_dir().join(format!("astra_bridge_{}.rs", std::process::id()));
        std::fs::write(
            &path,
            r#"
            #[no_mangle]
            pub extern "C" fn direct(a: i64) -> i64 { a * 2 }
            pub fn add(a: u32, b: u8) -> u64 { a as u64 + b as u64 }
            pub fn id(a: u32) -> u32 { a }
            pub fn length(s: &String) -> usize { s.len() }
            pub fn sum(xs: &[i64]) -> i64 { xs.iter().sum() }
            pub fn maybe(n: i64) -> Option<i64> { (n >= 0).then_some(n) }
            pub fn bump(v: Option<i64>) -> Option<i64> { v.map(|n| n + 1) }
            pub fn parse_num(s: &str) -> Result<i64, String> { s.parse::<i64>().map_err(|e| e.to_string()) }
            pub fn bump_result(v: Result<i64, String>) -> Result<i64, String> { v.map(|n| n + 1) }
            pub fn upper(values: Vec<String>) -> Vec<String> { values.into_iter().map(|s| s.to_uppercase()).collect() }
            pub fn join(values: &[String]) -> String { values.join(",") }
            pub fn checksum(data: &[u8]) -> u64 { data.iter().map(|n| *n as u64).sum() }
            pub fn bytes() -> Vec<u8> { vec![1, 2, 255] }
            pub fn sum_i32(data: Vec<i32>) -> i32 { data.into_iter().sum() }
            pub fn mean(values: &[f64]) -> f64 { values.iter().sum::<f64>() / values.len() as f64 }
            pub fn double_f32(values: Vec<f32>) -> Vec<f32> { values.into_iter().map(|n| n * 2.0).collect() }
            pub fn invert(values: Vec<bool>) -> Vec<bool> { values.into_iter().map(|b| !b).collect() }
        "#,
        )
        .unwrap();
        let names = vec![
            "direct".into(),
            "add".into(),
            "id".into(),
            "length".into(),
            "sum".into(),
            "maybe".into(),
            "bump".into(),
            "parse_num".into(),
            "bump_result".into(),
            "upper".into(),
            "join".into(),
            "checksum".into(),
            "bytes".into(),
            "sum_i32".into(),
            "mean".into(),
            "double_f32".into(),
            "invert".into(),
        ];
        let result = (|| {
            let mut rt = WasmRuntime::from_rs_named(&path, &names)?;
            assert_eq!(rt.call("direct", &[WasmArg::Int(21)])?, WasmRet::Int(42));
            assert_eq!(
                rt.call("add", &[WasmArg::Int(40), WasmArg::Int(2)])?,
                WasmRet::Int(42)
            );
            assert_eq!(
                rt.call("id", &[WasmArg::Int(u32::MAX as i64)])?,
                WasmRet::Int(u32::MAX as i64)
            );
            assert_eq!(
                rt.call("length", &[WasmArg::Str("abc".into())])?,
                WasmRet::Int(3)
            );
            assert_eq!(
                rt.call("sum", &[WasmArg::VecI64(vec![1, 2, 3])])?,
                WasmRet::Int(6)
            );
            assert_eq!(
                rt.call("maybe", &[WasmArg::Int(-1)])?,
                WasmRet::OptionI64(None)
            );
            assert_eq!(
                rt.call("bump", &[WasmArg::OptionI64(Some(41))])?,
                WasmRet::OptionI64(Some(42))
            );
            assert_eq!(
                rt.call("parse_num", &[WasmArg::Str("42".into())])?,
                WasmRet::ResultI64String(Ok(42))
            );
            assert!(matches!(
                rt.call("parse_num", &[WasmArg::Str("bad".into())])?,
                WasmRet::ResultI64String(Err(_))
            ));
            assert_eq!(
                rt.call("bump_result", &[WasmArg::ResultI64String(Ok(41))])?,
                WasmRet::ResultI64String(Ok(42))
            );
            assert_eq!(
                rt.call(
                    "bump_result",
                    &[WasmArg::ResultI64String(Err("bad".into()))]
                )?,
                WasmRet::ResultI64String(Err("bad".into()))
            );
            assert_eq!(
                rt.call(
                    "upper",
                    &[WasmArg::VecString(vec!["olá".into(), "".into()])]
                )?,
                WasmRet::VecString(vec!["OLÁ".into(), "".into()])
            );
            for _ in 0..128 {
                assert_eq!(
                    rt.call("upper", &[WasmArg::VecString(vec!["x".into()])])?,
                    WasmRet::VecString(vec!["X".into()])
                );
            }
            assert_eq!(
                rt.call("join", &[WasmArg::VecString(vec!["a".into(), "b".into()])])?,
                WasmRet::Str("a,b".into())
            );
            assert_eq!(
                rt.call("checksum", &[WasmArg::VecI64(vec![1, 2, 255])])?,
                WasmRet::Int(258)
            );
            assert_eq!(rt.call("bytes", &[])?, WasmRet::VecI64(vec![1, 2, 255]));
            assert_eq!(
                rt.call("sum_i32", &[WasmArg::VecI64(vec![10, 20])])?,
                WasmRet::Int(30)
            );
            assert_eq!(
                rt.call("mean", &[WasmArg::VecFloat(vec![1.0, 3.0])])?,
                WasmRet::Float(2.0)
            );
            assert_eq!(
                rt.call("double_f32", &[WasmArg::VecFloat(vec![1.5])])?,
                WasmRet::VecFloat(vec![3.0])
            );
            assert_eq!(
                rt.call("invert", &[WasmArg::VecBool(vec![true, false])])?,
                WasmRet::VecBool(vec![false, true])
            );
            Ok::<_, String>(())
        })();
        let _ = std::fs::remove_file(&path);
        result.unwrap();
    }
}
