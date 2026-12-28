//! `& | ^ << >>` and their assignments give one answer on every engine.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs, process};

const EXPECTED: &str = "1193046 18 52 86\n2\n10\n11\n176\n44\n355\n-3\n24\n-9223372036854775808\n13\nfalse\ntrue\nfalse\n";

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let dir = env::temp_dir().join(format!("astra-bits-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What the VM, the JIT and the AOT program did with `main`.
fn engines(dir: &Dir, main: &Path) -> Vec<(&'static str, Output)> {
    let astra = |mode: &str| {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .arg(mode)
            .arg(main)
            .output()
            .unwrap()
    };
    let exe = dir.0.join(format!("bits{}", env::consts::EXE_SUFFIX));
    let _ = fs::remove_file(&exe);
    let can_run = cfg!(all(
        target_arch = "x86_64",
        any(target_os = "linux", windows)
    ));
    let mut builder = Command::new(env!("CARGO_BIN_EXE_astra"));
    builder.arg("native");
    if !can_run {
        builder.args(["--target", "linux-x86_64"]);
    }
    let built = builder.arg(main).arg("-o").arg(&exe).output().unwrap();
    assert!(built.status.success(), "{built:?}");
    let mut all = vec![("vm", astra("run"))];
    if can_run {
        all.push(("aot", Command::new(&exe).output().unwrap()));
    } else {
        assert!(fs::read(&exe).unwrap().starts_with(b"\x7fELF"));
    }
    if cfg!(feature = "jit") {
        all.push(("jit", astra("jit")));
    }
    all
}

#[test]
fn every_engine_agrees() {
    let dir = Dir::new("agree");
    let main = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/bits.mika");
    for (name, out) in engines(&dir, &main) {
        assert!(out.status.success(), "{name}: {out:?}");
        let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        assert_eq!(text, EXPECTED, "{name}");
    }
}

#[test]
fn a_shift_outside_the_integer_stops_every_engine() {
    let dir = Dir::new("range");
    let main = dir.0.join("main.mika");
    for shift in ["1 << by", "1 >> by", "1 << 64", "1 >> -1"] {
        for by in ["64", "-1"] {
            let source = format!(
                "func int amount() {{\n    return {by}\n}}\nfunc main() {{\n    let by = amount()\n    println({shift})\n}}\n"
            );
            fs::write(&main, source).unwrap();
            for (name, out) in engines(&dir, &main) {
                assert!(!out.status.success(), "{name} {shift} {by}: {out:?}");
                assert!(out.stdout.is_empty(), "{name} {shift} {by}: {out:?}");
            }
        }
    }
}
