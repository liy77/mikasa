//! Real PE or Linux ELF execution; never a VM/JIT fallback.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::Path,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const LIST: &str = r#"
import { list_names_limit, list_json } from hosted_file
func void main() {
    match list_names_limit(3) {
        Ok(_) => { list_json() }
        Err(code) => { println("error {}", code) }
    }
}
"#;

const WRITE: &str = r#"
import { write_text_atomic } from hosted_file
func void main() {
    match write_text_atomic("new-é-🙂") {
        Ok(length) => { println(length) }
        Err(code) => { println("error {}", code) }
    }
}
"#;

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-access-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn run(
        &self,
        command: &str,
        source: &str,
        grant: Option<(&str, &Path)>,
    ) -> std::process::Output {
        let src = self.0.join("test.mika");
        fs::write(&src, source).unwrap();
        let mut cli = Command::new(env!("CARGO_BIN_EXE_astra"));
        cli.current_dir(&self.0).args([command, "--trace"]).arg(src);
        if wsl() {
            cli.arg("--wsl");
        }
        if let Some((flag, path)) = grant {
            cli.arg(flag).arg(path);
        }
        cli.output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wsl() -> bool {
    cfg!(windows) && std::env::var_os("MIKASA_TEST_WSL_HOSTED_FILE").is_some()
}

fn route(output: std::process::Output, access: &str) -> String {
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let platform = if cfg!(windows) && !wsl() {
        "target=windows-x86_64 execution=pe-child"
    } else {
        "target=linux-x86_64 execution=elf-child"
    };
    assert!(
        stderr.contains(&format!("{platform} access={access}")),
        "{stderr}"
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn lists_sorted_child_names_once_with_total_entry_cap_and_no_fallback() {
    let s = Scratch::new();
    let dir = s.0.join("approved");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join("directory")).unwrap();
    fs::write(dir.join("directory").join("not-listed"), "").unwrap();
    fs::write(dir.join("z-é"), "").unwrap();
    fs::write(dir.join("a"), "").unwrap();
    let run = |src| s.run("native-hosted-list", src, Some(("--allow-list", &dir)));
    assert_eq!(
        route(run(LIST), "single-list"),
        "[\"a\",\"directory\",\"z-é\"]"
    );
    assert_eq!(
        route(run(&LIST.replace("(3)", "(2)")), "single-list"),
        "error -3\n"
    );
    for source in [
        LIST.replace("(3)", "(\"private\")"),
        LIST.replace("list_json()", "native_write(0, 3)"),
        LIST.replace(
            "Err(code) => { println(\"error {}\", code) }",
            "Err(_) => { list_json() }",
        ),
    ] {
        let bad = run(&source);
        assert!(!bad.status.success() && bad.stdout.is_empty(), "{bad:?}");
    }
    let missing = s.run("native-hosted-list", LIST, None);
    assert!(!missing.status.success() && missing.stdout.is_empty());
    let wrong = s.run("native-hosted-list", LIST, Some(("--allow-write", &dir)));
    assert!(!wrong.status.success() && wrong.stdout.is_empty());
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let malformed = dir.join(std::ffi::OsStr::from_bytes(b"bad-\xff"));
        fs::write(&malformed, "").unwrap();
        assert_eq!(
            route(run(&LIST.replace("(3)", "(4)")), "single-list"),
            "error -4\n"
        );
    }
}

#[test]
fn atomically_replaces_one_approved_host_slot_then_creates_an_empty_file() {
    let s = Scratch::new();
    let slot = s.0.join("grant.txt");
    let sibling = s.0.join("sibling.txt");
    fs::write(&slot, "old").unwrap();
    fs::write(&sibling, "do not touch").unwrap();
    let run = |src, file: &Path| s.run("native-hosted-write", src, Some(("--allow-write", file)));
    let bad = run(
        &WRITE.replace("println(length)", "native_write(length, 1)"),
        &slot,
    );
    assert!(!bad.status.success() && bad.stdout.is_empty(), "{bad:?}");
    assert_eq!(fs::read(&slot).unwrap(), b"old");
    let no_grant = s.run("native-hosted-write", WRITE, None);
    assert!(!no_grant.status.success() && no_grant.stdout.is_empty());
    assert_eq!(fs::read(&slot).unwrap(), b"old");
    let runtime = run(
        &WRITE.replace("println(length)", "println(1 / (length - length))"),
        &slot,
    );
    assert!(
        !runtime.status.success() && runtime.stdout.is_empty(),
        "{runtime:?}"
    );
    assert!(
        String::from_utf8_lossy(&runtime.stderr).contains("did not complete its bounded execution"),
        "{runtime:?}"
    );
    assert_eq!(fs::read(&slot).unwrap(), b"old");
    assert_eq!(route(run(WRITE, &slot), "single-atomic-write"), "11\n");
    assert_eq!(fs::read_to_string(&slot).unwrap(), "new-é-🙂");
    assert_eq!(fs::read(&sibling).unwrap(), b"do not touch");
    let empty = s.0.join("empty");
    assert_eq!(
        route(
            run(&WRITE.replace("new-é-🙂", ""), &empty),
            "single-atomic-write"
        ),
        "0\n"
    );
    assert!(fs::read(&empty).unwrap().is_empty());
    assert!(fs::read_dir(&s.0).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".astra-write-")));
}

#[test]
fn rejects_unsafe_path_spelling_and_preserves_previous_bytes_on_rename_failure() {
    let s = Scratch::new();
    let dir = s.0.join("grant");
    let unrelated = s.0.join("unrelated");
    fs::create_dir(&dir).unwrap();
    fs::write(&unrelated, "untouched").unwrap();
    let attempted = dir.join("..").join("unrelated");
    let run = |file: &Path| s.run("native-hosted-write", WRITE, Some(("--allow-write", file)));
    assert_eq!(route(run(&attempted), "single-atomic-write"), "error -2\n");
    assert_eq!(route(run(&dir), "single-atomic-write"), "error -2\n");
    assert_eq!(fs::read(&unrelated).unwrap(), b"untouched");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&unrelated)
            .unwrap();
        assert_eq!(route(run(&unrelated), "single-atomic-write"), "error -5\n");
        drop(held);
        assert_eq!(fs::read(&unrelated).unwrap(), b"untouched");
        let ads = dir.join("data.txt:secret");
        assert_eq!(route(run(&ads), "single-atomic-write"), "error -2\n");
    }
    #[cfg(unix)]
    {
        let link = dir.join("link");
        std::os::unix::fs::symlink(&unrelated, &link).unwrap();
        assert_eq!(route(run(&link), "single-atomic-write"), "error -2\n");
        let link_dir = dir.join("linked");
        std::os::unix::fs::symlink(&s.0, &link_dir).unwrap();
        let path = link_dir.join("unrelated");
        assert_eq!(route(run(&path), "single-atomic-write"), "error -2\n");
        assert_eq!(fs::read(&unrelated).unwrap(), b"untouched");
    }
}
