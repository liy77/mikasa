//! Scalar primitives used by the source VM and Cranelift. The AOT linker
//! maps the same operations directly to native instructions and OS calls.
use crate::native_time::TimeOp;
use crate::rust_only_concurrency::NativeAtomicOp;
use mikasa_syntax::program::{parse_program, ImportKind, Item, Program};
use std::sync::atomic::{AtomicI64, Ordering};
mod link;
mod workers;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
pub(crate) use workers::Runner;

#[path = "../../../std/atomic_bank.rs"]
mod atomic_bank;

pub(crate) const FIRST: i64 = 1600;
pub(crate) const LAST: i64 = 1655;

#[derive(Default)]
pub(crate) struct Session {
    workers: workers::Workers,
}
impl Session {
    pub(crate) fn register(&mut self, run: Runner) {
        self.workers.runner = Some(run)
    }
    pub(crate) fn output(&self) -> Result<i64, String> {
        self.workers
            .output
            .ok_or_else(|| "worker did not return a value".into())
    }

    pub(crate) fn call(&mut self, op: i64, [a, b, c, _]: [i64; 4]) -> Result<i64, String> {
        if !self.workers.active() && op != 1637 {
            return Err("sync: worker cancelled".into());
        }
        if let Some(code) = NativeAtomicOp::ALL.get((op - FIRST) as usize) {
            if !code.params().is_empty() && !(0..NativeAtomicOp::CELLS).contains(&a) {
                return Err("atomic index must be 0..63".into());
            }
            use NativeAtomicOp::*;
            let bank = &self.workers.shared.atoms;
            return Ok(match code {
                Load => bank.atomic_load(a),
                Store => {
                    bank.atomic_store(a, b);
                    0
                }
                Swap => bank.atomic_swap(a, b),
                FetchAdd => bank.atomic_fetch_add(a, b),
                FetchSub => bank.atomic_fetch_sub(a, b),
                CompareExchange => i64::from(bank.atomic_compare_exchange(a, b, c)),
                Fence => {
                    bank.atomic_fence();
                    0
                }
                LoadRelaxed => bank.atomic_load_relaxed(a),
                LoadAcquire => bank.atomic_load_acquire(a),
                StoreRelaxed => {
                    bank.atomic_store_relaxed(a, b);
                    0
                }
                StoreRelease => {
                    bank.atomic_store_release(a, b);
                    0
                }
                FetchAnd => bank.atomic_fetch_and(a, b),
                FetchOr => bank.atomic_fetch_or(a, b),
                FetchXor => bank.atomic_fetch_xor(a, b),
                FetchNand => bank.atomic_fetch_nand(a, b),
                FetchMin => bank.atomic_fetch_min(a, b),
                FetchMax => bank.atomic_fetch_max(a, b),
                CompareExchangeValue => bank.atomic_compare_exchange_value(a, b, c),
                FenceAcquire => {
                    bank.atomic_fence_acquire();
                    0
                }
                FenceRelease => {
                    bank.atomic_fence_release();
                    0
                }
                FenceAcqRel => {
                    bank.atomic_fence_acq_rel();
                    0
                }
            });
        }
        if let Some(code) = TimeOp::ALL.get((op - 1640) as usize) {
            use TimeOp::*;
            let n = || u64::try_from(a).map_err(|_| "negative time interval".to_string());
            let wall = || {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
            };
            let elapsed = || {
                self.workers
                    .shared
                    .start
                    .get_or_init(Instant::now)
                    .elapsed()
            };
            let value = match code {
                NowSecs => u128::from(wall().as_secs()),
                NowMs => wall().as_millis(),
                NowNanos => wall().as_nanos(),
                MonoMs => elapsed().as_millis(),
                MonoNanos => elapsed().as_nanos(),
                Nonnegative => u128::from(n()?),
                SleepMs | SleepSecs | SleepNanos => {
                    let duration = match code {
                        SleepMs => Duration::from_millis(n()?),
                        SleepSecs => Duration::from_secs(n()?),
                        _ => Duration::from_nanos(n()?),
                    };
                    if duration.as_nanos() > i64::MAX as u128 {
                        return Err("time overflow".into());
                    }
                    std::thread::sleep(duration);
                    0
                }
            };
            return i64::try_from(value).map_err(|_| "time overflow".to_owned());
        }
        match op {
            1650..=1654 => {
                if !(2964..3280).contains(&a) || (a - 2964) % 5 != 0 {
                    return Err("invalid shared value slot".into());
                }
                let mut values = self
                    .workers
                    .shared
                    .values
                    .lock()
                    .map_err(|_| "poisoned shared values")?;
                let value = values.entry(a).or_default();
                match op {
                    1650 => {
                        let n = usize::try_from(b)
                            .ok()
                            .filter(|n| *n <= 65536)
                            .ok_or("shared value exceeds 65536 elements")?;
                        *value = vec![0; n];
                        Ok(0)
                    }
                    1651 => {
                        *value
                            .get_mut(b as usize)
                            .ok_or("shared value index out of bounds")? = c;
                        Ok(0)
                    }
                    1652 => Ok(value.len() as i64),
                    1653 => value
                        .get(b as usize)
                        .copied()
                        .ok_or_else(|| "shared value index out of bounds".into()),
                    _ => {
                        values.remove(&a);
                        Ok(0)
                    }
                }
            }
            1630..=1632 | 1655 => {
                let cell = self
                    .workers
                    .shared
                    .cells
                    .get_or_init(|| (0..3280).map(|_| AtomicI64::new(0)).collect())
                    .get(a as usize)
                    .ok_or("invalid synchronization cell")?;
                Ok(match op {
                    1630 => cell.load(Ordering::SeqCst),
                    1655 => {
                        self.workers.shared.wait(cell, b);
                        0
                    }
                    1631 => {
                        cell.store(b, Ordering::SeqCst);
                        self.workers.shared.written();
                        0
                    }
                    _ => {
                        let done = cell
                            .compare_exchange(b, c, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok();
                        if done {
                            self.workers.shared.written();
                        }
                        i64::from(done)
                    }
                })
            }
            1633 | 1636..=1639 | 1649 => self.workers.invoke(op, a, b),
            1634 => {
                std::thread::yield_now();
                Ok(0)
            }
            _ => Err("invalid synchronization operation".into()),
        }
    }
}

// Only named imports are translated. Generic Rust types never become
// scalar operations, and no program shares state with a subsequent run.
pub(crate) fn link(program: &mut Program, jit: bool) -> Result<(), String> {
    use crate::native_ir::Scalar;
    let mut source = String::new();
    let mut seen = std::collections::HashSet::new();
    let mut sync = false;

    for item in &program.items {
        let Item::Import {
            path,
            kind: ImportKind::Items(names),
            ..
        } = item
        else {
            continue;
        };
        let module = path.trim_matches(['\'', '"']);
        if module == "atomic" {
            for name in names {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let Some((i, op)) = NativeAtomicOp::ALL
                    .iter()
                    .enumerate()
                    .find(|(_, op)| op.export() == name)
                else {
                    return Err(crate::rust_only_concurrency::diagnostic(module));
                };
                let mut params = Vec::new();
                let mut args = ["0"; 4];
                for (slot, p) in op.params().iter().enumerate() {
                    params.push(format!("{p}: int"));
                    args[slot] = p;
                }
                let call = format!("native_service({}, {})", FIRST + i as i64, args.join(","));
                let (ty, statement) = match op.signature().1 {
                    Scalar::Unit => ("void", format!("_ignored = {call}")),
                    Scalar::Bool => ("bool", format!("return {call} != 0")),
                    _ => ("int", format!("return {call}")),
                };
                source.push_str(&format!(
                    "func {ty} {name}({}) {{ {statement} }}\n",
                    params.join(",")
                ));
            }
        } else if module == "sync" {
            sync = true;
        }
    }
    if sync {
        link::link(program, &mut source)?;
    }
    program.items.retain(|item|!matches!(item,Item::Import{path,kind:ImportKind::Items(_),..} if matches!(path.trim_matches(['\'','"']),"sync"|"atomic")));
    if !source.is_empty() {
        let mut code = parse_program(&source);
        if !code.errors.is_empty() {
            return Err(format!(
                "bundled synchronization functions: {:?}",
                code.errors
            ));
        }
        program.items.append(&mut code.items);
    }
    crate::native_cli::time::link_host(program, jit)?;
    Ok(())
}
