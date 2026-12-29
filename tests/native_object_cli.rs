//! arm64 objects from the shipped CLI. The files are checked on every system; they also run
//! where Linux has qemu-aarch64 and the arm64 cross compiler.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROGRAM: &str = r#"
#[link(name = "host", kind = "static")]
extern "C" {
    func i64 host_add(a: i64, b: i32);
    func str host_name(text: str);
}
#[cfg(target_arch = "aarch64")]
func int bits() { return 64 }
#[cfg(not(target_arch = "aarch64"))]
func int bits() { return 0 }
func int total(limit: int) {
    mut sum = 0
    for i in 0..limit { sum += i }
    return sum
}
func main() {
    println(total(5) + bits())
    println(host_add(40, 2))
    println(host_name("a" + "b"))
    println(total(3) / (total(1)))
}
"#;

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("mikasa-object-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("app.mika"), PROGRAM).unwrap();
        Self(path)
    }
    fn build(&self, target: &str, output: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .args(["build", "--target", target, "-o", output])
            .arg("app.mika")
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(out: &Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn apple_objects_name_their_platform() {
    let dir = Scratch::new("apple");
    for (target, platform) in [
        ("macos-arm64", 1),
        ("ios-arm64", 2),
        ("ios-simulator-arm64", 7),
    ] {
        let name = format!("{target}.o");
        success(&dir.build(target, &name));
        let object = fs::read(dir.file(&name)).unwrap();
        assert_eq!(word(&object, 0), 0xfeed_facf, "{target}");
        assert_eq!(word(&object, 4), 0x0100_000c, "{target}: arm64");
        assert_eq!(word(&object, 12), 1, "{target}: a relocatable object");
        let (mut at, mut found) = (32, None);
        for _ in 0..word(&object, 16) {
            // LC_BUILD_VERSION
            if word(&object, at) == 0x32 {
                found = Some(word(&object, at + 8));
            }
            at += word(&object, at + 4) as usize;
        }
        assert_eq!(found, Some(platform), "{target}");
        for symbol in ["_mikasa_main", "_host_add", "_host_name"] {
            let wanted = [symbol.as_bytes(), b"\0"].concat();
            assert!(
                object.windows(wanted.len()).any(|w| w == wanted),
                "{target}: {symbol}"
            );
        }
    }
    assert!(dir.file("mikasa_aot_rt.c").is_file());
}

#[test]
fn a_file_that_is_not_the_runtime_is_kept() {
    let dir = Scratch::new("kept");
    fs::write(dir.file("mikasa_aot_rt.c"), "int mine;\n").unwrap();
    let out = dir.build("ios-arm64", "app.o");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("mikasa_aot_rt.c"));
    assert_eq!(
        fs::read_to_string(dir.file("mikasa_aot_rt.c")).unwrap(),
        "int mine;\n"
    );
}

#[test]
fn a_mocidaui_document_is_not_an_object() {
    let dir = Scratch::new("ui");
    fs::write(dir.file("app.mika"), "view Hello() { label(\"Hi\") }\n").unwrap();
    let out = dir.build("ios-arm64", "app.o");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("MocidaUI document"));
    assert!(!dir.file("app.o").exists());
}

#[test]
fn a_linux_object_runs_with_c() {
    let dir = Scratch::new("linux");
    success(&dir.build("linux-arm64", "app.o"));
    let object = fs::read(dir.file("app.o")).unwrap();
    assert_eq!(&object[..4], b"\x7fELF");
    assert_eq!(object[18], 183, "arm64");
    let native = cfg!(all(target_os = "linux", target_arch = "aarch64"));
    let compiler = if native {
        "cc"
    } else {
        "aarch64-linux-gnu-gcc"
    };
    let has = |tool: &str| Command::new(tool).arg("--version").output().is_ok();
    if !has(compiler) || !(native || has("qemu-aarch64")) {
        eprintln!("skipped the run: needs {compiler} and qemu-aarch64");
        return;
    }
    fs::write(
        dir.file("host.c"),
        "#include <stdint.h>\n#include <string.h>\n\
         int64_t host_add(int64_t a, int32_t b) { return a + b; }\n\
         const char *host_name(const char *t) { return strcmp(t, \"ab\") ? \"wrong\" : \"right\"; }\n",
    )
    .unwrap();
    let link = Command::new(compiler)
        .args(["-static", "-DMIKASA_AOT_MAIN", "mikasa_aot_rt.c", "host.c"])
        .args(["app.o", "-lm", "-o", "app"])
        .current_dir(&dir.0)
        .output()
        .unwrap();
    success(&link);
    let app: &Path = &dir.file("app");
    let out = if native {
        Command::new(app).output()
    } else {
        Command::new("qemu-aarch64").arg(app).output()
    }
    .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "74\n42\nright\n");
    // The last line divides by zero.
    assert!(!out.status.success());
}

#[test]
fn arm64_unix_objects_use_aarch64_elf() {
    for target in [
        "android-arm64",
        "freebsd-arm64",
        "netbsd-arm64",
        "openbsd-arm64",
    ] {
        let dir = Scratch::new(target);
        success(&dir.build(target, "app.o"));
        let bytes = fs::read(dir.file("app.o")).unwrap();
        assert_eq!(&bytes[..6], b"\x7fELF\x02\x01");
        assert_eq!(&bytes[16..20], &[1, 0, 183, 0]);
    }
}
