//! Keep projected CSV rows opaque to the standalone integer-vector ABI.
//! Only the operations recognized here can access a parsed table binding.
use mikasa_syntax::{
    ast::Span,
    expr::{AssignOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, StrPart, UnOp},
    program::{Item, Program},
};
use std::collections::HashMap;

type Tables = HashMap<String, (String, bool)>;

pub(super) fn lower(program: &mut Program, parse: bool, stringify: bool) -> Result<(), String> {
    let mut pass = Lower {
        parse,
        stringify,
        next: 0,
    };
    let mut top = Tables::new();
    for item in &mut program.items {
        match item {
            Item::Function { body, .. } | Item::GenericFunction { body, .. } => {
                pass.block(body, Tables::new())?;
            }
            Item::Stmt(stmt) => pass.stmt(stmt, &mut top)?,
            _ => {}
        }
    }
    Ok(())
}

struct Lower {
    parse: bool,
    stringify: bool,
    next: usize,
}

fn ident(name: &str, at: Span) -> Expr {
    Expr::new(E::Ident(name.to_owned()), at)
}
fn call(name: &str, args: Vec<Expr>, at: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(name, at)),
            args,
            turbofish: None,
        },
        at,
    )
}
fn share(name: &str, at: Span) -> Expr {
    Expr::new(
        E::Unary {
            op: UnOp::Ref,
            expr: Box::new(ident(name, at)),
        },
        at,
    )
}
fn bare(e: &Expr) -> Option<&str> {
    if let E::Ident(name) = &e.kind {
        Some(name)
    } else {
        None
    }
}
fn find_call(e: &Expr, name: &str) -> bool {
    matches!(&e.kind, E::Call { callee, args, turbofish: None } if bare(callee) == Some(name) && args.len() == 1)
}
/// The text given to `parse`, with or without a leading `&`.
fn text_input(e: &Expr) -> Expr {
    match &e.kind {
        E::Unary {
            op: UnOp::Ref,
            expr,
        } => (**expr).clone(),
        _ => e.clone(),
    }
}
fn unwrap(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        E::Call {
            callee,
            args,
            turbofish: None,
        } if args.is_empty() => match &callee.kind {
            E::Member {
                base,
                field,
                optional: false,
            } if field == "unwrap" => Some(base),
            _ => None,
        },
        _ => None,
    }
}
fn index(e: &Expr) -> Option<(&Expr, &Expr)> {
    match &e.kind {
        E::Index { base, index } => Some((base, index)),
        _ => None,
    }
}
fn indexed_cell(e: &Expr) -> Option<(&str, &Expr, &Expr)> {
    let (row, col) = index(e)?;
    let (table, row) = index(row)?;
    Some((bare(table)?, row, col))
}
fn err(at: Span, problem: &str) -> String {
    format!("csv_text standalone @ {}..{}: {problem}", at.start, at.end)
}

impl Lower {
    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("<native csv table {}>", self.next)
    }
    fn block(&mut self, block: &mut Block, mut tables: Tables) -> Result<(), String> {
        for stmt in &mut block.stmts {
            self.stmt(stmt, &mut tables)?;
        }
        if let Some(tail) = &mut block.tail {
            self.expr(tail, &tables)?;
        }
        Ok(())
    }
    fn parse_call(&mut self, e: &mut Expr, tables: &Tables) -> Result<(), String> {
        let E::Call { callee, args, .. } = &mut e.kind else {
            unreachable!()
        };
        self.expr(&mut args[0], tables)?;
        **callee = ident("native_csv_parse", callee.span);
        Ok(())
    }
    fn stmt(&mut self, stmt: &mut Stmt, tables: &mut Tables) -> Result<(), String> {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value: Some(value),
                ..
            } => {
                if tables.contains_key(name) {
                    return Err(err(value.span, "do not shadow a parsed CSV table"));
                }
                if self.parse && unwrap(value).is_some_and(|e| find_call(e, "parse")) {
                    // Only fresh locals have the private framed representation.
                    // An explicitly spelled nested string vector denotes the
                    // same source type, but has no general native ABI yet.
                    if let Some(ty) = ty {
                        use mikasa_syntax::expr::Type;
                        if *ty != Type::Vec(Box::new(Type::Vec(Box::new(Type::Str)))) {
                            return Err(err(value.span, "expected a CSV string table type"));
                        }
                    }
                    *ty = None;
                    let E::Call { callee, .. } = &mut value.kind else {
                        unreachable!()
                    };
                    let E::Member { base, .. } = &mut callee.kind else {
                        unreachable!()
                    };
                    self.parse_call(base, tables)?;
                    let private = self.fresh();
                    tables.insert(
                        std::mem::replace(name, private.clone()),
                        (private, *mutable),
                    );
                } else {
                    self.expr(value, tables)?;
                }
            }
            Stmt::Expr(value) => self.expr(value, tables)?,
            Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Yield {
                value: Some(value), ..
            } => self.expr(value, tables)?,
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond, tables)?;
                self.block(then, tables.clone())?;
                if let Some(els) = els {
                    self.stmt(els, &mut tables.clone())?;
                }
            }
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond, tables)?;
                self.block(els, tables.clone())?;
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond, tables)?;
                self.block(body, tables.clone())?;
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                if matches!(pattern, Pattern::Ident(name) if tables.contains_key(name)) {
                    return Err(err(iter.span, "do not shadow a parsed CSV table"));
                }
                self.expr(iter, tables)?;
                self.block(body, tables.clone())?;
            }
            Stmt::IncDec { target, .. } => self.expr(target, tables)?,
            Stmt::BlockStmt(body)
            | Stmt::Loop { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. } => self.block(body, tables.clone())?,
            _ => {}
        }
        Ok(())
    }
    fn assign(&mut self, expr: &mut Expr, tables: &Tables) -> Result<bool, String> {
        let E::Assign { target, op, value } = &expr.kind else {
            return Ok(false);
        };
        let Some((name, row, col)) = indexed_cell(target) else {
            return Ok(false);
        };
        let Some((private, mutable)) = tables.get(name) else {
            return Ok(false);
        };
        let at = expr.span;
        if !*mutable || *op != AssignOp::Plain {
            return Err(err(
                at,
                "CSV cell edits require plain assignment to a mut table",
            ));
        }
        let mut args = vec![*value.clone(), share(private, at), row.clone(), col.clone()];
        self.expr(&mut args[0], tables)?;
        self.expr(&mut args[2], tables)?;
        self.expr(&mut args[3], tables)?;
        let replacement = self.fresh();
        *expr = Expr::new(
            E::Block(Block {
                stmts: vec![
                    Stmt::Let {
                        name: replacement.clone(),
                        mutable: false,
                        ty: None,
                        value: Some(call("native_csv_replace", args, at)),
                        span: at,
                    },
                    Stmt::Expr(Expr::new(
                        E::Assign {
                            target: Box::new(ident(private, at)),
                            op: AssignOp::Plain,
                            value: Box::new(ident(&replacement, at)),
                        },
                        at,
                    )),
                ],
                tail: None,
                span: at,
            }),
            at,
        );
        Ok(true)
    }
    /// A parsed table operand: a bound table or `parse(..).unwrap()`.
    fn operand(&self, e: &Expr, tables: &Tables) -> Option<Option<String>> {
        if let Some((private, _)) = bare(e).and_then(|name| tables.get(name)) {
            return Some(Some(private.clone()));
        }
        (self.parse && unwrap(e).is_some_and(|inner| find_call(inner, "parse"))).then_some(None)
    }

    fn compare(&mut self, expr: &mut Expr, tables: &Tables) -> Result<bool, String> {
        use mikasa_syntax::expr::BinOp;
        let at = expr.span;
        let E::Binary {
            op: op @ (BinOp::Eq | BinOp::Ne),
            lhs,
            rhs,
        } = &expr.kind
        else {
            return Ok(false);
        };
        let (Some(left), Some(right)) = (self.operand(lhs, tables), self.operand(rhs, tables))
        else {
            return Ok(false);
        };
        let negate = *op == BinOp::Ne;
        let mut operand = |known: Option<String>, e: &Expr| -> Result<Expr, String> {
            if let Some(private) = known {
                return Ok(share(&private, at));
            }
            let E::Call { args, .. } = &unwrap(e).expect("parsed operand").kind else {
                unreachable!()
            };
            let mut input = text_input(&args[0]);
            self.expr(&mut input, tables)?;
            Ok(input)
        };
        let (a, b) = (operand(left.clone(), lhs)?, operand(right.clone(), rhs)?);
        let same = match (left.is_some(), right.is_some()) {
            (true, true) => call("native_csv_same", vec![a, b], at),
            (false, true) => call("native_csv_parsed_same", vec![a, b], at),
            (true, false) => call("native_csv_parsed_same", vec![b, a], at),
            (false, false) => call("native_csv_both_same", vec![a, b], at),
        };
        *expr = if negate {
            crate::native_contract::ast_walk::not(same, at)
        } else {
            same
        };
        Ok(true)
    }

    fn expr(&mut self, expr: &mut Expr, tables: &Tables) -> Result<(), String> {
        if self.assign(expr, tables)? || self.compare(expr, tables)? {
            return Ok(());
        }
        let at = expr.span;
        if self.parse {
            if let E::Call {
                callee,
                args,
                turbofish: None,
            } = &expr.kind
            {
                if let E::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
                    if args.is_empty()
                        && matches!(field.as_str(), "is_ok" | "is_err")
                        && find_call(base, "parse")
                    {
                        let E::Call { args, .. } = &base.kind else {
                            unreachable!()
                        };
                        let mut input = text_input(&args[0]);
                        self.expr(&mut input, tables)?;
                        let valid = call("native_csv_valid", vec![input], at);
                        *expr = if field == "is_ok" {
                            valid
                        } else {
                            crate::native_contract::ast_walk::not(valid, at)
                        };
                        return Ok(());
                    }
                }
            }
        }
        if let Some((name, row, col)) = indexed_cell(expr) {
            if let Some((private, _)) = tables.get(name) {
                let mut row = row.clone();
                let mut col = col.clone();
                self.expr(&mut row, tables)?;
                self.expr(&mut col, tables)?;
                *expr = call("native_csv_cell", vec![share(private, at), row, col], at);
                return Ok(());
            }
        }
        match &mut expr.kind {
            E::Ident(name) if tables.contains_key(name) => {
                return Err(err(
                    at,
                    "table only supports len(), indexed cells, and stringify(&table)",
                ))
            }
            E::Call {
                callee,
                args,
                turbofish: None,
            } if self.stringify && bare(callee) == Some("stringify") => {
                if let [arg] = args.as_mut_slice() {
                    if let E::Unary {
                        op: UnOp::Ref,
                        expr: table,
                    } = &arg.kind
                    {
                        if let Some((private, _)) = bare(table).and_then(|name| tables.get(name)) {
                            *expr = call("native_csv_render", vec![share(private, at)], at);
                            return Ok(());
                        }
                    }
                }
                return Err(err(at, "stringify needs a shared borrow of a parsed table"));
            }
            E::Call { callee, .. } if self.parse && bare(callee) == Some("parse") => {
                return Err(err(
                    at,
                    "parse must be consumed by a local .unwrap() binding or an Ok/Err match",
                ))
            }
            E::Call {
                callee,
                args,
                turbofish: None,
            } if args.is_empty()
                && matches!(&callee.kind,E::Member {field,optional:false,..} if field=="len") =>
            {
                let E::Member { base, .. } = &mut callee.kind else {
                    unreachable!()
                };
                if let Some((private, _)) = bare(base).and_then(|name| tables.get(name)) {
                    *expr = call("portable_csv_validate_table", vec![share(private, at)], at);
                    return Ok(());
                }
                if let Some((table, row)) = index(base) {
                    if let Some((private, _)) = bare(table).and_then(|name| tables.get(name)) {
                        let mut row = row.clone();
                        self.expr(&mut row, tables)?;
                        *expr = call("native_csv_columns", vec![share(private, at), row], at);
                        return Ok(());
                    }
                }
                self.expr(callee, tables)?;
            }
            E::Match { scrutinee, arms } => {
                let parsed = self.parse && find_call(scrutinee, "parse");
                if parsed {
                    self.parse_call(scrutinee, tables)?;
                } else {
                    self.expr(scrutinee, tables)?;
                }
                for arm in arms {
                    let mut inner = tables.clone();
                    if let Pattern::TupleStruct { name, elems } = &mut arm.pattern {
                        if let [Pattern::Ident(var)] = elems.as_mut_slice() {
                            if tables.contains_key(var) {
                                return Err(err(at, "do not shadow a parsed CSV table"));
                            }
                            if parsed && name == "Ok" {
                                let private = self.fresh();
                                inner.insert(
                                    std::mem::replace(var, private.clone()),
                                    (private, false),
                                );
                            }
                        }
                    }
                    if let Some(guard) = &mut arm.guard {
                        self.expr(guard, &inner)?;
                    }
                    self.expr(&mut arm.body, &inner)?;
                }
            }
            E::Call { callee, args, .. } => {
                self.expr(callee, tables)?;
                for arg in args {
                    self.expr(arg, tables)?;
                }
            }
            E::Member { base, .. }
            | E::Unary { expr: base, .. }
            | E::Try { expr: base }
            | E::Cast { expr: base, .. }
            | E::Closure { body: base, .. } => self.expr(base, tables)?,
            E::Binary { lhs, rhs, .. }
            | E::Index {
                base: lhs,
                index: rhs,
            }
            | E::Assign {
                target: lhs,
                value: rhs,
                ..
            }
            | E::Range {
                start: lhs,
                end: rhs,
                ..
            }
            | E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs, tables)?;
                self.expr(rhs, tables)?;
            }
            E::If { cond, then, els } => {
                self.expr(cond, tables)?;
                self.expr(then, tables)?;
                if let Some(els) = els {
                    self.expr(els, tables)?;
                }
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond, tables)?;
                self.expr(then, tables)?;
                self.expr(els, tables)?;
            }
            E::Array(values) | E::Tuple(values) => {
                for value in values {
                    self.expr(value, tables)?;
                }
            }
            E::Literal(Literal::Str(text)) => {
                for part in &mut text.parts {
                    if let StrPart::Expr(value) = part {
                        self.expr(value, tables)?;
                    }
                }
            }
            E::Block(body) => self.block(body, tables.clone())?,
            _ => {}
        }
        Ok(())
    }
}
