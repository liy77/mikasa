// Rust backend for the same container command/result API. Astra uses its
// existing checked @io Process service; this adapter has no shell dependency.
use std::sync::{Arc, Mutex, MutexGuard};

const INVALID: i64 = -1;
const BAD_HANDLE: i64 = -7;
const LIMIT: i64 = -9;
const MANIFEST_LIMIT: usize = 65536;
fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|e| e.into_inner())
}
fn valid_text(value: &str) -> bool {
    !value.contains('\0')
}

#[derive(Clone)]
pub struct ContainerResult {
    inner: Arc<Mutex<ResultState>>,
}
struct ResultState {
    valid: bool,
    status: i64,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
#[allow(non_snake_case)]
impl ContainerResult {
    fn new(status: i64, valid: bool, stdout: Vec<u8>, stderr: Vec<u8>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(ResultState {
                valid,
                status,
                stdout,
                stderr,
            })),
        }
    }
    fn failed(code: i64) -> Self {
        Self::new(code, false, Vec::new(), Vec::new())
    }
    pub fn valid(&self) -> bool {
        lock(&self.inner).valid
    }
    pub fn status(&self) -> i64 {
        lock(&self.inner).status
    }
    pub fn stdoutLen(&self) -> i64 {
        let s = lock(&self.inner);
        if s.valid {
            s.stdout.len() as i64
        } else {
            s.status
        }
    }
    pub fn stderrLen(&self) -> i64 {
        let s = lock(&self.inner);
        if s.valid {
            s.stderr.len() as i64
        } else {
            s.status
        }
    }
    fn chunk(&self, stderr: bool, offset: i64, count: i64) -> Vec<i64> {
        let s = lock(&self.inner);
        if !s.valid || offset < 0 || !(0..=65536).contains(&count) {
            return Vec::new();
        }
        let data = if stderr { &s.stderr } else { &s.stdout };
        let Ok(offset) = usize::try_from(offset) else {
            return Vec::new();
        };
        if offset > data.len() {
            return Vec::new();
        }
        data[offset..data.len().min(offset.saturating_add(count as usize))]
            .iter()
            .map(|&b| i64::from(b))
            .collect()
    }
    pub fn stdoutChunk(&self, offset: i64, count: i64) -> Vec<i64> {
        self.chunk(false, offset, count)
    }
    pub fn stderrChunk(&self, offset: i64, count: i64) -> Vec<i64> {
        self.chunk(true, offset, count)
    }
    fn text(&self, stderr: bool) -> String {
        let s = lock(&self.inner);
        if !s.valid {
            return String::new();
        }
        let data = if stderr { &s.stderr } else { &s.stdout };
        if data.len() > 65536 {
            return String::new();
        }
        String::from_utf8(data.clone()).unwrap_or_default()
    }
    pub fn stdoutText(&self) -> String {
        self.text(false)
    }
    pub fn stderrText(&self) -> String {
        self.text(true)
    }
    pub fn close(&self) -> i64 {
        let mut s = lock(&self.inner);
        if !s.valid {
            return s.status;
        }
        s.valid = false;
        s.status = BAD_HANDLE;
        s.stdout = Vec::new();
        s.stderr = Vec::new();
        0
    }
}

#[derive(Clone)]
pub struct ContainerCommand {
    inner: Arc<Mutex<CommandState>>,
}
struct CommandState {
    argv: Vec<String>,
    size: usize,
    status: i64,
}
impl ContainerCommand {
    fn new(path: String, verb: &str) -> Self {
        let size = path.len();
        let result = Self {
            inner: Arc::new(Mutex::new(CommandState {
                argv: vec![path],
                size,
                status: 0,
            })),
        };
        result.arg(verb);
        result
    }
    fn failed(code: i64) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CommandState {
                argv: Vec::new(),
                size: 0,
                status: code,
            })),
        }
    }
    pub fn status(&self) -> i64 {
        lock(&self.inner).status
    }
    pub fn arg(&self, value: &str) -> i64 {
        let mut s = lock(&self.inner);
        if s.status < 0 {
            return s.status;
        }
        let next = s.size.saturating_add(1).saturating_add(value.len());
        if next > MANIFEST_LIMIT {
            s.status = LIMIT;
            return LIMIT;
        }
        if !valid_text(value) {
            s.status = INVALID;
            return INVALID;
        }
        s.argv.push(value.to_owned());
        s.size = next;
        0
    }
    pub fn run(&self, timeout_ms: i64) -> ContainerResult {
        let s = lock(&self.inner);
        if s.status < 0 {
            return ContainerResult::failed(s.status);
        }
        let argv = s.argv.clone();
        drop(s);
        match __mikasa_host_process::capture(&argv, timeout_ms, None) {
            Ok(out) => ContainerResult::new(out.status, true, out.stdout, out.stderr),
            Err(code) => ContainerResult::failed(code),
        }
    }
    pub fn close(&self) -> i64 {
        let mut s = lock(&self.inner);
        if s.argv.is_empty() {
            return s.status;
        }
        s.argv = Vec::new();
        s.status = BAD_HANDLE;
        0
    }
}

#[derive(Clone)]
pub struct ContainerEngine {
    inner: Arc<Mutex<Option<String>>>,
    error: i64,
}
#[allow(non_snake_case)]
impl ContainerEngine {
    pub fn open(executable: &str) -> Self {
        let valid = !executable.is_empty() && executable.len() <= 4096 && valid_text(executable);
        Self {
            inner: Arc::new(Mutex::new(valid.then(|| executable.to_owned()))),
            error: if valid { BAD_HANDLE } else { INVALID },
        }
    }
    pub fn valid(&self) -> bool {
        lock(&self.inner).is_some()
    }
    pub fn command(&self, verb: &str) -> ContainerCommand {
        let path = lock(&self.inner);
        let Some(path) = path.as_ref() else {
            return ContainerCommand::failed(self.error);
        };
        if verb.is_empty() || !valid_text(verb) {
            return ContainerCommand::failed(INVALID);
        }
        ContainerCommand::new(path.clone(), verb)
    }
    fn simple(&self, verb: &str, timeout_ms: i64) -> ContainerResult {
        let command = self.command(verb);
        let result = command.run(timeout_ms);
        command.close();
        result
    }
    fn subject(&self, verb: &str, value: &str, timeout_ms: i64) -> ContainerResult {
        if value.is_empty() {
            return ContainerResult::failed(INVALID);
        }
        let command = self.command(verb);
        command.arg("--");
        command.arg(value);
        let result = command.run(timeout_ms);
        command.close();
        result
    }
    pub fn version(&self, timeout_ms: i64) -> ContainerResult {
        self.simple("--version", timeout_ms)
    }
    pub fn info(&self, timeout_ms: i64) -> ContainerResult {
        self.simple("info", timeout_ms)
    }
    pub fn containers(&self, timeout_ms: i64) -> ContainerResult {
        self.simple("ps", timeout_ms)
    }
    pub fn allContainers(&self, timeout_ms: i64) -> ContainerResult {
        let command = self.command("ps");
        command.arg("--all");
        let result = command.run(timeout_ms);
        command.close();
        result
    }
    pub fn images(&self, timeout_ms: i64) -> ContainerResult {
        self.simple("images", timeout_ms)
    }
    pub fn inspect(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("inspect", name, timeout_ms)
    }
    pub fn logs(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("logs", name, timeout_ms)
    }
    pub fn start(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("start", name, timeout_ms)
    }
    pub fn stop(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("stop", name, timeout_ms)
    }
    pub fn remove(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("rm", name, timeout_ms)
    }
    pub fn pull(&self, image: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("pull", image, timeout_ms)
    }
    pub fn runDetached(&self, image: &str, name: &str, timeout_ms: i64) -> ContainerResult {
        if image.is_empty() || name.is_empty() {
            return ContainerResult::failed(INVALID);
        }
        let command = self.command("run");
        for arg in ["--detach", "--name", name, "--", image] {
            command.arg(arg);
        }
        let result = command.run(timeout_ms);
        command.close();
        result
    }
    pub fn close(&self) -> i64 {
        let mut path = lock(&self.inner);
        if path.take().is_none() {
            return self.error;
        }
        0
    }
}
