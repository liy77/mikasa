//! What the compiler and the runtime agree on.

use serde::{Deserialize, Serialize};

pub type V = u64;

pub const NULL: V = 0;
pub const FALSE: V = 2;
pub const TRUE: V = 4;
pub const UNINIT: V = 6;

pub const MAGIC: &[u8; 8] = b"MKMNGD01";

#[inline]
pub fn small(i: i64) -> Option<V> {
    if (-(1i64 << 62)..(1i64 << 62)).contains(&i) {
        Some(((i << 1) | 1) as u64)
    } else {
        None
    }
}

#[inline]
pub fn is_small(v: V) -> bool {
    v & 1 == 1
}

#[inline]
pub fn unsmall(v: V) -> i64 {
    (v as i64) >> 1
}

#[inline]
pub fn is_ptr(v: V) -> bool {
    v > 8 && v & 7 == 0
}

#[inline]
pub fn boolean(b: bool) -> V {
    if b {
        TRUE
    } else {
        FALSE
    }
}

/// Runtime operations called by generated code: `dispatch(op, a, b, c)`.
pub mod op {
    pub const ADD: u64 = 1;
    pub const SUB: u64 = 2;
    pub const MUL: u64 = 3;
    pub const DIV: u64 = 4;
    pub const REM: u64 = 5;
    pub const EQ: u64 = 6;
    pub const NE: u64 = 7;
    pub const LT: u64 = 8;
    pub const LE: u64 = 9;
    pub const GT: u64 = 10;
    pub const GE: u64 = 11;
    pub const BAND: u64 = 12;
    pub const BOR: u64 = 13;
    pub const BXOR: u64 = 14;
    pub const SHL: u64 = 15;
    pub const SHR: u64 = 16;
    pub const NEG: u64 = 17;
    pub const NOT: u64 = 18;
    pub const TRUTH: u64 = 19;
    pub const INDEX: u64 = 20;
    pub const SET_INDEX: u64 = 21;
    pub const SLICE: u64 = 22;
    pub const SLICE_INCL: u64 = 23;
    pub const FIELD: u64 = 24; // obj, name id
    pub const SET_FIELD: u64 = 25; // obj, name id, value
    pub const LIST: u64 = 26; // argv, argc
    pub const TUPLE: u64 = 27;
    pub const OBJECT: u64 = 28; // argv pairs, argc
    pub const RECORD: u64 = 29; // class id
    pub const VARIANT: u64 = 30; // variant id, argv, argc
    pub const IS_VARIANT: u64 = 31; // value, variant id
    pub const PAYLOAD: u64 = 32; // value, index
    pub const CLOSURE: u64 = 33; // fn offset, argv, argc
    pub const CELL: u64 = 34;
    pub const CELL_GET: u64 = 35;
    pub const CELL_SET: u64 = 36;
    pub const CAPTURE: u64 = 37; // env, index
    pub const CALL: u64 = 38; // callee, argv, argc
    pub const METHOD: u64 = 39; // method id, argv (receiver first), argc
    pub const BUILTIN: u64 = 40; // builtin id, argv, argc
    pub const CONCAT: u64 = 41; // argv, argc
    pub const FORMAT: u64 = 42; // argv, argc
    pub const ERR: u64 = 43;
    /// `Ok(v)` is `v` itself, except around another result, which it has to box.
    pub const OK: u64 = 73;
    pub const OK_VALUE: u64 = 74;
    pub const IS_ERR: u64 = 44;
    pub const ERR_VALUE: u64 = 45;
    pub const ITER: u64 = 46;
    pub const ITER_NEXT: u64 = 47;
    pub const ITER_DONE: u64 = 48;
    pub const CAST_INT: u64 = 49;
    pub const CAST_FLOAT: u64 = 50;
    pub const FAIL: u64 = 51; // message
    pub const NO_MATCH: u64 = 52;
    pub const SAFEPOINT: u64 = 53;
    pub const IS_RECORD: u64 = 54; // value, class id
    pub const LEN_IS: u64 = 55;
    pub const ARITY: u64 = 56;
    pub const CLONE: u64 = 57;
    pub const RANGE: u64 = 58;
    pub const RANGE_INCL: u64 = 59;
    pub const STR_APPEND: u64 = 60;
    pub const IS_NONE: u64 = 61;
    pub const TUPLE_GET: u64 = 62;
    pub const TEST_BEGIN: u64 = 63;
    pub const TEST_END: u64 = 64;
    pub const CONTRACT: u64 = 65;
    pub const DEREF: u64 = 66;
    pub const SET_DEREF: u64 = 67;
    pub const RELEASE: u64 = 68;
    pub const DEFAULT: u64 = 69;
    pub const UNBOX: u64 = 70; // value, kernel type
    pub const BOX: u64 = 71; // raw bits, kernel type
    pub const MATH: u64 = 72; // function, a bits, b bits
}

/// Scalar types of `#[kernel]` functions.
pub mod kernel {
    pub const INT: u64 = 0;
    pub const FLOAT: u64 = 1;
    pub const BOOL: u64 = 2;
    pub const MATH: &[&str] = &[
        "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "ln", "log2", "log10", "pow",
        "hypot", "floor", "ceil", "round", "trunc", "rem",
    ];
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Const {
    Str(String),
    Int(i64),
    Float(f64),
    Variant(u32),
    Func(u32),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ClassInfo {
    pub name: String,
    pub fields: Vec<String>,
    pub defaults: Vec<Default>,
    /// The predicates of an `invariant` block.
    // The bare runtime runs no program with rules, and carries no syntax tree.
    #[cfg_attr(feature = "bare", serde(skip))]
    pub rules: Vec<mikasa_syntax::expr::Expr>,
    /// method name id -> function offset
    pub methods: Vec<(u32, u32)>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub enum Default {
    Null,
    Int,
    Float,
    Bool,
    Str,
    List,
    Map,
    Set,
    Bytes,
}

impl Default {
    const ALL: [Default; 9] = [
        Default::Null,
        Default::Int,
        Default::Float,
        Default::Bool,
        Default::Str,
        Default::List,
        Default::Map,
        Default::Set,
        Default::Bytes,
    ];
    pub fn code(self) -> u64 {
        self as u64
    }
    pub fn from_code(c: u64) -> Default {
        Self::ALL.get(c as usize).copied().unwrap_or(Default::Null)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VariantInfo {
    pub owner: String,
    pub name: String,
    pub arity: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Meta {
    pub consts: Vec<Const>,
    pub names: Vec<String>,
    pub builtins: Vec<String>,
    pub classes: Vec<ClassInfo>,
    pub variants: Vec<VariantInfo>,
    pub globals: u32,
    pub entry: u32,
    pub funcs: Vec<(u32, String)>,
    pub tests: bool,
}

pub fn pack(stub: &[u8], code: &[u8], meta: &Meta) -> Vec<u8> {
    let meta = serde_json::to_vec(meta).expect("meta");
    let mut out = Vec::with_capacity(stub.len() + code.len() + meta.len() + 32);
    out.extend_from_slice(stub);
    out.extend_from_slice(code);
    out.extend_from_slice(&meta);
    out.extend_from_slice(&(code.len() as u64).to_le_bytes());
    out.extend_from_slice(&(meta.len() as u64).to_le_bytes());
    out.extend_from_slice(MAGIC);
    out
}

pub fn unpack(file: &[u8]) -> Option<(&[u8], Meta)> {
    let n = file.len();
    if n < 24 || &file[n - 8..] != MAGIC {
        return None;
    }
    let code_len = u64::from_le_bytes(file[n - 24..n - 16].try_into().ok()?) as usize;
    let meta_len = u64::from_le_bytes(file[n - 16..n - 8].try_into().ok()?) as usize;
    let meta_at = (n - 24).checked_sub(meta_len)?;
    let code_at = meta_at.checked_sub(code_len)?;
    let meta = serde_json::from_slice(&file[meta_at..n - 24]).ok()?;
    Some((&file[code_at..meta_at], meta))
}
