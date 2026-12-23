#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn with(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "astra-native-fs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        fs::create_dir(home.join("fixture")).unwrap();
        fs::write(home.join("fixture/z.txt"), "alpha").unwrap();
        fs::write(home.join("fixture/a.txt"), "beta").unwrap();
        fs::write(home.join("main.mika"), source).unwrap();
        Self(home)
    }

    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SOURCE: &str = r#"import { join_path, read_text_bounded, list_sorted, write_text_atomic } from fs

func main() {
    match join_path("fixture", "z.txt", "posix") {
        Ok(path) => { println(path) },
        Err(code) => { println(code) },
    }
    match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => { println(text) },
        Err(code) => { println(code) },
    }
    match list_sorted("fixture", 4) {
        Ok(entries) => {
            println(entries[0])
            println(entries[1])
        },
        Err(code) => { println(code) },
    }
    match write_text_atomic("fixture/z.txt", "replacement") {
        Ok(_) => {},
        Err(code) => { println(code) },
    }
    match read_text_bounded("fixture/z.txt", 16) {
        Ok(text) => { println(text) },
        Err(code) => { println(code) },
    }
}
"#;

#[test]
fn bounded_files_run_on_native() {
    let project = Project::with(SOURCE);
    let vm = project.astra(&["run", "main.mika"]);
    assert!(
        vm.status.success(),
        "{}",
        String::from_utf8_lossy(&vm.stderr)
    );
    fs::write(project.0.join("fixture/z.txt"), "alpha").unwrap();
    let built = project.astra(&["native", "main.mika", "-o", "native.exe"]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let native = Command::new(project.0.join("native.exe"))
        .current_dir(&project.0)
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&native.stdout),
        String::from_utf8_lossy(&vm.stdout)
    );
}
