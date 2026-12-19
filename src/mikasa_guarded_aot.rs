//! Closed Windows PE / Linux ELF worker using the checked native byte bank.
use super::{plan, read_source, run_broker, HttpGrant, IpAddr, Path, PathBuf, Result, Scratch};
use astra_vm::{guarded_http::aot, native::Target};
#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt;
use std::{fs::OpenOptions, io::Write as _, process::Command};

pub(crate) fn run(file: PathBuf, origin: Option<String>, ip: Option<IpAddr>, wsl: bool) -> i32 {
    let result = std::thread::spawn(move || execute(&file, origin.as_deref(), ip, wsl))
        .join()
        .unwrap_or(Err("guarded AOT worker failed"));
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("mikasa aot-guarded: {error}");
            1
        }
    }
}

fn execute(file: &Path, origin: Option<&str>, ip: Option<IpAddr>, wsl: bool) -> Result<()> {
    let target = if cfg!(target_os = "windows") && !wsl {
        Target::WindowsX64
    } else if cfg!(target_os = "windows") || !wsl {
        Target::LinuxX64
    } else {
        return Err("--wsl selects Linux ELF on Windows x86-64 only");
    };
    let plan = plan(&read_source(file)?)?;
    // Compile the closed projection itself, never the original input or user code.
    // No Rust/C compiler, assembler, linker, interpreter or Wasmtime is involved.
    let image = aot::compile_guest(&plan.success, &plan.failure, target).map_err(|error| {
        eprintln!("guarded AOT generated-program check: {error}");
        "could not compile the bounded native worker"
    })?;
    let grant = origin.map(|value| HttpGrant::new(value, ip)).transpose()?;
    let temp = Scratch::new()?;
    let binary = temp.0.join(match target {
        Target::LinuxX64 => "guarded-guest.elf",
        Target::WindowsX64 => "guarded-guest.exe",
    });
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(target_os = "linux")]
    options.mode(0o700);
    let mut out = options
        .open(&binary)
        .map_err(|_| "could not create the generated executable")?;
    out.write_all(&image)
        .map_err(|_| "could not write the generated executable")?;
    drop(out);
    let mut child = if wsl {
        let launcher = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or("Windows SystemRoot is not set")?
            .join("System32")
            .join("wsl.exe");
        let mut command = Command::new(launcher);
        command
            .args(["-d", "Ubuntu", "--cd"])
            .arg(&temp.0)
            .args(["--exec", "./guarded-guest.elf"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command
    } else {
        let mut command = Command::new(&binary);
        command.current_dir(&temp.0).env_clear();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command
    };
    run_broker(&mut child, &plan, grant.as_ref())
}
