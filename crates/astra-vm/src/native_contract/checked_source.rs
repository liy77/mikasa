//! Lower source forms the scalar native checker does not execute directly.
//!
//! Contracts, invariants, `defer`, `guard`, `auto`, named tests, and
//! `Option<int|bool>` become ordinary checked statements before emission.
//! A failed runtime check traps. The pass does not add host libraries,
//! threads, traits, or `unsafe`.

use super::{error, Check};
use mikasa_syntax::{
    ast::Span,
    contracts::{measured, measured_parameters, Clause, ClauseKind},
    expr::{AssignOp, BinOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, Type, UnOp},
    invariants::{Scalar as InvScalar, Spec},
    program::{Field, Item, Param, Program},
};
use std::collections::{HashMap, HashSet};

const OPTION_INT: &str = "__AstraOptionInt";
const OPTION_BOOL: &str = "__AstraOptionBool";

pub(super) fn prepare_early(program: &mut Program, jit: bool) -> Check<()> {
    program
        .items
        .retain(|item| !matches!(item, Item::Test { .. }));
    let writebacks = super::source_forms::lower(program)?;
    infer_auto(program)?;
    lower_invariants(program, jit)?;
    lower_contracts(program, jit)?;
    rewrite_options(program)?;
    let mut owners = super::source_forms::lower_record_refs(program, writebacks)?;
    lower_defer_and_guard(program, false, &mut owners)?;
    Ok(())
}

pub(super) fn prepare_late(program: &mut Program) -> Check<()> {
    lower_defer_and_guard(program, true, &mut HashMap::new())
}

fn infer_auto(program: &mut Program) -> Check<()> {
    let mut returns = HashMap::new();
    for item in &program.items {
        // Fields share the table under names no function can have.
        if let Item::Struct { name, fields, .. } = item {
            for field in fields {
                if let Some(ty) = &field.ty {
                    returns.insert(format!("{name}.{}", field.name), ty.clone());
                }
            }
        }
        if let Item::Function {
            name, return_type, ..
        } = item
        {
            if !is_auto(return_type.as_ref()) {
                if let Some(ty) = return_type.clone() {
                    returns.insert(name.clone(), ty);
                }
            }
        }
    }
    for _ in 0..8 {
        let mut changed = false;
        for item in &mut program.items {
            let Item::Function {
                name,
                params,
                return_type,
                body,
                span,
                ..
            } = item
            else {
                continue;
            };
            let mut env = HashMap::new();
            for param in params.iter_mut() {
                if is_auto(param.ty.as_ref()) {
                    return Err(error(
                        param.span,
                        format!(
                            "native auto parameter `{}` needs a concrete type at the call boundary",
                            param.name
                        ),
                    ));
                }
                if let Some(ty) = &param.ty {
                    env.insert(param.name.clone(), ty.clone());
                }
            }
            infer_block(body, &mut env, &returns)?;
            if is_auto(return_type.as_ref()) || return_type.is_none() && name != "main" {
                if let Some(ty) = infer_return(body, &env, &returns) {
                    *return_type = Some(ty.clone());
                    returns.insert(name.clone(), ty);
                    changed = true;
                } else if is_auto(return_type.as_ref()) {
                    return Err(error(
                        *span,
                        format!("cannot infer auto return of `{name}`"),
                    ));
                }
            } else if let Some(ty) = return_type.clone() {
                returns.insert(name.clone(), ty);
            }
        }
        if !changed {
            break;
        }
    }
    Ok(())
}

fn is_auto(ty: Option<&Type>) -> bool {
    matches!(ty, Some(Type::Unknown))
}

fn infer_block(
    block: &mut Block,
    env: &mut HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Check<()> {
    for stmt in &mut block.stmts {
        match stmt {
            Stmt::Let {
                name,
                ty,
                value,
                span,
                ..
            } => {
                if let Some(value) = value {
                    if is_auto(ty.as_ref()) {
                        let inferred = infer_expr(value, env, returns).ok_or_else(|| {
                            error(*span, format!("cannot infer auto type of `{name}`"))
                        })?;
                        *ty = Some(inferred);
                    }
                }
                if let Some(found) = ty.clone() {
                    env.insert(name.clone(), found);
                }
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                let mut inner = env.clone();
                if let Pattern::Ident(name) = pattern {
                    match infer_expr(iter, env, returns) {
                        Some(Type::Vec(item)) if *item != Type::Unknown => {
                            inner.insert(name.clone(), *item);
                        }
                        _ if matches!(iter.kind, E::Range { .. }) => {
                            inner.insert(name.clone(), Type::Int);
                        }
                        _ => {
                            inner.remove(name);
                        }
                    }
                }
                infer_block(body, &mut inner, returns)?;
            }
            Stmt::If { then, els, .. } => {
                infer_block(then, &mut env.clone(), returns)?;
                if let Some(els) = els {
                    infer_stmt(els, env, returns)?;
                }
            }
            Stmt::While { body, .. } | Stmt::Loop { body, .. } => {
                infer_block(body, &mut env.clone(), returns)?;
            }
            Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
                infer_block(body, &mut env.clone(), returns)?;
            }
            Stmt::Guard { els, .. } => infer_block(els, &mut env.clone(), returns)?,
            _ => {}
        }
    }
    Ok(())
}

fn infer_stmt(
    stmt: &mut Stmt,
    env: &mut HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Check<()> {
    let mut block = Block {
        stmts: vec![stmt.clone()],
        tail: None,
        span: stmt.span(),
    };
    infer_block(&mut block, env, returns)?;
    *stmt = block.stmts.pop().unwrap();
    Ok(())
}

fn infer_return(
    block: &Block,
    env: &HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Option<Type> {
    let mut found = None;
    collect_returns(block, env, returns, &mut found);
    found
}

fn collect_returns(
    block: &Block,
    env: &HashMap<String, Type>,
    returns: &HashMap<String, Type>,
    found: &mut Option<Type>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Return {
                value: Some(value), ..
            } => {
                if let Some(ty) = infer_expr(value, env, returns) {
                    *found = Some(ty);
                }
            }
            Stmt::If { then, els, .. } => {
                collect_returns(then, env, returns, found);
                if let Some(Stmt::BlockStmt(body)) = els.as_deref() {
                    collect_returns(body, env, returns, found);
                }
            }
            Stmt::While { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::For { body, .. }
            | Stmt::BlockStmt(body)
            | Stmt::Defer { body, .. }
            | Stmt::Guard { els: body, .. } => collect_returns(body, env, returns, found),
            _ => {}
        }
    }
    if let Some(tail) = &block.tail {
        if let Some(ty) = infer_expr(tail, env, returns) {
            *found = Some(ty);
        }
    }
}

fn record_name(ty: &Type) -> Option<String> {
    match ty {
        Type::Named(name, args) if args.is_empty() => {
            let name = name.strip_prefix('&').unwrap_or(name).trim_start();
            Some(name.strip_prefix("mut ").unwrap_or(name).trim().to_owned())
        }
        _ => None,
    }
}

fn infer_expr(
    expr: &Expr,
    env: &HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Option<Type> {
    match &expr.kind {
        E::Literal(Literal::Int(_)) => Some(Type::Int),
        E::Literal(Literal::Bool(_)) => Some(Type::Bool),
        E::Literal(Literal::Str(_)) => Some(Type::Str),
        E::Literal(Literal::Float(_)) => Some(Type::Float),
        E::Cast { ty, .. } => Some(ty.clone()),
        E::StructLit { name, .. } => Some(Type::Named(name.replace("::<", "<"), Vec::new())),
        E::Ident(name) => env.get(name).cloned(),
        E::Unary {
            op: UnOp::Neg,
            expr,
        } => infer_expr(expr, env, returns),
        E::Unary { op: UnOp::Not, .. } => Some(Type::Bool),
        E::Binary { op, lhs, rhs } => match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Some(Type::Bool),
            _ => infer_expr(lhs, env, returns).or_else(|| infer_expr(rhs, env, returns)),
        },
        E::Call { callee, args, .. } => match &callee.kind {
            E::Ident(name) if name == "dbg" => match args.as_slice() {
                [] => Some(Type::Unit),
                [operand] => infer_expr(operand, env, returns),
                _ => None,
            },
            E::Ident(name) => returns.get(name).cloned(),
            E::Member {
                base,
                field,
                optional: false,
            } => {
                let owner = infer_expr(base, env, returns)?;
                if let Some(owner) = record_name(&owner) {
                    return returns.get(&format!("{owner}_{field}")).cloned();
                }
                match (&owner, field.as_str()) {
                    (Type::Str, "byte_len" | "byte_at") => Some(Type::Int),
                    (Type::Vec(_), "len") => Some(Type::Int),
                    (Type::Int | Type::Bool | Type::Float, "to_string") => Some(Type::Str),
                    _ => None,
                }
            }
            _ => None,
        },
        E::Member {
            base,
            field,
            optional: false,
        } => {
            let owner = record_name(&infer_expr(base, env, returns)?)?;
            returns.get(&format!("{owner}.{field}")).cloned()
        }
        E::Index { base, .. } => match infer_expr(base, env, returns)? {
            Type::Vec(item) if *item != Type::Unknown => Some(*item),
            _ => None,
        },
        E::Ternary { then, els, .. } => infer_expr(then, env, returns)
            .filter(|t| infer_expr(els, env, returns).as_ref() == Some(t)),
        E::If { then, .. } => infer_expr(then, env, returns),
        E::Block(block) => block
            .tail
            .as_ref()
            .and_then(|tail| infer_expr(tail, env, returns)),
        _ => None,
    }
}

fn lower_invariants(program: &mut Program, jit: bool) -> Check<()> {
    let mut specs = HashMap::new();
    for item in &program.items {
        if let Item::InvariantStruct(spec) = item {
            if !jit && spec.fields.iter().any(|(_, ty)| *ty == InvScalar::Float) {
                return Err(error(
                    spec.span,
                    "float invariant fields need the JIT or the ordinary VM",
                ));
            }
            specs.insert(spec.name.clone(), spec.clone());
        }
    }
    if specs.is_empty() {
        return Ok(());
    }
    for item in &mut program.items {
        if let Item::InvariantStruct(spec) = item {
            *item = Item::Struct {
                name: spec.name.clone(),
                generics: None,
                fields: spec
                    .fields
                    .iter()
                    .map(|(name, ty)| Field {
                        name: name.clone(),
                        ty: Some(inv_type(*ty)),
                        span: spec.span,
                    })
                    .collect(),
                span: spec.span,
            };
        }
    }
    let mut known = Types::default();
    for item in &program.items {
        match item {
            Item::Function {
                name,
                return_type: Some(ty),
                ..
            } => {
                known.returns.insert(name.clone(), ty.clone());
            }
            Item::Struct { name, fields, .. } => {
                for field in fields {
                    if let Some(ty) = &field.ty {
                        known
                            .returns
                            .insert(format!("{name}.{}", field.name), ty.clone());
                    }
                }
            }
            _ => {}
        }
    }
    let known = Known {
        specs: &specs,
        returns: known.returns,
    };
    let mut next = 0usize;
    let mut top = HashMap::new();
    let mut items = Vec::with_capacity(program.items.len());
    for mut item in std::mem::take(&mut program.items) {
        match &mut item {
            Item::Function { body, params, .. } => {
                let mut owners = HashMap::new();
                for param in params.iter() {
                    if let Some(ty) = &param.ty {
                        owners.insert(param.name.clone(), ty.clone());
                    }
                }
                rewrite_invariant_block(body, &known, &mut next, &mut owners)?;
            }
            Item::Stmt(stmt) => {
                let mut block = Block {
                    stmts: vec![stmt.clone()],
                    tail: None,
                    span: stmt.span(),
                };
                rewrite_invariant_block(&mut block, &known, &mut next, &mut top)?;
                items.extend(block.stmts.into_iter().map(Item::Stmt));
                continue;
            }
            _ => {}
        }
        items.push(item);
    }
    program.items = items;
    Ok(())
}

/// Invariant structs and the declared types of functions and fields.
#[derive(Default)]
struct Types {
    returns: HashMap<String, Type>,
}

struct Known<'a> {
    specs: &'a HashMap<String, Spec>,
    returns: HashMap<String, Type>,
}

impl std::ops::Deref for Known<'_> {
    type Target = HashMap<String, Spec>;
    fn deref(&self) -> &Self::Target {
        self.specs
    }
}

type Owners = HashMap<String, Type>;

impl Known<'_> {
    fn of(&self, owner: &str, owners: &Owners) -> Option<&Spec> {
        self.specs.get(&record_name(owners.get(owner)?)?)
    }

    fn has_field(&self, field: &str) -> bool {
        self.specs
            .values()
            .any(|spec| spec.fields.iter().any(|(name, _)| name == field))
    }

    /// Whether writing `target` may change a field an invariant covers.
    fn may_guard(&self, target: &Expr, owners: &Owners) -> bool {
        let E::Member { base, field, .. } = &target.kind else {
            return false;
        };
        if !self.has_field(field) {
            return false;
        }
        match infer_expr(base, owners, &self.returns)
            .as_ref()
            .and_then(record_name)
        {
            Some(owner) if self.specs.contains_key(&owner) => self.specs[&owner]
                .fields
                .iter()
                .any(|(name, _)| name == field),
            Some(owner) => !self.returns.contains_key(&format!("{owner}.{field}")),
            None => true,
        }
    }
}

fn inv_type(ty: InvScalar) -> Type {
    match ty {
        InvScalar::Int => Type::Int,
        InvScalar::Bool => Type::Bool,
        InvScalar::Float => Type::Float,
    }
}

/// Hoist the checks of a construction that is the whole value of a statement.
fn hoist_construct(
    value: &mut Expr,
    specs: &Known,
    next: &mut usize,
    owners: &Owners,
    out: &mut Vec<Stmt>,
) -> Check<Option<String>> {
    positional_construct(value, specs)?;
    let at = value.span;
    let E::StructLit {
        name,
        fields,
        spread: None,
    } = &mut value.kind
    else {
        return Ok(None);
    };
    let Some(spec) = specs.get(name.as_str()) else {
        return Ok(None);
    };
    for (_, field) in fields.iter_mut() {
        rewrite_try_set(field, specs, next, owners)?;
    }
    *value = checked_construct(spec, fields, at, next, out)?;
    Ok(Some(spec.name.clone()))
}

fn rewrite_invariant_block(
    block: &mut Block,
    specs: &Known,
    next: &mut usize,
    owners: &mut Owners,
) -> Check<()> {
    let mut out = Vec::new();
    for mut stmt in std::mem::take(&mut block.stmts) {
        match &mut stmt {
            Stmt::Let {
                name,
                ty,
                value: Some(value),
                ..
            } => {
                let built = hoist_construct(value, specs, next, owners, &mut out)?;
                if let Some(built) = built {
                    if ty.is_none() {
                        *ty = Some(Type::Named(built.clone(), vec![]));
                    }
                    owners.insert(name.clone(), Type::Named(built, vec![]));
                } else {
                    rewrite_try_set(value, specs, next, owners)?;
                    let inner = match &value.kind {
                        E::Unary {
                            op: UnOp::Ref | UnOp::RefMut | UnOp::Deref,
                            expr,
                        } => expr,
                        _ => &*value,
                    };
                    match ty
                        .clone()
                        .filter(|t| !is_auto(Some(t)))
                        .or_else(|| infer_expr(inner, owners, &specs.returns))
                    {
                        Some(found) => owners.insert(name.clone(), found),
                        None => owners.remove(name),
                    };
                }
            }
            Stmt::Expr(expr) => {
                if let Some(replacement) = rewrite_invariant_expr_stmt(expr, specs, next, owners)? {
                    out.extend(replacement);
                    continue;
                }
                rewrite_try_set(expr, specs, next, owners)?;
            }
            Stmt::Return {
                value: Some(expr), ..
            } => {
                if hoist_construct(expr, specs, next, owners, &mut out)?.is_none() {
                    rewrite_try_set(expr, specs, next, owners)?;
                }
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                rewrite_try_set(cond, specs, next, owners)?;
                let mut inner = owners.clone();
                if let Some(pattern) = let_pattern {
                    forget(pattern, &mut inner);
                }
                rewrite_invariant_block(then, specs, next, &mut inner)?;
                if let Some(els) = els {
                    rewrite_invariant_stmt(els, specs, next, &mut owners.clone())?;
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                rewrite_try_set(cond, specs, next, owners)?;
                let mut inner = owners.clone();
                if let Some(pattern) = let_pattern {
                    forget(pattern, &mut inner);
                }
                rewrite_invariant_block(body, specs, next, &mut inner)?;
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                rewrite_try_set(iter, specs, next, owners)?;
                let mut inner = owners.clone();
                forget(pattern, &mut inner);
                rewrite_invariant_block(body, specs, next, &mut inner)?;
            }
            Stmt::Guard { cond, els, .. } => {
                rewrite_try_set(cond, specs, next, owners)?;
                rewrite_invariant_block(els, specs, next, &mut owners.clone())?;
            }
            Stmt::Loop { body, .. }
            | Stmt::BlockStmt(body)
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. } => {
                rewrite_invariant_block(body, specs, next, &mut owners.clone())?
            }
            Stmt::IncDec { target, span, .. } if specs.may_guard(target, owners) => {
                return Err(error(
                    *span,
                    "use a plain assignment or checked setter for invariant fields",
                ));
            }
            other => super::ast_walk::stmt_children_mut(other, &mut |e| {
                rewrite_try_set(e, specs, next, owners)
            })?,
        }
        out.push(stmt);
    }
    if let Some(tail) = block.tail.take() {
        let mut tail = *tail;
        if hoist_construct(&mut tail, specs, next, owners, &mut out)?.is_none() {
            if let Some(replacement) = rewrite_invariant_expr_stmt(&mut tail, specs, next, owners)?
            {
                out.extend(replacement);
                block.stmts = out;
                return Ok(());
            }
            rewrite_try_set(&mut tail, specs, next, owners)?;
        }
        block.tail = Some(Box::new(tail));
    }
    block.stmts = out;
    Ok(())
}

/// Names bound by a pattern have no known type.
fn forget(pattern: &Pattern, owners: &mut Owners) {
    match pattern {
        Pattern::Ident(name) => {
            owners.remove(name);
        }
        Pattern::Bind(name, inner) => {
            owners.remove(name);
            forget(inner, owners);
        }
        Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
            elems.iter().for_each(|p| forget(p, owners))
        }
        Pattern::Fields { fields, .. } => fields.iter().for_each(|(_, p)| forget(p, owners)),
        _ => {}
    }
}

/// `Name::new(a, b)` names the fields of an invariant struct in declaration
/// order. The literal it becomes goes through the same checked construction.
fn positional_construct(value: &mut Expr, specs: &HashMap<String, Spec>) -> Check<()> {
    let E::Call {
        callee,
        args,
        turbofish: None,
    } = &value.kind
    else {
        return Ok(());
    };
    let E::Path { segments } = &callee.kind else {
        return Ok(());
    };
    let [owner, method] = segments.as_slice() else {
        return Ok(());
    };
    let Some(spec) = specs.get(owner).filter(|_| method == "new") else {
        return Ok(());
    };
    if args.len() != spec.fields.len() {
        return Err(error(
            value.span,
            format!("{owner}::new expects {} fields", spec.fields.len()),
        ));
    }
    value.kind = E::StructLit {
        name: spec.name.clone(),
        fields: spec
            .fields
            .iter()
            .map(|(name, _)| name.clone())
            .zip(args.iter().cloned())
            .collect(),
        spread: None,
    };
    Ok(())
}

fn rewrite_invariant_stmt(
    stmt: &mut Stmt,
    specs: &Known,
    next: &mut usize,
    owners: &mut Owners,
) -> Check<()> {
    let mut block = Block {
        stmts: vec![stmt.clone()],
        tail: None,
        span: stmt.span(),
    };
    rewrite_invariant_block(&mut block, specs, next, owners)?;
    if block.stmts.len() == 1 {
        *stmt = block.stmts.pop().unwrap();
        Ok(())
    } else {
        *stmt = Stmt::BlockStmt(block);
        Ok(())
    }
}

fn rewrite_invariant_expr_stmt(
    expr: &mut Expr,
    specs: &Known,
    next: &mut usize,
    owners: &Owners,
) -> Check<Option<Vec<Stmt>>> {
    let at = expr.span;
    if let E::Assign {
        target,
        op: AssignOp::Plain,
        value,
    } = &mut expr.kind
    {
        if let E::Member {
            base,
            field,
            optional: false,
        } = &target.kind
        {
            if let E::Ident(owner) = &base.kind {
                if let Some(spec) = specs.of(owner, owners) {
                    if spec.fields.iter().any(|(name, _)| name == field) {
                        rewrite_try_set(value, specs, next, owners)?;
                        return Ok(Some(checked_field_store(
                            spec, owner, field, value, at, next, false,
                        )?));
                    }
                }
            }
        }
    }
    if let E::Call { callee, args, .. } = &mut expr.kind {
        if let E::Member {
            base,
            field,
            optional: false,
        } = &callee.kind
        {
            if let E::Ident(owner) = &base.kind {
                if let Some(field_name) = field.strip_prefix("set_") {
                    if let Some(spec) = specs
                        .of(owner, owners)
                        .or_else(|| spec_for_setter(specs, field_name))
                    {
                        if args.len() != 1 {
                            return Err(error(at, "set_<field> expects one value"));
                        }
                        rewrite_try_set(&mut args[0], specs, next, owners)?;
                        return Ok(Some(checked_field_store(
                            spec, owner, field_name, &args[0], at, next, false,
                        )?));
                    }
                }
            }
        }
    }
    Ok(None)
}

fn rewrite_try_set(expr: &mut Expr, specs: &Known, next: &mut usize, owners: &Owners) -> Check<()> {
    let at = expr.span;
    match &mut expr.kind {
        E::Block(body) => {
            return rewrite_invariant_block(body, specs, next, &mut owners.clone());
        }
        E::Match { scrutinee, arms } => {
            rewrite_try_set(scrutinee, specs, next, owners)?;
            for arm in arms {
                let mut inner = owners.clone();
                forget(&arm.pattern, &mut inner);
                if let Some(guard) = &mut arm.guard {
                    rewrite_try_set(guard, specs, next, &inner)?;
                }
                rewrite_try_set(&mut arm.body, specs, next, &inner)?;
            }
            return Ok(());
        }
        E::Assign { target, op, .. } if specs.may_guard(target, owners) => {
            return Err(error(
                at,
                if *op == AssignOp::Plain {
                    "write this invariant field in its own statement, through a typed local"
                } else {
                    "use a plain assignment or checked setter for invariant fields"
                },
            ));
        }
        E::Unary {
            op: UnOp::RefMut,
            expr: inner,
        } if specs.may_guard(inner, owners) => {
            return Err(error(
                at,
                "mutable field references are not supported for invariant fields",
            ));
        }
        E::StructLit {
            name,
            spread: Some(_),
            ..
        } if specs.contains_key(name.as_str()) => {
            return Err(error(
                at,
                "an invariant struct cannot be built with a spread",
            ));
        }
        _ => {}
    }
    let mut out = Vec::new();
    if hoist_construct(expr, specs, next, owners, &mut out)?.is_some() {
        let built = std::mem::replace(expr, ident("", at));
        *expr = Expr::new(
            E::Block(Block {
                stmts: out,
                tail: Some(Box::new(built)),
                span: at,
            }),
            at,
        );
        return Ok(());
    }
    match &mut expr.kind {
        E::Call { callee, args, .. } => {
            rewrite_try_set(callee, specs, next, owners)?;
            for arg in args.iter_mut() {
                rewrite_try_set(arg, specs, next, owners)?;
            }
            let E::Member {
                base,
                field,
                optional: false,
            } = &callee.kind
            else {
                return Ok(());
            };
            let E::Ident(owner) = &base.kind else {
                return Ok(());
            };
            let Some(field_name) = field.strip_prefix("try_set_") else {
                return Ok(());
            };
            let Some(spec) = specs
                .of(owner, owners)
                .filter(|spec| spec.fields.iter().any(|(name, _)| name == field_name))
            else {
                return Ok(());
            };
            if args.len() != 1 {
                return Err(error(expr.span, "try_set_<field> expects one value"));
            }
            let at = expr.span;
            let candidate = fresh(next, "inv");
            let ok = fresh(next, "inv_ok");
            let ty = spec
                .fields
                .iter()
                .find(|(name, _)| name == field_name)
                .map(|(_, ty)| inv_type(*ty))
                .unwrap_or(Type::Int);
            let mut temps = HashMap::new();
            for (name, _) in &spec.fields {
                if name == field_name {
                    temps.insert(name.clone(), candidate.clone());
                } else {
                    temps.insert(name.clone(), format!("{owner}.{name}"));
                }
            }
            let mut predicate = Expr::new(E::Literal(Literal::Bool(true)), at);
            for (index, item) in spec.predicates.iter().enumerate() {
                let item = subst_owner_fields(item, owner, &temps);
                predicate = if index == 0 {
                    item
                } else {
                    Expr::new(
                        E::Binary {
                            op: BinOp::And,
                            lhs: Box::new(predicate),
                            rhs: Box::new(item),
                        },
                        at,
                    )
                };
            }
            *expr = Expr::new(
                E::Block(Block {
                    stmts: vec![
                        Stmt::Let {
                            name: candidate.clone(),
                            mutable: false,
                            ty: Some(ty),
                            value: Some(args[0].clone()),
                            span: at,
                        },
                        Stmt::Let {
                            name: ok.clone(),
                            mutable: false,
                            ty: Some(Type::Bool),
                            value: Some(predicate),
                            span: at,
                        },
                        Stmt::If {
                            cond: ident(&ok, at),
                            let_pattern: None,
                            then: Block {
                                stmts: vec![Stmt::Expr(Expr::new(
                                    E::Assign {
                                        target: Box::new(member(owner, field_name, at)),
                                        op: AssignOp::Plain,
                                        value: Box::new(ident(&candidate, at)),
                                    },
                                    at,
                                ))],
                                tail: None,
                                span: at,
                            },
                            els: None,
                            span: at,
                        },
                    ],
                    tail: Some(Box::new(ident(&ok, at))),
                    span: at,
                }),
                at,
            );
        }
        _ => super::ast_walk::children_mut(expr, &mut |e| rewrite_try_set(e, specs, next, owners))?,
    }
    Ok(())
}

fn spec_for_setter<'a>(specs: &'a HashMap<String, Spec>, field: &str) -> Option<&'a Spec> {
    let mut found = None;
    for spec in specs.values() {
        if spec.fields.iter().any(|(name, _)| name == field) {
            if found.is_some() {
                return None;
            }
            found = Some(spec);
        }
    }
    found
}

fn checked_construct(
    spec: &Spec,
    fields: &[(String, Expr)],
    at: Span,
    next: &mut usize,
    out: &mut Vec<Stmt>,
) -> Check<Expr> {
    let mut temps = HashMap::new();
    for (name, value) in fields {
        let temp = fresh(next, "inv");
        let ty = spec
            .fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, ty)| inv_type(*ty))
            .ok_or_else(|| error(at, format!("unknown invariant field {name}")))?;
        out.push(Stmt::Let {
            name: temp.clone(),
            mutable: false,
            ty: Some(ty),
            value: Some(value.clone()),
            span: at,
        });
        temps.insert(name.clone(), temp);
    }
    if temps.len() != spec.fields.len() || fields.len() != spec.fields.len() {
        return Err(error(
            at,
            format!("wrong field set for invariant type {}", spec.name),
        ));
    }
    for predicate in &spec.predicates {
        out.push(trap_unless(subst_fields(predicate, &temps), at));
    }
    Ok(Expr::new(
        E::StructLit {
            name: spec.name.clone(),
            fields: spec
                .fields
                .iter()
                .map(|(name, _)| {
                    (
                        name.clone(),
                        ident(temps.get(name).expect("invariant field"), at),
                    )
                })
                .collect(),
            spread: None,
        },
        at,
    ))
}

fn checked_field_store(
    spec: &Spec,
    owner: &str,
    field: &str,
    value: &Expr,
    at: Span,
    next: &mut usize,
    _try_mode: bool,
) -> Check<Vec<Stmt>> {
    let temp = fresh(next, "inv");
    let ty = spec
        .fields
        .iter()
        .find(|(name, _)| name == field)
        .map(|(_, ty)| inv_type(*ty))
        .ok_or_else(|| error(at, format!("unknown invariant field {field}")))?;
    let mut temps = HashMap::new();
    for (name, _) in &spec.fields {
        if name == field {
            temps.insert(name.clone(), temp.clone());
        } else {
            temps.insert(name.clone(), format!("{owner}.{name}"));
        }
    }
    let mut stmts = vec![Stmt::Let {
        name: temp.clone(),
        mutable: false,
        ty: Some(ty),
        value: Some(value.clone()),
        span: at,
    }];
    for predicate in &spec.predicates {
        stmts.push(trap_unless(
            subst_owner_fields(predicate, owner, &temps),
            at,
        ));
    }
    stmts.push(Stmt::Expr(Expr::new(
        E::Assign {
            target: Box::new(member(owner, field, at)),
            op: AssignOp::Plain,
            value: Box::new(ident(&temp, at)),
        },
        at,
    )));
    Ok(stmts)
}

fn subst_fields(expr: &Expr, temps: &HashMap<String, String>) -> Expr {
    let mut expr = expr.clone();
    subst_expr(&mut expr, &|name| temps.get(name).cloned());
    expr
}

fn subst_owner_fields(expr: &Expr, owner: &str, temps: &HashMap<String, String>) -> Expr {
    let mut expr = expr.clone();
    subst_expr(&mut expr, &|name| {
        temps.get(name).map(|slot| {
            if slot.contains('.') {
                format!("__field__{owner}__{name}")
            } else {
                slot.clone()
            }
        })
    });
    restore_fields(&mut expr, owner);
    expr
}

fn restore_fields(expr: &mut Expr, owner: &str) {
    match &mut expr.kind {
        E::Ident(name) => {
            if let Some(field) = name.strip_prefix(&format!("__field__{owner}__")) {
                expr.kind = E::Member {
                    base: Box::new(ident(owner, expr.span)),
                    field: field.to_string(),
                    optional: false,
                };
            }
        }
        E::Unary { expr, .. } => restore_fields(expr, owner),
        E::Binary { lhs, rhs, .. } => {
            restore_fields(lhs, owner);
            restore_fields(rhs, owner);
        }
        _ => {}
    }
}

fn subst_expr(expr: &mut Expr, rename: &dyn Fn(&str) -> Option<String>) {
    match &mut expr.kind {
        E::Ident(name) => {
            if let Some(next) = rename(name) {
                *name = next;
            }
        }
        E::Unary { expr, .. } => subst_expr(expr, rename),
        E::Binary { lhs, rhs, .. } => {
            subst_expr(lhs, rename);
            subst_expr(rhs, rename);
        }
        _ => {}
    }
}

fn lower_contracts(program: &mut Program, jit: bool) -> Check<()> {
    for item in &mut program.items {
        let Item::Function {
            name,
            params,
            return_type,
            body,
            ..
        } = item
        else {
            continue;
        };
        let Some(Stmt::Contracts { clauses, span }) = body.stmts.first().cloned() else {
            continue;
        };
        body.stmts.remove(0);
        let mut prefix = Vec::new();
        let mut olds = HashSet::new();
        collect_olds_block(body, &mut olds);
        for clause in &clauses {
            collect_olds_expr(&clause.expr, &mut olds);
        }
        for param in params.iter() {
            if olds.contains(&param.name) {
                let ty = param.ty.clone().unwrap_or(Type::Int);
                if !jit && matches!(ty, Type::Float | Type::Float32) {
                    return Err(error(
                        span,
                        "float contracts need the JIT or the ordinary VM",
                    ));
                }
                prefix.push(Stmt::Let {
                    name: old_name(&param.name),
                    mutable: false,
                    ty: Some(ty),
                    value: Some(ident(&param.name, span)),
                    span,
                });
            }
            if measured_parameters(&clauses).contains(param.name.as_str()) {
                if !holds_vector(param.ty.as_ref()) {
                    return Err(error(
                        span,
                        format!("contract length `{}.len()` needs a vector", param.name),
                    ));
                }
                prefix.push(Stmt::Let {
                    name: length_name(&param.name),
                    mutable: false,
                    ty: Some(Type::Int),
                    value: Some(length_of(&param.name, span)),
                    span,
                });
            }
            for field in field_snapshots(&clauses, &param.name) {
                prefix.push(Stmt::Let {
                    name: old_field_name(&param.name, &field),
                    mutable: false,
                    ty: None,
                    value: Some(member(&param.name, &field, span)),
                    span,
                });
            }
        }
        let mut ghosts = HashMap::new();
        for clause in &clauses {
            match &clause.kind {
                ClauseKind::Requires => {
                    reject_unsupported_contract(&clause.expr, jit)?;
                    let mut expr = clause.expr.clone();
                    rewrite_lengths(&mut expr, "result");
                    prefix.push(trap_unless(expr, clause.span));
                }
                ClauseKind::Ghost(ghost) => {
                    reject_unsupported_contract(&clause.expr, jit)?;
                    let ty = contract_type(&clause.expr).unwrap_or(Type::Int);
                    let mut value = clause.expr.clone();
                    rewrite_lengths(&mut value, "result");
                    prefix.push(Stmt::Let {
                        name: ghost.clone(),
                        mutable: false,
                        ty: Some(ty),
                        value: Some(value),
                        span: clause.span,
                    });
                    ghosts.insert(ghost.clone(), ());
                }
                ClauseKind::Ensures => reject_unsupported_contract(&clause.expr, jit)?,
            }
        }
        let ensures: Vec<Clause> = clauses
            .iter()
            .filter(|clause| matches!(clause.kind, ClauseKind::Ensures))
            .cloned()
            .collect();
        if !ensures.is_empty() {
            let result_ty = return_type.clone().unwrap_or(Type::Unit);
            let reads_result = ensures.iter().any(|c| {
                super::ast_walk::any(
                    &c.expr,
                    &|e| matches!(&e.kind, E::Ident(n) if n == "result"),
                )
            });
            if matches!(result_ty, Type::Unit) && (return_type.is_some() || !reads_result) {
                // A function without a result also ends by running off its end.
                rewrite_ensures(body, &ensures, &result_ty, name, false)?;
                if !matches!(body.stmts.last(), Some(Stmt::Return { .. })) || body.tail.is_some() {
                    if let Some(tail) = body.tail.take() {
                        body.stmts.push(Stmt::Expr(*tail));
                    }
                    let mut checks = ensured_return(None, span, &ensures, &result_ty, name);
                    checks.pop();
                    body.stmts.extend(checks);
                }
            } else {
                rewrite_ensures(body, &ensures, &result_ty, name, true)?;
            }
        }
        prefix.append(&mut body.stmts);
        body.stmts = prefix;
    }
    Ok(())
}

fn contract_type(expr: &Expr) -> Option<Type> {
    match &expr.kind {
        E::Literal(Literal::Bool(_)) => Some(Type::Bool),
        E::Literal(Literal::Float(_)) => Some(Type::Float),
        E::Binary {
            op:
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or,
            ..
        } => Some(Type::Bool),
        E::Unary { op: UnOp::Not, .. } => Some(Type::Bool),
        _ => Some(Type::Int),
    }
}

fn reject_unsupported_contract(expr: &Expr, jit: bool) -> Check<()> {
    match &expr.kind {
        E::Literal(Literal::Float(_)) if !jit => Err(error(
            expr.span,
            "float contracts need the JIT or the ordinary VM",
        )),
        E::Member {
            base,
            optional: false,
            ..
        } => reject_unsupported_contract(base, jit),
        E::Call { .. } if measured(expr).is_some() => Ok(()),
        E::Call { args, .. } if old_param(expr).is_some() || old_field(expr).is_some() => {
            for arg in args {
                reject_unsupported_contract(arg, jit)?;
            }
            Ok(())
        }
        E::Call { .. } => Err(error(
            expr.span,
            "native contracts allow only vector.len(), old(parameter) and old(parameter.field)",
        )),
        E::Unary { expr, .. } => reject_unsupported_contract(expr, jit),
        E::Binary { lhs, rhs, .. } => {
            reject_unsupported_contract(lhs, jit)?;
            reject_unsupported_contract(rhs, jit)
        }
        E::Literal(_) | E::Ident(_) => Ok(()),
        _ => Err(error(
            expr.span,
            "native contracts allow only read-only scalar expressions",
        )),
    }
}

fn collect_olds_block(block: &Block, olds: &mut HashSet<String>) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Expr(value) => collect_olds_expr(value, olds),
            Stmt::If {
                cond, then, els, ..
            } => {
                collect_olds_expr(cond, olds);
                collect_olds_block(then, olds);
                if let Some(Stmt::BlockStmt(body)) = els.as_deref() {
                    collect_olds_block(body, olds);
                }
            }
            _ => {}
        }
    }
}

fn collect_olds_expr(expr: &Expr, olds: &mut HashSet<String>) {
    if let Some(name) = old_param(expr) {
        olds.insert(name.to_string());
    }
    match &expr.kind {
        E::Unary { expr, .. } => collect_olds_expr(expr, olds),
        E::Binary { lhs, rhs, .. } => {
            collect_olds_expr(lhs, olds);
            collect_olds_expr(rhs, olds);
        }
        E::Call { args, .. } => {
            for arg in args {
                collect_olds_expr(arg, olds);
            }
        }
        _ => {}
    }
}

fn old_param(expr: &Expr) -> Option<&str> {
    let E::Call { callee, args, .. } = &expr.kind else {
        return None;
    };
    if !matches!(&callee.kind, E::Ident(name) if name == "old") || args.len() != 1 {
        return None;
    }
    match &args[0].kind {
        E::Ident(name) => Some(name),
        _ => None,
    }
}

/// `yields` tells whether the block's last expression is the function's result: in a loop
/// body, or a branch with code after it, that expression is only a statement.
fn rewrite_ensures(
    block: &mut Block,
    ensures: &[Clause],
    result_ty: &Type,
    function: &str,
    yields: bool,
) -> Check<()> {
    let mut out = Vec::new();
    let count = block.stmts.len();
    for (index, mut stmt) in std::mem::take(&mut block.stmts).into_iter().enumerate() {
        let last = yields && index + 1 == count && block.tail.is_none();
        let mut inner = |e: &mut Expr| ensure_inside(e, ensures, result_ty, function);
        match &mut stmt {
            Stmt::If { cond, .. }
            | Stmt::While { cond, .. }
            | Stmt::For { iter: cond, .. }
            | Stmt::Guard { cond, .. } => inner(cond)?,
            other => super::ast_walk::stmt_children_mut(other, &mut inner)?,
        }
        match &mut stmt {
            Stmt::Return { value, span } => {
                out.extend(ensured_return(
                    value.take(),
                    *span,
                    ensures,
                    result_ty,
                    function,
                ));
                continue;
            }
            Stmt::If { then, els, .. } => {
                rewrite_ensures(then, ensures, result_ty, function, last)?;
                if let Some(els) = els {
                    rewrite_ensures_stmt(els, ensures, result_ty, function, last)?;
                }
            }
            Stmt::BlockStmt(body) => rewrite_ensures(body, ensures, result_ty, function, last)?,
            Stmt::While { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::For { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Guard { els: body, .. } => {
                rewrite_ensures(body, ensures, result_ty, function, false)?
            }
            _ => {}
        }
        out.push(stmt);
    }
    if let Some(tail) = &mut block.tail {
        ensure_inside(tail, ensures, result_ty, function)?;
    }
    if let Some(tail) = block.tail.take_if(|_| yields) {
        let at = tail.span;
        let mut wrapped = ensured_return(Some(*tail), at, ensures, result_ty, function);
        if let Some(Stmt::Return { value, .. }) = wrapped.pop() {
            block.tail = value.map(Box::new);
        }
        out.extend(wrapped);
    }
    block.stmts = out;
    Ok(())
}

/// Check `return` statements inside expressions, such as match arms.
fn ensure_inside(
    expr: &mut Expr,
    ensures: &[Clause],
    result_ty: &Type,
    function: &str,
) -> Check<()> {
    match &mut expr.kind {
        E::Block(body) => rewrite_ensures(body, ensures, result_ty, function, false),
        E::Closure { .. } => Ok(()),
        _ => super::ast_walk::children_mut(expr, &mut |child| {
            ensure_inside(child, ensures, result_ty, function)
        }),
    }
}

fn rewrite_ensures_stmt(
    stmt: &mut Stmt,
    ensures: &[Clause],
    result_ty: &Type,
    function: &str,
    yields: bool,
) -> Check<()> {
    let mut block = Block {
        stmts: vec![stmt.clone()],
        tail: None,
        span: stmt.span(),
    };
    rewrite_ensures(&mut block, ensures, result_ty, function, yields)?;
    *stmt = if block.stmts.len() == 1 {
        block.stmts.pop().unwrap()
    } else {
        Stmt::BlockStmt(block)
    };
    Ok(())
}

fn ensured_return(
    value: Option<Expr>,
    at: Span,
    ensures: &[Clause],
    result_ty: &Type,
    _function: &str,
) -> Vec<Stmt> {
    let mut stmts = Vec::new();
    // A returned local is read where it is: a vector could not move to another name from
    // inside a nested block, and a scalar needs no copy.
    let local = match value.as_ref().map(|value| &value.kind) {
        Some(E::Ident(name)) => Some(name.clone()),
        _ => None,
    };
    let result = local.clone().unwrap_or_else(|| "__contract_result".into());
    if let Some(value) = value.clone().filter(|_| local.is_none()) {
        stmts.push(Stmt::Let {
            name: result.clone(),
            mutable: false,
            ty: Some(result_ty.clone()),
            value: Some(value),
            span: at,
        });
    }
    for clause in ensures {
        let mut expr = clause.expr.clone();
        rewrite_lengths(&mut expr, &result);
        rewrite_contract_names(&mut expr, &result);
        stmts.push(trap_unless(expr, clause.span));
    }
    stmts.push(Stmt::Return {
        value: value.map(|_| ident(&result, at)),
        span: at,
    });
    stmts
}

fn holds_vector(ty: Option<&Type>) -> bool {
    match ty {
        Some(Type::Vec(_)) => true,
        Some(Type::Named(name, args)) => {
            let name = name.trim_start_matches('&').trim_start();
            let name = name.strip_prefix("mut ").unwrap_or(name).trim_start();
            name == "Vec" && !args.is_empty() || name.starts_with("Vec<")
        }
        _ => false,
    }
}

fn length_name(param: &str) -> String {
    format!("__contract_length_{param}")
}

fn length_of(name: &str, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(member(name, "len", span)),
            args: Vec::new(),
            turbofish: None,
        },
        span,
    )
}

/// A parameter's length is the one on entry; the length of `result` is read from the result.
fn rewrite_lengths(expr: &mut Expr, result: &str) {
    if let Some(name) = measured(expr).map(str::to_string) {
        *expr = if name == "result" {
            length_of(result, expr.span)
        } else {
            ident(&length_name(&name), expr.span)
        };
        return;
    }
    match &mut expr.kind {
        E::Unary { expr, .. } => rewrite_lengths(expr, result),
        E::Binary { lhs, rhs, .. } => {
            rewrite_lengths(lhs, result);
            rewrite_lengths(rhs, result);
        }
        _ => {}
    }
}

fn rewrite_contract_names(expr: &mut Expr, result: &str) {
    match &mut expr.kind {
        E::Ident(name) if name == "result" => *name = result.into(),
        E::Call { .. } => {
            if let Some(param) = old_param(expr).map(str::to_string) {
                expr.kind = E::Ident(old_name(&param));
            }
        }
        E::Unary { expr, .. } => rewrite_contract_names(expr, result),
        E::Binary { lhs, rhs, .. } => {
            rewrite_contract_names(lhs, result);
            rewrite_contract_names(rhs, result);
        }
        E::Member { base, .. } => rewrite_contract_names(base, result),
        _ => {}
    }
    if let Some((param, field)) =
        old_field(expr).map(|(param, field)| (param.to_string(), field.to_string()))
    {
        expr.kind = E::Ident(old_field_name(&param, &field));
    }
}

fn old_field(expr: &Expr) -> Option<(&str, &str)> {
    let E::Call { callee, args, .. } = &expr.kind else {
        return None;
    };
    if !matches!(&callee.kind, E::Ident(name) if name == "old") || args.len() != 1 {
        return None;
    }
    let E::Member {
        base,
        field,
        optional: false,
    } = &args[0].kind
    else {
        return None;
    };
    let E::Ident(param) = &base.kind else {
        return None;
    };
    Some((param, field))
}

fn old_field_name(param: &str, field: &str) -> String {
    format!("__old_{param}_{field}")
}

fn old_name(param: &str) -> String {
    format!("__old_{param}")
}

fn field_snapshots(clauses: &[Clause], param: &str) -> Vec<String> {
    let mut fields = Vec::new();
    for clause in clauses {
        collect_field_snapshots(&clause.expr, param, &mut fields);
    }
    fields
}

fn collect_field_snapshots(expr: &Expr, param: &str, fields: &mut Vec<String>) {
    if let Some((owner, field)) = old_field(expr) {
        if owner == param && !fields.iter().any(|known| known == field) {
            fields.push(field.to_string());
        }
    }
    match &expr.kind {
        E::Unary { expr, .. } | E::Member { base: expr, .. } => {
            collect_field_snapshots(expr, param, fields);
        }
        E::Binary { lhs, rhs, .. } => {
            collect_field_snapshots(lhs, param, fields);
            collect_field_snapshots(rhs, param, fields);
        }
        E::Call { args, .. } => {
            for arg in args {
                collect_field_snapshots(arg, param, fields);
            }
        }
        _ => {}
    }
}

fn rewrite_options(program: &mut Program) -> Check<()> {
    let mut used_int = false;
    let mut used_bool = false;
    let mut records = Vec::new();
    for item in &program.items {
        scan_option_item(item, &mut used_int, &mut used_bool);
        collect_option_records(item, &mut records);
    }
    if !used_int && !used_bool && records.is_empty() {
        return Ok(());
    }
    let span = Span::default();
    if used_int {
        program.items.insert(
            0,
            Item::Enum {
                name: OPTION_INT.into(),
                variants: vec!["None".into(), "Some(int)".into()],
                span,
            },
        );
    }
    if used_bool {
        program.items.insert(
            0,
            Item::Enum {
                name: OPTION_BOOL.into(),
                variants: vec!["None".into(), "Some(bool)".into()],
                span,
            },
        );
    }
    for record in records {
        program.items.insert(
            0,
            Item::Enum {
                name: format!("__AstraOption_{record}"),
                variants: vec!["None".into(), format!("Some({record})")],
                span,
            },
        );
    }
    let returns = function_returns(program);
    let signatures = function_params(program);
    for item in &mut program.items {
        match item {
            Item::Function {
                params,
                return_type,
                body,
                ..
            } => {
                for param in params.iter_mut() {
                    if let Some(ty) = &mut param.ty {
                        rewrite_option_type(ty);
                    }
                }
                if let Some(ty) = return_type {
                    rewrite_option_type(ty);
                }
                let mut env = param_env(params);
                rewrite_option_block(body, &mut env, &returns)?;
                fix_option_calls_block(body, &signatures);
            }
            Item::Stmt(stmt) => {
                let mut block = Block {
                    stmts: vec![stmt.clone()],
                    tail: None,
                    span: stmt.span(),
                };
                rewrite_option_block(&mut block, &mut HashMap::new(), &returns)?;
                fix_option_calls_block(&mut block, &signatures);
                *stmt = block.stmts.pop().unwrap();
            }
            _ => {}
        }
    }
    Ok(())
}

fn function_params(program: &Program) -> HashMap<String, Vec<Option<Type>>> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function { name, params, .. } => Some((
                name.clone(),
                params.iter().map(|param| param.ty.clone()).collect(),
            )),
            _ => None,
        })
        .collect()
}

fn fix_option_calls_block(block: &mut Block, params: &HashMap<String, Vec<Option<Type>>>) {
    for stmt in &mut block.stmts {
        fix_option_calls_stmt(stmt, params);
    }
    if let Some(tail) = &mut block.tail {
        fix_option_calls_expr(tail, params);
    }
}

fn fix_option_calls_stmt(stmt: &mut Stmt, params: &HashMap<String, Vec<Option<Type>>>) {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => fix_option_calls_expr(value, params),
        Stmt::If {
            cond, then, els, ..
        } => {
            fix_option_calls_expr(cond, params);
            fix_option_calls_block(then, params);
            if let Some(els) = els {
                fix_option_calls_stmt(els, params);
            }
        }
        Stmt::While { cond, body, .. } => {
            fix_option_calls_expr(cond, params);
            fix_option_calls_block(body, params);
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            fix_option_calls_block(body, params);
        }
        Stmt::For { iter, body, .. } => {
            fix_option_calls_expr(iter, params);
            fix_option_calls_block(body, params);
        }
        Stmt::Guard { cond, els, .. } => {
            fix_option_calls_expr(cond, params);
            fix_option_calls_block(els, params);
        }
        _ => {}
    }
}

fn fix_option_calls_expr(expr: &mut Expr, params: &HashMap<String, Vec<Option<Type>>>) {
    match &mut expr.kind {
        E::Call { callee, args, .. } => {
            fix_option_calls_expr(callee, params);
            for arg in args.iter_mut() {
                fix_option_calls_expr(arg, params);
            }
            let E::Ident(name) = &callee.kind else {
                return;
            };
            let Some(sig) = params.get(name) else {
                return;
            };
            for (arg, ty) in args.iter_mut().zip(sig) {
                let Some(owner) = ty.as_ref().and_then(option_owner) else {
                    continue;
                };
                if let E::Path { segments } = &mut arg.kind {
                    if segments.len() == 2 && segments[0].starts_with("__AstraOption") {
                        segments[0] = owner;
                    }
                }
            }
        }
        E::Member { base, .. } => fix_option_calls_expr(base, params),
        E::Unary { expr, .. } => fix_option_calls_expr(expr, params),
        E::Binary { lhs, rhs, .. } => {
            fix_option_calls_expr(lhs, params);
            fix_option_calls_expr(rhs, params);
        }
        E::Block(block) => fix_option_calls_block(block, params),
        E::Match { scrutinee, arms } => {
            fix_option_calls_expr(scrutinee, params);
            for arm in arms {
                fix_option_calls_expr(&mut arm.body, params);
            }
        }
        _ => {}
    }
}

fn function_returns(program: &Program) -> HashMap<String, Type> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function {
                name,
                return_type: Some(ty),
                ..
            } => Some((name.clone(), ty.clone())),
            _ => None,
        })
        .collect()
}

fn param_env(params: &[Param]) -> HashMap<String, Type> {
    params
        .iter()
        .filter_map(|param| param.ty.clone().map(|ty| (param.name.clone(), ty)))
        .collect()
}

fn scan_option_item(item: &Item, ints: &mut bool, bools: &mut bool) {
    match item {
        Item::Function {
            params,
            return_type,
            body,
            ..
        } => {
            for param in params {
                scan_option_type(param.ty.as_ref(), ints, bools);
            }
            scan_option_type(return_type.as_ref(), ints, bools);
            scan_option_block(body, ints, bools);
        }
        Item::Stmt(stmt) => scan_option_stmt(stmt, ints, bools),
        _ => {}
    }
}

fn scan_option_type(ty: Option<&Type>, ints: &mut bool, bools: &mut bool) {
    match ty {
        Some(Type::Option(inner)) if **inner == Type::Bool => *bools = true,
        Some(Type::Option(inner)) if matches!(**inner, Type::Int) => *ints = true,
        Some(ty) if option_enum_name(ty).as_deref() == Some(OPTION_BOOL) => *bools = true,
        Some(ty) if option_enum_name(ty).as_deref() == Some(OPTION_INT) => *ints = true,
        _ => {}
    }
}

fn note_option_record(ty: &Type, records: &mut Vec<String>) {
    if let Some(name) = option_enum_name(ty) {
        if let Some(record) = name.strip_prefix("__AstraOption_") {
            if !records.iter().any(|known| known == record) {
                records.push(record.to_string());
            }
        }
    }
}

fn collect_option_records(item: &Item, records: &mut Vec<String>) {
    match item {
        Item::Function {
            params,
            return_type,
            body,
            ..
        } => {
            for param in params {
                if let Some(ty) = &param.ty {
                    note_option_record(ty, records);
                }
            }
            if let Some(ty) = return_type {
                note_option_record(ty, records);
            }
            collect_option_records_block(body, records);
        }
        Item::Stmt(stmt) => collect_option_records_stmt(stmt, records),
        _ => {}
    }
}

fn collect_option_records_block(block: &Block, records: &mut Vec<String>) {
    for stmt in &block.stmts {
        collect_option_records_stmt(stmt, records);
    }
    if let Some(tail) = &block.tail {
        collect_option_records_expr(tail, records);
    }
}

fn collect_option_records_stmt(stmt: &Stmt, records: &mut Vec<String>) {
    match stmt {
        Stmt::Let { ty, value, .. } => {
            if let Some(ty) = ty {
                note_option_record(ty, records);
            }
            if let Some(value) = value {
                collect_option_records_expr(value, records);
            }
        }
        Stmt::Expr(expr)
        | Stmt::Return {
            value: Some(expr), ..
        } => collect_option_records_expr(expr, records),
        Stmt::If {
            cond, then, els, ..
        } => {
            collect_option_records_expr(cond, records);
            collect_option_records_block(then, records);
            if let Some(els) = els {
                collect_option_records_stmt(els, records);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_option_records_expr(cond, records);
            collect_option_records_block(body, records);
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            collect_option_records_block(body, records)
        }
        Stmt::For { iter, body, .. } => {
            collect_option_records_expr(iter, records);
            collect_option_records_block(body, records);
        }
        Stmt::Guard { cond, els, .. } => {
            collect_option_records_expr(cond, records);
            collect_option_records_block(els, records);
        }
        _ => {}
    }
}

fn collect_option_records_expr(expr: &Expr, records: &mut Vec<String>) {
    match &expr.kind {
        E::Call { callee, args, .. } if matches!(&callee.kind, E::Ident(name) if name == "Some") => {
            if let Some(E::StructLit { name, .. }) = args.first().map(|arg| &arg.kind) {
                if !records.iter().any(|known| known == name) {
                    records.push(name.clone());
                }
            }
            for arg in args {
                collect_option_records_expr(arg, records);
            }
        }
        E::Call { callee, args, .. } => {
            collect_option_records_expr(callee, records);
            for arg in args {
                collect_option_records_expr(arg, records);
            }
        }
        E::Member { base, .. } => collect_option_records_expr(base, records),
        E::Unary { expr, .. } => collect_option_records_expr(expr, records),
        E::Binary { lhs, rhs, .. } => {
            collect_option_records_expr(lhs, records);
            collect_option_records_expr(rhs, records);
        }
        E::Match { scrutinee, arms } => {
            collect_option_records_expr(scrutinee, records);
            for arm in arms {
                collect_option_records_expr(&arm.body, records);
            }
        }
        E::Block(block) => collect_option_records_block(block, records),
        _ => {}
    }
}

fn scan_option_block(block: &Block, ints: &mut bool, bools: &mut bool) {
    for stmt in &block.stmts {
        scan_option_stmt(stmt, ints, bools);
    }
}

fn scan_option_stmt(stmt: &Stmt, ints: &mut bool, bools: &mut bool) {
    match stmt {
        Stmt::Let { ty, value, .. } => {
            scan_option_type(ty.as_ref(), ints, bools);
            if let Some(value) = value {
                scan_option_expr(value, ints, bools);
            }
        }
        Stmt::Guard { cond, els, .. } => {
            scan_option_expr(cond, ints, bools);
            scan_option_block(els, ints, bools);
        }
        Stmt::If {
            cond, then, els, ..
        } => {
            scan_option_expr(cond, ints, bools);
            scan_option_block(then, ints, bools);
            if let Some(els) = els {
                scan_option_stmt(els, ints, bools);
            }
        }
        Stmt::Expr(expr)
        | Stmt::Return {
            value: Some(expr), ..
        } => scan_option_expr(expr, ints, bools),
        Stmt::While { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::For { body, .. }
        | Stmt::BlockStmt(body)
        | Stmt::Defer { body, .. } => scan_option_block(body, ints, bools),
        _ => {}
    }
}

fn scan_option_expr(expr: &Expr, ints: &mut bool, bools: &mut bool) {
    match &expr.kind {
        E::Ident(name) if name == "None" => *ints = true,
        E::Call { callee, args, .. } if matches!(&callee.kind, E::Ident(name) if name == "Some") => {
            if args
                .first()
                .is_some_and(|arg| matches!(arg.kind, E::Literal(Literal::Bool(_))))
            {
                *bools = true;
            } else {
                *ints = true;
            }
            for arg in args {
                scan_option_expr(arg, ints, bools);
            }
        }
        E::Call { args, callee, .. } => {
            scan_option_expr(callee, ints, bools);
            for arg in args {
                scan_option_expr(arg, ints, bools);
            }
        }
        E::Match { scrutinee, arms } => {
            scan_option_expr(scrutinee, ints, bools);
            for arm in arms {
                scan_option_expr(&arm.body, ints, bools);
            }
        }
        _ => {}
    }
}

fn option_enum_name(ty: &Type) -> Option<String> {
    let inner = match ty {
        Type::Option(inner) => inner.as_ref(),
        Type::Named(name, _) => {
            let compact = name.replace(' ', "");
            if let Some(inner) = compact
                .strip_prefix("Option<")
                .and_then(|s| s.strip_suffix('>'))
            {
                return Some(option_enum_for_inner(inner));
            }
            return None;
        }
        _ => return None,
    };
    Some(match inner {
        Type::Bool => OPTION_BOOL.into(),
        Type::Int => OPTION_INT.into(),
        Type::Named(name, args) if args.is_empty() => format!("__AstraOption_{name}"),
        _ => OPTION_INT.into(),
    })
}

fn option_enum_for_inner(inner: &str) -> String {
    match inner {
        "bool" => OPTION_BOOL.into(),
        "int" | "i64" => OPTION_INT.into(),
        other => format!("__AstraOption_{other}"),
    }
}

fn rewrite_option_type(ty: &mut Type) {
    if let Some(name) = option_enum_name(ty) {
        *ty = Type::Named(name, vec![]);
    }
}

fn rewrite_option_block(
    block: &mut Block,
    env: &mut HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Check<()> {
    for stmt in &mut block.stmts {
        rewrite_option_stmt(stmt, env, returns)?;
    }
    if let Some(tail) = &mut block.tail {
        rewrite_option_expr(tail, env, returns)?;
    }
    Ok(())
}

fn rewrite_option_stmt(
    stmt: &mut Stmt,
    env: &mut HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Check<()> {
    match stmt {
        Stmt::Let {
            name, ty, value, ..
        } => {
            if let Some(value) = value {
                rewrite_option_expr(value, env, returns)?;
                if ty.is_none() {
                    if let Some(found) = option_expr_type(value, env, returns) {
                        *ty = Some(found);
                    }
                }
            }
            if let Some(ty) = ty {
                rewrite_option_type(ty);
                env.insert(name.clone(), ty.clone());
            }
        }
        Stmt::Guard {
            cond,
            let_pattern,
            els,
            ..
        } => {
            rewrite_option_expr(cond, env, returns)?;
            if let Some(pattern) = let_pattern {
                qualify_option_pattern(pattern, cond, env, returns);
            }
            rewrite_option_block(els, &mut env.clone(), returns)?;
        }
        Stmt::Expr(expr)
        | Stmt::Return {
            value: Some(expr), ..
        } => rewrite_option_expr(expr, env, returns)?,
        Stmt::If {
            cond,
            let_pattern,
            then,
            els,
            ..
        } => {
            rewrite_option_expr(cond, env, returns)?;
            if let Some(pattern) = let_pattern {
                qualify_option_pattern(pattern, cond, env, returns);
            }
            rewrite_option_block(then, &mut env.clone(), returns)?;
            if let Some(els) = els {
                rewrite_option_stmt(els, &mut env.clone(), returns)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            rewrite_option_expr(cond, env, returns)?;
            rewrite_option_block(body, &mut env.clone(), returns)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            rewrite_option_block(body, &mut env.clone(), returns)?;
        }
        Stmt::For { iter, body, .. } => {
            rewrite_option_expr(iter, env, returns)?;
            rewrite_option_block(body, &mut env.clone(), returns)?;
        }
        _ => {}
    }
    Ok(())
}

fn option_expr_type(
    expr: &Expr,
    env: &HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Option<Type> {
    match &expr.kind {
        E::Ident(name) if name == "None" => Some(Type::Named(OPTION_INT.into(), vec![])),
        E::Call { callee, args, .. } if matches!(&callee.kind, E::Path { segments } if segments.last().is_some_and(|s| s == "Some")) =>
        {
            if let E::Path { segments } = &callee.kind {
                if segments.len() == 2 && segments[0].starts_with("__AstraOption") {
                    return Some(Type::Named(segments[0].clone(), vec![]));
                }
            }
            let payload = args.first()?;
            if matches!(payload.kind, E::Literal(Literal::Bool(_))) {
                Some(Type::Named(OPTION_BOOL.into(), vec![]))
            } else if let E::StructLit { name, .. } = &payload.kind {
                Some(Type::Named(format!("__AstraOption_{name}"), vec![]))
            } else {
                Some(Type::Named(OPTION_INT.into(), vec![]))
            }
        }
        E::Call { callee, .. } => {
            let E::Ident(name) = &callee.kind else {
                return None;
            };
            returns.get(name).cloned()
        }
        E::Ident(name) => env.get(name).cloned(),
        E::Match { arms, .. } => arms
            .iter()
            .find_map(|arm| option_expr_type(&arm.body, env, returns)),
        E::Path { segments } if segments.len() == 2 && segments[0].starts_with("__AstraOption") => {
            Some(Type::Named(segments[0].clone(), vec![]))
        }
        _ => None,
    }
}

fn qualify_option_pattern(
    pattern: &mut Pattern,
    cond: &Expr,
    env: &HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) {
    let owner = option_expr_type(cond, env, returns)
        .and_then(|ty| option_owner(&ty))
        .unwrap_or_else(|| OPTION_INT.into());
    match pattern {
        Pattern::Ident(name) if name == "None" => {
            *pattern = Pattern::TupleStruct {
                name: format!("{owner}::None"),
                elems: vec![],
            };
        }
        Pattern::TupleStruct { name, .. } if name == "Some" || name == "None" => {
            *name = format!("{owner}::{name}");
        }
        _ => {}
    }
}

fn option_owner(ty: &Type) -> Option<String> {
    match ty {
        Type::Named(name, _) if name.starts_with("__AstraOption") => Some(name.clone()),
        _ => option_enum_name(ty),
    }
}

fn rewrite_option_expr(
    expr: &mut Expr,
    env: &HashMap<String, Type>,
    returns: &HashMap<String, Type>,
) -> Check<()> {
    match &mut expr.kind {
        E::Ident(name) if name == "None" => {
            expr.kind = E::Path {
                segments: vec![OPTION_INT.into(), "None".into()],
            };
        }
        E::Call { callee, args, .. } if matches!(&callee.kind, E::Ident(name) if name == "Some") => {
            for arg in args.iter_mut() {
                rewrite_option_expr(arg, env, returns)?;
            }
            let owner = if args
                .first()
                .is_some_and(|arg| matches!(arg.kind, E::Literal(Literal::Bool(_))))
            {
                OPTION_BOOL.to_string()
            } else if let Some(E::StructLit { name, .. }) = args.first().map(|arg| &arg.kind) {
                format!("__AstraOption_{name}")
            } else {
                OPTION_INT.to_string()
            };
            callee.kind = E::Path {
                segments: vec![owner, "Some".into()],
            };
        }
        E::Match { scrutinee, arms } => {
            rewrite_option_expr(scrutinee, env, returns)?;
            let owner = option_expr_type(scrutinee, env, returns).and_then(|ty| option_owner(&ty));
            for arm in arms {
                if let Some(owner) = &owner {
                    match &mut arm.pattern {
                        Pattern::Ident(name) if name == "None" => {
                            arm.pattern = Pattern::TupleStruct {
                                name: format!("{owner}::None"),
                                elems: vec![],
                            };
                        }
                        Pattern::TupleStruct { name, .. } if name == "Some" || name == "None" => {
                            *name = format!("{owner}::{name}");
                        }
                        _ => {}
                    }
                }
                rewrite_option_expr(&mut arm.body, env, returns)?;
            }
        }
        E::Call { callee, args, .. } => {
            rewrite_option_expr(callee, env, returns)?;
            for arg in args {
                rewrite_option_expr(arg, env, returns)?;
            }
        }
        E::Member { base, .. } => rewrite_option_expr(base, env, returns)?,
        E::Unary { expr, .. } => rewrite_option_expr(expr, env, returns)?,
        E::Binary { lhs, rhs, .. } => {
            rewrite_option_expr(lhs, env, returns)?;
            rewrite_option_expr(rhs, env, returns)?;
        }
        E::Block(block) => rewrite_option_block(block, &mut env.clone(), returns)?,
        _ => {}
    }
    let _ = returns;
    Ok(())
}

fn lower_defer_and_guard(
    program: &mut Program,
    guard_let: bool,
    owners: &mut HashMap<String, super::source_forms::Returned>,
) -> Check<()> {
    for item in &mut program.items {
        match item {
            Item::Function {
                name,
                body,
                return_type,
                ..
            } => {
                let mut lower = Lower {
                    scopes: Vec::new(),
                    loops: Vec::new(),
                    guard_let,
                    temps: 0,
                    returns: return_type.clone(),
                    owner: owners.remove(name.as_str()),
                };
                lower.block(body, false)?;
            }
            Item::Stmt(stmt) => {
                let mut block = Block {
                    stmts: vec![stmt.clone()],
                    tail: None,
                    span: stmt.span(),
                };
                let mut lower = Lower {
                    scopes: Vec::new(),
                    loops: Vec::new(),
                    guard_let,
                    temps: 0,
                    returns: None,
                    owner: None,
                };
                lower.block(&mut block, false)?;
                *stmt = if block.stmts.len() == 1 && block.tail.is_none() {
                    block.stmts.pop().unwrap()
                } else {
                    Stmt::BlockStmt(block)
                };
            }
            _ => {}
        }
    }
    Ok(())
}

struct Lower {
    scopes: Vec<Vec<Block>>,
    loops: Vec<usize>,
    guard_let: bool,
    temps: usize,
    returns: Option<Type>,
    /// The record this function writes back, read after the deferred blocks.
    owner: Option<super::source_forms::Returned>,
}

impl Lower {
    fn block(&mut self, block: &mut Block, loop_body: bool) -> Check<()> {
        self.scopes.push(Vec::new());
        if loop_body {
            self.loops.push(self.scopes.len() - 1);
        }
        let mut out = Vec::new();
        for stmt in std::mem::take(&mut block.stmts) {
            self.stmt(stmt, &mut out)?;
        }
        let defers = self.scope_defers();
        if !defers.is_empty() {
            if let Some(tail) = block.tail.take() {
                let at = tail.span;
                self.temps += 1;
                let saved = format!("__defer_tail_{}", self.temps);
                out.push(Stmt::Let {
                    name: saved.clone(),
                    mutable: false,
                    ty: None,
                    value: Some(*tail),
                    span: at,
                });
                out.extend(defers);
                block.tail = Some(Box::new(ident(&saved, at)));
            } else {
                out.extend(defers);
            }
        }
        self.scopes.pop();
        if loop_body {
            self.loops.pop();
        }
        block.stmts = out;
        Ok(())
    }

    fn stmt(&mut self, stmt: Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        match stmt {
            Stmt::Defer { body, span } => {
                if contains_exit(&body) {
                    return Err(error(
                        span,
                        "native defer cannot return, break, or continue",
                    ));
                }
                let mut body = body;
                self.block(&mut body, false)?;
                self.scopes.last_mut().expect("defer scope").push(body);
                Ok(())
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                span,
            } => {
                if !exits(&els) {
                    return Err(error(span, "guard else must return, break, or continue"));
                }
                let mut els = els;
                self.block(&mut els, false)?;
                if let Some(pattern) = let_pattern {
                    if !self.guard_let {
                        out.push(Stmt::Guard {
                            cond,
                            let_pattern: Some(pattern),
                            els,
                            span,
                        });
                        return Ok(());
                    }
                    return Err(error(
                        span,
                        "guard let needs a checked Option or enum scrutinee",
                    ));
                }
                out.push(Stmt::If {
                    cond: negate(cond),
                    let_pattern: None,
                    then: els,
                    els: None,
                    span,
                });
                Ok(())
            }
            Stmt::Return { mut value, span } => {
                let cleanup = self.unwind(0);
                // The returned value is computed before the deferred blocks run.
                let simple = value.as_ref().is_none_or(|v| {
                    matches!(
                        v.kind,
                        E::Literal(Literal::Int(_) | Literal::Bool(_) | Literal::Float(_))
                    )
                });
                let unit = matches!(self.returns, Some(Type::Unit));
                if let (Some(owner), Some(returned)) = (&self.owner, &mut value) {
                    if !cleanup.is_empty() {
                        match (&owner.result, &mut returned.kind) {
                            (None, E::Ident(name)) if *name == owner.owner => {}
                            (Some(ty), E::StructLit { fields, .. })
                                if fields.first().is_some_and(|(n, _)| n == "result") =>
                            {
                                self.temps += 1;
                                let saved = format!("__defer_return_{}", self.temps);
                                let first =
                                    std::mem::replace(&mut fields[0].1, ident(&saved, span));
                                out.push(Stmt::Let {
                                    name: saved,
                                    mutable: false,
                                    ty: Some(ty.clone()).filter(|t| !matches!(t, Type::Unknown)),
                                    value: Some(first),
                                    span,
                                });
                            }
                            _ => return Err(error(span, "unsupported return beside defer")),
                        }
                    }
                } else if !cleanup.is_empty() && !simple && !unit {
                    self.temps += 1;
                    let saved = format!("__defer_return_{}", self.temps);
                    out.push(Stmt::Let {
                        name: saved.clone(),
                        mutable: false,
                        ty: self.returns.clone().filter(|t| !matches!(t, Type::Unknown)),
                        value: value.take(),
                        span,
                    });
                    value = Some(ident(&saved, span));
                }
                out.extend(cleanup);
                out.push(Stmt::Return { value, span });
                Ok(())
            }
            Stmt::Break { span } | Stmt::Continue { span } => {
                let mark = *self
                    .loops
                    .last()
                    .ok_or_else(|| error(span, "break/continue outside a loop"))?;
                out.extend(self.unwind(mark));
                out.push(if matches!(stmt, Stmt::Break { .. }) {
                    Stmt::Break { span }
                } else {
                    Stmt::Continue { span }
                });
                Ok(())
            }
            Stmt::If {
                cond,
                let_pattern,
                mut then,
                els,
                span,
            } => {
                self.block(&mut then, false)?;
                let els = if let Some(els) = els {
                    let mut els = *els;
                    self.stmt_owned(&mut els)?;
                    Some(Box::new(els))
                } else {
                    None
                };
                out.push(Stmt::If {
                    cond,
                    let_pattern,
                    then,
                    els,
                    span,
                });
                Ok(())
            }
            Stmt::While {
                cond,
                let_pattern,
                mut body,
                span,
            } => {
                self.block(&mut body, true)?;
                out.push(Stmt::While {
                    cond,
                    let_pattern,
                    body,
                    span,
                });
                Ok(())
            }
            Stmt::Loop { mut body, span } => {
                self.block(&mut body, true)?;
                out.push(Stmt::Loop { body, span });
                Ok(())
            }
            Stmt::For {
                pattern,
                iter,
                mut body,
                span,
            } => {
                self.block(&mut body, true)?;
                out.push(Stmt::For {
                    pattern,
                    iter,
                    body,
                    span,
                });
                Ok(())
            }
            Stmt::BlockStmt(mut body) => {
                self.block(&mut body, false)?;
                out.push(Stmt::BlockStmt(body));
                Ok(())
            }
            other => {
                out.push(other);
                Ok(())
            }
        }
    }

    fn stmt_owned(&mut self, stmt: &mut Stmt) -> Check<()> {
        let mut out = Vec::new();
        self.stmt(stmt.clone(), &mut out)?;
        *stmt = if out.len() == 1 {
            out.pop().unwrap()
        } else {
            Stmt::BlockStmt(Block {
                stmts: out,
                tail: None,
                span: stmt.span(),
            })
        };
        Ok(())
    }

    fn scope_defers(&self) -> Vec<Stmt> {
        self.scopes
            .last()
            .into_iter()
            .flatten()
            .rev()
            .cloned()
            .map(Stmt::BlockStmt)
            .collect()
    }

    fn unwind(&self, mark: usize) -> Vec<Stmt> {
        self.scopes[mark..]
            .iter()
            .rev()
            .flat_map(|scope| scope.iter().rev().cloned())
            .map(Stmt::BlockStmt)
            .collect()
    }
}

fn contains_exit(block: &Block) -> bool {
    block.stmts.iter().any(|stmt| match stmt {
        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => true,
        Stmt::If { then, els, .. } => {
            contains_exit(then)
                || els.as_deref().is_some_and(|stmt| {
                    matches!(
                        stmt,
                        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. }
                    ) || matches!(stmt, Stmt::BlockStmt(body) if contains_exit(body))
                })
        }
        Stmt::BlockStmt(body)
        | Stmt::While { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::For { body, .. }
        | Stmt::Defer { body, .. }
        | Stmt::Guard { els: body, .. } => contains_exit(body),
        _ => false,
    })
}

fn exits(block: &Block) -> bool {
    if let Some(last) = block.stmts.last() {
        return stmt_exits(last);
    }
    false
}

fn stmt_exits(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => true,
        Stmt::BlockStmt(body) => exits(body),
        Stmt::If {
            then,
            els: Some(els),
            ..
        } => exits(then) && stmt_exits(els),
        _ => false,
    }
}

fn negate(cond: Expr) -> Expr {
    let span = cond.span;
    Expr::new(
        E::Unary {
            op: UnOp::Not,
            expr: Box::new(cond),
        },
        span,
    )
}

/// What a broken contract divides by zero: every backend stops there, and the native one tells it
/// from the program's own arithmetic by this number.
pub(crate) const BROKEN_CONTRACT: i64 = 0x4d49_4b41_434f_4e54;

fn trap_unless(cond: Expr, at: Span) -> Stmt {
    Stmt::If {
        cond: negate(cond),
        let_pattern: None,
        then: Block {
            stmts: vec![Stmt::Expr(Expr::new(
                E::Binary {
                    op: BinOp::Div,
                    lhs: Box::new(Expr::new(E::Literal(Literal::Int(BROKEN_CONTRACT)), at)),
                    rhs: Box::new(Expr::new(E::Literal(Literal::Int(0)), at)),
                },
                at,
            ))],
            tail: None,
            span: at,
        },
        els: None,
        span: at,
    }
}

fn fresh(next: &mut usize, prefix: &str) -> String {
    *next += 1;
    format!("__{prefix}_{next}")
}

fn ident(name: &str, span: Span) -> Expr {
    Expr::new(E::Ident(name.into()), span)
}

fn member(owner: &str, field: &str, span: Span) -> Expr {
    Expr::new(
        E::Member {
            base: Box::new(ident(owner, span)),
            field: field.into(),
            optional: false,
        },
        span,
    )
}
