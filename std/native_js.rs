use __mikasa_js_host::State;
use std::sync::{Arc, Mutex};
type JsStateRef = Arc<Mutex<State>>;
fn fresh() -> JsStateRef {
    Arc::new(Mutex::new(State::default()))
}
fn with<T>(s: &JsStateRef, f: impl FnOnce(&mut State) -> T) -> T {
    f(&mut s.lock().unwrap_or_else(|e| e.into_inner()))
}
#[derive(Clone)]
pub struct JavaScript {
    state: JsStateRef,
    handle: i64,
}
#[derive(Clone)]
pub struct JsResult {
    state: JsStateRef,
    handle: i64,
}
#[derive(Clone)]
pub struct JsModule {
    state: JsStateRef,
    handle: i64,
}
#[derive(Clone)]
pub struct JsValue {
    state: JsStateRef,
    handle: i64,
}
fn text(s: &JsStateRef, id: i64, field: i64) -> String {
    with(s, |state| state.text(id, field)).unwrap_or_default()
}
#[allow(non_snake_case)]
impl JavaScript {
    pub fn node() -> Self {
        Self::withRuntime("node", "node")
    }
    pub fn bun() -> Self {
        Self::withRuntime("bun", "bun")
    }
    pub fn deno() -> Self {
        Self::withRuntime("deno", "deno")
    }
    pub fn withExecutable(spec: &str) -> Self {
        let state = fresh();
        let handle = with(&state, |s| s.runtime(spec, -1));
        Self { state, handle }
    }
    pub fn withRuntime(kind: &str, executable: &str) -> Self {
        let code = match kind {
            "node" => 0,
            "bun" => 1,
            "deno" => 2,
            _ => -2,
        };
        let state = fresh();
        let handle = with(&state, |s| s.runtime(executable, code));
        Self { state, handle }
    }
    pub fn valid(&self) -> bool {
        with(&self.state, |s| s.valid_runtime(self.handle))
    }
    pub fn status(&self) -> i64 {
        if self.handle < 0 {
            self.handle
        } else if self.valid() {
            0
        } else {
            -7
        }
    }
    pub fn executablePath(&self) -> String {
        text(&self.state, self.handle, 4)
    }
    pub fn runtimeName(&self) -> String {
        text(&self.state, self.handle, 5)
    }
    pub fn require(&self, path: &str, timeout: i64) -> JsModule {
        let handle = with(&self.state, |s| s.load(self.handle, path, timeout));
        JsModule {
            state: self.state.clone(),
            handle,
        }
    }
    fn run(&self, mode: i64, script: &str, arg: &str, input: &[u8], timeout: i64) -> JsResult {
        let handle = with(&self.state, |s| {
            s.run(self.handle, mode, script, arg, input, timeout)
        });
        JsResult {
            state: self.state.clone(),
            handle,
        }
    }
    pub fn eval(&self, script: &str, timeout: i64) -> JsResult {
        self.run(0, script, "", &[], timeout)
    }
    pub fn evalWithArg(&self, script: &str, arg: &str, timeout: i64) -> JsResult {
        self.run(1, script, arg, &[], timeout)
    }
    pub fn runFile(&self, path: &str, arg: &str, timeout: i64) -> JsResult {
        self.run(2, path, arg, &[], timeout)
    }
    pub fn evalJson(&self, expression: &str, input_json: &str, timeout: i64) -> JsResult {
        self.run(3, expression, "", input_json.as_bytes(), timeout)
    }
    pub fn evalBytes(&self, script: &str, bytes: Vec<i64>, timeout: i64) -> JsResult {
        let invalid = if bytes.len() > 65536 { -9 } else { 0 };
        if invalid != 0 {
            return JsResult {
                state: self.state.clone(),
                handle: invalid,
            };
        }
        let Ok(input) = bytes
            .into_iter()
            .map(u8::try_from)
            .collect::<Result<Vec<_>, _>>()
        else {
            return JsResult {
                state: self.state.clone(),
                handle: -1,
            };
        };
        self.run(4, script, "", &input, timeout)
    }
    pub fn close(&self) -> i64 {
        with(&self.state, |s| s.close(self.handle, 0))
    }
}
#[allow(non_snake_case)]
impl JsResult {
    fn info(&self, field: i64) -> i64 {
        with(&self.state, |s| s.capture_info(self.handle, field))
    }
    pub fn valid(&self) -> bool {
        self.info(1) == 1
    }
    pub fn status(&self) -> i64 {
        self.info(0)
    }
    pub fn ok(&self) -> bool {
        self.valid() && self.status() == 0
    }
    pub fn stdoutLen(&self) -> i64 {
        self.info(2)
    }
    pub fn stderrLen(&self) -> i64 {
        self.info(3)
    }
    fn bytes(&self, stream: i64, offset: i64, max: i64) -> Result<Vec<u8>, String> {
        with(&self.state, |s| {
            s.capture_bytes(self.handle, stream, offset, max)
        })
        .map_err(|_| "js: invalid output range or closed result".into())
    }
    pub fn stdoutBytes(&self, offset: i64, max: i64) -> Result<Vec<i64>, String> {
        Ok(self
            .bytes(0, offset, max)?
            .into_iter()
            .map(i64::from)
            .collect())
    }
    pub fn stderrBytes(&self, offset: i64, max: i64) -> Result<Vec<i64>, String> {
        Ok(self
            .bytes(1, offset, max)?
            .into_iter()
            .map(i64::from)
            .collect())
    }
    fn text_status(&self, stream: i64, n: i64) -> i64 {
        if n < 0 {
            return n;
        }
        if n > 32768 {
            return -9;
        }
        if self
            .bytes(stream, 0, n)
            .ok()
            .is_some_and(|b| std::str::from_utf8(&b).is_ok())
        {
            0
        } else {
            -10
        }
    }
    pub fn stdoutTextStatus(&self) -> i64 {
        self.text_status(0, self.stdoutLen())
    }
    pub fn stderrTextStatus(&self) -> i64 {
        self.text_status(1, self.stderrLen())
    }
    pub fn stdoutText(&self) -> String {
        self.bytes(0, 0, self.stdoutLen())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default()
    }
    pub fn stderrText(&self) -> String {
        self.bytes(1, 0, self.stderrLen())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default()
    }
    pub fn close(&self) -> i64 {
        with(&self.state, |s| s.close(self.handle, 1))
    }
}
#[allow(non_snake_case)]
impl JsValue {
    fn info(&self, field: i64) -> i64 {
        with(&self.state, |s| s.value_info(self.handle, field))
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    pub fn status(&self) -> i64 {
        self.info(0)
    }
    pub fn kind(&self) -> i64 {
        self.info(1)
    }
    pub fn isUndefined(&self) -> bool {
        self.valid() && self.kind() == 0
    }
    pub fn isNull(&self) -> bool {
        self.valid() && self.kind() == 1
    }
    pub fn isBool(&self) -> bool {
        self.valid() && self.kind() == 2
    }
    pub fn isNumber(&self) -> bool {
        self.valid() && matches!(self.kind(), 3 | 4)
    }
    pub fn isString(&self) -> bool {
        self.valid() && self.kind() == 5
    }
    pub fn isArray(&self) -> bool {
        self.valid() && self.kind() == 6
    }
    pub fn isObject(&self) -> bool {
        self.valid() && self.kind() == 7
    }
    pub fn isBigInt(&self) -> bool {
        self.valid() && self.kind() == 8
    }
    pub fn isBytes(&self) -> bool {
        self.valid() && self.kind() == 9
    }
    pub fn fitsInt(&self) -> bool {
        self.valid() && self.info(5) == 1
    }
    pub fn json(&self) -> String {
        text(&self.state, self.handle, 0)
    }
    pub fn asString(&self) -> String {
        if self.valid() && matches!(self.kind(), 5 | 8) {
            text(&self.state, self.handle, 1)
        } else {
            String::new()
        }
    }
    pub fn asInt(&self) -> Result<i64, String> {
        if self.info(5) == 1 {
            Ok(self.info(2))
        } else {
            Err("js: value is not an i64 integer".into())
        }
    }
    pub fn asBool(&self) -> Result<bool, String> {
        if self.valid() && self.kind() == 2 {
            Ok(self.info(3) == 1)
        } else {
            Err("js: value is not a boolean".into())
        }
    }
    pub fn asFloat(&self) -> f64 {
        f64::from_bits(self.info(4) as u64)
    }
    pub fn error(&self) -> String {
        text(&self.state, self.handle, 2)
    }
    pub fn close(&self) -> i64 {
        with(&self.state, |s| s.close(self.handle, 3))
    }
}
#[allow(non_snake_case)]
impl JsModule {
    pub fn valid(&self) -> bool {
        with(&self.state, |s| s.module_info(self.handle, 1)) == 1
    }
    pub fn status(&self) -> i64 {
        with(&self.state, |s| s.module_info(self.handle, 0))
    }
    pub fn runtimeName(&self) -> String {
        text(&self.state, self.handle, 6)
    }
    pub fn error(&self) -> String {
        text(&self.state, self.handle, 3)
    }
    fn request(&self, op: i64, name: &str, args: &str, timeout: i64, expected: i64) -> JsValue {
        let handle = with(&self.state, |s| {
            s.request(self.handle, op, name, args, timeout, expected)
        });
        JsValue {
            state: self.state.clone(),
            handle,
        }
    }
    pub fn call(&self, name: &str, args: &str, timeout: i64) -> JsValue {
        self.request(0, name, args, timeout, -1)
    }
    pub fn callInt(&self, name: &str, args: &str, timeout: i64) -> JsValue {
        self.request(0, name, args, timeout, 3)
    }
    pub fn callNumber(&self, name: &str, args: &str, timeout: i64) -> JsValue {
        self.request(0, name, args, timeout, 4)
    }
    pub fn callBool(&self, name: &str, args: &str, timeout: i64) -> JsValue {
        self.request(0, name, args, timeout, 2)
    }
    pub fn callString(&self, name: &str, args: &str, timeout: i64) -> JsValue {
        self.request(0, name, args, timeout, 5)
    }
    pub fn call0(&self, name: &str, timeout: i64) -> JsValue {
        self.call(name, "[]", timeout)
    }
    pub fn call0Int(&self, name: &str, timeout: i64) -> JsValue {
        self.callInt(name, "[]", timeout)
    }
    pub fn get(&self, name: &str, timeout: i64) -> JsValue {
        self.request(1, name, "", timeout, -1)
    }
    pub fn exports(&self, timeout: i64) -> JsValue {
        self.request(2, "", "", timeout, 6)
    }
    pub fn setJson(&self, name: &str, value: &str, timeout: i64) -> JsValue {
        self.request(3, name, value, timeout, 2)
    }
    pub fn close(&self) -> i64 {
        with(&self.state, |s| s.close(self.handle, 2))
    }
}
pub fn require(path: &str) -> JsModule {
    requireWithTimeout(path, 5000)
}
#[allow(non_snake_case)]
pub fn requireWithTimeout(path: &str, timeout: i64) -> JsModule {
    let state = fresh();
    let handle = with(&state, |s| s.load(0, path, timeout));
    JsModule { state, handle }
}
