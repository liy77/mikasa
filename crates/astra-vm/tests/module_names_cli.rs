//! Modules by name: `self`, `{*}`, an alias, equal export names and cycles, on the VM and AOT.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{env, fs, process::Command};

const SHAPES: &str = "const LIMIT: int = 7
pub enum Kind { Small, Big(int) }
pub struct Shape { pub side: int }
impl Shape {
    pub func Shape new(side: int) { return Shape { side: side } }
    pub func int area(&self) { return self.side * self.side + helper() }
}
func int helper() { return 0 }
pub func int double(x: int) { return x * 2 }
pub func Kind kind(x: int) { if x > LIMIT { return Kind::Big(x) } return Kind::Small }
";

fn run(name: &str, files: &[(&str, &str)]) -> [Result<String, String>; 2] {
    let dir = env::temp_dir().join(format!("astra-modules-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (file, source) in files {
        fs::write(dir.join(file), source).unwrap();
    }
    let read = |command: &mut Command| {
        let out = command.current_dir(&dir).output().unwrap();
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"))
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        }
    };
    let astra = env!("CARGO_BIN_EXE_astra");
    let exe = format!("main{}", env::consts::EXE_SUFFIX);
    let vm = read(Command::new(astra).args(["run", "main.mika"]));
    let native = read(Command::new(astra).args(["native", "main.mika", "-o", &exe]))
        .and_then(|_| read(&mut Command::new(dir.join(&exe))));
    let _ = fs::remove_dir_all(&dir);
    [vm, native]
}

fn prints(name: &str, files: &[(&str, &str)], expected: &str) {
    for out in run(name, files) {
        assert_eq!(out.as_deref(), Ok(expected), "{name}");
    }
}

#[test]
fn a_module_is_used_by_its_name() {
    let main = "import {self, Shape} from \"./shapes.mika\"
func int side(shape: shapes::Shape) { return shape.side }
func main() {
    s = Shape::new(3)
    t = shapes::Shape::new(4)
    println(s.area() + t.area())
    println(side(t) + shapes::double(4))
    match shapes::kind(9) { shapes::Kind::Big(n) => println(n), shapes::Kind::Small => println(0) }
}
";
    prints(
        "self",
        &[("shapes.mika", SHAPES), ("main.mika", main)],
        "25\n12\n9\n",
    );
    prints(
        "alias",
        &[
            ("shapes.mika", SHAPES),
            (
                "main.mika",
                "import sh from \"./shapes.mika\"\nfunc main() { println(sh::double(4)) }\n",
            ),
        ],
        "8\n",
    );
    prints(
        "glob",
        &[
            ("shapes.mika", SHAPES),
            (
                "main.mika",
                "import {*} from \"./shapes.mika\"\nfunc main() { println(double(4) + Shape::new(2).area()) }\n",
            ),
        ],
        "12\n",
    );
}

#[test]
fn equal_exports_and_cycles() {
    let one = "pub func int open() { return 1 }\n";
    let two = "pub func int open() { return 2 }\npub func int twice() { return open() * 2 }\n";
    prints(
        "equal",
        &[
            ("a.mika", one),
            ("b.mika", two),
            ("main.mika", "import {self} from \"./a.mika\"\nimport {self} from \"./b.mika\"\nfunc main() { println(a::open() * 100 + b::open() * 10 + b::twice()) }\n"),
        ],
        "124\n",
    );
    // Taken from both, the name has no single meaning.
    for out in run(
        "clash",
        &[
            ("a.mika", one),
            ("b.mika", two),
            ("main.mika", "import {open} from \"./a.mika\"\nimport {open} from \"./b.mika\"\nfunc main() { println(open()) }\n"),
        ],
    ) {
        assert!(out.as_ref().is_err_and(|e| e.contains("\"open\"")), "{out:?}");
    }
    prints(
        "cycle",
        &[
            ("a.mika", "import {self} from \"./b.mika\"\npub func int one() { return 1 }\npub func int three() { return b::two() + 1 }\n"),
            ("b.mika", "import {self} from \"./a.mika\"\npub func int two() { return a::one() + 1 }\n"),
            ("main.mika", "import {self} from \"./a.mika\"\nfunc main() { println(a::three()) }\n"),
        ],
        "3\n",
    );
}
