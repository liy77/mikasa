//! Checked Mikasa source -> in-memory Wasm -> native Cranelift machine code.
//!
//! Host imports are checked output, UTF-8 data, vector storage, and the native service gateway.
//! No direct WASI, arbitrary dynamic host symbols, serialized native code, guest memory,
//! threads or interpreter fallback. Explicit trusted C-ABI calls go through the gateway.
//! Wasmtime owns the executable mappings. Project code calls only its safe API.

#![forbid(unsafe_code)]

mod bounds;
mod csv;
mod json;
mod lower;
mod text;

use crate::native_ir::vector::host::Heap;
use crate::{loader, native_cli, native_contract, native_ir};
use mikasa_syntax::config::ConfigTarget;
use std::{io::Write, path::Path, time::Instant};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, Strategy, Trap, TypedFunc};

/// A machine-code module, instantiated once. Owned text, checked result slots,
/// and vector storage are invocation-local. Only string literals persist.
pub struct JitProgram {
    store: Store<Host>,
    entry: TypedFunc<(), i64>,
    workers: Option<wasmtime::InstancePre<Host>>,
}

struct Host {
    strings: Vec<String>,
    vectors: Heap,
    gateway: native_ir::service::Gateway,
    text: text::Arena,
    docs: json::Documents,
    csv: csv::Tables,
    hosted_output: Option<(Vec<u8>, usize)>,
}

impl JitProgram {
    pub fn compile(path: &Path) -> Result<Self, String> {
        // Use the native contract and scalar rules without generating an
        // AOT image or invoking the x86 emitter to validate the source.
        // The JIT shares native cfg predicates but Cranelift targets this
        // process. In particular, macOS does not need a PE or ELF emitter.
        native_cli::check_source_path(path)?;
        let mut resolved = loader::resolve_native_source(path, ConfigTarget::host("native"))?;
        if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
            return Err("direct foreign Rust/Wasm imports are not supported by the JIT".into());
        }
        native_cli::link_jit_buffer(&mut resolved.program);
        crate::portable_host::link(&mut resolved.program, true)?;
        let allow_collection_reads = text::prepare(&mut resolved.program)?;
        let checked = native_contract::prepare_jit(resolved.program, allow_collection_reads)?;
        Self::compile_checked(&checked)
    }

    fn compile_checked(checked: &mikasa_syntax::program::Program) -> Result<Self, String> {
        let layout = native_ir::Layout::new_jit(checked)?;
        let ir = native_ir::typed::Program::check(&layout)?;
        let (bytes, strings) = lower::module(&ir)?;

        let mut config = Config::new();
        config
            .strategy(Strategy::Cranelift)
            .wasm_wide_arithmetic(true)
            .consume_fuel(true)
            .max_wasm_stack(512 * 1024);
        let engine = Engine::new(&config).map_err(|e| format!("JIT engine: {e:#}"))?;
        if engine.is_pulley() {
            return Err("this host lacks a native Cranelift JIT backend".into());
        }
        let module = Module::from_binary(&engine, &bytes)
            .map_err(|e| format!("JIT validation or compilation: {e:#}"))?;
        let mut store = Store::new(
            &engine,
            Host {
                strings,
                vectors: Heap::default(),
                gateway: native_ir::service::Gateway::default(),
                text: text::Arena::default(),
                docs: json::Documents::default(),
                csv: csv::Tables::default(),
                hosted_output: None,
            },
        );
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap("astra", "emit", emit)
            .map_err(|e| format!("JIT output binding: {e:#}"))?;
        linker
            .func_wrap(
                "astra",
                "utf8",
                |mut caller: Caller<'_, Host>,
                 id: i64,
                 mode: i32,
                 i: i64|
                 -> wasmtime::Result<i64> {
                    if mode == 2 {
                        let bytes = text::get(caller.data(), id)?
                            .len()
                            .min(text::get(caller.data(), i)?.len());
                        text::charge(&mut caller, bytes)?;
                        return Ok(i64::from(
                            text::get(caller.data(), id)? == text::get(caller.data(), i)?,
                        ));
                    }
                    let text = text::get(caller.data(), id)?;
                    match mode {
                        0 => Ok(text.len() as i64),
                        1 => Ok(usize::try_from(i)
                            .ok()
                            .and_then(|n| text.as_bytes().get(n))
                            .map_or(-1, |b| i64::from(*b))),
                        _ => wasmtime::bail!("invalid JIT UTF-8 operation"),
                    }
                },
            )
            .map_err(|e| format!("JIT UTF-8 binding: {e:#}"))?;
        if ir.has_text_data {
            linker
                .func_wrap("astra", "text_data", text::host_call)
                .map_err(|e| format!("JIT text binding: {e:#}"))?;
        }
        if ir.has_vectors {
            linker
                .func_wrap("astra", "vector", vector_call)
                .map_err(|e| format!("JIT vector binding: {e:#}"))?;
        }
        if ir.has_service {
            linker
                .func_wrap("astra", "service", service_call)
                .map_err(|e| format!("JIT native gateway binding: {e:#}"))?;
        }
        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|e| format!("JIT instantiation: {e:#}"))?;
        let entry = instance
            .get_typed_func::<(), i64>(&mut store, "run")
            .map_err(|e| format!("JIT entry: {e:#}"))?;
        let workers = if checked.items.iter().any(|item| matches!(item,mikasa_syntax::program::Item::Function{name,..} if name=="__mikasa_dispatch")) {
            Some(linker.instantiate_pre(&module).map_err(|e|e.to_string())?)
        } else {None};
        Ok(Self {
            store,
            entry,
            workers,
        })
    }

    /// Invoke the same machine-code entry with a new, finite fuel budget.
    pub fn execute(&mut self, fuel: u64) -> Result<(), String> {
        if fuel == 0 {
            return Err("fuel must be positive".into());
        }
        self.store.set_fuel(fuel).map_err(|e| e.to_string())?;
        if let Some(pre) = self.workers.clone() {
            let strings = self.store.data().strings.clone();
            let engine = self.store.engine().clone();
            self.store
                .data_mut()
                .gateway
                .portable
                .register(std::sync::Arc::new(move |session| {
                    let mut worker = Store::new(
                        &engine,
                        Host {
                            strings: strings.clone(),
                            vectors: Heap::default(),
                            gateway: Default::default(),
                            text: Default::default(),
                            docs: Default::default(),
                            csv: Default::default(),
                            hosted_output: None,
                        },
                    );
                    worker.data_mut().gateway.portable = session;
                    worker.set_fuel(fuel).map_err(|e| e.to_string())?;
                    let instance = pre.instantiate(&mut worker).map_err(|e| e.to_string())?;
                    let entry = instance
                        .get_typed_func::<(), i64>(&mut worker, "run")
                        .map_err(|e| e.to_string())?;
                    entry
                        .call(&mut worker, ())
                        .map_err(|e| format!("JIT worker: {e:#}"))?;
                    worker.data().gateway.portable.output()
                }));
        }
        let output = self.entry.call(&mut self.store, ());
        // This also handles unwinding from guest traps or a depleted fuel
        // budget. Subsequent executions cannot observe a failed run's heap.
        self.store.data_mut().vectors = Heap::default();
        self.store.data_mut().gateway = native_ir::service::Gateway::default();
        self.store.data_mut().text = text::Arena::default();
        self.store.data_mut().docs = json::Documents::default();
        self.store.data_mut().csv = csv::Tables::default();
        output.map_err(|e| {
            match e.downcast_ref::<Trap>() {
                Some(Trap::OutOfFuel) => "execution fuel exhausted".into(),
                Some(Trap::StackOverflow) => "call stack exhausted".into(),
                Some(
                    Trap::IntegerOverflow
                    | Trap::IntegerDivisionByZero
                    | Trap::UnreachableCodeReached,
                ) => {
                    // 'unreachable' is exclusively emitted for checked arithmetic.
                    "integer overflow or division by zero".into()
                }
                _ => format!("execution error: {e:#}"),
            }
        })?;
        Ok(())
    }
}

/// Shared CLI entry. Durations are wall time; execution includes guest output
/// and fuel reset. No Cargo/rustc subprocess is invoked.
/// Prefix of an error raised before the program started.
pub const UNSUPPORTED: &str = "JIT cannot compile this program: ";

pub fn run(path: &Path, repeat: u32, fuel: u64, timings: bool) -> Result<(), String> {
    // The Mikasa CLI itself runs inside Tokio. Synchronous guest services
    // such as QUIC own a runtime and cannot block the compiler's executor.
    // Keep the entire guest (including thread-affine resources) on one thread.
    if tokio::runtime::Handle::try_current().is_ok() {
        return std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("mikasa-jit".into())
                .stack_size(16 * 1024 * 1024)
                .spawn_scoped(scope, || run_session(path, repeat, fuel, timings))
                .map_err(|e| format!("could not start JIT worker: {e}"))?
                .join()
                .map_err(|_| "JIT worker panicked".to_owned())?
        });
    }
    run_session(path, repeat, fuel, timings)
}

fn run_session(path: &Path, repeat: u32, fuel: u64, timings: bool) -> Result<(), String> {
    if !(1..=10_000).contains(&repeat) || fuel == 0 {
        return Err("repeat must be 1..=10000 and fuel must be positive".into());
    }
    let start = Instant::now();
    // Nothing has run yet, so a caller may still pick another compiler.
    let mut program = JitProgram::compile(path).map_err(|e| format!("{UNSUPPORTED}{e}"))?;
    let compile_us = start.elapsed().as_micros();
    let start = Instant::now();
    for _ in 0..repeat {
        program.execute(fuel)?;
    }
    let run_us = start.elapsed().as_micros();
    if timings {
        eprintln!("astra jit: compile_us={compile_us} run_us={run_us} repeats={repeat}");
    }
    Ok(())
}

/// Compile the isolated hosted snapshot guest before invoking the read grant.
pub(crate) fn execute_hosted_snapshot(
    program: mikasa_syntax::program::Program,
    sentinel: &str,
    output_limit: usize,
    read: impl FnOnce() -> Result<String, String>,
) -> Result<Vec<u8>, String> {
    let checked = native_contract::prepare_jit(program, false)?;
    let mut guest = JitProgram::compile_checked(&checked)?;
    let host = guest.store.data_mut();
    let slot = host
        .strings
        .iter_mut()
        .find(|text| *text == sentinel)
        .ok_or("hosted JIT snapshot slot missing")?;
    *slot = read()?;
    host.hosted_output = Some((Vec::new(), output_limit));
    guest.execute(5_000_000)?;
    Ok(guest
        .store
        .data_mut()
        .hosted_output
        .take()
        .ok_or("missing hosted JIT output")?
        .0)
}

fn service_call(
    mut caller: Caller<'_, Host>,
    op: i32,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
    e: i64,
) -> wasmtime::Result<i64> {
    if caller.data().hosted_output.is_some() {
        wasmtime::bail!("native gateway denied in guarded execution");
    }
    let op = native_ir::service::Op::from_id(op)
        .ok_or_else(|| wasmtime::format_err!("invalid JIT native gateway operation"))?;
    let args = [a, b, c, d, e];
    let cost = caller.data().gateway.byte_cost(op, &args);
    text::charge(&mut caller, cost)?;
    if matches!(op, native_ir::service::Op::DecodeUtf8) {
        let value = caller
            .data_mut()
            .gateway
            .decode_utf8(a, b)
            .map_err(|e| wasmtime::format_err!("{e}"))?;
        return caller.data_mut().text.own(value);
    }
    caller
        .data_mut()
        .gateway
        .invoke(op, &args[..op.arity()])
        .map_err(|error| wasmtime::format_err!("{error}"))
}

fn emit(mut caller: Caller<'_, Host>, stream: i32, kind: i32, value: i64) -> wasmtime::Result<()> {
    if let Some((stored, limit)) = caller.data().hosted_output.as_ref() {
        let remaining = limit.saturating_sub(stored.len());
        if stream != 1 {
            wasmtime::bail!("invalid hosted JIT output stream");
        }
        let output = match kind {
            0 => value.to_string(),
            1 if matches!(value, 0 | 1) => (value == 1).to_string(),
            2 => {
                let text = text::get(caller.data(), value)?;
                if text.len() > remaining {
                    wasmtime::bail!("hosted JIT output exceeds limit");
                }
                let output = text.to_owned();
                if value < 0 {
                    text::charge(&mut caller, output.len())?;
                }
                output
            }
            3 => "()".to_owned(),
            4 => f64::from_bits(value as u64).to_string(),
            _ => wasmtime::bail!("invalid hosted JIT output kind"),
        };
        if output.len() > remaining {
            wasmtime::bail!("hosted JIT output exceeds limit");
        }
        let (stored, _) = caller
            .data_mut()
            .hosted_output
            .as_mut()
            .ok_or_else(|| wasmtime::format_err!("missing hosted output buffer"))?;
        stored.extend_from_slice(output.as_bytes());
        return Ok(());
    }
    let out: &mut dyn Write = match stream {
        1 => &mut std::io::stdout(),
        2 => &mut std::io::stderr(),
        _ => wasmtime::bail!("invalid JIT stream"),
    };
    match kind {
        0 => write!(out, "{value}"),
        1 if matches!(value, 0 | 1) => write!(out, "{}", value == 1),
        2 => {
            if value < 0 {
                let bytes = text::get(caller.data(), value)?.len();
                text::charge(&mut caller, bytes)?;
            }
            out.write_all(text::get(caller.data(), value)?.as_bytes())
        }
        3 => out.write_all(b"()"),
        4 => write!(out, "{}", f64::from_bits(value as u64)),
        _ => wasmtime::bail!("invalid JIT output kind"),
    }
    .map_err(|e| wasmtime::format_err!("JIT output: {e}"))?;
    Ok(())
}

fn vector_call(
    mut caller: Caller<'_, Host>,
    op: i32,
    handle: i64,
    a: i64,
    b: i64,
) -> wasmtime::Result<i64> {
    caller
        .data_mut()
        .vectors
        .run(op, handle, a, b)
        .map_err(|e| wasmtime::format_err!("{e}"))
}

#[cfg(all(test, target_arch = "x86_64", target_os = "linux"))]
mod tests {
    use super::*;
    use mikasa_syntax::program::parse_program;

    fn program(source: &str) -> JitProgram {
        let program = parse_program(source);
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        JitProgram::compile_checked(&program).unwrap()
    }

    #[test]
    fn integer_lane_casts_are_identity_and_do_not_admit_float_casts() {
        let mut program = program(
            r#"
func int echo(x: int) { return x }
func main() {
    mut xs = __astra_vec_int_new()
    xs = __astra_vec_push(xs, 42)
    len = __astra_vec_len(xs) as i64
    index = echo(0) as usize
    if len != 1 || __astra_vec_get(xs,index) != 42 || (-7 as i64) != -7 {
        println(1/0)
    }
    __astra_vec_drop(xs)
}
"#,
        );
        program.execute(100_000).unwrap();
        let invalid = parse_program("func main() { println(1.25 as i64) }");
        assert!(invalid.errors.is_empty());
        assert!(JitProgram::compile_checked(&invalid)
            .err()
            .unwrap()
            .contains("same int lane"));
    }

    #[test]
    fn vector_jit_keeps_calls_dense_and_releases_after_fuel_traps() {
        let mut program = program(
            r#"
func int echo(value: int) { return value }
func main() {
    mut xs = __astra_vec_int_new()
    for i in 0..10000 { xs = __astra_vec_push(xs, echo(i)) }
    __astra_vec_set(xs, 3000, -42)
    mut last = __astra_vec_pop_unwrap(xs)
    mut count = __astra_vec_len(xs)
    if count != 9999 || last != 9999 || __astra_vec_get(xs, 3000) != -42 {
        println(1 / 0)
    }
    __astra_vec_drop(xs)
}
"#,
        );
        assert!(program
            .execute(1000)
            .unwrap_err()
            .contains("fuel exhausted"));
        program.execute(10_000_000).unwrap();
        program.execute(10_000_000).unwrap();
    }

    #[test]
    fn vector_jit_reports_the_original_bounds_failure() {
        let mut program = program(
            r#"
func main() {
    mut xs = __astra_vec_bool_new()
    xs = __astra_vec_push(xs, true)
    println(__astra_vec_get(xs, -1))
}
"#,
        );
        let error = program.execute(10_000).unwrap_err();
        assert!(error.contains("vector index out of bounds"), "{error}");
    }
}
