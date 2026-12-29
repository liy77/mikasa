//! Operations 650 to 681: `@http` for the VM, the JIT and hosted AOT. The requests themselves are
//! made by the `mikasa-http` crate.
use super::{put, range, BAD_HANDLE, INVALID, TOO_SMALL};
use mikasa_http::{HttpRequest, HttpResponse, HttpStream, NO_HEADER};
use std::{collections::HashMap, ops::Range, path::Path};

enum Handle {
    Request(Box<HttpRequest>),
    Response(Box<HttpResponse>),
    /// Still arriving, with a line that did not fit in the buffer it was asked for.
    Stream(Box<HttpStream>, Option<String>),
}
#[derive(Default)]
pub(super) struct HttpState {
    table: HashMap<i64, Handle>,
    next: i64,
}
fn text(bank: &[u8], r: Range<usize>) -> Result<&str, i64> {
    std::str::from_utf8(&bank[r]).map_err(|_| INVALID)
}
/// Ranges of the bank written as pairs of little-endian i64 (offset, length).
fn ranges<const N: usize>(bank: &[u8], at: i64) -> Result<[Range<usize>; N], String> {
    let words = range(bank, at, 16 * N as i64)?;
    let mut out = [const { 0..0 }; N];
    for (slot, pair) in out.iter_mut().zip(bank[words].as_chunks::<16>().0) {
        let (off, len) = pair.split_at(8);
        *slot = range(
            bank,
            i64::from_le_bytes(off.try_into().unwrap()),
            i64::from_le_bytes(len.try_into().unwrap()),
        )?;
    }
    Ok(out)
}
fn length(n: Option<u64>) -> i64 {
    n.map_or(NO_HEADER, |n| i64::try_from(n).unwrap_or(i64::MAX))
}
impl HttpState {
    pub(crate) fn request_copy(&self, id: i64) -> Option<HttpRequest> {
        match self.table.get(&id)? {
            Handle::Request(r) => Some((**r).clone()),
            _ => None,
        }
    }

    pub(crate) fn keep(&mut self, response: HttpResponse) -> i64 {
        self.answer(response)
    }

    pub(super) fn summary(&self, id: i64) -> Option<[i64; 3]> {
        let Handle::Response(r) = self.table.get(&id)? else {
            return None;
        };
        Some([r.status(), length(Some(r.body_length())), r.protocol()])
    }

    fn insert(&mut self, h: Handle) -> i64 {
        self.next += 1;
        self.table.insert(self.next, h);
        self.next
    }
    fn answer(&mut self, response: HttpResponse) -> i64 {
        if !response.valid() {
            return response.status();
        }
        self.insert(Handle::Response(Box::new(response)))
    }
    pub(super) fn invoke(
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
                    Err(code) => return Ok(code),
                }
            };
        }
        macro_rules! request {
            () => {
                match self.table.get_mut(&a) {
                    Some(Handle::Request(r)) => r,
                    _ => return Ok(BAD_HANDLE),
                }
            };
        }
        let result = match op {
            650 => {
                let (method, url) = (range(bank, a, b)?, range(bank, c, d)?);
                let method = valid!(text(bank, method));
                let request = HttpRequest::create(method, valid!(text(bank, url)));
                if !request.valid() {
                    return Ok(request.status());
                }
                self.insert(Handle::Request(Box::new(request)))
            }
            651 | 673 | 674 => {
                let name = range(bank, b, c)?;
                let [value] = ranges(bank, d)?;
                let r = request!();
                if op == 651 {
                    return Ok(r.header_bytes(&bank[name], &bank[value]));
                }
                let (name, value) = (valid!(text(bank, name)), valid!(text(bank, value)));
                if op == 673 {
                    r.query(name, value)
                } else {
                    r.form_field(name, value)
                }
            }
            652 | 660 | 667 => {
                let data = &bank[range(bank, b, c)?];
                let r = request!();
                match op {
                    652 => r.body(data),
                    660 => r.add_root(data),
                    _ => r.append_body(data),
                }
            }
            653 => request!().timeout(b),
            654 => request!().redirects(b),
            655 => {
                let response = request!().send_hosted();
                self.answer(response)
            }
            // One round trip when the caller only needs a checked byte count.
            // Keep the ordinary send path, including buffering and all limits.
            680 => request!().protocol(b),
            681 => match self.table.get_mut(&a) {
                Some(Handle::Response(r)) => r.protocol(),
                Some(Handle::Stream(s, _)) => s.protocol(),
                _ => BAD_HANDLE,
            },
            679 => {
                if !(100..=599).contains(&b) || c != 0 || d != 0 {
                    return Ok(INVALID);
                }
                let response = request!().send_hosted();
                if !response.valid() {
                    response.status()
                } else if response.status() != b {
                    mikasa_http::HTTP_ERROR
                } else {
                    length(Some(response.body_length()))
                }
            }
            656 => match self.table.get_mut(&a) {
                Some(Handle::Response(r)) => r.status(),
                Some(Handle::Stream(s, _)) => s.status(),
                _ => BAD_HANDLE,
            },
            657 | 661 => {
                let out = range(bank, b, c)?;
                let bytes = match self.table.get_mut(&a) {
                    Some(Handle::Response(r)) if op == 657 => r.header_records(),
                    Some(Handle::Response(r)) => r.final_url().as_bytes().to_vec(),
                    Some(Handle::Stream(s, _)) if op == 657 => s.header_records(),
                    Some(Handle::Stream(s, _)) => s.final_url().as_bytes().to_vec(),
                    _ => return Ok(BAD_HANDLE),
                };
                put(bank, out, &bytes)
            }
            658 => {
                let out = range(bank, b, c)?;
                match self.table.get_mut(&a) {
                    Some(Handle::Response(r)) => r.read_into(&mut bank[out]),
                    Some(Handle::Stream(s, _)) => s.read_into(&mut bank[out]),
                    _ => BAD_HANDLE,
                }
            }
            // Closing an answer that is still arriving cancels it.
            659 => self.table.remove(&a).map_or(BAD_HANDLE, |_| 0),
            662 => match self.table.get_mut(&a) {
                Some(Handle::Response(r)) => length(Some(r.body_length())),
                Some(Handle::Stream(s, _)) => length(s.length()),
                _ => BAD_HANDLE,
            },
            663 => {
                if [b, c, d] != [0; 3] {
                    return Ok(INVALID);
                }
                match self.table.get(&a) {
                    Some(Handle::Request(_)) => 1,
                    Some(_) => 2,
                    None => BAD_HANDLE,
                }
            }
            677 => {
                let stream = request!().start();
                self.insert(Handle::Stream(Box::new(stream), None))
            }
            678 => match self.table.get_mut(&a) {
                Some(Handle::Response(_)) => 2,
                Some(Handle::Stream(_, Some(_))) => 2,
                Some(Handle::Stream(s, None)) => s.wait(b),
                _ => BAD_HANDLE,
            },
            666 => {
                let r = request!();
                match (b, usize::try_from(c)) {
                    (1, _) => r.cross_origin(),
                    (2, _) => r.system_roots(),
                    (3, Ok(0)) => r.limit(usize::MAX),
                    (3, Ok(bytes)) => r.limit(bytes),
                    (4, _) => r.compressed(),
                    _ => INVALID,
                }
            }
            664 | 665 | 668 | 669 | 671 => {
                let words = range(bank, b, c)?;
                let words = valid!(text(bank, words));
                let r = request!();
                match op {
                    664 | 668 => r.body_file(Path::new(words)),
                    665 => {
                        let Ok(limit) = u64::try_from(d) else {
                            return Ok(INVALID);
                        };
                        let response = r.send_to_file(Path::new(words), limit);
                        self.answer(response)
                    }
                    671 => r.proxy(words),
                    _ => {
                        let response = r.download(Path::new(words), |_, _| true);
                        self.answer(response)
                    }
                }
            }
            670 => {
                let name = range(bank, b, c)?;
                // Occurrence, output offset, output size.
                let words = range(bank, d, 24)?;
                let mut word = [0i64; 3];
                for (slot, bytes) in word.iter_mut().zip(bank[words].as_chunks::<8>().0) {
                    *slot = i64::from_le_bytes(*bytes);
                }
                let out = range(bank, word[1], word[2])?;
                let name = valid!(text(bank, name));
                let nth = valid!(usize::try_from(word[0]).map_err(|_| INVALID));
                let value = match self.table.get_mut(&a) {
                    Some(Handle::Response(r)) => r.header_bytes(name, nth).map(<[u8]>::to_vec),
                    Some(Handle::Stream(s, _)) => s.header_bytes(name, nth).map(<[u8]>::to_vec),
                    _ => return Ok(BAD_HANDLE),
                };
                match value {
                    Some(value) => put(bank, out, &value),
                    None => NO_HEADER,
                }
            }
            672 => {
                request!().connect_ahead();
                0
            }
            675 => {
                let [name, file, kind, data] = ranges(bank, b)?;
                let r = request!();
                let (name, file) = (valid!(text(bank, name)), valid!(text(bank, file)));
                r.part(name, file, valid!(text(bank, kind)), &bank[data])
            }
            676 => {
                let out = range(bank, b, c)?;
                let Some(Handle::Stream(s, kept)) = self.table.get_mut(&a) else {
                    return Ok(BAD_HANDLE);
                };
                match kept.take().or_else(|| s.next_line()) {
                    Some(line) if line.len() > out.len() => {
                        *kept = Some(line);
                        TOO_SMALL
                    }
                    Some(line) => put(bank, out, line.as_bytes()),
                    // The end, or why there is no more.
                    None => match s.status() {
                        failed if failed < 0 => failed,
                        _ => NO_HEADER,
                    },
                }
            }
            _ => return Err(format!("unknown HTTP operation {op}")),
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{TIMEOUT, TLS_ERROR};
    use super::*;
    use mikasa_http::REDIRECT_ERROR;
    use std::sync::Arc;
    use std::time::Duration;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        thread,
        time::Instant,
    };
    struct Harness {
        state: HttpState,
        bank: Vec<u8>,
    }
    impl Harness {
        fn new() -> Self {
            Self {
                state: HttpState::default(),
                bank: vec![0; 8192],
            }
        }
        fn op(&mut self, op: i64, a: i64, b: i64, c: i64, d: i64) -> i64 {
            self.state.invoke(op, [a, b, c, d], &mut self.bank).unwrap()
        }
        fn request(&mut self, method: &str, url: &str) -> i64 {
            self.bank[..method.len()].copy_from_slice(method.as_bytes());
            self.bank[128..128 + url.len()].copy_from_slice(url.as_bytes());
            self.op(650, 0, method.len() as i64, 128, url.len() as i64)
        }
        fn header(&mut self, h: i64, name: &str, value: &[u8]) -> i64 {
            self.bank[..name.len()].copy_from_slice(name.as_bytes());
            self.bank[512..512 + value.len()].copy_from_slice(value);
            self.bank[1024..1032].copy_from_slice(&512i64.to_le_bytes());
            self.bank[1032..1040].copy_from_slice(&(value.len() as i64).to_le_bytes());
            self.op(651, h, 0, name.len() as i64, 1024)
        }
    }
    fn listen() -> (TcpListener, String) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        (l, url)
    }
    fn incoming(l: &TcpListener) -> TcpStream {
        let s = super::super::accept(l, Some(Instant::now() + Duration::from_secs(5))).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
        s
    }
    fn request(stream: &mut impl Read) -> (String, Vec<u8>) {
        let mut headers = Vec::new();
        let mut byte = [0];
        while !headers.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            headers.push(byte[0]);
            assert!(headers.len() < 65536);
        }
        let headers = String::from_utf8(headers).unwrap();
        let len = headers
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap_or(0);
        let mut body = vec![0; len];
        stream.read_exact(&mut body).unwrap();
        (headers, body)
    }
    #[test]
    fn checked_send_buffers_validates_and_releases_without_a_handle() {
        let (l, url) = listen();
        let worker = thread::spawn(move || {
            let mut socket = incoming(&l);
            for _ in 0..3 {
                request(&mut socket);
                socket
                    .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 3\r\n\r\na\0b")
                    .unwrap();
            }
        });
        let mut h = Harness::new();
        let q = h.request("GET", &url);
        assert_eq!(h.op(679, q, 99, 0, 0), INVALID);
        assert_eq!(h.op(679, q, 600, 0, 0), INVALID);
        assert_eq!(h.op(679, q, 201, 0, 0), 3);
        assert_eq!(h.op(679, q, 200, 0, 0), mikasa_http::HTTP_ERROR);
        assert_eq!(h.state.table.len(), 1);
        assert_eq!(h.op(666, q, 3, 2, 0), 0);
        assert_eq!(h.op(679, q, 201, 0, 0), TOO_SMALL);
        assert_eq!(h.op(659, q, 0, 0, 0), 0);
        assert_eq!(h.op(679, q, 201, 0, 0), BAD_HANDLE);
        worker.join().unwrap();
    }

    #[test]
    fn files_travel_whole_in_both_directions() {
        // Larger than what a request or a response may hold in memory.
        let big: Vec<u8> = (0..8 * 1024 * 1024 + 70_001)
            .map(|i| (i % 253) as u8)
            .collect();
        let dir = std::env::temp_dir().join(format!("mika-http-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, &big).unwrap();
        let (l, url) = listen();
        let sent = big.clone();
        let worker = thread::spawn(move || {
            for status in ["200 OK", "200 OK", "404 Not Found"] {
                let mut s = incoming(&l);
                let (header, body) = request(&mut s);
                assert!(header.starts_with("POST /up HTTP/1.1"));
                assert!(body == sent);
                let body: &[u8] = if status.starts_with("404") {
                    b"gone"
                } else {
                    &sent
                };
                write!(
                    s,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                let _ = s.write_all(body);
            }
        });
        let mut h = Harness::new();
        let q = h.request("POST", &format!("{url}/up"));
        let put = |h: &mut Harness, p: &std::path::Path| {
            let p = p.to_str().unwrap().as_bytes().to_vec();
            h.bank[..p.len()].copy_from_slice(&p);
            p.len() as i64
        };
        let n = put(&mut h, &dir.join("missing"));
        assert!(h.op(664, q, 0, n, 0) < 0);
        let n = put(&mut h, &from);
        assert_eq!(h.op(664, q, 0, n, 0), 0);
        let n = put(&mut h, &to);
        let r = h.op(665, q, 0, n, 1 << 30);
        assert!(r > 0, "send {r}");
        assert_eq!(h.op(656, r, 0, 0, 0), 200);
        assert_eq!(h.op(662, r, 0, 0, 0), big.len() as i64);
        assert_eq!(h.op(658, r, 0, 16, 0), 0);
        assert!(std::fs::read(&to).unwrap() == big);
        // Too large for the caller, or not a success: the target stays as it was.
        std::fs::write(&to, b"old").unwrap();
        let n = put(&mut h, &to);
        assert_eq!(h.op(665, q, 0, n, 1000), TOO_SMALL);
        let r = h.op(665, q, 0, n, 1 << 30);
        assert_eq!(h.op(656, r, 0, 0, 0), 404);
        assert_eq!(h.op(658, r, 0, 16, 0), 4);
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
        worker.join().unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn real_http_binary_request_response_headers_and_status() {
        let (l, url) = listen();
        let worker = thread::spawn(move || {
            let mut s = incoming(&l);
            let (header, body) = request(&mut s);
            assert!(header.starts_with("POST /binary HTTP/1.1"));
            assert!(header.to_ascii_lowercase().contains("x-test: hello"));
            assert_eq!(body, [0, 255, 128, 1]);
            s.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 4\r\nX-Result: one\r\nX-Result: two\r\nConnection: close\r\n\r\n\x01\x80\xff\x00").unwrap();
        });
        let mut h = Harness::new();
        let q = h.request("POST", &format!("{url}/binary"));
        assert!(q > 0);
        assert_eq!(h.op(663, q, 0, 0, 0), 1);
        assert_eq!(h.header(q, "X-Test", b"hello"), 0);
        assert_eq!(h.header(q, "Content-Length", b"999"), INVALID);
        assert_eq!(h.header(q, "X-Bad", b"a\r\nb"), INVALID);
        h.bank[..4].copy_from_slice(&[0, 255, 128, 1]);
        assert_eq!(h.op(652, q, 0, 4, 0), 0);
        let r = h.op(655, q, 0, 0, 0);
        assert!(r > 0, "send {r}");
        assert_eq!(h.op(663, r, 0, 0, 0), 2);
        assert_eq!(h.op(663, q, 0, 0, 0), 1);
        assert_eq!(h.op(656, r, 0, 0, 0), 201);
        assert_eq!(h.op(662, r, 0, 0, 0), 4);
        assert_eq!(h.op(657, r, 0, 1, 0), TOO_SMALL);
        let n = h.op(657, r, 0, 8192, 0);
        assert!(n > 0);
        let mut data = &h.bank[..n as usize];
        let mut values = Vec::new();
        while !data.is_empty() {
            let a = u16::from_le_bytes(data[..2].try_into().unwrap()) as usize;
            let b = u32::from_le_bytes(data[2..6].try_into().unwrap()) as usize;
            if &data[6..6 + a] == b"x-result" {
                values.push(data[6 + a..6 + a + b].to_vec());
            }
            data = &data[6 + a + b..];
        }
        assert_eq!(values, [b"one".to_vec(), b"two".to_vec()]);
        assert_eq!(h.op(658, r, 0, 2, 0), 2);
        assert_eq!(h.op(658, r, 2, 2, 0), 2);
        assert_eq!(h.op(658, r, 4, 2, 0), 0);
        assert_eq!(&h.bank[..4], &[1, 128, 255, 0]);
        assert_eq!(h.op(659, r, 0, 0, 0), 0);
        assert_eq!(h.op(659, r, 0, 0, 0), BAD_HANDLE);
        assert_eq!(h.op(663, r, 0, 0, 0), BAD_HANDLE);
        assert_eq!(h.op(663, q, 0, 0, 0), 1);
        assert_eq!(h.op(659, q, 0, 0, 0), 0);
        assert_eq!(h.op(663, q, 0, 0, 0), BAD_HANDLE);
        worker.join().unwrap();
    }
    #[test]
    fn redirects_only_same_origin_and_bounded() {
        let (l, url) = listen();
        let worker = thread::spawn(move || {
            for from in ["/start", "/middle"] {
                let mut s = incoming(&l);
                assert!(request(&mut s).0.starts_with(&format!("GET {from} ")));
                let to = if from == "/start" {
                    "/middle"
                } else {
                    "/final"
                };
                write!(s,"HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            }
            let mut s = incoming(&l);
            assert!(request(&mut s).0.starts_with("GET /final "));
            s.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno",
            )
            .unwrap();
        });
        let mut h = Harness::new();
        let q = h.request("GET", &format!("{url}/start"));
        assert_eq!(h.op(654, q, 2, 0, 0), 0);
        let r = h.op(655, q, 0, 0, 0);
        assert!(r > 0, "send {r}");
        assert_eq!(h.op(663, r, 0, 0, 0), 2);
        assert_eq!(h.op(663, q, 0, 0, 0), 1);
        assert_eq!(h.op(656, r, 0, 0, 0), 404);
        let n = h.op(661, r, 0, 1024, 0);
        assert_eq!(&h.bank[..n as usize], format!("{url}/final").as_bytes());
        worker.join().unwrap();

        let (l, url) = listen();
        let worker = thread::spawn(move || {
            let mut s = incoming(&l);
            request(&mut s);
            s.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let q = h.request("GET", &url);
        assert_eq!(h.op(654, q, 1, 0, 0), 0);
        assert_eq!(h.op(655, q, 0, 0, 0), REDIRECT_ERROR);
        worker.join().unwrap();

        let (l, url) = listen();
        let worker = thread::spawn(move || {
            for _ in 0..2 {
                let mut s = incoming(&l);
                request(&mut s);
                s.write_all(b"HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            }
        });
        let q = h.request("GET", &url);
        assert_eq!(h.op(654, q, 1, 0, 0), 0);
        assert_eq!(h.op(655, q, 0, 0, 0), REDIRECT_ERROR);
        worker.join().unwrap();
    }
    #[test]
    fn deadline_body_limit_and_invalid_url() {
        let (l, url) = listen();
        let worker = thread::spawn(move || {
            let mut s = incoming(&l);
            request(&mut s);
            thread::sleep(Duration::from_millis(150));
        });
        let mut h = Harness::new();
        let q = h.request("GET", &url);
        assert_eq!(h.op(653, q, 30, 0, 0), 0);
        assert_eq!(h.op(655, q, 0, 0, 0), TIMEOUT);
        worker.join().unwrap();
        let (l, url) = listen();
        let worker = thread::spawn(move || {
            let mut s = incoming(&l);
            request(&mut s);
            s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        });
        let q = h.request("GET", &url);
        assert_eq!(h.op(666, q, 3, 8 << 20, 0), 0);
        assert_eq!(h.op(655, q, 0, 0, 0), TOO_SMALL);
        worker.join().unwrap();
        assert_eq!(h.request("GET", "file:///etc/passwd"), INVALID);
        assert_eq!(h.request("GET", "https://user:pass@localhost:443"), INVALID);
        assert!(h.state.invoke(658, [1, 0, -1, 0], &mut h.bank).is_err());
    }
    #[test]
    fn https_verified_ca_and_reject_untrusted() {
        let (l, url) = listen();
        let url = url.replacen("http:", "https:", 1);
        let cert = include_bytes!("test_tls/server.der");
        let key = include_bytes!("test_tls/test-only-key.der");
        let config = super::super::server_config(
            vec![super::super::cert(cert).unwrap()],
            super::super::key(key).unwrap(),
        )
        .unwrap();
        let worker = thread::spawn(move || {
            // First handshake must fail because the client has not installed our test CA.
            let mut raw = incoming(&l);
            let mut conn = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
            assert!(conn.complete_io(&mut raw).is_err());
            let raw = incoming(&l);
            let conn = rustls::ServerConnection::new(config).unwrap();
            let mut s = rustls::StreamOwned::new(conn, raw);
            assert!(request(&mut s).0.starts_with("GET / "));
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nyes")
                .unwrap();
            s.flush().unwrap();
            s.conn.send_close_notify();
            let _ = s.flush();
        });
        let mut h = Harness::new();
        let q = h.request("GET", &url);
        assert_eq!(h.op(655, q, 0, 0, 0), TLS_ERROR);
        let ca = include_bytes!("test_tls/ca.der");
        h.bank[..ca.len()].copy_from_slice(ca);
        assert_eq!(h.op(660, q, 0, ca.len() as i64, 0), 0);
        let r = h.op(655, q, 0, 0, 0);
        assert!(r > 0, "https send {r}");
        assert_eq!(h.op(656, r, 0, 0, 0), 200);
        assert_eq!(h.op(658, r, 0, 8, 0), 3);
        assert_eq!(&h.bank[..3], b"yes");
        worker.join().unwrap();
    }
    #[test]
    fn streams_lines_waits_and_large_uploads() {
        let (l, url) = listen();
        let worker = thread::spawn(move || {
            let mut s = incoming(&l);
            assert_eq!(request(&mut s).1.len(), 3 << 20);
            s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                .unwrap();
            for line in ["one\r\n", "\n", "long line\n"] {
                thread::sleep(Duration::from_millis(40));
                write!(s, "{:x}\r\n{line}\r\n", line.len()).unwrap();
            }
            s.write_all(b"0\r\n\r\n").unwrap();
            // The same connection serves the next request.
            assert!(request(&mut s).0.starts_with("GET /next?q=a+b "));
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
        });
        let mut h = Harness::new();
        h.bank = vec![1; 1 << 20];
        let q = h.request("POST", &url);
        for _ in 0..3 {
            assert_eq!(h.op(667, q, 0, 1 << 20, 0), 0);
        }
        let r = h.op(677, q, 0, 0, 0);
        assert!(r > 0);
        assert_eq!(h.op(663, r, 0, 0, 0), 2);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let ready = h.op(678, r, 1000, 0, 0);
            if ready == 2 {
                break;
            }
            assert!(ready >= 0 && Instant::now() < deadline, "wait: {ready}");
        }
        assert_eq!(h.op(656, r, 0, 0, 0), 200);
        assert_eq!(h.op(662, r, 0, 0, 0), NO_HEADER);
        assert_eq!(h.op(676, r, 0, 64, 0), 3);
        assert_eq!(&h.bank[..3], b"one");
        assert_eq!(h.op(676, r, 0, 64, 0), 0);
        assert_eq!(h.op(676, r, 0, 4, 0), TOO_SMALL);
        assert_eq!(h.op(676, r, 0, 64, 0), 9);
        assert_eq!(&h.bank[..9], b"long line");
        assert_eq!(h.op(676, r, 0, 64, 0), NO_HEADER);
        assert_eq!(h.op(659, r, 0, 0, 0), 0);
        // EOF signals the end of the body, not completion of Hyper's async
        // pool check-in. Allow that task to run even on a busy CI worker.
        // The peer still accepts exactly one socket for both requests.
        thread::sleep(Duration::from_millis(100));
        let q = h.request("GET", &format!("{url}/next"));
        h.bank[0] = b'q';
        h.bank[1..4].copy_from_slice(b"a b");
        h.bank[1024..1032].copy_from_slice(&1i64.to_le_bytes());
        h.bank[1032..1040].copy_from_slice(&3i64.to_le_bytes());
        assert_eq!(h.op(673, q, 0, 1, 1024), 0);
        let r = h.op(655, q, 0, 0, 0);
        assert!(r > 0, "follow-up GET failed: {r}");
        assert_eq!(h.op(658, r, 0, 8, 0), 2);
        assert_eq!(&h.bank[..2], b"ok");
        worker.join().unwrap();
    }
}
