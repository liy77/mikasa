//! Owning operations on depth-two vectors. Indexing does not create a second
//! owner: scalar observation goes through the parent, and only removal can
//! return an owned child.

use super::{error, Check, Expr, ExprKind, Kind, Lower, Op, Span};

impl Kind {
    pub(super) fn child(self) -> Option<Self> {
        match self {
            Self::VecInt => Some(Self::Int),
            Self::VecBool => Some(Self::Bool),
            Self::Int | Self::Bool => None,
        }
    }

    pub(super) fn drop_op(self) -> Op {
        if self.child().is_some() {
            Op::NestedDrop
        } else {
            Op::Drop
        }
    }

    pub(super) fn push_op(self) -> Op {
        if self.child().is_some() {
            Op::NestedPush
        } else {
            Op::Push
        }
    }

    pub(super) fn vector_op(self, op: Op, at: Span) -> Check<Op> {
        if self.child().is_none() {
            return Ok(op);
        }
        Ok(match op {
            Op::Push => Op::NestedPush,
            Op::Set => Op::NestedSet,
            Op::Pop => Op::NestedPop,
            Op::PopUnwrap => Op::NestedTake,
            Op::SwapRemove => Op::NestedSwap,
            Op::Clear => Op::NestedClear,
            Op::Truncate => Op::NestedTruncate,
            Op::Get => return Err(error(at, "a nested child cannot be copied; use two indices, child.len(), pop().unwrap(), or swap_remove")),
            op => op,
        })
    }
}

impl Lower<'_> {
    pub(super) fn nested_index<'a>(&self, expr: &'a Expr) -> Option<(usize, &'a Expr, &'a Expr)> {
        let ExprKind::Index { base, index } = &expr.kind else {
            return None;
        };
        let id = self.owner(base)?;
        self.owners[id].kind.child()?;
        Some((id, base, index))
    }

    pub(super) fn nested_take<'a>(
        &self,
        expr: &'a Expr,
    ) -> Option<(Kind, usize, &'a Expr, &'a [Expr], Op)> {
        let ExprKind::Call {
            callee,
            args,
            turbofish: None,
        } = &expr.kind
        else {
            return None;
        };
        let ExprKind::Member {
            base,
            field,
            optional: false,
        } = &callee.kind
        else {
            return None;
        };
        let (base, op) = match field.as_str() {
            "unwrap" if args.is_empty() => (Self::vec_pop(base)?, Op::PopUnwrap),
            "swap_remove" => (base.as_ref(), Op::SwapRemove),
            _ => return None,
        };
        let id = self.owner(base)?;
        Some((self.owners[id].kind.child()?, id, base, args, op))
    }
}
