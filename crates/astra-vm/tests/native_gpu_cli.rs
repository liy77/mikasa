//! Test hardware-backed GPU guest entry points. No CUDA/software substitute.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new(src: &str) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-gpu-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("main.mika"), src).unwrap();
        Self(dir)
    }
    fn run(&self, args: &[&str]) -> Output {
        let out = self.0.join("stdout");
        let err = self.0.join("stderr");
        let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .arg("main.mika")
            .stdin(Stdio::null())
            .stdout(fs::File::create(&out).unwrap())
            .stderr(fs::File::create(&err).unwrap())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return Output {
                    status,
                    stdout: fs::read(&out).unwrap(),
                    stderr: fs::read(&err).unwrap(),
                };
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!(
                    "GPU fixture timed out {args:?}: {}",
                    String::from_utf8_lossy(&fs::read(&err).unwrap())
                );
            }
            thread::sleep(Duration::from_millis(10));
        }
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
fn actual_hardware_compute_or_explicit_unavailable() {
    let f = Fixture::new(include_str!("../../../examples/native/gpu.mika"));
    for mode in modes() {
        let output = f.run(mode);
        assert!(output.status.success(), "{mode:?}: {output:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        let mut lines = text.lines();
        let adapter = lines.next().expect("adapter or unavailable");
        if adapter == "GPU unavailable" {
            eprintln!("{mode:?}: no supported hardware GPU");
            assert!(lines.next().is_none());
        } else {
            assert_eq!(
                lines.collect::<Vec<_>>(),
                vec!["true"; 9],
                "{mode:?}: {output:?}"
            );
            eprintln!("{mode:?}: real adapter {adapter}");
        }
    }
}
#[test]
fn invalid_gpu_handles_never_succeed() {
    let f = Fixture::new(
        r#"
import { gpu_alloc, gpu_free, gpu_size, gpu_wait } from @gpu
func main() {
    println(gpu_alloc(9999,4) == -7)
    println(gpu_free(9999) == -7)
    println(gpu_size(9999) == -7)
    println(gpu_wait(9999,100) == -7)
}
"#,
    );
    for mode in modes() {
        let output = f.run(mode);
        assert!(output.status.success(), "{mode:?}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
            "true\n".repeat(4)
        );
    }
}
