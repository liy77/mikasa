//! Lightweight semantic hints for the LSP / tooling.
//!
//! Not a full type checker — tracks local bindings and identifier uses so we
//! can warn about unused and undefined names. Intentionally lenient: methods,
//! fields, and unknown external symbols are ignored rather than spammed.

use crate::ast::Span;
use crate::config::{
    system_abi_id_for_target, system_export_targets, system_method_predicate,
    system_method_targets, system_method_unsupported, ConfigTarget,
};
use crate::expr::{BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, UnOp};
use crate::program::{ClassMember, ImportKind, Item, Program};
use std::collections::{HashMap, HashSet};

/// Severity of an analysis diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Hint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisDiagnostic {
    pub span: Span,
    pub message: String,
    pub severity: Severity,
}

/// Walk a [`Program`] and return unused / undefined local diagnostics.
pub fn analyze_program(prog: &Program) -> Vec<AnalysisDiagnostic> {
    analyze_program_inner(prog, None)
}

/// Advisory target-specific diagnostics for resolved named system calls.
/// This is not a proof of arbitrary runtime guards or a full type checker.
pub fn analyze_program_for_target(
    prog: &Program,
    target: ConfigTarget<'_>,
) -> Vec<AnalysisDiagnostic> {
    let system = SystemContext::new(prog, target);
    analyze_program_inner(prog, Some(&system))
}

fn analyze_program_inner(
    prog: &Program,
    system: Option<&SystemContext>,
) -> Vec<AnalysisDiagnostic> {
    let mut out = Vec::new();
    let mut globals = HashSet::new();
    seed_globals(prog, &mut globals);

    for item in &prog.items {
        match item {
            Item::Function { params, body, .. } | Item::GenericFunction { params, body, .. } => {
                analyze_fn(params, body, &globals, &mut out, system);
            }
            Item::Class { members, .. } => {
                for m in members {
                    match m {
                        ClassMember::Method { params, body, .. }
                        | ClassMember::Constructor { params, body, .. } => {
                            analyze_fn(params, body, &globals, &mut out, system);
                        }
                        ClassMember::Field(_) => {}
                    }
                }
            }
            Item::Impl { items, .. } => {
                for nested in items {
                    if let Item::Function { params, body, .. } = nested {
                        analyze_fn(params, body, &globals, &mut out, system);
                    }
                }
            }
            Item::Test { seed, body, .. } => {
                let mut scope = Scope::new(system);
                if let Some(seed) = seed {
                    scope.bind(seed.clone(), body.span, false);
                }
                for stmt in &body.stmts {
                    walk_stmt(stmt, &mut scope, &globals, &mut out);
                }
                if let Some(tail) = &body.tail {
                    walk_expr(tail, &mut scope, &globals, &mut out);
                }
                scope.flush_unused(&mut out);
            }
            Item::Stmt(stmt) => {
                let mut scope = Scope::new(system);
                walk_stmt(stmt, &mut scope, &globals, &mut out);
                scope.flush_unused(&mut out);
            }
            _ => {}
        }
    }
    out
}

fn seed_globals(prog: &Program, globals: &mut HashSet<String>) {
    for b in [
        "println",
        "print",
        "eprintln",
        "eprint",
        "dbg",
        "panic",
        "unreachable",
        "Some",
        "None",
        "Ok",
        "Err",
        "vec",
        "format",
        "assert",
        "true",
        "false",
    ] {
        globals.insert(b.into());
    }
    for item in &prog.items {
        match item {
            Item::Function { name, .. }
            | Item::GenericFunction { name, .. }
            | Item::TypeAlias { name, .. }
            | Item::Const { name, .. }
            | Item::Struct { name, .. }
            | Item::Class { name, .. }
            | Item::Enum { name, .. }
            | Item::Trait { name, .. } => {
                globals.insert(name.clone());
            }
            Item::InvariantStruct(spec) => {
                globals.insert(spec.name.clone());
            }
            Item::Import { kind, path, .. } => match kind {
                ImportKind::Items(items) => {
                    for i in items {
                        globals.insert(i.clone());
                    }
                }
                ImportKind::AliasedItems(bindings) => {
                    globals.extend(bindings.iter().map(|b| b.local().to_owned()));
                }
                ImportKind::Alias(a) => {
                    globals.insert(a.clone());
                }
                ImportKind::Glob => {
                    if let Some(lib) = crate::builtin_catalog::get(path) {
                        globals.extend(lib.symbols.keys().cloned());
                    }
                }
                ImportKind::File => {}
            },
            Item::Impl { .. } | Item::Stmt(_) | Item::Test { .. } => {}
        }
    }
}

fn analyze_fn(
    params: &[crate::program::Param],
    body: &Block,
    globals: &HashSet<String>,
    out: &mut Vec<AnalysisDiagnostic>,
    system: Option<&SystemContext>,
) {
    let mut scope = Scope::new(system);
    for p in params {
        if p.name != "self" && p.name != "_" {
            scope.bind(p.name.clone(), p.span, p.name.starts_with('_'));
        }
    }
    walk_block(body, &mut scope, globals, out);
    scope.flush_unused(out);
}

/// Only explicitly named imports are resolved here. Ambiguous names are
/// omitted, including conflicting declarations and duplicate imports.
/// Locally shadowed bindings are checked by the existing Scope walker.
struct SystemContext {
    os: String,
    abi: Option<i64>,
    names: HashMap<String, String>,
}

impl SystemContext {
    fn new(prog: &Program, target: ConfigTarget<'_>) -> Self {
        let mut names = HashMap::new();
        let mut seen = HashSet::new();
        let mut duplicates = HashSet::new();
        let mut record = |local: &str, export: Option<&str>| {
            if !seen.insert(local.to_owned()) {
                duplicates.insert(local.to_owned());
            }
            if let Some(export) = export {
                names.insert(local.to_owned(), export.to_owned());
            }
        };
        for item in &prog.items {
            match item {
                Item::Import { path, kind, .. } => {
                    let system =
                        crate::builtin_imports::bundled_module(path) == Some("native_system");
                    match kind {
                        ImportKind::Items(items) => {
                            for name in items {
                                record(name, system.then_some(name.as_str()));
                            }
                        }
                        ImportKind::AliasedItems(items) => {
                            for binding in items {
                                record(binding.local(), system.then_some(binding.name.as_str()));
                            }
                        }
                        ImportKind::Alias(name) => record(name, None),
                        // A glob doesn't supply a proven explicit binding.
                        ImportKind::Glob | ImportKind::File => {}
                    }
                }
                Item::Function { name, .. }
                | Item::GenericFunction { name, .. }
                | Item::TypeAlias { name, .. }
                | Item::Const { name, .. }
                | Item::Class { name, .. }
                | Item::Struct { name, .. }
                | Item::Enum { name, .. }
                | Item::Trait { name, .. } => record(name, None),
                Item::InvariantStruct(spec) => record(&spec.name, None),
                Item::Stmt(Stmt::Let { name, .. }) => record(name, None),
                _ => {}
            }
        }
        names.retain(|name, _| !duplicates.contains(name));
        Self {
            os: target.os.to_owned(),
            // Only actual Astra service profiles promise ABI-id semantics.
            abi: if matches!(target.backend, "vm" | "native" | "jit") {
                system_abi_id_for_target(target.os)
            } else {
                None
            },
            names,
        }
    }
}

struct Binding {
    span: Span,
    used: bool,
}

struct Scope<'a> {
    frames: Vec<HashMap<String, Binding>>,
    system: Option<&'a SystemContext>,
    // An ABI-id predicate can prove one immediate branch unreachable for
    // the selected target. Ordinary diagnostics still run inside it.
    inactive_system_branch: bool,
}

impl<'a> Scope<'a> {
    fn new(system: Option<&'a SystemContext>) -> Self {
        Self {
            frames: vec![HashMap::new()],
            system,
            inactive_system_branch: false,
        }
    }

    fn system_export(&self, callee: &Expr) -> Option<&str> {
        let ExprKind::Ident(name) = &callee.kind else {
            return None;
        };
        if self.is_bound(name) {
            return None;
        }
        self.system?.names.get(name).map(String::as_str)
    }

    fn system_method<'b>(&'b self, callee: &'b Expr) -> Option<(&'b str, &'b str)> {
        let ExprKind::Path { segments } = &callee.kind else {
            return None;
        };
        let [local, method] = segments.as_slice() else {
            return None;
        };
        if self.is_bound(local) {
            return None;
        }
        let class = self.system?.names.get(local)?;
        // Return method name with the lifetime of callee below, but the
        // class name belongs to the immutable resolved import map.
        // Both are only used within the current traversal call.
        Some((class, method))
    }

    fn abi_guard(&self, cond: &Expr) -> Option<bool> {
        if let ExprKind::Unary {
            op: UnOp::Not,
            expr,
        } = &cond.kind
        {
            return self.abi_guard(expr).map(|value| !value);
        }
        if let ExprKind::Call {
            callee,
            args,
            turbofish,
        } = &cond.kind
        {
            if args.is_empty() && turbofish.is_none() {
                let (class, method) = self.system_method(callee)?;
                return Some(self.system?.abi? == system_method_predicate(class, method)?);
            }
            return None;
        }
        let ExprKind::Binary { op, lhs, rhs } = &cond.kind else {
            return None;
        };
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return None;
        }
        let is_abi = |expr: &Expr| {
            let ExprKind::Call {
                callee,
                args,
                turbofish,
            } = &expr.kind
            else {
                return false;
            };
            args.is_empty()
                && turbofish.is_none()
                && (self.system_export(callee) == Some("system_abi_id")
                    || self.system_method(callee) == Some(("System", "abi_id")))
        };
        let id = match (&lhs.kind, &rhs.kind) {
            (_, ExprKind::Literal(Literal::Int(id))) if is_abi(lhs) => *id,
            (ExprKind::Literal(Literal::Int(id)), _) if is_abi(rhs) => *id,
            _ => return None,
        };
        let eq = self.system?.abi? == id;
        Some(if *op == BinOp::Eq { eq } else { !eq })
    }

    fn check_system_call(&self, callee: &Expr, out: &mut Vec<AnalysisDiagnostic>) {
        if self.inactive_system_branch {
            return;
        }
        let (name, targets, unsupported) = if let Some(export) = self.system_export(callee) {
            let Some(targets) = system_export_targets(export) else {
                return;
            };
            (export.to_owned(), targets, "Unsupported (-11)")
        } else if let Some((class, method)) = self.system_method(callee) {
            let Some(targets) = system_method_targets(class, method) else {
                return;
            };
            (
                format!("{class}::{method}"),
                targets,
                system_method_unsupported(class, method),
            )
        } else {
            return;
        };
        let os = &self.system.expect("resolved system export").os;
        if !targets.contains(&os.as_str()) {
            out.push(AnalysisDiagnostic {
                span: callee.span,
                message: format!("`{name}` is supported on {}; selected target is {os}. If reached, this call returns {unsupported}. Use #[config] or a runtime ABI check.", targets.join(", ")),
                severity: Severity::Warning,
            });
        }
    }

    fn push(&mut self) {
        self.frames.push(HashMap::new());
    }

    fn pop(&mut self) -> HashMap<String, Binding> {
        self.frames.pop().unwrap_or_default()
    }

    fn bind(&mut self, name: String, span: Span, already_used: bool) {
        if let Some(frame) = self.frames.last_mut() {
            frame.insert(
                name,
                Binding {
                    span,
                    used: already_used,
                },
            );
        }
    }

    fn mark_used(&mut self, name: &str) {
        for frame in self.frames.iter_mut().rev() {
            if let Some(b) = frame.get_mut(name) {
                b.used = true;
                return;
            }
        }
    }

    fn is_bound(&self, name: &str) -> bool {
        self.frames.iter().rev().any(|f| f.contains_key(name))
    }

    fn flush_unused(&self, out: &mut Vec<AnalysisDiagnostic>) {
        for frame in &self.frames {
            for (name, b) in frame {
                if !b.used && !name.starts_with('_') {
                    out.push(AnalysisDiagnostic {
                        span: b.span,
                        message: format!("unused variable `{name}`"),
                        severity: Severity::Hint,
                    });
                }
            }
        }
    }
}

fn walk_block(
    block: &Block,
    scope: &mut Scope,
    globals: &HashSet<String>,
    out: &mut Vec<AnalysisDiagnostic>,
) {
    scope.push();
    for stmt in &block.stmts {
        walk_stmt(stmt, scope, globals, out);
    }
    if let Some(tail) = &block.tail {
        walk_expr(tail, scope, globals, out);
    }
    let frame = scope.pop();
    for (name, b) in frame {
        if !b.used && !name.starts_with('_') {
            out.push(AnalysisDiagnostic {
                span: b.span,
                message: format!("unused variable `{name}`"),
                severity: Severity::Hint,
            });
        }
    }
}

fn walk_stmt(
    stmt: &Stmt,
    scope: &mut Scope,
    globals: &HashSet<String>,
    out: &mut Vec<AnalysisDiagnostic>,
) {
    match stmt {
        Stmt::Let {
            name,
            value,
            span,
            mutable,
            ty,
        } => {
            if let Some(v) = value {
                walk_expr(v, scope, globals, out);
            }
            // A bare `name = value` for an existing binding reassigns it.
            if !*mutable && ty.is_none() && value.is_some() && scope.is_bound(name) {
                scope.mark_used(name);
                return;
            }
            if name != "_" {
                scope.bind(name.clone(), *span, name.starts_with('_'));
            }
        }
        Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
            if let Some(v) = value {
                walk_expr(v, scope, globals, out);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
        Stmt::IncDec { target, .. } => walk_expr(target, scope, globals, out),
        Stmt::If {
            cond,
            let_pattern,
            then,
            els,
            ..
        } => {
            walk_expr(cond, scope, globals, out);
            if let Some(pat) = let_pattern {
                bind_pattern(pat, scope, cond.span);
            }
            let previous = scope.inactive_system_branch;
            let known = if let_pattern.is_none() {
                scope.abi_guard(cond)
            } else {
                None
            };
            scope.inactive_system_branch = previous || known == Some(false);
            walk_block(then, scope, globals, out);
            scope.inactive_system_branch = previous || known == Some(true);
            if let Some(e) = els {
                walk_stmt(e, scope, globals, out);
            }
            scope.inactive_system_branch = previous;
        }
        Stmt::While {
            cond,
            let_pattern,
            body,
            ..
        } => {
            walk_expr(cond, scope, globals, out);
            if let Some(pat) = let_pattern {
                bind_pattern(pat, scope, cond.span);
            }
            walk_block(body, scope, globals, out);
        }
        Stmt::Loop { body, .. } | Stmt::Unsafe { body, .. } | Stmt::Defer { body, .. } => {
            walk_block(body, scope, globals, out);
        }
        Stmt::For {
            pattern,
            iter,
            body,
            ..
        } => {
            walk_expr(iter, scope, globals, out);
            scope.push();
            bind_pattern(pattern, scope, iter.span);
            for stmt in &body.stmts {
                walk_stmt(stmt, scope, globals, out);
            }
            if let Some(tail) = &body.tail {
                walk_expr(tail, scope, globals, out);
            }
            let frame = scope.pop();
            for (name, b) in frame {
                if !b.used && !name.starts_with('_') {
                    out.push(AnalysisDiagnostic {
                        span: b.span,
                        message: format!("unused variable `{name}`"),
                        severity: Severity::Hint,
                    });
                }
            }
        }
        Stmt::Guard {
            cond,
            let_pattern,
            els,
            ..
        } => {
            walk_expr(cond, scope, globals, out);
            if let Some(pat) = let_pattern {
                bind_pattern(pat, scope, cond.span);
            }
            walk_block(els, scope, globals, out);
        }
        Stmt::Contracts { clauses, span } => {
            // Ghosts are visible only to later clauses. A parameter read here
            // still counts as used.
            scope.push();
            scope.bind("old".into(), *span, true);
            scope.bind("result".into(), *span, true);
            for clause in clauses {
                walk_expr(&clause.expr, scope, globals, out);
                if let crate::contracts::ClauseKind::Ghost(name) = &clause.kind {
                    scope.bind(name.clone(), clause.span, true);
                }
            }
            let _ = scope.pop();
        }
        Stmt::BlockStmt(b) => walk_block(b, scope, globals, out),
        Stmt::Expr(e) => walk_expr(e, scope, globals, out),
    }
}

fn bind_pattern(pat: &Pattern, scope: &mut Scope, fallback_span: Span) {
    match pat {
        Pattern::Ident(name) => {
            if name != "_" {
                scope.bind(name.clone(), fallback_span, name.starts_with('_'));
            }
        }
        Pattern::Bind(name, p) => {
            scope.bind(name.clone(), fallback_span, name.starts_with('_'));
            bind_pattern(p, scope, fallback_span);
        }
        Pattern::Fields { fields, .. } => {
            for (_, p) in fields {
                bind_pattern(p, scope, fallback_span);
            }
        }
        Pattern::Or(pats) | Pattern::Tuple(pats) => {
            for p in pats {
                bind_pattern(p, scope, fallback_span);
            }
        }
        Pattern::TupleStruct { elems, .. } => {
            for p in elems {
                bind_pattern(p, scope, fallback_span);
            }
        }
        Pattern::Literal(_) | Pattern::Wildcard | Pattern::Range { .. } => {}
    }
}

fn walk_expr(
    expr: &Expr,
    scope: &mut Scope,
    globals: &HashSet<String>,
    out: &mut Vec<AnalysisDiagnostic>,
) {
    match &expr.kind {
        ExprKind::Ident(name) => {
            if scope.is_bound(name) {
                scope.mark_used(name);
            } else if !globals.contains(name)
                && !name.chars().next().is_some_and(|c| c.is_uppercase())
                && name != "_"
            {
                let mut message = format!("variable `{name}` not found in this scope");
                let choices = globals.iter().map(String::as_str).chain(
                    scope
                        .frames
                        .iter()
                        .flat_map(|frame| frame.keys().map(String::as_str)),
                );
                if let Some(hint) = crate::builtin_imports::suggest(name, choices) {
                    message.push_str(&format!("; did you mean `{hint}`?"));
                }
                out.push(AnalysisDiagnostic {
                    span: expr.span,
                    message,
                    severity: Severity::Warning,
                });
            }
        }
        ExprKind::Literal(_) | ExprKind::Path { .. } | ExprKind::Raw(_) => {}
        ExprKind::Unary { expr: inner, .. }
        | ExprKind::Try { expr: inner }
        | ExprKind::Cast { expr: inner, .. } => walk_expr(inner, scope, globals, out),
        ExprKind::Member { base, .. } => walk_expr(base, scope, globals, out),
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Assign {
            target: lhs,
            value: rhs,
            ..
        }
        | ExprKind::NullCoalesce { lhs, rhs }
        | ExprKind::Index {
            base: lhs,
            index: rhs,
        }
        | ExprKind::Range {
            start: lhs,
            end: rhs,
            ..
        } => {
            walk_expr(lhs, scope, globals, out);
            walk_expr(rhs, scope, globals, out);
        }
        ExprKind::Ternary { cond, then, els } => {
            walk_expr(cond, scope, globals, out);
            walk_expr(then, scope, globals, out);
            walk_expr(els, scope, globals, out);
        }
        ExprKind::Call { callee, args, .. } => {
            scope.check_system_call(callee, out);
            walk_expr(callee, scope, globals, out);
            for a in args {
                walk_expr(a, scope, globals, out);
            }
        }
        ExprKind::Array(elems) | ExprKind::Tuple(elems) => {
            for e in elems {
                walk_expr(e, scope, globals, out);
            }
        }
        ExprKind::StructLit { fields, spread, .. } => {
            for (_, e) in fields {
                walk_expr(e, scope, globals, out);
            }
            if let Some(s) = spread {
                walk_expr(s, scope, globals, out);
            }
        }
        ExprKind::Closure { params, body } => {
            scope.push();
            for p in params {
                if p != "_" {
                    scope.bind(p.clone(), expr.span, p.starts_with('_'));
                }
            }
            walk_expr(body, scope, globals, out);
            let frame = scope.pop();
            for (name, b) in frame {
                if !b.used && !name.starts_with('_') {
                    out.push(AnalysisDiagnostic {
                        span: b.span,
                        message: format!("unused variable `{name}`"),
                        severity: Severity::Hint,
                    });
                }
            }
        }
        ExprKind::Block(b) => walk_block(b, scope, globals, out),
        ExprKind::If { cond, then, els } => {
            walk_expr(cond, scope, globals, out);
            let previous = scope.inactive_system_branch;
            let known = scope.abi_guard(cond);
            scope.inactive_system_branch = previous || known == Some(false);
            walk_expr(then, scope, globals, out);
            scope.inactive_system_branch = previous || known == Some(true);
            if let Some(e) = els {
                walk_expr(e, scope, globals, out);
            }
            scope.inactive_system_branch = previous;
        }
        ExprKind::Match { scrutinee, arms } => {
            walk_expr(scrutinee, scope, globals, out);
            for arm in arms {
                scope.push();
                bind_pattern(&arm.pattern, scope, arm.span);
                if let Some(g) = &arm.guard {
                    walk_expr(g, scope, globals, out);
                }
                walk_expr(&arm.body, scope, globals, out);
                let frame = scope.pop();
                for (name, b) in frame {
                    if !b.used && !name.starts_with('_') {
                        out.push(AnalysisDiagnostic {
                            span: b.span,
                            message: format!("unused variable `{name}`"),
                            severity: Severity::Hint,
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::parse_program;

    #[test]
    fn unused_local_is_hint() {
        let prog = parse_program("func main() {\n  mut x = 1\n  println(2)\n}\n");
        let diags = analyze_program(&prog);
        assert!(
            diags
                .iter()
                .any(|d| d.message.contains("unused variable `x`")),
            "got: {diags:?}"
        );
    }

    #[test]
    fn reassignment_in_a_loop_is_not_a_new_unused_binding() {
        let prog =
            parse_program("func main() {\n  mut i = 0\n  while i < 3 {\n    i = i + 1\n  }\n}\n");
        let diags = analyze_program(&prog);
        assert!(
            !diags.iter().any(|d| d.message.contains("`i`")),
            "got: {diags:?}"
        );
    }

    #[test]
    fn used_local_is_silent() {
        // Assignment use (more reliably parsed than println macros).
        let prog = parse_program("func main() {\n  mut x = 1\n  mut y = x\n  y = y + 1\n}\n");
        let diags = analyze_program(&prog);
        assert!(
            !diags.iter().any(|d| d.message.contains("`x`")),
            "x should be used: {diags:?}"
        );
    }
}

#[cfg(test)]
mod builtin_typo_tests {
    #[test]
    fn close_visible_builtin_and_local_names_are_suggested() {
        for (source, expected) in [
            ("func main() { pritnln(1) }", "println"),
            ("func main() { value=1; println(vlaue) }", "value"),
        ] {
            let program = crate::program::parse_program(source);
            let diagnostics = super::analyze_program(&program);
            assert!(
                diagnostics
                    .iter()
                    .any(|d| d.message.contains("did you mean") && d.message.contains(expected)),
                "{source}: {diagnostics:?} / {:?}",
                program.errors
            );
        }
    }
}
