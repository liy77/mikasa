use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
const REV: &str = "0123456789abcdef0123456789abcdef01234567";
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "mikasa-source-pkg-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn put(&self, p: &str, text: &str) -> PathBuf {
        let p = self.0.join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    }
    fn cli(&self, project: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(self.0.join(project))
            .env("MIKASA_PACKAGE_CACHE", self.0.join("cache"))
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
fn okay(o: Output) -> String {
    assert!(
        o.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n")
}
fn denied(o: Output, text: &str) {
    assert!(
        !o.status.success(),
        "unexpected success: {}",
        String::from_utf8_lossy(&o.stdout)
    );
    assert!(
        format!(
            "{} {}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
        .contains(text),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
#[test]
fn locked_source_cache_reused_by_two_projects_with_real_native_and_vm_runs() {
    let f = Fixture::new();
    let help = okay(
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .args(["config", "--help"])
            .output()
            .unwrap(),
    );
    assert!(!help.contains("Manage pinned Mikasa source packages"));

    let lib=f.put(&format!("cache/example/math/{REV}/lib.mika"),"import { double } from helper\npub func int answer() { return double(21) }\nfunc int private() { return 0 }");
    f.put(
        &format!("cache/example/math/{REV}/helper.mika"),
        "pub func int double(n:int) { return n * 2 }",
    );
    for project in ["one", "two"] {
        f.put(
            &format!("{project}/properties.kson"),
            "name = \"package_fixture\"\nversion = \"0.1.0\"\nedition = 2021\n",
        );
        f.put(
            &format!("{project}/main.mika"),
            "import { answer } from \"pkg:math\"\nfunc main(){ println(answer()) }",
        );
        okay(f.cli(
            project,
            &[
                "package",
                "add",
                "math",
                "https://github.com/Example/Math.git",
                "--rev",
                REV,
            ],
        ));
        okay(f.cli(project, &["package", "install"]));
        assert!(okay(f.cli(project, &["package", "list"])).contains(REV));
        assert_eq!(
            okay(f.cli(project, &["run", "--backend", "vm", "main.mika"])).trim(),
            "42"
        );
        #[cfg(all(
            target_arch = "x86_64",
            any(target_os = "linux", target_os = "windows")
        ))]
        {
            assert_eq!(okay(f.cli(project, &["run", "main.mika"])).trim(), "42");
            let output = if cfg!(windows) {
                "native.exe"
            } else {
                "native"
            };
            okay(f.cli(project, &["build", "main.mika", "-o", output]));
            assert_eq!(
                okay(
                    Command::new(f.0.join(project).join(output))
                        .output()
                        .unwrap()
                )
                .trim(),
                "42"
            );
        }
    }
    assert_eq!(
        fs::read(f.0.join("one/mikasa-packages.lock")).unwrap(),
        fs::read(f.0.join("two/mikasa-packages.lock")).unwrap()
    );
    let snapshot = lib.parent().unwrap();
    assert_eq!(fs::read_dir(snapshot.parent().unwrap()).unwrap().count(), 1);
    f.put(
        "one/private.mika",
        "import { private } from \"pkg:math\"\nfunc main(){ println(private()) }",
    );
    denied(
        f.cli("one", &["run", "--backend", "vm", "private.mika"]),
        "does not publicly export",
    );
    // Compilation must not re-download a locked but absent snapshot.
    let moved = snapshot.with_extension("removed");
    fs::rename(snapshot, &moved).unwrap();
    denied(
        f.cli("one", &["run", "--backend", "vm", "main.mika"]),
        "package is not cached",
    );
    fs::rename(&moved, snapshot).unwrap();
    // Tampering is diagnosed before native execution.
    fs::write(&lib, "pub func int answer(){ return 99 }").unwrap();
    denied(
        f.cli("one", &["run", "--backend", "vm", "main.mika"]),
        "digest differs",
    );
    okay(f.cli("two", &["package", "remove", "math"]));
    assert!(
        lib.is_file(),
        "shared source must survive removing project dependency"
    );
    denied(
        f.cli("two", &["run", "--backend", "vm", "main.mika"]),
        "not pinned",
    );
}
#[test]
fn missing_cache_and_unsafe_input_do_not_create_a_lock() {
    let f = Fixture::new();
    f.put(
        "app/properties.kson",
        "name = \"app\"\nversion = \"0.1.0\"\nedition = 2021\n",
    );
    denied(
        f.cli(
            "app",
            &["package", "add", "demo", "file:///etc/passwd", "--rev", REV],
        ),
        "expected https",
    );
    denied(
        f.cli(
            "app",
            &[
                "package",
                "add",
                "demo",
                "https://github.com/owner/repo",
                "--rev",
                "main",
            ],
        ),
        "full 40-character",
    );
    denied(
        f.cli(
            "app",
            &[
                "package",
                "add",
                "demo",
                "https://github.com/owner/repo",
                "--rev",
                REV,
                "--entry",
                "../lib.mika",
            ],
        ),
        "safe relative",
    );
    assert!(!f.0.join("app/mikasa-packages.lock").exists());
    f.put(
        "app/main.mika",
        "import { f } from \"pkg:demo\"\nfunc main(){ println(f()) }",
    );
    denied(
        f.cli("app", &["run", "--backend", "vm", "main.mika"]),
        "not pinned",
    );
}

#[test]
fn package_cannot_import_source_outside_its_pinned_tree() {
    let f = Fixture::new();
    f.put(
        "app/properties.kson",
        "name = \"app\"\nversion = \"0.1.0\"\nedition = 2021\n",
    );
    f.put(&format!("cache/example/escape/{REV}/lib.mika"),"import { forbidden } from \"../outside.mika\"\npub func int answer() { return forbidden() }");
    f.put(
        "cache/example/escape/outside.mika",
        "pub func int forbidden() { return 99 }",
    );
    f.put(
        "app/main.mika",
        "import { answer } from \"pkg:escape\"\nfunc main(){ println(answer()) }",
    );
    okay(f.cli(
        "app",
        &[
            "package",
            "add",
            "escape",
            "https://github.com/example/escape",
            "--rev",
            REV,
        ],
    ));
    denied(
        f.cli("app", &["run", "--backend", "vm", "main.mika"]),
        "must stay within the pinned source tree",
    );
}
