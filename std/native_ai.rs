use std::sync::{Mutex, MutexGuard, OnceLock};
fn ai_registry() -> MutexGuard<'static, AiRegistry> {
    static REGISTRY: OnceLock<Mutex<AiRegistry>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| Mutex::new(AiRegistry::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}
fn ai_status(result: Result<i64, String>) -> i64 {
    result.unwrap_or(-1)
}

#[derive(Clone, Copy)]
pub struct AiClient {
    handle: i64,
}
#[derive(Clone, Copy)]
pub struct AiResult {
    handle: i64,
}
#[derive(Clone, Copy)]
pub struct AiStream {
    handle: i64,
}

#[allow(non_snake_case)]
impl AiClient {
    pub fn create(endpoint: &str, model: &str) -> Self {
        Self {
            handle: ai_status(ai_registry().create(endpoint, model)),
        }
    }
    pub fn valid(&self) -> bool {
        ai_registry().meta(self.handle, 0) == Ok(0)
    }
    pub fn apiKey(&self, key: &str) -> i64 {
        ai_status(ai_registry().configure(self.handle, 0, key))
    }
    pub fn system(&self, prompt: &str) -> i64 {
        ai_status(ai_registry().configure(self.handle, 1, prompt))
    }
    pub fn schema(&self, schema_json: &str) -> i64 {
        ai_status(ai_registry().configure(self.handle, 2, schema_json))
    }
    pub fn timeout(&self, milliseconds: i64) -> i64 {
        ai_status(ai_registry().number(self.handle, 0, milliseconds))
    }
    pub fn maxTokens(&self, tokens: i64) -> i64 {
        ai_status(ai_registry().number(self.handle, 1, tokens))
    }
    pub fn temperatureMilli(&self, value: i64) -> i64 {
        ai_status(ai_registry().number(self.handle, 2, value))
    }
    fn result(&self, mode: i64, input: &str) -> AiResult {
        AiResult {
            handle: ai_status(ai_registry().request(self.handle, mode, input)),
        }
    }
    pub fn generateText(&self, prompt: &str) -> AiResult {
        self.result(0, prompt)
    }
    pub fn generateObject(&self, prompt: &str) -> AiResult {
        self.result(1, prompt)
    }
    pub fn streamText(&self, prompt: &str) -> AiStream {
        AiStream {
            handle: ai_status(ai_registry().request(self.handle, 2, prompt)),
        }
    }
    pub fn embed(&self, text: &str) -> AiResult {
        self.result(3, text)
    }
    pub fn chatJson(&self, request_json: &str) -> AiResult {
        self.result(4, request_json)
    }
    pub fn close(&self) -> i64 {
        ai_status(ai_registry().close(self.handle))
    }
}
#[allow(non_snake_case)]
impl AiResult {
    pub fn status(&self) -> i64 {
        ai_status(ai_registry().meta(self.handle, 0))
    }
    pub fn ok(&self) -> bool {
        ai_registry().meta(self.handle, 1) == Ok(1)
    }
    fn field(&self, field: i64) -> String {
        ai_registry().field(self.handle, field).unwrap_or_default()
    }
    pub fn text(&self) -> String {
        self.field(0)
    }
    pub fn rawJson(&self) -> String {
        self.field(1)
    }
    pub fn promptTokens(&self) -> i64 {
        ai_status(ai_registry().meta(self.handle, 3))
    }
    pub fn completionTokens(&self) -> i64 {
        ai_status(ai_registry().meta(self.handle, 4))
    }
    pub fn totalTokens(&self) -> i64 {
        ai_status(ai_registry().meta(self.handle, 5))
    }
    pub fn usageJson(&self) -> String {
        self.field(2)
    }
    pub fn toolCallsJson(&self) -> String {
        self.field(3)
    }
    pub fn outputJson(&self) -> String {
        self.field(4)
    }
    pub fn embeddingJson(&self) -> String {
        self.field(5)
    }
    pub fn error(&self) -> String {
        ai_registry()
            .field(self.handle, 6)
            .unwrap_or_else(|_| "AI: invalid result".into())
    }
    pub fn finishReason(&self) -> String {
        self.field(7)
    }
    pub fn close(&self) -> i64 {
        ai_status(ai_registry().close(self.handle))
    }
}
#[allow(non_snake_case)]
impl AiStream {
    pub fn status(&self) -> i64 {
        ai_status(ai_registry().meta(self.handle, 0))
    }
    pub fn ok(&self) -> bool {
        ai_registry().meta(self.handle, 1) == Ok(1)
    }
    pub fn done(&self) -> bool {
        ai_registry().meta(self.handle, 2) != Ok(0)
    }
    pub fn nextText(&self) -> String {
        ai_registry().next(self.handle, true).unwrap_or_default()
    }
    pub fn nextEvent(&self) -> String {
        ai_registry().next(self.handle, false).unwrap_or_default()
    }
    pub fn lastEvent(&self) -> String {
        ai_registry().field(self.handle, 1).unwrap_or_default()
    }
    pub fn error(&self) -> String {
        ai_registry()
            .field(self.handle, 6)
            .unwrap_or_else(|_| "AI: invalid stream".into())
    }
    pub fn close(&self) -> i64 {
        ai_status(ai_registry().close(self.handle))
    }
}
