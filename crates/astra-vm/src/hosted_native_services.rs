//! Explicit host companion for checked native PE/ELF programs importing
//! `native_service`. The source is compiled by the ordinary direct AOT
//! compiler first. The launcher does not interpret the source, load arbitrary
//! executable files, run a shell, or expose any public listening endpoint.
use crate::native::{StreamOp, Target};
use crate::native_services::{scalar_only, ServiceState, BANK_FLOOR};
use std::{
    fs,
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

pub(crate) const HELLO: [u8; 8] = *b"MKSVH002";
pub(crate) const ACK: [u8; 8] = *b"MKSVA002";
pub(crate) const CALL: [u8; 8] = *b"MKSVC002";
pub(crate) const RESPONSE: [u8; 8] = *b"MKSVR002";
pub(crate) const OUTPUT: [u8; 8] = *b"MKSVP002";
const BANK_LEN: usize = StreamOp::CAPACITY as usize;
const MAX_OUTPUT_FRAME: u64 = 16 * 1024 * 1024;
const MAX_IMAGE: u64 = 64 * 1024 * 1024;

fn read_magic(r: &mut impl Read) -> Result<Option<[u8; 8]>, String> {
    let mut bytes = [0u8; 8];
    loop {
        match r.read(&mut bytes[..1]) {
            Ok(0) => return Ok(None),
            Ok(1) => break,
            Ok(_) => unreachable!(),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("native service protocol read: {e}")),
        }
    }
    r.read_exact(&mut bytes[1..])
        .map_err(|_| "truncated native service frame")?;
    Ok(Some(bytes))
}
fn word(r: &mut impl Read) -> Result<i64, String> {
    let mut bytes = [0u8; 8];
    r.read_exact(&mut bytes)
        .map_err(|_| "truncated native service word")?;
    Ok(i64::from_le_bytes(bytes))
}
fn send(w: &mut impl Write, bytes: &[u8]) -> Result<(), String> {
    w.write_all(bytes)
        .map_err(|e| format!("native service protocol write: {e}"))
}

fn broker(
    mut from_guest: impl Read,
    mut to_guest: impl Write,
    mut output: impl Write,
    mut invoke: impl FnMut(i64, [i64; 4], &mut [u8]) -> Result<(i64, usize, (usize, usize)), String>,
) -> Result<(), String> {
    send(&mut to_guest, &HELLO)?;
    to_guest.flush().map_err(|e| e.to_string())?;
    if read_magic(&mut from_guest)? != Some(ACK) {
        return Err("missing or incorrect native service guest handshake".into());
    }
    let mut bank = vec![0u8; BANK_LEN];
    // Bytes the guest sends with its next call.
    let mut live = BANK_FLOOR;
    while let Some(magic) = read_magic(&mut from_guest)? {
        match magic {
            OUTPUT => {
                let len = word(&mut from_guest)? as u64;
                if len > MAX_OUTPUT_FRAME {
                    return Err("native service stdout frame exceeds 16 MiB".into());
                }
                let copied = io::copy(&mut from_guest.by_ref().take(len), &mut output)
                    .map_err(|e| format!("native service stdout: {e}"))?;
                if copied != len {
                    return Err("truncated native service stdout frame".into());
                }
                output.flush().map_err(|e| e.to_string())?;
            }
            CALL => {
                let op = word(&mut from_guest)?;
                // Dispatch is closed by the host's ServiceState as well. The
                // reserved ranges alone do not grant unknown operations.
                if !(100..990).contains(&op)
                    && !(1000..=1019).contains(&op)
                    && !(1040..=1059).contains(&op)
                    && !(1450..=1453).contains(&op)
                    && !(1060..=1070).contains(&op)
                    && !(1080..=1109).contains(&op)
                    && !(1110..=1117).contains(&op)
                    && !(1140..=1152).contains(&op)
                    && !(1160..=1177).contains(&op)
                    && !(1180..=1187).contains(&op)
                    && !(1210..=1225).contains(&op)
                    && !(1230..=1239).contains(&op)
                    && !(1270..=1273).contains(&op)
                    && !(1240..=1246).contains(&op)
                    && !(1250..=1261).contains(&op)
                    && !(1290..=1299).contains(&op)
                    && !(1400..=1432).contains(&op)
                    && !(1500..=1512).contains(&op)
                    && !(1530..=1535).contains(&op)
                    && !(1540..=1549).contains(&op)
                    && !(1470..=1476).contains(&op)
                    && !(1480..=1488).contains(&op)
                    && !(1550..=1554).contains(&op)
                    && !(1490..=1499).contains(&op)
                {
                    return Err(format!("unknown native service opcode {op}"));
                }
                let mut args = [0; 4];
                for arg in &mut args {
                    *arg = word(&mut from_guest)?;
                }
                from_guest
                    .read_exact(&mut bank[..if scalar_only(op) { 0 } else { live }])
                    .map_err(|_| "truncated native service byte bank")?;
                let (value, extent, touched) = invoke(op, args, &mut bank)?;
                if !(BANK_FLOOR..=BANK_LEN).contains(&extent) {
                    return Err("native service extent out of bounds".into());
                }
                let next = extent;
                // A region freed by this call still has to reach the guest zeroed.
                let (at, following) = if scalar_only(op) {
                    touched
                } else {
                    (0, next.max(live))
                };
                let end = at
                    .checked_add(following)
                    .filter(|&n| n <= BANK_LEN)
                    .ok_or("native service reply range out of bounds")?;
                send(&mut to_guest, &RESPONSE)?;
                send(&mut to_guest, &value.to_le_bytes())?;
                send(&mut to_guest, &(at as u64).to_le_bytes())?;
                send(&mut to_guest, &(following as u64).to_le_bytes())?;
                send(&mut to_guest, &(next as u64).to_le_bytes())?;
                send(&mut to_guest, &bank[at..end])?;
                live = next;
                to_guest.flush().map_err(|e| e.to_string())?;
            }
            _ => return Err("unknown native service frame/version".into()),
        }
    }
    Ok(())
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..64 {
            let path = std::env::temp_dir().join(format!(
                "astra-native-service-{}-{}",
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
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("native service scratch: {e}")),
            }
        }
        Err("could not create native service scratch".into())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("guest.exe"));
        let _ = fs::remove_file(self.0.join("guest.elf"));
        let _ = fs::remove_dir(&self.0);
    }
}
struct Guest(Child);
impl Drop for Guest {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            // Do not wait forever on a failed OS/WSL termination.
            let until = Instant::now() + Duration::from_secs(2);
            while Instant::now() < until {
                if self.0.try_wait().ok().flatten().is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn child(image: &Path, wsl: bool, timeout: u64) -> Result<Guest, String> {
    let mut cmd;
    if wsl {
        let launcher = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or("Windows SystemRoot is unavailable")?
            .join("System32")
            .join("wsl.exe");
        cmd = Command::new(launcher);
        // Explicit WSL executable, not a shell; timeout also runs in WSL so
        // terminating the Windows relay cannot leave an unbounded ELF loop.
        cmd.args(["-d", "Ubuntu", "--cd"])
            .arg(
                image
                    .parent()
                    .ok_or("native service image parent missing")?,
            )
            .args(["--exec", "/usr/bin/timeout", "--kill-after=2s"])
            .arg(format!("{timeout}s"))
            .arg("./guest.elf");
    } else {
        cmd = Command::new(image);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map(Guest)
        .map_err(|e| format!("native service child launch: {e}"))
}

/// Explicit source-only execution. The calling process is the authority for
/// filesystem, network, process and environment requests: this is not a
/// sandbox for untrusted programs. Source compiler capability checks remain
/// in force. `--wsl` executes ELF machine code with services on launcher host.
pub fn run(source: &Path, wsl: bool, timeout: u64) -> Result<u8, String> {
    if source.extension().and_then(|s| s.to_str()) != Some("mika") || !source.is_file() {
        return Err(
            "native-services requires an explicit .mika source, not a prebuilt binary".into(),
        );
    }
    if timeout > 3600 {
        return Err("native service timeout must be 0 (none) or 1..3600 seconds".into());
    }
    if wsl && !cfg!(all(windows, target_arch = "x86_64")) {
        return Err("--wsl is only available on Windows x64".into());
    }
    let target = if wsl || cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Target::LinuxX64
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Target::WindowsX64
    } else {
        return Err("native services requires Windows x64 or Linux x86-64".into());
    };
    let scratch = Scratch::new()?;
    let filename = match target {
        Target::LinuxX64 => "guest.elf",
        Target::WindowsX64 => "guest.exe",
    };
    let image = scratch.0.join(filename);
    // The ordinary native compiler proves that it actually emitted the
    // service transport. A source literal that imitates a wire magic cannot
    // trick the host into granting service operations to a standalone image.
    let bytes = crate::native_cli::service_artifact(source, target, MAX_IMAGE)?;
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700);
    }
    options
        .open(&image)
        .and_then(|mut file| file.write_all(&bytes))
        .map_err(|e| format!("native service image: {e}"))?;
    drop(bytes);
    let mut guest = child(&image, wsl, timeout)?;
    let input = guest
        .0
        .stdin
        .take()
        .ok_or("native service stdin pipe missing")?;
    let output = guest
        .0
        .stdout
        .take()
        .ok_or("native service stdout pipe missing")?;
    // Resident programs have no outer deadline; individual operations still
    // enforce their own limits.
    let deadline = (timeout != 0)
        .then(|| Instant::now() + Duration::from_secs(timeout + if wsl { 2 } else { 0 }));
    let (send_result, result) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut state = ServiceState::default();
        // This worker is the service broker, not the native guest thread.
        state.disable_cpu_affinity();
        let value = broker(output, input, io::stdout(), |op, mut args, bank| {
            let timeout_index = match op {
                215 => Some(2),
                223 | 1062 | 1066 | 1068 => Some(3),
                1087 | 1090 | 1099 => Some(1),
                1180 | 1184 | 1185 => Some(3),
                1181 => Some(1),
                1187 => Some(2),
                _ => None,
            };
            if let (Some(deadline), Some(idx)) = (
                deadline,
                timeout_index.filter(|&idx| (1..=60_000).contains(&args[idx])),
            ) {
                // Bound direct subprocess waits by the outer guest deadline.
                let remaining = deadline
                    .saturating_duration_since(Instant::now())
                    .saturating_sub(Duration::from_millis(300))
                    .as_millis();
                if remaining == 0 {
                    return Ok((-8, state.bank_extent(), (0, 0)));
                }
                args[idx] = args[idx].min(remaining.min(60_000) as i64);
            }
            let value = state.invoke(op, args, bank)?;
            Ok((value, state.bank_extent(), state.bank_touched(op)))
        });
        let _ = send_result.send(value);
    });
    let mut broker_done = false;
    let mut status = None;
    loop {
        if !broker_done {
            match result.try_recv() {
                Ok(Ok(())) => broker_done = true,
                Ok(Err(e)) => return Err(e),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err("native service broker disconnected".into())
                }
            }
        }
        if status.is_none() {
            status = guest
                .0
                .try_wait()
                .map_err(|e| format!("native service wait: {e}"))?;
        }
        if let (true, Some(status)) = (broker_done, status) {
            return status
                .code()
                .and_then(|c| u8::try_from(c).ok())
                .ok_or_else(|| format!("native service child terminated: {status}"));
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            drop(guest);
            let _ = result.recv_timeout(Duration::from_millis(400));
            return Err("native service child timed out".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_uikit_and_terminal_opcodes_reach_the_host() {
        for op in (1240i64..=1243).chain(1270..=1273) {
            let mut input = ACK.to_vec();
            input.extend(CALL);
            for word in [op, 0, 0, 0, 0] {
                input.extend(word.to_le_bytes());
            }
            input.resize(input.len() + BANK_FLOOR, 0);
            let mut calls = 0;
            broker(input.as_slice(), Vec::new(), Vec::new(), |actual, _, _| {
                assert_eq!(actual, op);
                calls += 1;
                Ok((0, BANK_FLOOR, (0, 0)))
            })
            .unwrap();
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn frames_are_checked_and_output_is_distinct() {
        let mut input = ACK.to_vec();
        input.extend(OUTPUT);
        input.extend(3i64.to_le_bytes());
        input.extend(b"hi\n");
        input.extend(CALL);
        for word in [500i64, 1, 2, 3, 4] {
            input.extend(word.to_le_bytes());
        }
        input.extend(vec![7; BANK_FLOOR]);
        let mut to_guest = Vec::new();
        let mut output = Vec::new();
        broker(
            input.as_slice(),
            &mut to_guest,
            &mut output,
            |op, args, bank| {
                assert_eq!(op, 500);
                assert_eq!(args, [1, 2, 3, 4]);
                assert_eq!(bank[0], 7);
                bank[0] = 42;
                Ok((99, BANK_FLOOR, (0, 0)))
            },
        )
        .unwrap();
        assert_eq!(output, b"hi\n");
        assert_eq!(&to_guest[..8], &HELLO);
        assert_eq!(&to_guest[8..16], &RESPONSE);
        assert_eq!(&to_guest[16..24], &99i64.to_le_bytes());
        assert_eq!(to_guest[48], 42);
        for invalid in [
            b"bad".as_slice(),
            b"MKSVA002bad".as_slice(),
            b"MKSVA002badframe".as_slice(),
        ] {
            assert!(broker(invalid, Vec::new(), Vec::new(), |_, _, _| unreachable!()).is_err());
        }
    }
}
