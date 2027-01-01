//! Runs one packaged program: `mikasa-rt [--timeout-seconds N] PROGRAM.mkp`.
#[cfg(not(feature = "lean"))]
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    if let Some(status) = astra_vm::interp::compiled::run_packed() {
        std::process::exit(status);
    }
    // A lean runtime only runs compiled programs: no compiler, no loader.
    #[cfg(feature = "lean")]
    return usage();
    #[cfg(not(feature = "lean"))]
    {
        let mut args = std::env::args_os().skip(1);
        let (mut timeout, mut program) = (0, None);
        while let Some(arg) = args.next() {
            if arg == "--timeout-seconds" {
                match args.next().and_then(|v| v.to_str()?.parse().ok()) {
                    Some(seconds) => timeout = seconds,
                    None => return usage(),
                }
            } else if program.replace(PathBuf::from(arg)).is_some() {
                return usage();
            }
        }
        let Some(program) = program else {
            return usage();
        };
        match astra_vm::packaged::run(&program, timeout) {
            Ok(code) => ExitCode::from(code),
            Err(message) => {
                eprintln!("mikasa-rt: {message}");
                ExitCode::FAILURE
            }
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("usage: mikasa-rt [--timeout-seconds N] PROGRAM.mkp");
    ExitCode::from(2)
}
