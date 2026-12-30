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
import { spawn_with, join, barrier_wait } from @sync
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
        ("import { spawn_with, join } from @sync\nfunc int worker(n:int) { return n }\nfunc main() { a=spawn_with(1,worker); println(join(a)); b=spawn_with(2,worker); println(join(a)); println(join(b)) }","stale.exe"),
        ("import { mutex_lock } from @sync\nfunc main() { mutex_lock(-1) }","negative.exe"),
        ("import { mutex_unlock } from @sync\nfunc main() { mutex_unlock(0) }","unlock.exe"),
        ("import { arc_new, arc_drop, arc_get } from @sync\nfunc main() { a=arc_new(5); arc_drop(a); println(arc_get(a)) }","arc.exe"),
        ("import { spawn_with, join } from @sync\nfunc int fault(n:int) { return 1/n }\nfunc main() { a=spawn_with(0,fault); println(join(a)) }","worker-fault.exe"),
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
        ("import { Mutex } from @sync\nfunc main() {}","Rust backend","generic.exe"),
        ("import { spawn_with } from @sync\nfunc int worker(n:bool) { return 1 }\nfunc main() { spawn_with(1,worker) }","worker","bool.exe"),
        ("import { spawn_with } from @sync\nfunc int worker(n:Positive) { return n }\nfunc main() { spawn_with(0,worker) }","native worker input","range.exe"),
        ("import { spawn_with, join } from @sync\nfunc int worker(n:int) { return n }\nfunc Pure<int> bad() { return spawn_with(1,worker) }\nfunc main() { println(join(bad())) }","Pure","pure.exe"),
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
import { spawn, spawn_with, join, once_call, rwlock_read_lock, rwlock_read_get, rwlock_read_unlock, rwlock_try_write_lock, rwlock_write_lock, rwlock_write_get, rwlock_write_set, rwlock_write_unlock, barrier_wait } from @sync
import { atomic_fetch_add, atomic_load } from @atomic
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
            r#"import { spawn, barrier_wait } from @sync
func int worker() { barrier_wait(0,65); return 0 }
func main() { for i in 0..65 { spawn(worker) } }"#,
            "limit.exe",
            "native sync",
        ),
        (
            r#"import { spawn, join, yield_now } from @sync
import { atomic_load, atomic_store } from @atomic
func int worker() { while atomic_load(0)==0 { yield_now() }; return join(atomic_load(0)) }
func main() { handle=spawn(worker); atomic_store(0,handle); while true { yield_now() } }"#,
            "self.exe",
            "native sync",
        ),
        (
            r#"import { spawn_with, join } from @sync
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
import { mutex_lock, mutex_try_lock, mutex_unlock, rwlock_try_read_lock, rwlock_read_unlock, rwlock_read_get, rwlock_try_write_lock, rwlock_write_set, rwlock_write_unlock, once_set, once_get, condvar_notify_one, condvar_notify_all } from @sync
import { channel_try_send, channel_try_recv, channel_close, arc_new, arc_downgrade, arc_drop, weak_clone, weak_drop, weak_upgrade } from @sync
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

#[test]
fn many_dynamic_workers_and_stacks_reuse() {
    let p = Project::new();
    ok(
        p.run(
            r#"
import { spawn_with, join, barrier_wait } from @sync
func int worker(v:int) {
    barrier_wait(0,17)
    return v*2
}
func main() {
    mut total=0
    for round in 0..3 {
        mut handles: Vec<int> = Vec::new()
        for i in 0..16 { handles.push(spawn_with(i, worker)) }
        barrier_wait(0,17)
        for i in 0..handles.len() { total=total+join(handles[i]) }
    }
    println(total)
}
"#,
            "dynamic-workers.exe",
        ),
        "720\n",
    );
}

#[test]
fn scoped_guards_release_on_all_normal_exits_and_result_propagation() {
    let p = Project::new();
    ok(p.run(r#"
import { mutex_guard, mutex_try_lock, mutex_unlock, mutex_get, rwlock_read_guard, rwlock_write_guard, spawn_with, join, barrier_wait } from @sync
func int guarded(n:int) {
    held = mutex_guard(0)
    held.set(held.get()+n)
    barrier_wait(0,2)
    if n>0 { return held.get() }
    return 0
}
func Result<int,int> leaf(n:int) {
    if n<0 { return Err(n) }
    return Ok(n)
}
func Result<int,int> error_path(n:int) {
    held = mutex_guard(1)
    held.set(17)
    value=leaf(n)?
    return Ok(value)
}
func main() {
    a=spawn_with(4,guarded)
    barrier_wait(0,2)
    held = mutex_guard(0)
    println(held.get())
    drop(held)
    println(join(a))
    if mutex_try_lock(0) { mutex_unlock(0); println(true) }
    match error_path(-3) {
        Ok(value) => { println(value) },
        Err(code) => { println(code) },
    }
    {
        held2 = mutex_guard(1)
        println(held2.get())
    }
    for n in 0..4 {
        item = mutex_guard(1)
        item.set(item.get()+1)
        if n==1 { continue }
        if n==2 { break }
    }
    {
        item2 = mutex_guard(1)
        println(item2.get())
    }
    {
        writer=rwlock_write_guard(0)
        writer.set(29)
    }
    {
        reader=rwlock_read_guard(0)
        println(reader.get())
    }
}
"#,"guard.exe"),"4\n4\ntrue\n-3\n17\n20\n29\n");
}

#[test]
fn typed_arc_owns_immutable_scalars_and_clones_into_workers() {
    let p = Project::new();
    ok(
        p.run(
            r#"
import { Arc, spawn_arc, join, barrier_wait } from @sync
func int number(a:Arc<int>) {
    barrier_wait(0,2)
    return a.get()+1
}
func int flag(a:Arc<bool>) {
    if a.get() { return 9 }
    return 0
}
func int words(a:Arc<string>) {
    barrier_wait(1,2)
    if a.get()=="hello worker" { return 99 }
    return 0
}
func main() {
    a: Arc<int> = Arc::new(40)
    b = a.clone()
    worker=spawn_arc(a,number)
    drop(a)
    println(b.get())
    drop(b)
    barrier_wait(0,2)
    println(join(worker))
    c: Arc<bool> = Arc::new(true)
    other=spawn_arc(c,flag)
    drop(c)
    println(join(other))
    text: Arc<string> = Arc::new("hello " + "worker")
    task=spawn_arc(text,words)
    drop(text)
    barrier_wait(1,2)
    println(join(task))
    for n in 0..50 {
        x: Arc<int> = Arc::new(n)
        y = x.clone()
        if y.get()!=n { println("bad") }
    }
    println("ok")
}
"#,
            "typed-arc.exe",
        ),
        "40\n41\n9\n99\nok\n",
    );
}

#[test]
fn checked_native_owners_cannot_be_forged_copied_or_escape() {
    let p = Project::new();
    let cases=[
      ("import { mutex_guard } from @sync\nfunc main(){ a=mutex_guard(0); b=a; println(1) }","cannot move","copy.exe"),
      ("import { mutex_guard } from @sync\nfunc main(){ a=mutex_guard(0); drop(a); println(a.get()) }","dropped","after-drop.exe"),
      ("import { mutex_guard } from @sync\nfunc main(){ mutex_guard(0) }","local binding","lost.exe"),
      ("import { mutex_guard } from @sync\nfunc int bad(){ a=mutex_guard(0); return a }","cannot move","escape.exe"),
      ("import { Arc } from @sync\nfunc main(){ a: Arc<bool> = Arc::new(7) }","Bool","wrong-type.exe"),
      ("import { Arc, spawn_arc } from @sync\nfunc int bool_worker(a:Arc<bool>){ return 1 }\nfunc main(){ a: Arc<int> = Arc::new(7); spawn_arc(a,bool_worker) }","types must match","wrong-worker.exe"),
      ("import { Arc } from @sync\nfunc main(){ a=Arc::new(7) }","explicit Arc","unknown-type.exe"),
    ];
    for (source, needle, image) in cases {
        let out = p.build(source, image);
        assert!(!out.status.success(), "{source}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(needle),
            "{image}: {:?}",
            out
        );
    }
}

#[test]
fn scoped_condition_wait_reacquires_and_manual_unlock_cannot_bypass_guard() {
    let p = Project::new();
    ok(
        p.run(
            r#"
import { mutex_guard, spawn, join, barrier_wait, condvar_notify_one } from @sync
func int worker() {
    held = mutex_guard(2)
    barrier_wait(0,2)
    while held.get()==0 { held.wait(0) }
    return held.get()
}
func main() {
    thread=spawn(worker)
    barrier_wait(0,2)
    {
        held = mutex_guard(2)
        held.set(33)
        println(condvar_notify_one(0))
    }
    println(join(thread))
    again=mutex_guard(2)
    println(again.get())
}
"#,
            "scoped-condvar.exe",
        ),
        "true\n33\n33\n",
    );
    let out=p.run("import { mutex_guard, mutex_unlock } from @sync\nfunc main(){ held=mutex_guard(0); mutex_unlock(0) }","guard-manual-unlock.exe");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("native sync"));
}

#[test]
fn owned_arc_vectors_move_into_registry_and_free_on_last_release() {
    let p = Project::new();
    ok(
        p.run(
            r#"
import { Arc, spawn_arc, join, barrier_wait } from @sync
func int worker(a: Arc<Vec<int>>) {
    barrier_wait(0,2)
    return a[0] + a.get(1) + a.len()
}
func int flags(a: Arc<Vec<bool>>) {
    if a.get(0) && !a[1] { return a.len() }
    return -1
}
func main() {
    mut ints: Vec<int> = Vec::new()
    ints.push(30)
    ints.push(10)
    a: Arc<Vec<int>> = Arc::new(ints)
    b = a.clone()
    handle = spawn_arc(a, worker)
    drop(a)
    println(b[0])
    drop(b)
    barrier_wait(0,2)
    println(join(handle))
    ints = [77]
    println(ints[0])
    mut values: Vec<bool> = Vec::new()
    values.push(true)
    values.push(false)
    booleans: Arc<Vec<bool>> = Arc::new(values)
    h = spawn_arc(booleans, flags)
    drop(booleans)
    println(join(h))
    empty: Arc<Vec<int>> = Arc::new(Vec::new())
    println(empty.len())
    // 17,000 * 4 KiB exceeds the native total heap budget of 64 MiB.
    // Each vector must be freed on the last Arc release to finish.
    for i in 0..17000 {
        mut data: Vec<int> = Vec::new()
        data.push(i)
        item: Arc<Vec<int>> = Arc::new(data)
        copy = item.clone()
        drop(item)
        if copy.get(0) != i { println("bad") }
    }
    println("reclaimed")
}
"#,
            "arc-vector.exe",
        ),
        "30\n42\n77\n2\n0\nreclaimed\n",
    );
}

#[test]
fn owned_arc_vectors_reject_move_reuse_mutation_and_raw_escape() {
    let p = Project::new();
    for (body, diagnostic) in [
        ("println(v.len())", "moved"),
        ("a.push(2)", "unknown native resource method"),
        ("a[0]=2", "read-only"),
        ("x=a.get()", "arity"),
        ("x=a", "cannot move"),
        ("drop(a); println(a[0])", "dropped"),
        ("r=&a[0]; println(*r)", "cannot borrow"),
    ] {
        let program = format!("import {{ Arc }} from @sync\nfunc main() {{ mut v: Vec<int> = Vec::new(); v.push(1); a: Arc<Vec<int>> = Arc::new(v); {body} }}");
        let out = p.build(&program, "bad-arc-vec.exe");
        assert!(!out.status.success(), "{body}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(diagnostic),
            "{body}: {:?}",
            out
        );
    }
    for body in [
        "mut v: Vec<int> = [1]; loan = &v; a: Arc<Vec<int>> = Arc::new(v); println(loan.len())",
        "v: Vec<bool> = [true]; a: Arc<Vec<int>> = Arc::new(v)",
    ] {
        let source = format!("import {{ Arc }} from @sync\nfunc main() {{ {body} }}");
        assert!(!p.build(&source, "bad-move.exe").status.success(), "{body}");
    }
    let out = p.run("import { Arc } from @sync\nfunc main(){ v: Vec<int> = Vec::new(); a: Arc<Vec<int>> = Arc::new(v); println(a[0]) }", "bad-bound.exe");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("vector index out of bounds"));
}

#[test]
fn thread_and_mpsc_named_aliases_execute_real_native_workers() {
    let p = Project::new();
    let source = r#"import { spawn_with, join } from @thread
import { channel_send, channel_recv } from @mpsc

func int worker(value: int) {
    channel_send(0, value * 2)
    return value + 1
}

func main() {
    h = spawn_with(21, worker)
    match channel_recv(0) {
        Ok(value) => { println(value) },
        Err(code) => { println(code) },
    }
    println(join(h))
}
"#;
    ok(p.run(source, "thread-alias.exe"), "42\n22\n");
}

const PARKED: &str = r#"
import { sleep_ms } from @time
import { spawn_with, join, current_thread_id, mutex_lock, mutex_get, mutex_set, mutex_unlock, rwlock_write_lock, rwlock_write_unlock, rwlock_read, rwlock_add, barrier_wait, condvar_wait, condvar_notify_one, channel_send, channel_try_send, channel_recv, channel_close } from @sync
func int take(slot: int) {
    match channel_recv(slot) {
        Ok(value) => { return value },
        Err(code) => { return 0 - code },
    }
    return 0
}
func int slow(n: int) { sleep_ms(40); return n }
func int identity(n: int) { return current_thread_id() + n }
func int receiver(slot: int) { return take(slot) }
func int sender(slot: int) {
    if channel_send(slot, 1) { return 1 }
    return 0
}
func int locker(n: int) {
    mutex_lock(0)
    mutex_set(0, mutex_get(0) + n)
    mutex_unlock(0)
    return rwlock_read(0) + rwlock_add(1, n)
}
func int party(n: int) {
    if barrier_wait(0, 2) { return 100 }
    return n
}
func int waiter(n: int) {
    mutex_lock(1)
    mutex_set(1, 1)
    while mutex_get(1) != 2 { condvar_wait(0, 1) }
    mutex_unlock(1)
    return n
}
func int seen() {
    mutex_lock(1)
    value = mutex_get(1)
    mutex_unlock(1)
    return value
}
func main() {
    // The joiner sleeps, then the idle worker sleeps and is reused.
    println(join(spawn_with(5, slow)))
    sleep_ms(40)
    first = join(spawn_with(0, identity))
    sleep_ms(40)
    second = join(spawn_with(0, identity))
    println(first != second && first != current_thread_id() && second != current_thread_id())

    a = spawn_with(0, receiver)
    sleep_ms(40)
    channel_send(0, 11)
    println(join(a))
    b = spawn_with(1, receiver)
    sleep_ms(40)
    channel_close(1)
    println(join(b))

    for i in 0..16 { channel_try_send(2, i) }
    c = spawn_with(2, sender)
    sleep_ms(40)
    channel_close(2)
    println(join(c))
    println(take(2) + take(2))
    for i in 0..16 { channel_try_send(3, i) }
    d = spawn_with(3, sender)
    sleep_ms(40)
    take(3)
    println(join(d))

    mutex_lock(0)
    rwlock_write_lock(0)
    e = spawn_with(3, locker)
    sleep_ms(40)
    mutex_unlock(0)
    sleep_ms(40)
    rwlock_write_unlock(0)
    println(join(e))

    g = spawn_with(8, party)
    sleep_ms(40)
    barrier_wait(0, 2)
    println(join(g))

    h = spawn_with(9, waiter)
    while seen() != 1 { sleep_ms(1) }
    sleep_ms(40)
    mutex_lock(1)
    mutex_set(1, 2)
    println(condvar_notify_one(0))
    mutex_unlock(1)
    println(join(h))
}
"#;
const PARKED_OUTPUT: &str = "5\ntrue\n11\n-2\n0\n1\n1\n3\n8\ntrue\n9\n";

#[test]
fn sleeping_threads_wake_for_every_primitive() {
    let p = Project::new();
    ok(p.run(PARKED, "parked.exe"), PARKED_OUTPUT);
}

#[test]
fn reused_workers_do_not_inherit_locks() {
    let p = Project::new();
    let out = p.run(
        "import { spawn, join, mutex_lock, mutex_unlock } from @sync
func int take() { mutex_lock(0); return 1 }
func int give() { mutex_unlock(0); return 2 }
func main() { println(join(spawn(take))); println(join(spawn(give))) }",
        "inherit.exe",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "1");
    assert!(String::from_utf8_lossy(&out.stderr).contains("native sync"));
}

#[test]
fn ping_pong_loses_no_wakeup() {
    let p = Project::new();
    ok(
        p.run(
            r#"
import { spawn_with, join, channel_send, channel_recv, barrier_wait } from @sync
func int take(slot: int) {
    match channel_recv(slot) {
        Ok(value) => { return value },
        Err(code) => { return 0 - 1000000 },
    }
    return 0
}
func int echo(n: int) {
    for i in 0..n {
        channel_send(1, take(0) + 1)
        barrier_wait(0, 2)
    }
    return n
}
func main() {
    h = spawn_with(20000, echo)
    mut total = 0
    for i in 0..20000 {
        channel_send(0, i)
        total = total + take(1)
        barrier_wait(0, 2)
    }
    println(total + join(h))
}
"#,
            "pingpong.exe",
        ),
        "200030000\n",
    );
}

#[test]
fn interpreter_reuses_joined_workers_and_wakes_sleepers() {
    let p = Project::new();
    let source = p.0.join("vm.mika");
    fs::write(&source, PARKED).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&source)
        .output()
        .unwrap();
    ok(out, PARKED_OUTPUT);
    fs::write(
        &source,
        "import { spawn_with, join } from @sync
func int work(n: int) { return n }
func main() {
    mut total = 0
    for i in 0..100 { total = total + join(spawn_with(i, work)) }
    println(total)
}",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&source)
        .output()
        .unwrap();
    ok(out, "4950\n");
}

#[test]
fn joining_without_any_spawn_traps() {
    let p = Project::new();
    let out = p.run(
        "import { join } from @sync\nfunc main() { println(join(64)) }",
        "alone.exe",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("native sync"));
}
