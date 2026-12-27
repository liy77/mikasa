// Task and Promise handles for the Rust backend, backed by a real Tokio runtime.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::{Future, IntoFuture},
    pin::Pin,
    sync::{Condvar, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::watch, task::AbortHandle};

const INVALID: i64 = -3;
const BAD_HANDLE: i64 = -2;
const LIMIT: i64 = -11;
const WRONG_STATE: i64 = -7;
const WORKER_FAILURE: i64 = -1;
const MAX_HANDLES: usize = 64;
const MAX_WORKERS: usize = 16;
const MAX_SUM: i128 = 10_000_000;
const MAX_HASH_BYTES: usize = 16 * 1024 * 1024;
const MAX_MS: i64 = 60_000;

/// 0 pending/timeout, 1 fulfilled, 2 cancelled, 3 rejected; negative errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskResult {
    pub status: i64,
    pub value: i64,
}
impl TaskResult {
    const fn status(status: i64) -> Self {
        Self { status, value: 0 }
    }
    const fn done(value: i64) -> Self {
        Self { status: 1, value }
    }
    const fn rejected(code: i64) -> Self {
        Self {
            status: 3,
            value: code,
        }
    }
}

struct Entry {
    state: watch::Sender<TaskResult>,
    promise: bool,
    worker: Option<AbortHandle>,
}
struct Registry {
    entries: BTreeMap<i64, Entry>,
    active: BTreeSet<i64>,
    next: i64,
    worker_limit: usize,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            active: BTreeSet::new(),
            next: 0,
            worker_limit: 8,
        }
    }
}
#[derive(Default)]
struct Shared {
    registry: Mutex<Registry>,
    changed: Condvar,
}
fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(Shared::default)
}
fn lock() -> MutexGuard<'static, Registry> {
    shared().registry.lock().unwrap_or_else(|e| e.into_inner())
}
fn runtime() -> Option<&'static Runtime> {
    // A single dedicated background runtime makes the portable blocking
    // wait API work from synchronous Rust callers as well as Tokio code.
    // Await uses watch receivers on the caller's executor, without blocking.
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mikasa-task")
            .enable_time()
            .build()
            .ok()
    })
    .as_ref()
}
fn duration(ms: i64) -> Option<Duration> {
    (0..=MAX_MS)
        .contains(&ms)
        .then(|| Duration::from_millis(ms as u64))
}
fn invalid(handle: i64) -> i64 {
    if handle < 0 {
        handle
    } else {
        BAD_HANDLE
    }
}
fn get(reg: &Registry, handle: i64) -> TaskResult {
    reg.entries
        .get(&handle)
        .map(|e| *e.state.borrow())
        .unwrap_or_else(|| TaskResult::status(invalid(handle)))
}
fn set(reg: &Registry, handle: i64, outcome: TaskResult) -> i64 {
    let Some(entry) = reg.entries.get(&handle) else {
        return invalid(handle);
    };
    if entry.state.borrow().status != 0 {
        return 0;
    }
    entry.state.send_replace(outcome);
    shared().changed.notify_all();
    1
}
fn allocate(reg: &mut Registry, promise: bool) -> i64 {
    if reg.entries.len() >= MAX_HANDLES || (!promise && reg.active.len() >= reg.worker_limit) {
        return LIMIT;
    }
    let Some(id) = reg.next.checked_add(1) else {
        return LIMIT;
    };
    reg.next = id;
    let (state, _) = watch::channel(TaskResult::status(0));
    reg.entries.insert(
        id,
        Entry {
            state,
            promise,
            worker: None,
        },
    );
    if !promise {
        reg.active.insert(id);
    }
    id
}
struct WorkerGuard(i64);
impl Drop for WorkerGuard {
    fn drop(&mut self) {
        let mut reg = lock();
        // If a worker panics, it must not leave a pending handle forever.
        set(&reg, self.0, TaskResult::rejected(WORKER_FAILURE));
        reg.active.remove(&self.0);
        shared().changed.notify_all();
    }
}
fn start<F>(job: F) -> Task
where
    F: Future<Output = TaskResult> + Send + 'static,
{
    let Some(rt) = runtime() else {
        return Task {
            handle: WORKER_FAILURE,
        };
    };
    let mut reg = lock();
    let id = allocate(&mut reg, false);
    if id <= 0 {
        return Task { handle: id };
    }
    let guard = WorkerGuard(id);
    let worker = rt.spawn(async move {
        let _guard = guard;
        let result = job.await;
        set(&lock(), id, result);
    });
    reg.entries.get_mut(&id).unwrap().worker = Some(worker.abort_handle());
    Task { handle: id }
}
fn wait_until<T>(timeout: Duration, predicate: impl Fn(&Registry) -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + timeout;
    let mut reg = lock();
    loop {
        if let Some(value) = predicate(&reg) {
            return Some(value);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        reg = shared()
            .changed
            .wait_timeout(reg, remaining)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}
async fn wait_async(handle: i64, timeout_ms: i64) -> TaskResult {
    let Some(timeout) = duration(timeout_ms) else {
        return TaskResult::status(INVALID);
    };
    let mut receiver = {
        let reg = lock();
        match reg.entries.get(&handle) {
            Some(entry) => entry.state.subscribe(),
            None => return TaskResult::status(invalid(handle)),
        }
    };
    let initial = *receiver.borrow_and_update();
    if initial.status != 0 {
        return initial;
    }
    if timeout.is_zero() {
        return TaskResult::status(0);
    }
    match tokio::time::timeout(timeout, async {
        loop {
            if receiver.changed().await.is_err() {
                return TaskResult::status(BAD_HANDLE);
            }
            let value = *receiver.borrow_and_update();
            if value.status != 0 {
                return value;
            }
        }
    })
    .await
    {
        Ok(value) => value,
        Err(_) => TaskResult::status(0),
    }
}
fn many(handles: &[i64], timeout_ms: i64, race: bool) -> i64 {
    if handles.is_empty() || handles.len() > MAX_HANDLES {
        return INVALID;
    }
    let Some(timeout) = duration(timeout_ms) else {
        return INVALID;
    };
    wait_until(timeout, |reg| {
        // Validate every ID before choosing an outcome (also after waking).
        let mut first = None;
        let mut all = true;
        for (index, &handle) in handles.iter().enumerate() {
            let status = get(reg, handle).status;
            if status < 0 {
                return Some(status);
            }
            if status == 0 {
                all = false;
            } else if first.is_none() {
                first = Some(index as i64 + 1);
            }
        }
        if race {
            first
        } else {
            all.then_some(1)
        }
    })
    .unwrap_or(0)
}

fn pair(first: Task, second: Task, timeout_ms: i64, race: bool) -> i64 {
    many(&[first.handle, second.handle], timeout_ms, race)
}

/// A positive process-local number is a copyable alias, not ownership.
/// Explicit close invalidates all aliases; IDs are never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    pub handle: i64,
}
#[allow(non_snake_case)]
impl Task {
    pub fn sleep(ms: i64, value: i64) -> Self {
        let Some(delay) = duration(ms) else {
            return Self { handle: INVALID };
        };
        start(async move {
            tokio::time::sleep(delay).await;
            TaskResult::done(value)
        })
    }
    pub fn sum(first: i64, last: i64) -> Self {
        let count = i128::from(last) - i128::from(first) + 1;
        if !(1..=MAX_SUM).contains(&count) {
            return Self { handle: INVALID };
        }
        start(async move {
            let mut total = 0_i128;
            for offset in 0..count {
                if offset % 4096 == 0 {
                    tokio::task::yield_now().await;
                }
                total += i128::from(first) + offset;
            }
            i64::try_from(total).map_or(TaskResult::rejected(INVALID), TaskResult::done)
        })
    }
    /// Snapshot Rust bytes (or UTF-8 text); Astra's Buffer class is not
    /// currently available as a Rust-transpiled object.
    pub fn hash(data: impl AsRef<[u8]>) -> Self {
        let data = data.as_ref();
        if data.len() > MAX_HASH_BYTES {
            return Self { handle: INVALID };
        }
        let bytes = data.to_vec();
        start(async move {
            let mut hash = 0xcbf29ce484222325_u64;
            for (index, byte) in bytes.into_iter().enumerate() {
                if index % 4096 == 0 {
                    tokio::task::yield_now().await;
                }
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            TaskResult::done(hash as i64)
        })
    }
    pub fn race(first: Task, second: Task, timeout_ms: i64) -> i64 {
        pair(first, second, timeout_ms, true)
    }
    pub fn all(first: Task, second: Task, timeout_ms: i64) -> i64 {
        pair(first, second, timeout_ms, false)
    }
    pub fn race_many(handles: Vec<i64>, timeout_ms: i64) -> i64 {
        many(&handles, timeout_ms, true)
    }
    pub fn all_many(handles: Vec<i64>, timeout_ms: i64) -> i64 {
        many(&handles, timeout_ms, false)
    }
    pub fn id(&self) -> i64 {
        self.handle
    }
    pub fn set_worker_limit(limit: i64) -> i64 {
        if !(1..=MAX_WORKERS as i64).contains(&limit) {
            return INVALID;
        }
        let mut reg = lock();
        if reg.active.len() > limit as usize {
            return WRONG_STATE;
        }
        reg.worker_limit = limit as usize;
        1
    }
    pub fn active_workers() -> i64 {
        lock().active.len() as i64
    }
    pub fn worker_limit() -> i64 {
        lock().worker_limit as i64
    }
    pub fn live_count() -> i64 {
        lock().entries.len() as i64
    }
    pub fn status(&self) -> i64 {
        get(&lock(), self.handle).status
    }
    pub fn valid(&self) -> bool {
        self.status() >= 0
    }
    /// Synchronous portable wait. Prefer await or wait_async inside Tokio code.
    pub fn wait(&self, timeout_ms: i64) -> TaskResult {
        let Some(timeout) = duration(timeout_ms) else {
            return TaskResult::status(INVALID);
        };
        wait_until(timeout, |reg| {
            let value = get(reg, self.handle);
            (value.status != 0).then_some(value)
        })
        .unwrap_or(TaskResult::status(0))
    }
    pub async fn wait_async(&self, timeout_ms: i64) -> TaskResult {
        wait_async(self.handle, timeout_ms).await
    }
    pub fn cancel(&self) -> i64 {
        let reg = lock();
        let result = set(&reg, self.handle, TaskResult::status(2));
        if result == 1 {
            if let Some(worker) = reg
                .entries
                .get(&self.handle)
                .and_then(|entry| entry.worker.as_ref())
            {
                worker.abort();
            }
        }
        result
    }
    pub fn close(&self) -> i64 {
        let mut reg = lock();
        let Some(entry) = reg.entries.remove(&self.handle) else {
            return invalid(self.handle);
        };
        entry.state.send_replace(TaskResult::status(BAD_HANDLE));
        if let Some(worker) = entry.worker {
            worker.abort();
        }
        shared().changed.notify_all();
        // Always release active capacity before returning. A worker can only
        // execute a bounded CPU chunk or a Tokio timer until its next yield.
        while reg.active.contains(&self.handle) {
            reg = shared()
                .changed
                .wait(reg)
                .unwrap_or_else(|e| e.into_inner());
        }
        1
    }
}
impl IntoFuture for Task {
    type Output = TaskResult;
    type IntoFuture = Pin<Box<dyn Future<Output = TaskResult> + Send>>;
    fn into_future(self) -> Self::IntoFuture {
        Box::pin(wait_async(self.handle, MAX_MS))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Promise {
    pub handle: i64,
}
#[allow(non_snake_case)]
impl Promise {
    pub fn pending() -> Self {
        Self {
            handle: allocate(&mut lock(), true),
        }
    }
    pub fn task(&self) -> Task {
        Task {
            handle: self.handle,
        }
    }
    pub fn status(&self) -> i64 {
        self.task().status()
    }
    pub fn valid(&self) -> bool {
        self.task().valid()
    }
    pub fn wait(&self, timeout_ms: i64) -> TaskResult {
        self.task().wait(timeout_ms)
    }
    pub async fn wait_async(&self, timeout_ms: i64) -> TaskResult {
        self.task().wait_async(timeout_ms).await
    }
    pub fn resolve(&self, value: i64) -> i64 {
        self.settle(TaskResult::done(value))
    }
    pub fn reject(&self, code: i64) -> i64 {
        if code >= 0 {
            return INVALID;
        }
        self.settle(TaskResult::rejected(code))
    }
    fn settle(&self, outcome: TaskResult) -> i64 {
        let reg = lock();
        match reg.entries.get(&self.handle) {
            None => invalid(self.handle),
            Some(entry) if !entry.promise => WRONG_STATE,
            Some(_) => set(&reg, self.handle, outcome),
        }
    }
    pub fn cancel(&self) -> i64 {
        self.task().cancel()
    }
    pub fn close(&self) -> i64 {
        self.task().close()
    }
}
impl IntoFuture for Promise {
    type Output = TaskResult;
    type IntoFuture = <Task as IntoFuture>::IntoFuture;
    fn into_future(self) -> Self::IntoFuture {
        self.task().into_future()
    }
}
/// Portable blocking adapter. In an async function write await task instead.
pub fn await_task(task: Task) -> TaskResult {
    task.wait(MAX_MS)
}
