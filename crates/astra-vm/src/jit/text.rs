//! Narrow, checked source bridge for immutable owned UTF-8 in the JIT.
//!
//! Only exact named text_data imports are admitted. Each direct .unwrap()
//! or exhaustive Ok/Err match becomes sealed compiler calls with typed lanes.
//! The invocation owns the strings and result slots; neither escapes to host
//! callers or another run. No general foreign call or VM dispatch is involved.

use super::Host;
use crate::native_ir::typed::TextOp;
use mikasa_syntax::{
    ast::Span,
    expr::{
        Block, Expr, ExprKind as E, Literal, MatchArm, Pattern, Stmt, StrPart, StrTemplate, Type,
        UnOp,
    },
    program::{ImportKind, Item, Param, Program},
};
use std::collections::HashMap;
use wasmtime::{Caller, Trap};

const MAX_OWNED_BYTES: usize = 2 * 1024 * 1024;
const MAX_STRINGS: usize = 4_096;
const MAX_PENDING_RESULTS: usize = 16;

#[derive(Default)]
pub(super) struct Arena {
    strings: Vec<String>,
    bytes: usize,
    results: Vec<Option<TextResult>>,
}

pub(super) enum TextResult {
    Count(Result<i64, String>),
    Text(Result<String, String>),
    Vector(Result<Vec<i64>, String>),
    Doc(Result<super::json::Document, String>),
    DocOption(Result<Option<super::json::Document>, String>),
    Bool(Result<bool, String>),
    Float(Result<f64, String>),
    Keys(Result<super::json::KeyList, String>),
    Csv(Result<super::csv::Table, String>),
}

impl Arena {
    pub(super) fn save_result(&mut self, result: TextResult) -> wasmtime::Result<i64> {
        if self.results.len() >= MAX_PENDING_RESULTS {
            wasmtime::bail!("JIT text result arena is full");
        }
        let id = self.results.len() as i64;
        self.results.push(Some(result));
        Ok(id)
    }

    fn result(&self, id: i64) -> wasmtime::Result<&TextResult> {
        usize::try_from(id)
            .ok()
            .and_then(|i| self.results.get(i))
            .and_then(Option::as_ref)
            .ok_or_else(|| wasmtime::format_err!("invalid JIT text result handle"))
    }

    fn take_result(&mut self, id: i64) -> wasmtime::Result<TextResult> {
        let value = usize::try_from(id)
            .ok()
            .and_then(|i| self.results.get_mut(i))
            .and_then(Option::take)
            .ok_or_else(|| wasmtime::format_err!("invalid JIT text result handle"))?;
        while self.results.last().is_some_and(Option::is_none) {
            self.results.pop();
        }
        Ok(value)
    }

    pub(super) fn own(&mut self, value: String) -> wasmtime::Result<i64> {
        let bytes = self
            .bytes
            .checked_add(value.len())
            .filter(|bytes| *bytes <= MAX_OWNED_BYTES)
            .ok_or_else(|| wasmtime::format_err!("JIT text arena exceeds 2097152 bytes"))?;
        if self.strings.len() >= MAX_STRINGS {
            wasmtime::bail!("JIT text arena exceeds 4096 strings");
        }
        // Negative IDs denote owned strings. Literal pool IDs are nonnegative.
        let id = -1 - self.strings.len() as i64;
        self.bytes = bytes;
        self.strings.push(value);
        Ok(id)
    }
}

pub(super) fn get(host: &Host, id: i64) -> wasmtime::Result<&str> {
    let text = if id < 0 {
        usize::try_from(id.unsigned_abs() - 1)
            .ok()
            .and_then(|i| host.text.strings.get(i))
    } else {
        usize::try_from(id).ok().and_then(|i| host.strings.get(i))
    };
    text.map(String::as_str)
        .ok_or_else(|| wasmtime::format_err!("invalid JIT UTF-8 string handle"))
}

pub(super) fn charge(caller: &mut Caller<'_, Host>, bytes: usize) -> wasmtime::Result<()> {
    // Every text operation already costs guest instructions. Also charge
    // proportional host work rather than hiding a whole scan behind a call.
    let required = u64::try_from(bytes).unwrap_or(u64::MAX).saturating_add(1);
    let available = caller.get_fuel()?;
    let Some(rest) = available.checked_sub(required) else {
        caller.set_fuel(0)?;
        return Err(Trap::OutOfFuel.into());
    };
    caller.set_fuel(rest)
}

pub(super) fn host_call(
    mut caller: Caller<'_, Host>,
    op: i32,
    first: i64,
    second: i64,
    third: i64,
) -> wasmtime::Result<i64> {
    let op = usize::try_from(op)
        .ok()
        .and_then(|id| TextOp::ALL.get(id).copied())
        .ok_or_else(|| wasmtime::format_err!("invalid JIT text operation"))?;
    match op {
        TextOp::CsvParse
        | TextOp::CsvStringify
        | TextOp::CsvRowsLen
        | TextOp::CsvRowLen
        | TextOp::CsvRowGet
        | TextOp::CsvCellGet => super::csv::call(caller, op, first, second),
        TextOp::JsonDecode
        | TextOp::JsonLookup
        | TextOp::JsonKind
        | TextOp::JsonInt
        | TextOp::JsonFloat
        | TextOp::JsonKeys
        | TextOp::JsonKeysLen
        | TextOp::JsonKeyGet
        | TextOp::JsonString
        | TextOp::JsonBool
        | TextOp::JsonLen
        | TextOp::JsonEncode => super::json::call(caller, op, first, second),
        TextOp::FsJoin | TextOp::FsRead | TextOp::FsList | TextOp::FsWrite => {
            fs_call(&mut caller, op, first, second, third)
        }
        TextOp::FsListLen => Ok(caller.data().docs.get_keys(first)?.len() as i64),
        TextOp::Concat => {
            let size = get(caller.data(), first)?
                .len()
                .saturating_add(get(caller.data(), second)?.len());
            charge(&mut caller, size)?;
            let mut value = String::with_capacity(size);
            value.push_str(get(caller.data(), first)?);
            value.push_str(get(caller.data(), second)?);
            caller.data_mut().text.own(value)
        }
        TextOp::FsListGet => {
            let size = caller.data().docs.key(first, second)?.len();
            charge(&mut caller, size)?;
            let name = caller.data().docs.key(first, second)?.to_owned();
            caller.data_mut().text.own(name)
        }
        TextOp::Count | TextOp::Slice | TextOp::Encode => {
            let bytes = get(caller.data(), first)?.len();
            charge(&mut caller, bytes.min(crate::text_data::MAX_TEXT_BYTES))?;
            let value = get(caller.data(), first)?;
            let result = match op {
                TextOp::Count => TextResult::Count(crate::text_data::scalar_count(value)),
                TextOp::Slice => {
                    TextResult::Text(crate::text_data::scalar_slice(value, second, third))
                }
                TextOp::Encode => TextResult::Vector(crate::text_data::utf8_to_bytes(value)),
                _ => unreachable!("string input operations already selected"),
            };
            caller.data_mut().text.save_result(result)
        }
        TextOp::Decode | TextOp::StableUnique => {
            let count = caller
                .data()
                .vectors
                .owned_ints_len(first)
                .map_err(|error| wasmtime::format_err!("{error}"))?;
            let per_item = if op == TextOp::StableUnique { 16 } else { 1 };
            charge(
                &mut caller,
                count.min(crate::text_data::MAX_ITEMS) * per_item,
            )?;
            let values = caller
                .data_mut()
                .vectors
                .take_owned_ints(first)
                .map_err(|error| wasmtime::format_err!("{error}"))?;
            let result = if op == TextOp::Decode {
                TextResult::Text(crate::text_data::utf8_from_bytes(values))
            } else {
                TextResult::Vector(crate::text_data::stable_unique_ints(values))
            };
            caller.data_mut().text.save_result(result)
        }
        TextOp::IsOk => Ok(i64::from(match caller.data().text.result(first)? {
            TextResult::Count(result) => result.is_ok(),
            TextResult::Text(result) => result.is_ok(),
            TextResult::Vector(result) => result.is_ok(),
            TextResult::Doc(result) => result.is_ok(),
            TextResult::DocOption(result) => result.is_ok(),
            TextResult::Bool(result) => result.is_ok(),
            TextResult::Float(result) => result.is_ok(),
            TextResult::Keys(result) => result.is_ok(),
            TextResult::Csv(result) => result.is_ok(),
        })),
        TextOp::JsonSome => match caller.data().text.result(first)? {
            TextResult::DocOption(Ok(value)) => Ok(i64::from(value.is_some())),
            _ => wasmtime::bail!("invalid JIT JSON lookup result"),
        },
        TextOp::Discard => {
            caller.data_mut().text.take_result(first)?;
            Ok(0)
        }
        TextOp::TakeCount
        | TextOp::TakeText
        | TextOp::TakeError
        | TextOp::TakeVector
        | TextOp::TakeJson
        | TextOp::TakeJsonBool
        | TextOp::TakeJsonFloat
        | TextOp::TakeJsonKeys
        | TextOp::TakeFsList
        | TextOp::TakeUnit
        | TextOp::TakeCsv => {
            let result = caller.data_mut().text.take_result(first)?;
            match (op, result) {
                (TextOp::TakeCount, TextResult::Count(Ok(value))) => Ok(value),
                (TextOp::TakeJsonBool, TextResult::Bool(Ok(value))) => Ok(i64::from(value)),
                (TextOp::TakeJsonFloat, TextResult::Float(Ok(value))) => Ok(value.to_bits() as i64),
                (TextOp::TakeJsonKeys | TextOp::TakeFsList, TextResult::Keys(Ok(value))) => {
                    caller.data_mut().docs.own_keys(value)
                }
                (TextOp::TakeUnit, TextResult::Bool(Ok(_))) => Ok(0),
                (TextOp::TakeCsv, TextResult::Csv(Ok(value))) => caller.data_mut().csv.own(value),
                (
                    TextOp::TakeJson,
                    TextResult::Doc(Ok(value)) | TextResult::DocOption(Ok(Some(value))),
                ) => caller.data_mut().docs.own(value),
                (TextOp::TakeJson, TextResult::DocOption(Ok(None))) => {
                    wasmtime::bail!("cannot unwrap missing JSON document")
                }
                (TextOp::TakeText, TextResult::Text(Ok(value))) => {
                    caller.data_mut().text.own(value)
                }
                (TextOp::TakeVector, TextResult::Vector(Ok(values))) => {
                    charge(&mut caller, values.len())?;
                    caller
                        .data_mut()
                        .vectors
                        .insert_owned_ints(values)
                        .map_err(|error| wasmtime::format_err!("{error}"))
                }
                (
                    TextOp::TakeError,
                    TextResult::Count(Err(error))
                    | TextResult::Text(Err(error))
                    | TextResult::Vector(Err(error))
                    | TextResult::Doc(Err(error))
                    | TextResult::DocOption(Err(error))
                    | TextResult::Bool(Err(error))
                    | TextResult::Float(Err(error))
                    | TextResult::Keys(Err(error))
                    | TextResult::Csv(Err(error)),
                ) => caller.data_mut().text.own(error),
                (
                    TextOp::TakeCount
                    | TextOp::TakeText
                    | TextOp::TakeVector
                    | TextOp::TakeJson
                    | TextOp::TakeJsonBool
                    | TextOp::TakeJsonFloat
                    | TextOp::TakeJsonKeys
                    | TextOp::TakeFsList
                    | TextOp::TakeUnit
                    | TextOp::TakeCsv,
                    TextResult::Count(Err(error))
                    | TextResult::Text(Err(error))
                    | TextResult::Vector(Err(error))
                    | TextResult::Doc(Err(error))
                    | TextResult::DocOption(Err(error))
                    | TextResult::Bool(Err(error))
                    | TextResult::Float(Err(error))
                    | TextResult::Keys(Err(error))
                    | TextResult::Csv(Err(error)),
                ) => {
                    wasmtime::bail!("{error}")
                }
                _ => wasmtime::bail!("JIT text result payload type mismatch"),
            }
        }
    }
}

fn fs_call(
    caller: &mut Caller<'_, Host>,
    op: TextOp,
    first: i64,
    second: i64,
    third: i64,
) -> wasmtime::Result<i64> {
    let path = get(caller.data(), first)?.to_owned();
    let result = match op {
        TextOp::FsJoin => {
            let child = get(caller.data(), second)?.to_owned();
            let style = get(caller.data(), third)?.to_owned();
            TextResult::Text(crate::stdlib::fs_portable::join_path(&path, &child, &style))
        }
        TextOp::FsRead => {
            charge(caller, second.unsigned_abs().min(16 * 1024 * 1024) as usize)?;
            TextResult::Text(crate::stdlib::fs_portable::read_text_bounded(&path, second))
        }
        TextOp::FsList => {
            let listed = crate::stdlib::fs_portable::list_sorted(&path, second);
            let weight = listed
                .as_ref()
                .map(|names| names.iter().map(String::len).sum())
                .unwrap_or(1);
            charge(caller, weight)?;
            TextResult::Keys(listed.map(|names| super::json::KeyList { names, weight }))
        }
        TextOp::FsWrite => {
            let text = get(caller.data(), second)?.to_owned();
            charge(caller, text.len())?;
            TextResult::Bool(
                crate::stdlib::fs_portable::write_text_atomic(&path, &text).map(|()| true),
            )
        }
        _ => wasmtime::bail!("invalid JIT filesystem operation"),
    };
    caller.data_mut().text.save_result(result)
}

fn source_op(module: &str, name: &str) -> Option<TextOp> {
    use TextOp::*;
    Some(match (module, name) {
        ("text_data", "scalar_count") => Count,
        ("text_data", "scalar_slice") => Slice,
        ("text_data", "utf8_to_bytes") => Encode,
        ("text_data", "utf8_from_bytes") => Decode,
        ("text_data", "stable_unique_ints") => StableUnique,
        ("json", "decode") => JsonDecode,
        ("json", "lookup") => JsonLookup,
        ("json", "kind") => JsonKind,
        ("json", "as_int") => JsonInt,
        ("json", "as_float") => JsonFloat,
        ("json", "object_keys") => JsonKeys,
        ("json", "as_bool") => JsonBool,
        ("json", "as_string") => JsonString,
        ("json", "array_len") => JsonLen,
        ("json", "encode") => JsonEncode,
        ("csv_text", "parse") => CsvParse,
        ("csv_text", "stringify") => CsvStringify,
        ("fs", "join_path") => FsJoin,
        ("fs", "read_text_bounded") => FsRead,
        ("fs", "list_sorted") => FsList,
        ("fs", "write_text_atomic") => FsWrite,
        _ => return None,
    })
}

fn supported_module(module: &str) -> bool {
    matches!(module, "text_data" | "json" | "csv_text" | "fs")
}

fn direct_value(op: TextOp) -> bool {
    matches!(op, TextOp::JsonKind | TextOp::JsonEncode)
}

/// Preparation is called only by JitProgram, before the ordinary native
/// checker. AOT/owned execution keep rejecting this host module.
pub(super) fn prepare(program: &mut Program) -> Result<bool, String> {
    let mut imports = HashMap::new();
    for item in &program.items {
        if let Item::Import { path, kind, .. } = item {
            let module = path.trim_matches(['\'', '"']);
            if !supported_module(module) {
                continue;
            }
            let ImportKind::Items(names) = kind else {
                return Err(format!("JIT {module} requires named imports"));
            };
            if names.is_empty() {
                return Err(format!("JIT {module} requires named imports"));
            }
            for name in names {
                let op = source_op(module, name)
                    .ok_or_else(|| format!("unknown JIT {module} import {name:?}"))?;
                if imports
                    .insert(name.clone(), op)
                    .is_some_and(|previous| previous != op)
                {
                    return Err(format!("ambiguous JIT data import {name:?}"));
                }
            }
        }
    }
    if imports.is_empty() {
        return Ok(false);
    }
    for item in &program.items {
        if let Item::Function { name, .. } = item {
            if imports.contains_key(name) {
                let module = imports[name].symbol();
                let category = if module.starts_with("<jit json ") {
                    "json"
                } else if module.starts_with("<jit csv ") {
                    "csv_text"
                } else if module.starts_with("<jit fs ") {
                    "fs"
                } else {
                    "text_data"
                };
                return Err(format!("cannot shadow JIT {category} import `{name}`"));
            }
        }
    }
    program.items.retain(|item| {
        !matches!(item, Item::Import { path, kind: ImportKind::Items(_), .. }
            if supported_module(path.trim_matches(['\'', '"'])))
    });
    let mut rewrite = Rewrite { imports, next: 0 };
    for item in &mut program.items {
        match item {
            Item::Function { body, .. } => rewrite.block(body)?,
            Item::Stmt(stmt) => rewrite.stmt(stmt)?,
            _ => {} // Other item forms still face the ordinary native checker.
        }
    }
    let exposed: Vec<_> = rewrite.imports.values().copied().collect();
    program.items.extend(
        TextOp::ALL
            .iter()
            .copied()
            .filter(|op| {
                matches!(op, TextOp::TakeError | TextOp::Discard | TextOp::IsOk)
                    || (*op == TextOp::JsonSome && exposed.contains(&TextOp::JsonLookup))
                    || exposed.iter().any(|raw| *raw == *op || take(*raw) == *op)
            })
            .map(declaration),
    );
    Ok(exposed.contains(&TextOp::CsvParse)
        || exposed.contains(&TextOp::JsonKeys)
        || exposed.contains(&TextOp::FsList))
}

/// The existing checker sees real, type-safe signatures. The only backend
/// that injects these unspellable symbols lowers them to fixed Wasm imports.
fn declaration(op: TextOp) -> Item {
    let span = Span::default();
    let document = || Type::Named("\0jit-json-document".into(), vec![]);
    let keys = || Type::Named("\0jit-json-keys".into(), vec![]);
    let names = || Type::Named("\0jit-fs-names".into(), vec![]);
    let csv_rows = || Type::Named("\0jit-csv-rows".into(), vec![]);
    let params = match op {
        TextOp::Count | TextOp::Encode | TextOp::JsonDecode | TextOp::CsvParse => vec![Type::Str],
        TextOp::CsvStringify => vec![csv_rows()],
        TextOp::JsonLookup => vec![document(), Type::Str],
        TextOp::JsonKind
        | TextOp::JsonInt
        | TextOp::JsonFloat
        | TextOp::JsonKeys
        | TextOp::JsonString
        | TextOp::JsonBool
        | TextOp::JsonLen
        | TextOp::JsonEncode => vec![document()],
        TextOp::Slice => vec![Type::Str, Type::Int, Type::Int],
        TextOp::FsJoin => vec![Type::Str, Type::Str, Type::Str],
        TextOp::FsRead | TextOp::FsList => vec![Type::Str, Type::Int],
        TextOp::FsWrite => vec![Type::Str, Type::Str],
        TextOp::FsListLen => vec![names()],
        TextOp::Concat => vec![Type::Str, Type::Str],
        TextOp::FsListGet => vec![names(), Type::Int],
        TextOp::Decode | TextOp::StableUnique => vec![Type::Vec(Box::new(Type::Int))],
        _ => vec![Type::Int],
    }
    .into_iter()
    .enumerate()
    .map(|(i, ty)| Param {
        name: format!("arg{i}"),
        ty: Some(ty),
        span,
    })
    .collect();
    let literal = |value| Some(Box::new(Expr::new(E::Literal(value), span)));
    let (ret, body) = match op {
        TextOp::IsOk | TextOp::JsonSome | TextOp::TakeJsonBool => {
            (Type::Bool, literal(Literal::Bool(false)))
        }
        TextOp::TakeJsonFloat => (Type::Float, literal(Literal::Float(0.0))),
        TextOp::TakeJsonKeys => (
            keys(),
            Some(Box::new(call(
                TextOp::TakeJsonKeys,
                vec![Expr::new(E::Literal(Literal::Int(0)), span)],
                span,
            ))),
        ),
        TextOp::TakeFsList => (
            names(),
            Some(Box::new(call(
                TextOp::TakeFsList,
                vec![Expr::new(E::Literal(Literal::Int(0)), span)],
                span,
            ))),
        ),
        TextOp::Concat | TextOp::FsListGet => (
            Type::Str,
            literal(Literal::Str(StrTemplate {
                parts: vec![StrPart::Lit(String::new())],
            })),
        ),
        TextOp::TakeCsv => (
            csv_rows(),
            Some(Box::new(call(
                TextOp::TakeCsv,
                vec![Expr::new(E::Literal(Literal::Int(0)), span)],
                span,
            ))),
        ),
        TextOp::TakeJson => (
            document(),
            Some(Box::new(call(
                TextOp::TakeJson,
                vec![Expr::new(E::Literal(Literal::Int(0)), span)],
                span,
            ))),
        ),
        TextOp::TakeText | TextOp::TakeError | TextOp::JsonKind | TextOp::JsonEncode => (
            Type::Str,
            literal(Literal::Str(StrTemplate {
                parts: vec![StrPart::Lit(String::new())],
            })),
        ),
        TextOp::TakeVector => (
            Type::Vec(Box::new(Type::Int)),
            Some(Box::new(Expr::new(E::Array(vec![]), span))),
        ),
        TextOp::Discard | TextOp::TakeUnit => (Type::Unit, None),
        _ => (Type::Int, literal(Literal::Int(0))),
    };
    Item::Function {
        name: op.symbol().into(),
        params,
        return_type: Some(ret),
        is_unsafe: false,
        body: Block {
            stmts: vec![],
            tail: body,
            span,
        },
        span,
    }
}

struct Rewrite {
    imports: HashMap<String, TextOp>,
    next: usize,
}

impl Rewrite {
    fn direct(&self, value: &Expr) -> Option<TextOp> {
        if let E::Call {
            callee,
            turbofish: None,
            ..
        } = &value.kind
        {
            if let E::Ident(name) = &callee.kind {
                return self.imports.get(name).copied();
            }
        }
        None
    }

    fn block(&mut self, body: &mut Block) -> Result<(), String> {
        for stmt in &mut body.stmts {
            self.stmt(stmt)?;
        }
        if let Some(tail) = &mut body.tail {
            self.expr(tail)?;
        }
        Ok(())
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Result<(), String> {
        match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(value) = value {
                    self.expr(value)?;
                }
            }
            Stmt::Expr(value) | Stmt::IncDec { target: value, .. } => self.expr(value)?,
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond)?;
                self.block(then)?;
                if let Some(els) = els {
                    self.stmt(els)?;
                }
            }
            Stmt::While { cond, body, .. }
            | Stmt::Guard {
                cond, els: body, ..
            } => {
                self.expr(cond)?;
                self.block(body)?;
            }
            Stmt::For { iter, body, .. } => {
                self.expr(iter)?;
                self.block(body)?;
            }
            Stmt::Loop { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => self.block(body)?,
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Contracts { .. } => {}
        }
        Ok(())
    }

    fn lifted(&mut self, value: &mut Expr, op: TextOp) -> Result<Expr, String> {
        let E::Call { args, .. } = &mut value.kind else {
            unreachable!()
        };
        let mut args = std::mem::take(args);
        let borrowed_text = matches!(op, TextOp::Count | TextOp::Slice | TextOp::Encode);
        if borrowed_text
            || matches!(
                op,
                TextOp::CsvParse
                    | TextOp::CsvStringify
                    | TextOp::JsonDecode
                    | TextOp::JsonLookup
                    | TextOp::JsonKind
                    | TextOp::JsonInt
                    | TextOp::JsonFloat
                    | TextOp::JsonKeys
                    | TextOp::JsonBool
                    | TextOp::JsonString
                    | TextOp::JsonLen
                    | TextOp::JsonEncode
                    | TextOp::FsJoin
                    | TextOp::FsRead
                    | TextOp::FsList
                    | TextOp::FsWrite
            )
        {
            let count = if borrowed_text { 1 } else { args.len() };
            for arg in args.iter_mut().take(count) {
                if let E::Unary {
                    op: UnOp::Ref,
                    expr,
                } = &arg.kind
                {
                    *arg = *expr.clone();
                }
            }
        }
        for arg in &mut args {
            self.expr(arg)?;
        }
        Ok(call(op, args, value.span))
    }

    fn lookup_match(
        &mut self,
        value: &mut Expr,
        arms: &mut [MatchArm],
        at: Span,
    ) -> Result<Expr, String> {
        let invalid = || {
            "JIT json lookup match needs unguarded Ok(Some(value)), Ok(None), and Err(error)"
                .to_owned()
        };
        if arms.len() != 3 || arms.iter().any(|arm| arm.guard.is_some()) {
            return Err(invalid());
        }
        let raw = self.lifted(value, TextOp::JsonLookup)?;
        self.next += 1;
        let slot = format!("<jit json lookup {}>", self.next);
        let mut some = None;
        let mut none = None;
        let mut err = None;
        for arm in arms {
            let Pattern::TupleStruct { name, elems } = &arm.pattern else {
                return Err(invalid());
            };
            let (dest, binding, op) = match (name.as_str(), elems.as_slice()) {
                ("Ok", [Pattern::TupleStruct { name, elems }]) if name == "Some" => {
                    let [binding @ (Pattern::Ident(_) | Pattern::Wildcard)] = elems.as_slice()
                    else {
                        return Err(invalid());
                    };
                    (&mut some, binding.clone(), TextOp::TakeJson)
                }
                ("Ok", [Pattern::Ident(name)]) if name == "None" => {
                    (&mut none, Pattern::Wildcard, TextOp::Discard)
                }
                ("Ok", [Pattern::TupleStruct { name, elems }])
                    if name == "None" && elems.is_empty() =>
                {
                    (&mut none, Pattern::Wildcard, TextOp::Discard)
                }
                ("Err", [binding @ (Pattern::Ident(_) | Pattern::Wildcard)]) => {
                    (&mut err, binding.clone(), TextOp::TakeError)
                }
                _ => return Err(invalid()),
            };
            if dest.is_some() {
                return Err(invalid());
            }
            self.expr(&mut arm.body)?;
            let body = std::mem::replace(&mut arm.body, Expr::new(E::Literal(Literal::Int(0)), at));
            let first = match binding {
                Pattern::Ident(name) => bind(&name, call(op, vec![ident(&slot, at)], at), at),
                _ => Stmt::Expr(call(TextOp::Discard, vec![ident(&slot, at)], at)),
            };
            *dest = Some(Box::new(Expr::new(
                E::Block(Block {
                    stmts: vec![first],
                    tail: Some(Box::new(body)),
                    span: at,
                }),
                at,
            )));
        }
        let (Some(some), Some(none), Some(err)) = (some, none, err) else {
            return Err(invalid());
        };
        let option = Expr::new(
            E::If {
                cond: Box::new(call(TextOp::JsonSome, vec![ident(&slot, at)], at)),
                then: some,
                els: Some(none),
            },
            at,
        );
        let result = Expr::new(
            E::If {
                cond: Box::new(call(TextOp::IsOk, vec![ident(&slot, at)], at)),
                then: Box::new(option),
                els: Some(err),
            },
            at,
        );
        Ok(Expr::new(
            E::Block(Block {
                stmts: vec![bind(&slot, raw, at)],
                tail: Some(Box::new(result)),
                span: at,
            }),
            at,
        ))
    }

    fn expr(&mut self, value: &mut Expr) -> Result<(), String> {
        use E::*;
        let at = value.span;
        if let Some(single) = unwrap_operand(value) {
            if let Some(double) = unwrap_operand(single) {
                if self.direct(double) == Some(TextOp::JsonLookup) {
                    let raw = self.lifted(double, TextOp::JsonLookup)?;
                    *value = call(TextOp::TakeJson, vec![raw], at);
                    return Ok(());
                }
            }
        }
        if let Some(op) = self.direct(value) {
            if direct_value(op) {
                *value = self.lifted(value, op)?;
                return Ok(());
            }
            return Err(
                "JIT text_data results require a direct .unwrap() or exhaustive Ok/Err match"
                    .into(),
            );
        }
        match &mut value.kind {
            Call {
                callee,
                args,
                turbofish: None,
            } if matches!(
                &callee.kind,
                Member { base, field, optional: false }
                    if field == "unwrap" && args.is_empty() && self.direct(base).is_some()
            ) =>
            {
                let Member { base, .. } = &mut callee.kind else {
                    unreachable!()
                };
                let op = self.direct(base).expect("guarded direct call");
                if op == TextOp::JsonLookup {
                    return Err("JIT json lookup requires .unwrap().unwrap() or an exhaustive Ok(Some/None)/Err match".into());
                }
                if direct_value(op) {
                    return Err("JIT json kind and encode return text directly".into());
                }
                let raw = self.lifted(base, op)?;
                *value = call(take(op), vec![raw], at);
            }
            Match { scrutinee, arms } if self.direct(scrutinee).is_some() => {
                let op = self.direct(scrutinee).expect("guarded direct call");
                if op == TextOp::JsonLookup {
                    *value = self.lookup_match(scrutinee, arms, at)?;
                    return Ok(());
                }
                if direct_value(op) {
                    return Err("JIT json kind and encode return text, not Result".into());
                }
                if arms.len() != 2 || arms.iter().any(|arm| arm.guard.is_some()) {
                    return Err(
                        "JIT text_data match requires unguarded Ok(value) and Err(error) arms"
                            .into(),
                    );
                }
                let raw = self.lifted(scrutinee, op)?;
                self.next += 1;
                let slot = format!("<jit text result {}>", self.next);
                let mut ok = None;
                let mut err = None;
                for arm in arms {
                    let Pattern::TupleStruct { name, elems } = &arm.pattern else {
                        return Err(
                            "JIT text_data match requires Ok(payload) and Err(payload)".into()
                        );
                    };
                    let (dest, accessor) = match name.as_str() {
                        "Ok" => (&mut ok, take(op)),
                        "Err" => (&mut err, TextOp::TakeError),
                        _ => return Err("JIT text_data match requires Ok and Err".into()),
                    };
                    if dest.is_some() {
                        return Err("duplicate JIT text_data result arm".into());
                    }
                    let pattern = match elems.as_slice() {
                        [pattern @ (Pattern::Ident(_) | Pattern::Wildcard)] => pattern,
                        _ => return Err("JIT text_data match needs a simple binding or _".into()),
                    };
                    self.expr(&mut arm.body)?;
                    let read = |op| call(op, vec![ident(&slot, at)], at);
                    let first = if let Pattern::Ident(name) = pattern {
                        bind(name, read(accessor), at)
                    } else {
                        Stmt::Expr(read(TextOp::Discard))
                    };
                    // Keep the original expression as the chosen block tail.
                    *dest = Some(Box::new(Expr::new(
                        Block(mikasa_syntax::expr::Block {
                            stmts: vec![first],
                            tail: Some(Box::new(arm.body.clone())),
                            span: at,
                        }),
                        at,
                    )));
                }
                let (Some(then), Some(els)) = (ok, err) else {
                    return Err("JIT text_data match requires both Ok and Err".into());
                };
                let choice = Expr::new(
                    If {
                        cond: Box::new(call(TextOp::IsOk, vec![ident(&slot, at)], at)),
                        then,
                        els: Some(els),
                    },
                    at,
                );
                *value = Expr::new(
                    Block(mikasa_syntax::expr::Block {
                        stmts: vec![bind(&slot, raw, at)],
                        tail: Some(Box::new(choice)),
                        span: at,
                    }),
                    at,
                );
            }
            Literal(mikasa_syntax::expr::Literal::Str(template)) => {
                for part in &mut template.parts {
                    if let StrPart::Expr(expr) = part {
                        self.expr(expr)?;
                    }
                }
            }
            Call { callee, args, .. } => {
                self.expr(callee)?;
                for arg in args {
                    self.expr(arg)?;
                }
            }
            Member { base, .. }
            | Cast { expr: base, .. }
            | Try { expr: base }
            | Unary { expr: base, .. }
            | Closure { body: base, .. } => self.expr(base)?,
            Index {
                base: lhs,
                index: rhs,
            }
            | Binary { lhs, rhs, .. }
            | NullCoalesce { lhs, rhs }
            | Assign {
                target: lhs,
                value: rhs,
                ..
            }
            | Range {
                start: lhs,
                end: rhs,
                ..
            } => {
                self.expr(lhs)?;
                self.expr(rhs)?;
            }
            Array(items) | Tuple(items) => {
                for item in items {
                    self.expr(item)?;
                }
            }
            StructLit { fields, spread, .. } => {
                for (_, field) in fields {
                    self.expr(field)?;
                }
                if let Some(spread) = spread {
                    self.expr(spread)?;
                }
            }
            Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.expr(els)?;
            }
            If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                if let Some(els) = els {
                    self.expr(els)?;
                }
            }
            Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                for arm in arms {
                    if let Some(guard) = &mut arm.guard {
                        self.expr(guard)?;
                    }
                    self.expr(&mut arm.body)?;
                }
            }
            Block(body) => self.block(body)?,
            Ident(_) | Path { .. } | Raw(_) | Literal(_) => {}
        }
        Ok(())
    }
}

fn unwrap_operand(value: &mut Expr) -> Option<&mut Expr> {
    let E::Call {
        callee,
        args,
        turbofish: None,
    } = &mut value.kind
    else {
        return None;
    };
    let E::Member {
        base,
        field,
        optional: false,
    } = &mut callee.kind
    else {
        return None;
    };
    (field == "unwrap" && args.is_empty()).then_some(base.as_mut())
}

fn take(op: TextOp) -> TextOp {
    match op {
        TextOp::Count | TextOp::JsonInt | TextOp::JsonLen => TextOp::TakeCount,
        TextOp::Slice | TextOp::Decode | TextOp::JsonString | TextOp::CsvStringify => {
            TextOp::TakeText
        }
        TextOp::CsvParse => TextOp::TakeCsv,
        TextOp::JsonDecode | TextOp::JsonLookup => TextOp::TakeJson,
        TextOp::JsonBool => TextOp::TakeJsonBool,
        TextOp::JsonFloat => TextOp::TakeJsonFloat,
        TextOp::JsonKeys => TextOp::TakeJsonKeys,
        TextOp::FsJoin | TextOp::FsRead => TextOp::TakeText,
        TextOp::FsList => TextOp::TakeFsList,
        TextOp::FsWrite => TextOp::TakeUnit,
        TextOp::JsonKind | TextOp::JsonEncode => op,
        TextOp::Encode | TextOp::StableUnique => TextOp::TakeVector,
        _ => unreachable!("only exposed text data calls have a result type"),
    }
}

fn ident(name: &str, span: Span) -> Expr {
    Expr::new(E::Ident(name.to_owned()), span)
}

fn bind(name: &str, value: Expr, span: Span) -> Stmt {
    Stmt::Let {
        name: name.to_owned(),
        mutable: false,
        ty: None,
        value: Some(value),
        span,
    }
}

fn call(op: TextOp, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(op.symbol(), span)),
            args,
            turbofish: None,
        },
        span,
    )
}
