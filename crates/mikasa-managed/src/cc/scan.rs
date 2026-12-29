//! Walks a body to find the names closures capture.

use mikasa_syntax::expr::*;
use std::collections::HashSet;

#[derive(Default)]
pub struct Scan {
    /// Names mentioned anywhere.
    pub used: HashSet<String>,
    /// Names mentioned inside a nested closure.
    pub captured: HashSet<String>,
    depth: usize,
}

impl Scan {
    pub fn block_of(b: &Block) -> Scan {
        let mut s = Scan::default();
        s.block(b);
        s
    }
    pub fn expr_of(e: &Expr) -> Scan {
        let mut s = Scan::default();
        s.expr(e);
        s
    }
    fn name(&mut self, n: &str) {
        if !self.used.contains(n) {
            self.used.insert(n.to_owned());
        }
        if self.depth > 0 && !self.captured.contains(n) {
            self.captured.insert(n.to_owned());
        }
    }
    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.expr(t);
        }
    }
    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { name, value, .. } => {
                if self.depth > 0 {
                    self.name(name);
                }
                if let Some(v) = value {
                    self.expr(v);
                }
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(v) = value {
                    self.expr(v);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
            Stmt::IncDec { target, .. } => self.expr(target),
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond);
                self.block(then);
                if let Some(e) = els {
                    self.stmt(e);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond);
                self.block(body);
            }
            Stmt::Loop { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => self.block(body),
            Stmt::For { iter, body, .. } => {
                self.expr(iter);
                self.block(body);
            }
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond);
                self.block(els);
            }
            Stmt::Expr(e) => self.expr(e),
            Stmt::Contracts { clauses, .. } => {
                for c in clauses {
                    self.expr(&c.expr);
                }
            }
        }
    }
    fn expr(&mut self, e: &Expr) {
        use ExprKind as E;
        match &e.kind {
            E::Literal(Literal::Str(t)) => {
                for p in &t.parts {
                    if let StrPart::Expr(x) = p {
                        self.expr(x);
                    }
                }
            }
            E::Literal(_) | E::Path { .. } | E::Raw(_) => {}
            E::Ident(n) => self.name(n),
            E::Member { base, .. } => self.expr(base),
            E::Call { callee, args, .. } => {
                self.expr(callee);
                args.iter().for_each(|a| self.expr(a));
            }
            E::Index { base, index } => {
                self.expr(base);
                self.expr(index);
            }
            E::Cast { expr, .. } | E::Try { expr } | E::Unary { expr, .. } => self.expr(expr),
            E::Binary { lhs, rhs, .. } | E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond);
                self.expr(then);
                self.expr(els);
            }
            E::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            E::Range { start, end, .. } => {
                self.expr(start);
                self.expr(end);
            }
            E::Array(xs) | E::Tuple(xs) => xs.iter().for_each(|x| self.expr(x)),
            E::Closure { body, .. } => {
                self.depth += 1;
                self.expr(body);
                self.depth -= 1;
            }
            E::StructLit { fields, spread, .. } => {
                fields.iter().for_each(|f| self.expr(&f.1));
                if let Some(s) = spread {
                    self.expr(s);
                }
            }
            E::If { cond, then, els } => {
                self.expr(cond);
                self.expr(then);
                if let Some(x) = els {
                    self.expr(x);
                }
            }
            E::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g);
                    }
                    self.expr(&a.body);
                }
            }
            E::Block(b) => self.block(b),
        }
    }
}
