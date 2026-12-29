use mikasa_native_buffer::{__mika_buffer_base, __mika_buffer_size, Buffer};
thread_local! {
    static HOST: std::cell::RefCell<system::SystemState> = std::cell::RefCell::default();
}
fn native_service(op: i64, a: i64, b: i64, c: i64, d: i64) -> i64 {
    if (750..=759).contains(&op) {
        return mikasa_native_buffer::native_service(op, a, b, c, d);
    }
    HOST.with_borrow_mut(|state| {
        mikasa_native_buffer::with_bank(|bank| state.invoke(op, [a, b, c, d], bank).unwrap())
    })
}
