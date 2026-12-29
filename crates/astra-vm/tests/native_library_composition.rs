//! One real locked AOT binary links the three bundled native Mikasa libraries.
#![forbid(unsafe_code)]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const PROGRAM: &str = r#"
import { csv_rewrite } from csv
import { base64_encode_stream } from native_base64
import { zlib_buffer_limit, zlib_compress } from zlib
import { zlib_decompress } from zlib

func IO<void> zlib_roundtrip() {
    if zlib_buffer_limit() < 4160 { native_exit(71) }
    native_byte_set(512, 0)
    native_byte_set(513, 240)
    native_byte_set(514, 159)
    native_byte_set(515, 152)
    native_byte_set(516, 128)
    if zlib_compress(512, 5, 513, 64) != -4 { native_exit(72) }
    compressed = zlib_compress(512, 5, 1024, 256)
    if compressed <= 0 { native_exit(73) }
    if zlib_decompress(1024, compressed, 4096, 64) != 5 { native_exit(74) }
    for i in 0..5 {
        if native_byte_get(512 + i) != native_byte_get(4096 + i) { native_exit(75) }
    }
}

func IO<void> main() {
    if native_argc() != 1 { native_exit(64) }
    if native_arg_load(0, 0, 8) != 1 { native_exit(64) }
    mode = native_byte_get(0)
    zlib_roundtrip()
    if mode == 99 {
        if csv_rewrite(4096, false) != 0 { native_exit(2) }
    } else if mode == 98 {
        base64_encode_stream()
    } else {
        native_exit(64)
    }
}
"#;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-native-library-composition-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn command(&self, program: impl AsRef<std::path::Path>) -> Command {
        let mut command = Command::new(program.as_ref());
        command
            .current_dir(&self.0)
            .env("PATH", "")
            .env_remove("CARGO")
            .env_remove("RUSTC");
        command
    }

    fn astra(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_astra"))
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

fn stdout(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    output.stdout
}

#[test]
fn locked_native_libraries_compile_and_run_together_without_path() {
    let f = Fixture::new();
    fs::write(f.0.join("main.mika"), PROGRAM).unwrap();
    fs::write(f.0.join("mikasa.toml"), "[project]\nentry = 'main.mika'\n").unwrap();

    stdout(f.astra(&["lock", "--target", "linux-x86_64"]));
    stdout(f.astra(&[
        "build",
        "--native",
        "--locked",
        "--target",
        "linux-x86_64",
        "-o",
        "toolbox",
    ]));
    assert!(fs::read(f.0.join("toolbox"))
        .unwrap()
        .starts_with(b"\x7fELF"));

    // Test library composition independently of Linux argv helpers.
    let (library, _) = PROGRAM.split_once("func IO<void> main()").unwrap();
    let windows = format!("{library}func IO<void> main() {{\n zlib_roundtrip()\n csv_rewrite(4096, false)\n base64_encode_stream()\n}}");
    fs::write(f.0.join("main.mika"), windows).unwrap();
    stdout(f.astra(&[
        "build",
        "--native",
        "--target",
        "windows-x86_64",
        "-o",
        "toolbox.exe",
    ]));
    assert!(fs::read(f.0.join("toolbox.exe"))
        .unwrap()
        .starts_with(b"MZ"));

    // Both builds are cross-host. Only execute the emitted Linux x86-64 ELF
    // when the host can actually run it, with no compiler or source nearby.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        fs::remove_file(f.0.join("main.mika")).unwrap();
        fs::remove_file(f.0.join("astra.linux-x86_64.lock")).unwrap();

        let run = |mode: &str, data: &[u8]| {
            let input = f.0.join("input");
            fs::write(&input, data).unwrap();
            stdout(
                f.command(f.0.join("toolbox"))
                    .arg(mode)
                    .stdin(fs::File::open(input).unwrap())
                    .output()
                    .unwrap(),
            )
        };
        assert_eq!(
            run("c", b"alpha,\"b\xc3\xa9,eta\"\n,\0\r\n"),
            b"\"alpha\",\"b\xc3\xa9,eta\"\r\n\"\",\"\0\"\r\n"
        );
        assert_eq!(run("b", b"\0\xfffoo"), b"AP9mb28=");
    }
}
