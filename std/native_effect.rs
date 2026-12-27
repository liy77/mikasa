use std::sync::OnceLock;
use std::time::Instant;
pub fn effect_now() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .min(i64::MAX as u128 - 60000) as i64
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_snake_case)]
pub struct EffectResult {
    pub status: i64,
    pub value: i64,
    pub cleanup_status: i64,
    pub defect: i64,
}
#[allow(non_snake_case)]
impl EffectResult {
    pub fn ok(&self) -> bool {
        self.status == 0 && self.cleanup_status == 0 && self.defect == 0
    }
    pub fn is_defect(&self) -> bool {
        self.defect != 0
    }
    pub fn is_failure(&self) -> bool {
        self.status != 0 && self.defect == 0
    }
    pub fn and_then(&self, next: Self) -> Self {
        if self.ok() {
            next
        } else {
            *self
        }
    }
    pub fn flat_map(&self, next: Self) -> Self {
        self.and_then(next)
    }
    pub fn tap(&self, next: Self) -> Self {
        if !self.ok() {
            *self
        } else if !next.ok() {
            next
        } else {
            *self
        }
    }
    pub fn recover(&self, fallback: Self) -> Self {
        if self.is_failure() && self.cleanup_status == 0 {
            fallback
        } else {
            *self
        }
    }
    pub fn catch_all(&self, fallback: Self) -> Self {
        self.recover(fallback)
    }
    pub fn or_else(&self, fallback: Self) -> Self {
        self.recover(fallback)
    }
    pub fn map(&self, op: i64, operand: i64) -> Self {
        if !self.ok() {
            return *self;
        }
        if !(0..=3).contains(&op) {
            return Effect::die(-3);
        }
        effect_compute(op, self.value, operand)
    }
    pub fn as_value(&self, value: i64) -> Self {
        if self.ok() {
            Effect::succeed(value)
        } else {
            *self
        }
    }
    pub fn map_add(&self, delta: i64) -> Self {
        if self.ok() {
            effect_compute(0, self.value, delta)
        } else {
            *self
        }
    }
    pub fn map_multiply(&self, factor: i64) -> Self {
        if self.ok() {
            effect_compute(2, self.value, factor)
        } else {
            *self
        }
    }
    pub fn with_cleanup(&self, status: i64) -> Self {
        if self.cleanup_status != 0 {
            *self
        } else {
            Self {
                cleanup_status: status,
                ..*self
            }
        }
    }
}
fn effect_compute(op: i64, a: i64, b: i64) -> EffectResult {
    let value = match op {
        0 => a.checked_add(b),
        1 => a.checked_sub(b),
        2 => a.checked_mul(b),
        3 => {
            if b == 0 {
                return Effect::fail(-2);
            }
            a.checked_div(b)
        }
        4 => {
            if a > b {
                return Effect::fail(-3);
            }
            if i128::from(b) - i128::from(a) >= 10000 {
                return Effect::fail(-11);
            }
            let mut sum = 0i64;
            let mut i = a;
            loop {
                let Some(next) = sum.checked_add(i) else {
                    return Effect::fail(-1);
                };
                sum = next;
                if i == b {
                    break;
                }
                i += 1;
            }
            Some(sum)
        }
        _ => return Effect::die(-3),
    };
    value.map_or_else(|| Effect::fail(-1), Effect::succeed)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectPlan {
    pub operation: i64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}
#[allow(non_snake_case)]
impl EffectPlan {
    pub fn run_pure(&self) -> EffectResult {
        match self.operation {
            0..=4 => effect_compute(self.operation, self.a, self.b),
            20 => Effect::succeed(self.a),
            21 => Effect::fail(self.a),
            22 => Effect::die(self.a),
            _ => Effect::die(-7),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(non_snake_case)]
pub struct EffectPair {
    pub status: i64,
    pub defect: i64,
    pub cleanup_status: i64,
    pub first: i64,
    pub second: i64,
    pub count: i64,
}
impl EffectPair {
    pub fn ok(&self) -> bool {
        self.status == 0 && self.defect == 0 && self.cleanup_status == 0
    }
}
fn effect_pair(a: EffectResult, b: EffectResult) -> EffectPair {
    if !a.ok() {
        return EffectPair {
            status: a.status,
            defect: a.defect,
            cleanup_status: a.cleanup_status,
            first: 0,
            second: 0,
            count: 0,
        };
    }
    if !b.ok() {
        return EffectPair {
            status: b.status,
            defect: b.defect,
            cleanup_status: b.cleanup_status,
            first: a.value,
            second: 0,
            count: 1,
        };
    }
    EffectPair {
        status: 0,
        defect: 0,
        cleanup_status: 0,
        first: a.value,
        second: b.value,
        count: 2,
    }
}
pub struct Effect;
#[allow(non_snake_case)]
impl Effect {
    pub fn succeed(value: i64) -> EffectResult {
        EffectResult {
            status: 0,
            value,
            cleanup_status: 0,
            defect: 0,
        }
    }
    pub fn fail(status: i64) -> EffectResult {
        EffectResult {
            status: if status == 0 { -1 } else { status },
            value: 0,
            cleanup_status: 0,
            defect: 0,
        }
    }
    pub fn die(code: i64) -> EffectResult {
        let code = if code == 0 { -1 } else { code };
        EffectResult {
            status: code,
            value: 0,
            cleanup_status: 0,
            defect: code,
        }
    }
    pub fn from_status(status: i64, value: i64) -> EffectResult {
        if status == 0 {
            Self::succeed(value)
        } else {
            Self::fail(status)
        }
    }
    pub fn sync(op: i64, a: i64, b: i64) -> EffectPlan {
        if !(0..=4).contains(&op) {
            return Self::die_plan(-3);
        }
        EffectPlan {
            operation: op,
            a,
            b,
            c: 0,
        }
    }
    pub fn succeed_plan(value: i64) -> EffectPlan {
        EffectPlan {
            operation: 20,
            a: value,
            b: 0,
            c: 0,
        }
    }
    pub fn fail_plan(code: i64) -> EffectPlan {
        EffectPlan {
            operation: 21,
            a: code,
            b: 0,
            c: 0,
        }
    }
    pub fn die_plan(code: i64) -> EffectPlan {
        EffectPlan {
            operation: 22,
            a: code,
            b: 0,
            c: 0,
        }
    }
    pub fn try_sync(op: i64, a: i64, b: i64) -> EffectPlan {
        Self::sync(op, a, b)
    }
    pub fn sleep(ms: i64) -> EffectPlan {
        EffectPlan {
            operation: 10,
            a: ms,
            b: 0,
            c: 0,
        }
    }
    pub fn all_pure(first: EffectPlan, second: EffectPlan) -> EffectPair {
        let a = first.run_pure();
        if !a.ok() {
            return effect_pair(a, Self::succeed(0));
        }
        effect_pair(a, second.run_pure())
    }
}
#[derive(Clone, Copy)]
pub struct RetryPolicy {
    attempts: i64,
    initial: i64,
    maximum: i64,
}
#[allow(non_snake_case)]
impl RetryPolicy {
    pub fn exponential(attempts: i64, initial_ms: i64, max_ms: i64) -> Self {
        if !(1..=64).contains(&attempts) || initial_ms < 0 || max_ms < initial_ms || max_ms > 60000
        {
            return Self {
                attempts: 0,
                initial: 0,
                maximum: 0,
            };
        }
        Self {
            attempts,
            initial: initial_ms,
            maximum: max_ms,
        }
    }
    pub fn fixed(attempts: i64, delay_ms: i64) -> Self {
        Self::exponential(attempts, delay_ms, delay_ms)
    }
    pub fn immediate(attempts: i64) -> Self {
        Self::exponential(attempts, 0, 0)
    }
    pub fn valid(&self) -> bool {
        self.attempts > 0
    }
    pub fn should_retry(&self, attempt: i64, result: EffectResult) -> bool {
        self.valid()
            && attempt >= 1
            && attempt < self.attempts
            && result.is_failure()
            && result.cleanup_status == 0
    }
    pub fn delay_ms(&self, attempt: i64) -> i64 {
        if !self.valid() || attempt < 1 || attempt >= self.attempts {
            return -1;
        }
        let mut delay = self.initial;
        for _ in 1..attempt {
            delay = (delay * 2).min(self.maximum);
        }
        delay
    }
}
pub struct Deadline {
    expires: i64,
}
#[allow(non_snake_case)]
impl Deadline {
    pub fn after(ms: i64) -> Self {
        if (0..=60000).contains(&ms) {
            Self::from_clock(effect_now(), ms)
        } else {
            Self { expires: -1 }
        }
    }
    // The native host supplies Instant elapsed milliseconds; the browser
    // laboratory supplies performance.now(). Both use this same checked
    // arithmetic, without a separate deadline implementation.
    pub(crate) fn from_clock(now: i64, ms: i64) -> Self {
        Self {
            expires: if (0..=60000).contains(&ms) && now >= 0 {
                now.checked_add(ms).unwrap_or(-1)
            } else {
                -1
            },
        }
    }
    pub fn valid(&self) -> bool {
        self.expires >= 0
    }
    pub(crate) fn remaining_at(&self, now: i64) -> i64 {
        if self.valid() && now >= 0 {
            self.expires.saturating_sub(now).max(0)
        } else {
            -1
        }
    }
    pub(crate) fn expired_at(&self, now: i64) -> bool {
        self.valid() && self.remaining_at(now) == 0
    }
    pub fn remaining_ms(&self) -> i64 {
        if self.valid() {
            self.remaining_at(effect_now())
        } else {
            -1
        }
    }
    pub fn expired(&self) -> bool {
        self.valid() && self.expired_at(effect_now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outcomes_retry_and_deadline() {
        let failed = Effect::fail(7);
        let ok = Effect::succeed(42);
        assert_eq!(failed.and_then(ok).status, 7);
        assert_eq!(failed.recover(ok).value, 42);
        let cleanup = ok.with_cleanup(-5);
        assert!(!cleanup.recover(ok).ok());
        assert_eq!(cleanup.with_cleanup(-6).cleanup_status, -5);
        let p = RetryPolicy::exponential(4, 10, 25);
        assert!(p.should_retry(1, failed));
        assert_eq!(p.delay_ms(3), 25);
        assert!(!p.should_retry(4, failed));
        assert!(!p.should_retry(1, cleanup));
        assert!(!RetryPolicy::exponential(0, 0, 1).valid());
        assert!(Deadline::after(0).expired());
        assert!(!Deadline::after(-1).valid());
        let deadline = Deadline::from_clock(100, 250);
        assert_eq!(deadline.remaining_at(225), 125);
        assert!(deadline.expired_at(350));
        assert!(!Deadline::from_clock(i64::MAX, 1).valid());
    }
}
