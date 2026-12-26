//! Exercise VM and native Cranelift execution through the public Astra CLI.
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
            "astra-shared-service-{}-{}",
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
    let mut modes: Vec<&[&str]> = vec![&["run", "main.mika"], &["run", "--owned", "main.mika"]];
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    modes.push(&["jit", "main.mika"]);
    modes
}

fn printed(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

const BANK: &str = r#"
func main() {
    println(native_byte_get(33554431))
    native_buffer_fill(0,4,65)
    native_byte_set(1,66)
    native_move(2,0,4)
    native_buffer_fill(33554432,0,255)
    native_move(33554432,33554432,0)
    println(native_byte_get(2))
    println(native_byte_get(3))
    println(native_byte_get(5))
    native_byte_set(33554431,255)
    println(native_byte_get(33554431))
}
"#;

#[test]
fn checked_byte_bank_and_overlap() {
    let f = Fixture::new(BANK);
    for mode in modes() {
        assert_eq!(printed(f.run(mode)), "0\n65\n66\n65\n255\n");
    }
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    assert_eq!(
        printed(f.run(&["jit", "main.mika", "--repeat", "2"])),
        "0\n65\n66\n65\n255\n".repeat(2)
    );
}

#[test]
fn bundled_buffer_full_width_values_and_utf8() {
    let f = Fixture::new(
        r#"
import { buffer_write_i64, buffer_read_i64, buffer_write_text, buffer_get } from native_buffer
func main() {
    buffer_write_i64(0,-9223372036854775807 - 1)
    println(buffer_read_i64(0))
    buffer_write_i64(0,9223372036854775807)
    println(buffer_read_i64(0))
    buffer_write_i64(0,-1)
    println(buffer_read_i64(0))
    println(buffer_write_text(32,"é"))
    println(buffer_get(32))
    println(buffer_get(33))
}
"#,
    );
    for mode in modes() {
        assert_eq!(
            printed(f.run(mode)),
            "-9223372036854775808\n9223372036854775807\n-1\n2\n195\n169\n"
        );
    }
}

#[test]
fn byte_bank_traps_preserve_bounds_and_types() {
    for call in [
        "native_byte_get(-1)",
        "native_byte_get(33554432)",
        "native_byte_set(0,256)",
        "native_byte_set(0,-1)",
        "native_move(0,33554431,2)",
        "native_buffer_fill(33554431,9223372036854775807,1)",
        "native_buffer_fill(0,-1,1)",
        "native_byte_set(true,1)",
        "native_service(100,0,0,0)",
    ] {
        let f = Fixture::new(&format!("func main() {{ {call} }}"));
        for mode in modes() {
            let out = f.run(mode);
            assert!(!out.status.success(), "{call} {mode:?}: {out:?}");
        }
    }
}

#[test]
fn pure_functions_cannot_access_gateway() {
    let f=Fixture::new("func int wrapper() { return native_byte_get(0) }\nfunc Pure<int> bad() { return wrapper() }\nfunc main() { println(bad()) }");
    for mode in modes() {
        let out = f.run(mode);
        assert!(!out.status.success(), "{mode:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("Pure"),
            "{out:?}"
        );
    }
}

#[cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "linux", windows)
))]
#[test]
fn jit_service_fuel_charges_live_bytes_and_large_allocation_before_dispatch() {
    let small = Fixture::new("func main() { println(native_service(750,4,0,0,0)) }");
    assert_eq!(
        printed(small.run(&["jit", "main.mika", "--fuel", "2000000"])),
        "1\n"
    );
    let large = Fixture::new("func main() { println(native_service(750,2097152,0,0,0)) }");
    let refused = large.run(&["jit", "main.mika", "--fuel", "2000000"]);
    assert!(!refused.status.success(), "{refused:?}");
    assert!(refused.stdout.is_empty());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("fuel exhausted"));
    assert_eq!(
        printed(large.run(&["jit", "main.mika", "--fuel", "3000000"])),
        "1\n"
    );
}

#[test]
fn capability_declarations_cover_all_gateway_effects() {
    for (call, need) in [
        ("native_byte_get(0)", "io"),
        ("native_service(500,0,0,16,32)", "net"),
    ] {
        let f = Fixture::new(&format!("#[needs()]\nfunc main() {{ {call} }}"));
        for mode in modes() {
            let out = f.run(mode);
            assert!(!out.status.success(), "{mode:?}: {out:?}");
            let error = String::from_utf8_lossy(&out.stderr);
            assert!(
                error.contains("capability") && error.contains(need),
                "{out:?}"
            );
        }
    }
}

#[test]
fn real_service_writes_into_same_bank() {
    let f = Fixture::new(
        r#"
import { sha256 } from native_data
func main() {
    native_byte_set(0,97)
    native_byte_set(1,98)
    native_byte_set(2,99)
    println(sha256(0,3,64,32))
    println(native_byte_get(64))
    println(native_byte_get(95))
}
"#,
    );
    for mode in modes() {
        // sha256("abc") begins 0xba and ends 0xad.
        assert_eq!(printed(f.run(mode)), "32\n186\n173\n");
    }
}

#[test]
fn guarded_vm_gateway_denied_and_repeated_runs_reset_bank() {
    use astra_vm::interp::Interpreter;
    use mikasa_syntax::program::parse_program;
    let src = parse_program("func main() { native_byte_set(0,77) }");
    let read = parse_program("func int main() { return native_byte_get(0) }");
    let mut vm = Interpreter::new();
    vm.run_program(&src).unwrap();
    assert!(matches!(
        vm.run_program(&read).unwrap(),
        astra_vm::value::Value::Int(0)
    ));
    vm.set_guarded_http(None);
    assert!(vm.run_program(&src).unwrap_err().message.contains("denied"));
}

#[cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn jit_trapped_invocation_does_not_leak_bank() {
    let f = Fixture::new(
        r#"
func main() {
    if native_byte_get(0) != 0 { native_byte_get(-1) }
    native_byte_set(0,1)
    trapped = native_service(-1,0,0,0,0)
}
"#,
    );
    let mut jit = astra_vm::jit::JitProgram::compile(&f.0.join("main.mika")).unwrap();
    for _ in 0..2 {
        let error = jit.execute(10_000_000).unwrap_err();
        assert!(error.contains("unknown"), "{error}");
    }
}
