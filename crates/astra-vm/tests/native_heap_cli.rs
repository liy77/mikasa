//! End-to-end collection tests: checked source -> real CLI -> machine code.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-vec-cli-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create directory: {error}"),
            }
        }
    }

    fn program(&self, filename: &str, source: &str) -> PathBuf {
        let file = self.0.join(filename);
        fs::write(&file, source).unwrap();
        file
    }

    fn native(&self, file: &Path) -> PathBuf {
        let exe = file.with_extension(if cfg!(windows) { "exe" } else { "native" });
        success(&self.astra(&["native"], file, Some(&exe)));
        exe
    }

    fn astra(&self, args: &[&str], file: &Path, output: Option<&Path>) -> Output {
        let mut astra = Command::new(env!("CARGO_BIN_EXE_astra"));
        astra
            .args(args)
            .arg(file)
            .env("PATH", self.0.join("no-external-tools"));
        if let Some(output) = output {
            astra.arg("-o").arg(output);
        }
        astra.output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(result: &Output) {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

const COLLECTIONS: &str = r#"
func nested(depth: int) -> int {
    mut values: Vec<int> = Vec::new()
    for i in 0..8500 { values.push(i * 3) }
    values[2] = -7
    mut result = values[2] + values.pop().unwrap()
    if depth == 0 { return result }
    return result + nested(depth - 1)
}
func main() {
    mut source: Vec<int> = [5, 3]
    mut values = source
    mut count = values.len()
    values.push(count)
    println(values[1], values.pop().unwrap(), values.len(), nested(2))
    drop(values)
    mut flags: Vec<bool> = [true, false]
    flags[0] = false
    println(flags[0], flags.pop().unwrap(), flags.is_empty())
    flags.pop()
    flags.pop()
    println(flags.is_empty())
}
"#;
const EXPECTED: &[u8] = b"3 2 2 76470\nfalse false false\ntrue\n";

#[test]
fn vectors_run_without_source_vm_or_toolchain_in_aot() {
    let dir = Scratch::new();
    let source = dir.program("collections.mika", COLLECTIONS);
    let exe = dir.native(&source);
    fs::remove_file(source).unwrap();
    let result = Command::new(exe)
        .env("PATH", dir.0.join("no-external-tools"))
        .output()
        .unwrap();
    success(&result);
    assert_eq!(result.stdout, EXPECTED);
}

#[test]
fn vectors_fail_closed_on_oob_empty_pop_and_limit() {
    let dir = Scratch::new();
    for (i, (source, error)) in [
        (
            "func main() { mut xs: Vec<int> = [1]; println(xs[-1]); }",
            "vector index out of bounds",
        ),
        (
            "func main() { mut xs: Vec<int> = []; println(xs.pop().unwrap()); }",
            "cannot unwrap pop from an empty vector",
        ),
        (
            "func main() { mut xs: Vec<int> = []; repeat 33554431 { xs.push(1); } }",
            "vector allocation limit exceeded",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let source = dir.program(&format!("reject{i}.mika"), source);
        let exe = dir.native(&source);
        let result = Command::new(exe)
            .env("PATH", dir.0.join("no-external-tools"))
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(error),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        #[cfg(feature = "jit")]
        {
            let result = dir.astra(&["jit"], &source, None);
            assert!(!result.status.success());
            assert!(
                String::from_utf8_lossy(&result.stderr).contains(error),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }
}

#[cfg(feature = "jit")]
#[test]
fn jit_collections_are_fresh_when_reusing_the_same_machine_code() {
    let dir = Scratch::new();
    let source = dir.program("jit-collections.mika", COLLECTIONS);
    let jit = dir.astra(&["jit", "--repeat", "3"], &source, None);
    success(&jit);
    assert_eq!(jit.stdout, EXPECTED.repeat(3));
}

fn n32(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

fn n64(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

#[test]
fn windows_pe_vectors_have_bounded_rw_state_and_optional_kernel_thunks() {
    let dir = Scratch::new();
    let source = dir.program("win.mika", COLLECTIONS);
    let args = ["native", "--target", "windows-x86_64"];
    let pe = dir.0.join("vectors.exe");
    success(&dir.astra(&args, &source, Some(&pe)));
    let image = fs::read(pe).unwrap();
    let pe = n32(&image, 0x3c) as usize;
    assert_eq!(&image[pe..pe + 4], b"PE\0\0");
    let opt = pe + 24;
    let text = opt + 240;
    let idata = text + 40;
    assert_eq!(n32(&image, text + 36), 0x60000020); // RX, not writable
    assert_eq!(n32(&image, idata + 36), 0xc0000040); // RW, never executable
    let data_rva = n32(&image, idata + 12) as usize;
    let raw_data = n32(&image, idata + 20) as usize;
    let raw = |rva: usize| rva - data_rva + raw_data;
    let imports = raw(n32(&image, opt + 120) as usize);
    let iat_rva = n32(&image, imports + 16) as usize;
    assert_eq!(n32(&image, opt + 208) as usize, iat_rva);
    assert_eq!(n32(&image, opt + 212), 48); // five imports + terminator
    let iat = raw(iat_rva);
    let int = raw(n32(&image, imports) as usize);
    for (i, name) in [
        "ExitProcess",
        "GetStdHandle",
        "WriteFile",
        "VirtualAlloc",
        "VirtualFree",
    ]
    .iter()
    .enumerate()
    {
        let thunk = n64(&image, iat + i * 8);
        assert_eq!(thunk, n64(&image, int + i * 8));
        let offset = raw(thunk as usize) + 2; // skip import hint
        assert_eq!(&image[offset..offset + name.len()], name.as_bytes());
        assert_eq!(image[offset + name.len()], 0);
    }
    assert_eq!(n64(&image, iat + 40), 0);
    assert_eq!(n64(&image, int + 40), 0);

    let pos = n32(&image, text + 20) as usize;
    let address = n32(&image, text + 12) as usize;
    let len = n32(&image, text + 8) as usize;
    let code = &image[pos..pos + len];
    let ip_relative = |index: usize, instr_len: usize, disp: &[u8]| {
        (address + index + instr_len)
            .checked_add_signed(i32::from_le_bytes(disp.try_into().unwrap()) as isize)
    };
    let calls_to = |slot: usize| {
        code.windows(6)
            .enumerate()
            .filter(|(i, w)| {
                w[..2] == [0xff, 0x15] && ip_relative(*i, 6, &w[2..]) == Some(iat_rva + slot * 8)
            })
            .count()
    };
    assert_eq!(calls_to(3), 3); // grow commit, initial reserve, initial commit
    assert_eq!(calls_to(4), 1); // release of full reservation
    let budget_rva = data_rva + n32(&image, idata + 8) as usize - 32;
    assert_eq!(budget_rva % 8, 0);
    assert_eq!(n64(&image, raw(budget_rva)), 0);
    assert!(
        code.windows(7)
            .enumerate()
            .filter(|(i, w)| {
                w[..3] == [0x4c, 0x8d, 0x05] && ip_relative(*i, 7, &w[3..]) == Some(budget_rva)
            })
            .count()
            >= 3
    );
    // Reservations now charge the budget before OS allocation via CAS, and
    // release performs a locked subtraction. The old post-allocation add
    // would race another thread and is intentionally no longer emitted.
    assert_eq!(
        code.windows(5)
            .filter(|w| *w == [0xf0, 0x4d, 0x0f, 0xb1, 0x08])
            .count(),
        2
    );
    assert!(code.windows(4).any(|w| w == [0xf0, 0x49, 0x29, 0x30]));
}

#[test]
fn releasing_vectors_restores_the_live_heap_budget() {
    let dir = Scratch::new();
    let source = dir.program(
        "reuse.mika",
        r#"
func use_pages() -> int {
    mut values: Vec<int> = Vec::new()
    repeat 525000 { values.push(9) }
    return values.len()
}
func main() {
    mut total = 0
    repeat 9 { total += use_pages() }
    println(total)
}
"#,
    );
    let exe = dir.native(&source);
    fs::remove_file(source).unwrap();
    let result = Command::new(exe)
        .env("PATH", dir.0.join("no-external-tools"))
        .output()
        .unwrap();
    success(&result);
    assert_eq!(result.stdout, b"4725000\n");
}

const VECTOR_ABI: &str = r#"
func mark(value: int) -> int {
    println(value)
    return value
}

func make(value: int) -> Vec<int> {
    mut owned: Vec<int> = [value]
    return owned
}

func flags(value: bool) -> Vec<bool> {
    mut owned: Vec<bool> = [value]
    return owned
}

func mixed(left: int, input: Vec<int>, mode: Vec<bool>, right: int) -> Vec<int> {
    mut owned = input
    if mode[0] { owned.push(left * 10 + right) }
    return owned
}

func descend(input: Vec<int>, depth: int) -> Vec<int> {
    if depth == 0 { return input }
    mut next = input
    next.push(depth)
    return descend(next, depth - 1)
}

func relay(input: Vec<int>) -> Vec<int> { return input }

func choose(first: Vec<int>, second: Vec<int>, left: bool) -> Vec<int> {
    if left { return first }
    return second
}

func consume(input: Vec<int>, read_value: bool) -> int {
    if read_value { return input[0] }
    return input.len()
}

func main() {
    mut first = make(7)
    mut mode = flags(true)
    mut combined = mixed(mark(2), first, mode, mark(5))
    mut recursive = descend(combined, 3)
    mut output = relay(recursive)
    println(output[0], output[1], output.pop().unwrap(), output.len())

    mut total = 0
    for i in 0..17000 {
        mut visit_left = make(8)
        mut visit_right = make(8)
        mut selected = choose(visit_left, visit_right, i % 2 == 0)
        total += consume(selected, i % 2 == 0)
    }
    println(total)
}
"#;

#[test]
fn owned_vector_abi_passes_returns_and_reclaims_both_conditional_branches() {
    let dir = Scratch::new();
    let source = dir.program("vector-abi.mika", VECTOR_ABI);
    let native = dir.native(&source);
    let expected = b"2\n5\n7 25 1 4\n76500\n";

    #[cfg(feature = "jit")]
    {
        let jit = dir.astra(&["jit", "--repeat", "2"], &source, None);
        success(&jit);
        assert_eq!(jit.stdout, expected.repeat(2));
    }

    fs::remove_file(source).unwrap();
    let result = Command::new(native)
        .env("PATH", dir.0.join("no-external-tools"))
        .output()
        .unwrap();
    success(&result);
    assert_eq!(result.stdout, expected);
}

#[test]
fn vector_signatures_do_not_turn_integers_or_other_elements_into_handles() {
    let dir = Scratch::new();
    for (i, source) in [
        "func identity(x: Vec<int>) -> Vec<int> { return x }\nfunc main() { mut bad = identity(1); }",
        "func forged(x: int) -> Vec<int> { return x }\nfunc main() {}",
        "func identity(x: Vec<int>) -> Vec<int> { return x }\nfunc main() { mut flags: Vec<bool> = [true]; mut bad = identity(flags); }",
        "func misdeclared(x: Vec<bool>) -> Vec<int> { return x }\nfunc main() {}",
        "func main() -> Vec<int> { mut values: Vec<int> = []; return values }",
        "func identity(x: Vec<int>) -> Vec<int> { return x }\nfunc main() { mut forged = identity(__astra_vec_int_new()); }",
    ]
    .into_iter()
    .enumerate()
    {
        let file = dir.program(&format!("bad-signature-{i}.mika"), source);
        let out = dir.astra(&["native"], &file, None);
        assert!(!out.status.success(), "unchecked AOT vector signature: {source}");
        assert!(!file.with_extension("native").exists());
        #[cfg(feature = "jit")]
        {
            let out = dir.astra(&["jit"], &file, None);
            assert!(!out.status.success(), "unchecked JIT vector signature: {source}");
        }
    }
}

#[test]
fn a_vector_returned_by_value_keeps_the_same_index_checks() {
    let dir = Scratch::new();
    let source = dir.program(
        "bounds-after-return.mika",
        r#"
func relay(input: Vec<int>) -> Vec<int> { return input }
func main() {
    mut original: Vec<int> = [4]
    mut returned = relay(original)
    println(returned[-1])
}
"#,
    );
    let native = dir.native(&source);
    let output = Command::new(native)
        .env("PATH", dir.0.join("no-external-tools"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("vector index out of bounds"));
    #[cfg(feature = "jit")]
    {
        let output = dir.astra(&["jit"], &source, None);
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("vector index out of bounds"));
    }
}

#[test]
fn utf8_and_typed_maps_match_in_vm_owned_aot_and_jit() {
    let d = Scratch::new();
    let src = d.program(
        "portable.mika",
        include_str!("../../../examples/mikasa/utf8-map.mika"),
    );
    let expected = b"6 0 240 -1\n12 9 240\n-1 -1 -1\ntrue true\ntrue 1 false\nfalse true\n-41\n";
    for args in [&["run"][..], &["run", "--owned"][..]] {
        let out = d.astra(args, &src, None);
        success(&out);
        assert_eq!(out.stdout, expected);
    }
    #[cfg(feature = "jit")]
    {
        let out = d.astra(&["jit"], &src, None);
        success(&out);
        assert_eq!(out.stdout, expected);
    }
    let exe = d.native(&src);
    let out = Command::new(exe).output().unwrap();
    success(&out);
    assert_eq!(out.stdout, expected);
}

#[test]
fn map_full_respects_overwrite_and_scalar_types() {
    let d = Scratch::new();
    let src = d.program(
        "limit.mika",
        r#"
type Map<K,V> = Vec<(K,V)>
func main() {
    mut m: Map<int,int> = []
    for i in 0..4096 { m.push((i,0)) }
    println(m.map_put(4096,7),m.map_put(4095,9),m.map_get_or(4095,0),m.len())
}
"#,
    );
    let exe = d.native(&src);
    let out = Command::new(exe).output().unwrap();
    success(&out);
    assert_eq!(out.stdout, b"false true 9 4096\n");
    for (i, line) in [
        "m.map_put(false,true)",
        "m.map_get_or(1,42)",
        "m.map_has()",
        "42.byte_len()",
        r#""x".byte_at(false)"#,
    ]
    .iter()
    .enumerate()
    {
        let s = d.program(&format!("reject{i}.mika"), &format!("type Map<K,V> = Vec<(K,V)>\nfunc main() {{ mut m: Map<int,bool> = []; println({line}); }}"));
        assert!(!d.astra(&["native"], &s, None).status.success(), "{line}");
        #[cfg(feature = "jit")]
        assert!(!d.astra(&["jit"], &s, None).status.success(), "{line}");
    }
}

#[test]
fn utf8_buffer_is_atomic_at_the_byte_limit() {
    let d = Scratch::new();
    let module = d.program("utf8.mika", include_str!("../../../std/utf8.mika"));
    let src = d.program(
        "buffer.mika",
        concat!(
            "import(\"utf8.mika\")\n",
            include_str!("../../../tests/fixtures/utf8_buffer_main.mika")
        ),
    );
    let golden = include_str!("../../../tests/fixtures/utf8_buffer.expected").replace("\r\n", "\n");
    let expected = golden.as_bytes();
    let exe = d.native(&src);
    let out = Command::new(exe).output().unwrap();
    success(&out);
    assert_eq!(out.stdout, expected);
    for args in [&["run"][..], &["run", "--owned"][..]] {
        let out = d.astra(args, &src, None);
        success(&out);
        assert_eq!(out.stdout, expected);
    }
    #[cfg(feature = "jit")]
    {
        let out = d.astra(&["jit"], &src, None);
        success(&out);
        assert_eq!(out.stdout, expected);
    }
    let artifact = d.0.join("buffer.ast");
    success(&d.astra(&["build", "--owned"], &src, Some(&artifact)));
    fs::remove_file(module).unwrap();
    fs::remove_file(src).unwrap();
    let out = d.astra(&["run", "--owned"], &artifact, None);
    success(&out);
    assert_eq!(out.stdout, expected);
}

#[test]
fn utf8_validation_and_append_report_the_same_result_in_vm_owned_and_aot() {
    let d = Scratch::new();
    d.program("utf8.mika", include_str!("../../../std/utf8.mika"));
    let src = d.program(
        "utf8-validation.mika",
        concat!(
            "import(\"utf8.mika\")\n",
            include_str!("../../../tests/fixtures/utf8_validation_main.mika")
        ),
    );
    let expected =
        include_str!("../../../tests/fixtures/utf8_validation.expected").replace("\r\n", "\n");
    for args in [&["run"][..], &["run", "--owned"][..]] {
        let out = d.astra(args, &src, None);
        success(&out);
        assert_eq!(out.stdout, expected.as_bytes());
    }
    #[cfg(feature = "jit")]
    {
        let out = d.astra(&["jit"], &src, None);
        success(&out);
        assert_eq!(out.stdout, expected.as_bytes());
    }
    for (target, suffix, magic, host) in [
        (
            "linux-x86_64",
            "native",
            b"\x7fELF".as_slice(),
            cfg!(target_os = "linux"),
        ),
        ("windows-x86_64", "exe", b"MZ".as_slice(), cfg!(windows)),
    ] {
        let exe = d.0.join(format!("utf8-validation.{suffix}"));
        success(&d.astra(&["native", "--target", target], &src, Some(&exe)));
        assert!(fs::read(&exe).unwrap().starts_with(magic), "{target}");
        if host {
            let out = Command::new(&exe)
                .env("PATH", d.0.join("no-external-tools"))
                .output()
                .unwrap();
            success(&out);
            assert_eq!(out.stdout, expected.as_bytes());
        }
    }
}
