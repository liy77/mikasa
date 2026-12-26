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
    pub cleanupStatus: i64,
    pub defect: i64,
}
#[allow(non_snake_case)]
impl EffectResult {
    pub fn ok(&self) -> bool {
        self.status == 0 && self.cleanupStatus == 0 && self.defect == 0
    }
    pub fn isDefect(&self) -> bool {
        self.defect != 0
    }
    pub fn isFailure(&self) -> bool {
        self.status != 0 && self.defect == 0
    }
    pub fn andThen(&self, next: Self) -> Self {
        if self.ok() {
            next
        } else {
            *self
        }
    }
    pub fn flatMap(&self, next: Self) -> Self {
        self.andThen(next)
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
        if self.isFailure() && self.cleanupStatus == 0 {
            fallback
        } else {
            *self
        }
    }
    pub fn catchAll(&self, fallback: Self) -> Self {
        self.recover(fallback)
    }
    pub fn orElse(&self, fallback: Self) -> Self {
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
    pub fn asValue(&self, value: i64) -> Self {
        if self.ok() {
            Effect::succeed(value)
        } else {
            *self
        }
    }
    pub fn mapAdd(&self, delta: i64) -> Self {
        if self.ok() {
            effect_compute(0, self.value, delta)
        } else {
            *self
        }
    }
    pub fn mapMultiply(&self, factor: i64) -> Self {
        if self.ok() {
            effect_compute(2, self.value, factor)
        } else {
            *self
        }
    }
    pub fn withCleanup(&self, status: i64) -> Self {
        if self.cleanupStatus != 0 {
            *self
        } else {
            Self {
                cleanupStatus: status,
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
    pub fn runPure(&self) -> EffectResult {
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
    pub cleanupStatus: i64,
    pub first: i64,
    pub second: i64,
    pub count: i64,
}
impl EffectPair {
    pub fn ok(&self) -> bool {
        self.status == 0 && self.defect == 0 && self.cleanupStatus == 0
    }
}
fn effect_pair(a: EffectResult, b: EffectResult) -> EffectPair {
    if !a.ok() {
        return EffectPair {
            status: a.status,
            defect: a.defect,
            cleanupStatus: a.cleanupStatus,
            first: 0,
            second: 0,
            count: 0,
        };
    }
    if !b.ok() {
        return EffectPair {
            status: b.status,
            defect: b.defect,
            cleanupStatus: b.cleanupStatus,
            first: a.value,
            second: 0,
            count: 1,
        };
    }
    EffectPair {
        status: 0,
        defect: 0,
        cleanupStatus: 0,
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
            cleanupStatus: 0,
            defect: 0,
        }
    }
    pub fn fail(status: i64) -> EffectResult {
        EffectResult {
            status: if status == 0 { -1 } else { status },
            value: 0,
            cleanupStatus: 0,
            defect: 0,
        }
    }
    pub fn die(code: i64) -> EffectResult {
        let code = if code == 0 { -1 } else { code };
        EffectResult {
            status: code,
            value: 0,
            cleanupStatus: 0,
            defect: code,
        }
    }
    pub fn fromStatus(status: i64, value: i64) -> EffectResult {
        if status == 0 {
            Self::succeed(value)
        } else {
            Self::fail(status)
        }
    }
    pub fn sync(op: i64, a: i64, b: i64) -> EffectPlan {
        if !(0..=4).contains(&op) {
            return Self::diePlan(-3);
        }
        EffectPlan {
            operation: op,
            a,
            b,
            c: 0,
        }
    }
    pub fn succeedPlan(value: i64) -> EffectPlan {
        EffectPlan {
            operation: 20,
            a: value,
            b: 0,
            c: 0,
        }
    }
    pub fn failPlan(code: i64) -> EffectPlan {
        EffectPlan {
            operation: 21,
            a: code,
            b: 0,
            c: 0,
        }
    }
    pub fn diePlan(code: i64) -> EffectPlan {
        EffectPlan {
            operation: 22,
            a: code,
            b: 0,
            c: 0,
        }
    }
    pub fn trySync(op: i64, a: i64, b: i64) -> EffectPlan {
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
    pub fn allPure(first: EffectPlan, second: EffectPlan) -> EffectPair {
        let a = first.runPure();
        if !a.ok() {
            return effect_pair(a, Self::succeed(0));
        }
        effect_pair(a, second.runPure())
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
    pub fn shouldRetry(&self, attempt: i64, result: EffectResult) -> bool {
        self.valid()
            && attempt >= 1
            && attempt < self.attempts
            && result.isFailure()
            && result.cleanupStatus == 0
    }
    pub fn delayMs(&self, attempt: i64) -> i64 {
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
    pub fn remainingMs(&self) -> i64 {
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
        assert_eq!(failed.andThen(ok).status, 7);
        assert_eq!(failed.recover(ok).value, 42);
        let cleanup = ok.withCleanup(-5);
        assert!(!cleanup.recover(ok).ok());
        assert_eq!(cleanup.withCleanup(-6).cleanupStatus, -5);
        let p = RetryPolicy::exponential(4, 10, 25);
        assert!(p.shouldRetry(1, failed));
        assert_eq!(p.delayMs(3), 25);
        assert!(!p.shouldRetry(4, failed));
        assert!(!p.shouldRetry(1, cleanup));
        assert!(!RetryPolicy::exponential(0, 0, 1).valid());
        assert!(Deadline::after(0).expired());
        assert!(!Deadline::after(-1).valid());
        let deadline = Deadline::from_clock(100, 250);
        assert_eq!(deadline.remaining_at(225), 125);
        assert!(deadline.expired_at(350));
        assert!(!Deadline::from_clock(i64::MAX, 1).valid());
    }
}
