//! What a stretch of code can do, so that work it cannot need is left out.
use super::x64::{Code, Label};
use mikasa_syntax::expr::{Block, Expr, ExprKind, Literal, Stmt, StrPart};
use std::collections::{HashMap, HashSet};

/// A function body or a loop, with the checkpoint code that guards its text.
struct Scope {
    start: usize,
    end: usize,
    function: Option<usize>,
    code: Vec<(usize, usize)>,
}

#[derive(Default)]
pub(super) struct Scopes(Vec<Scope>);

impl Scopes {
    pub fn open(&mut self, start: usize, function: Option<usize>) -> usize {
        self.0.push(Scope {
            start,
            end: start,
            function,
            code: Vec::new(),
        });
        self.0.len() - 1
    }

    pub fn guard(&mut self, scope: usize, start: usize, end: usize) {
        self.0[scope].code.push((start, end));
    }

    pub fn close(&mut self, scope: usize, end: usize) {
        self.0[scope].end = end;
    }

    /// Removes the checkpoints of every scope that cannot change the text
    /// arena, directly or through the functions it calls. `writers` is None
    /// when no checkpoint does anything in this program.
    pub fn prune(self, code: &mut Code, entries: &[Label], writers: Option<Vec<Label>>) {
        let Some(writers) = writers else {
            for (start, end) in self.0.into_iter().flat_map(|s| s.code) {
                code.discard(start, end);
            }
            return;
        };
        let writers: HashSet<Label> = writers.into_iter().collect();
        let index: HashMap<Label, usize> =
            entries.iter().enumerate().map(|(i, &l)| (l, i)).collect();
        let mut writes = vec![false; entries.len()];
        let mut callers = vec![Vec::new(); entries.len()];
        let mut work = Vec::new();
        for scope in &self.0 {
            let Some(me) = scope.function else { continue };
            for label in code.references(scope.start, scope.end) {
                if writers.contains(&label) {
                    if !writes[me] {
                        writes[me] = true;
                        work.push(me);
                    }
                } else if let Some(&callee) = index.get(&label) {
                    callers[callee].push(me);
                }
            }
        }
        while let Some(callee) = work.pop() {
            for &caller in &callers[callee] {
                if !writes[caller] {
                    writes[caller] = true;
                    work.push(caller);
                }
            }
        }
        for scope in self.0 {
            let needed = match scope.function {
                Some(me) => writes[me],
                None => code.references(scope.start, scope.end).any(|label| {
                    writers.contains(&label) || index.get(&label).is_some_and(|&f| writes[f])
                }),
            };
            if !needed {
                for (start, end) in scope.code {
                    code.discard(start, end);
                }
            }
        }
    }
}

/// Whether evaluating `expr` leaves every local of the frame as it was.
pub(super) fn keeps_locals(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Literal(Literal::Str(s)) => s.parts.iter().all(|part| match part {
            StrPart::Lit(_) => true,
            StrPart::Expr(inner) => keeps_locals(inner),
        }),
        ExprKind::Literal(_) | ExprKind::Ident(_) => true,
        ExprKind::Member { base, .. } => keeps_locals(base),
        ExprKind::Call { callee, args, .. } => {
            keeps_locals(callee) && args.iter().all(keeps_locals)
        }
        ExprKind::Cast { expr, .. } | ExprKind::Unary { expr, .. } => keeps_locals(expr),
        ExprKind::Binary { lhs, rhs, .. } => keeps_locals(lhs) && keeps_locals(rhs),
        ExprKind::Ternary { cond, then, els } => {
            keeps_locals(cond) && keeps_locals(then) && keeps_locals(els)
        }
        _ => false,
    }
}

/// Whether a loop lies anywhere in these statements.
pub(super) fn has_loop<'a>(stmts: impl IntoIterator<Item = &'a Stmt>) -> bool {
    stmts.into_iter().any(stmt_loops)
}

pub(super) fn block_loops(block: &Block) -> bool {
    has_loop(&block.stmts) || block.tail.as_deref().is_some_and(expr_loops)
}

fn stmt_loops(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::For { .. } | Stmt::While { .. } | Stmt::Loop { .. } => true,
        Stmt::If { then, els, .. } => block_loops(then) || els.as_deref().is_some_and(stmt_loops),
        Stmt::BlockStmt(block) => block_loops(block),
        Stmt::Expr(e) => expr_loops(e),
        Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
            value.as_ref().is_some_and(expr_loops)
        }
        _ => false,
    }
}

fn expr_loops(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Block(block) => block_loops(block),
        ExprKind::If { then, els, .. } => {
            expr_loops(then) || els.as_deref().is_some_and(expr_loops)
        }
        _ => false,
    }
}
