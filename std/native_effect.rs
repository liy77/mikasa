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
#[derive(Clone, Copy)]
#[allow(non_snake_case)]
pub struct EffectResult {
    pub status: i64,
    pub value: i64,
    pub cleanupStatus: i64,
}
#[allow(non_snake_case)]
impl EffectResult {
    pub fn ok(&self) -> bool {
        self.status == 0 && self.cleanupStatus == 0
    }
    pub fn andThen(&self, next: Self) -> Self {
        if self.ok() {
            next
        } else {
            *self
        }
    }
    pub fn recover(&self, fallback: Self) -> Self {
        if self.ok() || self.cleanupStatus != 0 {
            *self
        } else {
            fallback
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
pub struct Effect;
#[allow(non_snake_case)]
impl Effect {
    pub fn succeed(value: i64) -> EffectResult {
        EffectResult {
            status: 0,
            value,
            cleanupStatus: 0,
        }
    }
    pub fn fail(status: i64) -> EffectResult {
        EffectResult {
            status: if status == 0 { -1 } else { status },
            value: 0,
            cleanupStatus: 0,
        }
    }
    pub fn fromStatus(status: i64, value: i64) -> EffectResult {
        if status == 0 {
            Self::succeed(value)
        } else {
            Self::fail(status)
        }
    }
}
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
    pub fn valid(&self) -> bool {
        self.attempts > 0
    }
    pub fn shouldRetry(&self, attempt: i64, result: EffectResult) -> bool {
        self.valid()
            && attempt >= 1
            && attempt < self.attempts
            && !result.ok()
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
        Self {
            expires: if (0..=60000).contains(&ms) {
                effect_now() + ms
            } else {
                -1
            },
        }
    }
    pub fn valid(&self) -> bool {
        self.expires >= 0
    }
    pub fn remainingMs(&self) -> i64 {
        if self.valid() {
            (self.expires - effect_now()).max(0)
        } else {
            -1
        }
    }
    pub fn expired(&self) -> bool {
        self.valid() && self.remainingMs() == 0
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
    }
}
