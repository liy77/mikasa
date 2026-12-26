//! Private collection operations shared by AOT and JIT. The source ownership
//! pass recognizes vector syntax and inserts these names only after checking
//! type, moves and destruction. An opaque vector is never a plain integer.

use super::Scalar;

pub(crate) mod host;
pub(crate) mod pair;

pub(crate) const PAGE_BYTES: u32 = 4096;
pub(crate) const MAX_VECTOR_BYTES: u32 = 256 * 1024 * 1024;
pub(crate) const MAX_HEAP_BYTES: u32 = 768 * 1024 * 1024;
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
    NewVecInt,
    NewVecBool,
    NestedPush,
    ChildGet,
    ChildLen,
    NestedSet,
    NestedPop,
    NestedTake,
    NestedSwap,
    NestedClear,
    NestedTruncate,
    NestedDrop,
}

impl VecOp {
    pub(crate) const ALL: [Self; 25] = [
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
        Self::NewVecInt,
        Self::NewVecBool,
        Self::NestedPush,
        Self::ChildGet,
        Self::ChildLen,
        Self::NestedSet,
        Self::NestedPop,
        Self::NestedTake,
        Self::NestedSwap,
        Self::NestedClear,
        Self::NestedTruncate,
        Self::NestedDrop,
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
            "__astra_vec_nested_int_new" => Self::NewVecInt,
            "__astra_vec_nested_bool_new" => Self::NewVecBool,
            "__astra_vec_nested_push" => Self::NestedPush,
            "__astra_vec_child_get" => Self::ChildGet,
            "__astra_vec_child_len" => Self::ChildLen,
            "__astra_vec_nested_set" => Self::NestedSet,
            "__astra_vec_nested_pop" => Self::NestedPop,
            "__astra_vec_nested_take" => Self::NestedTake,
            "__astra_vec_nested_swap" => Self::NestedSwap,
            "__astra_vec_nested_clear" => Self::NestedClear,
            "__astra_vec_nested_truncate" => Self::NestedTruncate,
            "__astra_vec_nested_drop" => Self::NestedDrop,
            _ => return None,
        })
    }

    pub(crate) fn arity(self) -> usize {
        match self {
            Self::NewInt | Self::NewBool | Self::NewVecInt | Self::NewVecBool => 0,
            Self::Push
            | Self::Get
            | Self::Truncate
            | Self::SwapRemove
            | Self::NestedPush
            | Self::ChildLen
            | Self::NestedSwap
            | Self::NestedTruncate => 2,
            Self::Set | Self::NestedSet | Self::ChildGet => 3,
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
        use Scalar::{Bool, Int, Unit, VecBool, VecInt, VecVecBool, VecVecInt};
        match self {
            Self::NewInt => return Ok((VecInt, None, None)),
            Self::NewBool => return Ok((VecBool, None, None)),
            Self::NewVecInt => return Ok((VecVecInt, None, None)),
            Self::NewVecBool => return Ok((VecVecBool, None, None)),
            _ => {}
        }
        if let Some(vector @ (VecVecInt | VecVecBool)) = receiver {
            let (child, item) = if vector == VecVecInt {
                (VecInt, Int)
            } else {
                (VecBool, Bool)
            };
            return Ok(match self {
                Self::Len => (Int, None, None),
                Self::IsEmpty => (Bool, None, None),
                Self::NestedPush => (vector, Some(child), None),
                Self::ChildGet => (item, Some(Int), Some(Int)),
                Self::ChildLen => (Int, Some(Int), None),
                Self::NestedSet => (Unit, Some(Int), Some(child)),
                Self::NestedPop | Self::NestedClear | Self::NestedDrop => (Unit, None, None),
                Self::NestedTake => (child, None, None),
                Self::NestedSwap => (child, Some(Int), None),
                Self::NestedTruncate => (Unit, Some(Int), None),
                _ => return Err("a nested vector requires child-aware operations".into()),
            });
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
            _ => return Err("this operation requires a nested vector".into()),
        })
    }
}
