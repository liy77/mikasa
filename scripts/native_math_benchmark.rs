// Reproducible single-thread kernel benchmark. Build with rustc --edition=2021 -O.
#[path = "../crates/astra-vm/src/native_services/math.rs"]
mod math;
use std::{hint::black_box, time::Instant};
fn fill(bank: &mut [u8], offset: usize, n: usize) {
    for i in 0..n {
        bank[offset + i * 8..offset + i * 8 + 8]
            .copy_from_slice(&((i % 127) as f64 / 127.0).to_le_bytes());
    }
}
fn bench(name: &str, op: i64, args: [i64; 4], bank: &mut [u8], repeats: usize) {
    for _ in 0..3 {
        black_box(math::invoke(op, args, bank).unwrap());
    }
    let mut times = Vec::new();
    for _ in 0..repeats {
        let now = Instant::now();
        black_box(math::invoke(op, args, black_box(bank)).unwrap());
        times.push(now.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{name}: median {:.4} ms, n={}",
        times[times.len() / 2],
        times.len()
    );
}
fn main() {
    let mut bank = vec![0; 1 << 20];
    fill(&mut bank, 0, 65536);
    fill(&mut bank, 524288, 65536);
    bench("dot f64 65536", 854, [8, 0, 65536, 524288], &mut bank, 31);
    fill(&mut bank, 0, 128 * 128);
    fill(&mut bank, 131072, 128 * 128);
    for (i, x) in [0i64, 131072, 262144, 128, 128, 128]
        .into_iter()
        .enumerate()
    {
        bank[500000 + i * 8..500008 + i * 8].copy_from_slice(&x.to_le_bytes());
    }
    bench("matmul 128x128 f64", 858, [500000, 48, 0, 0], &mut bank, 21);
    fill(&mut bank, 0, 16384 * 2);
    bench(
        "FFT 16384 complex f64",
        862,
        [0, 262144, 16384, 0],
        &mut bank,
        21,
    );
}
