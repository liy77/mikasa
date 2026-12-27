// High-level Rust backend surface over the exact Astra PubSub protocol core.
// The protocol's bounded queues, handle lifetime and ACK semantics are shared,
// not recreated with a different transport.
use std::sync::{Arc, LazyLock, Mutex};
static PUBSUB: LazyLock<Mutex<shared_pubsub::PubsubState>> =
    LazyLock::new(|| Mutex::new(shared_pubsub::PubsubState::default()));

fn call(op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
    PUBSUB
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
fn input(op: i64, addr: &str, timeout: i64) -> i64 {
    if addr.len() > 128 {
        return -3;
    }
    let mut bank = addr.as_bytes().to_vec();
    call(op, [0, bank.len() as i64, timeout, 0], &mut bank)
}
fn address(op: i64, handle: i64) -> String {
    if handle <= 0 {
        return String::new();
    }
    let mut bank = [0; 128];
    let n = call(op, [handle, 0, bank.len() as i64, 0], &mut bank);
    usize::try_from(n)
        .ok()
        .and_then(|n| bank.get(..n))
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .unwrap_or("")
        .to_owned()
}
fn invalid(handle: i64) -> i64 {
    if handle < 0 {
        handle
    } else {
        -2
    }
}
fn close(handle: i64) -> i64 {
    if handle <= 0 {
        return invalid(handle);
    }
    call(788, [handle, 0, 0, 0], &mut [])
}
#[derive(Clone, Debug)]
pub struct PubSubMessage {
    pub status: i64,
    pub topic_len: i64,
    pub payload_len: i64,
    // Clone aliases the checked result, just like Astra handle copies.
    storage: Arc<Mutex<Option<(String, String)>>>,
}
impl PubSubMessage {
    fn error(status: i64, topic_len: i64, payload_len: i64) -> Self {
        Self {
            status,
            topic_len,
            payload_len,
            storage: Arc::new(Mutex::new(None)),
        }
    }
    fn received(topic_len: i64, payload_len: i64, topic: &str, payload: &str) -> Self {
        Self {
            status: 1,
            topic_len,
            payload_len,
            storage: Arc::new(Mutex::new(Some((topic.to_owned(), payload.to_owned())))),
        }
    }
    pub fn valid(&self) -> bool {
        self.status == 1 && self.storage.lock().is_ok_and(|value| value.is_some())
    }
    pub fn topic(&self) -> String {
        self.storage
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|(topic, _)| topic.clone()))
            .unwrap_or_default()
    }
    pub fn payload(&self) -> String {
        self.storage
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|(_, payload)| payload.clone()))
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
pub struct PubSubBinary {
    pub status: i64,
    pub topic_len: i64,
    pub payload_len: i64,
    storage: Arc<Mutex<Option<(Vec<i64>, Vec<i64>)>>>,
}
#[allow(non_snake_case)]
impl PubSubBinary {
    fn error(status: i64, topic_len: i64, payload_len: i64) -> Self {
        Self {
            status,
            topic_len,
            payload_len,
            storage: Arc::new(Mutex::new(None)),
        }
    }
    pub fn valid(&self) -> bool {
        self.status == 1 && self.storage.lock().is_ok_and(|v| v.is_some())
    }
    pub fn topic_bytes(&self) -> Vec<i64> {
        self.storage
            .lock()
            .ok()
            .and_then(|v| v.as_ref().map(|(t, _)| t.clone()))
            .unwrap_or_default()
    }
    pub fn payload_bytes(&self) -> Vec<i64> {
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
pub struct Publisher {
    handle: i64,
}
#[allow(non_snake_case)]
impl Publisher {
    pub fn bind(addr: impl AsRef<str>) -> Self {
        Self {
            handle: input(780, addr.as_ref(), 0),
        }
    }
    pub fn status(&self) -> i64 {
        let n = self.subscribers();
        if n < 0 {
            n
        } else {
            0
        }
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    pub fn subscribers(&self) -> i64 {
        if self.handle <= 0 {
            return invalid(self.handle);
        }
        call(787, [self.handle, 0, 0, 0], &mut [])
    }
    pub fn address(&self) -> String {
        address(786, self.handle)
    }
    pub fn local_address(&self) -> String {
        self.address()
    }
    pub fn publish(&self, topic: impl AsRef<str>, text: impl AsRef<str>) -> i64 {
        self.publish_raw(topic.as_ref(), text.as_ref().as_bytes())
    }
    pub fn publish_binary(&self, topic: impl AsRef<str>, payload: Vec<i64>) -> i64 {
        if self.handle <= 0 {
            return invalid(self.handle);
        }
        if payload.len() > 65536 {
            return -3;
        }
        let Ok(bytes) = payload
            .into_iter()
            .map(u8::try_from)
            .collect::<Result<Vec<u8>, _>>()
        else {
            return -3;
        };
        self.publish_raw(topic.as_ref(), &bytes)
    }
    fn publish_raw(&self, topic: &str, text: &[u8]) -> i64 {
        if self.handle <= 0 {
            return invalid(self.handle);
        }
        if topic.len() > 256 || text.len() > 65536 {
            return -3;
        }
        let mut bank = vec![0; 16 + topic.len() + text.len()];
        let payload = 16 + topic.len();
        word(&mut bank, 0, payload as i64);
        word(&mut bank, 8, text.len() as i64);
        bank[16..payload].copy_from_slice(topic.as_bytes());
        bank[payload..].copy_from_slice(text);
        call(784, [self.handle, 16, topic.len() as i64, 0], &mut bank)
    }
    pub fn close(&self) -> i64 {
        close(self.handle)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Subscriber {
    handle: i64,
}
#[allow(non_snake_case)]
impl Subscriber {
    pub fn connect(addr: impl AsRef<str>, timeout_ms: i64) -> Self {
        Self {
            handle: input(781, addr.as_ref(), timeout_ms),
        }
    }
    pub fn status(&self) -> i64 {
        if self.handle <= 0 {
            return invalid(self.handle);
        }
        let mut bank = [0; 128];
        let n = call(789, [self.handle, 0, 128, 0], &mut bank);
        if n < 0 {
            n
        } else {
            0
        }
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    fn control(&self, op: i64, prefix: &str, timeout_ms: i64) -> i64 {
        if self.handle <= 0 {
            return invalid(self.handle);
        }
        if prefix.len() > 256 {
            return -3;
        }
        let mut bank = prefix.as_bytes().to_vec();
        call(
            op,
            [self.handle, 0, bank.len() as i64, timeout_ms],
            &mut bank,
        )
    }
    pub fn subscribe(&self, prefix: impl AsRef<str>, timeout_ms: i64) -> i64 {
        self.control(782, prefix.as_ref(), timeout_ms)
    }
    pub fn unsubscribe(&self, prefix: impl AsRef<str>, timeout_ms: i64) -> i64 {
        self.control(783, prefix.as_ref(), timeout_ms)
    }
    pub fn address(&self) -> String {
        address(786, self.handle)
    }
    pub fn local_address(&self) -> String {
        self.address()
    }
    pub fn peer_address(&self) -> String {
        address(789, self.handle)
    }
    pub fn receive_text(&self, timeout_ms: i64) -> PubSubMessage {
        if self.handle <= 0 {
            return PubSubMessage::error(invalid(self.handle), 0, 0);
        }
        const TOPIC: usize = 48;
        const PAYLOAD: usize = TOPIC + 256;
        let mut bank = vec![0; PAYLOAD + 65536];
        for (index, value) in [TOPIC as i64, 256, PAYLOAD as i64, 65536, 0, 0]
            .into_iter()
            .enumerate()
        {
            word(&mut bank, index * 8, value);
        }
        let status = call(785, [self.handle, 0, timeout_ms, 0], &mut bank);
        let tn = read_word(&bank, 32);
        let pn = read_word(&bank, 40);
        if status != 1 {
            return PubSubMessage::error(status, tn, pn);
        }
        let (Ok(tn_usize), Ok(pn_usize)) = (usize::try_from(tn), usize::try_from(pn)) else {
            return PubSubMessage::error(-3, tn, pn);
        };
        if tn_usize > 256 || pn_usize > 65536 {
            return PubSubMessage::error(-3, tn, pn);
        }
        match (
            std::str::from_utf8(&bank[TOPIC..TOPIC + tn_usize]),
            std::str::from_utf8(&bank[PAYLOAD..PAYLOAD + pn_usize]),
        ) {
            (Ok(topic), Ok(payload)) => PubSubMessage::received(tn, pn, topic, payload),
            _ => PubSubMessage::error(-13, tn, pn),
        }
    }
    pub fn receive_binary(&self, timeout_ms: i64) -> PubSubBinary {
        if self.handle <= 0 {
            return PubSubBinary::error(invalid(self.handle), 0, 0);
        }
        const TOPIC: usize = 48;
        const PAYLOAD: usize = TOPIC + 256;
        let mut bank = vec![0; PAYLOAD + 65536];
        for (index, value) in [TOPIC as i64, 256, PAYLOAD as i64, 65536, 0, 0]
            .into_iter()
            .enumerate()
        {
            word(&mut bank, index * 8, value);
        }
        let status = call(785, [self.handle, 0, timeout_ms, 0], &mut bank);
        let tn = read_word(&bank, 32);
        let pn = read_word(&bank, 40);
        if status != 1 {
            return PubSubBinary::error(status, tn, pn);
        }
        let (Ok(tn_usize), Ok(pn_usize)) = (usize::try_from(tn), usize::try_from(pn)) else {
            return PubSubBinary::error(-3, tn, pn);
        };
        if tn_usize > 256 || pn_usize > 65536 {
            return PubSubBinary::error(-3, tn, pn);
        }
        let topic = bank[TOPIC..TOPIC + tn_usize]
            .iter()
            .map(|&b| i64::from(b))
            .collect();
        let payload = bank[PAYLOAD..PAYLOAD + pn_usize]
            .iter()
            .map(|&b| i64::from(b))
            .collect();
        PubSubBinary {
            status: 1,
            topic_len: tn,
            payload_len: pn,
            storage: Arc::new(Mutex::new(Some((topic, payload)))),
        }
    }
    pub fn next(&self, timeout_ms: i64) -> PubSubMessage {
        self.receive_text(timeout_ms)
    }
    pub fn next_text(&self, timeout_ms: i64) -> String {
        let message = self.receive_text(timeout_ms);
        let text = message.payload();
        message.close();
        text
    }
    pub fn close(&self) -> i64 {
        close(self.handle)
    }
}
