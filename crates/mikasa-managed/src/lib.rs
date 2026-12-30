pub mod abi;
pub mod cc;
pub mod rt;

use std::{fs, path::Path};

/// What a managed command does with its source.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Run,
    Test,
    Build,
    BuildGui,
    BuildTests,
}

pub fn supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

/// Runs the program packed into `image`, when there is one.
pub fn run_packed(image: &[u8]) -> Option<i32> {
    if !supported() {
        return None;
    }
    abi::unpack(image).map(|(code, meta)| rt::run(code, meta))
}

/// Runs the program packed into this executable, or the command line of the compiler.
pub fn cli() -> Result<i32, Box<dyn std::error::Error>> {
    use std::env;
    if !supported() {
        return Err("managed code currently requires Windows x64".into());
    }
    let exe = env::current_exe()?;
    if let Some(status) = run_packed(&fs::read(&exe)?) {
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
    Ok(drive(mode, Path::new(source), output, &exe, program)?)
}

/// Compiles `source` and runs it, or writes it to `output` on top of the `stub` executable.
pub fn drive(
    mode: Mode,
    source: &Path,
    output: Option<&Path>,
    stub: &Path,
    args: Vec<String>,
) -> Result<i32, String> {
    if !supported() {
        return Err("managed code currently requires Windows x64".into());
    }
    let tests = matches!(mode, Mode::Test | Mode::BuildTests);
    if mode == Mode::Run {
        rt::set_args(args);
    }
    let (code, meta) = cc::compile(source, tests).map_err(|e| e.to_string())?;
    let Some(out) = output else {
        return Ok(rt::run(&code, meta));
    };
    if out
        .extension()
        .is_none_or(|ext| !ext.eq_ignore_ascii_case("exe"))
    {
        return Err("expected an .exe output".into());
    }
    let image = fs::read(stub).map_err(|e| format!("{}: {e}", stub.display()))?;
    let mut packed = abi::pack(&image, &code, &meta);
    if mode == Mode::BuildGui {
        // PE optional header Subsystem: 2 is the Windows GUI subsystem.
        let pe = u32::from_le_bytes(packed[0x3c..0x40].try_into().unwrap()) as usize;
        let at = pe + 24 + 68;
        packed[at..at + 2].copy_from_slice(&2u16.to_le_bytes());
    }
    fs::write(out, packed).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(0)
}
