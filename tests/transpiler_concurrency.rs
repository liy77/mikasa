//! End to end: Mikasa emits local atomic/sync crates, Rust runs real workers,
//! Astra refuses those imports instead of ignoring them.
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = (0..100)
            .find_map(|i| {
                let dir = env::temp_dir()
                    .join(format!("mikasa-concurrency-cli-{}-{i}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => Some(dir),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .expect("fixture directory");
        fs::write(
            dir.join("properties.kson"),
            "name = 'mikasa_concurrency_cli'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        Self(dir)
    }
    fn mikasa(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(output: Output) -> String {
    assert!(
        output.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn mikasa_build_bundles_real_concurrency_crates_and_the_program_runs() {
    let f = Fixture::new();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/mikasa/atomic-sync.mika"),
    )
    .unwrap();
    ok(f.mikasa(&["build", "--backend", "rust", "main.mika"]));
    let rust = f.0.join("dist/rust");
    for module in ["atomic", "sync"] {
        let manifest =
            fs::read_to_string(rust.join(format!("__mikasa__/std/{module}/Cargo.toml"))).unwrap();
        assert!(manifest.contains(&format!("mikasa_{module}")));
    }
    let target = f.0.join("cargo-target");
    ok(Command::new("cargo")
        .current_dir(rust)
        .args(["build", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap());
    let exe = target
        .join("debug")
        .join(format!("mikasa_concurrency_cli{}", env::consts::EXE_SUFFIX));
    assert_eq!(
        ok(Command::new(exe).output().unwrap()),
        "2000\ntrue\n5\n7\ntrue\n12\n21\ntrue\ntrue\n30\n2000\n42\n"
    );
}

#[test]
fn all_checked_astra_entry_points_reject_even_unused_unsupported_concurrency() {
    let f = Fixture::new();
    for module in ["atomic", "sync", "sync::mpsc"] {
        fs::write(
            f.0.join("main.mika"),
            format!("import {{ Unused }} from {module}\nfunc main() {{}}\n"),
        )
        .unwrap();
        for command in [
            ["vm", "run", "main.mika", ""].as_slice(),
            ["vm", "build", "main.mika", ""].as_slice(),
            [
                "vm",
                "build",
                "main.mika",
                "--native",
                "--target",
                "linux-x86_64",
            ]
            .as_slice(),
            ["vm", "check", "main.mika", "--owned"].as_slice(),
        ] {
            let args: Vec<&str> = command
                .iter()
                .copied()
                .filter(|arg| !arg.is_empty())
                .collect();
            let output = f.mikasa(&args);
            assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
            let log = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(log.contains("Mikasa Rust backend"), "{args:?}: {log}");
        }
        #[cfg(feature = "jit")]
        {
            let output = f.mikasa(&["jit", "main.mika"]);
            assert!(!output.status.success(), "JIT unexpectedly succeeded");
            assert!(String::from_utf8_lossy(&output.stderr).contains("Mikasa Rust backend"));
        }
    }
}

#[test]
fn explicit_ordering_uses_real_rust_atomic_modes() {
    let f = Fixture::new();
    fs::write(
        f.0.join("main.mika"),
        r#"import { AtomicInt, AtomicBool, Ordering, fence, compiler_fence } from @atomic
func main() {
    v = AtomicInt::new(0)
    v.store(1, Ordering::Relaxed)
    println(v.fetch_add(2, Ordering::AcqRel))
    v.store(8, Ordering::Release)
    println(v.load(Ordering::Acquire))
    println(v.compare_exchange(8, 9, Ordering::AcqRel, Ordering::Acquire).is_ok())
    println(v.load(Ordering::SeqCst))
    flag = AtomicBool::new(false)
    flag.store(true, Ordering::Release)
    println(flag.load(Ordering::Acquire))
    fence(Ordering::SeqCst)
    compiler_fence(Ordering::Acquire)
}
"#,
    )
    .unwrap();
    ok(f.mikasa(&["build", "--backend", "rust", "main.mika"]));
    let target = f.0.join("cargo-target");
    let rust = f.0.join("dist/rust");
    ok(Command::new("cargo")
        .current_dir(rust)
        .args(["build", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap());
    let exe = target
        .join("debug")
        .join(format!("mikasa_concurrency_cli{}", env::consts::EXE_SUFFIX));
    assert_eq!(
        ok(Command::new(exe).output().unwrap()),
        "1\n8\ntrue\n9\ntrue\n"
    );
}
