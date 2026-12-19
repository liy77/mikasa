//! Closed x86-64 ELF worker, using the existing checked native byte bank.
use super::{
    plan, read_source, run_broker, HttpGrant, IpAddr, Path, PathBuf, Plan, PrintPart, Result,
    Scratch,
};
use astra_vm::native::{self, Target};
#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt;
use std::{fmt::Write as _, fs::OpenOptions, io::Write as _, process::Command};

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
    if !(cfg!(target_os = "linux") && !wsl || cfg!(target_os = "windows") && wsl) {
        return Err("hosted AOT requires Linux x86-64 or explicit --wsl on Windows x86-64");
    }
    let plan = plan(&read_source(file)?)?;
    let source = aot_source(&plan);
    let program = mikasa_syntax::program::parse_program(&source);
    // Compile the closed projection itself, never the original input or user code.
    // No Rust/C compiler, assembler, linker, interpreter or Wasmtime is involved.
    let image = native::compile_owned(program, Target::LinuxX64).map_err(|error| {
        eprintln!("guarded AOT generated-program check: {error}");
        "could not compile the bounded native worker"
    })?;
    let grant = origin.map(|value| HttpGrant::new(value, ip)).transpose()?;
    let temp = Scratch::new()?;
    let binary = temp.0.join("guarded-guest.elf");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(target_os = "linux")]
    options.mode(0o700);
    let mut out = options
        .open(&binary)
        .map_err(|_| "could not create the generated ELF")?;
    out.write_all(&image)
        .map_err(|_| "could not write the generated ELF")?;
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
        command
    };
    run_broker(&mut child, &plan, grant.as_ref())
}

fn emit(parts: &[PrintPart], out: &mut String) {
    for part in parts {
        match part {
            PrintPart::Literal(text) => {
                // No untrusted literal in the generated language source.
                for byte in text.bytes() {
                    let _ = write!(out, "    guarded_emit_byte({byte})\n");
                }
            }
            PrintPart::Status => out.push_str("    print(status)\n"),
            PrintPart::Success => out.push_str("    if status >= 200 && status < 300 { print(\"true\") } else { print(\"false\") }\n"),
            PrintPart::Body | PrintPart::Error => out.push_str("    native_write(0, received)\n"),
        }
    }
    out.push_str("    println(\"\")\n");
}

fn aot_source(plan: &Plan) -> String {
    let mut source = String::from(PRELUDE);
    emit(&plan.success, &mut source);
    source.push_str("  } else {\n");
    emit(&plan.failure, &mut source);
    source.push_str("  }\n}\n");
    source
}

const PRELUDE: &str = r#"
func int fill_frame(size: int) {
    mut received = 0
    while received < size {
        mut next = native_read(received, size - received)
        if next == 0 { break }
        received += next
    }
    return received
}
func guarded_emit_byte(value: int) {
    saved = native_byte_get(1048575)
    native_byte_set(1048575, value)
    native_write(1048575, 1)
    native_byte_set(1048575, saved)
}
func main() {
    print("MIKAHTTP")
    if fill_frame(3) != 3 { native_exit(3) }
    tag = native_byte_get(0)
    if tag != 0 && tag != 1 { native_exit(3) }
    status = native_byte_get(1) + native_byte_get(2) * 256
    received = fill_frame(1048576)
    if received == 1048576 && native_read(0, 1) != 0 { native_exit(3) }
    if tag == 0 {
"#;
