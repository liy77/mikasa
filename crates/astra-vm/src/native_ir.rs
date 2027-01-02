//! Shared native-scalar program layout after contract/loan checking.
//!
//! Both machine backends use the same dense function IDs, one-word ABI types,
//! import policy and entry validation. The JIT additionally lowers bodies
//! to a checked representation: no emitter is needed to establish types,
//! lexical places or branch legality. AOT retains its fast single-pass
//! body emitter, which also checks its physical frame/target limits.
//! Ownership normalization is responsible for transfers and cleanup. A vector
//! crosses an internal ABI boundary as an opaque owner, never as an integer.
#![forbid(unsafe_code)]

use mikasa_syntax::{
    expr::{AssignOp, BinOp, Block, Stmt, Type},
    program::{ImportKind, Item, Param, Program},
};
use std::collections::HashMap;

pub(crate) mod math_bits;
pub(crate) mod service;
#[cfg_attr(not(feature = "jit"), allow(dead_code))]
pub(crate) mod typed;
pub(crate) mod vector;

pub(crate) const MAP_MAX_ENTRIES: i64 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Scalar {
    Int,
    Bool,
    Str,
    Unit,
    VecInt,
    VecBool,
    VecVecInt,
    VecVecBool,
    /// Opaque, invocation-owned pointer-free handle; produced only for JIT checked bindings.
    JitJsonDocument,
    /// Immutable, invocation-owned list returned by json::object_keys.
    JitJsonKeys,
    /// Immutable, invocation-owned list returned by fs::list_sorted.
    JitNameList,
    /// IEEE f64 bits transported in the JIT's one-word ABI.
    JitFloat,
    /// IEEE binary32 bits, zero extended into the AOT one-word ABI.
    Float32,
    /// Immutable rows and row views, only admitted to the typed JIT.
    JitCsvRows,
    JitCsvRow,
}

impl Scalar {
    pub(crate) fn from_ast(ty: &Type) -> Result<Self, String> {
        match ty {
            Type::Int => Ok(Self::Int),
            Type::Float => Ok(Self::JitFloat),
            Type::Float32 => Ok(Self::Float32),
            Type::Bool => Ok(Self::Bool),
            Type::Str => Ok(Self::Str),
            Type::Unit => Ok(Self::Unit),
            Type::Vec(t) if **t == Type::Int => Ok(Self::VecInt),
            Type::Vec(t) if **t == Type::Bool => Ok(Self::VecBool),
            Type::Vec(t) if matches!(&**t, Type::Vec(child) if **child == Type::Int) => {
                Ok(Self::VecVecInt)
            }
            Type::Vec(t) if matches!(&**t, Type::Vec(child) if **child == Type::Bool) => {
                Ok(Self::VecVecBool)
            }
            _ => Err(format!("type {ty:?} is unsupported by the native backend")),
        }
    }

    pub(crate) fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::JitFloat)
    }

    pub(crate) fn is_vec(self) -> bool {
        matches!(
            self,
            Self::VecInt | Self::VecBool | Self::VecVecInt | Self::VecVecBool
        )
    }

    pub(crate) fn debug_name(self) -> Result<&'static str, String> {
        match self {
            Self::Int => Ok("int"),
            Self::Bool => Ok("bool"),
            Self::Str => Ok("str"),
            Self::Unit => Ok("unit"),
            Self::JitFloat => Ok("float"),
            Self::Float32 => Ok("f32"),
            _ => Err("native/JIT dbg supports only scalar values; inspect elements or encode the collection first".into()),
        }
    }

    pub(crate) fn expect(self, required: Self, context: &str) -> Result<(), String> {
        if self == required {
            Ok(())
        } else {
            Err(format!("{context} requires {required:?}, got {self:?}"))
        }
    }
}

/// Source order is stable, including when a call refers to a later definition.
#[derive(Clone, Copy)]
pub(crate) struct FunctionId(pub(crate) usize);

pub(crate) struct Definition<'ast> {
    pub(crate) name: &'ast str,
    pub(crate) params: &'ast [Param],
    pub(crate) body: &'ast Block,
    pub(crate) arg_start: usize,
    pub(crate) result: Scalar,
}

const NOTHING_TO_RUN: &str = "no main function or top-level statements";

pub(crate) struct Layout<'ast> {
    pub(crate) functions: Vec<Definition<'ast>>,
    pub(crate) arg_types: Vec<Scalar>,
    pub(crate) top: Vec<&'ast Stmt>,
    pub(crate) main: Option<FunctionId>,
    symbols: HashMap<&'ast str, FunctionId>,
    source: &'ast str,
    // Compute source-token correspondence only for programs that use dbg.
    debug_locations: std::cell::OnceCell<crate::debug_location::DebugLocations>,
    jit: bool,
}

impl<'ast> Layout<'ast> {
    /// Input must have passed native contract checking/loan normalization.
    pub(crate) fn new(program: &'ast Program) -> Result<Self, String> {
        Self::new_backend(program, false)
    }

    /// A program of functions only, which needs no `main`.
    pub(crate) fn library(program: &'ast Program) -> Result<Self, String> {
        let mut with_main = Self::new_backend(program, false);
        if with_main.as_ref().is_err_and(|e| e == NOTHING_TO_RUN) {
            with_main = Self::new_backend(program, true);
        }
        with_main
    }

    #[cfg(feature = "jit")]
    pub(crate) fn new_jit(program: &'ast Program) -> Result<Self, String> {
        Self::new_backend(program, true)
    }

    pub(crate) fn debug_site(&self, span: mikasa_syntax::ast::Span) -> String {
        self.debug_locations
            .get_or_init(|| crate::debug_location::DebugLocations::from_source(self.source))
            .site(span)
    }

    pub(crate) fn is_jit(&self) -> bool {
        self.jit
    }

    pub(crate) fn value_type(&self, ty: &Type) -> Result<Scalar, String> {
        Self::value_type_on(ty, self.jit)
    }

    fn value_type_on(ty: &Type, jit: bool) -> Result<Scalar, String> {
        if jit && matches!(ty, Type::Float | Type::Float32) {
            Ok(Scalar::JitFloat)
        } else {
            Scalar::from_ast(ty)
        }
    }

    pub(crate) fn new_backend(program: &'ast Program, jit: bool) -> Result<Self, String> {
        let convert = |name: &str, ty: &Type| {
            if jit && typed::TextOp::named(name).is_some() {
                if let Type::Named(marker, args) = ty {
                    if args.is_empty() {
                        match marker.as_str() {
                            "\0jit-json-document" => return Ok(Scalar::JitJsonDocument),
                            "\0jit-json-keys" => return Ok(Scalar::JitJsonKeys),
                            "\0jit-fs-names" => return Ok(Scalar::JitNameList),
                            "\0jit-csv-rows" => return Ok(Scalar::JitCsvRows),
                            _ => {}
                        }
                    }
                }
            }
            Self::value_type_on(ty, jit)
        };
        let mut layout = Self {
            functions: Vec::new(),
            arg_types: Vec::new(),
            top: Vec::new(),
            main: None,
            symbols: HashMap::new(),
            source: &program.source,
            debug_locations: std::cell::OnceCell::new(),
            jit,
        };
        for item in &program.items {
            match item {
                Item::Function {
                    name,
                    params,
                    return_type,
                    is_unsafe,
                    body,
                    ..
                } => {
                    if *is_unsafe {
                        return Err(format!("unsafe function `{name}` is forbidden"));
                    }
                    if Output::named(name).is_some()
                        || name == "dbg"
                        || crate::native::StreamOp::named(name).is_some()
                        || service::Op::named(name).is_some()
                        || math_bits::Op::named(name).is_some()
                        || vector::VecOp::named(name).is_some()
                    {
                        return Err(format!("cannot shadow built-in `{name}`"));
                    }
                    let id = FunctionId(layout.functions.len());
                    if layout.symbols.insert(name, id).is_some() {
                        return Err(format!("duplicate function `{name}`"));
                    }
                    let arg_start = layout.arg_types.len();
                    for param in params {
                        let ty = param
                            .ty
                            .as_ref()
                            .ok_or_else(|| format!("parameter `{}` needs a type", param.name))?;
                        layout.arg_types.push(convert(name, ty)?);
                    }
                    let result = return_type
                        .as_ref()
                        .map(|ty| convert(name, ty))
                        .transpose()?
                        .unwrap_or(Scalar::Unit);
                    layout.functions.push(Definition {
                        name,
                        params,
                        body,
                        arg_start,
                        result,
                    });
                }
                Item::Stmt(statement) => layout.top.push(statement),
                Item::Import { .. } | Item::Test { .. } => {}
                _ => {
                    return Err(
                        "only functions and statements are supported by the native backend".into(),
                    )
                }
            }
        }
        for item in &program.items {
            if let Item::Import { path, kind, .. } = item {
                if let ImportKind::Items(names) = kind {
                    if !names.is_empty() && names.iter().all(|name| layout.get(name).is_some()) {
                        continue;
                    }
                }
                return Err(format!(
                    "native import `{path}` was not resolved to local functions"
                ));
            }
        }
        layout.main = layout.get("main");
        if let Some(main) = layout.main {
            if !layout.functions[main.0].params.is_empty() {
                return Err("native main must take no arguments".into());
            }
            if layout.functions[main.0].result.is_vec() {
                return Err("native main cannot return an owned vector".into());
            }
        } else if layout.top.is_empty() && !jit {
            return Err(NOTHING_TO_RUN.into());
        }
        Ok(layout)
    }

    pub(crate) fn get(&self, name: &str) -> Option<FunctionId> {
        self.symbols.get(name).copied()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Output {
    pub(crate) stderr: bool,
    pub(crate) newline: bool,
}

impl Output {
    pub(crate) fn named(name: &str) -> Option<Self> {
        let (stderr, newline) = match name {
            "print" => (false, false),
            "println" => (false, true),
            "eprint" => (true, false),
            "eprintln" => (true, true),
            _ => return None,
        };
        Some(Self { stderr, newline })
    }
}

/// `&`, `|` and `^` take two booleans as well as two integers.
pub(crate) fn takes_booleans(op: BinOp) -> bool {
    matches!(op, BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor)
}

pub(crate) fn compound(op: AssignOp) -> Option<mikasa_syntax::expr::BinOp> {
    Some(match op {
        AssignOp::Plain => return None,
        AssignOp::Add => BinOp::Add,
        AssignOp::Sub => BinOp::Sub,
        AssignOp::Mul => BinOp::Mul,
        AssignOp::Div => BinOp::Div,
        AssignOp::Rem => BinOp::Rem,
        AssignOp::BitAnd => BinOp::BitAnd,
        AssignOp::BitOr => BinOp::BitOr,
        AssignOp::BitXor => BinOp::BitXor,
        AssignOp::Shl => BinOp::Shl,
        AssignOp::Shr => BinOp::Shr,
    })
}

/// Shared output formatting. Each Slot consumes one already-evaluated
/// argument, including format specs. Escaped braces remain literal.
pub(crate) enum FormatPart<'a> {
    Text(&'a str),
    Slot,
}

pub(crate) fn each_format_piece(template: &str, mut emit: impl FnMut(FormatPart<'_>)) {
    let mut text = String::new();
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' | '}' if chars.peek() == Some(&ch) => {
                chars.next();
                text.push(ch);
            }
            '{' => {
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                }
                if !text.is_empty() {
                    emit(FormatPart::Text(&text));
                    text.clear();
                }
                emit(FormatPart::Slot);
            }
            _ => text.push(ch),
        }
    }
    if !text.is_empty() {
        emit(FormatPart::Text(&text));
    }
}

// Some((_, None)) is a checked arithmetic trap, not an unsupported operator.
pub(crate) fn fold_integers(op: BinOp, a: i64, b: i64) -> Option<(Scalar, Option<i64>)> {
    use BinOp::*;
    let value = match op {
        Add => a.checked_add(b),
        Sub => a.checked_sub(b),
        Mul => a.checked_mul(b),
        Div => a.checked_div(b),
        Rem => a.checked_rem(b),
        BitAnd => Some(a & b),
        BitOr => Some(a | b),
        BitXor => Some(a ^ b),
        Shl => mikasa_syntax::expr::shift(b).map(|by| a << by),
        Shr => mikasa_syntax::expr::shift(b).map(|by| a >> by),
        _ => {
            let value = match op {
                Eq => a == b,
                Ne => a != b,
                Gt => a > b,
                Ge => a >= b,
                Lt => a < b,
                Le => a <= b,
                _ => return None,
            };
            return Some((Scalar::Bool, Some(i64::from(value))));
        }
    };
    Some((Scalar::Int, value))
}

pub(crate) fn is_float_method(name: &str) -> bool {
    matches!(
        name,
        "abs"
            | "sqrt"
            | "recip"
            | "floor"
            | "ceil"
            | "round"
            | "trunc"
            | "is_nan"
            | "is_infinite"
            | "is_finite"
            | "sin"
            | "cos"
            | "atan"
            | "log2"
            | "ln"
            | "log10"
            | "exp2"
            | "exp"
    )
}
