use super::{
    cert, err, put, range, BAD_HANDLE, FAIL, INVALID, LIMIT, TIMEOUT, TLS_ERROR, TOO_SMALL,
};
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue},
    Method, Url,
};
use rustls::RootCertStore;
use std::{
    collections::BTreeMap,
    io::{Read as _, Write as _},
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

const HTTP_ERROR: i64 = -13;
const REDIRECT_ERROR: i64 = -14;
const MAX_HANDLES: usize = 32;
const MAX_REQUEST_BODY: usize = 1024 * 1024;
const MAX_RESPONSE_BODY: usize = 8 * 1024 * 1024;
const MAX_TOTAL_BODY: usize = 32 * 1024 * 1024;
const MAX_HEADERS: usize = 64;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_URL: usize = 4096;

struct Request {
    method: Method,
    url: Url,
    headers: HeaderMap,
    body: Vec<u8>,
    /// Sent instead of `body`, read while it goes out.
    file: Option<PathBuf>,
    roots: RootCertStore,
    timeout: Duration,
    redirects: usize,
}
struct Response {
    status: u16,
    headers: Vec<u8>,
    body: Vec<u8>,
    cursor: usize,
    url: String,
    /// Bytes that went to a file instead of `body`.
    saved: usize,
}
/// A file as a request body: read a piece at a time, so its size does not matter.
struct FileBody {
    file: std::fs::File,
    left: u64,
}
impl http_body::Body for FileBody {
    type Data = bytes::Bytes;
    type Error = std::io::Error;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<bytes::Bytes>, std::io::Error>>> {
        if self.left == 0 {
            return Poll::Ready(None);
        }
        let mut piece = vec![0; self.left.min(256 * 1024) as usize];
        Poll::Ready(Some(self.file.read_exact(&mut piece).map(|()| {
            self.left -= piece.len() as u64;
            http_body::Frame::data(piece.into())
        })))
    }
    fn is_end_stream(&self) -> bool {
        self.left == 0
    }
    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::with_exact(self.left)
    }
}
/// Where a successful response goes when it does not stay in memory.
struct Target<'a> {
    path: &'a std::path::Path,
    limit: u64,
}
enum Handle {
    Request(Box<Request>),
    Response(Response),
}
#[derive(Default)]
pub(super) struct HttpState {
    table: BTreeMap<i64, Handle>,
    next: i64,
}
fn valid_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.as_str().len() <= MAX_URL
        && url.port_or_known_default().is_some_and(|p| p != 0)
}
fn nested_error(e: &(dyn std::error::Error + 'static), depth: usize) -> Option<i64> {
    if depth == 0 {
        return None;
    }
    if e.downcast_ref::<rustls::Error>().is_some() {
        return Some(TLS_ERROR);
    }
    if let Some(io) = e.downcast_ref::<std::io::Error>() {
        // Error::source may skip the inner custom error itself. Inspect
        // get_ref too so rustls invalid-certificate errors are preserved.
        if let Some(inner) = io.get_ref() {
            if let Some(status) = nested_error(inner, depth - 1) {
                return Some(status);
            }
        }
        let status = err(io);
        if status != FAIL {
            return Some(status);
        }
    }
    e.source()
        .and_then(|source| nested_error(source, depth - 1))
}
fn reqwest_error(error: reqwest::Error) -> i64 {
    if error.is_timeout() {
        return TIMEOUT;
    }
    if error.is_redirect() {
        return REDIRECT_ERROR;
    }
    if let Some(status) = nested_error(&error, 16) {
        return status;
    }
    if error.is_builder() {
        INVALID
    } else {
        HTTP_ERROR
    }
}
fn serialize_headers(headers: &HeaderMap) -> Result<Vec<u8>, i64> {
    let mut out = Vec::new();
    for (name, value) in headers {
        let name = name.as_str().as_bytes();
        let value = value.as_bytes();
        let n = u16::try_from(name.len()).map_err(|_| TOO_SMALL)?;
        let v = u32::try_from(value.len()).map_err(|_| TOO_SMALL)?;
        if out
            .len()
            .saturating_add(6)
            .saturating_add(name.len())
            .saturating_add(value.len())
            > MAX_HEADER_BYTES
        {
            return Err(TOO_SMALL);
        }
        out.extend(n.to_le_bytes());
        out.extend(v.to_le_bytes());
        out.extend(name);
        out.extend(value);
    }
    Ok(out)
}
fn allowed_header(name: &HeaderName) -> bool {
    // Let reqwest own framing, destination, proxy and connection behavior.
    !matches!(
        name.as_str(),
        "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "upgrade"
            | "te"
            | "trailer"
            | "keep-alive"
    ) && !name.as_str().starts_with("proxy-")
}
fn send(request: &Request, max_response: usize, target: Option<Target>) -> Result<Response, i64> {
    // Embedders may invoke this synchronous service from an async task.
    // Do not nest a Tokio runtime on that thread (which would panic).
    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .spawn_scoped(scope, || send_internal(request, max_response, target))
                .map_err(|_| FAIL)?
                .join()
                .unwrap_or(Err(FAIL))
        })
    } else {
        send_internal(request, max_response, target)
    }
}
/// Streams the answer into a neighbour of `target`, which takes its name when complete.
async fn save(response: &mut reqwest::Response, target: &Target<'_>) -> Result<usize, i64> {
    if response.content_length().is_some_and(|n| n > target.limit) {
        return Err(TOO_SMALL);
    }
    let mut name = target.path.file_name().ok_or(INVALID)?.to_owned();
    name.push(format!(".{}.part", std::process::id()));
    let part = target.path.with_file_name(name);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&part).map_err(|e| err(&e))?);
    let mut total = 0u64;
    let done = async {
        while let Some(chunk) = response.chunk().await.map_err(reqwest_error)? {
            total += chunk.len() as u64;
            if total > target.limit {
                return Err(TOO_SMALL);
            }
            out.write_all(&chunk).map_err(|e| err(&e))?;
        }
        out.flush().map_err(|e| err(&e))
    }
    .await;
    drop(out);
    let done = done.and_then(|()| std::fs::rename(&part, target.path).map_err(|e| err(&e)));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done.map(|()| total as usize)
}
fn send_internal(
    request: &Request,
    max_response: usize,
    target: Option<Target>,
) -> Result<Response, i64> {
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| TLS_ERROR)?
    .with_root_certificates(request.roots.clone())
    .with_no_client_auth();
    let redirects = request.redirects;
    let origin = request.url.origin();
    let body = match &request.file {
        Some(path) => {
            let file = std::fs::File::open(path).map_err(|e| err(&e))?;
            let left = file.metadata().map_err(|e| err(&e))?.len();
            reqwest::Body::wrap(FileBody { file, left })
        }
        None => request.body.clone().into(),
    };
    let policy = if redirects == 0 {
        reqwest::redirect::Policy::none()
    } else {
        reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > redirects {
                attempt.error("redirect limit exceeded")
            } else if !valid_url(attempt.url()) || attempt.url().origin() != origin {
                // Same-origin only prevents leakage of arbitrary custom credentials.
                attempt.error("cross-origin or invalid redirect")
            } else {
                attempt.follow()
            }
        })
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| FAIL)?;
    runtime.block_on(async {
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .retry(reqwest::retry::never())
            .redirect(policy)
            .timeout(request.timeout)
            .connect_timeout(request.timeout)
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .pool_max_idle_per_host(0)
            .build()
            .map_err(reqwest_error)?;
        let mut response = client
            .request(request.method.clone(), request.url.clone())
            .headers(request.headers.clone())
            .body(body)
            .send()
            .await
            .map_err(reqwest_error)?;
        let status = response.status().as_u16();
        let headers = serialize_headers(response.headers())?;
        let url = response.url().as_str().to_owned();
        if let Some(target) = target.filter(|_| (200..300).contains(&status)) {
            let saved = save(&mut response, &target).await?;
            return Ok(Response {
                status,
                headers,
                body: Vec::new(),
                cursor: 0,
                url,
                saved,
            });
        }
        if response
            .content_length()
            .is_some_and(|len| len > max_response as u64)
        {
            return Err(TOO_SMALL);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(reqwest_error)? {
            if chunk.len() > max_response.saturating_sub(body.len()) {
                return Err(TOO_SMALL);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Response {
            status,
            headers,
            body,
            cursor: 0,
            url,
            saved: 0,
        })
    })
}
impl HttpState {
    fn can_insert(&self) -> bool {
        self.table.len() < MAX_HANDLES && self.next < i64::MAX
    }
    fn insert(&mut self, h: Handle) -> i64 {
        if !self.can_insert() {
            return LIMIT;
        }
        self.next += 1;
        self.table.insert(self.next, h);
        self.next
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
        let result = match op {
            650 => {
                let method = range(bank, a, b)?;
                let url = range(bank, c, d)?;
                if method.is_empty() || method.len() > 32 || url.is_empty() || url.len() > MAX_URL {
                    return Ok(INVALID);
                }
                let method = valid!(Method::from_bytes(&bank[method]).map_err(|_| INVALID));
                let url = valid!(std::str::from_utf8(&bank[url]).map_err(|_| INVALID));
                if url
                    .bytes()
                    .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
                {
                    return Ok(INVALID);
                }
                let url = valid!(Url::parse(url).map_err(|_| INVALID));
                if !valid_url(&url) {
                    return Ok(INVALID);
                }
                self.insert(Handle::Request(Box::new(Request {
                    method,
                    url,
                    headers: HeaderMap::new(),
                    body: Vec::new(),
                    file: None,
                    roots: RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
                    timeout: Duration::from_secs(30),
                    redirects: 0,
                })))
            }
            651 => {
                let name = range(bank, b, c)?;
                let desc = range(bank, d, 16)?;
                let off = i64::from_le_bytes(bank[desc.start..desc.start + 8].try_into().unwrap());
                let len = i64::from_le_bytes(bank[desc.start + 8..desc.end].try_into().unwrap());
                let value = range(bank, off, len)?;
                if name.is_empty() || name.len() > 256 || value.len() > 8192 {
                    return Ok(INVALID);
                }
                let name = valid!(HeaderName::from_bytes(&bank[name]).map_err(|_| INVALID));
                let value = valid!(HeaderValue::from_bytes(&bank[value]).map_err(|_| INVALID));
                if !allowed_header(&name) {
                    return Ok(INVALID);
                }
                match self.table.get_mut(&a) {
                    Some(Handle::Request(r)) => {
                        if r.headers.len() >= MAX_HEADERS {
                            return Ok(LIMIT);
                        }
                        let total: usize = r
                            .headers
                            .iter()
                            .map(|(n, v)| 6 + n.as_str().len() + v.as_bytes().len())
                            .sum();
                        if total + 6 + name.as_str().len() + value.as_bytes().len()
                            > MAX_HEADER_BYTES
                        {
                            return Ok(LIMIT);
                        }
                        r.headers.append(name, value);
                        0
                    }
                    _ => BAD_HANDLE,
                }
            }
            652 => {
                let body = range(bank, b, c)?;
                if body.len() > MAX_REQUEST_BODY {
                    return Ok(TOO_SMALL);
                }
                match self.table.get_mut(&a) {
                    Some(Handle::Request(r)) => {
                        r.body = bank[body].to_vec();
                        r.file = None;
                        0
                    }
                    _ => BAD_HANDLE,
                }
            }
            653 | 654 => {
                match self.table.get_mut(&a) {
                    Some(Handle::Request(r)) if op == 653 => {
                        // HTTP always has a finite whole-request deadline.
                        if !(1..=86_400_000).contains(&b) {
                            return Ok(INVALID);
                        }
                        r.timeout = Duration::from_millis(b as u64);
                        0
                    }
                    Some(Handle::Request(r)) => {
                        if !(0..=10).contains(&b) {
                            return Ok(INVALID);
                        }
                        r.redirects = b as usize;
                        0
                    }
                    _ => BAD_HANDLE,
                }
            }
            664 => {
                let path = range(bank, b, c)?;
                let path = valid!(std::str::from_utf8(&bank[path]).map_err(|_| INVALID));
                if path.is_empty() || path.contains('\0') {
                    return Ok(INVALID);
                }
                let path = PathBuf::from(path);
                if !valid!(std::fs::metadata(&path).map_err(|e| err(&e))).is_file() {
                    return Ok(INVALID);
                }
                match self.table.get_mut(&a) {
                    Some(Handle::Request(r)) => {
                        r.file = Some(path);
                        r.body = Vec::new();
                        0
                    }
                    _ => BAD_HANDLE,
                }
            }
            655 | 665 => {
                let path = if op == 665 {
                    let path = range(bank, b, c)?;
                    let path = valid!(std::str::from_utf8(&bank[path]).map_err(|_| INVALID));
                    if path.is_empty() || path.contains('\0') || d <= 0 {
                        return Ok(INVALID);
                    }
                    Some(PathBuf::from(path))
                } else {
                    None
                };
                let target = path.as_deref().map(|path| Target {
                    path,
                    limit: d as u64,
                });
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let r = match self.table.get(&a) {
                    Some(Handle::Request(r)) => r,
                    _ => return Ok(BAD_HANDLE),
                };
                let allocated: usize = self
                    .table
                    .values()
                    .map(|h| match h {
                        Handle::Response(r) => r.body.len(),
                        _ => 0,
                    })
                    .sum();
                let budget = MAX_RESPONSE_BODY.min(MAX_TOTAL_BODY.saturating_sub(allocated));
                if budget == 0 {
                    return Ok(LIMIT);
                }
                let response = valid!(send(r, budget, target));
                self.insert(Handle::Response(response))
            }
            656 | 662 => match self.table.get(&a) {
                Some(Handle::Response(r)) if op == 656 => i64::from(r.status),
                Some(Handle::Response(r)) => (r.body.len() + r.saved) as i64,
                _ => BAD_HANDLE,
            },
            657 | 658 | 661 => {
                let out = range(bank, b, c)?;
                match self.table.get_mut(&a) {
                    Some(Handle::Response(r)) if op == 657 => put(bank, out, &r.headers),
                    Some(Handle::Response(r)) if op == 661 => put(bank, out, r.url.as_bytes()),
                    Some(Handle::Response(r)) => {
                        let n = out.len().min(r.body.len() - r.cursor);
                        bank[out.start..out.start + n]
                            .copy_from_slice(&r.body[r.cursor..r.cursor + n]);
                        r.cursor += n;
                        n as i64
                    }
                    _ => BAD_HANDLE,
                }
            }
            659 => {
                if self.table.remove(&a).is_some() {
                    0
                } else {
                    BAD_HANDLE
                }
            }
            660 => {
                let bytes = range(bank, b, c)?;
                let certificate = valid!(cert(&bank[bytes]));
                match self.table.get_mut(&a) {
                    Some(Handle::Request(r)) if r.roots.len() < 512 => {
                        r.roots.add(certificate).map(|_| 0).unwrap_or(TLS_ERROR)
                    }
                    Some(Handle::Request(_)) => LIMIT,
                    _ => BAD_HANDLE,
                }
            }
            663 => {
                if [b, c, d] != [0; 3] {
                    return Ok(INVALID);
                }
                match self.table.get(&a) {
                    Some(Handle::Request(_)) => 1,
                    Some(Handle::Response(_)) => 2,
                    None => BAD_HANDLE,
                }
            }
            _ => return Err(format!("unknown HTTP operation {op}")),
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn files_travel_whole_in_both_directions() {
        // Larger than what a request or a response may hold in memory.
        let big: Vec<u8> = (0..MAX_RESPONSE_BODY + 70_001).map(|i| (i % 253) as u8).collect();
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
                let body: &[u8] = if status.starts_with("404") { b"gone" } else { &sent };
                write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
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
}
