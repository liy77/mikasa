use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-import-alias-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("main.mika"), source).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'alias_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .args(args)
            .output()
            .unwrap()
    }
    fn write(&self, name: &str, source: &str) {
        fs::write(self.0.join(name), source).unwrap();
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn stdout(out: Output) -> String {
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
fn routes(project: &Project, expected: &str, owned: bool) {
    assert_eq!(stdout(project.run(&["vm", "run", "main.mika"])), expected);
    if owned {
        assert_eq!(
            stdout(project.run(&["vm", "run", "--owned", "main.mika"])),
            expected
        );
    }
    stdout(project.run(&["vm", "build", "main.mika"]));
    assert_eq!(stdout(project.run(&["vm", "run", "main.ast"])), expected);
    stdout(project.run(&[
        "build",
        "--backend",
        "rust",
        if owned { "." } else { "main.mika" },
    ]));
    let output = Command::new("cargo")
        .current_dir(project.0.join("dist/rust"))
        .env("CARGO_TARGET_DIR", project.0.join("rust-target"))
        .env_remove("CARGO_BUILD_TARGET")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(stdout(output), expected);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    {
        let exe = if cfg!(windows) {
            "standalone.exe"
        } else {
            "standalone"
        };
        let target = if cfg!(windows) {
            "windows-x86_64"
        } else {
            "linux-x86_64"
        };
        stdout(project.run(&[
            "vm",
            "build",
            "main.mika",
            "--native",
            "--target",
            target,
            "-o",
            exe,
        ]));
        assert_eq!(
            stdout(
                Command::new(project.0.join(exe))
                    .current_dir(&project.0)
                    .output()
                    .unwrap()
            ),
            expected
        );
    }
    if cfg!(feature = "jit") {
        assert_eq!(stdout(project.run(&["vm", "jit", "main.mika"])), expected);
    }
}
#[test]
fn reserved_library_named_alias_executes_same_code() {
    let project = Project::new(
        r#"
import { min as smaller, max, min as again } from @cmp
func int echo(smaller: int) { return smaller }
func main() {
    println(smaller(7, 2))
    println(again(9, max(4, 5)))
    println(echo(41))
}
"#,
    );
    routes(&project, "2\n5\n41\n", false);
}
#[test]
fn project_local_named_alias_uses_real_declaration() {
    let project = Project::new(
        r#"
import { double as twice, Counter as Tally } from "./calc"
func main() {
    println(twice(21))
    counter: Tally = Tally::new(21)
    println(counter.twice())
}
"#,
    );
    project.write(
        "calc.mika",
        r#"pub func int double(x: int) { return x * 2 }
class Counter {
    value: int
    Counter(value: int) { self.value = value }
    int twice() { return self.value * 2 }
}
"#,
    );
    routes(&project, "42\n42\n", true);
}
#[test]
fn unknown_export_alias_cannot_bind_to_unrelated_module() {
    let project=Project::new("import { missing as chosen } from calc\nimport * from other\nfunc main() { println(chosen(2)) }\n");
    project.write("calc.mika", "pub func int real(x: int) { return x }\n");
    project.write(
        "other.mika",
        "pub func int missing(x: int) { return x * 2 }\n",
    );
    let out = project.run(&["vm", "run", "main.mika"]);
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("does not export aliased name"),
        "{out:?}"
    );
}
