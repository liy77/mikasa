use mikasa_managed::Mode;
use std::{env, fs, path::Path, process};

fn main() {
    match run() {
        Ok(status) => process::exit(status),
        Err(e) => {
            eprintln!("{e}");
            process::exit(1);
        }
    }
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    if !mikasa_managed::supported() {
        return Err("managed code currently requires Windows x64".into());
    }
    let exe = env::current_exe()?;
    if let Some(status) = mikasa_managed::run_packed(&fs::read(&exe)?) {
        return Ok(status);
    }
    let args: Vec<_> = env::args_os().skip(1).collect();
    let usage = "usage: mikasa-managed (test|run) SOURCE or (build|build-gui|build-tests) SOURCE OUTPUT.exe";
    let (cmd, source, rest) = match args.as_slice() {
        [cmd, source, rest @ ..] => (cmd.to_string_lossy().into_owned(), source, rest),
        _ => return Err(usage.into()),
    };
    let (mode, output, program) = match (cmd.as_str(), rest) {
        ("test", []) => (Mode::Test, None, Vec::new()),
        ("run", rest) => (
            Mode::Run,
            None,
            rest.iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
        ),
        ("build", [out]) => (Mode::Build, Some(Path::new(out)), Vec::new()),
        ("build-gui", [out]) => (Mode::BuildGui, Some(Path::new(out)), Vec::new()),
        ("build-tests", [out]) => (Mode::BuildTests, Some(Path::new(out)), Vec::new()),
        _ => return Err(usage.into()),
    };
    Ok(mikasa_managed::drive(
        mode,
        Path::new(source),
        output,
        &exe,
        program,
    )?)
}
