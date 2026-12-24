//! Bounded, instance-local event queues for the common native service gateway.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ops::Range,
    sync::Arc,
};

const HANDLE: i64 = -2;
const INVALID: i64 = -3;
const EMPTY: i64 = -4;
const CAPACITY: i64 = -6;
const LIMIT: i64 = -11;
const MAX_EMITTERS: usize = 128;
const MAX_SUBSCRIPTIONS: usize = 512;
const MAX_PENDING: usize = 64;
const MAX_TOTAL_PENDING: usize = 4096;
const MAX_NAME: usize = 128;
const MAX_PAYLOAD: usize = 524288;
const MAX_TOTAL_BYTES: usize = 8 << 20;

#[derive(Clone)]
struct Event {
    name: Arc<str>,
    payload: Arc<[u8]>,
    source: i64,
    code: i64,
}
impl Event {
    fn cost(&self) -> usize {
        self.name.len() + self.payload.len()
    }
}
struct Subscription {
    emitter: i64,
    name: String,
    once: bool,
    armed: bool,
    pending: VecDeque<Event>,
    dropped: i64,
}
#[derive(Default)]
pub(crate) struct Events {
    next: i64,
    emitters: BTreeSet<i64>,
    subscriptions: BTreeMap<i64, Subscription>,
    ws: BTreeMap<i64, i64>,
    detached: BTreeSet<i64>,
    bytes: usize,
    count: usize,
}

fn range(bank: &[u8], offset: i64, len: i64) -> Result<Range<usize>, String> {
    let start = usize::try_from(offset).map_err(|_| "negative event buffer offset")?;
    let len = usize::try_from(len).map_err(|_| "negative event buffer length")?;
    let end = start
        .checked_add(len)
        .filter(|&end| end <= bank.len())
        .ok_or("event buffer range out of bounds")?;
    Ok(start..end)
}
fn load(bank: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes(bank[offset..offset + 8].try_into().unwrap())
}
fn store(bank: &mut [u8], offset: usize, value: i64) {
    bank[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}
fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    !a.is_empty() && !b.is_empty() && a.start < b.end && b.start < a.end
}
fn event_name(bytes: &[u8]) -> Option<&str> {
    if bytes.is_empty() || bytes.len() > MAX_NAME {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.chars().any(char::is_control)).then_some(text)
}
impl Events {
    fn id(&mut self) -> Option<i64> {
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
    fn create(&mut self) -> i64 {
        if self.emitters.len() >= MAX_EMITTERS {
            return LIMIT;
        }
        let Some(id) = self.id() else {
            return LIMIT;
        };
        self.emitters.insert(id);
        id
    }
    pub(crate) fn attach_ws(&mut self, handle: i64) -> i64 {
        if let Some(&emitter) = self.ws.get(&handle) {
            return emitter;
        }
        let emitter = self.create();
        if emitter > 0 {
            self.ws.insert(handle, emitter);
        }
        emitter
    }
    fn close_sub(&mut self, id: i64) -> i64 {
        let Some(sub) = self.subscriptions.remove(&id) else {
            return HANDLE;
        };
        self.count -= sub.pending.len();
        self.bytes -= sub.pending.iter().map(Event::cost).sum::<usize>();
        if self.detached.contains(&sub.emitter)
            && !self
                .subscriptions
                .values()
                .any(|s| s.emitter == sub.emitter)
        {
            self.detached.remove(&sub.emitter);
            self.emitters.remove(&sub.emitter);
        }
        0
    }
    fn close_emitter(&mut self, id: i64) -> i64 {
        if !self.emitters.remove(&id) {
            return HANDLE;
        }
        self.detached.remove(&id);
        let ids: Vec<_> = self
            .subscriptions
            .iter()
            .filter(|(_, sub)| sub.emitter == id)
            .map(|(&id, _)| id)
            .collect();
        for sub in ids {
            self.close_sub(sub);
        }
        self.ws.retain(|_, emitter| *emitter != id);
        0
    }
    fn matching(&self, emitter: i64, name: &str) -> Vec<i64> {
        self.subscriptions
            .iter()
            .filter(|(_, sub)| {
                sub.emitter == emitter && sub.armed && (sub.name == name || sub.name == "*")
            })
            .map(|(&id, _)| id)
            .collect()
    }
    fn publish(
        &mut self,
        emitter: i64,
        name: &str,
        payload: &[u8],
        source: i64,
        code: i64,
        external: bool,
    ) -> i64 {
        if !self.emitters.contains(&emitter) {
            return HANDLE;
        }
        let ids = self.matching(emitter, name);
        if ids.is_empty() {
            return 0;
        }
        let cost = name.len() + payload.len();
        if !external
            && (payload.len() > MAX_PAYLOAD
                || self.bytes + cost * ids.len() > MAX_TOTAL_BYTES
                || self.count + ids.len() > MAX_TOTAL_PENDING
                || ids
                    .iter()
                    .any(|id| self.subscriptions[id].pending.len() >= MAX_PENDING))
        {
            return LIMIT;
        }
        let event = (payload.len() <= MAX_PAYLOAD).then(|| Event {
            name: Arc::from(name),
            payload: Arc::from(payload),
            source,
            code,
        });
        let mut delivered = 0;
        for id in ids {
            let sub = self.subscriptions.get_mut(&id).unwrap();
            if event.is_none()
                || sub.pending.len() >= MAX_PENDING
                || self.count >= MAX_TOTAL_PENDING
                || self.bytes + cost > MAX_TOTAL_BYTES
            {
                // Network traffic already happened: do not falsify the socket result.
                // The subscription exposes a cumulative dropped count.
                sub.dropped = sub.dropped.saturating_add(1);
                continue;
            }
            sub.pending.push_back(event.as_ref().unwrap().clone());
            self.count += 1;
            self.bytes += cost;
            if sub.once {
                sub.armed = false;
            }
            delivered += 1;
        }
        delivered
    }
    // WS operations still return their actual result. These notifications are
    // cooperative: receiving/accepting drives I/O, not a hidden callback thread.
    pub(crate) fn ws_result(&mut self, op: i64, args: [i64; 4], result: i64, bank: &[u8]) {
        let [handle, b, _, d] = args;
        let Some(&emitter) = self.ws.get(&handle) else {
            return;
        };
        match (op, result) {
            (763, n) if n > 0 => {
                self.publish(emitter, "connection", &[], n, 0, true);
            }
            (768, n) if n >= 0 => {
                // WS validated both ranges before returning nonnegative.
                let Ok(data) = range(bank, b, n) else {
                    return;
                };
                let Ok(meta) = range(bank, d, 16) else {
                    return;
                };
                let kind = load(bank, meta.start);
                let code = load(bank, meta.start + 8);
                let name = match kind {
                    1 => "text",
                    2 => "binary",
                    3 => "ping",
                    4 => "pong",
                    5 => "close",
                    _ => return,
                };
                if kind == 1 || kind == 2 {
                    self.publish(emitter, "message", &bank[data.clone()], handle, kind, true);
                }
                self.publish(emitter, name, &bank[data], handle, code, true);
            }
            (771, 0) => {
                // The event emitter is explicitly owned, allowing pending events
                // to be drained after the socket is disposed; detach its source.
                self.publish(emitter, "dispose", &[], handle, 0, true);
                self.ws.remove(&handle);
                if self.subscriptions.values().any(|s| s.emitter == emitter) {
                    self.detached.insert(emitter);
                } else {
                    self.emitters.remove(&emitter);
                }
            }
            (763 | 764 | 765 | 766 | 767 | 768 | 770 | 776, n)
                if n < 0 && n != EMPTY && n != CAPACITY =>
            {
                self.publish(emitter, "error", &[], handle, n, true);
            }
            _ => {}
        }
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        [a, b, c, d]: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        let value = match op {
            900 => self.create(),
            901 => {
                let name_range = range(bank, b, c)?;
                let Some(name) = event_name(&bank[name_range]) else {
                    return Ok(INVALID);
                };
                if !self.emitters.contains(&a) {
                    return Ok(HANDLE);
                }
                if d != 0 && d != 1 {
                    return Ok(INVALID);
                }
                if self.subscriptions.len() >= MAX_SUBSCRIPTIONS {
                    return Ok(LIMIT);
                }
                let Some(id) = self.id() else {
                    return Ok(LIMIT);
                };
                self.subscriptions.insert(
                    id,
                    Subscription {
                        emitter: a,
                        name: name.to_owned(),
                        once: d == 1,
                        armed: true,
                        pending: VecDeque::new(),
                        dropped: 0,
                    },
                );
                id
            }
            902 => {
                let name_range = range(bank, b, c)?;
                let descriptor = range(bank, d, 16)?;
                let payload = range(
                    bank,
                    load(bank, descriptor.start),
                    load(bank, descriptor.start + 8),
                )?;
                if overlap(&name_range, &descriptor)
                    || overlap(&payload, &descriptor)
                    || overlap(&name_range, &payload)
                {
                    return Ok(INVALID);
                }
                let Some(name) = event_name(&bank[name_range]) else {
                    return Ok(INVALID);
                };
                if name == "*" || payload.len() > MAX_PAYLOAD {
                    return Ok(INVALID);
                }
                self.publish(a, name, &bank[payload], 0, 0, false)
            }
            903 => {
                // descriptor holds name offset/capacity followed by actual
                // name length, source handle and protocol-specific code.
                let data = range(bank, b, c)?;
                let descriptor = range(bank, d, 40)?;
                let name = range(
                    bank,
                    load(bank, descriptor.start),
                    load(bank, descriptor.start + 8),
                )?;
                if overlap(&name, &descriptor)
                    || overlap(&data, &descriptor)
                    || overlap(&data, &name)
                {
                    return Ok(INVALID);
                }
                let Some(sub) = self.subscriptions.get_mut(&a) else {
                    return Ok(HANDLE);
                };
                let Some(event) = sub.pending.front() else {
                    return Ok(EMPTY);
                };
                if event.payload.len() > data.len() || event.name.len() > name.len() {
                    return Ok(CAPACITY);
                }
                let event = sub.pending.pop_front().unwrap();
                bank[data.start..data.start + event.payload.len()].copy_from_slice(&event.payload);
                bank[name.start..name.start + event.name.len()]
                    .copy_from_slice(event.name.as_bytes());
                store(bank, descriptor.start + 16, event.name.len() as i64);
                store(bank, descriptor.start + 24, event.source);
                store(bank, descriptor.start + 32, event.code);
                self.count -= 1;
                self.bytes -= event.cost();
                event.payload.len() as i64
            }
            904 => self
                .subscriptions
                .get(&a)
                .map_or(HANDLE, |s| s.pending.len() as i64),
            905 => {
                if self.subscriptions.get(&b).is_some_and(|s| s.emitter == a) {
                    self.close_sub(b)
                } else {
                    HANDLE
                }
            }
            906 => self.close_sub(a),
            907 => self.close_emitter(a),
            908 => match b {
                1 if self.emitters.contains(&a) => 0,
                2 if self.subscriptions.contains_key(&a) => 0,
                _ => HANDLE,
            },
            910 => self.subscriptions.get(&a).map_or(HANDLE, |s| {
                s.pending.front().map_or(EMPTY, |e| e.payload.len() as i64)
            }),
            911 => self.subscriptions.get(&a).map_or(HANDLE, |s| s.dropped),
            _ => return Err(format!("unknown event operation {op}")),
        };
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fanout_is_atomic_and_protocol_overflows_are_counted() {
        let mut h = Events::default();
        let emitter = h.attach_ws(4);
        assert_eq!(h.attach_ws(4), emitter);
        let mut bank = vec![0; 256];
        bank[..7].copy_from_slice(b"message");
        let a = h.invoke(901, [emitter, 0, 7, 0], &mut bank).unwrap();
        let b = h.invoke(901, [emitter, 0, 7, 1], &mut bank).unwrap();
        assert_eq!(h.publish(emitter, "message", b"x", 4, 1, false), 2);
        for _ in 1..MAX_PENDING {
            assert_eq!(h.publish(emitter, "message", b"x", 4, 1, false), 1);
        }
        assert_eq!(h.count, MAX_PENDING + 1);
        assert_eq!(h.publish(emitter, "message", b"x", 0, 0, false), LIMIT);
        assert_eq!(h.publish(emitter, "message", b"x", 4, 1, true), 0);
        assert_eq!(h.invoke(911, [a, 0, 0, 0], &mut bank).unwrap(), 1);
        assert_eq!(h.invoke(911, [b, 0, 0, 0], &mut bank).unwrap(), 0);
        store(&mut bank, 32, 128);
        store(&mut bank, 40, 16);
        assert_eq!(h.invoke(903, [a, 200, 0, 32], &mut bank).unwrap(), CAPACITY);
        assert_eq!(
            h.invoke(904, [a, 0, 0, 0], &mut bank).unwrap(),
            MAX_PENDING as i64
        );
        assert_eq!(h.invoke(903, [a, 200, 1, 32], &mut bank).unwrap(), 1);
        assert_eq!(bank[200], b'x');
        assert_eq!(load(&bank, 56), 4);
        assert_eq!(load(&bank, 64), 1);
        h.ws_result(771, [4, 0, 0, 0], 0, &bank);
        assert!(!h.ws.contains_key(&4));
        assert_eq!(h.close_sub(a), 0);
        assert_eq!(h.close_sub(b), 0);
        assert_eq!(h.bytes, 0);
        assert_eq!(h.count, 0);
        assert!(!h.emitters.contains(&emitter));
    }
}
