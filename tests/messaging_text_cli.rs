#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "mikasa-easy-messaging-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("main.mika"), source).unwrap();
        fs::write(
            root.join("properties.kson"),
            "name = 'easy_messaging_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        Self(root)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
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
fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "status={} stderr={} stdout={}",
        out.status,
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
fn native_routes(p: &Project, expected: &str) {
    for args in [
        &["vm", "run", "main.mika"][..],
        &["vm", "run", "--owned", "main.mika"][..],
        &["vm", "native-services", "main.mika"][..],
    ] {
        assert_eq!(success(p.run(args)), expected, "{args:?}");
    }
    if cfg!(feature = "jit") {
        assert_eq!(success(p.run(&["jit", "main.mika"])), expected);
    }
}
fn rust_route(p: &Project, expected: &str) {
    success(p.run(&["build", "--backend", "rust", "main.mika"]));
    let output = Command::new("cargo")
        .current_dir(p.0.join("dist/rust"))
        .env("CARGO_TARGET_DIR", p.0.join("rust-target"))
        .env_remove("CARGO_BUILD_TARGET")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(success(output), expected);
}
#[test]
fn actual_documented_text_examples_run_on_all_target_routes() {
    for (src, expected) in [
        (
            include_str!("../examples/native/pubsub_text.mika"),
            "news/local: hello\n",
        ),
        (
            include_str!("../examples/native/events_text.mika"),
            "hello\nhello\n",
        ),
    ] {
        let p = Project::new(src);
        native_routes(&p, expected);
        rust_route(&p, expected);
    }
}
const EDGES: &str = r#"
import { Publisher, Subscriber } from @pubsub
import { EventEmitter } from @events
func main() {
    publisher = Publisher::bind("127.0.0.1:0")
    subscriber = Subscriber::connect(publisher.address(),2000)
    println(publisher.valid() && subscriber.valid())
    println(publisher.address() == subscriber.peer_address())
    println(subscriber.subscribe("test/",2000) == 0)
    println(publisher.publish("test/empty","") == 1)
    empty = subscriber.receive_text(2000)
    println(empty.status == 1 && empty.topic() == "test/empty" && empty.payload() == "" && empty.payload_len == 0)
    empty.close()
    println(!empty.valid())
    println(publisher.publish("test/uni","ação") == 1)
    text = subscriber.next(2000)
    println(text.status == 1 && text.payload() == "ação" && text.payload_len == 6)
    text.close()
    println(publisher.publish("test/direct","direct") == 1)
    println(subscriber.next_text(2000) == "direct")
    missed = subscriber.next(20)
    println(missed.status == -4)
    subscriber.close()
    closed = subscriber.next(20)
    println(closed.status == -2)
    publisher.close()
    bus = EventEmitter::new()
    once = bus.once("x")
    every = bus.on("x")
    println(bus.emit_empty("x") == 2)
    event = once.next()
    println(event.status == 0 && event.name() == "x" && event.text() == "")
    event.close()
    other = every.receive_text()
    println(other.status == 0)
    other.close()
    println(bus.emit_text("x","ação") == 1)
    no_event = once.receive_text()
    println(no_event.status == -4)
    received = every.receive_text()
    println(received.status == 6 && received.text() == "ação" && received.name() == "x" && received.code == 0 && received.source == 0)
    received.close()
    once.close()
    every.close()
    bus.close();
}
"#;
#[test]
fn text_status_empty_unicode_timeout_once_and_stale_handles_are_consistent() {
    let p = Project::new(EDGES);
    let expected = "true\n".repeat(18);
    native_routes(&p, &expected);
    rust_route(&p, &expected);
}
#[test]
fn native_binary_bytes_are_not_mangled_or_trapped_by_text_api() {
    let p = Project::new(
        r#"
import { Publisher, Subscriber } from @pubsub
import { EventEmitter } from @events
import { Buffer } from @buffer
func main() {
    bad = Buffer::from_bytes([255])
    println(!bad.is_utf8())
    valid = Buffer::from("ação")
    println(valid.is_utf8())
    valid.free()
    println(!valid.is_utf8())
    publisher = Publisher::bind("127.0.0.1:0")
    subscriber = Subscriber::connect(publisher.address(),2000)
    println(subscriber.subscribe("binary",2000) == 0)
    println(publisher.publish_buffer("binary",bad) == 1)
    message = subscriber.receive_text(2000)
    println(message.status == -13 && message.payload_len == 1)
    timeout = subscriber.next(20)
    println(timeout.status == -4)
    subscriber.close()
    publisher.close()
    bus = EventEmitter::new()
    listener = bus.on("binary")
    println(bus.emit("binary",bad) == 1)
    event = listener.receive_text()
    println(event.status == -13)
    empty = listener.receive_text()
    println(empty.status == -4)
    listener.close()
    bus.close()
    bad.free()
}
"#,
    );
    native_routes(&p, &"true\n".repeat(10));
}

#[test]
fn binary_events_and_pubsub_preserve_embedded_nul_and_non_utf8() {
    let p = Project::new(include_str!("../examples/native/messaging_binary.mika"));
    let expected = "true\n".repeat(18);
    native_routes(&p, &expected);
    rust_route(&p, &expected);
}
