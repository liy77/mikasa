// Requests under way: sending, sending again, reading events, and who answers first.
use super::client::Ready;
use super::http::{self, HttpStream};
use super::wire::{Reader, Step, Wire};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The longest that a server may ask to wait before the request is given up instead.
const PATIENCE: Duration = Duration::from_secs(20);
/// Between two looks at requests that race each other.
const TURN: Duration = Duration::from_millis(2);

/// Something new in an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum AiEvent {
    /// The next piece of the text.
    Text(String),
    /// The next piece of what a reasoning model thinks, when the provider shows it.
    Thinking(String),
    /// The next piece of the arguments of a call.
    ToolPart {
        id: String,
        name: String,
        part: String,
    },
    /// A whole call, `arguments` being a JSON object.
    Tool {
        id: String,
        name: String,
        arguments: String,
    },
    /// An event of the provider that is none of these.
    Other,
}

impl AiEvent {
    /// 0 other, 1 text, 2 thinking, 3 part of a call, 4 a whole call.
    pub fn kind(&self) -> i64 {
        match self {
            Self::Other => 0,
            Self::Text(_) => 1,
            Self::Thinking(_) => 2,
            Self::ToolPart { .. } => 3,
            Self::Tool { .. } => 4,
        }
    }

    /// The piece of text, of thought or of arguments.
    pub fn text(&self) -> &str {
        match self {
            Self::Text(t) | Self::Thinking(t) => t,
            Self::ToolPart { part, .. } => part,
            Self::Tool { arguments, .. } => arguments,
            Self::Other => "",
        }
    }

    pub fn tool_id(&self) -> &str {
        match self {
            Self::ToolPart { id, .. } | Self::Tool { id, .. } => id,
            _ => "",
        }
    }

    pub fn tool_name(&self) -> &str {
        match self {
            Self::ToolPart { name, .. } | Self::Tool { name, .. } => name,
            _ => "",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Call {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) arguments: String,
}

impl Call {
    pub(crate) fn json(&self) -> Value {
        json!({"id":self.id,"type":"function","function":{"name":self.name,"arguments":self.arguments}})
    }
}

/// A whole answer, or why there is none.
#[derive(Clone, Debug, Default)]
pub struct AiResult {
    pub(crate) status: i64,
    /// Negative when no answer came: the numbers of `@http`.
    pub(crate) failure: i64,
    pub(crate) text: String,
    pub(crate) thinking: String,
    pub(crate) calls: Vec<Call>,
    pub(crate) finish: String,
    pub(crate) error: String,
    pub(crate) code: String,
    pub(crate) wire: Option<Wire>,
    /// The turn of the model in the provider's own words.
    pub(crate) native: Vec<Value>,
    pub(crate) raw: String,
    usage: Value,
    object: String,
    list: Vec<Value>,
    retry_after: Option<Duration>,
    request_quota: Option<(u64, u64)>,
    first: Option<Duration>,
    total: Duration,
    winner: usize,
}

impl AiResult {
    /// Remaining and total requests reported for this response's rate window.
    /// This does not describe an account balance or a monthly plan.
    pub fn request_quota(&self) -> Option<(u64, u64)> {
        self.request_quota
    }

    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self {
            error: message.into(),
            ..Self::default()
        }
    }

    pub(crate) fn said(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// The HTTP status, 0 when there was no answer: then `failure()` tells why.
    pub fn status(&self) -> i64 {
        self.status
    }

    pub fn ok(&self) -> bool {
        self.error.is_empty() && (200..300).contains(&self.status)
    }

    /// 0, or the number of `@http` for what went wrong on the way: -4 too slow, -7 refused,
    /// -9 cut, -12 not trusted, -16 cancelled.
    pub fn failure(&self) -> i64 {
        self.failure
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn thinking(&self) -> &str {
        &self.thinking
    }

    /// Why the model stopped: `stop`, `length`, `tool_calls`, `content_filter`, or the
    /// provider's own word.
    pub fn finish_reason(&self) -> &str {
        &self.finish
    }

    /// What went wrong, with the provider's words; the key is never in it.
    pub fn error(&self) -> &str {
        &self.error
    }

    /// The provider's name for the error, such as `rate_limit_error`.
    pub fn error_code(&self) -> &str {
        &self.code
    }

    /// How long the provider asks to wait, in milliseconds; -1 when it did not say.
    pub fn retry_after(&self) -> i64 {
        self.retry_after.map_or(-1, |d| d.as_millis() as i64)
    }

    /// The answer as it came. For a stream, its last event.
    pub fn raw_json(&self) -> &str {
        &self.raw
    }

    /// The calls the model asks for, in Chat Completions form whoever answered.
    pub fn tool_calls_json(&self) -> String {
        if self.calls.is_empty() {
            return "null".into();
        }
        Value::Array(self.calls.iter().map(Call::json).collect()).to_string()
    }

    pub fn tool_count(&self) -> i64 {
        self.calls.len() as i64
    }

    fn call(&self, i: i64) -> Option<&Call> {
        self.calls.get(usize::try_from(i).ok()?)
    }

    pub fn tool_id(&self, i: i64) -> &str {
        self.call(i).map_or("", |c| &c.id)
    }

    pub fn tool_name(&self, i: i64) -> &str {
        self.call(i).map_or("", |c| &c.name)
    }

    /// The arguments of a call, a JSON object.
    pub fn tool_arguments(&self, i: i64) -> &str {
        self.call(i).map_or("", |c| match &c.arguments[..] {
            "" => "{}",
            all => all,
        })
    }

    pub fn output_json(&self) -> &str {
        &self.object
    }

    /// The first embedding.
    pub fn embedding_json(&self) -> String {
        self.list.first().unwrap_or(&Value::Null).to_string()
    }

    pub fn embeddings_json(&self) -> String {
        Value::Array(self.list.clone()).to_string()
    }

    /// The first embedding as numbers.
    pub fn embedding(&self) -> Vec<f32> {
        let numbers = self.list.first().and_then(Value::as_array);
        numbers
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_f64().map(|n| n as f32))
            .collect()
    }

    /// The names that `models` found, sorted.
    pub fn models_json(&self) -> String {
        self.embeddings_json()
    }

    pub fn model_names(&self) -> Vec<String> {
        let names = self.list.iter().filter_map(Value::as_str);
        names.map(str::to_owned).collect()
    }

    /// The provider's own count.
    pub fn usage_json(&self) -> String {
        self.usage.to_string()
    }

    fn tokens(&self, places: &[&str]) -> i64 {
        let count = places
            .iter()
            .find_map(|p| self.usage.pointer(p).filter(|v| !v.is_null()));
        count
            .and_then(Value::as_i64)
            .filter(|n| *n >= 0)
            .unwrap_or(-1)
    }

    /// -1 when the provider did not count; so are the others.
    pub fn prompt_tokens(&self) -> i64 {
        self.tokens(&["/prompt_tokens", "/input_tokens", "/promptTokenCount"])
    }

    pub fn completion_tokens(&self) -> i64 {
        self.tokens(&[
            "/completion_tokens",
            "/output_tokens",
            "/candidatesTokenCount",
        ])
    }

    pub fn total_tokens(&self) -> i64 {
        let told = self.tokens(&["/total_tokens", "/totalTokenCount"]);
        let (sent, got) = (self.prompt_tokens(), self.completion_tokens());
        // Anthropic counts the two but not their sum.
        if told < 0 && self.wire == Some(Wire::Anthropic) && sent >= 0 && got >= 0 {
            return sent + got;
        }
        told
    }

    /// Tokens of the prompt that the provider still had from before.
    pub fn cached_tokens(&self) -> i64 {
        self.tokens(&[
            "/prompt_tokens_details/cached_tokens",
            "/input_tokens_details/cached_tokens",
            "/cache_read_input_tokens",
            "/cachedContentTokenCount",
        ])
    }

    /// Tokens spent on thinking.
    pub fn reasoning_tokens(&self) -> i64 {
        self.tokens(&[
            "/completion_tokens_details/reasoning_tokens",
            "/output_tokens_details/reasoning_tokens",
            "/thoughtsTokenCount",
        ])
    }

    /// Milliseconds until the first piece, -1 when none came.
    pub fn first_millis(&self) -> i64 {
        self.first.map_or(-1, |d| d.as_millis() as i64)
    }

    pub fn total_millis(&self) -> i64 {
        self.total.as_millis() as i64
    }

    /// Who answered: 0 the request itself, 1 its first backup, and so on.
    pub fn winner(&self) -> i64 {
        self.winner as i64
    }

    pub(crate) fn count(&mut self, usage: &Value) {
        if usage.is_object() {
            if self.usage.is_object() {
                super::wire::merge(&mut self.usage, usage);
            } else {
                self.usage = usage.clone();
            }
        }
    }

    /// Takes in what a provider writes about an error.
    pub(crate) fn refused(&mut self, e: &Value) {
        let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        self.code = ["code", "type", "status"]
            .iter()
            .find_map(|n| text(&e[*n]))
            .unwrap_or_default();
        let message = text(e)
            .or_else(|| text(&e["message"]))
            .or_else(|| text(&e["detail"]))
            .or_else(|| text(&self.code.clone().into()));
        self.error = match message {
            Some(m) => format!("AI: {}", m.chars().take(500).collect::<String>()),
            None => "AI: the provider ended the answer with an error".into(),
        };
    }
}

/// What an answer is read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Stream,
    Whole,
    Object,
    /// Embeddings.
    Numbers,
    /// Models.
    Names,
    Raw,
}

/// One request on its way, from the first byte sent to the last one read.
struct Live {
    ready: Ready,
    stream: Option<HttpStream>,
    begun: Instant,
    heard: Instant,
    again: Option<Instant>,
    tries: u32,
    /// Bytes whose line has not ended, or a whole body that is not a stream.
    buffer: Vec<u8>,
    data: String,
    /// Whether the body is a stream of events; None before the status.
    sse: Option<bool>,
    reader: Reader,
    out: AiResult,
    /// With the event of the provider that each came from; empty for the second one of a pair.
    events: VecDeque<(AiEvent, String)>,
    /// Filled by the reader, moved to `events` at once.
    fresh: VecDeque<AiEvent>,
    done: bool,
}

impl Live {
    fn begin(ready: Ready) -> Self {
        let now = Instant::now();
        let mut live = Self {
            stream: Some(ready.http.start()),
            begun: now,
            heard: now,
            again: None,
            tries: 0,
            buffer: Vec::new(),
            data: String::new(),
            sse: None,
            reader: Reader::default(),
            out: AiResult {
                wire: Some(ready.wire),
                ..AiResult::default()
            },
            events: VecDeque::new(),
            fresh: VecDeque::new(),
            done: false,
            ready,
        };
        if !live.ready.http.valid() {
            live.end("AI: invalid client");
        }
        live
    }

    /// Finishes; an empty message is a good end.
    fn end(&mut self, message: &str) {
        self.stream = None;
        self.done = true;
        self.out.total = self.begun.elapsed();
        if self.out.error.is_empty() {
            self.out.error = message.into();
        }
        let key = &self.ready.key;
        if key.len() > 4 && self.out.error.contains(&key[..]) {
            self.out.error = self.out.error.replace(&key[..], "***");
        }
    }

    fn lost(&mut self, status: i64) {
        self.out.failure = status;
        let what = match status {
            http::TIMEOUT => "timed out",
            http::REFUSED => "the server refused the connection",
            http::DISCONNECTED => "the connection was cut",
            http::TLS_ERROR => "the server could not be trusted",
            http::CANCELLED => "cancelled",
            http::INVALID => "invalid request",
            _ => "transport failed",
        };
        self.end(&format!("AI: {what}"));
    }

    /// Sends it again later, unless it was tried enough or the wait is too long.
    fn retry(&mut self, asked: Option<Duration>) -> bool {
        if self.tries >= self.ready.retries {
            return false;
        }
        let own = Duration::from_millis(400 << self.tries.min(5));
        // Requests that failed together do not come back together.
        let spread = self.begun.elapsed().subsec_nanos() as u64 % 150;
        let wait = asked.unwrap_or(own) + Duration::from_millis(spread);
        let left = match self.ready.total {
            0 => PATIENCE,
            most => Duration::from_millis(most).saturating_sub(self.begun.elapsed()),
        };
        if wait > PATIENCE.min(left) {
            return false;
        }
        self.tries += 1;
        self.stream = None;
        self.sse = None;
        self.buffer.clear();
        self.out.status = 0;
        self.again = Some(Instant::now() + wait);
        true
    }

    /// Goes on for at most `most`; returns early with any news.
    fn step(&mut self, most: Duration) {
        if self.done {
            return;
        }
        if let Some(at) = self.again {
            let left = at.saturating_duration_since(Instant::now());
            std::thread::sleep(left.min(most));
            if left > most {
                return;
            }
            self.again = None;
            self.heard = Instant::now();
            self.stream = Some(self.ready.http.start());
        }
        let Some(stream) = self.stream.as_mut() else {
            return self.lost(http::FAIL);
        };
        let state = stream.wait(most.as_millis().min(i64::MAX as u128) as i64);
        if state < 0 {
            let before = self.sse.is_none();
            let passing = matches!(state, http::DISCONNECTED | http::REFUSED | http::HTTP_ERROR);
            if !(before && passing && self.retry(None)) {
                self.lost(state);
            }
            return;
        }
        if state == 0 || (state == 1 && self.sse.is_some()) {
            let idle = Duration::from_millis(self.ready.idle);
            if self.ready.idle > 0 && self.heard.elapsed() > idle {
                self.lost(http::TIMEOUT);
            }
            return;
        }
        self.heard = Instant::now();
        if self.sse.is_none() && self.head() {
            return;
        }
        if state == 2 {
            self.take();
        }
    }

    /// Reads the status; true when the request goes out again.
    fn head(&mut self) -> bool {
        let Some(stream) = self.stream.as_mut() else {
            return false;
        };
        let status = stream.status();
        self.out.status = status;
        let number = |s: Option<&str>| s.and_then(|s| s.trim().parse::<f64>().ok());
        let after = number(stream.header("retry-after-ms"))
            .map(|ms| ms / 1000.0)
            .or_else(|| number(stream.header("retry-after")))
            .filter(|s| (0.0..1e6).contains(s))
            .map(Duration::from_secs_f64);
        self.out.retry_after = after;
        // Retain two validated numbers only, never cookies or other headers.
        self.out.request_quota = [
            (
                "x-ratelimit-remaining-requests",
                "x-ratelimit-limit-requests",
            ),
            (
                "anthropic-ratelimit-requests-remaining",
                "anthropic-ratelimit-requests-limit",
            ),
        ]
        .iter()
        .find_map(|(remaining, limit)| {
            let left = stream.header(remaining)?.trim().parse::<u64>().ok()?;
            let total = stream.header(limit)?.trim().parse::<u64>().ok()?;
            (left <= total && total > 0).then_some((left, total))
        });
        let events = stream.header("content-type").is_some_and(|kind| {
            let kind = kind.split(';').next().unwrap_or("").trim();
            kind.eq_ignore_ascii_case("text/event-stream")
        });
        self.sse = Some(events && (200..300).contains(&status));
        matches!(status, 408 | 409 | 429 | 500 | 502 | 503 | 504 | 529) && self.retry(after)
    }

    /// Takes in the bytes that are there.
    fn take(&mut self) {
        let Some(stream) = self.stream.as_mut() else {
            return;
        };
        // SSE events are often just a few bytes. Grow only by what actually arrived.
        let n = stream.append_into(&mut self.buffer, 16 * 1024);
        if self.sse != Some(true) {
            return match n {
                1.. => {}
                0 => self.whole(),
                failed => self.lost(failed),
            };
        }
        match n {
            1.. => self.lines(),
            0 => self.close(),
            // What was already said stays; the answer is cut all the same.
            failed => self.lost(failed),
        }
    }

    /// Reads the lines that are complete.
    fn lines(&mut self) {
        let buffer = std::mem::take(&mut self.buffer);
        let mut start = 0;
        while let Some(n) = buffer[start..].iter().position(|b| *b == b'\n') {
            let line = &buffer[start..start + n];
            start += n + 1;
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() {
                self.dispatch();
            } else if let Some(part) = line.strip_prefix(b"data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                let part = part.strip_prefix(b" ").unwrap_or(part);
                self.data.push_str(&String::from_utf8_lossy(part));
            }
            if self.done {
                return;
            }
        }
        self.buffer = buffer;
        self.buffer.drain(..start);
    }

    fn dispatch(&mut self) {
        let data = std::mem::take(&mut self.data);
        if data.is_empty() {
            return;
        }
        if data.trim() == "[DONE]" {
            self.reader
                .seal(self.ready.wire, &mut self.out, &mut self.fresh);
            self.pass(String::new());
            return self.end("");
        }
        let Ok(event) = serde_json::from_str::<Value>(&data) else {
            return self.end("AI: an event of the stream is not JSON");
        };
        self.out.raw.clone_from(&data);
        let step = self
            .reader
            .read(self.ready.wire, &event, &mut self.out, &mut self.fresh);
        self.pass(data);
        match step {
            Step::More => {}
            Step::Done => self.end(""),
            Step::Failed => self.end("AI: the provider ended the answer with an error"),
        }
    }

    fn pass(&mut self, raw: String) {
        if self.fresh.is_empty() && !raw.is_empty() {
            self.fresh.push_back(AiEvent::Other);
        }
        let mut raw = Some(raw);
        for event in self.fresh.drain(..) {
            if self.out.first.is_none() && event != AiEvent::Other {
                self.out.first = Some(self.begun.elapsed());
            }
            self.events
                .push_back((event, raw.take().unwrap_or_default()));
        }
    }

    /// The server closed the stream.
    fn close(&mut self) {
        if !self.buffer.is_empty() {
            // The last line may come without its end.
            self.buffer.push(b'\n');
            self.lines();
        }
        self.dispatch();
        if self.done {
            return;
        }
        self.reader
            .seal(self.ready.wire, &mut self.out, &mut self.fresh);
        self.pass(String::new());
        if self.reader.complete() {
            self.end("");
        } else {
            self.out.failure = http::DISCONNECTED;
            self.end("AI: the stream ended before the answer did");
        }
    }

    /// The body of an answer that is no stream, or of an error, is complete.
    fn whole(&mut self) {
        let body = std::mem::take(&mut self.buffer);
        self.out.raw = match String::from_utf8(body) {
            Ok(text) => text,
            Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        };
        let status = self.out.status;
        let value = serde_json::from_str::<Value>(&self.out.raw);
        if !(200..300).contains(&status) {
            let told = value.unwrap_or(Value::Null);
            // Gemini wraps the error of a stream in a list.
            let told = if told.is_array() { &told[0] } else { &told };
            let mut said = AiResult::default();
            said.refused(told.get("error").unwrap_or(told));
            self.out.code = said.code;
            let words = said.error.strip_prefix("AI: ").unwrap_or("");
            let named = told.is_object() && !words.starts_with("the provider ended");
            return self.end(&if named {
                format!("AI: provider returned HTTP {status}: {words}")
            } else {
                format!("AI: provider returned HTTP {status}")
            });
        }
        let Ok(value) = value else {
            return self.end("AI: response is not valid JSON");
        };
        let mut error = "";
        match self.ready.kind {
            Asked::Raw => {}
            Asked::Numbers => {
                let rows = value["data"]
                    .as_array()
                    .or_else(|| value["embeddings"].as_array());
                let numbers = rows.into_iter().flatten().map(|r| {
                    let found = r.get("embedding").or_else(|| r.get("values"));
                    found.cloned().unwrap_or(Value::Null)
                });
                self.out.list = numbers.collect();
                self.out.count(&value["usage"]);
                let good = |v: &Value| {
                    v.as_array()
                        .is_some_and(|v| !v.is_empty() && v.iter().all(Value::is_number))
                };
                if self.out.list.is_empty() || !self.out.list.iter().all(good) {
                    error = "AI: invalid embedding response";
                }
            }
            Asked::Names => {
                let rows = value["data"]
                    .as_array()
                    .or_else(|| value["models"].as_array());
                let mut names: Vec<String> = rows
                    .into_iter()
                    .flatten()
                    .filter(|m| {
                        // Gemini lists every kind; only those that write text fit a client.
                        m["supportedGenerationMethods"]
                            .as_array()
                            .is_none_or(|all| all.iter().any(|x| x == "generateContent"))
                    })
                    .filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()))
                    .map(|id| id.trim_start_matches("models/").to_owned())
                    .filter(|id| !id.is_empty())
                    .collect();
                names.sort();
                names.dedup();
                self.out.list = names.into_iter().map(Value::String).collect();
            }
            Asked::Stream | Asked::Whole | Asked::Object => {
                // Also for a server that does not stream although it was asked to.
                self.reader
                    .whole(self.ready.wire, &value, &mut self.out, &mut self.fresh);
                self.pass(String::new());
                if self.ready.kind == Asked::Object && self.out.error.is_empty() {
                    match json_in(&self.out.text) {
                        Some(object) => self.out.object = object.to_string(),
                        None => error = "AI: generated content is not a JSON object",
                    }
                }
            }
        }
        self.end(error);
    }
}

/// The object in a text, also when a model put it between code fences.
fn json_in(text: &str) -> Option<Value> {
    let text = text.trim();
    let bare = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .and_then(|t| t.strip_suffix("```"))
        .unwrap_or(text);
    super::client::object(bare)
}

/// An answer that is still arriving. Dropping it cancels the request.
pub struct AiStream {
    live: Vec<(usize, Live)>,
    /// Those that have not been asked yet: place, wait after the one before, request.
    next: VecDeque<(usize, u64, Ready)>,
    /// When the last one was asked.
    asked: Instant,
    chosen: bool,
    now: AiEvent,
}

impl AiStream {
    pub(crate) fn begin(all: Vec<(u64, Ready)>) -> Self {
        let mut all: VecDeque<_> = all
            .into_iter()
            .enumerate()
            .map(|(i, (after, ready))| (i, after, ready))
            .collect();
        let live = all.pop_front().map(|(i, _, r)| (i, Live::begin(r)));
        Self {
            live: live.into_iter().collect(),
            chosen: all.is_empty(),
            next: all,
            asked: Instant::now(),
            now: AiEvent::Other,
        }
    }

    pub(crate) fn refused(message: &str) -> Self {
        let mut stream = Self::begin(vec![(
            0,
            Ready {
                http: super::http::HttpRequest::get(""),
                wire: Wire::Chat,
                kind: Asked::Whole,
                key: String::new(),
                idle: 0,
                total: 0,
                retries: 0,
            },
        )]);
        stream.live[0].1.out.error = message.into();
        stream
    }

    fn first(&mut self) -> &mut Live {
        &mut self.live[0].1
    }

    /// Takes one more step in the race: starts who is due, drops who failed, stops when one
    /// speaks.
    fn race(&mut self, most: Duration) {
        let due = self.next.front().map(|(_, after, _)| {
            Duration::from_millis(*after).saturating_sub(self.asked.elapsed())
        });
        let stuck = self.live.iter().all(|(_, l)| l.done || l.again.is_some());
        if due.is_some_and(|d| d.is_zero() || stuck) {
            if let Some((i, _, ready)) = self.next.pop_front() {
                self.live.push((i, Live::begin(ready)));
                self.asked = Instant::now();
            }
        }
        let running = self.live.iter().filter(|(_, l)| !l.done).count();
        let share = match running {
            0 | 1 => due.map_or(most, |d| most.min(d.max(TURN))),
            _ => TURN.min(most),
        };
        for (_, live) in &mut self.live {
            live.step(share);
        }
        let speaks = |l: &Live| l.out.first.is_some() || l.done && l.out.ok();
        let mut found = self.live.iter().position(|(_, l)| speaks(l));
        if found.is_none() && self.next.is_empty() && self.live.iter().all(|(_, l)| l.done) {
            // Nobody answered: the first one asked tells why.
            found = Some(0);
        }
        if let Some(i) = found {
            let winner = self.live.swap_remove(i);
            self.live = vec![winner];
            self.next.clear();
            self.chosen = true;
        }
    }

    fn step(&mut self, most: Duration) {
        if self.chosen {
            self.first().step(most);
        } else {
            self.race(most);
        }
    }

    fn has_news(&mut self) -> bool {
        self.chosen && {
            let live = self.first();
            live.done || !live.events.is_empty()
        }
    }

    /// Waits for news up to `most`; false when none came or `cancel` was set.
    fn pump(&mut self, most: Option<Duration>, cancel: Option<&AtomicBool>) -> bool {
        let begun = Instant::now();
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                self.cancel();
                return false;
            }
            if self.has_news() {
                return true;
            }
            let left = most.map(|m| m.saturating_sub(begun.elapsed()));
            // Short enough to notice `cancel`; a piece that arrives ends the wait at once.
            let slice = Duration::from_millis(if cancel.is_some() { 10 } else { 250 });
            self.step(left.unwrap_or(slice).min(slice));
            if left.is_some_and(|l| l.is_zero()) {
                return self.has_news();
            }
        }
    }

    /// Waits up to `milliseconds` for news. 0: nothing yet, 1: `next` has something, 2: the
    /// answer is complete.
    pub fn wait(&mut self, milliseconds: i64) -> i64 {
        let most = Duration::from_millis(milliseconds.max(0) as u64);
        if !self.pump(Some(most), None) {
            0
        } else if self.first().events.is_empty() {
            2
        } else {
            1
        }
    }

    /// Goes to the next event, waiting for it. False after the last one. `kind`, `text`,
    /// `tool_id` and `tool_name` tell what it is.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> bool {
        loop {
            self.pump(None, None);
            match self.first().events.pop_front() {
                None => {
                    self.now = AiEvent::Other;
                    return false;
                }
                Some((AiEvent::Other, _)) => {}
                Some((event, _)) => {
                    self.now = event;
                    return true;
                }
            }
        }
    }

    pub fn event(&self) -> &AiEvent {
        &self.now
    }

    pub fn kind(&self) -> i64 {
        self.now.kind()
    }

    pub fn text(&self) -> &str {
        self.now.text()
    }

    pub fn tool_id(&self) -> &str {
        self.now.tool_id()
    }

    pub fn tool_name(&self) -> &str {
        self.now.tool_name()
    }

    /// The next piece of text; empty at the end.
    pub fn next_text(&mut self) -> String {
        while self.next() {
            if let AiEvent::Text(piece) = &mut self.now {
                return std::mem::take(piece);
            }
        }
        String::new()
    }

    /// The next event as the provider wrote it; empty at the end.
    pub fn next_event(&mut self) -> String {
        loop {
            self.pump(None, None);
            match self.first().events.pop_front() {
                None => return String::new(),
                Some((_, raw)) if raw.is_empty() => {}
                Some((_, raw)) => return raw,
            }
        }
    }

    /// The last event that arrived, as the provider wrote it.
    pub fn last_event(&self) -> &str {
        &self.live[0].1.out.raw
    }

    /// Whether everything was read.
    pub fn done(&self) -> bool {
        let live = &self.live[0].1;
        self.chosen && live.done && live.events.is_empty()
    }

    /// The HTTP status, waiting for it.
    pub fn status(&mut self) -> i64 {
        while !self.chosen || self.first().sse.is_none() && !self.first().done {
            self.step(Duration::from_millis(250));
        }
        self.first().out.status
    }

    /// Whether the provider took the request and nothing went wrong so far.
    pub fn ok(&mut self) -> bool {
        self.status();
        self.first().out.ok()
    }

    pub fn error(&self) -> &str {
        &self.live[0].1.out.error
    }

    /// Ends the request now; what arrived stays readable.
    pub fn cancel(&mut self) {
        self.next.clear();
        self.live.truncate(1);
        self.chosen = true;
        let live = self.first();
        if !live.done {
            live.events.clear();
            live.lost(http::CANCELLED);
        }
    }

    /// Waits for the rest: the whole answer.
    pub fn finish(mut self) -> AiResult {
        self.complete(None, |_| true)
    }

    /// Hands over each event as soon as it is there, and returns the whole answer. `on` returns
    /// false to stop. Setting `cancel` ends the wait within milliseconds, also while the
    /// provider is silent. Either way the connection is closed and what arrived is returned,
    /// `failure()` being -16.
    pub fn each(mut self, cancel: &AtomicBool, on: impl FnMut(&AiEvent) -> bool) -> AiResult {
        self.complete(Some(cancel), on)
    }

    pub(crate) fn complete(
        &mut self,
        cancel: Option<&AtomicBool>,
        mut on: impl FnMut(&AiEvent) -> bool,
    ) -> AiResult {
        while self.pump(None, cancel) {
            let Some((event, _)) = self.first().events.pop_front() else {
                break;
            };
            if event != AiEvent::Other && !on(&event) {
                self.cancel();
            }
        }
        let (winner, live) = &mut self.live[0];
        let mut out = std::mem::take(&mut live.out);
        out.winner = *winner;
        out
    }
}
