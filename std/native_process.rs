// Public Command/Child state machine shared by Rust and Astra.
use __mikasa_host_process::{ProcessSpec, RunningProcess, INVALID, LIMIT};
use std::collections::BTreeMap;
const BAD_HANDLE: i64 = -6;
const MAX_COMMANDS: usize = 32;
const MAX_CHILDREN: usize = 16;
#[derive(Default)]
struct Builder {
    spec: ProcessSpec,
    error: i64,
}
#[derive(Default)]
pub(crate) struct ProcessRegistry {
    commands: BTreeMap<i64, Builder>,
    children: BTreeMap<i64, RunningProcess>,
    next: i64,
}
impl ProcessRegistry {
    fn id(&mut self) -> Option<i64> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
    pub(crate) fn create(&mut self, program: &str) -> i64 {
        if self.commands.len() >= MAX_COMMANDS {
            return LIMIT;
        }
        let spec = ProcessSpec {
            argv: vec![program.to_owned()],
            ..ProcessSpec::default()
        };
        if let Err(e) = spec.validate() {
            return e;
        }
        let Some(id) = self.id() else {
            return LIMIT;
        };
        self.commands.insert(id, Builder { spec, error: 0 });
        id
    }
    fn update(&mut self, id: i64, change: impl FnOnce(&mut ProcessSpec) -> Result<(), i64>) -> i64 {
        let Some(b) = self.commands.get_mut(&id) else {
            return BAD_HANDLE;
        };
        if b.error < 0 {
            return b.error;
        }
        if let Err(e) = change(&mut b.spec).and_then(|_| b.spec.validate()) {
            b.error = e;
        }
        b.error
    }
    pub(crate) fn arg(&mut self, id: i64, value: &str) -> i64 {
        self.update(id, |s| {
            if value.len() > 65536 || s.argv.len() >= 256 {
                return Err(LIMIT);
            }
            s.argv.push(value.into());
            Ok(())
        })
    }
    pub(crate) fn cwd(&mut self, id: i64, value: &str) -> i64 {
        self.update(id, |s| {
            if value.len() > 65536 {
                return Err(LIMIT);
            }
            s.cwd = Some(value.into());
            Ok(())
        })
    }
    pub(crate) fn env(&mut self, id: i64, key: &str, value: Option<&str>) -> i64 {
        self.update(id, |s| {
            if key.len() > 65536
                || value.is_some_and(|s| s.len() > 65536)
                || (!s.env.contains_key(key) && s.env.len() >= 256)
            {
                return Err(LIMIT);
            }
            let key = if cfg!(windows) {
                key.to_ascii_uppercase()
            } else {
                key.to_owned()
            };
            s.env.insert(key, value.map(str::to_owned));
            Ok(())
        })
    }
    pub(crate) fn clear_env(&mut self, id: i64, value: bool) -> i64 {
        self.update(id, |s| {
            s.clear_env = value;
            Ok(())
        })
    }
    pub(crate) fn input(&mut self, id: i64, value: &[u8]) -> i64 {
        self.update(id, |s| {
            if value.len() > 65536 {
                return Err(LIMIT);
            }
            s.input = Some(value.to_vec());
            Ok(())
        })
    }
    pub(crate) fn fail(&mut self, id: i64, error: i64) -> i64 {
        self.update(id, |_| Err(error))
    }
    pub(crate) fn status(&self, id: i64) -> i64 {
        if id < 0 {
            id
        } else {
            self.commands
                .get(&id)
                .map(|b| b.error)
                .unwrap_or(BAD_HANDLE)
        }
    }
    pub(crate) fn close(&mut self, id: i64) -> i64 {
        if self.commands.remove(&id).is_some() {
            0
        } else {
            BAD_HANDLE
        }
    }
    pub(crate) fn spawn(&mut self, id: i64, timeout: i64, finish: bool) -> i64 {
        let status = self.status(id);
        if status < 0 {
            return status;
        }
        if self.children.len() >= MAX_CHILDREN {
            return LIMIT;
        }
        let spec = &self.commands[&id].spec;
        let mut child = match __mikasa_host_process::start(spec, timeout) {
            Ok(c) => c,
            Err(e) => return e,
        };
        if finish {
            child.finish();
        }
        let Some(id) = self.id() else {
            return LIMIT;
        };
        self.children.insert(id, child);
        id
    }
    pub(crate) fn child_valid(&self, id: i64) -> bool {
        self.children.contains_key(&id)
    }
    pub(crate) fn child_pid(&self, id: i64) -> i64 {
        self.children
            .get(&id)
            .map(RunningProcess::pid)
            .unwrap_or(if id < 0 { id } else { BAD_HANDLE })
    }
    pub(crate) fn child_done(&self, id: i64) -> bool {
        self.children.get(&id).is_some_and(RunningProcess::done)
    }
    pub(crate) fn child_status(&self, id: i64) -> i64 {
        self.children
            .get(&id)
            .map(RunningProcess::status)
            .unwrap_or(if id < 0 { id } else { BAD_HANDLE })
    }
    pub(crate) fn child_wait(&self, id: i64, ms: i64) -> i64 {
        self.children
            .get(&id)
            .map(|c| c.wait(ms))
            .unwrap_or(if id < 0 { id } else { BAD_HANDLE })
    }
    pub(crate) fn child_kill(&self, id: i64) -> i64 {
        if let Some(c) = self.children.get(&id) {
            c.kill();
            0
        } else {
            BAD_HANDLE
        }
    }
    pub(crate) fn child_close(&mut self, id: i64) -> i64 {
        if self.children.remove(&id).is_some() {
            0
        } else {
            BAD_HANDLE
        }
    }
    pub(crate) fn output_len(&self, id: i64, stream: i64) -> i64 {
        if !(0..=1).contains(&stream) {
            return INVALID;
        }
        let Some(c) = self.children.get(&id) else {
            return if id < 0 { id } else { BAD_HANDLE };
        };
        c.with_result(|p| {
            if stream == 0 {
                p.stdout.len() as i64
            } else {
                p.stderr.len() as i64
            }
        })
        .unwrap_or_else(|e| e)
    }
    pub(crate) fn output_into(&self, id: i64, stream: i64, offset: i64, out: &mut [u8]) -> i64 {
        if !(0..=1).contains(&stream) || offset < 0 || out.len() > 65536 {
            return INVALID;
        }
        let Some(c) = self.children.get(&id) else {
            return if id < 0 { id } else { BAD_HANDLE };
        };
        c.with_result(|p| {
            let src = if stream == 0 { &p.stdout } else { &p.stderr };
            let begin = (offset as u64).min(src.len() as u64) as usize;
            let n = (src.len() - begin).min(out.len());
            out[..n].copy_from_slice(&src[begin..begin + n]);
            n as i64
        })
        .unwrap_or_else(|e| e)
    }
    pub(crate) fn output_chunk(&self, id: i64, stream: i64, offset: i64, count: i64) -> Vec<i64> {
        if !(0..=65536).contains(&count) {
            return vec![];
        }
        let mut out = vec![0; count as usize];
        let n = self.output_into(id, stream, offset, &mut out);
        if n < 0 {
            return vec![];
        }
        out[..n as usize].iter().map(|&b| i64::from(b)).collect()
    }
    fn output_capture(&self, id: i64, stream: i64, limit: i64) -> ProcessCapture {
        if !(0..=8_388_608).contains(&limit) || !(0..=1).contains(&stream) {
            return ProcessCapture::failed(INVALID);
        }
        let Some(child) = self.children.get(&id) else {
            return ProcessCapture::failed(if id < 0 { id } else { BAD_HANDLE });
        };
        child
            .with_result(|result| {
                let bytes = if stream == 0 {
                    &result.stdout
                } else {
                    &result.stderr
                };
                if bytes.len() > limit as usize {
                    ProcessCapture::failed(LIMIT)
                } else {
                    ProcessCapture {
                        status: 0,
                        storage: std::rc::Rc::new(std::cell::RefCell::new(Some(bytes.clone()))),
                    }
                }
            })
            .unwrap_or_else(ProcessCapture::failed)
    }
    pub(crate) fn output_text(&self, id: i64, stream: i64) -> String {
        let n = self.output_len(id, stream);
        if !(0..=65536).contains(&n) {
            return String::new();
        }
        let mut out = vec![0; n as usize];
        if self.output_into(id, stream, 0, &mut out) != n {
            return String::new();
        }
        String::from_utf8(out).unwrap_or_default()
    }
}
#[derive(Clone, Debug)]
pub struct ProcessCapture {
    pub status: i64,
    storage: std::rc::Rc<std::cell::RefCell<Option<Vec<u8>>>>,
}
impl ProcessCapture {
    fn failed(status: i64) -> Self {
        Self {
            status,
            storage: std::rc::Rc::new(std::cell::RefCell::new(None)),
        }
    }
    pub fn valid(&self) -> bool {
        self.status == 0 && self.storage.borrow().is_some()
    }
    pub fn length(&self) -> i64 {
        if self.status != 0 {
            return self.status;
        }
        self.storage
            .borrow()
            .as_ref()
            .map_or(BAD_HANDLE, |b| b.len() as i64)
    }
    pub fn bytes(&self) -> Vec<i64> {
        self.storage
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |b| b.iter().map(|&v| i64::from(v)).collect())
    }
    pub fn close(&self) -> i64 {
        if self.status != 0 {
            return self.status;
        }
        self.storage.borrow_mut().take().map_or(BAD_HANDLE, |_| 0)
    }
}
fn process_registry<T>(f: impl FnOnce(&mut ProcessRegistry) -> T) -> T {
    thread_local! {static REGISTRY:std::cell::RefCell<ProcessRegistry>=std::cell::RefCell::new(ProcessRegistry::default());}
    REGISTRY.with(|r| f(&mut r.borrow_mut()))
}
#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub handle: i64,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
#[derive(Clone, Copy, Debug)]
pub struct Child {
    pub handle: i64,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
#[allow(non_snake_case)]
impl Command {
    pub fn new(program: &str) -> Self {
        Self {
            handle: process_registry(|r| r.create(program)),
            _thread: std::marker::PhantomData,
        }
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    pub fn status(&self) -> i64 {
        process_registry(|r| r.status(self.handle))
    }
    pub fn arg(&self, value: &str) -> Self {
        process_registry(|r| r.arg(self.handle, value));
        *self
    }
    pub fn current_dir(&self, value: &str) -> Self {
        process_registry(|r| r.cwd(self.handle, value));
        *self
    }
    pub fn env(&self, key: &str, value: &str) -> Self {
        process_registry(|r| r.env(self.handle, key, Some(value)));
        *self
    }
    pub fn env_remove(&self, key: &str) -> Self {
        process_registry(|r| r.env(self.handle, key, None));
        *self
    }
    pub fn env_clear(&self) -> Self {
        process_registry(|r| r.clear_env(self.handle, true));
        *self
    }
    pub fn stdin(&self, value: &str) -> Self {
        process_registry(|r| r.input(self.handle, value.as_bytes()));
        *self
    }
    pub fn stdin_bytes(&self, value: Vec<i64>) -> Self {
        process_registry(|r| {
            if value.len() > 65536 {
                return r.fail(self.handle, LIMIT);
            }
            let Ok(data) = value
                .into_iter()
                .map(u8::try_from)
                .collect::<Result<Vec<_>, _>>()
            else {
                return r.fail(self.handle, INVALID);
            };
            r.input(self.handle, &data)
        });
        *self
    }
    pub fn spawn(&self, timeout: i64) -> Child {
        Child {
            handle: process_registry(|r| r.spawn(self.handle, timeout, false)),
            _thread: std::marker::PhantomData,
        }
    }
    pub fn output(&self, timeout: i64) -> Child {
        Child {
            handle: process_registry(|r| r.spawn(self.handle, timeout, true)),
            _thread: std::marker::PhantomData,
        }
    }
    pub fn close(&self) -> i64 {
        process_registry(|r| r.close(self.handle))
    }
}
#[allow(non_snake_case)]
impl Child {
    pub fn valid(&self) -> bool {
        process_registry(|r| r.child_valid(self.handle))
    }
    pub fn pid(&self) -> i64 {
        process_registry(|r| r.child_pid(self.handle))
    }
    pub fn done(&self) -> bool {
        process_registry(|r| r.child_done(self.handle))
    }
    pub fn running(&self) -> bool {
        self.valid() && !self.done()
    }
    pub fn success(&self) -> bool {
        self.valid() && self.done() && self.status() == 0
    }
    pub fn status(&self) -> i64 {
        process_registry(|r| r.child_status(self.handle))
    }
    pub fn wait(&self, ms: i64) -> i64 {
        process_registry(|r| r.child_wait(self.handle, ms))
    }
    pub fn kill(&self) -> i64 {
        process_registry(|r| r.child_kill(self.handle))
    }
    pub fn stdout_len(&self) -> i64 {
        process_registry(|r| r.output_len(self.handle, 0))
    }
    pub fn stderr_len(&self) -> i64 {
        process_registry(|r| r.output_len(self.handle, 1))
    }
    pub fn stdout_chunk(&self, offset: i64, count: i64) -> Vec<i64> {
        process_registry(|r| r.output_chunk(self.handle, 0, offset, count))
    }
    pub fn stderr_chunk(&self, offset: i64, count: i64) -> Vec<i64> {
        process_registry(|r| r.output_chunk(self.handle, 1, offset, count))
    }
    pub fn stdout_capture(&self, limit: i64) -> ProcessCapture {
        process_registry(|r| r.output_capture(self.handle, 0, limit))
    }
    pub fn stderr_capture(&self, limit: i64) -> ProcessCapture {
        process_registry(|r| r.output_capture(self.handle, 1, limit))
    }
    pub fn stdout(&self) -> String {
        process_registry(|r| r.output_text(self.handle, 0))
    }
    pub fn stderr(&self) -> String {
        process_registry(|r| r.output_text(self.handle, 1))
    }
    pub fn close(&self) -> i64 {
        process_registry(|r| r.child_close(self.handle))
    }
}
