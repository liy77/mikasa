// Same source through real Mikasa CLI entry points, not a text-matching check.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(args)
        .output()
        .unwrap()
}
fn warnings(out: &Output) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        stderr.matches("deprecated: legacy: Use next").count(),
        1,
        "{stderr}"
    );
    assert_eq!(
        stderr.matches("deprecated: Test.old: Use new prop").count(),
        2,
        "{stderr}"
    );
    assert_eq!(
        stderr.matches("deprecated: unused_old").count(),
        0,
        "{stderr}"
    );
    assert!(!stderr.contains("deprecated: Other.old"), "{stderr}");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("deprecated:"));
}
#[test]
fn deprecated_usage_warns_on_real_cli_backends() {
    let root =
        Fixture(env::temp_dir().join(format!("mikasa-deprecated-cli-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    fs::write(
        root.0.join("properties.kson"),
        "name = 'deprecated_fixture'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        root.0.join("helper.mika"),
        r#"@deprecated("Use next") pub func int old() { return 3 }
pub func int next() { return 4 }
"#,
    )
    .unwrap();
    fs::write(
        root.0.join("main.mika"),
        r#"import { old as legacy, next } from helper
@deprecated func int unused_old() { return 8 }
class Test { @deprecated("Use new prop") old: int; new_value: int; }
class Other { old: int; }
func int shadow(legacy: int) { return legacy }
func main() {
    t = Test { old: 1, new_value: 2 }
    o = Other { old: 2 }
    println(legacy() + t.old + o.old + shadow(1) + next())
}
"#,
    )
    .unwrap();
    // Fast check may format diagnostics in its own report, unlike run/build.
    let check = cli(&root.0, &["check", "main.mika"]);
    assert!(check.status.success(), "{check:?}");
    let report = format!(
        "{}{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(report.contains("deprecated: legacy: Use next"), "{report}");
    assert!(
        report.contains("deprecated: Test.old: Use new prop"),
        "{report}"
    );
    assert!(!report.contains("deprecated: unused_old"), "{report}");
    #[allow(unused_mut)]
    let mut routes = vec![
        vec!["vm", "run", "main.mika"],
        vec!["vm", "run", "--owned", "main.mika"],
    ];
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    routes.push(vec!["run", "--backend", "native", "main.mika"]);
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    routes.push(vec!["run", "--backend", "jit", "main.mika"]);
    for args in routes {
        let out = cli(&root.0, &args);
        warnings(&out);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "11\n",
            "{args:?}: {out:?}"
        );
    }
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let out = cli(
            &root.0,
            &["build", "--backend", "native", "main.mika", "-o", "app"],
        );
        warnings(&out);
    }
    let out = cli(&root.0, &["build", "--backend", "rust", "."]);
    warnings(&out);
    let out = Command::new("cargo")
        .current_dir(root.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", root.0.join("rust-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "11\n"
    );
}

#[test]
fn default_check_counts_deprecations_and_can_deny_warnings() {
    let root =
        Fixture(env::temp_dir().join(format!("mikasa-deprecated-deny-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    fs::write(
        root.0.join("main.mika"),
        r#"@deprecated("Use function b instead") func void a() {}
func void b() {}
class Test {
    @deprecated("Use new prop instead") old: int
    new: int
}
func main() {
    a()
    b()
    t = Test { old: 1, new: 2 }
    println(t.old)
    println(t.new)
}
"#,
    )
    .unwrap();
    let normal = cli(&root.0, &["check", "main.mika"]);
    assert!(normal.status.success(), "{normal:?}");
    let summary = format!(
        "{}{}",
        String::from_utf8_lossy(&normal.stdout),
        String::from_utf8_lossy(&normal.stderr)
    );
    assert!(summary.contains("3 warning(s)"), "{summary}");
    let denied = cli(&root.0, &["check", "--deny-warnings", "main.mika"]);
    assert!(!denied.status.success(), "{denied:?}");
    let summary = format!(
        "{}{}",
        String::from_utf8_lossy(&denied.stdout),
        String::from_utf8_lossy(&denied.stderr)
    );
    assert!(summary.contains("3 warning(s)"), "{summary}");
}
