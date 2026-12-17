//! Lower dictionary operations to typed pair-vector operations. Only scalar
//! lanes are admitted; no pointers or foreign hash-table handles are exposed.
use super::*;

impl Lower<'_> {
    pub(super) fn map_operation(
        &mut self,
        place: Place,
        base: Expr,
        name: &str,
        args: &mut [Expr],
        at: Span,
    ) -> Check<Expr> {
        let put = name == "map_put";
        let has = name == "map_has";
        if args.len() != if has { 1 } else { 2 } {
            return Err(error(at, format!("invalid {name} arity")));
        }
        if put {
            self.mutate(place, at)?;
        }
        let mut stmts = vec![];
        let operands = self.operands(place, |pass| {
            args.iter_mut()
                .enumerate()
                .map(|(lane, arg)| {
                    pass.expr(arg)?;
                    let encoded = match place.row.0[lane] {
                        // Force an integer check even on the missing-key path.
                        Lane::Int => binary(BinOp::Add, take(arg), number(0, at), at),
                        Lane::Bool => place.row.encode_lane(lane, take(arg), at),
                    };
                    Ok(pass.stash(&mut stmts, encoded))
                })
                .collect::<Check<Vec<_>>>()
        })?;
        let key = operands[0].clone();
        let limit = self.stash(&mut stmts, method(base.clone(), "len", vec![], at));
        let var = format!("<map cursor {}>", self.fresh());
        let index = ident(var.clone(), at);
        stmts.push(Stmt::Let {
            name: var,
            mutable: true,
            ty: None,
            value: Some(number(0, at)),
            span: at,
        });
        let found = binary(BinOp::Lt, index.clone(), limit.clone(), at);
        // Short circuit before indexing, including for an empty map.
        let unequal = binary(
            BinOp::Ne,
            indexed(base.clone(), index.clone(), at),
            key.clone(),
            at,
        );
        stmts.push(Stmt::While {
            cond: binary(BinOp::And, found.clone(), unequal, at),
            let_pattern: None,
            body: Block {
                stmts: vec![Stmt::Expr(assign(
                    index.clone(),
                    binary(BinOp::Add, index.clone(), number(2, at), at),
                    at,
                ))],
                tail: None,
                span: at,
            },
            span: at,
        });
        if has {
            return Ok(block(stmts, Some(found), at));
        }
        let slot = indexed(
            base.clone(),
            binary(BinOp::Add, index, number(1, at), at),
            at,
        );
        let value = operands[1].clone();
        if !put {
            return Ok(block(
                stmts,
                Some(place.row.decode(1, choice(found, slot, value, at), at)),
                at,
            ));
        }
        let boolean = |b| Expr::new(ExprKind::Literal(Literal::Bool(b)), at);
        let updated = block(
            vec![Stmt::Expr(assign(slot, value.clone(), at))],
            Some(boolean(true)),
            at,
        );
        let inserted = block(
            vec![
                Stmt::Expr(method(base.clone(), "push", vec![key], at)),
                Stmt::Expr(method(base, "push", vec![value], at)),
            ],
            Some(boolean(true)),
            at,
        );
        let room = binary(
            BinOp::Lt,
            limit,
            number(2 * crate::native_ir::MAP_MAX_ENTRIES, at),
            at,
        );
        Ok(block(
            stmts,
            Some(choice(
                found,
                updated,
                choice(room, inserted, boolean(false), at),
                at,
            )),
            at,
        ))
    }
}
