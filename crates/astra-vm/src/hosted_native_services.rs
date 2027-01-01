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
/// The guest's bank is mapped by the launcher too, so it never crosses the pipe.
pub(crate) const HELLO_SHARED: [u8; 8] = *b"MKSVH003";
pub(crate) const ACK: [u8; 8] = *b"MKSVA002";
pub(crate) const CALL: [u8; 8] = *b"MKSVC002";
pub(crate) const RESPONSE: [u8; 8] = *b"MKSVR002";
pub(crate) const OUTPUT: [u8; 8] = *b"MKSVP002";
const BANK_LEN: usize = StreamOp::CAPACITY as usize;
const MAX_OUTPUT_FRAME: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_IMAGE: u64 = 64 * 1024 * 1024;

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

mod mailbox;
use mailbox::Mailbox;
pub(crate) use mailbox::{
    LINUX_BANK_LEN, LINUX_MAIL_LEN, MAILBOX_LEN, TABLE_AT, TABLE_MARK, TABLE_MARK_AT, TABLE_SLOTS,
};
pub(crate) const ACK_MAIL: [u8; 8] = *b"MKSVA004";

fn broker<R: Read>(
    from_guest: R,
    mut to_guest: impl Write,
    mut output: impl Write,
    shared: Option<&mut [u8]>,
    mut mail: Option<&Mailbox>,
    mut invoke: impl FnMut(i64, [i64; 4], &mut [u8]) -> Result<(i64, usize, (usize, usize)), String>,
) -> Result<(), String> {
    let mut from_guest = io::BufReader::with_capacity(1 << 16, from_guest);
    let mut is_shared = shared.is_some();
    let hello = if is_shared {
        HELLO_SHARED
    } else {
        mail.map_or(HELLO, Mailbox::hello)
    };
    send(&mut to_guest, &hello)?;
    to_guest.flush().map_err(|e| e.to_string())?;
    let ack = read_magic(&mut from_guest)?;
    if ack == Some(ACK) {
        mail = None;
    } else if ack != Some(ACK_MAIL) || !mail.is_some_and(Mailbox::connect) {
        return Err("missing or incorrect native service guest handshake".into());
    }
    let mut private = Vec::new();
    let mapped = mail.and_then(Mailbox::bank);
    let bank = match (shared, mapped) {
        (Some(bank), _) => bank,
        (None, Some(at)) => {
            is_shared = true;
            // SAFETY: the mailbox mapping holds the whole bank and outlives the broker. The
            // guest waits for the answer while a call runs.
            unsafe { std::slice::from_raw_parts_mut(at, BANK_LEN) }
        }
        (None, None) => {
            private.resize(BANK_LEN, 0u8);
            &mut private[..]
        }
    };
    // Bytes the guest sends with its next call.
    let mut live = BANK_FLOOR;
    let mut offered = None;
    loop {
        let packet = mail.and_then(Mailbox::receive);
        // A buffered close cannot change the byte bank. Execute it exactly
        // once, using the host's own handle, before the next operation or
        // blocking read. The atomic exchange decides races with timeout.
        if let (Some(slot), Some(id)) = (mail, offered.take()) {
            if slot.take_close() {
                let (code, _, _) = invoke(659, [id, 0, 0, 0], bank)?;
                if code != 0 {
                    return Err("invalid buffered response release".into());
                }
            }
        }
        let magic = if packet.is_some() {
            CALL
        } else if let Some(tag) = read_magic(&mut from_guest)? {
            tag
        } else {
            break;
        };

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
                let op = match packet {
                    Some([op, ..]) if is_shared || scalar_only(op) => op,
                    Some(_) => return Err("unexpected bank call in scalar mailbox".into()),
                    None => word(&mut from_guest)?,
                };
                // Dispatch is closed by the host's ServiceState as well. The
                // reserved ranges alone do not grant unknown operations.
                if !(100..990).contains(&op)
                    && !(1000..=1019).contains(&op)
                    && !(1040..=1059).contains(&op)
                    && !(1450..=1469).contains(&op)
                    && !(1060..=1070).contains(&op)
                    && !(1080..=1109).contains(&op)
                    && !(1110..=1117).contains(&op)
                    && !(1140..=1154).contains(&op)
                    && !(1160..=1177).contains(&op)
                    && !(1180..=1187).contains(&op)
                    && !(1210..=1226).contains(&op)
                    && !(1230..=1239).contains(&op)
                    && !(1270..=1274).contains(&op)
                    && !(1240..=1247).contains(&op)
                    && !(1250..=1261).contains(&op)
                    && !(1290..=1299).contains(&op)
                    && !(1400..=1436).contains(&op)
                    && !(1500..=1512).contains(&op)
                    && !(1530..=1537).contains(&op)
                    && !(1540..=1549).contains(&op)
                    && !(1470..=1476).contains(&op)
                    && !(1480..=1488).contains(&op)
                    && !(1550..=1555).contains(&op)
                    && !(1560..=1565).contains(&op)
                    && !(1490..=1499).contains(&op)
                {
                    return Err(format!("unknown native service opcode {op}"));
                }
                let mut args = [0; 4];
                if let Some(frame) = packet {
                    args.copy_from_slice(&frame[1..]);
                } else {
                    for arg in &mut args {
                        *arg = word(&mut from_guest)?;
                    }
                }
                let sent = if is_shared || scalar_only(op) {
                    0
                } else {
                    live
                };
                from_guest
                    .read_exact(&mut bank[..sent])
                    .map_err(|_| "truncated native service byte bank")?;
                let (value, extent, touched) = invoke(op, args, bank)?;
                if !(BANK_FLOOR..=BANK_LEN).contains(&extent) {
                    return Err("native service extent out of bounds".into());
                }
                let next = extent;
                // A region freed by this call still has to reach the guest zeroed.
                let (at, following) = if is_shared {
                    (0, 0)
                } else if scalar_only(op) {
                    touched
                } else {
                    (0, next.max(live))
                };
                let end = at
                    .checked_add(following)
                    .filter(|&n| n <= BANK_LEN)
                    .ok_or("native service reply range out of bounds")?;
                let ask = if is_shared { 0 } else { next };
                let mut head = [0u8; 40];
                head[..8].copy_from_slice(&RESPONSE);
                head[8..16].copy_from_slice(&value.to_le_bytes());
                head[16..24].copy_from_slice(&(at as u64).to_le_bytes());
                head[24..32].copy_from_slice(&(following as u64).to_le_bytes());
                head[32..].copy_from_slice(&(ask as u64).to_le_bytes());
                // A call that carries bytes needs a bank both sides see.
                if is_shared || scalar_only(op) {
                    if let Some(slot) = mail {
                        if op == 655 && value > 0 {
                            slot.offer_close(value);
                            offered = Some(value);
                        }
                        slot.arm();
                    }
                }
                if packet.is_none() || !mail.is_some_and(|slot| slot.reply(&head)) {
                    send(&mut to_guest, &head)?;
                }
                if end > at {
                    send(&mut to_guest, &bank[at..end])?;
                }
                live = next;
                to_guest.flush().map_err(|e| e.to_string())?;
            }
            _ => return Err("unknown native service frame/version".into()),
        }
    }
    Ok(())
}

/// One bank for guest and launcher on Windows. The guest image lives in a private
/// scratch folder and runs once, so a shared `.bss` section is seen by exactly two
/// processes: the guest, and this one through a second mapping of the same image.
/// Copying the bank over the pipe instead costs milliseconds for every call.
#[cfg(windows)]
mod shared_bank {
    use super::{Path, BANK_LEN};
    use std::{ffi::c_void, fs, os::windows::io::AsRawHandle};

    const IMAGE_SCN_MEM_SHARED: u32 = 0x1000_0000;
    const PAGE_READONLY: u32 = 2;
    const SEC_IMAGE: u32 = 0x0100_0000;
    const FILE_MAP_READ: u32 = 4;

    extern "system" {
        fn CreateFileMappingW(
            file: *mut c_void,
            attributes: *const c_void,
            protect: u32,
            high: u32,
            low: u32,
            name: *const u16,
        ) -> *mut c_void;
        fn MapViewOfFile(
            map: *mut c_void,
            access: u32,
            high: u32,
            low: u32,
            len: usize,
        ) -> *mut c_void;
        fn UnmapViewOfFile(view: *const c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// Marks the zero-filled section of a guest image as shared and returns
    /// the bank's address relative to the image with the size of the section; None for
    /// an unexpected image.
    pub(super) fn mark(image: &mut [u8]) -> Option<(usize, usize)> {
        let word = |image: &[u8], at: usize| {
            Some(u32::from_le_bytes(image.get(at..at + 4)?.try_into().ok()?))
        };
        let pe = word(image, 0x3c)? as usize;
        let sizes = word(image, pe + 20)?;
        let count = (word(image, pe + 4)? >> 16) as usize;
        let sections = pe + 24 + (sizes & 0xffff) as usize;
        for at in (0..count).map(|i| sections + i * 40) {
            if image.get(at..at + 5)? == b".bss\0" {
                let size = word(image, at + 8)? as usize;
                if size < BANK_LEN + usize::from(crate::native::SERVICE_BANK) {
                    return None;
                }
                let flags = word(image, at + 36)? | IMAGE_SCN_MEM_SHARED;
                image[at + 36..at + 40].copy_from_slice(&flags.to_le_bytes());
                // The service stream is the first thing in the section.
                let start = word(image, at + 12)? as usize;
                return Some((start + usize::from(crate::native::SERVICE_BANK), size));
            }
        }
        None
    }

    pub(super) struct Bank {
        view: *mut c_void,
        bank: *mut u8,
        section: usize,
    }
    // SAFETY: the mapping is plain memory owned by this value.
    unsafe impl Send for Bank {}
    impl Bank {
        pub(super) fn map(image: &Path, (offset, section): (usize, usize)) -> Option<Self> {
            let file = fs::File::open(image).ok()?;
            // SAFETY: the handle is open; the view keeps the section alive after
            // both handles close.
            unsafe {
                let map = CreateFileMappingW(
                    file.as_raw_handle().cast(),
                    std::ptr::null(),
                    PAGE_READONLY | SEC_IMAGE,
                    0,
                    0,
                    std::ptr::null(),
                );
                if map.is_null() {
                    return None;
                }
                let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
                CloseHandle(map);
                (!view.is_null()).then(|| Self {
                    view,
                    bank: view.cast::<u8>().add(offset),
                    section,
                })
            }
        }
        /// The mailbox of the guest, which lies outside the bank. It must not outlive `self`.
        pub(super) fn mailbox(&self) -> super::Mailbox {
            // SAFETY: the bank starts SERVICE_BANK bytes into the section, whose size `mark` read.
            unsafe {
                let start = self.bank.sub(usize::from(crate::native::SERVICE_BANK));
                super::Mailbox::in_section(std::ptr::NonNull::new_unchecked(start), self.section)
            }
        }
        pub(super) fn bytes(&mut self) -> &mut [u8] {
            // SAFETY: `mark` checked that the section holds the whole bank, and its
            // pages are read/write. The guest waits for the answer while a call runs.
            unsafe { std::slice::from_raw_parts_mut(self.bank, BANK_LEN) }
        }
    }
    impl Drop for Bank {
        fn drop(&mut self) {
            // SAFETY: mapped by `map` and not used after this.
            unsafe { UnmapViewOfFile(self.view) };
        }
    }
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

fn child(image: &Path, wsl: bool, timeout: u64, mail: Option<&Mailbox>) -> Result<Guest, String> {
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
    if let Some(slot) = mail {
        slot.inherit(&mut cmd);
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
    // The ordinary native compiler proves that it actually emitted the
    // service transport. A source literal that imitates a wire magic cannot
    // trick the host into granting service operations to a standalone image.
    let bytes = crate::native_cli::service_artifact(source, target, MAX_IMAGE)?;
    run_image(bytes, target, wsl, timeout)
}

/// Runs an image the native compiler made for the services: now, or when the app was built.
pub(crate) fn run_image(
    bytes: Vec<u8>,
    target: Target,
    wsl: bool,
    timeout: u64,
) -> Result<u8, String> {
    run_image_scoped(bytes, target, wsl, timeout, true)
}

// Pure library calls use the same implementation as VM and JIT. Granting
// them must never grant process, filesystem, network, FFI or UI access.
pub(crate) fn local_operation(op: i64) -> bool {
    // Restrict data operations to in-memory buffers. 529 and 530 open files.
    matches!(
        op,
        500..=528
            | 531..=539
            | 736..=744
            | 750..=759
            | 800..=805
            | 810..=821
            | 850..=899
            | 960..=989
            | 1140..=1154
            | 1250..=1261
            | 1290..=1299
            | 1555
    )
}

pub(crate) fn run_local(bytes: Vec<u8>, target: Target) -> Result<u8, String> {
    if bytes.len() as u64 > MAX_IMAGE {
        return Err("native service image exceeds size limit".into());
    }
    run_image_scoped(bytes, target, false, 120, false)
}

fn run_image_scoped(
    #[cfg_attr(not(windows), allow(unused_mut))] mut bytes: Vec<u8>,
    target: Target,
    wsl: bool,
    timeout: u64,
    host_access: bool,
) -> Result<u8, String> {
    if timeout > 3600 {
        return Err("native service timeout must be 0 (none) or 1..3600 seconds".into());
    }
    let scratch = Scratch::new()?;
    let filename = match target {
        Target::LinuxX64 => "guest.elf",
        Target::WindowsX64 => "guest.exe",
    };
    let image = scratch.0.join(filename);
    #[cfg(windows)]
    let bank_at = if wsl {
        None
    } else {
        shared_bank::mark(&mut bytes)
    };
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
    // Without a mapping the bank simply travels over the pipe, as on Linux.
    #[cfg(windows)]
    let mut shared = bank_at.and_then(|at| shared_bank::Bank::map(&image, at));
    #[cfg(windows)]
    let mail = shared.as_ref().map(shared_bank::Bank::mailbox);
    #[cfg(not(windows))]
    let mail = Mailbox::new();
    let mut guest = child(&image, wsl, timeout, mail.as_ref())?;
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
        #[cfg(windows)]
        let bank = shared.as_mut().map(shared_bank::Bank::bytes);
        #[cfg(not(windows))]
        let bank = None;
        let value = broker(
            output,
            input,
            io::stdout(),
            bank,
            mail.as_ref(),
            |op, mut args, bank| {
                if !host_access && !local_operation(op) {
                    return Err("external host access requires explicit permission via mikasa run --services FILE".into());
                }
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
                if let Some(slot) = mail.as_ref() {
                    match op {
                        655 => slot.publish_http(value, state.http_summary(value)),
                        659 => slot.publish_http(0, None),
                        750 => slot.publish_buffer(value, state.buffer_region(value)),
                        751..=756 => slot.publish_buffer(args[0], state.buffer_region(args[0])),
                        _ => {}
                    }
                }
                Ok((value, state.bank_extent(), state.bank_touched(op)))
            },
        );
        let _ = send_result.send(value);
    });
    let mut broker_done = false;
    let mut status = None;
    let mut pause = Duration::ZERO;
    let mut drain = Duration::from_micros(100);
    loop {
        if !broker_done {
            // The end of the broker wakes this loop at once.
            match result.recv_timeout(pause) {
                Ok(Ok(())) => broker_done = true,
                Ok(Err(e)) => return Err(e),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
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
        pause = Duration::from_millis(5);
        if broker_done {
            // The guest usually exits right after its broker.
            thread::sleep(drain);
            drain = (drain * 2).min(pause);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_library_access_excludes_external_services() {
        for op in [
            500, 528, 736, 750, 752, 753, 800, 810, 850, 883, 960, 1153, 1250, 1290, 1555,
        ] {
            assert!(super::local_operation(op));
        }
        for op in [
            -1, 100, 200, 529, 530, 658, 700, 830, 940, 1040, 1060, 1080, 1180, 1540, 1556,
        ] {
            assert!(!super::local_operation(op));
        }
    }

    #[test]
    fn named_uikit_and_terminal_opcodes_reach_the_host() {
        for op in (1240i64..=1243).chain(1270..=1274) {
            let mut input = ACK.to_vec();
            input.extend(CALL);
            for word in [op, 0, 0, 0, 0] {
                input.extend(word.to_le_bytes());
            }
            input.resize(input.len() + BANK_FLOOR, 0);
            let mut calls = 0;
            broker(
                input.as_slice(),
                Vec::new(),
                Vec::new(),
                None,
                None,
                |actual, _, _| {
                    assert_eq!(actual, op);
                    calls += 1;
                    Ok((0, BANK_FLOOR, (0, 0)))
                },
            )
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
            None,
            None,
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
            assert!(broker(
                invalid,
                Vec::new(),
                Vec::new(),
                None,
                None,
                |_, _, _| unreachable!()
            )
            .is_err());
        }
    }

    #[test]
    fn http_scalars_do_not_transfer_the_bank() {
        let ops = [
            653i64, 654, 655, 656, 659, 662, 663, 666, 672, 677, 678, 679, 680, 681,
        ];
        let mut input = ACK.to_vec();
        for op in ops {
            input.extend(CALL);
            for word in [op, 1, 0, 0, 0] {
                input.extend(word.to_le_bytes());
            }
        }
        let mut replies = Vec::new();
        broker(
            input.as_slice(),
            &mut replies,
            Vec::new(),
            None,
            None,
            |op, _, _| {
                assert!(ops.contains(&op));
                Ok((0, BANK_FLOOR, (0, 0)))
            },
        )
        .unwrap();
        assert_eq!(replies.len(), HELLO.len() + ops.len() * 40);
        for op in 650..=679 {
            assert_eq!(scalar_only(op), ops.contains(&op), "opcode {op}");
        }
    }

    #[test]
    fn a_shared_bank_is_changed_in_place_and_never_sent() {
        let mut input = ACK.to_vec();
        for _ in 0..2 {
            input.extend(CALL);
            for word in [500i64, 1, 2, 3, 4] {
                input.extend(word.to_le_bytes());
            }
        }
        let mut bank = vec![0u8; BANK_LEN];
        let mut to_guest = Vec::new();
        broker(
            input.as_slice(),
            &mut to_guest,
            Vec::new(),
            Some(&mut bank),
            None,
            |_, _, bank| {
                bank[BANK_LEN - 1] += 1;
                Ok((7, BANK_FLOOR, (0, 0)))
            },
        )
        .unwrap();
        assert_eq!(bank[BANK_LEN - 1], 2);
        assert_eq!(&to_guest[..8], &HELLO_SHARED);
        assert_eq!(to_guest.len(), 8 + 2 * 40);
        // Offset, bytes following and the next extent are all zero.
        assert_eq!(&to_guest[24..48], &[0; 24]);
    }
}
