//! Native executables on an Apple silicon Mac: the `macos-arm64` object,
//! linked with its runtime by the system's C compiler.

use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn host() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

/// A private directory holding one linked executable; removed on drop.
pub(super) struct Linked(PathBuf);

impl Linked {
    pub(super) fn executable(&self) -> PathBuf {
        self.0.join("program")
    }
}

impl Drop for Linked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn link(file: &Path) -> Result<Linked, String> {
    let object = super::object_file(file, super::object::Target::Macos)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let linked =
        Linked(std::env::temp_dir().join(format!("mikasa-link-{}-{stamp}", std::process::id())));
    let fail = |e: std::io::Error| format!("cannot link: {e}");
    std::fs::create_dir(&linked.0).map_err(fail)?;
    let source = linked.0.join("program.o");
    let runtime = linked.0.join("mikasa_aot_rt.c");
    std::fs::write(&source, object).map_err(fail)?;
    std::fs::write(&runtime, super::object::RUNTIME).map_err(fail)?;
    // The system compiler by path: a caller may run with an empty PATH.
    let done = Command::new("/usr/bin/cc")
        .args(["-O2", "-DMIKASA_AOT_MAIN"])
        .arg(&source)
        .arg(&runtime)
        .arg("-o")
        .arg(linked.executable())
        .output()
        .map_err(|e| format!("cannot run cc (install the Xcode command line tools): {e}"))?;
    if !done.status.success() {
        return Err(format!(
            "cc could not link the program: {}",
            String::from_utf8_lossy(&done.stderr)
        ));
    }
    Ok(linked)
}

pub(super) fn run(file: &Path, working_dir: &Path, args: &[String]) -> Result<i32, String> {
    let linked = link(file)?;
    let status = Command::new(linked.executable())
        .args(args)
        .current_dir(working_dir)
        .status()
        .map_err(|e| format!("cannot start the program: {e}"))?;
    Ok(status.code().unwrap_or(1))
}
