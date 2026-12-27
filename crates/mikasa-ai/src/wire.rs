// How each provider wants a request written, and how it writes its answer.
use super::client::{AiClient, AiRequest, Part, Turn};
use super::live::{AiEvent, AiResult, Call};
use serde_json::{json, Map, Value};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wire {
    Chat,
    Responses,
    Anthropic,
    Gemini,
}

impl Wire {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "chat" => Self::Chat,
            "responses" => Self::Responses,
            "anthropic" => Self::Anthropic,
            "gemini" => Self::Gemini,
            _ => return None,
        })
    }

    /// What the owners of these addresses speak; everybody else copies Chat Completions.
    pub(crate) fn of(host: &str) -> Self {
        match host {
            "api.anthropic.com" => Self::Anthropic,
            "generativelanguage.googleapis.com" => Self::Gemini,
            _ => Self::Chat,
        }
    }

    pub(crate) fn path(self, model: &str, stream: bool) -> String {
        match self {
            Self::Chat => "chat/completions".into(),
            Self::Responses => "responses".into(),
            Self::Anthropic => "messages".into(),
            Self::Gemini => format!(
                "models/{}:{}",
                model.trim_start_matches("models/"),
                if stream {
                    "streamGenerateContent?alt=sse"
                } else {
                    "generateContent"
                }
            ),
        }
    }
}

/// Puts `from` on top of `into`: objects are joined, a null takes a field away.
pub(crate) fn merge(into: &mut Value, from: &Value) {
    let (Value::Object(old), Value::Object(new)) = (&mut *into, from) else {
        *into = from.clone();
        return;
    };
    for (name, value) in new {
        if value.is_null() {
            old.remove(name);
        } else if let Some(there) = old.get_mut(name) {
            merge(there, value);
        } else {
            old.insert(name.clone(), value.clone());
        }
    }
}

fn data_url(mime: &str, data: &str) -> String {
    let mut url = String::with_capacity(data.len() + mime.len() + 13);
    url.push_str("data:");
    url.push_str(mime);
    url.push_str(";base64,");
    url.push_str(data);
    url
}

fn part(wire: Wire, part: &Part) -> Value {
    match (wire, part) {
        (Wire::Chat | Wire::Anthropic, Part::Text(t)) => json!({"type":"text","text":t}),
        (Wire::Responses, Part::Text(t)) => json!({"type":"input_text","text":t}),
        (Wire::Gemini, Part::Text(t)) => json!({"text":t}),
        (Wire::Chat, Part::Image(mime, data)) => {
            json!({"type":"image_url","image_url":{"url":data_url(mime,data),"detail":"high"}})
        }
        (Wire::Chat, Part::Link(url)) => json!({"type":"image_url","image_url":{"url":url}}),
        (Wire::Responses, Part::Image(mime, data)) => {
            json!({"type":"input_image","image_url":data_url(mime,data)})
        }
        (Wire::Responses, Part::Link(url)) => json!({"type":"input_image","image_url":url}),
        (Wire::Anthropic, Part::Image(mime, data)) => {
            json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
        }
        (Wire::Anthropic, Part::Link(url)) => {
            json!({"type":"image","source":{"type":"url","url":url}})
        }
        (Wire::Gemini, Part::Image(mime, data)) => {
            json!({"inlineData":{"mimeType":mime,"data":data}})
        }
        (Wire::Gemini, Part::Link(url)) => json!({"fileData":{"fileUri":url}}),
    }
}

fn arguments(text: &str) -> Value {
    serde_json::from_str(text)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// An answer of before, written again for `wire`. Its own words are used when the same kind of
/// provider gave it: they carry the signatures that some of them want back.
fn answered(wire: Wire, answer: &AiResult) -> Vec<Value> {
    if answer.wire == Some(wire) && !answer.native.is_empty() {
        return match wire {
            Wire::Chat | Wire::Responses => answer.native.clone(),
            Wire::Anthropic => vec![json!({"role":"assistant","content":answer.native})],
            Wire::Gemini => vec![json!({"role":"model","parts":answer.native})],
        };
    }
    let text = &answer.text;
    match wire {
        Wire::Chat => {
            let mut turn = json!({"role":"assistant","content":text});
            if !answer.calls.is_empty() {
                turn["tool_calls"] = answer.calls.iter().map(Call::json).collect();
            }
            vec![turn]
        }
        Wire::Responses => {
            let mut items = Vec::new();
            if !text.is_empty() {
                items.push(json!({"role":"assistant","content":text}));
            }
            items.extend(answer.calls.iter().map(|c| {
                json!({"type":"function_call","call_id":c.id,"name":c.name,"arguments":c.arguments})
            }));
            items
        }
        Wire::Anthropic => {
            let mut blocks = Vec::new();
            if !text.is_empty() {
                blocks.push(json!({"type":"text","text":text}));
            }
            blocks.extend(answer.calls.iter().map(
                |c| json!({"type":"tool_use","id":c.id,"name":c.name,"input":arguments(&c.arguments)}),
            ));
            vec![json!({"role":"assistant","content":blocks})]
        }
        Wire::Gemini => {
            let mut parts = Vec::new();
            if !text.is_empty() {
                parts.push(json!({"text":text}));
            }
            parts.extend(
                answer.calls.iter().map(
                    |c| json!({"functionCall":{"name":c.name,"args":arguments(&c.arguments)}}),
                ),
            );
            vec![json!({"role":"model","parts":parts})]
        }
    }
}

/// Adds to the turn of the user that is open, or opens one: two in a row are refused by some.
fn user(turns: &mut Vec<Value>, wire: Wire, parts: Vec<Value>) {
    let field = if wire == Wire::Gemini {
        "parts"
    } else {
        "content"
    };
    if let Some(last) = turns
        .last_mut()
        .filter(|t| t["role"] == "user")
        .and_then(|t| t[field].as_array_mut())
    {
        last.extend(parts);
    } else {
        turns.push(json!({"role":"user", field:parts}));
    }
}

fn turns(wire: Wire, all: &[Turn]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut names: Vec<(&str, &str)> = Vec::new();
    for turn in all {
        match turn {
            Turn::User(parts) => match (wire, &parts[..]) {
                // The plain form is what every copy of Chat Completions understands.
                (Wire::Chat, [Part::Text(text)]) => out.push(json!({"role":"user","content":text})),
                _ => user(
                    &mut out,
                    wire,
                    parts.iter().map(|p| part(wire, p)).collect(),
                ),
            },
            Turn::Answer(answer) => {
                names.extend(answer.calls.iter().map(|c| (&c.id[..], &c.name[..])));
                out.extend(answered(wire, answer));
            }
            Turn::Tool(id, text) => match wire {
                Wire::Chat => out.push(json!({"role":"tool","tool_call_id":id,"content":text})),
                Wire::Responses => {
                    out.push(json!({"type":"function_call_output","call_id":id,"output":text}))
                }
                Wire::Anthropic => user(
                    &mut out,
                    wire,
                    vec![json!({"type":"tool_result","tool_use_id":id,"content":text})],
                ),
                Wire::Gemini => {
                    let name = names
                        .iter()
                        .rev()
                        .find(|n| n.0 == id)
                        .map_or(&id[..], |n| n.1);
                    let answer =
                        json!({"functionResponse":{"name":name,"response":{"result":text}}});
                    user(&mut out, wire, vec![answer]);
                }
            },
        }
    }
    out
}

/// The body of a request, and what its answer should be read as.
pub(crate) fn body(request: &AiRequest, stream: bool, object: bool) -> Value {
    let c: &AiClient = &request.client;
    let wire = c.wire;
    let turns = turns(wire, &request.turns);
    let system = request.system.as_ref().unwrap_or(&c.system);
    let temperature = c.temperature.map(|t| t as f64 / 1000.0);
    let tools = &request.tools;
    let choice = request.choice.as_deref();
    let mut out = match wire {
        Wire::Chat => {
            let mut messages = Vec::with_capacity(turns.len() + 1);
            if !system.is_empty() {
                messages.push(json!({"role":"system","content":system}));
            }
            messages.extend(turns);
            let mut out = json!({"model":c.model,"messages":messages,"stream":stream});
            let openai = c.host() == "api.openai.com";
            if c.tokens > 0 {
                // The reasoning models of OpenAI refuse the old name, the others the new one.
                out[if openai {
                    "max_completion_tokens"
                } else {
                    "max_tokens"
                }] = json!(c.tokens);
            }
            if openai && stream {
                out["stream_options"] = json!({"include_usage":true});
            }
            if !c.effort.is_empty() {
                out["reasoning_effort"] = json!(c.effort);
            }
            if !tools.is_empty() {
                out["tools"] = tools
                    .iter()
                    .map(|t| json!({"type":"function","function":{"name":t.name,"description":t.about,"parameters":t.schema}}))
                    .collect();
                if let Some(choice) = choice {
                    out["tool_choice"] = match choice {
                        "auto" | "none" | "required" => json!(choice),
                        name => json!({"type":"function","function":{"name":name}}),
                    };
                }
            }
            if object {
                out["response_format"] = match &c.schema {
                    Some(schema) => {
                        json!({"type":"json_schema","json_schema":{"name":"mikasa_output","strict":true,"schema":schema}})
                    }
                    None => json!({"type":"json_object"}),
                };
            }
            out
        }
        Wire::Responses => {
            let mut out = json!({"model":c.model,"input":turns,"stream":stream,"store":false});
            if !system.is_empty() {
                out["instructions"] = json!(system);
            }
            if c.tokens > 0 {
                out["max_output_tokens"] = json!(c.tokens);
            }
            if !c.effort.is_empty() {
                out["reasoning"] = json!({"effort":c.effort});
            }
            if !tools.is_empty() {
                // Nothing is stored there, so what the model thought before a call comes along.
                out["include"] = json!(["reasoning.encrypted_content"]);
                out["tools"] = tools
                    .iter()
                    .map(|t| json!({"type":"function","name":t.name,"description":t.about,"parameters":t.schema,"strict":false}))
                    .collect();
                if let Some(choice) = choice {
                    out["tool_choice"] = match choice {
                        "auto" | "none" | "required" => json!(choice),
                        name => json!({"type":"function","name":name}),
                    };
                }
            }
            if object {
                out["text"] = json!({"format": match &c.schema {
                    Some(schema) => json!({"type":"json_schema","name":"mikasa_output","strict":true,"schema":schema}),
                    None => json!({"type":"json_object"}),
                }});
            }
            out
        }
        Wire::Anthropic => {
            let most = if c.tokens > 0 { c.tokens } else { 4096 };
            let mut out =
                json!({"model":c.model,"messages":turns,"max_tokens":most,"stream":stream});
            if !system.is_empty() {
                out["system"] = if c.cache {
                    json!([{"type":"text","text":system,"cache_control":{"type":"ephemeral"}}])
                } else {
                    json!(system)
                };
            }
            let mut config = Map::new();
            if !c.effort.is_empty() {
                config.insert("effort".into(), json!(c.effort));
            }
            if let Some(schema) = c.schema.as_ref().filter(|_| object) {
                config.insert(
                    "format".into(),
                    json!({"type":"json_schema","schema":schema}),
                );
            }
            if !config.is_empty() {
                out["output_config"] = Value::Object(config);
            }
            if !tools.is_empty() {
                out["tools"] = tools
                    .iter()
                    .map(|t| json!({"name":t.name,"description":t.about,"input_schema":t.schema}))
                    .collect();
                if let Some(choice) = choice {
                    out["tool_choice"] = match choice {
                        "auto" | "none" => json!({"type":choice}),
                        "required" => json!({"type":"any"}),
                        name => json!({"type":"tool","name":name}),
                    };
                }
            }
            out
        }
        Wire::Gemini => {
            let mut out = json!({"contents":turns});
            if !system.is_empty() {
                out["systemInstruction"] = json!({"parts":[{"text":system}]});
            }
            let mut config = Map::new();
            if c.tokens > 0 {
                config.insert("maxOutputTokens".into(), json!(c.tokens));
            }
            if let Some(t) = temperature {
                config.insert("temperature".into(), json!(t));
            }
            if !c.effort.is_empty() {
                config.insert("thinkingConfig".into(), json!({"thinkingLevel":c.effort}));
            }
            if object {
                config.insert("responseMimeType".into(), json!("application/json"));
                if let Some(schema) = &c.schema {
                    config.insert("responseJsonSchema".into(), schema.clone());
                }
            }
            if !config.is_empty() {
                out["generationConfig"] = Value::Object(config);
            }
            if !tools.is_empty() {
                let list: Vec<Value> = tools
                    .iter()
                    .map(|t| json!({"name":t.name,"description":t.about,"parametersJsonSchema":t.schema}))
                    .collect();
                out["tools"] = json!([{"functionDeclarations":list}]);
                if let Some(choice) = choice {
                    out["toolConfig"] = json!({"functionCallingConfig": match choice {
                        "auto" => json!({"mode":"AUTO"}),
                        "none" => json!({"mode":"NONE"}),
                        "required" => json!({"mode":"ANY"}),
                        name => json!({"mode":"ANY","allowedFunctionNames":[name]}),
                    }});
                }
            }
            out
        }
    };
    if let Some(t) = temperature.filter(|_| wire != Wire::Gemini) {
        out["temperature"] = json!(t);
    }
    for extra in [&c.extra, &request.extra] {
        if !extra.is_null() {
            merge(&mut out, extra);
        }
    }
    out
}

/// What an event of a stream means for the stream itself.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    More,
    Done,
    Failed,
}

fn text_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// The same few words for why every provider stopped.
fn reason(told: &str) -> String {
    match told {
        "end_turn" | "stop_sequence" | "STOP" | "completed" | "stop" => "stop",
        "max_tokens" | "max_output_tokens" | "MAX_TOKENS" | "length" => "length",
        "tool_use" | "tool_calls" | "function_call" => "tool_calls",
        "refusal" | "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII" => {
            "content_filter"
        }
        other => return other.to_ascii_lowercase(),
    }
    .into()
}

/// Reads the events of one answer.
#[derive(Default)]
pub(crate) struct Reader {
    /// Calls whose arguments are still arriving, by their place in the answer.
    open: Vec<(u64, Call)>,
    ended: bool,
}

type Events = VecDeque<AiEvent>;

impl Reader {
    /// Whether the answer said that it is complete, for providers that just close.
    pub(crate) fn complete(&self) -> bool {
        self.ended
    }

    fn text(&self, piece: &str, out: &mut AiResult, events: &mut Events) {
        if !piece.is_empty() {
            out.text.push_str(piece);
            events.push_back(AiEvent::Text(piece.into()));
        }
    }

    fn thought(&self, piece: &str, out: &mut AiResult, events: &mut Events) {
        if !piece.is_empty() {
            out.thinking.push_str(piece);
            events.push_back(AiEvent::Thinking(piece.into()));
        }
    }

    fn slot(&mut self, place: u64) -> &mut Call {
        let i = self
            .open
            .iter()
            .position(|c| c.0 == place)
            .unwrap_or_else(|| {
                self.open.push((place, Call::default()));
                self.open.len() - 1
            });
        &mut self.open[i].1
    }

    fn argument(&mut self, place: u64, piece: &str, events: &mut Events) {
        let call = self.slot(place);
        call.arguments.push_str(piece);
        if !piece.is_empty() {
            events.push_back(AiEvent::ToolPart {
                id: call.id.clone(),
                name: call.name.clone(),
                part: piece.into(),
            });
        }
    }

    fn close(&mut self, place: Option<u64>, out: &mut AiResult, events: &mut Events) {
        let mut i = 0;
        while i < self.open.len() {
            if place.is_some_and(|p| p != self.open[i].0) {
                i += 1;
                continue;
            }
            let (_, call) = self.open.remove(i);
            called(call, out, events);
        }
    }

    /// One event of a stream, or a whole Gemini answer, which has the same form.
    pub(crate) fn read(
        &mut self,
        wire: Wire,
        v: &Value,
        out: &mut AiResult,
        events: &mut Events,
    ) -> Step {
        match wire {
            Wire::Chat => self.chat(v, out, events),
            Wire::Responses => self.responses(v, out, events),
            Wire::Anthropic => self.anthropic(v, out, events),
            Wire::Gemini => self.gemini(v, out, events),
        }
    }

    fn chat(&mut self, v: &Value, out: &mut AiResult, events: &mut Events) -> Step {
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            out.refused(e);
            return Step::Failed;
        }
        out.count(&v["usage"]);
        let choice = &v["choices"][0];
        let delta = &choice["delta"];
        for name in ["reasoning_content", "reasoning"] {
            if let Some(piece) = delta[name].as_str() {
                self.thought(piece, out, events);
                break;
            }
        }
        self.text(text_of(&delta["content"]), out, events);
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            let place = call["index"].as_u64().unwrap_or(0);
            // The next call begins when the one before is complete.
            if let Some(before) = self.open.last().map(|c| c.0).filter(|p| *p != place) {
                self.close(Some(before), out, events);
            }
            let slot = self.slot(place);
            if let Some(id) = call["id"].as_str().filter(|s| !s.is_empty()) {
                slot.id = id.into();
            }
            if let Some(name) = call["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                slot.name = name.into();
            }
            self.argument(place, text_of(&call["function"]["arguments"]), events);
        }
        if let Some(told) = choice["finish_reason"].as_str() {
            self.close(None, out, events);
            out.finish = reason(told);
            self.ended = true;
        }
        Step::More
    }

    /// The end of a Chat Completions stream: the message as the provider would write it.
    pub(crate) fn seal(&mut self, wire: Wire, out: &mut AiResult, events: &mut Events) {
        self.close(None, out, events);
        if wire == Wire::Chat && out.native.is_empty() {
            let mut turn = json!({"role":"assistant","content":out.text});
            if !out.calls.is_empty() {
                turn["tool_calls"] = out.calls.iter().map(Call::json).collect();
            }
            out.native = vec![turn];
        }
    }

    fn responses(&mut self, v: &Value, out: &mut AiResult, events: &mut Events) -> Step {
        let place = v["output_index"].as_u64().unwrap_or(0);
        match text_of(&v["type"]) {
            "response.output_text.delta" => self.text(text_of(&v["delta"]), out, events),
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                self.thought(text_of(&v["delta"]), out, events)
            }
            "response.output_item.added" if v["item"]["type"] == "function_call" => {
                let slot = self.slot(place);
                slot.id = text_of(&v["item"]["call_id"]).into();
                slot.name = text_of(&v["item"]["name"]).into();
            }
            "response.function_call_arguments.delta" => {
                self.argument(place, text_of(&v["delta"]), events)
            }
            "response.output_item.done" => {
                let item = &v["item"];
                out.native.push(returned(item));
                if item["type"] == "function_call" {
                    self.open.retain(|c| c.0 != place);
                    called(
                        Call {
                            id: text_of(&item["call_id"]).into(),
                            name: text_of(&item["name"]).into(),
                            arguments: text_of(&item["arguments"]).into(),
                        },
                        out,
                        events,
                    );
                }
            }
            "response.completed" | "response.incomplete" => {
                self.ended = true;
                out.count(&v["response"]["usage"]);
                out.finish = responses_reason(&v["response"], out);
                return Step::Done;
            }
            "response.failed" => {
                out.refused(&v["response"]["error"]);
                return Step::Failed;
            }
            "error" => {
                out.refused(v.get("error").unwrap_or(v));
                return Step::Failed;
            }
            _ => {}
        }
        Step::More
    }

    fn anthropic(&mut self, v: &Value, out: &mut AiResult, events: &mut Events) -> Step {
        let place = v["index"].as_u64().unwrap_or(0);
        match text_of(&v["type"]) {
            "message_start" => out.count(&v["message"]["usage"]),
            "content_block_start" => {
                let block = &v["content_block"];
                out.native.push(block.clone());
                match text_of(&block["type"]) {
                    "tool_use" => {
                        let slot = self.slot(place);
                        slot.id = text_of(&block["id"]).into();
                        slot.name = text_of(&block["name"]).into();
                    }
                    "text" => self.text(text_of(&block["text"]), out, events),
                    _ => {}
                }
            }
            "content_block_delta" => {
                let delta = &v["delta"];
                let (field, piece) = match text_of(&delta["type"]) {
                    "text_delta" => ("text", text_of(&delta["text"])),
                    "thinking_delta" => ("thinking", text_of(&delta["thinking"])),
                    "signature_delta" => ("signature", text_of(&delta["signature"])),
                    "input_json_delta" => {
                        self.argument(place, text_of(&delta["partial_json"]), events);
                        return Step::More;
                    }
                    _ => return Step::More,
                };
                if let Some(block) = out.native.last_mut() {
                    match &mut block[field] {
                        Value::String(s) => s.push_str(piece),
                        other => *other = json!(piece),
                    }
                }
                match field {
                    "text" => self.text(piece, out, events),
                    "thinking" => self.thought(piece, out, events),
                    _ => {}
                }
            }
            "content_block_stop" => {
                if let Some(call) = self.open.iter().find(|c| c.0 == place) {
                    let input = arguments(&call.1.arguments);
                    if let Some(block) = out.native.last_mut() {
                        block["input"] = input;
                    }
                    self.close(Some(place), out, events);
                }
            }
            "message_delta" => {
                out.count(&v["usage"]);
                if let Some(told) = v["delta"]["stop_reason"].as_str() {
                    out.finish = reason(told);
                    self.ended = true;
                }
            }
            "message_stop" => {
                self.ended = true;
                return Step::Done;
            }
            "error" => {
                out.refused(&v["error"]);
                return Step::Failed;
            }
            _ => {}
        }
        Step::More
    }

    fn gemini(&mut self, v: &Value, out: &mut AiResult, events: &mut Events) -> Step {
        if let Some(e) = v.get("error") {
            out.refused(e);
            return Step::Failed;
        }
        out.count(&v["usageMetadata"]);
        if let Some(why) = v["promptFeedback"]["blockReason"].as_str() {
            out.finish = "content_filter".into();
            out.error = format!("AI: the request was blocked ({why})");
            return Step::Failed;
        }
        let candidate = &v["candidates"][0];
        for part in candidate["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            out.native.push(part.clone());
            if let Some(piece) = part["text"].as_str() {
                if part["thought"].as_bool() == Some(true) {
                    self.thought(piece, out, events);
                } else {
                    self.text(piece, out, events);
                }
            }
            if let Some(call) = part.get("functionCall") {
                let id = match text_of(&call["id"]) {
                    "" => format!("call_{}", out.calls.len() + 1),
                    id => id.into(),
                };
                called(
                    Call {
                        id,
                        name: text_of(&call["name"]).into(),
                        arguments: call.get("args").map_or("{}".into(), Value::to_string),
                    },
                    out,
                    events,
                );
            }
        }
        if let Some(told) = candidate["finishReason"].as_str() {
            out.finish = if out.calls.is_empty() {
                reason(told)
            } else {
                "tool_calls".into()
            };
            self.ended = true;
        }
        Step::More
    }

    /// An answer that came in one piece.
    pub(crate) fn whole(&mut self, wire: Wire, v: &Value, out: &mut AiResult, events: &mut Events) {
        match wire {
            Wire::Gemini => {
                self.gemini(v, out, events);
            }
            Wire::Chat => {
                if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
                    return out.refused(e);
                }
                out.count(&v["usage"]);
                let message = &v["choices"][0]["message"];
                for name in ["reasoning_content", "reasoning"] {
                    if let Some(all) = message[name].as_str() {
                        self.thought(all, out, events);
                        break;
                    }
                }
                self.text(text_of(&message["content"]), out, events);
                for call in message["tool_calls"].as_array().into_iter().flatten() {
                    called(
                        Call {
                            id: text_of(&call["id"]).into(),
                            name: text_of(&call["function"]["name"]).into(),
                            arguments: text_of(&call["function"]["arguments"]).into(),
                        },
                        out,
                        events,
                    );
                }
                if message.is_object() {
                    out.native = vec![message.clone()];
                }
                out.finish = reason(text_of(&v["choices"][0]["finish_reason"]));
                let named = out.calls.iter().all(|c| !c.name.is_empty());
                if !message["content"].is_string() && out.calls.is_empty() || !named {
                    out.error = "AI: missing text or tool calls in completion message".into();
                }
            }
            Wire::Responses => {
                if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
                    return out.refused(e);
                }
                for item in v["output"].as_array().into_iter().flatten() {
                    out.native.push(returned(item));
                    match text_of(&item["type"]) {
                        "message" => {
                            for part in item["content"].as_array().into_iter().flatten() {
                                self.text(text_of(&part["text"]), out, events);
                            }
                        }
                        "reasoning" => {
                            for part in item["summary"].as_array().into_iter().flatten() {
                                self.thought(text_of(&part["text"]), out, events);
                            }
                        }
                        "function_call" => called(
                            Call {
                                id: text_of(&item["call_id"]).into(),
                                name: text_of(&item["name"]).into(),
                                arguments: text_of(&item["arguments"]).into(),
                            },
                            out,
                            events,
                        ),
                        _ => {}
                    }
                }
                out.count(&v["usage"]);
                out.finish = responses_reason(v, out);
            }
            Wire::Anthropic => {
                if v["type"] == "error" {
                    return out.refused(&v["error"]);
                }
                for block in v["content"].as_array().into_iter().flatten() {
                    out.native.push(block.clone());
                    match text_of(&block["type"]) {
                        "text" => self.text(text_of(&block["text"]), out, events),
                        "thinking" => self.thought(text_of(&block["thinking"]), out, events),
                        "tool_use" => called(
                            Call {
                                id: text_of(&block["id"]).into(),
                                name: text_of(&block["name"]).into(),
                                arguments: block["input"].to_string(),
                            },
                            out,
                            events,
                        ),
                        _ => {}
                    }
                }
                out.count(&v["usage"]);
                out.finish = reason(text_of(&v["stop_reason"]));
            }
        }
        if out.error.is_empty() && out.native.is_empty() {
            out.error = "AI: the answer has neither text nor tool calls".into();
        }
    }
}

fn called(call: Call, out: &mut AiResult, events: &mut Events) {
    events.push_back(AiEvent::Tool {
        id: call.id.clone(),
        name: call.name.clone(),
        arguments: if call.arguments.is_empty() {
            "{}".into()
        } else {
            call.arguments.clone()
        },
    });
    out.calls.push(call);
}

/// An item of the Responses API as it is sent back: ids of things that were not stored are not
/// known there.
fn returned(item: &Value) -> Value {
    let mut item = item.clone();
    if let Some(fields) = item.as_object_mut() {
        fields.remove("id");
        fields.remove("status");
    }
    item
}

fn responses_reason(v: &Value, out: &AiResult) -> String {
    match v["incomplete_details"]["reason"].as_str() {
        Some(why) => reason(why),
        None if !out.calls.is_empty() => "tool_calls".into(),
        None => "stop".into(),
    }
}
