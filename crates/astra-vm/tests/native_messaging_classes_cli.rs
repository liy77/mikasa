#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]

use std::{
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn run(source: &str, checks: usize) {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/native")
        .join(source);
    let routes = [
        &["run"][..],
        &["run", "--owned"][..],
        &["native-services"][..],
    ];
    for route in routes {
        run_route(route, &source, checks);
    }
    #[cfg(feature = "jit")]
    run_route(&["jit"], &source, checks);
}

fn run_route(route: &[&str], source: &PathBuf, checks: usize) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(route)
        .arg(source)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("Messaging class fixture timed out: {route:?}");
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

#[test]
fn independent_pubsub_instances_and_lifecycle() {
    run("pubsub_classes.mika", 32);
}

#[test]
#[ignore = "requires trusted anonymous MQTT test broker on loopback 127.0.0.1:18883"]
fn independent_mqtt_sessions_and_lifecycle() {
    run("mqtt_classes.mika", 20);
}
