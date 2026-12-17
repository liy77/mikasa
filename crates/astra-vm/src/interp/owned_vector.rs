//! Checked interpreter adapter for the same bounded heap used by the JIT.
//! Keep its private handle tagged so an untyped scalar operation never
//! treats a vector's generational key as a user-visible integer.

use super::Value;
use crate::native_ir::vector::{host::Heap, VecOp};
use mikasa_syntax::expr::Type;

const HANDLE: &str = "<checked vector handle>";

fn handle(key: i64, kind: &str) -> Value {
    Value::Enum {
        ty: HANDLE.into(),
        variant: kind.into(),
        payload: vec![Value::Int(key)],
    }
}

pub(super) fn is_handle(value: &Value) -> bool {
    matches!(value, Value::Enum { ty, .. } if ty == HANDLE)
}

pub(super) fn matches_element(element: &Type, value: &Value) -> bool {
    matches!(value, Value::Enum { ty, variant, payload }
        if ty == HANDLE
            && matches!(payload.as_slice(), [Value::Int(_)])
            && matches!((element, variant.as_str()), (Type::Int, "int") | (Type::Bool, "bool")))
}

pub(super) fn call(heap: &mut Heap, op: VecOp, args: &[Value]) -> Result<Value, &'static str> {
    if args.len() != op.arity() {
        return Err("invalid checked vector call arity");
    }
    match op {
        VecOp::NewInt => return Ok(handle(0, "int")),
        VecOp::NewBool => return Ok(handle(0, "bool")),
        _ => {}
    }
    let [Value::Enum {
        ty,
        variant,
        payload,
    }, operands @ ..] = args
    else {
        return Err("vector operation requires a checked vector");
    };
    let [Value::Int(id)] = payload.as_slice() else {
        return Err("invalid vector handle payload");
    };
    if ty != HANDLE || !matches!(variant.as_str(), "int" | "bool") {
        return Err("invalid vector handle type");
    }
    let element = |v: &Value| match (variant.as_str(), v) {
        ("int", Value::Int(n)) => Ok(*n),
        ("bool", Value::Bool(b)) => Ok(i64::from(*b)),
        _ => Err("vector element has the wrong type"),
    };
    let index = |v: &Value| match v {
        Value::Int(n) => Ok(*n),
        _ => Err("vector index must be an integer"),
    };
    let (a, b) = match (op, operands) {
        (VecOp::Push, [v]) => (element(v)?, 0),
        (VecOp::Get | VecOp::Truncate | VecOp::SwapRemove, [i]) => (index(i)?, 0),
        (VecOp::Set, [i, v]) => (index(i)?, element(v)?),
        _ => (0, 0),
    };
    let result = heap.run(op as i32, *id, a, b)?;
    Ok(match op {
        VecOp::Push => handle(result, variant),
        VecOp::Len => Value::Int(result),
        VecOp::IsEmpty => Value::Bool(result != 0),
        VecOp::Get | VecOp::PopUnwrap | VecOp::SwapRemove if variant == "bool" => {
            Value::Bool(result != 0)
        }
        VecOp::Get | VecOp::PopUnwrap | VecOp::SwapRemove => Value::Int(result),
        _ => Value::Unit,
    })
}
