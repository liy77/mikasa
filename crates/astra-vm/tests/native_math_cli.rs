//! Check actual math entry points, including shared native AOT service execution.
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
        let path = std::env::temp_dir().join(format!(
            "astra-math-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("main.mika"), src).unwrap();
        Self(path)
    }
    fn run(&self, mode: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(mode)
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
    let mut m: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    m.push(&["jit"]);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    m.push(&["native-services"]);
    m
}
#[test]
fn native_math_known_values() {
    let f = Fixture::new(include_str!("../../../examples/native/math.mika"));
    for mode in modes() {
        let out = f.run(mode);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(19),
            "{mode:?}: {out:?}"
        );
    }
}
#[test]
fn rejects_invalid_math_buffers() {
    for src in [
        "import { math_norm } from @math\nfunc main() { println(math_norm(1048572,1)) }",
        "import { math_mean } from @math\nfunc main() { println(math_mean(0,0)) }",
        "import { math_fft } from @math\nfunc main() { println(math_fft(0,128,3,0)) }",
        "import { math_write, math_norm } from @math\nfunc main() { math_write(0,1.0/0.0); println(math_norm(0,1)) }",
    ]{
        let f=Fixture::new(src);
        for mode in modes(){assert!(!f.run(mode).status.success(),"{mode:?}: {src}")}
    }
}
