use std::io::Write;
use std::process::{Command, Output};

/// Roda o binário `astra run` sobre um fonte temporário e captura stdout.
fn astra_output(src: &str) -> Output {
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
    out
}

fn astra_run(src: &str) -> (String, bool) {
    let out = astra_output(src);
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        out.status.success(),
    )
}

#[test]
fn overflow_in_numeric_methods_is_a_language_error_not_an_abort() {
    for (source, cause) in [
        (
            "println((-9223372036854775807 - 1).abs())",
            "integer absolute value overflow",
        ),
        (
            "println([9223372036854775807, 1].sum())",
            "integer sum overflow",
        ),
    ] {
        let out = astra_output(source);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{source} should fail");
        assert!(out.stdout.is_empty(), "unexpected number for {source}");
        assert!(stderr.contains("runtime error"), "{stderr}");
        assert!(stderr.contains(cause), "{stderr}");
        assert!(!stderr.contains("panicked"), "{stderr}");
    }
}

#[test]
fn display_of_a_self_referencing_collection_terminates() {
    let out = astra_output("mut items = [1]\nitems.push(items)\nprintln(items)");
    assert!(out.status.success(), "{:?}", out);
    assert_eq!(out.stdout, b"[1, <cycle>]\n");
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
fn counted_loops_and_inclusive_integer_limits() {
    let (stdout, ok) = astra_run(include_str!("../../../examples/mikasa/repeat.mika"));
    assert!(ok);
    assert_eq!(stdout, "42\n");
    let (stdout, ok) = astra_run(
        "for _ in 9223372036854775807..=9223372036854775807 { println(1) }\n\
         for n in 9223372036854775806..=9223372036854775807 { println(n) }\n\
         repeat (1 + 1) { println(3) }",
    );
    assert!(ok);
    assert_eq!(
        stdout,
        "1\n9223372036854775806\n9223372036854775807\n3\n3\n"
    );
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
fn vector_iteration_in_source_and_standalone_artifact() {
    let root = std::env::temp_dir().join(format!("astra-for-vector-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let src = root.join("loop.mika");
    let ast = root.join("loop.ast");
    std::fs::write(
        &src,
        r#"
func first(xs: Vec<int>) {
    for item in xs { return item }
    return 0
}
func produce() {
    println("once")
    return [1, 2, 3]
}
mut items = [1, 2, 3]
mut item = 42
for item in items {
    items.push(9)
    if item == 2 { continue }
    println(item)
}
println(item)
println(items.len())
for v in produce() {
    if v == 2 { break }
    println(v)
}
println(first([]))
println(first([7, 8]))
for _ in ["s"] { println("wildcard") }
"#,
    )
    .unwrap();
    let run = |path: &std::path::Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .arg("run")
            .arg(path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, b"1\n3\n42\n6\nonce\n1\n0\n7\nwildcard\n");
    };
    run(&src);
    let build = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("build")
        .arg(&src)
        .arg("-o")
        .arg(&ast)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    std::fs::remove_file(src).unwrap();
    run(&ast);
    std::fs::remove_file(ast).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn non_iterable_for_input_is_a_language_error() {
    let out = astra_output("for x in true { println(x) }");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("for expects a vector or integer range, got bool"));
    assert!(out.stdout.is_empty());
}

#[test]
fn reserved_legacy_filesystem_example_copies_renames_and_reads_lines() {
    let root = std::env::temp_dir().join(format!("astra-legacy-fs-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let fixture = root.join("main.mika");
    std::fs::write(&fixture, include_str!("../../../examples/mikasa/fs.mika")).unwrap();
    let marker = root.join("keep.txt");
    std::fs::write(&marker, "unchanged").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&root)
        .arg("run")
        .arg(&fixture)
        .output()
        .unwrap();
    let clean = !root.join("mikasa-fs-demo").exists();
    let preserved = std::fs::read_to_string(&marker).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.matches("hello\nworld").count(), 2, "{stdout}");
    assert!(stdout.contains("c.txt"), "{stdout}");
    assert!(stdout.ends_with("true\ntrue\ntrue\n"), "{stdout}");
    assert!(clean);
    assert_eq!(preserved, "unchanged");
}
