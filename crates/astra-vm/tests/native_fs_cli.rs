#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn with(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "astra-native-fs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        fs::create_dir(home.join("fixture")).unwrap();
        fs::write(home.join("fixture/z.txt"), "alpha").unwrap();
        fs::write(home.join("fixture/a.txt"), "beta").unwrap();
        fs::create_dir(home.join("reverse")).unwrap();
        fs::write(home.join("reverse/b"), "b").unwrap();
        fs::write(home.join("reverse/a"), "a").unwrap();
        fs::write(home.join("main.mika"), source).unwrap();
        Self(home)
    }

    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SOURCE: &str = r#"import { join_path, read_text_bounded, list_sorted, write_text_atomic } from @fs

func main() {
    match join_path("fixture", "z.txt", "posix") {
        Ok(path) => { println(path) },
        Err(code) => { println(code) },
    }
    match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => { println(text) },
        Err(code) => { println(code) },
    }
    match list_sorted("fixture", 4) {
        Ok(entries) => {
            println(entries[0])
            println(entries[1])
        },
        Err(code) => { println(code) },
    }
    match write_text_atomic("fixture/z.txt", "replacement") {
        Ok(_) => {},
        Err(code) => { println(code) },
    }
    match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => { println(text) },
        Err(code) => { println(code) },
    }
}
"#;

const JOIN: &str = r#"import { join_path } from @fs
func main() {
    match join_path("fixture", "z.txt", "posix") {
        Ok(path) => { println(path) },
        Err(code) => { println(code) },
    }
}
"#;

const READ: &str = r#"import { read_text_bounded } from @fs
func main() {
    match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => { println(text) },
        Err(code) => { println(code) },
    }
}
"#;

const LIST: &str = r#"import { list_sorted } from @fs
func main() {
    match list_sorted("fixture", 4) {
        Ok(entries) => {
            println(entries[0])
            println(entries[1])
        },
        Err(code) => { println(code) },
    }
}
"#;

const LIST_REVERSE: &str = r#"import { list_sorted } from @fs
func main() {
    match list_sorted("reverse", 4) {
        Ok(entries) => {
            println(entries[0])
            println(entries[1])
        },
        Err(code) => { println(code) },
    }
}
"#;

const WRITE: &str = r#"import { write_text_atomic } from @fs
func main() {
    match write_text_atomic("fixture/z.txt", "replacement") {
        Ok(_) => { println("wrote") },
        Err(code) => { println(code) },
    }
}
"#;

fn run_native(project: &Project, source: &str, image: &str) -> Output {
    fs::write(project.0.join("main.mika"), source).unwrap();
    let built = project.astra(&["native", "main.mika", "-o", image]);
    assert!(
        built.status.success(),
        "native build failed for {image}: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    Command::new(project.0.join(image))
        .current_dir(&project.0)
        .output()
        .unwrap()
}

fn assert_native_ok(project: &Project, source: &str, image: &str, expected: &str) {
    let native = run_native(project, source, image);
    assert!(
        native.status.success(),
        "{image} failed: status={:?} code={:?} stdout={:?} stderr={:?}",
        native.status,
        native.status.code(),
        String::from_utf8_lossy(&native.stdout),
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&native.stdout).replace("\r\n", "\n"),
        expected
    );
}

#[test]
fn bounded_files_run_on_native() {
    let project = Project::with(SOURCE);
    let vm = project.astra(&["run", "main.mika"]);
    assert!(
        vm.status.success(),
        "{}",
        String::from_utf8_lossy(&vm.stderr)
    );
    fs::write(project.0.join("fixture/z.txt"), "alpha").unwrap();
    assert_native_ok(&project, JOIN, "join.exe", "fixture/z.txt\n");
    assert_native_ok(&project, READ, "read.exe", "alpha\n");
    assert_native_ok(&project, LIST, "list.exe", "a.txt\nz.txt\n");
    assert_native_ok(&project, LIST_REVERSE, "reverse.exe", "a\nb\n");
    assert_native_ok(&project, WRITE, "write.exe", "wrote\n");
    assert_eq!(
        fs::read_to_string(project.0.join("fixture/z.txt")).unwrap(),
        "replacement"
    );
    fs::write(project.0.join("fixture/z.txt"), "alpha").unwrap();
    fs::write(project.0.join("main.mika"), SOURCE).unwrap();
    let built = project.astra(&["native", "main.mika", "-o", "native.exe"]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let image = project.0.join("native.exe");
    let native = Command::new(&image)
        .current_dir(&project.0)
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "native fs binary failed: status={:?} code={:?} image_bytes={} stdout={:?} stderr={:?}",
        native.status,
        native.status.code(),
        fs::metadata(&image).map(|meta| meta.len()).unwrap_or(0),
        String::from_utf8_lossy(&native.stdout),
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&native.stdout),
        String::from_utf8_lossy(&vm.stdout)
    );
}

#[test]
fn bounded_read_rejects_invalid_utf8_across_ascii_blocks() {
    let project = Project::with(READ);
    let source = r#"import { read_text_bounded } from @fs
func main() {
    match read_text_bounded("fixture/z.txt", 256) {
        Ok(_) => { println("ok") },
        Err(code) => { println(code) },
    }
}
"#;
    let first = run_native(&project, source, "utf8.exe");
    assert!(first.status.success());
    let image = project.0.join("utf8.exe");
    for prefix in (0..=32).chain(47..=49).chain(62..=66).chain(126..=130) {
        for suffix in [
            &b"\xc2\x80"[..],
            &b"\xe0\xa0\x80"[..],
            &b"\xed\x9f\xbf"[..],
            &b"\xf0\x90\x80\x80"[..],
            &b"\xf4\x8f\xbf\xbf"[..],
            &b"\xe0\x80\x80"[..],
            &b"\xed\xa0\x80"[..],
            &b"\xf0\x80\x80\x80"[..],
            &b"\xf4\x90\x80\x80"[..],
            &b"\xf5\x80\x80\x80"[..],
            &b"\xe1\x80"[..],
            &b"\x80"[..],
        ] {
            let mut data = vec![b'a'; prefix];
            data.extend_from_slice(suffix);
            fs::write(project.0.join("fixture/z.txt"), &data).unwrap();
            let result = Command::new(&image)
                .current_dir(&project.0)
                .output()
                .unwrap();
            assert!(result.status.success());
            let expected = if std::str::from_utf8(&data).is_ok() {
                "ok\n"
            } else {
                "invalid_utf8\n"
            };
            assert_eq!(
                String::from_utf8_lossy(&result.stdout).replace("\r\n", "\n"),
                expected,
                "input {data:?}"
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn atomic_write_checks_empty_small_and_large_payloads_and_preserves_collisions() {
    let project = Project::with(WRITE);
    for (index, length) in [0, 1, 4095, 4096, 4097, 8192].into_iter().enumerate() {
        let payload = "a".repeat(length);
        let source = format!(
            r#"import {{ write_text_atomic }} from @fs
func main() {{
    match write_text_atomic("fixture/z.txt", "{payload}") {{
        Ok(_) => {{ println("wrote") }},
        Err(code) => {{ println(code) }},
    }}
}}
"#
        );
        assert_native_ok(&project, &source, &format!("write-{index}.exe"), "wrote\n");
        assert_eq!(
            fs::read(project.0.join("fixture/z.txt")).unwrap(),
            payload.as_bytes()
        );
        assert!(!project.0.join("fixture/z.txt.mikasa-tmp").exists());
    }

    fs::write(project.0.join("fixture/z.txt"), "original").unwrap();
    fs::write(project.0.join("fixture/z.txt.mikasa-tmp"), "other writer").unwrap();
    assert_native_ok(
        &project,
        WRITE,
        "collision.exe",
        "temporary_name_exhausted\n",
    );
    assert_eq!(
        fs::read(project.0.join("fixture/z.txt")).unwrap(),
        b"original"
    );
    assert_eq!(
        fs::read(project.0.join("fixture/z.txt.mikasa-tmp")).unwrap(),
        b"other writer"
    );

    let directory = WRITE.replace("fixture/z.txt", "fixture");
    assert_native_ok(&project, &directory, "rename-failure.exe", "io_error\n");
    assert!(project.0.join("fixture").is_dir());
    assert!(!project.0.join("fixture.mikasa-tmp").exists());
}
