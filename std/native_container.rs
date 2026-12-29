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
    pub fn stdout_len(&self) -> i64 {
        let s = lock(&self.inner);
        if s.valid {
            s.stdout.len() as i64
        } else {
            s.status
        }
    }
    pub fn stderr_len(&self) -> i64 {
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
    pub fn stdout_chunk(&self, offset: i64, count: i64) -> Vec<i64> {
        self.chunk(false, offset, count)
    }
    pub fn stderr_chunk(&self, offset: i64, count: i64) -> Vec<i64> {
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
    pub fn stdout_text(&self) -> String {
        self.text(false)
    }
    pub fn stderr_text(&self) -> String {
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
pub struct ContainerStats {
    code: i64,
    values: [i64; 9],
}
#[allow(non_snake_case)]
impl ContainerStats {
    fn failed(code: i64) -> Self {
        Self {
            code,
            values: [-1; 9],
        }
    }
    fn decode(result: ContainerResult) -> Self {
        let code = result.status();
        let decoded = if !result.valid() || code != 0 {
            Err(code)
        } else if result.stdout_len() > 65536 {
            Err(LIMIT)
        } else {
            shared_container_metrics::stats(&result.stdout_text())
        };
        result.close();
        match decoded {
            Ok(values) => Self { code: 0, values },
            Err(code) => Self::failed(code),
        }
    }
    pub fn valid(&self) -> bool {
        self.code == 0
    }
    pub fn status(&self) -> i64 {
        self.code
    }
    pub fn memory_used_bytes(&self) -> i64 {
        self.values[0]
    }
    pub fn memory_limit_bytes(&self) -> i64 {
        self.values[1]
    }
    pub fn cpu_milli_percent(&self) -> i64 {
        self.values[2]
    }
    pub fn memory_milli_percent(&self) -> i64 {
        self.values[3]
    }
    pub fn pids(&self) -> i64 {
        self.values[4]
    }
    pub fn network_received_bytes(&self) -> i64 {
        self.values[5]
    }
    pub fn network_sent_bytes(&self) -> i64 {
        self.values[6]
    }
    pub fn block_read_bytes(&self) -> i64 {
        self.values[7]
    }
    pub fn block_written_bytes(&self) -> i64 {
        self.values[8]
    }
}
#[derive(Clone)]
pub struct ContainerInspect {
    code: i64,
    values: [i64; 9],
}
#[allow(non_snake_case)]
impl ContainerInspect {
    fn failed(code: i64) -> Self {
        Self {
            code,
            values: [-1; 9],
        }
    }
    fn decode(result: ContainerResult) -> Self {
        let code = result.status();
        let decoded = if !result.valid() || code != 0 {
            Err(code)
        } else if result.stdout_len() > 65536 {
            Err(LIMIT)
        } else {
            shared_container_metrics::inspect(&result.stdout_text())
        };
        result.close();
        match decoded {
            Ok(values) => Self { code: 0, values },
            Err(code) => Self::failed(code),
        }
    }
    pub fn valid(&self) -> bool {
        self.code == 0
    }
    pub fn status(&self) -> i64 {
        self.code
    }
    pub fn memory_limit_bytes(&self) -> i64 {
        self.values[0]
    }
    pub fn memory_swap_limit_bytes(&self) -> i64 {
        self.values[1]
    }
    pub fn cpu_milli(&self) -> i64 {
        self.values[2]
    }
    pub fn pids_limit(&self) -> i64 {
        self.values[3]
    }
    pub fn running_state(&self) -> i64 {
        self.values[4]
    }
    pub fn pid(&self) -> i64 {
        self.values[5]
    }
    pub fn exit_code(&self) -> i64 {
        self.values[6]
    }
    pub fn restart_mode(&self) -> i64 {
        self.values[7]
    }
    pub fn restart_max_retries(&self) -> i64 {
        self.values[8]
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
    pub fn all_containers(&self, timeout_ms: i64) -> ContainerResult {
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
    pub fn logs_tail(&self, name: &str, lines: i64, timeout_ms: i64) -> ContainerResult {
        if name.is_empty() || !(0..=10_000).contains(&lines) {
            return ContainerResult::failed(INVALID);
        }
        let cmd = self.command("logs");
        for arg in ["--tail", &lines.to_string(), "--", name] {
            cmd.arg(arg);
        }
        let result = cmd.run(timeout_ms);
        cmd.close();
        result
    }
    pub fn stats(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        if name.is_empty() {
            return ContainerResult::failed(INVALID);
        }
        let cmd = self.command("stats");
        for arg in ["--no-stream", "--", name] {
            cmd.arg(arg);
        }
        let result = cmd.run(timeout_ms);
        cmd.close();
        result
    }
    pub fn sample(&self, name: &str, timeout_ms: i64) -> ContainerStats {
        if !container_name(name) {
            return ContainerStats::failed(INVALID);
        }
        let cmd = self.command("stats");
        for arg in ["--no-stream", "--format", "json", "--", name] {
            cmd.arg(arg);
        }
        let result = cmd.run(timeout_ms);
        cmd.close();
        ContainerStats::decode(result)
    }
    pub fn inspect_resources(&self, name: &str, timeout_ms: i64) -> ContainerInspect {
        if !container_name(name) {
            return ContainerInspect::failed(INVALID);
        }
        let cmd = self.command("inspect");
        for arg in ["--type", "container", "--", name] {
            cmd.arg(arg);
        }
        let result = cmd.run(timeout_ms);
        cmd.close();
        ContainerInspect::decode(result)
    }
    pub fn update_resources(
        &self,
        name: &str,
        cpu_milli: i64,
        memory_mib: i64,
        swap_total_mib: i64,
        pids: i64,
        timeout_ms: i64,
    ) -> ContainerResult {
        if !container_name(name)
            || (cpu_milli != 0 && !(100..=64000).contains(&cpu_milli))
            || (pids != 0 && !(16..=4096).contains(&pids))
            || (memory_mib == 0 && swap_total_mib != 0)
            || (memory_mib != 0
                && (!(16..=1048576).contains(&memory_mib)
                    || !(memory_mib..=1048576).contains(&swap_total_mib)))
            || (cpu_milli == 0 && memory_mib == 0 && pids == 0)
        {
            return ContainerResult::failed(INVALID);
        }
        let cmd = self.command("update");
        if cpu_milli != 0 {
            for arg in [
                "--cpus",
                &format!("{}.{:03}", cpu_milli / 1000, cpu_milli % 1000),
            ] {
                cmd.arg(arg);
            }
        }
        if memory_mib != 0 {
            for arg in [
                "--memory",
                &(memory_mib * 1048576).to_string(),
                "--memory-swap",
                &(swap_total_mib * 1048576).to_string(),
            ] {
                cmd.arg(arg);
            }
        }
        if pids != 0 {
            for arg in ["--pids-limit", &pids.to_string()] {
                cmd.arg(arg);
            }
        }
        cmd.arg("--");
        cmd.arg(name);
        let result = cmd.run(timeout_ms);
        cmd.close();
        result
    }
    pub fn set_restart_policy(
        &self,
        name: &str,
        policy: &str,
        max_retries: i64,
        timeout_ms: i64,
    ) -> ContainerResult {
        if !container_name(name)
            || !(0..=1000).contains(&max_retries)
            || !matches!(policy, "no" | "always" | "unless-stopped" | "on-failure")
            || (policy != "on-failure" && max_retries != 0)
        {
            return ContainerResult::failed(INVALID);
        }
        let arg = if max_retries == 0 {
            policy.to_owned()
        } else {
            format!("{policy}:{max_retries}")
        };
        let cmd = self.command("update");
        for a in ["--restart", &arg, "--", name] {
            cmd.arg(a);
        }
        let result = cmd.run(timeout_ms);
        cmd.close();
        result
    }
    pub fn pause(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("pause", name, timeout_ms)
    }
    pub fn unpause(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("unpause", name, timeout_ms)
    }
    pub fn networks(&self, timeout_ms: i64) -> ContainerResult {
        self.list("network", timeout_ms)
    }
    pub fn volumes(&self, timeout_ms: i64) -> ContainerResult {
        self.list("volume", timeout_ms)
    }
    fn list(&self, kind: &str, timeout_ms: i64) -> ContainerResult {
        let command = self.command(kind);
        command.arg("ls");
        let result = command.run(timeout_ms);
        command.close();
        result
    }
    pub fn restart(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("restart", name, timeout_ms)
    }
    pub fn wait(&self, name: &str, timeout_ms: i64) -> ContainerResult {
        self.subject("wait", name, timeout_ms)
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
    pub fn run_detached(&self, image: &str, name: &str, timeout_ms: i64) -> ContainerResult {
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

/// No engine action is performed until run() is explicitly called.
#[derive(Clone)]
pub struct ContainerPlan {
    inner: Arc<Mutex<Option<shared_container_plan::Plan>>>,
    error: i64,
}
#[allow(non_snake_case)]
impl ContainerPlan {
    fn new(spec: Result<shared_container_plan::Spec, i64>) -> Self {
        match spec {
            Ok(spec) => Self {
                inner: Arc::new(Mutex::new(Some(shared_container_plan::Plan::new(spec)))),
                error: BAD_HANDLE,
            },
            Err(error) => Self {
                inner: Arc::new(Mutex::new(None)),
                error,
            },
        }
    }
    pub fn linux(image: &str, name: &str) -> Self {
        Self::new(shared_container_plan::Spec::new(image, name))
    }
    pub fn from_json(text: &str) -> Self {
        Self::new(shared_container_plan::Spec::from_json(text))
    }
    pub fn status(&self) -> i64 {
        lock(&self.inner)
            .as_ref()
            .map_or(self.error, |p| p.status())
    }
    fn number(&self, field: i64, a: i64, b: i64) -> i64 {
        lock(&self.inner)
            .as_mut()
            .map_or(self.error, |p| p.number(field, a, b))
    }
    fn text(&self, field: i64, value: &str) -> i64 {
        lock(&self.inner)
            .as_mut()
            .map_or(self.error, |p| p.text(field, value))
    }
    fn pair(&self, field: i64, a: &str, b: &str) -> i64 {
        lock(&self.inner)
            .as_mut()
            .map_or(self.error, |p| p.pair(field, a, b))
    }
    pub fn memory_mib(&self, value: i64) -> i64 {
        self.number(0, value, 0)
    }
    pub fn cpu_milli(&self, value: i64) -> i64 {
        self.number(1, value, 0)
    }
    pub fn tmp_mib(&self, value: i64) -> i64 {
        self.number(2, value, 0)
    }
    pub fn pids_limit(&self, value: i64) -> i64 {
        self.number(3, value, 0)
    }
    pub fn user(&self, uid: i64, gid: i64) -> i64 {
        self.number(4, uid, gid)
    }
    pub fn detached(&self, value: bool) -> i64 {
        self.number(5, i64::from(value), 0)
    }
    pub fn auto_remove(&self, value: bool) -> i64 {
        self.number(6, i64::from(value), 0)
    }
    pub fn publish_loopback(&self, host: i64, container: i64) -> i64 {
        self.number(7, host, container)
    }
    pub fn exec_tmp_mib(&self, value: i64) -> i64 {
        self.number(8, value, 0)
    }
    pub fn restart_policy(&self, value: &str) -> i64 {
        self.text(3, value)
    }
    pub fn network(&self, value: &str) -> i64 {
        self.text(0, value)
    }
    pub fn pull_policy(&self, value: &str) -> i64 {
        self.text(1, value)
    }
    pub fn command_arg(&self, value: &str) -> i64 {
        self.text(2, value)
    }
    pub fn env(&self, key: &str, value: &str) -> i64 {
        self.pair(0, key, value)
    }
    pub fn bind_read_only(&self, host: &str, target: &str) -> i64 {
        self.pair(1, host, target)
    }
    pub fn bind_read_write(&self, host: &str, target: &str) -> i64 {
        self.pair(2, host, target)
    }
    pub fn volume_read_only(&self, volume: &str, target: &str) -> i64 {
        self.pair(3, volume, target)
    }
    pub fn volume_read_write(&self, volume: &str, target: &str) -> i64 {
        self.pair(4, volume, target)
    }
    fn argv(&self) -> Result<Vec<String>, i64> {
        lock(&self.inner).as_ref().ok_or(self.error)?.argv()
    }
    pub fn arg_count(&self) -> i64 {
        self.argv()
            .map(|args| args.len() as i64)
            .unwrap_or_else(|e| e)
    }
    pub fn arg_at(&self, index: i64) -> String {
        let Ok(index) = usize::try_from(index) else {
            return String::new();
        };
        self.argv()
            .ok()
            .and_then(|a| a.get(index).cloned())
            .unwrap_or_default()
    }
    pub fn command(&self, executable: &str) -> ContainerCommand {
        if executable.is_empty() || executable.len() > 4096 || !valid_text(executable) {
            return ContainerCommand::failed(INVALID);
        }
        let args = match self.argv() {
            Ok(args) => args,
            Err(code) => return ContainerCommand::failed(code),
        };
        let mut argv = Vec::with_capacity(args.len() + 1);
        argv.push(executable.to_owned());
        argv.extend(args);
        let size = argv.iter().map(|a| a.len() + 1).sum::<usize>() - 1;
        if size > MANIFEST_LIMIT {
            return ContainerCommand::failed(LIMIT);
        }
        ContainerCommand {
            inner: Arc::new(Mutex::new(CommandState {
                argv,
                size,
                status: 0,
            })),
        }
    }
    pub fn run(&self, executable: &str, timeout_ms: i64) -> ContainerResult {
        let cmd = self.command(executable);
        let result = cmd.run(timeout_ms);
        cmd.close();
        result
    }
    pub fn close(&self) -> i64 {
        if lock(&self.inner).take().is_some() {
            0
        } else {
            self.error
        }
    }
}

fn container_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}
