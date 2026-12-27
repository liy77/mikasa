// The classes of @ai as copied handles, over one table for the whole program. Texts are taken
// owned or borrowed: a call may stand where a text is expected.
fn ai_all() -> &'static engine::Handles {
    static ALL: std::sync::OnceLock<engine::Handles> = std::sync::OnceLock::new();
    ALL.get_or_init(engine::Handles::default)
}
#[derive(Clone, Copy)]
pub struct AiClient {
    handle: i64,
}
#[derive(Clone, Copy)]
pub struct AiRequest {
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
macro_rules! ai_texts {
    ($($name:ident($value:ident) = $field:literal;)*) => {
        $(pub fn $name(&self, $value: impl AsRef<str>) -> i64 { ai_all().text(self.handle, $field, $value.as_ref()) })*
    };
}
macro_rules! ai_pairs {
    ($($name:ident($a:ident, $b:ident) = $field:literal;)*) => {
        $(pub fn $name(&self, $a: impl AsRef<str>, $b: impl AsRef<str>) -> i64 { ai_all().text(self.handle, $field, &format!("{}\0{}", $a.as_ref(), $b.as_ref())) })*
    };
}
macro_rules! ai_numbers {
    ($($name:ident($value:ident) = $field:literal;)*) => {
        $(pub fn $name(&self, $value: i64) -> i64 { ai_all().number(self.handle, $field, $value, 0) })*
    };
}
macro_rules! ai_asks {
    ($($name:ident($($input:ident)?) -> $kind:ident = $mode:literal;)*) => {
        $(pub fn $name(&self $(, $input: impl AsRef<str>)?) -> $kind {
            let input: &[&str] = &[$($input.as_ref())?];
            $kind { handle: ai_all().request(self.handle, $mode, input.first().unwrap_or(&"")) }
        })*
    };
}
macro_rules! ai_fields {
    ($($name:ident = $field:literal;)*) => {
        $(pub fn $name(&self) -> String { ai_all().field(self.handle, $field).unwrap_or_default() })*
    };
}
macro_rules! ai_counts {
    ($($name:ident = $field:literal;)*) => {
        $(pub fn $name(&self) -> i64 { ai_all().meta(self.handle, $field) })*
    };
}
#[allow(non_snake_case)]
impl AiClient {
    pub fn create(endpoint: impl AsRef<str>, model: impl AsRef<str>) -> Self {
        Self { handle: ai_all().create(endpoint.as_ref(), model.as_ref()) }
    }
    pub fn valid(&self) -> bool {
        ai_all().meta(self.handle, 0) == 0
    }
    ai_texts! { apiKey(key) = 0; system(prompt) = 1; schema(json) = 2; wire(name) = 4; effort(level) = 5; extra(json) = 6; proxy(url) = 7; }
    ai_pairs! { header(name, value) = 3; }
    ai_numbers! { timeout(ms) = 0; maxTokens(tokens) = 1; temperatureMilli(value) = 2; retries(times) = 3; idleTimeout(ms) = 4; }
    pub fn cacheSystem(&self, on: bool) -> i64 {
        ai_all().number(self.handle, 5, on.into(), 0)
    }
    pub fn systemRoots(&self) -> i64 {
        ai_all().number(self.handle, 6, 0, 0)
    }
    pub fn warm(&self) -> i64 {
        ai_all().number(self.handle, 7, 0, 0)
    }
    ai_asks! {
        generateText(prompt) -> AiResult = 0;
        generateObject(prompt) -> AiResult = 1;
        streamText(prompt) -> AiStream = 2;
        embed(text) -> AiResult = 3;
        chatJson(json) -> AiResult = 4;
        embedMany(json) -> AiResult = 5;
        models() -> AiResult = 6;
        streamChatJson(json) -> AiStream = 7;
        request() -> AiRequest = 8;
    }
    pub fn call(&self, path: impl AsRef<str>, json: impl AsRef<str>) -> AiResult {
        let both = format!("{}\0{}", path.as_ref(), json.as_ref());
        AiResult { handle: ai_all().request(self.handle, 9, &both) }
    }
    pub fn close(&self) -> i64 {
        ai_all().close(self.handle)
    }
}
#[allow(non_snake_case)]
impl AiRequest {
    pub fn valid(&self) -> bool {
        ai_all().meta(self.handle, 0) == 0
    }
    ai_texts! { system(prompt) = 1; extra(json) = 6; user(text) = 10; imageUrl(url) = 12; assistant(text) = 13; toolChoice(choice) = 15; }
    ai_pairs! { image(kind, base64) = 11; toolResult(id, text) = 16; }
    pub fn tool(&self, name: impl AsRef<str>, about: impl AsRef<str>, schema: impl AsRef<str>) -> i64 {
        let all = format!("{}\0{}\0{}", name.as_ref(), about.as_ref(), schema.as_ref());
        ai_all().text(self.handle, 14, &all)
    }
    pub fn reply(&self, answer: AiResult) -> i64 {
        ai_all().number(self.handle, 10, answer.handle, 0)
    }
    pub fn backup(&self, other: AiRequest, after: i64) -> i64 {
        ai_all().number(self.handle, 11, other.handle, after)
    }
    ai_fields! { bodyJson = 1; }
    ai_asks! { send() -> AiResult = 0; sendObject() -> AiResult = 1; start() -> AiStream = 2; }
    pub fn close(&self) -> i64 {
        ai_all().close(self.handle)
    }
}
#[allow(non_snake_case)]
impl AiResult {
    pub fn ok(&self) -> bool {
        ai_all().meta(self.handle, 1) == 1
    }
    ai_counts! {
        status = 0; promptTokens = 3; completionTokens = 4; totalTokens = 5; cachedTokens = 6; reasoningTokens = 7;
        failure = 8; retryAfter = 9; firstMillis = 10; totalMillis = 11; winner = 12; toolCount = 13;
    }
    ai_fields! {
        text = 0; rawJson = 1; usageJson = 2; toolCallsJson = 3; outputJson = 4; embeddingJson = 5; finishReason = 7;
        thinking = 8; errorCode = 9; embeddingsJson = 10; modelsJson = 10;
    }
    pub fn error(&self) -> String {
        ai_all().field(self.handle, 6).unwrap_or_else(|| "AI: invalid result".into())
    }
    fn call(&self, index: i64, field: i64) -> String {
        if index < 0 { return String::new(); }
        ai_all().field(self.handle, 100 + index * 3 + field).unwrap_or_default()
    }
    pub fn toolId(&self, index: i64) -> String {
        self.call(index, 0)
    }
    pub fn toolName(&self, index: i64) -> String {
        self.call(index, 1)
    }
    pub fn toolArguments(&self, index: i64) -> String {
        self.call(index, 2)
    }
    pub fn close(&self) -> i64 {
        ai_all().close(self.handle)
    }
}
#[allow(non_snake_case)]
impl AiStream {
    pub fn ok(&self) -> bool {
        ai_all().meta(self.handle, 1) == 1
    }
    pub fn done(&self) -> bool {
        ai_all().meta(self.handle, 2) != 0
    }
    ai_counts! { status = 0; kind = 14; }
    ai_fields! { text = 0; lastEvent = 1; toolId = 100; toolName = 101; }
    pub fn wait(&self, milliseconds: i64) -> i64 {
        ai_all().next(self.handle, 3, milliseconds)
    }
    pub fn next(&self) -> bool {
        ai_all().next(self.handle, 2, 0) == 1
    }
    fn taken(&self, mode: i64) -> String {
        if ai_all().next(self.handle, mode, 0) == 1 { self.text() } else { String::new() }
    }
    pub fn nextText(&self) -> String {
        self.taken(1)
    }
    pub fn nextEvent(&self) -> String {
        self.taken(0)
    }
    pub fn error(&self) -> String {
        ai_all().field(self.handle, 6).unwrap_or_else(|| "AI: invalid stream".into())
    }
    pub fn finish(&self) -> AiResult {
        AiResult { handle: ai_all().next(self.handle, 4, 0) }
    }
    pub fn cancel(&self) -> i64 {
        ai_all().next(self.handle, 5, 0)
    }
    pub fn close(&self) -> i64 {
        ai_all().close(self.handle)
    }
}
