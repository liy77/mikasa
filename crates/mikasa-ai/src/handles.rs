// The same classes behind numbers, for engines whose objects cannot hold Rust values: the VM, the
// JIT and hosted AOT (operations 1110 to 1117) and generated Rust, whose handles are copied.
//
// Only the table is locked, never while a request is waiting: several threads can read several
// streams at the same time.
use super::client::{AiClient, AiRequest};
use super::live::{AiResult, AiStream};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

enum Item {
    Client(AiClient),
    Request(AiRequest),
    Result(AiResult),
    /// With what `next` returned last.
    Stream(Box<AiStream>, String),
    /// `finish` was asked: the answer has a handle of its own.
    Spent,
}

type Table = HashMap<i64, Arc<Mutex<Item>>>;

#[derive(Default)]
pub struct Handles {
    /// The last handle given out, and what is behind each.
    table: Mutex<(i64, Table)>,
}

const BAD: i64 = -1;

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Two or three values in one text, separated by NUL.
fn split(text: &str) -> (&str, &str) {
    text.split_once('\0').unwrap_or((text, ""))
}

impl Handles {
    fn add(&self, item: Item) -> i64 {
        let mut table = hold(&self.table);
        table.0 += 1;
        let handle = table.0;
        table.1.insert(handle, Arc::new(Mutex::new(item)));
        handle
    }

    fn at(&self, handle: i64) -> Option<Arc<Mutex<Item>>> {
        hold(&self.table).1.get(&handle).cloned()
    }

    pub fn create(&self, endpoint: &str, model: &str) -> i64 {
        let client = AiClient::create(endpoint, model);
        if client.valid() {
            self.add(Item::Client(client))
        } else {
            BAD
        }
    }

    /// Texts. Client: 0 key, 1 system, 2 schema, 3 header, 4 wire, 5 effort, 6 extra, 7 proxy.
    /// Request: 1 system, 6 extra, 10 user, 11 image, 12 image address, 13 assistant, 14 tool,
    /// 15 tool choice, 16 tool result.
    pub fn text(&self, handle: i64, field: i64, value: &str) -> i64 {
        let Some(item) = self.at(handle) else {
            return BAD;
        };
        let mut item = hold(&item);
        match &mut *item {
            Item::Client(c) => match field {
                0 => c.api_key(value),
                1 => c.system(value),
                2 => c.schema(value),
                3 => {
                    let (name, value) = split(value);
                    c.header(name, value)
                }
                4 => c.wire(value),
                5 => c.effort(value),
                6 => c.extra(value),
                7 => c.proxy(value),
                _ => BAD,
            },
            Item::Request(r) => match field {
                1 => r.system(value),
                6 => r.extra(value),
                10 => r.user(value),
                11 => {
                    let (kind, data) = split(value);
                    r.image(kind, data)
                }
                12 => r.image_url(value),
                13 => r.assistant(value),
                14 => {
                    let (name, rest) = split(value);
                    let (about, schema) = split(rest);
                    r.tool(name, about, schema)
                }
                15 => r.tool_choice(value),
                16 => {
                    let (id, text) = split(value);
                    r.tool_result(id, text)
                }
                _ => BAD,
            },
            _ => BAD,
        }
    }

    /// Numbers. Client: 0 timeout, 1 most tokens, 2 temperature, 3 retries, 4 idle timeout,
    /// 5 cache the system prompt, 6 certificates of the system, 7 connect ahead.
    /// Request: 10 reply (a result), 11 backup (a request, milliseconds).
    pub fn number(&self, handle: i64, field: i64, value: i64, more: i64) -> i64 {
        // Taken before this item is held: both may be the same.
        let other = match (field, self.at(value).filter(|_| field >= 10)) {
            (10 | 11, Some(other)) => match &*hold(&other) {
                Item::Result(r) if field == 10 => Some(Item::Result(r.clone())),
                Item::Request(r) if field == 11 => Some(Item::Request(r.clone())),
                _ => None,
            },
            _ => None,
        };
        let Some(item) = self.at(handle) else {
            return BAD;
        };
        let mut item = hold(&item);
        match (&mut *item, other) {
            (Item::Client(c), None) => match field {
                0 => c.timeout(value),
                1 => c.max_tokens(value),
                2 => c.temperature_milli(value),
                3 => c.retries(value),
                4 => c.idle_timeout(value),
                5 => c.cache_system(value != 0),
                6 => c.system_roots(),
                7 => {
                    c.warm();
                    0
                }
                _ => BAD,
            },
            (Item::Request(r), Some(Item::Result(answer))) => r.reply(&answer),
            (Item::Request(r), Some(Item::Request(other))) => r.backup(&other, more),
            _ => BAD,
        }
    }

    /// A new handle. Client: 0 text, 1 object, 2 stream, 3 embedding, 4 chat, 5 embeddings,
    /// 6 models, 7 chat stream, 8 an empty request, 9 another call (path, body).
    /// Request: 0 send, 1 object, 2 stream.
    pub fn request(&self, handle: i64, mode: i64, input: &str) -> i64 {
        let Some(item) = self.at(handle) else {
            return BAD;
        };
        // Copied, so that others can use the client while this waits.
        enum From {
            Client(AiClient),
            Request(AiRequest),
        }
        let from = match &*hold(&item) {
            Item::Client(c) => From::Client(c.clone()),
            Item::Request(r) => From::Request(r.clone()),
            _ => return BAD,
        };
        let stream = |s: AiStream| Item::Stream(Box::new(s), String::new());
        self.add(match (from, mode) {
            (From::Client(c), 0) => Item::Result(c.generate_text(input)),
            (From::Client(c), 1) => Item::Result(c.generate_object(input)),
            (From::Client(c), 2) => stream(c.stream_text(input)),
            (From::Client(c), 3) => Item::Result(c.embed(input)),
            (From::Client(c), 4) => Item::Result(c.chat_json(input)),
            (From::Client(c), 5) => Item::Result(c.embed_many(input)),
            (From::Client(c), 6) => Item::Result(c.models()),
            (From::Client(c), 7) => stream(c.stream_chat_json(input)),
            (From::Client(c), 8) => Item::Request(c.request()),
            (From::Client(c), 9) => {
                let (path, body) = split(input);
                Item::Result(c.call(path, body))
            }
            (From::Request(r), 0) => Item::Result(r.send()),
            (From::Request(r), 1) => Item::Result(r.send_object()),
            (From::Request(r), 2) => stream(r.start()),
            _ => return BAD,
        })
    }

    /// 0 status, 1 ok, 2 done, 3 to 5 prompt, completion and all tokens, 6 cached, 7 reasoning,
    /// 8 failure, 9 retry after, 10 first piece, 11 whole time, 12 winner, 13 number of calls,
    /// 14 kind of the event.
    pub fn meta(&self, handle: i64, field: i64) -> i64 {
        let Some(item) = self.at(handle) else {
            return BAD;
        };
        let mut item = hold(&item);
        match &mut *item {
            Item::Client(_) | Item::Request(_) if field == 0 => 0,
            Item::Result(r) => match field {
                0 => r.status(),
                1 => r.ok().into(),
                2 => 1,
                3..=7 if !r.ok() => BAD,
                3 => r.prompt_tokens(),
                4 => r.completion_tokens(),
                5 => r.total_tokens(),
                6 => r.cached_tokens(),
                7 => r.reasoning_tokens(),
                8 => r.failure(),
                9 => r.retry_after(),
                10 => r.first_millis(),
                11 => r.total_millis(),
                12 => r.winner(),
                13 => r.tool_count(),
                15 => r.request_quota().map_or(BAD, |q| q.0 as i64),
                16 => r.request_quota().map_or(BAD, |q| q.1 as i64),
                _ => BAD,
            },
            Item::Stream(s, _) => match field {
                0 => s.status(),
                1 => s.ok().into(),
                2 => s.done().into(),
                14 => s.kind(),
                _ => BAD,
            },
            _ => BAD,
        }
    }

    /// Result: 0 text, 1 raw, 2 usage, 3 calls, 4 object, 5 embedding, 6 error, 7 why it ended,
    /// 8 thinking, 9 error code, 10 embeddings or models, and from 100, three for each call: its
    /// id, name and arguments. Stream: 0 what `next` found, 1 the last event, 6 error,
    /// 100 and 101 the call of the event. Request: 1 its body.
    pub fn field(&self, handle: i64, field: i64) -> Option<String> {
        let item = self.at(handle)?;
        let item = hold(&item);
        Some(match &*item {
            Item::Result(r) => match field {
                0 => r.text().into(),
                1 => r.raw_json().into(),
                2 => r.usage_json(),
                3 => r.tool_calls_json(),
                4 => r.output_json().into(),
                5 => r.embedding_json(),
                6 => r.error().into(),
                7 => r.finish_reason().into(),
                8 => r.thinking().into(),
                9 => r.error_code().into(),
                10 => r.embeddings_json(),
                100.. => match (field - 100) % 3 {
                    0 => r.tool_id((field - 100) / 3).into(),
                    1 => r.tool_name((field - 100) / 3).into(),
                    _ => r.tool_arguments((field - 100) / 3).into(),
                },
                _ => return None,
            },
            Item::Stream(s, found) => match field {
                0 => found.clone(),
                1 => s.last_event().into(),
                6 => s.error().into(),
                100 => s.tool_id().into(),
                101 => s.tool_name().into(),
                _ => return None,
            },
            Item::Request(r) if field == 1 => r.body_json(true),
            _ => return None,
        })
    }

    /// 0 next event of the provider, 1 next text, 2 next event: field 0 has it, and the answer is
    /// 1, or 0 at the end. 3 waits `milliseconds`: 0, 1 or 2. 4 finishes: the handle of the
    /// result. 5 cancels.
    pub fn next(&self, handle: i64, mode: i64, milliseconds: i64) -> i64 {
        let Some(item) = self.at(handle) else {
            return BAD;
        };
        let mut item = hold(&item);
        let Item::Stream(s, found) = &mut *item else {
            return BAD;
        };
        match mode {
            0 => {
                *found = s.next_event();
                i64::from(!found.is_empty())
            }
            1 => {
                *found = s.next_text();
                i64::from(!found.is_empty())
            }
            2 => {
                let more = s.next();
                *found = s.text().into();
                more.into()
            }
            3 => s.wait(milliseconds),
            4 => {
                let Item::Stream(s, _) = std::mem::replace(&mut *item, Item::Spent) else {
                    return BAD;
                };
                drop(item);
                self.add(Item::Result(s.finish()))
            }
            5 => {
                s.cancel();
                0
            }
            _ => BAD,
        }
    }

    pub fn close(&self, handle: i64) -> i64 {
        match hold(&self.table).1.remove(&handle) {
            Some(_) => 0,
            None => BAD,
        }
    }
}
