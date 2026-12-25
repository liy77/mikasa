//! Browser-compatible boundary around the *same* image engine as @image.
//! JS gets one checked staging buffer, never an unchecked pointer parameter.
#![deny(unsafe_op_in_unsafe_fn)]
#[allow(dead_code)]
#[path = "../../../std/native_image.rs"]
mod engine;
use engine::Images;
use std::cell::RefCell;

const MAX_BYTES: usize = 16 * 1024 * 1024;
#[derive(Default)]
struct State {
    images: Images,
    input: Vec<u8>,
    output: Vec<u8>,
}
thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

fn result(value: Result<i64, i64>) -> i64 {
    value.unwrap_or_else(|error| error)
}

#[no_mangle]
pub extern "C" fn img_reset() {
    STATE.with(|s| *s.borrow_mut() = State::default());
}
#[no_mangle]
pub extern "C" fn img_alloc(length: usize) -> usize {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if length == 0 || length > MAX_BYTES {
            return 0;
        }
        s.input.clear();
        if s.input.try_reserve_exact(length).is_err() {
            return 0;
        }
        s.input.resize(length, 0);
        s.input.as_mut_ptr() as usize
    })
}
#[no_mangle]
pub extern "C" fn img_decode() -> i64 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let State { images, input, .. } = &mut *s;
        result(images.decode(input))
    })
}
#[no_mangle]
pub extern "C" fn img_import_rgba(w: i64, h: i64) -> i64 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let State { images, input, .. } = &mut *s;
        result(images.import_rgba(w, h, input))
    })
}
#[no_mangle]
pub extern "C" fn img_create(w: i64, h: i64, rgba: i64) -> i64 {
    STATE.with(|s| result(s.borrow_mut().images.create(w, h, rgba)))
}
#[no_mangle]
pub extern "C" fn img_status(id: i64) -> i64 {
    STATE.with(|s| result(s.borrow().images.status(id)))
}
#[no_mangle]
pub extern "C" fn img_width(id: i64) -> i64 {
    STATE.with(|s| result(s.borrow().images.width(id)))
}
#[no_mangle]
pub extern "C" fn img_height(id: i64) -> i64 {
    STATE.with(|s| result(s.borrow().images.height(id)))
}
#[no_mangle]
pub extern "C" fn img_length(id: i64) -> i64 {
    STATE.with(|s| result(s.borrow().images.length(id)))
}
#[no_mangle]
pub extern "C" fn img_pixel(id: i64, x: i64, y: i64) -> i64 {
    STATE.with(|s| result(s.borrow().images.pixel(id, x, y)))
}
#[no_mangle]
pub extern "C" fn img_set_pixel(id: i64, x: i64, y: i64, rgba: i64) -> i64 {
    STATE.with(|s| result(s.borrow_mut().images.set_pixel(id, x, y, rgba)))
}
#[no_mangle]
pub extern "C" fn img_fill(id: i64, rgba: i64) -> i64 {
    STATE.with(|s| result(s.borrow_mut().images.fill(id, rgba)))
}
#[no_mangle]
pub extern "C" fn img_close(id: i64) -> i64 {
    STATE.with(|s| result(s.borrow_mut().images.close(id)))
}

#[no_mangle]
pub extern "C" fn img_apply(
    id: i64,
    operation: i64,
    other: i64,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
    amount: f64,
) -> i64 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let image = &mut s.images;
        result(match operation {
            0 => image.copy(id),
            1 => image.resize(id, a, b, c),
            2 => image.crop(id, a, b, c, d),
            10..=16 => image.transform(id, operation - 10),
            20 => image.blur(id, a),
            21 => image.gaussian(id, amount),
            22 => image.rotate(id, amount, a, b),
            23 => image.composite(id, other, a, b, amount),
            24 => image.mask(id, other, a, b, false),
            25 => image.mask(id, other, a, b, true),
            26..=28 => image.adjust(id, operation - 26, amount),
            29 => image.sepia(id),
            30 => image.threshold(id, a),
            31 => image.pixelate(id, a),
            32 => image.sharpen(id, amount),
            33 => image.tint(id, a, amount),
            34 => image.contain(id, a, b, c, d),
            35 => image.cover(id, a, b, c),
            _ => Err(-3),
        })
    })
}

#[no_mangle]
pub extern "C" fn img_read_rgba(id: i64, offset: usize, length: usize) -> i64 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let State { images, output, .. } = &mut *s;
        if length > MAX_BYTES {
            return -3;
        }
        output.clear();
        if output.try_reserve_exact(length).is_err() {
            return -9;
        }
        output.resize(length, 0);
        match images.read_rgba(id, offset, output) {
            Ok(n) => {
                output.truncate(n as usize);
                n
            }
            Err(e) => {
                output.clear();
                e
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn img_write_rgba(id: i64, offset: usize) -> i64 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let State { images, input, .. } = &mut *s;
        result(images.write_rgba(id, offset, input))
    })
}
#[no_mangle]
pub extern "C" fn img_encode(id: i64, format: i64) -> i64 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        match s.images.encode(id, format) {
            Ok(bytes) => {
                let len = bytes.len();
                s.output = bytes;
                len as i64
            }
            Err(e) => {
                s.output.clear();
                e
            }
        }
    })
}
#[no_mangle]
pub extern "C" fn img_output_ptr() -> usize {
    STATE.with(|s| s.borrow().output.as_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn img_output_len() -> usize {
    STATE.with(|s| s.borrow().output.len())
}
