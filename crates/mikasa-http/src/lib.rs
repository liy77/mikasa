//! The engine of `@http`.
//!
//! The VM, the JIT and hosted AOT reach it through the native services (operations 650 to 679).
//!
//! Plain synchronous reads use a pool of HTTP/1 drivers. Other requests share an async runtime
//! and connection pools by configuration. Requests that trust different certificates never share a connection.
//! Status codes are the ones of `docs/en/native_services_http.md`: 0 or a count on success, a
//! negative number on failure; a 4xx or 5xx is an answer, not a failure. There is no fixed limit
//! on open requests, bodies or headers; `limit` sets one for an answer that is not trusted.
#![allow(non_snake_case)]

mod direct;
#[cfg(feature = "quic")]
mod quic_client;
/// Without the `quic` feature HTTP/3 is refused; it never falls back to TCP.
#[cfg(not(feature = "quic"))]
mod quic_client {
    use super::*;
    pub(super) type Cache = Arc<Mutex<Option<()>>>;
    impl HttpRequest {
        pub(super) async fn session(&self, _url: &Url) -> Result<(), i64> {
            Err(INVALID)
        }
        pub(super) fn start_h3(
            &self,
            _stream: &mut HttpStream,
            _tx: std::sync::mpsc::Sender<Part>,
            _stall: Option<Duration>,
        ) -> Result<(), i64> {
            Err(INVALID)
        }
        pub(super) async fn run_h3(
            &self,
            _output: Option<(&std::sync::mpsc::Sender<Part>, &AtomicUsize)>,
            _stall: Option<Duration>,
        ) -> Result<HttpResponse, i64> {
            Err(INVALID)
        }
    }
}
pub mod secure;

use bytes::Bytes;
use http_body::{Frame, SizeHint};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Method, Url};
use rustls::pki_types::CertificateDer;
use rustls::RootCertStore;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

pub const FAIL: i64 = -1;
pub const CLOSED: i64 = -2;
pub const INVALID: i64 = -3;
pub const TIMEOUT: i64 = -4;
pub const TOO_LARGE: i64 = -6;
pub const REFUSED: i64 = -7;
pub const ADDRESS: i64 = -8;
pub const DISCONNECTED: i64 = -9;
pub const DENIED: i64 = -10;
pub const TLS_ERROR: i64 = -12;
pub const HTTP_ERROR: i64 = -13;
pub const REDIRECT_ERROR: i64 = -14;
pub const NO_HEADER: i64 = -15;
/// `cancel` was set, or the reader asked to stop.
pub const CANCELLED: i64 = -16;

/// Servers and load balancers commonly close an unused connection after a minute.
const IDLE: Duration = Duration::from_secs(55);
const CONNECT: Duration = Duration::from_secs(15);
/// A download that brings nothing for so long has stalled.
const STALL: Duration = Duration::from_secs(60);
/// Bytes that may wait for a slow reader before the network is paused.
const AHEAD: usize = 4 * 1024 * 1024;
/// Different trust, proxy or redirect settings that keep their connections.
const MAX_CLIENTS: usize = 64;

pub fn io_status(e: &std::io::Error) -> i64 {
    use std::io::ErrorKind::*;
    match e.kind() {
        TimedOut | WouldBlock => TIMEOUT,
        ConnectionRefused => REFUSED,
        AddrInUse | AddrNotAvailable => ADDRESS,
        ConnectionReset | ConnectionAborted | NotConnected | BrokenPipe => DISCONNECTED,
        PermissionDenied => DENIED,
        InvalidInput => INVALID,
        InvalidData | UnexpectedEof => TLS_ERROR,
        _ => FAIL,
    }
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
        let status = io_status(io);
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

fn valid_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.port_or_known_default().is_some_and(|p| p != 0)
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

fn runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("mikasa-http")
                .enable_all()
                .build()
                .ok()
        })
        .as_ref()
}

/// What a connection depends on. Requests that differ here get separate pools.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
struct Setup {
    protocol: i64,
    roots: Vec<Vec<u8>>,
    system: bool,
    redirects: usize,
    cross: bool,
    /// None: no proxy. Empty: the one of the system or of the environment.
    proxy: Option<String>,
    gzip: bool,
}

fn tls_config(setup: &Setup) -> Result<rustls::ClientConfig, i64> {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if setup.system {
        let found = rustls_native_certs::load_native_certs();
        roots.add_parsable_certificates(found.certs);
    }
    for root in &setup.roots {
        roots
            .add(CertificateDer::from(root.clone()))
            .map_err(|_| TLS_ERROR)?;
    }
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| TLS_ERROR)?
    .with_root_certificates(roots)
    .with_no_client_auth();
    tls.alpn_protocols = match setup.protocol {
        1 => vec![b"http/1.1".to_vec()],
        2 => vec![b"h2".to_vec()],
        _ => vec![b"h2".to_vec(), b"http/1.1".to_vec()],
    };
    Ok(tls)
}
fn build_client(setup: &Setup) -> Result<Client, i64> {
    let tls = tls_config(setup)?;
    let (redirects, cross) = (setup.redirects, setup.cross);
    let policy = if redirects == 0 {
        reqwest::redirect::Policy::none()
    } else {
        reqwest::redirect::Policy::custom(move |attempt| {
            // Same-origin prevents leakage of arbitrary custom credentials.
            let same = attempt
                .previous()
                .first()
                .is_some_and(|first| first.origin() == attempt.url().origin());
            if attempt.previous().len() > redirects {
                attempt.error("redirect limit exceeded")
            } else if !valid_url(attempt.url()) || !(same || cross) {
                attempt.error("cross-origin or invalid redirect")
            } else {
                attempt.follow()
            }
        })
    };
    let builder = Client::builder()
        .tls_backend_preconfigured(tls)
        .retry(reqwest::retry::never())
        .redirect(policy)
        .connect_timeout(CONNECT)
        .gzip(setup.gzip)
        .tcp_nodelay(true)
        .http2_adaptive_window(true)
        .pool_idle_timeout(IDLE)
        .pool_max_idle_per_host(32);
    let builder = match setup.protocol {
        1 => builder.http1_only(),
        2 => builder.http2_prior_knowledge(),
        _ => builder,
    };
    match setup.proxy.as_deref() {
        None => builder.no_proxy(),
        Some("") => builder,
        Some(url) => builder.proxy(reqwest::Proxy::all(url).map_err(reqwest_error)?),
    }
    .build()
    .map_err(reqwest_error)
}

fn client(setup: &Setup) -> Result<Client, i64> {
    static CLIENTS: OnceLock<Mutex<HashMap<Setup, Client>>> = OnceLock::new();
    let clients = CLIENTS.get_or_init(Default::default);
    let mut clients = clients.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(client) = clients.get(setup) {
        return Ok(client.clone());
    }
    let client = build_client(setup)?;
    if clients.len() >= MAX_CLIENTS {
        clients.clear();
    }
    clients.insert(setup.clone(), client.clone());
    Ok(client)
}

#[derive(Clone)]
enum Payload {
    Bytes(Bytes),
    File(PathBuf),
}

/// A file sent piece by piece, so its size does not matter.
struct FileBody {
    file: std::fs::File,
    left: u64,
}

impl http_body::Body for FileBody {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        if self.left == 0 {
            return Poll::Ready(None);
        }
        let mut room = vec![0; self.left.min(256 * 1024) as usize];
        Poll::Ready(Some(match self.file.read(&mut room) {
            Ok(0) => Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                room.truncate(n);
                self.left -= n as u64;
                Ok(Frame::data(room.into()))
            }
            Err(e) => Err(e),
        }))
    }

    fn is_end_stream(&self) -> bool {
        self.left == 0
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.left)
    }
}

/// How the fields added so far are written in the body.
#[derive(Clone, PartialEq, Eq)]
enum Fields {
    None,
    Form,
    /// The boundary between the parts.
    Parts(String),
}

/// A request that can be sent any number of times. Setters return 0 or a negative status.
#[derive(Clone)]
pub struct HttpRequest {
    state: i64,
    method: Method,
    url: Option<Url>,
    direct_uri: OnceLock<hyper::Uri>,
    quic: quic_client::Cache,
    headers: HeaderMap,
    body: Payload,
    fields: Fields,
    setup: Setup,
    timeout: Option<Duration>,
    limit: usize,
}

impl std::fmt::Debug for HttpRequest {
    /// Addresses and headers can hold keys, so they are left out.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

impl HttpRequest {
    pub fn create(method: &str, url: &str) -> Self {
        let method = Method::from_bytes(method.as_bytes())
            .ok()
            .filter(|_| !method.is_empty());
        let url = Some(url)
            .filter(|u| {
                !u.bytes()
                    .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
            })
            .and_then(|u| Url::parse(u).ok())
            .filter(valid_url);
        Self {
            state: if method.is_some() && url.is_some() {
                0
            } else {
                INVALID
            },
            method: method.unwrap_or_default(),
            url,
            direct_uri: OnceLock::new(),
            quic: Default::default(),
            headers: HeaderMap::new(),
            body: Payload::Bytes(Bytes::new()),
            fields: Fields::None,
            setup: Setup::default(),
            timeout: Some(Duration::from_secs(30)),
            limit: usize::MAX,
        }
    }

    pub fn head(url: &str) -> Self {
        Self::create("HEAD", url)
    }
    pub fn put(url: &str) -> Self {
        Self::create("PUT", url)
    }
    pub fn patch(url: &str) -> Self {
        Self::create("PATCH", url)
    }
    pub fn delete(url: &str) -> Self {
        Self::create("DELETE", url)
    }
    pub fn options(url: &str) -> Self {
        Self::create("OPTIONS", url)
    }
    pub fn trace(url: &str) -> Self {
        Self::create("TRACE", url)
    }
    pub fn connect(url: &str) -> Self {
        Self::create("CONNECT", url)
    }
    pub fn query_request(url: &str) -> Self {
        Self::create("QUERY", url)
    }
    /// Select automatic negotiation (0), HTTP/1.1 (1), HTTP/2 (2) or HTTP/3 (3).
    pub fn protocol(&mut self, version: i64) -> i64 {
        if !(0..=3).contains(&version)
            || (version == 3 && self.url.as_ref().is_none_or(|u| u.scheme() != "https"))
        {
            return INVALID;
        }
        #[cfg(not(feature = "quic"))]
        if version == 3 {
            return INVALID;
        }
        self.setup.protocol = version;
        0
    }
    pub fn get(url: &str) -> Self {
        Self::create("GET", url)
    }

    pub fn post(url: &str) -> Self {
        Self::create("POST", url)
    }

    /// Changes where it goes and how, and keeps the headers, the body and the settings.
    pub fn address(&mut self, method: &str, url: &str) -> i64 {
        let fresh = Self::create(method, url);
        self.state = fresh.state;
        self.method = fresh.method;
        self.direct_uri.take();
        self.url = fresh.url;
        self.state
    }

    pub fn status(&self) -> i64 {
        self.state
    }

    pub fn valid(&self) -> bool {
        self.state == 0
    }

    pub fn header(&mut self, name: &str, value: &str) -> i64 {
        self.header_bytes(name.as_bytes(), value.as_bytes())
    }

    pub fn header_bytes(&mut self, name: &[u8], value: &[u8]) -> i64 {
        if self.state != 0 {
            return self.state;
        }
        let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name), HeaderValue::from_bytes(value))
        else {
            return INVALID;
        };
        if !allowed_header(&name) {
            return INVALID;
        }
        self.headers.append(name, value);
        0
    }

    /// `Authorization: Bearer key`.
    pub fn bearer(&mut self, key: &str) -> i64 {
        self.header("Authorization", &format!("Bearer {key}"))
    }

    /// Adds `name=value` to the address, encoded.
    pub fn query(&mut self, name: &str, value: &str) -> i64 {
        if let Some(url) = &mut self.url {
            self.direct_uri.take();
            url.query_pairs_mut().append_pair(name, value);
        }
        self.state
    }

    /// Replaces the body.
    pub fn body(&mut self, data: &[u8]) -> i64 {
        self.body_bytes(Bytes::copy_from_slice(data))
    }

    /// Replaces the body without copying it.
    pub fn body_bytes(&mut self, data: impl Into<Bytes>) -> i64 {
        if self.state == 0 {
            self.body = Payload::Bytes(data.into());
            self.fields = Fields::None;
        }
        self.state
    }

    pub fn body_text(&mut self, text: &str) -> i64 {
        self.body(text.as_bytes())
    }

    /// Replaces the body and says that it is JSON.
    pub fn json(&mut self, text: impl Into<Bytes>) -> i64 {
        self.content_type("application/json");
        self.body_bytes(text)
    }

    /// Adds to the end of the body.
    pub fn append_body(&mut self, data: &[u8]) -> i64 {
        if self.state != 0 {
            return self.state;
        }
        let Payload::Bytes(old) = &mut self.body else {
            return INVALID;
        };
        // The bytes belong to this request alone unless it was cloned or is being sent.
        let mut whole = std::mem::take(old)
            .try_into_mut()
            .unwrap_or_else(|shared| bytes::BytesMut::from(&shared[..]));
        whole.extend_from_slice(data);
        *old = whole.freeze();
        0
    }

    /// Sends a file as the body. It is read while it is sent.
    pub fn body_file(&mut self, path: &Path) -> i64 {
        if self.state != 0 {
            return self.state;
        }
        if let Err(e) = std::fs::File::open(path) {
            return io_status(&e);
        }
        self.body = Payload::File(path.to_owned());
        self.fields = Fields::None;
        0
    }

    fn content_type(&mut self, kind: &str) {
        if let Ok(kind) = HeaderValue::from_str(kind) {
            self.headers.insert(reqwest::header::CONTENT_TYPE, kind);
        }
    }

    /// Adds a field of an HTML form (`application/x-www-form-urlencoded`).
    pub fn form_field(&mut self, name: &str, value: &str) -> i64 {
        if self.state != 0 {
            return self.state;
        }
        let first = self.fields != Fields::Form;
        if first {
            self.body_bytes(Bytes::new());
            self.fields = Fields::Form;
            self.content_type("application/x-www-form-urlencoded");
        }
        let mut pair = String::from(if first { "" } else { "&" });
        for (i, text) in [name, value].iter().enumerate() {
            if i == 1 {
                pair.push('=');
            }
            for b in text.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                        pair.push(b as char)
                    }
                    b' ' => pair.push('+'),
                    _ => pair.push_str(&format!("%{b:02X}")),
                }
            }
        }
        self.append_body(pair.as_bytes())
    }

    /// Adds a part of a `multipart/form-data` body. `file` is its file name and `kind` its media
    /// type; both may be empty.
    pub fn part(&mut self, name: &str, file: &str, kind: &str, data: &[u8]) -> i64 {
        if self.state != 0 {
            return self.state;
        }
        if kind.contains(['\r', '\n']) {
            return INVALID;
        }
        let boundary = match &self.fields {
            Fields::Parts(boundary) => boundary.clone(),
            _ => {
                use std::hash::{BuildHasher, Hasher};
                let seed = std::collections::hash_map::RandomState::new();
                let word = |n: u8| {
                    let mut h = seed.build_hasher();
                    h.write_u8(n);
                    h.finish()
                };
                let boundary = format!("mikasa-{:016x}{:016x}", word(1), word(2));
                self.body_bytes(Bytes::new());
                self.content_type(&format!("multipart/form-data; boundary={boundary}"));
                boundary
            }
        };
        let quoted = |s: &str| {
            s.replace('"', "%22")
                .replace('\r', "%0D")
                .replace('\n', "%0A")
        };
        let mut head = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"",
            quoted(name)
        );
        if !file.is_empty() {
            head += &format!("; filename=\"{}\"", quoted(file));
        }
        if !kind.is_empty() {
            head += &format!("\r\nContent-Type: {kind}");
        }
        head += "\r\n\r\n";
        self.append_body(head.as_bytes());
        self.append_body(data);
        self.fields = Fields::Parts(boundary);
        self.append_body(b"\r\n")
    }

    /// The most the whole request may take, its body included, in milliseconds. 0: no limit.
    pub fn timeout(&mut self, milliseconds: i64) -> i64 {
        if milliseconds < 0 {
            return INVALID;
        }
        self.timeout = (milliseconds > 0).then(|| Duration::from_millis(milliseconds as u64));
        self.state
    }

    /// How many redirects inside the same origin are followed. 0, the default: none.
    pub fn redirects(&mut self, limit: i64) -> i64 {
        let Ok(limit) = usize::try_from(limit) else {
            return INVALID;
        };
        self.setup.redirects = limit;
        self.state
    }

    /// Lets redirects leave the origin. `Authorization` and cookies are dropped then, headers
    /// of your own are not: use it only for requests without a key.
    pub fn cross_origin(&mut self) -> i64 {
        self.setup.cross = true;
        self.state
    }

    /// Setups one more DER certificate, besides the included WebPKI roots.
    pub fn add_root(&mut self, certificate: &[u8]) -> i64 {
        if self.state != 0 {
            return self.state;
        }
        if certificate.is_empty() {
            return INVALID;
        }
        let mut probe = RootCertStore::empty();
        if probe
            .add(CertificateDer::from(certificate.to_vec()))
            .is_err()
        {
            return TLS_ERROR;
        }
        self.setup.roots.push(certificate.to_vec());
        0
    }

    /// Setups what the system trusts too (company proxies, antivirus programs).
    pub fn system_roots(&mut self) -> i64 {
        self.setup.system = true;
        self.state
    }

    /// Uses a proxy (`http://host:port`, with `user:password@` when it asks for them). An empty
    /// text takes the one of the system or of `HTTPS_PROXY`, if any.
    /// HTTP/3 requires an explicit unauthenticated SOCKS5 UDP relay.
    pub fn proxy(&mut self, url: &str) -> i64 {
        let socks = url.starts_with("socks5://") || url.starts_with("socks5h://");
        if socks && socks_proxy_url(url).is_err()
            || !socks && !url.is_empty() && reqwest::Proxy::all(url).is_err()
        {
            return INVALID;
        }
        self.setup.proxy = Some(url.to_owned());
        self.state
    }

    /// Asks for a gzip answer and unpacks it. `body_length` and the length that `download` tells
    /// are then those of the unpacked data, when they are known.
    pub fn compressed(&mut self) -> i64 {
        self.setup.gzip = true;
        self.state
    }

    /// The largest answer that is accepted, in bytes. There is no limit without it.
    pub fn limit(&mut self, bytes: usize) -> i64 {
        self.limit = bytes;
        self.state
    }

    /// Buffered send for the serialized VM and native service dispatcher.
    pub fn send_hosted(&self) -> HttpResponse {
        if let Some(response) = direct::send(self, true).or_else(|| direct::buffered(self)) {
            return response;
        }
        self.start().collect(None)
    }

    /// Sends it and waits for the whole answer.
    pub fn send(&self) -> HttpResponse {
        if let Some(response) = direct::send(self, false) {
            return response;
        }
        self.start().collect(None)
    }

    /// Sends it and returns at once. Any number of requests can be under way together; read the
    /// answers with `wait`, `read_into` and `next_line`, and drop one to cancel it.
    pub fn start(&self) -> HttpStream {
        self.begin(None)
    }

    /// Sends it and hands over each line as soon as it is there (server-sent events, NDJSON).
    /// `line` returns false to stop. Setting `cancel` ends the wait within milliseconds, also
    /// while the server is silent, and closes the connection. The body of an answer that is
    /// not 2xx is kept in the response instead.
    pub fn send_lines(
        &self,
        cancel: &AtomicBool,
        mut line: impl FnMut(&str) -> bool,
    ) -> HttpResponse {
        let mut stream = self.start();
        if !stream.settle(Some(cancel)) {
            return HttpResponse::failed(CANCELLED);
        }
        if !stream.head.ok() {
            return stream.collect(Some(cancel));
        }
        while let Some(text) = stream.line_until(Some(cancel)) {
            if !line(&text) {
                stream.stop(CANCELLED);
            }
        }
        HttpResponse {
            head: stream.finished(),
            ..HttpResponse::default()
        }
    }

    /// Writes the answer to a file. `progress` gets the bytes so far and the size when the
    /// server tells it, about ten times a second, and returns false to stop. An answer that is
    /// not 2xx writes nothing, and an unfinished file is removed.
    pub fn download(
        &self,
        path: &Path,
        progress: impl FnMut(u64, Option<u64>) -> bool,
    ) -> HttpResponse {
        self.save(path, None, u64::MAX, progress)
    }

    /// Like `send`, but a 2xx answer goes to the file, whole or not at all: a file that was
    /// there stays as it was until the new one is complete. Any other answer is kept as usual.
    pub fn send_to_file(&self, path: &Path, limit: u64) -> HttpResponse {
        let mut part = path.as_os_str().to_owned();
        part.push(format!(".{}.part", std::process::id()));
        self.save(Path::new(&part), Some(path), limit, |_, _| true)
    }

    /// Writes to `path`, which takes the name `last` when it is complete.
    fn save(
        &self,
        path: &Path,
        last: Option<&Path>,
        limit: u64,
        mut progress: impl FnMut(u64, Option<u64>) -> bool,
    ) -> HttpResponse {
        let mut stream = self.begin(Some(STALL));
        if !stream.status_ok() {
            return stream.collect(None);
        }
        if stream.head.length.is_some_and(|n| n > limit) {
            stream.stop(TOO_LARGE);
            return HttpResponse {
                head: stream.finished(),
                ..HttpResponse::default()
            };
        }
        let mut done = 0u64;
        let mut copy = || -> Result<(), i64> {
            let mut file = std::fs::File::create(path).map_err(|e| io_status(&e))?;
            let mut told = Instant::now();
            loop {
                // Also asked while nothing arrives, so that a stalled download can be stopped.
                if told.elapsed() >= Duration::from_millis(100) {
                    told = Instant::now();
                    if !progress(done, stream.head.length) {
                        return Err(CANCELLED);
                    }
                }
                if !stream.chunk.is_empty() {
                    let chunk = std::mem::take(&mut stream.chunk);
                    done += chunk.len() as u64;
                    if done > limit {
                        return Err(TOO_LARGE);
                    }
                    file.write_all(&chunk).map_err(|e| io_status(&e))?;
                } else if stream.end.is_some() {
                    break;
                } else {
                    stream.pump(Some(Duration::from_millis(100)));
                }
            }
            file.flush().map_err(|e| io_status(&e))
        };
        if let Err(status) = copy() {
            stream.stop(status);
        }
        let mut head = stream.finished();
        if let Some(last) = last.filter(|_| head.ok()) {
            if let Err(e) = std::fs::rename(path, last) {
                head.status = io_status(&e);
            }
        }
        if head.ok() {
            progress(done, head.length);
        } else {
            let _ = std::fs::remove_file(path);
        }
        HttpResponse {
            head,
            saved: done,
            ..HttpResponse::default()
        }
    }

    /// Opens a connection to the host in the background and leaves it in the pool, so that the
    /// next request there starts at once. Neither path, headers nor body are sent.
    pub fn connect_ahead(&self) {
        drop(self.preconnect());
    }

    fn preconnect(&self) -> Option<tokio::task::JoinHandle<()>> {
        if self.setup.protocol == 3 {
            let request = self.clone();
            let url = request.url.clone()?;
            return Some(runtime()?.spawn(async move {
                let _ = request.session(&url).await;
            }));
        }
        let mut root = self.url.clone()?;
        root.set_path("/");
        root.set_query(None);
        direct::prefer_shared(self);
        let client = client(&self.setup).ok()?;
        Some(runtime()?.spawn(async move {
            if let Ok(answer) = client.head(root).timeout(CONNECT).send().await {
                let _ = answer.bytes().await;
            }
        }))
    }

    fn payload(&self) -> Result<reqwest::Body, i64> {
        match (&self.body, &self.fields) {
            (Payload::Bytes(data), Fields::Parts(boundary)) => {
                let mut whole = bytes::BytesMut::from(&data[..]);
                whole.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
                Ok(whole.freeze().into())
            }
            (Payload::Bytes(data), _) => Ok(data.clone().into()),
            (Payload::File(path), _) => {
                let file = std::fs::File::open(path).map_err(|e| io_status(&e))?;
                let left = file.metadata().map_err(|e| io_status(&e))?.len();
                Ok(reqwest::Body::wrap(FileBody { file, left }))
            }
        }
    }

    fn begin(&self, stall: Option<Duration>) -> HttpStream {
        let (tx, rx) = channel();
        let mut stream = HttpStream {
            head: Head::default(),
            rx,
            task: None,
            waiting: Arc::new(AtomicUsize::new(0)),
            chunk: Bytes::new(),
            line: Vec::new(),
            end: None,
        };
        let protocol = self.setup.protocol;
        if protocol == 3 {
            if let Err(code) = self.start_h3(&mut stream, tx, stall) {
                stream.stop(code);
            }
            return stream;
        }
        let ready = || {
            let url = self
                .url
                .clone()
                .filter(|_| self.state == 0)
                .ok_or(INVALID)?;
            Ok((
                url,
                client(&self.setup)?,
                self.payload()?,
                runtime().ok_or(FAIL)?,
            ))
        };
        let (url, client, body, runtime) = match ready() {
            Ok(all) => all,
            Err(status) => {
                stream.stop(status);
                return stream;
            }
        };
        direct::prefer_shared(self);
        let mut request = client
            .request(self.method.clone(), url)
            .headers(self.headers.clone())
            .body(body);
        if let Some(most) = self.timeout {
            request = request.timeout(most);
        }
        let (ahead, limit) = (stream.waiting.clone(), self.limit);
        // On the shared runtime: this works from any thread, also from an async task.
        let task = runtime.spawn(async move {
            let work = async {
                let mut answer = request.send().await.map_err(reqwest_error)?;
                let negotiated = if answer.version() == hyper::Version::HTTP_2 {
                    2
                } else {
                    1
                };
                if protocol != 0 && protocol != negotiated {
                    return Err(HTTP_ERROR);
                }
                let head = Head {
                    protocol: negotiated,
                    status: i64::from(answer.status().as_u16()),
                    length: answer.content_length(),
                    url: answer.url().as_str().to_owned(),
                    headers: std::mem::take(answer.headers_mut()),
                };
                if head.length.is_some_and(|n| n > limit as u64) {
                    return Err(TOO_LARGE);
                }
                let _ = tx.send(Part::Head(Box::new(head)));
                let mut seen = 0usize;
                loop {
                    let next = match stall {
                        Some(most) => tokio::time::timeout(most, answer.chunk())
                            .await
                            .map_err(|_| TIMEOUT)?,
                        None => answer.chunk().await,
                    };
                    let Some(chunk) = next.map_err(reqwest_error)? else {
                        return Ok(negotiated);
                    };
                    if chunk.len() > limit.saturating_sub(seen) {
                        return Err(TOO_LARGE);
                    }
                    seen += chunk.len();
                    ahead.fetch_add(chunk.len(), Ordering::SeqCst);
                    if tx.send(Part::Chunk(chunk)).is_err() {
                        return Err(CANCELLED);
                    }
                    while ahead.load(Ordering::SeqCst) > AHEAD {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                }
            };
            let completed = work.await;
            // Hyper returns an HTTP/1 stream to its pool on a separate readiness
            // task. Give it a turn before waking a caller that may send again.
            if completed == Ok(1) {
                tokio::task::yield_now().await;
            }
            let _ = tx.send(Part::End(completed.err().unwrap_or(0)));
        });
        stream.task = Some(task.abort_handle());
        stream
    }
}

/// What came before the body. `status` is negative when there was no answer.
#[derive(Clone, Debug, Default)]
struct Head {
    protocol: i64,
    status: i64,
    headers: HeaderMap,
    url: String,
    length: Option<u64>,
}

impl Head {
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    fn header_at(&self, name: &str, occurrence: usize) -> Option<&HeaderValue> {
        self.headers.get_all(name).iter().nth(occurrence)
    }

    fn records(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, value) in &self.headers {
            let (name, value) = (name.as_str().as_bytes(), value.as_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend((value.len() as u32).to_le_bytes());
            out.extend(name);
            out.extend(value);
        }
        out
    }
}

enum Part {
    Head(Box<Head>),
    Chunk(Bytes),
    End(i64),
}

/// An answer that is still arriving. Dropping it cancels the request.
pub struct HttpStream {
    head: Head,
    rx: Receiver<Part>,
    task: Option<tokio::task::AbortHandle>,
    waiting: Arc<AtomicUsize>,
    /// Arrived and not read yet.
    chunk: Bytes,
    /// The start of a line whose end has not arrived.
    line: Vec<u8>,
    end: Option<i64>,
}

impl Drop for HttpStream {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl HttpStream {
    fn stop(&mut self, status: i64) {
        self.end = Some(status);
        self.chunk = Bytes::new();
        self.line.clear();
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if status != 0 {
            self.head.status = status;
        }
    }

    /// Takes in what has arrived, waiting for it up to `most`. False when nothing came.
    fn pump(&mut self, most: Option<Duration>) -> bool {
        if self.end.is_some() {
            return true;
        }
        let part = match most {
            Some(most) => match self.rx.recv_timeout(most) {
                Ok(part) => part,
                Err(RecvTimeoutError::Timeout) => return false,
                Err(RecvTimeoutError::Disconnected) => Part::End(FAIL),
            },
            None => self.rx.recv().unwrap_or(Part::End(FAIL)),
        };
        match part {
            Part::Head(head) => self.head = *head,
            Part::Chunk(chunk) => {
                self.waiting.fetch_sub(chunk.len(), Ordering::SeqCst);
                self.chunk = chunk;
            }
            Part::End(0) => self.end = Some(0),
            Part::End(status) => self.stop(status),
        }
        true
    }

    /// Pumps once; false once `cancel` is set.
    fn pump_until(&mut self, cancel: Option<&AtomicBool>) -> bool {
        let Some(cancel) = cancel else {
            return self.pump(None);
        };
        loop {
            if cancel.load(Ordering::SeqCst) {
                self.stop(CANCELLED);
                return false;
            }
            if self.pump(Some(Duration::from_millis(10))) {
                return true;
            }
        }
    }

    /// Waits for the status.
    fn settle(&mut self, cancel: Option<&AtomicBool>) -> bool {
        while self.head.status == 0 && self.end.is_none() {
            if !self.pump_until(cancel) {
                return false;
            }
        }
        true
    }

    fn status_ok(&mut self) -> bool {
        self.settle(None);
        self.head.ok()
    }

    fn next_chunk(&mut self, cancel: Option<&AtomicBool>) -> Option<Bytes> {
        while self.chunk.is_empty() {
            if self.end.is_some() || !self.pump_until(cancel) {
                return None;
            }
        }
        Some(std::mem::take(&mut self.chunk))
    }

    fn line_until(&mut self, cancel: Option<&AtomicBool>) -> Option<String> {
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                self.stop(CANCELLED);
                return None;
            }
            let found = self.chunk.iter().position(|b| *b == b'\n');
            if let Some(n) = found {
                let part = self.chunk.split_to(n + 1);
                self.line.extend_from_slice(&part[..n]);
            } else {
                self.line.extend_from_slice(&self.chunk);
                self.chunk = Bytes::new();
                if self.end.is_none() {
                    self.pump_until(cancel);
                    continue;
                }
                if self.line.is_empty() {
                    return None;
                }
            }
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
            let text = String::from_utf8_lossy(&self.line).into_owned();
            self.line.clear();
            return Some(text);
        }
    }

    fn finished(&mut self) -> Head {
        std::mem::take(&mut self.head)
    }

    fn collect(mut self, cancel: Option<&AtomicBool>) -> HttpResponse {
        self.settle(cancel);
        let mut body = Vec::with_capacity(self.head.length.unwrap_or(0).min(1 << 24) as usize);
        while let Some(chunk) = self.next_chunk(cancel) {
            body.extend_from_slice(&chunk);
        }
        let head = self.finished();
        if head.status < 0 {
            body.clear();
        }
        HttpResponse {
            head,
            body: body.into(),
            ..HttpResponse::default()
        }
    }

    /// Waits up to `milliseconds` for news. 0: no answer yet. 1: the status is known. 2: part of
    /// the body, or its end, can be read without waiting. Negative: the request failed.
    pub fn wait(&mut self, milliseconds: i64) -> i64 {
        let state = |s: &Self| match s.head.status {
            failed if failed < 0 => failed,
            _ if !s.chunk.is_empty() || s.end.is_some() => 2,
            0 => 0,
            _ => 1,
        };
        let before = state(self);
        if before == 0 || before == 1 {
            self.pump(Some(Duration::from_millis(milliseconds.max(0) as u64)));
        }
        state(self)
    }

    /// The HTTP status, waiting for it when it has not arrived.
    pub fn protocol(&mut self) -> i64 {
        if self.status() < 0 {
            self.head.status
        } else {
            self.head.protocol
        }
    }
    pub fn status(&mut self) -> i64 {
        self.settle(None);
        self.head.status
    }

    pub fn ok(&mut self) -> bool {
        self.status_ok()
    }

    /// Append at most one transport chunk without zeroing a scratch buffer.
    /// The unread suffix stays in the stream. Status conventions match read_into.
    pub fn append_into(&mut self, output: &mut Vec<u8>, limit: usize) -> i64 {
        if limit == 0 {
            return self.status().min(0);
        }
        let Some(mut chunk) = self.next_chunk(None) else {
            return self.head.status.min(0);
        };
        let n = chunk.len().min(limit);
        if n == chunk.len() {
            output.extend_from_slice(&chunk);
        } else {
            output.extend_from_slice(&chunk.split_to(n));
            self.chunk = chunk;
        }
        n as i64
    }

    /// Copies what has arrived of the body, waiting for at least one byte. 0 at its end.
    pub fn read_into(&mut self, output: &mut [u8]) -> i64 {
        if output.is_empty() {
            return self.status().min(0);
        }
        let Some(mut chunk) = self.next_chunk(None) else {
            return self.head.status.min(0);
        };
        let n = chunk.len().min(output.len());
        if n == chunk.len() {
            output[..n].copy_from_slice(&chunk);
        } else {
            output[..n].copy_from_slice(&chunk.split_to(n));
            self.chunk = chunk;
        }
        n as i64
    }

    /// The next line of the body without its end, waiting for it. None after the last one.
    pub fn next_line(&mut self) -> Option<String> {
        self.line_until(None)
    }

    /// The size of the body when the server told it.
    pub fn length(&mut self) -> Option<u64> {
        self.settle(None);
        self.head.length
    }

    pub fn header(&mut self, name: &str) -> Option<&str> {
        self.header_bytes(name, 0)
            .and_then(|v| std::str::from_utf8(v).ok())
    }

    pub fn header_bytes(&mut self, name: &str, occurrence: usize) -> Option<&[u8]> {
        self.settle(None);
        self.head
            .header_at(name, occurrence)
            .map(HeaderValue::as_bytes)
    }

    pub fn header_records(&mut self) -> Vec<u8> {
        self.settle(None);
        self.head.records()
    }

    pub fn final_url(&mut self) -> &str {
        self.settle(None);
        &self.head.url
    }

    /// Waits for the rest and keeps it in memory.
    pub fn finish(self) -> HttpResponse {
        self.collect(None)
    }
}

/// A whole answer. `status()` is the HTTP status, or a negative number when there is none.
#[derive(Clone, Debug, Default)]
pub struct HttpResponse {
    head: Head,
    body: Bytes,
    cursor: usize,
    saved: u64,
}

impl HttpResponse {
    pub fn protocol(&self) -> i64 {
        if self.head.status < 0 {
            self.head.status
        } else {
            self.head.protocol
        }
    }
    fn failed(status: i64) -> Self {
        Self {
            head: Head {
                status,
                ..Head::default()
            },
            ..Self::default()
        }
    }

    pub fn status(&self) -> i64 {
        self.head.status
    }

    /// True for any answer, 4xx and 5xx included.
    pub fn valid(&self) -> bool {
        self.head.status > 0
    }

    pub fn ok(&self) -> bool {
        self.head.ok()
    }

    /// The size of the body, or of the file that `download` wrote.
    pub fn body_length(&self) -> u64 {
        self.saved.max(self.body.len() as u64)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.body
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.body.into()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// Copies the next part of the body; 0 at its end.
    pub fn read_into(&mut self, output: &mut [u8]) -> i64 {
        if !self.valid() {
            return self.head.status;
        }
        let n = output.len().min(self.body.len() - self.cursor);
        output[..n].copy_from_slice(&self.body[self.cursor..self.cursor + n]);
        self.cursor += n;
        n as i64
    }

    pub fn final_url(&self) -> &str {
        &self.head.url
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.header_at(name, 0)
    }

    /// One of several headers of the same name, counted from 0.
    pub fn header_at(&self, name: &str, occurrence: usize) -> Option<&str> {
        self.header_bytes(name, occurrence)
            .and_then(|v| std::str::from_utf8(v).ok())
    }

    pub fn header_bytes(&self, name: &str, occurrence: usize) -> Option<&[u8]> {
        self.head
            .header_at(name, occurrence)
            .map(HeaderValue::as_bytes)
    }

    /// The headers as records: name length (u16), value length (u32), name, value; the numbers
    /// are little-endian.
    pub fn header_records(&self) -> Vec<u8> {
        self.head.records()
    }
}

/// The SOCKS5 relay accepted for HTTP/3.
fn socks_proxy_url(proxy: &str) -> Result<Url, i64> {
    let proxy = Url::parse(proxy).map_err(|_| INVALID)?;
    if !matches!(proxy.scheme(), "socks5" | "socks5h")
        || proxy.host_str().is_none()
        || proxy.port() == Some(0)
        || !proxy.username().is_empty()
        || proxy.password().is_some()
        || !matches!(proxy.path(), "" | "/")
        || proxy.query().is_some()
        || proxy.fragment().is_some()
    {
        return Err(INVALID);
    }
    Ok(proxy)
}

#[cfg(test)]
mod tests;
