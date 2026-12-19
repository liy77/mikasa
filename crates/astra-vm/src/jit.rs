//! Checked Mikasa source -> in-memory Wasm -> native Cranelift machine code.
//!
//! Host imports are checked output, UTF-8 data, and vector storage. No WASI, dynamic host symbols,
//! serialized native code, guest memory, threads or interpreter fallback.
//! Wasmtime owns the executable mappings. Project code calls only its safe API.

#![forbid(unsafe_code)]

mod bounds;
mod csv;
mod json;
mod lower;
mod text;

use crate::native_ir::vector::host::Heap;
use crate::{loader, native_cli, native_contract, native_ir};
use std::{io::Write, path::Path, time::Instant};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, Strategy, Trap, TypedFunc};

/// A machine-code module, instantiated once. Owned text, checked result slots,
/// and vector storage are invocation-local. Only string literals persist.
pub struct JitProgram {
    store: Store<Host>,
    entry: TypedFunc<(), i64>,
}

struct Host {
    strings: Vec<String>,
    vectors: Heap,
    text: text::Arena,
    docs: json::Documents,
    csv: csv::Tables,
}

impl JitProgram {
    pub fn compile(path: &Path) -> Result<Self, String> {
        // Use the native contract and scalar rules without generating an
        // AOT image or invoking the x86 emitter to validate the source.
        let target = native_cli::target(None)?;
        let mut resolved = loader::resolve_native_source(path, native_cli::config(path, target)?)?;
        if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
            return Err("foreign Rust/Wasm imports are not supported by the JIT".into());
        }
        let allow_csv_reads = text::prepare(&mut resolved.program)?;
        let checked = native_contract::prepare_jit(resolved.program, allow_csv_reads)?;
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
                text: text::Arena::default(),
                docs: json::Documents::default(),
                csv: csv::Tables::default(),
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
        let instance = linker
            .instantiate(&mut store, &module)
            .map_err(|e| format!("JIT instantiation: {e:#}"))?;
        let entry = instance
            .get_typed_func::<(), i64>(&mut store, "run")
            .map_err(|e| format!("JIT entry: {e:#}"))?;
        Ok(Self { store, entry })
    }

    /// Invoke the same machine-code entry with a new, finite fuel budget.
    pub fn execute(&mut self, fuel: u64) -> Result<(), String> {
        if fuel == 0 {
            return Err("fuel must be positive".into());
        }
        self.store.set_fuel(fuel).map_err(|e| e.to_string())?;
        let output = self.entry.call(&mut self.store, ());
        // This also handles unwinding from guest traps or a depleted fuel
        // budget. Subsequent executions cannot observe a failed run's heap.
        self.store.data_mut().vectors = Heap::default();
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
pub fn run(path: &Path, repeat: u32, fuel: u64, timings: bool) -> Result<(), String> {
    if !(1..=10_000).contains(&repeat) || fuel == 0 {
        return Err("repeat must be 1..=10000 and fuel must be positive".into());
    }
    let start = Instant::now();
    let mut program = JitProgram::compile(path)?;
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

fn emit(mut caller: Caller<'_, Host>, stream: i32, kind: i32, value: i64) -> wasmtime::Result<()> {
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
    fn vector_jit_keeps_calls_dense_and_releases_after_fuel_traps() {
        let mut program = program(
            r#"
func echo(value: int) -> int { return value }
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
