//! Exact IEEE conversions used by the checked math wrappers.
use super::Scalar;
#[derive(Clone, Copy, Debug)]
pub(crate) enum Op {
    To64,
    From64,
    To32,
    From32,
}
impl Op {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "native_math_to_bits64" => Self::To64,
            "native_math_from_bits64" => Self::From64,
            "native_math_to_bits32" => Self::To32,
            "native_math_from_bits32" => Self::From32,
            _ => return None,
        })
    }
    pub(crate) fn signature(self, jit: bool) -> (Scalar, Scalar) {
        use Scalar::{Float32, Int, JitFloat};
        let narrow = if jit { JitFloat } else { Float32 };
        match self {
            Self::To64 => (JitFloat, Int),
            Self::From64 => (Int, JitFloat),
            Self::To32 => (narrow, Int),
            Self::From32 => (Int, narrow),
        }
    }
    pub(crate) fn vm(self, v: &crate::value::Value) -> Result<crate::value::Value, String> {
        use crate::value::Value::{Float, Int};
        match (self, v) {
            (Self::To64, Float(x)) => Ok(Int(x.to_bits() as i64)),
            (Self::From64, Int(x)) => Ok(Float(f64::from_bits(*x as u64))),
            (Self::To32, Float(x)) => Ok(Int(i64::from((*x as f32).to_bits()))),
            (Self::From32, Int(x)) => Ok(Float(f64::from(f32::from_bits(*x as u32)))),
            _ => Err("math bit conversion requires the declared scalar type".into()),
        }
    }
}
