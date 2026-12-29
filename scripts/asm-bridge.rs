// Only converts byte buffers. The parser, encoders and verifier are the
// Mikasa standard library compiled through the Rust backend.
use std::cell::RefCell;
thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn put(byte: u8) {
    INPUT.with_borrow_mut(|s| {
        if s.len() <= 65536 {
            s.push(byte);
        }
    });
}

#[no_mangle]
pub extern "C" fn assemble(bits: i32, params: i32, locals: i32) -> i32 {
    let data = INPUT.take();
    OUTPUT.with_borrow_mut(Vec::clear);
    let Ok(source) = std::str::from_utf8(&data) else {
        return -2;
    };
    let result = if bits == 0 {
        mikasa_asm::assemble_x64(source)
    } else {
        mikasa_asm::assemble_wasm_fn(source, params.into(), locals.into(), bits.into())
    };
    match result {
        Ok(bytes) => {
            let length = bytes.len() as i32;
            OUTPUT.set(bytes);
            length
        }
        Err(n) => -(n as i32),
    }
}

#[no_mangle]
pub extern "C" fn byte_at(index: usize) -> i32 {
    OUTPUT.with_borrow(|bytes| bytes.get(index).copied().unwrap_or(-1) as i32)
}
