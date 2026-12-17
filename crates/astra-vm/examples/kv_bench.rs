//! Local snapshot write microbenchmark: individual put versus put_many.
//! Run with cargo run --release -p astra-vm --example kv_bench.
#[path = "../../../std/kv_store.rs"]
#[allow(dead_code)]
mod kv;

use std::{fs, path::PathBuf, time::Instant};

struct Work(PathBuf);
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn main() {
    let root = Work(
        (0..100)
            .find_map(|i| {
                let path =
                    std::env::temp_dir().join(format!("astra-kv-bench-{}-{i}", std::process::id()));
                match fs::create_dir(&path) {
                    Ok(()) => Some(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .expect("benchmark scratch"),
    );
    let entries: Vec<_> = (0..256)
        .map(|i| (format!("key-{i}"), "x".repeat(256)))
        .collect();
    let mut samples = [Vec::new(), Vec::new()];
    for i in 0..9 {
        for side in [i % 2, 1 - i % 2] {
            let path = root.0.join(format!("{i}-{side}.kv"));
            let path = path.to_str().unwrap();
            let entries = entries.clone();
            let start = Instant::now();
            if side == 0 {
                for (key, value) in entries {
                    assert_eq!(kv::put(path, &key, &value).unwrap(), None);
                }
            } else {
                kv::put_many(path, entries).unwrap();
            }
            let elapsed = start.elapsed();
            assert_eq!(kv::get(path, "key-0").unwrap(), Some("x".repeat(256)));
            assert_eq!(kv::get(path, "key-255").unwrap(), Some("x".repeat(256)));
            if i >= 2 {
                samples[side].push(elapsed);
            }
        }
    }
    for (side, mut results) in samples.into_iter().enumerate() {
        results.sort_unstable();
        println!(
            "{} entries=256 value_bytes=256 n={} p50={:?} min={:?} max={:?}",
            if side == 0 { "put" } else { "put_many" },
            results.len(),
            results[3],
            results[0],
            results[6]
        );
    }
}
