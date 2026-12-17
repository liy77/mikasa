//! Lower an already checked and loan-erased program. Every scalar is a single
//! i64 on the operand stack. Bool values are canonical 0/1, string values
//! are indices in an immutable literal pool, and unit is represented by zero.

use mikasa_syntax::{
    expr::{AssignOp, BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, Type, UnOp},
    program::{Item, Program},
};
use std::collections::HashMap;
use wasm_encoder::{
    BlockType, CodeSection, Encode, EntityType, ExportKind, ExportSection, Function,
    FunctionSection, ImportSection, Instruction as I, Module, TypeSection, ValType,
};

type Check<T> = Result<T, String>;

#[derive(Clone, Copy)]
#[repr(i32)]
enum Kind {
    Int = 0,
    Bool = 1,
    Str = 2,
    Unit = 3,
}

impl Kind {
    fn from_type(ty: Option<&Type>) -> Check<Self> {
        match ty {
            Some(Type::Int) => Ok(Self::Int),
            Some(Type::Bool) => Ok(Self::Bool),
            Some(Type::Str) => Ok(Self::Str),
            None | Some(Type::Unit) => Ok(Self::Unit),
            other => Err(format!("unsupported JIT type: {other:?}")),
        }
    }
}

#[derive(Default)]
struct Strings {
    ids: HashMap<String, i64>,
    values: Vec<String>,
}

impl Strings {
    fn intern(&mut self, value: &str) -> i64 {
        if let Some(&id) = self.ids.get(value) {
            return id;
        }
        let id = self.values.len() as i64;
        self.values.push(value.to_owned());
        self.ids.insert(value.to_owned(), id);
        id
    }
}

#[derive(Clone, Copy)]
struct Definition {
    index: u32,
    result: Kind,
}

/// Import 0 is output. Real functions follow, then one exported wrapper that
/// runs top-level statements and main, in that order, on every invocation.
pub(super) fn module(program: &Program) -> Check<(Vec<u8>, Vec<String>)> {
    use ValType::{I32, I64};
    let mut types = TypeSection::new();
    types.ty().function([I32, I32, I64], []);
    let mut imports = ImportSection::new();
    imports.import("astra", "emit", EntityType::Function(0));
    let mut definitions = HashMap::new();
    let mut functions = FunctionSection::new();
    for item in &program.items {
        if let Item::Function {
            name,
            params,
            return_type,
            ..
        } = item
        {
            let index = types.len();
            types
                .ty()
                .function(std::iter::repeat_n(I64, params.len()), [I64]);
            functions.function(index);
            definitions.insert(
                name.as_str(),
                Definition {
                    index,
                    result: Kind::from_type(return_type.as_ref())?,
                },
            );
        }
    }
    let start = types.len();
    types.ty().function([], [I64]);
    functions.function(start);
    let mut exports = ExportSection::new();
    exports.export("run", ExportKind::Func, start);

    let mut strings = Strings::default();
    let mut code = CodeSection::new();
    for item in &program.items {
        if let Item::Function { params, body, .. } = item {
            let mut f = Lower::new(&definitions, &mut strings, params.len() as u32);
            for (index, param) in params.iter().enumerate() {
                f.bind(
                    &param.name,
                    index as u32,
                    Kind::from_type(param.ty.as_ref())?,
                );
            }
            f.block(body)?;
            code.function(&f.finish());
        }
    }
    let mut entry = Lower::new(&definitions, &mut strings, 0);
    for item in &program.items {
        match item {
            Item::Stmt(stmt) => entry.stmt(stmt)?,
            Item::Function { .. } | Item::Import { .. } => {}
            _ => return Err("unsupported top-level JIT item".into()),
        }
    }
    match definitions.get("main") {
        Some(main) => entry.emit(I::Call(main.index)),
        None => entry.emit(I::I64Const(0)),
    }
    code.function(&entry.finish());

    let mut module = Module::new();
    module.section(&types);
    module.section(&imports);
    module.section(&functions);
    module.section(&exports);
    module.section(&code);
    Ok((module.finish(), strings.values))
}

struct Labels {
    done: u32,
    next: u32,
}

#[derive(Clone, Copy)]
struct Slot {
    index: u32,
    kind: Kind,
}

enum Piece {
    Text(i64),
    Value(Slot),
}

struct Lower<'a> {
    definitions: &'a HashMap<&'a str, Definition>,
    strings: &'a mut Strings,
    names: Vec<(String, Slot)>,
    // Count the number of open Wasm branches, not AST scopes. A non-Wasm
    // lexical block has no effect on br/continue depths.
    depth: u32,
    loops: Vec<Labels>,
    params: u32,
    next_local: u32,
    bytes: Vec<u8>,
}

impl<'a> Lower<'a> {
    fn new(
        definitions: &'a HashMap<&'a str, Definition>,
        strings: &'a mut Strings,
        params: u32,
    ) -> Self {
        Self {
            definitions,
            strings,
            names: Vec::new(),
            depth: 0,
            loops: Vec::new(),
            params,
            // Three shared integer scratch locals. Operands are always
            // fully evaluated before we touch them; recursion uses new frames.
            next_local: params + 3,
            bytes: Vec::new(),
        }
    }

    fn emit(&mut self, op: I<'_>) {
        op.encode(&mut self.bytes);
    }

    fn open(&mut self, op: I<'_>) -> u32 {
        self.emit(op);
        self.depth += 1;
        self.depth
    }

    fn end(&mut self) {
        self.depth -= 1;
        self.emit(I::End);
    }

    fn finish(mut self) -> Function {
        self.emit(I::End);
        let mut function = Function::new([(self.next_local - self.params, ValType::I64)]);
        function.raw(self.bytes);
        function
    }

    fn bind(&mut self, name: &str, index: u32, kind: Kind) {
        self.names.push((name.to_owned(), Slot { index, kind }));
    }

    fn allocate(&mut self) -> u32 {
        let index = self.next_local;
        self.next_local += 1;
        index
    }

    fn lookup(&self, name: &str) -> Option<Slot> {
        self.names
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, slot)| *slot)
    }

    fn place(&self, expr: &Expr) -> Check<Slot> {
        let ExprKind::Ident(name) = &expr.kind else {
            return Err("JIT assignment requires a local".into());
        };
        self.lookup(name)
            .ok_or_else(|| format!("undefined JIT local: {name}"))
    }

    /// A value block leaves exactly one i64, even when it denotes unit.
    fn block(&mut self, body: &Block) -> Check<Kind> {
        let mark = self.names.len();
        for stmt in &body.stmts {
            self.stmt(stmt)?;
        }
        let kind = self.optional(body.tail.as_deref())?;
        self.names.truncate(mark);
        Ok(kind)
    }

    fn discard_block(&mut self, body: &Block) -> Check<()> {
        self.block(body)?;
        self.emit(I::Drop);
        Ok(())
    }

    fn stmt(&mut self, stmt: &Stmt) -> Check<()> {
        match stmt {
            Stmt::Let {
                name,
                value: Some(value),
                ..
            } => {
                let kind = self.expr(value)?;
                let index = match self.lookup(name) {
                    Some(slot) => slot.index,
                    None => {
                        let index = self.allocate();
                        self.bind(name, index, kind);
                        index
                    }
                };
                self.emit(I::LocalSet(index));
            }
            Stmt::Return { value, .. } => {
                self.optional(value.as_ref())?;
                self.emit(I::Return);
            }
            Stmt::Expr(expr) => {
                self.expr(expr)?;
                self.emit(I::Drop);
            }
            Stmt::IncDec { target, inc, .. } => {
                let slot = self.place(target)?;
                self.emit(I::LocalGet(slot.index));
                self.emit(I::I64Const(1));
                self.numeric(if *inc { BinOp::Add } else { BinOp::Sub })?;
                self.emit(I::LocalSet(slot.index));
            }
            Stmt::BlockStmt(body) => self.discard_block(body)?,
            Stmt::If {
                cond,
                then,
                els,
                let_pattern: None,
                ..
            } => {
                self.expr(cond)?;
                self.emit(I::I32WrapI64);
                self.open(I::If(BlockType::Empty));
                self.discard_block(then)?;
                if let Some(other) = els {
                    self.emit(I::Else);
                    self.stmt(other)?;
                }
                self.end();
            }
            Stmt::While {
                cond,
                body,
                let_pattern: None,
                ..
            } => self.while_loop(Some(cond), body)?,
            Stmt::Loop { body, .. } => self.while_loop(None, body)?,
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => self.for_loop(pattern, iter, body)?,
            Stmt::Continue { .. } | Stmt::Break { .. } => {
                let labels = self.loops.last().ok_or("JIT jump outside loop")?;
                let target = if matches!(stmt, Stmt::Continue { .. }) {
                    labels.next
                } else {
                    labels.done
                };
                self.emit(I::Br(self.depth - target));
            }
            _ => {
                return Err(format!(
                    "unsupported JIT statement at {}",
                    stmt.span().start
                ))
            }
        }
        Ok(())
    }

    fn while_loop(&mut self, cond: Option<&Expr>, body: &Block) -> Check<()> {
        let done = self.open(I::Block(BlockType::Empty));
        let next = self.open(I::Loop(BlockType::Empty));
        if let Some(cond) = cond {
            self.expr(cond)?;
            self.emit(I::I64Eqz);
            self.emit(I::BrIf(self.depth - done));
        }
        self.loops.push(Labels { done, next });
        self.discard_block(body)?;
        self.loops.pop();
        self.emit(I::Br(0));
        self.end();
        self.end();
        Ok(())
    }

    fn for_loop(&mut self, pattern: &Pattern, range: &Expr, body: &Block) -> Check<()> {
        let ExprKind::Range {
            start,
            end,
            inclusive,
        } = &range.kind
        else {
            return Err("JIT iteration requires an integer range".into());
        };
        let mark = self.names.len();
        let counter = self.allocate();
        let limit = self.allocate();
        self.expr(start)?;
        self.emit(I::LocalSet(counter));
        self.expr(end)?;
        self.emit(I::LocalSet(limit));
        match pattern {
            Pattern::Ident(name) => self.bind(name, counter, Kind::Int),
            Pattern::Wildcard => {}
            _ => return Err("unsupported JIT loop pattern".into()),
        }
        let done = self.open(I::Block(BlockType::Empty));
        self.open(I::Loop(BlockType::Empty));
        self.emit(I::LocalGet(counter));
        self.emit(I::LocalGet(limit));
        self.emit(if *inclusive { I::I64GtS } else { I::I64GeS });
        self.emit(I::BrIf(self.depth - done));
        let next = self.open(I::Block(BlockType::Empty));
        self.loops.push(Labels { done, next });
        self.discard_block(body)?;
        self.loops.pop();
        self.end();
        if *inclusive {
            // MAX..=MAX runs exactly once, including an explicit continue.
            self.emit(I::LocalGet(counter));
            self.emit(I::LocalGet(limit));
            self.emit(I::I64Eq);
            self.emit(I::BrIf(self.depth - done));
        }
        self.emit(I::LocalGet(counter));
        self.emit(I::I64Const(1));
        self.emit(I::I64Add);
        self.emit(I::LocalSet(counter));
        self.emit(I::Br(0));
        self.end();
        self.end();
        self.names.truncate(mark);
        Ok(())
    }

    fn optional(&mut self, expr: Option<&Expr>) -> Check<Kind> {
        match expr {
            Some(expr) => self.expr(expr),
            None => {
                self.emit(I::I64Const(0));
                Ok(Kind::Unit)
            }
        }
    }

    fn expr(&mut self, expr: &Expr) -> Check<Kind> {
        match &expr.kind {
            ExprKind::Literal(Literal::Int(n)) => {
                self.emit(I::I64Const(*n));
                Ok(Kind::Int)
            }
            ExprKind::Literal(Literal::Bool(b)) => {
                self.emit(I::I64Const(i64::from(*b)));
                Ok(Kind::Bool)
            }
            ExprKind::Literal(Literal::Str(template)) => {
                let mut text = String::new();
                for part in &template.parts {
                    let StrPart::Lit(chunk) = part else {
                        return Err("JIT interpolations require a print call".into());
                    };
                    text.push_str(chunk);
                }
                let id = self.strings.intern(&text);
                self.emit(I::I64Const(id));
                Ok(Kind::Str)
            }
            ExprKind::Ident(_) => {
                let local = self.place(expr)?;
                self.emit(I::LocalGet(local.index));
                Ok(local.kind)
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                expr,
            } => {
                self.emit(I::I64Const(0));
                self.expr(expr)?;
                self.numeric(BinOp::Sub)
            }
            ExprKind::Unary {
                op: UnOp::Not,
                expr,
            } => {
                self.expr(expr)?;
                self.emit(I::I64Eqz);
                self.emit(I::I64ExtendI32U);
                Ok(Kind::Bool)
            }
            ExprKind::Binary { lhs, op, rhs } => {
                self.expr(lhs)?;
                if matches!(op, BinOp::And | BinOp::Or) {
                    // Only the nondecisive arm evaluates the right operand.
                    self.emit(I::I32WrapI64);
                    self.open(I::If(BlockType::Result(ValType::I64)));
                    if *op == BinOp::And {
                        self.expr(rhs)?;
                        self.emit(I::Else);
                        self.emit(I::I64Const(0));
                    } else {
                        self.emit(I::I64Const(1));
                        self.emit(I::Else);
                        self.expr(rhs)?;
                    }
                    self.end();
                    return Ok(Kind::Bool);
                }
                self.expr(rhs)?;
                self.numeric(*op)
            }
            ExprKind::Assign { target, value, op } => {
                let slot = self.place(target)?;
                // Like the native emitter, evaluate the RHS before fetching
                // the current place for a compound update.
                self.expr(value)?;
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
                if let Some(op) = bin {
                    self.emit(I::LocalSet(self.params));
                    self.emit(I::LocalGet(slot.index));
                    self.emit(I::LocalGet(self.params));
                    self.numeric(op)?;
                }
                self.emit(I::LocalSet(slot.index));
                self.emit(I::I64Const(0));
                Ok(Kind::Unit)
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err("JIT requires a static call target".into());
                };
                if matches!(name.as_str(), "print" | "println" | "eprint" | "eprintln") {
                    self.output(name, args)?;
                    self.emit(I::I64Const(0));
                    return Ok(Kind::Unit);
                }
                let def = *self
                    .definitions
                    .get(name.as_str())
                    .ok_or_else(|| format!("unknown JIT function: {name}"))?;
                for arg in args {
                    self.expr(arg)?;
                }
                self.emit(I::Call(def.index));
                Ok(def.result)
            }
            ExprKind::Ternary { cond, then, els } => self.choice(cond, then, Some(els)),
            ExprKind::If { cond, then, els } => self.choice(cond, then, els.as_deref()),
            ExprKind::Block(body) => self.block(body),
            _ => Err(format!("unsupported JIT expression at {}", expr.span.start)),
        }
    }

    fn choice(&mut self, cond: &Expr, then: &Expr, els: Option<&Expr>) -> Check<Kind> {
        self.expr(cond)?;
        self.emit(I::I32WrapI64);
        self.open(I::If(BlockType::Result(ValType::I64)));
        let kind = self.expr(then)?;
        self.emit(I::Else);
        self.optional(els)?;
        self.end();
        Ok(kind)
    }

    fn trap_if(&mut self) {
        self.emit(I::If(BlockType::Empty));
        self.emit(I::Unreachable);
        self.emit(I::End);
    }

    fn numeric(&mut self, op: BinOp) -> Check<Kind> {
        use BinOp::*;
        let (a, b, result) = (self.params, self.params + 1, self.params + 2);
        match op {
            Add | Sub => {
                self.emit(I::LocalSet(b));
                self.emit(I::LocalTee(a));
                self.emit(I::LocalGet(b));
                self.emit(if op == Add { I::I64Add } else { I::I64Sub });
                self.emit(I::LocalTee(result));
                self.emit(I::LocalGet(a));
                self.emit(I::I64Xor);
                // Overflow iff (r^a)&(r^b) has its sign bit set for add;
                // for subtract the equivalent test is (r^a)&(a^b).
                self.emit(I::LocalGet(if op == Add { result } else { a }));
                self.emit(I::LocalGet(b));
                self.emit(I::I64Xor);
                self.emit(I::I64And);
                self.emit(I::I64Const(0));
                self.emit(I::I64LtS);
                self.trap_if();
                self.emit(I::LocalGet(result));
            }
            Mul => {
                // A signed 128-bit product fits iff its high half equals the
                // sign extension of the low half. Never divide to test a product.
                self.emit(I::I64MulWideS);
                self.emit(I::LocalSet(b));
                self.emit(I::LocalTee(result));
                self.emit(I::I64Const(63));
                self.emit(I::I64ShrS);
                self.emit(I::LocalGet(b));
                self.emit(I::I64Ne);
                self.trap_if();
                self.emit(I::LocalGet(result));
            }
            Div => self.emit(I::I64DivS), // Traps on zero and MIN / -1.
            Rem => {
                // Wasm alone returns zero for MIN % -1. Mikasa rejects it.
                self.emit(I::LocalSet(b));
                self.emit(I::LocalTee(a));
                self.emit(I::I64Const(i64::MIN));
                self.emit(I::I64Eq);
                self.emit(I::LocalGet(b));
                self.emit(I::I64Const(-1));
                self.emit(I::I64Eq);
                self.emit(I::I32And);
                self.trap_if();
                self.emit(I::LocalGet(a));
                self.emit(I::LocalGet(b));
                self.emit(I::I64RemS);
            }
            BitAnd => self.emit(I::I64And),
            BitOr => self.emit(I::I64Or),
            BitXor => self.emit(I::I64Xor),
            _ => {
                self.emit(match op {
                    Eq => I::I64Eq,
                    Ne => I::I64Ne,
                    Lt => I::I64LtS,
                    Gt => I::I64GtS,
                    Le => I::I64LeS,
                    Ge => I::I64GeS,
                    _ => return Err(format!("unsupported JIT operator: {op:?}")),
                });
                self.emit(I::I64ExtendI32U);
                return Ok(Kind::Bool);
            }
        }
        Ok(Kind::Int)
    }

    fn pieces(&mut self, expr: &Expr, out: &mut Vec<Piece>) -> Check<()> {
        if let ExprKind::Literal(Literal::Str(template)) = &expr.kind {
            for part in &template.parts {
                match part {
                    StrPart::Lit(text) => out.push(Piece::Text(self.strings.intern(text))),
                    StrPart::Expr(inner) => self.pieces(inner, out)?,
                }
            }
        } else {
            let kind = self.expr(expr)?;
            let index = self.allocate();
            self.emit(I::LocalSet(index));
            out.push(Piece::Value(Slot { index, kind }));
        }
        Ok(())
    }

    fn write_piece(&mut self, fd: i32, piece: &Piece) {
        self.emit(I::I32Const(fd));
        match piece {
            Piece::Text(id) => {
                self.emit(I::I32Const(Kind::Str as i32));
                self.emit(I::I64Const(*id));
            }
            Piece::Value(slot) => {
                self.emit(I::I32Const(slot.kind as i32));
                self.emit(I::LocalGet(slot.index));
            }
        }
        self.emit(I::Call(0));
    }

    fn text(&mut self, fd: i32, text: &str) {
        if !text.is_empty() {
            let id = self.strings.intern(text);
            self.write_piece(fd, &Piece::Text(id));
        }
    }

    fn output(&mut self, name: &str, args: &[Expr]) -> Check<()> {
        let fd = if name.starts_with('e') { 2 } else { 1 };
        // Evaluate all arguments before any of this print's output, including
        // skipped arguments and nested interpolation/function side effects.
        let mut all = Vec::with_capacity(args.len());
        for arg in args {
            let mut pieces = Vec::new();
            self.pieces(arg, &mut pieces)?;
            all.push(pieces);
        }
        let mut format = String::new();
        if args.len() > 1 {
            if let ExprKind::Literal(Literal::Str(template)) = &args[0].kind {
                for part in &template.parts {
                    let StrPart::Lit(text) = part else {
                        return Err("literal format string required".into());
                    };
                    format.push_str(text);
                }
            }
        }
        if format.contains('{') {
            let mut values = all.iter().skip(1);
            let mut chars = format.chars().peekable();
            let mut text = String::new();
            while let Some(ch) = chars.next() {
                match ch {
                    '{' | '}' if chars.peek() == Some(&ch) => {
                        chars.next();
                        text.push(ch);
                    }
                    '{' => {
                        for c in chars.by_ref() {
                            if c == '}' {
                                break;
                            }
                        }
                        self.text(fd, &text);
                        text.clear();
                        if let Some(pieces) = values.next() {
                            for part in pieces {
                                self.write_piece(fd, part);
                            }
                        }
                    }
                    _ => text.push(ch),
                }
            }
            self.text(fd, &text);
        } else {
            for (i, pieces) in all.iter().enumerate() {
                if i != 0 {
                    self.text(fd, " ");
                }
                for part in pieces {
                    self.write_piece(fd, part);
                }
            }
        }
        if name.ends_with("ln") {
            self.text(fd, "\n");
        }
        Ok(())
    }
}
