#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]

use std::{
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn async_workers_promises_and_cancellation_on_each_backend() {
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/task_workers.mika");
    for route in [
        &["run"][..],
        &["run", "--owned"][..],
        &["native-services"][..],
    ] {
        run(route, &source, 31);
    }
    #[cfg(feature = "jit")]
    run(&["jit"], &source, 31);
}
#[test]
fn native_await_syntax_starts_overlapping_real_workers() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/native/task_await_syntax.mika");
    for route in [
        &["run"][..],
        &["run", "--owned"][..],
        &["native-services"][..],
    ] {
        run(route, &source, 6);
    }
    #[cfg(feature = "jit")]
    run(&["jit"], &source, 6);
}
#[test]
fn many_worker_and_promise_waits_validate_all_handles() {
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/task_groups.mika");
    for route in [
        &["run"][..],
        &["run", "--owned"][..],
        &["native-services"][..],
    ] {
        run(route, &source, 13);
    }
    #[cfg(feature = "jit")]
    run(&["jit"], &source, 13);
}
fn run(route: &[&str], source: &PathBuf, checks: usize) {
    let start = Instant::now();
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(route)
        .arg(source)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("worker fixture timed out: {route:?}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{route:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\n".repeat(checks),
        "{route:?}"
    );
}
