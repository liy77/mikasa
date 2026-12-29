//! Bindings visible at a cursor position, including the bare `name = value`
//! form that the declaration outline does not record.

use mikasa_syntax::{
    ast::{AstNode, Span},
    expr::{AssignOp, BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, Type, UnOp},
    program::{ClassMember, Item, Param, Program},
};

#[derive(Debug, Clone)]
pub struct Local {
    pub name: String,
    pub ty: Option<String>,
    pub span: Span,
    pub kind: LocalKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalKind {
    Parameter,
    Mutable,
    Binding,
}

/// Callables the inference can ask for a return type.
pub trait Types {
    fn function(&self, name: &str) -> Option<String>;
    fn method(&self, owner: &str, method: &str) -> Option<String>;
    fn field(&self, owner: &str, field: &str) -> Option<String>;
    fn is_type(&self, name: &str) -> bool;
}

pub fn declaration_type(nodes: &[AstNode], name: &str) -> Option<String> {
    nodes.iter().find_map(|node| match node {
        AstNode::Function {
            name: found,
            return_type,
            ..
        } if found == name => return_type.clone(),
        _ => None,
    })
}

fn type_text(ty: &Type) -> Option<String> {
    Some(match ty {
        Type::Int => "int".into(),
        Type::Float => "float".into(),
        Type::Float32 => "f32".into(),
        Type::Bool => "bool".into(),
        Type::Str => "&str".into(),
        Type::Unit => "void".into(),
        Type::Named(name, args) if args.is_empty() => name.clone(),
        Type::Named(name, args) => {
            let args: Vec<_> = args
                .iter()
                .map(|a| type_text(a).unwrap_or_else(|| "_".into()))
                .collect();
            format!("{name}<{}>", args.join(", "))
        }
        Type::Option(inner) => {
            format!("Option<{}>", type_text(inner).unwrap_or_else(|| "_".into()))
        }
        Type::Vec(inner) => format!("Vec<{}>", type_text(inner).unwrap_or_else(|| "_".into())),
        Type::Fn(..) | Type::Unknown => return None,
    })
}

pub fn bare(ty: &str) -> &str {
    let mut ty = ty.trim();
    loop {
        let next = ty
            .trim_start_matches('&')
            .trim_start_matches('*')
            .trim_start();
        let next = next.strip_prefix("mut ").unwrap_or(next).trim_start();
        if next == ty {
            break;
        }
        ty = next;
    }
    if ty.starts_with('[') {
        return "Slice";
    }
    ty.split('<').next().unwrap_or(ty).trim()
}

fn inner(ty: &str) -> Option<String> {
    let ty = ty.trim_start_matches(['&', '*']).trim();
    let ty = ty.strip_prefix("mut ").unwrap_or(ty);
    if let Some(slice) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        return Some(slice.split(';').next()?.trim().to_owned());
    }
    let open = ty.find('<')?;
    let close = ty.rfind('>')?;
    Some(ty.get(open + 1..close)?.trim().to_owned())
}

fn usable(ty: String) -> Option<String> {
    (!ty.is_empty() && bare(&ty) != "void").then_some(ty)
}

struct Scope<'a> {
    types: &'a dyn Types,
    at: u32,
    visible: Vec<Local>,
}

impl Scope<'_> {
    fn find(&self, name: &str) -> Option<&Local> {
        self.visible.iter().rev().find(|l| l.name == name)
    }

    fn bind(&mut self, name: &str, ty: Option<String>, span: Span, kind: LocalKind) {
        if name.is_empty() || name.starts_with('_') {
            return;
        }
        self.visible.push(Local {
            name: name.into(),
            ty: ty.and_then(usable),
            span,
            kind,
        });
    }

    fn pattern(&mut self, pattern: &Pattern, ty: Option<String>, span: Span) {
        match pattern {
            Pattern::Ident(name) if !name.starts_with(char::is_uppercase) => {
                self.bind(name, ty, span, LocalKind::Binding)
            }
            Pattern::Bind(name, rest) => {
                self.bind(name, ty.clone(), span, LocalKind::Binding);
                self.pattern(rest, ty, span);
            }
            Pattern::Tuple(items) => {
                for item in items {
                    self.pattern(item, None, span);
                }
            }
            Pattern::TupleStruct { elems, .. } => {
                let one = elems.len() == 1;
                for elem in elems {
                    let elem_ty = if one {
                        ty.as_deref().and_then(inner)
                    } else {
                        None
                    };
                    self.pattern(elem, elem_ty, span);
                }
            }
            Pattern::Or(items) => {
                if let Some(first) = items.first() {
                    self.pattern(first, ty, span);
                }
            }
            Pattern::Fields { fields, .. } => {
                for (_, field) in fields {
                    self.pattern(field, None, span);
                }
            }
            _ => {}
        }
    }

    fn infer(&self, expr: &Expr) -> Option<String> {
        match &expr.kind {
            ExprKind::Literal(Literal::Int(_)) => Some("int".into()),
            ExprKind::Literal(Literal::Float(_)) => Some("float".into()),
            ExprKind::Literal(Literal::Bool(_)) => Some("bool".into()),
            ExprKind::Literal(Literal::Str(_)) => Some("String".into()),
            ExprKind::Array(items) => Some(
                items
                    .first()
                    .and_then(|e| self.infer(e))
                    .map_or_else(|| "Vec".into(), |t| format!("Vec<{t}>")),
            ),
            ExprKind::Ident(name) => match self.find(name) {
                Some(local) => local.ty.clone(),
                None if name == "None" => Some("Option".into()),
                None => None,
            },
            ExprKind::StructLit { name, .. } => Some(name.clone()),
            ExprKind::Cast { ty, .. } => type_text(ty),
            ExprKind::Unary { op, expr } => match op {
                UnOp::Not => Some("bool".into()),
                UnOp::Ref => self.infer(expr).map(|t| format!("&{t}")),
                UnOp::RefMut => self.infer(expr).map(|t| format!("&mut {t}")),
                _ => self.infer(expr),
            },
            ExprKind::Binary { op, lhs, .. } => match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or => Some("bool".into()),
                _ => self.infer(lhs),
            },
            ExprKind::Ternary { then, .. } => self.infer(then),
            ExprKind::NullCoalesce { rhs, .. } => self.infer(rhs),
            ExprKind::Try { expr } => self.infer(expr).and_then(|t| {
                inner(&t).map(|i| i.split(',').next().unwrap_or(&i).trim().to_owned())
            }),
            ExprKind::Index { base, index } => {
                let ty = self.infer(base)?;
                if matches!(index.kind, ExprKind::Range { .. }) {
                    Some(ty)
                } else {
                    inner(&ty)
                }
            }
            ExprKind::Member { base, field, .. } => {
                let owner = self.infer(base)?;
                self.types.field(bare(&owner), field)
            }
            ExprKind::Block(block) => block.tail.as_ref().and_then(|t| self.infer(t)),
            ExprKind::If { then, .. } => self.infer(then),
            ExprKind::Match { arms, .. } => arms.first().and_then(|a| self.infer(&a.body)),
            ExprKind::Call { callee, args, .. } => match &callee.kind {
                ExprKind::Ident(name) => match name.as_str() {
                    "Some" => Some(
                        args.first()
                            .and_then(|a| self.infer(a))
                            .map_or_else(|| "Option".into(), |t| format!("Option<{t}>")),
                    ),
                    "Ok" | "Err" => Some("Result".into()),
                    _ => self
                        .types
                        .function(name)
                        .or_else(|| self.types.is_type(name).then(|| name.clone())),
                },
                ExprKind::Path { segments } => {
                    let [owner, method] = segments.as_slice() else {
                        return None;
                    };
                    match (owner.as_str(), method.as_str()) {
                        ("Vec", "new" | "with_capacity") => Some("Vec".into()),
                        ("String", "new" | "from" | "with_capacity") => Some("String".into()),
                        ("HashMap" | "HashSet", "new") => Some(owner.clone()),
                        _ => self
                            .types
                            .method(owner, method)
                            .or_else(|| (method == "new").then(|| owner.clone())),
                    }
                }
                ExprKind::Member { base, field, .. } => {
                    let owner = self.infer(base)?;
                    let receiver = bare(&owner);
                    match field.as_str() {
                        "clone" if self.types.method(receiver, field).is_none() => Some(owner),
                        "unwrap" | "expect" if matches!(receiver, "Option" | "Result") => {
                            inner(&owner)
                                .map(|i| i.split(',').next().unwrap_or(&i).trim().to_owned())
                        }
                        "unwrap_or" if matches!(receiver, "Option" | "Result") => {
                            args.first().and_then(|a| self.infer(a))
                        }
                        _ => self.types.method(receiver, field),
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            if stmt.span().start > self.at {
                return;
            }
            self.stmt(stmt);
        }
        if let Some(tail) = &block.tail {
            self.expr(tail);
        }
    }

    fn inside(&self, span: Span) -> bool {
        span.start <= self.at && self.at <= span.end
    }

    fn nested(&mut self, block: &Block, pattern: Option<(&Pattern, Option<String>, Span)>) {
        if !self.inside(block.span) {
            return;
        }
        if let Some((pattern, ty, span)) = pattern {
            self.pattern(pattern, ty, span);
        }
        self.block(block);
    }

    fn expr(&mut self, expr: &Expr) {
        if !self.inside(expr.span) {
            return;
        }
        match &expr.kind {
            ExprKind::Block(block) => self.block(block),
            ExprKind::Match { scrutinee, arms } => {
                if let Some(arm) = arms.iter().find(|a| self.inside(a.span)) {
                    let ty = self.infer(scrutinee);
                    self.pattern(&arm.pattern, ty, arm.span);
                    self.expr(&arm.body);
                }
            }
            ExprKind::If { then, els, .. } => {
                self.expr(then);
                if let Some(els) = els {
                    self.expr(els);
                }
            }
            ExprKind::Closure { params, body } if self.inside(body.span) => {
                for p in params {
                    self.bind(p, None, expr.span, LocalKind::Parameter);
                }
                self.expr(body);
            }
            ExprKind::Call { callee, args, .. } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::Member { base, .. } => self.expr(base),
            ExprKind::Assign { value, .. } => self.expr(value),
            _ => {}
        }
    }

    fn assign(&mut self, name: &str, ty: Option<String>, span: Span) {
        if let Some(existing) = self.visible.iter_mut().rev().find(|l| l.name == name) {
            if existing.ty.is_none() {
                existing.ty = ty.and_then(usable);
            }
            return;
        }
        self.bind(name, ty, span, LocalKind::Binding);
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                if let Some(value) = value {
                    if self.inside(value.span) && value.span.end > value.span.start {
                        let before = self.visible.len();
                        self.expr(value);
                        if self.visible.len() > before {
                            return;
                        }
                    }
                }
                let inferred = ty
                    .as_ref()
                    .and_then(type_text)
                    .or_else(|| value.as_ref().and_then(|v| self.infer(v)));
                if *mutable {
                    self.bind(name, inferred, *span, LocalKind::Mutable);
                } else if ty.is_some() {
                    self.bind(name, inferred, *span, LocalKind::Binding);
                } else {
                    self.assign(name, inferred, *span);
                }
            }
            Stmt::Expr(expr) => {
                if let ExprKind::Assign { target, op, value } = &expr.kind {
                    if let (ExprKind::Ident(name), AssignOp::Plain) = (&target.kind, op) {
                        let inferred = self.infer(value);
                        self.assign(name, inferred, target.span);
                        return;
                    }
                }
                self.expr(expr);
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                let bound = let_pattern
                    .as_ref()
                    .map(|p| (p, self.infer(cond), cond.span));
                self.nested(then, bound);
                if let Some(els) = els {
                    if self.inside(els.span()) {
                        self.stmt(els);
                    }
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                let bound = let_pattern
                    .as_ref()
                    .map(|p| (p, self.infer(cond), cond.span));
                self.nested(body, bound);
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                let elem = match &iter.kind {
                    ExprKind::Range { .. } => Some("int".into()),
                    _ => self.infer(iter).and_then(|t| inner(&t)),
                };
                self.nested(body, Some((pattern, elem, iter.span)));
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                if self.inside(els.span) {
                    self.block(els);
                } else if let Some(pattern) = let_pattern {
                    let ty = self.infer(cond);
                    self.pattern(pattern, ty, cond.span);
                }
            }
            Stmt::Loop { body, .. } | Stmt::Unsafe { body, .. } | Stmt::Defer { body, .. } => {
                self.nested(body, None)
            }
            Stmt::BlockStmt(body) => self.nested(body, None),
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(value) = value {
                    self.expr(value);
                }
            }
            _ => {}
        }
    }

    fn function(&mut self, params: &[Param], body: &Block) {
        for p in params {
            self.bind(
                &p.name,
                p.ty.as_ref().and_then(type_text),
                p.span,
                LocalKind::Parameter,
            );
        }
        self.block(body);
    }

    fn item(&mut self, item: &Item) -> bool {
        match item {
            Item::Function { params, body, .. } | Item::GenericFunction { params, body, .. }
                if self.inside(body.span) =>
            {
                self.function(params, body);
                true
            }
            Item::Test { body, seed, .. } if self.inside(body.span) => {
                if let Some(seed) = seed {
                    self.bind(seed, Some("int".into()), body.span, LocalKind::Parameter);
                }
                self.block(body);
                true
            }
            Item::Class { members, name, .. } => {
                for member in members {
                    match member {
                        ClassMember::Method { params, body, .. }
                        | ClassMember::Constructor { params, body, .. }
                            if self.inside(body.span) =>
                        {
                            self.bind("self", Some(name.clone()), body.span, LocalKind::Binding);
                            self.function(params, body);
                            return true;
                        }
                        _ => {}
                    }
                }
                false
            }
            Item::Impl { items, .. } | Item::Trait { items, .. } => {
                items.iter().any(|i| self.item(i))
            }
            _ => false,
        }
    }
}

/// Locals of one declaration parsed separately, shifted back by `offset`.
pub fn visible_in(program: &Program, types: &dyn Types, offset: u32, at: u32) -> Vec<Local> {
    let mut found = visible(program, types, at.saturating_sub(offset));
    for local in &mut found {
        local.span = Span::new(local.span.start + offset, local.span.end + offset);
    }
    found
}

/// Locals in scope at byte `at`, innermost last.
pub fn visible(program: &Program, types: &dyn Types, at: u32) -> Vec<Local> {
    let mut scope = Scope {
        types,
        at,
        visible: Vec::new(),
    };
    for item in &program.items {
        if let Item::Stmt(stmt) = item {
            if stmt.span().start <= at {
                scope.stmt(stmt);
            }
        } else if scope.item(item) {
            break;
        }
    }
    let mut out: Vec<Local> = Vec::new();
    for local in scope.visible {
        out.retain(|l| l.name != local.name);
        out.push(local);
    }
    out
}
