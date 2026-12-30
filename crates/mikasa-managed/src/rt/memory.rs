//! Direct reads and writes of native memory through `@c`.

use super::libs::Builtin;
use super::*;

/// (suffix, bytes, signed, float)
pub const WIDTHS: &[(&str, u8, bool, bool)] = &[
    ("u8", 1, false, false),
    ("i8", 1, true, false),
    ("u16", 2, false, false),
    ("i16", 2, true, false),
    ("u32", 4, false, false),
    ("i32", 4, true, false),
    ("i64", 8, true, false),
    ("f32", 4, true, true),
    ("f64", 8, true, true),
];

macro_rules! access {
    ($name:expr, $($s:literal => $t:ty, $get:ident, $put:ident, $cast:ty);*) => {
        match $name {
            $(
                concat!("load_", $s) => Some(|a: &[V]| {
                    let index = if a.len() > 1 { want_int(a[1]) as usize } else { 0 };
                    let at = (want_int(a[0]) as usize as *const $t).wrapping_add(index);
                    // SAFETY: the caller vouches for the native address.
                    $put(unsafe { at.read_unaligned() } as $cast)
                }),
                concat!("store_", $s) => Some(|a: &[V]| {
                    let index = if a.len() > 2 { want_int(a[1]) as usize } else { 0 };
                    let at = (want_int(a[0]) as usize as *mut $t).wrapping_add(index);
                    // SAFETY: the caller vouches for the native address.
                    unsafe { at.write_unaligned($get(a[a.len() - 1]) as $t) };
                    NULL
                }),
            )*
            _ => None,
        }
    };
}

pub fn lookup(name: &str) -> Option<Builtin> {
    let name = name.strip_prefix("native_c::")?;
    access!(name,
        "u8" => u8, want_int, int, i64;
        "i8" => i8, want_int, int, i64;
        "u16" => u16, want_int, int, i64;
        "i16" => i16, want_int, int, i64;
        "u32" => u32, want_int, int, i64;
        "i32" => i32, want_int, int, i64;
        "i64" => i64, want_int, int, i64;
        "f32" => f32, want_float, float, f64;
        "f64" => f64, want_float, float, f64
    )
}
