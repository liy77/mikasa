//! Compare Astra loader startup for single versus repeated bundled imports.
//! usage: vm_imports_bench /path/to/before/astra /path/to/after/astra
use std::{
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
    time::{Duration, Instant},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir();
        for i in 0..100 {
            let path = dir.join(format!("astra-imports-bench-{}-{i}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create scratch directory: {e}"),
            }
        }
        panic!("no scratch directory available");
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(exe: &Path, dir: &Path, source: &Path) -> Duration {
    let start = Instant::now();
    let output = Command::new(exe)
        .env("PATH", dir.join("no-tools"))
        .current_dir(dir)
        .arg("run")
        .arg(source)
        .output()
        .unwrap();
    let elapsed = start.elapsed();
    assert!(
        output.status.success(),
        "{}: {}",
        exe.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
    elapsed
}

fn main() {
    let programs: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|arg| PathBuf::from(arg).canonicalize().unwrap())
        .collect();
    assert_eq!(
        programs.len(),
        2,
        "pass baseline and optimized Astra binaries"
    );
    let scratch = Scratch::new();
    let source = scratch.0.join("imports.mika");
    for count in [1, 500] {
        let body = "import { jq } from @jq\n".repeat(count)
            + r#"func main() { println(jq("{\"x\":42}", ".x")[0]) }"#;
        fs::write(&source, body).unwrap();
        let mut samples = [Vec::new(), Vec::new()];
        for iteration in 0..23 {
            let first = iteration % 2;
            for side in [first, 1 - first] {
                let elapsed = run(&programs[side], &scratch.0, &source);
                if iteration >= 3 {
                    samples[side].push(elapsed);
                }
            }
        }
        for (idx, times) in samples.iter_mut().enumerate() {
            times.sort_unstable();
            println!(
                "imports={count} {} p50={:?} p95={:?} (n={})",
                if idx == 0 { "baseline" } else { "optimized" },
                times[(times.len() - 1) / 2],
                times[19 * times.len() / 20 - 1],
                times.len(),
            );
        }
    }
}
