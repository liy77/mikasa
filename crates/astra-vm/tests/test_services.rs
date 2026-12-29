//! Known host filesystem/clock operations all use the per-interpreter scope.
use astra_vm::{
    bytecode,
    interp::Interpreter,
    loader::{self, LoadOutcome},
    test_services::TestServices,
};
use mikasa_syntax::program::Program;
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering},
};

fn load(source: &str) -> Program {
    match loader::resolve_source(source, Path::new("virtual-test.mika")).unwrap() {
        LoadOutcome::Program(program) => program,
        _ => panic!("unexpected Rust import"),
    }
}

fn captured(services: TestServices) -> (Interpreter, Rc<RefCell<String>>) {
    let out = Rc::new(RefCell::new(String::new()));
    let mut vm = Interpreter::with_output(out.clone());
    vm.set_test_services(services);
    (vm, out)
}

#[test]
fn test_clock_finishes_without_sleep_and_bytecode_preserves_the_service_routes() {
    let input = load(
        r#"
import { sleep_secs, now_iso, now_secs, now_nanos, mono_ms } from @time
import { now_ms, sleep_ms } from @std
func main() {
    start = std::time::SystemTime::now()
    println(now_ms(), now_secs(), now_nanos(), mono_ms())
    println(now_iso())
    sleep_ms(11)
    sleep_secs(60)
    std::thread::sleep(std::time::Duration::from_millis(5))
    println(now_ms(), start.elapsed().unwrap().as_millis(), mono_ms(), time::now_ms())
}
"#,
    );
    let archived = bytecode::compile(&input.items, &[]);
    let (artifact, libs) = bytecode::load(&archived).unwrap();
    assert!(libs.is_empty());
    let expected = "-1 -1 -1000000 0\n1969-12-31T23:59:59Z\n60015 60016 60016 60015\n";
    for source in [&input, &artifact] {
        let (mut vm, output) = captured(TestServices::new(-1));
        vm.run_program(source).unwrap();
        assert_eq!(output.borrow().as_str(), expected);
    }
}

#[test]
fn all_fs_facades_and_walk_utilities_share_the_in_memory_tree() {
    let program = load(
        r#"
import { read_file, write_file, append_file, list_dir } from @std
import { mkdir, read, copy, rename, remove_dir, size, list } from @fs
import { fd } from @fd
import { du } from @du
func main() {
    println(read_file("work/input.txt"))
    println(std::fs::read_to_string("work/input.txt").unwrap())
    println(std::path::Path::new("work/input.txt").exists())
    println(mkdir("work/nested"))
    write_file("work/nested/output.txt", "123")
    append_file("work/nested/output.txt", "45")
    println(copy("work/input.txt", "work/copy.txt"))
    println(rename("work/copy.txt", "work/win.txt"))
    println(size("work/nested/output.txt"), read("work/nested/output.txt"))
    println(list("work").join("|"))
    println(list_dir("work").join("|"))
    println(fd("work", ".txt").join("|"))
    println(du("work"))
    println(remove_dir("work/nested"), fs::exists("work/nested"))
}
"#,
    );
    let mut services = TestServices::new(0);
    services.seed_file("work/./input.txt", b"hi").unwrap();
    let (mut vm, output) = captured(services);
    vm.run_program(&program).unwrap();
    assert_eq!(
        output.borrow().as_str(),
        "hi\nhi\ntrue\ntrue\ntrue\ntrue\n5 12345\ninput.txt|nested|win.txt\nwork/input.txt|work/nested|work/win.txt\nwork/input.txt|work/nested/output.txt|work/win.txt\n9\ntrue false\n",
    );
    assert_eq!(
        vm.test_services()
            .unwrap()
            .file_bytes("work/win.txt")
            .unwrap(),
        b"hi"
    );
}

struct HostFixture(PathBuf);

impl HostFixture {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-test-services-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed),
        ));
        fs::write(&path, "real host content").unwrap();
        Self(path)
    }
}

impl Drop for HostFixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn absent_virtual_paths_never_fall_back_to_existing_host_files() {
    let host = HostFixture::new();
    let path = format!("{:?}", host.0.to_str().unwrap());
    let program = load(&format!(
        r#"
import {{ exists, read }} from @fs
func main() {{
    println(exists({path}), std::path::Path::new({path}).is_file())
    println(read({path}), std::fs::read_to_string({path}).is_err())
}}
"#
    ));
    let (mut vm, output) = captured(TestServices::new(0));
    vm.run_program(&program).unwrap();
    assert_eq!(output.borrow().as_str(), "false false\n true\n");
    let write = load(&format!(
        "println(std::fs::write({path}, \"replacement\").is_err())"
    ));
    output.borrow_mut().clear();
    vm.run_program(&write).unwrap();
    assert_eq!(output.borrow().as_str(), "true\n");
    assert_eq!(fs::read_to_string(&host.0).unwrap(), "real host content");

    let state = vm.take_test_services().unwrap();
    assert!(state.file_bytes(host.0.to_str().unwrap()).is_err());
    output.borrow_mut().clear();
    vm.run_program(&program).unwrap();
    assert_eq!(
        output.borrow().as_str(),
        "true true\nreal host content false\n"
    );
}

#[test]
fn unsupported_host_effects_fail_and_fixture_state_is_not_shared() {
    let mut original = TestServices::new(2000);
    assert!(original.seed_file("../outside", b"no").is_err());
    assert!(original.seed_file("bad\0name", b"no").is_err());
    original.seed_file("a", b"original").unwrap();
    let (mut first, out) = captured(original.clone());
    let (mut second, _) = captured(original);
    let change = load(
        "import { write_file, sleep_ms } from @std\nwrite_file(\"a\", \"changed\")\nsleep_ms(500)",
    );
    let report =
        load("import { read_file, now_ms } from @std\nprintln(read_file(\"a\"), now_ms())");
    first.run_program(&change).unwrap();
    first.run_program(&report).unwrap();
    assert_eq!(out.borrow().as_str(), "changed 2500\n");
    assert_eq!(
        second.test_services().unwrap().file_bytes("a").unwrap(),
        b"original"
    );
    for input in [
        "import { run } from @std\nrun(\"not-a-command\")",
        "import { download } from @http_legacy\ndownload(\"http://example.invalid\", \"out\")",
        "std::fs::unknown_operation(\"a\")",
        "fs::unknown_operation(\"a\")",
    ] {
        let e = second.run_program(&load(input)).unwrap_err();
        assert!(
            e.message.contains("is not available with test services"),
            "{}",
            e.message
        );
    }
}
