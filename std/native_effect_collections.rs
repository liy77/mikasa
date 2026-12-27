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

fn effect_cleanup_status(done: EffectResult) -> i64 {
    if done.cleanup_status == 0 {
        done.status
    } else {
        done.cleanup_status
    }
}
impl Effect {
    pub fn map(plan: EffectPlan, op: i64, value: i64) -> EffectResult {
        let a = plan.run();
        a.map(op, value)
    }
    pub fn map_error(plan: EffectPlan, value: i64) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover {
            return Effect::fail(value);
        }
        a
    }
    pub fn map_both(plan: EffectPlan, op: i64, value: i64, code: i64) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover {
            return Effect::fail(code);
        }
        a.map(op, value)
    }
    pub fn as_value(plan: EffectPlan, value: i64) -> EffectResult {
        let a = plan.run();
        a.as_value(value)
    }
    pub fn as_void(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        a.as_value(0)
    }
    pub fn and_then(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.ok() {
            return next.run();
        }
        a
    }
    pub fn tap(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        a.tap(next.run())
    }
    pub fn tap_error(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if !recover {
            return a;
        }
        let b = next.run();
        if !b.ok() {
            return b;
        }
        a
    }
    pub fn tap_defect(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if !a.is_defect() {
            return a;
        }
        let b = next.run();
        if !b.ok() {
            return b;
        }
        a
    }
    pub fn tap_cause(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.ok() || a.cleanup_status != 0 {
            return a;
        }
        let b = next.run();
        if !b.ok() {
            return b;
        }
        a
    }
    pub fn flip(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover {
            return Effect::succeed(a.status);
        }
        if a.ok() {
            return Effect::fail(a.value);
        }
        a
    }
    pub fn ignore(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover || a.ok() {
            return Effect::succeed(0);
        }
        a
    }
    pub fn ignore_cause(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.cleanup_status != 0 {
            return a;
        }
        Effect::succeed(0)
    }
    pub fn or_die(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover {
            return Effect::die(a.status);
        }
        a
    }
    pub fn or_else_succeed(plan: EffectPlan, value: i64) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover {
            return Effect::succeed(value);
        }
        a
    }
    pub fn catch_if(plan: EffectPlan, code: i64, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover && a.status == code {
            return next.run();
        }
        a
    }
    pub fn catch_defect(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.is_defect() && a.cleanup_status == 0 {
            return next.run();
        }
        a
    }
    pub fn catch_cause(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if !a.ok() && a.cleanup_status == 0 {
            return next.run();
        }
        a
    }
    pub fn match_effect(plan: EffectPlan, next: EffectPlan, other: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover {
            return next.run();
        }
        if a.ok() {
            return other.run();
        }
        a
    }
    pub fn match_cause_effect(
        plan: EffectPlan,
        next: EffectPlan,
        other: EffectPlan,
    ) -> EffectResult {
        let a = plan.run();
        if a.cleanup_status != 0 {
            return a;
        }
        if !a.ok() {
            return next.run();
        }
        other.run()
    }
    pub fn filter_or_fail(plan: EffectPlan, value: i64, code: i64) -> EffectResult {
        let a = plan.run();
        if a.ok() && a.value < value {
            return Effect::fail(code);
        }
        a
    }
    pub fn filter_or_else(plan: EffectPlan, value: i64, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.ok() && a.value < value {
            return next.run();
        }
        a
    }
    pub fn zip_with(plan: EffectPlan, next: EffectPlan, op: i64) -> EffectResult {
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        let b = next.run();
        if !b.ok() {
            return b;
        }
        a.map(op, b.value)
    }
    pub fn is_success(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.is_defect() || a.cleanup_status != 0 {
            return a;
        }
        if a.ok() {
            return Effect::succeed(1);
        }
        Effect::succeed(0)
    }
    pub fn is_failure(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if a.is_defect() || a.cleanup_status != 0 {
            return a;
        }
        if recover {
            return Effect::succeed(1);
        }
        Effect::succeed(0)
    }
    pub fn on_error(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.ok() {
            return a;
        }
        a.with_cleanup(effect_cleanup_status(next.run()))
    }
    pub fn on_error_if(plan: EffectPlan, code: i64, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if !recover || a.status != code {
            return a;
        }
        a.with_cleanup(effect_cleanup_status(next.run()))
    }
    pub fn on_exit(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        a.with_cleanup(effect_cleanup_status(next.run()))
    }
    pub fn on_exit_if(plan: EffectPlan, code: i64, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.status != code {
            return a;
        }
        a.with_cleanup(effect_cleanup_status(next.run()))
    }
    pub fn on_interrupt(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if !recover || a.status != -10 {
            return a;
        }
        a.with_cleanup(effect_cleanup_status(next.run()))
    }
    pub fn ensuring(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        plan.ensuring(next)
    }
    pub fn acquire_use_release(
        plan: EffectPlan,
        next: EffectPlan,
        other: EffectPlan,
    ) -> EffectResult {
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        next.ensuring(other)
    }
    pub fn when(plan: EffectPlan, code: i64) -> EffectResult {
        if code == 0 {
            return Effect::succeed(0);
        }
        plan.run()
    }
    pub fn from_option(code: i64, value: i64, missing: i64) -> EffectResult {
        if code != 0 {
            return Effect::succeed(value);
        }
        Effect::fail(missing)
    }
    pub fn from_result(code: i64, value: i64) -> EffectResult {
        Effect::from_status(code, value)
    }
    pub fn replicate_effect(plan: EffectPlan, times: i64) -> EffectResult {
        if !(0..=64).contains(&times) {
            return Effect::fail(-3);
        }
        for _ in 0..times {
            let part = plan.run();
            if !part.ok() {
                return part;
            }
        }
        Effect::succeed(times)
    }
    pub fn while_loop(plan: EffectPlan, times: i64, op: i64, value: i64) -> EffectResult {
        if !(0..=64).contains(&times) {
            return Effect::fail(-3);
        }
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        let mut current = a.value;
        for _ in 0..times {
            let part = effect_compute(op, current, value);
            if !part.ok() {
                return part;
            }
            current = part.value;
        }
        Effect::succeed(current)
    }
    pub fn run_sync(plan: EffectPlan) -> EffectResult {
        plan.run_pure()
    }
    pub fn first_success_of(plan: EffectPlan, next: EffectPlan, other: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if !recover {
            return a;
        }
        let b = next.run();
        if b.is_failure() && b.cleanup_status == 0 {
            return other.run();
        }
        b
    }
    pub fn reduce(plan: EffectPlan, left: i64, right: i64, op: i64) -> EffectResult {
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        let b = a.map(op, left);
        b.map(op, right)
    }
    pub fn find_first(left: i64, right: i64, value: i64) -> EffectResult {
        if left >= value {
            return Effect::succeed(left);
        }
        if right >= value {
            return Effect::succeed(right);
        }
        Effect::fail(-1)
    }
    pub fn filter_map(plan: EffectPlan, value: i64, op: i64, code: i64) -> EffectResult {
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        if a.value < code {
            return Effect::fail(-1);
        }
        a.map(op, value)
    }
    pub fn filter_map_or_else(
        plan: EffectPlan,
        value: i64,
        op: i64,
        code: i64,
        next: EffectPlan,
    ) -> EffectResult {
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        if a.value < code {
            return next.run();
        }
        a.map(op, value)
    }
    pub fn filter_map_or_fail(
        plan: EffectPlan,
        value: i64,
        op: i64,
        code: i64,
        missing: i64,
    ) -> EffectResult {
        let a = plan.run();
        if !a.ok() {
            return a;
        }
        if a.value < code {
            return Effect::fail(missing);
        }
        a.map(op, value)
    }
    pub fn catch_cause_if(plan: EffectPlan, code: i64, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        if !a.ok() && a.status == code && a.cleanup_status == 0 {
            return next.run();
        }
        a
    }
    pub fn interrupt() -> EffectResult {
        Effect::fail(-10)
    }
    pub fn tap_error_tag(plan: EffectPlan, code: i64, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if !recover || a.status != code {
            return a;
        }
        let b = next.run();
        if b.ok() {
            return a;
        }
        b
    }
    pub fn catch_tag(plan: EffectPlan, code: i64, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover && a.status == code {
            return next.run();
        }
        a
    }
    pub fn catch_tags(
        plan: EffectPlan,
        code: i64,
        left: i64,
        next: EffectPlan,
        other: EffectPlan,
    ) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if !recover {
            return a;
        }
        if a.status == code {
            return next.run();
        }
        if a.status == left {
            return other.run();
        }
        a
    }
    pub fn or_else(plan: EffectPlan, next: EffectPlan) -> EffectResult {
        let a = plan.run();
        let recover = a.is_failure() && a.cleanup_status == 0;
        if recover {
            return next.run();
        }
        a
    }
    pub fn exit(plan: EffectPlan) -> EffectResult {
        plan.run()
    }
    pub fn sandbox(plan: EffectPlan) -> EffectResult {
        let a = plan.run();
        if a.is_defect() && a.cleanup_status == 0 {
            return Effect::fail(a.defect);
        }
        a
    }
}
