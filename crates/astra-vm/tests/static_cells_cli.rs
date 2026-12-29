//! `static` items the program changes, on the VM and as a standalone native executable.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
};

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
fn astra(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(args)
        .output()
        .unwrap()
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap().replace("\r\n", "\n")
}

/// Runs `source` both ways and checks that they print `expected`.
fn both(d: &Dir, source: &str, expected: &str) {
    let main = d.0.join("main.mika");
    let exe = d.0.join(format!("main{}", env::consts::EXE_SUFFIX));
    fs::write(&main, source).unwrap();
    // The compiler never overwrites a program.
    let _ = fs::remove_file(&exe);
    let vm = astra(&["run".as_ref(), main.as_ref()]);
    let built = astra(&[
        "native".as_ref(),
        main.as_ref(),
        "-o".as_ref(),
        exe.as_ref(),
    ]);
    assert!(built.status.success(), "{built:?}");
    let native = Command::new(&exe).output().unwrap();
    for out in [vm, native] {
        assert!(out.status.success(), "{out:?}");
        assert_eq!(text(out.stdout), expected);
    }
}

#[test]
fn statics_keep_their_value_on_vm_and_aot() {
    let d = dir("statics");
    both(
        &d,
        include_str!("../../../examples/native/statics.mika"),
        "85\n10\n1\n1.5\nwas busy\nfalse\n7\n10\n9\n-1\n2147483647\n-2147483648\n3\n",
    );
    // The statements of the file run after the first values are in place, before `main`.
    both(
        &d,
        "static mut N: int = 4\nN += 1\nfunc main() { println(N) }\n",
        "5\n",
    );
    // A static nobody changes is still a constant, also in a pattern.
    both(
        &d,
        "static TWO: int = 2\nfunc main() { match 2 { TWO => println(\"two\"), _ => println(\"no\") } }\n",
        "two\n",
    );
}

#[test]
fn statics_work_in_modules_and_beside_records() {
    let d = dir("statics-modules");
    fs::write(
        d.0.join("cell.mika"),
        "static mut VALUE: int = 1\npub func void put(v: int) { VALUE = v }\npub func int get() { return VALUE }\n",
    )
    .unwrap();
    both(
        &d,
        "import { put, get } from cell\nfunc main() { println(get()); put(9); println(get()) }\n",
        "1\n9\n",
    );
    both(
        &d,
        "struct Pair { a: int, b: int }\nstatic mut N: int = 2\nfunc int sum(p: Pair) { return p.a + p.b + N }\nfunc main() { N = 5; println(sum(Pair { a: 1, b: 2 })) }\n",
        "8\n",
    );
}

#[test]
fn statics_that_cannot_change_say_why() {
    let d = dir("statics-errors");
    let main = d.0.join("main.mika");
    let atomic = "import { AtomicBool, Ordering } from @atomic\nstatic A: AtomicBool = AtomicBool::new(false)\n";
    for (source, message) in [
        (
            "static mut S: str = \"a\"\nfunc main() { S = \"b\" }".to_owned(),
            "only int, bool, f64 and atomic",
        ),
        (
            format!("{atomic}func main() {{ println(A) }}"),
            "with `load`",
        ),
        (
            format!("{atomic}func main() {{ A.fetch_add(1, Ordering::SeqCst) }}"),
            "is not one of",
        ),
        (
            "static mut N: int = f()\nfunc int f() { return 1 }\nfunc main() { N = 2 }".to_owned(),
            "needs a constant value",
        ),
    ] {
        fs::write(&main, &source).unwrap();
        for args in [
            vec!["run".as_ref(), main.as_os_str()],
            vec!["check".as_ref(), "--native".as_ref(), main.as_os_str()],
        ] {
            let out = astra(&args);
            assert!(!out.status.success(), "{source}");
            let err = text(out.stderr);
            assert!(err.contains(message), "{source}: {err}");
        }
    }
    // What the program changes is not pure.
    fs::write(
        &main,
        "static mut N: int = 0\nfunc Pure<int> f() { N += 1\n return N }\nfunc main() { println(f()) }",
    )
    .unwrap();
    let out = astra(&["check".as_ref(), "--native".as_ref(), main.as_ref()]);
    assert!(text(out.stderr).contains("Pure function"));
}
