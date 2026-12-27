// Equivalent C ABI fixture for the Rust-toolchain-only CI environment.
#[no_mangle]
pub extern "C" fn mika_i32_0() -> i32 {
    42
}
#[no_mangle]
pub extern "C" fn mika_i32_1(a: i32) -> i32 {
    a
}
#[no_mangle]
pub extern "C" fn mika_i32_2(a: i32, b: i32) -> i32 {
    a + b
}
#[no_mangle]
pub extern "C" fn mika_i32_3(a: i32, b: i32, c: i32) -> i32 {
    a + b + c
}
#[no_mangle]
pub extern "C" fn mika_i64_0() -> i64 {
    42
}
#[no_mangle]
pub extern "C" fn mika_i64_1(a: i64) -> i64 {
    a
}
#[no_mangle]
pub extern "C" fn mika_i64_2(a: i64, b: i64) -> i64 {
    a + b
}
#[no_mangle]
pub extern "C" fn mika_i64_3(a: i64, b: i64, c: i64) -> i64 {
    a + b + c
}
#[no_mangle]
pub extern "C" fn mika_f32_0() -> f32 {
    42.0
}
#[no_mangle]
pub extern "C" fn mika_f32_1(a: f32) -> f32 {
    a
}
#[no_mangle]
pub extern "C" fn mika_f32_2(a: f32, b: f32) -> f32 {
    a + b
}
#[no_mangle]
pub extern "C" fn mika_f32_3(a: f32, b: f32, c: f32) -> f32 {
    a + b + c
}
#[no_mangle]
pub extern "C" fn mika_f64_0() -> f64 {
    42.0
}
#[no_mangle]
pub extern "C" fn mika_f64_1(a: f64) -> f64 {
    a
}
#[no_mangle]
pub extern "C" fn mika_f64_2(a: f64, b: f64) -> f64 {
    a + b
}
#[no_mangle]
pub extern "C" fn mika_f64_3(a: f64, b: f64, c: f64) -> f64 {
    a + b + c
}

#[no_mangle]
pub extern "C" fn mika_state_step(value: i32) -> i32 {
    use std::sync::atomic::{AtomicI32, Ordering};
    static STATE: AtomicI32 = AtomicI32::new(0);
    STATE.fetch_add(value, Ordering::Relaxed) + value
}

use std::sync::atomic::{AtomicI32, Ordering};
static MIXED_STATE: AtomicI32 = AtomicI32::new(0);
#[no_mangle]
pub extern "C" fn mika_void_reset() {
    MIXED_STATE.store(0, Ordering::SeqCst);
}
#[no_mangle]
pub extern "C" fn mika_void_set(value: i32) {
    MIXED_STATE.store(value, Ordering::SeqCst);
}
#[no_mangle]
pub extern "C" fn mika_void_get() -> i32 {
    MIXED_STATE.load(Ordering::SeqCst)
}
#[no_mangle]
pub extern "C" fn mika_f64_i32(value: f64, offset: i32) -> f64 {
    value + f64::from(offset)
}
#[no_mangle]
pub extern "C" fn mika_i32_f64(offset: i32, value: f64) -> f64 {
    f64::from(offset) - value
}

// Mixed signatures, memory, callbacks and a table of methods.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn mika_many(
    a: i8,
    b: f32,
    c: u64,
    d: f64,
    e: i16,
    f: i32,
    g: i64,
    h: u8,
    i: f32,
    j: f64,
    k: i32,
    l: f64,
    m: f64,
    n: f64,
    o: f64,
    p: f64,
) -> f64 {
    f64::from(a)
        + f64::from(b) * 2.0
        + c as f64 * 3.0
        + d * 4.0
        + f64::from(e) * 5.0
        + f64::from(f) * 6.0
        + g as f64 * 7.0
        + f64::from(h) * 8.0
        + f64::from(i) * 9.0
        + j * 10.0
        + f64::from(k) * 11.0
        + l * 12.0
        + m * 13.0
        + n * 14.0
        + o * 15.0
        + p * 16.0
}
#[repr(C)]
pub struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
/// # Safety
/// `rect` must point to a Rect.
#[no_mangle]
pub unsafe extern "C" fn mika_grow(rect: *mut Rect, by: i32) -> bool {
    let Some(r) = rect.as_mut() else { return false };
    r.right += by;
    r.bottom -= by;
    true
}
/// # Safety
/// `text` must have `size` UTF-16 units and `out` as many bytes.
#[no_mangle]
pub unsafe extern "C" fn mika_upper(text: *mut u16, size: u32) -> u32 {
    for i in 0..size as usize {
        let c = text.add(i);
        if *c == 0 {
            return i as u32;
        }
        if (97..123).contains(&*c) {
            *c -= 32
        }
    }
    size
}
#[no_mangle]
pub extern "C" fn mika_each(call: extern "C" fn(i64, isize) -> i32, data: isize) -> i32 {
    for i in 0..5 {
        if call(100 + i, data) == 0 {
            return i as i32 + 1;
        }
    }
    5
}
#[no_mangle]
pub extern "C" fn mika_name() -> *const std::ffi::c_char {
    c"luna".as_ptr()
}
#[no_mangle]
pub extern "C" fn mika_u32() -> u32 {
    u32::MAX
}
extern "C" fn add_ref(this: *mut Object) -> u32 {
    unsafe {
        (*this).count += 1;
        (*this).count
    }
}
#[repr(C)]
pub struct Table {
    first: usize,
    add_ref: extern "C" fn(*mut Object) -> u32,
}
#[repr(C)]
pub struct Object {
    table: *const Table,
    count: u32,
}
static TABLE: Table = Table { first: 0, add_ref };
#[no_mangle]
pub extern "C" fn mika_object() -> *mut Object {
    assert_eq!(TABLE.first, 0);
    Box::into_raw(Box::new(Object {
        table: &TABLE,
        count: 6,
    }))
}
