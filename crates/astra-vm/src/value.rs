//! Runtime values of the Astra VM.

use crate::env::Env;
pub use crate::stdlib_data::json_checked::JsonDocument;
pub use crate::stdlib_pqc::PqcValue;
use mikasa_syntax::expr::Expr;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

/// A closure: parameters, body and the captured environment.
#[derive(Debug)]
pub struct ClosureData {
    pub params: Vec<String>,
    pub body: Expr,
    pub env: Rc<RefCell<Env>>,
    /// The machine code that replaces `body`.
    pub code: Option<usize>,
}

#[derive(Debug, Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    /// Opaque, immutable, checked JSON handle. The legacy JSON helpers retain their previous values.
    JsonDocument(JsonDocument),
    Unit,
    /// Vec/array — mutable and shareable.
    Vec(Rc<RefCell<Vec<Value>>>),
    /// Tuple `(a, b, ...)`.
    Tuple(Vec<Value>),
    /// Struct/class instance: `name` + fields.
    Struct {
        name: String,
        fields: Rc<RefCell<HashMap<String, Value>>>,
    },
    /// Enum, including `Option` (Some/None) and `Result` (Ok/Err):
    /// `ty="Option"`, `variant="Some"`, `payload=[v]`.
    Enum {
        ty: String,
        variant: String,
        payload: Vec<Value>,
    },
    /// `|x| body` — with captured environment.
    Closure(Rc<ClosureData>),
    /// An immutable, opaque runtime handle. Never part of a serialized AST.
    Pqc(PqcValue),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        use Value::*;
        match (self, other) {
            (Int(a), Int(b)) => a == b,
            (Float(a), Float(b)) => a == b,
            (Bool(a), Bool(b)) => a == b,
            (Str(a), Str(b)) => a == b,
            (JsonDocument(a), JsonDocument(b)) => a == b,
            (Unit, Unit) => true,
            (Vec(a), Vec(b)) => *a.borrow() == *b.borrow(),
            (Tuple(a), Tuple(b)) => a == b,
            (
                Struct {
                    name: n1,
                    fields: f1,
                },
                Struct {
                    name: n2,
                    fields: f2,
                },
            ) => n1 == n2 && *f1.borrow() == *f2.borrow(),
            (
                Enum {
                    ty: t1,
                    variant: v1,
                    payload: p1,
                },
                Enum {
                    ty: t2,
                    variant: v2,
                    payload: p2,
                },
            ) => t1 == t2 && v1 == v2 && p1 == p2,
            // Closures and opaque PQC handles never compare equal.
            _ => false,
        }
    }
}

impl Value {
    /// Type name for error messages.
    pub fn type_name(&self) -> String {
        match self {
            Value::Int(_) => "int".into(),
            Value::Float(_) => "float".into(),
            Value::Bool(_) => "bool".into(),
            Value::Str(_) => "str".into(),
            Value::JsonDocument(_) => "JsonDocument".into(),
            Value::Pqc(pqc) => pqc.type_name().into(),
            Value::Unit => "unit".into(),
            Value::Vec(_) => "vec".into(),
            Value::Tuple(_) => "tuple".into(),
            Value::Struct { name, .. } => name.clone(),
            Value::Enum { ty, .. } => ty.clone(),
            Value::Closure(_) => "closure".into(),
        }
    }

    /// Truthiness of a value in boolean context (only `Bool` is valid).
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Construction helpers for `Option`/`Result` (used by stdlib and
    /// `Some`/`None`/`Ok`/`Err`).
    pub fn some(v: Value) -> Value {
        Value::Enum {
            ty: "Option".into(),
            variant: "Some".into(),
            payload: vec![v],
        }
    }
    pub fn none() -> Value {
        Value::Enum {
            ty: "Option".into(),
            variant: "None".into(),
            payload: vec![],
        }
    }
    pub fn ok(v: Value) -> Value {
        Value::Enum {
            ty: "Result".into(),
            variant: "Ok".into(),
            payload: vec![v],
        }
    }
    pub fn err(v: Value) -> Value {
        Value::Enum {
            ty: "Result".into(),
            variant: "Err".into(),
            payload: vec![v],
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_value(f, 0, &mut Vec::new(), false)
    }
}

/// Cycle-safe diagnostic formatting. In particular, strings are visibly
/// quoted/escaped and nested values never reveal an interpreter environment.
pub struct DebugView<'a>(&'a Value);

impl fmt::Display for DebugView<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt_value(f, 0, &mut Vec::new(), true)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompositeId {
    Vec(*const RefCell<Vec<Value>>),
    Struct(*const RefCell<HashMap<String, Value>>),
}

impl Value {
    pub fn debug_view(&self) -> DebugView<'_> {
        DebugView(self)
    }

    // Dynamic containers may contain themselves. The identities below are
    // only compared, never dereferenced. Track the current branch, not a set
    // of all visits: printing the same shared value twice is not a cycle.
    fn fmt_value(
        &self,
        f: &mut fmt::Formatter<'_>,
        depth: usize,
        path: &mut Vec<CompositeId>,
        debug: bool,
    ) -> fmt::Result {
        const MAX_DISPLAY_DEPTH: usize = 96;
        if depth >= MAX_DISPLAY_DEPTH {
            return f.write_str("<depth limit>");
        }
        match self {
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) if debug => write!(f, "{x:?}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Str(s) if debug => write!(f, "{s:?}"),
            Value::Str(s) => write!(f, "{s}"),
            Value::JsonDocument(doc) => write!(f, "{doc}"),
            Value::Pqc(pqc) => write!(f, "{pqc}"),
            Value::Unit => write!(f, "()"),
            Value::Vec(items) => {
                let id = CompositeId::Vec(Rc::as_ptr(items));
                if path.contains(&id) {
                    return f.write_str("<cycle>");
                }
                let Ok(items) = items.try_borrow() else {
                    return f.write_str("<borrowed>");
                };
                path.push(id);
                let result = Self::fmt_sequence(f, "[", "]", &items, depth, path, debug);
                path.pop();
                result
            }
            Value::Tuple(items) => Self::fmt_sequence(f, "(", ")", items, depth, path, debug),
            Value::Struct { name, fields } => {
                let id = CompositeId::Struct(Rc::as_ptr(fields));
                if path.contains(&id) {
                    return f.write_str("<cycle>");
                }
                let Ok(fields) = fields.try_borrow() else {
                    return f.write_str("<borrowed>");
                };
                path.push(id);
                let result = (|| {
                    write!(f, "{name} {{ ")?;
                    let mut entries: Vec<_> = fields.iter().collect();
                    if debug {
                        entries.sort_by_key(|(key, _)| *key);
                    }
                    for (i, (key, value)) in entries.into_iter().enumerate() {
                        if i != 0 {
                            f.write_str(", ")?;
                        }
                        write!(f, "{key}: ")?;
                        value.fmt_value(f, depth + 1, path, debug)?;
                    }
                    f.write_str(" }")
                })();
                path.pop();
                result
            }
            Value::Enum {
                variant, payload, ..
            } => {
                if payload.is_empty() {
                    write!(f, "{variant}")
                } else {
                    f.write_str(variant)?;
                    Self::fmt_sequence(f, "(", ")", payload, depth, path, debug)
                }
            }
            Value::Closure(_) => write!(f, "<closure>"),
        }
    }

    fn fmt_sequence(
        f: &mut fmt::Formatter<'_>,
        open: &str,
        close: &str,
        values: &[Value],
        depth: usize,
        path: &mut Vec<CompositeId>,
        debug: bool,
    ) -> fmt::Result {
        f.write_str(open)?;
        for (i, value) in values.iter().enumerate() {
            if i != 0 {
                f.write_str(", ")?;
            }
            value.fmt_value(f, depth + 1, path, debug)?;
        }
        f.write_str(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_type_name() {
        assert_eq!(Value::Int(42).to_string(), "42");
        assert_eq!(Value::Bool(true).to_string(), "true");
        assert_eq!(Value::Str("oi".into()).to_string(), "oi");
        assert_eq!(Value::Int(1).type_name(), "int");
        assert_eq!(Value::Bool(false).as_bool(), Some(false));
        assert_eq!(Value::Int(1).as_bool(), None);
    }

    #[test]
    fn composite_display() {
        let v = Value::Vec(Rc::new(RefCell::new(vec![Value::Int(1), Value::Int(2)])));
        assert_eq!(v.to_string(), "[1, 2]");
        assert_eq!(
            Value::Tuple(vec![Value::Int(1), Value::Int(2)]).to_string(),
            "(1, 2)"
        );
        assert_eq!(Value::none().to_string(), "None");
        assert_eq!(Value::some(Value::Int(7)).to_string(), "Some(7)");
        assert_eq!(Value::ok(Value::Int(1)).to_string(), "Ok(1)");
    }

    #[test]
    fn debug_view_quotes_strings_and_terminates_on_cycles() {
        let items = Rc::new(RefCell::new(vec![Value::Str("line\n".into())]));
        let v = Value::Vec(Rc::clone(&items));
        items.borrow_mut().push(v.clone());
        assert_eq!(v.debug_view().to_string(), r#"["line\n", <cycle>]"#);
        items.borrow_mut().truncate(1);
    }

    #[test]
    fn display_terminates_on_cycles_and_preserves_shared_values() {
        let items = Rc::new(RefCell::new(vec![Value::Int(42)]));
        let v = Value::Vec(Rc::clone(&items));
        assert_eq!(
            Value::Tuple(vec![v.clone(), v.clone()]).to_string(),
            "([42], [42])"
        );
        let fields = Rc::new(RefCell::new(HashMap::from([("node".into(), v.clone())])));
        let structure = Value::Struct {
            name: "Node".into(),
            fields,
        };
        items.borrow_mut().push(Value::some(structure));
        assert_eq!(v.to_string(), "[42, Some(Node { node: <cycle> })]");
        items.borrow_mut().truncate(1);
    }

    #[test]
    fn display_terminates_on_very_deep_values() {
        let deep = (0..200).fold(Value::Int(42), |v, _| Value::Tuple(vec![v]));
        assert!(deep.to_string().contains("<depth limit>"));
    }
}
