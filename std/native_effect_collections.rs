// Shared by Rust and the browser adapter. The caller supplies EffectPlan::run.
use std::collections::BTreeMap;
use std::sync::Mutex;
impl EffectPlan {
    pub fn ensuring(&self, cleanup: EffectPlan) -> EffectResult {
        let result = self.run();
        let done = cleanup.run();
        result.with_cleanup(if done.cleanup_status != 0 {
            done.cleanup_status
        } else {
            done.status
        })
    }
}
#[derive(Default)]
struct EffectRegistry {
    next: i64,
    lists: BTreeMap<i64, Vec<EffectPlan>>,
    batches: BTreeMap<i64, Vec<i64>>,
}
fn effect_registry() -> &'static Mutex<EffectRegistry> {
    static REGISTRY: OnceLock<Mutex<EffectRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(EffectRegistry::default()))
}
fn effect_id(reg: &mut EffectRegistry) -> Option<i64> {
    if reg.lists.len() + reg.batches.len() >= 64 {
        return None;
    }
    reg.next = reg.next.checked_add(1)?;
    Some(reg.next)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectList {
    pub handle: i64,
}
#[allow(non_snake_case)]
impl EffectList {
    pub fn create() -> Self {
        let Ok(mut r) = effect_registry().lock() else {
            return Self { handle: -9 };
        };
        let Some(id) = effect_id(&mut r) else {
            return Self { handle: -9 };
        };
        r.lists.insert(id, Vec::new());
        Self { handle: id }
    }
    pub fn valid(&self) -> bool {
        self.count() >= 0
    }
    pub fn count(&self) -> i64 {
        effect_registry()
            .lock()
            .ok()
            .and_then(|r| r.lists.get(&self.handle).map(|v| v.len() as i64))
            .unwrap_or(-2)
    }
    pub fn push(&self, plan: EffectPlan) -> i64 {
        let Ok(mut r) = effect_registry().lock() else {
            return -2;
        };
        let Some(v) = r.lists.get_mut(&self.handle) else {
            return -2;
        };
        if v.len() >= 64 {
            return -11;
        }
        v.push(plan);
        0
    }
    pub fn at(&self, index: i64) -> EffectPlan {
        effect_registry()
            .lock()
            .ok()
            .and_then(|r| {
                r.lists
                    .get(&self.handle)
                    .and_then(|v| usize::try_from(index).ok().and_then(|i| v.get(i).copied()))
            })
            .unwrap_or_else(|| Effect::die_plan(-3))
    }
    pub fn close(&self) -> i64 {
        effect_registry()
            .lock()
            .ok()
            .and_then(|mut r| r.lists.remove(&self.handle))
            .map_or(-2, |_| 0)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_snake_case)]
pub struct EffectBatch {
    pub status: i64,
    pub defect: i64,
    pub cleanup_status: i64,
    pub count: i64,
    pub handle: i64,
}
#[allow(non_snake_case)]
impl EffectBatch {
    pub fn ok(&self) -> bool {
        self.status == 0 && self.defect == 0 && self.cleanup_status == 0
    }
    pub fn value_at(&self, index: i64) -> EffectResult {
        if index < 0 || index >= self.count {
            return Effect::fail(-3);
        }
        effect_registry()
            .lock()
            .ok()
            .and_then(|r| {
                r.batches
                    .get(&self.handle)
                    .and_then(|v| v.get(index as usize).copied())
            })
            .map_or_else(|| Effect::fail(-2), Effect::succeed)
    }
    pub fn close(&self) -> i64 {
        effect_registry()
            .lock()
            .ok()
            .and_then(|mut r| r.batches.remove(&self.handle))
            .map_or(-2, |_| 0)
    }
}
#[allow(non_snake_case)]
impl Effect {
    pub fn all2(first: EffectPlan, second: EffectPlan) -> EffectPair {
        let a = first.run();
        if !a.ok() {
            return effect_pair(a, Self::succeed(0));
        }
        effect_pair(a, second.run())
    }
    pub fn all(list: EffectList) -> EffectBatch {
        let (plans, id) = {
            let Ok(mut r) = effect_registry().lock() else {
                return EffectBatch {
                    status: -9,
                    defect: 0,
                    cleanup_status: 0,
                    count: 0,
                    handle: -9,
                };
            };
            let Some(plans) = r.lists.get(&list.handle).cloned() else {
                return EffectBatch {
                    status: -2,
                    defect: 0,
                    cleanup_status: 0,
                    count: 0,
                    handle: -2,
                };
            };
            let Some(id) = effect_id(&mut r) else {
                return EffectBatch {
                    status: -9,
                    defect: 0,
                    cleanup_status: 0,
                    count: 0,
                    handle: -9,
                };
            };
            r.batches.insert(id, Vec::new());
            (plans, id)
        };
        let mut values = Vec::with_capacity(plans.len());
        let mut result = Effect::succeed(0);
        for plan in plans {
            result = plan.run();
            if !result.ok() {
                break;
            }
            values.push(result.value);
        }
        let count = values.len() as i64;
        if let Ok(mut r) = effect_registry().lock() {
            if let Some(output) = r.batches.get_mut(&id) {
                *output = values;
            } else {
                return EffectBatch {
                    status: -2,
                    defect: 0,
                    cleanup_status: 0,
                    count: 0,
                    handle: -2,
                };
            }
        } else {
            return EffectBatch {
                status: -2,
                defect: 0,
                cleanup_status: 0,
                count: 0,
                handle: -2,
            };
        }
        EffectBatch {
            status: result.status,
            defect: result.defect,
            cleanup_status: result.cleanup_status,
            count,
            handle: id,
        }
    }
}
