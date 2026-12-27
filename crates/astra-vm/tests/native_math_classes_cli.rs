//! Class wrappers preserve managed buffer lifetimes and numerical shapes.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new(src: &str) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-math-classes-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("main.mika"), src).unwrap();
        Self(dir)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .arg("main.mika")
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn modes() -> Vec<&'static [&'static str]> {
    #[allow(unused_mut)]
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    modes.push(&["jit"]);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    modes.push(&["native-services"]);
    modes
}
#[test]
fn math_classes_known_answers_and_copy_semantics() {
    let f = Fixture::new(include_str!("../../../examples/native/math_classes.mika"));
    for mode in modes() {
        let out = f.run(mode);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(11),
            "{mode:?}: {out:?}"
        );
    }
}
#[test]
fn math_classes_invalid_shapes_indices_and_aliases() {
    for src in [
        "import { VectorF64 } from @math\nfunc main() { a=VectorF64::alloc(-1) }",
        "import { VectorF64 } from @math\nfunc main() { a=VectorF64::alloc(9223372036854775807) }",
        "import { VectorF64 } from @math\nfunc main() { a=VectorF64::alloc(1); println(a.get(9223372036854775807)) }",
        "import { VectorF64 } from @math\nfunc main() { a=VectorF64::alloc(1); data=a.buffer(); b=VectorF64::from_buffer(data); a.free(); println(b.get(0)) }",
        "import { VectorF64 } from @math\nfunc main() { a=VectorF64::alloc(2); b=VectorF64::alloc(1); println(a.dot(b)) }",
        "import { MatrixF64 } from @math\nfunc main() { a=MatrixF64::alloc(2,3); b=MatrixF64::alloc(2,3); c=a.multiply(b) }",
        "import { MatrixF64 } from @math\nfunc main() { a=MatrixF64::alloc(2,2); println(a.get(0,2)) }",
        "import { MatrixF64 } from @math\nfunc main() { a=MatrixF64::alloc(2,2); data=a.buffer(); b=MatrixF64::from_buffer(data,3,2) }",
        "import { VectorF32 } from @math\nfunc main() { a=VectorF32::alloc(6); b=a.fft(0) }",
    ]{
        let f=Fixture::new(src);
        for mode in modes() {assert!(!f.run(mode).status.success(),"{mode:?}: {src}");}
    }
}
