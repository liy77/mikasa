//! Direct AArch64 code from the checked scalar IR, written as an object file.
//!
//! A phone app is linked and signed by the platform's own tools, so this backend stops at
//! the object: machine code, constants and relocations, with no Rust, C or VM in between.
//! Every value is one 64-bit word, as in the x86-64 backend. Internal calls follow the
//! system's C convention for integers. Text is a pointer to its bytes, with the length in
//! the eight bytes before them and a zero after them, so a C function can read it.
//!
//! What needs an allocator or the system is a call into `runtime/mikasa_aot_rt.c`, which is
//! linked with the object. The hosted service gateway needs a companion process, which a
//! phone does not allow: programs that use it are refused here.
#![forbid(unsafe_code)]

mod asm;
mod object;

use crate::native_contract::{
    BROKEN_CONTRACT, NATIVE_CSV_FROM_BYTES, NATIVE_FS_HOST_WINDOWS, NATIVE_FS_LIST,
    NATIVE_FS_NAMES_GET, NATIVE_FS_NAMES_LEN, NATIVE_FS_READ, NATIVE_FS_STATUS, NATIVE_FS_WRITE,
    NATIVE_TEXT_FROM_BYTES, NATIVE_TEXT_PACK, NATIVE_TEXT_SLICE, NATIVE_TEXT_UNPACK,
};
use crate::native_ir::{
    math_bits,
    typed::{Block, Emission, Expr, ExprNode, Function, NativeOp, Piece, Program, Statement},
    FunctionId, Layout, Scalar as Ty,
};
use asm::{Cond, Label, Module, Place, FP, SP, ZERO};
use mikasa_syntax::{
    config::ConfigTarget,
    expr::BinOp,
    rust_forms::statics::{ADD, LOAD, STORE, SWAP},
};

/// The support library every object of this backend is linked with.
pub const RUNTIME: &str = concat!(
    include_str!("../runtime/mikasa_aot_rt.c"),
    "\n#define HOST_LIBC\n",
    include_str!("../runtime/mikasa_host.c")
);

pub const TARGETS: [&str; 8] = [
    "ios-arm64",
    "ios-simulator-arm64",
    "macos-arm64",
    "linux-arm64",
    "android-arm64",
    "freebsd-arm64",
    "netbsd-arm64",
    "openbsd-arm64",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Ios,
    IosSimulator,
    Macos,
    Linux,
    Android,
    FreeBsd,
    NetBsd,
    OpenBsd,
}

impl Target {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ios-arm64" | "ios" => Self::Ios,
            "ios-simulator-arm64" | "ios-simulator" => Self::IosSimulator,
            "macos-arm64" => Self::Macos,
            "linux-arm64" => Self::Linux,
            "android-arm64" => Self::Android,
            "freebsd-arm64" => Self::FreeBsd,
            "netbsd-arm64" => Self::NetBsd,
            "openbsd-arm64" => Self::OpenBsd,
            _ => return None,
        })
    }

    pub(crate) fn config(self) -> ConfigTarget<'static> {
        let system = match self {
            Self::Ios | Self::IosSimulator => "ios",
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::Android => "android",
            Self::FreeBsd => "freebsd",
            Self::NetBsd => "netbsd",
            Self::OpenBsd => "openbsd",
        };
        ConfigTarget::new(system, "aarch64", "unix", "native")
    }
}

type Check<T> = Result<T, String>;

/// Locals and temporaries of one function. A frame stays below the guard page of a thread.
const MAX_SLOTS: u32 = 1500;
/// Arguments in registers; the others go on the stack.
const REGISTERS: usize = 8;

pub(crate) fn compile(program: &mikasa_syntax::program::Program, target: Target) -> Check<Vec<u8>> {
    let layout = Layout::new(program)?;
    let checked = Program::check_backend(&layout, true)?;
    if checked.has_service {
        return Err(
            "this library runs in the companion process of hosted AOT, which an arm64 object \
             does not have; call the platform through #[link(name=\"...\",kind=\"static\")]"
                .into(),
        );
    }
    let module = Compiler::new(&layout, &checked).build(&checked)?;
    Ok(match target {
        Target::Linux | Target::Android | Target::FreeBsd | Target::NetBsd | Target::OpenBsd => {
            object::elf(&module)
        }
        Target::Ios | Target::IosSimulator | Target::Macos => object::mach_o(
            &module,
            match target {
                Target::Macos => object::Platform {
                    id: 1,
                    minimum: 13 << 16,
                },
                Target::Ios => object::Platform {
                    id: 2,
                    minimum: 16 << 16,
                },
                _ => object::Platform {
                    id: 7,
                    minimum: 16 << 16,
                },
            },
        ),
    })
}

struct Loop {
    next: Label,
    done: Label,
    /// Locals first written before the loop have a smaller birth than this.
    born: u32,
    /// Text went into one of them, so an iteration cannot forget what it made.
    keeps_text: bool,
}

struct Compiler<'a> {
    m: Module,
    layout: &'a Layout<'a>,
    entries: Vec<Label>,
    /// Bytes at the bottom of every frame for arguments that do not fit in registers.
    outgoing: u32,
    text_state: usize,
    stack_limit: usize,
    statics: usize,
    cells: u32,
    // The function being compiled.
    name: &'a str,
    result: Ty,
    next: u32,
    peak: u32,
    births: Vec<Option<u32>>,
    born: u32,
    loops: Vec<Loop>,
    leave: Label,
    arithmetic: Label,
    contract: Option<Label>,
}

impl<'a> Compiler<'a> {
    fn new(layout: &'a Layout<'a>, program: &Program<'_>) -> Self {
        let mut m = Module::default();
        let entries = program.functions.iter().map(|_| m.label()).collect();
        let widest = layout
            .functions
            .iter()
            .map(|f| f.params.len())
            .max()
            .unwrap_or(0);
        // Used and pinned bytes of the text arena, then the lowest stack address allowed.
        m.data = vec![0; 24];
        let text_state = m.define("mikasa_text_state", true, Place::Data(0));
        let stack_limit = m.define("mikasa_stack_limit", true, Place::Data(16));
        let statics = m.define("mika.statics", false, Place::Data(24));
        let (leave, arithmetic) = (m.label(), m.label());
        Self {
            m,
            layout,
            entries,
            outgoing: (widest.saturating_sub(REGISTERS) as u32 * 8).next_multiple_of(16),
            text_state,
            stack_limit,
            statics,
            cells: 0,
            name: "main",
            result: Ty::Unit,
            next: 0,
            peak: 0,
            births: Vec::new(),
            born: 0,
            loops: Vec::new(),
            leave,
            arithmetic,
            contract: None,
        }
    }

    fn build(mut self, program: &Program<'_>) -> Check<Module> {
        for (i, function) in program.functions.iter().enumerate() {
            let layout = self.layout;
            let definition = &layout.functions[i];
            self.name = definition.name;
            self.result = definition.result;
            self.m.bind(self.entries[i]);
            let at = Place::Text(self.m.here());
            self.m
                .define(&format!("mika.{}", definition.name), false, at);
            let link = match (function.body.stmts.first(), &function.body.tail) {
                (Some(Statement::Eval(call)), _) => Some(call),
                (None, Some(call)) => Some(&**call),
                _ => None,
            };
            let link = link.and_then(|call| match call.kind {
                ExprNode::NativeText(NativeOp::StaticLink(link), _) => Some(link),
                _ => None,
            });
            match link {
                Some(link) => self.foreign(link),
                None => self.function(function, None),
            }
            .map_err(|e| format!("in `{}`: {e}", definition.name))?;
        }
        let at = Place::Text(self.m.here());
        self.m.define("mikasa_main", true, at);
        self.name = "main";
        self.result = Ty::Unit;
        self.function(&program.top, Some(program.main))?;
        self.m.data.resize(24 + self.cells as usize * 8, 0);
        self.m.resolve()?;
        Ok(self.m)
    }

    fn slot(&mut self) -> Check<u32> {
        if self.next >= MAX_SLOTS {
            return Err(format!("native function exceeds {MAX_SLOTS} live values"));
        }
        self.next += 1;
        self.peak = self.peak.max(self.next);
        Ok(self.next - 1)
    }

    fn at(&self, slot: u32) -> u32 {
        self.outgoing + slot * 8
    }

    fn get(&mut self, rt: u32, slot: u32) {
        let at = self.at(slot);
        self.m.load(rt, SP, at);
    }

    fn put(&mut self, rt: u32, slot: u32) {
        let at = self.at(slot);
        self.m.store(rt, SP, at);
    }

    /// Records the first write of a local, or that text outlives the loops around it.
    fn written(&mut self, local: u32, ty: Ty) {
        match self.births[local as usize] {
            None => {
                self.births[local as usize] = Some(self.born);
                self.born += 1;
            }
            Some(born) if ty == Ty::Str => {
                for l in &mut self.loops {
                    l.keeps_text |= born < l.born;
                }
            }
            Some(_) => {}
        }
    }

    /// `then` is given only for the entry: the main function to call after the statements.
    fn function(&mut self, f: &Function<'_>, then: Option<Option<FunctionId>>) -> Check<()> {
        if f.locals >= MAX_SLOTS {
            return Err(format!("native function exceeds {MAX_SLOTS} live values"));
        }
        self.next = f.locals;
        self.peak = f.locals;
        self.births = vec![None; f.locals as usize];
        self.born = 0;
        self.loops.clear();
        self.leave = self.m.label();
        self.arithmetic = self.m.label();
        self.contract = None;
        let deep = self.m.label();

        self.m.emit(0xa9bf_7bfd); // stp x29,x30,[sp,#-16]!
        self.m.emit(0x9100_03fd); // mov x29,sp
        let frame = self.m.text.len();
        self.m.emit(0xd280_0010); // movz x16,#frame
        self.m.emit(0xcb30_63ff); // sub sp,sp,x16
        let limit = self.stack_limit;
        self.m.address(9, limit);
        self.m.load(9, 9, 0);
        self.m.emit(0x9100_03ea); // mov x10,sp
        self.m.compare(10, 9);
        self.m.branch(Cond::Ls, deep);

        for i in 0..f.params {
            if (i as usize) < REGISTERS {
                self.put(i, i);
            } else {
                self.m.load(9, FP, 16 + (i - REGISTERS as u32) * 8);
                self.put(9, i);
            }
            self.births[i as usize] = Some(self.born);
            self.born += 1;
        }
        let mark = self.slot()?;
        let pinned = self.slot()?;
        self.mark(mark, Some(pinned));

        for statement in &f.body.stmts {
            self.statement(statement)?;
        }
        if let Some(tail) = &f.body.tail {
            self.expr(tail)?;
        }
        if let Some(main) = then {
            if let Some(main) = main {
                let entry = self.entries[main.0];
                self.m.call(entry);
            }
            self.m.constant(0, 0);
        }
        self.m.bind(self.leave);
        // Text made here that the caller cannot see is forgotten. A function that returns
        // nothing may have put text into a vector it was lent.
        let lent = self.result == Ty::Unit
            && then.is_none()
            && self.layout.functions.iter().any(|d| {
                d.name == self.name
                    && (0..d.params.len()).any(|i| self.layout.arg_types[d.arg_start + i].is_vec())
            });
        let state = self.text_state;
        self.m.address(9, state);
        if self.result == Ty::Str {
            self.get(10, pinned);
            self.m.store(10, 9, 8);
        } else if self.result.is_vec() || lent {
            self.release_kept(mark);
        } else {
            self.get(10, mark);
            self.m.store(10, 9, 0);
            self.get(10, pinned);
            self.m.store(10, 9, 8);
        }
        self.m.emit(0x9100_03bf); // mov sp,x29
        self.m.emit(0xa8c1_7bfd); // ldp x29,x30,[sp],#16
        self.m.emit(0xd65f_03c0); // ret

        self.m.bind(self.arithmetic);
        self.m.call_symbol("mikasa_rt_arithmetic");
        self.m.bind(deep);
        self.m.call_symbol("mikasa_rt_deep");
        if let Some(contract) = self.contract {
            self.m.bind(contract);
            let name = self.m.string(self.name);
            self.m.address(0, name);
            self.m.call_symbol("mikasa_rt_contract");
        }
        let bytes = (self.outgoing + self.peak * 8).next_multiple_of(16);
        self.m.text[frame] |= bytes << 5;
        Ok(())
    }

    /// A call to a function that the platform linker provides, under Mikasa's convention.
    fn foreign(&mut self, link: &str) -> Check<()> {
        let bad = || "invalid static link declaration".to_owned();
        let (symbol, signature) = link.split_once('|').ok_or_else(bad)?;
        let (result, arguments) = signature.split_once('(').ok_or_else(bad)?;
        let arguments = arguments.strip_suffix(')').ok_or_else(bad)?;
        let lanes: Vec<&str> = arguments.split(',').filter(|a| !a.is_empty()).collect();
        if lanes.len() > REGISTERS {
            return Err(format!(
                "a statically linked function takes at most {REGISTERS} arguments"
            ));
        }
        self.arithmetic = self.m.label();
        self.m.emit(0xa9bf_7bfd); // stp x29,x30,[sp,#-16]!
        self.m.emit(0x9100_03fd); // mov x29,sp
        let (mut words, mut floats) = (0, 0);
        for (i, lane) in (0u32..).zip(&lanes) {
            match *lane {
                "f64" => {
                    self.m.two(0x9e67_0000, floats, i); // fmov d,x
                    floats += 1;
                }
                "f32" => {
                    self.m.two(0x1e27_0000, floats, i); // fmov s,w
                    floats += 1;
                }
                lane => {
                    if let Some(extend) = Self::extend(lane) {
                        // The value has to survive the narrowing, or the call is refused.
                        self.m.two(extend, 9, i);
                        self.m.compare(9, i);
                        let stop = self.arithmetic;
                        self.m.branch(Cond::Ne, stop);
                    }
                    self.m.mov(words, i);
                    words += 1;
                }
            }
        }
        self.m.call_symbol(symbol);
        match result {
            "void" => self.m.constant(0, 0),
            "f64" => self.m.two(0x9e66_0000, 0, 0), // fmov x0,d0
            "f32" => self.m.two(0x1e26_0000, 0, 0), // fmov w0,s0
            "bool" => self.m.two(0x9240_0000, 0, 0), // and x0,x0,#1
            "str" => self.m.call_symbol("mikasa_rt_text_from_c"),
            lane => {
                if let Some(extend) = Self::extend(lane) {
                    self.m.two(extend, 0, 0);
                }
            }
        }
        self.m.emit(0xa8c1_7bfd); // ldp x29,x30,[sp],#16
        self.m.emit(0xd65f_03c0); // ret
        self.m.bind(self.arithmetic);
        self.m.call_symbol("mikasa_rt_arithmetic");
        Ok(())
    }

    /// The instruction that widens a C integer narrower than a word.
    fn extend(lane: &str) -> Option<u32> {
        Some(match lane {
            "i32" => 0x9340_7c00,
            "i16" => 0x9340_3c00,
            "i8" => 0x9340_1c00,
            "u32" => 0xd340_7c00,
            "u16" => 0xd340_3c00,
            "u8" => 0xd340_1c00,
            // Signed on Apple's arm64 and unsigned on Linux's: ASCII is what both share.
            "char" => 0xd340_1800,
            _ => return None,
        })
    }

    // ----- text arena

    fn mark(&mut self, used: u32, pinned: Option<u32>) {
        let state = self.text_state;
        self.m.address(9, state);
        self.m.load(10, 9, 0);
        self.put(10, used);
        if let Some(pinned) = pinned {
            self.m.load(10, 9, 8);
            self.put(10, pinned);
        }
    }

    /// X9 = the arena state. Goes back to the mark unless text was packed after it.
    fn release_kept(&mut self, mark: u32) {
        let keep = self.m.label();
        self.get(10, mark);
        self.m.load(11, 9, 8);
        self.m.compare(11, 10);
        self.m.branch(Cond::Hi, keep);
        self.m.store(10, 9, 0);
        self.m.bind(keep);
    }

    // ----- statements

    fn block(&mut self, block: &Block<'_>) -> Check<()> {
        for statement in &block.stmts {
            self.statement(statement)?;
        }
        if let Some(tail) = &block.tail {
            self.expr(tail)?;
        }
        Ok(())
    }

    fn statement(&mut self, statement: &Statement<'_>) -> Check<()> {
        use Statement as S;
        match statement {
            S::Store(local, value) => {
                self.expr(value)?;
                self.written(local.0, value.ty);
                self.put(0, local.0);
            }
            S::Return(value) => {
                match value {
                    Some(value) => self.expr(value)?,
                    None => self.m.constant(0, 0),
                }
                let leave = self.leave;
                self.m.jump(leave);
            }
            S::Eval(value) => self.expr(value)?,
            S::IncDec(local, up) => {
                self.get(0, local.0);
                // adds/subs x0,x0,#1
                self.m.emit(if *up { 0xb100_0400 } else { 0xf100_0400 });
                self.overflow();
                self.put(0, local.0);
            }
            S::Block(block) => self.block(block)?,
            S::If { cond, then, els } => {
                let otherwise = self.m.label();
                self.branch_on(cond, false, otherwise)?;
                self.block(then)?;
                if let Some(els) = els {
                    let done = self.m.label();
                    self.m.jump(done);
                    self.m.bind(otherwise);
                    self.statement(els)?;
                    self.m.bind(done);
                } else {
                    self.m.bind(otherwise);
                }
            }
            S::Loop { cond, body } => {
                let (head, check) = (self.m.label(), self.m.label());
                let mark = self.enter_loop()?;
                if cond.is_some() {
                    self.m.jump(check);
                }
                self.m.bind(head);
                self.block(body)?;
                let done = self.end_iteration(mark);
                self.m.bind(check);
                match cond {
                    Some(cond) => self.branch_on(cond, true, head)?,
                    None => self.m.jump(head),
                }
                self.m.bind(done);
                self.next = mark;
            }
            S::Range {
                counter,
                limit,
                start,
                end,
                inclusive,
                body,
            } => {
                self.expr(start)?;
                self.written(counter.0, Ty::Int);
                self.put(0, counter.0);
                self.expr(end)?;
                self.written(limit.0, Ty::Int);
                self.put(0, limit.0);
                let head = self.m.label();
                let mark = self.enter_loop()?;
                let done = self.loops.last().ok_or("internal: no loop")?.done;
                self.get(1, counter.0);
                self.m.compare(1, 0);
                self.m
                    .branch(if *inclusive { Cond::Gt } else { Cond::Ge }, done);
                self.m.bind(head);
                self.block(body)?;
                let done = self.end_iteration(mark);
                self.get(0, counter.0);
                self.get(1, limit.0);
                // Compare first: an inclusive range may end at the largest integer.
                self.m.compare(0, 1);
                self.m.branch(Cond::Ge, done);
                self.m.emit(0x9100_0400); // add x0,x0,#1
                self.put(0, counter.0);
                if *inclusive {
                    self.m.jump(head);
                } else {
                    self.m.compare(0, 1);
                    self.m.branch(Cond::Lt, head);
                }
                self.m.bind(done);
                self.next = mark;
            }
            S::Break | S::Continue => {
                let l = self.loops.last().ok_or("break/continue outside a loop")?;
                let to = if matches!(statement, S::Break) {
                    l.done
                } else {
                    l.next
                };
                self.m.jump(to);
            }
        }
        Ok(())
    }

    fn enter_loop(&mut self) -> Check<u32> {
        let mark = self.slot()?;
        // The limit of a range is still in X0; `mark` leaves it alone.
        self.mark(mark, None);
        let (next, done) = (self.m.label(), self.m.label());
        self.loops.push(Loop {
            next,
            done,
            born: self.born,
            keeps_text: false,
        });
        Ok(mark)
    }

    /// Binds the target of `continue`, forgets the iteration's text and closes the scope.
    fn end_iteration(&mut self, mark: u32) -> Label {
        let l = self.loops.pop().expect("a loop was entered");
        self.m.bind(l.next);
        if !l.keeps_text {
            let state = self.text_state;
            self.m.address(9, state);
            self.release_kept(mark);
        }
        l.done
    }

    /// Conditions go straight to flags, without making a bool to test it again.
    fn branch_on(&mut self, cond: &Expr<'_>, when: bool, to: Label) -> Check<()> {
        match &cond.kind {
            ExprNode::Bool(value) => {
                if *value == when {
                    self.m.jump(to);
                }
                return Ok(());
            }
            ExprNode::Not(inner) => return self.branch_on(inner, !when, to),
            ExprNode::Binary(op @ (BinOp::And | BinOp::Or), a, b) => {
                let decisive = *op == BinOp::Or;
                if decisive == when {
                    self.branch_on(a, when, to)?;
                    self.branch_on(b, when, to)?;
                } else {
                    let skip = self.m.label();
                    self.branch_on(a, decisive, skip)?;
                    self.branch_on(b, when, to)?;
                    self.m.bind(skip);
                }
                return Ok(());
            }
            ExprNode::Binary(op, a, b) if a.ty != Ty::Str && !a.ty.is_float() => {
                if let Some(flag) = signed(*op) {
                    self.compare(a, b)?;
                    // The conditions come in pairs that differ in the lowest bit.
                    self.m.branch(if when { flag } else { inverse(flag) }, to);
                    return Ok(());
                }
            }
            _ => {}
        }
        self.expr(cond)?;
        if when {
            self.m.if_not_zero(0, to);
        } else {
            self.m.if_zero(0, to);
        }
        Ok(())
    }

    // ----- expressions: the value ends in X0

    /// Leaves `a` in X0 and `b` in X1, evaluated in that order.
    fn pair(&mut self, a: &Expr<'_>, b: &Expr<'_>) -> Check<()> {
        self.expr(a)?;
        match &b.kind {
            ExprNode::Int(n) => self.m.constant(1, *n),
            ExprNode::Get(local) => self.get(1, local.0),
            _ => {
                let scope = self.next;
                let kept = self.slot()?;
                self.put(0, kept);
                self.expr(b)?;
                self.m.mov(1, 0);
                self.get(0, kept);
                self.next = scope;
            }
        }
        Ok(())
    }

    fn compare(&mut self, a: &Expr<'_>, b: &Expr<'_>) -> Check<()> {
        if let ExprNode::Int(n) = b.kind {
            self.expr(a)?;
            if !self.m.compare_small(0, n) {
                self.m.constant(1, n);
                self.m.compare(0, 1);
            }
        } else {
            self.pair(a, b)?;
            self.m.compare(0, 1);
        }
        Ok(())
    }

    fn overflow(&mut self) {
        let stop = self.arithmetic;
        self.m.branch(Cond::Vs, stop);
    }

    /// Evaluates every argument in order, then puts them where the C convention wants them.
    fn arguments(&mut self, args: &[Expr<'_>]) -> Check<()> {
        if let [only] = args {
            return self.expr(only);
        }
        let scope = self.next;
        let mut slots = Vec::with_capacity(args.len());
        for arg in args {
            self.expr(arg)?;
            let slot = self.slot()?;
            self.put(0, slot);
            slots.push(slot);
        }
        for (i, slot) in (0u32..).zip(slots) {
            if (i as usize) < REGISTERS {
                self.get(i, slot);
            } else {
                self.get(9, slot);
                self.m.store(9, SP, (i - REGISTERS as u32) * 8);
            }
        }
        self.next = scope;
        Ok(())
    }

    fn expr(&mut self, expr: &Expr<'_>) -> Check<()> {
        use ExprNode as N;
        match &expr.kind {
            N::Int(n) => self.m.constant(0, *n),
            N::FloatBits(bits) => self.m.constant(0, *bits as i64),
            N::Bool(b) => self.m.constant(0, i64::from(*b)),
            N::Str(text) => {
                let id = self.m.string(text);
                self.m.address(0, id);
            }
            N::Get(local) => self.get(0, local.0),
            N::Utf8(text, None) => {
                self.expr(text)?;
                self.m.emit(0xf85f_8000); // ldur x0,[x0,#-8]
            }
            N::Utf8(text, Some(index)) => {
                self.pair(text, index)?;
                let (missing, done) = (self.m.label(), self.m.label());
                self.m.emit(0xf85f_8009); // ldur x9,[x0,#-8]
                self.m.compare(1, 9);
                self.m.branch(Cond::Hs, missing); // unsigned, so negatives too
                self.m.three(0x3860_6800, 0, 0, 1); // ldrb w0,[x0,x1]
                self.m.jump(done);
                self.m.bind(missing);
                self.m.constant(0, -1);
                self.m.bind(done);
            }
            N::Neg(value) => {
                self.expr(value)?;
                match value.ty {
                    Ty::JitFloat => self.m.emit(0xd241_0000), // eor x0,x0,#sign
                    Ty::Float32 => self.m.emit(0x5201_0000),  // eor w0,w0,#sign
                    _ => {
                        self.m.three(0xeb00_0000, 0, ZERO, 0); // negs x0,x0
                        self.overflow();
                    }
                }
            }
            N::Not(value) => {
                self.expr(value)?;
                self.m.emit(0xd240_0000); // eor x0,x0,#1
            }
            N::Binary(op, a, b) => self.binary(*op, a, b)?,
            N::Assign(local, op, value) => {
                self.expr(value)?;
                if let Some(op) = op {
                    self.m.mov(1, 0);
                    self.get(0, local.0);
                    if value.ty.is_float() {
                        self.float_binary(value.ty, *op)?;
                    } else {
                        self.integer(*op)?;
                    }
                }
                self.written(local.0, value.ty);
                self.put(0, local.0);
                self.m.constant(0, 0);
            }
            N::Call(id, args) => {
                self.arguments(args)?;
                let entry = self.entries[id.0];
                self.m.call(entry);
            }
            N::Vector(op, owner, args) => {
                let scope = self.next;
                let mut slots = Vec::new();
                for arg in args {
                    self.expr(arg)?;
                    let slot = self.slot()?;
                    self.put(0, slot);
                    slots.push(slot);
                }
                // The owner is read after its operands ran.
                self.get(1, owner.0);
                for i in 0..2 {
                    match slots.get(i) {
                        Some(&slot) => self.get(2 + i as u32, slot),
                        None => self.m.constant(2 + i as u32, 0),
                    }
                }
                self.m.constant(0, *op as i64);
                self.m.call_symbol("mikasa_rt_vector");
                self.next = scope;
            }
            N::MathBits(op, value) => {
                self.expr(value)?;
                if matches!(op, math_bits::Op::From32 | math_bits::Op::To32) {
                    self.m.emit(0x2a00_03e0); // mov w0,w0
                }
            }
            N::NativeText(op, args) => self.native(*op, args, expr.ty)?,
            N::NativeExit(status) => {
                self.expr(status)?;
                self.m.call_symbol("mikasa_rt_exit");
            }
            N::Output(emission) => self.output(emission)?,
            N::Choice(cond, then, els) => {
                let (otherwise, done) = (self.m.label(), self.m.label());
                self.branch_on(cond, false, otherwise)?;
                self.expr(then)?;
                self.m.jump(done);
                self.m.bind(otherwise);
                match els {
                    Some(els) => self.expr(els)?,
                    None => self.m.constant(0, 0),
                }
                self.m.bind(done);
            }
            N::Block(block) => {
                self.block(block)?;
                if block.tail.is_none() {
                    self.m.constant(0, 0);
                }
            }
            N::Service(..) | N::TextData(..) => {
                return Err("this operation has no arm64 form".into())
            }
        }
        Ok(())
    }

    fn binary(&mut self, op: BinOp, a: &Expr<'_>, b: &Expr<'_>) -> Check<()> {
        if matches!(op, BinOp::And | BinOp::Or) {
            let done = self.m.label();
            self.expr(a)?;
            if op == BinOp::And {
                self.m.if_zero(0, done);
            } else {
                self.m.if_not_zero(0, done);
            }
            self.expr(b)?;
            self.m.bind(done);
            return Ok(());
        }
        if a.ty.is_float() {
            self.pair(a, b)?;
            return self.float_binary(a.ty, op);
        }
        if a.ty == Ty::Str {
            self.pair(a, b)?;
            self.m.call_symbol("mikasa_rt_text_equal");
            if op == BinOp::Ne {
                self.m.emit(0xd240_0000); // eor x0,x0,#1
            }
            return Ok(());
        }
        if let Some(flag) = signed(op) {
            self.compare(a, b)?;
            self.m.set(0, flag);
            return Ok(());
        }
        // How the contract pass writes a condition that does not hold.
        if let (ExprNode::Int(BROKEN_CONTRACT), ExprNode::Int(0)) = (&a.kind, &b.kind) {
            let stop = match self.contract {
                Some(stop) => stop,
                None => *self.contract.insert(self.m.label()),
            };
            self.m.jump(stop);
            return Ok(());
        }
        self.pair(a, b)?;
        self.integer(op)
    }

    /// X0 = X0 op X1, checked.
    fn integer(&mut self, op: BinOp) -> Check<()> {
        let stop = self.arithmetic;
        match op {
            BinOp::Add => {
                self.m.three(0xab00_0000, 0, 0, 1);
                self.overflow();
            }
            BinOp::Sub => {
                self.m.three(0xeb00_0000, 0, 0, 1);
                self.overflow();
            }
            BinOp::Mul => {
                self.m.three(0x9b40_7c00, 9, 0, 1); // smulh x9,x0,x1
                self.m.three(0x9b00_7c00, 0, 0, 1); // mul x0,x0,x1
                self.m.three(0xeb80_fc00, ZERO, 9, 0); // cmp x9,x0,asr #63
                self.m.branch(Cond::Ne, stop);
            }
            BinOp::Div | BinOp::Rem => {
                self.m.if_zero(1, stop);
                self.m.compare_small(1, -1);
                self.m.emit(0xfa41_0800); // ccmp x0,#1,#0,eq
                self.m.branch(Cond::Vs, stop); // only MIN - 1 overflows
                self.m.three(0x9ac0_0c00, 9, 0, 1); // sdiv x9,x0,x1
                if op == BinOp::Div {
                    self.m.mov(0, 9);
                } else {
                    self.m.three(0x9b00_8000, 0, 9, 1); // msub x0,x9,x1,x0
                }
            }
            BinOp::BitAnd => self.m.three(0x8a00_0000, 0, 0, 1),
            BinOp::BitOr => self.m.three(0xaa00_0000, 0, 0, 1),
            BinOp::BitXor => self.m.three(0xca00_0000, 0, 0, 1),
            BinOp::Shl | BinOp::Shr => {
                self.m.compare_small(1, 63);
                self.m.branch(Cond::Hi, stop);
                self.m.three(
                    if op == BinOp::Shl {
                        0x9ac0_2000
                    } else {
                        0x9ac0_2800
                    },
                    0,
                    0,
                    1,
                );
            }
            _ => return Err("unsupported integer operator".into()),
        }
        Ok(())
    }

    fn float_in(&mut self, ty: Ty, fd: u32, rn: u32) {
        let op = if ty == Ty::Float32 {
            0x1e27_0000
        } else {
            0x9e67_0000
        };
        self.m.two(op, fd, rn);
    }

    fn float_out(&mut self, ty: Ty) {
        self.m.emit(if ty == Ty::Float32 {
            0x1e26_0000
        } else {
            0x9e66_0000
        });
    }

    /// X0 = X0 op X1 on the bits of two floats.
    fn float_binary(&mut self, ty: Ty, op: BinOp) -> Check<()> {
        if op == BinOp::Rem {
            self.m.call_symbol(if ty == Ty::Float32 {
                "mikasa_rt_rem32"
            } else {
                "mikasa_rt_rem64"
            });
            return Ok(());
        }
        let double = if ty == Ty::Float32 { 0 } else { 1 << 22 };
        self.float_in(ty, 0, 0);
        self.float_in(ty, 1, 1);
        let flag = match op {
            BinOp::Eq => Some(Cond::Eq),
            BinOp::Ne => Some(Cond::Ne),
            // The flags of an unordered comparison satisfy none of these.
            BinOp::Lt => Some(Cond::Mi),
            BinOp::Le => Some(Cond::Ls),
            BinOp::Gt => Some(Cond::Gt),
            BinOp::Ge => Some(Cond::Ge),
            _ => None,
        };
        if let Some(flag) = flag {
            self.m.emit(0x1e21_2000 | double); // fcmp 0,1
            self.m.set(0, flag);
            return Ok(());
        }
        let op = match op {
            BinOp::Add => 0x1e20_2800,
            BinOp::Sub => 0x1e20_3800,
            BinOp::Mul => 0x1e20_0800,
            BinOp::Div => 0x1e20_1800,
            _ => return Err("unsupported float operator".into()),
        };
        self.m.three(op | double, 0, 0, 1);
        self.float_out(ty);
        Ok(())
    }

    fn cast(&mut self, from: Ty, to: Ty) {
        match (from, to) {
            (Ty::Int, Ty::Int) => {}
            (Ty::Int, to) => {
                self.m.emit(if to == Ty::Float32 {
                    0x9e22_0000 // scvtf s0,x0
                } else {
                    0x9e62_0000 // scvtf d0,x0
                });
                self.float_out(to);
            }
            (from, Ty::Int) => {
                // Saturates, and turns NaN into zero, as Mikasa's cast does.
                self.float_in(from, 0, 0);
                self.m.emit(if from == Ty::Float32 {
                    0x9e38_0000 // fcvtzs x0,s0
                } else {
                    0x9e78_0000 // fcvtzs x0,d0
                });
            }
            (from, to) if from != to => {
                self.float_in(from, 0, 0);
                self.m.emit(if to == Ty::Float32 {
                    0x1e62_4000 // fcvt s0,d0
                } else {
                    0x1e22_c000 // fcvt d0,s0
                });
                self.float_out(to);
            }
            _ => {}
        }
    }

    fn native(&mut self, op: NativeOp<'_>, args: &[Expr<'_>], ty: Ty) -> Check<()> {
        match op {
            NativeOp::Concat => {
                self.pair(&args[0], &args[1])?;
                self.m.call_symbol("mikasa_rt_text_join");
            }
            NativeOp::Cast => {
                self.expr(&args[0])?;
                self.cast(args[0].ty, ty);
            }
            NativeOp::FloatMethod("int_abs") => {
                self.expr(&args[0])?;
                self.m.call_symbol("mikasa_rt_int_abs");
            }
            NativeOp::FloatMethod(name) => {
                self.expr(&args[0])?;
                let narrow = args[0].ty == Ty::Float32;
                self.m
                    .call_symbol(&format!("mikasa_rt_{name}{}", if narrow { 32 } else { 64 }));
            }
            NativeOp::StaticCell(name) => {
                let ExprNode::Int(cell) = args[0].kind else {
                    return Err("invalid private static cell".into());
                };
                let cell = u32::try_from(cell).map_err(|_| "invalid private static cell")?;
                if let Some(value) = args.get(1) {
                    self.expr(value)?;
                }
                self.cells = self.cells.max(cell + 1);
                let statics = self.statics;
                self.m.address(9, statics);
                if cell > 0 {
                    self.m.constant(10, i64::from(cell) * 8);
                    self.m.three(0x8b00_0000, 9, 9, 10);
                }
                match name {
                    LOAD => self.m.emit(0xc8df_fd20),  // ldar x0,[x9]
                    STORE => self.m.emit(0xc89f_fd20), // stlr x0,[x9]
                    SWAP | ADD => {
                        let again = self.m.label();
                        self.m.bind(again);
                        self.m.emit(0xc85f_fd2a); // ldaxr x10,[x9]
                        if name == ADD {
                            self.m.three(0x8b00_0000, 11, 10, 0);
                        } else {
                            self.m.mov(11, 0);
                        }
                        self.m.emit(0xc80c_fd2b); // stlxr w12,x11,[x9]
                        self.m.if_not_zero(12, again);
                        self.m.mov(0, 10);
                    }
                    _ => return Err("invalid private static cell operation".into()),
                }
                if name == STORE {
                    self.m.constant(0, 0);
                }
            }
            NativeOp::StaticLink(_) => {
                return Err("a static link must be the first statement of its function".into())
            }
            NativeOp::Private(name) => {
                let symbol = match name {
                    NATIVE_TEXT_PACK => {
                        self.expr(&args[0])?;
                        let state = self.text_state;
                        self.m.address(9, state);
                        self.m.load(10, 9, 0);
                        self.m.store(10, 9, 8);
                        return Ok(());
                    }
                    NATIVE_TEXT_UNPACK => return self.expr(&args[0]),
                    NATIVE_FS_HOST_WINDOWS => {
                        self.m.constant(0, 0);
                        return Ok(());
                    }
                    NATIVE_TEXT_SLICE => "mikasa_rt_text_slice",
                    NATIVE_TEXT_FROM_BYTES
                    | NATIVE_CSV_FROM_BYTES
                    | crate::native_contract::NATIVE_TEXT_JOIN_BYTES => "mikasa_rt_text_from_bytes",
                    crate::native_contract::NATIVE_TEXT_CUT => "mikasa_rt_text_cut",
                    NATIVE_FS_STATUS => "mikasa_rt_fs_status",
                    NATIVE_FS_READ => "mikasa_rt_fs_read",
                    NATIVE_FS_WRITE => "mikasa_rt_fs_write",
                    NATIVE_FS_LIST => "mikasa_rt_fs_list",
                    NATIVE_FS_NAMES_LEN => "mikasa_rt_fs_names_len",
                    NATIVE_FS_NAMES_GET => "mikasa_rt_fs_names_get",
                    crate::native_contract::NATIVE_FS_OP => "mikasa_rt_fs_op",
                    crate::native_contract::NATIVE_HOST_OP => "mikasa_rt_host_op",
                    crate::native_contract::NATIVE_HOST_TEXT => "mikasa_rt_host_text",
                    name => {
                        let Some(clock) = crate::native_time::TimeOp::from_private(name) else {
                            return Err(format!(
                                "{name} is not available in an arm64 object: threads and shared \
                                 atomics are x86-64 only"
                            ));
                        };
                        match args {
                            [] => self.m.constant(0, 0),
                            args => self.arguments(args)?,
                        }
                        self.m.constant(1, clock as i64);
                        "mikasa_rt_time"
                    }
                };
                if !args.is_empty() && symbol != "mikasa_rt_time" {
                    self.arguments(args)?;
                }
                self.m.call_symbol(symbol);
            }
        }
        Ok(())
    }

    /// Runs every operand before writing any byte.
    fn output(&mut self, emission: &Emission<'_>) -> Check<()> {
        let scope = self.next;
        let mut slots = Vec::with_capacity(emission.values.len());
        for value in &emission.values {
            self.expr(value)?;
            let slot = self.slot()?;
            self.put(0, slot);
            slots.push(slot);
        }
        let fd = if emission.output.stderr { 2 } else { 1 };
        for piece in &emission.pieces {
            match piece {
                Piece::Text(text) => self.write_text(fd, text),
                Piece::Value(i) => {
                    let kind = match emission.values[*i].ty {
                        Ty::Int => 0,
                        Ty::Bool => 1,
                        Ty::Str => 2,
                        Ty::Unit => 3,
                        Ty::JitFloat => 4,
                        Ty::Float32 => 5,
                        _ => return Err("cannot print a storage handle".into()),
                    };
                    self.m.constant(0, fd);
                    self.m.constant(1, kind);
                    self.get(2, slots[*i]);
                    self.m.call_symbol("mikasa_rt_write");
                }
            }
        }
        if emission.output.newline {
            self.write_text(fd, "\n");
        }
        self.m.constant(0, 0);
        self.next = scope;
        Ok(())
    }

    fn write_text(&mut self, fd: i64, text: &str) {
        if !text.is_empty() {
            let id = self.m.string(text);
            self.m.address(2, id);
            self.m.constant(0, fd);
            self.m.constant(1, 2);
            self.m.call_symbol("mikasa_rt_write");
        }
    }
}

fn signed(op: BinOp) -> Option<Cond> {
    Some(match op {
        BinOp::Eq => Cond::Eq,
        BinOp::Ne => Cond::Ne,
        BinOp::Lt => Cond::Lt,
        BinOp::Le => Cond::Le,
        BinOp::Gt => Cond::Gt,
        BinOp::Ge => Cond::Ge,
        _ => return None,
    })
}

fn inverse(cond: Cond) -> Cond {
    match cond {
        Cond::Eq => Cond::Ne,
        Cond::Ne => Cond::Eq,
        Cond::Lt => Cond::Ge,
        Cond::Ge => Cond::Lt,
        Cond::Gt => Cond::Le,
        Cond::Le => Cond::Gt,
        other => other,
    }
}
