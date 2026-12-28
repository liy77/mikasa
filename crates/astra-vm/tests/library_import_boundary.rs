use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const UNAVAILABLE: [(&str, &str); 5] = [
    ("json", "decode"),
    ("csv_text", "parse"),
    ("text_data", "scalar_count"),
    ("fs", "join_path"),
    ("http_guarded", "get_text"),
];

fn input(module: &str, function: &str) -> String {
    // Older native's name-only resolution could accept this local definition in
    // place of the reserved builtin. It is not an implementation of the import.
    format!(
        "import {{ {function} }} from {module}\nfunc int {function}() {{ return 12 }}\nfunc main() {{ println({function}()) }}\n"
    )
}

#[test]
fn native_compiler_rejects_reserved_hosts_even_with_a_local_function() {
    for (module, function) in UNAVAILABLE {
        let source = input(&format!("\"{module}\""), function);
        let program = mikasa_syntax::program::parse_program(&source);
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        for target in [
            astra_vm::native::Target::WindowsX64,
            astra_vm::native::Target::LinuxX64,
        ] {
            let error = astra_vm::native::compile(&program, target)
                .expect_err("unsupported reserved host import compiled");
            assert!(
                error.contains(module) && error.contains("host library"),
                "{error}"
            );
        }
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-library-boundary-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create scratch: {error}"),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Remove only the exact fixture files we create in this directory.
        let _ = fs::remove_file(self.0.join("main.mika"));
        let _ = fs::remove_file(self.0.join("output.exe"));
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn native_cli_cannot_generate_an_executable_by_substituting_a_local_name() {
    let scratch = Scratch::new();
    for (module, function) in UNAVAILABLE {
        fs::write(scratch.path().join("main.mika"), input(module, function)).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(scratch.path())
            .args([
                "native",
                "main.mika",
                "--target",
                "windows-x86_64",
                "-o",
                "output.exe",
            ])
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains(module) && error.contains("host library"),
            "{error}"
        );
        assert!(!scratch.path().join("output.exe").exists());
    }
}

#[cfg(feature = "jit")]
#[test]
fn actual_jit_declines_same_names_without_running_the_program() {
    let scratch = Scratch::new();
    for (module, function) in UNAVAILABLE {
        fs::write(scratch.path().join("main.mika"), input(module, function)).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(scratch.path())
            .args(["jit", "main.mika"])
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&result.stderr);
        let boundary = if matches!(module, "text_data" | "json" | "csv_text" | "fs") {
            // JIT admits typed host calls, not a local function with the
            // same spelling as an admitted host operation.
            error.contains(&format!("cannot shadow JIT {module} import"))
        } else {
            error.contains(module) && error.contains("host library")
        };
        assert!(!result.status.success() && boundary, "{error}");
        assert!(result.stdout.is_empty());
    }
}
