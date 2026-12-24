//! Backwards liveness of non-escaping local references. Only constructed
//! for scopes which actually declare a loan. A path from an access to a
//! dereference keeps the loan alive unless it crosses its definition.
//!
//! We map nodes by identity, not byte offsets: interpolation and merged
//! source files can share spans. Keys are compared only, never dereferenced.
//! During this pass the checker walks the original Vec/Box storage in place,
//! rewriting a loan or a dereference only after querying its position.
//! No key survives checking or enters the incremental proof cache.

use super::{BinOp, Block, Expr, ExprKind, Item, Literal, Stmt, StrPart, UnOp};
use std::collections::HashMap;

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub(super) enum Point {
    Binding(*const Stmt),
    Place(*const Expr),
}

#[derive(Default)]
pub(super) struct Liveness {
    evidence: Option<Evidence>,
    positions: HashMap<Point, usize>,
    names: HashMap<String, usize>,
    // Sorted, sparse sets. A long series of short loans should not allocate
    // a dense matrix of (number of statements) * (number of aliases).
    live: Vec<Vec<usize>>,
}

#[derive(Default)]
struct Evidence {
    successors: HashMap<usize, Vec<usize>>,
    uses: HashMap<(usize, usize), super::Span>,
    kills: HashMap<usize, usize>,
}

fn declares_loan(stmt: &Stmt) -> bool {
    matches!(
        stmt,
        Stmt::Let {
            value: Some(Expr {
                kind: ExprKind::Unary {
                    op: UnOp::Ref | UnOp::RefMut,
                    ..
                },
                ..
            }),
            ..
        }
    )
}

impl Liveness {
    pub(super) fn in_block(block: &Block, explain: bool) -> Option<Self> {
        if !block.stmts.iter().any(declares_loan) {
            return None;
        }
        let mut graph = Graph::new(explain);
        graph.block(block, END, Loop::default());
        Some(graph.solve())
    }

    pub(super) fn at_top(items: &[Item], explain: bool) -> Option<Self> {
        let mut stmts = items.iter().filter_map(|item| match item {
            Item::Stmt(stmt) => Some(stmt),
            _ => None,
        });
        if !stmts.clone().any(declares_loan) {
            return None;
        }
        let mut graph = Graph::new(explain);
        let mut next = END;
        for stmt in stmts.by_ref().rev() {
            next = graph.stmt(stmt, next, Loop::default());
        }
        Some(graph.solve())
    }

    // Walk the same graph as the liveness proof, stopping at a fresh definition.
    pub(super) fn witness(&self, point: Point, name: &str) -> Option<super::Span> {
        let ev = self.evidence.as_ref()?;
        let id = *self.names.get(name)?;
        let start = *self.positions.get(&point)?;
        let mut seen = std::collections::HashSet::new();
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(n) = queue.pop_front() {
            if !seen.insert(n)
                || ev.kills.get(&n) == Some(&id)
                || self.live[n].binary_search(&id).is_err()
            {
                continue;
            }
            if let Some(at) = ev.uses.get(&(n, id)) {
                return Some(*at);
            }
            if let Some(next) = ev.successors.get(&n) {
                queue.extend(next);
            }
        }
        None
    }

    pub(super) fn contains(&self, at: Point, name: &str) -> bool {
        // A new backend construct without a flow mapping must never silently
        // release an existing loan.
        let (Some(&node), Some(id)) = (self.positions.get(&at), self.names.get(name)) else {
            return true;
        };
        self.live[node].binary_search(id).is_ok()
    }
}

const END: usize = 0;

#[derive(Default)]
struct Node {
    predecessors: Vec<usize>,
    defines: Option<usize>,
}

#[derive(Clone, Copy, Default)]
struct Loop {
    again: usize,
    done: usize,
}

struct Graph {
    nodes: Vec<Node>,
    uses: Vec<Vec<usize>>,
    result: Liveness,
}

impl Graph {
    fn new(explain: bool) -> Self {
        Self {
            nodes: vec![Node::default()],
            uses: vec![],
            result: Liveness {
                evidence: explain.then(Evidence::default),
                ..Default::default()
            },
        }
    }

    fn loan(&mut self, name: &str) -> usize {
        if let Some(&id) = self.result.names.get(name) {
            return id;
        }
        let id = self.uses.len();
        self.uses.push(Vec::new());
        self.result.names.insert(name.into(), id);
        id
    }

    fn edge(&mut self, from: usize, to: usize) {
        if to != END {
            self.nodes[to].predecessors.push(from);
            if let Some(ev) = &mut self.result.evidence {
                ev.successors.entry(from).or_default().push(to);
            }
        }
    }

    fn node(&mut self, next: usize) -> usize {
        let n = self.nodes.len();
        self.nodes.push(Node::default());
        self.edge(n, next);
        n
    }

    fn join(&mut self, yes: usize, no: usize) -> usize {
        if yes == no {
            return yes;
        }
        let branch = self.node(yes);
        self.edge(branch, no);
        branch
    }

    fn solve(mut self) -> Liveness {
        self.result.live.resize_with(self.nodes.len(), Vec::new);
        for (id, mut pending) in self.uses.into_iter().enumerate() {
            while let Some(n) = pending.pop() {
                let live = &mut self.result.live[n];
                let node = &self.nodes[n];
                if node.defines == Some(id) || live.last() == Some(&id) {
                    continue;
                }
                live.push(id);
                pending.extend(&node.predecessors);
            }
        }
        self.result
    }

    fn block(&mut self, b: &Block, mut next: usize, jump: Loop) -> usize {
        if let Some(tail) = &b.tail {
            next = self.expr(tail, next, jump);
        }
        for stmt in b.stmts.iter().rev() {
            next = self.stmt(stmt, next, jump);
        }
        next
    }

    fn stmt(&mut self, stmt: &Stmt, next: usize, jump: Loop) -> usize {
        match stmt {
            Stmt::Let { name, value, .. } => {
                let store = self.node(next);
                self.result.positions.insert(Point::Binding(stmt), store);
                if declares_loan(stmt) {
                    let id = self.loan(name);
                    self.nodes[store].defines = Some(id);
                    if let Some(ev) = &mut self.result.evidence {
                        ev.kills.insert(store, id);
                    }
                }
                value.as_ref().map_or(store, |e| self.expr(e, store, jump))
            }
            Stmt::Return { value, .. } => value.as_ref().map_or(END, |e| self.expr(e, END, jump)),
            Stmt::Break { .. } => jump.done,
            Stmt::Continue { .. } => jump.again,
            Stmt::IncDec { target, .. } | Stmt::Expr(target) => self.expr(target, next, jump),
            Stmt::BlockStmt(b) => self.block(b, next, jump),
            Stmt::If {
                cond, then, els, ..
            } => {
                let yes = self.block(then, next, jump);
                let no = els.as_deref().map_or(next, |e| self.stmt(e, next, jump));
                let branch = self.join(yes, no);
                self.expr(cond, branch, jump)
            }
            Stmt::Loop { body, .. } => {
                let again = self.node(END);
                let entry = self.block(body, again, Loop { again, done: next });
                self.edge(again, entry);
                again
            }
            Stmt::While { cond, body, .. } => {
                let branch = self.node(next);
                let again = self.expr(cond, branch, jump);
                let entry = self.block(body, again, Loop { again, done: next });
                self.edge(branch, entry);
                again
            }
            Stmt::For { iter, body, .. } => {
                // Evaluate the bounds once. Continue jumps to the increment
                // and test, never back to the range expressions.
                let again = self.node(next);
                self.result.positions.insert(Point::Binding(stmt), again);
                let entry = self.block(body, again, Loop { again, done: next });
                self.edge(again, entry);
                self.expr(iter, again, jump)
            }
            // These forms are rejected by the native checker.
            Stmt::Unsafe { .. }
            | Stmt::Yield { .. }
            | Stmt::Guard { .. }
            | Stmt::Defer { .. }
            | Stmt::Contracts { .. } => next,
        }
    }

    fn expr(&mut self, expr: &Expr, next: usize, jump: Loop) -> usize {
        match &expr.kind {
            ExprKind::Ident(_) => {
                let n = self.node(next);
                self.result.positions.insert(Point::Place(expr), n);
                n
            }
            ExprKind::Unary {
                op: UnOp::Deref,
                expr: alias,
            } => {
                let n = self.node(next);
                self.result.positions.insert(Point::Place(expr), n);
                if let ExprKind::Ident(name) = &alias.kind {
                    let id = self.loan(name);
                    self.uses[id].push(n);
                    if let Some(ev) = &mut self.result.evidence {
                        ev.uses.insert((n, id), expr.span);
                    }
                }
                n
            }
            ExprKind::Unary { expr, .. } | ExprKind::Cast { expr, .. } => {
                self.expr(expr, next, jump)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let right = self.expr(rhs, next, jump);
                let cont = if matches!(op, BinOp::And | BinOp::Or) {
                    self.join(right, next)
                } else {
                    right
                };
                self.expr(lhs, cont, jump)
            }
            ExprKind::Range { start, end, .. } => {
                let right = self.expr(end, next, jump);
                self.expr(start, right, jump)
            }
            ExprKind::Assign { target, value, .. } => {
                // Native stores occur after RHS evaluation.
                let store = self.expr(target, next, jump);
                self.expr(value, store, jump)
            }
            ExprKind::Call { callee, args, .. } => {
                let cont = args
                    .iter()
                    .rev()
                    .fold(next, |c, arg| self.expr(arg, c, jump));
                if let ExprKind::Member { base, .. } = &callee.kind {
                    self.expr(base, cont, jump)
                } else {
                    cont
                }
            }
            ExprKind::Literal(Literal::Str(template)) => {
                template
                    .parts
                    .iter()
                    .rev()
                    .fold(next, |cont, part| match part {
                        StrPart::Lit(_) => cont,
                        StrPart::Expr(e) => self.expr(e, cont, jump),
                    })
            }
            ExprKind::If { cond, then, els } => {
                let yes = self.expr(then, next, jump);
                let no = els.as_deref().map_or(next, |e| self.expr(e, next, jump));
                let branch = self.join(yes, no);
                self.expr(cond, branch, jump)
            }
            ExprKind::Ternary { cond, then, els } => {
                let yes = self.expr(then, next, jump);
                let no = self.expr(els, next, jump);
                let branch = self.join(yes, no);
                self.expr(cond, branch, jump)
            }
            ExprKind::Block(b) => self.block(b, next, jump),
            // Remaining forms are literals or rejected by the checker.
            _ => next,
        }
    }
}
