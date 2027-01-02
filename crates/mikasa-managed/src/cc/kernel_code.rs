//! `#[kernel]` functions: numeric code over unboxed integers and floats.
//!
//! A kernel is `fn(args: *const u64) -> u64`. Values travel in RAX as raw bits and locals
//! live below RBP. R15 still holds the runtime context.

use super::*;
use mikasa_syntax::expr::{AssignOp, BinOp, ExprKind as E, Literal, Pattern, UnOp};

const CTX: R = R(15);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum K {
    Int,
    Float,
    Bool,
    Unit,
}

impl K {
    fn of(t: &Ty) -> Option<K> {
        match t {
            Ty::Int => Some(K::Int),
            Ty::Float => Some(K::Float),
            Ty::Bool => Some(K::Bool),
            Ty::Unit => Some(K::Unit),
            _ => None,
        }
    }
    fn code(self) -> u64 {
        match self {
            K::Float => kernel::FLOAT,
            K::Bool => kernel::BOOL,
            _ => kernel::INT,
        }
    }
}

/// Names of the functions marked `#[kernel]` in `source`.
pub fn marked(source: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut pending = false;
    for line in source.lines() {
        let mut t = line.trim();
        if let Some(rest) = t.strip_prefix("#[kernel]") {
            pending = true;
            t = rest.trim();
            if t.is_empty() {
                continue;
            }
        }
        if !pending || t.is_empty() || t.starts_with("//") || t.starts_with("#[") {
            continue;
        }
        pending = false;
        let t = t.strip_prefix("pub ").unwrap_or(t).trim_start();
        if let Some(head) = t.strip_prefix("func ").and_then(|h| h.split('(').next()) {
            if let Some(name) = head.split_whitespace().last() {
                out.insert(name.to_owned());
            }
        }
    }
    out
}

/// Whether `#[kernel]` functions become x86-64 machine code on this system.
pub fn native() -> bool {
    cfg!(all(target_arch = "x86_64", not(target_os = "macos")))
}

pub fn is_kernel(c: &Compiler, f: usize) -> bool {
    let f = &c.funcs[f];
    f.owner.is_none() && c.modules[f.module].kernels.contains(&f.name)
}

fn label_of(c: &mut Compiler, f: usize) -> L {
    if let Some(l) = c.reach.kernels.get(&f) {
        return *l;
    }
    let l = c.asm.label();
    c.reach.kernels.insert(f, l);
    c.reach.kqueue.push(f);
    l
}

fn signature(c: &Compiler, f: usize) -> Res<(Vec<K>, K)> {
    let func = &c.funcs[f];
    let bad = || {
        format!(
            "{}: kernel {} takes and returns only int, float and bool",
            c.modules[func.module].path.display(),
            func.name
        )
    };
    let mut params = Vec::new();
    for p in &func.params {
        let t = c.ty(func.module, p.ty.as_ref().unwrap_or(&Type::Unknown));
        match K::of(&t) {
            Some(k) if k != K::Unit => params.push(k),
            _ => return Err(bad()),
        }
    }
    let ret = match &func.ret {
        Ty::Any => K::Unit,
        t => K::of(t).ok_or_else(bad)?,
    };
    Ok((params, ret))
}

fn sse41() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("sse4.1")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

fn dispatch(a: &mut Asm, o: u64) {
    a.imm(RCX, o);
    a.call_mem(CTX, 40 + o as i32 * 8);
}

/// The managed entry of a kernel: unboxes the arguments and boxes the result.
pub fn wrapper(c: &mut Compiler, f: usize) -> Res<()> {
    let (params, ret) = signature(c, f)?;
    let body = label_of(c, f);
    let (label, name) = (c.funcs[f].label, c.funcs[f].name.clone());
    let n = params.len() as i32;
    let id = c.const_id(Const::Str(name));
    let a = &mut c.asm;
    a.align();
    a.bind(label);
    a.push(RBP);
    a.mov(RBP, RSP);
    // Recorded as a frame: the LLVM backend sizes the locals below RBP from it.
    let reserve = a.reserve_probed();
    a.patch(reserve, 32 + ((n + 1) * 8 + 15) / 16 * 16);
    let ok = a.label();
    a.cmp_imm(RDX, n);
    a.jcc(JE, ok);
    a.mov(R9, RDX);
    a.load(RDX, CTX, 16);
    a.load(RDX, RDX, id as i32 * 8);
    a.imm(R8, n as u64);
    dispatch(a, op::ARITY);
    a.bind(ok);
    a.store(RBP, -8, R8);
    let args = -8 * (n + 1);
    for (i, k) in params.iter().enumerate() {
        a.load(RDX, RBP, -8);
        a.load(RDX, RDX, i as i32 * 8);
        a.imm(R8, k.code());
        dispatch(a, op::UNBOX);
        a.store(RBP, args + i as i32 * 8, RAX);
    }
    a.lea(RCX, RBP, args);
    a.call(body);
    if ret == K::Unit {
        a.imm(RAX, NULL);
    } else {
        a.mov(RDX, RAX);
        a.imm(R8, ret.code());
        dispatch(a, op::BOX);
    }
    a.mov(RSP, RBP);
    a.pop(RBP);
    a.ret();
    Ok(())
}

pub fn function(c: &mut Compiler, f: usize) -> Res<()> {
    let (params, ret) = signature(c, f)?;
    let label = label_of(c, f);
    let mark = c.asm.mark();
    let func = &c.funcs[f];
    let (m, body, names) = (
        func.module,
        func.body.clone(),
        func.params
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>(),
    );
    c.asm.align();
    c.asm.bind(label);
    // A first pass finds the locals that are used most, so they can live in registers.
    let start = c.asm.code.len();
    let uses = emit(c, m, &body, &names, &params, ret, &[])?;
    c.asm.rewind(start);
    let mut hot: Vec<(String, K, u64)> = uses
        .into_iter()
        .filter(|(_, (k, n))| *n >= 16 && matches!(k, K::Int | K::Float))
        .map(|(name, (k, n))| (name, k, n))
        .collect();
    hot.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let mut pins = Vec::new();
    let (mut ints, mut floats) = (0, 0);
    for (name, k, _) in hot {
        if k == K::Int && ints < INT_REGS.len() {
            pins.push((name, k, INT_REGS[ints]));
            ints += 1;
        } else if k == K::Float && floats < 8 {
            pins.push((name, k, 6 + floats));
            floats += 1;
        }
    }
    emit(c, m, &body, &names, &params, ret, &pins)?;
    c.asm.kernel(mark, label, ());
    Ok(())
}

/// Callee-saved integer registers that may hold locals.
const INT_REGS: [u8; 6] = [3, 6, 7, 12, 13, 14];

fn emit(
    c: &mut Compiler,
    m: usize,
    body: &Block,
    names: &[String],
    params: &[K],
    ret: K,
    pins: &[(String, K, u8)],
) -> Res<HashMap<String, (K, u64)>> {
    let a = &mut c.asm;
    a.push(RBP);
    a.mov(RBP, RSP);
    let reserve = a.reserve_probed();
    let exit = a.label();
    let mut g = G {
        c,
        m,
        ret,
        locals: HashMap::new(),
        loops: Vec::new(),
        slots: 0,
        peak: 0,
        exit,
        pins: pins.iter().map(|(n, k, r)| (n.clone(), (*k, *r))).collect(),
        held: HashMap::new(),
        names: HashMap::new(),
        uses: HashMap::new(),
    };
    let mut saved = Vec::new();
    for (_, k, r) in pins {
        if *k == K::Int {
            let s = g.alloc(1);
            g.a().store(RBP, s, R(*r));
            saved.push((s, *k, *r));
        } else {
            let s = g.alloc(2);
            g.xmm_slot(0xF3, 0x7F, *r, s); // movdqu [s], xmm
            saved.push((s, *k, *r));
        }
    }
    for (i, (n, k)) in names.iter().zip(params).enumerate() {
        g.a().load(RAX, RCX, i as i32 * 8);
        let s = g.local_slot(n, *k);
        g.store(s);
        g.locals.insert(n.clone(), (s, *k));
    }
    g.block_value(body, ret)?;
    g.a().bind(exit);
    for (s, k, r) in saved {
        if k == K::Int {
            g.a().load(R(r), RBP, s);
        } else {
            g.xmm_slot(0xF3, 0x6F, r, s); // movdqu xmm, [s]
        }
    }
    let bytes = 32 + (g.peak * 8 + 15) / 16 * 16;
    let uses = g.uses;
    let a = &mut g.c.asm;
    a.patch(reserve, bytes);
    a.mov(RSP, RBP);
    a.pop(RBP);
    a.ret();
    Ok(uses)
}

struct G<'a> {
    c: &'a mut Compiler,
    m: usize,
    ret: K,
    locals: HashMap<String, (i32, K)>,
    loops: Vec<(L, L)>,
    slots: i32,
    peak: i32,
    exit: L,
    pins: HashMap<String, (K, u8)>,
    held: HashMap<i32, (K, u8)>,
    names: HashMap<i32, (String, K)>,
    uses: HashMap<String, (K, u64)>,
}

fn yields(s: &Stmt) -> bool {
    match s {
        Stmt::If { els: Some(e), .. } => yields(e),
        Stmt::BlockStmt(b) | Stmt::Unsafe { body: b, .. } => {
            b.tail.is_some() || b.stmts.last().is_some_and(yields)
        }
        Stmt::Expr(e) => matches!(e.kind, E::If { els: Some(_), .. } | E::Block(_)),
        _ => false,
    }
}

fn compound(o: AssignOp) -> Option<BinOp> {
    Some(match o {
        AssignOp::Plain => return None,
        AssignOp::Add => BinOp::Add,
        AssignOp::Sub => BinOp::Sub,
        AssignOp::Mul => BinOp::Mul,
        AssignOp::Div => BinOp::Div,
        AssignOp::Rem => BinOp::Rem,
        AssignOp::BitAnd => BinOp::BitAnd,
        AssignOp::BitOr => BinOp::BitOr,
        AssignOp::BitXor => BinOp::BitXor,
        AssignOp::Shl => BinOp::Shl,
        AssignOp::Shr => BinOp::Shr,
    })
}

fn compare(o: BinOp) -> Option<u8> {
    Some(match o {
        BinOp::Eq => JE,
        BinOp::Ne => JNE,
        BinOp::Lt => JL,
        BinOp::Le => JLE,
        BinOp::Gt => JG,
        BinOp::Ge => JGE,
        _ => return None,
    })
}

impl G<'_> {
    fn a(&mut self) -> &mut Asm {
        &mut self.c.asm
    }
    fn raw(&mut self, x: &[u8]) {
        self.c.asm.raw(x);
    }
    fn label(&mut self) -> L {
        self.c.asm.label()
    }
    fn err<T>(&self, at: u32, msg: impl std::fmt::Display) -> Res<T> {
        Err(format!("{}: kernel: {msg}", self.c.at(self.m, at)))
    }
    fn alloc(&mut self, n: usize) -> i32 {
        let n = n.max(1) as i32;
        for i in 1..=n {
            let s = -8 * (self.slots + i);
            self.held.remove(&s);
            self.names.remove(&s);
        }
        self.slots += n;
        self.peak = self.peak.max(self.slots);
        -8 * self.slots
    }
    fn local_slot(&mut self, name: &str, k: K) -> i32 {
        let s = self.alloc(1);
        self.names.insert(s, (name.to_owned(), k));
        if let Some(&(pk, r)) = self.pins.get(name) {
            let busy = self.held.iter().any(|(o, h)| *o > s && *h == (pk, r));
            if pk == k && !busy {
                self.held.insert(s, (k, r));
            }
        }
        s
    }
    fn touch(&mut self, s: i32) {
        if let Some((n, k)) = self.names.get(&s) {
            let w = 1u64 << (3 * self.loops.len().min(4));
            let e = self.uses.entry(n.clone()).or_insert((*k, 0));
            e.1 += w;
        }
    }
    fn int_reg(&self, s: i32) -> Option<R> {
        match self.held.get(&s) {
            Some(&(K::Int, r)) => Some(R(r)),
            _ => None,
        }
    }
    fn float_reg(&self, s: i32) -> Option<u8> {
        match self.held.get(&s) {
            Some(&(K::Float, r)) => Some(r),
            _ => None,
        }
    }
    fn keep(&mut self) -> i32 {
        let s = self.alloc(1);
        self.a().store(RBP, s, RAX);
        s
    }
    fn load_to(&mut self, dst: R, s: i32) {
        self.touch(s);
        if let Some(r) = self.int_reg(s) {
            self.a().mov(dst, r);
        } else if let Some(x) = self.float_reg(s) {
            self.raw(&[
                0x66,
                0x48 | ((x >> 3) << 2),
                0x0F,
                0x7E,
                0xC0 | ((x & 7) << 3) | dst.0,
            ]);
        } else {
            self.a().load(dst, RBP, s);
        }
    }
    fn load(&mut self, s: i32) {
        self.load_to(RAX, s);
    }
    fn store(&mut self, s: i32) {
        self.touch(s);
        if let Some(r) = self.int_reg(s) {
            self.a().mov(r, RAX);
        } else if let Some(x) = self.float_reg(s) {
            self.raw(&[
                0x66,
                0x48 | ((x >> 3) << 2),
                0x0F,
                0x6E,
                0xC0 | ((x & 7) << 3),
            ]);
        } else {
            self.a().store(RBP, s, RAX);
        }
    }
    /// rax op= slot, for the `r, r/m` opcodes.
    fn slot_op(&mut self, op: u8, s: i32) {
        self.touch(s);
        if let Some(r) = self.int_reg(s) {
            self.raw(&[0x48 | (r.0 >> 3), op, 0xC0 | (r.0 & 7)]);
        } else {
            self.a().mem(op, RAX, RBP, s);
        }
    }

    // SSE helpers. xmm0 = left, xmm1 = right.
    fn rax_into_x0(&mut self) {
        self.raw(&[0x66, 0x48, 0x0F, 0x6E, 0xC0]); // movq xmm0, rax
    }
    fn rcx_to_x1(&mut self) {
        self.raw(&[0x66, 0x48, 0x0F, 0x6E, 0xC9]); // movq xmm1, rcx
    }
    fn x0_into_rax(&mut self) {
        self.raw(&[0x66, 0x48, 0x0F, 0x7E, 0xC0]); // movq rax, xmm0
    }
    fn sse(&mut self, op: u8) {
        self.raw(&[0xF2, 0x0F, op, 0xC1]);
    }

    fn convert(&mut self, from: K, to: K, at: u32) -> Res<()> {
        match (from, to) {
            _ if from == to || to == K::Unit => {}
            (K::Int, K::Float) => {
                self.raw(&[0xF2, 0x48, 0x0F, 0x2A, 0xC0]); // cvtsi2sd xmm0, rax
                self.x0_into_rax();
            }
            (K::Float, K::Int) => {
                self.rax_into_x0();
                self.raw(&[0xF2, 0x48, 0x0F, 0x2C, 0xC0]); // cvttsd2si rax, xmm0
            }
            _ => return self.err(at, format!("cannot use {from:?} as {to:?}")),
        }
        Ok(())
    }

    fn expr_as(&mut self, e: &Expr, k: K) -> Res<()> {
        let got = self.expr(e)?;
        self.convert(got, k, e.span.start)
    }

    /// `op xmm, [rbp+slot]`.
    fn xmm_slot(&mut self, prefix: u8, op: u8, x: u8, slot: i32) {
        self.touch(slot);
        if let Some(y) = self.float_reg(slot) {
            self.raw(&[prefix]);
            if (x | y) >= 8 {
                self.raw(&[0x40 | ((x >> 3) << 2) | (y >> 3)]);
            }
            self.raw(&[0x0F, op, 0xC0 | ((x & 7) << 3) | (y & 7)]);
            return;
        }
        self.raw(&[prefix]);
        if x >= 8 {
            self.raw(&[0x44]);
        }
        self.raw(&[0x0F, op, 0x85 | ((x & 7) << 3)]);
        self.raw(&slot.to_le_bytes());
    }

    fn float_slot(&self, e: &Expr) -> Option<i32> {
        match &e.kind {
            E::Ident(n) => match self.locals.get(n) {
                Some(&(s, K::Float)) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    fn int_slot(&self, e: &Expr) -> Option<i32> {
        match &e.kind {
            E::Ident(n) => match self.locals.get(n) {
                Some(&(s, K::Int)) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    /// The memory access an expression makes, if it is one.
    fn access<'e>(&self, e: &'e Expr) -> Option<(bool, u8, bool, bool, &'e [Expr])> {
        let E::Call { callee, args, .. } = &e.kind else {
            return None;
        };
        let Some(Sym::LibItem(full)) = self.sym(callee) else {
            return None;
        };
        let name = full.strip_prefix("native_c::")?;
        let (store, suffix) = match name.strip_prefix("load_") {
            Some(s) => (false, s),
            None => (true, name.strip_prefix("store_")?),
        };
        let &(_, bytes, signed, float) =
            crate::rt::memory::WIDTHS.iter().find(|w| w.0 == suffix)?;
        let plain = 1 + store as usize;
        (args.len() == plain || args.len() == plain + 1).then_some((
            store,
            bytes,
            signed,
            float,
            args.as_slice(),
        ))
    }

    /// Whether `e` is surely a float.
    fn is_float(&self, e: &Expr) -> bool {
        match &e.kind {
            E::Literal(Literal::Float(_)) => true,
            E::Ident(_) => self.float_slot(e).is_some(),
            E::Unary {
                op: UnOp::Neg,
                expr,
            } => self.is_float(expr),
            E::Binary { op, lhs, rhs } => {
                matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)
                    && (self.is_float(lhs) || self.is_float(rhs))
            }
            E::Cast { ty, .. } => K::of(&self.c.ty(self.m, ty)) == Some(K::Float),
            E::Call { callee, .. } => {
                if let Some((false, _, _, true, _)) = self.access(e) {
                    return true;
                }
                match &callee.kind {
                    E::Member { base, field, .. } if self.sym(callee).is_none() => {
                        match field.as_str() {
                            "sqrt" | "hypot" => true,
                            "abs" | "min" | "max" | "clamp" => self.is_float(base),
                            _ => false,
                        }
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Puts the address of a memory access into RAX.
    fn address(&mut self, args: &[Expr], indexed: bool, bytes: u8) -> Res<()> {
        if !indexed {
            return self.expr_as(&args[0], K::Int);
        }
        let shift = bytes.trailing_zeros() as u8;
        if let Some(base) = self.int_slot(&args[0]) {
            self.expr_as(&args[1], K::Int)?;
            if shift > 0 {
                self.raw(&[0x48, 0xC1, 0xE0, shift]);
            }
            self.slot_op(0x03, base); // add rax, base
            return Ok(());
        }
        self.expr_as(&args[0], K::Int)?;
        let base = self.keep();
        self.expr_as(&args[1], K::Int)?;
        if shift > 0 {
            self.raw(&[0x48, 0xC1, 0xE0, shift]);
        }
        self.a().mem(0x03, RAX, RBP, base);
        Ok(())
    }

    /// Evaluates `e` as a float into xmm0.
    fn fexpr(&mut self, e: &Expr) -> Res<()> {
        let mark = self.slots;
        let r = self.finner(e);
        self.slots = mark;
        r
    }

    /// xmm0 = xmm0 op `rhs`.
    fn fop(&mut self, op: u8, rhs: &Expr) -> Res<()> {
        if let Some(s) = self.float_slot(rhs) {
            self.xmm_slot(0xF2, op, 0, s);
            return Ok(());
        }
        if let E::Literal(Literal::Float(f)) = &rhs.kind {
            self.a().imm(RCX, f.to_bits());
            self.rcx_to_x1();
            self.sse(op);
            return Ok(());
        }
        let s = self.alloc(1);
        self.xmm_slot(0xF2, 0x11, 0, s);
        self.fexpr(rhs)?;
        self.raw(&[0xF2, 0x0F, 0x10, 0xC8]); // movsd xmm1, xmm0
        self.xmm_slot(0xF2, 0x10, 0, s);
        self.sse(op);
        Ok(())
    }

    fn finner(&mut self, e: &Expr) -> Res<()> {
        match &e.kind {
            E::Literal(Literal::Float(f)) => {
                if *f == 0.0 && f.is_sign_positive() {
                    self.raw(&[0x66, 0x0F, 0x57, 0xC0]); // xorpd xmm0, xmm0
                } else {
                    self.a().imm(RAX, f.to_bits());
                    self.rax_into_x0();
                }
                return Ok(());
            }
            E::Ident(_) => {
                if let Some(s) = self.float_slot(e) {
                    self.xmm_slot(0xF2, 0x10, 0, s);
                    return Ok(());
                }
            }
            E::Unary {
                op: UnOp::Neg,
                expr,
            } if self.is_float(expr) => {
                self.fexpr(expr)?;
                self.a().imm(RCX, 1 << 63);
                self.rcx_to_x1();
                self.raw(&[0x66, 0x0F, 0x57, 0xC1]); // xorpd xmm0, xmm1
                return Ok(());
            }
            E::Binary { op, lhs, rhs } if self.is_float(e) => {
                let code = match op {
                    BinOp::Add => 0x58,
                    BinOp::Sub => 0x5C,
                    BinOp::Mul => 0x59,
                    _ => 0x5E,
                };
                self.fexpr(lhs)?;
                return self.fop(code, rhs);
            }
            E::Cast { expr, ty } if K::of(&self.c.ty(self.m, ty)) == Some(K::Float) => {
                if self.is_float(expr) {
                    return self.fexpr(expr);
                }
                let k = self.expr(expr)?;
                if k == K::Int {
                    self.raw(&[0x66, 0x0F, 0x57, 0xC0]);
                    self.raw(&[0xF2, 0x48, 0x0F, 0x2A, 0xC0]);
                    return Ok(());
                }
                self.convert(k, K::Float, e.span.start)?;
                self.rax_into_x0();
                return Ok(());
            }
            E::Call { callee, args, .. } if self.is_float(e) => {
                if let Some((false, bytes, _, true, a)) = self.access(e) {
                    self.address(a, a.len() == 2, bytes)?;
                    if bytes == 8 {
                        self.raw(&[0xF2, 0x0F, 0x10, 0x00]); // movsd xmm0, [rax]
                    } else {
                        self.raw(&[0xF3, 0x0F, 0x5A, 0x00]); // cvtss2sd xmm0, [rax]
                    }
                    return Ok(());
                }
                if let E::Member { base, field, .. } = &callee.kind {
                    match (field.as_str(), args.len()) {
                        ("sqrt", 0) => {
                            self.fexpr(base)?;
                            self.raw(&[0xF2, 0x0F, 0x51, 0xC0]);
                            return Ok(());
                        }
                        ("abs", 0) => {
                            self.fexpr(base)?;
                            self.a().imm(RCX, !(1u64 << 63));
                            self.rcx_to_x1();
                            self.raw(&[0x66, 0x0F, 0x54, 0xC1]); // andpd xmm0, xmm1
                            return Ok(());
                        }
                        ("min", 1) | ("max", 1) => {
                            self.fexpr(base)?;
                            return self.fop(if field == "min" { 0x5D } else { 0x5F }, &args[0]);
                        }
                        ("clamp", 2) => {
                            self.fexpr(base)?;
                            self.fop(0x5F, &args[0])?;
                            return self.fop(0x5D, &args[1]);
                        }
                        ("hypot", 1) => {
                            self.fexpr(base)?;
                            self.raw(&[0xF2, 0x0F, 0x59, 0xC0]);
                            let s = self.alloc(1);
                            self.xmm_slot(0xF2, 0x11, 0, s);
                            self.fexpr(&args[0])?;
                            self.raw(&[0xF2, 0x0F, 0x59, 0xC0]);
                            self.xmm_slot(0xF2, 0x58, 0, s);
                            self.raw(&[0xF2, 0x0F, 0x51, 0xC0]);
                            return Ok(());
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        let k = self.inner(e)?;
        if k == K::Int {
            self.raw(&[0x66, 0x0F, 0x57, 0xC0]);
            self.raw(&[0xF2, 0x48, 0x0F, 0x2A, 0xC0]);
            return Ok(());
        }
        self.convert(k, K::Float, e.span.start)?;
        self.rax_into_x0();
        Ok(())
    }

    /// Stores `e` into the slot `s` of type `k`.
    fn put(&mut self, s: i32, k: K, e: &Expr) -> Res<()> {
        if k == K::Float {
            self.fexpr(e)?;
            self.xmm_slot(0xF2, 0x11, 0, s);
            return Ok(());
        }
        self.expr_as(e, k)?;
        self.store(s);
        Ok(())
    }

    fn fail(&mut self, msg: &str) {
        let id = self.c.const_id(Const::Str(msg.to_owned()));
        let a = self.a();
        a.load(RDX, CTX, 16);
        a.load(RDX, RDX, id as i32 * 8);
        dispatch(a, op::FAIL);
    }

    fn math(&mut self, name: &str, left: i32) {
        let id = kernel::MATH.iter().position(|n| *n == name).unwrap();
        self.a().mov(R9, RAX);
        self.load_to(RAX, left);
        let a = self.a();
        a.mov(R8, RAX);
        a.imm(RDX, id as u64);
        dispatch(a, op::MATH);
    }

    // ---- statements ----

    fn scoped(&mut self, b: &Block) -> Res<()> {
        let (locals, slots) = (self.locals.clone(), self.slots);
        self.block_value(b, K::Unit)?;
        self.locals = locals;
        self.slots = slots;
        Ok(())
    }

    fn block_value(&mut self, b: &Block, want: K) -> Res<()> {
        let valued = b.tail.is_none() && want != K::Unit && b.stmts.last().is_some_and(yields);
        let n = b.stmts.len() - valued as usize;
        for s in &b.stmts[..n] {
            self.stmt(s)?;
        }
        if valued {
            return self.stmt_value(&b.stmts[n], want);
        }
        match &b.tail {
            Some(t) => self.expr_as(t, want),
            None => {
                if want != K::Unit {
                    self.a().imm(RAX, 0);
                }
                Ok(())
            }
        }
    }

    fn stmt_value(&mut self, s: &Stmt, want: K) -> Res<()> {
        match s {
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els: Some(els),
                ..
            } => {
                let (no, end) = (self.label(), self.label());
                self.branch(cond, no, false)?;
                self.value_scope(then, want)?;
                self.a().jmp(end);
                self.a().bind(no);
                self.stmt_value(els, want)?;
                self.a().bind(end);
                Ok(())
            }
            Stmt::BlockStmt(b) | Stmt::Unsafe { body: b, .. } => self.value_scope(b, want),
            Stmt::Expr(e) => self.expr_as(e, want),
            _ => self.err(s.span().start, "unsupported statement"),
        }
    }

    fn value_scope(&mut self, b: &Block, want: K) -> Res<()> {
        let (locals, slots) = (self.locals.clone(), self.slots);
        self.block_value(b, want)?;
        self.locals = locals;
        self.slots = slots;
        Ok(())
    }

    fn local(&self, e: &Expr) -> Res<(i32, K)> {
        if let E::Ident(n) = &e.kind {
            if let Some(l) = self.locals.get(n) {
                return Ok(*l);
            }
        }
        self.err(e.span.start, "only locals can be assigned")
    }

    fn assign(&mut self, target: &Expr, o: AssignOp, value: &Expr) -> Res<()> {
        let (s, k) = self.local(target)?;
        if k == K::Float {
            let code = match o {
                AssignOp::Plain => return self.put(s, k, value),
                AssignOp::Add => 0x58,
                AssignOp::Sub => 0x5C,
                AssignOp::Mul => 0x59,
                AssignOp::Div => 0x5E,
                _ => 0,
            };
            if code != 0 {
                self.xmm_slot(0xF2, 0x10, 0, s);
                self.fop(code, value)?;
                self.xmm_slot(0xF2, 0x11, 0, s);
                return Ok(());
            }
        }
        match compound(o) {
            None => self.expr_as(value, k)?,
            Some(o) => {
                self.expr_as(value, k)?;
                self.binary(o, s, k, target.span.start)?;
            }
        }
        self.store(s);
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt) -> Res<()> {
        let mark = self.slots;
        match s {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                let Some(v) = value else {
                    return self.err(span.start, "a local needs a value");
                };
                if !*mutable && ty.is_none() {
                    if let Some(&(slot, k)) = self.locals.get(name) {
                        self.put(slot, k, v)?;
                        return Ok(());
                    }
                }
                let declared = ty.as_ref().map(|t| K::of(&self.c.ty(self.m, t)));
                if declared == Some(Some(K::Float)) || (declared.is_none() && self.is_float(v)) {
                    self.fexpr(v)?;
                    let slot = self.local_slot(name, K::Float);
                    self.xmm_slot(0xF2, 0x11, 0, slot);
                    self.locals.insert(name.clone(), (slot, K::Float));
                    return Ok(());
                }
                let k = match ty {
                    Some(t) => {
                        let Some(k) = K::of(&self.c.ty(self.m, t)) else {
                            return self.err(span.start, "locals are int, float or bool");
                        };
                        self.expr_as(v, k)?;
                        k
                    }
                    None => self.expr(v)?,
                };
                if k == K::Unit {
                    return self.err(span.start, "a local needs a value");
                }
                let slot = self.local_slot(name, k);
                self.store(slot);
                self.locals.insert(name.clone(), (slot, k));
                return Ok(());
            }
            Stmt::Return { value, .. } => {
                match value {
                    Some(v) => self.expr_as(v, self.ret)?,
                    None => self.a().imm(RAX, 0),
                }
                let exit = self.exit;
                self.a().jmp(exit);
            }
            Stmt::Break { span } | Stmt::Continue { span } => {
                let Some(&(brk, cont)) = self.loops.last() else {
                    return self.err(span.start, "outside a loop");
                };
                let to = if matches!(s, Stmt::Break { .. }) {
                    brk
                } else {
                    cont
                };
                self.a().jmp(to);
            }
            Stmt::IncDec { target, inc, .. } => {
                let (slot, k) = self.local(target)?;
                match k {
                    K::Float => self.a().imm(RAX, 1f64.to_bits()),
                    _ => self.a().imm(RAX, 1),
                }
                let o = if *inc { BinOp::Add } else { BinOp::Sub };
                self.binary(o, slot, k, target.span.start)?;
                self.store(slot);
            }
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                let (no, end) = (self.label(), self.label());
                self.branch(cond, no, false)?;
                self.scoped(then)?;
                if let Some(e) = els {
                    self.a().jmp(end);
                    self.a().bind(no);
                    self.stmt(e)?;
                    self.a().bind(end);
                } else {
                    self.a().bind(no);
                }
            }
            Stmt::While {
                cond,
                let_pattern: None,
                body,
                ..
            } => {
                let (top, end) = (self.label(), self.label());
                self.a().bind(top);
                self.branch(cond, end, false)?;
                self.loops.push((end, top));
                self.scoped(body)?;
                self.loops.pop();
                self.a().jmp(top);
                self.a().bind(end);
            }
            Stmt::Loop { body, .. } => {
                let (top, end) = (self.label(), self.label());
                self.a().bind(top);
                self.loops.push((end, top));
                self.scoped(body)?;
                self.loops.pop();
                self.a().jmp(top);
                self.a().bind(end);
            }
            Stmt::For {
                pattern,
                iter,
                body,
                span,
            } => {
                let E::Range {
                    start,
                    end,
                    inclusive,
                } = &iter.kind
                else {
                    return self.err(span.start, "for loops run over a range");
                };
                self.expr_as(end, K::Int)?;
                let last = self.keep();
                self.expr_as(start, K::Int)?;
                let i = match pattern {
                    Pattern::Ident(n) => self.local_slot(n, K::Int),
                    _ => self.alloc(1),
                };
                self.store(i);
                let (top, next, done) = (self.label(), self.label(), self.label());
                self.a().bind(top);
                if let Some(r) = self.int_reg(i) {
                    self.a().mem(0x3B, r, RBP, last);
                } else {
                    self.load(i);
                    self.a().mem(0x3B, RAX, RBP, last); // cmp rax, [last]
                }
                self.a().jcc(if *inclusive { JG } else { JGE }, done);
                let locals = self.locals.clone();
                let slots = self.slots;
                if let Pattern::Ident(n) = pattern {
                    self.locals.insert(n.clone(), (i, K::Int));
                }
                self.loops.push((done, next));
                self.block_value(body, K::Unit)?;
                self.loops.pop();
                self.locals = locals;
                self.slots = slots;
                self.a().bind(next);
                if let Some(r) = self.int_reg(i) {
                    self.a().add_imm(r, 1);
                } else {
                    self.raw(&[0x48, 0xFF, 0x85]); // inc qword [i]
                    self.raw(&i.to_le_bytes());
                }
                self.a().jmp(top);
                self.a().bind(done);
            }
            Stmt::Guard {
                cond,
                let_pattern: None,
                els,
                ..
            } => {
                let ok = self.label();
                self.branch(cond, ok, true)?;
                self.scoped(els)?;
                self.a().bind(ok);
            }
            Stmt::BlockStmt(b) | Stmt::Unsafe { body: b, .. } => self.scoped(b)?,
            Stmt::Expr(e) => {
                if let E::Assign { target, op, value } = &e.kind {
                    self.assign(target, *op, value)?;
                } else {
                    self.expr(e)?;
                }
            }
            Stmt::Contracts { clauses, .. } => {
                for cl in clauses {
                    if !matches!(cl.kind, mikasa_syntax::contracts::ClauseKind::Requires) {
                        return self.err(cl.span.start, "only requires contracts are supported");
                    }
                    let ok = self.label();
                    self.branch(&cl.expr, ok, true)?;
                    self.fail("kernel contract failed");
                    self.a().bind(ok);
                }
            }
            _ => return self.err(s.span().start, "unsupported statement"),
        }
        self.slots = mark;
        Ok(())
    }

    /// Jumps to `to` when `e` evaluates to `when`.
    fn branch(&mut self, e: &Expr, to: L, when: bool) -> Res<()> {
        let mark = self.slots;
        match &e.kind {
            E::Unary {
                op: UnOp::Not,
                expr,
            } => self.branch(expr, to, !when)?,
            E::Binary {
                op: o @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => {
                let short = *o == BinOp::Or;
                if short == when {
                    self.branch(lhs, to, when)?;
                    self.branch(rhs, to, when)?;
                } else {
                    let skip = self.label();
                    self.branch(lhs, skip, short)?;
                    self.branch(rhs, to, when)?;
                    self.a().bind(skip);
                }
            }
            E::Binary { op: o, lhs, rhs }
                if compare(*o).is_some() && (self.is_float(lhs) || self.is_float(rhs)) =>
            {
                self.fexpr(lhs)?;
                let slot = self.alloc(1);
                self.xmm_slot(0xF2, 0x11, 0, slot);
                self.fexpr(rhs)?;
                self.raw(&[0xF2, 0x0F, 0x10, 0xC8]);
                self.xmm_slot(0xF2, 0x10, 0, slot);
                let cc = self.float_flags(*o);
                self.a().jcc(if when { cc } else { cc ^ 1 }, to);
            }
            E::Binary { op: o, lhs, rhs } if compare(*o).is_some() => {
                let imm = match &rhs.kind {
                    E::Literal(Literal::Int(i)) => i32::try_from(*i).ok(),
                    _ => None,
                };
                let right = self.int_slot(rhs);
                if imm.is_some() || right.is_some() {
                    let l = self.expr(lhs)?;
                    let cc = if l == K::Int {
                        match (imm, right) {
                            (Some(i), _) => self.a().cmp_imm(RAX, i),
                            (_, Some(s)) => self.slot_op(0x3B, s),
                            _ => unreachable!(),
                        }
                        compare(*o).unwrap()
                    } else if l == K::Float {
                        let slot = self.keep();
                        self.expr_as(rhs, K::Float)?;
                        self.flags(*o, slot, K::Float)
                    } else {
                        return self.err(e.span.start, "cannot compare these values");
                    };
                    self.a().jcc(if when { cc } else { cc ^ 1 }, to);
                    self.slots = mark;
                    return Ok(());
                }
                let (slot, k) = self.pair(lhs, rhs)?;
                let cc = self.flags(*o, slot, k);
                self.a().jcc(if when { cc } else { cc ^ 1 }, to);
            }
            _ => {
                self.expr_as(e, K::Bool)?;
                self.a().cmp_imm(RAX, 0);
                self.a().jcc(if when { JNE } else { JE }, to);
            }
        }
        self.slots = mark;
        Ok(())
    }

    // ---- expressions ----

    /// Evaluates `lhs` into a slot and `rhs` into RAX with one common type.
    fn pair(&mut self, lhs: &Expr, rhs: &Expr) -> Res<(i32, K)> {
        let l = self.expr(lhs)?;
        let slot = self.keep();
        let r = self.expr(rhs)?;
        if l == r {
            return Ok((slot, l));
        }
        match (l, r) {
            (K::Float, K::Int) => {
                self.convert(K::Int, K::Float, rhs.span.start)?;
                Ok((slot, K::Float))
            }
            (K::Int, K::Float) => {
                self.a().mov(R10, RAX);
                self.load(slot);
                self.convert(K::Int, K::Float, lhs.span.start)?;
                self.store(slot);
                self.a().mov(RAX, R10);
                Ok((slot, K::Float))
            }
            _ => self.err(lhs.span.start, format!("cannot combine {l:?} and {r:?}")),
        }
    }

    /// Sets the flags for `slot o RAX` and returns the condition that holds.
    fn flags(&mut self, o: BinOp, slot: i32, k: K) -> u8 {
        self.a().mov(RCX, RAX);
        self.load(slot);
        if k != K::Float {
            self.a().cmp(RAX, RCX);
            return compare(o).unwrap();
        }
        self.rax_into_x0();
        self.rcx_to_x1();
        self.float_flags(o)
    }

    fn float_flags(&mut self, o: BinOp) -> u8 {
        match o {
            BinOp::Lt | BinOp::Le => {
                self.raw(&[0x66, 0x0F, 0x2E, 0xC8]); // ucomisd xmm1, xmm0
                if o == BinOp::Lt {
                    0x87
                } else {
                    0x83
                }
            }
            BinOp::Gt | BinOp::Ge => {
                self.raw(&[0x66, 0x0F, 0x2E, 0xC1]); // ucomisd xmm0, xmm1
                if o == BinOp::Gt {
                    0x87
                } else {
                    0x83
                }
            }
            _ => {
                // Equality that treats NaN as unequal and -0 as 0.
                self.raw(&[0x66, 0x0F, 0x2E, 0xC1]);
                self.raw(&[0x0F, 0x94, 0xC0]); // sete al
                self.raw(&[0x0F, 0x9B, 0xC1]); // setnp cl
                self.raw(&[0x20, 0xC8]); // and al, cl
                self.raw(&[0x84, 0xC0]); // test al, al
                if o == BinOp::Eq {
                    JNE
                } else {
                    JE
                }
            }
        }
    }

    /// RAX = slot o RAX.
    fn binary(&mut self, o: BinOp, slot: i32, k: K, at: u32) -> Res<()> {
        if compare(o).is_some() {
            let cc = self.flags(o, slot, k);
            self.a().setcc(cc);
            return Ok(());
        }
        if k == K::Float {
            let code = match o {
                BinOp::Add => 0x58,
                BinOp::Sub => 0x5C,
                BinOp::Mul => 0x59,
                BinOp::Div => 0x5E,
                BinOp::Rem => {
                    self.math("rem", slot);
                    return Ok(());
                }
                _ => return self.err(at, "bitwise operator on float"),
            };
            self.a().mov(RCX, RAX);
            self.load(slot);
            self.rax_into_x0();
            self.rcx_to_x1();
            self.sse(code);
            self.x0_into_rax();
            return Ok(());
        }
        self.a().mov(RCX, RAX);
        self.load(slot);
        match o {
            BinOp::Add => self.a().add(RAX, RCX),
            BinOp::Sub => self.a().sub(RAX, RCX),
            BinOp::Mul => self.a().imul(RAX, RCX),
            BinOp::BitAnd => self.a().and(RAX, RCX),
            BinOp::BitOr => self.a().or(RAX, RCX),
            BinOp::BitXor => self.a().xor(RAX, RCX),
            BinOp::Shl => self.raw(&[0x48, 0xD3, 0xE0]),
            BinOp::Shr => self.raw(&[0x48, 0xD3, 0xF8]),
            BinOp::Div | BinOp::Rem => {
                let ok = self.label();
                self.a().cmp_imm(RCX, 0);
                self.a().jcc(JNE, ok);
                self.fail("division by zero");
                self.a().bind(ok);
                self.raw(&[0x48, 0x99, 0x48, 0xF7, 0xF9]); // cqo; idiv rcx
                if o == BinOp::Rem {
                    self.a().mov(RAX, RDX);
                }
            }
            _ => return self.err(at, "unsupported operator"),
        }
        Ok(())
    }

    fn literal(&mut self, l: &Literal, at: u32) -> Res<K> {
        Ok(match l {
            Literal::Int(i) => {
                self.a().imm(RAX, *i as u64);
                K::Int
            }
            Literal::Float(f) => {
                self.a().imm(RAX, f.to_bits());
                K::Float
            }
            Literal::Bool(b) => {
                self.a().imm(RAX, *b as u64);
                K::Bool
            }
            Literal::Str(_) => return self.err(at, "strings are not supported"),
        })
    }

    fn sym(&self, e: &Expr) -> Option<Sym> {
        match &e.kind {
            E::Ident(n) if !self.locals.contains_key(n) => self.c.lookup(self.m, n),
            E::Member { base, field, .. } => match self.sym(base)? {
                Sym::Module(x) => self.c.modules[x].scope.get(field).cloned(),
                Sym::Lib(l) => self.c.lib_sym(&l, field),
                _ => None,
            },
            E::Path { segments } => {
                let mut cur = self.c.lookup(self.m, &segments[0])?;
                for s in &segments[1..] {
                    cur = match cur {
                        Sym::Module(x) => self.c.modules[x].scope.get(s).cloned()?,
                        Sym::Lib(l) => self.c.lib_sym(&l, s)?,
                        _ => return None,
                    };
                }
                Some(cur)
            }
            _ => None,
        }
    }

    fn constant(&mut self, g: usize, at: u32) -> Res<K> {
        let gl = &self.c.globals[g];
        if gl.changes {
            return self.err(at, "only constants can be read from the module");
        }
        let (m, v, t) = (gl.module, gl.value.clone(), gl.ty.clone());
        let outer = (
            std::mem::replace(&mut self.m, m),
            std::mem::take(&mut self.locals),
        );
        let got = self.expr(&v);
        (self.m, self.locals) = outer;
        let got = got?;
        match K::of(&t) {
            Some(k) if k != K::Unit => {
                self.convert(got, k, at)?;
                Ok(k)
            }
            _ => Ok(got),
        }
    }

    fn expr(&mut self, e: &Expr) -> Res<K> {
        if matches!(e.kind, E::Binary { .. } | E::Call { .. }) && self.is_float(e) {
            self.fexpr(e)?;
            self.x0_into_rax();
            return Ok(K::Float);
        }
        let mark = self.slots;
        let k = self.inner(e)?;
        self.slots = mark;
        Ok(k)
    }

    fn inner(&mut self, e: &Expr) -> Res<K> {
        let at = e.span.start;
        match &e.kind {
            E::Literal(l) => self.literal(l, at),
            E::Ident(n) if self.locals.contains_key(n) => {
                let (s, k) = self.locals[n];
                self.load(s);
                Ok(k)
            }
            E::Ident(_) | E::Member { .. } | E::Path { .. } => {
                if let E::Path { segments } = &e.kind {
                    if let Some(l) =
                        super::gen::numeric_const(&segments[0], segments.get(1).map_or("", |s| s))
                    {
                        return self.literal(&l, at);
                    }
                }
                match self.sym(e) {
                    Some(Sym::Global(g)) => self.constant(g, at),
                    _ => self.err(at, "unknown value"),
                }
            }
            E::Cast { expr, ty } => {
                let Some(to) = K::of(&self.c.ty(self.m, ty)) else {
                    return self.err(at, "unsupported cast");
                };
                if to == K::Int && self.is_float(expr) {
                    self.fexpr(expr)?;
                    self.raw(&[0xF2, 0x48, 0x0F, 0x2C, 0xC0]);
                    return Ok(K::Int);
                }
                let from = self.expr(expr)?;
                if from == K::Bool && to == K::Int {
                    return Ok(K::Int);
                }
                self.convert(from, to, at)?;
                Ok(to)
            }
            E::Unary {
                op: UnOp::Neg,
                expr,
            } => {
                let k = self.expr(expr)?;
                match k {
                    K::Int => self.raw(&[0x48, 0xF7, 0xD8]),
                    K::Float => {
                        self.a().imm(RCX, 1 << 63);
                        self.a().xor(RAX, RCX);
                    }
                    _ => return self.err(at, "cannot negate this value"),
                }
                Ok(k)
            }
            E::Unary {
                op: UnOp::Not,
                expr,
            } => {
                self.expr_as(expr, K::Bool)?;
                self.a().imm(RCX, 1);
                self.a().xor(RAX, RCX);
                Ok(K::Bool)
            }
            E::Binary {
                op: BinOp::And | BinOp::Or,
                ..
            } => {
                let (no, end) = (self.label(), self.label());
                self.branch(e, no, false)?;
                self.a().imm(RAX, 1);
                self.a().jmp(end);
                self.a().bind(no);
                self.a().imm(RAX, 0);
                self.a().bind(end);
                Ok(K::Bool)
            }
            E::Binary { op: o, lhs, rhs } => {
                if let Some(code) = match o {
                    BinOp::Add => Some(0x03),
                    BinOp::Sub => Some(0x2B),
                    BinOp::BitAnd => Some(0x23),
                    BinOp::BitOr => Some(0x0B),
                    BinOp::BitXor => Some(0x33),
                    BinOp::Mul => Some(0xAF),
                    _ => None,
                } {
                    let imm = match &rhs.kind {
                        E::Literal(Literal::Int(i)) => i32::try_from(*i).ok(),
                        _ => None,
                    };
                    let slot = self.int_slot(rhs);
                    if imm.is_some() || slot.is_some() {
                        let l = self.expr(lhs)?;
                        if l == K::Int {
                            if let Some(s) = slot {
                                if code == 0xAF {
                                    self.load_to(RCX, s);
                                    self.a().imul(RAX, RCX);
                                } else {
                                    self.slot_op(code, s);
                                }
                            } else if let Some(i) = imm {
                                if code == 0xAF {
                                    if i > 0 && (i as u32).is_power_of_two() {
                                        self.raw(&[0x48, 0xC1, 0xE0, i.trailing_zeros() as u8]);
                                    } else {
                                        self.raw(&[0x48, 0x69, 0xC0]);
                                        self.raw(&i.to_le_bytes());
                                    }
                                } else {
                                    let ext = match code {
                                        0x03 => 0,
                                        0x0B => 1,
                                        0x23 => 4,
                                        0x2B => 5,
                                        _ => 6,
                                    };
                                    self.raw(&[0x48, 0x81, 0xC0 | (ext << 3)]);
                                    self.raw(&i.to_le_bytes());
                                }
                            }
                            return Ok(K::Int);
                        }
                        let slot = self.keep();
                        let r = self.expr(rhs)?;
                        if l == K::Float {
                            self.convert(r, K::Float, rhs.span.start)?;
                            self.binary(*o, slot, K::Float, at)?;
                            return Ok(K::Float);
                        }
                        return self.err(at, format!("cannot combine {l:?} and {r:?}"));
                    }
                }
                let (slot, k) = self.pair(lhs, rhs)?;
                self.binary(*o, slot, k, at)?;
                Ok(if compare(*o).is_some() { K::Bool } else { k })
            }
            E::Ternary { cond, then, els } => self.choose(cond, then, els),
            E::If {
                cond,
                then,
                els: Some(els),
            } => self.choose(cond, then, els),
            E::Block(b) => {
                let locals = self.locals.clone();
                let valued = b.tail.is_none() && b.stmts.last().is_some_and(yields);
                let n = b.stmts.len() - valued as usize;
                for s in &b.stmts[..n] {
                    self.stmt(s)?;
                }
                let k = match &b.tail {
                    Some(t) => self.expr(t)?,
                    None if valued => {
                        let s = &b.stmts[n];
                        let k = self.infer_stmt(s).unwrap_or(K::Unit);
                        self.stmt_value(s, k)?;
                        k
                    }
                    None => K::Unit,
                };
                self.locals = locals;
                Ok(k)
            }
            E::Assign { target, op, value } => {
                self.assign(target, *op, value)?;
                Ok(K::Unit)
            }
            E::Call { callee, args, .. } => self.call(callee, args, at),
            _ => self.err(at, "unsupported expression"),
        }
    }

    /// The type of an expression, found by compiling it into scratch code.
    fn infer(&mut self, e: &Expr) -> Option<K> {
        let len = self.c.asm.code.len();
        let (slots, peak) = (self.slots, self.peak);
        let k = self.expr(e).ok();
        self.c.asm.rewind(len);
        (self.slots, self.peak) = (slots, peak);
        k
    }

    fn infer_stmt(&mut self, s: &Stmt) -> Option<K> {
        match s {
            Stmt::If { then, .. } => self.infer(&Expr::new(E::Block(then.clone()), then.span)),
            Stmt::BlockStmt(b) | Stmt::Unsafe { body: b, .. } => {
                self.infer(&Expr::new(E::Block(b.clone()), b.span))
            }
            Stmt::Expr(e) => self.infer(e),
            _ => None,
        }
    }

    fn choose(&mut self, cond: &Expr, then: &Expr, els: &Expr) -> Res<K> {
        let (l, r) = (self.infer(then), self.infer(els));
        let k = match (l, r) {
            (Some(K::Float), _) | (_, Some(K::Float)) => K::Float,
            (Some(k), _) | (_, Some(k)) => k,
            _ => K::Unit,
        };
        let (no, end) = (self.label(), self.label());
        self.branch(cond, no, false)?;
        self.expr_as(then, k)?;
        self.a().jmp(end);
        self.a().bind(no);
        self.expr_as(els, k)?;
        self.a().bind(end);
        Ok(k)
    }

    fn call(&mut self, callee: &Expr, args: &[Expr], at: u32) -> Res<K> {
        match self.sym(callee) {
            Some(Sym::Func(f)) => {
                if !is_kernel(self.c, f) {
                    return self.err(at, format!("{} is not a #[kernel]", self.c.funcs[f].name));
                }
                let (params, ret) = signature(self.c, f)?;
                if params.len() != args.len() {
                    return self.err(at, "wrong number of arguments");
                }
                let base = self.alloc(args.len());
                for (i, (x, k)) in args.iter().zip(params).enumerate() {
                    self.expr_as(x, k)?;
                    self.store(base + i as i32 * 8);
                }
                let l = label_of(self.c, f);
                self.a().lea(RCX, RBP, base);
                self.a().call(l);
                return Ok(ret);
            }
            Some(Sym::LibItem(full)) => {
                if let Some(name) = full.strip_prefix("native_c::") {
                    return self.memory(name, args, at);
                }
                let name = full.rsplit("::").next().unwrap_or("");
                return self.method(name, &args[0], &args[1..], at);
            }
            _ => {}
        }
        match &callee.kind {
            E::Member { base, field, .. } => self.method(field, base, args, at),
            E::Path { segments } if segments.len() == 2 => {
                let owner = &segments[0];
                if matches!(
                    owner.as_str(),
                    "Math" | "math" | "float" | "f64" | "int" | "i64"
                ) && !args.is_empty()
                {
                    return self.method(&segments[1], &args[0], &args[1..], at);
                }
                self.err(at, "unsupported call")
            }
            _ => self.err(at, "unsupported call"),
        }
    }

    fn memory(&mut self, name: &str, args: &[Expr], at: u32) -> Res<K> {
        let (store, suffix) = if let Some(s) = name.strip_prefix("load_") {
            (false, s)
        } else if let Some(s) = name.strip_prefix("store_") {
            (true, s)
        } else {
            return self.err(at, format!("{name} is not available in a kernel"));
        };
        let Some(&(_, bytes, signed, float)) =
            crate::rt::memory::WIDTHS.iter().find(|w| w.0 == suffix)
        else {
            return self.err(at, format!("unknown memory access {name}"));
        };
        let plain = 1 + store as usize;
        if args.len() != plain && args.len() != plain + 1 {
            return self.err(at, "wrong number of arguments");
        }
        let k = if float { K::Float } else { K::Int };
        // An element index may follow the address.
        self.address(args, args.len() > plain, bytes)?;
        if store && float {
            let slot = self.keep();
            self.fexpr(&args[args.len() - 1])?;
            self.a().load(RCX, RBP, slot);
            if bytes == 8 {
                self.raw(&[0xF2, 0x0F, 0x11, 0x01]); // movsd [rcx], xmm0
            } else {
                self.raw(&[0xF2, 0x0F, 0x5A, 0xC0, 0xF3, 0x0F, 0x11, 0x01]);
            }
            return Ok(K::Unit);
        }
        if !store {
            match (bytes, signed, float) {
                (1, false, _) => self.raw(&[0x0F, 0xB6, 0x00]),
                (1, true, _) => self.raw(&[0x48, 0x0F, 0xBE, 0x00]),
                (2, false, _) => self.raw(&[0x0F, 0xB7, 0x00]),
                (2, true, _) => self.raw(&[0x48, 0x0F, 0xBF, 0x00]),
                (4, _, true) => {
                    self.raw(&[0xF3, 0x0F, 0x10, 0x00, 0xF3, 0x0F, 0x5A, 0xC0]);
                    self.x0_into_rax();
                }
                (4, false, _) => self.raw(&[0x8B, 0x00]),
                (4, true, _) => self.raw(&[0x48, 0x63, 0x00]),
                _ => self.a().load(RAX, RAX, 0),
            }
            return Ok(k);
        }
        let slot = self.keep();
        self.expr_as(&args[args.len() - 1], k)?;
        self.a().load(RCX, RBP, slot);
        match (bytes, float) {
            (1, _) => self.raw(&[0x88, 0x01]),
            (2, _) => self.raw(&[0x66, 0x89, 0x01]),
            (4, true) => {
                self.rax_into_x0();
                self.raw(&[0xF2, 0x0F, 0x5A, 0xC0, 0xF3, 0x0F, 0x11, 0x01]);
            }
            (4, _) => self.raw(&[0x89, 0x01]),
            _ => self.a().store(RCX, 0, RAX),
        }
        Ok(K::Unit)
    }

    fn method(&mut self, name: &str, base: &Expr, args: &[Expr], at: u32) -> Res<K> {
        let name = match name {
            "powf" | "powi" => "pow",
            "log" => "ln",
            n => n,
        };
        let k = self.expr(base)?;
        let x = self.keep();
        let arity = match name {
            "abs" | "sqrt" | "signum" => 0,
            "min" | "max" | "atan2" | "pow" | "hypot" => 1,
            "clamp" => 2,
            n if kernel::MATH.contains(&n) && n != "rem" => 0,
            _ => return self.err(at, format!("unsupported method {name}")),
        };
        if args.len() != arity {
            return self.err(at, format!("wrong number of arguments for {name}"));
        }
        match name {
            "min" | "max" | "clamp" => {
                let mut k = k;
                if k == K::Int && args.iter().any(|a| self.infer(a) == Some(K::Float)) {
                    self.load(x);
                    self.convert(K::Int, K::Float, at)?;
                    self.store(x);
                    k = K::Float;
                }
                for (i, arg) in args.iter().enumerate() {
                    self.expr_as(arg, k)?;
                    let y = self.keep();
                    // Keep x unless y is the better bound.
                    let take = if name == "min" || i == 1 {
                        BinOp::Gt
                    } else {
                        BinOp::Lt
                    };
                    let keep = self.label();
                    let cc = self.flags(take, x, k);
                    self.a().jcc(cc ^ 1, keep);
                    self.load(y);
                    self.store(x);
                    self.a().bind(keep);
                }
                self.load(x);
                Ok(k)
            }
            "abs" if k == K::Float => {
                self.load(x);
                self.a().imm(RCX, !(1u64 << 63));
                self.a().and(RAX, RCX);
                Ok(k)
            }
            "abs" => {
                self.load(x);
                self.raw(&[0x48, 0x99, 0x48, 0x31, 0xD0, 0x48, 0x29, 0xD0]);
                Ok(k)
            }
            "signum" if k == K::Int => {
                self.load(x);
                self.a().cmp_imm(RAX, 0);
                self.raw(&[
                    0x0F, 0x9F, 0xC0, 0x0F, 0x9C, 0xC1, 0x0F, 0xB6, 0xC0, 0x0F, 0xB6, 0xC9,
                ]);
                self.a().sub(RAX, RCX);
                Ok(k)
            }
            "signum" => self.err(at, "signum needs an int"),
            _ => {
                self.load(x);
                self.convert(k, K::Float, at)?;
                if name == "sqrt" {
                    self.rax_into_x0();
                    self.raw(&[0xF2, 0x0F, 0x51, 0xC0]);
                    self.x0_into_rax();
                    return Ok(K::Float);
                }
                self.store(x);
                if matches!(name, "floor" | "ceil" | "trunc") && sse41() {
                    let mode = match name {
                        "floor" => 9,
                        "ceil" => 10,
                        _ => 11,
                    };
                    self.rax_into_x0();
                    self.raw(&[0x66, 0x0F, 0x3A, 0x0B, 0xC0, mode]); // roundsd xmm0, xmm0
                    self.x0_into_rax();
                    return Ok(K::Float);
                }
                if name == "round" && sse41() {
                    // trunc(x + copysign(0.5 - epsilon, x)) rounds half away from zero.
                    self.rax_into_x0();
                    self.a().imm(RCX, 1 << 63);
                    self.rcx_to_x1();
                    self.raw(&[0x66, 0x0F, 0x54, 0xC8]); // andpd xmm1, xmm0
                    self.a().imm(RCX, 0.499_999_999_999_999_94f64.to_bits());
                    self.raw(&[0x66, 0x48, 0x0F, 0x6E, 0xD1]); // movq xmm2, rcx
                    self.raw(&[0x66, 0x0F, 0x56, 0xCA]); // orpd xmm1, xmm2
                    self.sse(0x58);
                    self.raw(&[0x66, 0x0F, 0x3A, 0x0B, 0xC0, 11]);
                    self.x0_into_rax();
                    return Ok(K::Float);
                }
                if name == "hypot" {
                    self.expr_as(&args[0], K::Float)?;
                    self.a().mov(RCX, RAX);
                    self.load(x);
                    self.rax_into_x0();
                    self.rcx_to_x1();
                    self.raw(&[0xF2, 0x0F, 0x59, 0xC0, 0xF2, 0x0F, 0x59, 0xC9]); // mulsd
                    self.sse(0x58);
                    self.raw(&[0xF2, 0x0F, 0x51, 0xC0]);
                    self.x0_into_rax();
                    return Ok(K::Float);
                }
                if let Some(arg) = args.first() {
                    self.expr_as(arg, K::Float)?;
                }
                self.math(name, x);
                Ok(K::Float)
            }
        }
    }
}
