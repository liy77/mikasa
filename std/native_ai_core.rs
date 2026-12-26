// Shared bounded OpenAI-compatible HTTP/SSE client. No provider credentials
// are read implicitly; callers explicitly choose a trusted endpoint and key.
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read},
    time::Duration,
};
use url::Url;

const AI_INPUT: usize = 128 * 1024;
const AI_BODY: usize = 256 * 1024;
const AI_EVENT: usize = 32 * 1024;
const AI_STREAM_TOTAL: usize = 8 * 1024 * 1024;
const AI_RESOURCES: usize = 64;

struct AiConfig {
    base: Url,
    model: String,
    key: String,
    system: String,
    schema: Option<Value>,
    timeout: u64,
    max_tokens: u64,
    temperature_milli: Option<i64>,
}

impl AiConfig {
    fn endpoint(&self, embedding: bool) -> Result<Url, String> {
        self.base
            .join(if embedding {
                "embeddings"
            } else {
                "chat/completions"
            })
            .map_err(|_| "AI: invalid endpoint".into())
    }
    fn build(&self, mode: i64, prompt: &str) -> Result<Value, String> {
        if prompt.len() > AI_INPUT {
            return Err("AI: input exceeds limit".into());
        }
        if mode == 3 {
            return Ok(json!({"model":self.model,"input":prompt}));
        }
        let mut request = if mode == 4 {
            let input: Value =
                serde_json::from_str(prompt).map_err(|_| "AI: invalid request JSON")?;
            let object = input.as_object().ok_or("AI: expected request object")?;
            if object.get("messages").and_then(Value::as_array).is_none() {
                return Err("AI: messages must be an array".into());
            }
            // Only documented provider option keys; no endpoint/auth override.
            if object.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "messages"
                        | "tools"
                        | "tool_choice"
                        | "response_format"
                        | "max_tokens"
                        | "temperature"
                        | "top_p"
                        | "stop"
                        | "seed"
                )
            }) {
                return Err("AI: unsupported request option".into());
            }
            input
        } else {
            let mut messages = Vec::new();
            if !self.system.is_empty() {
                messages.push(json!({"role":"system","content":self.system}));
            }
            messages.push(json!({"role":"user","content":prompt}));
            json!({"messages":messages})
        };
        request["model"] = json!(self.model);
        request["stream"] = json!(mode == 2);
        if self.max_tokens > 0 && request.get("max_tokens").is_none() {
            request["max_tokens"] = json!(self.max_tokens);
        }
        if let Some(temp) = self.temperature_milli {
            if request.get("temperature").is_none() {
                request["temperature"] = json!(temp as f64 / 1000.0);
            }
        }
        if mode == 1 {
            request["response_format"] = match &self.schema {
                Some(schema) => {
                    json!({"type":"json_schema","json_schema":{"name":"mikasa_output","strict":true,"schema":schema}})
                }
                None => json!({"type":"json_object"}),
            };
        }
        Ok(request)
    }
    fn send(&self, mode: i64, prompt: &str) -> Result<ureq::Response, AiFailure> {
        let body = self.build(mode, prompt).map_err(AiFailure::local)?;
        let endpoint = self.endpoint(mode == 3).map_err(AiFailure::local)?;
        let body = serde_json::to_string(&body)
            .map_err(|_| AiFailure::local("AI: request serialization failed"))?;
        if body.len() > AI_BODY {
            return Err(AiFailure::local("AI: serialized request exceeds limit"));
        }
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout_connect(Duration::from_millis(self.timeout))
            .timeout(Duration::from_millis(self.timeout))
            .build();
        let mut request = agent
            .post(endpoint.as_str())
            .set("Content-Type", "application/json")
            .set(
                "Accept",
                if mode == 2 {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            );
        if !self.key.is_empty() {
            request = request.set("Authorization", &format!("Bearer {}", self.key));
        }
        match request.send_string(&body) {
            Ok(response) => Ok(response),
            Err(ureq::Error::Status(_, response)) => Ok(response),
            // Do not include the URL, prompt, key, or request in diagnostics.
            Err(_) => Err(AiFailure::local("AI: transport failed or timed out")),
        }
    }
}

struct AiFailure {
    message: String,
}
impl AiFailure {
    fn local(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

struct AiOutput {
    status: i64,
    raw: Value,
    raw_text: String,
    error: String,
    object: String,
}
impl AiOutput {
    fn failed(message: impl Into<String>) -> Self {
        Self {
            status: 0,
            raw: Value::Null,
            raw_text: String::new(),
            error: message.into(),
            object: String::new(),
        }
    }
    fn read(response: ureq::Response, mode: i64) -> Self {
        let status = i64::from(response.status());
        let mut raw = Vec::new();
        let mut reader = response.into_reader().take((AI_BODY + 1) as u64);
        if reader.read_to_end(&mut raw).is_err() || raw.len() > AI_BODY {
            return Self {
                status,
                ..Self::failed("AI: response read failed or exceeds limit")
            };
        }
        let Ok(raw_text) = String::from_utf8(raw) else {
            return Self {
                status,
                ..Self::failed("AI: response is not UTF-8")
            };
        };
        let Ok(raw) = serde_json::from_str::<Value>(&raw_text) else {
            return Self {
                status,
                ..Self::failed("AI: response is not valid JSON")
            };
        };
        let mut result = Self {
            status,
            raw,
            raw_text,
            error: String::new(),
            object: String::new(),
        };
        if !(200..300).contains(&status) {
            result.error = format!("AI: provider returned HTTP {status}");
        } else if mode == 3 {
            let valid = result
                .raw
                .pointer("/data/0/embedding")
                .and_then(Value::as_array)
                .is_some_and(|v| !v.is_empty() && v.iter().all(Value::is_number));
            if !valid {
                result.error = "AI: invalid embedding response".into();
            }
        } else if !result
            .raw
            .pointer("/choices/0/message")
            .and_then(Value::as_object)
            .is_some_and(|message| {
                message.get("content").is_some_and(Value::is_string)
                    || message
                        .get("tool_calls")
                        .and_then(Value::as_array)
                        .is_some_and(|tools| {
                            !tools.is_empty()
                                && tools.iter().all(|tool| {
                                    tool.pointer("/function/name")
                                        .and_then(Value::as_str)
                                        .is_some_and(|name| !name.is_empty())
                                        && tool
                                            .pointer("/function/arguments")
                                            .is_some_and(Value::is_string)
                                })
                        })
            })
        {
            result.error = "AI: missing text or tool calls in completion message".into();
        } else if mode == 1 {
            let text = result
                .raw
                .pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .unwrap_or("");
            match serde_json::from_str::<Value>(text) {
                Ok(value) if value.is_object() => result.object = value.to_string(),
                _ => result.error = "AI: generated content is not a JSON object".into(),
            }
        }
        if result.error.is_empty()
            && [0, 2, 3, 4, 5, 7]
                .iter()
                .any(|&field| result.field(field).len() > if field == 7 { 4096 } else { AI_BODY })
        {
            result.error = "AI: normalized result exceeds output capacity".into();
        }
        result
    }
    fn field(&self, field: i64) -> String {
        let path = |p: &str| self.raw.pointer(p).unwrap_or(&Value::Null);
        match field {
            0 => path("/choices/0/message/content")
                .as_str()
                .unwrap_or("")
                .to_owned(),
            1 => self.raw_text.clone(),
            2 => path("/usage").to_string(),
            3 => path("/choices/0/message/tool_calls").to_string(),
            4 => self.object.clone(),
            5 => path("/data/0/embedding").to_string(),
            6 => self.error.clone(),
            7 => path("/choices/0/finish_reason")
                .as_str()
                .unwrap_or("")
                .to_owned(),
            _ => String::new(),
        }
    }
}

struct AiSse {
    reader: Option<BufReader<Box<dyn Read + Send + Sync>>>,
    status: i64,
    error: String,
    total: usize,
    done: bool,
    last: Value,
    last_raw: String,
}
impl AiSse {
    fn failed(status: i64, message: impl Into<String>) -> Self {
        Self {
            reader: None,
            status,
            error: message.into(),
            total: 0,
            done: true,
            last: Value::Null,
            last_raw: String::new(),
        }
    }
    fn from_response(response: ureq::Response) -> Self {
        let status = i64::from(response.status());
        if !(200..300).contains(&status) {
            return Self::failed(status, format!("AI: provider returned HTTP {status}"));
        }
        if !response.header("Content-Type").is_some_and(|h| {
            h.split(';')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/event-stream"))
        }) {
            return Self::failed(status, "AI: expected text/event-stream");
        }
        Self {
            reader: Some(BufReader::new(response.into_reader())),
            status,
            error: String::new(),
            total: 0,
            done: false,
            last: Value::Null,
            last_raw: String::new(),
        }
    }
    fn stop(&mut self, error: Option<&str>) {
        self.reader = None;
        self.done = true;
        if let Some(e) = error {
            self.error = e.into();
        }
    }
    fn next(&mut self, text_only: bool) -> String {
        if self.done {
            return String::new();
        }
        loop {
            let mut data = String::new();
            loop {
                let mut line = Vec::new();
                let Some(reader) = self.reader.as_mut() else {
                    self.stop(Some("AI: stream closed"));
                    return String::new();
                };
                let count = match reader
                    .take((AI_EVENT + 1) as u64)
                    .read_until(b'\n', &mut line)
                {
                    Ok(count) => count,
                    Err(_) => {
                        self.stop(Some("AI: stream read timeout or transport failure"));
                        return String::new();
                    }
                };
                self.total = self.total.saturating_add(count);
                if count > AI_EVENT || self.total > AI_STREAM_TOTAL {
                    self.stop(Some("AI: stream size limit"));
                    return String::new();
                }
                if count == 0 {
                    self.stop(Some("AI: SSE ended before completion marker"));
                    return String::new();
                }
                let Ok(line) = std::str::from_utf8(&line) else {
                    self.stop(Some("AI: invalid UTF-8 event"));
                    return String::new();
                };
                let line = line.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    if !data.is_empty() {
                        break;
                    } else {
                        continue;
                    }
                }
                if let Some(part) = line.strip_prefix("data:") {
                    if !data.is_empty() {
                        data.push('\n');
                    }
                    data.push_str(part.strip_prefix(' ').unwrap_or(part));
                    if data.len() > AI_EVENT {
                        self.stop(Some("AI: event exceeds limit"));
                        return String::new();
                    }
                }
            }
            if data == "[DONE]" {
                self.stop(None);
                return String::new();
            }
            let Ok(event) = serde_json::from_str::<Value>(&data) else {
                self.stop(Some("AI: invalid SSE JSON"));
                return String::new();
            };
            if event.get("error").is_some() {
                self.stop(Some("AI: provider stream error"));
                return String::new();
            }
            self.last = event;
            self.last_raw = data.clone();
            if !text_only {
                return data;
            }
            if let Some(content) = self
                .last
                .pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
            {
                if !content.is_empty() {
                    return content.to_owned();
                }
            }
        }
    }
}

enum AiResource {
    Client(AiConfig),
    Output(AiOutput),
    Stream(AiSse),
}
#[derive(Default)]
pub(crate) struct AiRegistry {
    next: i64,
    resources: BTreeMap<i64, AiResource>,
}

impl AiRegistry {
    fn insert(&mut self, value: AiResource) -> Result<i64, String> {
        if self.resources.len() >= AI_RESOURCES {
            return Err("AI: resource limit; close finished handles".into());
        }
        self.next = self.next.checked_add(1).ok_or("AI: handle exhausted")?;
        self.resources.insert(self.next, value);
        Ok(self.next)
    }
    pub(crate) fn create(&mut self, base: &str, model: &str) -> Result<i64, String> {
        if base.len() > 4096 || model.is_empty() || model.len() > 256 {
            return Err("AI: invalid endpoint or model".into());
        }
        let mut base = Url::parse(base).map_err(|_| "AI: invalid endpoint")?;
        if !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err("AI: endpoint cannot contain credentials, query or fragment".into());
        }
        let loopback = matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if base.scheme() != "https" && !(base.scheme() == "http" && loopback) {
            return Err("AI: require HTTPS or loopback HTTP".into());
        }
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        self.insert(AiResource::Client(AiConfig {
            base,
            model: model.into(),
            key: String::new(),
            system: String::new(),
            schema: None,
            timeout: 30000,
            max_tokens: 0,
            temperature_milli: None,
        }))
    }
    pub(crate) fn configure(
        &mut self,
        handle: i64,
        field: i64,
        value: &str,
    ) -> Result<i64, String> {
        let Some(AiResource::Client(conf)) = self.resources.get_mut(&handle) else {
            return Err("AI: invalid client".into());
        };
        match field {
            0 if value.len() <= 4096 && value.bytes().all(|b| b.is_ascii_graphic()) => {
                conf.key = value.into()
            }
            1 if value.len() <= AI_INPUT => conf.system = value.into(),
            2 if value.len() <= AI_INPUT => {
                if value.is_empty() {
                    conf.schema = None;
                } else {
                    let schema: Value =
                        serde_json::from_str(value).map_err(|_| "AI: invalid JSON schema")?;
                    if !schema.is_object() {
                        return Err("AI: schema must be an object".into());
                    }
                    conf.schema = Some(schema);
                }
            }
            _ => return Err("AI: invalid option".into()),
        }
        Ok(0)
    }
    pub(crate) fn number(&mut self, handle: i64, field: i64, value: i64) -> Result<i64, String> {
        let Some(AiResource::Client(conf)) = self.resources.get_mut(&handle) else {
            return Err("AI: invalid client".into());
        };
        match field {
            0 if (1..=60000).contains(&value) => conf.timeout = value as u64,
            1 if (0..=65536).contains(&value) => conf.max_tokens = value as u64,
            2 if (0..=2000).contains(&value) => conf.temperature_milli = Some(value),
            _ => return Err("AI: invalid numeric option".into()),
        }
        Ok(0)
    }
    pub(crate) fn request(&mut self, handle: i64, mode: i64, prompt: &str) -> Result<i64, String> {
        if !(0..=4).contains(&mode) || self.resources.len() >= AI_RESOURCES {
            return Err("AI: invalid mode or resource limit".into());
        }
        let Some(AiResource::Client(conf)) = self.resources.get(&handle) else {
            return Err("AI: invalid client".into());
        };
        let response = conf.send(mode, prompt);
        let resource = if mode == 2 {
            AiResource::Stream(match response {
                Ok(r) => AiSse::from_response(r),
                Err(e) => AiSse::failed(0, e.message),
            })
        } else {
            AiResource::Output(match response {
                Ok(r) => AiOutput::read(r, mode),
                Err(e) => AiOutput::failed(e.message),
            })
        };
        self.insert(resource)
    }
    pub(crate) fn meta(&self, handle: i64, field: i64) -> Result<i64, String> {
        match self.resources.get(&handle) {
            Some(AiResource::Client(_)) if field == 0 => Ok(0),
            Some(AiResource::Output(result)) => match field {
                0 => Ok(result.status),
                1 => Ok(i64::from(
                    result.error.is_empty() && (200..300).contains(&result.status),
                )),
                3..=5 if result.error.is_empty() && (200..300).contains(&result.status) => {
                    let path = match field {
                        3 => "/usage/prompt_tokens",
                        4 => "/usage/completion_tokens",
                        _ => "/usage/total_tokens",
                    };
                    result
                        .raw
                        .pointer(path)
                        .and_then(Value::as_i64)
                        .filter(|count| *count >= 0)
                        .ok_or_else(|| "AI: usage count unavailable".into())
                }
                _ => Err("AI: invalid result field".into()),
            },
            Some(AiResource::Stream(stream)) => match field {
                0 => Ok(stream.status),
                1 => Ok(i64::from(
                    stream.error.is_empty() && (200..300).contains(&stream.status),
                )),
                2 => Ok(i64::from(stream.done)),
                _ => Err("AI: invalid stream field".into()),
            },
            _ => Err("AI: invalid handle".into()),
        }
    }
    pub(crate) fn field(&self, handle: i64, field: i64) -> Result<String, String> {
        match self.resources.get(&handle) {
            Some(AiResource::Output(result)) => {
                let value = result.field(field);
                if value.len()
                    > if matches!(field, 6 | 7) {
                        4096
                    } else {
                        AI_BODY
                    }
                {
                    return Err("AI: result field exceeds output capacity".into());
                }
                Ok(value)
            }
            Some(AiResource::Stream(stream)) if field == 6 => Ok(stream.error.clone()),
            Some(AiResource::Stream(stream)) if field == 1 => Ok(stream.last_raw.clone()),
            _ => Err("AI: invalid result handle".into()),
        }
    }
    pub(crate) fn next(&mut self, handle: i64, text_only: bool) -> Result<String, String> {
        match self.resources.get_mut(&handle) {
            Some(AiResource::Stream(stream)) => Ok(stream.next(text_only)),
            _ => Err("AI: invalid stream".into()),
        }
    }
    pub(crate) fn close(&mut self, handle: i64) -> Result<i64, String> {
        self.resources
            .remove(&handle)
            .map(|_| 0)
            .ok_or("AI: invalid handle".into())
    }
}

#[cfg(test)]
mod ai_core_tests {
    use super::*;
    fn stream(bytes: Vec<u8>) -> AiSse {
        AiSse {
            reader: Some(BufReader::new(Box::new(std::io::Cursor::new(bytes)))),
            status: 200,
            error: String::new(),
            total: 0,
            done: false,
            last: Value::Null,
            last_raw: String::new(),
        }
    }
    #[test]
    fn sse_does_not_treat_eof_invalid_json_or_oversize_as_success() {
        let mut good=stream(b": comment\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"one\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n".to_vec());
        assert_eq!(good.next(true), "one");
        assert!(!good.done);
        assert_eq!(good.next(true), "");
        assert!(good.done && good.error.is_empty());
        for bad in [
            b"data: never-json\n\n".to_vec(),
            b"data: {\"choices\":[]}\n\n".to_vec(),
            vec![b'x'; AI_EVENT + 1],
        ] {
            let mut value = stream(bad);
            assert_eq!(value.next(true), "");
            assert!(value.done && !value.error.is_empty());
        }
    }
    #[test]
    fn client_rejects_unsafe_endpoints_and_invalid_options_before_network() {
        let mut registry = AiRegistry::default();
        for endpoint in [
            "http://example.com/v1",
            "https://user:pass@example.com/v1",
            "https://example.com/v1?key=x",
            "file:///tmp/data",
        ] {
            assert!(registry.create(endpoint, "fixture").is_err(), "{endpoint}");
        }
        let client = registry.create("http://127.0.0.1:1/v1", "fixture").unwrap();
        assert!(registry.configure(client, 0, "bad\nheader").is_err());
        assert!(registry.number(client, 0, 0).is_err());
        assert!(registry.configure(client, 2, "[]").is_err());
        let invalid = registry
            .request(client, 4, "{\"messages\":[],\"model\":\"other\"}")
            .unwrap();
        assert_eq!(registry.meta(invalid, 0), Ok(0));
        assert_eq!(registry.meta(invalid, 1), Ok(0));
        assert!(registry.field(invalid, 6).unwrap().contains("unsupported"));
        assert_eq!(registry.close(invalid), Ok(0));
        assert!(registry.meta(invalid, 0).is_err());
        assert_eq!(registry.close(client), Ok(0));
    }
    #[test]
    fn http_redirect_does_not_forward_bearer_credentials() {
        use std::{
            io::{ErrorKind, Write},
            net::{Shutdown, TcpListener},
        };
        let source = TcpListener::bind("127.0.0.1:0").unwrap();
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        target.set_nonblocking(true).unwrap();
        let address = source.local_addr().unwrap();
        let redirected = target.local_addr().unwrap();
        let host = std::thread::spawn(move || {
            let (mut connection, _) = source.accept().unwrap();
            connection
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = BufReader::new(connection.try_clone().unwrap());
            let mut saw_bearer = false;
            let mut content_length = None;
            let mut line = String::new();
            request.read_line(&mut line).unwrap();
            assert_eq!(line, "POST /v1/chat/completions HTTP/1.1\r\n");
            loop {
                line.clear();
                assert_ne!(request.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if line
                    .trim()
                    .eq_ignore_ascii_case("Authorization: Bearer fixture")
                {
                    saw_bearer = true;
                }
                if let Some((_, value)) = line
                    .split_once(':')
                    .filter(|(name, _)| name.eq_ignore_ascii_case("Content-Length"))
                {
                    assert!(content_length.is_none());
                    content_length = Some(value.trim().parse::<usize>().unwrap());
                }
            }
            assert!(saw_bearer);
            // Consume the POST using the same buffered reader: closing a TCP
            // socket with unread data can reset an otherwise valid response.
            let length = content_length.expect("POST must have Content-Length");
            assert!((1..=AI_BODY).contains(&length));
            let mut body = vec![0; length];
            request.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["messages"][0]["content"], "hello");
            let response = format!("HTTP/1.1 302 Found\r\nLocation: http://{redirected}/credential\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}");
            connection.write_all(response.as_bytes()).unwrap();
            connection.shutdown(Shutdown::Write).unwrap();
            // Wait for the client's close, bounded by the read timeout above.
            let _ = request.read(&mut [0u8; 1]);
        });
        let mut registry = AiRegistry::default();
        let client = registry
            .create(&format!("http://{address}/v1"), "fixture")
            .unwrap();
        registry.configure(client, 0, "fixture").unwrap();
        registry.number(client, 0, 2000).unwrap();
        let result = registry.request(client, 0, "hello").unwrap();
        host.join().unwrap();
        assert_eq!(
            target
                .accept()
                .expect_err("client followed redirect")
                .kind(),
            ErrorKind::WouldBlock
        );
        assert_eq!(
            registry.meta(result, 0),
            Ok(302),
            "{}",
            registry.field(result, 6).unwrap()
        );
        assert_eq!(registry.meta(result, 1), Ok(0));
        assert_eq!(registry.field(result, 1).unwrap(), "{}");
        assert_eq!(
            registry.field(result, 6).unwrap(),
            "AI: provider returned HTTP 302"
        );
    }
}
