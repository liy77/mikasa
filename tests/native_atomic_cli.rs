//! Verify both direct-native containers, actual x64 opcodes, and host execution.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = (0..100)
            .find_map(|i| {
                let dir = env::temp_dir()
                    .join(format!("mikasa-native-atomic-{}-{i}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => Some(dir),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .expect("fixture directory");
        fs::write(
            dir.join("properties.kson"),
            "name = 'mikasa_native_atomic'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        Self(dir)
    }
    fn source(&self, source: &str) {
        fs::write(self.0.join("main.mika"), source).unwrap();
    }
    fn mikasa(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .args(args)
            .output()
            .unwrap()
    }
    fn build(&self, target: &str, out: &str) -> PathBuf {
        ok(self.mikasa(&[
            "vm",
            "build",
            "main.mika",
            "--native",
            "--target",
            target,
            "-o",
            out,
        ]));
        self.0.join(out)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn log(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}
fn ok(output: Output) -> String {
    assert!(output.status.success(), "{}", log(&output));
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}
fn u16_at(b: &[u8], p: usize) -> u16 {
    u16::from_le_bytes(b[p..p + 2].try_into().unwrap())
}
fn u32_at(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes(b[p..p + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], p: usize) -> u64 {
    u64::from_le_bytes(b[p..p + 8].try_into().unwrap())
}

fn check_machine_code(code: &[u8], virtual_start: u64, bank: u64) {
    for op in [
        &[0x0f, 0xae, 0xf0][..],         // mfence
        &[0x48, 0x8b, 0x02],             // aligned qword load
        &[0x48, 0x87, 0x02],             // implicit-lock xchg
        &[0xf0, 0x48, 0x0f, 0xc1, 0x02], // lock xadd
        &[0xf0, 0x48, 0x0f, 0xb1, 0x0a], // lock cmpxchg
    ] {
        assert!(
            code.windows(op.len()).any(|part| part == op),
            "missing atomic instruction {op:02x?}"
        );
    }
    // Every address computation that matches the bank-specific sequence
    // lea rdx,[rip+disp32]; lea rdx,[rdx+rax*8] must target the RW bank.
    let mut referenced = 0;
    for (offset, part) in code.windows(11).enumerate() {
        if part[..3] == [0x48, 0x8d, 0x15] && part[7..] == [0x48, 0x8d, 0x14, 0xc2] {
            let disp = i32::from_le_bytes(part[3..7].try_into().unwrap());
            let actual = (virtual_start as i64 + offset as i64 + 7 + i64::from(disp)) as u64;
            assert_eq!(
                actual, bank,
                "atomic operation must reference only its aligned bank"
            );
            referenced += 1;
        }
    }
    assert!(
        referenced >= 6,
        "not all cell operations referenced the bank"
    );
}

fn check_elf(path: &Path) {
    let b = fs::read(path).unwrap();
    assert_eq!(&b[..4], b"\x7fELF");
    let ph = u64_at(&b, 32) as usize;
    let stride = u16_at(&b, 54) as usize;
    let count = u16_at(&b, 56) as usize;
    let r = (0..count)
        .map(|i| ph + i * stride)
        .find(|&p| u32_at(&b, p) == 1 && u32_at(&b, p + 4) == 6)
        .expect("separate RW segment");
    assert_eq!(u64_at(&b, r + 32), 0); // no file bytes
    assert_eq!(u64_at(&b, r + 40), 512);
    let bank = u64_at(&b, r + 16);
    assert_eq!(bank % 8, 0);
    let rx = (0..count)
        .map(|i| ph + i * stride)
        .find(|&p| u32_at(&b, p) == 1 && u32_at(&b, p + 4) == 5)
        .unwrap();
    let entry = u64_at(&b, 24);
    let rx_end = u64_at(&b, rx + 32) as usize;
    check_machine_code(&b[entry as usize..rx_end], entry, bank);
}

fn check_pe(path: &Path) {
    let b = fs::read(path).unwrap();
    let pe = u32_at(&b, 0x3c) as usize;
    assert_eq!(&b[pe..pe + 4], b"PE\0\0");
    let count = u16_at(&b, pe + 6) as usize;
    let sections = pe + 24 + u16_at(&b, pe + 20) as usize;
    let offsets = (0..count).map(|i| sections + i * 40).collect::<Vec<_>>();
    let bank_section = *offsets
        .iter()
        .find(|&&p| &b[p..p + 4] == b".bss")
        .expect("separate zero-filled RW section");
    assert_eq!(u32_at(&b, bank_section + 8), 512);
    assert_eq!(u32_at(&b, bank_section + 16), 0);
    let flags = u32_at(&b, bank_section + 36);
    assert_eq!(flags & 0xe0000000, 0xc0000000); // RW, NX
    let bank = u64::from(u32_at(&b, bank_section + 12));
    assert_eq!(bank % 8, 0);
    let text = *offsets.iter().find(|&&p| &b[p..p + 5] == b".text").unwrap();
    let pos = u32_at(&b, text + 20) as usize;
    check_machine_code(
        &b[pos..pos + u32_at(&b, text + 8) as usize],
        u64::from(u32_at(&b, text + 12)),
        bank,
    );
}

#[test]
fn atomic_bank_emits_real_aligned_x64_operations_for_elf_and_pe() {
    let f = Fixture::new();
    f.source(include_str!("../examples/native/atomic_bank.mika"));
    let elf = f.build("linux-x86_64", "atomic.native");
    let pe = f.build("windows-x86_64", "atomic.exe");
    check_elf(&elf);
    check_pe(&pe);
    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    {
        let host = if cfg!(windows) { &pe } else { &elf };
        let expected =
            "0\n5\n12\n12\ntrue\nfalse\n3\n99\n0\n9223372036854775807\n-9223372036854775808\n";
        // Each process begins with its own fresh zero-filled bank.
        for _ in 0..2 {
            assert_eq!(ok(Command::new(host).output().unwrap()), expected);
        }
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
fn atomic_indices_trap_before_access() {
    let f = Fixture::new();
    let target = if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let suffix = if cfg!(windows) { "exe" } else { "native" };
    for (case, index) in [-1, 64, i64::MAX].into_iter().enumerate() {
        let out = format!("bad-{case}.{suffix}");
        f.source(&format!("import {{ atomic_load }} from @atomic\nfunc int index() {{ return {index} }}\nfunc main() {{ println(atomic_load(index())) }}"));
        let executable = f.build(target, &out);
        let output = Command::new(&executable).output().unwrap();
        assert!(!output.status.success(), "{index}: unexpectedly succeeded");
        assert!(output.stdout.is_empty());
        assert!(
            log(&output).contains("atomic index must be 0..63"),
            "{}",
            log(&output)
        );
    }
}

#[test]
fn sync_aliases_replay_in_checked_packages() {
    let f = Fixture::new();
    f.source(include_str!("../examples/native/thread_channel.mika"));
    ok(f.mikasa(&["vm", "build", "--owned", "main.mika", "-o", "checked.ast"]));
    fs::remove_file(f.0.join("main.mika")).unwrap();
    assert_eq!(
        ok(f.mikasa(&["vm", "run", "--owned", "checked.ast"])),
        "42\n22\n"
    );
}

#[test]
fn named_atomic_bank_runs_in_vm_artifacts_but_remains_effectful() {
    let f = Fixture::new();
    f.source("import { atomic_load } from @atomic\nfunc main() { println(atomic_load(0)) }\n");
    assert_eq!(ok(f.mikasa(&["vm", "run", "main.mika"])), "0\n");
    ok(f.mikasa(&["vm", "build", "main.mika"]));
    assert_eq!(ok(f.mikasa(&["vm", "run", "main.ast"])), "0\n");
    ok(f.mikasa(&["vm", "check", "main.mika", "--owned"]));
    ok(f.mikasa(&["vm", "build", "main.mika", "--owned", "-o", "checked.ast"]));
    assert_eq!(
        ok(f.mikasa(&["vm", "run", "--owned", "checked.ast"])),
        "0\n"
    );
    #[cfg(feature = "jit")]
    assert_eq!(ok(f.mikasa(&["jit", "main.mika"])), "0\n");
    for source in [
        "import { atomic_load } from @atomic\nfunc Pure<int> read() { return atomic_load(0) }\nfunc main() { println(read()) }\n",
        "import { atomic_load } from @atomic\n#[needs()]\nfunc int read() { return atomic_load(0) }\nfunc main() { println(read()) }\n",
        "import { atomic_load } from @atomic\nfunc int atomic_load(index: int) { return 100 }\nfunc main() {}\n",
        "import { AtomicInt } from @atomic\nfunc main() {}\n",
        "import { Ordering, fence } from @atomic\nfunc main() {}\n",
        "import { AtomicPtr } from @atomic\nfunc main() {}\n",
        "import { Mutex } from @sync\nfunc main() {}\n",
        "import * from @atomic\nfunc main() {}\n",
    ] {
        f.source(source);
        let output=f.mikasa(&["vm","build","main.mika","--native","--target","windows-x86_64","-o","rejected.exe"]);
        assert!(!output.status.success(),"{source}: unexpectedly succeeded");
        assert!(!f.0.join("rejected.exe").exists());
    }
}

#[test]
fn ordered_atomic_bank_emits_unlocked_mov_and_preserves_values() {
    let f = Fixture::new();
    f.source(r#"import { atomic_load_relaxed, atomic_load_acquire, atomic_store_relaxed, atomic_store_release } from @atomic
func main() {
    println(atomic_load_relaxed(0))
    atomic_store_relaxed(0, 7)
    println(atomic_load_acquire(0))
    atomic_store_release(63, -42)
    println(atomic_load_relaxed(63))
}"#);
    let elf = f.build("linux-x86_64", "ordered.native");
    let pe = f.build("windows-x86_64", "ordered.exe");
    for path in [&elf, &pe] {
        let b = fs::read(path).unwrap();
        // After LEA computes the checked bank address, the load is a MOV;
        // stores load the operand slot and then use an ordinary aligned MOV.
        assert!(b
            .windows(7)
            .any(|w| w == [0x48, 0x8d, 0x14, 0xc2, 0x48, 0x8b, 0x02]));
        assert!(b.windows(32).any(|w| w[..4] == [0x48, 0x8d, 0x14, 0xc2]
            && w[4..].windows(3).any(|x| x == [0x48, 0x89, 0x02])));
    }
    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    {
        let host = if cfg!(windows) { &pe } else { &elf };
        assert_eq!(ok(Command::new(host).output().unwrap()), "0\n7\n-42\n");
        let target = if cfg!(windows) {
            "windows-x86_64"
        } else {
            "linux-x86_64"
        };
        for (case, (op, args)) in [
            ("atomic_load_relaxed", "-1"),
            ("atomic_load_acquire", "64"),
            ("atomic_store_relaxed", "64, 9"),
            ("atomic_store_release", "-1, 9"),
        ]
        .into_iter()
        .enumerate()
        {
            let call = if op.contains("load") {
                format!("println({op}({args}))")
            } else {
                format!("{op}({args})")
            };
            f.source(&format!(
                "import {{ {op} }} from @atomic\nfunc main() {{ {call} }}"
            ));
            let bad = f.build(
                target,
                &format!(
                    "ordered-bad-{case}.{}",
                    if cfg!(windows) { "exe" } else { "native" }
                ),
            );
            let output = Command::new(bad).output().unwrap();
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            assert!(log(&output).contains("atomic index must be 0..63"));
        }
    }
}

#[test]
fn atomic_rmw_and_fences_emit_and_execute_real_machine_code() {
    let f = Fixture::new();
    f.source(include_str!("../examples/native/atomic_extended.mika"));
    let elf = f.build("linux-x86_64", "rmw.native");
    let pe = f.build("windows-x86_64", "rmw.exe");
    for path in [&elf, &pe] {
        let code = fs::read(path).unwrap();
        assert!(code.windows(5).any(|x| x == [0xf0, 0x48, 0x0f, 0xb1, 0x0a]));
    }
    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    {
        let host = if cfg!(windows) { &pe } else { &elf };
        assert_eq!(
            ok(Command::new(host).output().unwrap()),
            "15\n3\n11\n10\n-3\n-9\n17\n17\n17\n8000\n"
        );
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
fn atomic_extended_bad_index_traps() {
    let f = Fixture::new();
    f.source(
        "import { atomic_fetch_xor } from @atomic\nfunc main() { println(atomic_fetch_xor(64,7)) }",
    );
    let target = if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let bad = f.build(target, "rmw-bad.exe");
    let result = Command::new(bad).output().unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(log(&result).contains("atomic index must be 0..63"));
}
