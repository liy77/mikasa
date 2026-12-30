//! `mikasa run` keeps the compiled program: a change of any source must still be seen at once.
#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]

use std::{fs, path::Path, process::Command};

fn run(dir: &Path, services: bool) -> String {
    let mut run = Command::new(env!("CARGO_BIN_EXE_mikasa"));
    run.current_dir(dir)
        .env("ASTRA_CACHE_DIR", dir.join("cache"))
        .arg("run");
    if services {
        run.arg("--services");
    }
    let out = run.arg("main.mika").output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn kept(dir: &Path) -> usize {
    fs::read_dir(dir.join("cache").join("run")).map_or(0, |list| list.count())
}

#[test]
fn a_program_with_warnings_warns_at_every_run() {
    let dir = std::env::temp_dir().join(format!("mikasa-run-cache-warn-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("part.mika"),
        "@deprecated(\"Use next\") pub func int old() { return 3 }\n",
    )
    .unwrap();
    fs::write(
        dir.join("main.mika"),
        "import { old } from part\nfunc main() {\n    println(old())\n}\n",
    )
    .unwrap();
    for _ in 0..2 {
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&dir)
            .env("ASTRA_CACHE_DIR", dir.join("cache"))
            .args(["run", "main.mika"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && said.contains("deprecated: old: Use next"),
            "{said}"
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_change_in_any_source_is_seen_by_the_next_run() {
    for services in [false, true] {
        let dir = std::env::temp_dir().join(format!(
            "mikasa-run-cache-cli-{services}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
        let time = if services {
            "\n    _now = System::monotonic_millis()"
        } else {
            ""
        };
        let import = if services {
            "import { System } from @system\n"
        } else {
            ""
        };
        file("part.mika", "pub func int value() { return 41 }\n");
        file(
            "main.mika",
            &format!("{import}import {{ value }} from \"./part.mika\"\nfunc void main() {{{time}\n    println(value())\n}}\n"),
        );
        assert_eq!(run(&dir, services), "41");
        assert_eq!(kept(&dir), 1, "the program is kept");
        assert_eq!(run(&dir, services), "41");
        file("part.mika", "pub func int value() { return 42 }\n");
        assert_eq!(run(&dir, services), "42");
        assert_eq!(kept(&dir), 1, "in the place of the old one");
        file("part.mika", "pub func int value() { return }\n");
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&dir)
            .env("ASTRA_CACHE_DIR", dir.join("cache"))
            .args(["run", "main.mika"])
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "a broken program does not run its old image"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_new_crate_boundary_is_seen_by_the_next_run() {
    let dir = std::env::temp_dir().join(format!("mikasa-run-cache-crate-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).unwrap();
    let manifest = "name = 'app'\nversion = '0.1.0'\n";
    fs::write(dir.join("properties.kson"), manifest).unwrap();
    fs::write(
        dir.join("sub/module.mika"),
        "pub(crate) func int restricted() { return 7 }\n",
    )
    .unwrap();
    fs::write(
        dir.join("main.mika"),
        "import { restricted } from sub/module\nfunc main() { println(restricted()) }\n",
    )
    .unwrap();
    assert_eq!(run(&dir, false), "7");
    assert_eq!(run(&dir, false), "7");
    fs::write(dir.join("sub/properties.kson"), manifest).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&dir)
        .env("ASTRA_CACHE_DIR", dir.join("cache"))
        .args(["run", "main.mika"])
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "the cached program crossed a crate boundary"
    );
    fs::remove_dir_all(dir).unwrap();
}
