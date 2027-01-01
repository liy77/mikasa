//! Native `i64` twins of free functions that only compute with integers.
//!
//! A twin has no side effects. Whenever it meets something the managed code
//! treats differently (overflow, division by zero, deep recursion, falling off
//! the end) it gives up, and the managed function runs instead, so the twin
//! never changes what a program does.
use super::llvm::Twins;
use super::Func;
use mikasa_syntax::expr::{AssignOp, BinOp, Expr, ExprKind as E, Literal, Stmt, Type, UnOp};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

/// Recursion past this leaves the twin.
const DEPTH: u32 = 4000;

struct Emit<'a> {
    /// Functions of the same module that may be called: name to label and arity.
    callees: &'a HashMap<&'a str, (usize, usize)>,
    vars: HashMap<String, usize>,
    scopes: Vec<HashMap<String, usize>>,
    slots: usize,
    next: usize,
    out: String,
    open: bool,
    loops: Vec<(usize, usize)>,
}

impl Emit<'_> {
    fn id(&mut self) -> usize {
        self.next += 1;
        self.next
    }
    fn line(&mut self, s: impl AsRef<str>) {
        if !self.open {
            let dead = self.id();
            let _ = writeln!(self.out, "b{dead}:");
            self.open = true;
        }
        let _ = writeln!(self.out, "  {}", s.as_ref());
    }
    fn def(&mut self, s: impl AsRef<str>) -> String {
        let t = format!("%v{}", self.id());
        self.line(format!("{t} = {}", s.as_ref()));
        t
    }
    fn jump(&mut self, label: usize) {
        self.line(format!("br label %b{label}"));
        self.open = false;
    }
    fn branch(&mut self, on: &str, yes: usize, no: usize) {
        self.line(format!("br i1 {on}, label %b{yes}, label %b{no}"));
        self.open = false;
    }
    fn place(&mut self, label: usize) {
        if self.open {
            self.jump(label);
        }
        let _ = writeln!(self.out, "b{label}:");
        self.open = true;
    }
    /// Gives up when `bad` holds.
    fn guard(&mut self, bad: &str) {
        let on = self.id();
        self.line(format!("br i1 {bad}, label %fail, label %b{on}"));
        self.open = false;
        self.place(on);
    }
    fn slot(&mut self) -> usize {
        self.slots += 1;
        self.slots - 1
    }
    fn push_scope(&mut self) {
        self.scopes.push(self.vars.clone());
    }
    fn pop_scope(&mut self) {
        if let Some(saved) = self.scopes.pop() {
            self.vars = saved;
        }
    }
    fn store(&mut self, slot: usize, value: &str) {
        self.line(format!("store i64 {value}, ptr %s{slot}"));
    }
    fn load(&mut self, slot: usize) -> String {
        self.def(format!("load i64, ptr %s{slot}"))
    }
    fn arith(&mut self, op: BinOp, x: &str, y: &str) -> Option<String> {
        let checked = |e: &mut Self, what: &str| {
            let pair = e.def(format!(
                "call {{i64, i1}} @llvm.{what}.with.overflow.i64(i64 {x}, i64 {y})"
            ));
            let bad = e.def(format!("extractvalue {{i64, i1}} {pair}, 1"));
            e.guard(&bad);
            e.def(format!("extractvalue {{i64, i1}} {pair}, 0"))
        };
        Some(match op {
            BinOp::Add => checked(self, "sadd"),
            BinOp::Sub => checked(self, "ssub"),
            BinOp::Mul => checked(self, "smul"),
            BinOp::Div | BinOp::Rem => {
                let zero = self.def(format!("icmp eq i64 {y}, 0"));
                self.guard(&zero);
                let least = self.def(format!("icmp eq i64 {x}, {}", i64::MIN));
                let minus = self.def(format!("icmp eq i64 {y}, -1"));
                let both = self.def(format!("and i1 {least}, {minus}"));
                self.guard(&both);
                let what = if op == BinOp::Div { "sdiv" } else { "srem" };
                self.def(format!("{what} i64 {x}, {y}"))
            }
            BinOp::BitAnd => self.def(format!("and i64 {x}, {y}")),
            BinOp::BitOr => self.def(format!("or i64 {x}, {y}")),
            BinOp::BitXor => self.def(format!("xor i64 {x}, {y}")),
            _ => return None,
        })
    }
    fn int(&mut self, e: &Expr) -> Option<String> {
        match &e.kind {
            E::Literal(Literal::Int(n)) => Some(n.to_string()),
            E::Ident(name) => {
                let slot = *self.vars.get(name)?;
                Some(self.load(slot))
            }
            E::Unary {
                op: UnOp::Neg,
                expr,
            } => {
                let y = self.int(expr)?;
                self.arith(BinOp::Sub, "0", &y)
            }
            E::Binary { op, lhs, rhs } => {
                let x = self.int(lhs)?;
                let y = self.int(rhs)?;
                self.arith(*op, &x, &y)
            }
            E::Ternary { cond, then, els } => {
                let (yes, no, end) = (self.id(), self.id(), self.id());
                let slot = self.slot();
                let c = self.bool(cond)?;
                self.branch(&c, yes, no);
                for (label, side) in [(yes, then), (no, els)] {
                    self.place(label);
                    let v = self.int(side)?;
                    self.store(slot, &v);
                    self.jump(end);
                }
                self.place(end);
                Some(self.load(slot))
            }
            E::Call {
                callee,
                args,
                turbofish: None,
            } => {
                let E::Ident(name) = &callee.kind else {
                    return None;
                };
                let &(label, arity) = self.callees.get(name.as_str())?;
                if self.vars.contains_key(name) || args.len() != arity {
                    return None;
                }
                let mut list = String::new();
                for a in args {
                    let v = self.int(a)?;
                    let _ = write!(list, "i64 {v}, ");
                }
                let pair = self.def(format!("call {{i64, i1}} @i{label}({list}i32 %deeper)"));
                let ok = self.def(format!("extractvalue {{i64, i1}} {pair}, 1"));
                let bad = self.def(format!("xor i1 {ok}, true"));
                self.guard(&bad);
                Some(self.def(format!("extractvalue {{i64, i1}} {pair}, 0")))
            }
            _ => None,
        }
    }
    fn bool(&mut self, e: &Expr) -> Option<String> {
        match &e.kind {
            E::Literal(Literal::Bool(b)) => Some(b.to_string()),
            E::Unary {
                op: UnOp::Not,
                expr,
            } => {
                let v = self.bool(expr)?;
                Some(self.def(format!("xor i1 {v}, true")))
            }
            E::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => {
                let (more, end) = (self.id(), self.id());
                let slot = self.slot();
                let x = self.bool(lhs)?;
                let wide = self.def(format!("zext i1 {x} to i64"));
                self.store(slot, &wide);
                if *op == BinOp::And {
                    self.branch(&x, more, end);
                } else {
                    self.branch(&x, end, more);
                }
                self.place(more);
                let y = self.bool(rhs)?;
                let wide = self.def(format!("zext i1 {y} to i64"));
                self.store(slot, &wide);
                self.place(end);
                let v = self.load(slot);
                Some(self.def(format!("icmp ne i64 {v}, 0")))
            }
            E::Binary { op, lhs, rhs } => {
                let cc = match op {
                    BinOp::Eq => "eq",
                    BinOp::Ne => "ne",
                    BinOp::Lt => "slt",
                    BinOp::Le => "sle",
                    BinOp::Gt => "sgt",
                    BinOp::Ge => "sge",
                    _ => return None,
                };
                let x = self.int(lhs)?;
                let y = self.int(rhs)?;
                Some(self.def(format!("icmp {cc} i64 {x}, {y}")))
            }
            _ => None,
        }
    }
    fn give(&mut self, value: &str) {
        let a = self.def(format!(
            "insertvalue {{i64, i1}} {{i64 0, i1 true}}, i64 {value}, 0"
        ));
        self.line(format!("ret {{i64, i1}} {a}"));
        self.open = false;
    }
    fn stmt(&mut self, s: &Stmt) -> Option<()> {
        match s {
            Stmt::Let {
                name,
                mutable,
                ty,
                value: Some(value),
                ..
            } => {
                if *mutable && self.vars.contains_key(name) {
                    return None;
                }
                let v = self.int(value)?;
                let slot = if !*mutable && ty.is_none() {
                    match self.vars.get(name) {
                        Some(&slot) => slot,
                        None => {
                            let slot = self.slot();
                            self.vars.insert(name.clone(), slot);
                            slot
                        }
                    }
                } else {
                    let slot = self.slot();
                    self.vars.insert(name.clone(), slot);
                    slot
                };
                self.store(slot, &v);
            }
            Stmt::Return {
                value: Some(value), ..
            } => {
                let v = self.int(value)?;
                self.give(&v);
            }
            Stmt::Break { .. } => {
                let (_, end) = *self.loops.last()?;
                self.jump(end);
            }
            Stmt::Continue { .. } => {
                let (top, _) = *self.loops.last()?;
                self.jump(top);
            }
            Stmt::Expr(Expr {
                kind: E::Assign { target, op, value },
                ..
            }) => {
                let E::Ident(name) = &target.kind else {
                    return None;
                };
                let slot = *self.vars.get(name)?;
                let mut v = self.int(value)?;
                let op = match op {
                    AssignOp::Plain => None,
                    AssignOp::Add => Some(BinOp::Add),
                    AssignOp::Sub => Some(BinOp::Sub),
                    AssignOp::Mul => Some(BinOp::Mul),
                    AssignOp::Div => Some(BinOp::Div),
                    AssignOp::Rem => Some(BinOp::Rem),
                    _ => return None,
                };
                if let Some(op) = op {
                    let old = self.load(slot);
                    v = self.arith(op, &old, &v)?;
                }
                self.store(slot, &v);
            }
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                let (yes, no, end) = (self.id(), self.id(), self.id());
                let c = self.bool(cond)?;
                self.branch(&c, yes, no);
                self.place(yes);
                self.block(then)?;
                if self.open {
                    self.jump(end);
                }
                self.place(no);
                if let Some(els) = els {
                    self.stmt(els)?;
                }
                self.place(end);
            }
            Stmt::While {
                cond,
                let_pattern: None,
                body,
                ..
            } => {
                let (top, inside, end) = (self.id(), self.id(), self.id());
                self.place(top);
                let c = self.bool(cond)?;
                self.branch(&c, inside, end);
                self.place(inside);
                self.loops.push((top, end));
                self.block(body)?;
                self.loops.pop();
                if self.open {
                    self.jump(top);
                }
                self.place(end);
            }
            Stmt::BlockStmt(block) => self.block(block)?,
            _ => return None,
        }
        Some(())
    }
    /// A block in statement position: a trailing value would be dropped silently.
    fn block(&mut self, b: &mikasa_syntax::expr::Block) -> Option<()> {
        self.push_scope();
        let ok = (|| {
            for s in &b.stmts {
                self.stmt(s)?;
            }
            match &b.tail {
                None => Some(()),
                Some(_) => None,
            }
        })();
        self.pop_scope();
        ok
    }
}

fn integer(ty: &Type) -> bool {
    match ty {
        Type::Int => true,
        Type::Named(name, args) => name == "i64" && args.is_empty(),
        _ => false,
    }
}

fn one(f: &Func, callees: &HashMap<&str, (usize, usize)>) -> Option<String> {
    let mut e = Emit {
        callees,
        vars: HashMap::new(),
        scopes: Vec::new(),
        slots: 0,
        next: 0,
        out: String::new(),
        open: true,
        loops: Vec::new(),
    };
    let mut params = String::new();
    for (i, p) in f.params.iter().enumerate() {
        let slot = e.slot();
        e.vars.insert(p.name.clone(), slot);
        let _ = write!(params, "i64 %p{i}, ");
        e.store(slot, &format!("%p{i}"));
    }
    for s in &f.body.stmts {
        e.stmt(s)?;
    }
    match &f.body.tail {
        Some(tail) => {
            let v = e.int(tail)?;
            e.give(&v);
        }
        None if e.open => {
            e.line("br label %fail");
            e.open = false;
        }
        None => {}
    }
    let mut ir = format!(
        "define internal {{i64, i1}} @i{}({params}i32 %depth) {{\nentry:\n",
        f.label.index()
    );
    for slot in 0..e.slots {
        let _ = writeln!(ir, "  %s{slot} = alloca i64");
    }
    let _ = write!(
        ir,
        "  %deeper = add i32 %depth, 1\n  %deep = icmp ugt i32 %depth, {DEPTH}\n  \
         br i1 %deep, label %fail, label %start\nstart:\n{}fail:\n  \
         ret {{i64, i1}} zeroinitializer\n}}\n",
        e.out
    );
    Some(ir)
}

/// The twins of `funcs`; `typed` tells which ones declare integers throughout.
pub fn twins(funcs: &[Func], returns_int: impl Fn(&Func) -> bool) -> Twins {
    let mut chosen: HashSet<usize> = (0..funcs.len())
        .filter(|&i| {
            let f = &funcs[i];
            f.owner.is_none()
                && !f.method
                && !f.ctor
                && returns_int(f)
                && f.params.iter().all(|p| p.ty.as_ref().is_some_and(integer))
        })
        .collect();
    loop {
        let mut by_module: HashMap<usize, HashMap<&str, (usize, usize)>> = HashMap::new();
        for &i in &chosen {
            let f = &funcs[i];
            by_module
                .entry(f.module)
                .or_default()
                .insert(&f.name, (f.label.index(), f.params.len()));
        }
        let mut out = Twins {
            entries: HashMap::new(),
            ir: String::new(),
        };
        let mut failed = Vec::new();
        for &i in &chosen {
            let f = &funcs[i];
            match one(f, &by_module[&f.module]) {
                Some(ir) => {
                    out.entries.insert(f.label.index(), f.params.len());
                    out.ir.push_str(&ir);
                }
                None => failed.push(i),
            }
        }
        if failed.is_empty() {
            return out;
        }
        for i in failed {
            chosen.remove(&i);
        }
    }
}
