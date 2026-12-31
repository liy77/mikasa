//! Closed PQC profile compiled to actual Windows or Linux x86-64 machine code.
//! The generated child receives only byte-sized, typed opaque handles. The
//! AWS-LC provider, key material and literal pool stay in the trusted host.
#![forbid(unsafe_code)]

use crate::{
    native,
    pqc_profile::{self, Host, Operand, Plan, MAX_STMTS},
};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const VERSION: u8 = 1;
const END_SLOT: u8 = 255;
const MAX_STEPS: usize = MAX_STMTS * 2 + 1;
const TIME_LIMIT: Duration = Duration::from_secs(15);
const PROTOCOL: &str = "hosted native PQC child violated its bounded protocol";
const TARGET: &str =
    "hosted native PQC requires Windows or Linux x86-64; --wsl selects Linux ELF on Windows";
const RUNTIME: &str = include_str!("hosted_pqc_adapter.mika");

fn scalar(op: Operand, aliases: &[Option<usize>; MAX_STMTS + 1]) -> Result<String, String> {
    match op {
        Operand::Literal(value) => Ok(value.to_string()),
        Operand::Local(index) => aliases
            .get(index as usize)
            .copied()
            .flatten()
            .map(|step| format!("arg_{step}"))
            .ok_or_else(|| PROTOCOL.into()),
    }
}

fn prepare(plan: &Plan, target: native::Target) -> Result<Vec<u8>, String> {
    if plan.steps.is_empty() || plan.steps.len() > MAX_STEPS {
        return Err(PROTOCOL.into());
    }
    // Compiler-controlled adapter and numeric IDs only. No original source
    // strings, provider bytes, native calls or foreign symbols supplied by
    // the user are spliced into machine code.
    let mut code = String::from(RUNTIME);
    code.push_str("\nfunc main() {\n");
    let mut aliases = [None; MAX_STMTS + 1];
    for (i, step) in plan.steps.iter().enumerate() {
        let a = scalar(step.a, &aliases)?;
        let b = scalar(step.b, &aliases)?;
        if let Some(n) = step.destination {
            *aliases.get_mut(n as usize).ok_or(PROTOCOL)? = Some(i);
            code.push_str(&format!("    arg_{i} = "));
        } else {
            code.push_str("    ");
        }
        code.push_str(&format!("__astra_pqc_frame({i}, {a}, {b})\n"));
    }
    code.push_str("    __astra_pqc_finish()\n}\n");
    let program = mikasa_syntax::program::parse_program(&code);
    if !program.errors.is_empty() {
        return Err("hosted native PQC internal emitter produced invalid source".into());
    }
    let image = native::compile_hosted_stream(program, target)
        .map_err(|_| "hosted native PQC direct compilation failed".to_owned())?;
    let expected: &[u8] = match target {
        native::Target::LinuxX64 => b"\x7fELF\x02\x01",
        native::Target::WindowsX64 => b"MZ",
    };
    if !image.starts_with(expected) {
        return Err("hosted native PQC direct compiler emitted the wrong image format".into());
    }
    Ok(image)
}

fn operand(op: Operand, locals: &[Option<u8>; MAX_STMTS + 1]) -> Result<u8, String> {
    match op {
        Operand::Literal(number) => u8::try_from(number).map_err(|_| PROTOCOL.into()),
        Operand::Local(index) => locals
            .get(index as usize)
            .copied()
            .flatten()
            .ok_or_else(|| PROTOCOL.into()),
    }
}

fn broker(
    plan: Plan,
    mut request: impl Read,
    mut reply: impl Write,
) -> Result<Vec<String>, String> {
    let mut host = Host::new(plan.strings);
    let mut locals = [None; MAX_STMTS + 1];
    let mut packet = [0; 4];
    for (i, step) in plan.steps.into_iter().enumerate() {
        request.read_exact(&mut packet).map_err(|_| PROTOCOL)?;
        let a = operand(step.a, &locals)?;
        let b = operand(step.b, &locals)?;
        // Bind slot, operand values and order to the exact typed plan. A
        // forged byte—even another valid same-child handle—never reaches
        // the provider. No replay slots or unknown operations are allowed.
        if packet != [VERSION, i as u8, a, b] {
            return Err(PROTOCOL.into());
        }
        let value = host.execute(step.op, i64::from(a), i64::from(b))?;
        let value = u8::try_from(value).map_err(|_| PROTOCOL)?;
        if let Some(dest) = step.destination {
            *locals.get_mut(dest as usize).ok_or(PROTOCOL)? = Some(value);
        }
        reply.write_all(&[VERSION, value]).map_err(|_| PROTOCOL)?;
        reply.flush().map_err(|_| PROTOCOL)?;
    }
    request.read_exact(&mut packet).map_err(|_| PROTOCOL)?;
    if packet != [VERSION, END_SLOT, 0, 0] {
        return Err(PROTOCOL.into());
    }
    let mut extra = [0; 1];
    if request.read(&mut extra).map_err(|_| PROTOCOL)? != 0 {
        return Err(PROTOCOL.into());
    }
    Ok(host.into_output())
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..64 {
            let path = std::env::temp_dir().join(format!(
                "astra-pqc-elf-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            #[cfg(unix)]
            let created = {
                use std::os::unix::fs::DirBuilderExt;
                fs::DirBuilder::new().mode(0o700).create(&path)
            };
            #[cfg(not(unix))]
            let created = fs::create_dir(&path);
            match created {
                Ok(()) => return Ok(Self(path)),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("could not create private hosted PQC scratch".into()),
            }
        }
        Err("could not create unique hosted PQC scratch".into())
    }

    fn write_image(&self, image: &[u8], target: native::Target) -> Result<PathBuf, String> {
        let path = self.0.join(if target == native::Target::WindowsX64 {
            "guest.exe"
        } else {
            "guest.elf"
        });
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o700);
        }
        options
            .open(&path)
            .and_then(|mut file| file.write_all(image))
            .map_err(|_| "could not write the private hosted PQC executable")?;
        Ok(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("guest.elf"));
        let _ = fs::remove_file(self.0.join("guest.exe"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn spawn(image: &Path, wsl: bool) -> Result<Child, String> {
    let dir = image.parent().ok_or(PROTOCOL)?;
    let mut cmd = if wsl {
        let wsl = PathBuf::from(std::env::var_os("SystemRoot").ok_or(TARGET)?)
            .join("System32")
            .join("wsl.exe");
        let mut cmd = Command::new(wsl);
        cmd.args(["-d", "Ubuntu", "--cd"])
            .arg(dir)
            .args(["--exec", "./guest.elf"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd
    } else {
        let mut cmd = Command::new(image);
        cmd.current_dir(dir);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd
    };
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // Guest stdout is exclusively framing. No untrusted diagnostic
        // stream is forwarded or permitted to fill a pipe.
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "could not launch generated hosted PQC executable".into())
}

fn execute(
    plan: Plan,
    image: &[u8],
    target: native::Target,
    wsl: bool,
    trace: bool,
) -> Result<(), String> {
    let steps = plan.steps.len();
    let scratch = Scratch::new()?;
    let executable = scratch.write_image(image, target)?;
    let mut child = spawn(&executable, wsl)?;
    let stop = |child: &mut Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    let (Some(outgoing), Some(incoming)) = (child.stdin.take(), child.stdout.take()) else {
        stop(&mut child);
        return Err(PROTOCOL.into());
    };
    let (send, receive) = mpsc::sync_channel(1);
    if thread::Builder::new()
        .name("astra-pqc-native".into())
        .spawn(move || {
            let _ = send.send(broker(plan, incoming, outgoing));
        })
        .is_err()
    {
        stop(&mut child);
        return Err("could not start hosted PQC provider worker".into());
    }
    let start = Instant::now();
    let mut output = None;
    let mut status = None;
    while start.elapsed() < TIME_LIMIT {
        if output.is_none() {
            match receive.try_recv() {
                Ok(Ok(lines)) => output = Some(lines),
                Ok(Err(error)) => {
                    stop(&mut child);
                    return Err(error);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    stop(&mut child);
                    return Err(PROTOCOL.into());
                }
            }
        }
        if status.is_none() {
            status = match child.try_wait() {
                Ok(status) => status,
                Err(_) => {
                    stop(&mut child);
                    return Err(PROTOCOL.into());
                }
            };
        }
        if let (Some(status), Some(lines)) = (status, &output) {
            if !status.success() {
                return Err("hosted PQC executable failed without returning output".into());
            }
            if trace {
                let route = match target {
                    native::Target::LinuxX64 => "target=linux-x86_64 execution=elf-child",
                    native::Target::WindowsX64 => "target=windows-x86_64 execution=pe-child",
                };
                eprintln!("astra native-hosted-pqc: {route} broker=pqc-handles-v1 steps={steps}");
            }
            let mut out = io::stdout().lock();
            for line in lines {
                writeln!(out, "{line}").map_err(|_| "could not deliver hosted PQC output")?;
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(4));
    }
    stop(&mut child);
    Err("hosted PQC executable stopped before completing its bounded run".into())
}

/// Compile only the checked profile. The image holds opaque handles and
/// does nothing useful without the broker of [`run`].
pub fn build(
    path: &Path,
    allow_ml_kem768: bool,
    target: native::Target,
) -> Result<Vec<u8>, String> {
    if !allow_ml_kem768 {
        return Err("hosted native PQC not authorized; pass --allow-ml-kem768".into());
    }
    let plan = pqc_profile::lower(&pqc_profile::read_source(path)?)?;
    prepare(&plan, target)
}

/// Compile and run only the checked profile. An explicit host authorization
/// must precede even source lookup. This is not a generic native-code sandbox.
pub fn run(path: &Path, allow_ml_kem768: bool, wsl: bool, trace: bool) -> Result<(), String> {
    if !allow_ml_kem768 {
        return Err("hosted native PQC not authorized; pass --allow-ml-kem768".into());
    }
    let target = if cfg!(all(target_os = "windows", target_arch = "x86_64")) && !wsl {
        native::Target::WindowsX64
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) && !wsl
        || cfg!(all(target_os = "windows", target_arch = "x86_64")) && wsl
    {
        native::Target::LinuxX64
    } else {
        return Err(TARGET.into());
    };
    let plan = pqc_profile::lower(&pqc_profile::read_source(path)?)?;
    let image = prepare(&plan, target)?;
    execute(plan, &image, target, wsl, trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_slot_operand_and_version_stop_before_operations() {
        let sample = include_str!("../../../examples/mikasa/ml-kem-768-jit.mika");
        let image = prepare(
            &pqc_profile::lower(sample).unwrap(),
            native::Target::LinuxX64,
        )
        .unwrap();
        assert!(image.starts_with(b"\x7fELF\x02\x01"));
        // No literal label or output is shipped to the ELF, much less key bytes.
        assert!(!image.windows(20).any(|p| p == b"mikasa-local-example"));
        for packet in [[2, 0, 0, 0], [1, 1, 0, 0], [1, 0, 1, 0], [1, 0, 0, 1]] {
            let mut reply = Vec::new();
            let result = broker(pqc_profile::lower(sample).unwrap(), &packet[..], &mut reply);
            assert_eq!(result.unwrap_err(), PROTOCOL);
            assert!(reply.is_empty());
        }
    }
}
