//! Plain HTTP/1.1 and TLS-backed HTTPS listeners with a common request API.
use mikasa_http::secure::{Reply, SecureServer};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};
const INVALID: i64 = -3;
const BAD_HANDLE: i64 = -2;
const TIMEOUT: i64 = -4;
const IO: i64 = -5;
const SMALL: i64 = -6;
const LIMIT: i64 = -11;
const MALFORMED: i64 = -13;
const MAX_HEADERS: usize = 16 * 1024;
const MAX_HANDLES: usize = 4096;
const MAX_RESPONSE_HEADERS: usize = 128;

enum Wire {
    Plain(TcpStream),
    Secure(Reply),
}
struct Request {
    stream: Wire,
    protocol: i64,
    method: String,
    path: String,
    headers: Vec<(String, Vec<u8>)>,
    body: Vec<u8>,
    response_headers: Vec<(String, String)>,
}
/// Accepts connections in the background and reads their requests side by side, so an idle
/// or slow client never holds back the others.
struct Listener {
    address: SocketAddr,
    ready: mpsc::Receiver<Result<Request, i64>>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}
/// Connections being read at once, and finished requests waiting for `accept`.
const READING: usize = 256;
const WAITING: usize = 64;
/// How long a connection may stay silent before its request head arrives.
const HEAD_WAIT: Duration = Duration::from_secs(10);

impl Listener {
    fn bind(address: SocketAddr) -> Result<Self, i64> {
        let listener = TcpListener::bind(address).map_err(timeout)?;
        let address = listener.local_addr().map_err(timeout)?;
        listener.set_nonblocking(true).map_err(timeout)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(READING)
            .build()
            .map_err(timeout)?;
        let (send, ready) = mpsc::sync_channel(WAITING);
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        let worker = thread::Builder::new()
            .name("mikasa-http-server".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                        let _ = send.try_send(Err(IO));
                        return;
                    };
                    let slots = Arc::new(tokio::sync::Semaphore::new(READING));
                    loop {
                        let accepted = tokio::select! {
                            _ = &mut stopped => break,
                            accepted = listener.accept() => accepted,
                        };
                        let Ok((stream, _)) = accepted else {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                            continue;
                        };
                        let Ok(slot) = slots.clone().try_acquire_owned() else {
                            continue;
                        };
                        let send = send.clone();
                        tokio::spawn(async move {
                            let _slot = slot;
                            let deadline = Instant::now() + HEAD_WAIT;
                            // Idle preconnections wait here without a thread of their own.
                            let mut probe = [0u8; 1];
                            match tokio::time::timeout(HEAD_WAIT, stream.peek(&mut probe)).await {
                                Ok(Ok(n)) if n > 0 => {}
                                _ => return,
                            }
                            let Ok(stream) = stream.into_std() else {
                                return;
                            };
                            if stream.set_nonblocking(false).is_err() {
                                return;
                            }
                            let _ = stream.set_nodelay(true);
                            let read =
                                tokio::task::spawn_blocking(move || read_request(stream, deadline))
                                    .await;
                            if let Ok(result) = read {
                                // A full queue waits off the runtime thread.
                                if let Err(mpsc::TrySendError::Full(result)) = send.try_send(result)
                                {
                                    // A send error only means the listener closed.
                                    let _ = tokio::task::spawn_blocking(move || {
                                        let _ = send.send(result);
                                    })
                                    .await;
                                }
                            }
                        });
                    }
                });
                runtime.shutdown_background();
            })
            .map_err(timeout)?;
        Ok(Self {
            address,
            ready,
            stop: Some(stop),
            worker: Some(worker),
        })
    }
    fn accept(&self, deadline: Instant) -> Result<Request, i64> {
        match self.ready.recv_timeout(remaining(deadline)?) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(TIMEOUT),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(IO),
        }
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        // Closing the listener frees its port before the handle is gone.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

enum Handle {
    Listener(Listener),
    Secure(SecureServer),
    Request(Request),
}
#[derive(Default)]
pub(super) struct HttpServerState {
    handles: BTreeMap<i64, Handle>,
    next: i64,
}
fn range(bank: &[u8], at: i64, len: i64) -> Result<std::ops::Range<usize>, i64> {
    let at = usize::try_from(at).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    let end = at
        .checked_add(len)
        .filter(|e| *e <= bank.len())
        .ok_or(INVALID)?;
    Ok(at..end)
}
fn input(bank: &[u8], at: i64, len: i64) -> Result<&[u8], i64> {
    Ok(&bank[range(bank, at, len)?])
}
fn put(bank: &mut [u8], at: i64, cap: i64, data: &[u8]) -> Result<i64, i64> {
    let dst = range(bank, at, cap)?;
    if dst.len() < data.len() {
        return Err(SMALL);
    }
    bank[dst.start..dst.start + data.len()].copy_from_slice(data);
    Ok(data.len() as i64)
}
fn timeout(e: io::Error) -> i64 {
    if matches!(
        e.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ) {
        TIMEOUT
    } else {
        IO
    }
}
fn remaining(deadline: Instant) -> Result<Duration, i64> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or(TIMEOUT)
}
fn duration(ms: i64) -> Result<Duration, i64> {
    if !(1..=60_000).contains(&ms) {
        return Err(INVALID);
    }
    Ok(Duration::from_millis(ms as u64))
}
#[derive(Debug, PartialEq, Eq)]
struct Head {
    end: usize,
    method: String,
    path: String,
    headers: Vec<(String, Vec<u8>)>,
    body_len: usize,
}
fn parse_head(bytes: &[u8]) -> Result<Option<Head>, i64> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut parsed = httparse::Request::new(&mut headers);
    let end = match parsed.parse(bytes).map_err(|_| MALFORMED)? {
        httparse::Status::Partial => return Ok(None),
        httparse::Status::Complete(end) => end,
    };
    if end > MAX_HEADERS
        || parsed.version != Some(1)
        || !bytes[..end].ends_with(b"\r\n\r\n")
        || bytes[..end]
            .iter()
            .enumerate()
            .any(|(i, &v)| v == b'\n' && (i == 0 || bytes[i - 1] != b'\r'))
    {
        return Err(MALFORMED);
    }
    let method = parsed.method.ok_or(MALFORMED)?;
    let path = parsed.path.ok_or(MALFORMED)?;
    // Only origin-form requests, without controls, fragments or upgrades.
    if method.len() > 32
        || path.len() > 4096
        || !path.starts_with('/')
        || path.starts_with("//")
        || path.bytes().any(|x| !(33..127).contains(&x) || x == b'#')
        || method == "CONNECT"
    {
        return Err(MALFORMED);
    }
    let mut content_length = None;
    let mut host = false;
    let mut list = Vec::new();
    for h in parsed.headers.iter() {
        let name = h.name.to_ascii_lowercase();
        let value = h.value;
        match name.as_str() {
            "host" => {
                if host || value.is_empty() {
                    return Err(MALFORMED);
                }
                host = true;
            }
            "content-length" => {
                if content_length.is_some()
                    || value.is_empty()
                    || !value.iter().all(u8::is_ascii_digit)
                {
                    return Err(MALFORMED);
                }
                let n = std::str::from_utf8(value)
                    .map_err(|_| MALFORMED)?
                    .parse::<usize>()
                    .map_err(|_| LIMIT)?;
                content_length = Some(n);
            }
            "transfer-encoding" | "upgrade" => return Err(MALFORMED),
            "expect" if !value.eq_ignore_ascii_case(b"100-continue") => return Err(MALFORMED),
            _ => {}
        }
        list.push((name, value.to_vec()));
    }
    if !host {
        return Err(MALFORMED);
    }
    Ok(Some(Head {
        end,
        method: method.to_owned(),
        path: path.to_owned(),
        headers: list,
        body_len: content_length.unwrap_or(0),
    }))
}
fn read_request(mut stream: TcpStream, deadline: Instant) -> Result<Request, i64> {
    let mut bytes = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];
    let Head {
        end,
        method,
        path,
        headers,
        body_len,
    } = loop {
        if let Some(head) = parse_head(&bytes)? {
            break head;
        }
        if bytes.len() >= MAX_HEADERS {
            return Err(LIMIT);
        }
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(timeout)?;
        let take = buf.len().min(MAX_HEADERS - bytes.len());
        let n = stream.read(&mut buf[..take]).map_err(timeout)?;
        if n == 0 {
            return Err(MALFORMED);
        }
        bytes.extend_from_slice(&buf[..n]);
    };
    let mut body = bytes.split_off(end);
    if body.len() > body_len {
        return Err(MALFORMED);
    }
    // Grow as bytes arrive: a declared length alone reserves little memory.
    body.reserve((body_len - body.len()).min(64 * 1024));
    if body.len() < body_len && headers.iter().any(|(name, _)| name == "expect") {
        stream
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
            .map_err(timeout)?;
    }
    // Once the head is in, an upload gets time for its size: at least 8 s of
    // progress and 1 s per 64 KiB, up to two minutes.
    let allowance = Duration::from_secs((8 + body_len as u64 / (64 * 1024)).min(120));
    let body_deadline = deadline.max(Instant::now() + allowance);
    let mut chunk = vec![0u8; 64 * 1024];
    while body.len() < body_len {
        stream
            .set_read_timeout(Some(remaining(body_deadline)?))
            .map_err(timeout)?;
        let take = chunk.len().min(body_len - body.len());
        let n = stream.read(&mut chunk[..take]).map_err(timeout)?;
        if n == 0 {
            return Err(MALFORMED);
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Ok(Request {
        stream: Wire::Plain(stream),
        protocol: 1,
        method,
        path,
        headers,
        body,
        response_headers: Vec::new(),
    })
}
fn descriptor(bank: &[u8], at: i64) -> Result<[i64; 4], i64> {
    let mut words = [0i64; 4];
    for (i, part) in input(bank, at, 32)?.as_chunks::<8>().0.iter().enumerate() {
        words[i] = i64::from_le_bytes(*part);
    }
    Ok(words)
}
fn response_header(name: &[u8], value: &[u8]) -> Result<(String, String), i64> {
    let token = |b: &u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b);
    if name.is_empty()
        || name.len() > 128
        || !name.iter().all(token)
        || value.len() > 4096
        || !value.iter().all(|b| (32..127).contains(b))
        || value.first() == Some(&b' ')
        || value.last() == Some(&b' ')
    {
        return Err(INVALID);
    }
    let name = String::from_utf8(name.to_ascii_lowercase()).map_err(|_| INVALID)?;
    // Framing and hop-by-hop fields stay owned by the server.
    if matches!(
        name.as_str(),
        "content-type"
            | "content-length"
            | "connection"
            | "transfer-encoding"
            | "keep-alive"
            | "upgrade"
            | "trailer"
            | "te"
            | "proxy-connection"
    ) {
        return Err(INVALID);
    }
    let value = String::from_utf8(value.to_vec()).map_err(|_| INVALID)?;
    Ok((name, value))
}
/// Weak validator of a file from its size and modification time.
fn file_tag(meta: &std::fs::Metadata) -> Option<String> {
    let at = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(format!("W/\"{:x}-{:x}\"", meta.len(), at.as_nanos()))
}
/// Whether an If-None-Match list names `tag`.
fn matches_tag(list: &[u8], tag: &str) -> bool {
    let bare = |t: &str| t.trim().trim_start_matches("W/").to_owned();
    let tag = bare(tag);
    std::str::from_utf8(list)
        .is_ok_and(|list| list.split(',').any(|t| t.trim() == "*" || bare(t) == tag))
}
fn write_deadline(stream: &mut TcpStream, mut data: &[u8], deadline: Instant) -> Result<(), i64> {
    while !data.is_empty() {
        stream
            .set_write_timeout(Some(remaining(deadline)?))
            .map_err(timeout)?;
        let n = stream.write(data).map_err(timeout)?;
        if n == 0 {
            return Err(IO);
        }
        data = &data[n..];
    }
    Ok(())
}
impl HttpServerState {
    pub(super) fn bind_secure(
        &mut self,
        [at, len, _, version]: [i64; 4],
        bank: &[u8],
        config: rustls::ServerConfig,
    ) -> Result<i64, i64> {
        if !matches!(version, 2 | 3) || len > 128 {
            return Err(INVALID);
        }
        if self.handles.len() >= MAX_HANDLES {
            return Err(LIMIT);
        }
        let addr = std::str::from_utf8(input(bank, at, len)?)
            .map_err(|_| INVALID)?
            .parse()
            .map_err(|_| INVALID)?;
        self.insert(Handle::Secure(SecureServer::bind(
            addr,
            config,
            version == 3,
        )?))
    }

    fn insert(&mut self, value: Handle) -> Result<i64, i64> {
        if self.handles.len() >= MAX_HANDLES {
            return Err(LIMIT);
        }
        self.next = self.next.checked_add(1).ok_or(LIMIT)?;
        self.handles.insert(self.next, value);
        Ok(self.next)
    }
    fn listener(&self, id: i64) -> Result<&Listener, i64> {
        match self.handles.get(&id) {
            Some(Handle::Listener(v)) => Ok(v),
            _ => Err(BAD_HANDLE),
        }
    }
    fn request(&self, id: i64) -> Result<&Request, i64> {
        match self.handles.get(&id) {
            Some(Handle::Request(v)) => Ok(v),
            _ => Err(BAD_HANDLE),
        }
    }
    pub(super) fn invoke(&mut self, op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
        self.operation(op, args, bank).unwrap_or_else(|e| e)
    }
    fn operation(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
        match op {
            1540 => {
                let text = input(bank, a, b)?;
                if text.len() > 128 {
                    return Err(INVALID);
                }
                let addr = std::str::from_utf8(text)
                    .map_err(|_| INVALID)?
                    .parse::<SocketAddr>()
                    .map_err(|_| INVALID)?;
                if self.handles.len() >= MAX_HANDLES {
                    return Err(LIMIT);
                }
                self.insert(Handle::Listener(Listener::bind(addr)?))
            }
            1541 => {
                let addr = match self.handles.get(&a) {
                    Some(Handle::Secure(s)) => s.address(),
                    _ => self.listener(a)?.address,
                }
                .to_string();
                put(bank, b, c, addr.as_bytes())
            }
            1542 => {
                let deadline = Instant::now() + duration(b)?;
                if self.handles.len() >= MAX_HANDLES {
                    return Err(LIMIT);
                }
                if let Some(Handle::Secure(s)) = self.handles.get(&a) {
                    let request = s.accept(deadline)?;
                    return self.insert(Handle::Request(Request {
                        stream: Wire::Secure(request.reply),
                        protocol: request.protocol,
                        method: request.method,
                        path: request.path,
                        headers: request.headers,
                        body: request.body,
                        response_headers: Vec::new(),
                    }));
                }
                let request = self.listener(a)?.accept(deadline)?;
                self.insert(Handle::Request(request))
            }
            1543 => {
                let req = self.request(a)?;
                let value = match b {
                    0 => req.method.as_bytes(),
                    1 => req.path.as_bytes(),
                    3 => return Ok(req.protocol),
                    _ => return Err(INVALID),
                };
                put(bank, c, d, value)
            }
            1544 => put(bank, b, c, &self.request(a)?.body),
            1536 => {
                // Descriptor: header name offset+length, value offset+length.
                let words = descriptor(bank, b)?;
                let header = response_header(
                    input(bank, words[0], words[1])?,
                    input(bank, words[2], words[3])?,
                )?;
                let Some(Handle::Request(req)) = self.handles.get_mut(&a) else {
                    return Err(BAD_HANDLE);
                };
                let used: usize = req
                    .response_headers
                    .iter()
                    .map(|(k, v)| k.len() + v.len() + 4)
                    .sum();
                if req.response_headers.len() >= MAX_RESPONSE_HEADERS
                    || used + header.0.len() + header.1.len() + 4 > MAX_HEADERS
                {
                    return Err(LIMIT);
                }
                req.response_headers.push(header);
                Ok(0)
            }
            1537 | 1545 => {
                // Descriptor: content type offset+length, then body or file path.
                if !(200..=599).contains(&b) {
                    return Err(INVALID);
                }
                let limit = duration(d)?;
                let words = descriptor(bank, c)?;
                let content_type = input(bank, words[0], words[1])?;
                let payload = input(bank, words[2], words[3])?;
                if content_type.is_empty()
                    || content_type.len() > 256
                    || !content_type.iter().all(|b| (32..127).contains(b))
                {
                    return Err(INVALID);
                }
                let req = self.request(a)?;
                let head_only = req.method == "HEAD";
                let content_type = std::str::from_utf8(content_type).map_err(|_| INVALID)?;
                let file;
                let mut status = b;
                let mut tag = String::new();
                let body = if op == 1537 {
                    let path = std::str::from_utf8(payload).map_err(|_| INVALID)?;
                    if path.is_empty() || path.len() > 4096 || path.contains('\0') {
                        return Err(INVALID);
                    }
                    let source = std::fs::File::open(path).map_err(|e| {
                        if e.kind() == io::ErrorKind::NotFound {
                            -15
                        } else {
                            IO
                        }
                    })?;
                    let meta = source.metadata().map_err(timeout)?;
                    if !meta.is_file() {
                        return Err(INVALID);
                    }
                    let has = |name: &str| req.response_headers.iter().any(|(k, _)| k == name);
                    if b == 200
                        && matches!(req.method.as_str(), "GET" | "HEAD")
                        && has("cache-control")
                        && !has("etag")
                    {
                        if let Some(found) = file_tag(&meta) {
                            if req
                                .headers
                                .iter()
                                .any(|(k, v)| k == "if-none-match" && matches_tag(v, &found))
                            {
                                status = 304;
                            }
                            tag = found;
                        }
                    }
                    if status == 304 {
                        &[][..]
                    } else {
                        let mut source = source;
                        let mut bytes = Vec::with_capacity(meta.len().min(64 << 20) as usize);
                        source.read_to_end(&mut bytes).map_err(timeout)?;
                        file = bytes;
                        file.as_slice()
                    }
                } else {
                    payload
                };
                let b = status;
                if (b == 204 || b == 205 || b == 304) && !body.is_empty() {
                    return Err(INVALID);
                }
                let length = if b == 204 || b == 304 {
                    String::new()
                } else {
                    format!("Content-Length: {}\r\n", body.len())
                };
                let mut extra = String::new();
                for (name, value) in &req.response_headers {
                    extra.push_str(&format!("{name}: {value}\r\n"));
                }
                if !tag.is_empty() {
                    extra.push_str(&format!("etag: {tag}\r\n"));
                }
                // Reason phrases are optional in HTTP/1.1.
                let mut head = format!("HTTP/1.1 {b} \r\nContent-Type: {content_type}\r\n{length}{extra}Connection: close\r\n\r\n").into_bytes();
                // Response consumes the exchange even after partial network failure.
                let Some(Handle::Request(mut req)) = self.handles.remove(&a) else {
                    return Err(BAD_HANDLE);
                };
                if !tag.is_empty() {
                    req.response_headers.push(("etag".into(), tag));
                }
                let deadline = Instant::now() + limit;
                match req.stream {
                    Wire::Plain(mut stream) => {
                        // Head and a small body leave in one write.
                        if head_only || body.is_empty() {
                            write_deadline(&mut stream, &head, deadline)?;
                        } else if body.len() <= 64 * 1024 {
                            head.extend_from_slice(body);
                            write_deadline(&mut stream, &head, deadline)?;
                        } else {
                            write_deadline(&mut stream, &head, deadline)?;
                            write_deadline(&mut stream, body, deadline)?;
                        }
                    }
                    Wire::Secure(reply) => reply.send_with(
                        b as u16,
                        content_type,
                        &req.response_headers,
                        body,
                        head_only,
                    )?,
                }
                Ok(0)
            }
            1546 => self.handles.remove(&a).map(|_| 0).ok_or(BAD_HANDLE),
            1547 => match (self.handles.get(&a), b) {
                (Some(Handle::Listener(_) | Handle::Secure(_)), 1)
                | (Some(Handle::Request(_)), 2) => Ok(0),
                _ => Err(BAD_HANDLE),
            },
            1548 => {
                let desc = input(bank, b, 32)?;
                let mut words = [0i64; 4];
                for (i, part) in desc.as_chunks::<8>().0.iter().enumerate() {
                    words[i] = i64::from_le_bytes(*part);
                }
                let name = input(bank, words[0], words[1])?;
                let index = usize::try_from(c).map_err(|_| INVALID)?;
                let req = self.request(a)?;
                let value = req
                    .headers
                    .iter()
                    .filter(|(k, _)| k.as_bytes().eq_ignore_ascii_case(name))
                    .nth(index)
                    .map(|(_, v)| v)
                    .ok_or(-15)?;
                put(bank, words[2], words[3], value)
            }
            1549 => Ok(self.request(a)?.body.len() as i64),
            _ => Err(INVALID),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_real_loopback_response_and_invalidated_handles() {
        let mut state = HttpServerState::default();
        let mut bank = vec![0; 4096];
        let address = b"127.0.0.1:0";
        bank[..address.len()].copy_from_slice(address);
        let listener = state.invoke(1540, [0, address.len() as i64, 0, 0], &mut bank);
        assert!(listener > 0);
        assert_eq!(state.invoke(1542, [listener, 2, 0, 0], &mut bank), TIMEOUT);
        let n = state.invoke(1541, [listener, 0, 128, 0], &mut bank);
        let address = std::str::from_utf8(&bank[..n as usize]).unwrap();
        let mut peer = TcpStream::connect(address).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        peer.write_all(b"POST /path HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\n\r\na\0b")
            .unwrap();
        let request = state.invoke(1542, [listener, 1000, 0, 0], &mut bank);
        assert!(request > listener);
        assert_eq!(state.invoke(1549, [request, 0, 0, 0], &mut bank), 3);
        assert_eq!(state.invoke(1544, [request, 0, 2, 0], &mut bank), SMALL);
        assert_eq!(state.invoke(1544, [request, 0, 3, 0], &mut bank), 3);
        assert_eq!(&bank[..3], b"a\0b");
        bank[32..56].copy_from_slice(b"application/octet-stream");
        for (word, value) in bank[64..96]
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip([32i64, 24, 0, 3])
        {
            word.copy_from_slice(&value.to_le_bytes());
        }
        assert_eq!(state.invoke(1545, [request, 200, 64, 1000], &mut bank), 0);
        assert_eq!(
            state.invoke(1547, [request, 2, 0, 0], &mut bank),
            BAD_HANDLE
        );
        let mut response = Vec::new();
        peer.read_to_end(&mut response).unwrap();
        assert_eq!(response, b"HTTP/1.1 200 \r\nContent-Type: application/octet-stream\r\nContent-Length: 3\r\nConnection: close\r\n\r\na\0b");
        assert_eq!(state.invoke(1546, [listener, 0, 0, 0], &mut bank), 0);
    }
    #[test]
    fn response_headers_and_file_bodies() {
        let mut state = HttpServerState::default();
        let mut bank = vec![0; 8192];
        let address = b"127.0.0.1:0";
        bank[..address.len()].copy_from_slice(address);
        let listener = state.invoke(1540, [0, address.len() as i64, 0, 0], &mut bank);
        let n = state.invoke(1541, [listener, 0, 128, 0], &mut bank);
        let address = std::str::from_utf8(&bank[..n as usize]).unwrap();
        let mut peer = TcpStream::connect(address).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        peer.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let request = state.invoke(1542, [listener, 1000, 0, 0], &mut bank);
        assert!(request > listener);
        let stage = |bank: &mut Vec<u8>, first: &[u8], second: &[u8]| {
            bank[256..256 + first.len()].copy_from_slice(first);
            bank[1024..1024 + second.len()].copy_from_slice(second);
            for (word, value) in bank[0..32].as_chunks_mut::<8>().0.iter_mut().zip([
                256i64,
                first.len() as i64,
                1024,
                second.len() as i64,
            ]) {
                word.copy_from_slice(&value.to_le_bytes());
            }
        };
        stage(&mut bank, b"Content-Length", b"9");
        assert_eq!(state.invoke(1536, [request, 0, 0, 0], &mut bank), INVALID);
        stage(&mut bank, b"X-Test", b"a\r\nInjected: 1");
        assert_eq!(state.invoke(1536, [request, 0, 0, 0], &mut bank), INVALID);
        stage(&mut bank, b"X-Test", b"ok");
        assert_eq!(state.invoke(1536, [request, 0, 0, 0], &mut bank), 0);
        let path = std::env::temp_dir().join(format!("mikasa-http-file-{}", std::process::id()));
        let text = path.to_str().unwrap().as_bytes().to_vec();
        let _ = std::fs::remove_file(&path);
        stage(&mut bank, b"application/wasm", &text);
        assert_eq!(state.invoke(1537, [request, 200, 0, 5000], &mut bank), -15);
        let payload = vec![7u8; 2 * 1024 * 1024];
        std::fs::write(&path, &payload).unwrap();
        let reader = thread::spawn(move || {
            let mut response = Vec::new();
            peer.read_to_end(&mut response).unwrap();
            response
        });
        assert_eq!(state.invoke(1537, [request, 200, 0, 5000], &mut bank), 0);
        let _ = std::fs::remove_file(&path);
        let response = reader.join().unwrap();
        let head = format!(
            "HTTP/1.1 200 \r\nContent-Type: application/wasm\r\nContent-Length: {}\r\nx-test: ok\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        assert!(response.starts_with(head.as_bytes()));
        assert_eq!(&response[head.len()..], payload.as_slice());
    }
    #[test]
    fn idle_connections_wait_aside_and_files_revalidate() {
        let mut state = HttpServerState::default();
        let mut bank = vec![0; 4096];
        let address = b"127.0.0.1:0";
        bank[..address.len()].copy_from_slice(address);
        let listener = state.invoke(1540, [0, address.len() as i64, 0, 0], &mut bank);
        let n = state.invoke(1541, [listener, 0, 128, 0], &mut bank);
        let address = std::str::from_utf8(&bank[..n as usize]).unwrap().to_owned();
        let _idle = TcpStream::connect(&address).unwrap();
        let path = std::env::temp_dir().join(format!("mikasa-http-tag-{}", std::process::id()));
        std::fs::write(&path, b"hello").unwrap();
        let file = path.to_str().unwrap().as_bytes().to_vec();
        let mut fetch = |extra: &str| {
            let mut peer = TcpStream::connect(&address).unwrap();
            write!(peer, "GET / HTTP/1.1\r\nHost: localhost\r\n{extra}\r\n").unwrap();
            let started = Instant::now();
            let request = state.invoke(1542, [listener, 2000, 0, 0], &mut bank);
            assert!(request > listener && started.elapsed() < Duration::from_secs(1));
            let mut stage = |op: i64, args: [i64; 4], first: &[u8], second: &[u8]| {
                bank[256..256 + first.len()].copy_from_slice(first);
                bank[1024..1024 + second.len()].copy_from_slice(second);
                for (word, value) in bank[0..32].as_chunks_mut::<8>().0.iter_mut().zip([
                    256i64,
                    first.len() as i64,
                    1024,
                    second.len() as i64,
                ]) {
                    word.copy_from_slice(&value.to_le_bytes());
                }
                assert_eq!(state.invoke(op, args, &mut bank), 0);
            };
            stage(1536, [request, 0, 0, 0], b"Cache-Control", b"no-cache");
            stage(1537, [request, 200, 0, 2000], b"text/plain", &file);
            let mut response = String::new();
            peer.read_to_string(&mut response).unwrap();
            response
        };
        let first = fetch("");
        assert!(first.starts_with("HTTP/1.1 200 ") && first.ends_with("hello"));
        let tag = first
            .lines()
            .find_map(|l| l.strip_prefix("etag: "))
            .unwrap()
            .to_owned();
        let again = fetch(&format!("If-None-Match: {tag}\r\n"));
        assert!(again.starts_with("HTTP/1.1 304 ") && again.ends_with("\r\n\r\n"));
        let _ = std::fs::remove_file(&path);
        assert_eq!(state.invoke(1546, [listener, 0, 0, 0], &mut bank), 0);
        assert!(TcpListener::bind(&address).is_ok());
    }
    #[test]
    fn framing_rejects_ambiguous_and_unsupported_requests() {
        for head in [
            "POST / HTTP/1.1\r\nHost: local\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: local\r\nTransfer-Encoding: chunked\r\n\r\n",
            "GET / HTTP/1.1\r\n\r\n",
            "GET http://local/ HTTP/1.1\r\nHost: local\r\n\r\n",
        ] {
            assert_eq!(parse_head(head.as_bytes()), Err(MALFORMED));
        }
        let valid = parse_head(b"POST /api?q=1 HTTP/1.1\r\nHost: local\r\nContent-Length: 3\r\nX-Test: 1\r\nX-Test: 2\r\n\r\n").unwrap().unwrap();
        assert_eq!(valid.method, "POST");
        assert_eq!(valid.path, "/api?q=1");
        assert_eq!(valid.body_len, 3);
    }
}
