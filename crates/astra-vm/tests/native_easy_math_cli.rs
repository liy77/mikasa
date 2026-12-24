//! Managed math buffers authorize each range and reject mismatched dimensions.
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
            "astra-easy-math-{}-{}",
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
fn managed_math_known_answers() {
    let f = Fixture::new(include_str!("../../../examples/native/math_managed.mika"));
    for mode in modes() {
        let out = f.run(mode);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(13),
            "{mode:?}: {out:?}"
        );
    }
}
#[test]
fn managed_math_rejects_invalid_shapes_handles_and_indices() {
    for src in [
        "import { alloc_f64 } from @math\nfunc main() { a=alloc_f64(-1) }",
        "import { alloc_f64 } from @math\nfunc main() { a=alloc_f64(9223372036854775807) }",
        "import { alloc_f64,get_f64 } from @math\nfunc main() { a=alloc_f64(1); println(get_f64(a,9223372036854775807)) }",
        "import { alloc_f64,get_f64 } from @math\nfunc main() { a=alloc_f64(1); a.free(); println(get_f64(a,0)) }",
        "import { alloc_f64,dot_f64 } from @math\nfunc main() { a=alloc_f64(2); b=alloc_f64(1); println(dot_f64(a,b)) }",
        "import { alloc_f64,matmul_f64 } from @math\nfunc main() { a=alloc_f64(4); b=alloc_f64(4); c=matmul_f64(a,b,2,2,3) }",
        "import { alloc_f32,fft_f32 } from @math\nfunc main() { a=alloc_f32(6); b=fft_f32(a,0) }",
        "import { Buffer } from @buffer\nimport { length_f64 } from @math\nfunc main() { a=Buffer::alloc(7); println(length_f64(a)) }",
    ] {
        let f=Fixture::new(src);
        for mode in modes() {assert!(!f.run(mode).status.success(),"{mode:?}: {src}");}
    }
}
