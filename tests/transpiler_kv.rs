//! The VM and a separately compiled Rust-transpiled program share one KV format.
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture(PathBuf);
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
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn transpiled_and_vm_kv_share_database_without_subprocess_at_runtime() {
    let f = Fixture(
        (0..100)
            .find_map(|i| {
                let dir =
                    env::temp_dir().join(format!("mikasa-kv-transpile-{}-{i}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => Some(dir),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .expect("KV test directory"),
    );
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_kv_cli'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("seed.mika"),
        r#"
import { put } from @kv
func main() { put("state.kv", "a", "ação").unwrap() }
"#,
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        r#"
import { get, put_many, compare_exchange } from @kv
func main() {
    println(get("state.kv", "a").unwrap().unwrap())
    println(compare_exchange("state.kv", "a", "ação", "ok").unwrap())
    println(put_many("state.kv", [("b".to_string(), "São Paulo".to_string())]).is_ok())
}
"#,
    )
    .unwrap();
    fs::write(
        f.0.join("verify.mika"),
        r#"
import { get } from @kv
func main() {
    println(get("state.kv", "a").unwrap().unwrap())
    println(get("state.kv", "b").unwrap().unwrap())
}
"#,
    )
    .unwrap();
    let mikasa = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.current_dir(&f.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true");
        cmd
    };
    let no_path = f.0.join("no-external-programs");
    ok(mikasa()
        .env("PATH", &no_path)
        .args(["vm", "run", "seed.mika"])
        .output()
        .unwrap());
    ok(mikasa()
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap());
    let target = f.0.join("cargo-target");
    ok(Command::new("cargo")
        .args(["build", "--offline", "--quiet"])
        .current_dir(f.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap());
    let exe = target
        .join("debug")
        .join(format!("mikasa_kv_cli{}", env::consts::EXE_SUFFIX));
    assert_eq!(
        ok(Command::new(exe)
            .current_dir(&f.0)
            .env("PATH", &no_path)
            .output()
            .unwrap()),
        "ação\ntrue\ntrue\n"
    );
    assert_eq!(
        ok(mikasa()
            .env("PATH", no_path)
            .args(["vm", "run", "verify.mika"])
            .output()
            .unwrap()),
        "ok\nSão Paulo\n"
    );
}
