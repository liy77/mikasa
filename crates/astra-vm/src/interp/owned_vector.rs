//! Checked interpreter adapter for the same bounded heap used by the JIT.
//! Keep both vector levels and their element types tagged. A generational key
//! can never be supplied by an untyped or ordinary scalar operation.

use super::Value;
use crate::native_ir::{
    vector::{host::Heap, VecOp},
    Scalar,
};
use mikasa_syntax::expr::Type;

const HANDLE: &str = "<checked vector handle>";

fn name(ty: Scalar) -> Option<&'static str> {
    Some(match ty {
        Scalar::VecInt => "int",
        Scalar::VecBool => "bool",
        Scalar::VecVecInt => "vec_int",
        Scalar::VecVecBool => "vec_bool",
        _ => return None,
    })
}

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

fn tagged(value: &Value) -> Option<(Scalar, i64)> {
    let Value::Enum {
        ty,
        variant,
        payload,
    } = value
    else {
        return None;
    };
    if ty != HANDLE {
        return None;
    }
    let [Value::Int(id)] = payload.as_slice() else {
        return None;
    };
    let kind = match variant.as_str() {
        "int" => Scalar::VecInt,
        "bool" => Scalar::VecBool,
        "vec_int" => Scalar::VecVecInt,
        "vec_bool" => Scalar::VecVecBool,
        _ => return None,
    };
    Some((kind, *id))
}

pub(super) fn matches_element(element: &Type, value: &Value) -> bool {
    let Some((ty, _)) = tagged(value) else {
        return false;
    };
    match (element, ty) {
        (Type::Int, Scalar::VecInt) | (Type::Bool, Scalar::VecBool) => true,
        (Type::Vec(t), Scalar::VecVecInt) => **t == Type::Int,
        (Type::Vec(t), Scalar::VecVecBool) => **t == Type::Bool,
        _ => false,
    }
}

fn operand(value: &Value, ty: Scalar, error: &'static str) -> Result<i64, &'static str> {
    match (ty, value) {
        (Scalar::Int, Value::Int(n)) => Ok(*n),
        (Scalar::Bool, Value::Bool(b)) => Ok(i64::from(*b)),
        (ty, _) if ty.is_vec() => tagged(value)
            .filter(|(actual, _)| *actual == ty)
            .map(|(_, key)| key)
            .ok_or(error),
        _ => Err(error),
    }
}

pub(super) fn call(heap: &mut Heap, op: VecOp, args: &[Value]) -> Result<Value, &'static str> {
    if args.len() != op.arity() {
        return Err("invalid checked vector call arity");
    }
    let Some((receiver, args)) = args.split_first() else {
        let (result, _, _) = op
            .signature(None)
            .map_err(|_| "invalid vector constructor")?;
        return Ok(handle(
            0,
            name(result).ok_or("invalid vector constructor result")?,
        ));
    };
    let (ty, id) = tagged(receiver).ok_or("vector operation requires a checked vector")?;
    let (result, a, b) = op
        .signature(Some(ty))
        .map_err(|_| "invalid checked vector operation")?;
    const INDEX: &str = "vector index must be an integer";
    const ELEMENT: &str = "vector element has the wrong type";
    let a_error = if matches!(op, VecOp::Push | VecOp::NestedPush) {
        ELEMENT
    } else {
        INDEX
    };
    let b_error = if op == VecOp::ChildGet {
        INDEX
    } else {
        ELEMENT
    };
    let a = a
        .zip(args.first())
        .map_or(Ok(0), |(ty, value)| operand(value, ty, a_error))?;
    let b = b
        .zip(args.get(1))
        .map_or(Ok(0), |(ty, value)| operand(value, ty, b_error))?;
    let word = heap.run(op as i32, id, a, b)?;
    Ok(match result {
        Scalar::Int => Value::Int(word),
        Scalar::Bool => Value::Bool(word != 0),
        Scalar::Unit => Value::Unit,
        ty => handle(word, name(ty).ok_or("invalid vector result type")?),
    })
}
