// One bank per execution thread, shared by all generated std crates.
// Allocation IDs, bounds and released regions follow the Astra allocator.
const BANK_SIZE: usize = 1 << 25;
const BANK_FLOOR: usize = 1 << 20;
thread_local! {
    static BANK: std::cell::RefCell<(buffer::Buffers, Vec<u8>)> =
        std::cell::RefCell::new((buffer::Buffers::default(), vec![0; BANK_SIZE]));
}
pub fn with_bank<T>(run: impl FnOnce(&mut [u8]) -> T) -> T {
    BANK.with_borrow_mut(|(buffers, data)| run(&mut data[..buffers.extent()]))
}
pub fn native_service(op: i64, a: i64, b: i64, c: i64, d: i64) -> i64 {
    BANK.with_borrow_mut(|(buffers, data)| buffers.invoke(op, [a, b, c, d], data).unwrap())
}
fn range(start: i64, len: i64) -> std::ops::Range<usize> {
    let start = usize::try_from(start).expect("negative byte offset");
    start
        ..start
            .checked_add(usize::try_from(len).expect("negative byte count"))
            .expect("invalid byte extent")
}
pub fn native_byte_get(at: i64) -> i64 {
    with_bank(|b| b[at as usize] as i64)
}
pub fn native_byte_set(at: i64, value: i64) {
    with_bank(|b| b[at as usize] = u8::try_from(value).expect("invalid byte"))
}
pub fn native_buffer_fill(at: i64, len: i64, value: i64) {
    with_bank(|b| b[range(at, len)].fill(u8::try_from(value).expect("invalid byte")))
}
pub fn native_move(dest: i64, src: i64, len: i64) {
    with_bank(|b| b.copy_within(range(src, len), dest as usize))
}
fn __mika_buffer_decode(at: i64, len: i64) -> String {
    // The handle was checked by Buffer::to_string. Truncating to zero and
    // releasing adjacent allocations can move the bank frontier below at.
    if len == 0 {
        return String::new();
    }
    with_bank(|b| {
        std::str::from_utf8(&b[range(at, len)])
            .expect("invalid UTF-8")
            .to_owned()
    })
}

pub fn __mika_count(n: usize) -> i64 {
    i64::try_from(n).expect("byte count out of range")
}
fn __mika_index(i: i64) -> usize {
    usize::try_from(i).expect("negative index")
}
