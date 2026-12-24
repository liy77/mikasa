//! Local TCP topic publish/subscribe, inspired by ZeroMQ PUB/SUB but not ZMTP.
//! All wire frames and queues are bounded. The publisher worker owns the actual
//! listener and drives nonblocking TCP clients; subscription changes are ACKed.
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    ops::Range,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const FAIL: i64 = -1;
const BAD_HANDLE: i64 = -2;
const INVALID: i64 = -3;
const TIMEOUT: i64 = -4;
const TOO_SMALL: i64 = -6;
const REFUSED: i64 = -7;
const ADDRESS: i64 = -8;
const DISCONNECTED: i64 = -9;
const PERMISSION: i64 = -10;
const LIMIT: i64 = -11;
const PROTOCOL: i64 = -12;
const MAX_HANDLES: usize = 64;
const MAX_PUBLISHERS: usize = 4;
const MAX_PEERS: usize = 32;
const MAX_PREFIXES: usize = 32;
const MAX_TOPIC: usize = 256;
const MAX_PAYLOAD: usize = 65536;
const MAX_QUEUE_BYTES: usize = 256 * 1024;
const MAX_QUEUE_FRAMES: usize = 32;
const MAGIC: &[u8; 4] = b"MPS1";
const HEADER: usize = 11;
const SUB: u8 = 1;
const UNSUB: u8 = 2;
const MESSAGE: u8 = 3;
const ACK: u8 = 4;
const ACK_OK: u8 = 0;
const ACK_LIMIT: u8 = 1;

type Status<T> = Result<T, i64>;

fn error(e: io::Error) -> i64 {
    use io::ErrorKind::*;
    match e.kind() {
        TimedOut | WouldBlock => TIMEOUT,
        ConnectionRefused => REFUSED,
        AddrInUse | AddrNotAvailable => ADDRESS,
        BrokenPipe | ConnectionAborted | ConnectionReset | NotConnected | UnexpectedEof => {
            DISCONNECTED
        }
        PermissionDenied => PERMISSION,
        InvalidInput | InvalidData => INVALID,
        _ => FAIL,
    }
}
fn range(bank: &[u8], off: i64, len: i64) -> Result<Range<usize>, String> {
    let a = usize::try_from(off).map_err(|_| "pubsub negative buffer offset")?;
    let n = usize::try_from(len).map_err(|_| "pubsub negative buffer length")?;
    let b = a
        .checked_add(n)
        .filter(|&end| end <= bank.len())
        .ok_or("pubsub buffer out of bounds")?;
    Ok(a..b)
}
fn words<const N: usize>(bank: &[u8], off: i64) -> Result<([i64; N], Range<usize>), String> {
    let r = range(bank, off, (N * 8) as i64)?;
    let mut fields = [0; N];
    for (word, bytes) in fields.iter_mut().zip(bank[r.clone()].chunks_exact(8)) {
        *word = i64::from_le_bytes(bytes.try_into().expect("word length"));
    }
    Ok((fields, r))
}
fn put(bank: &mut [u8], r: Range<usize>, data: &[u8]) -> i64 {
    if data.len() > r.len() {
        return TOO_SMALL;
    }
    bank[r.start..r.start + data.len()].copy_from_slice(data);
    data.len() as i64
}
fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    !a.is_empty() && !b.is_empty() && a.start < b.end && b.start < a.end
}
fn address(bytes: &[u8], bind: bool) -> Status<SocketAddr> {
    if bytes.is_empty() || bytes.len() > 128 {
        return Err(INVALID);
    }
    let addr: SocketAddr = std::str::from_utf8(bytes)
        .map_err(|_| INVALID)?
        .parse()
        .map_err(|_| INVALID)?;
    // Deliberately local-only, unauthenticated transport. No DNS or wildcard.
    if !addr.ip().is_loopback() || (!bind && addr.port() == 0) {
        return Err(INVALID);
    }
    Ok(addr)
}
fn timeout(ms: i64) -> Status<Duration> {
    if (1..=60_000).contains(&ms) {
        Ok(Duration::from_millis(ms as u64))
    } else {
        Err(INVALID)
    }
}
fn remaining(end: Instant) -> Status<Duration> {
    let left = end.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(TIMEOUT)
    } else {
        Ok(left)
    }
}

// Wire: magic, kind, topic length (u16 BE), payload length (u32 BE), bytes.
// Validate lengths before allocating or reading the body.
fn header(bytes: &[u8]) -> Status<(u8, usize, usize)> {
    if bytes.len() < HEADER || &bytes[..4] != MAGIC {
        return Err(PROTOCOL);
    }
    let kind = bytes[4];
    let t = u16::from_be_bytes(bytes[5..7].try_into().expect("header")) as usize;
    let p = u32::from_be_bytes(bytes[7..11].try_into().expect("header")) as usize;
    if t > MAX_TOPIC || p > MAX_PAYLOAD {
        return Err(PROTOCOL);
    }
    match kind {
        SUB | UNSUB if p == 0 => Ok((kind, t, p)),
        MESSAGE => Ok((kind, t, p)),
        ACK if t == 0 && p == 1 => Ok((kind, t, p)),
        _ => Err(PROTOCOL),
    }
}
fn frame(kind: u8, topic: &[u8], payload: &[u8]) -> Arc<[u8]> {
    let mut out = Vec::with_capacity(HEADER + topic.len() + payload.len());
    out.extend_from_slice(MAGIC);
    out.push(kind);
    out.extend_from_slice(&(topic.len() as u16).to_be_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(topic);
    out.extend_from_slice(payload);
    out.into()
}

struct Peer {
    socket: TcpStream,
    prefixes: Vec<Vec<u8>>,
    input: Vec<u8>,
    output: VecDeque<Arc<[u8]>>,
    sent: usize,
    queued: usize,
}
impl Peer {
    fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        socket.set_nodelay(true)?;
        Ok(Self {
            socket,
            prefixes: Vec::new(),
            input: Vec::new(),
            output: VecDeque::new(),
            sent: 0,
            queued: 0,
        })
    }
    fn enqueue(&mut self, data: Arc<[u8]>) -> bool {
        if self.output.len() >= MAX_QUEUE_FRAMES
            || data.len() > MAX_QUEUE_BYTES.saturating_sub(self.queued)
        {
            return false;
        }
        self.queued += data.len();
        self.output.push_back(data);
        true
    }
    fn control(&mut self) -> bool {
        while self.input.len() >= HEADER {
            let Ok((kind, t, p)) = header(&self.input) else {
                return false;
            };
            if !matches!(kind, SUB | UNSUB) {
                return false;
            }
            let end = HEADER + t + p;
            if self.input.len() < end {
                break;
            }
            let prefix = self.input[HEADER..end].to_vec();
            self.input.drain(..end);
            let mut status = ACK_OK;
            if kind == SUB {
                if !self.prefixes.contains(&prefix) {
                    if self.prefixes.len() >= MAX_PREFIXES {
                        status = ACK_LIMIT;
                    } else {
                        self.prefixes.push(prefix);
                    }
                }
            } else {
                self.prefixes.retain(|p| p != &prefix);
            }
            if !self.enqueue(frame(ACK, b"", &[status])) {
                return false;
            }
        }
        true
    }
    fn pump(&mut self) -> bool {
        // Limit work per peer and iteration; nonblocking OS calls only.
        let mut buf = [0; 4096];
        for _ in 0..4 {
            match self.socket.read(&mut buf) {
                Ok(0) => return false,
                Ok(n) => {
                    // At most one partial control frame plus this bounded read.
                    self.input.extend_from_slice(&buf[..n]);
                    if !self.control() {
                        return false;
                    }
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock) => break,
                Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted) => continue,
                Err(_) => return false,
            }
        }
        for _ in 0..8 {
            let Some(data) = self.output.front() else {
                break;
            };
            match self.socket.write(&data[self.sent..]) {
                Ok(0) => return false,
                Ok(n) => {
                    self.sent += n;
                    if self.sent == data.len() {
                        self.queued -= data.len();
                        self.sent = 0;
                        self.output.pop_front();
                    }
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock) => break,
                Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted) => continue,
                Err(_) => return false,
            }
        }
        true
    }
}

struct Publisher {
    addr: SocketAddr,
    peers: Arc<Mutex<Vec<Peer>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl Publisher {
    fn new(addr: SocketAddr) -> Status<Self> {
        let listener = TcpListener::bind(addr).map_err(error)?;
        listener.set_nonblocking(true).map_err(error)?;
        let addr = listener.local_addr().map_err(error)?;
        let peers = Arc::new(Mutex::new(Vec::<Peer>::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let table = Arc::clone(&peers);
        let stopped = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("mikasa-pubsub".into())
            .spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    let Ok(mut clients) = table.lock() else {
                        break;
                    };
                    for _ in 0..MAX_PEERS {
                        match listener.accept() {
                            Ok((s, remote)) => {
                                if remote.ip().is_loopback() && clients.len() < MAX_PEERS {
                                    if let Ok(peer) = Peer::new(s) {
                                        clients.push(peer);
                                    }
                                }
                            }
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => {
                                stopped.store(true, Ordering::Release);
                                break;
                            }
                        }
                    }
                    clients.retain_mut(Peer::pump);
                    drop(clients);
                    thread::sleep(Duration::from_millis(2));
                }
                if let Ok(mut clients) = table.lock() {
                    clients.clear();
                }
            })
            .map_err(error)?;
        Ok(Self {
            addr,
            peers,
            stop,
            worker: Some(worker),
        })
    }
    fn publish(&self, topic: &[u8], payload: &[u8]) -> Status<i64> {
        if self.stop.load(Ordering::Acquire) {
            return Err(DISCONNECTED);
        }
        let data = frame(MESSAGE, topic, payload);
        let mut peers = self.peers.lock().map_err(|_| FAIL)?;
        let mut sent = 0;
        peers.retain_mut(|peer| {
            if peer.prefixes.iter().any(|prefix| topic.starts_with(prefix)) {
                if !peer.enqueue(Arc::clone(&data)) {
                    return false;
                } // bounded slow peer disconnect
                sent += 1;
            }
            true
        });
        Ok(sent)
    }
    fn subscribed(&self) -> Status<i64> {
        if self.stop.load(Ordering::Acquire) {
            return Err(DISCONNECTED);
        }
        let peers = self.peers.lock().map_err(|_| FAIL)?;
        Ok(peers.iter().filter(|p| !p.prefixes.is_empty()).count() as i64)
    }
}
impl Drop for Publisher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Worker does only bounded nonblocking I/O and 2ms waits.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Packet {
    kind: u8,
    topic: Vec<u8>,
    payload: Vec<u8>,
}
impl Packet {
    fn size(&self) -> usize {
        HEADER + self.topic.len() + self.payload.len()
    }
}
struct Subscriber {
    socket: TcpStream,
    input: Vec<u8>,
    inbox: VecDeque<Packet>,
    queued: usize,
    dead: bool,
}
impl Subscriber {
    fn connect(addr: SocketAddr, duration: Duration) -> Status<Self> {
        let socket = TcpStream::connect_timeout(&addr, duration).map_err(error)?;
        socket.set_nodelay(true).map_err(error)?;
        Ok(Self {
            socket,
            input: Vec::new(),
            inbox: VecDeque::new(),
            queued: 0,
            dead: false,
        })
    }
    fn poison(&mut self) {
        self.dead = true;
        let _ = self.socket.shutdown(Shutdown::Both);
    }
    fn send(&mut self, bytes: &[u8], end: Instant) -> Status<()> {
        if self.dead {
            return Err(DISCONNECTED);
        }
        let mut offset = 0;
        while offset < bytes.len() {
            self.socket
                .set_write_timeout(Some(remaining(end)?))
                .map_err(error)?;
            match self.socket.write(&bytes[offset..]) {
                Ok(0) => return Err(DISCONNECTED),
                Ok(n) => offset += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(error(e)),
            }
        }
        Ok(())
    }
    fn read(&mut self, end: Instant) -> Status<Packet> {
        if self.dead {
            return Err(DISCONNECTED);
        }
        loop {
            let target = if self.input.len() < HEADER {
                HEADER
            } else {
                let (kind, t, p) = header(&self.input)?;
                if !matches!(kind, MESSAGE | ACK) {
                    return Err(PROTOCOL);
                }
                let target = HEADER + t + p;
                if self.input.len() == target {
                    let topic = self.input[HEADER..HEADER + t].to_vec();
                    let payload = self.input[HEADER + t..target].to_vec();
                    self.input.clear();
                    return Ok(Packet {
                        kind,
                        topic,
                        payload,
                    });
                }
                target
            };
            // Read exactly the missing bytes, preserving incomplete frames on
            // timeout. Never allocate based on unvalidated wire lengths.
            let mut temp = [0u8; 8192];
            let n = temp.len().min(target - self.input.len());
            self.socket
                .set_read_timeout(Some(remaining(end)?))
                .map_err(error)?;
            match self.socket.read(&mut temp[..n]) {
                Ok(0) => return Err(DISCONNECTED),
                Ok(read) => self.input.extend_from_slice(&temp[..read]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(error(e)),
            }
        }
    }
    fn queue(&mut self, packet: Packet) -> Status<()> {
        let size = packet.size();
        if self.inbox.len() >= MAX_QUEUE_FRAMES
            || size > MAX_QUEUE_BYTES.saturating_sub(self.queued)
        {
            self.poison();
            return Err(LIMIT);
        }
        self.queued += size;
        self.inbox.push_back(packet);
        Ok(())
    }
    fn control(&mut self, kind: u8, prefix: &[u8], duration: Duration) -> Status<()> {
        if self.dead {
            return Err(DISCONNECTED);
        }
        let end = Instant::now() + duration;
        if let Err(e) = self.send(&frame(kind, prefix, b""), end) {
            self.poison();
            return Err(e);
        }
        loop {
            match self.read(end) {
                Ok(p) if p.kind == MESSAGE => self.queue(p)?,
                Ok(p) if p.kind == ACK => {
                    return match p.payload[0] {
                        ACK_OK => Ok(()),
                        ACK_LIMIT => Err(LIMIT),
                        _ => {
                            self.poison();
                            Err(PROTOCOL)
                        }
                    }
                }
                Ok(_) => {
                    self.poison();
                    return Err(PROTOCOL);
                }
                // An unacknowledged change cannot safely distinguish its late
                // ACK from a future command. Require reconnect after failure.
                Err(e) => {
                    self.poison();
                    return Err(e);
                }
            }
        }
    }
    fn ensure_message(&mut self, duration: Duration) -> Status<()> {
        if !self.inbox.is_empty() {
            return Ok(());
        }
        match self.read(Instant::now() + duration) {
            Ok(p) if p.kind == MESSAGE => self.queue(p),
            Ok(_) => {
                self.poison();
                Err(PROTOCOL)
            }
            Err(e) => {
                if e != TIMEOUT {
                    self.poison();
                }
                Err(e)
            }
        }
    }
    fn pop(&mut self) {
        if let Some(p) = self.inbox.pop_front() {
            self.queued -= p.size();
        }
    }
}

enum Handle {
    Publisher(Publisher),
    Subscriber(Subscriber),
}
#[derive(Default)]
pub(crate) struct PubsubState {
    next: i64,
    handles: BTreeMap<i64, Handle>,
}
impl PubsubState {
    fn room(&self) -> bool {
        self.handles.len() < MAX_HANDLES && self.next < i64::MAX
    }
    fn insert(&mut self, h: Handle) -> i64 {
        self.next += 1;
        self.handles.insert(self.next, h);
        self.next
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        let [a, b, c, d] = args;
        macro_rules! valid {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(e) => return Ok(e),
                }
            };
        }
        let result = match op {
            780 => {
                // bind(address, length)
                let r = range(bank, a, b)?;
                if !self.room()
                    || self
                        .handles
                        .values()
                        .filter(|h| matches!(h, Handle::Publisher(_)))
                        .count()
                        >= MAX_PUBLISHERS
                {
                    return Ok(LIMIT);
                }
                let addr = valid!(address(&bank[r], true));
                self.insert(Handle::Publisher(valid!(Publisher::new(addr))))
            }
            781 => {
                // connect(address, length, timeout)
                let r = range(bank, a, b)?;
                if !self.room() {
                    return Ok(LIMIT);
                }
                let addr = valid!(address(&bank[r], false));
                let duration = valid!(timeout(c));
                self.insert(Handle::Subscriber(valid!(Subscriber::connect(
                    addr, duration
                ))))
            }
            782 | 783 => {
                // subscribe/unsubscribe(handle,prefix,len,timeout)
                let r = range(bank, b, c)?;
                if r.len() > MAX_TOPIC {
                    return Ok(INVALID);
                }
                let duration = valid!(timeout(d));
                let Some(Handle::Subscriber(s)) = self.handles.get_mut(&a) else {
                    return Ok(BAD_HANDLE);
                };
                valid!(s.control(if op == 782 { SUB } else { UNSUB }, &bank[r], duration));
                0
            }
            784 => {
                // publish(publisher,topic,len,payload_descriptor)
                let topic = range(bank, b, c)?;
                let ([off, len], _) = words::<2>(bank, d)?;
                let payload = range(bank, off, len)?;
                if topic.len() > MAX_TOPIC || payload.len() > MAX_PAYLOAD {
                    return Ok(INVALID);
                }
                let Some(Handle::Publisher(p)) = self.handles.get(&a) else {
                    return Ok(BAD_HANDLE);
                };
                valid!(p.publish(&bank[topic], &bank[payload]))
            }
            785 => {
                // recv(subscriber,descriptor,timeout)
                let ([to, tc, po, pc, _, _], desc) = words::<6>(bank, b)?;
                let tr = range(bank, to, tc)?;
                let pr = range(bank, po, pc)?;
                if overlaps(&tr, &pr) || overlaps(&tr, &desc) || overlaps(&pr, &desc) {
                    return Ok(INVALID);
                }
                let duration = valid!(timeout(c));
                let Some(Handle::Subscriber(s)) = self.handles.get_mut(&a) else {
                    return Ok(BAD_HANDLE);
                };
                valid!(s.ensure_message(duration));
                let msg = s.inbox.front().expect("positive message");
                let tn = msg.topic.len();
                let pn = msg.payload.len();
                bank[desc.start + 32..desc.start + 40].copy_from_slice(&(tn as i64).to_le_bytes());
                bank[desc.start + 40..desc.start + 48].copy_from_slice(&(pn as i64).to_le_bytes());
                if tn > tr.len() || pn > pr.len() {
                    return Ok(TOO_SMALL);
                }
                bank[tr.start..tr.start + tn].copy_from_slice(&msg.topic);
                bank[pr.start..pr.start + pn].copy_from_slice(&msg.payload);
                s.pop();
                1
            }
            786 | 789 => {
                // local/peer address
                let out = range(bank, b, c)?;
                let addr = match (op, self.handles.get(&a)) {
                    (786, Some(Handle::Publisher(p))) => p.addr,
                    (786, Some(Handle::Subscriber(s))) => {
                        valid!(s.socket.local_addr().map_err(error))
                    }
                    (789, Some(Handle::Subscriber(s))) => {
                        valid!(s.socket.peer_addr().map_err(error))
                    }
                    _ => return Ok(BAD_HANDLE),
                };
                put(bank, out, addr.to_string().as_bytes())
            }
            787 => {
                let Some(Handle::Publisher(p)) = self.handles.get(&a) else {
                    return Ok(BAD_HANDLE);
                };
                valid!(p.subscribed())
            }
            788 => {
                if self.handles.remove(&a).is_some() {
                    0
                } else {
                    BAD_HANDLE
                }
            }
            _ => return Err("native pubsub: unknown operation".into()),
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_tcp_topics_multiple_subscribers_ack_and_timeout() {
        let publisher = Publisher::new("127.0.0.1:0".parse().unwrap()).unwrap();
        let ms = Duration::from_secs(2);
        let mut a = Subscriber::connect(publisher.addr, ms).unwrap();
        let mut b = Subscriber::connect(publisher.addr, ms).unwrap();
        let mut c = Subscriber::connect(publisher.addr, ms).unwrap();
        a.control(SUB, b"news", ms).unwrap();
        a.control(SUB, b"news/", ms).unwrap();
        b.control(SUB, b"news/weather", ms).unwrap();
        c.control(SUB, b"other", ms).unwrap();
        assert_eq!(publisher.subscribed().unwrap(), 3);
        assert_eq!(
            publisher.publish(b"news/weather", &[0, 255, 17]).unwrap(),
            2
        );
        for s in [&mut a, &mut b] {
            s.ensure_message(ms).unwrap();
            let p = s.inbox.front().unwrap();
            assert_eq!(p.topic, b"news/weather");
            assert_eq!(p.payload, [0, 255, 17]);
            s.pop();
        }
        assert_eq!(c.ensure_message(Duration::from_millis(30)), Err(TIMEOUT));
        assert_eq!(a.ensure_message(Duration::from_millis(30)), Err(TIMEOUT)); // overlapping prefixes deliver once
        a.control(UNSUB, b"news", ms).unwrap();
        a.control(UNSUB, b"news/", ms).unwrap();
        assert_eq!(publisher.subscribed().unwrap(), 2);
        assert_eq!(publisher.publish(b"news/weather", b"").unwrap(), 1);
        b.ensure_message(ms).unwrap();
        assert!(b.inbox.front().unwrap().payload.is_empty());
        b.pop();
        assert_eq!(a.ensure_message(Duration::from_millis(30)), Err(TIMEOUT));
        c.control(SUB, b"", ms).unwrap(); // empty prefix: everything
        assert_eq!(publisher.publish(b"\xff\x00", b"all").unwrap(), 1);
        c.ensure_message(ms).unwrap();
        assert_eq!(c.inbox.front().unwrap().topic, [255, 0]);
        c.pop();
        drop(publisher);
        assert_eq!(b.ensure_message(ms), Err(DISCONNECTED));
    }
    #[test]
    fn rejects_malformed_control_and_bounded_configuration() {
        assert!(address(b"0.0.0.0:0", true).is_err());
        assert!(address(b"127.0.0.1:0", false).is_err());
        assert!(header(b"MPS1\x03\x00\x00\xff\xff\xff\xff").is_err());
        let publisher = Publisher::new("127.0.0.1:0".parse().unwrap()).unwrap();
        let mut raw = TcpStream::connect(publisher.addr).unwrap();
        raw.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        raw.write_all(b"MPS1\x01\x01\x01\x00\x00\x00\x00").unwrap(); // 257-byte topic
        let mut byte = [0];
        match raw.read(&mut byte) {
            Ok(0) => {}
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
            other => panic!("malformed control wasn't closed: {other:?}"),
        }
        let ms = Duration::from_secs(2);
        let mut s = Subscriber::connect(publisher.addr, ms).unwrap();
        for i in 0..MAX_PREFIXES {
            s.control(SUB, &[i as u8], ms).unwrap();
        }
        assert_eq!(s.control(SUB, b"extra", ms), Err(LIMIT));
        s.control(UNSUB, &[0], ms).unwrap();
        s.control(SUB, b"extra", ms).unwrap();
    }
}
