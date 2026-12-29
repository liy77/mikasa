#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const READ: &str = r#"import { read_text_bounded } from @fs
func main() {
    match read_text_bounded("approved.txt", 100) {
        Ok(text) => println(text),
        Err(code) => println(code),
    }
}
"#;

const LIST: &str = r#"import { list_sorted } from @fs
func main() {
    match list_sorted("directory", 2) {
        Ok(names) => {
            println(names[0])
            println(names[1])
        },
        Err(code) => println(code),
    }
}
"#;

const WRITE: &str = r#"import { write_text_atomic } from @fs
func main() {
    match write_text_atomic("approved.txt", "new-é") {
        Ok(_) => println("wrote"),
        Err(code) => println(code),
    }
}
"#;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("astra-ordinary-fs-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, source: &str, command: &str, grant: Option<(&str, &Path)>) -> Output {
        let file = self.0.join("main.mika");
        fs::write(&file, source).unwrap();
        let mut cli = Command::new(env!("CARGO_BIN_EXE_astra"));
        cli.current_dir(&self.0).arg(command).arg(file);
        if let Some((flag, path)) = grant {
            cli.arg(flag).arg(path).arg("--trace");
        }
        cli.output().unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(o: Output) -> String {
    assert!(o.status.success(), "{o:?}");
    String::from_utf8(o.stdout).unwrap().replace("\r\n", "\n")
}

fn native(o: Output) -> String {
    let trace = String::from_utf8_lossy(&o.stderr);
    assert!(
        trace.contains(if cfg!(windows) {
            "execution=pe-child"
        } else {
            "execution=elf-child"
        }),
        "{o:?}"
    );
    text(o)
}

#[test]
fn same_source_hosted_and_vm_under_separate_grants() {
    let s = Scratch::new();
    let file = s.0.join("approved.txt");
    let other_dir = s.0.join("directory");
    let other = s.0.join("different.txt");
    fs::write(&file, "some-é").unwrap();
    fs::write(&other, "unchanged").unwrap();
    fs::create_dir(&other_dir).unwrap();
    fs::write(other_dir.join("z-ë"), "not read").unwrap();
    fs::write(other_dir.join("alpha"), "not read").unwrap();

    let read = |source: &str| s.run(source, "native-hosted-file", Some(("--allow-read", &file)));
    let list = |source: &str| {
        s.run(
            source,
            "native-hosted-list",
            Some(("--allow-list", &other_dir)),
        )
    };
    let write = |source: &str| {
        s.run(
            source,
            "native-hosted-write",
            Some(("--allow-write", &file)),
        )
    };
    assert_eq!(native(read(READ)), "some-é\n");
    assert_eq!(native(read(READ)), text(s.run(READ, "run", None)));
    let limited = READ.replace("100", "1");
    assert_eq!(native(read(&limited)), "byte_limit_exceeded\n");
    assert_eq!(native(read(&limited)), text(s.run(&limited, "run", None)));
    assert_eq!(native(list(LIST)), "alpha\nz-ë\n");
    assert_eq!(native(list(LIST)), text(s.run(LIST, "run", None)));
    let limited = LIST.replace(", 2)", ", 1)");
    assert_eq!(native(list(&limited)), "entry_limit_exceeded\n");
    assert_eq!(native(list(&limited)), text(s.run(&limited, "run", None)));
    assert_eq!(native(write(WRITE)), "wrote\n");
    assert_eq!(fs::read_to_string(&file).unwrap(), "new-é");
    fs::write(&file, "reset").unwrap();
    assert_eq!(text(s.run(WRITE, "run", None)), "wrote\n");
    assert_eq!(fs::read_to_string(&file).unwrap(), "new-é");

    let denied = s.run(
        WRITE,
        "native-hosted-write",
        Some(("--allow-write", &other)),
    );
    assert!(
        !denied.status.success() && denied.stdout.is_empty(),
        "{denied:?}"
    );
    assert_eq!(fs::read_to_string(&other).unwrap(), "unchanged");
    let denied = s.run(WRITE, "native-hosted-write", None);
    assert!(
        !denied.status.success() && denied.stdout.is_empty(),
        "{denied:?}"
    );
    let denied = write(&WRITE.replace("approved.txt", "../approved.txt"));
    assert!(
        !denied.status.success() && denied.stdout.is_empty(),
        "{denied:?}"
    );
    let denied = read(&READ.replace("println(text)", "println(text + text)"));
    assert!(
        !denied.status.success() && denied.stdout.is_empty(),
        "{denied:?}"
    );
    fs::write(&file, "some-é").unwrap();
    let built = s.run(READ, "native", None);
    assert!(built.status.success(), "{built:?}");
    let image = if cfg!(windows) {
        s.0.join("main.exe")
    } else {
        s.0.join("main.native")
    };
    let native_read = Command::new(&image).current_dir(&s.0).output().unwrap();
    assert!(native_read.status.success(), "{native_read:?}");
    assert_eq!(
        String::from_utf8_lossy(&native_read.stdout).replace("\r\n", "\n"),
        text(s.run(READ, "run", None))
    );
}
