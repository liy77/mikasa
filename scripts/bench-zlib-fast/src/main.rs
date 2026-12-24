#[path = "../../../std/zlib_bytes.rs"]
mod codec;
use std::{hint::black_box, time::Instant};

fn miniz_decode(input: &[u8], size: usize) -> Vec<u8> {
    use miniz_oxide::inflate::{
        core::{
            decompress,
            inflate_flags::{
                TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
            },
            DecompressorOxide,
        },
        TINFLStatus,
    };
    let capacity = size + 1;
    let mut out = vec![0; capacity.min(input.len().saturating_mul(2).max(64))];
    let mut state = DecompressorOxide::new();
    let (mut from, mut to) = (0, 0);
    loop {
        let (status, r, w) = decompress(
            &mut state,
            &input[from..],
            &mut out,
            to,
            TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        from += r;
        to += w;
        match status {
            TINFLStatus::Done => {
                assert_eq!(from, input.len());
                out.truncate(to);
                return out;
            }
            TINFLStatus::HasMoreOutput if out.len() < capacity => {
                out.resize((out.len() * 2).min(capacity), 0)
            }
            _ => panic!("invalid reference"),
        }
    }
}
fn measure(
    mut f: impl FnMut() -> Vec<u8>,
    expected: &[u8],
    count: usize,
    bytes: usize,
    name: &str,
) {
    for _ in 0..3 {
        assert_eq!(f(), expected);
    }
    let mut samples = Vec::with_capacity(count);
    for _ in 0..count {
        let t = Instant::now();
        let got = black_box(f());
        let ns = t.elapsed().as_nanos();
        assert_eq!(got, expected);
        samples.push(ns);
    }
    samples.sort_unstable();
    let median = samples[count / 2] as f64 / 1e9;
    let p95 = samples[((count as f64 * 0.95).ceil() as usize).saturating_sub(1)] as f64 / 1e9;
    println!(
        "{name}\t{}\t{:.2}\t{:.3}",
        expected.len(),
        bytes as f64 / 1_048_576.0 / median,
        p95 * 1000.0
    );
}
fn zlib_rs_compress(input: &[u8], level: i32) -> Vec<u8> {
    let mut out = vec![0; zlib_rs::compress_bound(input.len())];
    let mut state = zlib_rs::Deflate::new(level, true, 15);
    assert_eq!(
        state
            .compress(input, &mut out, zlib_rs::DeflateFlush::Finish)
            .unwrap(),
        zlib_rs::Status::StreamEnd
    );
    out.truncate(state.total_out() as usize);
    out
}
fn libdeflate(input: &[u8], level: i32) -> Vec<u8> {
    let mut c = libdeflater::Compressor::new(libdeflater::CompressionLvl::new(level).unwrap());
    let mut out = vec![0; c.zlib_compress_bound(input.len())];
    let n = c.zlib_compress(input, &mut out).unwrap();
    out.truncate(n);
    out
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = std::fs::read(&args[1]).unwrap();
    let ref_z = std::fs::read(&args[2]).unwrap(); // exact same zlib stream for every decoder
    let n: usize = args[3].parse().unwrap();
    assert!(n >= 5);
    for level in [1, 9] {
        let miniz = miniz_oxide::deflate::compress_to_vec_zlib(&input, level);
        let fast = zlib_rs_compress(&input, level as i32);
        assert_eq!(codec::decompress(&miniz, input.len(), true).unwrap(), input);
        assert_eq!(miniz_decode(&fast, input.len()), input);
        measure(
            || miniz_oxide::deflate::compress_to_vec_zlib(black_box(&input), level),
            &miniz,
            n,
            input.len(),
            &format!("miniz-level-{level}"),
        );
        measure(
            || zlib_rs_compress(black_box(&input), level as i32),
            &fast,
            n,
            input.len(),
            &format!("zlib-rs-level-{level}"),
        );
    }
    for level in [1, 9, 12] {
        let encoded = libdeflate(&input, level);
        assert_eq!(
            codec::decompress(&encoded, input.len(), true).unwrap(),
            input
        );
        measure(
            || libdeflate(black_box(&input), level),
            &encoded,
            n,
            input.len(),
            &format!("libdeflate-level-{level}"),
        );
        let mut compressor =
            libdeflater::Compressor::new(libdeflater::CompressionLvl::new(level).unwrap());
        measure(
            || {
                let mut out = vec![0; compressor.zlib_compress_bound(input.len())];
                let k = compressor
                    .zlib_compress(black_box(&input), &mut out)
                    .unwrap();
                out.truncate(k);
                out
            },
            &encoded,
            n,
            input.len(),
            &format!("libdeflate-reuse-{level}"),
        );
    }
    measure(
        || miniz_decode(black_box(&ref_z), input.len()),
        &input,
        n,
        input.len(),
        "miniz-decode",
    );
    measure(
        || codec::decompress(black_box(&ref_z), input.len(), true).unwrap(),
        &input,
        n,
        input.len(),
        "zlib-rs-decode",
    );
}
