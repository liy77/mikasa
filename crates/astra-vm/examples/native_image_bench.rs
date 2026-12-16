//! Compare two already emitted executables, alternating invocation order.
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

fn run(image: &Path) -> (Duration, Vec<u8>) {
    let start = Instant::now();
    let result = Command::new(image).env_clear().output().unwrap();
    let elapsed = start.elapsed();
    assert!(
        result.status.success(),
        "{}: {}",
        image.display(),
        String::from_utf8_lossy(&result.stderr)
    );
    (elapsed, result.stdout)
}

fn main() {
    let images: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|p| {
            PathBuf::from(p)
                .canonicalize()
                .expect("absolute executable path")
        })
        .collect();
    assert_eq!(
        images.len(),
        2,
        "usage: native_image_bench <before> <after>"
    );
    let mut samples = [Vec::new(), Vec::new()];
    for iteration in 0..28 {
        let first = iteration % 2;
        let (a, stdout_a) = run(&images[first]);
        let (b, stdout_b) = run(&images[1 - first]);
        assert_eq!(stdout_a, stdout_b, "images did not produce the same output");
        if iteration >= 4 {
            samples[first].push(a);
            samples[1 - first].push(b);
        }
    }
    for (label, sample) in ["before", "after"].into_iter().zip(&mut samples) {
        sample.sort_unstable();
        let n = sample.len();
        println!(
            "{label}: n={n} p50={:?} p95={:?}",
            sample[n / 2],
            sample[n * 95 / 100]
        );
    }
}
