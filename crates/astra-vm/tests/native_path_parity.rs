#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-path-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, mode: &[&str], source: &str, id: usize) -> Output {
        let case = self.0.join(id.to_string());
        fs::create_dir(&case).unwrap();
        fs::write(case.join("main.mika"), source).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
        cmd.current_dir(&case).args(mode).arg("main.mika");
        let output = run_bounded(&mut cmd, &case);
        assert!(
            !case.join("parity.bin").exists(),
            "fixture leaked file in mode {mode:?}"
        );
        output
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Capture to files instead of pipes: verbose compiler diagnostics cannot deadlock
// a child on a full pipe while the harness is polling its deadline.
fn run_bounded(cmd: &mut Command, cwd: &Path) -> Output {
    let out = cwd.join("stdout");
    let err = cwd.join("stderr");
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(File::create(&out).unwrap())
        .stderr(File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Output {
                status,
                stdout: fs::read(out).unwrap(),
                stderr: fs::read(err).unwrap(),
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "command timed out: {cmd:?}; stderr: {}",
                String::from_utf8_lossy(&fs::read(err).unwrap())
            );
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn modes() -> Vec<Vec<&'static str>> {
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "15"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    modes
}

#[test]
fn lexical_paths_on_supported_service_backends() {
    let p = Project::new();
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(
            &mode,
            include_str!("../../../examples/native/path_example.mika"),
            id,
        );
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        assert_eq!(stdout, "true\n".repeat(12), "mode {mode:?}");
    }
}

#[test]
fn text_only_path_example() {
    let p = Project::new();
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(
            &mode,
            include_str!("../../../examples/native/path_text_example.mika"),
            id,
        );
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        assert_eq!(stdout, "true\n".repeat(13), "mode {mode:?}");
    }
}

#[test]
fn managed_pathbuf_example() {
    let p = Project::new();
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(
            &mode,
            include_str!("../../../examples/native/pathbuf_example.mika"),
            id,
        );
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        assert_eq!(stdout, "true\n".repeat(37), "mode {mode:?}");
    }
}

#[test]
fn system_and_task_aliases_share_real_service_implementations() {
    let p = Project::new();
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(
            &mode,
            include_str!("../../../examples/native/stdlib_aliases.mika"),
            id,
        );
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(5),
            "mode {mode:?}"
        );
    }
}
