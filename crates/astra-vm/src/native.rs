//! Direct native code generation from Astra's existing, resolved Mikasa AST.
//!
//! No temporary Rust or C, compiler subprocess, assembler, linker, embedded
//! interpreter, or runtime dependency on the host toolchain. The implementation
//! of Astra itself is still built as part of the Rust workspace.
//!
//! The scalar backend is deliberately closed: unsupported AST nodes are errors,
//! not delegation to cforge. It uses i64 checked arithmetic, canonical booleans
//! and interned UTF-8 literals. Its only external operation is output.
#![forbid(unsafe_code)]

mod image;
mod output;
mod runtime;
mod x64;

use mikasa_syntax::expr::{
    AssignOp, BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, Type, UnOp,
};
use mikasa_syntax::program::{Item, Param, Program};
use runtime::Runtime;
use std::collections::HashMap;
use x64::{Accumulate, Code, Cond, Label, Slot};

/// Both targets are available on any host; OS selection is explicit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    LinuxX64,
    WindowsX64,
}

type NativeResult<T> = Result<T, String>;

/// Perform native checking and produce a complete executable in memory.
/// Callers must resolve local imports and reject foreign modules before this.
pub fn compile(program: &Program, target: Target) -> Result<Vec<u8>, String> {
    compile_owned(program.clone(), target)
}

/// Like [`compile`], but reuses the AST when the caller owns it.
pub fn compile_owned(program: Program, target: Target) -> Result<Vec<u8>, String> {
    if let Some(error) = program.errors.first() {
        return Err(format!(
            "syntax error at {}: {}",
            error.span.start, error.message
        ));
    }
    let checked = crate::native_contract::prepare_owned(program)?;
    compile_checked(&checked, target)
}

pub(crate) fn compile_checked(program: &Program, target: Target) -> Result<Vec<u8>, String> {
    Compiler::new(target).build(program, target)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ty {
    Int,
    Bool,
    Str,
    Unit,
}

impl Ty {
    fn from_ast(ty: &Type) -> NativeResult<Self> {
        match ty {
            Type::Int => Ok(Self::Int),
            Type::Bool => Ok(Self::Bool),
            Type::Str => Ok(Self::Str),
            Type::Unit => Ok(Self::Unit),
            _ => Err(format!("type {ty:?} is unsupported by the native backend")),
        }
    }

    fn expect(self, required: Self, context: &str) -> NativeResult<()> {
        if self == required {
            Ok(())
        } else {
            Err(format!("{context} requires {required:?}, got {self:?}"))
        }
    }
}

#[derive(Clone, Copy)]
struct Function {
    entry: Label,
    arg_start: usize,
    arg_count: usize,
    result: Ty,
}

#[derive(Clone, Copy)]
struct Local {
    slot: Slot,
    ty: Ty,
    mutable: bool,
}

#[derive(Clone, Copy)]
struct Loop {
    next: Label,
    done: Label,
}

#[derive(Default)]
struct Frame<'ast> {
    locals: Vec<(&'ast str, Local)>,
    slots: u32,
    peak: u32,
    value_depth: usize,
    loops: Vec<Loop>,
    result: Option<Ty>,
}

impl<'ast> Frame<'ast> {
    fn reset(&mut self, result: Ty) {
        // Keep the backing buffers for the next function. No local binding
        // or branch target can cross a function boundary.
        self.locals.clear();
        self.loops.clear();
        self.slots = 0;
        self.peak = 0;
        self.value_depth = 0;
        self.result = Some(result);
    }

    fn slot(&mut self) -> NativeResult<Slot> {
        // Keep a frame below one Windows guard page, even after accounting
        // for return address, saved RBP and the private runtime's scratch.
        if self.slots >= 384 {
            return Err("native function exceeds 384 live stack slots".into());
        }
        self.slots += 1;
        self.peak = self.peak.max(self.slots);
        Ok(Slot(self.slots))
    }

    fn lookup(&self, name: &str) -> Option<Local> {
        self.locals
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, l)| *l)
    }

    fn local(&self, name: &str) -> NativeResult<Local> {
        self.lookup(name)
            .ok_or_else(|| format!("undefined local `{name}`"))
    }

    fn define(&mut self, name: &'ast str, ty: Ty, mutable: bool, slot: Slot) {
        self.locals.push((name, Local { slot, ty, mutable }));
    }

    fn mark(&self) -> (usize, u32) {
        (self.locals.len(), self.slots)
    }

    fn restore(&mut self, (count, slots): (usize, u32)) {
        self.locals.truncate(count);
        self.slots = slots;
    }
}

struct Compiler<'ast> {
    functions: HashMap<&'ast str, Function>,
    // One packed table for the whole program instead of one allocation per
    // signature and another allocation each time a function is called.
    arg_types: Vec<Ty>,
    code: Code,
    rt: Runtime,
    frame: Frame<'ast>,
}

impl<'ast> Compiler<'ast> {
    fn new(target: Target) -> Self {
        let mut code = Code::default();
        let rt = Runtime::new(&mut code, target);
        Self {
            functions: HashMap::new(),
            arg_types: Vec::new(),
            code,
            rt,
            frame: Frame::default(),
        }
    }

    fn build(mut self, program: &'ast Program, target: Target) -> NativeResult<Vec<u8>> {
        let mut top = Vec::new();
        for item in &program.items {
            match item {
                Item::Function {
                    name,
                    params,
                    return_type,
                    is_unsafe,
                    ..
                } => {
                    if *is_unsafe {
                        return Err(format!("unsafe function `{name}` is forbidden"));
                    }
                    if matches!(name.as_str(), "println" | "print" | "eprintln" | "eprint") {
                        return Err(format!("cannot shadow built-in `{name}`"));
                    }
                    let arg_start = self.arg_types.len();
                    for p in params {
                        let ty =
                            p.ty.as_ref()
                                .ok_or_else(|| format!("parameter `{}` needs a type", p.name))?;
                        self.arg_types.push(Ty::from_ast(ty)?);
                    }
                    let result = return_type
                        .as_ref()
                        .map(Ty::from_ast)
                        .transpose()?
                        .unwrap_or(Ty::Unit);
                    let f = Function {
                        entry: self.code.label(),
                        arg_start,
                        arg_count: params.len(),
                        result,
                    };
                    if self.functions.insert(name, f).is_some() {
                        return Err(format!("duplicate function `{name}`"));
                    }
                }
                Item::Stmt(statement) => top.push(statement),
                // A named import can survive loader::collect after being
                // merged. Only allow symbols defined by this same program.
                Item::Import { .. } => {}
                _ => {
                    return Err(
                        "only functions and statements are supported by the native backend".into(),
                    )
                }
            }
        }
        self.check_imports(program)?;
        if top.is_empty() && !self.functions.contains_key("main") {
            return Err("no main function or top-level statements".into());
        }
        let start = self.code.label();
        self.rt.entry(&mut self.code, start);
        self.code.bind(start);
        let patch = self.code.prologue(self.rt.stack_error);
        for stmt in top {
            self.statement(stmt)?;
        }
        if let Some(main) = self.functions.get("main") {
            if main.arg_count != 0 {
                return Err("native main must take no arguments".into());
            }
            self.code.call(main.entry);
        }
        self.code.ret();
        self.code.frame_size(patch, self.frame.peak);
        for item in &program.items {
            if let Item::Function {
                name, params, body, ..
            } = item
            {
                self.function(name, params, body)
                    .map_err(|e| format!("in `{name}`: {e}"))?;
            }
        }
        self.rt.emit(&mut self.code);
        self.code.finish_pool()?;
        match target {
            Target::LinuxX64 => image::elf(self.code),
            Target::WindowsX64 => image::pe(self.code, self.rt.imports),
        }
    }

    fn check_imports(&self, program: &Program) -> NativeResult<()> {
        use mikasa_syntax::program::ImportKind;
        for item in &program.items {
            if let Item::Import { path, kind, .. } = item {
                if let ImportKind::Items(names) = kind {
                    if !names.is_empty()
                        && names
                            .iter()
                            .all(|name| self.functions.contains_key(name.as_str()))
                    {
                        continue;
                    }
                }
                return Err(format!(
                    "native import `{path}` was not resolved to local functions"
                ));
            }
        }
        Ok(())
    }

    fn function(
        &mut self,
        name: &str,
        params: &'ast [Param],
        body: &'ast Block,
    ) -> NativeResult<()> {
        let f = *self
            .functions
            .get(name)
            .ok_or("internal: missing function")?;
        self.frame.reset(f.result);
        self.code.bind(f.entry);
        let patch = self.code.prologue(self.rt.stack_error);
        // Arguments are contiguous caller-owned slots. Copy them before
        // running user code so nested calls may freely reuse R8.
        for (i, p) in params.iter().enumerate() {
            let ty = self.arg_types[f.arg_start + i];
            if self.frame.lookup(&p.name).is_some() {
                return Err(format!("duplicate parameter `{}`", p.name));
            }
            let slot = self.frame.slot()?;
            self.code.parameter(i as u32);
            self.code.store(slot);
            self.frame.define(&p.name, ty, false, slot);
        }
        let (tail, exits) = self.block(body)?;
        if !exits {
            tail.expect(f.result, "function tail")?;
            self.code.ret();
        }
        self.code.frame_size(patch, self.frame.peak);
        Ok(())
    }

    /// Returns the trailing value type and whether all paths transfer control.
    /// Every statement is still checked, including unreachable code.
    fn block(&mut self, block: &'ast Block) -> NativeResult<(Ty, bool)> {
        let scope = self.frame.mark();
        let mut exits = false;
        for statement in &block.stmts {
            exits |= self.statement(statement)?;
        }
        let ty = match &block.tail {
            Some(tail) => self.expr(tail)?,
            None => Ty::Unit,
        };
        self.frame.restore(scope);
        Ok((ty, exits))
    }

    fn statement(&mut self, stmt: &'ast Stmt) -> NativeResult<bool> {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                ..
            } => {
                let initial = value
                    .as_ref()
                    .ok_or_else(|| format!("`{name}` needs an initializer"))?;
                let got = self.expr(initial)?;
                if let Some(ty) = ty {
                    got.expect(Ty::from_ast(ty)?, "binding annotation")?;
                }
                let slot = if let Some(local) = self.frame.lookup(name) {
                    if !local.mutable {
                        return Err(format!("assignment to immutable `{name}`"));
                    }
                    got.expect(local.ty, "reassignment")?;
                    local.slot
                } else {
                    let slot = self.frame.slot()?;
                    self.frame.define(name, got, *mutable, slot);
                    slot
                };
                self.code.store(slot);
            }
            Stmt::Return { value, .. } => {
                if self.frame.value_depth > 0 {
                    return Err("return inside a native value block".into());
                }
                let got = match value {
                    Some(expr) => self.expr(expr)?,
                    None => Ty::Unit,
                };
                if let Some(ty) = self.frame.result {
                    got.expect(ty, "return value")?;
                }
                self.code.ret();
                return Ok(true);
            }
            Stmt::Expr(e) => {
                self.expr(e)?;
            }
            Stmt::IncDec { target, inc, .. } => {
                let local = self.place(target)?;
                local.ty.expect(Ty::Int, "increment")?;
                self.code.load(local.slot);
                self.code
                    .emit(&[0x48, 0xff, if *inc { 0xc0 } else { 0xc8 }]);
                self.overflow();
                self.code.store(local.slot);
            }
            Stmt::BlockStmt(block) => return Ok(self.block(block)?.1),
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                let otherwise = self.code.label();
                let done = self.code.label();
                self.if_false(cond, otherwise)?;
                let then_exits = self.block(then)?.1;
                self.code.jump(done);
                self.code.bind(otherwise);
                let else_exits = match els {
                    Some(other) => self.statement(other)?,
                    None => false,
                };
                self.code.bind(done);
                return Ok(then_exits && else_exits);
            }
            Stmt::While {
                cond,
                let_pattern: None,
                body,
                ..
            } => {
                self.while_loop(Some(cond), body)?;
            }
            Stmt::Loop { body, .. } => self.while_loop(None, body)?,
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => self.for_loop(pattern, iter, body)?,
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                if self.frame.value_depth > 0 {
                    return Err("loop exit inside a native value block".into());
                }
                let labels = self
                    .frame
                    .loops
                    .last()
                    .ok_or("break/continue outside a loop")?;
                self.code.jump(if matches!(stmt, Stmt::Break { .. }) {
                    labels.done
                } else {
                    labels.next
                });
                return Ok(true);
            }
            Stmt::Unsafe { .. } => return Err("unsafe blocks are forbidden".into()),
            _ => {
                return Err(format!(
                    "unsupported native statement at {}",
                    stmt.span().start
                ))
            }
        }
        Ok(false)
    }

    fn if_false(&mut self, cond: &'ast Expr, target: Label) -> NativeResult<()> {
        self.expr(cond)?.expect(Ty::Bool, "condition")?;
        self.code.emit(&[0x85, 0xc0]); // test eax,eax
        self.code.branch(Cond::Equal, target);
        Ok(())
    }

    fn while_loop(&mut self, cond: Option<&'ast Expr>, body: &'ast Block) -> NativeResult<()> {
        let next = self.code.label();
        let done = self.code.label();
        self.code.bind(next);
        if let Some(test) = cond {
            self.if_false(test, done)?;
        }
        self.frame.loops.push(Loop { next, done });
        self.block(body)?;
        self.frame.loops.pop();
        self.code.jump(next);
        self.code.bind(done);
        Ok(())
    }

    fn for_loop(
        &mut self,
        pattern: &'ast Pattern,
        iter: &'ast Expr,
        body: &'ast Block,
    ) -> NativeResult<()> {
        let ExprKind::Range {
            start,
            end,
            inclusive,
        } = &iter.kind
        else {
            return Err("native for requires a range".into());
        };
        let scope = self.frame.mark();
        let counter = self.frame.slot()?;
        let limit = self.frame.slot()?;
        self.expr(start)?.expect(Ty::Int, "range start")?;
        self.code.store(counter);
        self.expr(end)?.expect(Ty::Int, "range end")?;
        self.code.store(limit);
        match pattern {
            Pattern::Ident(name) => self.frame.define(name, Ty::Int, false, counter),
            Pattern::Wildcard => {}
            _ => return Err("native for requires a simple binding".into()),
        }
        let head = self.code.label();
        let next = self.code.label();
        let done = self.code.label();
        self.code.bind(head);
        self.code.load(counter);
        self.code.compare(limit);
        self.code.branch(
            if *inclusive {
                Cond::Greater
            } else {
                Cond::GreaterEqual
            },
            done,
        );
        self.frame.loops.push(Loop { next, done });
        self.block(body)?;
        self.frame.loops.pop();
        self.code.bind(next);
        self.code.load(counter);
        // i64::MAX..=i64::MAX executes once, without overflowing at the end.
        if *inclusive {
            self.code.compare(limit);
            self.code.branch(Cond::Equal, done);
        }
        self.code.emit(&[0x48, 0xff, 0xc0]);
        self.code.store(counter);
        self.code.jump(head);
        self.code.bind(done);
        self.frame.restore(scope);
        Ok(())
    }

    fn place(&self, target: &Expr) -> NativeResult<Local> {
        let ExprKind::Ident(name) = &target.kind else {
            return Err("native assignment requires a local".into());
        };
        let local = self.frame.local(name)?;
        if !local.mutable {
            return Err(format!("assignment to immutable `{name}`"));
        }
        Ok(local)
    }

    fn expr(&mut self, expr: &'ast Expr) -> NativeResult<Ty> {
        match &expr.kind {
            ExprKind::Literal(Literal::Int(n)) => {
                self.code.constant(*n);
                Ok(Ty::Int)
            }
            ExprKind::Literal(Literal::Bool(b)) => {
                self.code.constant(i64::from(*b));
                Ok(Ty::Bool)
            }
            ExprKind::Literal(Literal::Str(s)) => {
                let mut text = String::new();
                for part in &s.parts {
                    let StrPart::Lit(chunk) = part else {
                        return Err("dynamic strings are supported only in print calls".into());
                    };
                    text.push_str(chunk);
                }
                self.code.string(&text);
                Ok(Ty::Str)
            }
            ExprKind::Ident(name) => {
                let local = self.frame.local(name)?;
                self.code.load(local.slot);
                Ok(local.ty)
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                expr,
            } => {
                self.expr(expr)?.expect(Ty::Int, "unary minus")?;
                self.code.emit(&[0x48, 0xf7, 0xd8]); // neg rax
                self.overflow();
                Ok(Ty::Int)
            }
            ExprKind::Unary {
                op: UnOp::Not,
                expr,
            } => {
                self.expr(expr)?.expect(Ty::Bool, "logical negation")?;
                self.code.emit(&[0x83, 0xf0, 0x01]); // xor eax,1
                Ok(Ty::Bool)
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs),
            ExprKind::Assign { target, op, value } => {
                let local = self.place(target)?;
                let bin = match op {
                    AssignOp::Plain => None,
                    AssignOp::Add => Some(BinOp::Add),
                    AssignOp::Sub => Some(BinOp::Sub),
                    AssignOp::Mul => Some(BinOp::Mul),
                    AssignOp::Div => Some(BinOp::Div),
                    AssignOp::Rem => Some(BinOp::Rem),
                    AssignOp::BitAnd => Some(BinOp::BitAnd),
                    AssignOp::BitOr => Some(BinOp::BitOr),
                    AssignOp::BitXor => Some(BinOp::BitXor),
                };
                if let (Some(op), Some(rhs)) = (bin, int_literal(value)) {
                    Ty::Int.expect(local.ty, "assignment")?;
                    self.code.load(local.slot);
                    self.integer_literal(op, rhs)?;
                } else {
                    self.expr(value)?.expect(local.ty, "assignment")?;
                    if let Some(op) = bin {
                        local.ty.expect(Ty::Int, "compound assignment")?;
                        self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
                        self.code.load(local.slot);
                        self.integer(op)?;
                    }
                }
                self.code.store(local.slot);
                Ok(Ty::Unit)
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err("only static function calls are supported".into());
                };
                if matches!(name.as_str(), "println" | "print" | "eprintln" | "eprint") {
                    self.output(name, args)?;
                    return Ok(Ty::Unit);
                }
                self.call(name, args)
            }
            ExprKind::Ternary { cond, then, els } => self.choice(cond, then, Some(els)),
            ExprKind::If { cond, then, els } => self.choice(cond, then, els.as_deref()),
            ExprKind::Block(block) => {
                // The interpreter doesn't propagate return/break out of a
                // value block. Don't silently give it a different meaning.
                self.frame.value_depth += 1;
                let (ty, _) = self.block(block)?;
                self.frame.value_depth -= 1;
                Ok(ty)
            }
            _ => Err(format!(
                "unsupported native expression at {}",
                expr.span.start
            )),
        }
    }

    fn choice(
        &mut self,
        cond: &'ast Expr,
        then: &'ast Expr,
        els: Option<&'ast Expr>,
    ) -> NativeResult<Ty> {
        let otherwise = self.code.label();
        let done = self.code.label();
        self.if_false(cond, otherwise)?;
        let ty = self.expr(then)?;
        self.code.jump(done);
        self.code.bind(otherwise);
        let other = match els {
            Some(e) => self.expr(e)?,
            None => Ty::Unit,
        };
        other.expect(ty, "conditional branches")?;
        self.code.bind(done);
        Ok(ty)
    }

    fn call(&mut self, name: &str, args: &'ast [Expr]) -> NativeResult<Ty> {
        let f = *self
            .functions
            .get(name)
            .ok_or_else(|| format!("unknown function `{name}`"))?;
        if f.arg_count != args.len() {
            return Err(format!(
                "`{name}` expects {} arguments, got {}",
                f.arg_count,
                args.len()
            ));
        }
        let scope = self.frame.mark();
        let mut first = None;
        for (i, arg) in args.iter().enumerate() {
            let ty = self.arg_types[f.arg_start + i];
            self.expr(arg)?.expect(ty, "function argument")?;
            let slot = self.frame.slot()?;
            first.get_or_insert(slot);
            self.code.store(slot);
        }
        if let Some(slot) = first {
            self.code.arguments(slot);
        }
        self.code.call(f.entry);
        self.frame.restore(scope);
        Ok(f.result)
    }

    fn binary(&mut self, op: BinOp, lhs: &'ast Expr, rhs: &'ast Expr) -> NativeResult<Ty> {
        let literal = int_literal(rhs);
        if let (Some(a), Some(b)) = (int_literal(lhs), literal) {
            if let Some((ty, value)) = fold_integers(op, a, b) {
                match value {
                    Some(value) => self.code.constant(value),
                    // Preserve a runtime trap at the original evaluation point.
                    None => self.code.jump(self.rt.arithmetic_error),
                }
                return Ok(ty);
            }
        }
        let left = self.expr(lhs)?;
        if matches!(op, BinOp::And | BinOp::Or) {
            left.expect(Ty::Bool, "logical operator")?;
            let done = self.code.label();
            self.code.emit(&[0x85, 0xc0]); // test eax,eax; keep the deciding operand
            self.code.branch(
                if op == BinOp::And {
                    Cond::Equal
                } else {
                    Cond::NotEqual
                },
                done,
            );
            self.expr(rhs)?.expect(Ty::Bool, "logical operator")?;
            self.code.bind(done);
            return Ok(Ty::Bool);
        }
        let compare = comparison(op);
        if let Some(rhs) = literal {
            Ty::Int.expect(left, "binary operands")?;
            if let Some(cond) = compare {
                if let Ok(rhs) = i32::try_from(rhs) {
                    self.code.accumulate(Accumulate::Compare, rhs);
                } else {
                    self.code.rhs_constant(rhs);
                    self.code.emit(&[0x48, 0x39, 0xc8]); // cmp rax,rcx
                }
                self.code.boolean(cond);
                return Ok(Ty::Bool);
            }
            self.integer_literal(op, rhs)?;
            return Ok(Ty::Int);
        }
        // Keep the left value live across arbitrary calls and branches in rhs.
        let scope = self.frame.mark();
        let slot = self.frame.slot()?;
        self.code.store(slot);
        self.expr(rhs)?.expect(left, "binary operands")?;
        self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
        self.code.load(slot);
        self.frame.restore(scope);
        if let Some(cond) = compare {
            if !matches!(op, BinOp::Eq | BinOp::Ne) {
                left.expect(Ty::Int, "ordered comparison")?;
            }
            if left == Ty::Unit {
                return Err("cannot compare unit values in native mode".into());
            }
            // String identity is sound here because only interned literals can
            // produce a String. Revisit if heap-backed strings are introduced.
            self.code.emit(&[0x48, 0x39, 0xc8]); // cmp rax,rcx
            self.code.boolean(cond);
            Ok(Ty::Bool)
        } else {
            left.expect(Ty::Int, "integer operator")?;
            self.integer(op)?;
            Ok(Ty::Int)
        }
    }

    fn overflow(&mut self) {
        self.code.branch(Cond::Overflow, self.rt.arithmetic_error);
    }

    /// The lhs is already evaluated in RAX. A literal cannot call or mutate,
    /// so it never needs the ordinary temporary frame slot.
    fn integer_literal(&mut self, op: BinOp, rhs: i64) -> NativeResult<()> {
        use BinOp::*;
        match (op, rhs) {
            (Add | Sub | BitOr | BitXor, 0) | (Mul | Div, 1) | (BitAnd, -1) => return Ok(()),
            (Mul | BitAnd, 0) | (Rem, 1) => {
                self.code.constant(0);
                return Ok(());
            }
            (Mul | Div | Rem, -1) => {
                self.code.emit(&[0x48, 0xf7, 0xd8]); // neg rax, traps on MIN
                self.overflow();
                if op == Rem {
                    self.code.constant(0);
                }
                return Ok(());
            }
            (Div | Rem, 0) => {
                self.code.jump(self.rt.arithmetic_error);
                return Ok(());
            }
            (Div | Rem, _) => {
                // Proven nonzero and not -1: IDIV cannot divide by zero or overflow.
                self.code.rhs_constant(rhs);
                self.divide(op);
                return Ok(());
            }
            _ => {}
        }
        if let Ok(immediate) = i32::try_from(rhs) {
            match op {
                Add => self.code.accumulate(Accumulate::Add, immediate),
                Sub => self.code.accumulate(Accumulate::Sub, immediate),
                Mul => self.code.multiply_immediate(immediate),
                BitAnd => self.code.accumulate(Accumulate::And, immediate),
                BitOr => self.code.accumulate(Accumulate::Or, immediate),
                BitXor => self.code.accumulate(Accumulate::Xor, immediate),
                _ => return Err("unsupported integer operator".into()),
            }
            if matches!(op, Add | Sub | Mul) {
                self.overflow();
            }
            return Ok(());
        }
        self.code.rhs_constant(rhs);
        self.integer(op)
    }

    fn divide(&mut self, op: BinOp) {
        self.code.emit(&[0x48, 0x99, 0x48, 0xf7, 0xf9]); // cqo; idiv rcx
        if op == BinOp::Rem {
            self.code.emit(&[0x48, 0x89, 0xd0]);
        }
    }

    /// On entry RAX is lhs, RCX is rhs. Only signed, checked i64 arithmetic.
    fn integer(&mut self, op: BinOp) -> NativeResult<()> {
        match op {
            BinOp::Add => self.code.emit(&[0x48, 0x01, 0xc8]),
            BinOp::Sub => self.code.emit(&[0x48, 0x29, 0xc8]),
            BinOp::Mul => self.code.emit(&[0x48, 0x0f, 0xaf, 0xc1]),
            BinOp::BitAnd => self.code.emit(&[0x48, 0x21, 0xc8]),
            BinOp::BitOr => self.code.emit(&[0x48, 0x09, 0xc8]),
            BinOp::BitXor => self.code.emit(&[0x48, 0x31, 0xc8]),
            BinOp::Div | BinOp::Rem => {
                let divide = self.code.label();
                self.code.emit(&[0x48, 0x85, 0xc9]); // test rcx,rcx
                self.code.branch(Cond::Equal, self.rt.arithmetic_error);
                self.code.emit(&[0x48, 0x83, 0xf9, 0xff]); // cmp rcx,-1
                self.code.branch(Cond::NotEqual, divide);
                self.code.emit(&[0x48, 0xba]); // movabs rdx,MIN
                self.code.emit(&i64::MIN.to_le_bytes());
                self.code.emit(&[0x48, 0x39, 0xd0]); // cmp rax,rdx
                self.code.branch(Cond::Equal, self.rt.arithmetic_error);
                self.code.bind(divide);
                self.divide(op);
            }
            _ => return Err("unsupported integer operator".into()),
        }
        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
            self.overflow();
        }
        Ok(())
    }
}

fn comparison(op: BinOp) -> Option<Cond> {
    match op {
        BinOp::Eq => Some(Cond::Equal),
        BinOp::Ne => Some(Cond::NotEqual),
        BinOp::Gt => Some(Cond::Greater),
        BinOp::Ge => Some(Cond::GreaterEqual),
        BinOp::Lt => Some(Cond::Less),
        BinOp::Le => Some(Cond::LessEqual),
        _ => None,
    }
}

// Only this side-effect-free shape skips ordinary lowering. A negation that
// would itself overflow deliberately falls through to the checked emitter.
fn int_literal(expr: &Expr) -> Option<i64> {
    match &expr.kind {
        ExprKind::Literal(Literal::Int(n)) => Some(*n),
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => match &expr.kind {
            ExprKind::Literal(Literal::Int(n)) => n.checked_neg(),
            _ => None,
        },
        _ => None,
    }
}

// Some((_, None)) is a checked arithmetic trap, not an unsupported operator.
fn fold_integers(op: BinOp, a: i64, b: i64) -> Option<(Ty, Option<i64>)> {
    use BinOp::*;
    let value = match op {
        Add => a.checked_add(b),
        Sub => a.checked_sub(b),
        Mul => a.checked_mul(b),
        Div => a.checked_div(b),
        Rem => a.checked_rem(b),
        BitAnd => Some(a & b),
        BitOr => Some(a | b),
        BitXor => Some(a ^ b),
        _ => {
            let value = match op {
                Eq => a == b,
                Ne => a != b,
                Gt => a > b,
                Ge => a >= b,
                Lt => a < b,
                Le => a <= b,
                _ => return None,
            };
            return Some((Ty::Bool, Some(i64::from(value))));
        }
    };
    Some((Ty::Int, value))
}
