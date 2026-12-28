//! Lower source forms that the scalar native checker does not execute directly.
//!
//! Classes, methods, tuples, scalar `match`, `if let`, vector `for`, simple
//! `map`/`filter` closures, optional chaining, `auto` parameters, and
//! `&`/`&mut` record parameters become ordinary functions, records, and
//! statements. The later checker still rejects anything it cannot verify.

use super::{error, Check};
use mikasa_syntax::{
    ast::Span,
    expr::{AssignOp, BinOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, Type, UnOp},
    program::{ClassMember, Field, Item, Param, Program},
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

static OPTION_PAYLOAD: AtomicUsize = AtomicUsize::new(0);

fn option_payload_name() -> String {
    format!(
        "__opt_payload_{}",
        OPTION_PAYLOAD.fetch_add(1, Ordering::Relaxed)
    )
}

pub(super) fn lower(program: &mut Program) -> Check<HashSet<String>> {
    // Record actual mutating methods before rewriting their signatures.
    // An ordinary method returning a new record is not a writeback.
    let mut writebacks = HashSet::new();
    for item in &program.items {
        match item {
            Item::Class { name, members, .. } => {
                for member in members {
                    if let ClassMember::Method {
                        name: method,
                        params,
                        body,
                        ..
                    } = member
                    {
                        if method_needs_writeback(params, body) {
                            writebacks.insert(format!("{name}_{method}"));
                        }
                    }
                }
            }
            Item::Impl {
                target,
                items,
                trait_name: None,
                ..
            } => {
                for method in items {
                    if let Item::Function {
                        name, params, body, ..
                    } = method
                    {
                        if params.iter().any(|param| param.name == "self")
                            && method_needs_writeback(params, body)
                        {
                            writebacks.insert(format!("{target}_{name}"));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    wrap_top_level(program);
    lower_classes(program)?;
    lower_impls(program)?;
    infer_auto_params(program)?;
    let mut tuples = TupleTable::default();
    collect_tuples(program, &mut tuples);
    if !tuples.defs.is_empty() {
        rewrite_tuples(program, &tuples)?;
        for def in tuples.defs.values() {
            program.items.insert(
                0,
                Item::Struct {
                    name: def.name.clone(),
                    generics: None,
                    fields: def.fields.clone(),
                    span: Span::default(),
                },
            );
        }
    }
    lower_option_sugar(program)?;
    lower_closures(program)?;
    lower_control_forms(program)?;
    Ok(writebacks)
}

fn wrap_top_level(program: &mut Program) {
    let has_main = program
        .items
        .iter()
        .any(|item| matches!(item, Item::Function { name, .. } if name == "main"));
    if has_main {
        return;
    }
    let mut stmts = Vec::new();
    program.items.retain(|item| {
        if let Item::Stmt(stmt) = item {
            stmts.push(stmt.clone());
            false
        } else {
            true
        }
    });
    if stmts.is_empty() {
        return;
    }
    let span = stmts[0].span();
    program.items.push(Item::Function {
        name: "main".into(),
        params: vec![],
        return_type: None,
        is_unsafe: false,
        body: Block {
            stmts,
            tail: None,
            span,
        },
        span,
    });
}

fn lower_classes(program: &mut Program) -> Check<()> {
    let mut generated = Vec::new();
    let mut methods = MethodTable::default();
    for item in &program.items {
        let Item::Class {
            name,
            members,
            span,
        } = item
        else {
            continue;
        };
        let mut fields = Vec::new();
        for member in members {
            match member {
                ClassMember::Field(field) => fields.push(field.clone()),
                ClassMember::Constructor { params, body, span } => {
                    methods.insert(name, "new", true, false);
                    generated.push(constructor_fn(name, &fields, params, body, *span));
                }
                ClassMember::Method {
                    name: method,
                    params,
                    return_type,
                    body,
                    span,
                } => {
                    let takes_self =
                        params.iter().any(|param| param.name == "self") || body_uses_self(body);
                    let mut_self = takes_self && body_assigns_self(body);
                    methods.insert(
                        name,
                        method,
                        false,
                        mut_self || takes_self && method_mutates(params),
                    );
                    generated.push(method_fn(
                        name,
                        method,
                        params,
                        return_type.clone(),
                        body,
                        *span,
                        takes_self,
                    ));
                }
            }
        }
        generated.push(Item::Struct {
            name: name.clone(),
            generics: None,
            fields,
            span: *span,
        });
    }
    if generated.is_empty() {
        return Ok(());
    }
    program
        .items
        .retain(|item| !matches!(item, Item::Class { .. }));
    program.items.extend(generated);
    rewrite_method_calls(program, &methods)?;
    Ok(())
}

fn method_mutates(params: &[Param]) -> bool {
    params.iter().any(|param| {
        param.name == "self"
            && param
                .ty
                .as_ref()
                .is_some_and(|ty| matches!(ty, Type::Named(name, _) if name.contains("mut")))
    })
}

fn body_uses_self(block: &Block) -> bool {
    block.stmts.iter().any(stmt_uses_self)
        || block.tail.as_ref().is_some_and(|expr| expr_uses_self(expr))
}

fn stmt_uses_self(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => expr_uses_self(value),
        Stmt::If {
            cond, then, els, ..
        } => {
            expr_uses_self(cond)
                || body_uses_self(then)
                || els.as_deref().is_some_and(stmt_uses_self)
        }
        Stmt::IncDec { target, .. } => expr_uses_self(target),
        Stmt::Yield { value, .. } => value.as_ref().is_some_and(expr_uses_self),
        Stmt::While { cond, body, .. } => expr_uses_self(cond) || body_uses_self(body),
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            body_uses_self(body)
        }
        Stmt::For { iter, body, .. } => expr_uses_self(iter) || body_uses_self(body),
        Stmt::Guard { cond, els, .. } => expr_uses_self(cond) || body_uses_self(els),
        _ => false,
    }
}

fn expr_uses_self(expr: &Expr) -> bool {
    match &expr.kind {
        E::Ident(name) if name == "self" => true,
        E::Member { base, .. } => expr_uses_self(base) || member_root_is_self(expr),
        E::Call { callee, args, .. } => expr_uses_self(callee) || args.iter().any(expr_uses_self),
        E::Unary { expr, .. } | E::Cast { expr, .. } | E::Try { expr } => expr_uses_self(expr),
        E::Binary { lhs, rhs, .. } | E::Range {start:lhs,end:rhs,..} | E::NullCoalesce {lhs,rhs} => expr_uses_self(lhs) || expr_uses_self(rhs),
        E::Assign { target, value, .. } => expr_uses_self(target) || expr_uses_self(value),
        E::Index {base,index} => expr_uses_self(base) || expr_uses_self(index),
        E::Array(items) | E::Tuple(items) => items.iter().any(expr_uses_self),
        E::StructLit {fields,spread,..} => fields.iter().any(|(_,value)|expr_uses_self(value)) || spread.as_ref().is_some_and(|value|expr_uses_self(value)),
        E::Ternary {cond,then,els} => expr_uses_self(cond) || expr_uses_self(then) || expr_uses_self(els),
        E::If {cond,then,els} => expr_uses_self(cond) || expr_uses_self(then) || els.as_ref().is_some_and(|value|expr_uses_self(value)),
        E::Match {scrutinee,arms} => expr_uses_self(scrutinee) || arms.iter().any(|arm|expr_uses_self(&arm.body)),
        E::Closure {body,..} => expr_uses_self(body),
        E::Literal(Literal::Str(text)) => text.parts.iter().any(|part|matches!(part, mikasa_syntax::expr::StrPart::Expr(inner) if expr_uses_self(inner))),
        E::Block(block) => body_uses_self(block),
        _ => false,
    }
}

fn body_assigns_self(block: &Block) -> bool {
    block.stmts.iter().any(stmt_assigns_self)
        || block
            .tail
            .as_ref()
            .is_some_and(|expr| expr_assigns_self(expr))
}

fn stmt_assigns_self(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Expr(expr) => expr_assigns_self(expr),
        Stmt::If { then, els, .. } => {
            body_assigns_self(then) || els.as_deref().is_some_and(stmt_assigns_self)
        }
        Stmt::While { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::For { body, .. }
        | Stmt::BlockStmt(body)
        | Stmt::Defer { body, .. }
        | Stmt::Guard { els: body, .. } => body_assigns_self(body),
        _ => false,
    }
}

fn expr_assigns_self(expr: &Expr) -> bool {
    match &expr.kind {
        E::Assign { target, .. } => member_root_is_self(target),
        E::Binary { lhs, rhs, .. } => expr_assigns_self(lhs) || expr_assigns_self(rhs),
        E::Call { args, .. } => args.iter().any(expr_assigns_self),
        E::Block(block) => body_assigns_self(block),
        _ => false,
    }
}

fn member_root_is_self(expr: &Expr) -> bool {
    match &expr.kind {
        E::Ident(name) => name == "self",
        E::Member { base, .. } => member_root_is_self(base),
        _ => false,
    }
}

fn constructor_fn(
    class: &str,
    fields: &[Field],
    params: &[Param],
    body: &Block,
    span: Span,
) -> Item {
    let mut stmts = vec![Stmt::Let {
        name: "self".into(),
        mutable: true,
        ty: Some(Type::Named(class.into(), vec![])),
        value: Some(default_record(class, fields, span)),
        span,
    }];
    stmts.extend(body.stmts.clone());
    if let Some(tail) = &body.tail {
        stmts.push(Stmt::Expr((**tail).clone()));
    }
    stmts.push(Stmt::Return {
        value: Some(ident("self", span)),
        span,
    });
    Item::Function {
        name: format!("{class}_new"),
        params: params.to_vec(),
        return_type: Some(Type::Named(class.into(), vec![])),
        is_unsafe: false,
        body: Block {
            stmts,
            tail: None,
            span,
        },
        span,
    }
}

fn method_fn(
    class: &str,
    method: &str,
    params: &[Param],
    return_type: Option<Type>,
    body: &Block,
    span: Span,
    takes_self: bool,
) -> Item {
    let mut params = params.to_vec();
    if takes_self && !params.iter().any(|param| param.name == "self") {
        params.insert(
            0,
            Param {
                name: "self".into(),
                ty: Some(Type::Named(class.into(), vec![])),
                span,
            },
        );
    }
    for param in &mut params {
        if param.name == "self" {
            param.ty = Some(Type::Named(class.into(), vec![]));
        }
    }
    let mut body = body.clone();
    let returns_self = takes_self && method_needs_writeback(&params, &body);
    if returns_self {
        rewrite_returns_with_self(&mut body, class, return_type.as_ref(), span);
        if return_type.as_ref().is_none_or(is_unit) {
            if let Some(tail) = body.tail.take() {
                body.stmts.push(Stmt::Expr(*tail));
            }
        }
        body.stmts.push(Stmt::Return {
            value: Some(if return_type.as_ref().is_none_or(is_unit) {
                ident("self", span)
            } else {
                pair_value(class, return_type.as_ref(), body.tail.clone(), span)
            }),
            span,
        });
        body.tail = None;
    }
    Item::Function {
        name: format!("{class}_{method}"),
        params,
        return_type: if returns_self {
            Some(writeback_type(class, return_type.as_ref()))
        } else {
            return_type
        },
        is_unsafe: false,
        body,
        span,
    }
}

fn method_needs_writeback(params: &[Param], body: &Block) -> bool {
    method_mutates(params) || body_assigns_self(body)
}

fn writeback_type(class: &str, return_type: Option<&Type>) -> Type {
    if return_type.is_none_or(is_unit) {
        Type::Named(class.into(), vec![])
    } else {
        Type::Named(pair_name(class, return_type.unwrap()), vec![])
    }
}

fn is_unit(ty: &Type) -> bool {
    matches!(ty, Type::Unit)
}

fn pair_name(class: &str, result: &Type) -> String {
    format!("__Writeback_{class}_{}", type_key(result))
}

fn type_key(ty: &Type) -> String {
    match ty {
        Type::Int => "int".into(),
        Type::Bool => "bool".into(),
        Type::Str => "str".into(),
        Type::Float => "float".into(),
        Type::Float32 => "f32".into(),
        Type::Named(name, _) => name.replace(['<', '>', ',', ' '], "_"),
        other => format!("{other:?}"),
    }
}

fn pair_value(
    class: &str,
    return_type: Option<&Type>,
    tail: Option<Box<Expr>>,
    span: Span,
) -> Expr {
    let result = tail
        .map(|expr| *expr)
        .unwrap_or_else(|| ident("__method_result", span));
    let result_ty = return_type.cloned().unwrap_or(Type::Int);
    Expr::new(
        E::StructLit {
            name: pair_name(class, &result_ty),
            fields: vec![
                ("result".into(), result),
                ("owner".into(), ident("self", span)),
            ],
            spread: None,
        },
        span,
    )
}

fn rewrite_returns_with_self(
    block: &mut Block,
    class: &str,
    return_type: Option<&Type>,
    span: Span,
) {
    for stmt in &mut block.stmts {
        rewrite_return_stmt(stmt, class, return_type, span);
    }
}

fn rewrite_return_stmt(stmt: &mut Stmt, class: &str, return_type: Option<&Type>, span: Span) {
    match stmt {
        Stmt::Return { value, .. } => {
            let result = value.take();
            *value = Some(if return_type.is_none_or(is_unit) {
                ident("self", span)
            } else {
                Expr::new(
                    E::StructLit {
                        name: pair_name(class, return_type.unwrap()),
                        fields: vec![
                            (
                                "result".into(),
                                result.unwrap_or_else(|| ident("__method_result", span)),
                            ),
                            ("owner".into(), ident("self", span)),
                        ],
                        spread: None,
                    },
                    span,
                )
            });
        }
        Stmt::If { then, els, .. } => {
            rewrite_returns_with_self(then, class, return_type, span);
            if let Some(els) = els {
                rewrite_return_stmt(els, class, return_type, span);
            }
        }
        Stmt::While { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::For { body, .. }
        | Stmt::BlockStmt(body)
        | Stmt::Defer { body, .. }
        | Stmt::Guard { els: body, .. } => {
            rewrite_returns_with_self(body, class, return_type, span)
        }
        _ => {}
    }
}

fn default_record(class: &str, fields: &[Field], span: Span) -> Expr {
    Expr::new(
        E::StructLit {
            name: class.into(),
            fields: fields
                .iter()
                .map(|field| (field.name.clone(), default_value(field.ty.as_ref(), span)))
                .collect(),
            spread: None,
        },
        span,
    )
}

fn default_value(ty: Option<&Type>, span: Span) -> Expr {
    match ty {
        Some(Type::Bool) => Expr::new(E::Literal(Literal::Bool(false)), span),
        Some(Type::Str) => Expr::new(
            E::Literal(Literal::Str(mikasa_syntax::expr::StrTemplate {
                parts: vec![mikasa_syntax::expr::StrPart::Lit(String::new())],
            })),
            span,
        ),
        Some(Type::Float) => Expr::new(E::Literal(Literal::Float(0.0)), span),
        _ => Expr::new(E::Literal(Literal::Int(0)), span),
    }
}

#[derive(Default)]
struct MethodTable {
    methods: HashMap<(String, String), MethodInfo>,
}

#[derive(Clone, Copy)]
struct MethodInfo {
    constructor: bool,
}

impl MethodTable {
    fn insert(&mut self, owner: &str, method: &str, constructor: bool, _writeback: bool) {
        self.methods
            .insert((owner.into(), method.into()), MethodInfo { constructor });
    }
}

fn lower_impls(program: &mut Program) -> Check<()> {
    let mut generated = Vec::new();
    let mut methods = MethodTable::default();
    let structs = struct_names(program);
    for item in &program.items {
        let Item::Impl {
            trait_name,
            target,
            items,
            span,
        } = item
        else {
            continue;
        };
        if trait_name.as_deref() == Some("Drop") {
            continue;
        }
        if trait_name.is_some() {
            return Err(error(
                *span,
                "trait implementations need the Rust backend or the ordinary VM",
            ));
        }
        if !structs.contains(target) && !program.items.iter().any(|item| {
            matches!(item, Item::Struct { name, .. } | Item::Class { name, .. } if name == target)
        }) {
            // The class pass may already have turned the class into a struct.
        }
        for item in items {
            let Item::Function {
                name,
                params,
                return_type,
                body,
                span,
                is_unsafe,
            } = item
            else {
                continue;
            };
            if *is_unsafe {
                return Err(error(
                    *span,
                    "unsafe functions are forbidden in native mode",
                ));
            }
            let takes_self = params.iter().any(|param| param.name == "self");
            let writeback = takes_self && (method_mutates(params) || body_assigns_self(body));
            methods.insert(target, name, name == "new", writeback);
            generated.push(method_fn(
                target,
                name,
                params,
                return_type.clone(),
                body,
                *span,
                takes_self,
            ));
        }
    }
    if generated.is_empty() {
        program.items.retain(keep_checked_impl);
        return Ok(());
    }
    program.items.retain(keep_checked_impl);
    program.items.extend(generated);
    rewrite_method_calls(program, &methods)
}

fn keep_checked_impl(item: &Item) -> bool {
    !matches!(item, Item::Trait { .. })
        && !matches!(
            item,
            Item::Impl {
                trait_name,
                ..
            } if trait_name.as_deref() != Some("Drop")
        )
}

fn struct_names(program: &Program) -> HashSet<String> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Struct { name, .. } | Item::Class { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

#[derive(Clone)]
struct MethodContext<'a> {
    returns: &'a HashMap<String, Type>,
    fields: &'a HashMap<(String, String), Type>,
    locals: HashMap<String, Type>,
}

fn nominal_name(ty: &Type) -> Option<String> {
    let Type::Named(name, args) = ty else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let n = name.strip_prefix('&').unwrap_or(name).trim_start();
    Some(n.strip_prefix("mut ").unwrap_or(n).trim().to_owned())
}
impl MethodContext<'_> {
    // Pattern/closure locals must not inherit an outer nominal receiver type.
    // Until payload typing is concrete, leave the method for the later checker.
    fn shadow_pattern(&mut self, pattern: &Pattern) {
        match pattern {
            Pattern::Ident(n) => {
                self.locals.remove(n);
            }
            Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
                for p in elems {
                    self.shadow_pattern(p);
                }
            }
            Pattern::Bind(n, p) => {
                self.locals.remove(n);
                self.shadow_pattern(p);
            }
            Pattern::Fields { fields, .. } => {
                for (_, p) in fields {
                    self.shadow_pattern(p);
                }
            }
            Pattern::Wildcard | Pattern::Literal(_) | Pattern::Range { .. } => {}
        }
    }
    fn owner(&self, e: &Expr) -> Option<String> {
        nominal_name(&self.ty(e)?)
    }
    fn binding(&mut self, name: &str, declared: Option<&Type>, value: Option<&Expr>) {
        if let Some(t) = declared
            .filter(|t| **t != Type::Unknown)
            .cloned()
            .or_else(|| value.and_then(|v| self.ty(v)))
        {
            self.locals.insert(name.to_owned(), t);
        } else {
            self.locals.remove(name);
        }
    }
    fn ty(&self, e: &Expr) -> Option<Type> {
        match &e.kind {
            E::Ident(n) => self.locals.get(n).cloned(),
            E::StructLit { name, .. } => Some(Type::Named(name.clone(), vec![])),
            E::Member {
                base,
                field,
                optional: false,
            } => self
                .fields
                .get(&(self.owner(base)?, field.clone()))
                .cloned(),
            E::Literal(Literal::Int(_)) => Some(Type::Int),
            E::Literal(Literal::Bool(_)) => Some(Type::Bool),
            E::Literal(Literal::Str(_)) => Some(Type::Str),
            E::Literal(Literal::Float(_)) => Some(Type::Float),
            E::Cast { ty, .. } => Some(ty.clone()),
            E::Unary { expr, .. } => self.ty(expr),
            E::Array(items) => Some(Type::Vec(Box::new(
                items
                    .first()
                    .and_then(|item| self.ty(item))
                    .unwrap_or(Type::Unknown),
            ))),
            E::Index { base, .. } => match self.ty(base)? {
                Type::Vec(item) => Some(*item),
                _ => None,
            },
            E::Call { callee, .. } => match &callee.kind {
                E::Ident(n) => self.returns.get(n).cloned(),
                E::Path { segments } if segments.as_slice() == ["Vec", "new"] => {
                    Some(Type::Vec(Box::new(Type::Unknown)))
                }
                E::Path { segments } if segments.len() == 2 => self
                    .returns
                    .get(&format!("{}_{}", segments[0], segments[1]))
                    .cloned(),
                E::Member {
                    base,
                    field,
                    optional: false,
                } => {
                    if let Some(owner) = self.owner(base) {
                        self.returns.get(&format!("{owner}_{field}")).cloned()
                    } else if matches!(field.as_str(), "len" | "byte_len" | "length") {
                        Some(Type::Int)
                    } else {
                        None
                    }
                }
                _ => None,
            },
            E::Ternary { then, els, .. } => {
                self.ty(then).filter(|t| self.ty(els).as_ref() == Some(t))
            }
            E::If {
                then,
                els: Some(els),
                ..
            } => self.ty(then).filter(|t| self.ty(els).as_ref() == Some(t)),
            E::Block(block) => {
                let mut inner = self.clone();
                for s in &block.stmts {
                    if let Stmt::Let {
                        name, ty, value, ..
                    } = s
                    {
                        inner.binding(name, ty.as_ref(), value.as_ref());
                    }
                }
                block.tail.as_ref().and_then(|e| inner.ty(e))
            }
            _ => None,
        }
    }
}

fn rewrite_method_calls(program: &mut Program, methods: &MethodTable) -> Check<()> {
    let mut returns = HashMap::new();
    let mut fields = HashMap::new();
    for item in &program.items {
        match item {
            Item::Function {
                name,
                return_type: Some(ty),
                ..
            } => {
                returns.insert(name.clone(), ty.clone());
            }
            Item::Struct {
                name, fields: fs, ..
            } => {
                for f in fs {
                    if let Some(ty) = &f.ty {
                        fields.insert((name.clone(), f.name.clone()), ty.clone());
                    }
                }
            }
            _ => {}
        }
    }
    for item in &mut program.items {
        let mut ctx = MethodContext {
            returns: &returns,
            fields: &fields,
            locals: HashMap::new(),
        };
        match item {
            Item::Function { params, body, .. } => {
                for p in params {
                    ctx.binding(&p.name, p.ty.as_ref(), None);
                }
                rewrite_method_block(body, methods, &mut ctx)?;
            }
            Item::Stmt(stmt) => rewrite_method_stmt(stmt, methods, &mut ctx)?,
            _ => {}
        }
    }
    Ok(())
}

fn rewrite_method_block(
    block: &mut Block,
    methods: &MethodTable,
    ctx: &mut MethodContext<'_>,
) -> Check<()> {
    let saved = ctx.locals.clone();
    let mut stmts = Vec::new();
    for mut stmt in std::mem::take(&mut block.stmts) {
        rewrite_method_stmt(&mut stmt, methods, ctx)?;
        if let Stmt::Let {
            name, ty, value, ..
        } = &stmt
        {
            ctx.binding(name, ty.as_ref(), value.as_ref());
        }
        // Writeback lowering later resolves actual generated functions. Never
        // synthesize an assignment from a coincidentally named foreign method.
        stmts.push(stmt);
    }
    block.stmts = stmts;
    if let Some(tail) = &mut block.tail {
        rewrite_method_expr(tail, methods, ctx)?;
    }
    ctx.locals = saved;
    Ok(())
}

fn rewrite_method_stmt(
    stmt: &mut Stmt,
    methods: &MethodTable,
    ctx: &mut MethodContext<'_>,
) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => rewrite_method_expr(value, methods, ctx)?,
        Stmt::If {
            cond,
            then,
            els,
            let_pattern,
            ..
        } => {
            rewrite_method_expr(cond, methods, ctx)?;
            let saved = ctx.locals.clone();
            if let Some(pattern) = let_pattern {
                ctx.shadow_pattern(pattern);
            }
            rewrite_method_block(then, methods, ctx)?;
            ctx.locals = saved;
            if let Some(els) = els {
                rewrite_method_stmt(els, methods, ctx)?;
            }
        }
        Stmt::While {
            cond,
            body,
            let_pattern,
            ..
        } => {
            rewrite_method_expr(cond, methods, ctx)?;
            let saved = ctx.locals.clone();
            if let Some(pattern) = let_pattern {
                ctx.shadow_pattern(pattern);
            }
            rewrite_method_block(body, methods, ctx)?;
            ctx.locals = saved;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            rewrite_method_block(body, methods, ctx)?;
        }
        Stmt::For {
            pattern,
            iter,
            body,
            ..
        } => {
            rewrite_method_expr(iter, methods, ctx)?;
            let old = ctx.locals.clone();
            let iter_type = ctx.ty(iter);
            ctx.shadow_pattern(pattern);
            if let Pattern::Ident(name) = pattern {
                let ty = match iter_type {
                    Some(Type::Vec(item)) => Some(*item),
                    _ => Some(Type::Int),
                };
                ctx.binding(name, ty.as_ref(), None);
            }
            rewrite_method_block(body, methods, ctx)?;
            ctx.locals = old;
        }
        Stmt::Guard {
            cond,
            els,
            let_pattern,
            ..
        } => {
            rewrite_method_expr(cond, methods, ctx)?;
            rewrite_method_block(els, methods, ctx)?;
            if let Some(pattern) = let_pattern {
                ctx.shadow_pattern(pattern);
            }
        }
        _ => {}
    }
    Ok(())
}

fn rewrite_method_expr(
    expr: &mut Expr,
    methods: &MethodTable,
    ctx: &mut MethodContext<'_>,
) -> Check<()> {
    match &mut expr.kind {
        E::Call { callee, args, .. } => {
            rewrite_method_expr(callee, methods, ctx)?;
            for arg in args.iter_mut() {
                rewrite_method_expr(arg, methods, ctx)?;
            }
            if let E::Path { segments } = &callee.kind {
                if segments.len() == 2 {
                    let key = (segments[0].clone(), segments[1].clone());
                    if let Some(info) = methods.methods.get(&key) {
                        let _ = info.constructor;
                        callee.kind = E::Ident(format!("{}_{}", segments[0], segments[1]));
                    }
                }
            } else if let E::Member {
                base,
                field,
                optional: false,
            } = &callee.kind
            {
                if let Some(owner) = ctx.owner(base) {
                    if methods
                        .methods
                        .contains_key(&(owner.clone(), field.clone()))
                    {
                        let receiver = (**base).clone();
                        let mut next_args = std::mem::take(args);
                        next_args.insert(0, receiver);
                        expr.kind = E::Call {
                            callee: Box::new(ident(&format!("{owner}_{field}"), expr.span)),
                            args: next_args,
                            turbofish: None,
                        };
                    }
                }
            }
        }
        E::Member { base, .. } => rewrite_method_expr(base, methods, ctx)?,
        E::Unary { expr, .. } | E::Cast { expr, .. } | E::Try { expr } => {
            rewrite_method_expr(expr, methods, ctx)?;
        }
        E::Binary { lhs, rhs, .. }
        | E::Range {
            start: lhs,
            end: rhs,
            ..
        } => {
            rewrite_method_expr(lhs, methods, ctx)?;
            rewrite_method_expr(rhs, methods, ctx)?;
        }
        E::Assign { target, value, .. } => {
            rewrite_method_expr(target, methods, ctx)?;
            rewrite_method_expr(value, methods, ctx)?;
        }
        E::Ternary { cond, then, els } => {
            rewrite_method_expr(cond, methods, ctx)?;
            rewrite_method_expr(then, methods, ctx)?;
            rewrite_method_expr(els, methods, ctx)?;
        }
        E::If { cond, then, els } => {
            rewrite_method_expr(cond, methods, ctx)?;
            rewrite_method_expr(then, methods, ctx)?;
            if let Some(els) = els {
                rewrite_method_expr(els, methods, ctx)?;
            }
        }
        E::NullCoalesce { lhs, rhs } => {
            rewrite_method_expr(lhs, methods, ctx)?;
            rewrite_method_expr(rhs, methods, ctx)?;
        }
        E::Array(items) | E::Tuple(items) => {
            for item in items {
                rewrite_method_expr(item, methods, ctx)?;
            }
        }
        E::StructLit { fields, spread, .. } => {
            for (_, value) in fields {
                rewrite_method_expr(value, methods, ctx)?;
            }
            if let Some(spread) = spread {
                rewrite_method_expr(spread, methods, ctx)?;
            }
        }
        E::Block(block) => rewrite_method_block(block, methods, ctx)?,
        E::Match { scrutinee, arms } => {
            rewrite_method_expr(scrutinee, methods, ctx)?;
            for arm in arms {
                let saved = ctx.locals.clone();
                ctx.shadow_pattern(&arm.pattern);
                if let Some(guard) = &mut arm.guard {
                    rewrite_method_expr(guard, methods, ctx)?;
                }
                rewrite_method_expr(&mut arm.body, methods, ctx)?;
                ctx.locals = saved;
            }
        }
        E::Index { base, index } => {
            rewrite_method_expr(base, methods, ctx)?;
            rewrite_method_expr(index, methods, ctx)?;
        }
        E::Closure { params, body } => {
            let saved = ctx.locals.clone();
            for param in params {
                ctx.locals.remove(param);
            }
            rewrite_method_expr(body, methods, ctx)?;
            ctx.locals = saved;
        }
        E::Literal(Literal::Str(text)) => {
            for part in &mut text.parts {
                if let mikasa_syntax::expr::StrPart::Expr(inner) = part {
                    rewrite_method_expr(inner, methods, ctx)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn infer_auto_params(program: &mut Program) -> Check<()> {
    let mut inferred: HashMap<(String, String), Type> = HashMap::new();
    for item in &program.items {
        if let Item::Function { body, .. } = item {
            collect_auto_calls(body, program, &mut inferred)?;
        }
    }
    for item in &mut program.items {
        let Item::Function {
            name, params, span, ..
        } = item
        else {
            continue;
        };
        for param in params {
            if !is_auto(param.ty.as_ref()) {
                continue;
            }
            let Some(ty) = inferred.get(&(name.clone(), param.name.clone())).cloned() else {
                return Err(error(
                    *span,
                    format!(
                        "native auto parameter `{}` needs a concrete type at the call boundary",
                        param.name
                    ),
                ));
            };
            param.ty = Some(ty);
        }
    }
    Ok(())
}

fn is_auto(ty: Option<&Type>) -> bool {
    matches!(ty, Some(Type::Unknown))
}

fn collect_auto_calls(
    block: &Block,
    program: &Program,
    inferred: &mut HashMap<(String, String), Type>,
) -> Check<()> {
    for stmt in &block.stmts {
        collect_auto_stmt(stmt, program, inferred)?;
    }
    if let Some(tail) = &block.tail {
        collect_auto_expr(tail, program, inferred)?;
    }
    Ok(())
}

fn collect_auto_stmt(
    stmt: &Stmt,
    program: &Program,
    inferred: &mut HashMap<(String, String), Type>,
) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => collect_auto_expr(value, program, inferred)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            collect_auto_expr(cond, program, inferred)?;
            collect_auto_calls(then, program, inferred)?;
            if let Some(els) = els {
                collect_auto_stmt(els, program, inferred)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_auto_expr(cond, program, inferred)?;
            collect_auto_calls(body, program, inferred)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            collect_auto_calls(body, program, inferred)?;
        }
        Stmt::For { iter, body, .. } => {
            collect_auto_expr(iter, program, inferred)?;
            collect_auto_calls(body, program, inferred)?;
        }
        Stmt::Guard { cond, els, .. } => {
            collect_auto_expr(cond, program, inferred)?;
            collect_auto_calls(els, program, inferred)?;
        }
        _ => {}
    }
    Ok(())
}

fn collect_auto_expr(
    expr: &Expr,
    program: &Program,
    inferred: &mut HashMap<(String, String), Type>,
) -> Check<()> {
    if let E::Call { callee, args, .. } = &expr.kind {
        if let E::Ident(name) = &callee.kind {
            if let Some(params) = function_params(program, name) {
                for (param, arg) in params.iter().zip(args) {
                    if is_auto(param.ty.as_ref()) {
                        if let Some(ty) = literal_type(arg) {
                            let key = (name.clone(), param.name.clone());
                            if let Some(prev) = inferred.get(&key) {
                                if prev != &ty {
                                    return Err(error(
                                        arg.span,
                                        format!(
                                            "auto parameter `{}` has conflicting call types",
                                            param.name
                                        ),
                                    ));
                                }
                            } else {
                                inferred.insert(key, ty);
                            }
                        }
                    }
                }
            }
        }
    }
    walk_expr(expr, &mut |inner| {
        collect_auto_expr(inner, program, inferred)
    })
}

fn function_params<'a>(program: &'a Program, name: &str) -> Option<&'a [Param]> {
    program.items.iter().find_map(|item| match item {
        Item::Function {
            name: found,
            params,
            ..
        } if found == name => Some(params.as_slice()),
        _ => None,
    })
}

fn literal_type(expr: &Expr) -> Option<Type> {
    match &expr.kind {
        E::Literal(Literal::Int(_)) => Some(Type::Int),
        E::Literal(Literal::Bool(_)) => Some(Type::Bool),
        E::Literal(Literal::Float(_)) => Some(Type::Float),
        E::Literal(Literal::Str(_)) => Some(Type::Str),
        _ => None,
    }
}

pub(super) fn lower_record_refs(
    program: &mut Program,
    mut mutating_functions: HashSet<String>,
) -> Check<()> {
    let records = struct_names(program);
    let mut writebacks = Vec::new();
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
        let mut mut_record = None;
        for param in params.iter_mut() {
            let Some(record) = borrowed_record(param.ty.as_ref(), &records) else {
                continue;
            };
            if record.exclusive {
                if mut_record.is_some() {
                    return Err(error(
                        param.span,
                        "native functions accept one mutable record parameter",
                    ));
                }
                mut_record = Some((param.name.clone(), record.name.clone()));
                param.ty = Some(Type::Named(record.name, vec![]));
            }
            // `named_adt` takes a shared record as its lanes, and refuses writes to it.
        }
        if let Some((param, record)) = mut_record {
            mutating_functions.insert(name.clone());
            let original = return_type.clone();
            let pair = original.as_ref().filter(|ty| !is_unit(ty)).map(|ty| {
                let pair = pair_name(&record, ty);
                writebacks.push((pair.clone(), record.clone(), ty.clone()));
                pair
            });
            if let Some(pair) = pair {
                *return_type = Some(Type::Named(pair, vec![]));
                rewrite_record_returns(body, &record, original.as_ref(), &param, *span);
            } else {
                *return_type = Some(Type::Named(record.clone(), vec![]));
                rewrite_record_returns(body, &record, None, &param, *span);
            }
            let _ = name;
        }
    }
    for (pair, record, result) in writebacks {
        program.items.insert(
            0,
            Item::Struct {
                name: pair,
                generics: None,
                fields: vec![
                    Field {
                        name: "result".into(),
                        ty: Some(result),
                        span: Span::default(),
                    },
                    Field {
                        name: "owner".into(),
                        ty: Some(Type::Named(record, vec![])),
                        span: Span::default(),
                    },
                ],
                span: Span::default(),
            },
        );
    }
    rewrite_record_ref_calls(program, &mutating_functions)
}

struct BorrowedRecord {
    name: String,
    exclusive: bool,
}

fn borrowed_record(ty: Option<&Type>, records: &HashSet<String>) -> Option<BorrowedRecord> {
    let Type::Named(name, args) = ty? else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let rest = name.strip_prefix('&')?.trim_start();
    let exclusive = rest.starts_with("mut ");
    let record = rest.strip_prefix("mut ").unwrap_or(rest).trim();
    records.contains(record).then(|| BorrowedRecord {
        name: record.into(),
        exclusive,
    })
}

fn rewrite_record_returns(
    block: &mut Block,
    record: &str,
    result: Option<&Type>,
    param: &str,
    span: Span,
) {
    for stmt in &mut block.stmts {
        rewrite_record_return_stmt(stmt, record, result, param, span);
    }
    if result.is_none() {
        if let Some(tail) = block.tail.take() {
            block.stmts.push(Stmt::Expr(*tail));
        }
        block.stmts.push(Stmt::Return {
            value: Some(ident(param, span)),
            span,
        });
        return;
    }
    if block.tail.is_some() {
        let result_ty = result.unwrap();
        let value = Expr::new(
            E::StructLit {
                name: pair_name(record, result_ty),
                fields: vec![
                    (
                        "result".into(),
                        block
                            .tail
                            .take()
                            .map(|expr| *expr)
                            .unwrap_or_else(|| ident("__contract_result", span)),
                    ),
                    ("owner".into(), ident(param, span)),
                ],
                spread: None,
            },
            span,
        );
        block.stmts.push(Stmt::Return {
            value: Some(value),
            span,
        });
        block.tail = None;
    }
}

fn rewrite_record_return_stmt(
    stmt: &mut Stmt,
    record: &str,
    result: Option<&Type>,
    param: &str,
    span: Span,
) {
    match stmt {
        Stmt::Return { value, .. } => {
            let current = value.take();
            *value = Some(if let Some(result_ty) = result {
                Expr::new(
                    E::StructLit {
                        name: pair_name(record, result_ty),
                        fields: vec![
                            (
                                "result".into(),
                                current.unwrap_or_else(|| ident("__contract_result", span)),
                            ),
                            ("owner".into(), ident(param, span)),
                        ],
                        spread: None,
                    },
                    span,
                )
            } else {
                ident(param, span)
            });
        }
        Stmt::If { then, els, .. } => {
            rewrite_record_returns(then, record, result, param, span);
            if let Some(els) = els {
                rewrite_record_return_stmt(els, record, result, param, span);
            }
        }
        Stmt::While { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::For { body, .. }
        | Stmt::BlockStmt(body)
        | Stmt::Defer { body, .. }
        | Stmt::Guard { els: body, .. } => {
            rewrite_record_returns(body, record, result, param, span);
        }
        _ => {}
    }
}

fn rewrite_record_ref_calls(
    program: &mut Program,
    mutating_functions: &HashSet<String>,
) -> Check<()> {
    let mut mut_fns = HashMap::new();
    for item in &program.items {
        if let Item::Function {
            name, return_type, ..
        } = item
        {
            if mutating_functions.contains(name) {
                mut_fns.insert(name.clone(), return_type.clone());
            }
        }
    }
    for item in &mut program.items {
        if let Item::Function { body, .. } = item {
            strip_ref_args_block(body, &mut_fns)?;
        }
    }
    Ok(())
}

fn strip_ref_args_block(block: &mut Block, mut_fns: &HashMap<String, Option<Type>>) -> Check<()> {
    let mut stmts = Vec::new();
    let mut next = 0usize;
    for mut stmt in std::mem::take(&mut block.stmts) {
        strip_ref_args_stmt(&mut stmt, mut_fns)?;
        hoist_writeback_stmt(&mut stmt, mut_fns, &mut next, &mut stmts)?;
        if let Stmt::Let {
            value: Some(value),
            name,
            span,
            ..
        } = &stmt
        {
            if let Some(extra) = unpack_writeback(value, name, *span, mut_fns) {
                stmts.push(stmt);
                stmts.extend(extra);
                continue;
            }
        }
        if let Stmt::Expr(expr) = &stmt {
            if let Some(extra) = unpack_writeback_expr(expr, mut_fns) {
                stmts.extend(extra);
                continue;
            }
        }
        stmts.push(stmt);
    }
    block.stmts = stmts;
    if let Some(tail) = &mut block.tail {
        strip_ref_args_expr(tail, mut_fns);
        let mut prefix = Vec::new();
        hoist_writeback_expr(tail, mut_fns, &mut next, &mut prefix, false)?;
        if !prefix.is_empty() {
            block.stmts.extend(prefix);
        }
    }
    Ok(())
}

fn hoist_writeback_stmt(
    stmt: &mut Stmt,
    mut_fns: &HashMap<String, Option<Type>>,
    next: &mut usize,
    prefix: &mut Vec<Stmt>,
) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        } => {
            hoist_writeback_expr(value, mut_fns, next, prefix, true)?;
        }
        Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => hoist_writeback_expr(value, mut_fns, next, prefix, true)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            hoist_writeback_expr(cond, mut_fns, next, prefix, false)?;
            strip_ref_args_block(then, mut_fns)?;
            if let Some(els) = els {
                hoist_writeback_stmt(els, mut_fns, next, prefix)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            hoist_writeback_expr(cond, mut_fns, next, prefix, false)?;
            strip_ref_args_block(body, mut_fns)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            strip_ref_args_block(body, mut_fns)?;
        }
        Stmt::For { iter, body, .. } => {
            hoist_writeback_expr(iter, mut_fns, next, prefix, false)?;
            strip_ref_args_block(body, mut_fns)?;
        }
        Stmt::Guard { cond, els, .. } => {
            hoist_writeback_expr(cond, mut_fns, next, prefix, false)?;
            strip_ref_args_block(els, mut_fns)?;
        }
        _ => {}
    }
    Ok(())
}

fn hoist_writeback_expr(
    expr: &mut Expr,
    mut_fns: &HashMap<String, Option<Type>>,
    next: &mut usize,
    prefix: &mut Vec<Stmt>,
    root: bool,
) -> Check<()> {
    match &mut expr.kind {
        E::Call { callee, args, .. } => {
            hoist_writeback_expr(callee, mut_fns, next, prefix, false)?;
            for arg in args.iter_mut() {
                hoist_writeback_expr(arg, mut_fns, next, prefix, false)?;
            }
            if root {
                return Ok(());
            }
            let E::Ident(name) = &callee.kind else {
                return Ok(());
            };
            let Some(ret) = mut_fns.get(name).and_then(|ty| ty.as_ref()) else {
                return Ok(());
            };
            let owner = args
                .first()
                .and_then(ref_owner)
                .ok_or_else(|| error(expr.span, "mutable record writeback needs a named owner"))?;
            let span = expr.span;
            if matches!(ret, Type::Named(n, _) if n.starts_with("__Writeback_")) {
                let temp = format!("__hoist_writeback_{next}");
                *next += 1;
                prefix.push(Stmt::Let {
                    name: temp.clone(),
                    mutable: false,
                    ty: Some(ret.clone()),
                    value: Some(expr.clone()),
                    span,
                });
                prefix.push(Stmt::Expr(Expr::new(
                    E::Assign {
                        target: Box::new(ident(&owner, span)),
                        op: AssignOp::Plain,
                        value: Box::new(member(&temp, "owner", span)),
                    },
                    span,
                )));
                *expr = member(&temp, "result", span);
            } else if records_return(ret) {
                prefix.push(Stmt::Expr(Expr::new(
                    E::Assign {
                        target: Box::new(ident(&owner, span)),
                        op: AssignOp::Plain,
                        value: Box::new(expr.clone()),
                    },
                    span,
                )));
                *expr = ident(&owner, span);
            }
        }
        E::Member { base, .. } => hoist_writeback_expr(base, mut_fns, next, prefix, false)?,
        E::Unary { expr, .. } | E::Cast { expr, .. } | E::Try { expr } => {
            hoist_writeback_expr(expr, mut_fns, next, prefix, false)?
        }
        E::Binary { lhs, rhs, .. } => {
            hoist_writeback_expr(lhs, mut_fns, next, prefix, false)?;
            hoist_writeback_expr(rhs, mut_fns, next, prefix, false)?;
        }
        E::Assign { target, value, .. } => {
            hoist_writeback_expr(target, mut_fns, next, prefix, false)?;
            hoist_writeback_expr(value, mut_fns, next, prefix, false)?;
        }
        E::Match { scrutinee, arms } => {
            hoist_writeback_expr(scrutinee, mut_fns, next, prefix, false)?;
            for arm in arms {
                hoist_writeback_expr(&mut arm.body, mut_fns, next, prefix, false)?;
            }
        }
        E::Block(block) => {
            strip_ref_args_block(block, mut_fns)?;
        }
        _ => {}
    }
    Ok(())
}

fn unpack_writeback(
    value: &Expr,
    result_name: &str,
    span: Span,
    mut_fns: &HashMap<String, Option<Type>>,
) -> Option<Vec<Stmt>> {
    let E::Call { callee, args, .. } = &value.kind else {
        return None;
    };
    let E::Ident(name) = &callee.kind else {
        return None;
    };
    let ret = mut_fns.get(name)?.as_ref()?;
    let owner = ref_owner(args.first()?)?;
    if matches!(ret, Type::Named(n, _) if n.starts_with("__Writeback_")) {
        let temp = format!("__writeback_{result_name}");
        Some(vec![
            Stmt::Let {
                name: temp.clone(),
                mutable: false,
                ty: Some(ret.clone()),
                value: Some(value.clone()),
                span,
            },
            Stmt::Let {
                name: result_name.into(),
                mutable: false,
                ty: None,
                value: Some(member(&temp, "result", span)),
                span,
            },
            Stmt::Expr(Expr::new(
                E::Assign {
                    target: Box::new(ident(&owner, span)),
                    op: AssignOp::Plain,
                    value: Box::new(member(&temp, "owner", span)),
                },
                span,
            )),
        ])
    } else {
        None
    }
}

fn unpack_writeback_expr(
    expr: &Expr,
    mut_fns: &HashMap<String, Option<Type>>,
) -> Option<Vec<Stmt>> {
    let E::Call { callee, args, .. } = &expr.kind else {
        return None;
    };
    let E::Ident(name) = &callee.kind else {
        return None;
    };
    let ret = mut_fns.get(name)?.as_ref()?;
    let owner = ref_owner(args.first()?)?;
    if records_return(ret) {
        Some(vec![Stmt::Expr(Expr::new(
            E::Assign {
                target: Box::new(ident(&owner, expr.span)),
                op: AssignOp::Plain,
                value: Box::new(expr.clone()),
            },
            expr.span,
        ))])
    } else {
        None
    }
}

fn records_return(ty: &Type) -> bool {
    matches!(ty, Type::Named(name, _) if !name.starts_with("__Writeback_"))
}

fn ref_owner(expr: &Expr) -> Option<String> {
    match &expr.kind {
        E::Unary {
            op: UnOp::Ref | UnOp::RefMut,
            expr,
        } => match &expr.kind {
            E::Ident(name) => Some(name.clone()),
            _ => None,
        },
        E::Ident(name) => Some(name.clone()),
        _ => None,
    }
}

fn strip_ref_args_stmt(stmt: &mut Stmt, mut_fns: &HashMap<String, Option<Type>>) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => strip_ref_args_expr(value, mut_fns),
        Stmt::If {
            cond, then, els, ..
        } => {
            strip_ref_args_expr(cond, mut_fns);
            strip_ref_args_block(then, mut_fns)?;
            if let Some(els) = els {
                strip_ref_args_stmt(els, mut_fns)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            strip_ref_args_expr(cond, mut_fns);
            strip_ref_args_block(body, mut_fns)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            strip_ref_args_block(body, mut_fns)?;
        }
        Stmt::For { iter, body, .. } => {
            strip_ref_args_expr(iter, mut_fns);
            strip_ref_args_block(body, mut_fns)?;
        }
        Stmt::Guard { cond, els, .. } => {
            strip_ref_args_expr(cond, mut_fns);
            strip_ref_args_block(els, mut_fns)?;
        }
        _ => {}
    }
    Ok(())
}

fn strip_ref_args_expr(expr: &mut Expr, mut_fns: &HashMap<String, Option<Type>>) {
    match &mut expr.kind {
        E::Call { callee, args, .. } => {
            strip_ref_args_expr(callee, mut_fns);
            let strips = matches!(&callee.kind, E::Ident(name) if mut_fns.contains_key(name));
            for arg in args {
                if strips {
                    if let E::Unary {
                        op: UnOp::Ref | UnOp::RefMut,
                        expr: inner,
                    } = &arg.kind
                    {
                        *arg = (**inner).clone();
                        continue;
                    }
                }
                strip_ref_args_expr(arg, mut_fns);
            }
        }
        E::Member { base, .. } => strip_ref_args_expr(base, mut_fns),
        E::Unary { expr, .. } | E::Cast { expr, .. } => strip_ref_args_expr(expr, mut_fns),
        E::Binary { lhs, rhs, .. } => {
            strip_ref_args_expr(lhs, mut_fns);
            strip_ref_args_expr(rhs, mut_fns);
        }
        E::Assign { target, value, .. } => {
            strip_ref_args_expr(target, mut_fns);
            strip_ref_args_expr(value, mut_fns);
        }
        E::Block(block) => {
            for stmt in &mut block.stmts {
                let _ = strip_ref_args_stmt(stmt, mut_fns);
            }
        }
        _ => {}
    }
}

#[derive(Default)]
struct TupleTable {
    defs: HashMap<String, TupleDef>,
}

struct TupleDef {
    name: String,
    fields: Vec<Field>,
}

fn collect_tuples(program: &Program, tuples: &mut TupleTable) {
    for item in &program.items {
        match item {
            Item::Function {
                return_type, body, ..
            } => {
                if let Some(ty) = return_type {
                    note_tuple_type(ty, tuples);
                }
                collect_tuples_block(body, tuples);
            }
            Item::Stmt(stmt) => collect_tuples_stmt(stmt, tuples),
            _ => {}
        }
    }
}

fn note_tuple_type(ty: &Type, tuples: &mut TupleTable) {
    if let Type::Named(name, _) = ty {
        if name.starts_with('(') {
            let _ = tuples;
        }
    }
}

fn collect_tuples_block(block: &Block, tuples: &mut TupleTable) {
    for stmt in &block.stmts {
        collect_tuples_stmt(stmt, tuples);
    }
    if let Some(tail) = &block.tail {
        collect_tuples_expr(tail, tuples);
    }
}

fn collect_tuples_stmt(stmt: &Stmt, tuples: &mut TupleTable) {
    match stmt {
        Stmt::Let {
            value: Some(value),
            ty,
            ..
        } => {
            if let Some(ty) = ty {
                note_tuple_type(ty, tuples);
            }
            collect_tuples_expr(value, tuples);
        }
        Stmt::Expr(expr)
        | Stmt::Return {
            value: Some(expr), ..
        } => collect_tuples_expr(expr, tuples),
        Stmt::If {
            cond, then, els, ..
        } => {
            collect_tuples_expr(cond, tuples);
            collect_tuples_block(then, tuples);
            if let Some(els) = els {
                collect_tuples_stmt(els, tuples);
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_tuples_expr(cond, tuples);
            collect_tuples_block(body, tuples);
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            collect_tuples_block(body, tuples);
        }
        Stmt::For { iter, body, .. } => {
            collect_tuples_expr(iter, tuples);
            collect_tuples_block(body, tuples);
        }
        Stmt::Guard { cond, els, .. } => {
            collect_tuples_expr(cond, tuples);
            collect_tuples_block(els, tuples);
        }
        _ => {}
    }
}

fn collect_tuples_expr(expr: &Expr, tuples: &mut TupleTable) {
    match &expr.kind {
        E::Array(items) => {
            for item in items {
                collect_tuple_fields_only(item, tuples);
            }
            return;
        }
        E::Call { callee, args, .. } => {
            let vector_tuple = matches!(
                &callee.kind,
                E::Member { field, .. } if field == "push" || field == "map_put"
            );
            collect_tuples_expr(callee, tuples);
            for arg in args {
                if vector_tuple && matches!(arg.kind, E::Tuple(_)) {
                    collect_tuple_fields_only(arg, tuples);
                } else {
                    collect_tuples_expr(arg, tuples);
                }
            }
            return;
        }
        E::Assign { target, value, .. }
            if matches!(target.kind, E::Index { .. }) && matches!(value.kind, E::Tuple(_)) =>
        {
            collect_tuples_expr(target, tuples);
            collect_tuple_fields_only(value, tuples);
            return;
        }
        E::Tuple(items) if !items.is_empty() => {
            let name = tuple_name(items.len());
            tuples.defs.entry(name.clone()).or_insert_with(|| TupleDef {
                name,
                fields: (0..items.len())
                    .map(|index| Field {
                        name: format!("_{index}"),
                        ty: Some(literal_type(&items[index]).unwrap_or(Type::Int)),
                        span: expr.span,
                    })
                    .collect(),
            });
        }
        _ => {}
    }
    let _ = walk_expr(expr, &mut |inner| {
        collect_tuples_expr(inner, tuples);
        Ok(())
    });
}

fn collect_tuple_fields_only(expr: &Expr, tuples: &mut TupleTable) {
    if let E::Tuple(items) = &expr.kind {
        for item in items {
            collect_tuples_expr(item, tuples);
        }
    } else {
        collect_tuples_expr(expr, tuples);
    }
}

fn tuple_name(arity: usize) -> String {
    format!("__Tuple{arity}")
}

fn rewrite_tuples(program: &mut Program, tuples: &TupleTable) -> Check<()> {
    for item in &mut program.items {
        match item {
            Item::Function {
                return_type, body, ..
            } => {
                if let Some(Type::Named(name, _)) = return_type {
                    if name.starts_with('(') && name != "()" {
                        *return_type = Some(Type::Named(tuple_name(tuple_arity(name)), vec![]));
                    }
                }
                rewrite_tuple_block(body, tuples)?;
            }
            Item::Stmt(stmt) => rewrite_tuple_stmt(stmt, tuples)?,
            _ => {}
        }
    }
    Ok(())
}

fn tuple_arity(name: &str) -> usize {
    name.trim_matches(|c| c == '(' || c == ')')
        .split(',')
        .filter(|part| !part.trim().is_empty())
        .count()
        .max(1)
}

fn rewrite_tuple_block(block: &mut Block, tuples: &TupleTable) -> Check<()> {
    let mut stmts = Vec::new();
    for mut stmt in std::mem::take(&mut block.stmts) {
        if let Some(expanded) = tuple_destructure(&stmt, tuples) {
            stmts.extend(expanded);
            continue;
        }
        rewrite_tuple_stmt(&mut stmt, tuples)?;
        stmts.push(stmt);
    }
    block.stmts = stmts;
    if let Some(tail) = &mut block.tail {
        rewrite_tuple_expr(tail, tuples)?;
    }
    Ok(())
}

fn tuple_destructure(stmt: &Stmt, tuples: &TupleTable) -> Option<Vec<Stmt>> {
    let Stmt::Expr(expr) = stmt else {
        return None;
    };
    let E::Assign { target, value, op } = &expr.kind else {
        return None;
    };
    if !matches!(op, AssignOp::Plain) {
        return None;
    }
    let E::Tuple(targets) = &target.kind else {
        return None;
    };
    let temp = "__tuple_value";
    let mut stmts = vec![Stmt::Let {
        name: temp.into(),
        mutable: false,
        ty: Some(Type::Named(tuple_name(targets.len()), vec![])),
        value: Some((**value).clone()),
        span: expr.span,
    }];
    for (index, target) in targets.iter().enumerate() {
        let name = destructure_name(target)?;
        stmts.push(Stmt::Let {
            name,
            mutable: true,
            ty: None,
            value: Some(member(temp, &format!("_{index}"), expr.span)),
            span: expr.span,
        });
    }
    let _ = tuples;
    Some(stmts)
}

fn destructure_name(expr: &Expr) -> Option<String> {
    match &expr.kind {
        E::Ident(name) => Some(name.clone()),
        E::Unary { expr, .. } => destructure_name(expr),
        _ => None,
    }
}

fn rewrite_tuple_stmt(stmt: &mut Stmt, tuples: &TupleTable) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => rewrite_tuple_expr(value, tuples)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            rewrite_tuple_expr(cond, tuples)?;
            rewrite_tuple_block(then, tuples)?;
            if let Some(els) = els {
                rewrite_tuple_stmt(els, tuples)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            rewrite_tuple_expr(cond, tuples)?;
            rewrite_tuple_block(body, tuples)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            rewrite_tuple_block(body, tuples)?;
        }
        Stmt::For { iter, body, .. } => {
            rewrite_tuple_expr(iter, tuples)?;
            rewrite_tuple_block(body, tuples)?;
        }
        Stmt::Guard { cond, els, .. } => {
            rewrite_tuple_expr(cond, tuples)?;
            rewrite_tuple_block(els, tuples)?;
        }
        _ => {}
    }
    Ok(())
}

fn rewrite_tuple_expr(expr: &mut Expr, tuples: &TupleTable) -> Check<()> {
    match &mut expr.kind {
        E::Array(items) => {
            for item in items {
                rewrite_tuple_fields_only(item, tuples)?;
            }
            return Ok(());
        }
        E::Call { callee, args, .. } => {
            let vector_tuple = matches!(
                &callee.kind,
                E::Member { field, .. } if field == "push" || field == "map_put"
            );
            rewrite_tuple_expr(callee, tuples)?;
            for arg in args {
                if vector_tuple && matches!(arg.kind, E::Tuple(_)) {
                    rewrite_tuple_fields_only(arg, tuples)?;
                } else {
                    rewrite_tuple_expr(arg, tuples)?;
                }
            }
            return Ok(());
        }
        E::Assign { target, value, .. }
            if matches!(target.kind, E::Index { .. }) && matches!(value.kind, E::Tuple(_)) =>
        {
            rewrite_tuple_expr(target, tuples)?;
            rewrite_tuple_fields_only(value, tuples)?;
            return Ok(());
        }
        E::Member { base, field, .. } if field.chars().all(|ch| ch.is_ascii_digit()) => {
            let local = matches!(base.kind, E::Ident(_));
            rewrite_tuple_expr(base, tuples)?;
            if local {
                *field = format!("_{field}");
            }
            return Ok(());
        }
        _ => {}
    }
    walk_expr_mut(expr, &mut |inner| rewrite_tuple_expr(inner, tuples))?;
    if let E::Tuple(items) = &mut expr.kind {
        if items.is_empty() {
            return Ok(());
        }
        let name = tuple_name(items.len());
        if !tuples.defs.contains_key(&name) {
            return Err(error(expr.span, "unsupported tuple shape"));
        }
        let fields = items
            .iter()
            .enumerate()
            .map(|(index, item)| (format!("_{index}"), item.clone()))
            .collect();
        expr.kind = E::StructLit {
            name,
            fields,
            spread: None,
        };
    }
    Ok(())
}

fn rewrite_tuple_fields_only(expr: &mut Expr, tuples: &TupleTable) -> Check<()> {
    if let E::Tuple(items) = &mut expr.kind {
        for item in items {
            rewrite_tuple_expr(item, tuples)?;
        }
        Ok(())
    } else {
        rewrite_tuple_expr(expr, tuples)
    }
}

fn lower_option_sugar(program: &mut Program) -> Check<()> {
    for item in &mut program.items {
        if let Item::Function { body, .. } = item {
            sugar_block(body)?;
        }
    }
    Ok(())
}

fn sugar_block(block: &mut Block) -> Check<()> {
    for stmt in &mut block.stmts {
        sugar_stmt(stmt)?;
    }
    if let Some(tail) = &mut block.tail {
        sugar_expr(tail)?;
    }
    Ok(())
}

fn sugar_stmt(stmt: &mut Stmt) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => sugar_expr(value)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            sugar_expr(cond)?;
            sugar_block(then)?;
            if let Some(els) = els {
                sugar_stmt(els)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            sugar_expr(cond)?;
            sugar_block(body)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            sugar_block(body)?;
        }
        Stmt::For { iter, body, .. } => {
            sugar_expr(iter)?;
            sugar_block(body)?;
        }
        Stmt::Guard { cond, els, .. } => {
            sugar_expr(cond)?;
            sugar_block(els)?;
        }
        _ => {}
    }
    Ok(())
}

fn sugar_expr(expr: &mut Expr) -> Check<()> {
    walk_expr_mut(expr, &mut sugar_expr)?;
    match &expr.kind {
        E::Member {
            base,
            field,
            optional: true,
        } => {
            let span = expr.span;
            let field = field.clone();
            let base = (**base).clone();
            let payload = option_payload_name();
            expr.kind = E::Match {
                scrutinee: Box::new(base),
                arms: vec![
                    mikasa_syntax::expr::MatchArm {
                        pattern: Pattern::TupleStruct {
                            name: "Some".into(),
                            elems: vec![Pattern::Ident(payload.clone())],
                        },
                        guard: None,
                        body: call("Some", vec![member(&payload, &field, span)], span),
                        span,
                    },
                    mikasa_syntax::expr::MatchArm {
                        pattern: Pattern::Ident("None".into()),
                        guard: None,
                        body: ident("None", span),
                        span,
                    },
                ],
            };
        }
        E::NullCoalesce { lhs, rhs } => {
            let span = expr.span;
            let lhs = (**lhs).clone();
            let rhs = (**rhs).clone();
            let payload = option_payload_name();
            expr.kind = E::Match {
                scrutinee: Box::new(lhs),
                arms: vec![
                    mikasa_syntax::expr::MatchArm {
                        pattern: Pattern::TupleStruct {
                            name: "Some".into(),
                            elems: vec![Pattern::Ident(payload.clone())],
                        },
                        guard: None,
                        body: ident(&payload, span),
                        span,
                    },
                    mikasa_syntax::expr::MatchArm {
                        pattern: Pattern::Ident("None".into()),
                        guard: None,
                        body: rhs,
                        span,
                    },
                ],
            };
        }
        _ => {}
    }
    Ok(())
}

fn lower_closures(program: &mut Program) -> Check<()> {
    for item in &mut program.items {
        if let Item::Function { body, .. } = item {
            closure_block(body)?;
        }
    }
    Ok(())
}

fn closure_block(block: &mut Block) -> Check<()> {
    let mut stmts = Vec::new();
    for mut stmt in std::mem::take(&mut block.stmts) {
        if let Some(expanded) = closure_stmt(&stmt)? {
            stmts.extend(expanded);
            continue;
        }
        closure_stmt_walk(&mut stmt)?;
        stmts.push(stmt);
    }
    block.stmts = stmts;
    Ok(())
}

fn closure_stmt(stmt: &Stmt) -> Check<Option<Vec<Stmt>>> {
    let (name, value, span) = match stmt {
        Stmt::Let {
            name,
            value: Some(value),
            span,
            ..
        } => (name, value, *span),
        _ => return Ok(None),
    };
    let E::Call { callee, args, .. } = &value.kind else {
        return Ok(None);
    };
    let E::Member { base, field, .. } = &callee.kind else {
        return Ok(None);
    };
    if !matches!(field.as_str(), "map" | "filter") || args.len() != 1 {
        return Ok(None);
    }
    let E::Closure { params, body } = &args[0].kind else {
        return Ok(None);
    };
    if params.len() != 1 {
        return Err(error(
            span,
            "native map and filter take one closure parameter",
        ));
    }
    let item = &params[0];
    let index = format!("__{name}_index");
    let source = format!("__{name}_source");
    let mut loop_body = vec![Stmt::Let {
        name: item.clone(),
        mutable: false,
        ty: None,
        value: Some(index_expr(&source, &index, span)),
        span,
    }];
    if field == "filter" {
        loop_body.push(Stmt::If {
            cond: (**body).clone(),
            let_pattern: None,
            then: Block {
                stmts: vec![push_stmt(name, ident(item, span), span)],
                tail: None,
                span,
            },
            els: None,
            span,
        });
    } else {
        loop_body.push(push_stmt(name, (**body).clone(), span));
    }
    Ok(Some(vec![
        Stmt::Let {
            name: source.clone(),
            mutable: false,
            ty: Some(Type::Vec(Box::new(Type::Int))),
            value: Some((**base).clone()),
            span,
        },
        Stmt::Let {
            name: name.clone(),
            mutable: true,
            ty: Some(Type::Vec(Box::new(Type::Int))),
            value: Some(Expr::new(E::Array(vec![]), span)),
            span,
        },
        Stmt::For {
            pattern: Pattern::Ident(index.clone()),
            iter: Expr::new(
                E::Range {
                    start: Box::new(int_lit(0, span)),
                    end: Box::new(method_call(&source, "len", span)),
                    inclusive: false,
                },
                span,
            ),
            body: Block {
                stmts: loop_body,
                tail: None,
                span,
            },
            span,
        },
    ]))
}

fn closure_stmt_walk(stmt: &mut Stmt) -> Check<()> {
    match stmt {
        Stmt::If { then, els, .. } => {
            closure_block(then)?;
            if let Some(els) = els {
                closure_stmt_walk(els)?;
            }
        }
        Stmt::While { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::For { body, .. }
        | Stmt::BlockStmt(body)
        | Stmt::Defer { body, .. }
        | Stmt::Guard { els: body, .. } => closure_block(body)?,
        _ => {}
    }
    Ok(())
}

fn lower_control_forms(program: &mut Program) -> Check<()> {
    for item in &mut program.items {
        if let Item::Function {
            body, return_type, ..
        } = item
        {
            let mut returned = HashMap::new();
            if let Some(ty @ Type::Vec(_)) = return_type {
                returned_names(body, ty, &mut returned);
            }
            annotate_vector_lets(body, &mut HashSet::new(), &returned);
            control_block(body)?;
        }
    }
    Ok(())
}

/// The names that `return name` hands to the caller, with the type the function declares.
fn returned_names(block: &Block, ty: &Type, names: &mut HashMap<String, Type>) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Return { value: Some(e), .. } => {
                if let E::Ident(name) = &e.kind {
                    names.insert(name.clone(), ty.clone());
                }
            }
            Stmt::If { then, els, .. } => {
                returned_names(then, ty, names);
                if let Some(Stmt::BlockStmt(body)) = els.as_deref() {
                    returned_names(body, ty, names);
                }
            }
            Stmt::While { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::For { body, .. }
            | Stmt::BlockStmt(body)
            | Stmt::Guard { els: body, .. } => returned_names(body, ty, names),
            _ => {}
        }
    }
}

fn annotate_vector_lets(
    block: &mut Block,
    seen: &mut HashSet<String>,
    returned: &HashMap<String, Type>,
) {
    for stmt in &mut block.stmts {
        if let Stmt::Let {
            name,
            ty,
            value: Some(value),
            ..
        } = stmt
        {
            let first = seen.insert(name.clone());
            if first && ty.is_none() {
                if let E::Array(items) = &value.kind {
                    if items
                        .iter()
                        .all(|item| matches!(item.kind, E::Literal(Literal::Int(_))))
                    {
                        *ty = Some(Type::Vec(Box::new(Type::Int)));
                    } else if items
                        .iter()
                        .all(|item| matches!(item.kind, E::Literal(Literal::Bool(_))))
                    {
                        *ty = Some(Type::Vec(Box::new(Type::Bool)));
                    } else if let Some(declared) = returned.get(name) {
                        // `[a, 0]` says less than `[1, 0]`; the function says the rest.
                        *ty = Some(declared.clone());
                    }
                }
            }
        }
        match stmt {
            Stmt::If { then, els, .. } => {
                annotate_vector_lets(then, seen, returned);
                if let Some(Stmt::BlockStmt(body)) = els.as_deref_mut() {
                    annotate_vector_lets(body, seen, returned);
                }
            }
            Stmt::While { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::For { body, .. }
            | Stmt::BlockStmt(body)
            | Stmt::Defer { body, .. }
            | Stmt::Guard { els: body, .. } => annotate_vector_lets(body, seen, returned),
            _ => {}
        }
    }
}

fn control_block(block: &mut Block) -> Check<()> {
    let mut stmts = Vec::new();
    for mut stmt in std::mem::take(&mut block.stmts) {
        if let Some(expanded) = lower_control_stmt(&stmt)? {
            stmts.extend(expanded);
            continue;
        }
        control_walk(&mut stmt)?;
        stmts.push(stmt);
    }
    block.stmts = stmts;
    if let Some(tail) = &mut block.tail {
        control_expr(tail)?;
    }
    Ok(())
}

fn lower_control_stmt(stmt: &Stmt) -> Check<Option<Vec<Stmt>>> {
    match stmt {
        Stmt::If {
            cond,
            let_pattern: Some(pattern),
            then,
            els,
            span,
        } => Ok(Some(vec![Stmt::Expr(if_let_match(
            cond,
            pattern,
            then,
            els.as_deref(),
            *span,
        ))])),
        Stmt::While {
            cond,
            let_pattern: Some(pattern),
            body,
            span,
        } => Ok(Some(vec![Stmt::Loop {
            body: Block {
                stmts: vec![Stmt::Expr(if_let_match(
                    cond,
                    pattern,
                    body,
                    Some(&Stmt::Break { span: *span }),
                    *span,
                ))],
                tail: None,
                span: *span,
            },
            span: *span,
        }])),
        Stmt::For {
            pattern,
            iter,
            body,
            span,
        } if !matches!(&iter.kind, E::Range { .. }) => {
            let Pattern::Ident(name) = pattern else {
                return Err(error(*span, "native vector loops need a simple binding"));
            };
            let index = format!("__for_{name}");
            let source = format!("__for_source_{name}");
            let mut body = body.clone();
            rewrite_continue_increment(&mut body, &index, *span);
            Ok(Some(vec![
                Stmt::Let {
                    name: source.clone(),
                    mutable: false,
                    ty: Some(Type::Vec(Box::new(Type::Int))),
                    value: Some(iter.clone()),
                    span: *span,
                },
                Stmt::For {
                    pattern: Pattern::Ident(index.clone()),
                    iter: Expr::new(
                        E::Range {
                            start: Box::new(int_lit(0, *span)),
                            end: Box::new(method_call(&source, "len", *span)),
                            inclusive: false,
                        },
                        *span,
                    ),
                    body: {
                        let mut stmts = vec![Stmt::Let {
                            name: name.clone(),
                            mutable: false,
                            ty: None,
                            value: Some(index_expr(&source, &index, *span)),
                            span: *span,
                        }];
                        stmts.extend(body.stmts);
                        Block {
                            stmts,
                            tail: body.tail,
                            span: body.span,
                        }
                    },
                    span: *span,
                },
            ]))
        }
        Stmt::Expr(expr) if matches!(expr.kind, E::Match { .. }) => {
            let mut expr = expr.clone();
            control_expr(&mut expr)?;
            Ok(Some(vec![Stmt::Expr(expr)]))
        }
        _ => Ok(None),
    }
}

fn if_let_match(
    cond: &Expr,
    pattern: &Pattern,
    then: &Block,
    els: Option<&Stmt>,
    span: Span,
) -> Expr {
    let otherwise = match els {
        Some(Stmt::BlockStmt(block)) => Expr::new(E::Block(block.clone()), span),
        Some(stmt) => Expr::new(
            E::Block(Block {
                stmts: vec![stmt.clone()],
                tail: None,
                span,
            }),
            span,
        ),
        None => int_lit(0, span),
    };
    Expr::new(
        E::Match {
            scrutinee: Box::new(cond.clone()),
            arms: vec![
                mikasa_syntax::expr::MatchArm {
                    pattern: pattern.clone(),
                    guard: None,
                    body: Expr::new(E::Block(then.clone()), span),
                    span,
                },
                mikasa_syntax::expr::MatchArm {
                    pattern: if matches!(pattern, Pattern::TupleStruct { name, .. } if name == "Some")
                    {
                        Pattern::Ident("None".into())
                    } else {
                        Pattern::Wildcard
                    },
                    guard: None,
                    body: otherwise,
                    span,
                },
            ],
        },
        span,
    )
}

fn rewrite_continue_increment(block: &mut Block, index: &str, span: Span) {
    for stmt in &mut block.stmts {
        match stmt {
            Stmt::Continue { .. } => {
                *stmt = Stmt::BlockStmt(Block {
                    stmts: vec![
                        Stmt::Expr(Expr::new(
                            E::Assign {
                                target: Box::new(ident(index, span)),
                                op: AssignOp::Add,
                                value: Box::new(int_lit(1, span)),
                            },
                            span,
                        )),
                        Stmt::Continue { span },
                    ],
                    tail: None,
                    span,
                });
            }
            Stmt::If { then, els, .. } => {
                rewrite_continue_increment(then, index, span);
                if let Some(Stmt::BlockStmt(body)) = els.as_deref_mut() {
                    rewrite_continue_increment(body, index, span);
                }
            }
            Stmt::BlockStmt(body) => rewrite_continue_increment(body, index, span),
            _ => {}
        }
    }
}

fn control_walk(stmt: &mut Stmt) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => control_expr(value)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            control_expr(cond)?;
            control_block(then)?;
            if let Some(els) = els {
                control_walk(els)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            control_expr(cond)?;
            control_block(body)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            control_block(body)?;
        }
        Stmt::For { iter, body, .. } => {
            control_expr(iter)?;
            control_block(body)?;
        }
        Stmt::Guard { cond, els, .. } => {
            control_expr(cond)?;
            control_block(els)?;
        }
        _ => {}
    }
    Ok(())
}

fn control_expr(expr: &mut Expr) -> Check<()> {
    walk_expr_mut(expr, &mut control_expr)?;
    if let E::Match { scrutinee, arms } = &expr.kind {
        if arms.iter().all(|arm| scalar_pattern(&arm.pattern)) {
            *expr = scalar_match(scrutinee, arms, expr.span)?;
        }
    }
    Ok(())
}

fn scalar_pattern(pattern: &Pattern) -> bool {
    match pattern {
        Pattern::Wildcard | Pattern::Literal(_) | Pattern::Ident(_) => true,
        Pattern::Or(parts) => parts.iter().all(scalar_pattern),
        // `rust_forms` already rewrote the ones that stand for plain values.
        _ => false,
    }
}

fn scalar_match(
    scrutinee: &Expr,
    arms: &[mikasa_syntax::expr::MatchArm],
    span: Span,
) -> Check<Expr> {
    let temp = "__match_value";
    let mut choices = Vec::new();
    for arm in arms {
        let cond = pattern_cond(temp, &arm.pattern, arm.guard.as_ref(), span);
        let mut body_block = Block {
            stmts: Vec::new(),
            tail: Some(Box::new(arm.body.clone())),
            span: arm.span,
        };
        if let Pattern::Ident(name) = &arm.pattern {
            if name != "_" {
                body_block.stmts.push(Stmt::Let {
                    name: name.clone(),
                    mutable: false,
                    ty: None,
                    value: Some(ident(temp, span)),
                    span,
                });
            }
        }
        choices.push((cond, Expr::new(E::Block(body_block), arm.span)));
    }
    let Some((_, mut value)) = choices.pop() else {
        return Err(error(span, "empty match"));
    };
    while let Some((cond, body)) = choices.pop() {
        value = match cond {
            Some(cond) => Expr::new(
                E::Ternary {
                    cond: Box::new(cond),
                    then: Box::new(body),
                    els: Box::new(value),
                },
                span,
            ),
            None => body,
        };
    }
    Ok(Expr::new(
        E::Block(Block {
            stmts: vec![Stmt::Let {
                name: temp.into(),
                mutable: false,
                ty: None,
                value: Some(scrutinee.clone()),
                span,
            }],
            tail: Some(Box::new(value)),
            span,
        }),
        span,
    ))
}

fn pattern_cond(temp: &str, pattern: &Pattern, guard: Option<&Expr>, span: Span) -> Option<Expr> {
    let base = match pattern {
        Pattern::Wildcard => None,
        Pattern::Ident(name) if name == "_" => None,
        Pattern::Ident(_) => None,
        Pattern::Literal(literal) => Some(Expr::new(
            E::Binary {
                op: BinOp::Eq,
                lhs: Box::new(ident(temp, span)),
                rhs: Box::new(Expr::new(E::Literal(literal.clone()), span)),
            },
            span,
        )),
        Pattern::Or(parts) => {
            let mut cond = None;
            for part in parts {
                let next = pattern_cond(temp, part, None, span);
                cond = match (cond, next) {
                    (None, other) | (other, None) => other,
                    (Some(left), Some(right)) => Some(Expr::new(
                        E::Binary {
                            op: BinOp::Or,
                            lhs: Box::new(left),
                            rhs: Box::new(right),
                        },
                        span,
                    )),
                };
            }
            cond
        }
        _ => None,
    };
    match (base, guard) {
        (None, None) => None,
        (Some(cond), None) => Some(cond),
        (None, Some(guard)) => Some(guard.clone()),
        (Some(cond), Some(guard)) => Some(Expr::new(
            E::Binary {
                op: BinOp::And,
                lhs: Box::new(cond),
                rhs: Box::new(guard.clone()),
            },
            span,
        )),
    }
}

fn walk_expr(expr: &Expr, visit: &mut dyn FnMut(&Expr) -> Check<()>) -> Check<()> {
    match &expr.kind {
        E::Member { base, .. } => visit(base)?,
        E::Call { callee, args, .. } => {
            visit(callee)?;
            for arg in args {
                visit(arg)?;
            }
        }
        E::Unary { expr, .. } | E::Cast { expr, .. } | E::Try { expr } => visit(expr)?,
        E::Binary { lhs, rhs, .. }
        | E::Range {
            start: lhs,
            end: rhs,
            ..
        } => {
            visit(lhs)?;
            visit(rhs)?;
        }
        E::Assign { target, value, .. } => {
            visit(target)?;
            visit(value)?;
        }
        E::Ternary { cond, then, els }
        | E::If {
            cond,
            then,
            els: Some(els),
        } => {
            visit(cond)?;
            visit(then)?;
            visit(els)?;
        }
        E::If {
            cond,
            then,
            els: None,
        } => {
            visit(cond)?;
            visit(then)?;
        }
        E::NullCoalesce { lhs, rhs } => {
            visit(lhs)?;
            visit(rhs)?;
        }
        E::Array(items) | E::Tuple(items) => {
            for item in items {
                visit(item)?;
            }
        }
        E::StructLit { fields, spread, .. } => {
            for (_, value) in fields {
                visit(value)?;
            }
            if let Some(spread) = spread {
                visit(spread)?;
            }
        }
        E::Block(block) => {
            for stmt in &block.stmts {
                walk_stmt(stmt, visit)?;
            }
            if let Some(tail) = &block.tail {
                visit(tail)?;
            }
        }
        E::Match { scrutinee, arms } => {
            visit(scrutinee)?;
            for arm in arms {
                visit(&arm.body)?;
            }
        }
        E::Index { base, index } => {
            visit(base)?;
            visit(index)?;
        }
        E::Closure { body, .. } => visit(body)?,
        _ => {}
    }
    Ok(())
}

fn walk_stmt(stmt: &Stmt, visit: &mut dyn FnMut(&Expr) -> Check<()>) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => visit(value)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            visit(cond)?;
            for stmt in &then.stmts {
                walk_stmt(stmt, visit)?;
            }
            if let Some(els) = els {
                walk_stmt(els, visit)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            visit(cond)?;
            for stmt in &body.stmts {
                walk_stmt(stmt, visit)?;
            }
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            for stmt in &body.stmts {
                walk_stmt(stmt, visit)?;
            }
        }
        Stmt::For { iter, body, .. } => {
            visit(iter)?;
            for stmt in &body.stmts {
                walk_stmt(stmt, visit)?;
            }
        }
        Stmt::Guard { cond, els, .. } => {
            visit(cond)?;
            for stmt in &els.stmts {
                walk_stmt(stmt, visit)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn walk_expr_mut(
    expr: &mut Expr,
    visit: &mut dyn FnMut(&mut Expr) -> Check<()>,
) -> Check<()> {
    match &mut expr.kind {
        E::Member { base, .. } => visit(base)?,
        E::Call { callee, args, .. } => {
            visit(callee)?;
            for arg in args {
                visit(arg)?;
            }
        }
        E::Unary { expr, .. } | E::Cast { expr, .. } | E::Try { expr } => visit(expr)?,
        E::Binary { lhs, rhs, .. }
        | E::Range {
            start: lhs,
            end: rhs,
            ..
        } => {
            visit(lhs)?;
            visit(rhs)?;
        }
        E::Assign { target, value, .. } => {
            visit(target)?;
            visit(value)?;
        }
        E::Ternary { cond, then, els } => {
            visit(cond)?;
            visit(then)?;
            visit(els)?;
        }
        E::If { cond, then, els } => {
            visit(cond)?;
            visit(then)?;
            if let Some(els) = els {
                visit(els)?;
            }
        }
        E::NullCoalesce { lhs, rhs } => {
            visit(lhs)?;
            visit(rhs)?;
        }
        E::Array(items) | E::Tuple(items) => {
            for item in items {
                visit(item)?;
            }
        }
        E::StructLit { fields, spread, .. } => {
            for (_, value) in fields {
                visit(value)?;
            }
            if let Some(spread) = spread {
                visit(spread)?;
            }
        }
        E::Block(block) => {
            for stmt in &mut block.stmts {
                walk_stmt_mut(stmt, visit)?;
            }
            if let Some(tail) = &mut block.tail {
                visit(tail)?;
            }
        }
        E::Match { scrutinee, arms } => {
            visit(scrutinee)?;
            for arm in arms {
                visit(&mut arm.body)?;
            }
        }
        E::Index { base, index } => {
            visit(base)?;
            visit(index)?;
        }
        E::Closure { body, .. } => visit(body)?,
        E::Literal(Literal::Str(text)) => {
            for part in &mut text.parts {
                if let mikasa_syntax::expr::StrPart::Expr(inner) = part {
                    visit(inner)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn walk_stmt_mut(
    stmt: &mut Stmt,
    visit: &mut dyn FnMut(&mut Expr) -> Check<()>,
) -> Check<()> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => visit(value)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            visit(cond)?;
            for stmt in &mut then.stmts {
                walk_stmt_mut(stmt, visit)?;
            }
            if let Some(tail) = &mut then.tail {
                visit(tail)?;
            }
            if let Some(els) = els {
                walk_stmt_mut(els, visit)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            visit(cond)?;
            for stmt in &mut body.stmts {
                walk_stmt_mut(stmt, visit)?;
            }
            if let Some(tail) = &mut body.tail {
                visit(tail)?;
            }
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            for stmt in &mut body.stmts {
                walk_stmt_mut(stmt, visit)?;
            }
            if let Some(tail) = &mut body.tail {
                visit(tail)?;
            }
        }
        Stmt::For { iter, body, .. } => {
            visit(iter)?;
            for stmt in &mut body.stmts {
                walk_stmt_mut(stmt, visit)?;
            }
            if let Some(tail) = &mut body.tail {
                visit(tail)?;
            }
        }
        Stmt::Guard { cond, els, .. } => {
            visit(cond)?;
            for stmt in &mut els.stmts {
                walk_stmt_mut(stmt, visit)?;
            }
            if let Some(tail) = &mut els.tail {
                visit(tail)?;
            }
        }
        _ => {}
    }
    Ok(())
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

fn call(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(name, span)),
            args,
            turbofish: None,
        },
        span,
    )
}

fn method_call(owner: &str, method: &str, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(member(owner, method, span)),
            args: vec![],
            turbofish: None,
        },
        span,
    )
}

fn index_expr(owner: &str, index: &str, span: Span) -> Expr {
    Expr::new(
        E::Index {
            base: Box::new(ident(owner, span)),
            index: Box::new(ident(index, span)),
        },
        span,
    )
}

fn push_stmt(owner: &str, value: Expr, span: Span) -> Stmt {
    Stmt::Expr(Expr::new(
        E::Call {
            callee: Box::new(member(owner, "push", span)),
            args: vec![value],
            turbofish: None,
        },
        span,
    ))
}

fn int_lit(value: i64, span: Span) -> Expr {
    Expr::new(E::Literal(Literal::Int(value)), span)
}

/// Link named sync imports before checked lowering; private callee names cannot
/// be spelled by a source program. A worker must be a named static function.
pub(crate) fn link_sync(program: &mut Program, locked: bool) -> Check<bool> {
    use crate::native_sync as sync;
    use mikasa_syntax::program::ImportKind;
    let mut selected = HashSet::new();
    for item in &program.items {
        if let Item::Import { path, kind, .. } = item {
            if path.trim_matches(['\'', '"']) == "sync" && !matches!(kind, ImportKind::File) {
                if locked {
                    return Err(
                        "sync native imports are not supported by native source locks".into(),
                    );
                }
                if !sync::supported_import(kind) {
                    return Err(crate::rust_only_concurrency::diagnostic("sync"));
                }
                if let ImportKind::Items(names) = kind {
                    selected.extend(names.iter().cloned());
                }
            }
        }
    }
    if selected.is_empty() {
        return Ok(false);
    }
    if selected.contains("spawn_arc") && !selected.contains("Arc") {
        return Err("spawn_arc requires the Arc import from sync".into());
    }
    for item in &program.items {
        if let Item::Function { name, .. } = item {
            if selected.contains(name) {
                return Err(format!("sync: cannot shadow import `{name}`"));
            }
        }
    }
    fn rewrite(
        expr: &mut Expr,
        selected: &HashSet<String>,
        initializers: &mut HashSet<String>,
    ) -> Check<()> {
        if let E::Call {
            callee,
            args,
            turbofish,
        } = &mut expr.kind
        {
            if let E::Path { segments } = &callee.kind {
                if selected.contains("Arc") && segments.as_slice() == ["Arc", "new"] {
                    if args.len() != 1 || turbofish.is_some() {
                        return Err("native Arc::new requires one value and an explicit Arc<int>, Arc<bool>, Arc<str>, Arc<Vec<int>>, or Arc<Vec<bool>> binding".into());
                    }
                    callee.kind = E::Ident("<native typed Arc new>".into());
                }
            }
            if let E::Ident(name) = &callee.kind {
                if selected.contains(name) {
                    if turbofish.is_some() {
                        return Err("native sync does not accept generic call arguments".into());
                    }
                    let private = match name.as_str() {
                        "spawn" | "spawn_with" | "spawn_arc" | "once_call" => {
                            let expected = match name.as_str() {
                                "spawn" => 1,
                                "spawn_with" | "spawn_arc" => 2,
                                _ => 3,
                            };
                            if args.len() != expected {
                                return Err(format!("native {name} requires {expected} arguments including the named worker"));
                            }
                            let worker = args.pop().unwrap();
                            let E::Ident(worker) = worker.kind else {
                                return Err("native spawn_with requires a named worker".into());
                            };
                            match name.as_str() {
                                "spawn" => format!("{}{worker}>", sync::SPAWN_NOARG_PREFIX),
                                "spawn_with" => format!("{}{worker}>", sync::SPAWN_PREFIX),
                                "spawn_arc" => format!("<native sync spawn arc:{worker}>"),
                                _ => {
                                    initializers.insert(worker.clone());
                                    format!("<native sync once init:{worker}>")
                                }
                            }
                        }
                        _ => sync::raw_name(name)
                            .map(str::to_owned)
                            .unwrap_or_else(|| sync::library_name(name)),
                    };
                    callee.kind = E::Ident(private);
                }
            }
        }
        walk_expr_mut(expr, &mut |child| rewrite(child, selected, initializers))
    }
    let mut initializers = HashSet::new();
    program.items.retain(|item| !matches!(item, Item::Import {path, kind, ..} if path.trim_matches(['\'', '"']) == "sync" && !matches!(kind, ImportKind::File)));
    for item in &mut program.items {
        match item {
            Item::Function { body, .. } => {
                for stmt in &mut body.stmts {
                    walk_stmt_mut(stmt, &mut |expr| {
                        rewrite(expr, &selected, &mut initializers)
                    })?;
                }
                if let Some(tail) = &mut body.tail {
                    rewrite(tail, &selected, &mut initializers)?;
                }
            }
            Item::Stmt(stmt) => walk_stmt_mut(stmt, &mut |expr| {
                rewrite(expr, &selected, &mut initializers)
            })?,
            _ => {}
        }
    }
    if selected
        .iter()
        .any(|name| name != "spawn_with" && name != "spawn" && sync::raw_name(name).is_none())
    {
        let mut library =
            mikasa_syntax::program::parse_program(include_str!("../native_sync.mika"));
        if !library.errors.is_empty() {
            return Err(format!(
                "invalid trusted sync adapter: {:?}",
                library.errors
            ));
        }
        let mut symbols: HashSet<String> = library
            .items
            .iter()
            .filter_map(|item| {
                if let Item::Function { name, .. } = item {
                    Some(name.clone())
                } else {
                    None
                }
            })
            .collect();
        symbols.extend(
            [
                "sync_tid",
                "sync_fail",
                "sync_load",
                "sync_store",
                "sync_cas",
                "sync_text_load",
                "sync_text_store",
                "sync_vec_int_store",
                "sync_vec_bool_store",
                "sync_vec_len",
                "sync_vec_int_get",
                "sync_vec_bool_get",
                "sync_vec_drop",
                "yield_now",
            ]
            .into_iter()
            .map(str::to_owned),
        );
        let mut reachable = selected.clone();
        for (constructor, dependencies) in [
            (
                "mutex_guard",
                &[
                    "guard_mutex_get",
                    "guard_mutex_set",
                    "guard_mutex_release",
                    "guard_mutex_wait",
                ][..],
            ),
            (
                "rwlock_read_guard",
                &["guard_read_get", "guard_read_release"][..],
            ),
            (
                "rwlock_write_guard",
                &["guard_write_get", "guard_write_set", "guard_write_release"][..],
            ),
            (
                "Arc",
                &[
                    "typed_arc_new_int",
                    "typed_arc_new_bool",
                    "typed_arc_new_str",
                    "typed_arc_get_int",
                    "typed_arc_get_bool",
                    "typed_arc_get_str",
                    "typed_arc_new_vec_int",
                    "typed_arc_new_vec_bool",
                    "typed_arc_vec_int_len",
                    "typed_arc_vec_bool_len",
                    "typed_arc_vec_int_get",
                    "typed_arc_vec_bool_get",
                    "typed_arc_clone",
                    "typed_arc_drop",
                ][..],
            ),
        ] {
            if selected.contains(constructor) {
                reachable.extend(dependencies.iter().map(|name| (*name).to_owned()));
            }
        }
        if !initializers.is_empty() {
            reachable.extend(
                ["once_begin", "once_finish", "once_get"]
                    .into_iter()
                    .map(str::to_owned),
            );
        }
        fn dependencies(expr: &mut Expr, names: &mut HashSet<String>) -> Check<()> {
            if let E::Call { callee, .. } = &expr.kind {
                if let E::Ident(name) = &callee.kind {
                    names.insert(name.clone());
                }
            }
            walk_expr_mut(expr, &mut |child| dependencies(child, names))
        }
        loop {
            let before = reachable.len();
            for item in &mut library.items {
                if let Item::Function { name, body, .. } = item {
                    if reachable.contains(name) {
                        for stmt in &mut body.stmts {
                            walk_stmt_mut(stmt, &mut |expr| dependencies(expr, &mut reachable))?;
                        }
                        if let Some(tail) = &mut body.tail {
                            dependencies(tail, &mut reachable)?;
                        }
                    }
                }
            }
            if before == reachable.len() {
                break;
            }
        }
        library
            .items
            .retain(|item| matches!(item,Item::Function{name,..} if reachable.contains(name)));
        let mut unused_initializers = HashSet::new();
        for item in &mut library.items {
            let Item::Function { name, body, .. } = item else {
                return Err("invalid trusted sync item".into());
            };
            *name = sync::library_name(name);
            for stmt in &mut body.stmts {
                walk_stmt_mut(stmt, &mut |expr| {
                    rewrite(expr, &symbols, &mut unused_initializers)
                })?;
            }
            if let Some(tail) = &mut body.tail {
                rewrite(tail, &symbols, &mut unused_initializers)?;
            }
        }
        program.items.extend(library.items);
        let mut initializers: Vec<_> = initializers.into_iter().collect();
        initializers.sort();
        for worker in initializers {
            let mut wrapper = mikasa_syntax::program::parse_program("func int once_wrapper(slot: int, input: int) { if once_begin(slot) { value = worker_placeholder(input); once_finish(slot, value); return value }; return once_get(slot) }");
            if !wrapper.errors.is_empty() {
                return Err(format!("invalid native once wrapper: {:?}", wrapper.errors));
            }
            let Item::Function { name, body, .. } = &mut wrapper.items[0] else {
                return Err("invalid native once wrapper".into());
            };
            *name = format!("<native sync once init:{worker}>");
            fn rename_worker(expr: &mut Expr, worker: &str) -> Check<()> {
                if let E::Ident(name) = &mut expr.kind {
                    if name == "worker_placeholder" {
                        *name = worker.to_owned();
                    }
                }
                walk_expr_mut(expr, &mut |child| rename_worker(child, worker))
            }
            for stmt in &mut body.stmts {
                walk_stmt_mut(stmt, &mut |expr| {
                    rewrite(expr, &symbols, &mut unused_initializers)
                })?;
                walk_stmt_mut(stmt, &mut |expr| rename_worker(expr, &worker))?;
            }
            if let Some(tail) = &mut body.tail {
                rewrite(tail, &symbols, &mut unused_initializers)?;
                rename_worker(tail, &worker)?;
            }
            program.items.extend(wrapper.items);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod method_receiver_tests {
    use super::*;
    #[test]
    fn closure_shadow_does_not_inherit_nominal_receiver() {
        let span = Span::default();
        let returns = HashMap::new();
        let fields = HashMap::new();
        let mut ctx = MethodContext {
            returns: &returns,
            fields: &fields,
            locals: HashMap::from([("item".to_string(), Type::Named("Buffer".into(), vec![]))]),
        };
        let mut methods = MethodTable::default();
        methods.insert("Buffer", "get", false, false);
        let member = Expr::new(
            E::Member {
                base: Box::new(ident("item", span)),
                field: "get".into(),
                optional: false,
            },
            span,
        );
        let call = Expr::new(
            E::Call {
                callee: Box::new(member),
                args: vec![],
                turbofish: None,
            },
            span,
        );
        let mut outer = call.clone();
        rewrite_method_expr(&mut outer, &methods, &mut ctx).unwrap();
        assert!(
            matches!(outer.kind,E::Call{callee,..} if matches!(callee.kind,E::Ident(ref n) if n=="Buffer_get"))
        );
        let mut closure = Expr::new(
            E::Closure {
                params: vec!["item".into()],
                body: Box::new(call),
            },
            span,
        );
        rewrite_method_expr(&mut closure, &methods, &mut ctx).unwrap();
        assert!(
            matches!(closure.kind,E::Closure{body,..} if matches!(&body.kind,E::Call{callee,..} if matches!(&callee.kind,E::Member{..})))
        );
        assert_eq!(ctx.owner(&ident("item", span)).as_deref(), Some("Buffer"));
    }
}
