//! Private collection operations shared by AOT and JIT. The source ownership
//! pass recognizes vector syntax and inserts these names only after checking
//! type, moves and destruction. An opaque vector is never a plain integer.

use super::Scalar;

pub(crate) mod host;
pub(crate) mod pair;

pub(crate) const PAGE_BYTES: u32 = 4096;
pub(crate) const MAX_VECTOR_BYTES: u32 = 8 * 1024 * 1024;
pub(crate) const MAX_HEAP_BYTES: u32 = 64 * 1024 * 1024;
pub(crate) const HEADER_BYTES: u32 = 16;
pub(crate) const ELEMENT_BYTES: u32 = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum VecOp {
    NewInt,
    NewBool,
    Len,
    IsEmpty,
    Push,
    Get,
    Set,
    Pop,
    PopUnwrap,
    Drop,
    Clear,
    Truncate,
    SwapRemove,
}

impl VecOp {
    pub(crate) const ALL: [Self; 13] = [
        Self::NewInt,
        Self::NewBool,
        Self::Len,
        Self::IsEmpty,
        Self::Push,
        Self::Get,
        Self::Set,
        Self::Pop,
        Self::PopUnwrap,
        Self::Drop,
        Self::Clear,
        Self::Truncate,
        Self::SwapRemove,
    ];

    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "__astra_vec_int_new" => Self::NewInt,
            "__astra_vec_bool_new" => Self::NewBool,
            "__astra_vec_len" => Self::Len,
            "__astra_vec_is_empty" => Self::IsEmpty,
            "__astra_vec_push" => Self::Push,
            "__astra_vec_get" => Self::Get,
            "__astra_vec_set" => Self::Set,
            "__astra_vec_pop" => Self::Pop,
            "__astra_vec_pop_unwrap" => Self::PopUnwrap,
            "__astra_vec_drop" => Self::Drop,
            "__astra_vec_clear" => Self::Clear,
            "__astra_vec_truncate" => Self::Truncate,
            "__astra_vec_swap_remove" => Self::SwapRemove,
            _ => return None,
        })
    }

    pub(crate) fn arity(self) -> usize {
        match self {
            Self::NewInt | Self::NewBool => 0,
            Self::Push | Self::Get | Self::Truncate | Self::SwapRemove => 2,
            Self::Set => 3,
            _ => 1,
        }
    }

    /// The first argument is the opaque receiver. Resolve the other parameter
    /// types and result from its invariant element type; neither backend
    /// ever treats a user's int as an address or as a vector identifier.
    pub(crate) fn signature(
        self,
        receiver: Option<Scalar>,
    ) -> Result<(Scalar, Option<Scalar>, Option<Scalar>), String> {
        use Scalar::{Bool, Int, Unit, VecBool, VecInt};
        if self == Self::NewInt {
            return Ok((VecInt, None, None));
        }
        if self == Self::NewBool {
            return Ok((VecBool, None, None));
        }
        let (vector, element) = match receiver {
            Some(VecInt) => (VecInt, Int),
            Some(VecBool) => (VecBool, Bool),
            _ => return Err("vector operation requires an owned Vec<int> or Vec<bool>".into()),
        };
        Ok(match self {
            Self::Len => (Int, None, None),
            Self::IsEmpty => (Bool, None, None),
            Self::Push => (vector, Some(element), None),
            Self::Get | Self::SwapRemove => (element, Some(Int), None),
            Self::Set => (Unit, Some(Int), Some(element)),
            Self::Pop | Self::Drop | Self::Clear => (Unit, None, None),
            Self::Truncate => (Unit, Some(Int), None),
            Self::PopUnwrap => (element, None, None),
            Self::NewInt | Self::NewBool => unreachable!("handled vector constructors"),
        })
    }
}
