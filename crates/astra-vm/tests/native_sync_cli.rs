#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-native-sync-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn build(&self, source: &str, image: &str) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("empty"))
            .args(["native", "main.mika", "-o", image])
            .output()
            .unwrap()
    }
    fn run(&self, source: &str, image: &str) -> Output {
        let build = self.build(source, image);
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        run_bounded(&self.0.join(image))
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn run_bounded(path: &Path) -> Output {
    let mut child = Command::new(path)
        .env("PATH", "")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!(
                "native sync timed out: stdout {:?}, stderr {:?}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn ok(out: Output, expected: &str) {
    assert!(
        out.status.success(),
        "{} / {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected
    );
}
const ALL: &str = include_str!("../../../examples/native/sync.mika");
#[test]
fn actual_parallel_threads_and_all_sync_families() {
    let p = Project::new();
    let expected="42\n34\ntrue\n2000\n2000\n42\ntrue\n77\n1\ntrue\n1\n103\n104\n1\n32\n496\ntrue\nfalse\n2\n51\n51\n0\ntrue\n";
    ok(p.run(ALL, "all.exe"), expected);
    for _ in 0..9 {
        ok(run_bounded(&p.0.join("all.exe")), expected);
    }
}

#[test]
fn worker_reuse_and_concurrent_owned_allocations() {
    let p = Project::new();
    ok(
        p.run(
            r#"
import { spawn_with, join, barrier_wait } from sync
func int worker(n: int) {
    barrier_wait(0, 3)
    mut total = 0
    for i in 0..20 {
        mut values: Vec<int> = Vec::new()
        for j in 0..600 { values.push(j+n) }
        total = total + values[599]
        head = if n == 1 { "alpha" } else { "bravo" }
        text = head + "!"
        if n == 1 && text != "alpha!" { return -1 }
        if n == 2 && text != "bravo!" { return -1 }
    }
    return total
}
func main() {
    for _i in 0..20 {
        a = spawn_with(1,worker)
        b = spawn_with(2,worker)
        barrier_wait(0,3)
        if join(a) != 12000 || join(b) != 12020 { println("bad"); return }
    }
    println("allocations and handles reclaimed")
}
"#,
            "reuse.exe",
        ),
        "allocations and handles reclaimed\n",
    );
}

#[test]
fn stale_handles_slot_bounds_and_invalid_unlock_trap() {
    let p = Project::new();
    let cases=[
        ("import { spawn_with, join } from sync\nfunc int worker(n:int) { return n }\nfunc main() { a=spawn_with(1,worker); println(join(a)); b=spawn_with(2,worker); println(join(a)); println(join(b)) }","stale.exe"),
        ("import { mutex_lock } from sync\nfunc main() { mutex_lock(-1) }","negative.exe"),
        ("import { mutex_unlock } from sync\nfunc main() { mutex_unlock(0) }","unlock.exe"),
        ("import { arc_new, arc_drop, arc_get } from sync\nfunc main() { a=arc_new(5); arc_drop(a); println(arc_get(a)) }","arc.exe"),
        ("import { spawn_with, join } from sync\nfunc int fault(n:int) { return 1/n }\nfunc main() { a=spawn_with(0,fault); println(join(a)) }","worker-fault.exe"),
    ];
    for (source, name) in cases {
        let out = p.run(source, name);
        assert_eq!(out.status.code(), Some(1), "{name}: {:?}", out);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("astra:"),
            "{name}: {:?}",
            out
        );
    }
}

#[test]
fn unsupported_types_and_shared_runtime_are_rejected() {
    let p = Project::new();
    for (source, diagnostic, name) in [
        ("import { Mutex } from sync\nfunc main() {}","Rust backend","generic.exe"),
        ("import { spawn_with } from sync\nfunc int worker(n:bool) { return 1 }\nfunc main() { spawn_with(1,worker) }","worker","bool.exe"),
        ("import { spawn_with } from sync\nfunc int worker(n:Positive) { return n }\nfunc main() { spawn_with(0,worker) }","native worker input","range.exe"),
        ("import { spawn_with, join } from sync\nfunc int worker(n:int) { return n }\nfunc Pure<int> bad() { return spawn_with(1,worker) }\nfunc main() { println(join(bad())) }","Pure","pure.exe"),
    ] {
        let out=p.build(source,name);
        assert!(!out.status.success(),"unexpectedly built {name}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(diagnostic),"{:?}",out);
    }
}

#[test]
fn once_initializer_and_multiple_readers_are_real() {
    let p = Project::new();
    ok(p.run(r#"
import { spawn, spawn_with, join, once_call, rwlock_read_lock, rwlock_read_get, rwlock_read_unlock, rwlock_try_write_lock, rwlock_write_lock, rwlock_write_get, rwlock_write_set, rwlock_write_unlock, barrier_wait } from sync
import { atomic_fetch_add, atomic_load } from atomic
func int init(input:int) { atomic_fetch_add(0,1); return input }
func int read_worker(n:int) {
    value=once_call(0,73,init)
    rwlock_read_lock(0)
    barrier_wait(0,3)
    barrier_wait(0,3)
    got=rwlock_read_get(0)
    rwlock_read_unlock(0)
    return got+value
}
func int plain() { return 44 }
func main() {
    rwlock_write_lock(0)
    rwlock_write_set(0,27)
    println(rwlock_write_get(0))
    rwlock_write_unlock(0)
    a=spawn_with(1,read_worker)
    b=spawn_with(2,read_worker)
    barrier_wait(0,3)
    println(rwlock_try_write_lock(0))
    barrier_wait(0,3)
    println(join(a))
    println(join(b))
    println(atomic_load(0))
    c=spawn(plain)
    println(join(c))
}
"#,"once.exe"),"27\nfalse\n100\n100\n1\n44\n");
}

#[test]
fn slot_limit_self_join_and_worker_stack_are_checked() {
    let p = Project::new();
    for (source, name, diagnostic) in [
        (
            r#"import { spawn, barrier_wait } from sync
func int worker() { barrier_wait(0,9); return 0 }
func main() { for i in 0..9 { spawn(worker) } }"#,
            "limit.exe",
            "native sync",
        ),
        (
            r#"import { spawn, join, yield_now } from sync
import { atomic_load, atomic_store } from atomic
func int worker() { while atomic_load(0)==0 { yield_now() }; return join(atomic_load(0)) }
func main() { handle=spawn(worker); atomic_store(0,handle); while true { yield_now() } }"#,
            "self.exe",
            "native sync",
        ),
        (
            r#"import { spawn_with, join } from sync
func int recurse(n:int) { return recurse(n+1) }
func main() { a=spawn_with(0,recurse); println(join(a)) }"#,
            "stack.exe",
            "stack budget",
        ),
    ] {
        let out = p.run(source, name);
        assert_eq!(out.status.code(), Some(1), "{name}: {:?}", out);
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(diagnostic),
            "{name}: {:?}",
            out
        );
    }
}

#[test]
fn try_operations_capacity_and_weak_reference_lifetimes() {
    let p = Project::new();
    ok(p.run(r#"
import { mutex_lock, mutex_try_lock, mutex_unlock, rwlock_try_read_lock, rwlock_read_unlock, rwlock_read_get, rwlock_try_write_lock, rwlock_write_set, rwlock_write_unlock, once_set, once_get, condvar_notify_one, condvar_notify_all } from sync
import { channel_try_send, channel_try_recv, channel_close, arc_new, arc_downgrade, arc_drop, weak_clone, weak_drop, weak_upgrade } from sync
func main() {
    mutex_lock(15)
    println(mutex_try_lock(15))
    mutex_unlock(15)
    println(rwlock_try_write_lock(15))
    println(rwlock_try_read_lock(15))
    rwlock_write_set(15,91)
    rwlock_write_unlock(15)
    println(rwlock_try_read_lock(15))
    println(rwlock_read_get(15))
    rwlock_read_unlock(15)
    println(once_set(15,31))
    println(once_set(15,32))
    println(once_get(15))
    println(condvar_notify_one(15))
    println(condvar_notify_all(15))
    for i in 0..16 { if !channel_try_send(15,i) { println("bad") } }
    println(channel_try_send(15,16))
    mut total=0
    for i in 0..16 {
        match channel_try_recv(15) {
            Ok(value) => { if value != i { println("bad order") }; total=total+value },
            Err(code) => { println(code) },
        }
    }
    println(total)
    channel_close(15)
    match channel_try_recv(15) {
        Ok(value) => { println(value) },
        Err(code) => { println(code) },
    }
    a=arc_new(7)
    w=arc_downgrade(a)
    w2=weak_clone(w)
    weak_drop(w)
    arc_drop(a)
    println(weak_upgrade(w2))
    weak_drop(w2)
}
"#,"try.exe"),"false\ntrue\nfalse\ntrue\n91\ntrue\nfalse\n31\nfalse\n0\nfalse\n120\n2\n0\n");
}
