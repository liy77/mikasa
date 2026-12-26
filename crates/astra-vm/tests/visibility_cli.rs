//! Public module visibility is enforced before VM/native lowering.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "astra-visibility-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        let s = Self(p);
        s.put(
            "properties.kson",
            "name = 'visibility_test'\nversion = '0.1.0'\n",
        );
        s.put(
            "helpers.mika",
            r#"
pub func int exposed() { return hidden() + implicit() }
pub(crate) func int crate_only() { return 40 }
private func int hidden() { return 20 }
func int implicit() { return 22 }
"#,
        );
        s
    }
    fn put(&self, name: &str, body: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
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
fn ok(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
fn err(out: Output) -> String {
    assert!(!out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stderr).into_owned()
}
#[test]
fn public_crate_and_private_helpers_work_in_same_module() {
    let p = Project::new();
    p.put("main.mika","import { exposed as value, crate_only } from helpers\nfunc main() { println(value()); println(crate_only()) }\n");
    assert_eq!(ok(p.run(&["run", "main.mika"])), "42\n40\n");
    assert_eq!(ok(p.run(&["run", "--owned", "main.mika"])), "42\n40\n");
    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    {
        let target = if cfg!(windows) {
            "windows-x86_64"
        } else {
            "linux-x86_64"
        };
        let exe = if cfg!(windows) {
            "standalone.exe"
        } else {
            "standalone"
        };
        ok(p.run(&[
            "build",
            "main.mika",
            "--native",
            "--target",
            target,
            "-o",
            exe,
        ]));
        assert_eq!(
            ok(Command::new(p.0.join(exe))
                .current_dir(&p.0)
                .output()
                .unwrap()),
            "42\n40\n"
        );
    }
}
#[test]
fn default_private_explicit_private_and_transitive_access_refuse() {
    let p = Project::new();
    for name in ["hidden", "implicit"] {
        p.put(
            "main.mika",
            &format!(
                "import {{ {name} as stolen }} from helpers\nfunc main() {{ println(stolen()) }}"
            ),
        );
        let e = err(p.run(&["run", "main.mika"]));
        assert!(e.contains("private"), "{e}");
        p.put("main.mika",&format!("import {{ exposed }} from helpers\nfunc main() {{ println(exposed()); println({name}()) }}"));
        err(p.run(&["run", "main.mika"]));
        p.put(
            "main.mika",
            &format!("import * from helpers\nfunc main() {{ println({name}()) }}"),
        );
        err(p.run(&["run", "main.mika"]));
    }
    p.put(
        "main.mika",
        "import { exposed } from helpers\nfunc main() { println(__mika_private_0_hidden()) }",
    );
    assert!(err(p.run(&["run", "main.mika"])).contains("reserved compiler private"));
}
#[test]
fn crate_boundary_rejects_external_crate_export() {
    let p = Project::new();
    p.put(
        "outside/properties.kson",
        "name = 'outside'\nversion = '0.1.0'\n",
    );
    p.put(
        "outside/module.mika",
        "pub(crate) func int restricted() { return 7 }\npub func int open() { return 8 }",
    );
    p.put(
        "main.mika",
        "import { restricted } from outside/module\nfunc main() { println(restricted()) }",
    );
    assert!(err(p.run(&["run", "main.mika"])).contains("private"));
    p.put(
        "main.mika",
        "import { open } from outside/module\nfunc main() { println(open()) }",
    );
    assert_eq!(ok(p.run(&["run", "main.mika"])), "8\n");
}

#[test]
fn textual_includes_in_a_named_module_do_not_leak_helpers_and_modes_cannot_mix() {
    let p = Project::new();
    p.put("text.mika", "func int text_helper() { return 42 }");
    p.put(
        "facade.mika",
        "import(\"text.mika\")\npub func int answer() { return text_helper() }",
    );
    p.put(
        "main.mika",
        "import { answer } from facade\nfunc main() { println(answer()) }",
    );
    assert_eq!(ok(p.run(&["run", "main.mika"])), "42\n");
    p.put(
        "main.mika",
        "import { answer } from facade\nfunc main() { println(text_helper()) }",
    );
    err(p.run(&["run", "main.mika"]));
    for source in [
        "import(\"helpers.mika\")\nimport { exposed } from helpers\nfunc main() { println(exposed()) }",
        "import { exposed } from helpers\nimport(\"helpers.mika\")\nfunc main() { println(exposed()) }"
    ] {
        p.put("main.mika", source);
        let e=err(p.run(&["run","main.mika"]));
        assert!(e.contains("both a textual include and a named module"),"{e}");
    }
}

#[test]
fn dependency_crate_private_is_visible_to_its_own_sibling_but_not_entry() {
    let p = Project::new();
    p.put(
        "outside/properties.kson",
        "name = 'outside'\nversion = '0.1.0'\n",
    );
    p.put(
        "outside/helper.mika",
        "pub(crate) func int secret() { return 42 }",
    );
    p.put(
        "outside/facade.mika",
        "import { secret } from helper\npub func int answer() { return secret() }",
    );
    p.put(
        "main.mika",
        "import { answer } from outside/facade\nfunc main() { println(answer()) }",
    );
    assert_eq!(ok(p.run(&["run", "main.mika"])), "42\n");
    p.put(
        "main.mika",
        "import { answer } from outside/facade\nfunc main() { println(secret()) }",
    );
    err(p.run(&["run", "main.mika"]));
}

#[test]
fn frozen_owned_artifact_refuses_unrecorded_crate_boundary_instead_of_changing_semantics() {
    let p = Project::new();
    p.put(
        "main.mika",
        "import { crate_only } from helpers\nfunc main() { println(crate_only()) }",
    );
    assert_eq!(ok(p.run(&["run", "main.mika"])), "40\n");
    let e = err(p.run(&["build", "--owned", "main.mika"]));
    assert!(
        e.contains("frozen source packages do not yet encode crate metadata"),
        "{e}"
    );
}

#[test]
fn explicit_restricted_member_visibility_is_rejected_not_ignored() {
    let p = Project::new();
    for modifier in ["private", "pub(crate)"] {
        p.put("counter.mika",&format!("pub class Counter {{ value: int; Counter(value: int) {{ self.value = value }}; {modifier} int hidden() {{ return self.value }} }}"));
        p.put("main.mika","import { Counter } from counter\nfunc main() { c = Counter::new(9); println(c.hidden()) }");
        let e = err(p.run(&["run", "main.mika"]));
        assert!(e.contains("member visibility is not supported"), "{e}");
    }
}
#[test]
fn entry_helpers_may_share_a_name_with_exports_they_never_imported() {
    let p = Project::new();
    p.put(
        "tools.mika",
        "import { exposed } from helpers\npub func int total() { return exposed() + 1 }\n",
    );
    p.put("main.mika","import { total } from tools\nfunc int exposed() { return 7 }\nfunc int twice(exposed: int) { return exposed * 2 }\nfunc main() { println(total()); println(exposed()); println(twice(exposed())) }\n");
    assert_eq!(ok(p.run(&["run", "main.mika"])), "43\n7\n14\n");
    p.put("both.mika","import { exposed } from helpers\nfunc int exposed() { return 7 }\nfunc main() { println(exposed()) }\n");
    assert!(!p.run(&["check", "--native", "both.mika"]).status.success());
}
