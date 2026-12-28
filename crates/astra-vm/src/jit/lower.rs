//! Emit only Wasm from the checked scalar IR. Every scalar occupies one
//! i64; strings are host literal-pool indices. No target-machine emitter,
//! symbol lookup, source-lifetime rule or format parsing runs here.

use super::bounds;
use crate::native_ir::{
    typed::{
        Block, Emission, Expr, ExprNode, Function as CheckedFunction, Piece, Program, Statement,
    },
    FunctionId, Scalar,
};
use mikasa_syntax::expr::BinOp;
use std::collections::HashMap;
use wasm_encoder::{
    BlockType, CodeSection, Encode, EntityType, ExportKind, ExportSection, Function,
    FunctionSection, ImportSection, Instruction as I, Module, TypeSection, ValType,
};

type Check<T> = Result<T, String>;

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

/// Import 0 is output; import 1 is the vector runtime when needed. Functions
/// follow, then one exported wrapper that
/// runs top-level statements and main, in that order, on every invocation.
pub(super) fn module(program: &Program<'_>) -> Check<(Vec<u8>, Vec<String>)> {
    use ValType::{I32, I64};
    let mut types = TypeSection::new();
    types.ty().function([I32, I32, I64], []);
    let mut imports = ImportSection::new();
    imports.import("astra", "emit", EntityType::Function(0));
    if program.has_vectors {
        types.ty().function([I32, I64, I64, I64], [I64]);
        imports.import("astra", "vector", EntityType::Function(1));
    }
    let utf8 = types.len();
    types.ty().function([I64, I32, I64], [I64]);
    imports.import("astra", "utf8", EntityType::Function(utf8));
    let text_data = program.has_text_data.then(|| {
        let index = types.len();
        types.ty().function([I32, I64, I64, I64], [I64]);
        imports.import("astra", "text_data", EntityType::Function(index));
        index
    });
    let service = program.has_service.then(|| {
        let index = types.len();
        types.ty().function([I32, I64, I64, I64, I64, I64], [I64]);
        imports.import("astra", "service", EntityType::Function(index));
        index
    });
    let first_function = types.len();
    let mut functions = FunctionSection::new();
    // Leave room for both the output import and the entry wrapper.
    if program.functions.len() > u32::MAX as usize - first_function as usize - 1 {
        return Err("too many JIT functions".into());
    }
    for function in &program.functions {
        let index = types.len();
        types
            .ty()
            .function(std::iter::repeat_n(I64, function.params as usize), [I64]);
        functions.function(index);
    }
    let start = types.len();
    types.ty().function([], [I64]);
    functions.function(start);
    let mut exports = ExportSection::new();
    exports.export("run", ExportKind::Func, start);

    let mut strings = Strings::default();
    let mut code = CodeSection::new();
    for function in &program.functions {
        let mut lower = Lower::new(
            &mut strings,
            function,
            first_function,
            utf8,
            text_data,
            service,
        )?;
        lower.block(&function.body)?;
        code.function(&lower.finish());
    }
    let mut entry = Lower::new(
        &mut strings,
        &program.top,
        first_function,
        utf8,
        text_data,
        service,
    )?;
    for stmt in &program.top.body.stmts {
        entry.stmt(stmt)?;
    }
    match program.main {
        Some(main) => entry.emit(I::Call(function_index(main, first_function))),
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

fn function_index(id: FunctionId, first_function: u32) -> u32 {
    // IDs are dense and module() checked the function count.
    id.0 as u32 + first_function
}

struct Labels {
    done: u32,
    next: u32,
}

struct Lower<'a> {
    strings: &'a mut Strings,
    // Count open Wasm branches, not AST scopes.
    depth: u32,
    loops: Vec<Labels>,
    params: u32,
    first_function: u32,
    utf8: u32,
    text_data: Option<u32>,
    service: Option<u32>,
    scratch: u32,
    next_local: u32,
    peak_local: u32,
    bytes: Vec<u8>,
    bounds: Vec<bounds::Bounds>,
}

impl<'a> Lower<'a> {
    fn new(
        strings: &'a mut Strings,
        function: &CheckedFunction<'_>,
        first_function: u32,
        utf8: u32,
        text_data: Option<u32>,
        service: Option<u32>,
    ) -> Check<Self> {
        let next_local = function
            .locals
            .checked_add(3)
            .ok_or("too many JIT locals")?;
        Ok(Self {
            strings,
            depth: 0,
            loops: Vec::new(),
            params: function.params,
            first_function,
            utf8,
            text_data,
            service,
            // Checked arithmetic touches these three scratch slots only
            // after both operands have been evaluated.
            scratch: function.locals,
            next_local,
            peak_local: next_local,
            bytes: Vec::new(),
            bounds: bounds::infer(function),
        })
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
        let mut function = Function::new([(self.peak_local - self.params, ValType::I64)]);
        function.raw(self.bytes);
        function
    }

    fn temp(&mut self) -> Check<u32> {
        let index = self.next_local;
        self.next_local = self
            .next_local
            .checked_add(1)
            .ok_or("too many JIT locals")?;
        self.peak_local = self.peak_local.max(self.next_local);
        Ok(index)
    }

    /// A value block leaves exactly one i64, even when it denotes unit.
    fn block(&mut self, body: &Block<'_>) -> Check<()> {
        for stmt in &body.stmts {
            self.stmt(stmt)?;
        }
        self.optional(body.tail.as_deref())
    }

    fn discard_block(&mut self, body: &Block<'_>) -> Check<()> {
        for stmt in &body.stmts {
            self.stmt(stmt)?;
        }
        if let Some(tail) = &body.tail {
            self.expr(tail)?;
            self.emit(I::Drop);
        }
        Ok(())
    }

    fn stmt(&mut self, stmt: &Statement<'_>) -> Check<()> {
        use Statement as S;
        match stmt {
            S::Store(slot, value) => {
                self.expr(value)?;
                self.emit(I::LocalSet(slot.0));
            }
            S::Return(value) => {
                self.optional(value.as_ref())?;
                self.emit(I::Return);
            }
            S::Eval(expr) => {
                self.expr(expr)?;
                self.emit(I::Drop);
            }
            S::IncDec(slot, inc) => {
                self.emit(I::LocalGet(slot.0));
                self.numeric_literal(if *inc { BinOp::Add } else { BinOp::Sub }, 1);
                self.emit(I::LocalSet(slot.0));
            }
            S::Block(body) => self.discard_block(body)?,
            S::If { cond, then, els } => {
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
            S::Loop { cond, body } => self.while_loop(cond.as_ref(), body)?,
            S::Range {
                counter,
                limit,
                start,
                end,
                inclusive,
                body,
            } => {
                self.expr(start)?;
                self.emit(I::LocalSet(counter.0));
                self.expr(end)?;
                self.emit(I::LocalSet(limit.0));
                self.for_loop(counter.0, limit.0, *inclusive, body)?;
            }
            S::Continue | S::Break => {
                let labels = self.loops.last().ok_or("internal JIT jump outside loop")?;
                let target = if matches!(stmt, S::Continue) {
                    labels.next
                } else {
                    labels.done
                };
                self.emit(I::Br(self.depth - target));
            }
        }
        Ok(())
    }

    fn while_loop(&mut self, cond: Option<&Expr<'_>>, body: &Block<'_>) -> Check<()> {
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

    fn for_loop(
        &mut self,
        counter: u32,
        limit: u32,
        inclusive: bool,
        body: &Block<'_>,
    ) -> Check<()> {
        let done = self.open(I::Block(BlockType::Empty));
        self.open(I::Loop(BlockType::Empty));
        self.emit(I::LocalGet(counter));
        self.emit(I::LocalGet(limit));
        self.emit(if inclusive { I::I64GtS } else { I::I64GeS });
        self.emit(I::BrIf(self.depth - done));
        let next = self.open(I::Block(BlockType::Empty));
        self.loops.push(Labels { done, next });
        self.discard_block(body)?;
        self.loops.pop();
        self.end();
        if inclusive {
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
        Ok(())
    }

    fn optional(&mut self, expr: Option<&Expr<'_>>) -> Check<()> {
        if let Some(expr) = expr {
            self.expr(expr)?;
        } else {
            self.emit(I::I64Const(0));
        }
        Ok(())
    }

    fn expr(&mut self, expr: &Expr<'_>) -> Check<()> {
        use ExprNode as N;
        match &expr.kind {
            N::NativeText(..) => return Err("direct native text operation cannot enter JIT".into()),
            N::NativeExit(_) => return Err("direct native exit cannot enter JIT".into()),
            N::Int(n) => self.emit(I::I64Const(*n)),
            N::FloatBits(bits) => self.emit(I::I64Const(*bits as i64)),
            N::Bool(b) => self.emit(I::I64Const(i64::from(*b))),
            N::Str(text) => {
                let id = self.strings.intern(text);
                self.emit(I::I64Const(id));
            }
            N::Utf8(text, index) => {
                self.expr(text)?;
                self.emit(I::I32Const(i32::from(index.is_some())));
                if let Some(i) = index {
                    self.expr(i)?;
                } else {
                    self.emit(I::I64Const(0));
                }
                self.emit(I::Call(self.utf8));
            }
            N::Get(id) => self.emit(I::LocalGet(id.0)),
            N::Neg(expr) if expr.ty == Scalar::JitFloat => {
                self.expr(expr)?;
                self.emit(I::I64Const(i64::MIN));
                self.emit(I::I64Xor); // flip the IEEE sign bit, including signed zero
            }
            N::Neg(expr) => {
                self.emit(I::I64Const(0));
                self.expr(expr)?;
                self.numeric(BinOp::Sub);
            }
            N::Not(expr) => {
                self.expr(expr)?;
                self.emit(I::I64Eqz);
                self.emit(I::I64ExtendI32U);
            }
            N::Binary(op, lhs, rhs) => {
                self.expr(lhs)?;
                if lhs.ty == Scalar::JitFloat {
                    self.emit(I::F64ReinterpretI64);
                    self.expr(rhs)?;
                    self.emit(I::F64ReinterpretI64);
                    use BinOp::*;
                    self.emit(match op {
                        Add => I::F64Add,
                        Sub => I::F64Sub,
                        Mul => I::F64Mul,
                        Div => I::F64Div,
                        Eq => I::F64Eq,
                        Ne => I::F64Ne,
                        Lt => I::F64Lt,
                        Le => I::F64Le,
                        Gt => I::F64Gt,
                        Ge => I::F64Ge,
                        _ => return Err("unrecognized checked float operation".into()),
                    });
                    self.emit(if expr.ty == Scalar::JitFloat {
                        I::I64ReinterpretF64
                    } else {
                        I::I64ExtendI32U
                    });
                } else if lhs.ty == Scalar::Str && matches!(op, BinOp::Eq | BinOp::Ne) {
                    self.emit(I::I32Const(2));
                    self.expr(rhs)?;
                    self.emit(I::Call(self.utf8));
                    if *op == BinOp::Ne {
                        self.emit(I::I64Eqz);
                        self.emit(I::I64ExtendI32U);
                    }
                } else if matches!(op, BinOp::And | BinOp::Or) {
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
                } else if let N::Int(rhs) = rhs.kind {
                    let range = bounds::value(lhs, &self.bounds, 6);
                    if range.fits(bounds::Bounds(rhs, rhs), *op) {
                        self.emit(I::I64Const(rhs));
                        self.emit(match op {
                            BinOp::Add => I::I64Add,
                            BinOp::Sub => I::I64Sub,
                            BinOp::Mul => I::I64Mul,
                            _ => unreachable!(),
                        });
                    } else if *op == BinOp::Rem && range.0 >= 0 && rhs > 1 {
                        self.nonnegative_rem(range.1, rhs);
                    } else {
                        self.numeric_literal(*op, rhs);
                    }
                } else {
                    self.expr(rhs)?;
                    self.numeric(*op);
                }
            }
            N::Assign(slot, bin, value) => {
                if let (Some(op), N::Int(rhs)) = (bin, &value.kind) {
                    // A checked literal has no effects to reorder.
                    self.emit(I::LocalGet(slot.0));
                    self.numeric_literal(*op, *rhs);
                } else {
                    // A compound update reads its place after RHS effects.
                    self.expr(value)?;
                    if let Some(op) = bin {
                        self.emit(I::LocalSet(self.scratch));
                        self.emit(I::LocalGet(slot.0));
                        self.emit(I::LocalGet(self.scratch));
                        self.numeric(*op);
                    }
                }
                self.emit(I::LocalSet(slot.0));
                self.emit(I::I64Const(0));
            }
            N::Call(id, args) => {
                for arg in args {
                    self.expr(arg)?;
                }
                self.emit(I::Call(function_index(*id, self.first_function)));
            }
            N::MathBits(op, arg) => {
                use crate::native_ir::math_bits::Op::*;
                self.expr(arg)?;
                match op {
                    To64 | From64 => {}
                    To32 => {
                        self.emit(I::F64ReinterpretI64);
                        self.emit(I::F32DemoteF64);
                        self.emit(I::I32ReinterpretF32);
                        self.emit(I::I64ExtendI32U);
                    }
                    From32 => {
                        self.emit(I::I32WrapI64);
                        self.emit(I::F32ReinterpretI32);
                        self.emit(I::F64PromoteF32);
                        self.emit(I::I64ReinterpretF64);
                    }
                }
            }
            N::Service(op, args) => {
                self.emit(I::I32Const(*op as i32));
                for arg in args {
                    self.expr(arg)?;
                }
                for _ in args.len()..5 {
                    self.emit(I::I64Const(0));
                }
                self.emit(I::Call(
                    self.service.ok_or("missing JIT native gateway binding")?,
                ));
            }
            N::TextData(op, args) => {
                self.emit(I::I32Const(*op as i32));
                for arg in args {
                    self.expr(arg)?;
                }
                for _ in args.len()..3 {
                    self.emit(I::I64Const(0));
                }
                self.emit(I::Call(self.text_data.ok_or("missing JIT text binding")?));
            }
            N::Vector(op, owner, args) => {
                // The owner place has no evaluation side effects. Read its
                // current handle only after evaluating the explicit operands.
                let mark = self.next_local;
                for arg in args {
                    self.expr(arg)?;
                    let slot = self.temp()?;
                    self.emit(I::LocalSet(slot));
                }
                self.emit(I::I32Const(*op as i32));
                self.emit(I::LocalGet(owner.0));
                for i in 0..2 {
                    if i < args.len() {
                        self.emit(I::LocalGet(mark + i as u32));
                    } else {
                        self.emit(I::I64Const(0));
                    }
                }
                self.emit(I::Call(1));
                self.next_local = mark;
            }
            N::Output(emission) => {
                self.output(emission)?;
                self.emit(I::I64Const(0));
            }
            N::Choice(cond, then, els) => {
                self.expr(cond)?;
                self.emit(I::I32WrapI64);
                self.open(I::If(BlockType::Result(ValType::I64)));
                self.expr(then)?;
                self.emit(I::Else);
                self.optional(els.as_deref())?;
                self.end();
            }
            N::Block(body) => self.block(body)?,
        }
        Ok(())
    }

    fn nonnegative_rem(&mut self, max: i64, d: i64) {
        if max < d {
            return;
        }
        let power = d as u64 + 1;
        if power.is_power_of_two() && (max as i128) < (d as i128) * (d as i128) {
            // With d=2^k-1, the high and low k-bit pieces add modulo d.
            // Below d*d their sum is strictly below 2*d, so correct once.
            self.emit(I::LocalTee(self.scratch));
            self.emit(I::I64Const(d));
            self.emit(I::I64And);
            self.emit(I::LocalGet(self.scratch));
            self.emit(I::I64Const(power.ilog2() as i64));
            self.emit(I::I64ShrU);
            self.emit(I::I64Add);
            self.emit(I::LocalTee(self.scratch));
            self.emit(I::I64Const(d));
            self.emit(I::I64Sub);
            self.emit(I::LocalGet(self.scratch));
            self.emit(I::LocalGet(self.scratch));
            self.emit(I::I64Const(d));
            self.emit(I::I64GeU);
            self.emit(I::Select);
        } else {
            self.emit(I::I64Const(d));
            self.emit(I::I64RemU);
        }
    }

    fn trap_if(&mut self) {
        self.emit(I::If(BlockType::Empty));
        self.emit(I::Unreachable);
        self.emit(I::End);
    }

    /// The right operand is a proven integer literal, so its sign/zero
    /// cannot change and evaluation cannot have effects. For addition or
    /// subtraction, a single signed comparison with the exact allowed
    /// interval endpoint suffices. All host-side bounds fit in i64.
    fn numeric_literal(&mut self, op: BinOp, rhs: i64) {
        use BinOp::*;
        match (op, rhs) {
            (Add | Sub | BitOr | BitXor, 0) | (Mul | Div, 1) | (BitAnd, -1) => {}
            (Mul | BitAnd, 0) | (Rem, 1) => {
                self.emit(I::Drop);
                self.emit(I::I64Const(0));
            }
            (Add | Sub, _) => {
                let (bound, test, operation) = match (op, rhs.is_positive()) {
                    (Add, true) => (i64::MAX - rhs, I::I64GtS, I::I64Add),
                    (Add, false) => (i64::MIN - rhs, I::I64LtS, I::I64Add),
                    (Sub, true) => (i64::MIN + rhs, I::I64LtS, I::I64Sub),
                    (Sub, false) => (i64::MAX + rhs, I::I64GtS, I::I64Sub),
                    _ => unreachable!("only checked add/sub"),
                };
                self.emit(I::LocalTee(self.scratch));
                self.emit(I::I64Const(bound));
                self.emit(test);
                self.trap_if();
                self.emit(I::LocalGet(self.scratch));
                self.emit(I::I64Const(rhs));
                self.emit(operation);
            }
            // The remainder instruction already traps for zero; signed
            // MIN % -1 is the only overflow that Wasm leaves untrapped.
            (Rem, -1) => {
                self.emit(I::I64Const(i64::MIN));
                self.emit(I::I64Eq);
                self.trap_if();
                self.emit(I::I64Const(0));
            }
            (Rem, _) => {
                self.emit(I::I64Const(rhs));
                self.emit(I::I64RemS);
            }
            _ => {
                self.emit(I::I64Const(rhs));
                self.numeric(op);
            }
        }
    }

    fn numeric(&mut self, op: BinOp) {
        use BinOp::*;
        let (a, b, result) = (self.scratch, self.scratch + 1, self.scratch + 2);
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
            Shl | Shr => {
                // Wasm masks the amount. Mikasa refuses one outside 0..=63.
                self.emit(I::LocalTee(b));
                self.emit(I::I64Const(63));
                self.emit(I::I64GtU);
                self.trap_if();
                self.emit(I::LocalGet(b));
                self.emit(if op == Shl { I::I64Shl } else { I::I64ShrS });
            }
            _ => {
                self.emit(match op {
                    Eq => I::I64Eq,
                    Ne => I::I64Ne,
                    Lt => I::I64LtS,
                    Gt => I::I64GtS,
                    Le => I::I64LeS,
                    Ge => I::I64GeS,
                    Add | Sub | Mul | Div | Rem | BitAnd | BitOr | BitXor | Shl | Shr | And
                    | Or => {
                        unreachable!("checked numeric operator")
                    }
                });
                self.emit(I::I64ExtendI32U);
            }
        }
    }

    fn text(&mut self, fd: i32, text: &str) {
        if !text.is_empty() {
            let id = self.strings.intern(text);
            self.emit(I::I32Const(fd));
            self.emit(I::I32Const(2));
            self.emit(I::I64Const(id));
            self.emit(I::Call(0));
        }
    }

    fn output(&mut self, emission: &Emission<'_>) -> Check<()> {
        let mark = self.next_local;
        for value in &emission.values {
            self.expr(value)?;
            let slot = self.temp()?;
            self.emit(I::LocalSet(slot));
        }
        let fd = if emission.output.stderr { 2 } else { 1 };
        for piece in &emission.pieces {
            match piece {
                Piece::Text(text) => self.text(fd, text),
                Piece::Value(index) => {
                    let kind = match emission.values[*index].ty {
                        Scalar::Int => 0,
                        Scalar::Bool => 1,
                        Scalar::Str => 2,
                        Scalar::Unit => 3,
                        Scalar::JitFloat => 4,
                        Scalar::Float32 => return Err("AOT-only binary32 lane in JIT".into()),
                        Scalar::JitJsonKeys | Scalar::JitNameList => {
                            return Err("cannot print name list handle".into())
                        }
                        Scalar::JitJsonDocument => return Err("cannot print JSON handle".into()),
                        Scalar::JitCsvRows | Scalar::JitCsvRow => {
                            return Err("cannot print CSV handle".into())
                        }
                        Scalar::VecInt
                        | Scalar::VecBool
                        | Scalar::VecVecInt
                        | Scalar::VecVecBool => return Err("cannot print vector handle".into()),
                    };
                    self.emit(I::I32Const(fd));
                    self.emit(I::I32Const(kind));
                    self.emit(I::LocalGet(mark + *index as u32));
                    self.emit(I::Call(0));
                }
            }
        }
        if emission.output.newline {
            self.text(fd, "\n");
        }
        self.next_local = mark;
        Ok(())
    }
}
