//! Plain HTTP/1.1 and TLS-backed HTTPS listeners with a common request API.
use mikasa_http::secure::{Reply, SecureServer};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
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
const MAX_BODY: usize = 1024 * 1024;
const MAX_HANDLES: usize = 32;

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
}
enum Handle {
    Listener(TcpListener),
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
                if n > MAX_BODY {
                    return Err(LIMIT);
                }
                content_length = Some(n);
            }
            "transfer-encoding" | "upgrade" | "expect" => return Err(MALFORMED),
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
    body.reserve(body_len - body.len());
    while body.len() < body_len {
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(timeout)?;
        let take = buf.len().min(body_len - body.len());
        let n = stream.read(&mut buf[..take]).map_err(timeout)?;
        if n == 0 {
            return Err(MALFORMED);
        }
        body.extend_from_slice(&buf[..n]);
    }
    Ok(Request {
        stream: Wire::Plain(stream),
        protocol: 1,
        method,
        path,
        headers,
        body,
    })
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
    fn listener(&self, id: i64) -> Result<&TcpListener, i64> {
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
                let listener = TcpListener::bind(addr).map_err(timeout)?;
                listener.set_nonblocking(true).map_err(timeout)?;
                self.insert(Handle::Listener(listener))
            }
            1541 => {
                let addr = match self.handles.get(&a) {
                    Some(Handle::Secure(s)) => s.address(),
                    _ => self.listener(a)?.local_addr().map_err(timeout)?,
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
                    }));
                }
                let listener = self.listener(a)?;
                let stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(remaining(deadline)?.min(Duration::from_millis(2)))
                        }
                        Err(e) => return Err(timeout(e)),
                    }
                };
                stream.set_nonblocking(false).map_err(timeout)?;
                let request = read_request(stream, deadline)?;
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
            1545 => {
                // Descriptor: content type offset+length, body offset+length.
                if !(200..=599).contains(&b) {
                    return Err(INVALID);
                }
                let timeout = duration(d)?;
                let desc = input(bank, c, 32)?;
                let mut words = [0i64; 4];
                for (i, part) in desc.as_chunks::<8>().0.iter().enumerate() {
                    words[i] = i64::from_le_bytes(*part);
                }
                let content_type = input(bank, words[0], words[1])?;
                let body = input(bank, words[2], words[3])?;
                if content_type.is_empty()
                    || content_type.len() > 256
                    || !content_type.iter().all(|b| (32..127).contains(b))
                    || body.len() > MAX_BODY
                    || ((b == 204 || b == 205 || b == 304) && !body.is_empty())
                {
                    return Err(INVALID);
                }
                let req = self.request(a)?;
                let head_only = req.method == "HEAD";
                let content_type = std::str::from_utf8(content_type).map_err(|_| INVALID)?;
                let length = if b == 204 || b == 304 {
                    String::new()
                } else {
                    format!("Content-Length: {}\r\n", body.len())
                };
                // Reason phrases are optional in HTTP/1.1.
                let head = format!("HTTP/1.1 {b} \r\nContent-Type: {content_type}\r\n{length}Connection: close\r\n\r\n");
                // Response consumes the exchange even after partial network failure.
                let Some(Handle::Request(req)) = self.handles.remove(&a) else {
                    return Err(BAD_HANDLE);
                };
                let deadline = Instant::now() + timeout;
                match req.stream {
                    Wire::Plain(mut stream) => {
                        write_deadline(&mut stream, head.as_bytes(), deadline)?;
                        if !head_only {
                            write_deadline(&mut stream, body, deadline)?;
                        }
                    }
                    Wire::Secure(reply) => reply.send(b as u16, content_type, body, head_only)?,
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
