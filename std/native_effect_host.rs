// Rust backend only: share the exact Tokio-backed task registry from @async.
use mikasa_native_tasks::Task;
fn task_effect(status: i64, value: i64) -> EffectResult {
    match status {
        1 => Effect::succeed(value),
        0 => Effect::fail(-8),
        2 => Effect::fail(-10),
        3 => Effect::fail(value),
        v => Effect::fail(v),
    }
}
#[allow(non_snake_case)]
impl EffectPlan {
    pub fn run(&self) -> EffectResult {
        self.timeout(60000)
    }
    pub fn timeout(&self, ms: i64) -> EffectResult {
        if !(0..=60000).contains(&ms) {
            return Effect::fail(-3);
        }
        if self.operation == 10 {
            if !(0..=60000).contains(&self.a) {
                return Effect::fail(-3);
            }
            let task = Task::sleep(self.a, 0);
            if task.handle <= 0 {
                return Effect::fail(task.handle);
            }
            let result = task.wait(ms);
            if result.status == 0 {
                let _ = task.cancel();
            }
            let code = task.close();
            return task_effect(result.status, result.value).with_cleanup(if code == 1 {
                0
            } else {
                code
            });
        }
        if self.operation == 11 || self.operation == 12 {
            if !(0..=60000).contains(&self.b) {
                return Effect::fail(-3);
            }
            let task = Task { handle: self.a };
            let result = task.wait(ms.min(self.b));
            if self.operation == 11 && result.status == 3 {
                return Effect::die(result.value);
            }
            return task_effect(result.status, result.value);
        }
        let start = effect_now();
        let result = self.run_pure();
        if result.ok() && effect_now() - start > ms {
            return Effect::fail(-8);
        }
        result
    }
    pub fn retry(&self, policy: RetryPolicy) -> EffectResult {
        if !policy.valid() {
            return Effect::fail(-3);
        }
        let mut result = self.run();
        let mut attempt = 1;
        while policy.should_retry(attempt, result) {
            let delay = Effect::sleep(policy.delay_ms(attempt)).run();
            if !delay.ok() {
                return delay;
            }
            result = self.run();
            attempt += 1;
        }
        result
    }
    pub fn retry_within(&self, policy: RetryPolicy, budget_ms: i64) -> EffectResult {
        if !policy.valid() || !(0..=60000).contains(&budget_ms) {
            return Effect::fail(-3);
        }
        let deadline = Deadline::after(budget_ms);
        if !deadline.valid() {
            return Effect::fail(-3);
        }
        for attempt in 1..=64 {
            let remaining = deadline.remaining_ms();
            if remaining <= 0 {
                return Effect::fail(-8);
            }
            let result = self.timeout(remaining);
            if !policy.should_retry(attempt, result) {
                return result;
            }
            let delay = policy.delay_ms(attempt);
            let next_budget = deadline.remaining_ms();
            if next_budget <= 0 || delay >= next_budget {
                return Effect::fail(-8);
            }
            if delay > 0 {
                let waited = Effect::sleep(delay).timeout(next_budget);
                if !waited.ok() {
                    return waited;
                }
            }
        }
        Effect::die(-3)
    }
}
impl Effect {
    /// Wait for the first successful task. Handles remain owned by the caller.
    pub fn race(first: Task, second: Task, timeout_ms: i64) -> EffectResult {
        Self::race_all(vec![first.id(), second.id()], timeout_ms)
    }

    pub fn race_all(mut handles: Vec<i64>, timeout_ms: i64) -> EffectResult {
        if !(1..=64).contains(&handles.len()) || !(0..=60000).contains(&timeout_ms) {
            return Self::fail(-3);
        }
        if let Some(&bad) = handles.iter().find(|&&id| id <= 0) {
            return Self::fail(if bad == 0 { -2 } else { bad });
        }
        let deadline = Deadline::after(timeout_ms);
        loop {
            let index = Task::race_many(handles.clone(), deadline.remaining_ms());
            if index <= 0 {
                return Self::fail(if index == 0 { -8 } else { index });
            }
            let handle = handles.remove(index as usize - 1);
            let done = Task { handle }.wait(0);
            if done.status == 1 || done.status < 0 || handles.is_empty() {
                return task_effect(done.status, done.value);
            }
        }
    }

    pub fn promise(task: Task, timeout_ms: i64) -> EffectPlan {
        EffectPlan {
            operation: 11,
            a: task.handle,
            b: timeout_ms,
            c: 0,
        }
    }
    pub fn try_promise(task: Task, timeout_ms: i64) -> EffectPlan {
        EffectPlan {
            operation: 12,
            a: task.handle,
            b: timeout_ms,
            c: 0,
        }
    }
}
