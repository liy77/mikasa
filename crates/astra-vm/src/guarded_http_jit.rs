//! Closed HTTP projection: two Wasmtime imports, no guest memory or WASI.
#![forbid(unsafe_code)]

use super::{HttpGrant, HttpTextResponse, PrintPart};
use std::fmt::Write;
use wasm_encoder::{
    BlockType, CodeSection, EntityType, ExportKind, ExportSection, Function, FunctionSection,
    ImportSection, Instruction as I, Module as Wasm, TypeSection, ValType,
};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, Strategy};

const MAX_PARTS: usize = 16;
const MAX_OUTPUT: usize = 1_048_576 + 2_048;

pub struct Request {
    pub url: String,
    pub timeout_ms: i64,
    pub max_bytes: i64,
}

struct Host {
    grant: Option<HttpGrant>,
    request: Request,
    response: Option<Result<HttpTextResponse, &'static str>>,
    parts: Vec<PrintPart>,
    output: String,
}

/// Compile fresh internally generated Wasm and invoke native Cranelift code.
/// The host grant is never in guest memory, a Wasm import argument or a cache.
pub fn run(
    grant: Option<HttpGrant>,
    request: Request,
    ok: Vec<PrintPart>,
    err: Vec<PrintPart>,
) -> Result<String, &'static str> {
    if !validate(&ok, true) || !validate(&err, false) {
        return Err("invalid guarded JIT output plan");
    }
    let bytes = module(ok.len(), err.len());
    let mut config = Config::new();
    config
        .strategy(Strategy::Cranelift)
        .consume_fuel(true)
        .max_wasm_stack(512 * 1024);
    let engine = Engine::new(&config).map_err(|_| "could not start Cranelift")?;
    if engine.is_pulley() {
        return Err("this host lacks a native Cranelift JIT backend");
    }
    let module =
        Module::from_binary(&engine, &bytes).map_err(|_| "guarded JIT compilation failed")?;
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("guarded", "request", request_once)
        .and_then(|linker| linker.func_wrap("guarded", "emit", emit))
        .map_err(|_| "guarded JIT binding failed")?;
    let mut store = Store::new(
        &engine,
        Host {
            grant,
            request,
            response: None,
            parts: ok.into_iter().chain(err).collect(),
            output: String::new(),
        },
    );
    store
        .set_fuel(2_000)
        .map_err(|_| "guarded JIT fuel setup failed")?;
    let instance = linker
        .instantiate(&mut store, &module)
        .map_err(|_| "guarded JIT instantiation failed")?;
    let entry = instance
        .get_typed_func::<(), ()>(&mut store, "run")
        .map_err(|_| "guarded JIT entry missing")?;
    entry
        .call(&mut store, ())
        .map_err(|_| "guarded JIT execution failed")?;
    let data = store.data_mut();
    if data.response.is_none() {
        return Err("guarded JIT did not execute the request");
    }
    data.output.push('\n');
    Ok(std::mem::take(&mut data.output))
}

fn validate(parts: &[PrintPart], ok: bool) -> bool {
    if parts.len() > MAX_PARTS {
        return false;
    }
    let mut bytes = 0;
    let mut bodies = 0;
    for part in parts {
        match part {
            PrintPart::Literal(s) if s.len() <= 1_024 => bytes += s.len(),
            PrintPart::Body if ok => bodies += 1,
            PrintPart::Status | PrintPart::Success if ok => {}
            PrintPart::Error if !ok => {}
            _ => return false,
        }
    }
    bytes <= 1_536 && bodies <= 1
}

fn request_once(mut caller: Caller<'_, Host>) -> wasmtime::Result<i32> {
    let host = caller.data_mut();
    if host.response.is_some() {
        return Err(wasmtime::format_err!("guarded request called twice"));
    }
    let request = &host.request;
    let response = match &host.grant {
        Some(grant) => grant.get_text(&request.url, request.timeout_ms, request.max_bytes),
        None => Err("http_denied"),
    };
    let ok = response.is_ok();
    host.response = Some(response);
    Ok(i32::from(ok))
}

fn emit(mut caller: Caller<'_, Host>, index: i32) -> wasmtime::Result<()> {
    let state = caller.data_mut();
    let response = state
        .response
        .as_ref()
        .ok_or_else(|| wasmtime::format_err!("missing request"))?;
    let part = state
        .parts
        .get(index as usize)
        .ok_or_else(|| wasmtime::format_err!("invalid output part"))?;
    let text = match (part, response) {
        (PrintPart::Literal(text), _) => text.as_str(),
        (PrintPart::Body, Ok(response)) => response.body.as_str(),
        (PrintPart::Error, Err(error)) => error,
        (PrintPart::Success, Ok(response)) => {
            if (200..300).contains(&response.status) {
                "true"
            } else {
                "false"
            }
        }
        (PrintPart::Status, Ok(response)) => {
            write!(state.output, "{}", response.status)
                .map_err(|_| wasmtime::format_err!("invalid output"))?;
            return Ok(());
        }
        _ => return Err(wasmtime::format_err!("wrong output branch")),
    };
    if text.len() > MAX_OUTPUT.saturating_sub(state.output.len()) {
        return Err(wasmtime::format_err!("guarded output budget exceeded"));
    }
    state.output.push_str(text);
    Ok(())
}

fn module(ok: usize, err: usize) -> Vec<u8> {
    let mut types = TypeSection::new();
    types.ty().function([], [ValType::I32]);
    types.ty().function([ValType::I32], []);
    types.ty().function([], []);
    let mut imports = ImportSection::new();
    imports.import("guarded", "request", EntityType::Function(0));
    imports.import("guarded", "emit", EntityType::Function(1));
    let mut functions = FunctionSection::new();
    functions.function(2);
    let mut exports = ExportSection::new();
    exports.export("run", ExportKind::Func, 2);
    let mut function = Function::new([]);
    function.instruction(&I::Call(0));
    function.instruction(&I::If(BlockType::Empty));
    for i in 0..ok {
        function.instruction(&I::I32Const(i as i32));
        function.instruction(&I::Call(1));
    }
    function.instruction(&I::Else);
    for i in ok..ok + err {
        function.instruction(&I::I32Const(i as i32));
        function.instruction(&I::Call(1));
    }
    function.instruction(&I::End);
    function.instruction(&I::End);
    let mut code = CodeSection::new();
    code.function(&function);
    let mut module = Wasm::new();
    module
        .section(&types)
        .section(&imports)
        .section(&functions)
        .section(&exports)
        .section(&code);
    module.finish()
}
