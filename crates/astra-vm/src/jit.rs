//! Checked Mikasa source -> in-memory Wasm -> native Cranelift machine code.
//!
//! The only host import is scalar output. No WASI, dynamic host symbols,
//! serialized native code, guest memory, threads or interpreter fallback.
//! Wasmtime owns the executable mappings. Project code calls only its safe API.

#![forbid(unsafe_code)]

mod lower;

use crate::{loader, native, native_cli, native_contract};
use std::{io::Write, path::Path, time::Instant};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, Strategy, Trap, TypedFunc};

/// A machine-code module, instantiated once. Its only persistent guest data
/// are the immutable string literals held by the host; every local is fresh.
pub struct JitProgram {
    store: Store<Vec<String>>,
    entry: TypedFunc<(), i64>,
}

impl JitProgram {
    pub fn compile(path: &Path) -> Result<Self, String> {
        // Require exactly the native checker and source policy, including
        // imports, effects, ownership and all scalar/type/control checks.
        let target = native_cli::target(None)?;
        let resolved = loader::resolve_native_source(path, native_cli::config(path, target)?)?;
        if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
            return Err("foreign Rust/Wasm imports are not supported by the JIT".into());
        }
        let checked = native_contract::prepare_owned(resolved.program)?;
        // Native validation currently shares a pass with image generation.
        // Its bytes are neither executed nor written to disk by this backend.
        native::compile_checked(&checked, target)?;
        let (bytes, strings) = lower::module(&checked)?;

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
        let mut store = Store::new(&engine, strings);
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap("astra", "emit", emit)
            .map_err(|e| format!("JIT output binding: {e:#}"))?;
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
        self.entry.call(&mut self.store, ()).map_err(|e| {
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

fn emit(
    caller: Caller<'_, Vec<String>>,
    stream: i32,
    kind: i32,
    value: i64,
) -> wasmtime::Result<()> {
    let out: &mut dyn Write = match stream {
        1 => &mut std::io::stdout(),
        2 => &mut std::io::stderr(),
        _ => wasmtime::bail!("invalid JIT stream"),
    };
    match kind {
        0 => write!(out, "{value}"),
        1 if matches!(value, 0 | 1) => write!(out, "{}", value == 1),
        2 => {
            let text = usize::try_from(value)
                .ok()
                .and_then(|index| caller.data().get(index))
                .ok_or_else(|| wasmtime::format_err!("invalid JIT string literal"))?;
            out.write_all(text.as_bytes())
        }
        3 => out.write_all(b"()"),
        _ => wasmtime::bail!("invalid JIT output kind"),
    }
    .map_err(|e| wasmtime::format_err!("JIT output: {e}"))?;
    Ok(())
}
