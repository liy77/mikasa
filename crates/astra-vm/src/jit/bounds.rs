//! Conservative, function-wide bounds on successful reads of integer locals.
//! No value escapes its frame. Include all writes, even unreachable ones,
//! and only use a solution if another complete pass makes no changes.
use crate::native_ir::typed::{Block, Expr, ExprNode as E, Function, Statement as S};
use mikasa_syntax::expr::BinOp;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Bounds(pub i64, pub i64);
const FULL: Bounds = Bounds(i64::MIN, i64::MAX);

impl Bounds {
    fn exact(n: i64) -> Self {
        Self(n, n)
    }
    fn wide(self, rhs: Self, op: BinOp) -> Option<(i128, i128)> {
        let (a, b, c, d) = (self.0 as i128, self.1 as i128, rhs.0 as i128, rhs.1 as i128);
        Some(match op {
            BinOp::Add => (a + c, b + d),
            BinOp::Sub => (a - d, b - c),
            BinOp::Mul => {
                let ends = [a * c, a * d, b * c, b * d];
                (*ends.iter().min()?, *ends.iter().max()?)
            }
            _ => return None,
        })
    }
    pub(super) fn fits(self, rhs: Self, op: BinOp) -> bool {
        self.wide(rhs, op)
            .is_some_and(|(lo, hi)| lo >= i64::MIN as i128 && hi <= i64::MAX as i128)
    }
    fn binary(self, op: BinOp, rhs: Self) -> Self {
        if let Some((lo, hi)) = self.wide(rhs, op) {
            // Clip overflow cases, which trap rather than assigning a local.
            let clip = |n: i128| n.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            Self(clip(lo), clip(hi))
        } else if op == BinOp::Rem && rhs.0 == rhs.1 && rhs.0 != 0 {
            let max = (rhs.0.unsigned_abs() - 1) as i64;
            Self(
                if self.0 >= 0 { 0 } else { -max },
                if self.1 <= 0 { 0 } else { max },
            )
        } else {
            FULL
        }
    }
}

/// Limited look-through keeps code generation linear for deeply nested input.
pub(super) fn value(e: &Expr<'_>, locals: &[Bounds], depth: u8) -> Bounds {
    match &e.kind {
        E::Int(n) => Bounds::exact(*n),
        E::Get(k) => locals[k.0 as usize],
        E::Binary(op, l, r) if depth > 0 => {
            value(l, locals, depth - 1).binary(*op, value(r, locals, depth - 1))
        }
        _ => FULL,
    }
}

pub(super) fn infer(f: &Function<'_>) -> Vec<Bounds> {
    let mut locals = vec![Bounds::exact(0); f.locals as usize];
    locals[..f.params as usize].fill(FULL);
    for pass in 0..6 {
        let mut next = locals.clone();
        writes(&f.body, &locals, &mut next);
        if next == locals {
            return locals;
        }
        if pass >= 2 {
            for (next, old) in next.iter_mut().zip(&locals) {
                if next.0 < old.0 {
                    next.0 = i64::MIN;
                }
                if next.1 > old.1 {
                    next.1 = i64::MAX;
                }
            }
        }
        locals = next;
    }
    // Long dependency chains are not worth further JIT preparation time.
    locals.fill(FULL);
    locals
}

fn merge(out: &mut [Bounds], k: u32, b: Bounds) {
    let dest = &mut out[k as usize];
    dest.0 = dest.0.min(b.0);
    dest.1 = dest.1.max(b.1);
}
fn writes(b: &Block<'_>, l: &[Bounds], out: &mut [Bounds]) {
    for s in &b.stmts {
        stmt(s, l, out);
    }
    if let Some(t) = &b.tail {
        expr(t, l, out);
    }
}
fn stmt(s: &S<'_>, l: &[Bounds], out: &mut [Bounds]) {
    match s {
        S::Store(k, e) => {
            expr(e, l, out);
            merge(out, k.0, value(e, l, 6));
        }
        S::Return(Some(e)) | S::Eval(e) => expr(e, l, out),
        S::IncDec(k, _) => merge(out, k.0, FULL),
        S::Block(b) => writes(b, l, out),
        S::If { cond, then, els } => {
            expr(cond, l, out);
            writes(then, l, out);
            if let Some(b) = els {
                stmt(b, l, out);
            }
        }
        S::Loop { cond, body } => {
            if let Some(c) = cond {
                expr(c, l, out);
            }
            writes(body, l, out);
        }
        S::Range {
            counter,
            limit,
            start,
            end,
            body,
            ..
        } => {
            expr(start, l, out);
            expr(end, l, out);
            merge(out, counter.0, FULL);
            merge(out, limit.0, FULL);
            writes(body, l, out);
        }
        S::Return(None) | S::Break | S::Continue => {}
    }
}
fn expr(e: &Expr<'_>, l: &[Bounds], out: &mut [Bounds]) {
    match &e.kind {
        E::Assign(k, op, v) => {
            expr(v, l, out);
            let b = value(v, l, 6);
            merge(out, k.0, op.map_or(b, |o| l[k.0 as usize].binary(o, b)));
        }
        E::Binary(_, a, b) => {
            expr(a, l, out);
            expr(b, l, out);
        }
        E::Neg(a) | E::Not(a) | E::MathBits(_, a) | E::NativeExit(a) => expr(a, l, out),
        E::Utf8(a, b) => {
            expr(a, l, out);
            if let Some(b) = b {
                expr(b, l, out);
            }
        }
        E::Call(_, args)
        | E::Vector(_, _, args)
        | E::TextData(_, args)
        | E::Service(_, args)
        | E::NativeText(_, args) => {
            for a in args {
                expr(a, l, out);
            }
        }
        E::Output(o) => {
            for a in &o.values {
                expr(a, l, out);
            }
        }
        E::Choice(c, a, b) => {
            expr(c, l, out);
            expr(a, l, out);
            if let Some(b) = b {
                expr(b, l, out);
            }
        }
        E::Block(b) => writes(b, l, out),
        E::Int(_) | E::FloatBits(_) | E::Bool(_) | E::Str(_) | E::Get(_) => {}
    }
}
