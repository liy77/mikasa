//! Exercise config through the user CLI and the two actual native formats.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-config-test-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create scratch directory: {e}"),
            }
        }
    }

    fn put(&self, name: &str, source: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("empty-path"))
            .env_remove("RUSTC")
            .env_remove("CARGO")
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn vm_filters_both_import_forms_and_embeds_the_build_choice_in_ast() {
    let work = Scratch::new();
    work.put("note.txt", "system-fs-ok");
    work.put("nope.mika", [0xff]);
    work.put("nope.rs", [0xff]);
    work.put(
        "lib/nested/legacy.crs",
        format!(
            r#"
#[config(all(target_os = "{}", target_arch = "{}", backend = "vm"))]
func label() -> string {{ return read("note.txt") }}
#[config(not(backend = "vm"))]
import("absent.mika")
"#,
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
    work.put(
        "lib/tool.mika",
        r#"
#[config(backend = "vm")]
import("nested/legacy.crs")
#[config(backend = "vm")]
import { read } from fs
#[config(backend = "vm")]
import { grep } from grep
#[config(backend = "native")]
import * from "./../nope.rs"
pub func loaded() -> string { return grep(label(), "system")[0] }
"#,
    );
    work.put(
        "main.mika",
        r#"
#[config(backend = "vm")]
import { loaded } from lib/tool
#[config(not(backend = "vm"))]
import { imaginary } from nope
#[config(backend = "native")]
import("missing-only-if-active.mika")
#[config(backend = "native")]
func main() { println("the wrong branch") }
func main() { println(loaded()) }
"#,
    );
    assert_eq!(success(work.cli(&["run", "main.mika"])), "system-fs-ok\n");
    success(work.cli(&["build", "main.mika", "-o", "frozen.ast"]));
    fs::remove_file(work.0.join("main.mika")).unwrap();
    fs::remove_dir_all(work.0.join("lib")).unwrap();
    assert_eq!(success(work.cli(&["run", "frozen.ast"])), "system-fs-ok\n");
}

#[test]
fn active_faulty_dependency_diagnostics_name_the_file() {
    let work = Scratch::new();
    work.put(
        "bad.mika",
        r#"
#[config(unknown_key = "no")]
func ignored() { println("ignored") }
"#,
    );
    work.put("main.mika", "import(\"bad.mika\")\nfunc main() {}");
    let output = work.cli(&["run", "main.mika"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && stderr.contains("bad.mika") && stderr.contains("unknown_key"),
        "{stderr}"
    );
}

#[test]
fn native_import_graph_follows_explicit_target_instead_of_build_host() {
    let work = Scratch::new();
    work.put("deferred.rs", [0xff]);
    work.put(
        "lib/os.mika",
        r#"
#[config(all(target_os = "linux", unix, target_arch = "x86_64"))]
import("./linux.mika")
#[config(all(target_os = "windows", windows, target_arch = "x86_64"))]
import("./windows.mika")
#[config(not(backend = "native"))]
import("native-build-should-not-find-this.mika")
pub func frontend() { selected() }
"#,
    );
    work.put(
        "lib/linux.mika",
        r#"
#[config(target_os = "windows")]
import("linux-file-cannot-find-this.mika")
func selected() { println("only-elf-uses-this-marker") }
"#,
    );
    work.put(
        "lib/windows.mika",
        r#"
#[config(target_os = "linux")]
import("windows-file-cannot-find-this.mika")
func selected() { println("only-pe-uses-this-marker") }
"#,
    );
    work.put(
        "main.mika",
        r#"
#[config(backend = "native")]
import { frontend } from lib/os
#[config(backend = "vm")]
import * from deferred
#[config(backend = "vm")]
import { write } from fs
#[config(backend = "native")]
func main() { frontend() }
"#,
    );
    for (target, output, header, expected, absent) in [
        (
            "linux-x86_64",
            "elf",
            b"\x7fELF".as_slice(),
            "only-elf-uses-this-marker",
            "only-pe-uses-this-marker",
        ),
        (
            "windows-x86_64",
            "pe.exe",
            b"MZ".as_slice(),
            "only-pe-uses-this-marker",
            "only-elf-uses-this-marker",
        ),
    ] {
        success(work.cli(&["check", "--native", "--target", target, "main.mika"]));
        assert!(!work.0.join(output).exists(), "check emitted an artifact");
        success(work.cli(&[
            "build",
            "--native",
            "--target",
            target,
            "-o",
            output,
            "main.mika",
        ]));
        let path = work.0.join(output);
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(header));
        assert!(bytes
            .windows(expected.len())
            .any(|part| part == expected.as_bytes()));
        assert!(!bytes
            .windows(absent.len())
            .any(|part| part == absent.as_bytes()));
        let host = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            "linux-x86_64"
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            "windows-x86_64"
        } else {
            ""
        };
        if host == target {
            assert_eq!(
                success(Command::new(path).env_clear().output().unwrap()),
                format!("{expected}\n")
            );
        }
    }
}

#[test]
fn skipped_view_is_not_a_gui_handoff() {
    let work = Scratch::new();
    work.put(
        "main.mika",
        r#"
#[config(not(backend = "vm"))]
view WrongUi() { label("GUI") }
func main() { println("still-a-script") }
"#,
    );
    assert_eq!(success(work.cli(&["run", "main.mika"])), "still-a-script\n");
}
