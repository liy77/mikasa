// Shared by Astra's native service, generated Rust and the browser WASM module.
// All storage belongs to a session. No ambient process state or external callbacks.
use super::{Effect, EffectResult};
use std::collections::{BTreeMap as Map, VecDeque};

type Values = Map<i64, i64>;
type Outcome = Result<i64, EffectResult>;
const LIMIT: usize = 64;
fn err(code: i64) -> EffectResult {
    Effect::fail(code)
}
fn value(r: EffectResult) -> Outcome {
    if r.ok() {
        Ok(r.value)
    } else {
        Err(r)
    }
}
fn result(r: Outcome) -> EffectResult {
    r.map(Effect::succeed).unwrap_or_else(|e| e)
}
fn require(ok: bool, code: i64) -> Result<(), EffectResult> {
    if ok {
        Ok(())
    } else {
        Err(err(code))
    }
}
fn count(n: i64) -> Result<usize, EffectResult> {
    require((0..=64).contains(&n), -3)?;
    Ok(n as usize)
}
fn delay(n: i64) -> Outcome {
    require((0..=60000).contains(&n), -3)?;
    Ok(n)
}
fn add(a: i64, b: i64) -> Outcome {
    a.checked_add(b).ok_or_else(|| err(-1))
}
fn get(map: &Values, k: i64) -> Outcome {
    map.get(&k).copied().ok_or_else(|| err(-4))
}
fn put(map: &mut Values, k: i64, v: i64) -> Outcome {
    require(map.len() < LIMIT || map.contains_key(&k), -11)?;
    map.insert(k, v);
    Ok(v)
}
fn update(map: &mut Values, k: i64, d: i64) -> Outcome {
    let v = add(get(map, k)?, d)?;
    put(map, k, v)
}
fn index(items: &[i64], i: i64) -> Outcome {
    items.get(count(i)?).copied().ok_or_else(|| err(-3))
}
#[derive(Clone, Copy)]
enum Step {
    Map(i64, i64),
    Service(i64),
    Fail(i64),
    Read(i64),
    Write(i64),
    Recover(i64),
    Log(i64),
    Input,
}
#[derive(Default)]
struct Frame {
    id: i64,
    finalizers: Vec<(i64, Vec<Step>)>,
    services: Values,
    annotations: Values,
    span: i64,
}
struct Fiber {
    plan: Option<(i64, Vec<Step>)>,
    due: i64,
    input: i64,
    scope: i64,
    done: Option<EffectResult>,
    masked: bool,
    cancelled: bool,
    services: Values,
}
struct Span {
    label: i64,
    parent: i64,
    start: i64,
    duration: Option<i64>,
    attrs: Values,
    links: Vec<i64>,
    timed: bool,
}
struct Record {
    level: i64,
    message: i64,
    attrs: Values,
    span: i64,
    time: i64,
}
#[derive(Default)]
struct State {
    some: Option<i64>,
    reason: Option<i64>,
    bindings: Values,
    plans: Map<i64, (i64, Vec<Step>)>,
    selected: i64,
    pair: Option<[i64; 2]>,
    cache: Map<i64, (i64, EffectResult)>,
    hits: i64,
    requests: Map<(i64, i64), EffectResult>,
    now: i64,
    spacing: i64,
    services: Values,
    contexts: Vec<Values>,
    layers: Values,
    frames: Vec<Frame>,
    next_scope: i64,
    releases: i64,
    refs: Values,
    revision: i64,
    tx: Option<(i64, Values)>,
    permits: i64,
    available: i64,
    deferred: Option<EffectResult>,
    queue: VecDeque<i64>,
    capacity: usize,
    topics: Map<i64, VecDeque<i64>>,
    next_sub: i64,
    stream: Vec<i64>,
    bounds: Option<(i64, i64)>,
    fibers: Map<i64, Fiber>,
    next_fiber: i64,
    supervise: bool,
    completed: i64,
    masked: bool,
    masks: Vec<bool>,
    min_level: i64,
    annotations: Values,
    logs: Vec<Record>,
    tracing_off: bool,
    time_off: bool,
    spans: Map<i64, Span>,
    span_defaults: Values,
    current: i64,
    metrics: Values,
    report: bool,
    errors: i64,
}
impl State {
    fn log(&mut self, level: i64, message: i64) -> Outcome {
        require((0..=5).contains(&level), -3)?;
        if level >= self.min_level {
            require(self.logs.len() < LIMIT, -11)?;
            self.logs.push(Record {
                level,
                message,
                attrs: self.annotations.clone(),
                span: self.current,
                time: self.now,
            });
        }
        Ok(message)
    }
    fn run(&mut self, id: i64, input: i64) -> Outcome {
        let plan = self.plans.get(&id).cloned().ok_or_else(|| err(-4))?;
        self.evaluate(plan, input)
    }
    fn evaluate(&mut self, (seed, steps): (i64, Vec<Step>), input: i64) -> Outcome {
        let mut out: Outcome = Ok(seed);
        for step in steps {
            if let Step::Recover(v) = step {
                if matches!(out,Err(r) if r.is_failure()) {
                    out = Ok(v)
                }
                continue;
            }
            let Ok(v) = out else { continue };
            out = match step {
                Step::Map(op, n) => value(Effect::succeed(v).map(op, n)),
                Step::Service(k) => get(&self.services, k),
                Step::Fail(code) => Err(err(code)),
                Step::Read(k) => get(&self.refs, k),
                Step::Write(k) => self.store(k, v),
                Step::Log(level) => self.log(level, v),
                Step::Input => Ok(input),
                Step::Recover(_) => unreachable!(),
            };
        }
        out
    }
    fn store(&mut self, k: i64, v: i64) -> Outcome {
        let next = add(self.revision, 1)?;
        put(&mut self.refs, k, v)?;
        self.revision = next;
        Ok(v)
    }
    fn open(&mut self) -> Outcome {
        require(self.frames.len() < LIMIT, -11)?;
        self.next_scope = add(self.next_scope, 1)?;
        self.frames.push(Frame {
            id: self.next_scope,
            services: self.services.clone(),
            annotations: self.annotations.clone(),
            span: self.current,
            ..Frame::default()
        });
        Ok(self.next_scope)
    }
    fn close(&mut self) -> Outcome {
        let frame = self.frames.pop().ok_or_else(|| err(-2))?;
        for f in self.fibers.values_mut() {
            if f.scope == frame.id && f.done.is_none() {
                f.cancelled = true;
                f.done = Some(err(-10));
                if self.supervise {
                    self.completed += 1;
                }
            }
        }
        let mut first = None;
        let n = frame.finalizers.len() as i64;
        for plan in frame.finalizers.into_iter().rev() {
            self.releases += 1;
            if let Err(e) = self.evaluate(plan, 0) {
                first.get_or_insert(e);
            }
        }
        while self.current != 0 && self.current != frame.span {
            if self.end_span().is_err() {
                break;
            }
        }
        self.current = frame.span;
        self.services = frame.services;
        self.annotations = frame.annotations;
        first.map_or(Ok(n), Err)
    }
    fn spawn(&mut self, plan: i64, ms: i64, scope: i64, input: i64) -> Outcome {
        let program = self.plans.get(&plan).cloned().ok_or_else(|| err(-4))?;
        self.enqueue(Some(program), ms, scope, input)
    }
    fn enqueue(
        &mut self,
        plan: Option<(i64, Vec<Step>)>,
        ms: i64,
        scope: i64,
        input: i64,
    ) -> Outcome {
        require(self.fibers.len() < LIMIT, -11)?;
        let due = add(self.now, delay(ms)?)?;
        self.next_fiber = add(self.next_fiber, 1)?;
        self.fibers.insert(
            self.next_fiber,
            Fiber {
                plan,
                due,
                scope,
                input,
                masked: self.masked,
                cancelled: false,
                done: None,
                services: self.services.clone(),
            },
        );
        Ok(self.next_fiber)
    }
    // A deterministic cooperative scheduler. Ties favor the earlier fork.
    fn tick(&mut self, ms: i64) -> Outcome {
        let until = add(self.now, delay(ms)?)?;
        let mut ready: Vec<_> = self
            .fibers
            .iter()
            .filter(|(_, f)| f.plan.is_some() && f.done.is_none() && f.due <= until)
            .map(|(&id, f)| (f.due, id))
            .collect();
        ready.sort_unstable();
        for (at, id) in ready {
            let f = &self.fibers[&id];
            self.now = at;
            let saved = std::mem::replace(&mut self.services, f.services.clone());
            let out = result(self.evaluate(f.plan.clone().ok_or_else(|| err(-4))?, f.input));
            self.services = saved;
            if let Some(f) = self.fibers.get_mut(&id) {
                f.done = Some(out);
            }
            if self.supervise {
                self.completed += 1;
            }
        }
        self.now = until;
        Ok(until)
    }
    fn join(&mut self, id: i64) -> Outcome {
        let f = self.fibers.get(&id).ok_or_else(|| err(-2))?;
        if f.done.is_none() {
            require(f.plan.is_some(), -8)?;
            self.tick((f.due - self.now).max(0))?;
        }
        value(self.fibers[&id].done.ok_or_else(|| err(-8))?)
    }
    fn span(&mut self, label: i64) -> Outcome {
        if self.tracing_off {
            return Ok(0);
        }
        require(self.spans.len() < LIMIT, -11)?;
        let id = self.spans.len() as i64 + 1;
        self.spans.insert(
            id,
            Span {
                label,
                parent: self.current,
                start: self.now,
                duration: None,
                attrs: self.span_defaults.clone(),
                links: Vec::new(),
                timed: !self.time_off,
            },
        );
        self.current = id;
        Ok(id)
    }
    fn end_span(&mut self) -> Outcome {
        let span = self.spans.get_mut(&self.current).ok_or_else(|| err(-4))?;
        require(span.duration.is_none(), -2)?;
        let elapsed = if span.timed { self.now - span.start } else { 0 };
        span.duration = Some(elapsed);
        self.current = span.parent;
        Ok(elapsed)
    }
    // Public method to opcode mapping lives in native_effect_commands.rs.
    // Keep command groups stable across WASM and the hosted native ABI.
    fn step(&mut self, op: i64, a: i64, b: i64, last: EffectResult) -> Outcome {
        let prior = value(last);
        let v = last.value;
        match op {
            10 => Ok(a),
            11 => Err(err(a)),
            12 => Err(Effect::die(a)),
            13 => value(last.map(a, b)),
            14 | 15 if last.is_failure() => Err(err(if op == 14 { a } else { b })),
            14 => prior,
            15 => add(prior?, a),
            16 => value(last.recover(Effect::succeed(a))),
            17 | 18 => {
                if op == 17 && last.is_defect() {
                    prior
                } else {
                    Ok(if last.ok() { b } else { a })
                }
            }
            19 => {
                if last.is_failure() {
                    Ok(last.status)
                } else {
                    Err(err(prior?))
                }
            }
            20 => {
                self.some = None;
                Ok(0)
            }
            21 => {
                self.some = Some(a);
                Ok(a)
            }
            22 | 26 => {
                if last.is_defect() {
                    return prior;
                }
                self.some = prior.ok();
                Ok(self.some.unwrap_or(0))
            }
            23 => {
                self.some = (a != 0).then_some(b);
                self.some.ok_or_else(|| err(-4))
            }
            24 => Ok(self.some.unwrap_or(a)),
            25 => Ok(i64::from(self.some.is_some())),
            27 => {
                if self.some.is_some() && a != 0 {
                    Err(err(a))
                } else {
                    Ok(self.some.unwrap_or(0))
                }
            }
            28 => {
                if last.is_failure() && last.status == -4 {
                    Ok(a)
                } else {
                    prior
                }
            }
            29 => {
                self.reason = Some(b);
                Err(err(a))
            }
            30 if last.is_failure() && self.reason == Some(a) => Ok(b),
            31 if last.is_failure() && (self.reason == Some(a) || self.reason == Some(b)) => {
                self.reason.ok_or(last)
            }
            32 if last.is_failure() && last.status == a => Err(err(self.reason.ok_or(last)?)),
            30..=32 => prior,
            33 => Err(if b == 0 { err(a) } else { Effect::die(a) }),
            34 | 35 => {
                if !last.ok() && (op == 35 || last.is_failure()) && (a..=b).contains(&last.status) {
                    Ok(last.status)
                } else {
                    prior
                }
            }
            36..=39 => {
                let hit = if op == 36 {
                    !last.ok() && a == last.status
                } else {
                    (op == 39 || !last.ok()) && (a..=b).contains(&last.status)
                };
                if hit {
                    self.log(4, if op == 36 { b } else { last.status })?;
                }
                prior
            }
            40 => put(&mut self.bindings, a, prior?),
            41 => put(&mut self.bindings, a, add(prior?, b)?),
            42 => put(&mut self.bindings, a, b),
            43 => get(&self.bindings, a),
            44 => Ok(last.status),
            // Deferred programs and invocation
            50 => {
                require(self.plans.len() < LIMIT || self.plans.contains_key(&a), -11)?;
                self.plans.insert(a, (b, Vec::new()));
                self.selected = a;
                self.cache.remove(&a);
                self.requests.retain(|(_, p), _| *p != a);
                Ok(a)
            }
            51..=58 => {
                let steps = &mut self.plans.get_mut(&self.selected).ok_or_else(|| err(-4))?.1;
                require(steps.len() < LIMIT, -11)?;
                steps.push(match op {
                    51 => Step::Map(a, b),
                    52 => Step::Service(a),
                    53 => Step::Fail(a),
                    54 => Step::Read(a),
                    55 => Step::Write(a),
                    56 => Step::Recover(a),
                    57 => Step::Log(a),
                    _ => Step::Input,
                });
                self.cache.remove(&self.selected);
                self.requests.retain(|(_, p), _| *p != self.selected);
                Ok(steps.len() as i64)
            }
            59 => self.run(a, b),
            60 => self.run(a, prior?),
            61 => self.run(prior?, 0),
            62 => {
                self.pair = None;
                let pair = [self.run(a, 0)?, self.run(b, 0)?];
                self.pair = Some(pair);
                Ok(2)
            }
            63 => index(&self.pair.ok_or_else(|| err(-4))?, a),
            64 => {
                let x = self.run(a, 0)?;
                self.run(b, x)
            }
            65 => Ok(result(self.run(a, b)).status),
            66 | 67 => {
                let x = get(&self.services, b)?;
                let r = self.run(a, x);
                if op == 66 {
                    r
                } else {
                    Ok(result(r).status)
                }
            }
            68 | 69 => {
                if op == 68 && last.is_defect() {
                    prior
                } else {
                    self.run(
                        if last.ok() { b } else { a },
                        if last.ok() { v } else { last.status },
                    )
                }
            }
            // Caches, request keys and scheduling
            70 | 71 => {
                let expires = if op == 70 {
                    i64::MAX
                } else {
                    add(self.now, delay(b)?)?
                };
                if let Some(&(end, r)) = self.cache.get(&a) {
                    if end > self.now {
                        self.hits += 1;
                        return value(r);
                    }
                }
                require(self.plans.contains_key(&a), -4)?;
                let r = self.run(a, 0);
                self.cache.insert(a, (expires, result(r)));
                r
            }
            72 => Ok(i64::from(self.cache.remove(&a).is_some())),
            73 => Ok(self.hits),
            74 => match self.run(a, 0) {
                Err(r) if r.is_failure() => self.run(b, r.status),
                out => out,
            },
            75 | 76 => {
                if op == 75 {
                    if let Some(r) = self.requests.get(&(a, b)) {
                        return value(*r);
                    }
                    require(self.requests.len() < LIMIT, -11)?;
                }
                let r = self.run(b, a);
                if op == 75 {
                    self.requests.insert((a, b), result(r));
                }
                r
            }
            77 => {
                self.requests.clear();
                Ok(0)
            }
            78..=80 | 178 => {
                let (id, times) = if op == 79 { (self.selected, a) } else { (a, b) };
                let n = count(times)?;
                let mut x = 0;
                for i in 0..n {
                    if op == 80 && i > 0 {
                        self.tick(self.spacing)?;
                    }
                    match self.run(id, x) {
                        Err(r) if op == 79 && r.is_failure() => return Ok(b),
                        other => x = other?,
                    }
                }
                if op == 178 {
                    return Err(err(-11));
                }
                Ok(if op == 78 { times } else { x })
            }
            81 => {
                let spacing = delay(b)?;
                self.tick(a)?;
                self.spacing = spacing;
                Ok(self.now)
            }
            82 => {
                let start = self.now;
                let id = self.spawn(a, b, 0, 0)?;
                self.join(id)?;
                Ok(self.now - start)
            }
            83 => Ok(self.now),
            84 | 88 => self.tick(a),
            87 => self.tick(0),
            85 => {
                delay(a)?;
                delay(b)?;
                self.tick(a.min(b))?;
                self.some = (a <= b).then_some(prior?);
                Ok(self.some.unwrap_or(0))
            }
            86 => self.enqueue(None, 0, 0, 0),
            // Dependency contexts and scopes
            90 => put(&mut self.services, a, b),
            91 => {
                let x = self.run(b, 0)?;
                put(&mut self.services, a, x)
            }
            92 => get(&self.services, a),
            93 => {
                self.some = self.services.get(&a).copied();
                Ok(self.some.unwrap_or(0))
            }
            94 | 100 => {
                require(op == 94 || !self.frames.is_empty(), -2)?;
                update(&mut self.services, a, b)
            }
            95 => {
                require(self.contexts.len() < LIMIT, -11)?;
                self.contexts.push(self.services.clone());
                Ok(self.contexts.len() as i64 - 1)
            }
            96 | 97 => {
                let ctx = self.contexts.get(count(a)?).ok_or_else(|| err(-4))?;
                let mut next = if op == 96 {
                    self.services.clone()
                } else {
                    Values::new()
                };
                next.extend(ctx);
                require(next.len() <= LIMIT, -11)?;
                self.services = next;
                Ok(self.services.len() as i64)
            }
            98 => {
                let ctx = self.contexts.get_mut(count(a)?).ok_or_else(|| err(-4))?;
                let next = ctx
                    .iter()
                    .map(|(&k, &v)| Ok((k, add(v, b)?)))
                    .collect::<Result<Values, EffectResult>>()?;
                *ctx = next;
                Ok(ctx.len() as i64)
            }
            99 => self.run(b, get(&self.services, a)?),
            101 => self.open(),
            102..=104 => {
                let cleanup = if op == 102 { a } else { b };
                let release = self.plans.get(&cleanup).cloned().ok_or_else(|| err(-4))?;
                let scope = self.frames.last().ok_or_else(|| err(-2))?;
                require(scope.finalizers.len() < LIMIT, -11)?;
                let x = if op == 102 { cleanup } else { self.run(a, 0)? };
                self.frames
                    .last_mut()
                    .ok_or_else(|| err(-2))?
                    .finalizers
                    .push(release);
                Ok(x)
            }
            105 => self.close(),
            106 => {
                self.open()?;
                let r = self.run(a, 0);
                let closed = self.close();
                if let Err(e) = closed {
                    return Err(result(r).with_cleanup(e.status));
                }
                r
            }
            107 => Ok(self.releases),
            108 => {
                require(self.plans.contains_key(&b), -4)?;
                put(&mut self.layers, a, b)
            }
            109 => {
                let x = self.run(get(&self.layers, a)?, 0)?;
                put(&mut self.services, a, x)
            }
            // References, optimistic transactions and coordination
            110 => self.store(a, b),
            111 => get(&self.refs, a),
            112 => self.store(a, add(get(&self.refs, a)?, b)?),
            113 => {
                if get(&self.refs, 0)? != a {
                    return Ok(0);
                }
                self.store(0, b)?;
                Ok(1)
            }
            114 => {
                require(self.tx.is_none(), -2)?;
                self.tx = Some((self.revision, self.refs.clone()));
                Ok(self.revision)
            }
            115 => put(&mut self.tx.as_mut().ok_or_else(|| err(-2))?.1, a, b),
            116 => get(&self.tx.as_ref().ok_or_else(|| err(-2))?.1, a),
            117 => {
                require(self.tx.is_some(), -2)?;
                self.tx = Some((self.revision, self.refs.clone()));
                Ok(self.revision)
            }
            118 => {
                let (version, values) = self.tx.as_ref().ok_or_else(|| err(-2))?;
                require(*version == self.revision, -12)?;
                self.revision = add(self.revision, 1)?;
                self.refs = values.clone();
                self.tx = None;
                Ok(self.revision)
            }
            119 => {
                require(self.tx.take().is_some(), -2)?;
                Ok(0)
            }
            120 => {
                count(a)?;
                require(a > 0 && self.available == self.permits, -3)?;
                self.permits = a;
                self.available = a;
                Ok(a)
            }
            121 => {
                require(a > 0 && a <= self.permits, -3)?;
                require(self.available >= a, -8)?;
                self.available -= a;
                Ok(self.available)
            }
            122 => {
                require(a > 0 && a <= self.permits - self.available, -3)?;
                self.available += a;
                Ok(self.available)
            }
            123 => {
                self.deferred = None;
                Ok(0)
            }
            124 | 125 => {
                require(self.deferred.is_none(), -2)?;
                self.deferred = Some(Effect::from_status(
                    if op == 124 {
                        0
                    } else if a == 0 {
                        -1
                    } else {
                        a
                    },
                    a,
                ));
                Ok(1)
            }
            126 => value(self.deferred.ok_or_else(|| err(-8))?),
            // Bounded FIFO, fan-out and stream transforms
            127 => {
                let size = count(a)?;
                require(size > 0, -3)?;
                require(self.capacity == 0, -2)?;
                self.capacity = size;
                Ok(a)
            }
            128 => {
                require(self.capacity != 0, -2)?;
                require(self.queue.len() < self.capacity, -11)?;
                self.queue.push_back(a);
                Ok(self.queue.len() as i64)
            }
            129 => {
                require(self.capacity != 0, -2)?;
                self.queue.pop_front().ok_or_else(|| err(-8))
            }
            130 => {
                require(self.capacity != 0, -2)?;
                Ok(self.queue.len() as i64)
            }
            131 => {
                self.capacity = 0;
                self.queue.clear();
                Ok(0)
            }
            132 => {
                require(self.topics.len() < LIMIT, -11)?;
                self.next_sub = add(self.next_sub, 1)?;
                self.topics.insert(self.next_sub, VecDeque::new());
                Ok(self.next_sub)
            }
            133 => {
                require(self.topics.values().all(|q| q.len() < LIMIT), -11)?;
                for q in self.topics.values_mut() {
                    q.push_back(a);
                }
                Ok(self.topics.len() as i64)
            }
            134 => self
                .topics
                .get_mut(&a)
                .ok_or_else(|| err(-2))?
                .pop_front()
                .ok_or_else(|| err(-8)),
            135 => Ok(i64::from(self.topics.remove(&a).is_some())),
            136 => {
                self.stream = (0..count(b)?)
                    .map(|i| add(a, i as i64))
                    .collect::<Result<_, _>>()?;
                Ok(b)
            }
            137 => {
                self.stream = self
                    .stream
                    .iter()
                    .map(|&x| value(Effect::succeed(x).map(a, b)))
                    .collect::<Result<_, _>>()?;
                Ok(self.stream.len() as i64)
            }
            138 => {
                self.stream.retain(|&x| x >= a);
                Ok(self.stream.len() as i64)
            }
            139 => {
                self.stream.truncate(count(a)?);
                Ok(self.stream.len() as i64)
            }
            140 => {
                self.stream.drain(0..count(a)?.min(self.stream.len()));
                Ok(self.stream.len() as i64)
            }
            141 => self
                .stream
                .iter()
                .try_fold(a, |acc, &x| value(Effect::succeed(acc).map(b, x))),
            142 => index(&self.stream, a),
            143 => {
                require(self.capacity != 0, -2)?;
                require(self.queue.len() + self.stream.len() <= self.capacity, -11)?;
                self.queue.extend(&self.stream);
                Ok(self.queue.len() as i64)
            }
            144 => self.stream.first().copied().ok_or_else(|| err(-4)),
            145 => self
                .stream
                .iter()
                .copied()
                .find(|&x| x >= a)
                .ok_or_else(|| err(-4)),
            146 => {
                let x = prior?;
                require(x >= a, -4)?;
                self.run(b, x)
            }
            147 => {
                require(a <= b, -3)?;
                self.bounds = Some((a, b));
                Ok(0)
            }
            148 | 149 => {
                let (lo, hi) = self.bounds.ok_or_else(|| err(-2))?;
                require((lo..=hi).contains(&a), -7)?;
                Ok(a)
            }
            // Cooperative fibers and interruption
            150..=153 => {
                let scope = match op {
                    151 => -1,
                    152 => self.frames.last().ok_or_else(|| err(-2))?.id,
                    153 => {
                        require(self.frames.iter().any(|f| f.id == b), -2)?;
                        b
                    }
                    _ => 0,
                };
                self.spawn(a, if op == 153 { 0 } else { b }, scope, 0)
            }
            154 => Ok(self.next_fiber),
            155 => self.join(a),
            156 => {
                let f = self.fibers.get_mut(&a).ok_or_else(|| err(-2))?;
                if f.done.is_some() {
                    return Ok(0);
                }
                f.cancelled = true;
                if f.masked {
                    return Ok(0);
                }
                f.done = Some(err(-10));
                if self.supervise {
                    self.completed += 1;
                }
                Ok(1)
            }
            157 => {
                let ids: Vec<_> = self
                    .fibers
                    .iter()
                    .filter(|(_, f)| f.scope >= 0)
                    .map(|(&k, _)| k)
                    .collect();
                let mut first = None;
                for &id in &ids {
                    if let Err(e) = self.join(id) {
                        first.get_or_insert(e);
                    }
                }
                first.map_or(Ok(ids.len() as i64), Err)
            }
            158 => {
                self.supervise = a != 0;
                Ok(a)
            }
            159 => Ok(self.completed),
            160..=163 => {
                if op >= 162 {
                    require(self.masks.len() < LIMIT, -11)?;
                    self.masks.push(self.masked)
                }
                self.masked = op % 2 != 0;
                Ok(i64::from(self.masked))
            }
            164 => {
                self.masked = self.masks.pop().ok_or_else(|| err(-2))?;
                Ok(i64::from(self.masked))
            }
            165 => Ok(i64::from(
                self.fibers
                    .get(&self.next_fiber)
                    .is_some_and(|f| f.cancelled),
            )),
            166..=171 => {
                let input = if op % 2 == 1 {
                    get(&self.services, b)?
                } else {
                    0
                };
                let id = self.spawn(a, 0, 0, input)?;
                if op < 168 {
                    return Ok(id);
                }
                let r = self.join(id);
                if op >= 170 {
                    Ok(result(r).status)
                } else {
                    r
                }
            }
            172 => self.run(a, prior?),
            173 => value(Effect::from_status(a, b)),
            174 => {
                let x = self.run(a, 0)?;
                self.run(b, x)
            }
            175 => self.run(a, get(&self.services, b)?),
            176 => {
                let x = self.join(a)?;
                self.run(b, x)
            }
            177 => self.join(a),
            // Structured event data, tracing and counters
            180 => {
                require((0..=5).contains(&a), -3)?;
                self.min_level = a;
                Ok(a)
            }
            181 | 182 => {
                require(op == 181 || !self.frames.is_empty(), -2)?;
                put(&mut self.annotations, a, b)
            }
            183 => self.log(a, b),
            184..=189 => self.log(op - 184, a),
            190 => self.log(2, a),
            191 => Ok(self.logs.len() as i64),
            192 => Ok(self.logs.get(count(a)?).ok_or_else(|| err(-3))?.message),
            193 => get(&self.logs.last().ok_or_else(|| err(-4))?.attrs, a),
            194 => {
                self.span(a)?;
                self.log(2, a)
            }
            195 => {
                self.tracing_off = a == 0;
                Ok(a)
            }
            196 => {
                self.time_off = a == 0;
                Ok(a)
            }
            197 | 198 => {
                require(op == 197 || !self.frames.is_empty(), -2)?;
                self.span(a)
            }
            199 => Ok(self.current),
            200 => Ok(self.spans.get(&self.current).ok_or_else(|| err(-4))?.parent),
            201 => put(
                &mut self
                    .spans
                    .get_mut(&self.current)
                    .ok_or_else(|| err(-4))?
                    .attrs,
                a,
                b,
            ),
            202 => get(
                &self.spans.get(&self.current).ok_or_else(|| err(-4))?.attrs,
                a,
            ),
            203 => {
                require(self.spans.contains_key(&a) && a != self.current, -3)?;
                let s = self.spans.get_mut(&self.current).ok_or_else(|| err(-4))?;
                require(s.links.len() < LIMIT, -11)?;
                s.links.push(a);
                Ok(s.links.len() as i64)
            }
            204 => Ok(self
                .spans
                .get(&self.current)
                .ok_or_else(|| err(-4))?
                .links
                .len() as i64),
            205 => {
                require(
                    a == 0 || self.spans.get(&a).is_some_and(|s| s.duration.is_none()),
                    -4,
                )?;
                self.current = a;
                Ok(a)
            }
            206 => self.end_span(),
            207 | 208 => {
                require(op == 207 || !self.frames.is_empty(), -2)?;
                let id = self.span(a)?;
                let r = self.run(b, id);
                if id != 0 {
                    self.end_span()?;
                }
                r
            }
            209 => self.run(a, self.current),
            210 => self
                .spans
                .get(&a)
                .and_then(|s| s.duration)
                .ok_or_else(|| err(-4)),
            211..=215 => {
                let delta = match op {
                    211 => b,
                    212 => self
                        .spans
                        .get(&b)
                        .and_then(|s| s.duration)
                        .ok_or_else(|| err(-4))?,
                    213 => i64::from(last.ok()),
                    214 => i64::from(last.is_failure()),
                    _ => i64::from(last.is_defect()),
                };
                let x = add(self.metrics.get(&a).copied().unwrap_or(0), delta)?;
                put(&mut self.metrics, a, x)
            }
            216 => get(&self.metrics, a),
            217 => {
                self.report = a != 0;
                Ok(a)
            }
            218 => Ok(self.errors),
            219..=221 => {
                let log = self.logs.get(count(a)?).ok_or_else(|| err(-3))?;
                Ok(match op {
                    219 => log.level,
                    220 => log.span,
                    _ => log.time,
                })
            }
            222 => Ok(self.spans.get(&a).ok_or_else(|| err(-4))?.label),
            223 => self.run(a, self.now),
            224 => {
                let cleanup = result(self.run(a, last.status));
                value(last.with_cleanup(cleanup.status))
            }
            // Atomic with respect to the reference store. The plan cannot yield.
            225 => {
                require(self.tx.is_none(), -2)?;
                let saved = self.refs.clone();
                let revision = self.revision;
                let out = self.run(a, b);
                if out.is_err() {
                    self.refs = saved;
                    self.revision = revision;
                }
                out
            }
            226 => put(&mut self.span_defaults, a, b),
            227 => Ok(self
                .spans
                .get(&self.current)
                .ok_or_else(|| err(-4))?
                .attrs
                .len() as i64),
            228 => Ok(i64::from(self.plans.contains_key(&a))),
            229 | 230 => {
                let code = self.run(a, 0)?;
                Err(if op == 230 && b != 0 {
                    Effect::die(code)
                } else {
                    err(code)
                })
            }
            231 => {
                let id = self.span(a)?;
                let out = self.run(a, b);
                if id != 0 {
                    self.end_span()?;
                }
                out
            }
            232 => self.run(a, b),
            233 => self.run(a, prior?),
            234 | 235 => {
                if op == 234 && last.is_defect() {
                    return prior;
                }
                Ok(if last.ok() { b } else { a })
            }
            _ => Err(err(-3)),
        }
    }
}

#[derive(Default)]
pub struct Sessions {
    objects: Map<i64, Object>,
    next: i64,
    states: Map<i64, (State, EffectResult)>,
}
impl Sessions {
    pub fn open(&mut self) -> i64 {
        if self.states.len() >= LIMIT {
            return -9;
        }
        let Some(id) = self.next.checked_add(1) else {
            return -9;
        };
        self.next = id;
        self.states
            .insert(id, (State::default(), Effect::succeed(0)));
        id
    }
    pub fn close(&mut self, id: i64) -> i64 {
        let Some((mut state, _)) = self.states.remove(&id) else {
            return -2;
        };
        self.objects.retain(|_, o| o.owner != id);
        let mut status = 0;
        while !state.frames.is_empty() {
            if let Err(r) = state.close() {
                if status == 0 {
                    status = r.status;
                }
            }
        }
        status
    }
    pub fn call(&mut self, id: i64, op: i64, a: i64, b: i64) -> EffectResult {
        let Some((state, last)) = self.states.get_mut(&id) else {
            return err(-2);
        };
        if !matches!(op, 30..=32) {
            state.reason = None
        }
        *last = result(state.step(op, a, b, *last));
        if state.report && !last.ok() {
            state.errors = state.errors.saturating_add(1);
        }
        *last
    }
    pub fn field(&self, id: i64, field: i64) -> i64 {
        let r = self
            .states
            .get(&id)
            .map(|s| s.1)
            .or_else(|| self.objects.get(&id).map(|o| o.last))
            .unwrap_or_else(|| err(-2));
        match field {
            0 => r.status,
            1 => r.value,
            2 => r.cleanup_status,
            3 => r.defect,
            _ => -3,
        }
    }
    pub fn dispatch(&mut self, id: i64, op: i64, a: i64, b: i64) -> i64 {
        match op {
            0 => self.open(),
            1 => self.close(id),
            240..=254 => {
                let r = self.object(id, op, a, b);
                if r.status != 0 || matches!(op, 241..=244) {
                    r.status
                } else {
                    r.value
                }
            }
            _ => self.call(id, op, a, b).status,
        }
    }
}

// All edges are arena IDs. A cycle never holds a Rust reference count alive.
// IDs and session handles use one monotonic counter and cannot alias after collection.
#[derive(Clone, Copy)]
enum Property {
    Number(i64),
    Flag(bool),
    Ref(i64),
}
struct Object {
    owner: i64,
    fields: Map<i64, Property>,
    bytes: Vec<u8>,
    last: EffectResult,
}
impl Sessions {
    fn object_command(&mut self, id: i64, op: i64, key: i64, value: i64) -> Outcome {
        match op {
            240 => {
                require(self.states.contains_key(&id), -2)?;
                require(self.objects.len() < 4096, -11)?;
                let handle = add(self.next, 1)?;
                self.next = handle;
                self.objects.insert(
                    handle,
                    Object {
                        owner: id,
                        fields: Map::new(),
                        bytes: vec![],
                        last: Effect::succeed(0),
                    },
                );
                Ok(handle)
            }
            253 => {
                require(self.states.contains_key(&id), -2)?;
                Ok(self.next)
            }
            248 | 249 | 254 => {
                require(self.states.contains_key(&id), -2)?;
                let before = self.objects.values().filter(|o| o.owner == id).count();
                if op == 249 {
                    return Ok(before as i64);
                }
                // A region can add edges to any older object. Follow all such
                // edges, including those created through captured aliases. An
                // inner region must never invalidate its parent's temporaries.
                let mut pending = if op == 254 {
                    require(key >= id && key <= self.next, -2)?;
                    self.objects
                        .range(..=key)
                        .filter_map(|(&h, o)| (o.owner == id).then_some(h))
                        .collect::<Vec<_>>()
                } else {
                    require(self.objects.get(&key).is_some_and(|o| o.owner == id), -2)?;
                    vec![key]
                };
                let mut marked = pending
                    .iter()
                    .copied()
                    .collect::<std::collections::BTreeSet<_>>();
                while let Some(handle) = pending.pop() {
                    let node = self.objects.get(&handle).ok_or_else(|| err(-2))?;
                    for field in node.fields.values() {
                        if let Property::Ref(next) = field {
                            if marked.insert(*next) {
                                pending.push(*next)
                            }
                        }
                    }
                }
                self.objects
                    .retain(|handle, obj| obj.owner != id || marked.contains(handle));
                Ok((before - marked.len()) as i64)
            }
            _ => {
                let owner = self.objects.get(&id).ok_or_else(|| err(-2))?.owner;
                if op == 243 {
                    require(
                        self.objects.get(&value).is_some_and(|o| o.owner == owner),
                        -2,
                    )?
                }
                let node = self.objects.get_mut(&id).ok_or_else(|| err(-2))?;
                match op {
                    241..=243 => {
                        require(
                            node.fields.len() < 256 || node.fields.contains_key(&key),
                            -11,
                        )?;
                        let property = match op {
                            241 => Property::Number(value),
                            242 => {
                                require(matches!(value, 0 | 1), -3)?;
                                Property::Flag(value == 1)
                            }
                            _ => Property::Ref(value),
                        };
                        node.fields.insert(key, property);
                        Ok(value)
                    }
                    244..=246 => {
                        let prop = node.fields.get(&key).ok_or_else(|| err(-4))?;
                        match (op, prop) {
                            (244, Property::Number(n)) => Ok(*n),
                            (244, Property::Flag(b)) => Ok(i64::from(*b)),
                            (245, Property::Number(_)) => Ok(1),
                            (245, Property::Flag(_)) => Ok(2),
                            (245, Property::Ref(_)) => Ok(3),
                            (246, Property::Ref(other)) => Ok(*other),
                            _ => Err(err(-3)),
                        }
                    }
                    247 => Ok(i64::from(node.fields.remove(&key).is_some())),
                    250 => {
                        require(node.bytes.len() < 16384, -11)?;
                        node.bytes.push(u8::try_from(key).map_err(|_| err(-3))?);
                        Ok(node.bytes.len() as i64)
                    }
                    251 => node
                        .bytes
                        .get(usize::try_from(key).map_err(|_| err(-3))?)
                        .map(|x| i64::from(*x))
                        .ok_or_else(|| err(-4)),
                    252 => Ok(node.bytes.len() as i64),
                    _ => Err(err(-3)),
                }
            }
        }
    }
    pub fn object(&mut self, id: i64, op: i64, key: i64, value: i64) -> EffectResult {
        let reply = result(self.object_command(id, op, key, value));
        if let Some(o) = self.objects.get_mut(&id) {
            o.last = reply;
        }
        reply
    }
}
