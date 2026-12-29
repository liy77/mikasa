// Rust target wrapper over Astra's same bounded queue / once / fan-out core.
use std::sync::{Arc, LazyLock, Mutex};
static EVENTS: LazyLock<Mutex<shared_events::Events>> =
    LazyLock::new(|| Mutex::new(shared_events::Events::default()));
fn call(op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
    EVENTS
        .lock()
        .ok()
        .and_then(|mut s| s.invoke(op, args, bank).ok())
        .unwrap_or(-3)
}
fn word(bank: &mut [u8], offset: usize, value: i64) {
    bank[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}
fn read_word(bank: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes(bank[offset..offset + 8].try_into().unwrap())
}
fn status(handle: i64, kind: i64) -> i64 {
    if handle < 0 {
        return handle;
    }
    call(908, [handle, kind, 0, 0], &mut [])
}
#[derive(Clone, Debug)]
pub struct EventText {
    pub status: i64,
    pub source: i64,
    pub code: i64,
    pub name_length: i64,
    storage: Arc<Mutex<Option<(String, String)>>>,
}
impl EventText {
    fn error(status: i64, source: i64, code: i64, name_length: i64) -> Self {
        Self {
            status,
            source,
            code,
            name_length,
            storage: Arc::new(Mutex::new(None)),
        }
    }
    fn received(
        status: i64,
        source: i64,
        code: i64,
        name_length: i64,
        name: &str,
        text: &str,
    ) -> Self {
        Self {
            status,
            source,
            code,
            name_length,
            storage: Arc::new(Mutex::new(Some((name.to_owned(), text.to_owned())))),
        }
    }
    pub fn valid(&self) -> bool {
        self.status >= 0 && self.storage.lock().is_ok_and(|value| value.is_some())
    }
    pub fn name(&self) -> String {
        self.storage
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|(name, _)| name.clone()))
            .unwrap_or_default()
    }
    pub fn text(&self) -> String {
        self.storage
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|(_, text)| text.clone()))
            .unwrap_or_default()
    }
    pub fn close(&self) -> i64 {
        if let Ok(mut v) = self.storage.lock() {
            v.take();
        }
        0
    }
}
#[derive(Clone, Debug)]
pub struct EventBinary {
    pub status: i64,
    pub source: i64,
    pub code: i64,
    pub name_length: i64,
    storage: Arc<Mutex<Option<(String, Vec<i64>)>>>,
}
impl EventBinary {
    fn error(status: i64) -> Self {
        Self {
            status,
            source: 0,
            code: 0,
            name_length: 0,
            storage: Arc::new(Mutex::new(None)),
        }
    }
    pub fn valid(&self) -> bool {
        self.status >= 0 && self.storage.lock().is_ok_and(|v| v.is_some())
    }
    pub fn name(&self) -> String {
        self.storage
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|(n, _)| n.clone()))
            .unwrap_or_default()
    }
    pub fn bytes(&self) -> Vec<i64> {
        self.storage
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|(_, b)| b.clone()))
            .unwrap_or_default()
    }
    pub fn close(&self) -> i64 {
        if let Ok(mut v) = self.storage.lock() {
            v.take();
        }
        0
    }
}
#[derive(Clone, Copy, Debug)]
pub struct EventEmitter {
    pub handle: i64,
}
#[allow(non_snake_case)]
impl EventEmitter {
    pub fn create() -> Self {
        Self {
            handle: call(900, [0; 4], &mut []),
        }
    }
    pub fn new() -> Self {
        Self::create()
    }
    pub fn status(&self) -> i64 {
        status(self.handle, 1)
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    fn subscribe(&self, name: &str, once: i64) -> EventSubscription {
        let s = self.status();
        if s < 0 {
            return EventSubscription { handle: s };
        }
        if name.is_empty() || name.len() > 128 {
            return EventSubscription { handle: -3 };
        }
        let mut bank = name.as_bytes().to_vec();
        EventSubscription {
            handle: call(901, [self.handle, 0, name.len() as i64, once], &mut bank),
        }
    }
    pub fn on(&self, name: impl AsRef<str>) -> EventSubscription {
        self.subscribe(name.as_ref(), 0)
    }
    pub fn once(&self, name: impl AsRef<str>) -> EventSubscription {
        self.subscribe(name.as_ref(), 1)
    }
    pub fn emit_text(&self, name: impl AsRef<str>, payload: impl AsRef<str>) -> i64 {
        self.emit_raw(name.as_ref(), payload.as_ref().as_bytes())
    }
    pub fn emit_bytes(&self, name: impl AsRef<str>, payload: Vec<i64>) -> i64 {
        let status = self.status();
        if status < 0 {
            return status;
        }
        if payload.len() > 524288 {
            return -3;
        }
        let Ok(bytes) = payload
            .into_iter()
            .map(u8::try_from)
            .collect::<Result<Vec<u8>, _>>()
        else {
            return -3;
        };
        self.emit_raw(name.as_ref(), &bytes)
    }
    fn emit_raw(&self, name: &str, payload: &[u8]) -> i64 {
        let s = self.status();
        if s < 0 {
            return s;
        }
        if name.is_empty() || name.len() > 128 || payload.len() > 524288 {
            return -3;
        }
        let offset = 16 + name.len();
        let mut bank = vec![0; offset + payload.len()];
        word(&mut bank, 0, offset as i64);
        word(&mut bank, 8, payload.len() as i64);
        bank[16..offset].copy_from_slice(name.as_bytes());
        bank[offset..].copy_from_slice(payload);
        call(902, [self.handle, 16, name.len() as i64, 0], &mut bank)
    }
    pub fn emit_empty(&self, name: impl AsRef<str>) -> i64 {
        self.emit_text(name, "")
    }
    pub fn off(&self, sub: EventSubscription) -> i64 {
        call(905, [self.handle, sub.handle, 0, 0], &mut [])
    }
    pub fn close(&self) -> i64 {
        call(907, [self.handle, 0, 0, 0], &mut [])
    }
}
#[derive(Clone, Copy, Debug)]
pub struct EventSubscription {
    handle: i64,
}
#[allow(non_snake_case)]
impl EventSubscription {
    pub fn status(&self) -> i64 {
        status(self.handle, 2)
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    pub fn pending(&self) -> i64 {
        call(904, [self.handle, 0, 0, 0], &mut [])
    }
    pub fn pending_length(&self) -> i64 {
        call(910, [self.handle, 0, 0, 0], &mut [])
    }
    pub fn dropped(&self) -> i64 {
        call(911, [self.handle, 0, 0, 0], &mut [])
    }
    pub fn close(&self) -> i64 {
        call(906, [self.handle, 0, 0, 0], &mut [])
    }
    pub fn receive_text(&self) -> EventText {
        let status = self.status();
        if status < 0 {
            return EventText::error(status, 0, 0, 0);
        }
        // Peek and consume under the same lock so a competing cloned handle
        // cannot race the capacity query.
        let Ok(mut events) = EVENTS.lock() else {
            return EventText::error(-3, 0, 0, 0);
        };
        let n = events
            .invoke(910, [self.handle, 0, 0, 0], &mut [])
            .unwrap_or(-3);
        if n < 0 {
            return EventText::error(n, 0, 0, 0);
        }
        let Ok(n) = usize::try_from(n) else {
            return EventText::error(-3, 0, 0, 0);
        };
        if n > 524288 {
            return EventText::error(-3, 0, 0, 0);
        }
        const NAME: usize = 40;
        const PAYLOAD: usize = NAME + 128;
        let mut bank = vec![0; PAYLOAD + n];
        word(&mut bank, 0, NAME as i64);
        word(&mut bank, 8, 128);
        let status = events
            .invoke(903, [self.handle, PAYLOAD as i64, n as i64, 0], &mut bank)
            .unwrap_or(-3);
        if status < 0 {
            return EventText::error(status, 0, 0, 0);
        }
        let name_length = read_word(&bank, 16);
        let source = read_word(&bank, 24);
        let code = read_word(&bank, 32);
        let Ok(nn) = usize::try_from(name_length) else {
            return EventText::error(-3, source, code, name_length);
        };
        if nn > 128 || status as usize > n {
            return EventText::error(-3, source, code, name_length);
        }
        match (
            std::str::from_utf8(&bank[NAME..NAME + nn]),
            std::str::from_utf8(&bank[PAYLOAD..PAYLOAD + status as usize]),
        ) {
            (Ok(name), Ok(text)) => {
                EventText::received(status, source, code, name_length, name, text)
            }
            _ => EventText::error(-13, source, code, name_length),
        }
    }
    pub fn receive_bytes(&self) -> EventBinary {
        let status = self.status();
        if status < 0 {
            return EventBinary::error(status);
        }
        // Peek and consume under the same lock so a competing cloned handle
        // cannot race the capacity query.
        let Ok(mut events) = EVENTS.lock() else {
            return EventBinary::error(-3);
        };
        let n = events
            .invoke(910, [self.handle, 0, 0, 0], &mut [])
            .unwrap_or(-3);
        if n < 0 {
            return EventBinary::error(n);
        }
        let Ok(n) = usize::try_from(n) else {
            return EventBinary::error(-3);
        };
        if n > 524288 {
            return EventBinary::error(-3);
        }
        const NAME: usize = 40;
        const PAYLOAD: usize = NAME + 128;
        let mut bank = vec![0; PAYLOAD + n];
        word(&mut bank, 0, NAME as i64);
        word(&mut bank, 8, 128);
        let status = events
            .invoke(903, [self.handle, PAYLOAD as i64, n as i64, 0], &mut bank)
            .unwrap_or(-3);
        if status < 0 {
            return EventBinary::error(status);
        }
        let name_length = read_word(&bank, 16);
        let source = read_word(&bank, 24);
        let code = read_word(&bank, 32);
        let Ok(nn) = usize::try_from(name_length) else {
            return EventBinary::error(-3);
        };
        if nn > 128 || status as usize > n {
            return EventBinary::error(-3);
        }
        let Ok(name) = std::str::from_utf8(&bank[NAME..NAME + nn]) else {
            return EventBinary::error(-13);
        };
        let bytes = bank[PAYLOAD..PAYLOAD + status as usize]
            .iter()
            .map(|&b| i64::from(b))
            .collect();
        EventBinary {
            status,
            source,
            code,
            name_length,
            storage: Arc::new(Mutex::new(Some((name.to_owned(), bytes)))),
        }
    }
    pub fn next(&self) -> EventText {
        self.receive_text()
    }
    pub fn next_text(&self) -> String {
        let event = self.receive_text();
        let text = event.text();
        event.close();
        text
    }
}

// Shared with @ws. A subscription must see events from the same broker.
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub status: i64,
    pub source: i64,
    pub code: i64,
    pub name_length: i64,
}
#[doc(hidden)]
pub fn __attach_ws(handle: i64) -> i64 {
    EVENTS.lock().map(|mut e| e.attach_ws(handle)).unwrap_or(-3)
}
#[doc(hidden)]
pub fn __ws_result(op: i64, args: [i64; 4], result: i64, bank: &[u8]) {
    if let Ok(mut events) = EVENTS.lock() {
        events.ws_result(op, args, result, bank);
    }
}
