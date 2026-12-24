#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(dir: &Path, args: &[&str], source: &str) -> Output {
    fs::write(dir.join("main.mika"), source).unwrap();
    let stdout = dir.join("stdout");
    let stderr = dir.join("stderr");
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(dir)
        .args(args)
        .arg("main.mika")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Output {
                status,
                stdout: fs::read(stdout).unwrap(),
                stderr: fs::read(stderr).unwrap(),
            };
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("CPU mode timed out: {args:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn cpu_information_and_affinity_policy_across_backends() {
    let path = std::env::temp_dir().join(format!("astra-native-cpu-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let _cleanup = Scratch(path.clone());
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "20"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    let fixture = include_str!("../../../examples/native/cpu_services.mika");
    for (i, mode) in modes.iter().enumerate() {
        let dir = path.join(i.to_string());
        fs::create_dir(&dir).unwrap();
        let out = run(&dir, mode, fixture);
        assert!(out.status.success(), "mode={mode:?}, {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(15),
            "mode={mode:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    // Hosted native guest is not the broker thread. Verify the policy
    // explicitly, even if the actual machine supports affinity.
    let dir = path.join("hosted-policy");
    fs::create_dir(&dir).unwrap();
    let out = run(
        &dir,
        &["native-services", "--timeout-seconds", "10"],
        r#"
        import { cpu_affinity_supported, cpu_pin, cpu_thread_affinity, cpu_process_affinity, cpu_set_affinity, cpu_restore_affinity, cpu_logical_count } from @cpu
        func main() {
            println(cpu_logical_count() > 0)
            println(cpu_affinity_supported())
            println(cpu_pin(0))
            println(cpu_thread_affinity(0,8192))
            println(cpu_process_affinity(0,8192))
            println(cpu_set_affinity(0,1))
            println(cpu_restore_affinity())
        }
    "#,
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        "true\n0\n-13\n-13\n-13\n-13\n-13\n"
    );
}
