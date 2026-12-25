//! A restricted `which` call needs env+fs, not a helper process.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = env::temp_dir().join(format!(
                "mikasa-path-lookup-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => panic!("{}: {err}", path.display()),
            }
        }
    }

    fn put(&self, name: &str, source: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, source).unwrap();
        path
    }

    fn mikasa(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        command
            .current_dir(&self.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true");
        command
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
        "status={} stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

fn exe_fixture(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.EXE")
    } else {
        name.into()
    }
}

fn make_candidate(fixture: &Fixture, name: &str) -> PathBuf {
    // This is an inert file, not a program or a script.
    let path = fixture.put(&exe_fixture(name), "fixture");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

fn display(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

#[test]
fn literal_which_agrees_in_the_vm_artifact_and_generated_rust_without_shell_on_path() {
    let f = Fixture::new();
    f.put(
        "properties.kson",
        "name = 'mikasa_lookup_cli'\nversion = '0.1.0'\nedition = 2021\n",
    );
    let found_first = make_candidate(&f, "bin one/space tool");
    make_candidate(&f, "bin two/space tool");
    let found_later = make_candidate(&f, "bin two/later tool");
    f.put("bin two/notes file", "not runnable");
    fs::create_dir(f.0.join(exe_fixture("bin one/folder"))).unwrap();
    f.put(
        "main.mika",
        r#"
import { which } from mika
#[needs(io, env, fs)]
func main() {
    println(which("space tool"))
    println(which("later tool"))
    println(which("bin two/space tool"))
    println(which("notes file"))
    println(which("folder"))
    println(which("absent"))
}
"#,
    );

    let search = env::join_paths([f.0.join("bin one"), f.0.join("bin two")]).unwrap();
    let run = |command: &mut Command| {
        ok(command
            .current_dir(&f.0)
            .env("PATH", &search)
            .env("PATHEXT", ".EXE")
            .output()
            .unwrap())
        .replace('\\', "/")
    };
    let expected = format!(
        "{}\n{}\n{}\n\n\n\n",
        display(&found_first),
        display(&found_later),
        exe_fixture("bin two/space tool"),
    );
    assert_eq!(run(f.mikasa().args(["vm", "run", "main.mika"])), expected);
    ok(f.mikasa()
        .args(["vm", "build", "main.mika"])
        .output()
        .unwrap());
    assert_eq!(run(f.mikasa().args(["vm", "run", "main.ast"])), expected);

    // Build before restricting PATH, then run the actual compiled program
    // with the same environment as the VM on this host.
    ok(f.mikasa()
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
    let program = target
        .join("debug")
        .join(format!("mikasa_lookup_cli{}", env::consts::EXE_SUFFIX));
    assert_eq!(run(&mut Command::new(program)), expected);
}

#[test]
fn both_entry_points_require_each_declared_which_capability() {
    let f = Fixture::new();
    f.put(
        "properties.kson",
        "name = 'mikasa_lookup_cli'\nversion = '0.1.0'\nedition = 2021\n",
    );
    for (granted, denied) in [("env", "fs"), ("fs", "env")] {
        f.put(
            "main.mika",
            &format!(
                "import {{ which }} from mika\n#[needs({granted})]\nfunc string find() {{ return which(\"fixture\"); }}\n"
            ),
        );
        for args in [
            &["vm", "run", "main.mika"][..],
            &["build", "--backend", "rust", "main.mika"][..],
        ] {
            let result = f.mikasa().args(args).output().unwrap();
            assert!(!result.status.success(), "unexpected success for {args:?}");
            let error = String::from_utf8_lossy(&result.stderr);
            assert!(
                error.contains(&format!("requires capability {denied}")),
                "{error}"
            );
        }
    }
}
