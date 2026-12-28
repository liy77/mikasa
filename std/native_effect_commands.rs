#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectRuntime {
    pub handle: i64,
}
fn runtime_sessions() -> &'static Mutex<effect_runtime::Sessions> {
    static SESSIONS: OnceLock<Mutex<effect_runtime::Sessions>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(effect_runtime::Sessions::default()))
}
impl EffectRuntime {
    pub fn open() -> Self {
        Self {
            handle: runtime_sessions()
                .lock()
                .map(|mut s| s.open())
                .unwrap_or(-9),
        }
    }
    pub fn close(&self) -> i64 {
        runtime_sessions()
            .lock()
            .map(|mut s| s.close(self.handle))
            .unwrap_or(-2)
    }
    fn command(&self, op: i64, a: i64, b: i64) -> EffectResult {
        runtime_sessions()
            .lock()
            .map(|mut s| s.call(self.handle, op, a, b))
            .unwrap_or_else(|_| Effect::fail(-2))
    }
}
macro_rules! runtime_commands {
    ($($name:ident($($arg:ident),*) = $op:literal;)+) => {
        impl EffectRuntime {
            $(pub fn $name(&self, $($arg:i64),*) -> EffectResult {
                let args=[$($arg,)*0,0];
                self.command($op,args[0],args[1])
            })+
        }
    };
}
runtime_commands! {
    succeed(value) = 10;
    fail(code) = 11;
    die(code) = 12;
    map_eager(op, operand) = 13;
    map_error_eager(code) = 14;
    map_both_eager(delta, code) = 15;
    catch_eager(value) = 16;
    match_eager(failure, success) = 17;
    match_cause_eager(failure, success) = 18;
    flip() = 19;
    succeed_none() = 20;
    succeed_some(value) = 21;
    option() = 22;
    from_nullish_or(present, value) = 23;
    get_or_else(fallback) = 24;
    is_some() = 25;
    as_some() = 26;
    transpose_option(code) = 27;
    catch_no_such_element(fallback) = 28;
    fail_reason(tag, reason) = 29;
    catch_reason(reason, fallback) = 30;
    catch_reasons(first, second) = 31;
    unwrap_reason(tag) = 32;
    fail_cause(code, defect) = 33;
    catch_filter(low, high) = 34;
    catch_cause_filter(low, high) = 35;
    tap_cause_if(code, note) = 36;
    tap_cause_filter(low, high) = 37;
    on_error_filter(low, high) = 38;
    on_exit_filter(low, high) = 39;
    bind_to(key) = 40;
    bind(key, delta) = 41;
    let_value(key, value) = 42;
    binding(key) = 43;
    result() = 44;
    suspend(plan, seed) = 50;
    plan_map(op, operand) = 51;
    plan_service(key) = 52;
    plan_fail(code) = 53;
    plan_read(key) = 54;
    plan_write(key) = 55;
    plan_recover(fallback) = 56;
    plan_log(level) = 57;
    plan_input() = 58;
    run_sync(plan, input) = 59;
    flat_map_eager(plan) = 60;
    flatten() = 61;
    zip(left, right) = 62;
    zip_at(index) = 63;
    gen(first, second) = 64;
    run_sync_exit(plan, input) = 65;
    run_sync_with(plan, key) = 66;
    run_sync_exit_with(plan, key) = 67;
    match_effect_eager(failure, success) = 68;
    match_cause_effect_eager(failure, success) = 69;
    cached(plan) = 70;
    cached_with_ttl(plan, ttl_ms) = 71;
    invalidate(plan) = 72;
    cache_hits() = 73;
    with_execution_plan(first, fallback) = 74;
    request(key, plan) = 75;
    request_unsafe(key, plan) = 76;
    clear_requests() = 77;
    replicate(plan, times) = 78;
    repeat_or_else(times, fallback) = 79;
    schedule(plan, times) = 80;
    schedule_from(start, spacing) = 81;
    timed(plan, duration) = 82;
    clock() = 83;
    advance(ms) = 84;
    timeout_option(delay_ms, deadline_ms) = 85;
    never() = 86;
    yield_now() = 87;
    yield_now_with(ms) = 88;
    provide_service(key, value) = 90;
    provide_service_effect(key, plan) = 91;
    service(key) = 92;
    service_option(key) = 93;
    update_service(key, delta) = 94;
    context() = 95;
    provide_context(id) = 96;
    set_context(id) = 97;
    update_context(id, delta) = 98;
    context_with(key, plan) = 99;
    update_service_scoped(key, delta) = 100;
    open_scope() = 101;
    add_finalizer(plan) = 102;
    acquire_release(acquire, release) = 103;
    acquire_disposable(acquire, release) = 104;
    close_scope() = 105;
    scoped_with(plan) = 106;
    release_count() = 107;
    layer(key, plan) = 108;
    provide(key) = 109;
    ref_set(key, value) = 110;
    ref_get(key) = 111;
    ref_update(key, delta) = 112;
    compare_and_set(expected, value) = 113;
    tx_begin() = 114;
    tx_set(key, value) = 115;
    tx_get(key) = 116;
    tx_retry() = 117;
    tx_commit() = 118;
    tx_rollback() = 119;
    semaphore(permits) = 120;
    acquire(permits) = 121;
    release(permits) = 122;
    deferred() = 123;
    resolve(value) = 124;
    reject(code) = 125;
    await_deferred() = 126;
    queue(capacity) = 127;
    offer(value) = 128;
    take() = 129;
    queue_size() = 130;
    shutdown() = 131;
    subscribe() = 132;
    publish(value) = 133;
    receive(subscriber) = 134;
    unsubscribe(subscriber) = 135;
    stream(first, count) = 136;
    stream_map(op, operand) = 137;
    stream_filter(minimum) = 138;
    stream_take(count) = 139;
    stream_drop(count) = 140;
    stream_fold(initial, op) = 141;
    stream_at(index) = 142;
    stream_to_queue() = 143;
    head() = 144;
    find_first_filter(minimum) = 145;
    filter_map_effect(minimum, plan) = 146;
    schema(minimum, maximum) = 147;
    decode(value) = 148;
    encode(value) = 149;
    fork_child(plan, delay_ms) = 150;
    fork_detach(plan, delay_ms) = 151;
    fork_scoped(plan, delay_ms) = 152;
    fork_in(plan, scope) = 153;
    fiber_id() = 154;
    join(fiber) = 155;
    interrupt_fiber(fiber) = 156;
    await_all_children() = 157;
    with_supervisor(enabled) = 158;
    completed() = 159;
    interruptible() = 160;
    uninterruptible() = 161;
    interruptible_mask() = 162;
    uninterruptible_mask() = 163;
    restore_mask() = 164;
    abort_signal() = 165;
    run_fork(plan) = 166;
    run_fork_with(plan, key) = 167;
    run_promise(plan) = 168;
    run_promise_with(plan, key) = 169;
    run_promise_exit(plan) = 170;
    run_promise_exit_with(plan, key) = 171;
    callback(plan) = 172;
    effectify(code, value) = 173;
    run_callback(plan, callback) = 174;
    run_callback_with(plan, key) = 175;
    with_fiber(fiber, plan) = 176;
    with_fiber_succeed(fiber) = 177;
    forever(plan, budget) = 178;
    with_logger(minimum) = 180;
    annotate_logs(key, value) = 181;
    annotate_logs_scoped(key, value) = 182;
    log_with_level(level, value) = 183;
    log_trace(value) = 184;
    log_debug(value) = 185;
    log_info(value) = 186;
    log_warning(value) = 187;
    log_error(value) = 188;
    log_fatal(value) = 189;
    log(value) = 190;
    log_count() = 191;
    log_at(index) = 192;
    log_annotation(key) = 193;
    with_log_span(label) = 194;
    with_tracer(enabled) = 195;
    with_tracer_timing(enabled) = 196;
    make_span(label) = 197;
    make_span_scoped(label) = 198;
    current_span() = 199;
    current_parent_span() = 200;
    annotate_current_span(key, value) = 201;
    span_annotation(key) = 202;
    link_spans(id) = 203;
    span_links() = 204;
    with_parent_span(id) = 205;
    end_span() = 206;
    with_span(label, plan) = 207;
    with_span_scoped(label, plan) = 208;
    use_span(plan) = 209;
    span_duration(id) = 210;
    track(key, delta) = 211;
    track_duration(key, span) = 212;
    track_successes(key) = 213;
    track_errors(key) = 214;
    track_defects(key) = 215;
    metric(key) = 216;
    with_error_reporting(enabled) = 217;
    error_count() = 218;
    log_level(index) = 219;
    log_span(index) = 220;
    log_time(index) = 221;
    span_label(id) = 222;
    clock_with(plan) = 223;
    on_exit_primitive(cleanup) = 224;
    tx(plan, input) = 225;
    annotate_spans(key, value) = 226;
    span_annotations() = 227;
    is_effect(plan) = 228;
    fail_sync(plan) = 229;
    fail_cause_sync(plan, defect) = 230;
    fn_traced(plan, input) = 231;
    fn_untraced(plan, input) = 232;
    fn_untraced_eager(plan) = 233;
    match_value(failure, success) = 234;
    match_cause(failure, success) = 235;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FxHeap {
    pub handle: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FxObject {
    pub id: i64,
}
fn heap_dispatch(id: i64, op: i64, a: i64, b: i64) -> i64 {
    runtime_sessions()
        .lock()
        .map(|mut s| s.dispatch(id, op, a, b))
        .unwrap_or(-2)
}
impl FxHeap {
    pub fn open() -> Self {
        Self {
            handle: heap_dispatch(0, 0, 0, 0),
        }
    }
    pub fn alloc(&self) -> FxObject {
        FxObject {
            id: heap_dispatch(self.handle, 240, 0, 0),
        }
    }
    pub fn collect(&self, root: FxObject) -> i64 {
        heap_dispatch(self.handle, 248, root.id, 0)
    }
    pub fn size(&self) -> i64 {
        heap_dispatch(self.handle, 249, 0, 0)
    }
    pub fn close(&self) -> i64 {
        heap_dispatch(self.handle, 1, 0, 0)
    }
}
impl FxObject {
    pub fn put(&self, key: i64, value: i64) -> i64 {
        heap_dispatch(self.id, 241, key, value)
    }
    pub fn flag(&self, key: i64, value: bool) -> i64 {
        heap_dispatch(self.id, 242, key, i64::from(value))
    }
    pub fn link(&self, key: i64, other: Self) -> i64 {
        heap_dispatch(self.id, 243, key, other.id)
    }
    pub fn read(&self, key: i64) -> EffectResult {
        runtime_sessions()
            .lock()
            .map(|mut s| s.object(self.id, 244, key, 0))
            .unwrap_or_else(|_| Effect::fail(-2))
    }
    pub fn kind(&self, key: i64) -> i64 {
        heap_dispatch(self.id, 245, key, 0)
    }
    pub fn child(&self, key: i64) -> Self {
        Self {
            id: heap_dispatch(self.id, 246, key, 0),
        }
    }
    pub fn remove(&self, key: i64) -> i64 {
        heap_dispatch(self.id, 247, key, 0)
    }
    pub fn append_byte(&self, byte: i64) -> i64 {
        heap_dispatch(self.id, 250, byte, 0)
    }
    pub fn byte_at(&self, index: i64) -> i64 {
        heap_dispatch(self.id, 251, index, 0)
    }
    pub fn byte_len(&self) -> i64 {
        heap_dispatch(self.id, 252, 0, 0)
    }
}
