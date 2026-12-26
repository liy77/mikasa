// Release benchmark of the actual managed Buffer allocator, not subprocess IPC.
// Run scripts/benchmarks/bench_native_buffer.py for paired baseline/current samples.
use std::{hint::black_box, time::Instant};
const BANK_SIZE: usize = 1 << 20;
// Use the same fixed 512 KiB managed pool for both historical kernels; this
// measures allocator strategy, not a larger bank's allocation/zeroing cost.
#[allow(dead_code)]
const BANK_FLOOR: usize = BANK_SIZE / 2;
#[path = "../crates/astra-vm/src/native_services/buffer.rs"]
mod buffer;

fn call(b: &mut buffer::Buffers, bank: &mut [u8], op: i64, a: i64, c: i64) -> i64 {
    b.invoke(op, [a, c, 0, 0], bank).expect("valid operation")
}
fn alloc(b: &mut buffer::Buffers, bank: &mut [u8], size: i64, expected: usize) -> (i64, u64) {
    let id = call(b, bank, 750, size, 0);
    let start = call(b, bank, 752, id, 0) as usize;
    assert_eq!(start, expected);
    assert_eq!(call(b, bank, 751, id, 0), size);
    assert!(bank[start..start + size as usize].iter().all(|x| *x == 0));
    bank[start..start + size as usize].fill((id % 251 + 1) as u8);
    (id, start as u64 + id as u64)
}
fn free(b: &mut buffer::Buffers, bank: &mut [u8], id: i64) {
    assert_eq!(call(b, bank, 753, id, 0), 0);
    assert_eq!(call(b, bank, 755, id, 0), 0);
}
fn dense() -> u64 {
    let mut b = buffer::Buffers::default();
    let mut bank = vec![0xff; BANK_SIZE];
    let mut checksum = 0;
    let mut ids = Vec::with_capacity(4096);
    for i in 0..4096 {
        let (id, k) = alloc(&mut b, &mut bank, 64, BANK_SIZE / 2 + i * 64);
        ids.push(id);
        checksum += k;
    }
    for id in ids.into_iter().rev() {
        free(&mut b, &mut bank, id);
    }
    assert!(bank[BANK_SIZE / 2..BANK_SIZE / 2 + 4096 * 64]
        .iter()
        .all(|&x| x == 0));
    assert_eq!(bank[BANK_SIZE / 2 - 1], 0xff);
    assert_eq!(bank[BANK_SIZE / 2 + 4096 * 64], 0xff);
    checksum
}
fn fragmented() -> u64 {
    let mut b = buffer::Buffers::default();
    let mut bank = vec![0xff; BANK_SIZE];
    let mut checksum = 0;
    let (mut small, mut large) = (Vec::new(), Vec::new());
    let mut start = BANK_SIZE / 2;
    for _ in 0..1024 {
        let (id, k) = alloc(&mut b, &mut bank, 16, start);
        small.push(id);
        checksum += k;
        start += 16;
        let (id, k) = alloc(&mut b, &mut bank, 64, start);
        large.push(id);
        checksum += k;
        start += 64;
    }
    for id in small.drain(..) {
        free(&mut b, &mut bank, id);
    }
    // 1024 holes of 16 bytes, none fit these new 32-byte buffers.
    let mut suffix = Vec::new();
    for i in 0..1024 {
        let (id, k) = alloc(&mut b, &mut bank, 32, start + i * 32);
        suffix.push(id);
        checksum += k;
    }
    for id in suffix.into_iter().rev() {
        free(&mut b, &mut bank, id);
    }
    // The same 1024 holes are then reused in address order.
    for i in 0..1024 {
        let (id, k) = alloc(&mut b, &mut bank, 16, BANK_SIZE / 2 + i * 80);
        small.push(id);
        checksum += k;
    }
    for (a, c) in small.into_iter().zip(large) {
        free(&mut b, &mut bank, a);
        free(&mut b, &mut bank, c);
    }
    assert!(bank[BANK_SIZE / 2..start + 1024 * 32]
        .iter()
        .all(|&x| x == 0));
    assert_eq!(bank[start + 1024 * 32], 0xff);
    checksum
}
fn main() {
    let workload = std::env::args().nth(1).expect("dense or fragmented");
    let repetitions: usize = std::env::args()
        .nth(2)
        .expect("repetitions")
        .parse()
        .unwrap();
    let run = match workload.as_str() {
        "dense" => dense,
        "fragmented" => fragmented,
        _ => panic!("unknown workload"),
    };
    let start = Instant::now();
    let mut checksum = 0;
    for _ in 0..repetitions {
        checksum += black_box(run());
    }
    println!(
        "{:.9} {checksum}",
        start.elapsed().as_secs_f64() * 1000.0 / repetitions as f64
    );
}
