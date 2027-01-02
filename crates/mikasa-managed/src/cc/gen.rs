//! x86-64 code generation for the managed AOT profile.
//!
//! Every function is `fn(env, argc, argv) -> value`. Locals live in the frame
//! below RBP so the collector sees them; R15 holds the runtime context.

use super::scan::Scan;
use super::*;
use mikasa_syntax::contracts::{Clause, ClauseKind};
use mikasa_syntax::expr::{AssignOp, BinOp, ExprKind as E, Literal, Pattern, StrPart, UnOp};

const CTX: R = R(15);

#[derive(Default)]
pub struct Reach {
    funcs: HashSet<usize>,
    queue: Vec<usize>,
    globals: HashSet<usize>,
    gqueue: Vec<usize>,
    classes: HashSet<usize>,
    thunks: HashMap<String, L>,
    tqueue: Vec<(String, L)>,
    pub(super) kernels: HashMap<usize, L>,
    pub(super) kqueue: Vec<usize>,
}

pub struct Lifted {
    label: L,
    module: usize,
    owner: Option<usize>,
    params: Vec<(String, Ty)>,
    captures: Vec<(String, Ty)>,
    body: Expr,
}

pub(super) fn program(c: &mut Compiler) -> Res<()> {
    for f in 0..c.funcs.len() {
        if !c.is_bundled(c.funcs[f].module) {
            c.want(f);
        }
    }
    for g in 0..c.globals.len() {
        if !c.is_bundled(c.globals[g].module) {
            c.want_global(g);
        }
    }
    for k in 0..c.classes.len() {
        if !c.is_bundled(c.classes[k].module) {
            c.reach.classes.insert(k);
        }
    }
    loop {
        if let Some(f) = c.reach.queue.pop() {
            function(c, f)?;
        } else if let Some(k) = c.reach.kqueue.pop() {
            kernel_code::function(c, k)?;
        } else if let Some(g) = c.reach.gqueue.pop() {
            global(c, g)?;
        } else if let Some(l) = c.pending.pop() {
            lifted(c, l)?;
        } else if let Some((n, l)) = c.reach.tqueue.pop() {
            thunk(c, &n, l)?;
        } else {
            // Methods reached by name on classes that are built.
            let mut more = Vec::new();
            for k in &c.reach.classes {
                for (n, f) in &c.classes[*k].methods {
                    if !c.reach.funcs.contains(f) && c.names.contains_key(n) {
                        more.push(*f);
                    }
                }
            }
            if more.is_empty() {
                break;
            }
            for f in more {
                c.want(f);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn every_function(c: &mut Compiler) -> Vec<String> {
    let mut errors = Vec::new();
    for f in 0..c.funcs.len() {
        c.reach.funcs.insert(f);
    }
    for f in 0..c.funcs.len() {
        if let Err(e) = function(c, f) {
            errors.push(format!("{}: {e}", c.funcs[f].name));
        }
    }
    while let Some(l) = c.pending.pop() {
        if let Err(e) = lifted(c, l) {
            errors.push(e);
        }
    }
    errors
}

impl Compiler {
    fn want(&mut self, f: usize) -> L {
        if self.reach.funcs.insert(f) {
            self.reach.queue.push(f);
        }
        self.funcs[f].label
    }
    fn want_global(&mut self, g: usize) -> L {
        if self.reach.globals.insert(g) {
            self.reach.gqueue.push(g);
        }
        self.globals[g].init
    }
    fn thunk(&mut self, name: &str) -> L {
        if let Some(l) = self.reach.thunks.get(name) {
            return *l;
        }
        let l = self.asm.label();
        self.reach.thunks.insert(name.to_owned(), l);
        self.reach.tqueue.push((name.to_owned(), l));
        l
    }
}

fn thunk(c: &mut Compiler, name: &str, l: L) -> Res<()> {
    let id = c
        .builtin_id(name)
        .ok_or_else(|| format!("unknown builtin {name}"))?;
    let a = &mut c.asm;
    a.align();
    a.bind(l);
    a.enter();
    a.sub_imm(RSP, 40);
    a.mov(R9, RDX);
    a.imm(RDX, id as u64);
    a.imm(RCX, op::BUILTIN);
    a.call_mem(CTX, 0);
    a.add_imm(RSP, 40);
    a.ret();
    Ok(())
}

#[derive(Clone)]
struct Local {
    slot: i32,
    ty: Ty,
    cell: bool,
}

enum Cleanup {
    Defer(Block),
    Release(i32),
}

struct Scope {
    saved: HashMap<String, Local>,
    slots: i32,
    cleanup: Vec<Cleanup>,
}

struct Loop {
    brk: L,
    cont: L,
    depth: usize,
}

struct G<'a> {
    c: &'a mut Compiler,
    m: usize,
    owner: Option<usize>,
    ret: Ty,
    locals: HashMap<String, Local>,
    scopes: Vec<Scope>,
    loops: Vec<Loop>,
    slots: i32,
    peak: i32,
    exit: L,
    captured: HashSet<String>,
    reserve: usize,
    olds: HashMap<String, i32>,
    /// Locals declared as `Arc<T>`, whose `get()` reads the shared value.
    shared: HashSet<String>,
}

fn function(c: &mut Compiler, i: usize) -> Res<()> {
    // Where there is no native kernel code, a kernel is an ordinary function.
    if kernel_code::native() && kernel_code::is_kernel(c, i) {
        return kernel_code::wrapper(c, i);
    }
    let f = &c.funcs[i];
    let (m, owner, ret, label, method, ctor) =
        (f.module, f.owner, f.ret.clone(), f.label, f.method, f.ctor);
    let body = f.body.clone();
    let params = f.params.clone();
    let name = f.name.clone();
    let mut g = G::new(
        c,
        m,
        owner,
        ret.clone(),
        label,
        Scan::block_of(&body).captured,
    );
    let argc = params.len() + method as usize;
    g.arity(&name, argc);
    let args = g.keep_reg(R8);
    let mut at = 0;
    if method {
        g.load(args_at(args, 0));
        g.bind("self", Ty::Class(owner.unwrap()));
        at = 1;
    }
    for (k, p) in params.iter().enumerate() {
        let t = g.c.ty(m, p.ty.as_ref().unwrap_or(&Type::Unknown));
        g.load(args_at(args, at + k));
        if p.ty.as_ref().is_some_and(is_arc) {
            g.shared.insert(p.name.clone());
        }
        if lent(g.c, m, p) {
            let slot = g.keep();
            g.locals.insert(
                p.name.clone(),
                Local {
                    slot,
                    ty: t,
                    cell: true,
                },
            );
        } else {
            g.bind(&p.name, t);
        }
    }
    if ctor {
        let k = owner.unwrap();
        g.c.reach.classes.insert(k);
        g.a().imm(RDX, k as u64);
        g.dispatch(op::RECORD);
        g.bind("self", Ty::Class(k));
    }
    let mut ensures = Vec::new();
    for s in &body.stmts {
        if let Stmt::Contracts { clauses, .. } = s {
            for cl in clauses {
                match &cl.kind {
                    ClauseKind::Ensures => {
                        g.snapshot(&cl.expr)?;
                        ensures.push(cl);
                    }
                    ClauseKind::Ghost(n) => {
                        let t = g.expr(&cl.expr)?;
                        g.bind(n, t);
                    }
                    ClauseKind::Requires => g.check(cl)?,
                }
            }
        }
    }
    g.body(&body, if ctor { &Ty::Unit } else { &ret })?;
    g.leave(0)?;
    let exit = g.exit;
    g.a().bind(exit);
    if ctor {
        g.read("self");
    } else if !ensures.is_empty() {
        let r = g.keep();
        g.bind("result", ret.clone());
        for cl in ensures {
            g.check(cl)?;
        }
        g.load(r);
    }
    g.finish();
    Ok(())
}

fn args_at(args: i32, k: usize) -> Src {
    Src::Arg(args, k as i32 * 8)
}

#[derive(Clone, Copy)]
enum Src {
    Slot(i32),
    Arg(i32, i32),
}
impl From<i32> for Src {
    fn from(s: i32) -> Src {
        Src::Slot(s)
    }
}

fn global(c: &mut Compiler, i: usize) -> Res<()> {
    let gl = &c.globals[i];
    let (m, label, value, ty) = (gl.module, gl.init, gl.value.clone(), gl.ty.clone());
    let mut g = G::new(
        c,
        m,
        None,
        ty.clone(),
        label,
        Scan::expr_of(&value).captured,
    );
    g.expr_as(&value, &ty)?;
    g.a().load(RCX, CTX, 8);
    g.a().store(RCX, i as i32 * 8, RAX);
    let exit = g.exit;
    g.a().bind(exit);
    g.finish();
    Ok(())
}

fn lifted(c: &mut Compiler, l: Lifted) -> Res<()> {
    let mut g = G::new(
        c,
        l.module,
        l.owner,
        Ty::Any,
        l.label,
        Scan::expr_of(&l.body).captured,
    );
    let env = g.keep_reg(RCX);
    let args = g.keep_reg(R8);
    for (k, (n, t)) in l.captures.iter().enumerate() {
        g.load(env);
        g.a().mov(RDX, RAX);
        g.a().imm(R8, k as u64);
        g.dispatch(op::CAPTURE);
        let slot = g.keep();
        g.locals.insert(
            n.clone(),
            Local {
                slot,
                ty: t.clone(),
                cell: true,
            },
        );
    }
    for (k, (n, t)) in l.params.iter().enumerate() {
        g.load(args_at(args, k));
        g.bind(n, t.clone());
    }
    match &l.body.kind {
        E::Block(b) => {
            g.body(b, &Ty::Any)?;
        }
        _ => {
            g.expr(&l.body)?;
        }
    }
    g.leave(0)?;
    let exit = g.exit;
    g.a().bind(exit);
    g.finish();
    Ok(())
}

impl<'a> G<'a> {
    fn new(
        c: &'a mut Compiler,
        m: usize,
        owner: Option<usize>,
        ret: Ty,
        label: L,
        captured: HashSet<String>,
    ) -> G<'a> {
        let exit = c.asm.label();
        c.asm.align();
        c.asm.bind(label);
        c.asm.push(RBP);
        c.asm.mov(RBP, RSP);
        let reserve = c.asm.reserve_probed();
        G {
            c,
            m,
            owner,
            ret,
            locals: HashMap::new(),
            scopes: vec![Scope {
                saved: HashMap::new(),
                slots: 0,
                cleanup: Vec::new(),
            }],
            loops: Vec::new(),
            slots: 0,
            peak: 0,
            exit,
            captured,
            reserve,
            olds: HashMap::new(),
            shared: HashSet::new(),
        }
    }

    fn finish(self) {
        let bytes = 32 + (self.peak * 8 + 15) / 16 * 16;
        let a = &mut self.c.asm;
        a.patch(self.reserve, bytes);
        a.mov(RSP, RBP);
        a.pop(RBP);
        a.ret();
    }

    fn a(&mut self) -> &mut Asm {
        &mut self.c.asm
    }
    fn label(&mut self) -> L {
        self.c.asm.label()
    }
    fn err<T>(&self, at: u32, msg: impl std::fmt::Display) -> Res<T> {
        Err(format!("{}: {msg}", self.c.at(self.m, at)))
    }

    fn arity(&mut self, name: &str, n: usize) {
        let ok = self.label();
        self.a().cmp_imm(RDX, n as i32);
        self.a().jcc(JE, ok);
        self.a().mov(R9, RDX);
        let k = self.c.const_id(Const::Str(name.to_owned()));
        self.a().load(RDX, CTX, 16);
        self.a().load(RDX, RDX, k as i32 * 8);
        self.a().imm(R8, n as u64);
        self.dispatch(op::ARITY);
        self.a().bind(ok);
    }

    // ---- frame ----

    fn alloc(&mut self, n: usize) -> i32 {
        self.slots += n.max(1) as i32;
        self.peak = self.peak.max(self.slots);
        -8 * self.slots
    }
    fn keep(&mut self) -> i32 {
        let s = self.alloc(1);
        self.a().store(RBP, s, RAX);
        s
    }
    fn keep_reg(&mut self, r: R) -> i32 {
        let s = self.alloc(1);
        self.a().store(RBP, s, r);
        s
    }
    fn load(&mut self, s: impl Into<Src>) {
        self.load_to(RAX, s);
    }
    fn load_to(&mut self, r: R, s: impl Into<Src>) {
        match s.into() {
            Src::Slot(s) => self.a().load(r, RBP, s),
            Src::Arg(p, o) => {
                self.a().load(r, RBP, p);
                self.a().load(r, r, o);
            }
        }
    }
    fn store(&mut self, s: i32) {
        self.a().store(RBP, s, RAX);
    }
    fn imm(&mut self, v: V) {
        self.a().imm(RAX, v);
    }
    fn constant(&mut self, k: Const) {
        let id = self.c.const_id(k);
        self.a().load(RAX, CTX, 16);
        self.a().load(RAX, RAX, id as i32 * 8);
    }
    fn int(&mut self, i: i64) {
        match small(i) {
            Some(v) => self.imm(v),
            None => self.constant(Const::Int(i)),
        }
    }
    fn string(&mut self, s: &str) {
        self.constant(Const::Str(s.to_owned()));
    }

    // ---- runtime ----

    fn dispatch(&mut self, o: u64) {
        self.a().imm(RCX, o);
        self.a().call_mem(CTX, 40 + o as i32 * 8);
    }
    fn safepoint(&mut self) {
        let skip = self.label();
        self.a().load(RAX, CTX, 32);
        self.a().load(RAX, RAX, 0);
        self.a().cmp_imm(RAX, 0);
        self.a().jcc(JE, skip);
        self.dispatch(op::SAFEPOINT);
        self.a().bind(skip);
    }
    /// Small integers are worked out in place; anything else goes to the runtime.
    fn fast2(&mut self, o: u64) -> bool {
        let cc = match o {
            op::EQ => JE,
            op::NE => JNE,
            op::LT => JL,
            op::LE => JLE,
            op::GT => JG,
            op::GE => JGE,
            op::ADD | op::SUB | op::MUL | op::BAND | op::BOR | op::BXOR => 0,
            _ => return false,
        };
        let slow = self.label();
        let done = self.label();
        self.a().mov(RAX, RDX);
        self.a().and(RAX, R8);
        self.a().test_imm(RAX, 1);
        self.a().jcc(JE, slow);
        if cc != 0 {
            self.a().cmp(RDX, R8);
            self.a().setcc(cc);
            // 0 -> FALSE (2), 1 -> TRUE (4)
            self.a().add(RAX, RAX);
            self.a().add_imm(RAX, 2);
        } else {
            self.a().mov(RAX, RDX);
            match o {
                op::ADD => {
                    self.a().mov(R10, R8);
                    self.a().sub_imm(R10, 1);
                    self.a().add(RAX, R10);
                    self.a().jcc(JO, slow);
                }
                op::SUB => {
                    self.a().mov(R10, R8);
                    self.a().sub_imm(R10, 1);
                    self.a().sub(RAX, R10);
                    self.a().jcc(JO, slow);
                }
                op::MUL => {
                    self.a().sub_imm(RAX, 1);
                    self.a().mov(R10, R8);
                    self.a().sar1(R10);
                    self.a().imul(RAX, R10);
                    self.a().jcc(JO, slow);
                    self.a().add_imm(RAX, 1);
                }
                op::BAND => self.a().and(RAX, R8),
                op::BOR => self.a().or(RAX, R8),
                _ => {
                    self.a().xor(RAX, R8);
                    self.a().add_imm(RAX, 1);
                }
            }
        }
        self.a().jmp(done);
        self.a().bind(slow);
        self.dispatch(o);
        self.a().bind(done);
        true
    }
    /// dispatch(o, RAX)
    fn op1(&mut self, o: u64) {
        match o {
            op::CAST_INT => {
                let done = self.label();
                self.a().test_imm(RAX, 1);
                self.a().jcc(JNE, done);
                self.a().mov(RDX, RAX);
                self.dispatch(o);
                self.a().bind(done);
            }
            op::NOT => {
                let slow = self.label();
                let done = self.label();
                self.a().mov(RDX, RAX);
                self.a().sub_imm(RDX, FALSE as i32);
                self.a().test_imm(RDX, !2);
                self.a().jcc(JNE, slow);
                self.a().imm(RDX, 6);
                self.a().xor(RAX, RDX);
                self.a().jmp(done);
                self.a().bind(slow);
                self.a().mov(RDX, RAX);
                self.dispatch(o);
                self.a().bind(done);
            }
            op::TRUTH => {
                let slow = self.label();
                let done = self.label();
                self.a().mov(RDX, RAX);
                self.a().sub_imm(RDX, FALSE as i32);
                self.a().test_imm(RDX, !2);
                self.a().jcc(JNE, slow);
                self.a().mov(RAX, RDX);
                self.a().sar1(RAX);
                self.a().jmp(done);
                self.a().bind(slow);
                self.a().mov(RDX, RAX);
                self.dispatch(o);
                self.a().bind(done);
            }
            _ => {
                self.a().mov(RDX, RAX);
                self.dispatch(o);
            }
        }
    }
    /// dispatch(o, slot, RAX)
    fn op2(&mut self, o: u64, a: i32) {
        self.a().mov(R8, RAX);
        self.load_to(RDX, a);
        if !self.fast2(o) {
            self.dispatch(o);
        }
    }
    /// dispatch(o, RAX, imm)
    fn opk(&mut self, o: u64, k: u64) {
        self.a().mov(RDX, RAX);
        self.a().imm(R8, k);
        self.dispatch(o);
    }
    /// dispatch(o, imm, argv, argc)
    fn opv(&mut self, o: u64, k: u64, argv: i32, n: usize) {
        self.a().imm(RDX, k);
        self.a().lea(R8, RBP, argv);
        self.a().imm(R9, n as u64);
        self.dispatch(o);
    }
    fn opv_slot(&mut self, o: u64, k: i32, argv: i32, n: usize) {
        self.load_to(RDX, k);
        self.a().lea(R8, RBP, argv);
        self.a().imm(R9, n as u64);
        self.dispatch(o);
    }
    fn jump_unless(&mut self, l: L) {
        self.a().cmp_imm(RAX, TRUE as i32);
        self.a().jcc(JNE, l);
    }
    fn jump_if(&mut self, l: L) {
        self.a().cmp_imm(RAX, TRUE as i32);
        self.a().jcc(JE, l);
    }

    // ---- scopes ----

    fn push_scope(&mut self) {
        self.scopes.push(Scope {
            saved: self.locals.clone(),
            slots: self.slots,
            cleanup: Vec::new(),
        });
    }
    fn pop_scope(&mut self) -> Res<()> {
        let d = self.scopes.len() - 1;
        self.leave(d)?;
        let s = self.scopes.pop().unwrap();
        self.locals = s.saved;
        self.slots = s.slots;
        Ok(())
    }
    fn drop_scope(&mut self) {
        let s = self.scopes.pop().unwrap();
        self.locals = s.saved;
        self.slots = s.slots;
    }
    /// Runs the cleanups of scopes from the innermost down to `depth`, keeping RAX.
    fn leave(&mut self, depth: usize) -> Res<()> {
        if self.scopes[depth..].iter().all(|s| s.cleanup.is_empty()) {
            return Ok(());
        }
        let mark = self.slots;
        let kept = self.keep();
        let saved = self.locals.clone();
        for d in (depth..self.scopes.len()).rev() {
            let cleanup = std::mem::take(&mut self.scopes[d].cleanup);
            for cl in cleanup.iter().rev() {
                match cl {
                    Cleanup::Defer(b) => {
                        // A defer must not run its own or later cleanups again.
                        let outer: Vec<_> = self.scopes[d..]
                            .iter_mut()
                            .map(|s| std::mem::take(&mut s.cleanup))
                            .collect();
                        self.block_stmt(b)?;
                        for (s, o) in self.scopes[d..].iter_mut().zip(outer) {
                            s.cleanup = o;
                        }
                    }
                    Cleanup::Release(s) => {
                        self.load_to(RDX, *s);
                        self.load_to(R8, kept);
                        self.dispatch(op::RELEASE);
                    }
                }
            }
            self.scopes[d].cleanup = cleanup;
            if d > 0 {
                self.locals = self.scopes[d].saved.clone();
            }
        }
        self.locals = saved;
        self.load(kept);
        self.slots = mark;
        Ok(())
    }

    fn bind(&mut self, name: &str, ty: Ty) -> i32 {
        let cell = self.captured.contains(name);
        if cell {
            self.op1(op::CELL);
        }
        let slot = self.keep();
        self.locals
            .insert(name.to_owned(), Local { slot, ty, cell });
        slot
    }
    fn read(&mut self, name: &str) -> Ty {
        let l = self.locals[name].clone();
        self.load(l.slot);
        if l.cell {
            self.op1(op::CELL_GET);
        }
        l.ty
    }
    fn write(&mut self, name: &str) {
        let l = self.locals[name].clone();
        if l.cell {
            let v = self.keep();
            self.op2(op::CELL_SET, l.slot);
            self.load(v);
            self.slots -= 1;
        } else {
            self.store(l.slot);
        }
    }

    fn read_global(&mut self, g: usize) -> Ty {
        let init = self.c.want_global(g);
        let done = self.label();
        self.a().load(RCX, CTX, 8);
        self.a().load(RAX, RCX, g as i32 * 8);
        self.a().cmp_imm(RAX, UNINIT as i32);
        self.a().jcc(JNE, done);
        self.a().imm(RCX, NULL);
        self.a().imm(RDX, 0);
        self.a().imm(R8, 0);
        self.a().call(init);
        self.a().bind(done);
        self.c.globals[g].ty.clone()
    }
    fn write_global(&mut self, g: usize) {
        self.a().load(RCX, CTX, 8);
        self.a().store(RCX, g as i32 * 8, RAX);
    }

    // ---- contracts ----

    fn check(&mut self, cl: &Clause) -> Res<()> {
        let pass = self.label();
        self.cond(&cl.expr, pass, true)?;
        let what = self.c.at(self.m, cl.span.start);
        self.string(&what);
        self.op1(op::CONTRACT);
        self.a().bind(pass);
        Ok(())
    }
    fn snapshot(&mut self, e: &Expr) -> Res<()> {
        if mikasa_syntax::contracts::old_place(e).is_some() {
            if let E::Call { args, .. } = &e.kind {
                let key = format!("{:?}", args[0].kind);
                if !self.olds.contains_key(&key) {
                    self.expr(&args[0])?;
                    let s = self.keep();
                    self.olds.insert(key, s);
                }
            }
            return Ok(());
        }
        match &e.kind {
            E::Unary { expr, .. } => self.snapshot(expr)?,
            E::Binary { lhs, rhs, .. } => {
                self.snapshot(lhs)?;
                self.snapshot(rhs)?;
            }
            _ => {}
        }
        Ok(())
    }

    // ---- statements ----

    /// Statements of a block whose last expression is its value.
    fn body(&mut self, b: &Block, ret: &Ty) -> Res<Ty> {
        let valued = b.tail.is_none() && *ret != Ty::Unit && b.stmts.last().is_some_and(yields);
        let n = b.stmts.len() - valued as usize;
        for s in &b.stmts[..n] {
            self.stmt(s)?;
        }
        if valued {
            return self.stmt_value(&b.stmts[n]);
        }
        match &b.tail {
            Some(t) if !self.tuple_binding(t)? => self.expr_as(t, ret),
            _ => {
                self.imm(NULL);
                Ok(Ty::Unit)
            }
        }
    }

    fn stmt_value(&mut self, s: &Stmt) -> Res<Ty> {
        match s {
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                let no = self.label();
                let end = self.label();
                self.push_scope();
                self.test(cond, let_pattern.as_ref(), no)?;
                let a = self.block_value(then)?;
                self.drop_scope();
                self.a().jmp(end);
                self.a().bind(no);
                let b = match els {
                    Some(e) => self.stmt_value(e)?,
                    None => {
                        self.imm(NULL);
                        Ty::Unit
                    }
                };
                self.a().bind(end);
                Ok(join(a, b))
            }
            Stmt::BlockStmt(b) | Stmt::Unsafe { body: b, .. } => self.block_value(b),
            Stmt::Expr(e) => self.expr(e),
            _ => {
                self.stmt(s)?;
                self.imm(NULL);
                Ok(Ty::Unit)
            }
        }
    }

    fn block_stmt(&mut self, b: &Block) -> Res<()> {
        self.push_scope();
        for s in &b.stmts {
            self.stmt(s)?;
        }
        if let Some(t) = &b.tail {
            self.expr_stmt(t)?;
        }
        self.imm(NULL);
        self.pop_scope()
    }

    fn block_value(&mut self, b: &Block) -> Res<Ty> {
        self.push_scope();
        let t = self.body(b, &Ty::Any)?;
        self.pop_scope()?;
        Ok(t)
    }

    fn expr_stmt(&mut self, e: &Expr) -> Res<()> {
        if self.tuple_binding(e)? {
            return Ok(());
        }
        self.expr(e)?;
        Ok(())
    }

    /// `(a, b) = t` declares both names.
    fn tuple_binding(&mut self, e: &Expr) -> Res<bool> {
        let E::Assign {
            target,
            op: AssignOp::Plain,
            value,
        } = &e.kind
        else {
            return Ok(false);
        };
        let E::Tuple(xs) = &target.kind else {
            return Ok(false);
        };
        let t = self.expr(value)?;
        let s = self.keep();
        self.bind_tuple(xs, s, &t)?;
        Ok(true)
    }
    fn bind_tuple(&mut self, xs: &[Expr], s: i32, t: &Ty) -> Res<()> {
        for (i, x) in xs.iter().enumerate() {
            let et = match t {
                Ty::Tuple(ts) => ts.get(i).cloned().unwrap_or(Ty::Any),
                Ty::List(e) => (**e).clone(),
                _ => Ty::Any,
            };
            match &x.kind {
                E::Ident(n) if n == "_" => {}
                E::Ident(n) => {
                    self.load(s);
                    self.opk(op::TUPLE_GET, i as u64);
                    self.bind(n, et);
                }
                E::Tuple(inner) => {
                    self.load(s);
                    self.opk(op::TUPLE_GET, i as u64);
                    let k = self.keep();
                    self.bind_tuple(inner, k, &et)?;
                }
                _ => return self.err(x.span.start, "expected a name in the tuple binding"),
            }
        }
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt) -> Res<()> {
        let at = s.span().start;
        match s {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                ..
            } => {
                let declared = ty.as_ref().map(|t| self.c.ty(self.m, t));
                let want = declared.clone().unwrap_or(Ty::Any);
                if !*mutable && ty.is_none() {
                    if let Some(v) = value {
                        if let Some(l) = self.locals.get(name).cloned() {
                            self.expr_as(v, &l.ty)?;
                            self.write(name);
                            return Ok(());
                        }
                        if let Some(Sym::Global(g)) = self.c.lookup(self.m, name) {
                            let t = self.c.globals[g].ty.clone();
                            self.expr_as(v, &t)?;
                            self.write_global(g);
                            return Ok(());
                        }
                    }
                }
                let t = match value {
                    Some(v) => self.expr_as(v, &want)?,
                    None => {
                        self.a().imm(RDX, want.default().code());
                        self.dispatch(op::DEFAULT);
                        want.clone()
                    }
                };
                let t = if want == Ty::Any { t } else { want };
                if ty.as_ref().is_some_and(is_arc)
                    || value.as_ref().is_some_and(|v| self.makes_shared(v))
                {
                    self.shared.insert(name.clone());
                }
                let guard = value
                    .as_ref()
                    .is_some_and(|v| is_lock(v) || self.slot_guard(v));
                let slot = self.bind(name, t);
                if guard && !self.locals[name].cell {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .cleanup
                        .push(Cleanup::Release(slot));
                }
            }
            Stmt::Return { value, .. } => {
                match value {
                    Some(v) => {
                        let r = self.ret.clone();
                        self.expr_as(v, &r)?;
                    }
                    None => self.imm(NULL),
                }
                self.leave(0)?;
                let x = self.exit;
                self.a().jmp(x);
            }
            Stmt::Yield { .. } => {
                return self.err(at, "yield is not supported in the managed AOT profile")
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                let Some(l) = self.loops.last() else {
                    return self.err(at, "break or continue outside a loop");
                };
                let (to, d) = (
                    if matches!(s, Stmt::Break { .. }) {
                        l.brk
                    } else {
                        l.cont
                    },
                    l.depth,
                );
                self.imm(NULL);
                self.leave(d)?;
                self.a().jmp(to);
            }
            Stmt::IncDec { target, inc, .. } => {
                let one = Expr::new(E::Literal(Literal::Int(1)), target.span);
                self.assign(
                    target,
                    if *inc { AssignOp::Add } else { AssignOp::Sub },
                    &one,
                )?;
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                let no = self.label();
                let end = self.label();
                self.push_scope();
                self.test(cond, let_pattern.as_ref(), no)?;
                self.block_stmt(then)?;
                self.drop_scope();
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
                let_pattern,
                body,
                ..
            } => {
                let top = self.label();
                let end = self.label();
                self.a().bind(top);
                self.push_scope();
                self.test(cond, let_pattern.as_ref(), end)?;
                self.loop_body(body, top, end)?;
                self.drop_scope();
                self.a().bind(end);
            }
            Stmt::Loop { body, .. } => {
                let top = self.label();
                let end = self.label();
                self.a().bind(top);
                self.loop_body(body, top, end)?;
                self.a().bind(end);
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } if matches!(
                iter.kind,
                E::Range {
                    inclusive: false,
                    ..
                }
            ) =>
            {
                let E::Range {
                    start, end: stop, ..
                } = &iter.kind
                else {
                    unreachable!()
                };
                let top = self.label();
                let end = self.label();
                self.push_scope();
                self.expr(start)?;
                self.op1(op::CAST_INT);
                let from = self.keep();
                self.expr(stop)?;
                self.op1(op::CAST_INT);
                let to = self.keep();
                let item = self.alloc(1);
                let slow = self.label();
                let body_at = self.label();
                self.a().bind(top);
                self.load(from);
                self.load_to(RDX, to);
                self.a().mov(RCX, RAX);
                self.a().and(RCX, RDX);
                self.a().test_imm(RCX, 1);
                self.a().jcc(JE, slow);
                self.a().cmp(RAX, RDX);
                self.a().jcc(JGE, end);
                self.store(item);
                self.a().add_imm(RAX, 2);
                self.store(from);
                self.a().jmp(body_at);
                self.a().bind(slow);
                self.a().mov(R8, RDX);
                self.load_to(RDX, from);
                self.dispatch(op::GE);
                self.jump_if(end);
                self.load(from);
                self.store(item);
                self.a().mov(RDX, RAX);
                self.a().imm(R8, small(1).unwrap());
                self.dispatch(op::ADD);
                self.store(from);
                self.a().bind(body_at);
                self.pattern(pattern, item, &Ty::Int, end)?;
                self.loop_body(body, top, end)?;
                self.a().bind(end);
                self.drop_scope();
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                let top = self.label();
                let end = self.label();
                self.push_scope();
                let t = self.expr(iter)?;
                let et = match &t {
                    Ty::List(e) | Ty::Set(e) => (**e).clone(),
                    Ty::Map(k, v) => Ty::Tuple(vec![(**k).clone(), (**v).clone()]),
                    Ty::Str => Ty::Str,
                    _ if matches!(iter.kind, E::Range { .. }) => Ty::Int,
                    _ => Ty::Any,
                };
                self.op1(op::ITER);
                let it = self.keep();
                self.a().bind(top);
                self.load(it);
                self.op1(op::ITER_DONE);
                self.jump_if(end);
                self.load(it);
                self.op1(op::ITER_NEXT);
                let item = self.keep();
                self.pattern(pattern, item, &et, end)?;
                self.loop_body(body, top, end)?;
                self.a().bind(end);
                self.drop_scope();
            }
            Stmt::Unsafe { body, .. } | Stmt::BlockStmt(body) => self.block_stmt(body)?,
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                let no = self.label();
                let ok = self.label();
                let before = self.locals.clone();
                self.test(cond, let_pattern.as_ref(), no)?;
                self.a().jmp(ok);
                self.a().bind(no);
                let after = std::mem::replace(&mut self.locals, before);
                self.block_stmt(els)?;
                self.locals = after;
                self.a().bind(ok);
            }
            Stmt::Defer { body, .. } => {
                self.scopes
                    .last_mut()
                    .unwrap()
                    .cleanup
                    .push(Cleanup::Defer(body.clone()));
            }
            Stmt::Expr(e) => self.expr_stmt(e)?,
            Stmt::Contracts { .. } => {}
        }
        Ok(())
    }

    fn slot_guard(&self, e: &Expr) -> bool {
        let E::Call { callee, .. } = &e.kind else {
            return false;
        };
        let sym = match &callee.kind {
            E::Ident(n) => self.c.lookup(self.m, n),
            E::Path { segments } => self.resolve_path(segments).0,
            _ => None,
        };
        matches!(sym, Some(Sym::LibItem(b)) if matches!(b.as_str(), "sync::mutex_guard" | "sync::rwlock_read_guard" | "sync::rwlock_write_guard"))
    }

    fn loop_body(&mut self, body: &Block, top: L, end: L) -> Res<()> {
        let cont = self.label();
        self.loops.push(Loop {
            brk: end,
            cont,
            depth: self.scopes.len(),
        });
        self.block_stmt(body)?;
        self.loops.pop();
        self.a().bind(cont);
        self.safepoint();
        self.a().jmp(top);
        Ok(())
    }

    fn test(&mut self, cond: &Expr, pat: Option<&Pattern>, no: L) -> Res<()> {
        match pat {
            Some(p) => {
                let t = self.expr(cond)?;
                let s = self.keep();
                self.pattern(p, s, &t, no)
            }
            None => self.cond(cond, no, false),
        }
    }

    fn cond(&mut self, e: &Expr, to: L, yes: bool) -> Res<()> {
        match &e.kind {
            E::Binary {
                op: BinOp::And,
                lhs,
                rhs,
            } => {
                if yes {
                    let skip = self.label();
                    self.cond(lhs, skip, false)?;
                    self.cond(rhs, to, true)?;
                    self.a().bind(skip);
                } else {
                    self.cond(lhs, to, false)?;
                    self.cond(rhs, to, false)?;
                }
                return Ok(());
            }
            E::Binary {
                op: BinOp::Or,
                lhs,
                rhs,
            } => {
                if yes {
                    self.cond(lhs, to, true)?;
                    self.cond(rhs, to, true)?;
                } else {
                    let skip = self.label();
                    self.cond(lhs, skip, true)?;
                    self.cond(rhs, to, false)?;
                    self.a().bind(skip);
                }
                return Ok(());
            }
            E::Unary {
                op: UnOp::Not,
                expr,
            } => return self.cond(expr, to, !yes),
            _ => {}
        }
        let t = self.expr(e)?;
        if t == Ty::Bool {
            if yes {
                self.jump_if(to)
            } else {
                self.jump_unless(to)
            }
        } else {
            self.op1(op::TRUTH);
            self.a().cmp_imm(RAX, 0);
            self.a().jcc(if yes { JNE } else { JE }, to);
        }
        Ok(())
    }

    // ---- patterns ----

    fn variant(&self, name: &str, t: &Ty) -> Option<u32> {
        if let Some((owner, v)) = name.rsplit_once("::") {
            let sym = match owner.rsplit_once("::") {
                Some((md, o)) => match self.c.lookup(self.m, md) {
                    Some(Sym::Module(x)) => self.c.modules[x].scope.get(o).cloned(),
                    Some(Sym::Lib(l)) => self.c.lib_sym(&l, o),
                    _ => None,
                },
                None => self.c.lookup(self.m, owner),
            };
            return match sym {
                Some(Sym::Enum(e)) => self.c.enums[e].variants.get(v).copied(),
                _ => None,
            };
        }
        if let Ty::Enum(e) = t {
            if let Some(v) = self.c.enums[*e].variants.get(name) {
                return Some(*v);
            }
        }
        if name.starts_with(|c: char| c.is_uppercase()) {
            let mut found = None;
            for s in self.c.modules[self.m].scope.values() {
                if let Sym::Enum(e) = s {
                    if let Some(v) = self.c.enums[*e].variants.get(name) {
                        found = Some(*v);
                    }
                }
            }
            return found;
        }
        None
    }

    fn pattern(&mut self, p: &Pattern, s: i32, t: &Ty, no: L) -> Res<()> {
        match p {
            Pattern::Wildcard => {}
            Pattern::Ident(n) => match n.as_str() {
                "None" | "Option::None" | "null" => {
                    self.load(s);
                    self.a().cmp_imm(RAX, NULL as i32);
                    self.a().jcc(JNE, no);
                }
                _ if self.variant(n, t).is_some() => {
                    let v = self.variant(n, t).unwrap();
                    self.load(s);
                    self.opk(op::IS_VARIANT, v as u64);
                    self.jump_unless(no);
                }
                _ if n.contains("::") => return self.err(0, format!("unknown variant {n}")),
                _ if n.starts_with(|c: char| c.is_uppercase())
                    && matches!(self.c.lookup(self.m, n), Some(Sym::Global(g)) if !self.c.globals[g].changes) =>
                {
                    let Some(Sym::Global(g)) = self.c.lookup(self.m, n) else {
                        unreachable!()
                    };
                    self.read_global(g);
                    self.op2(op::EQ, s);
                    self.jump_unless(no);
                }
                _ => {
                    self.load(s);
                    self.bind(n, t.clone());
                }
            },
            Pattern::Literal(l) => {
                self.literal(l)?;
                self.op2(op::EQ, s);
                self.jump_unless(no);
            }
            Pattern::Range { first, last } => {
                if let Some(f) = first {
                    self.int(*f);
                    self.op2(op::GE, s);
                    self.jump_unless(no);
                }
                if let Some(l) = last {
                    self.int(*l);
                    self.op2(op::LE, s);
                    self.jump_unless(no);
                }
            }
            Pattern::Or(ps) => {
                let hit = self.label();
                let mut names = Vec::new();
                pattern_names(&ps[0], &mut names);
                names.retain(|n| {
                    n != "null" && !n.contains("::") && !n.starts_with(|c: char| c.is_uppercase())
                });
                // Every alternative binds the same names in the same slots.
                let mut shared = Vec::new();
                for n in names {
                    self.imm(NULL);
                    self.bind(&n, Ty::Any);
                    shared.push((n.clone(), self.locals[&n].clone()));
                }
                let before = self.locals.clone();
                for (i, q) in ps.iter().enumerate() {
                    let next = if i + 1 == ps.len() { no } else { self.label() };
                    self.pattern(q, s, t, next)?;
                    for (n, l) in &shared {
                        self.read(n);
                        self.locals.insert(n.clone(), l.clone());
                        self.write(n);
                    }
                    self.locals = before.clone();
                    if i + 1 < ps.len() {
                        self.a().jmp(hit);
                        self.a().bind(next);
                    }
                }
                self.a().bind(hit);
            }
            Pattern::Bind(n, q) => {
                self.pattern(q, s, t, no)?;
                self.load(s);
                self.bind(n, t.clone());
            }
            Pattern::Tuple(ps) => {
                if !matches!(t, Ty::Tuple(_)) {
                    self.load(s);
                    self.opk(op::LEN_IS, ps.len() as u64);
                    self.jump_unless(no);
                }
                for (i, q) in ps.iter().enumerate() {
                    if matches!(q, Pattern::Wildcard) {
                        continue;
                    }
                    let et = match t {
                        Ty::Tuple(ts) => ts.get(i).cloned().unwrap_or(Ty::Any),
                        _ => Ty::Any,
                    };
                    self.load(s);
                    self.opk(op::TUPLE_GET, i as u64);
                    let k = self.keep();
                    self.pattern(q, k, &et, no)?;
                }
            }
            Pattern::TupleStruct { name, elems } => {
                let short = name.rsplit("::").next().unwrap_or(name);
                let qualified = name.contains("::")
                    && !name.starts_with("Option::")
                    && !name.starts_with("Result::");
                match short {
                    "Some" if !qualified => {
                        self.load(s);
                        self.a().cmp_imm(RAX, NULL as i32);
                        self.a().jcc(JE, no);
                        if let Some(q) = elems.first() {
                            self.pattern(q, s, &t.inner(), no)?;
                        }
                    }
                    "Ok" if !qualified => {
                        self.load(s);
                        self.op1(op::IS_ERR);
                        self.jump_if(no);
                        if let Some(q) = elems.first() {
                            let inner = t.inner();
                            let s = if may_be_result(&inner) {
                                self.load(s);
                                self.op1(op::OK_VALUE);
                                self.keep()
                            } else {
                                s
                            };
                            self.pattern(q, s, &inner, no)?;
                        }
                    }
                    "Err" if !qualified => {
                        self.load(s);
                        self.op1(op::IS_ERR);
                        self.jump_unless(no);
                        if let Some(q) = elems.first() {
                            let et = match t {
                                Ty::Res(_, e) => (**e).clone(),
                                _ => Ty::Any,
                            };
                            self.load(s);
                            self.op1(op::ERR_VALUE);
                            let k = self.keep();
                            self.pattern(q, k, &et, no)?;
                        }
                    }
                    _ => {
                        let Some(v) = self.variant(name, t) else {
                            return self.err(0, format!("unknown variant {name}"));
                        };
                        self.load(s);
                        self.opk(op::IS_VARIANT, v as u64);
                        self.jump_unless(no);
                        for (i, q) in elems.iter().enumerate() {
                            if matches!(q, Pattern::Wildcard) {
                                continue;
                            }
                            self.load(s);
                            self.opk(op::PAYLOAD, i as u64);
                            let k = self.keep();
                            self.pattern(q, k, &Ty::Any, no)?;
                        }
                    }
                }
            }
            Pattern::Fields { name, fields, .. } if self.variant(name, t).is_some() => {
                let v = self.variant(name, t).unwrap();
                let order = self
                    .c
                    .enums
                    .iter()
                    .find_map(|e| e.fields.get(&v))
                    .cloned()
                    .unwrap_or_default();
                self.load(s);
                self.opk(op::IS_VARIANT, v as u64);
                self.jump_unless(no);
                for (f, q) in fields {
                    let Some(i) = order.iter().position(|o| o == f) else {
                        return self.err(0, format!("{name} has no field {f}"));
                    };
                    self.load(s);
                    self.opk(op::PAYLOAD, i as u64);
                    let x = self.keep();
                    self.pattern(q, x, &Ty::Any, no)?;
                }
            }
            Pattern::Fields { name, fields, .. } => {
                let segs: Vec<String> = name.split("::").map(str::to_owned).collect();
                let Some(Sym::Class(k)) = self.resolve_path(&segs).0 else {
                    return self.err(0, format!("unknown class {name} in pattern"));
                };
                self.load(s);
                self.opk(op::IS_RECORD, k as u64);
                self.jump_unless(no);
                for (f, q) in fields {
                    let ft = self.field_ty(k, f);
                    let id = self.c.name_id(f);
                    self.load(s);
                    self.opk(op::FIELD, id as u64);
                    let x = self.keep();
                    self.pattern(q, x, &ft, no)?;
                }
            }
        }
        Ok(())
    }

    fn field_ty(&self, k: usize, f: &str) -> Ty {
        self.c.classes[k]
            .fields
            .iter()
            .find(|x| x.0 == f)
            .map_or(Ty::Any, |x| x.1.clone())
    }

    // ---- expressions ----

    fn expr_as(&mut self, e: &Expr, want: &Ty) -> Res<Ty> {
        if *want == Ty::Float {
            if let E::Literal(Literal::Int(i)) = e.kind {
                self.constant(Const::Float(i as f64));
                return Ok(Ty::Float);
            }
            let t = self.expr(e)?;
            if t == Ty::Int {
                self.op1(op::CAST_FLOAT);
            }
            return Ok(Ty::Float);
        }
        if let (Ty::List(et), E::Array(xs)) = (want, &e.kind) {
            let base = self.alloc(xs.len());
            for (i, x) in xs.iter().enumerate() {
                self.expr_as(x, et)?;
                self.store(base + 8 * i as i32);
            }
            self.a().lea(RDX, RBP, base);
            self.a().imm(R8, xs.len() as u64);
            self.dispatch(op::LIST);
            return Ok(want.clone());
        }
        self.expr(e)
    }

    fn expr(&mut self, e: &Expr) -> Res<Ty> {
        let mark = self.slots;
        let t = self.expr_inner(e)?;
        self.slots = mark;
        Ok(t)
    }

    fn literal(&mut self, l: &Literal) -> Res<Ty> {
        Ok(match l {
            Literal::Int(i) => {
                self.int(*i);
                Ty::Int
            }
            Literal::Float(f) => {
                self.constant(Const::Float(*f));
                Ty::Float
            }
            Literal::Bool(b) => {
                self.imm(boolean(*b));
                Ty::Bool
            }
            Literal::Str(t) => {
                match t.parts.as_slice() {
                    [] => self.string(""),
                    [StrPart::Lit(s)] => self.string(s),
                    parts => {
                        let base = self.alloc(parts.len());
                        for (i, p) in parts.iter().enumerate() {
                            match p {
                                StrPart::Lit(s) => self.string(s),
                                StrPart::Expr(x) => {
                                    self.expr(x)?;
                                }
                            }
                            self.store(base + 8 * i as i32);
                        }
                        self.a().lea(RDX, RBP, base);
                        self.a().imm(R8, parts.len() as u64);
                        self.dispatch(op::CONCAT);
                    }
                }
                Ty::Str
            }
        })
    }

    fn expr_inner(&mut self, e: &Expr) -> Res<Ty> {
        let at = e.span.start;
        Ok(match &e.kind {
            E::Literal(l) => self.literal(l)?,
            E::Ident(n) => self.ident(n, at)?,
            E::Path { segments } => self.path(segments, at)?,
            E::Member {
                base,
                field,
                optional,
            } if field.contains('.') => {
                let mut chain = (**base).clone();
                let mut first = *optional;
                for part in field.split('.') {
                    chain = Expr::new(
                        E::Member {
                            base: Box::new(chain),
                            field: part.to_owned(),
                            optional: first,
                        },
                        e.span,
                    );
                    first = false;
                }
                self.expr(&chain)?
            }
            E::Member {
                base,
                field,
                optional,
            } => {
                if let E::Ident(n) = &base.kind {
                    if !self.locals.contains_key(n)
                        && matches!(self.c.lookup(self.m, n), Some(Sym::Module(_) | Sym::Lib(_)))
                    {
                        return self.path(&[n.clone(), field.clone()], at);
                    }
                }
                let bt = self.expr(base)?;
                let id = self.c.name_id(field);
                if *optional {
                    let end = self.label();
                    self.a().cmp_imm(RAX, NULL as i32);
                    self.a().jcc(JE, end);
                    self.opk(op::FIELD, id as u64);
                    self.a().bind(end);
                    Ty::opt(self.member_ty(&bt.inner(), field))
                } else {
                    self.opk(op::FIELD, id as u64);
                    self.member_ty(&bt, field)
                }
            }
            E::Call {
                callee,
                args,
                turbofish,
            } => self.call(callee, args, turbofish.as_deref(), at)?,
            E::Index { base, index } => {
                let bt = self.expr(base)?;
                let b = self.keep();
                if let E::Range {
                    start,
                    end,
                    inclusive,
                } = &index.kind
                {
                    self.expr(start)?;
                    let s = self.keep();
                    self.expr(end)?;
                    self.a().mov(R9, RAX);
                    self.load_to(R8, s);
                    self.load_to(RDX, b);
                    self.dispatch(if *inclusive {
                        op::SLICE_INCL
                    } else {
                        op::SLICE
                    });
                    bt
                } else {
                    self.expr(index)?;
                    self.op2(op::INDEX, b);
                    match bt {
                        Ty::List(x) => *x,
                        Ty::Map(_, v) => *v,
                        Ty::Json => Ty::Json,
                        Ty::Str | Ty::Bytes => Ty::Int,
                        _ => Ty::Any,
                    }
                }
            }
            E::Cast { expr, ty } => {
                self.expr(expr)?;
                let t = self.c.ty(self.m, ty);
                match t {
                    Ty::Int => self.op1(op::CAST_INT),
                    Ty::Float => self.op1(op::CAST_FLOAT),
                    _ => {}
                }
                t
            }
            E::Try { expr } => {
                let t = self.expr(expr)?;
                let ok = self.label();
                let s = self.keep();
                let opt =
                    matches!(t, Ty::Opt(_)) || (t == Ty::Any && matches!(self.ret, Ty::Opt(_)));
                if opt {
                    self.a().cmp_imm(RAX, NULL as i32);
                    self.a().jcc(JNE, ok);
                } else {
                    self.op1(op::IS_ERR);
                    self.jump_unless(ok);
                }
                self.load(s);
                self.leave(0)?;
                let x = self.exit;
                self.a().jmp(x);
                self.a().bind(ok);
                self.load(s);
                let inner = t.inner();
                if !opt && may_be_result(&inner) {
                    self.op1(op::OK_VALUE);
                }
                inner
            }
            E::Unary { op: u, expr } => {
                let t = self.expr(expr)?;
                match u {
                    UnOp::Neg => {
                        self.op1(op::NEG);
                        t
                    }
                    UnOp::Not => {
                        self.op1(op::NOT);
                        t
                    }
                    UnOp::Ref | UnOp::RefMut => t,
                    UnOp::Deref => {
                        if is_lock(expr) {
                            let g = self.keep();
                            self.op1(op::DEREF);
                            let v = self.keep();
                            self.load_to(RDX, g);
                            self.a().imm(R8, NULL);
                            self.dispatch(op::RELEASE);
                            self.load(v);
                        } else {
                            self.op1(op::DEREF);
                        }
                        if t == Ty::Native {
                            Ty::Any
                        } else {
                            t
                        }
                    }
                }
            }
            E::Binary {
                op: BinOp::And | BinOp::Or,
                ..
            } => {
                let no = self.label();
                let end = self.label();
                self.cond(e, no, false)?;
                self.imm(TRUE);
                self.a().jmp(end);
                self.a().bind(no);
                self.imm(FALSE);
                self.a().bind(end);
                Ty::Bool
            }
            E::Binary { op: b, lhs, rhs } => {
                let lt = self.expr(lhs)?;
                let l = self.keep();
                let rt = self.expr(rhs)?;
                let o = binop(*b);
                self.op2(o, l);
                if (op::EQ..=op::GE).contains(&o) {
                    Ty::Bool
                } else if lt == Ty::Str || (rt == Ty::Str && o == op::ADD) {
                    Ty::Str
                } else if lt == Ty::Float || rt == Ty::Float {
                    Ty::Float
                } else if lt == Ty::Any {
                    rt
                } else {
                    lt
                }
            }
            E::Ternary { cond, then, els } => {
                let no = self.label();
                let end = self.label();
                self.cond(cond, no, false)?;
                let a = self.expr(then)?;
                self.a().jmp(end);
                self.a().bind(no);
                let b = self.expr(els)?;
                self.a().bind(end);
                join(a, b)
            }
            E::NullCoalesce { lhs, rhs } => {
                let t = self.expr(lhs)?;
                let end = self.label();
                let s = self.keep();
                let other = self.label();
                self.op1(op::IS_ERR);
                self.jump_if(other);
                self.load(s);
                if matches!(t, Ty::Res(..)) {
                    if may_be_result(&t.inner()) {
                        self.op1(op::OK_VALUE);
                    }
                    self.a().jmp(end);
                } else {
                    self.a().cmp_imm(RAX, NULL as i32);
                    self.a().jcc(JNE, end);
                }
                self.a().bind(other);
                let r = self.expr(rhs)?;
                self.a().bind(end);
                let inner = t.inner();
                if inner == Ty::Any {
                    r
                } else {
                    inner
                }
            }
            E::Assign {
                target,
                op: o,
                value,
            } => {
                self.assign(target, *o, value)?;
                Ty::Unit
            }
            E::Range {
                start,
                end,
                inclusive,
            } => {
                self.expr(start)?;
                let s = self.keep();
                self.expr(end)?;
                self.op2(
                    if *inclusive {
                        op::RANGE_INCL
                    } else {
                        op::RANGE
                    },
                    s,
                );
                Ty::List(Box::new(Ty::Int))
            }
            E::Array(xs) => {
                let base = self.alloc(xs.len());
                let mut t = None;
                for (i, x) in xs.iter().enumerate() {
                    let xt = self.expr(x)?;
                    t = Some(match t {
                        Some(p) => join(p, xt),
                        None => xt,
                    });
                    self.store(base + 8 * i as i32);
                }
                self.a().lea(RDX, RBP, base);
                self.a().imm(R8, xs.len() as u64);
                self.dispatch(op::LIST);
                Ty::list(t.unwrap_or(Ty::Any))
            }
            E::Tuple(xs) => {
                if xs.is_empty() {
                    self.imm(NULL);
                    return Ok(Ty::Unit);
                }
                let base = self.alloc(xs.len());
                let mut ts = Vec::new();
                for (i, x) in xs.iter().enumerate() {
                    ts.push(self.expr(x)?);
                    self.store(base + 8 * i as i32);
                }
                self.a().lea(RDX, RBP, base);
                self.a().imm(R8, xs.len() as u64);
                self.dispatch(op::TUPLE);
                Ty::Tuple(ts)
            }
            E::Closure { params, body } => {
                self.closure(params, body, &[])?;
                Ty::Closure
            }
            E::StructLit {
                name,
                fields,
                spread,
            } => self.record(name, fields, spread.as_deref(), at)?,
            E::If { cond, then, els } => {
                let no = self.label();
                let end = self.label();
                self.cond(cond, no, false)?;
                let a = self.expr(then)?;
                self.a().jmp(end);
                self.a().bind(no);
                let b = match els {
                    Some(x) => self.expr(x)?,
                    None => {
                        self.imm(NULL);
                        Ty::Unit
                    }
                };
                self.a().bind(end);
                join(a, b)
            }
            E::Match { scrutinee, arms } => {
                let t = self.expr(scrutinee)?;
                let s = self.keep();
                let end = self.label();
                let mut out: Option<Ty> = None;
                for arm in arms {
                    let next = self.label();
                    self.push_scope();
                    self.pattern(&arm.pattern, s, &t, next)?;
                    if let Some(g) = &arm.guard {
                        self.cond(g, next, false)?;
                    }
                    let bt = self.expr(&arm.body)?;
                    out = Some(match out {
                        Some(p) => join(p, bt),
                        None => bt,
                    });
                    self.drop_scope();
                    self.a().jmp(end);
                    self.a().bind(next);
                }
                self.load(s);
                self.op1(op::NO_MATCH);
                self.a().bind(end);
                out.unwrap_or(Ty::Any)
            }
            E::Block(b) => self.block_value(b)?,
            E::Raw(r) => return self.err(at, format!("unsupported syntax {r}")),
        })
    }

    fn member_ty(&self, t: &Ty, f: &str) -> Ty {
        match t {
            Ty::Class(k) => self.field_ty(*k, f),
            Ty::Tuple(ts) => f
                .parse::<usize>()
                .ok()
                .and_then(|i| ts.get(i).cloned())
                .unwrap_or(Ty::Any),
            Ty::Json => Ty::Json,
            Ty::Map(_, v) => (**v).clone(),
            _ => Ty::Any,
        }
    }

    fn ident(&mut self, n: &str, at: u32) -> Res<Ty> {
        if self.locals.contains_key(n) {
            return Ok(self.read(n));
        }
        match n {
            "None" | "null" => {
                self.imm(NULL);
                return Ok(Ty::opt(Ty::Any));
            }
            _ => {}
        }
        if let Some(s) = self.c.lookup(self.m, n) {
            return self.sym_value(s, n, at);
        }
        if let Some(v) = self.variant(n, &Ty::Any) {
            if self.c.meta.variants[v as usize].arity == 0 {
                self.constant(Const::Variant(v));
                return Ok(Ty::Any);
            }
        }
        if let Some(k) = self.owner {
            if self.locals.contains_key("self") && self.c.classes[k].fields.iter().any(|f| f.0 == n)
            {
                self.read("self");
                let id = self.c.name_id(n);
                self.opk(op::FIELD, id as u64);
                return Ok(self.field_ty(k, n));
            }
        }
        self.err(at, format!("unknown name {n}"))
    }

    fn sym_value(&mut self, s: Sym, n: &str, at: u32) -> Res<Ty> {
        match s {
            Sym::Global(g) => Ok(self.read_global(g)),
            Sym::Func(f) => {
                self.c.want(f);
                self.constant(Const::Func(f as u32));
                Ok(Ty::Closure)
            }
            Sym::LibItem(b) if crate::rt::known_builtin(&b) => {
                self.thunk_value(&b);
                Ok(Ty::Closure)
            }
            _ => self.err(at, format!("{n} is not a value")),
        }
    }

    fn thunk_value(&mut self, b: &str) {
        let l = self.c.thunk(b);
        let base = self.alloc(0);
        self.a().offset_of(RDX, l);
        self.a().lea(R8, RBP, base);
        self.a().imm(R9, 0);
        self.dispatch(op::CLOSURE);
    }

    /// Resolves a path to its owner and the remaining segments.
    fn resolve_path<'s>(&self, segs: &'s [String]) -> (Option<Sym>, &'s [String]) {
        let mut cur = if segs[0] == "Self" {
            self.owner.map(Sym::Class)
        } else {
            self.c.lookup(self.m, &segs[0])
        };
        let mut i = 1;
        while i < segs.len() {
            match &cur {
                Some(Sym::Module(x)) => cur = self.c.modules[*x].scope.get(&segs[i]).cloned(),
                Some(Sym::Lib(l)) => cur = self.c.lib_sym(l, &segs[i]),
                _ => break,
            }
            i += 1;
        }
        (cur, &segs[i..])
    }

    fn path(&mut self, segs: &[String], at: u32) -> Res<Ty> {
        let full = segs.join("::");
        if full == "Option::None" {
            self.imm(NULL);
            return Ok(Ty::opt(Ty::Any));
        }
        if let Some(v) = numeric_const(&segs[0], segs.get(1).map_or("", |s| s)) {
            return self.literal(&v);
        }
        let (s, rest) = self.resolve_path(segs);
        match (s, rest) {
            (Some(Sym::Enum(e)), [v]) => {
                let Some(&id) = self.c.enums[e].variants.get(v) else {
                    return self.err(at, format!("unknown variant {full}"));
                };
                self.constant(Const::Variant(id));
                Ok(Ty::Enum(e))
            }
            (Some(Sym::Class(k)), [f]) => {
                let cl = &self.c.classes[k];
                let Some(&id) = cl.statics.get(f).or_else(|| cl.methods.get(f)) else {
                    return self.err(at, format!("unknown {full}"));
                };
                self.sym_value(Sym::Func(id), &full, at)
            }
            (Some(Sym::LibItem(b)), [v]) if b == "atomic::Ordering" => {
                let n = ["Relaxed", "Release", "Acquire", "AcqRel", "SeqCst"]
                    .iter()
                    .position(|x| x == v);
                let Some(n) = n else {
                    return self.err(at, format!("unknown {full}"));
                };
                self.int(n as i64);
                Ok(Ty::Int)
            }
            (Some(Sym::LibItem(b)), [f]) => {
                let name = builtin_member(&b, f);
                if crate::rt::known_builtin(&name) {
                    self.thunk_value(&name);
                    Ok(Ty::Closure)
                } else {
                    self.err(at, format!("unknown {full}"))
                }
            }
            (Some(s), []) => self.sym_value(s, &full, at),
            (None, _) if crate::rt::known_builtin(&full) => {
                self.thunk_value(&full);
                Ok(Ty::Closure)
            }
            _ => self.err(at, format!("unknown path {full}")),
        }
    }

    fn closure(&mut self, params: &[String], body: &Expr, hint: &[Ty]) -> Res<()> {
        let used = Scan::expr_of(body).used;
        let mut caps: Vec<(String, Local)> = used
            .into_iter()
            .filter(|n| !params.contains(n))
            .filter_map(|n| self.locals.get(&n).map(|l| (n, l.clone())))
            .collect();
        caps.sort_by(|a, b| a.0.cmp(&b.0));
        let base = self.alloc(caps.len());
        for (i, (_, l)) in caps.iter().enumerate() {
            self.load(l.slot);
            if !l.cell {
                self.op1(op::CELL);
            }
            self.store(base + 8 * i as i32);
        }
        let label = self.label();
        self.c.pending.push(Lifted {
            label,
            module: self.m,
            owner: self.owner,
            params: params
                .iter()
                .enumerate()
                .map(|(i, p)| (p.clone(), hint.get(i).cloned().unwrap_or(Ty::Any)))
                .collect(),
            captures: caps.into_iter().map(|(n, l)| (n, l.ty)).collect(),
            body: body.clone(),
        });
        let n = self.c.pending.last().unwrap().captures.len();
        self.a().offset_of(RDX, label);
        self.a().lea(R8, RBP, base);
        self.a().imm(R9, n as u64);
        self.dispatch(op::CLOSURE);
        Ok(())
    }

    fn record(
        &mut self,
        name: &str,
        fields: &[(String, Expr)],
        spread: Option<&Expr>,
        at: u32,
    ) -> Res<Ty> {
        if name == "json" {
            let mut args = Vec::new();
            for (k, v) in fields {
                args.push(Expr::new(
                    E::Literal(Literal::Str(mikasa_syntax::expr::StrTemplate {
                        parts: vec![StrPart::Lit(k.clone())],
                    })),
                    v.span,
                ));
                args.push(v.clone());
            }
            return self.call_builtin("__json_object", &args, at);
        }
        let segs: Vec<String> = name.split("::").map(str::to_owned).collect();
        if let (Some(Sym::Enum(e)), [v]) = self.resolve_path(&segs) {
            let Some(&id) = self.c.enums[e].variants.get(v) else {
                return self.err(at, format!("unknown variant {name}"));
            };
            let order = self.c.enums[e].fields.get(&id).cloned().unwrap_or_default();
            let mut args = Vec::new();
            for o in &order {
                let Some((_, x)) = fields.iter().find(|(f, _)| f == o) else {
                    return self.err(at, format!("{name} needs {o}"));
                };
                args.push(x.clone());
            }
            self.make_variant(id, &args, at)?;
            return Ok(Ty::Enum(e));
        }
        let Some(Sym::Class(k)) = self.resolve_path(&segs).0 else {
            return self.err(at, format!("unknown class {name}"));
        };
        self.c.reach.classes.insert(k);
        match spread {
            Some(s) => {
                self.expr(s)?;
                self.op1(op::CLONE);
            }
            None => {
                self.a().imm(RDX, k as u64);
                self.dispatch(op::RECORD);
            }
        }
        let r = self.keep();
        for (f, v) in fields {
            if !self.c.classes[k].fields.iter().any(|x| &x.0 == f) {
                return self.err(v.span.start, format!("{name} has no field {f}"));
            }
            let t = self.field_ty(k, f);
            self.expr_as(v, &t)?;
            let id = self.c.name_id(f);
            self.set_field(r, id);
        }
        self.load(r);
        Ok(Ty::Class(k))
    }

    fn set_field(&mut self, obj: i32, id: u32) {
        self.a().mov(R9, RAX);
        self.load_to(RDX, obj);
        self.a().imm(R8, id as u64);
        self.dispatch(op::SET_FIELD);
    }

    fn assign(&mut self, target: &Expr, o: AssignOp, value: &Expr) -> Res<()> {
        let mark = self.slots;
        let at = target.span.start;
        let combine = assign_op(o);
        match &target.kind {
            E::Ident(n) => {
                let place = self.place(n, at)?;
                let t = self.place_ty(&place);
                if let Some(c) = combine {
                    self.read_place(&place);
                    let cur = self.keep();
                    self.expr(value)?;
                    self.op2(c, cur);
                } else {
                    self.expr_as(value, &t)?;
                }
                self.write_place(&place);
            }
            E::Path { segments } => {
                let (Some(Sym::Global(g)), []) = self.resolve_path(segments) else {
                    return self.err(at, "cannot assign to this path");
                };
                let place = Place::Global(g);
                if let Some(c) = combine {
                    self.read_place(&place);
                    let cur = self.keep();
                    self.expr(value)?;
                    self.op2(c, cur);
                } else {
                    let t = self.place_ty(&place);
                    self.expr_as(value, &t)?;
                }
                self.write_place(&place);
            }
            E::Member { base, field, .. } if matches!(&base.kind, E::Ident(n) if !self.locals.contains_key(n) && matches!(self.c.lookup(self.m, n), Some(Sym::Module(_)))) =>
            {
                let E::Ident(n) = &base.kind else {
                    unreachable!()
                };
                let p = Expr::new(
                    E::Path {
                        segments: vec![n.clone(), field.clone()],
                    },
                    target.span,
                );
                self.assign(&p, o, value)?;
            }
            E::Member { base, field, .. } => {
                let bt = self.expr(base)?;
                let b = self.keep();
                let id = self.c.name_id(field);
                if let Some(c) = combine {
                    self.opk(op::FIELD, id as u64);
                    let cur = self.keep();
                    self.expr(value)?;
                    self.op2(c, cur);
                } else {
                    let t = self.member_ty(&bt, field);
                    self.expr_as(value, &t)?;
                }
                self.set_field(b, id);
            }
            E::Index { base, index } => {
                self.expr(base)?;
                let b = self.keep();
                self.expr(index)?;
                let i = self.keep();
                if let Some(c) = combine {
                    self.op2(op::INDEX, b);
                    let cur = self.keep();
                    self.expr(value)?;
                    self.op2(c, cur);
                } else {
                    self.expr(value)?;
                }
                self.a().mov(R9, RAX);
                self.load_to(RDX, b);
                self.load_to(R8, i);
                self.dispatch(op::SET_INDEX);
            }
            E::Unary {
                op: UnOp::Deref,
                expr,
            } => {
                if let E::Ident(n) = &expr.kind {
                    if let Some(l) = self.locals.get(n) {
                        if l.cell {
                            return self.assign(expr, o, value);
                        }
                        // Rebinding the name would not reach what it borrows.
                        if !matches!(l.ty, Ty::Native | Ty::Any) {
                            return self.err(
                                expr.span.start,
                                "the managed AOT cannot replace a borrowed value through `*`",
                            );
                        }
                    }
                }
                self.expr(expr)?;
                let b = self.keep();
                if let Some(c) = combine {
                    self.op1(op::DEREF);
                    let cur = self.keep();
                    self.expr(value)?;
                    self.op2(c, cur);
                } else {
                    self.expr(value)?;
                }
                self.op2(op::SET_DEREF, b);
                if is_lock(expr) {
                    let v = self.keep();
                    self.load_to(RDX, b);
                    self.a().imm(R8, NULL);
                    self.dispatch(op::RELEASE);
                    self.load(v);
                }
            }
            E::Tuple(xs) if o == AssignOp::Plain => {
                let t = self.expr(value)?;
                let s = self.keep();
                self.bind_tuple(xs, s, &t)?;
                return Ok(());
            }
            _ => return self.err(at, "cannot assign to this expression"),
        }
        self.slots = mark;
        Ok(())
    }

    fn place(&mut self, n: &str, at: u32) -> Res<Place> {
        if self.locals.contains_key(n) {
            return Ok(Place::Local(n.to_owned()));
        }
        if let Some(Sym::Global(g)) = self.c.lookup(self.m, n) {
            return Ok(Place::Global(g));
        }
        if let Some(k) = self.owner {
            if self.locals.contains_key("self") && self.c.classes[k].fields.iter().any(|f| f.0 == n)
            {
                return Ok(Place::SelfField(k, n.to_owned()));
            }
        }
        self.err(at, format!("unknown name {n}"))
    }
    fn place_ty(&self, p: &Place) -> Ty {
        match p {
            Place::Local(n) => self.locals[n].ty.clone(),
            Place::Global(g) => self.c.globals[*g].ty.clone(),
            Place::SelfField(k, f) => self.field_ty(*k, f),
        }
    }
    fn read_place(&mut self, p: &Place) {
        match p {
            Place::Local(n) => {
                self.read(n);
            }
            Place::Global(g) => {
                self.read_global(*g);
            }
            Place::SelfField(_, f) => {
                self.read("self");
                let id = self.c.name_id(f);
                self.opk(op::FIELD, id as u64);
            }
        }
    }
    fn write_place(&mut self, p: &Place) {
        match p {
            Place::Local(n) => self.write(n),
            Place::Global(g) => self.write_global(*g),
            Place::SelfField(_, f) => {
                let v = self.keep();
                self.read("self");
                let s = self.keep();
                self.load(v);
                let id = self.c.name_id(f);
                self.set_field(s, id);
                self.slots -= 2;
            }
        }
    }

    // ---- calls ----

    fn args(&mut self, args: &[Expr], want: &[Ty], skip: usize) -> Res<(i32, Vec<Ty>)> {
        let base = self.alloc(args.len() + skip);
        let mut ts = Vec::new();
        for (i, x) in args.iter().enumerate() {
            let t = match want.get(i) {
                Some(w) => self.expr_as(x, w)?,
                None => self.expr(x)?,
            };
            ts.push(t);
            self.store(base + 8 * (i + skip) as i32);
        }
        Ok((base, ts))
    }

    fn call_func(&mut self, f: usize, args: &[Expr], at: u32) -> Res<Ty> {
        let func = &self.c.funcs[f];
        let (m, method, ret) = (func.module, func.method, func.ret.clone());
        let params = func.params.clone();
        let n = params.len() + method as usize;
        if args.len() != n {
            return self.err(
                at,
                format!(
                    "{} expects {n} arguments, got {}",
                    self.c.funcs[f].name,
                    args.len()
                ),
            );
        }
        let mut want = Vec::new();
        if method {
            want.push(Ty::Any);
        }
        for p in &params {
            want.push(self.c.ty(m, p.ty.as_ref().unwrap_or(&Type::Unknown)));
        }
        let (base, _) = self.args(args, &want, 0)?;
        let mut back = Vec::new();
        for (k, p) in params.iter().enumerate() {
            if lent(self.c, m, p) {
                let i = k + method as usize;
                let at = base + 8 * i as i32;
                self.load(at);
                self.op1(op::CELL);
                self.store(at);
                let target = match &args[i].kind {
                    E::Unary {
                        op: UnOp::RefMut | UnOp::Ref,
                        expr,
                    } => (**expr).clone(),
                    _ => args[i].clone(),
                };
                back.push((at, target));
            }
        }
        let l = self.c.want(f);
        self.a().imm(RCX, NULL);
        self.a().imm(RDX, n as u64);
        self.a().lea(R8, RBP, base);
        self.a().call(l);
        if !back.is_empty() {
            let r = self.keep();
            for (at, target) in back {
                self.load(at);
                self.op1(op::CELL_GET);
                self.store_back(&target)?;
            }
            self.load(r);
        }
        Ok(ret)
    }

    fn call_builtin(&mut self, name: &str, args: &[Expr], at: u32) -> Res<Ty> {
        let Some(id) = self.c.builtin_id(name) else {
            return self.err(at, format!("unknown function {name}"));
        };
        let (base, ts) = self.args(args, &[], 0)?;
        self.opv(op::BUILTIN, id as u64, base, args.len());
        Ok(self.builtin_ty(name, &ts))
    }

    fn builtin_ty(&self, name: &str, args: &[Ty]) -> Ty {
        let a0 = || args.first().cloned().unwrap_or(Ty::Any);
        match name {
            "println" | "print" | "eprintln" | "eprint" | "assert" | "assert_eq" | "assert_ne"
            | "drop" => return Ty::Unit,
            "format" | "__str_push" | "__str_insert" | "__str_truncate" | "str::from_code" => {
                return Ty::Str
            }
            "__json_object" | "__json_array" | "json::parse" | "json::object" | "json::array"
            | "json::null" | "json::at" | "json::from_int" | "json::from_float"
            | "json::from_bool" | "json::from_str" => return Ty::Json,
            "json::try_parse" => return Ty::res(Ty::Json, Ty::Str),
            "vec" | "dbg" | "sync::Arc::new" | "min" | "max" => return a0(),
            "Vec::new" | "Vec::with_capacity" | "VecDeque::new" | "VecDeque::with_capacity" => {
                return Ty::list(Ty::Any)
            }
            "Vec::filled" => return Ty::list(args.get(1).cloned().unwrap_or(Ty::Any)),
            "__filled" => return Ty::list(a0()),
            "HashMap::new"
            | "HashMap::with_capacity"
            | "HashMap::from"
            | "Map::new"
            | "Map::from" => return Ty::Map(Box::new(Ty::Any), Box::new(Ty::Any)),
            "HashSet::new"
            | "HashSet::with_capacity"
            | "HashSet::from"
            | "Set::new"
            | "Set::from" => return Ty::Set(Box::new(Ty::Any)),
            "String::new"
            | "String::from"
            | "String::with_capacity"
            | "String::from_utf8_lossy" => return Ty::Str,
            "String::from_utf8" => return Ty::res(Ty::Str, Ty::Str),
            "int::from_str_radix" | "i64::from_str_radix" => return Ty::res(Ty::Int, Ty::Str),
            "native_service"
            | "native_byte_get"
            | "native_math_to_bits64"
            | "native_math_to_bits32"
            | "__astra_time_nonnegative" => return Ty::Int,
            "native_math_from_bits64" | "native_math_from_bits32" => return Ty::Float,
            "native_buffer_utf8" | "__mika_buffer_decode" | "__uihost_get" | "__uihost_error" => {
                return Ty::Str
            }
            "sync::callback" | "__uihost_start" | "__uihost_next" | "__uihost_get_i32"
            | "__uihost_available" | "__uihost_call" | "__uihost_glass" => return Ty::Int,
            "__uihost_set" | "__uihost_set_i32" | "__uihost_animate" => return Ty::Unit,
            "sync::channel"
            | "sync::sync_channel"
            | "sync::mpsc::channel"
            | "sync::mpsc::sync_channel" => return Ty::Tuple(vec![Ty::Native, Ty::Native]),
            "sync::join" => return Ty::Any,
            _ if name.starts_with("sync::") && name.ends_with("_guard") => return Ty::Native,
            _ if name.starts_with("sync::") && name.ends_with("::new") => return Ty::Native,
            "sync::spawn"
            | "sync::spawn_with"
            | "sync::spawn_arc"
            | "sync::thread::spawn"
            | "sync::current"
            | "sync::thread::current" => return Ty::Native,
            _ if name.starts_with("atomic::Atomic") => return Ty::Native,
            _ => {}
        }
        let Some((lib, f)) = name.split_once("::") else {
            return Ty::Any;
        };
        let Some(sym) = mikasa_syntax::builtin_catalog::get(lib).and_then(|l| l.symbols.get(f))
        else {
            return Ty::Any;
        };
        match signature_return(&sym.signature, f) {
            Some(r) => ty::parse(self.c, self.m, &r),
            None => Ty::Any,
        }
    }

    fn call_value(&mut self, callee: &Expr, args: &[Expr]) -> Res<Ty> {
        self.expr(callee)?;
        let f = self.keep();
        let (base, _) = self.args(args, &[], 0)?;
        self.opv_slot(op::CALL, f, base, args.len());
        Ok(Ty::Any)
    }

    fn call(&mut self, callee: &Expr, args: &[Expr], turbofish: Option<&str>, at: u32) -> Res<Ty> {
        match &callee.kind {
            E::Ident(n) => {
                if self.locals.contains_key(n) {
                    return self.call_value(callee, args);
                }
                match n.as_str() {
                    "Some" | "Ok" if args.len() == 1 => {
                        let t = self.expr(&args[0])?;
                        if n == "Ok" && may_be_result(&t) {
                            self.op1(op::OK);
                        }
                        return Ok(if n == "Some" {
                            Ty::opt(t)
                        } else {
                            Ty::res(t, Ty::Any)
                        });
                    }
                    "Err" if args.len() == 1 => {
                        let t = self.expr(&args[0])?;
                        self.op1(op::ERR);
                        return Ok(Ty::res(Ty::Any, t));
                    }
                    "old" if args.len() == 1 => {
                        if let Some(&s) = self.olds.get(&format!("{:?}", args[0].kind)) {
                            self.load(s);
                            return Ok(Ty::Any);
                        }
                    }
                    _ => {}
                }
                if n == "await_task" && args.len() == 1 {
                    if let Some(s) = self.c.lookup(self.m, "__mika_await") {
                        return self.call_sym(s, "__mika_await", callee, args, at);
                    }
                }
                if let Some(s) = self.c.lookup(self.m, n) {
                    return self.call_sym(s, n, callee, args, at);
                }
                if let Some(v) = self.variant(n, &Ty::Any) {
                    return self.make_variant(v, args, at);
                }
                if let Some(k) = self.owner {
                    if let Some(&f) = self.c.classes[k].methods.get(n) {
                        if self.locals.contains_key("self") {
                            let me = Expr::new(E::Ident("self".into()), callee.span);
                            let all: Vec<Expr> =
                                std::iter::once(me).chain(args.iter().cloned()).collect();
                            return self.call_func(f, &all, at);
                        }
                    }
                    if let Some(&f) = self.c.classes[k].statics.get(n) {
                        return self.call_func(f, args, at);
                    }
                }
                self.call_builtin(n, args, at)
            }
            E::Path { segments } => {
                let full = segments.join("::");
                match full.as_str() {
                    "Option::Some" | "Result::Ok" | "Result::Err" => {
                        let short = Expr::new(E::Ident(segments[1].clone()), callee.span);
                        return self.call(&short, args, turbofish, at);
                    }
                    _ => {}
                }
                let (s, rest) = self.resolve_path(segments);
                match (s, rest) {
                    (Some(Sym::Class(k)), [f]) => {
                        let cl = &self.c.classes[k];
                        if let Some(&id) = cl.statics.get(f) {
                            return self.call_func(id, args, at);
                        }
                        if f == "new" {
                            if let Some(id) = cl.ctor {
                                return self.call_func(id, args, at);
                            }
                            if args.len() == cl.fields.len() {
                                let fields: Vec<(String, Expr)> = cl
                                    .fields
                                    .iter()
                                    .map(|x| x.0.clone())
                                    .zip(args.iter().cloned())
                                    .collect();
                                let name = cl.name.clone();
                                return self.record_of(k, &name, &fields, at);
                            }
                        }
                        if let Some(&id) = self.c.classes[k].methods.get(f) {
                            return self.call_func(id, args, at);
                        }
                        if f == "default" && args.is_empty() && self.derives_default(k) {
                            return self.default_record(k);
                        }
                        self.err(at, format!("{} has no {f}", self.c.classes[k].name))
                    }
                    (Some(Sym::Enum(e)), [v]) => {
                        let Some(&id) = self.c.enums[e].variants.get(v) else {
                            return self.err(at, format!("unknown variant {full}"));
                        };
                        self.make_variant(id, args, at)?;
                        Ok(Ty::Enum(e))
                    }
                    (Some(Sym::LibItem(b)), [f]) => {
                        let name = builtin_member(&b, f);
                        self.call_builtin(&name, args, at)
                    }
                    (Some(s), []) => self.call_sym(s, &full, callee, args, at),
                    (None, _)
                        if segments.len() == 2 && self.c.lookup(self.m, &segments[0]).is_none() =>
                    {
                        self.call_builtin(&full, args, at)
                    }
                    _ => self.err(at, format!("unknown function {full}")),
                }
            }
            E::Member {
                base,
                field,
                optional,
            } => self.method(base, field, *optional, args, turbofish, at),
            _ => self.call_value(callee, args),
        }
    }

    fn record_of(&mut self, k: usize, _name: &str, fields: &[(String, Expr)], _at: u32) -> Res<Ty> {
        let class = &self.c.classes[k];
        // A checked record is only checked once whole.
        if !class.rules.is_empty()
            && !class
                .fields
                .iter()
                .all(|(f, _)| fields.iter().any(|x| &x.0 == f))
        {
            let message = format!("{} needs every field", class.name);
            return self.err(_at, message);
        }
        self.c.reach.classes.insert(k);
        self.a().imm(RDX, k as u64);
        self.dispatch(op::RECORD);
        let r = self.keep();
        for (f, v) in fields {
            let t = self.field_ty(k, f);
            self.expr_as(v, &t)?;
            let id = self.c.name_id(f);
            self.set_field(r, id);
        }
        self.load(r);
        Ok(Ty::Class(k))
    }

    /// Whether the declaration of class `k` derives `Default`.
    fn derives_default(&self, k: usize) -> bool {
        let name = &self.c.classes[k].name;
        self.c.modules.iter().any(|m| m.defaults.contains(name))
    }

    fn default_record(&mut self, k: usize) -> Res<Ty> {
        self.c.reach.classes.insert(k);
        self.a().imm(RDX, k as u64);
        self.dispatch(op::RECORD);
        let r = self.keep();
        for (f, t) in self.c.classes[k].fields.clone() {
            self.a().imm(RDX, t.default().code());
            self.dispatch(op::DEFAULT);
            let id = self.c.name_id(&f);
            self.set_field(r, id);
        }
        self.load(r);
        Ok(Ty::Class(k))
    }

    fn make_variant(&mut self, v: u32, args: &[Expr], at: u32) -> Res<Ty> {
        let info = &self.c.meta.variants[v as usize];
        if info.arity as usize != args.len() {
            return self.err(
                at,
                format!(
                    "{}::{} expects {} values",
                    info.owner, info.name, info.arity
                ),
            );
        }
        let (base, _) = self.args(args, &[], 0)?;
        self.opv(op::VARIANT, v as u64, base, args.len());
        Ok(Ty::Any)
    }

    fn call_sym(&mut self, s: Sym, n: &str, callee: &Expr, args: &[Expr], at: u32) -> Res<Ty> {
        match s {
            Sym::Func(f) => self.call_func(f, args, at),
            Sym::LibItem(b) => self.call_builtin(&b, args, at),
            Sym::Global(_) => self.call_value(callee, args),
            Sym::Class(k) => match self.c.classes[k].ctor {
                Some(f) => self.call_func(f, args, at),
                None => self.err(at, format!("build {n} with {n}::new(...)")),
            },
            _ => self.err(at, format!("{n} is not callable")),
        }
    }

    fn method(
        &mut self,
        base: &Expr,
        name: &str,
        optional: bool,
        args: &[Expr],
        turbofish: Option<&str>,
        at: u32,
    ) -> Res<Ty> {
        // Module or class reached with a dot.
        if let E::Ident(n) = &base.kind {
            if !self.locals.contains_key(n) {
                if let Some(Sym::Module(_) | Sym::Lib(_) | Sym::Class(_) | Sym::Enum(_)) =
                    self.c.lookup(self.m, n)
                {
                    let p = Expr::new(
                        E::Path {
                            segments: vec![n.clone(), name.to_owned()],
                        },
                        base.span,
                    );
                    return self.call(&p, args, turbofish, at);
                }
            }
        }
        if name == "get" && args.is_empty() {
            if let E::Ident(n) = &base.kind {
                if self.shared.contains(n) && self.locals.contains_key(n) {
                    return self.expr(base);
                }
            }
        }
        let rt = self.expr(base)?;
        let end = self.label();
        let rt = if optional {
            self.a().cmp_imm(RAX, NULL as i32);
            self.a().jcc(JE, end);
            rt.inner()
        } else {
            rt
        };
        let recv = self.keep();

        // In-place string edits rebind the receiver.
        if rt == Ty::Str
            && matches!(
                name,
                "push" | "push_str" | "insert" | "insert_str" | "truncate" | "clear" | "pop"
            )
        {
            let b = match name {
                "push" | "push_str" => "__str_push",
                "insert" | "insert_str" => "__str_insert",
                "pop" => "__str_pop",
                _ => "__str_truncate",
            };
            let id = self.c.builtin_id(b).unwrap();
            let zero = [Expr::new(E::Literal(Literal::Int(0)), base.span)];
            let args = if name == "clear" { &zero[..] } else { args };
            let (argv, _) = self.args(args, &[], 1)?;
            self.load(recv);
            self.store(argv);
            self.opv(op::BUILTIN, id as u64, argv, args.len() + 1);
            let out = self.keep();
            if name == "pop" {
                self.opk(op::TUPLE_GET, 0);
            }
            self.store_back(base)?;
            if name == "pop" {
                self.load(out);
                self.opk(op::TUPLE_GET, 1);
                self.a().bind(end);
                return Ok(Ty::opt(Ty::Str));
            }
            self.imm(NULL);
            self.a().bind(end);
            return Ok(Ty::Unit);
        }

        let mut chosen = name.to_owned();
        let mut extra: Option<Default> = None;
        let fish = turbofish.map(|t| {
            ty::parse(
                self.c,
                self.m,
                t.trim().trim_start_matches('<').trim_end_matches('>'),
            )
        });
        match (&rt, name) {
            (Ty::Res(..), "unwrap" | "expect") => chosen = "__res_unwrap".into(),
            (Ty::Res(..), "unwrap_or") => chosen = "__res_unwrap_or".into(),
            (Ty::Res(..), "unwrap_or_else") => chosen = "__res_unwrap_or_else".into(),
            (Ty::Res(..), "map" | "and_then") => chosen = "__res_map".into(),
            (Ty::Res(..), "or") => chosen = "__res_or".into(),
            (Ty::Res(..), "or_else") => chosen = "__res_or_else".into(),
            (Ty::Opt(_), "map") => chosen = "opt_map".into(),
            (Ty::Opt(_), "filter") => chosen = "opt_filter".into(),
            (Ty::Opt(i) | Ty::Res(i, _), "unwrap_or_default") => extra = Some(i.default()),
            (Ty::Str, "parse") => match fish {
                Some(Ty::Int) => chosen = "parse_int".into(),
                Some(Ty::Float) => chosen = "parse_float".into(),
                Some(Ty::Bool) => chosen = "parse_bool".into(),
                _ => {}
            },
            _ => {}
        }
        let hint: Vec<Ty> = match (&rt, name) {
            (Ty::List(e), "fold" | "reduce") => vec![Ty::Any, (**e).clone()],
            (Ty::List(e), "sort_by" | "sort_unstable_by") => vec![(**e).clone(), (**e).clone()],
            (Ty::Res(_, x), "map_err" | "unwrap_or_else" | "or_else") => vec![(**x).clone()],
            (Ty::List(e) | Ty::Opt(e) | Ty::Res(e, _), _) => vec![(**e).clone()],
            (Ty::Map(k, v), "retain") => vec![(**k).clone(), (**v).clone()],
            _ => vec![],
        };
        let n = args.len() + 1 + extra.is_some() as usize;
        let argv = self.alloc(n);
        self.load(recv);
        self.store(argv);
        let mut ats = Vec::new();
        for (i, x) in args.iter().enumerate() {
            let t = match &x.kind {
                E::Closure { params, body } => {
                    let mark = self.slots;
                    self.closure(params, body, &hint)?;
                    self.slots = mark;
                    Ty::Closure
                }
                _ => self.expr(x)?,
            };
            ats.push(t);
            self.store(argv + 8 * (i + 1) as i32);
        }
        if let Some(d) = extra {
            self.a().imm(RDX, d.code());
            self.dispatch(op::DEFAULT);
            self.store(argv + 8 * (args.len() + 1) as i32);
        }
        let id = self.c.name_id(&chosen);
        self.opv(op::METHOD, id as u64, argv, n);
        if is_lock(base) && !matches!(name, "unwrap" | "expect") {
            let v = self.keep();
            self.load_to(RDX, recv);
            self.load_to(R8, v);
            self.dispatch(op::RELEASE);
            self.load(v);
        }
        self.a().bind(end);
        let out = match (&rt, name, &fish) {
            (Ty::Str, "parse", Some(f)) => Ty::res(f.clone(), Ty::Str),
            _ => self.method_ty(&rt, name, &ats),
        };
        Ok(if optional { Ty::opt(out) } else { out })
    }

    fn store_back(&mut self, target: &Expr) -> Res<()> {
        let v = self.keep();
        match &target.kind {
            E::Ident(n) => {
                let p = self.place(n, target.span.start)?;
                self.load(v);
                self.write_place(&p);
            }
            E::Member { base, field, .. } => {
                self.expr(base)?;
                let b = self.keep();
                self.load(v);
                let id = self.c.name_id(field);
                self.set_field(b, id);
            }
            E::Index { base, index } => {
                self.expr(base)?;
                let b = self.keep();
                self.expr(index)?;
                self.a().mov(R8, RAX);
                self.load_to(RDX, b);
                self.load_to(R9, v);
                self.dispatch(op::SET_INDEX);
            }
            _ => return self.err(target.span.start, "this string cannot be changed in place"),
        }
        Ok(())
    }

    fn method_ty(&self, rt: &Ty, name: &str, args: &[Ty]) -> Ty {
        if let Ty::Class(k) = rt {
            if let Some(&f) = self.c.classes[*k].methods.get(name) {
                return self.c.funcs[f].ret.clone();
            }
        }
        match name {
            "to_string" => return Ty::Str,
            "clone" | "to_owned" | "cloned" | "copied" | "as_ref" | "as_mut" => return rt.clone(),
            "is_some" | "is_none" | "is_ok" | "is_err" | "is_empty" | "is_null" | "is_object"
            | "is_array" | "is_str" | "is_string" | "is_int" | "is_number" | "is_bool"
            | "is_some_and" | "is_none_or" => return Ty::Bool,
            "to_json" => return Ty::Json,
            "as_str" => return Ty::opt(Ty::Str),
            "as_int" | "as_i64" => return Ty::opt(Ty::Int),
            "as_float" | "as_f64" => return Ty::opt(Ty::Float),
            "as_bool" => return Ty::opt(Ty::Bool),
            "as_array" => return Ty::opt(Ty::list(Ty::Json)),
            "as_object" => return Ty::opt(Ty::Json),
            "str_or" => return Ty::Str,
            "int_or" => return Ty::Int,
            "float_or" => return Ty::Float,
            "bool_or" => return Ty::Bool,
            _ => {}
        }
        match rt {
            Ty::Opt(i) => match name {
                "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "unwrap_or_default" => {
                    (**i).clone()
                }
                "filter" | "or" | "or_else" | "take" => rt.clone(),
                "map" => Ty::opt(Ty::Any),
                "and_then" => Ty::opt(Ty::Any),
                "ok_or" | "ok_or_else" => {
                    Ty::res((**i).clone(), args.first().cloned().unwrap_or(Ty::Any))
                }
                _ => Ty::Any,
            },
            Ty::Res(i, e) => match name {
                "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "unwrap_or_default" => {
                    (**i).clone()
                }
                "ok" => Ty::opt((**i).clone()),
                "err" => Ty::opt((**e).clone()),
                "map" => Ty::res(Ty::Any, (**e).clone()),
                "map_err" => Ty::res((**i).clone(), Ty::Any),
                "and_then" | "or" | "or_else" => Ty::res(Ty::Any, Ty::Any),
                _ => Ty::Any,
            },
            Ty::Str => match name {
                "len" | "count" | "char_count" | "byte_len" | "byte_at" | "find" | "code"
                | "len_utf8" => Ty::Int,
                "contains"
                | "starts_with"
                | "ends_with"
                | "eq_ignore_ascii_case"
                | "is_char_boundary" => Ty::Bool,
                n if n.starts_with("is_") => Ty::Bool,
                "rfind" | "to_digit" => Ty::opt(Ty::Int),
                "strip_prefix" | "strip_suffix" | "get" => Ty::opt(Ty::Str),
                "split_once" | "rsplit_once" => Ty::opt(Ty::Tuple(vec![Ty::Str, Ty::Str])),
                "split" | "splitn" | "rsplit" | "rsplitn" | "split_whitespace" | "lines"
                | "chars" | "matches" => Ty::list(Ty::Str),
                "bytes" | "as_bytes" => Ty::list(Ty::Int),
                "char_indices" | "match_indices" => Ty::list(Ty::Tuple(vec![Ty::Int, Ty::Str])),
                "parse" => Ty::res(Ty::Any, Ty::Str),
                "split_at" => Ty::Tuple(vec![Ty::Str, Ty::Str]),
                _ => Ty::Str,
            },
            Ty::Int => match name {
                "to_float" | "sqrt" | "floor" | "ceil" | "round" | "sin" | "cos" | "tan"
                | "exp" | "ln" | "log10" | "atan2" | "powf" | "powi" => Ty::Float,
                n if n.starts_with("checked_") => Ty::opt(Ty::Int),
                n if n.starts_with("is_") => Ty::Bool,
                _ => Ty::Int,
            },
            Ty::Float => {
                if name.starts_with("is_") {
                    Ty::Bool
                } else {
                    Ty::Float
                }
            }
            Ty::List(e) => match name {
                "len" | "count" => Ty::Int,
                "contains" | "any" | "all" | "starts_with" | "ends_with" => Ty::Bool,
                "pop" | "pop_back" | "pop_front" | "next" | "first" | "last" | "front" | "back"
                | "get" | "nth" | "find" | "min" | "max" | "min_by_key" | "max_by_key" => {
                    Ty::opt((**e).clone())
                }
                "index_of" | "position" | "rposition" => Ty::opt(Ty::Int),
                "remove" | "swap_remove" | "sum" | "product" => (**e).clone(),
                "join" => Ty::Str,
                "push" | "push_back" | "push_front" | "insert" | "swap" | "clear" | "truncate"
                | "resize" | "extend" | "extend_from_slice" | "append" | "reverse" | "sort"
                | "sort_unstable" | "sort_by" | "sort_by_key" | "dedup" | "retain" | "for_each"
                | "fill" | "rotate_left" => Ty::Unit,
                "map" | "filter_map" | "flat_map" => Ty::list(Ty::Any),
                "enumerate" => Ty::list(Ty::Tuple(vec![Ty::Int, (**e).clone()])),
                "zip" => Ty::list(Ty::Tuple(vec![
                    (**e).clone(),
                    args.first().map_or(Ty::Any, |a| a.inner()),
                ])),
                "windows" | "chunks" | "chunks_exact" => Ty::list(rt.clone()),
                "fold" | "reduce" => args.first().cloned().unwrap_or(Ty::Any),
                "find_map" => Ty::opt(Ty::Any),
                "partition" => Ty::Tuple(vec![rt.clone(), rt.clone()]),
                "concat" | "flatten" => Ty::Any,
                "binary_search" => Ty::res(Ty::Int, Ty::Int),
                _ => rt.clone(),
            },
            Ty::Map(k, v) => match name {
                "get" | "insert" | "remove" => Ty::opt((**v).clone()),
                "get_or" | "entry_or" => (**v).clone(),
                "contains_key" | "has" | "contains" => Ty::Bool,
                "keys" => Ty::list((**k).clone()),
                "values" => Ty::list((**v).clone()),
                "entries" | "iter" | "into_iter" => {
                    Ty::list(Ty::Tuple(vec![(**k).clone(), (**v).clone()]))
                }
                "len" => Ty::Int,
                _ => Ty::Unit,
            },
            Ty::Set(e) => match name {
                "insert" | "contains" | "remove" => Ty::Bool,
                "len" => Ty::Int,
                "to_vec" | "iter" | "into_iter" => Ty::list((**e).clone()),
                _ => Ty::Unit,
            },
            Ty::Json => match name {
                "get" => Ty::opt(Ty::Json),
                "has" | "contains_key" | "contains" => Ty::Bool,
                "len" => Ty::Int,
                "keys" => Ty::list(Ty::Str),
                "values" => Ty::list(Ty::Json),
                "entries" => Ty::list(Ty::Tuple(vec![Ty::Str, Ty::Json])),
                _ => Ty::Any,
            },
            Ty::Native => match name {
                "lock" | "read" | "write" | "try_lock" | "try_read" | "try_write" => {
                    Ty::res(Ty::Native, Ty::Str)
                }
                "join" | "recv" | "try_recv" | "recv_timeout" | "send" | "try_send" | "set"
                | "compare_exchange" => Ty::res(Ty::Any, Ty::Any),
                "get" => Ty::opt(Ty::Any),
                _ => Ty::Any,
            },
            _ => Ty::Any,
        }
    }
}

enum Place {
    Local(String),
    Global(usize),
    SelfField(usize, String),
}

/// Whether a parameter is a `&mut` loan of a value that is written back.
fn lent(c: &Compiler, m: usize, p: &Param) -> bool {
    let src = &c.modules[m].source;
    let Some(text) = src.get(p.span.start as usize..p.span.end as usize) else {
        return false;
    };
    let Some((_, ty)) = text.split_once(':') else {
        return false;
    };
    let ty = ty.trim_start();
    let Some(rest) = ty.strip_prefix('&') else {
        return false;
    };
    let rest = rest.trim_start();
    let rest = if rest.starts_with('\'') {
        rest.split_once(char::is_whitespace)
            .map_or("", |x| x.1.trim_start())
    } else {
        rest
    };
    let Some(inner) = rest.strip_prefix("mut ") else {
        return false;
    };
    // The type behind a named lifetime is only known by how it is written.
    matches!(inner.trim(), "int" | "float" | "bool" | "string")
        || matches!(
            c.ty(m, p.ty.as_ref().unwrap_or(&Type::Unknown)),
            Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Opt(_) | Ty::Enum(_)
        )
}

fn pattern_names(p: &Pattern, out: &mut Vec<String>) {
    match p {
        Pattern::Ident(n) => out.push(n.clone()),
        Pattern::Bind(n, q) => {
            out.push(n.clone());
            pattern_names(q, out);
        }
        Pattern::Tuple(ps) | Pattern::TupleStruct { elems: ps, .. } => {
            ps.iter().for_each(|q| pattern_names(q, out))
        }
        Pattern::Or(ps) => {
            if let Some(q) = ps.first() {
                pattern_names(q, out);
            }
        }
        Pattern::Fields { fields, .. } => fields.iter().for_each(|(_, q)| pattern_names(q, out)),
        _ => {}
    }
}

/// Whether a trailing statement gives its block a value.
fn yields(s: &Stmt) -> bool {
    match s {
        Stmt::If { els: Some(e), .. } => yields(e),
        Stmt::BlockStmt(b) | Stmt::Unsafe { body: b, .. } => {
            b.tail.is_some() || b.stmts.last().is_some_and(yields)
        }
        Stmt::Expr(e) => matches!(
            e.kind,
            E::Match { .. } | E::If { els: Some(_), .. } | E::Block(_)
        ),
        _ => false,
    }
}

fn join(a: Ty, b: Ty) -> Ty {
    if a == b {
        return a;
    }
    match (a, b) {
        (Ty::Opt(x), Ty::Opt(y)) => Ty::Opt(if *x == Ty::Any { y } else { x }),
        (Ty::Res(x, e), Ty::Res(y, f)) => Ty::Res(
            if *x == Ty::Any { y } else { x },
            if *e == Ty::Any { f } else { e },
        ),
        (Ty::List(x), Ty::List(y)) => Ty::List(if *x == Ty::Any { y } else { x }),
        (Ty::Unit, t) | (t, Ty::Unit) => t,
        _ => Ty::Any,
    }
}

impl G<'_> {
    /// Whether the value is an `Arc`: a new one, or a clone of a local that holds one.
    fn makes_shared(&self, e: &Expr) -> bool {
        let E::Call { callee, .. } = &e.kind else {
            return false;
        };
        match &callee.kind {
            E::Path { segments } => segments.ends_with(&["Arc".into(), "new".into()]),
            E::Member { base, field, .. } => {
                field == "clone" && matches!(&base.kind, E::Ident(n) if self.shared.contains(n))
            }
            _ => false,
        }
    }
}

fn is_arc(t: &Type) -> bool {
    matches!(t, Type::Named(n, _) if n == "Arc" || n.starts_with("Arc<"))
}

fn is_lock(e: &Expr) -> bool {
    match &e.kind {
        E::Call { callee, .. } => match &callee.kind {
            E::Member { base, field, .. } => match field.as_str() {
                "lock" | "read" | "write" | "try_lock" | "try_read" | "try_write" => true,
                "unwrap" | "expect" => is_lock(base),
                _ => false,
            },
            _ => false,
        },
        E::Try { expr } => is_lock(expr),
        _ => false,
    }
}

fn builtin_member(b: &str, f: &str) -> String {
    format!("{b}::{f}")
}

fn signature_return(sig: &str, name: &str) -> Option<String> {
    let sig = sig.trim();
    if let Some(rest) = sig
        .strip_prefix("func ")
        .or_else(|| sig.strip_prefix("pub func "))
    {
        let i = rest
            .find(&format!("{name}("))
            .or_else(|| rest.find(&format!("{name}<")))?;
        let r = rest[..i].trim();
        return Some(if r.is_empty() {
            "void".into()
        } else {
            r.to_owned()
        });
    }
    let close = sig.rfind(')')?;
    let after = sig[close + 1..].trim();
    let r = after
        .strip_prefix("->")?
        .trim()
        .trim_end_matches('{')
        .trim();
    Some(r.split(" where ").next().unwrap_or(r).to_owned())
}

pub(super) fn numeric_const(t: &str, n: &str) -> Option<Literal> {
    use Literal::*;
    Some(match (t, n) {
        ("int" | "i64" | "isize", "MAX") => Int(i64::MAX),
        ("int" | "i64" | "isize", "MIN") => Int(i64::MIN),
        ("i32", "MAX") => Int(i32::MAX as i64),
        ("i32", "MIN") => Int(i32::MIN as i64),
        ("i16", "MAX") => Int(i16::MAX as i64),
        ("i8", "MAX") => Int(i8::MAX as i64),
        ("u8", "MAX") => Int(u8::MAX as i64),
        ("u16", "MAX") => Int(u16::MAX as i64),
        ("u32", "MAX") => Int(u32::MAX as i64),
        ("u64" | "usize", "MAX") => Int(i64::MAX),
        ("float" | "f64", "MAX") => Float(f64::MAX),
        ("float" | "f64", "MIN") => Float(f64::MIN),
        ("float" | "f64", "INFINITY") => Float(f64::INFINITY),
        ("float" | "f64", "NEG_INFINITY") => Float(f64::NEG_INFINITY),
        ("float" | "f64", "NAN") => Float(f64::NAN),
        ("float" | "f64", "EPSILON") => Float(f64::EPSILON),
        _ => return None,
    })
}

fn binop(b: BinOp) -> u64 {
    use BinOp::*;
    match b {
        Add => op::ADD,
        Sub => op::SUB,
        Mul => op::MUL,
        Div => op::DIV,
        Rem => op::REM,
        Eq => op::EQ,
        Ne => op::NE,
        Lt => op::LT,
        Le => op::LE,
        Gt => op::GT,
        Ge => op::GE,
        BitAnd => op::BAND,
        BitOr => op::BOR,
        BitXor => op::BXOR,
        Shl => op::SHL,
        Shr => op::SHR,
        And | Or => unreachable!(),
    }
}

fn assign_op(o: AssignOp) -> Option<u64> {
    Some(match o {
        AssignOp::Plain => return None,
        AssignOp::Add => op::ADD,
        AssignOp::Sub => op::SUB,
        AssignOp::Mul => op::MUL,
        AssignOp::Div => op::DIV,
        AssignOp::Rem => op::REM,
        AssignOp::BitAnd => op::BAND,
        AssignOp::BitOr => op::BOR,
        AssignOp::BitXor => op::BXOR,
        AssignOp::Shl => op::SHL,
        AssignOp::Shr => op::SHR,
    })
}

/// Whether a value of this type could itself be an `Ok` or an `Err`.
fn may_be_result(t: &Ty) -> bool {
    matches!(t, Ty::Any | Ty::Res(..))
}
