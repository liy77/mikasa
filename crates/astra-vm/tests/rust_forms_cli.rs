//! The same program on the VM and as a standalone native executable.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{env, fs, path::PathBuf, process::Command};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn dir(name: &str) -> Dir {
    let d = Dir(env::temp_dir().join(format!("mikasa-{name}-{}", std::process::id())));
    let _ = fs::remove_dir_all(&d.0);
    fs::create_dir(&d.0).unwrap();
    d
}

const EXPECTED: &str = "12\n1\n400\n8\n3\n9\n20\nluna\ntwelve\n7\n5\n4\n";

#[test]
fn constants_let_and_match_give_the_same_result_on_vm_and_aot() {
    let d = dir("rust-forms");
    let source = d.0.join("main.mika");
    fs::write(
        &source,
        include_str!("../../../examples/native/rust_forms.mika"),
    )
    .unwrap();
    let astra = env!("CARGO_BIN_EXE_astra");
    let exe = d.0.join(format!("main{}", env::consts::EXE_SUFFIX));
    let vm = Command::new(astra)
        .arg("run")
        .arg(&source)
        .output()
        .unwrap();
    let built = Command::new(astra)
        .arg("native")
        .arg(&source)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let native = Command::new(&exe).output().unwrap();
    for out in [vm, native] {
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            EXPECTED
        );
    }
}

#[test]
fn constants_and_enums_cross_files_and_mistakes_are_named() {
    let d = dir("rust-forms-files");
    fs::write(
        d.0.join("shapes.mika"),
        "pub const SIDES: int = 4\npub enum Shape { Dot, Rect { w: int, h: int } }\n",
    )
    .unwrap();
    let main = d.0.join("main.mika");
    let run = |body: &str| {
        fs::write(&main, body).unwrap();
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .arg("run")
            .arg(&main)
            .output()
            .unwrap()
    };
    let import = "import { SIDES, Shape } from \"./shapes.mika\"\n";
    let out = run(&format!("{import}func int area(s: Shape) {{ match s {{ Shape::Rect {{ h, .. }} => h*SIDES, Shape::Dot => 0 }} }}\nfunc main() {{ println(area(Shape::Rect {{ w: 1, h: 2 }})) }}\n"));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), "8");
    // A local name hides a constant.
    let out = run(&format!("{import}func int f(SIDES: int) {{ return SIDES }}\nfunc main() {{ println(f(9)+SIDES) }}\n"));
    assert_eq!(String::from_utf8(out.stdout).unwrap().trim(), "13");
    for (body, message) in [
        ("const A: int = B\nconst B: int = A\nfunc main() { println(A) }", "depends on itself"),
        ("const A: int = 1\nconst A: int = 2\nfunc main() { println(A) }", "declared twice"),
        ("static N: int = f()\nfunc int f() { return 1 }\nfunc main() { println(N) }", "needs a literal value"),
        ("enum E { V { a: int, b: int } }\nfunc main() { match (E::V { a: 1, b: 2 }) { E::V { a } => println(a) } }", "leaves fields out"),
        ("enum E { V { a: int } }\nfunc main() { x = E::V { c: 1 } }", "needs `a`"),
        ("func main() { let Some(x) = f() }", "may not match"),
        ("func main() { match 2.5 { 1.5..=3.5 => println(1), _ => println(2) } }", "whole numbers"),
    ] {
        let out = run(body);
        assert!(!out.status.success(), "{body}");
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(text.contains(message), "{body}: {text}");
    }
}
