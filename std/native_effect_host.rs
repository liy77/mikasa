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
            let status = if result.status == 1 && self.a > ms {
                0
            } else {
                result.status
            };
            return task_effect(status, result.value).with_cleanup(if code == 1 {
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
    pub fn catch(plan: EffectPlan, fallback: EffectPlan) -> EffectResult {
        let result = plan.run();
        if result.is_failure() && result.cleanup_status == 0 {
            fallback.run()
        } else {
            result
        }
    }
    pub fn timeout(plan: EffectPlan, ms: i64) -> EffectResult {
        plan.timeout(ms)
    }
    pub fn retry(plan: EffectPlan, policy: RetryPolicy) -> EffectResult {
        plan.retry(policy)
    }
    pub fn eventually(plan: EffectPlan, attempts: i64) -> EffectResult {
        plan.retry(RetryPolicy::immediate(attempts))
    }
    pub fn repeat(plan: EffectPlan, times: i64, spacing_ms: i64) -> EffectResult {
        Self::repeat_while(plan, times, spacing_ms, 60000)
    }
    pub fn repeat_while(
        plan: EffectPlan,
        times: i64,
        spacing_ms: i64,
        budget_ms: i64,
    ) -> EffectResult {
        if !(1..=64).contains(&times)
            || !(0..=60000).contains(&spacing_ms)
            || !(0..=60000).contains(&budget_ms)
        {
            return Self::fail(-3);
        }
        let deadline = Deadline::after(budget_ms);
        let mut last = plan.run();
        for _ in 1..times {
            if !last.ok() || deadline.remaining_ms() <= spacing_ms {
                break;
            }
            if spacing_ms > 0 {
                let waited = Self::sleep(spacing_ms).run();
                if !waited.ok() {
                    return waited;
                }
            }
            if deadline.remaining_ms() <= 0 {
                break;
            }
            last = plan.run();
        }
        last
    }
    pub fn for_each(values: Vec<i64>, op: i64, operand: i64) -> EffectBatch {
        let failed = |status| EffectBatch {
            status,
            defect: 0,
            cleanup_status: 0,
            count: 0,
            handle: status,
        };
        if values.len() > 64 {
            return failed(-11);
        }
        let plans = EffectList::create();
        if !plans.valid() {
            return failed(-9);
        }
        for value in values {
            plans.push(Self::sync(op, value, operand));
        }
        let batch = Self::all(plans);
        plans.close();
        batch
    }
    fn collect(plans: EffectList, passed: Option<EffectList>, errors: EffectList) -> EffectResult {
        let n = plans.count();
        if n < 0 {
            return Self::fail(n);
        }
        if errors.handle == plans.handle
            || errors.count() != 0
            || passed.is_some_and(|out| {
                out.handle == plans.handle || out.handle == errors.handle || out.count() != 0
            })
        {
            return Self::fail(-3);
        }
        let mut first = 0;
        let mut count = 0;
        for i in 0..n {
            let item = plans.at(i).run();
            if item.is_defect() || item.cleanup_status != 0 {
                return item;
            }
            let status = if item.is_failure() {
                if first == 0 {
                    first = item.status;
                }
                errors.push(Self::succeed_plan(item.status))
            } else {
                count += 1;
                passed.map_or(0, |out| out.push(Self::succeed_plan(item.value)))
            };
            if status != 0 {
                return Self::fail(status);
            }
        }
        if passed.is_none() && first != 0 {
            Self::fail(first)
        } else {
            Self::succeed(count)
        }
    }
    pub fn partition(plans: EffectList, passed: EffectList, errors: EffectList) -> EffectResult {
        Self::collect(plans, Some(passed), errors)
    }
    pub fn validate(plans: EffectList, errors: EffectList) -> EffectResult {
        Self::collect(plans, None, errors)
    }
    pub fn add_finalizer(scope: EffectList, cleanup: EffectPlan) -> i64 {
        scope.push(cleanup)
    }
    fn cleanup_code(done: EffectResult) -> i64 {
        if done.cleanup_status != 0 {
            done.cleanup_status
        } else {
            done.status
        }
    }
    pub fn acquire_release(
        scope: EffectList,
        acquire: EffectPlan,
        release: EffectPlan,
    ) -> EffectResult {
        let opened = acquire.run();
        if !opened.ok() {
            return opened;
        }
        let status = Self::add_finalizer(scope, release);
        if status == 0 {
            return opened;
        }
        Self::fail(status).with_cleanup(Self::cleanup_code(release.run()))
    }
    pub fn scoped(scope: EffectList, program: EffectPlan) -> EffectResult {
        let n = scope.count();
        if n < 0 {
            return Self::fail(n);
        }
        let mut result = program.run();
        for i in (0..n).rev() {
            result = result.with_cleanup(Self::cleanup_code(scope.at(i).run()));
        }
        result.with_cleanup(scope.close())
    }
    pub fn race_first(first: Task, second: Task, timeout_ms: i64) -> EffectResult {
        Self::race_all_first(vec![first.id(), second.id()], timeout_ms)
    }
    pub fn race_all_first(handles: Vec<i64>, timeout_ms: i64) -> EffectResult {
        if !(1..=64).contains(&handles.len()) || !(0..=60000).contains(&timeout_ms) {
            return Self::fail(-3);
        }
        let index = Task::race_many(handles.clone(), timeout_ms);
        if index <= 0 {
            return Self::fail(if index == 0 { -8 } else { index });
        }
        let done = Task {
            handle: handles[index as usize - 1],
        }
        .wait(0);
        task_effect(done.status, done.value)
    }
    pub fn delay(plan: EffectPlan, ms: i64) -> EffectResult {
        let waited = Self::sleep(ms).run();
        if !waited.ok() {
            return waited;
        }
        plan.run()
    }
    pub fn timeout_or_else(plan: EffectPlan, ms: i64, fallback: EffectPlan) -> EffectResult {
        let result = plan.timeout(ms);
        if result.status == -8 && result.is_failure() && result.cleanup_status == 0 {
            fallback.run()
        } else {
            result
        }
    }
    pub fn retry_or_else(
        plan: EffectPlan,
        policy: RetryPolicy,
        fallback: EffectPlan,
    ) -> EffectResult {
        if !policy.valid() {
            return Self::fail(-3);
        }
        let result = plan.retry(policy);
        if result.is_failure() && result.cleanup_status == 0 {
            fallback.run()
        } else {
            result
        }
    }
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
