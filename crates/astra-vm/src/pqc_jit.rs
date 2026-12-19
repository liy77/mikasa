//! A closed ML-KEM source profile compiled to Cranelift machine code.
//! The generated Wasm can call only this store's fixed, typed provider ops.
#![forbid(unsafe_code)]

use crate::stdlib_pqc::provider;
use mikasa_syntax::{
    expr::{Expr, ExprKind, Literal, Stmt, StrPart, UnOp},
    program::{self, ImportKind, Item},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use wasm_encoder::{
    CodeSection, EntityType, ExportKind, ExportSection, Function, FunctionSection, ImportSection,
    Instruction as I, Module as Wasm, TypeSection, ValType,
};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, Strategy, Trap};
use zeroize::Zeroizing;

const MAX_SOURCE: u64 = 16 * 1024;
const MAX_TOKENS: usize = 512;
const MAX_STMTS: usize = 48;
const MAX_HANDLES: usize = MAX_STMTS * 3;
const MAX_LITERAL: usize = 128;
const MAX_FUEL: u64 = 1_000_000;
const SHAPE: &str = "unsupported JIT PQC source: expected one named pqc import and a plain main with typed operations";
const DISPATCH: &str = "invalid JIT PQC operation or opaque handle";
type Check<T> = Result<T, &'static str>;

#[repr(i32)]
#[derive(Clone, Copy)]
enum Op {
    Keygen,
    Public,
    Export,
    Import,
    Encapsulate,
    Ciphertext,
    SentSecret,
    Decapsulate,
    Derive,
    CheckEqual,
    Print,
}

impl Op {
    fn decode(id: i32) -> Option<Self> {
        [
            Self::Keygen,
            Self::Public,
            Self::Export,
            Self::Import,
            Self::Encapsulate,
            Self::Ciphertext,
            Self::SentSecret,
            Self::Decapsulate,
            Self::Derive,
            Self::CheckEqual,
            Self::Print,
        ]
        .get(usize::try_from(id).ok()?)
        .copied()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Private,
    Public,
    PublicWire,
    Encapsulated,
    Secret,
    Derived,
}

/// A private checked plan independent of machine-code format. Operand indices
/// and their static kinds have already been checked by the source admission
/// pass. They are not an externally readable/writable artifact or FFI table.
#[derive(Clone, Copy)]
enum Operand {
    Literal(i64),
    Local(u32),
}

impl Operand {
    fn wasm(self) -> I<'static> {
        match self {
            Self::Literal(value) => I::I64Const(value),
            Self::Local(index) => I::LocalGet(index),
        }
    }
}

struct Step {
    op: Op,
    a: Operand,
    b: Operand,
    destination: Option<u32>,
}

struct Plan {
    steps: Vec<Step>,
    strings: Vec<String>,
}

struct Lower {
    steps: Vec<Step>,
    locals: BTreeMap<String, (u32, Kind)>,
    strings: Vec<String>,
    texts: BTreeMap<String, i64>,
    imports: BTreeSet<String>,
    admitted: usize,
}

impl Lower {
    fn text(&mut self, expr: &Expr) -> Check<i64> {
        if let ExprKind::Ident(name) = &expr.kind {
            return self.texts.get(name).copied().ok_or(SHAPE);
        }
        let ExprKind::Literal(Literal::Str(template)) = &expr.kind else {
            return Err(SHAPE);
        };
        let [StrPart::Lit(text)] = template.parts.as_slice() else {
            return Err(SHAPE);
        };
        if text.is_empty() || text.len() > MAX_LITERAL || text.chars().any(char::is_control) {
            return Err("JIT PQC requires a nonempty plain text literal up to 128 bytes");
        }
        let id = self.strings.len() as i64;
        self.strings.push(text.clone());
        Ok(id)
    }

    fn local(&self, expr: &Expr, kind: Kind) -> Check<u32> {
        let ExprKind::Ident(name) = &expr.kind else {
            return Err(SHAPE);
        };
        self.locals
            .get(name)
            .filter(|(_, actual)| *actual == kind)
            .map(|(index, _)| *index)
            .ok_or("JIT PQC received a missing or incompatible typed binding")
    }

    fn borrowed(&self, expr: &Expr, kind: Kind) -> Check<u32> {
        let ExprKind::Unary {
            op: UnOp::Ref,
            expr,
        } = &expr.kind
        else {
            return Err("JIT PQC expected an explicit shared reference");
        };
        self.local(expr, kind)
    }

    fn emit(&mut self, op: Op, a: Operand, b: Operand, destination: Option<u32>) {
        self.steps.push(Step {
            op,
            a,
            b,
            destination,
        });
    }

    fn value(&mut self, expr: &Expr, destination: u32) -> Check<Kind> {
        let (name, args) = call(unwrap(expr)?)?;
        if !self.imports.contains(name) {
            return Err("JIT PQC call requires its exact named import");
        }
        use Kind::*;
        let (op, a, b, out) = match (name, args) {
            ("keygen", []) => (
                Op::Keygen,
                Operand::Literal(0),
                Operand::Literal(0),
                Private,
            ),
            ("public_key", [a]) => (
                Op::Public,
                Operand::Local(self.borrowed(a, Private)?),
                Operand::Literal(0),
                Public,
            ),
            ("export_public_key", [a]) => (
                Op::Export,
                Operand::Local(self.borrowed(a, Public)?),
                Operand::Literal(0),
                PublicWire,
            ),
            ("import_public_key", [a]) => (
                Op::Import,
                Operand::Local(self.local(a, PublicWire)?),
                Operand::Literal(0),
                Public,
            ),
            ("encapsulate", [a]) => (
                Op::Encapsulate,
                Operand::Local(self.borrowed(a, Public)?),
                Operand::Literal(0),
                Encapsulated,
            ),
            ("decapsulate", [a, b]) => {
                let private = self.borrowed(a, Private)?;
                let ciphertext = self.part(b, "0", Op::Ciphertext)?;
                (
                    Op::Decapsulate,
                    Operand::Local(private),
                    Operand::Local(ciphertext),
                    Secret,
                )
            }
            ("derive_key_bytes", [a, b]) => {
                let ExprKind::Unary {
                    op: UnOp::Ref,
                    expr,
                } = &a.kind
                else {
                    return Err("JIT PQC expected a shared secret reference");
                };
                let secret = if matches!(expr.kind, ExprKind::Member { .. }) {
                    self.part(expr, "1", Op::SentSecret)?
                } else {
                    self.local(expr, Secret)?
                };
                (
                    Op::Derive,
                    Operand::Local(secret),
                    Operand::Literal(self.text(b)?),
                    Derived,
                )
            }
            _ => return Err(SHAPE),
        };
        self.emit(op, a, b, Some(destination));
        Ok(out)
    }

    fn part(&mut self, expr: &Expr, index: &str, op: Op) -> Check<u32> {
        let ExprKind::Member {
            base,
            field,
            optional: false,
        } = &expr.kind
        else {
            return Err(SHAPE);
        };
        if field != index {
            return Err(SHAPE);
        }
        let tuple = self.local(base, Kind::Encapsulated)?;
        let scratch = MAX_STMTS as u32;
        self.emit(
            op,
            Operand::Local(tuple),
            Operand::Literal(0),
            Some(scratch),
        );
        Ok(scratch)
    }

    fn statement(&mut self, stmt: &Stmt) -> Check<()> {
        match stmt {
            Stmt::Let {
                name,
                mutable: false,
                ty: None,
                value: Some(expr),
                ..
            } => {
                if self.locals.contains_key(name)
                    || self.texts.contains_key(name)
                    || self.imports.contains(name)
                    || matches!(name.as_str(), "println" | "assert_keys_equal")
                {
                    return Err("duplicate or reserved JIT PQC binding");
                }
                if matches!(expr.kind, ExprKind::Literal(Literal::Str(_))) {
                    let text = self.text(expr)?;
                    self.texts.insert(name.clone(), text);
                    return Ok(());
                }
                let index = self.locals.len() as u32;
                let kind = self.value(expr, index)?;
                self.locals.insert(name.clone(), (index, kind));
                self.admitted += 1;
                Ok(())
            }
            Stmt::Expr(expr) => self.effect(expr),
            _ => Err(SHAPE),
        }
    }

    fn effect(&mut self, expr: &Expr) -> Check<()> {
        let (name, args) = call(expr)?;
        match (name, args) {
            ("println", [arg]) if matches!(arg.kind, ExprKind::Literal(Literal::Str(_))) => {
                let text = self.text(arg)?;
                self.emit(Op::Print, Operand::Literal(text), Operand::Literal(0), None);
            }
            ("assert_keys_equal", [a, b]) => {
                let a = self.borrowed(a, Kind::Derived)?;
                let b = self.borrowed(b, Kind::Derived)?;
                self.emit(Op::CheckEqual, Operand::Local(a), Operand::Local(b), None);
            }
            _ => return Err(SHAPE),
        }
        Ok(())
    }
}

fn call(expr: &Expr) -> Check<(&str, &[Expr])> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return Err(SHAPE);
    };
    let ExprKind::Ident(name) = &callee.kind else {
        return Err(SHAPE);
    };
    Ok((name, args))
}

fn unwrap(expr: &Expr) -> Check<&Expr> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return Err(SHAPE);
    };
    if !args.is_empty() {
        return Err(SHAPE);
    }
    match &callee.kind {
        ExprKind::Member {
            base,
            field,
            optional: false,
        } if field == "unwrap" => Ok(base),
        _ => Err("JIT PQC provider binding requires an explicit unwrap()"),
    }
}

fn lower(source: &str) -> Check<Plan> {
    if source.len() as u64 > MAX_SOURCE || mikasa_syntax::ext::source_is_mui(source) {
        return Err("JIT PQC requires bounded plain Mikasa source");
    }
    let (tokens, error) = Tokenizer::source_tokens_with_error(source);
    if error.is_some() {
        return Err(SHAPE);
    }
    let mut nesting: Vec<u8> = Vec::new();
    let mut blocks = 0;
    let mut count = 0;
    let mut plain = Vec::new();
    for (mut token, range) in tokens {
        use TokenKind::*;
        match token.kind {
            Whitespace | Comment | DocComment | Newline | Eof => {}
            _ if blocks == 2 || count >= MAX_TOKENS => return Err(SHAPE),
            Unknown | Attribute | InterpolatedString => return Err(SHAPE),
            BraceStart if nesting.is_empty() => {
                nesting.push(b'}');
                count += 1;
            }
            BraceStart => return Err(SHAPE),
            BraceEnd => {
                if nesting.pop().filter(|c| *c == b'}').is_none() || !nesting.is_empty() {
                    return Err(SHAPE);
                }
                blocks += 1;
                count += 1;
            }
            ParametersStart | ParenthesesStart => {
                nesting.push(b')');
                count += 1;
            }
            ParametersEnd | ParenthesesEnd => {
                if nesting.pop().filter(|c| *c == b')').is_none() {
                    return Err(SHAPE);
                }
                count += 1;
            }
            _ => count += 1,
        }
        if nesting.len() > 6 {
            return Err(SHAPE);
        }
        if token.kind != TokenKind::DocComment {
            if let Some(loc) = &mut token.location_data {
                loc.range = (range.start, range.end);
            }
            plain.push(token);
        }
    }
    if blocks != 2 || !nesting.is_empty() {
        return Err(SHAPE);
    }
    let ast = program::parse_tokenized(source, plain);
    if !ast.errors.is_empty() {
        return Err(SHAPE);
    }
    let [Item::Import {
        kind: ImportKind::Items(names),
        path,
        ..
    }, Item::Function {
        name,
        params,
        return_type: None,
        is_unsafe: false,
        body,
        ..
    }] = ast.items.as_slice()
    else {
        return Err(SHAPE);
    };
    if path != "pqc"
        || name != "main"
        || !params.is_empty()
        || body.stmts.len() > MAX_STMTS
        || !crate::stdlib_pqc::supported_import(&ImportKind::Items(names.clone()))
    {
        return Err(SHAPE);
    }
    let mut lower = Lower {
        steps: Vec::new(),
        locals: BTreeMap::new(),
        strings: Vec::new(),
        texts: BTreeMap::new(),
        imports: names.iter().cloned().collect(),
        admitted: 0,
    };
    if lower.imports.len() != names.len() {
        return Err(SHAPE);
    }
    for stmt in &body.stmts {
        lower.statement(stmt)?;
    }
    if lower.admitted == 0 {
        return Err("JIT PQC source contains no ML-KEM operations");
    }
    if let Some(tail) = &body.tail {
        lower.effect(tail)?;
    }
    Ok(Plan {
        steps: lower.steps,
        strings: lower.strings,
    })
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

enum Value {
    Private(provider::PrivateKey),
    Public(provider::PublicKey),
    PublicWire(Vec<i64>),
    Encapsulated { wire: i64, secret: i64 },
    Ciphertext(Vec<i64>),
    Secret(provider::SharedSecret),
    Derived(Zeroizing<[u8; provider::DERIVED_KEY_BYTES]>),
}

struct Host {
    values: Vec<Value>,
    literals: Vec<String>,
    output: Vec<usize>,
}

impl Host {
    fn value(&self, id: i64) -> wasmtime::Result<&Value> {
        id.checked_sub(1)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| self.values.get(i))
            .ok_or_else(|| wasmtime::format_err!(DISPATCH))
    }

    fn put(&mut self, value: Value) -> wasmtime::Result<i64> {
        if self.values.len() >= MAX_HANDLES {
            wasmtime::bail!("JIT PQC host handle capacity exceeded");
        }
        self.values.push(value);
        Ok(self.values.len() as i64)
    }

    fn text(&self, id: i64) -> wasmtime::Result<&str> {
        usize::try_from(id)
            .ok()
            .and_then(|i| self.literals.get(i))
            .map(String::as_str)
            .ok_or_else(|| wasmtime::format_err!(DISPATCH))
    }

    fn execute(&mut self, op: Op, a: i64, b: i64) -> wasmtime::Result<i64> {
        use Value::*;
        let fixed_error = |e: String| wasmtime::format_err!("{e}");
        let value = match op {
            Op::Keygen => Private(provider::keygen().map_err(fixed_error)?),
            Op::Public => match self.value(a)? {
                Private(key) => Public(provider::public_key(key).map_err(fixed_error)?),
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::Export => match self.value(a)? {
                Public(key) => PublicWire(provider::export_public_key(key).map_err(fixed_error)?),
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::Import => match self.value(a)? {
                PublicWire(wire) => {
                    Public(provider::import_public_key(wire.clone()).map_err(fixed_error)?)
                }
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::Encapsulate => {
                let Public(key) = self.value(a)? else {
                    wasmtime::bail!(DISPATCH);
                };
                let (ciphertext, secret) = provider::encapsulate(key).map_err(fixed_error)?;
                let wire = self.put(Ciphertext(ciphertext))?;
                let secret = self.put(Secret(secret))?;
                Encapsulated { wire, secret }
            }
            Op::Ciphertext => match self.value(a)? {
                Encapsulated { wire, .. } => return Ok(*wire),
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::SentSecret => match self.value(a)? {
                Encapsulated { secret, .. } => return Ok(*secret),
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::Decapsulate => match (self.value(a)?, self.value(b)?) {
                (Private(key), Ciphertext(wire)) => {
                    Secret(provider::decapsulate(key, wire.clone()).map_err(fixed_error)?)
                }
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::Derive => match self.value(a)? {
                Secret(secret) => Derived(
                    provider::derive_key_material(secret, self.text(b)?).map_err(fixed_error)?,
                ),
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::CheckEqual => match (self.value(a)?, self.value(b)?) {
                (Derived(a), Derived(b)) => {
                    aws_lc_rs::constant_time::verify_slices_are_equal(a.as_ref(), b.as_ref())
                        .map_err(|_| wasmtime::format_err!("pqc_derived_keys_differ"))?;
                    return Ok(0);
                }
                _ => wasmtime::bail!(DISPATCH),
            },
            Op::Print => {
                self.text(a)?;
                if self.output.len() >= MAX_STMTS + 1 {
                    wasmtime::bail!("JIT PQC output capacity exceeded");
                }
                self.output.push(a as usize);
                return Ok(0);
            }
        };
        self.put(value)
    }
}

fn execute(source: &str, fuel: u64) -> Result<Vec<String>, String> {
    if !(1..=MAX_FUEL).contains(&fuel) {
        return Err("JIT PQC fuel must be in 1..=1000000".into());
    }
    let plan = lower(source)?;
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
    let mut store = Store::new(
        &engine,
        Host {
            values: Vec::new(),
            literals,
            output: Vec::new(),
        },
    );
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap(
            "astra-pqc-v1",
            "dispatch",
            |mut caller: Caller<'_, Host>, op: i32, a: i64, b: i64| -> wasmtime::Result<i64> {
                let op = Op::decode(op).ok_or_else(|| wasmtime::format_err!(DISPATCH))?;
                caller.data_mut().execute(op, a, b)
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
    Ok(host
        .output
        .iter()
        .map(|&id| host.literals[id].clone())
        .collect())
}

/// Compile exactly a named source file; authority is provided by the CLI
/// owner, never by a guest flag, environment option, import or source effect.
pub fn run(path: &Path, allow_ml_kem768: bool, fuel: u64) -> Result<(), String> {
    if !allow_ml_kem768 {
        return Err("JIT PQC not authorized; pass --allow-ml-kem768".into());
    }
    if path.extension().and_then(|name| name.to_str()) != Some("mika")
        || !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
    {
        return Err("JIT PQC expects an explicit regular .mika file".into());
    }
    let mut source = String::new();
    File::open(path)
        .map_err(|_| "unable to open JIT PQC source")?
        .take(MAX_SOURCE + 1)
        .read_to_string(&mut source)
        .map_err(|_| "unable to read UTF-8 JIT PQC source")?;
    let literals = execute(&source, fuel)?;
    let mut out = std::io::stdout().lock();
    for line in literals {
        writeln!(out, "{line}").map_err(|_| "unable to write JIT PQC output")?;
    }
    Ok(())
}
