use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-proof-qa-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(cmd: &str, file: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .arg(cmd)
        .arg(file)
        .args(extra)
        .output()
        .unwrap()
}

fn proof(file: &Path) -> Output {
    run("proof", file, &[])
}

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/proof")
        .join(name)
}

#[test]
fn documented_reflexivity_and_application_are_accepted() {
    let out = proof(&example("self-equality.mproof"));
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn a_well_formed_term_of_the_wrong_type_is_not_a_proof() {
    let dir = Dir::new();
    let bad = dir.write("wrong.mproof", "theorem bad : (Eq Nat 0 1) = refl;");
    let out = proof(&bad);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}

#[test]
fn an_open_hole_is_not_a_proof() {
    let out = proof(&example("open-equality.mproof"));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(report.contains("step"), "{report}");
}

#[test]
fn oversized_even_if_only_whitespace_is_refused() {
    let dir = Dir::new();
    let mut text = String::from("theorem ok : (Eq Nat 1 1) = refl;");
    text.push_str(&" ".repeat(65536));
    let out = proof(&dir.write("oversized.mproof", text));
    assert_eq!(out.status.code(), Some(2), "{out:?}");
}

#[test]
fn a_proof_file_does_not_discharge_a_mika_division_goal() {
    let dir = Dir::new();
    let mika = dir.write(
        "ratio.mika",
        "func int ratio(a: int, b: int) { return a / b }\n",
    );
    let args = ["--function", "ratio", "--format", "goals"];
    let before = run("verify", &mika, &args);
    assert_eq!(before.status.code(), Some(1), "{before:?}");
    let lemma = dir.write("ratio.mproof", "theorem ratio : (Eq Nat 1 1) = refl;");
    assert!(proof(&lemma).status.success());
    let after = run("verify", &mika, &args);
    assert_eq!(after.status.code(), Some(1), "{after:?}");
    assert_eq!(after.stdout, before.stdout);
}
