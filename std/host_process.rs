// Shared bounded subprocess engine. Included verbatim into Rust std crates
// and used by Astra's host service. Never launches a shell implicitly.
#[allow(dead_code)]
pub(crate) mod __mikasa_host_process {
    use std::{
        collections::BTreeMap,
        fs::{self, File, OpenOptions},
        io::{self, Read, Seek, SeekFrom, Write},
        path::{Path, PathBuf},
        process::{Child, Command, ExitStatus, Stdio},
        sync::{
            atomic::{AtomicBool, AtomicU64, Ordering},
            Arc, Condvar, Mutex,
        },
        thread::{self, JoinHandle},
        time::{Duration, Instant},
    };
    pub const INVALID: i64 = -1;
    pub const NOT_FOUND: i64 = -2;
    pub const PERMISSION: i64 = -3;
    pub const EXISTS: i64 = -4;
    pub const IO: i64 = -5;
    pub const RUNNING: i64 = -7;
    pub const TIMEOUT: i64 = -8;
    pub const LIMIT: i64 = -9;
    pub const OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;
    static TEMP_ID: AtomicU64 = AtomicU64::new(0);
    #[derive(Default, Clone)]
    pub struct ProcessSpec {
        pub argv: Vec<String>,
        pub cwd: Option<String>,
        pub env: BTreeMap<String, Option<String>>,
        pub clear_env: bool,
        pub input: Option<Vec<u8>>,
    }
    pub struct CapturedProcess {
        pub status: i64,
        pub stdout: Vec<u8>,
        pub stderr: Vec<u8>,
    }
    fn os_error(e: io::Error) -> i64 {
        match e.kind() {
            io::ErrorKind::NotFound => NOT_FOUND,
            io::ErrorKind::PermissionDenied => PERMISSION,
            io::ErrorKind::AlreadyExists => EXISTS,
            io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => INVALID,
            _ => IO,
        }
    }
    /// Resolve a direct executable using the effective PATH, never the shell
    /// or cwd as an implicit search directory. Explicit relative paths are
    /// absolutized before the child's current directory is applied.
    pub fn resolve_executable(
        program: &str,
        path: Option<&std::ffi::OsStr>,
    ) -> Result<String, i64> {
        if program.is_empty() || program.contains('\0') {
            return Err(INVALID);
        }
        let name = Path::new(program);
        let bare = name.file_name() == Some(name.as_os_str());
        if name.file_name().is_none() {
            return Err(INVALID);
        }
        #[cfg(windows)]
        if !name
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("com"))
            && !(bare && name.extension().is_none())
        {
            return Err(INVALID);
        }

        fn candidate(path: &Path) -> bool {
            let Ok(meta) = path.metadata() else {
                return false;
            };
            if !meta.is_file() {
                return false;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
        fn find(path: &Path, bare: bool) -> Option<PathBuf> {
            #[cfg(windows)]
            if bare && path.extension().is_none() {
                return ["exe", "com"]
                    .into_iter()
                    .map(|ext| path.with_extension(ext))
                    .find(|p| candidate(p));
            }
            let _ = bare;
            candidate(path).then(|| path.to_owned())
        }
        let found = if bare {
            path.and_then(|path| {
                std::env::split_paths(path)
                    .filter(|dir| dir.is_absolute())
                    .find_map(|dir| find(&dir.join(name), true))
            })
        } else {
            let absolute = std::path::absolute(name).map_err(os_error)?;
            find(&absolute, false)
        };
        found
            .ok_or(NOT_FOUND)?
            .into_os_string()
            .into_string()
            .map_err(|_| -10)
    }
    impl ProcessSpec {
        pub fn validate(&self) -> Result<(), i64> {
            if self.argv.first().is_none_or(|x| x.is_empty())
                || self.argv.iter().any(|x| x.contains('\0'))
                || self
                    .cwd
                    .as_ref()
                    .is_some_and(|x| x.is_empty() || x.contains('\0'))
                || self.env.iter().any(|(k, v)| {
                    k.is_empty()
                        || k.contains(['\0', '='])
                        || v.as_ref().is_some_and(|x| x.contains('\0'))
                })
            {
                return Err(INVALID);
            }
            let metadata = self
                .argv
                .iter()
                .map(|x| x.len() + 1)
                .chain(self.cwd.iter().map(|x| x.len() + 1))
                .chain(
                    self.env
                        .iter()
                        .map(|(k, v)| k.len() + v.as_ref().map_or(0, String::len) + 2),
                )
                .fold(0usize, usize::saturating_add);
            if metadata > 65537 || self.input.as_ref().is_some_and(|b| b.len() > 1024 * 1024) {
                return Err(LIMIT);
            }
            // Windows may otherwise dispatch .bat/.cmd through cmd.exe.
            #[cfg(windows)]
            {
                let program = Path::new(&self.argv[0]);
                let bare = program.file_name() == Some(program.as_os_str());
                if !program
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"))
                    && !(bare && program.extension().is_none())
                {
                    return Err(INVALID);
                }
            }
            Ok(())
        }
    }
    struct CaptureDir(PathBuf);
    impl CaptureDir {
        fn new() -> Result<Self, i64> {
            for _ in 0..32 {
                let p = std::env::temp_dir().join(format!(
                    "mikasa-process-{}-{}",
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
                match builder.create(&p) {
                    Ok(()) => return Ok(Self(p)),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(os_error(e)),
                }
            }
            Err(EXISTS)
        }
    }
    impl Drop for CaptureDir {
        fn drop(&mut self) {
            for name in ["stdout", "stderr", "stdin"] {
                let _ = fs::remove_file(self.0.join(name));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
    struct OwnedChild(Child);
    impl Drop for OwnedChild {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }
    #[derive(Default)]
    struct Shared {
        cancel: AtomicBool,
        result: Mutex<Option<Result<CapturedProcess, i64>>>,
        changed: Condvar,
    }
    pub struct RunningProcess {
        pid: u32,
        shared: Arc<Shared>,
        worker: Option<JoinHandle<()>>,
    }
    impl RunningProcess {
        pub fn pid(&self) -> i64 {
            i64::from(self.pid)
        }
        pub fn done(&self) -> bool {
            self.shared
                .result
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
        }
        pub fn kill(&self) {
            self.shared.cancel.store(true, Ordering::Release);
        }
        pub fn status(&self) -> i64 {
            self.with_result(|p| p.status).unwrap_or_else(|e| e)
        }
        pub fn with_result<T>(&self, f: impl FnOnce(&CapturedProcess) -> T) -> Result<T, i64> {
            let result = self.shared.result.lock().unwrap_or_else(|e| e.into_inner());
            match result.as_ref() {
                Some(Ok(p)) => Ok(f(p)),
                Some(Err(e)) => Err(*e),
                None => Err(RUNNING),
            }
        }
        pub fn wait(&self, ms: i64) -> i64 {
            if !(0..=60_000).contains(&ms) {
                return INVALID;
            }
            let result = self.shared.result.lock().unwrap_or_else(|e| e.into_inner());
            let (result, _) = self
                .shared
                .changed
                .wait_timeout_while(result, Duration::from_millis(ms as u64), |r| r.is_none())
                .unwrap_or_else(|e| e.into_inner());
            match result.as_ref() {
                Some(Ok(p)) => p.status,
                Some(Err(e)) => *e,
                None => TIMEOUT,
            }
        }
        pub fn finish(&mut self) {
            if let Some(worker) = self.worker.take() {
                if worker.join().is_err() {
                    let mut r = self.shared.result.lock().unwrap_or_else(|e| e.into_inner());
                    *r = Some(Err(IO));
                    self.shared.changed.notify_all();
                }
            }
        }
        fn take_result(mut self) -> Result<CapturedProcess, i64> {
            self.finish();
            self.shared
                .result
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .unwrap_or(Err(IO))
        }
    }
    impl Drop for RunningProcess {
        fn drop(&mut self) {
            self.kill();
            self.finish();
        }
    }
    fn code(status: ExitStatus) -> i64 {
        status
            .code()
            .map(|n| {
                if cfg!(windows) {
                    i64::from(n as u32)
                } else {
                    i64::from(n)
                }
            })
            .unwrap_or(-256)
    }
    fn monitor(
        child: &mut OwnedChild,
        dir: &CaptureDir,
        shared: &Shared,
        timeout_ms: i64,
        start: Instant,
    ) -> Result<CapturedProcess, i64> {
        let outpath = dir.0.join("stdout");
        let errpath = dir.0.join("stderr");
        let status = loop {
            let size = fs::metadata(&outpath)
                .and_then(|o| fs::metadata(&errpath).map(|e| o.len().saturating_add(e.len())))
                .map_err(os_error)?;
            if size > OUTPUT_LIMIT {
                return Err(LIMIT);
            }
            if let Some(status) = child.0.try_wait().map_err(os_error)? {
                break status;
            }
            if shared.cancel.load(Ordering::Acquire) {
                // Only this owned child, not an arbitrary PID or process tree.
                if let Err(e) = child.0.kill() {
                    if child.0.try_wait().map_err(os_error)?.is_none() {
                        return Err(os_error(e));
                    }
                }
                break child.0.wait().map_err(os_error)?;
            }
            if start.elapsed() >= Duration::from_millis(timeout_ms as u64) {
                return Err(TIMEOUT);
            }
            thread::sleep(Duration::from_millis(2));
        };
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        File::open(outpath)
            .map_err(os_error)?
            .take(OUTPUT_LIMIT + 1)
            .read_to_end(&mut stdout)
            .map_err(os_error)?;
        File::open(errpath)
            .map_err(os_error)?
            .take(OUTPUT_LIMIT + 1 - (stdout.len() as u64).min(OUTPUT_LIMIT + 1))
            .read_to_end(&mut stderr)
            .map_err(os_error)?;
        if stdout.len().saturating_add(stderr.len()) as u64 > OUTPUT_LIMIT {
            return Err(LIMIT);
        }
        Ok(CapturedProcess {
            status: code(status),
            stdout,
            stderr,
        })
    }
    pub fn start(spec: &ProcessSpec, timeout_ms: i64) -> Result<RunningProcess, i64> {
        if !(1..=60_000).contains(&timeout_ms) {
            return Err(INVALID);
        }
        spec.validate()?;
        let dir = CaptureDir::new()?;
        fn file(path: &Path) -> Result<File, i64> {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(path)
                .map_err(os_error)
        }
        let out = file(&dir.0.join("stdout"))?;
        let err = file(&dir.0.join("stderr"))?;
        let stdin = if let Some(input) = &spec.input {
            let mut f = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(dir.0.join("stdin"))
                .map_err(os_error)?;
            f.write_all(input).map_err(os_error)?;
            f.seek(SeekFrom::Start(0)).map_err(os_error)?;
            Stdio::from(f)
        } else {
            Stdio::null()
        };
        let inherited = if spec.clear_env {
            None
        } else {
            std::env::var_os("PATH")
        };
        let overridden = spec.env.iter().find(|(k, _)| {
            if cfg!(windows) {
                k.eq_ignore_ascii_case("PATH")
            } else {
                k.as_str() == "PATH"
            }
        });
        let search = match overridden {
            Some((_, value)) => value.as_deref().map(std::ffi::OsStr::new),
            None => inherited.as_deref(),
        };
        let program = resolve_executable(&spec.argv[0], search)?;
        let mut cmd = Command::new(program);
        cmd.args(&spec.argv[1..])
            .stdin(stdin)
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err));
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        if spec.clear_env {
            cmd.env_clear();
        }
        for (k, v) in &spec.env {
            if let Some(v) = v {
                cmd.env(k, v);
            } else {
                cmd.env_remove(k);
            }
        }
        let start = Instant::now();
        let mut child = OwnedChild(cmd.spawn().map_err(os_error)?);
        let pid = child.0.id();
        let shared = Arc::new(Shared::default());
        let worker_state = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("mikasa-process".into())
            .spawn(move || {
                let result = monitor(&mut child, &dir, &worker_state, timeout_ms, start);
                drop(child);
                drop(dir);
                *worker_state
                    .result
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(result);
                worker_state.changed.notify_all();
            })
            .map_err(os_error)?;
        Ok(RunningProcess {
            pid,
            shared,
            worker: Some(worker),
        })
    }
    pub fn capture_spec(spec: &ProcessSpec, timeout_ms: i64) -> Result<CapturedProcess, i64> {
        start(spec, timeout_ms)?.take_result()
    }
    // Compatibility surface used by @container and @js generated Rust crates.
    pub fn capture(
        argv: &[String],
        timeout_ms: i64,
        input: Option<&[u8]>,
    ) -> Result<CapturedProcess, i64> {
        start(
            &ProcessSpec {
                argv: argv.to_vec(),
                input: input.map(Vec::from),
                ..ProcessSpec::default()
            },
            timeout_ms,
        )?
        .take_result()
    }
    // A local child environment overlay, never a process-global mutation.
    pub fn capture_with_env(
        argv: &[String],
        timeout_ms: i64,
        input: Option<&[u8]>,
        env: &[(&str, &str)],
    ) -> Result<CapturedProcess, i64> {
        start(
            &ProcessSpec {
                argv: argv.to_vec(),
                input: input.map(Vec::from),
                env: env
                    .iter()
                    .map(|(key, value)| (key.to_string(), Some(value.to_string())))
                    .collect(),
                ..ProcessSpec::default()
            },
            timeout_ms,
        )?
        .take_result()
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn direct_resolver_never_searches_relative_path() {
            let exe = std::env::current_exe().unwrap();
            let name = exe.file_name().unwrap().to_str().unwrap();
            assert_eq!(
                resolve_executable(name, Some(std::ffi::OsStr::new("."))),
                Err(NOT_FOUND)
            );
            let dirs = std::env::join_paths([exe.parent().unwrap()]).unwrap();
            assert_eq!(
                PathBuf::from(resolve_executable(name, Some(&dirs)).unwrap()),
                exe
            );
            assert_eq!(
                PathBuf::from(resolve_executable(exe.to_str().unwrap(), None).unwrap()),
                exe
            );
            #[cfg(windows)]
            assert_eq!(resolve_executable("test.cmd", Some(&dirs)), Err(INVALID));
        }
    }
}
