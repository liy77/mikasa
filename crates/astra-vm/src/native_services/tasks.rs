//! Real asynchronous host tasks. Bank offsets never cross a worker boundary.
//!
//! The registry and the worker's terminal-state transition share one mutex.
//! Waiting for one or many tasks uses a condition variable and an absolute
//! monotonic deadline (no polling, lost wakeup or per-task timeout multiplication).
//! Jobs run on a pool of reused threads. A job never queues behind another:
//! admission guarantees a free thread, and a finished job frees its place in
//! the same critical section that publishes its outcome.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ops::Range,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const INVALID: i64 = -3;
const BAD_HANDLE: i64 = -2;
const LIMIT: i64 = -11;
const WRONG_STATE: i64 = -7;
const WORKER_FAILURE: i64 = -1;
const MAX_HANDLES: usize = 64;
const MAX_WORKERS: usize = 16;
const MAX_SUM_ITEMS: i128 = 10_000_000;
const MAX_MS: i64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Pending,
    Complete(i64),
    Cancelled,
    Rejected(i64),
}
impl Outcome {
    fn status(self) -> i64 {
        match self {
            Self::Pending => 0,
            Self::Complete(_) => 1,
            Self::Cancelled => 2,
            Self::Rejected(_) => 3,
        }
    }
    fn terminal(self) -> bool {
        self != Self::Pending
    }
}

#[derive(Default)]
struct Registry {
    states: BTreeMap<i64, Outcome>,
    /// Jobs that hold a worker.
    busy: BTreeSet<i64>,
    queue: VecDeque<(i64, Job)>,
    closed: bool,
}
impl std::ops::Deref for Registry {
    type Target = BTreeMap<i64, Outcome>;
    fn deref(&self) -> &Self::Target {
        &self.states
    }
}
impl std::ops::DerefMut for Registry {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.states
    }
}

#[derive(Default)]
struct Shared {
    states: Mutex<Registry>,
    changed: Condvar,
    queued: Condvar,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.states.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Body of one pooled thread.
    fn serve(&self) {
        let mut registry = self.lock();
        loop {
            if let Some((id, job)) = registry.queue.pop_front() {
                drop(registry);
                // A panic is a terminal error, not a permanently pending future.
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.run(id, self)))
                        .unwrap_or(Some(Outcome::Rejected(WORKER_FAILURE)));
                registry = self.lock();
                registry.busy.remove(&id);
                if let (Some(outcome), Some(state)) = (result, registry.states.get_mut(&id)) {
                    if *state == Outcome::Pending {
                        *state = outcome;
                    }
                }
                self.changed.notify_all();
            } else if registry.closed {
                return;
            } else {
                registry = self
                    .queued
                    .wait(registry)
                    .unwrap_or_else(|e| e.into_inner());
            }
        }
    }
    fn finish(&self, handle: i64, outcome: Outcome) -> bool {
        let mut states = self.lock();
        if states.get(&handle) != Some(&Outcome::Pending) {
            return false;
        }
        states.insert(handle, outcome);
        self.changed.notify_all();
        true
    }
    fn running(&self, handle: i64) -> bool {
        self.lock().get(&handle) == Some(&Outcome::Pending)
    }
    fn wait_until<T>(
        &self,
        timeout: Duration,
        predicate: impl Fn(&BTreeMap<i64, Outcome>) -> Option<T>,
    ) -> Option<T> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.lock();
        loop {
            if let Some(value) = predicate(&guard) {
                return Some(value);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            guard = self
                .changed
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

enum Job {
    Sleep(Duration, i64),
    Sum(i64, i64),
    Hash(Vec<u8>),
    /// Settles a promise after a delay.
    Settle(i64, Duration, Outcome),
}
impl Job {
    fn run(self, id: i64, shared: &Shared) -> Option<Outcome> {
        match self {
            Self::Sleep(duration, value) => {
                // A cancellation or close wakes the actual sleeping worker.
                if shared
                    .wait_until(duration, |states| {
                        (states.get(&id) != Some(&Outcome::Pending)).then_some(())
                    })
                    .is_some()
                {
                    return None;
                }
                Some(Outcome::Complete(value))
            }
            Self::Settle(target, duration, outcome) => {
                if shared
                    .wait_until(duration, |states| {
                        (states.get(&id) != Some(&Outcome::Pending)).then_some(())
                    })
                    .is_some()
                {
                    return None;
                }
                let mut states = shared.lock();
                let settled = match states.get_mut(&target) {
                    None => BAD_HANDLE,
                    Some(state) if *state == Outcome::Pending => {
                        *state = outcome;
                        1
                    }
                    Some(_) => 0,
                };
                shared.changed.notify_all();
                Some(Outcome::Complete(settled))
            }
            Self::Sum(first, last) => {
                let count = i128::from(last) - i128::from(first) + 1;
                let mut total = 0_i128;
                let mut offset = 0;
                while offset < count {
                    if !shared.running(id) {
                        return None;
                    }
                    let end = (offset + 4096).min(count);
                    for step in offset..end {
                        total += i128::from(first) + step;
                    }
                    offset = end;
                }
                Some(i64::try_from(total).map_or(Outcome::Rejected(INVALID), Outcome::Complete))
            }
            Self::Hash(bytes) => {
                let mut hash = 0xcbf29ce484222325_u64;
                for chunk in bytes.chunks(4096) {
                    if !shared.running(id) {
                        return None;
                    }
                    for &byte in chunk {
                        hash ^= u64::from(byte);
                        hash = hash.wrapping_mul(0x100000001b3);
                    }
                }
                Some(Outcome::Complete(hash as i64))
            }
        }
    }
}

pub(crate) struct TaskState {
    shared: Arc<Shared>,
    /// Whether each open handle is a promise.
    handles: BTreeMap<i64, bool>,
    workers: Vec<JoinHandle<()>>,
    next: i64,
    worker_limit: usize,
}
impl Default for TaskState {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared::default()),
            handles: BTreeMap::new(),
            workers: Vec::new(),
            next: 0,
            worker_limit: 8,
        }
    }
}
impl Drop for TaskState {
    fn drop(&mut self) {
        // Cancel ALL before joining any; teardown never waits out a long timer.
        {
            let mut states = self.shared.lock();
            for outcome in states.values_mut() {
                if *outcome == Outcome::Pending {
                    *outcome = Outcome::Cancelled;
                }
            }
            states.closed = true;
            self.shared.changed.notify_all();
            self.shared.queued.notify_all();
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn duration(ms: i64) -> Option<Duration> {
    (0..=MAX_MS)
        .contains(&ms)
        .then(|| Duration::from_millis(ms as u64))
}
fn range(bank: &[u8], offset: i64, count: i64) -> Result<Range<usize>, String> {
    let start = usize::try_from(offset).map_err(|_| "negative task bank offset")?;
    let count = usize::try_from(count).map_err(|_| "negative task bank length")?;
    let end = start
        .checked_add(count)
        .filter(|&end| end <= bank.len())
        .ok_or("task bank range out of bounds")?;
    Ok(start..end)
}
fn ids(bank: &[u8], offset: i64, count: i64) -> Result<Vec<i64>, String> {
    let bytes = range(bank, offset, count * 8)?;
    Ok(bank[bytes]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| i64::from_le_bytes(*b))
        .collect())
}

impl TaskState {
    fn active_workers(&self) -> usize {
        self.shared.lock().busy.len()
    }
    fn create(&mut self, job: Option<Job>) -> i64 {
        let active = self.active_workers();
        if self.handles.len() >= MAX_HANDLES || job.is_some() && active >= self.worker_limit {
            return LIMIT;
        }
        let Some(id) = self.next.checked_add(1) else {
            return LIMIT;
        };
        self.next = id;
        // Only this thread admits jobs, so `active` cannot have grown.
        if job.is_some() && active == self.workers.len() {
            let shared = self.shared.clone();
            match thread::Builder::new()
                .name(format!("astra-task-{}", self.workers.len()))
                .stack_size(256 * 1024)
                .spawn(move || shared.serve())
            {
                Ok(worker) => self.workers.push(worker),
                Err(_) => return WORKER_FAILURE,
            }
        }
        let promise = job.is_none();
        let mut registry = self.shared.lock();
        registry.insert(id, Outcome::Pending);
        if let Some(job) = job {
            registry.busy.insert(id);
            registry.queue.push_back((id, job));
            self.shared.queued.notify_one();
        }
        drop(registry);
        self.handles.insert(id, promise);
        id
    }
    fn state(&self, handle: i64) -> Option<Outcome> {
        self.shared.lock().get(&handle).copied()
    }
    fn settle(&self, handle: i64, value: Outcome) -> i64 {
        match self.handles.get(&handle) {
            None => BAD_HANDLE,
            Some(false) => WRONG_STATE,
            Some(_) => i64::from(self.shared.finish(handle, value)),
        }
    }
    fn close(&mut self, handle: i64) -> i64 {
        if self.handles.remove(&handle).is_none() {
            return BAD_HANDLE;
        }
        self.shared.finish(handle, Outcome::Cancelled);
        let mut registry = self.shared.lock();
        while registry.busy.contains(&handle) {
            registry = self
                .shared
                .changed
                .wait(registry)
                .unwrap_or_else(|e| e.into_inner());
        }
        registry.remove(&handle);
        1
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        [a, b, c, d]: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        // Unused scalar slots must be zero. Reject before any state change.
        let unused = match op {
            960 | 961 | 962 | 970 | 975 => [c, d, 0],
            963 | 965 | 966 | 971 => [b, c, d],
            964 | 967 | 968 => [d, 0, 0],
            976 => [0; 3],
            969 | 972 | 973 | 974 => [a, b, c],
            _ => return Err("native tasks: unknown operation".into()),
        };
        if unused != [0; 3] || matches!(op, 969 | 972 | 973 | 974) && d != 0 {
            return Ok(INVALID);
        }
        let result = match op {
            960 => {
                let Some(delay) = duration(a) else {
                    return Ok(INVALID);
                };
                self.create(Some(Job::Sleep(delay, b)))
            }
            961 => {
                let count = i128::from(b) - i128::from(a) + 1;
                if !(1..=MAX_SUM_ITEMS).contains(&count) {
                    return Ok(INVALID);
                }
                self.create(Some(Job::Sum(a, b)))
            }
            962 => {
                let r = range(bank, a, b)?;
                self.create(Some(Job::Hash(bank[r].to_vec())))
            }
            963 => self.state(a).map_or(BAD_HANDLE, Outcome::status),
            964 => {
                let Some(timeout) = duration(b) else {
                    return Ok(INVALID);
                };
                let output = range(bank, c, 8)?;
                if !self.handles.contains_key(&a) {
                    return Ok(BAD_HANDLE);
                }
                let outcome = self
                    .shared
                    .wait_until(timeout, |states| {
                        states.get(&a).copied().filter(|state| state.terminal())
                    })
                    .unwrap_or(Outcome::Pending);
                if let Outcome::Complete(value) | Outcome::Rejected(value) = outcome {
                    bank[output].copy_from_slice(&value.to_le_bytes());
                }
                outcome.status()
            }
            965 => {
                if !self.handles.contains_key(&a) {
                    return Ok(BAD_HANDLE);
                }
                i64::from(self.shared.finish(a, Outcome::Cancelled))
            }
            966 => self.close(a),
            967 | 968 => {
                let Some(timeout) = duration(c) else {
                    return Ok(INVALID);
                };
                if !(1..=MAX_HANDLES as i64).contains(&b) {
                    return Ok(INVALID);
                }
                let handles = ids(bank, a, b)?;
                if handles.iter().any(|id| !self.handles.contains_key(id)) {
                    return Ok(BAD_HANDLE);
                }
                self.shared
                    .wait_until(timeout, |states| {
                        if op == 967 {
                            handles
                                .iter()
                                .position(|id| states.get(id).is_some_and(|state| state.terminal()))
                                .map(|index| index as i64 + 1)
                        } else {
                            handles
                                .iter()
                                .all(|id| states.get(id).is_some_and(|state| state.terminal()))
                                .then_some(1)
                        }
                    })
                    .unwrap_or(0)
            }
            969 => self.create(None),
            970 => self.settle(a, Outcome::Complete(b)),
            971 => {
                let Ok(limit) = usize::try_from(a) else {
                    return Ok(INVALID);
                };
                if !(1..=MAX_WORKERS).contains(&limit) {
                    return Ok(INVALID);
                }
                if self.active_workers() > limit {
                    return Ok(WRONG_STATE);
                }
                self.worker_limit = limit;
                1
            }
            972 => self.active_workers() as i64,
            973 => self.worker_limit as i64,
            974 => self.handles.len() as i64,
            975 => {
                if b >= 0 {
                    return Ok(INVALID);
                }
                self.settle(a, Outcome::Rejected(b))
            }
            976 => {
                let Some(delay) = duration(b) else {
                    return Ok(INVALID);
                };
                let outcome = match d {
                    0 => Outcome::Complete(c),
                    1 if c < 0 => Outcome::Rejected(c),
                    _ => return Ok(INVALID),
                };
                match self.handles.get(&a) {
                    None => BAD_HANDLE,
                    Some(false) => WRONG_STATE,
                    Some(_) => self.create(Some(Job::Settle(a, delay, outcome))),
                }
            }
            _ => unreachable!(),
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_cancellation_and_boundaries() {
        let mut state = TaskState::default();
        let mut bank = vec![0; 1 << 20];
        let mut call = |op, args| state.invoke(op, args, &mut bank).unwrap();
        assert_eq!(call(971, [2, 0, 0, 0]), 1);
        let a = call(960, [10_000, 1, 0, 0]);
        let b = call(960, [10_000, 2, 0, 0]);
        assert_eq!(call(972, [0; 4]), 2);
        assert_eq!(call(960, [1000, 0, 0, 0]), LIMIT);
        assert_eq!(call(971, [1, 0, 0, 0]), WRONG_STATE);
        let start = Instant::now();
        assert_eq!(call(965, [a, 0, 0, 0]), 1);
        assert_eq!(call(964, [a, 100, 0, 0]), 2);
        assert_eq!(call(966, [a, 0, 0, 0]), 1);
        assert_eq!(call(966, [b, 0, 0, 0]), 1);
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(call(972, [0; 4]), 0);
        assert_eq!(call(963, [a, 0, 0, 0]), BAD_HANDLE);
        assert_eq!(call(960, [-1, 0, 0, 0]), INVALID);
        assert_eq!(call(961, [i64::MIN, i64::MAX, 0, 0]), INVALID);
        assert_eq!(call(969, [0, 0, 0, 1]), INVALID);
        for _ in 0..MAX_HANDLES {
            assert!(call(969, [0; 4]) > 0);
        }
        assert_eq!(call(969, [0; 4]), LIMIT);
    }

    #[test]
    fn finished_jobs_free_and_reuse_their_worker() {
        let mut bank = vec![0; 64];
        let mut state = TaskState::default();
        assert_eq!(state.invoke(971, [1, 0, 0, 0], &mut bank).unwrap(), 1);
        let mut open = Vec::new();
        for round in 0..200 {
            let id = state.invoke(961, [1, 100, 0, 0], &mut bank).unwrap();
            assert!(id > 0, "round {round}: {id}");
            assert_eq!(state.invoke(964, [id, 5000, 0, 0], &mut bank).unwrap(), 1);
            assert_eq!(state.active_workers(), 0);
            open.push(id);
            if open.len() == 8 {
                for id in open.drain(..) {
                    assert_eq!(state.invoke(966, [id, 0, 0, 0], &mut bank).unwrap(), 1);
                }
            }
        }
        assert_eq!(state.workers.len(), 1);
    }

    #[test]
    fn teardown_interrupts_pending_timer_threads_and_promises() {
        let mut bank = vec![0; 1 << 20];
        let mut state = TaskState::default();
        let first = state.invoke(960, [60_000, 1, 0, 0], &mut bank).unwrap();
        let second = state.invoke(960, [60_000, 2, 0, 0], &mut bank).unwrap();
        assert!(first > 0 && second > 0);
        assert!(state.invoke(969, [0; 4], &mut bank).unwrap() > 0);
        assert_eq!(state.active_workers(), 2);
        let start = Instant::now();
        drop(state);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn promises_select_all_and_worker_snapshot() {
        let mut state = TaskState::default();
        let mut bank = vec![0; 1 << 20];
        let a = state.invoke(969, [0; 4], &mut bank).unwrap();
        let b = state.invoke(969, [0; 4], &mut bank).unwrap();
        bank[..8].copy_from_slice(&a.to_le_bytes());
        bank[8..16].copy_from_slice(&b.to_le_bytes());
        assert_eq!(state.invoke(967, [0, 2, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(state.invoke(970, [b, 42, 0, 0], &mut bank).unwrap(), 1);
        assert_eq!(state.invoke(970, [b, 99, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(state.invoke(967, [0, 2, 0, 0], &mut bank).unwrap(), 2);
        assert_eq!(state.invoke(968, [0, 2, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(state.invoke(975, [a, -99, 0, 0], &mut bank).unwrap(), 1);
        assert_eq!(state.invoke(968, [0, 2, 0, 0], &mut bank).unwrap(), 1);
        assert_eq!(state.invoke(964, [a, 0, 16, 0], &mut bank).unwrap(), 3);
        assert_eq!(i64::from_le_bytes(bank[16..24].try_into().unwrap()), -99);
        bank[32..35].copy_from_slice(b"abc");
        let hash = state.invoke(962, [32, 3, 0, 0], &mut bank).unwrap();
        bank[32..35].fill(0);
        assert_eq!(
            state.invoke(964, [hash, 1000, 16, 0], &mut bank).unwrap(),
            1
        );
        assert_eq!(
            u64::from_le_bytes(bank[16..24].try_into().unwrap()),
            0xe71fa2190541574b
        );
        assert!(state
            .invoke(964, [hash, 1000, (1 << 20) - 4, 0], &mut bank)
            .is_err());
        let sum = state.invoke(961, [1, 100, 0, 0], &mut bank).unwrap();
        assert_eq!(state.invoke(964, [sum, 1000, 16, 0], &mut bank).unwrap(), 1);
        assert_eq!(i64::from_le_bytes(bank[16..24].try_into().unwrap()), 5050);
    }
}
