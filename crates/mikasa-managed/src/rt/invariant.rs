//! `invariant { .. }`: evaluated here on every write, so a value reached through an
//! untyped reference is checked like any other.
use super::{as_int, boolean, fail, is_float, rt, want_float, FALSE, NULL, TRUE, V};
use mikasa_syntax::expr::{BinOp, Expr, ExprKind, Literal, UnOp};

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Scalar {
    Bool(bool),
    Int(i64),
    Float(f64),
}

fn scalar(v: V, class: &str) -> Scalar {
    if v == TRUE || v == FALSE {
        Scalar::Bool(v == TRUE)
    } else if let Some(i) = as_int(v) {
        Scalar::Int(i)
    } else if is_float(v) {
        Scalar::Float(want_float(v))
    } else {
        fail(format!(
            "type invariant failed for {class}: a field is not a scalar"
        ))
    }
}

fn eval(e: &Expr, class: u32, values: &[V]) -> Scalar {
    use Scalar::{Bool, Float, Int};
    let info = &rt().meta.classes[class as usize];
    let bad = || -> ! { fail(format!("type invariant failed for {}", info.name)) };
    match &e.kind {
        ExprKind::Literal(Literal::Int(i)) => Int(*i),
        ExprKind::Literal(Literal::Float(f)) => Float(*f),
        ExprKind::Literal(Literal::Bool(b)) => Bool(*b),
        ExprKind::Ident(n) => match info.fields.iter().position(|f| f == n) {
            Some(i) => scalar(values[i], &info.name),
            None => bad(),
        },
        ExprKind::Unary { op, expr } => match (op, eval(expr, class, values)) {
            (UnOp::Not, Bool(b)) => Bool(!b),
            (UnOp::Neg, Int(i)) => Int(i.checked_neg().unwrap_or_else(|| bad())),
            (UnOp::Neg, Float(f)) => Float(-f),
            _ => bad(),
        },
        ExprKind::Binary {
            op,
            lhs: left,
            rhs: right,
        } => {
            let x = eval(left, class, values);
            // `&&` and `||` leave the right side alone once the answer is known.
            match (op, x) {
                (BinOp::And, Bool(false)) => return Bool(false),
                (BinOp::Or, Bool(true)) => return Bool(true),
                (BinOp::And | BinOp::Or, Bool(_)) => return eval(right, class, values),
                _ => {}
            }
            let y = eval(right, class, values);
            let whole = |r: Option<i64>| Int(r.unwrap_or_else(|| bad()));
            match (op, x, y) {
                (BinOp::Eq, x, y) => Bool(x == y),
                (BinOp::Ne, x, y) => Bool(x != y),
                (BinOp::Lt, x, y) => Bool(x < y),
                (BinOp::Le, x, y) => Bool(x <= y),
                (BinOp::Gt, x, y) => Bool(x > y),
                (BinOp::Ge, x, y) => Bool(x >= y),
                (BinOp::Add, Int(a), Int(b)) => whole(a.checked_add(b)),
                (BinOp::Sub, Int(a), Int(b)) => whole(a.checked_sub(b)),
                (BinOp::Mul, Int(a), Int(b)) => whole(a.checked_mul(b)),
                (BinOp::Div, Int(a), Int(b)) => whole(a.checked_div(b)),
                (BinOp::Rem, Int(a), Int(b)) => whole(a.checked_rem(b)),
                (BinOp::Add, Float(a), Float(b)) => Float(a + b),
                (BinOp::Sub, Float(a), Float(b)) => Float(a - b),
                (BinOp::Mul, Float(a), Float(b)) => Float(a * b),
                (BinOp::Div, Float(a), Float(b)) => Float(a / b),
                _ => bad(),
            }
        }
        _ => bad(),
    }
}

/// Whether `values` satisfy every rule of the class.
pub fn holds(class: u32, values: &[V]) -> bool {
    if cfg!(feature = "bare") {
        return true;
    }
    rt().meta.classes[class as usize]
        .rules
        .iter()
        .all(|r| eval(r, class, values) == Scalar::Bool(true))
}

/// Writes a field and undoes the write when a rule no longer holds. A record is
/// checked once it has every field, which is the end of its construction.
pub fn write(class: u32, values: &mut [V], at: usize, v: V) -> bool {
    let sealed = !values.contains(&NULL);
    let old = std::mem::replace(&mut values[at], v);
    if (sealed || !values.contains(&NULL)) && !holds(class, values) {
        values[at] = old;
        return false;
    }
    true
}

/// `set_<field>` and `try_set_<field>` of an invariant struct.
pub fn setter(class: u32, values: &mut [V], method: &str, args: &[V]) -> Option<V> {
    let info = &rt().meta.classes[class as usize];
    let (field, tried) = match method.strip_prefix("try_set_") {
        Some(f) => (f, true),
        None => (method.strip_prefix("set_")?, false),
    };
    let at = info.fields.iter().position(|f| f == field)?;
    if info.rules.is_empty() || args.len() != 1 {
        return None;
    }
    let done = write(class, values, at, args[0]);
    Some(if tried {
        boolean(done)
    } else if done {
        NULL
    } else {
        fail(format!("type invariant failed for {}", info.name))
    })
}
