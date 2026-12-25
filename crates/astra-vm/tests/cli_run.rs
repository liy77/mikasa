use std::io::Write;
use std::process::{Command, Stdio};

/// Roda o binário `astra run` sobre um fonte temporário e captura stdout.
fn astra_run(src: &str) -> (String, bool) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CTR: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir();
    let path = dir.join(format!(
        "astra_test_{}_{}.crs",
        std::process::id(),
        CTR.fetch_add(1, Ordering::Relaxed)
    ));
    {
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(src.as_bytes()).unwrap();
    }
    let exe = env!("CARGO_BIN_EXE_astra");
    let out = Command::new(exe).arg("run").arg(&path).output().unwrap();
    let _ = std::fs::remove_file(&path);
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        out.status.success(),
    )
}

#[test]
fn hello_world_prints() {
    let (stdout, ok) = astra_run("println(\"olá, astra\")");
    assert!(ok, "astra run falhou");
    assert_eq!(stdout.trim_end(), "olá, astra");
}

#[test]
fn loop_and_function() {
    let src = "func int dobro(n: int) { return n * 2 }\nfor i in 1..4 { println(dobro(i)) }";
    let (stdout, ok) = astra_run(src);
    assert!(ok);
    assert_eq!(stdout, "2\n4\n6\n");
}

#[test]
fn trailing_argv_reaches_mika_args() {
    let path = std::env::temp_dir().join(format!("astra_args_{}.mika", std::process::id()));
    std::fs::write(
        &path,
        "import { args } from mika\nfunc main() {\n  mut a = args()\n  println(a[0])\n  println(a[1])\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .arg("--")
        .arg("detect")
        .arg("extra")
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr={stderr}");
    assert_eq!(stdout, "detect\nextra\n");
}

#[test]
fn runtime_error_shows_source_line_and_call_stack() {
    let path = std::env::temp_dir().join(format!("astra_error_{}.mika", std::process::id()));
    std::fs::write(
        &path,
        "func int inner() { return 1 / 0 }\nfunc int outer() { return inner() }\nouter()",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("runtime error"), "{stderr}");
    assert!(stderr.contains("return 1 / 0"), "{stderr}");
    assert!(stderr.contains("in inner"), "{stderr}");
    assert!(stderr.contains("in outer"), "{stderr}");
}

#[test]
fn run_limits_empty_loops() {
    let path = std::env::temp_dir().join(format!("astra_steps_{}.mika", std::process::id()));
    std::fs::write(&path, "loop {}").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["run", "--max-steps", "100"])
        .arg(&path)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("execution step limit exceeded"), "{stderr}");
}

#[test]
fn self_import_runs_the_entry_only_once() {
    let name = format!("astra_import_self_{}.mika", std::process::id());
    let path = std::env::temp_dir().join(&name);
    std::fs::write(&path, format!("import({name:?})\nprintln(\"once\")")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "once\n");
}

#[test]
fn repl_retains_bindings_and_recovers_after_the_step_limit() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["repl", "--max-steps", "100"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            b"mut x = 20\nfunc twice(n: int) -> int {\nreturn n * 2\n}\n\
          func main() { println(999) }\n\
          twice(x)\nloop {}\nx += 1\ntwice(x)\n:reset\nx\n",
        )
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "40\n42\n");
    assert!(stderr.contains("execution step limit exceeded"), "{stderr}");
    assert!(stderr.contains("variable `x` not defined"), "{stderr}");
}
