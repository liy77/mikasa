// Shared Rust backend subprocess capture for built-in host CLI adapters.
// Included verbatim into generated Rust standard-library crates.
mod __mikasa_host_process {
    use std::{
        fs::{self, File, OpenOptions},
        io::{self, Read, Seek, SeekFrom, Write},
        path::{Path, PathBuf},
        process::{Command, Stdio},
        sync::atomic::{AtomicU64, Ordering},
        thread,
        time::{Duration, Instant},
    };
    const INVALID: i64 = -1;
    const NOT_FOUND: i64 = -2;
    const PERMISSION: i64 = -3;
    const EXISTS: i64 = -4;
    const IO: i64 = -5;
    const TIMEOUT: i64 = -8;
    const LIMIT: i64 = -9;
    const OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;
    static TEMP_ID: AtomicU64 = AtomicU64::new(0);

    pub struct CapturedProcess {
        pub status: i64,
        pub stdout: Vec<u8>,
        pub stderr: Vec<u8>,
    }
    fn os_error(error: io::Error) -> i64 {
        match error.kind() {
            io::ErrorKind::NotFound => NOT_FOUND,
            io::ErrorKind::PermissionDenied => PERMISSION,
            io::ErrorKind::AlreadyExists => EXISTS,
            io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => INVALID,
            _ => IO,
        }
    }
    struct CaptureDir(PathBuf);
    impl CaptureDir {
        fn new() -> Result<Self, i64> {
            for _ in 0..32 {
                let path = std::env::temp_dir().join(format!(
                    "mikasa-container-{}-{}",
                    std::process::id(),
                    TEMP_ID.fetch_add(1, Ordering::Relaxed)
                ));
                #[cfg_attr(not(unix), allow(unused_mut))]
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                match builder.create(&path) {
                    Ok(()) => return Ok(Self(path)),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(os_error(e)),
                }
            }
            Err(EXISTS)
        }
    }
    impl Drop for CaptureDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn capture(
        argv: &[String],
        timeout_ms: i64,
        input: Option<&[u8]>,
    ) -> Result<CapturedProcess, i64> {
        if !(1..=60_000).contains(&timeout_ms) || argv.is_empty() {
            return Err(INVALID);
        }
        if argv[0].is_empty() || argv.iter().any(|a| a.contains('\0')) {
            return Err(INVALID);
        }
        if argv
            .iter()
            .map(|a| a.len().saturating_add(1))
            .fold(0usize, usize::saturating_add)
            > 65537
        {
            return Err(LIMIT);
        }
        let program = &argv[0];
        #[cfg(windows)]
        if !Path::new(program)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"))
        {
            return Err(INVALID);
        }
        let dir = CaptureDir::new()?;
        let outpath = dir.0.join("stdout");
        let errpath = dir.0.join("stderr");
        fn create(path: &Path) -> Result<File, i64> {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(path)
                .map_err(os_error)
        }
        let out = create(&outpath)?;
        let err = create(&errpath)?;
        let stdin = if let Some(bytes) = input {
            if bytes.len() > 1024 * 1024 {
                return Err(LIMIT);
            }
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(dir.0.join("stdin"))
                .map_err(os_error)?;
            file.write_all(bytes).map_err(os_error)?;
            file.seek(SeekFrom::Start(0)).map_err(os_error)?;
            Stdio::from(file)
        } else {
            Stdio::null()
        };
        let mut child = Command::new(program)
            .args(&argv[1..])
            .stdin(stdin)
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err))
            .spawn()
            .map_err(os_error)?;
        let start = Instant::now();
        let status = loop {
            let total = fs::metadata(&outpath)
                .and_then(|o| fs::metadata(&errpath).map(|e| o.len().saturating_add(e.len())));
            match total {
                Ok(n) if n > OUTPUT_LIMIT => break Err(LIMIT),
                Err(e) => break Err(os_error(e)),
                _ => (),
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Err(e) => break Err(os_error(e)),
                Ok(None) => (),
            }
            if start.elapsed() >= Duration::from_millis(timeout_ms as u64) {
                break Err(TIMEOUT);
            }
            thread::sleep(Duration::from_millis(2));
        };
        let status = match status {
            Ok(status) => status,
            Err(code) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(code);
            }
        };
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        File::open(&outpath)
            .map_err(os_error)?
            .take(OUTPUT_LIMIT + 1)
            .read_to_end(&mut stdout)
            .map_err(os_error)?;
        File::open(&errpath)
            .map_err(os_error)?
            .take(OUTPUT_LIMIT + 1 - (stdout.len() as u64).min(OUTPUT_LIMIT + 1))
            .read_to_end(&mut stderr)
            .map_err(os_error)?;
        if stdout.len().saturating_add(stderr.len()) as u64 > OUTPUT_LIMIT {
            return Err(LIMIT);
        }
        let status = status
            .code()
            .map(|code| {
                if cfg!(windows) {
                    i64::from(code as u32)
                } else {
                    i64::from(code)
                }
            })
            .unwrap_or(-256);
        Ok(CapturedProcess {
            status,
            stdout,
            stderr,
        })
    }
}
