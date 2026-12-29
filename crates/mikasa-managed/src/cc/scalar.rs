//! Direct code generation for scalar free functions and their contracts.
use super::*;
use mikasa_syntax::contracts::{Clause, ClauseKind};
use mikasa_syntax::expr::{BinOp, ExprKind as E, Literal, Stmt, UnOp};

struct Frame<'a> {
    c: &'a mut Compiler,
    module: usize,
    locals: HashMap<String, i32>,
    slots: i32,
    peak: i32,
    exit: L,
}

pub(super) fn function(c: &mut Compiler, i: usize) -> Res<()> {
    let f = &c.funcs[i];
    if f.owner.is_some() {
        return Err("expected a free function".into());
    }
    let body = f.body.clone();
    let params = f.params.clone();
    let module = f.module;
    let label = f.label;
    let exit = c.asm.label();
    c.asm.align();
    c.asm.bind(label);
    c.asm.push(RBP);
    c.asm.mov(RBP, RSP);
    let reserve = c.asm.reserve();
    let mut g = Frame {
        c,
        module,
        locals: HashMap::new(),
        slots: 0,
        peak: 0,
        exit,
    };
    for (index, p) in params.iter().enumerate() {
        g.c.asm.load(RAX, R8, index as i32 * 8);
        g.bind(&p.name);
    }
    let mut checks = Vec::new();
    for stmt in &body.stmts {
        if let Stmt::Contracts { clauses, .. } = stmt {
            for clause in clauses {
                match &clause.kind {
                    ClauseKind::Ensures => checks.push(clause),
                    ClauseKind::Ghost(name) => {
                        g.expr(&clause.expr)?;
                        g.bind(name);
                    }
                    ClauseKind::Requires => g.check(clause)?,
                }
            }
        } else {
            g.stmt(stmt)?;
        }
    }
    g.value(body.tail.as_deref())?;
    g.c.asm.bind(exit);
    if !checks.is_empty() {
        let result = g.bind("result");
        for check in checks {
            g.check(check)?;
        }
        g.c.asm.load(RAX, RBP, result);
    }
    let bytes = 32 + (g.peak * 8 + 15) / 16 * 16;
    if bytes >= 4096 {
        return Err("scalar frame needs stack probing".into());
    }
    g.c.asm.patch(reserve, bytes);
    g.c.asm.mov(RSP, RBP);
    g.c.asm.pop(RBP);
    g.c.asm.ret();
    Ok(())
}

impl Frame<'_> {
    fn slots(&mut self, n: i32) -> i32 {
        self.slots += n;
        self.peak = self.peak.max(self.slots);
        -8 * self.slots
    }
    fn bind(&mut self, name: &str) -> i32 {
        let pos = self.slots(1);
        self.locals.insert(name.into(), pos);
        self.c.asm.store(RBP, pos, RAX);
        pos
    }
    fn dispatch(&mut self, code: u64) {
        self.c.asm.imm(RCX, code);
        self.c.asm.call_mem(R(15), 0);
    }
    fn unary(&mut self, code: u64) {
        self.c.asm.mov(RDX, RAX);
        self.dispatch(code);
    }
    fn check(&mut self, clause: &Clause) -> Res<()> {
        let pass = self.c.asm.label();
        self.branch(&clause.expr, pass, true)?;
        let id = self.c.const_id(Const::Str(format!(
            "{:?} at byte {}",
            clause.kind, clause.span.start
        )));
        self.c.asm.load(RDX, R(15), 16);
        self.c.asm.load(RDX, RDX, id as i32 * 8);
        self.dispatch(op::CONTRACT);
        self.c.asm.bind(pass);
        Ok(())
    }
    fn value(&mut self, e: Option<&Expr>) -> Res<()> {
        if let Some(e) = e {
            self.expr(e)?;
        } else {
            self.c.asm.imm(RAX, NULL);
        }
        Ok(())
    }
    fn branch(&mut self, e: &Expr, target: L, yes: bool) -> Res<()> {
        self.expr(e)?;
        self.unary(op::TRUTH);
        self.c.asm.cmp_imm(RAX, 0);
        self.c.asm.jcc(if yes { JNE } else { JE }, target);
        Ok(())
    }
    fn block(&mut self, b: &Block) -> Res<()> {
        let saved = self.locals.clone();
        let n = self.slots;
        for st in &b.stmts {
            self.stmt(st)?;
        }
        if let Some(e) = &b.tail {
            self.expr(e)?;
        }
        self.slots = n;
        self.locals = saved;
        Ok(())
    }
    fn stmt(&mut self, s: &Stmt) -> Res<()> {
        match s {
            Stmt::Return { value, .. } => {
                self.value(value.as_ref())?;
                self.c.asm.jmp(self.exit);
            }
            Stmt::Let {
                name,
                value: Some(v),
                ..
            } => {
                self.expr(v)?;
                self.bind(name);
            }
            Stmt::Expr(e) => self.expr(e)?,
            Stmt::BlockStmt(b) => self.block(b)?,
            Stmt::While {
                cond,
                let_pattern: None,
                body,
                ..
            } => {
                let top = self.c.asm.label();
                let end = self.c.asm.label();
                self.c.asm.bind(top);
                self.branch(cond, end, false)?;
                self.block(body)?;
                self.dispatch(op::SAFEPOINT);
                self.c.asm.jmp(top);
                self.c.asm.bind(end);
            }
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                let no = self.c.asm.label();
                let end = self.c.asm.label();
                self.branch(cond, no, false)?;
                self.block(then)?;
                self.c.asm.jmp(end);
                self.c.asm.bind(no);
                if let Some(st) = els {
                    self.stmt(st)?;
                }
                self.c.asm.bind(end);
            }
            _ => return Err(format!("unsupported scalar statement: {s:?}")),
        }
        Ok(())
    }
    fn expr(&mut self, e: &Expr) -> Res<()> {
        let saved = self.slots;
        match &e.kind {
            E::Literal(Literal::Int(v)) => {
                if let Some(n) = small(*v) {
                    self.c.asm.imm(RAX, n);
                } else {
                    let k = self.c.const_id(Const::Int(*v));
                    self.c.asm.load(RAX, R(15), 16);
                    self.c.asm.load(RAX, RAX, k as i32 * 8);
                }
            }
            E::Literal(Literal::Str(template)) => {
                use mikasa_syntax::expr::StrPart;
                let n = template.parts.len();
                let pos = self.slots(n.max(1) as i32);
                for (i, part) in template.parts.iter().enumerate() {
                    match part {
                        StrPart::Lit(s) => {
                            let k = self.c.const_id(Const::Str(s.clone()));
                            self.c.asm.load(RAX, R(15), 16);
                            self.c.asm.load(RAX, RAX, k as i32 * 8);
                        }
                        StrPart::Expr(e) => self.expr(e)?,
                    }
                    self.c.asm.store(RBP, pos + 8 * i as i32, RAX);
                }
                if n != 1 || !matches!(template.parts.first(), Some(StrPart::Lit(_))) {
                    self.c.asm.lea(RDX, RBP, pos);
                    self.c.asm.imm(R8, n as u64);
                    self.dispatch(op::CONCAT);
                }
            }
            E::Literal(Literal::Bool(v)) => self.c.asm.imm(RAX, boolean(*v)),
            E::Ident(n) if n == "None" => self.c.asm.imm(RAX, NULL),
            E::Path { segments } if segments.len() == 2 => {
                let Some(Sym::Enum(i)) = self.c.modules[self.module].scope.get(&segments[0]) else {
                    return Err("unknown enum".into());
                };
                let v = *self.c.enums[*i]
                    .variants
                    .get(&segments[1])
                    .ok_or("missing variant")?;
                if self.c.meta.variants[v as usize].arity != 0 {
                    return Err("variant needs data".into());
                }
                let id = self.c.const_id(Const::Variant(v));
                self.c.asm.load(RAX, R(15), 16);
                self.c.asm.load(RAX, RAX, id as i32 * 8);
            }
            E::Assign {
                target,
                op: kind,
                value,
            } => {
                use mikasa_syntax::expr::AssignOp;
                let E::Ident(name) = &target.kind else {
                    return Err("expected local".into());
                };
                let pos = *self.locals.get(name).ok_or("unknown local")?;
                self.expr(value)?;
                if *kind != AssignOp::Plain {
                    self.c.asm.mov(R8, RAX);
                    self.c.asm.load(RDX, RBP, pos);
                    self.dispatch(match kind {
                        AssignOp::Add => op::ADD,
                        AssignOp::Mul => op::MUL,
                        AssignOp::Sub => op::SUB,
                        _ => return Err("compound assignment".into()),
                    });
                }
                self.c.asm.store(RBP, pos, RAX);
            }
            E::Match { scrutinee, arms } => {
                use mikasa_syntax::expr::Pattern;
                let end = self.c.asm.label();
                self.expr(scrutinee)?;
                let pos = self.slots(1);
                self.c.asm.store(RBP, pos, RAX);
                for arm in arms {
                    let next = self.c.asm.label();
                    match &arm.pattern {
                        Pattern::Wildcard => {}
                        Pattern::Literal(lit) => {
                            self.expr(&Expr::new(E::Literal(lit.clone()), arm.span))?;
                            self.c.asm.mov(R8, RAX);
                            self.c.asm.load(RDX, RBP, pos);
                            self.dispatch(op::EQ);
                            self.c.asm.cmp_imm(RAX, TRUE as i32);
                            self.c.asm.jcc(JNE, next);
                        }
                        _ => return Err("unsupported pattern".into()),
                    }
                    if let Some(guard) = &arm.guard {
                        self.branch(guard, next, false)?;
                    }
                    self.expr(&arm.body)?;
                    self.c.asm.jmp(end);
                    self.c.asm.bind(next);
                }
                self.c.asm.load(RDX, RBP, pos);
                self.dispatch(op::NO_MATCH);
                self.c.asm.bind(end);
            }
            E::Ident(name) => {
                let pos = *self
                    .locals
                    .get(name)
                    .ok_or_else(|| format!("unknown local {name}"))?;
                self.c.asm.load(RAX, RBP, pos);
            }
            E::Unary { op, expr } => {
                self.expr(expr)?;
                self.unary(match op {
                    UnOp::Neg => op::NEG,
                    UnOp::Not => op::NOT,
                    _ => return Err("reference in scalar function".into()),
                });
            }
            E::Binary {
                op: kind @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => {
                let done = self.c.asm.label();
                let skip = self.c.asm.label();
                let yes = *kind == BinOp::Or;
                self.branch(lhs, skip, yes)?;
                self.branch(rhs, skip, yes)?;
                self.c.asm.imm(RAX, boolean(!yes));
                self.c.asm.jmp(done);
                self.c.asm.bind(skip);
                self.c.asm.imm(RAX, boolean(yes));
                self.c.asm.bind(done);
            }
            E::Binary { op, lhs, rhs } => {
                self.expr(lhs)?;
                let slot = self.slots(1);
                self.c.asm.store(RBP, slot, RAX);
                self.expr(rhs)?;
                self.c.asm.mov(R8, RAX);
                self.c.asm.load(RDX, RBP, slot);
                use BinOp::*;
                self.dispatch(match op {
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
                });
            }
            E::Ternary { cond, then, els } => {
                let no = self.c.asm.label();
                let end = self.c.asm.label();
                self.branch(cond, no, false)?;
                self.expr(then)?;
                self.c.asm.jmp(end);
                self.c.asm.bind(no);
                self.expr(els)?;
                self.c.asm.bind(end);
            }
            E::Call { callee, args, .. }
                if matches!(&callee.kind,E::Ident(n) if n=="Some") && args.len() == 1 =>
            {
                self.expr(&args[0])?
            }
            E::Call { callee, args, .. }
                if matches!(
                    &callee.kind,
                    E::Member {
                        optional: false,
                        ..
                    }
                ) =>
            {
                let E::Member { base, field, .. } = &callee.kind else {
                    unreachable!()
                };
                let n = args.len() + 1;
                let pos = self.slots(n as i32);
                for (i, arg) in std::iter::once(base.as_ref()).chain(args).enumerate() {
                    self.expr(arg)?;
                    self.c.asm.store(RBP, pos + 8 * i as i32, RAX);
                }
                let id = self.c.name_id(field);
                self.c.asm.imm(RDX, id as u64);
                self.c.asm.lea(R8, RBP, pos);
                self.c.asm.imm(R9, n as u64);
                self.dispatch(op::METHOD);
            }
            E::Call { callee, args, .. } => {
                let (name, symbol) = match &callee.kind {
                    E::Ident(n) => (n.clone(), self.c.modules[self.module].scope.get(n).cloned()),
                    E::Path { segments } if segments.len() == 2 => {
                        let name = &segments[1];
                        match self.c.modules[self.module].scope.get(&segments[0]) {
                            Some(Sym::Lib(lib)) => (format!("{lib}::{name}"), None),
                            Some(Sym::Module(m)) => (
                                name.clone(),
                                Some(
                                    self.c.modules[*m]
                                        .scope
                                        .get(name)
                                        .cloned()
                                        .ok_or("missing module function")?,
                                ),
                            ),
                            _ => return Err("unknown call path".into()),
                        }
                    }
                    _ => return Err("expected named call".into()),
                };
                let n = args.len();
                let base = self.slots(n.max(1) as i32);
                for (i, arg) in args.iter().enumerate() {
                    self.expr(arg)?;
                    self.c.asm.store(RBP, base + 8 * i as i32, RAX);
                }
                self.c.asm.lea(R8, RBP, base);
                if let Some(Sym::Func(i)) = &symbol {
                    let f = &self.c.funcs[*i];
                    if f.params.len() != n {
                        return Err(format!("wrong arity for {name}"));
                    }
                    self.c.asm.imm(RCX, NULL);
                    self.c.asm.imm(RDX, n as u64);
                    self.c.asm.call(f.label);
                } else {
                    let name = match symbol {
                        None => name,
                        Some(Sym::LibItem(n)) => n,
                        _ => return Err(format!("{name} is not callable")),
                    };
                    let id = self
                        .c
                        .builtin_id(&name)
                        .ok_or_else(|| format!("unknown builtin {name}"))?;
                    self.c.asm.imm(RDX, id as u64);
                    self.c.asm.imm(R9, n as u64);
                    self.dispatch(op::BUILTIN);
                }
            }
            _ => return Err(format!("unsupported scalar expression {:?}", e.kind)),
        }
        self.slots = saved;
        Ok(())
    }
}
