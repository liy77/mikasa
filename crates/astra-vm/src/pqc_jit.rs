//! A closed ML-KEM source profile compiled to Cranelift machine code.
//! The generated Wasm can call only this store's fixed, typed provider ops.
#![forbid(unsafe_code)]

use crate::pqc_profile::{self, Host, Op, Operand, Plan, DISPATCH, MAX_STMTS};
use std::{io::Write, path::Path};
use wasm_encoder::{
    CodeSection, EntityType, ExportKind, ExportSection, Function, FunctionSection, ImportSection,
    Instruction as I, Module as Wasm, TypeSection, ValType,
};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, Strategy, Trap};

const MAX_FUEL: u64 = 1_000_000;

impl Operand {
    fn wasm(self) -> I<'static> {
        match self {
            Self::Literal(value) => I::I64Const(value),
            Self::Local(index) => I::LocalGet(index),
        }
    }
}

fn wasm(plan: &Plan) -> Vec<u8> {
    let mut function = Function::new([(MAX_STMTS as u32 + 1, ValType::I64)]);
    for step in &plan.steps {
        function.instruction(&I::I32Const(step.op as i32));
        function.instruction(&step.a.wasm());
        function.instruction(&step.b.wasm());
        function.instruction(&I::Call(0));
        match step.destination {
            Some(index) => function.instruction(&I::LocalSet(index)),
            None => function.instruction(&I::Drop),
        };
    }
    function.instruction(&I::End);
    let mut types = TypeSection::new();
    types
        .ty()
        .function([ValType::I32, ValType::I64, ValType::I64], [ValType::I64]);
    types.ty().function([], []);
    let mut imports = ImportSection::new();
    imports.import("astra-pqc-v1", "dispatch", EntityType::Function(0));
    let mut funcs = FunctionSection::new();
    funcs.function(1);
    let mut exports = ExportSection::new();
    exports.export("run", ExportKind::Func, 1);
    let mut code = CodeSection::new();
    code.function(&function);
    let mut module = Wasm::new();
    module
        .section(&types)
        .section(&imports)
        .section(&funcs)
        .section(&exports)
        .section(&code);
    module.finish()
}

fn execute(source: &str, fuel: u64) -> Result<Vec<String>, String> {
    if !(1..=MAX_FUEL).contains(&fuel) {
        return Err("JIT PQC fuel must be in 1..=1000000".into());
    }
    let plan = pqc_profile::lower(source)?;
    let wasm = wasm(&plan);
    let literals = plan.strings;
    let mut config = Config::new();
    config.strategy(Strategy::Cranelift).consume_fuel(true);
    let error = |e| format!("JIT PQC machine-code engine: {e}");
    let engine = Engine::new(&config).map_err(error)?;
    if engine.is_pulley() {
        return Err("JIT PQC requires a native Cranelift backend".into());
    }
    let module = Module::from_binary(&engine, &wasm).map_err(error)?;
    let mut store = Store::new(&engine, Host::new(literals));
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap(
            "astra-pqc-v1",
            "dispatch",
            |mut caller: Caller<'_, Host>, op: i32, a: i64, b: i64| -> wasmtime::Result<i64> {
                let op = Op::decode(op).ok_or_else(|| wasmtime::format_err!(DISPATCH))?;
                caller
                    .data_mut()
                    .execute(op, a, b)
                    .map_err(|err| wasmtime::format_err!("{err}"))
            },
        )
        .map_err(error)?;
    store.set_fuel(fuel).map_err(error)?;
    let entry = linker
        .instantiate(&mut store, &module)
        .map_err(error)?
        .get_typed_func::<(), ()>(&mut store, "run")
        .map_err(error)?;
    entry.call(&mut store, ()).map_err(|e| {
        if matches!(e.downcast_ref::<Trap>(), Some(Trap::OutOfFuel)) {
            "JIT PQC execution fuel exhausted".to_owned()
        } else {
            format!("JIT PQC failed: {}", e.root_cause())
        }
    })?;
    let host = store.into_data();
    // The whole handle table, including zeroizing derived keys, is dropped
    // here on success and by Store on trap. Only source literals are returned.
    Ok(host.into_output())
}

/// Compile exactly a named source file; authority is provided by the CLI
/// owner, never by a guest flag, environment option, import or source effect.
pub fn run(path: &Path, allow_ml_kem768: bool, fuel: u64) -> Result<(), String> {
    if !allow_ml_kem768 {
        return Err("JIT PQC not authorized; pass --allow-ml-kem768".into());
    }
    let source = pqc_profile::read_source(path)?;
    let literals = execute(&source, fuel)?;
    let mut out = std::io::stdout().lock();
    for line in literals {
        writeln!(out, "{line}").map_err(|_| "unable to write JIT PQC output")?;
    }
    Ok(())
}
