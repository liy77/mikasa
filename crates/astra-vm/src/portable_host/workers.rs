//! Run each named worker in its own interpreter or Cranelift store.
//! Only bounded atomic cells cross thread boundaries. A worker never sees
//! the parent's byte bank, VM heap, handles or raw host memory.
use super::{atomic_bank, Session};
use std::sync::{
    atomic::{AtomicBool, AtomicI64, Ordering},
    Arc, OnceLock,
};
use std::thread::JoinHandle;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Shared {
    pub(super) atoms: atomic_bank::Bank,
    pub(super) cells: OnceLock<Vec<AtomicI64>>,
    pub(super) start: OnceLock<Instant>,
    pub(super) values: std::sync::Mutex<std::collections::HashMap<i64, Vec<i64>>>,
    failed: AtomicBool,
}

pub(crate) type Runner = Arc<dyn Fn(Session) -> Result<i64, String> + Send + Sync>;
#[derive(Default)]
pub(super) struct Workers {
    pub(super) shared: Arc<Shared>,
    pub(super) runner: Option<Runner>,
    handles: Vec<Option<JoinHandle<Result<i64, String>>>>,
    id: usize,
    worker: i64,
    input: i64,
    pub(super) output: Option<i64>,
}

impl Workers {
    pub(super) fn active(&self) -> bool {
        !self.shared.failed.load(Ordering::Acquire)
    }
    pub(super) fn invoke(&mut self, op: i64, a: i64, b: i64) -> Result<i64, String> {
        match op {
            1633 => Ok((self.id + 1) as i64),
            1636 => {
                if self.handles.len() >= 64 {
                    return Err("sync: worker limit reached".into());
                }
                let run = self
                    .runner
                    .clone()
                    .ok_or("sync: no worker entry in this execution")?;
                let id = self.handles.len() + 1;
                let child = Session {
                    workers: Workers {
                        shared: self.shared.clone(),
                        id,
                        worker: a,
                        input: b,
                        runner: None,
                        handles: Vec::new(),
                        output: None,
                    },
                };
                let shared = self.shared.clone();
                let handle = std::thread::Builder::new()
                    .stack_size(8 * 1024 * 1024)
                    .spawn(move || {
                        let result =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(child)))
                                .unwrap_or_else(|_| Err("sync: worker panicked".into()));
                        if result.is_err() {
                            shared.failed.store(true, Ordering::Release)
                        }
                        result
                    })
                    .map_err(|e| e.to_string())?;
                self.handles.push(Some(handle));
                Ok(id as i64)
            }
            1637 => {
                let slot = usize::try_from(a)
                    .ok()
                    .and_then(|id| id.checked_sub(1))
                    .and_then(|id| self.handles.get_mut(id))
                    .and_then(Option::take)
                    .ok_or("sync: invalid or joined handle")?;
                slot.join().map_err(|_| "sync: worker failed")?
            }
            1638 => Ok(self.worker),
            1639 => Ok(self.input),
            1649 if self.id != 0 => {
                self.output = Some(a);
                Ok(0)
            }
            _ => Err("invalid sync worker operation".into()),
        }
    }
}
impl Drop for Workers {
    fn drop(&mut self) {
        if self.handles.iter().any(Option::is_some) {
            self.shared.failed.store(true, Ordering::Release);
            for h in self.handles.iter_mut().filter_map(Option::take) {
                let _ = h.join();
            }
        }
    }
}
