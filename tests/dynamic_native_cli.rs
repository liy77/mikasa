//! Dynamic native code and the layout of Windows executables.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("mikasa-dynamic-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn put(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("MIKASA_STRICT")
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

fn text(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

fn word(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize
}

fn half(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap()) as usize
}

/// (name, rva, size, file offset)
fn sections(b: &[u8]) -> Vec<(String, usize, usize, usize)> {
    let pe = word(b, 0x3c);
    let table = pe + 24 + half(b, pe + 20);
    (0..half(b, pe + 6))
        .map(|i| {
            let at = table + 40 * i;
            let name = String::from_utf8_lossy(&b[at..at + 8])
                .trim_end_matches('\0')
                .to_owned();
            (name, word(b, at + 12), word(b, at + 8), word(b, at + 20))
        })
        .collect()
}

fn offset(b: &[u8], rva: usize) -> usize {
    let (_, start, _, raw) = sections(b)
        .into_iter()
        .find(|(_, start, size, _)| (*start..start + size).contains(&rva))
        .expect("rva inside a section");
    raw + rva - start
}

#[test]
fn windows_executables_are_complete_pe_images() {
    let f = Fixture::new("pe");
    f.put(
        "main.mika",
        "func int twice(n: int) { return n * 2 }\nfunc main() { println(twice(21)) }",
    );
    text(f.run(&[
        "build",
        "--target",
        "windows-x86_64",
        "main.mika",
        "-o",
        "a.exe",
    ]));
    let b = fs::read(f.0.join("a.exe")).unwrap();
    assert_eq!(&b[..2], b"MZ");
    let pe = word(&b, 0x3c);
    assert_eq!(&b[pe..pe + 4], b"PE\0\0");
    assert!(b[..pe]
        .windows(39)
        .any(|w| w == b"This program cannot be run in DOS mode."));
    assert_eq!(half(&b, pe + 4), 0x8664);
    let opt = pe + 24;
    assert_eq!(half(&b, opt), 0x20b);
    let directory = |i: usize| (word(&b, opt + 112 + 8 * i), word(&b, opt + 116 + 8 * i));

    // Unwind entries are sorted and describe the functions.
    let (rva, size) = directory(3);
    assert!(size >= 24 && size % 12 == 0);
    let table = offset(&b, rva);
    let mut last = 0;
    for at in (table..table + size).step_by(12) {
        let (start, end) = (word(&b, at), word(&b, at + 4));
        assert!(start >= last && start < end);
        last = end;
        assert_eq!(b[offset(&b, word(&b, at + 8))] & 7, 1);
    }

    // Version information and a manifest.
    let (rva, size) = directory(2);
    let root = offset(&b, rva);
    let tree = &b[root..root + size];
    assert_eq!(half(tree, 14), 2);
    assert_eq!((word(tree, 16), word(tree, 24)), (16, 24));
    assert!(tree.windows(9).any(|w| w == b"asInvoker"));

    // Checksum.
    let mut sum = 0u64;
    for (i, pair) in b.chunks(2).enumerate() {
        if i * 2 != opt + 64 && i * 2 != opt + 66 {
            sum += u64::from(u16::from_le_bytes([pair[0], *pair.get(1).unwrap_or(&0)]));
            sum = (sum & 0xffff) + (sum >> 16);
        }
    }
    sum = (sum & 0xffff) + (sum >> 16);
    assert_eq!(word(&b, opt + 64), sum as usize + b.len());
}

#[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
mod host {
    use super::*;

    const MIXED: &str = r#"
import { args } from @std
func f32 half(n: f32) { return n / 2.0 }
func main() {
    values = [1, "two", half(5.0), [true]]
    defer { println("done") }
    println(values)
    println(args().len())
}
"#;

    fn exe() -> &'static str {
        if cfg!(windows) {
            "app.exe"
        } else {
            "app"
        }
    }

    #[test]
    fn programs_the_static_compiler_refuses_run_like_the_vm() {
        let f = Fixture::new("auto");
        f.put("main.mika", MIXED);
        let expected = text(f.run(&["run", "--backend", "vm", "main.mika", "--", "a"]));
        assert!(expected.contains("done"));
        assert!(!f.run(&["run", "--strict", "main.mika"]).status.success());
        assert_eq!(text(f.run(&["run", "main.mika", "--", "a"])), expected);
        assert_eq!(
            text(f.run(&["run", "--dynamic", "main.mika", "--", "a"])),
            expected
        );

        text(f.run(&["build", "main.mika", "-o", exe()]));
        let path = f.0.join(exe());
        let out = Command::new(&path).arg("a").output().unwrap();
        assert_eq!(text(out), expected);
        if cfg!(windows) {
            let b = fs::read(&path).unwrap();
            assert!(sections(&b).iter().any(|s| s.0 == ".mika"));
        }
    }

    #[test]
    fn mistakes_stay_refused() {
        let f = Fixture::new("mistakes");
        for source in [
            "func main() { println(missing) }",
            "func main() { nothing() }",
            "func int f() { return \"text\" }\nfunc main() { println(f()) }",
            "func f(a: int) { println(a) }\nfunc main() { f() }",
            "func helper() { println(1) }",
            "func main() { a = 1\n a = 2\n println(a) }",
            "func main() { a: int = \"x\"\n println(a) }",
            "func f(a: int) { println(a) }\nfunc main() { s = \"x\"\n f(s) }",
            "func int f() { return 1 }\nfunc int f() { return 2 }\nfunc main() { println(f()) }",
            "func Pure<int> f() { println(1)\n return 1 }\nfunc main() { println(f()) }",
        ] {
            f.put("main.mika", source);
            let out = f.run(&["run", "main.mika"]);
            assert!(!out.status.success(), "{source}: {out:?}");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!err.contains("runtime error"), "{source}: {err}");
        }
    }

    #[test]
    fn runtime_errors_and_timeouts_end_the_run() {
        let f = Fixture::new("errors");
        f.put("main.mika", "func main() { xs = [1]\n println(xs[3]) }");
        let out = f.run(&["run", "--dynamic", "main.mika"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("index 3 out of bounds"));
        f.put("main.mika", "func main() { mut i = 0\n loop { i += 1 } }");
        let out = f.run(&[
            "run",
            "--dynamic",
            "--services",
            "--timeout-seconds",
            "1",
            "main.mika",
        ]);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("timed out"));
    }

    #[test]
    fn service_programs_build_into_one_executable() {
        let f = Fixture::new("services");
        f.put(
            "main.mika",
            r#"
import { buffer_write_text, buffer_get } from @buffer
import { sha256, hex_encode } from @data
func main() {
    size = buffer_write_text(0,"abc")
    n = sha256(0,size,64,32)
    println(hex_encode(64,n,128,64))
    println(buffer_get(128))
}
"#,
        );
        assert_eq!(text(f.run(&["run", "--dynamic", "main.mika"])), "64\n98\n");
        let denied = f.run(&["run", "--dynamic", "--no-services", "main.mika"]);
        assert!(!denied.status.success());
        assert!(String::from_utf8_lossy(&denied.stderr).contains("--services"));
        text(f.run(&["build", "--services", "main.mika", "-o", exe()]));
        f.put(
            "net.mika",
            "import { is_port_open } from @net_legacy\nfunc main() { println(is_port_open(\"127.0.0.1\", 9)) }",
        );
        for flags in [&["run", "net.mika"][..], &["run", "--dynamic", "net.mika"]] {
            let out = f.run(flags);
            assert!(!out.status.success(), "{out:?}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("--services"),
                "{out:?}"
            );
        }
        let out = Command::new(f.0.join(exe())).output().unwrap();
        assert_eq!(text(out), "64\n98\n");
    }
}
