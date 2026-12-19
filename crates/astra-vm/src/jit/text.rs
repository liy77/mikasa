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
    expr::{Block, Expr, ExprKind as E, Literal, Pattern, Stmt, StrPart, StrTemplate, Type},
    program::{ImportKind, Item, Param, Program},
};
use std::collections::HashSet;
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

enum TextResult {
    Count(Result<i64, String>),
    Text(Result<String, String>),
    Vector(Result<Vec<i64>, String>),
}

impl Arena {
    fn save_result(&mut self, result: TextResult) -> wasmtime::Result<i64> {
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

    fn own(&mut self, value: String) -> wasmtime::Result<i64> {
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
        })),
        TextOp::Discard => {
            caller.data_mut().text.take_result(first)?;
            Ok(0)
        }
        TextOp::TakeCount | TextOp::TakeText | TextOp::TakeError | TextOp::TakeVector => {
            let result = caller.data_mut().text.take_result(first)?;
            match (op, result) {
                (TextOp::TakeCount, TextResult::Count(Ok(value))) => Ok(value),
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
                    | TextResult::Vector(Err(error)),
                ) => caller.data_mut().text.own(error),
                (
                    TextOp::TakeCount | TextOp::TakeText | TextOp::TakeVector,
                    TextResult::Count(Err(error))
                    | TextResult::Text(Err(error))
                    | TextResult::Vector(Err(error)),
                ) => {
                    wasmtime::bail!("{error}")
                }
                _ => wasmtime::bail!("JIT text result payload type mismatch"),
            }
        }
    }
}

fn source_op(name: &str) -> Option<TextOp> {
    match name {
        "scalar_count" => Some(TextOp::Count),
        "scalar_slice" => Some(TextOp::Slice),
        "utf8_to_bytes" => Some(TextOp::Encode),
        "utf8_from_bytes" => Some(TextOp::Decode),
        "stable_unique_ints" => Some(TextOp::StableUnique),
        _ => None,
    }
}

/// Preparation is called only by JitProgram, before the ordinary native
/// checker. AOT/owned execution keep rejecting this host module.
pub(super) fn prepare(program: &mut Program) -> Result<(), String> {
    let mut imports = HashSet::new();
    for item in &program.items {
        if let Item::Import { path, kind, .. } = item {
            if path.trim_matches(['\'', '"']) == "text_data" {
                let ImportKind::Items(names) = kind else {
                    return Err("JIT text_data requires named imports".into());
                };
                if names.is_empty() || names.iter().any(|name| source_op(name).is_none()) {
                    return Err("unknown JIT text_data import; choose scalar_count, scalar_slice, utf8_to_bytes, utf8_from_bytes, or stable_unique_ints".into());
                }
                imports.extend(names.iter().cloned());
            }
        }
    }
    if imports.is_empty() {
        return Ok(());
    }
    for item in &program.items {
        if let Item::Function { name, .. } = item {
            if imports.contains(name) {
                return Err(format!("cannot shadow JIT text_data import `{name}`"));
            }
        }
    }
    program.items.retain(|item| {
        !matches!(item, Item::Import { path, kind: ImportKind::Items(_), .. }
            if path.trim_matches(['\'', '"']) == "text_data")
    });
    let mut rewrite = Rewrite { imports, next: 0 };
    for item in &mut program.items {
        match item {
            Item::Function { body, .. } => rewrite.block(body)?,
            Item::Stmt(stmt) => rewrite.stmt(stmt)?,
            _ => {} // Other item forms still face the ordinary native checker.
        }
    }
    let exposed: Vec<_> = rewrite
        .imports
        .iter()
        .filter_map(|name| source_op(name))
        .collect();
    program.items.extend(
        TextOp::ALL
            .iter()
            .copied()
            .filter(|op| {
                matches!(op, TextOp::TakeError | TextOp::Discard | TextOp::IsOk)
                    || exposed.iter().any(|raw| *raw == *op || take(*raw) == *op)
            })
            .map(declaration),
    );
    Ok(())
}

/// The existing checker sees real, type-safe signatures. The only backend
/// that injects these unspellable symbols lowers them to fixed Wasm imports.
fn declaration(op: TextOp) -> Item {
    let span = Span::default();
    let params = match op {
        TextOp::Count | TextOp::Encode => vec![Type::Str],
        TextOp::Slice => vec![Type::Str, Type::Int, Type::Int],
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
        TextOp::IsOk => (Type::Bool, literal(Literal::Bool(false))),
        TextOp::TakeText | TextOp::TakeError => (
            Type::Str,
            literal(Literal::Str(StrTemplate {
                parts: vec![StrPart::Lit(String::new())],
            })),
        ),
        TextOp::TakeVector => (
            Type::Vec(Box::new(Type::Int)),
            Some(Box::new(Expr::new(E::Array(vec![]), span))),
        ),
        TextOp::Discard => (Type::Unit, None),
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
    imports: HashSet<String>,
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
                if self.imports.contains(name) {
                    return source_op(name);
                }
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
        for arg in &mut args {
            self.expr(arg)?;
        }
        Ok(call(op, args, value.span))
    }

    fn expr(&mut self, value: &mut Expr) -> Result<(), String> {
        use E::*;
        let at = value.span;
        if self.direct(value).is_some() {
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
                let raw = self.lifted(base, op)?;
                *value = call(take(op), vec![raw], at);
            }
            Match { scrutinee, arms } if self.direct(scrutinee).is_some() => {
                let op = self.direct(scrutinee).expect("guarded direct call");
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

fn take(op: TextOp) -> TextOp {
    match op {
        TextOp::Count => TextOp::TakeCount,
        TextOp::Slice | TextOp::Decode => TextOp::TakeText,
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
