//! Real source → Astra backends with no interpreter fallback for native/JIT.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn new(source: &str) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-generic-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("main.mika"), source).unwrap();
        Self(path)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SOURCE: &str = r#"
import { first } from lib
func<U> U bounce(x: U, n: int) {
    local: U = x
    if n <= 0 { return first::<U,U>(local, local) }
    return bounce::<U>(local, n - 1)
}
func bool passthrough<T>(x: T, known: bool) { return known }
func main() {
    println(bounce::<int>(42, 3))
    println(bounce::<string>("Mikasa", 2))
    println(first::<bool,int>(true, 0))
    println(passthrough::<int>(17, false))
}
"#;

fn fixture() -> Project {
    let p = Project::new(SOURCE);
    fs::write(
        p.0.join("lib.mika"),
        "pub func<A,B> A first(value: A, other: B) { return value }",
    )
    .unwrap();
    p
}

#[test]
fn runs_generic_instances_from_source_and_portable_ast_without_the_source() {
    let p = fixture();
    let expected = b"42\nMikasa\ntrue\nfalse\n";
    let vm = p.run(&["run", "main.mika"]);
    assert!(vm.status.success(), "{vm:?}");
    assert_eq!(vm.stdout, expected);
    let build = p.run(&["build", "main.mika", "-o", "program.ast"]);
    assert!(build.status.success(), "{build:?}");
    fs::remove_file(p.0.join("main.mika")).unwrap();
    fs::remove_file(p.0.join("lib.mika")).unwrap();
    let artifact = p.run(&["run", "program.ast"]);
    assert!(artifact.status.success(), "{artifact:?}");
    assert_eq!(artifact.stdout, expected);
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn native_and_jit_check_the_same_recursive_imported_specializations() {
    let p = fixture();
    let build = p.run(&["build", "main.mika", "--native", "-o", "program.exe"]);
    assert!(build.status.success(), "{build:?}");
    let native = Command::new(p.0.join("program.exe"))
        .current_dir(&p.0)
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(native.stdout, b"42\nMikasa\ntrue\nfalse\n");
    #[cfg(feature = "jit")]
    {
        let jit = p.run(&["jit", "main.mika"]);
        assert!(jit.status.success(), "{jit:?}");
        assert_eq!(jit.stdout, native.stdout);
    }
}

#[test]
fn rejects_unsound_specializations_and_unused_unsafe_templates() {
    for (source, diagnostic) in [
        (
            "func<T> T id(x: T) { return x }\nprintln(id(1))",
            "explicit type arguments",
        ),
        (
            "func<T> T id(x: T) { return x }\nprintln(id::<Vec<string>>(1))",
            "unsupported generic argument",
        ),
        (
            "func<T,U> T id(x: T) { return x }\nprintln(id::<int>(1))",
            "expects 2 type arguments",
        ),
        (
            "func<T> T id(x: T) { return x }\nprintln(id::<int>())",
            "expects 1 arguments",
        ),
        (
            "func<T> T id(x: T) { return x }\nprintln(id::<bool>(1))",
            "function argument",
        ),
        (
            "func<T> T id(x: T) { return false }\nprintln(id::<int>(1))",
            "return value",
        ),
        (
            "func<T,T> T id(x: T) { return x }\nprintln(0)",
            "duplicate type parameter",
        ),
        (
            "func<T> T id(x: T) { unsafe { println(x) }; return x }\nprintln(0)",
            "unsafe blocks",
        ),
        (
            "func<T> Pure<T> id(x: T) { println(x); return x }\nprintln(id::<int>(1))",
            "Pure function",
        ),
    ] {
        let p = Project::new(source);
        let native = p.run(&["check", "main.mika", "--native", "--target", "linux-x86_64"]);
        assert!(!native.status.success(), "{source}: {native:?}");
        assert!(native.stdout.is_empty(), "{source}: {native:?}");
        assert!(
            String::from_utf8_lossy(&native.stderr).contains(diagnostic),
            "{source}: {diagnostic}: {native:?}"
        );
        #[cfg(all(
            feature = "jit",
            target_arch = "x86_64",
            any(target_os = "linux", target_os = "windows")
        ))]
        {
            let jit = p.run(&["jit", "main.mika"]);
            assert!(!jit.status.success(), "{source}: {jit:?}");
            assert!(jit.stdout.is_empty(), "{source}: {jit:?}");
            assert!(
                String::from_utf8_lossy(&jit.stderr).contains(diagnostic),
                "{source}: {diagnostic}: {jit:?}"
            );
        }
    }
}

#[test]
fn vm_checks_explicit_instance_arguments_and_capabilities_fail_closed() {
    let p = Project::new("func<T> T id(x: T) { return x }\nprintln(id::<bool>(1))");
    let bad = p.run(&["run", "main.mika"]);
    assert!(!bad.status.success(), "{bad:?}");
    assert!(bad.stdout.is_empty(), "{bad:?}");
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("requires bool"),
        "{bad:?}"
    );

    let p = Project::new(
        r#"
func<T> T hidden(x: T) { println(x); return x }
#[needs()]
func int called() { return hidden::<int>(1) }
println(called())
"#,
    );
    let bad = p.run(&["check", "main.mika", "--native", "--target", "linux-x86_64"]);
    assert!(!bad.status.success(), "{bad:?}");
    assert!(bad.stdout.is_empty(), "{bad:?}");
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("opaque generic"),
        "{bad:?}"
    );
}

#[test]
fn a_same_named_foreign_or_unresolved_import_is_never_removed() {
    for module in ["foreign", "missing"] {
        let source = format!(
            "import {{ id }} from {module}\nfunc<T> T id(x: T) {{ return x }}\nprintln(id::<int>(1))"
        );
        let p = Project::new(&source);
        fs::write(p.0.join("foreign.rs"), "pub fn id(x: i64) -> i64 { x }").unwrap();
        let native = p.run(&["check", "main.mika", "--native", "--target", "linux-x86_64"]);
        assert!(!native.status.success(), "{module}: {native:?}");
        assert!(native.stdout.is_empty(), "{module}: {native:?}");
        let err = String::from_utf8_lossy(&native.stderr);
        assert!(
            if module == "foreign" {
                err.contains("Rust native adapter not prepared") && err.contains("mikasa rust bind")
            } else {
                err.contains("conflicts with generic function")
            },
            "{module}: {native:?}"
        );

        let vm = p.run(&["run", "main.mika"]);
        assert!(!vm.status.success(), "{module}: {vm:?}");
        assert!(vm.stdout.is_empty(), "{module}: {vm:?}");
        assert!(
            String::from_utf8_lossy(&vm.stderr).contains("conflicts with generic function"),
            "{module}: {vm:?}"
        );
    }
}

#[test]
fn bounds_the_number_of_generated_instances() {
    use std::fmt::Write;
    let mut source = String::new();
    for i in 0..257 {
        writeln!(source, "func<T> T id{i}(x: T) {{ return x }}").unwrap();
        writeln!(source, "println(id{i}::<int>(1))").unwrap();
    }
    let p = Project::new(&source);
    let out = p.run(&["check", "main.mika", "--native", "--target", "linux-x86_64"]);
    assert!(!out.status.success(), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("specialization limit"),
        "{out:?}"
    );
}

#[test]
fn transparent_aliases_expand_in_parameters_returns_and_owned_vector_locals() {
    let p = Project::new(
        r#"
import { Buffer, Word } from aliases
type Row<T> = Buffer<T>
func<T> Word<T> first(value: T) {
    mut row: Row<T> = Vec::new()
    row.push(value)
    return row[0]
}
func main() {
    println(first::<Word<int>>(42))
    println(first::<Word<bool>>(true))
}
"#,
    );
    fs::write(
        p.0.join("aliases.mika"),
        "pub type Buffer<T> = Vec<T>\npub type Word<T> = T\n",
    )
    .unwrap();
    let result = p.run(&["run", "main.mika"]);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"42\ntrue\n");

    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    {
        let owned = p.run(&["run", "--owned", "main.mika"]);
        assert!(owned.status.success(), "{owned:?}");
        assert_eq!(owned.stdout, result.stdout);
        let build = p.run(&["build", "main.mika", "--native", "-o", "program.exe"]);
        assert!(build.status.success(), "{build:?}");
        let native = Command::new(p.0.join("program.exe"))
            .current_dir(&p.0)
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        assert_eq!(native.stdout, result.stdout);
    }
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let jit = p.run(&["jit", "main.mika"]);
        assert!(jit.status.success(), "{jit:?}");
        assert_eq!(jit.stdout, result.stdout);
    }
}

#[test]
fn invalid_type_aliases_fail_closed_before_evaluation() {
    for (source, detail) in [
        (
            "type Left<T> = Right<T>\ntype Right<T> = Vec<Left<T>>\nprintln(1)",
            "cyclic type alias",
        ),
        (
            "type Row<T> = Vec<T>\nfunc main() { mut values: Row = [] }",
            "expects 1 arguments",
        ),
        (
            "type Row<T> = int\nprintln(1)",
            "unused alias type parameter",
        ),
        (
            "type Row<T> = Vec<T>\ntype Row<T> = T\nprintln(1)",
            "duplicate type alias",
        ),
        (
            "type Vec<T> = T\nprintln(1)",
            "reserved or duplicate type alias",
        ),
    ] {
        let p = Project::new(source);
        for out in [
            p.run(&["run", "main.mika"]),
            p.run(&["check", "main.mika", "--native", "--target", "linux-x86_64"]),
        ] {
            assert!(!out.status.success(), "{source}: {out:?}");
            assert!(out.stdout.is_empty(), "{source}: {out:?}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains(detail),
                "{source}: {out:?}"
            );
        }
    }
}

#[test]
fn explicit_vector_type_arguments_select_the_real_vm_instances() {
    let p = Project::new(
        r#"
type Buffer<T> = Vec<T>
func<T> T same(value: T) { return value }
func main() {
    ints = same::<Vec<int>>([10, 32])
    flags = same::<Buffer<bool>>([true, false])
    println(ints[0] + ints[1])
    println(flags[0], flags[1])
}
"#,
    );
    let result = p.run(&["run", "main.mika"]);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"42\ntrue false\n");
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn generic_owned_arguments_returns_and_tuple_aliases_compose() {
    let source = include_str!("../../../examples/mikasa/generic_owned_vectors.mika");
    let p = Project::new(source);
    let expected = b"42\ntrue\n";

    let vm = p.run(&["run", "--owned", "main.mika"]);
    assert!(vm.status.success(), "{vm:?}");
    assert_eq!(vm.stdout, expected);

    let build = p.run(&["build", "--native", "main.mika", "-o", "program.exe"]);
    assert!(build.status.success(), "{build:?}");
    let native = Command::new(p.0.join("program.exe"))
        .current_dir(&p.0)
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(native.stdout, expected);

    #[cfg(feature = "jit")]
    {
        let jit = p.run(&["jit", "main.mika"]);
        assert!(jit.status.success(), "{jit:?}");
        assert_eq!(jit.stdout, expected);
    }

    let negative = source.replace("    mut flags:", "    println(ints.len())\n    mut flags:");
    let negative = Project::new(&negative);
    for out in [
        negative.run(&["run", "--owned", "main.mika"]),
        negative.run(&["check", "--native", "main.mika"]),
    ] {
        assert!(!out.status.success(), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("moved"),
            "{out:?}"
        );
    }
}

#[test]
fn generic_pair_shapes_survive_all_astra_paths_and_frozen_bytecode() {
    let source = include_str!("../../../examples/mikasa/generic_pair_vectors.mika");
    let p = Project::new(source);
    let expected = b"42\ntrue\nfalse\n7\n12\ntrue\nfalse\n";

    for out in [
        p.run(&["run", "main.mika"]),
        p.run(&["run", "--owned", "main.mika"]),
    ] {
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, expected);
    }
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let build = p.run(&["build", "--native", "main.mika", "-o", "program.exe"]);
        assert!(build.status.success(), "{build:?}");
        let native = Command::new(p.0.join("program.exe"))
            .current_dir(&p.0)
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        assert_eq!(native.stdout, expected);
        #[cfg(feature = "jit")]
        {
            let jit = p.run(&["jit", "main.mika"]);
            assert!(jit.status.success(), "{jit:?}");
            assert_eq!(jit.stdout, expected);
        }
    }

    let build = p.run(&["build", "--owned", "main.mika", "-o", "frozen.ast"]);
    assert!(build.status.success(), "{build:?}");
    fs::remove_file(p.0.join("main.mika")).unwrap();
    let package = p.run(&["run", "--owned", "frozen.ast"]);
    assert!(package.status.success(), "{package:?}");
    assert_eq!(package.stdout, expected);
}

#[test]
fn a_generic_pair_boundary_never_accepts_another_logical_shape() {
    for wrong in ["Vec<(bool,int)> = [(true, 7)]", "Vec<int> = [1, 7]"] {
        let source = format!(
            "type Table<T> = Vec<(T,bool)>\nfunc<T> T relay(value: T) {{ return value }}\nfunc main() {{\n rows: {wrong}\n bad = relay::<Table<int>>(rows)\n println(1)\n}}"
        );
        let p = Project::new(&source);
        let plain = p.run(&["run", "main.mika"]);
        assert!(!plain.status.success(), "{source}: {plain:?}");
        assert!(plain.stdout.is_empty(), "{source}: {plain:?}");
        assert!(
            String::from_utf8_lossy(&plain.stderr).contains("requires Vec<(int,bool)>"),
            "{plain:?}"
        );
        for out in [
            p.run(&["run", "--owned", "main.mika"]),
            p.run(&["check", "--native", "--target", "linux-x86_64", "main.mika"]),
        ] {
            assert!(!out.status.success(), "{source}: {out:?}");
            assert!(out.stdout.is_empty(), "{source}: {out:?}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("row type")
                    || String::from_utf8_lossy(&out.stderr).contains("initialize a tuple vector"),
                "{source}: {out:?}"
            );
        }
        #[cfg(all(
            feature = "jit",
            target_arch = "x86_64",
            any(target_os = "linux", target_os = "windows")
        ))]
        {
            let out = p.run(&["jit", "main.mika"]);
            assert!(!out.status.success(), "{source}: {out:?}");
            assert!(out.stdout.is_empty(), "{source}: {out:?}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("row type")
                    || String::from_utf8_lossy(&out.stderr).contains("initialize a tuple vector"),
                "{source}: {out:?}"
            );
        }
    }
    let wrong_result =
        Project::new("func<T> T bad() { return [(0, 1)] }\nprintln(bad::<Vec<(int,bool)>>())");
    let out = wrong_result.run(&["run", "main.mika"]);
    assert!(!out.status.success(), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("declared to return"),
        "{out:?}"
    );
}

#[test]
fn explicit_nested_vector_instances_keep_both_levels_and_exact_element_types() {
    let p = Project::new(
        r#"
type Grid<T> = Vec<Vec<T>>
func<T> T relay(input: T) { return input }
func main() {
    numbers: Vec<Vec<int>> = [[11, 12], [23]]
    result = relay::<Vec<Vec<int>>>(numbers)
    flags: Vec<Vec<bool>> = [[false], []]
    result_flags = relay::<Grid<bool>>(flags)
    println(result[0][1], result[1][0], result_flags[0][0], result_flags[1].len())
}
"#,
    );
    let expect = b"12 23 false 0\n";
    for mode in [
        &["run", "main.mika"][..],
        &["run", "--owned", "main.mika"][..],
    ] {
        let out = p.run(mode);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, expect, "{mode:?}");
    }
    #[cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
    {
        let out = p.run(&["build", "--native", "main.mika", "-o", "nested.exe"]);
        assert!(out.status.success(), "{out:?}");
        let result = Command::new(p.0.join("nested.exe"))
            .current_dir(&p.0)
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, expect);
        #[cfg(feature = "jit")]
        {
            let out = p.run(&["jit", "main.mika"]);
            assert!(out.status.success(), "{out:?}");
            assert_eq!(out.stdout, expect);
        }
    }
}

#[test]
fn nested_vector_specializations_reject_wrong_shape_wrong_leaf_and_extra_depth() {
    for (body, ordinary_error) in [
        ("v: Vec<int> = [12]; result = relay::<Vec<Vec<int>>>(v); println(result.len())", "requires Vec"),
        ("v: Vec<Vec<bool>> = [[true]]; result = relay::<Vec<Vec<int>>>(v); println(result.len())", "requires Vec"),
        ("result = wrong::<Vec<Vec<int>>>(); println(result.len())", "declared to return"),
        ("result = relay::<Vec<Vec<Vec<int>>>>([[[1]]]); println(result.len())", "unsupported generic argument"),
    ] {
        let source = format!(r#"
func<T> T relay(input: T) {{ return input }}
func<T> T wrong() {{ return [[false]] }}
func main() {{ {body} }}
"#);
        let p = Project::new(&source);
        let ordinary = p.run(&["run", "main.mika"]);
        assert!(!ordinary.status.success() && ordinary.stdout.is_empty(), "{body}: {ordinary:?}");
        assert!(String::from_utf8_lossy(&ordinary.stderr).contains(ordinary_error), "{body}: {ordinary:?}");
        for mode in [&["run", "--owned", "main.mika"][..], &["check", "--native", "--target", "linux-x86_64", "main.mika"][..]] {
            let out = p.run(mode);
            assert!(!out.status.success() && out.stdout.is_empty(), "{body}: {out:?}");
        }
        #[cfg(all(feature = "jit", target_arch = "x86_64", any(target_os = "linux", windows)))]
        {
            let out = p.run(&["jit", "main.mika"]);
            assert!(!out.status.success() && out.stdout.is_empty(), "{body}: {out:?}");
        }
    }
}
