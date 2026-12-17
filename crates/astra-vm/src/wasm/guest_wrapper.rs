// Included as source in the generated wasm32 wrapper, not compiled into the host.
use std::cell::RefCell;
use std::ops::Range;

const ASTRA_ARENA_SIZE: usize = 1 << 20;
const ASTRA_ARENA_START: usize = 64;

#[derive(Default)]
struct AstraReturn {
    kind: i32,
    ptr: i32,
    len: i32,
    num: i64,
}

struct AstraArena {
    // Fixed length once allocated. The numeric address is handed to the host
    // only between calls, when no guest slice or RefCell guard is alive.
    bytes: Option<Box<[u8]>>,
    next: usize,
    ret: AstraReturn,
}

thread_local! {
    static ASTRA_ARENA: RefCell<AstraArena> = const {
        RefCell::new(AstraArena {
            bytes: None,
            next: ASTRA_ARENA_START,
            ret: AstraReturn { kind: 0, ptr: 0, len: 0, num: 0 },
        })
    };
}

impl AstraArena {
    fn allocate(&mut self, len: usize) -> Option<(i32, Range<usize>)> {
        let start = self.next;
        let stop = start.checked_add(len)?;
        let next = stop.checked_add(7)? & !7;
        if next > ASTRA_ARENA_SIZE {
            return None;
        }
        let bytes = self
            .bytes
            .get_or_insert_with(|| vec![0; ASTRA_ARENA_SIZE].into_boxed_slice());
        let address = i32::try_from((bytes.as_mut_ptr() as usize).checked_add(start)?).ok()?;
        self.next = next;
        Some((address, start..stop))
    }

    fn input(&self, ptr: i32, length: usize) -> Option<&[u8]> {
        let bytes = self.bytes.as_deref()?;
        let start = usize::try_from(ptr)
            .ok()?
            .checked_sub(bytes.as_ptr() as usize)?;
        let end = start.checked_add(length)?;
        if start < ASTRA_ARENA_START || end > self.next {
            return None;
        }
        bytes.get(start..end)
    }
}

#[no_mangle]
pub extern "C" fn __astra_alloc(n: i32) -> i32 {
    let Ok(n) = usize::try_from(n) else { return 0 };
    ASTRA_ARENA.with(|arena| arena.borrow_mut().allocate(n).map_or(0, |(ptr, _)| ptr))
}

#[no_mangle]
pub extern "C" fn __astra_reset() -> i32 {
    ASTRA_ARENA.with(|arena| {
        let mut arena = arena.borrow_mut();
        arena.next = ASTRA_ARENA_START;
        arena.ret = AstraReturn::default();
    });
    0
}
#[no_mangle]
pub extern "C" fn __astra_ret_ptr() -> i32 {
    ASTRA_ARENA.with(|arena| arena.borrow().ret.ptr)
}
#[no_mangle]
pub extern "C" fn __astra_ret_len() -> i32 {
    ASTRA_ARENA.with(|arena| arena.borrow().ret.len)
}
#[no_mangle]
pub extern "C" fn __astra_ret_kind() -> i32 {
    ASTRA_ARENA.with(|arena| arena.borrow().ret.kind)
}
#[no_mangle]
pub extern "C" fn __astra_ret_num() -> i64 {
    ASTRA_ARENA.with(|arena| arena.borrow().ret.num)
}
#[no_mangle]
pub extern "C" fn __astra_ret_clear() -> i32 {
    ASTRA_ARENA.with(|arena| arena.borrow_mut().ret = AstraReturn::default());
    0
}

fn __astra_read<T>(ptr: i32, len: i32, width: usize, decode: impl FnOnce(&[u8]) -> T) -> T {
    let nbytes = usize::try_from(len)
        .ok()
        .and_then(|n| n.checked_mul(width))
        .expect("negative or overflowing Astra argument length");
    // A Wasm trap does not unwind guest Rust. Release the borrow before
    // rejecting malformed input so the same instance can be used again.
    ASTRA_ARENA
        .with(|arena| arena.borrow().input(ptr, nbytes).map(decode))
        .expect("Astra argument lies outside the guest arena")
}

fn __astra_store(kind: i32, len: usize, byte_len: Option<usize>, write: impl FnOnce(&mut [u8])) {
    ASTRA_ARENA.with(|arena| {
        let mut arena = arena.borrow_mut();
        let region = byte_len.and_then(|nbytes| arena.allocate(nbytes));
        if let (Ok(len), Some((ptr, range))) = (i32::try_from(len), region) {
            write(&mut arena.bytes.as_deref_mut().expect("allocated")[range]);
            arena.ret = AstraReturn {
                kind,
                ptr,
                len,
                num: 0,
            };
        } else {
            arena.ret = AstraReturn {
                kind: 3,
                ..AstraReturn::default()
            };
        }
    });
}

fn __astra_store_num(kind: i32, num: i64) {
    ASTRA_ARENA.with(|arena| {
        arena.borrow_mut().ret = AstraReturn {
            kind,
            num,
            ..AstraReturn::default()
        };
    });
}

fn __astra_read_str(ptr: i32, len: i32) -> String {
    __astra_read(ptr, len, 1, |bytes| {
        String::from_utf8_lossy(bytes).into_owned()
    })
}

fn __astra_store_str(kind: i32, s: &str) {
    __astra_store(kind, s.len(), Some(s.len()), |bytes| {
        bytes.copy_from_slice(s.as_bytes())
    });
}

fn __astra_read_lanes<T>(ptr: i32, len: i32, decode: impl Fn([u8; 8]) -> T) -> Vec<T> {
    __astra_read(ptr, len, 8, |bytes| {
        bytes
            .chunks_exact(8)
            .map(|chunk| decode(chunk.try_into().expect("eight bytes")))
            .collect()
    })
}
fn __astra_store_lanes<T>(kind: i32, values: &[T], encode: impl Fn(&T) -> [u8; 8]) {
    __astra_store(kind, values.len(), values.len().checked_mul(8), |bytes| {
        for (chunk, value) in bytes.chunks_exact_mut(8).zip(values) {
            chunk.copy_from_slice(&encode(value));
        }
    });
}

fn __astra_read_vec_str(ptr: i32, len: i32) -> Vec<String> {
    __astra_read(ptr, len, 1, |mut bytes| {
        let mut out = Vec::new();
        while !bytes.is_empty() {
            let (prefix, rest) = bytes.split_at_checked(4)?;
            let n = u32::from_le_bytes(prefix.try_into().ok()?) as usize;
            let (value, remaining) = rest.split_at_checked(n)?;
            out.push(String::from_utf8_lossy(value).into_owned());
            bytes = remaining;
        }
        Some(out)
    })
    .expect("truncated Astra string vector")
}
fn __astra_store_vec_str(values: &[String]) {
    let len = values
        .iter()
        .try_fold(0usize, |sum, s| sum.checked_add(4)?.checked_add(s.len()));
    __astra_store(8, len.unwrap_or(0), len, |mut bytes| {
        for value in values {
            let (prefix, rest) = bytes.split_at_mut(4);
            prefix.copy_from_slice(&(value.len() as u32).to_le_bytes());
            let (dest, rest) = rest.split_at_mut(value.len());
            dest.copy_from_slice(value.as_bytes());
            bytes = rest;
        }
    });
}
