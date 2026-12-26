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
