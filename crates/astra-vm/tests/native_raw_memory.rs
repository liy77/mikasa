//! Raw memory in `unsafe` blocks of the static native compiler.
use astra_vm::native::{compile, Target};
use mikasa_syntax::program::parse_program;

#[test]
fn raw_memory_needs_an_unsafe_block() {
    let program = parse_program("func main() {\n    p = mem_alloc(8)\n    println(p)\n}\n");
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    let refused = compile(&program, Target::WindowsX64).unwrap_err();
    assert!(refused.contains("needs an `unsafe` block"), "{refused}");
}

#[test]
fn raw_memory_compiles_for_both_systems() {
    let source = include_str!("../../../examples/native/raw_memory.mika");
    let program = parse_program(source);
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    for target in [Target::WindowsX64, Target::LinuxX64] {
        compile(&program, target).unwrap();
    }
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod linux_run {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SERIAL: AtomicU64 = AtomicU64::new(0);

    fn run(source: &str) -> std::process::Output {
        let program = parse_program(source);
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let code = compile(&program, Target::LinuxX64).unwrap();
        let file = std::env::temp_dir().join(format!(
            "astra-raw-mem-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        {
            let mut handle = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o700)
                .open(&file)
                .unwrap();
            handle.write_all(&code).unwrap();
        }
        let output = Command::new(&file).env_clear().output().unwrap();
        fs::remove_file(file).unwrap();
        output
    }

    #[test]
    fn mem_alloc_returns_a_usable_mapping_on_linux() {
        let out = run(
            "func main() {\n    unsafe {\n        p = mem_alloc(16)\n        mem_write(p, 42)\n        println(p, mem_read(p))\n        mem_free(p, 16)\n    }\n}\n",
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        let mut fields = text.split_whitespace();
        let address: u64 = fields
            .next()
            .expect("address")
            .parse()
            .expect("decimal address");
        let value: i64 = fields.next().expect("value").parse().expect("decimal value");
        assert_ne!(address, 0, "mem_alloc must not return 0 on Linux");
        assert_eq!(value, 42);
    }
}
