// What to ask: the client with its settings, and one request with its conversation.
use super::http::HttpRequest;
use super::live::{AiEvent, AiResult, AiStream, Asked};
use super::wire::{self, merge, Wire};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;

pub(crate) const INVALID: i64 = -1;

#[derive(Clone, Debug)]
pub(crate) enum Part {
    Text(String),
    /// Media type and base64.
    Image(String, String),
    Link(String),
}

#[derive(Clone, Debug)]
pub(crate) enum Turn {
    User(Vec<Part>),
    Answer(Box<AiResult>),
    /// The id of the call and what came out of it.
    Tool(String, String),
}

#[derive(Clone, Debug)]
pub(crate) struct Tool {
    pub(crate) name: String,
    pub(crate) about: String,
    pub(crate) schema: Value,
}

/// A model somewhere, and how to ask it. Setters return 0, or -1 when the value is no good.
#[derive(Clone)]
pub struct AiClient {
    /// The endpoint with a slash at its end; empty when it was refused.
    base: String,
    host: String,
    key: String,
    /// Settings of the connection and headers, without address and body.
    template: HttpRequest,
    pub(crate) wire: Wire,
    pub(crate) model: String,
    pub(crate) system: String,
    pub(crate) schema: Option<Value>,
    pub(crate) tokens: u64,
    pub(crate) temperature: Option<i64>,
    pub(crate) effort: String,
    pub(crate) cache: bool,
    pub(crate) extra: Value,
    total: u64,
    idle: u64,
    retries: u32,
}

impl std::fmt::Debug for AiClient {
    /// The key and the headers are left out.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiClient")
            .field("model", &self.model)
            .field("wire", &self.wire)
            .finish_non_exhaustive()
    }
}

/// This computer and the network around it: the only places a key or a text goes to unencrypted.
fn near(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<std::net::Ipv4Addr>() {
        return ip.is_loopback() || ip.is_private() || ip.is_link_local();
    }
    if let Ok(ip) = bare.parse::<std::net::Ipv6Addr>() {
        return ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00;
    }
    host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local")
}

/// (host without its port, address with a slash at its end)
fn endpoint(text: &str) -> Option<(String, String)> {
    if text.contains(['?', '#', '@', '\\']) || !HttpRequest::get(text).valid() {
        return None;
    }
    let (scheme, rest) = text.split_once("://")?;
    let place = rest.split('/').next()?;
    let host = if place.starts_with('[') {
        &place[..=place.find(']')?]
    } else {
        place.split(':').next()?
    }
    .to_ascii_lowercase();
    let safe =
        scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") && near(&host);
    safe.then(|| (host, format!("{}/", text.trim_end_matches('/'))))
}

impl AiClient {
    /// `endpoint` is the base of the API, such as `https://api.openai.com/v1`. It must use HTTPS
    /// unless it is on this computer or in the local network. Which format it speaks follows from
    /// the host; `wire` chooses another.
    pub fn create(endpoint_: &str, model: &str) -> Self {
        let (host, base) = endpoint(endpoint_)
            .filter(|_| !model.is_empty())
            .unwrap_or_default();
        let mut template = HttpRequest::get(&base);
        template.compressed();
        Self {
            wire: Wire::of(&host),
            template,
            base,
            host,
            key: String::new(),
            model: model.into(),
            system: String::new(),
            schema: None,
            tokens: 0,
            temperature: None,
            effort: String::new(),
            cache: false,
            extra: Value::Null,
            total: 0,
            idle: 60_000,
            retries: 2,
        }
    }

    pub fn valid(&self) -> bool {
        !self.base.is_empty()
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    fn set(&self, good: bool) -> i64 {
        if good && self.valid() {
            0
        } else {
            INVALID
        }
    }

    /// The key, sent the way the provider wants it. Empty takes it away.
    pub fn api_key(&mut self, key: &str) -> i64 {
        let good = key.bytes().all(|b| b.is_ascii_graphic());
        if good {
            self.key = key.into();
        }
        self.set(good)
    }

    /// `chat` (Chat Completions, what most providers and local servers speak), `responses`
    /// (OpenAI), `anthropic` or `gemini`.
    pub fn wire(&mut self, name: &str) -> i64 {
        let wire = Wire::named(name);
        if let Some(wire) = wire {
            self.wire = wire;
        }
        self.set(wire.is_some())
    }

    pub fn system(&mut self, prompt: &str) -> i64 {
        self.system = prompt.into();
        self.set(true)
    }

    /// The JSON Schema of what `generate_object` returns. Empty takes it away.
    pub fn schema(&mut self, schema_json: &str) -> i64 {
        if schema_json.is_empty() {
            self.schema = None;
            return self.set(true);
        }
        let schema = object(schema_json);
        let good = schema.is_some();
        if good {
            self.schema = schema;
        }
        self.set(good)
    }

    /// The most a whole request may take, in milliseconds. 0, the default: no limit.
    pub fn timeout(&mut self, milliseconds: i64) -> i64 {
        if let Ok(ms) = u64::try_from(milliseconds) {
            self.total = ms;
        }
        self.set(milliseconds >= 0)
    }

    /// The longest silence, before the first piece or between two of them: 60000 when it is not
    /// set, 0 for no limit.
    pub fn idle_timeout(&mut self, milliseconds: i64) -> i64 {
        if let Ok(ms) = u64::try_from(milliseconds) {
            self.idle = ms;
        }
        self.set(milliseconds >= 0)
    }

    /// How often a request that a busy or broken server did not take is sent again, 2 when it is
    /// not set. Nothing is sent again once a piece of the answer has arrived.
    pub fn retries(&mut self, times: i64) -> i64 {
        if let Ok(n) = u32::try_from(times) {
            self.retries = n;
        }
        self.set(u32::try_from(times).is_ok())
    }

    /// The longest answer, in tokens. 0: as the provider likes.
    pub fn max_tokens(&mut self, tokens: i64) -> i64 {
        if let Ok(n) = u64::try_from(tokens) {
            self.tokens = n;
        }
        self.set(tokens >= 0)
    }

    pub fn temperature_milli(&mut self, value: i64) -> i64 {
        let good = (0..=2000).contains(&value);
        if good {
            self.temperature = Some(value);
        }
        self.set(good)
    }

    /// How much a reasoning model thinks (`low`, `medium`, `high`...). Empty: as it likes.
    pub fn effort(&mut self, level: &str) -> i64 {
        self.effort = level.into();
        self.set(true)
    }

    /// Asks Anthropic to keep the system prompt, so that the next request with the same one is
    /// faster and cheaper. Other providers do so by themselves.
    pub fn cache_system(&mut self, on: bool) -> i64 {
        self.cache = on;
        self.set(true)
    }

    /// One more header for every request.
    pub fn header(&mut self, name: &str, value: &str) -> i64 {
        self.set(true) | self.template.header(name, value).clamp(INVALID, 0)
    }

    /// Fields of the provider's own, as a JSON object that is laid over the request: objects are
    /// joined, `null` takes a field away. Each call adds to the ones before.
    pub fn extra(&mut self, json: &str) -> i64 {
        let fields = object(json);
        let good = fields.is_some();
        lay(&mut self.extra, fields);
        self.set(good)
    }

    /// Goes through a proxy; empty takes the one of the system.
    pub fn proxy(&mut self, url: &str) -> i64 {
        self.set(true) | self.template.proxy(url).clamp(INVALID, 0)
    }

    /// Trusts the certificates of the system too (company networks, antivirus programs).
    pub fn system_roots(&mut self) -> i64 {
        self.template.system_roots();
        self.set(true)
    }

    /// Opens the connection in the background, so that the first request starts at once.
    pub fn warm(&self) {
        if self.valid() {
            self.template.connect_ahead();
        }
    }

    /// The connection settings, for what has no name here.
    pub fn http(&mut self) -> &mut HttpRequest {
        &mut self.template
    }

    /// An empty conversation with these settings.
    pub fn request(&self) -> AiRequest {
        AiRequest {
            client: self.clone(),
            turns: Vec::new(),
            tools: Vec::new(),
            system: None,
            choice: None,
            extra: Value::Null,
            backups: Vec::new(),
        }
    }

    fn asks(&self, prompt: &str) -> AiRequest {
        let mut request = self.request();
        request.user(prompt);
        request
    }

    pub fn generate_text(&self, prompt: &str) -> AiResult {
        self.asks(prompt).send()
    }

    /// Asks for a JSON object, one that follows `schema` when there is one: `output_json()`.
    pub fn generate_object(&self, prompt: &str) -> AiResult {
        self.asks(prompt).send_object()
    }

    pub fn stream_text(&self, prompt: &str) -> AiStream {
        self.asks(prompt).start()
    }

    /// A request in Chat Completions form with a message list of its own (`messages`, `tools`,
    /// any other option). Model and streaming stay with the client.
    pub fn chat_json(&self, request_json: &str) -> AiResult {
        self.chat(request_json, false).finish()
    }

    pub fn stream_chat_json(&self, request_json: &str) -> AiStream {
        self.chat(request_json, true)
    }

    fn chat(&self, request_json: &str, stream: bool) -> AiStream {
        let Some(mut body) = object(request_json) else {
            return AiStream::refused("AI: invalid request JSON");
        };
        if !body["messages"].is_array() {
            return AiStream::refused("AI: messages must be an array");
        }
        if body.get("model").is_some() || body.get("stream").is_some() {
            return AiStream::refused("AI: model and stream belong to the client");
        }
        body["model"] = json!(self.model);
        body["stream"] = json!(stream);
        let defaults = [
            ("max_tokens", (self.tokens > 0).then(|| json!(self.tokens))),
            (
                "temperature",
                self.temperature.map(|t| json!(t as f64 / 1000.0)),
            ),
        ];
        for (name, value) in defaults {
            if let Some(value) = value.filter(|_| body.get(name).is_none()) {
                body[name] = value;
            }
        }
        let kind = if stream { Asked::Stream } else { Asked::Whole };
        self.go(Wire::Chat, "chat/completions", Some(body), kind)
    }

    /// The numbers that stand for a text: `embedding_json()`.
    pub fn embed(&self, text: &str) -> AiResult {
        self.embeds(vec![json!(text)])
    }

    /// The same for a JSON list of texts, all in one request: `embeddings_json()`.
    pub fn embed_many(&self, texts_json: &str) -> AiResult {
        match serde_json::from_str::<Vec<String>>(texts_json) {
            Ok(texts) if !texts.is_empty() => {
                self.embeds(texts.into_iter().map(Value::String).collect())
            }
            _ => AiResult::failed("AI: expected a JSON list of texts"),
        }
    }

    fn embeds(&self, mut texts: Vec<Value>) -> AiResult {
        let (path, body) = match self.wire {
            Wire::Anthropic => return AiResult::failed("AI: Anthropic has no embeddings"),
            Wire::Gemini => {
                let model = format!("models/{}", self.model.trim_start_matches("models/"));
                let all: Vec<Value> = texts
                    .iter()
                    .map(|t| json!({"model":model,"content":{"parts":[{"text":t}]}}))
                    .collect();
                (
                    format!("{model}:batchEmbedContents"),
                    json!({"requests":all}),
                )
            }
            _ => {
                let input = if texts.len() == 1 {
                    texts.remove(0)
                } else {
                    texts.into()
                };
                (
                    "embeddings".into(),
                    json!({"model":self.model,"input":input}),
                )
            }
        };
        self.go(self.wire, &path, Some(body), Asked::Numbers)
            .finish()
    }

    /// The names of the models that the key may use: `models_json()`.
    pub fn models(&self) -> AiResult {
        let path = match self.wire {
            Wire::Gemini => "models?pageSize=1000",
            Wire::Anthropic => "models?limit=1000",
            _ => "models",
        };
        self.go(self.wire, path, None, Asked::Names).finish()
    }

    /// Any other part of the API: posts JSON to a path under the endpoint, with the key and the
    /// headers of this client, and keeps the answer in `raw_json()`. An empty body asks with GET.
    pub fn call(&self, path: &str, body_json: &str) -> AiResult {
        let body = match body_json {
            "" => None,
            text => match serde_json::from_str(text) {
                Ok(body) => Some(body),
                Err(_) => return AiResult::failed("AI: invalid request JSON"),
            },
        };
        if path.contains("://") || path.split('/').any(|p| p == "..") {
            return AiResult::failed("AI: the path must stay under the endpoint");
        }
        self.go(self.wire, path.trim_start_matches('/'), body, Asked::Raw)
            .finish()
    }

    pub(crate) fn go(&self, wire: Wire, path: &str, body: Option<Value>, kind: Asked) -> AiStream {
        AiStream::begin(vec![(0, self.prepare(wire, path, body, kind))])
    }

    fn prepare(&self, wire: Wire, path: &str, body: Option<Value>, kind: Asked) -> Ready {
        let mut http = self.template.clone();
        let stream = kind == Asked::Stream;
        http.address(
            if body.is_some() { "POST" } else { "GET" },
            &format!("{}{path}", self.base),
        );
        if let Some(body) = body {
            http.json(body.to_string());
        }
        http.header(
            "Accept",
            if stream {
                "text/event-stream"
            } else {
                "application/json"
            },
        );
        if stream {
            // A compressed stream may be held back until there is enough of it.
            http.header("Accept-Encoding", "identity");
        }
        if wire == Wire::Anthropic {
            http.header("anthropic-version", "2023-06-01");
        }
        if !self.key.is_empty() {
            match self.wire {
                Wire::Anthropic => http.header("x-api-key", &self.key),
                Wire::Gemini => http.header("x-goog-api-key", &self.key),
                _ => http.bearer(&self.key),
            };
        }
        http.timeout(self.total as i64);
        Ready {
            http,
            wire,
            kind,
            key: self.key.clone(),
            idle: self.idle,
            total: self.total,
            retries: self.retries,
        }
    }
}

/// A request ready to be sent, any number of times.
pub(crate) struct Ready {
    pub(crate) http: HttpRequest,
    pub(crate) wire: Wire,
    pub(crate) kind: Asked,
    pub(crate) key: String,
    pub(crate) idle: u64,
    pub(crate) total: u64,
    pub(crate) retries: u32,
}

pub(crate) fn object(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok().filter(Value::is_object)
}

fn lay(over: &mut Value, fields: Option<Value>) {
    match fields {
        Some(fields) if over.is_null() => *over = fields,
        // Kept as given: a null still has to take the field out of the request.
        Some(Value::Object(fields)) => {
            for (name, value) in fields {
                match over.get_mut(&name) {
                    Some(old) if old.is_object() && value.is_object() => merge(old, &value),
                    _ => over[&name] = value,
                }
            }
        }
        _ => {}
    }
}

/// One request: a conversation, the tools the model may ask for, and who answers instead when
/// the first one is slow or fails.
#[derive(Clone, Debug)]
pub struct AiRequest {
    pub(crate) client: AiClient,
    pub(crate) turns: Vec<Turn>,
    pub(crate) tools: Vec<Tool>,
    pub(crate) system: Option<String>,
    pub(crate) choice: Option<String>,
    pub(crate) extra: Value,
    backups: Vec<(u64, AiRequest)>,
}

impl AiRequest {
    /// A system prompt for this conversation in place of the client's.
    pub fn system(&mut self, prompt: &str) -> i64 {
        self.system = Some(prompt.into());
        0
    }

    fn said(&mut self, part: Part, joins: bool) -> i64 {
        match self.turns.last_mut() {
            Some(Turn::User(parts)) if joins => parts.push(part),
            _ => self.turns.push(Turn::User(vec![part])),
        }
        0
    }

    /// What the person says. Right after `image` it belongs to that picture.
    pub fn user(&mut self, text: &str) -> i64 {
        let joins = matches!(self.turns.last(), Some(Turn::User(p)) if !matches!(p.last(), Some(Part::Text(_))));
        self.said(Part::Text(text.into()), joins)
    }

    /// A picture in base64, `image/jpeg` for instance, in the same turn as the text around it.
    pub fn image(&mut self, media_type: &str, base64: &str) -> i64 {
        self.said(Part::Image(media_type.into(), base64.into()), true)
    }

    pub fn image_url(&mut self, url: &str) -> i64 {
        self.said(Part::Link(url.into()), true)
    }

    /// Something the model said before.
    pub fn assistant(&mut self, text: &str) -> i64 {
        self.turns
            .push(Turn::Answer(Box::new(AiResult::said(text))));
        0
    }

    /// The answer of the model, tool calls included, so that the conversation goes on from it.
    pub fn reply(&mut self, answer: &AiResult) -> i64 {
        if !answer.ok() {
            return INVALID;
        }
        self.turns.push(Turn::Answer(Box::new(answer.clone())));
        0
    }

    /// A function the model may ask for, with the JSON Schema of its arguments.
    pub fn tool(&mut self, name: &str, about: &str, schema_json: &str) -> i64 {
        let Some(schema) = object(schema_json).filter(|_| !name.is_empty()) else {
            return INVALID;
        };
        self.tools.push(Tool {
            name: name.into(),
            about: about.into(),
            schema,
        });
        0
    }

    /// `auto`, `none`, `required`, or the name of the tool that must be used.
    pub fn tool_choice(&mut self, choice: &str) -> i64 {
        self.choice = Some(choice.into());
        0
    }

    /// What came out of a call that the model asked for.
    pub fn tool_result(&mut self, id: &str, text: &str) -> i64 {
        self.turns.push(Turn::Tool(id.into(), text.into()));
        0
    }

    /// Like `AiClient.extra`, for this request alone.
    pub fn extra(&mut self, json: &str) -> i64 {
        let fields = object(json);
        let good = fields.is_some();
        lay(&mut self.extra, fields);
        if good {
            0
        } else {
            INVALID
        }
    }

    /// Asks `other` too when nothing has come after so many milliseconds, or at once when this
    /// one fails. Whoever speaks first answers, and the rest are cancelled. Several can be added;
    /// each waits for the one before.
    pub fn backup(&mut self, other: &AiRequest, after_milliseconds: i64) -> i64 {
        let Ok(after) = u64::try_from(after_milliseconds) else {
            return INVALID;
        };
        self.backups.push((after, other.clone()));
        0
    }

    /// The body as it is sent, for logs and tests.
    pub fn body_json(&self, stream: bool) -> String {
        wire::body(self, stream, false).to_string()
    }

    fn ready(&self, stream: bool, object: bool) -> Ready {
        let c = &self.client;
        let kind = match (stream, object) {
            (true, _) => Asked::Stream,
            (_, true) => Asked::Object,
            _ => Asked::Whole,
        };
        c.prepare(
            c.wire,
            &c.wire.path(&c.model, stream),
            Some(wire::body(self, stream, object)),
            kind,
        )
    }

    fn all(&self, stream: bool, object: bool, after: u64, into: &mut Vec<(u64, Ready)>) {
        into.push((after, self.ready(stream, object)));
        for (after, other) in &self.backups {
            other.all(stream, object, *after, into);
        }
    }

    fn begin(&self, stream: bool, object: bool) -> AiStream {
        let mut all = Vec::new();
        self.all(stream, object, 0, &mut all);
        AiStream::begin(all)
    }

    /// Sends it and waits for the whole answer.
    pub fn send(&self) -> AiResult {
        self.begin(false, false).finish()
    }

    /// The same for a JSON object: `output_json()`.
    pub fn send_object(&self) -> AiResult {
        self.begin(false, true).finish()
    }

    /// Sends it and returns at once; the answer arrives in the background.
    pub fn start(&self) -> AiStream {
        self.begin(true, false)
    }

    /// Sends it and hands over each event as soon as it is there: see `AiStream.each`.
    pub fn each(&self, cancel: &AtomicBool, on: impl FnMut(&AiEvent) -> bool) -> AiResult {
        self.start().each(cancel, on)
    }
}
