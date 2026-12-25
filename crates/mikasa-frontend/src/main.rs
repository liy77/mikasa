//! SDK frontend: native host tools run here; the full compiler is a pinned
//! sibling executable and is loaded only for compiler commands.
#![forbid(unsafe_code)]
use std::{
    env, fs,
    process::{Command, ExitCode},
};

fn main() -> ExitCode {
    let argv: Vec<_> = env::args_os().collect();
    if let Some(status) = mikasa_tools::Tool::run_direct(&argv) {
        return status;
    }
    let result = delegate(&argv);
    eprintln!("mikasa: {result}");
    ExitCode::from(2)
}

fn delegate(argv: &[std::ffi::OsString]) -> String {
    let frontend = match env::current_exe() {
        Ok(path) => path,
        Err(error) => return format!("cannot locate SDK frontend: {error}"),
    };
    let core = frontend.with_file_name(env!("MIKASA_CORE_NAME"));
    match fs::symlink_metadata(&core) {
        Ok(metadata) if metadata.is_file() => {}
        _ => {
            return format!(
                "SDK core missing: {} (reinstall the complete SDK)",
                core.display()
            )
        }
    }
    let mut command = Command::new(&core);
    command.args(argv.iter().skip(1));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if let Some(name) = argv.first() {
            command.arg0(name);
        }
        format!(
            "cannot start SDK core {}: {}",
            core.display(),
            command.exec()
        )
    }
    #[cfg(not(unix))]
    {
        if let Some(name) = argv.first() {
            command.env("MIKASA_SDK_ARG0", name);
        }
        match command.status() {
            Ok(status) => std::process::exit(status.code().unwrap_or(1)),
            Err(error) => format!("cannot start SDK core {}: {error}", core.display()),
        }
    }
}
