//! Bounded RFC 6455 WebSocket service, using tungstenite and rustls.
use rustls::{
    pki_types::{CertificateDer, PrivateKeyDer, ServerName},
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    ops::Range,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use tungstenite::{
    client::IntoClientRequest,
    handshake::{
        server::{Request, Response},
        HandshakeError, HandshakeRole,
    },
    http::{HeaderName, HeaderValue},
    protocol::{frame::coding::CloseCode, CloseFrame, WebSocketConfig},
    Error, Message, WebSocket,
};

const FAIL: i64 = -1;
const HANDLE: i64 = -2;
const INVALID: i64 = -3;
const TIMEOUT: i64 = -4;
const CAPACITY: i64 = -6;
const REFUSED: i64 = -7;
const ADDRESS: i64 = -8;
const CLOSED: i64 = -9;
const DENIED: i64 = -10;
const LIMIT: i64 = -11;
const TLS: i64 = -12;
const PROTOCOL: i64 = -13;
const MAX_HANDLES: usize = 64;
const MAX_MESSAGE: usize = (1 << 20) - 16;
/// What comes in may be larger than what one call can hold: op 769 hands it over in parts.
/// A message above this ends the connection, so it has to leave room for real protocols.
const MAX_INCOMING: usize = 32 << 20;
const MAX_URL: usize = 4096;
const MAX_CERT: usize = 65536;
const MAX_HEADERS: usize = 8192;
const MAX_MS: i64 = 86_400_000;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

fn range(bank: &[u8], off: i64, len: i64) -> Result<Range<usize>, String> {
    let a = usize::try_from(off).map_err(|_| "negative WebSocket buffer offset")?;
    let n = usize::try_from(len).map_err(|_| "negative WebSocket buffer length")?;
    let b = a
        .checked_add(n)
        .filter(|&b| b <= bank.len())
        .ok_or("WebSocket bank range out of bounds")?;
    Ok(a..b)
}
fn descriptor(bank: &[u8], off: i64) -> Result<Range<usize>, String> {
    let r = range(bank, off, 16)?;
    let p = i64::from_le_bytes(bank[r.start..r.start + 8].try_into().unwrap());
    let n = i64::from_le_bytes(bank[r.start + 8..r.end].try_into().unwrap());
    range(bank, p, n)
}
fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    !a.is_empty() && !b.is_empty() && a.start < b.end && b.start < a.end
}
fn put(bank: &mut [u8], r: Range<usize>, data: &[u8]) -> i64 {
    if data.len() > r.len() {
        return CAPACITY;
    }
    bank[r.start..r.start + data.len()].copy_from_slice(data);
    data.len() as i64
}
fn text(bank: &[u8], r: Range<usize>, max: usize) -> Result<&str, i64> {
    if r.is_empty() || r.len() > max {
        return Err(INVALID);
    }
    let s = std::str::from_utf8(&bank[r]).map_err(|_| INVALID)?;
    if s.bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err(INVALID);
    }
    Ok(s)
}
fn time(ms: i64) -> Result<Option<Duration>, i64> {
    match ms {
        0 => Ok(None),
        1..=MAX_MS => Ok(Some(Duration::from_millis(ms as u64))),
        _ => Err(INVALID),
    }
}
fn end(duration: Option<Duration>) -> Option<Instant> {
    duration.map(|d| Instant::now() + d)
}
fn remaining(deadline: Option<Instant>) -> io::Result<Option<Duration>> {
    match deadline {
        None => Ok(None),
        Some(d) => d
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .map(Some)
            .ok_or_else(|| io::ErrorKind::TimedOut.into()),
    }
}
fn io_code(e: &io::Error) -> i64 {
    use io::ErrorKind::*;
    match e.kind() {
        TimedOut | WouldBlock => TIMEOUT,
        ConnectionRefused => REFUSED,
        AddrInUse | AddrNotAvailable => ADDRESS,
        ConnectionReset | ConnectionAborted | NotConnected | BrokenPipe | UnexpectedEof => CLOSED,
        PermissionDenied => DENIED,
        InvalidInput => INVALID,
        InvalidData => TLS,
        _ => FAIL,
    }
}
fn ws_code(e: &Error) -> i64 {
    match e {
        Error::Io(e) => io_code(e),
        Error::Tls(_) => TLS,
        Error::Capacity(_) | Error::WriteBufferFull(_) => CAPACITY,
        Error::ConnectionClosed | Error::AlreadyClosed => CLOSED,
        Error::Url(_) => INVALID,
        _ => PROTOCOL,
    }
}
fn handshake_code<T: HandshakeRole>(e: HandshakeError<T>) -> i64 {
    match e {
        HandshakeError::Interrupted(_) => TIMEOUT,
        HandshakeError::Failure(e) => ws_code(&e),
    }
}
fn config() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(16384)
        .write_buffer_size(0)
        .max_write_buffer_size(MAX_MESSAGE + 65536)
        .max_message_size(Some(MAX_INCOMING))
        .max_frame_size(Some(MAX_INCOMING))
}
fn tcp_connect(host: &str, port: u16, deadline: Option<Instant>) -> io::Result<TcpStream> {
    let mut error = io::Error::from(io::ErrorKind::AddrNotAvailable);
    for addr in (host, port).to_socket_addrs()? {
        let result = match remaining(deadline)? {
            Some(t) => TcpStream::connect_timeout(&addr, t),
            None => TcpStream::connect(addr),
        };
        match result {
            Ok(s) => return Ok(s),
            Err(e) => error = e,
        }
    }
    Err(error)
}
fn tcp_accept(listener: &TcpListener, deadline: Option<Instant>) -> io::Result<TcpStream> {
    loop {
        match listener.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false)?;
                return Ok(s);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(
                    remaining(deadline)?
                        .unwrap_or(Duration::from_millis(2))
                        .min(Duration::from_millis(2)),
                );
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}
/// Read/write deadlines apply at every underlying TCP operation, including TLS records.
struct Socket {
    tcp: TcpStream,
    deadline: Option<Instant>,
    handshake_read_budget: Option<usize>,
}
impl Read for Socket {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.tcp.set_read_timeout(remaining(self.deadline)?)?;
        if let Some(left) = self.handshake_read_budget.as_mut() {
            if *left == 0 && !out.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "WebSocket handshake input exceeds 1 MiB",
                ));
            }
            let max = out.len().min(*left);
            let n = self.tcp.read(&mut out[..max])?;
            *left -= n;
            Ok(n)
        } else {
            self.tcp.read(out)
        }
    }
}
impl Write for Socket {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.tcp.set_write_timeout(remaining(self.deadline)?)?;
        self.tcp.write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}
enum Transport {
    Plain(Socket),
    Client(Box<StreamOwned<ClientConnection, Socket>>),
    Server(Box<StreamOwned<ServerConnection, Socket>>),
}
impl Transport {
    fn socket(&self) -> &Socket {
        match self {
            Self::Plain(s) => s,
            Self::Client(s) => &s.sock,
            Self::Server(s) => &s.sock,
        }
    }
    fn socket_mut(&mut self) -> &mut Socket {
        match self {
            Self::Plain(s) => s,
            Self::Client(s) => &mut s.sock,
            Self::Server(s) => &mut s.sock,
        }
    }
}
impl Read for Transport {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(b),
            Self::Client(s) => s.read(b),
            Self::Server(s) => s.read(b),
        }
    }
}
impl Write for Transport {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(b),
            Self::Client(s) => s.write(b),
            Self::Server(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Client(s) => s.flush(),
            Self::Server(s) => s.flush(),
        }
    }
}

struct Pending {
    kind: i64,
    code: i64,
    data: Vec<u8>,
    /// Bytes already taken with op 769 (chunked reads of large messages).
    taken: usize,
}
impl Pending {
    fn rest(&self) -> &[u8] {
        &self.data[self.taken..]
    }
}
impl Pending {
    fn message(message: Message) -> Result<Self, i64> {
        let (kind, code, data) = match message {
            Message::Text(s) => (1, 0, s.as_bytes().to_vec()),
            Message::Binary(b) => (2, 0, b.to_vec()),
            Message::Ping(b) => (3, 0, b.to_vec()),
            Message::Pong(b) => (4, 0, b.to_vec()),
            Message::Close(Some(frame)) => (
                5,
                i64::from(u16::from(frame.code)),
                frame.reason.as_bytes().to_vec(),
            ),
            Message::Close(None) => (5, 0, Vec::new()),
            Message::Frame(_) => return Err(PROTOCOL),
        };
        Ok(Self {
            kind,
            code,
            data,
            taken: 0,
        })
    }
}
struct Stream {
    ws: WebSocket<Transport>,
    read_timeout: Option<Duration>,
    write_timeout: Option<Duration>,
    pending: Option<Pending>,
    path: String,
    failed: bool,
}
impl Stream {
    fn new(mut ws: WebSocket<Transport>, path: String) -> Self {
        ws.get_mut().socket_mut().handshake_read_budget = None;
        Self {
            ws,
            read_timeout: Some(DEFAULT_TIMEOUT),
            write_timeout: Some(DEFAULT_TIMEOUT),
            pending: None,
            path,
            failed: false,
        }
    }
    fn send(&mut self, message: Message) -> i64 {
        if self.failed || !self.ws.can_write() {
            return CLOSED;
        }
        self.ws.get_mut().socket_mut().deadline = end(self.write_timeout);
        let len = message.len() as i64;
        match self.ws.send(message) {
            Ok(()) => len,
            Err(e) => {
                // A write timeout may have delivered part of a frame: never
                // allow a second send that could duplicate the original message.
                self.failed = true;
                ws_code(&e)
            }
        }
    }
    fn receive(&mut self, bank: &mut [u8], out: Range<usize>, meta: Range<usize>) -> i64 {
        if self.pending.is_none() {
            if self.failed {
                return CLOSED;
            }
            self.ws.get_mut().socket_mut().deadline = end(self.read_timeout);
            match self.ws.read() {
                Ok(message) => match Pending::message(message) {
                    Ok(p) => self.pending = Some(p),
                    Err(e) => {
                        self.failed = true;
                        return e;
                    }
                },
                Err(e) => {
                    let code = ws_code(&e);
                    if code != TIMEOUT {
                        self.failed = true;
                    }
                    return code;
                }
            }
        }
        let p = self.pending.as_ref().unwrap();
        if p.rest().len() > out.len() {
            return CAPACITY;
        }
        let len = put(bank, out, p.rest());
        bank[meta.start..meta.start + 8].copy_from_slice(&p.kind.to_le_bytes());
        bank[meta.start + 8..meta.end].copy_from_slice(&p.code.to_le_bytes());
        self.pending = None;
        len
    }
    fn close(&mut self, code: i64, reason: &str) -> i64 {
        if self.failed {
            return CLOSED;
        }
        if !self.ws.can_write() {
            return CLOSED;
        }
        let frame = if code == 0 {
            if !reason.is_empty() {
                return INVALID;
            }
            None
        } else {
            let code = match u16::try_from(code) {
                Ok(c) => CloseCode::from(c),
                Err(_) => return INVALID,
            };
            if !code.is_allowed() || reason.len() > 123 {
                return INVALID;
            }
            Some(CloseFrame {
                code,
                reason: reason.to_owned().into(),
            })
        };
        self.ws.get_mut().socket_mut().deadline = end(self.write_timeout);
        match self.ws.close(frame) {
            Ok(()) => 0,
            Err(e) => {
                self.failed = true;
                ws_code(&e)
            }
        }
    }
    fn flush(&mut self) -> i64 {
        if self.failed {
            return CLOSED;
        }
        self.ws.get_mut().socket_mut().deadline = end(self.write_timeout);
        match self.ws.flush() {
            Ok(()) => 0,
            Err(e) => {
                let code = ws_code(&e);
                if code != TIMEOUT {
                    self.failed = true;
                }
                code
            }
        }
    }
    fn status(&self) -> i64 {
        if self.failed || (!self.ws.can_read() && !self.ws.can_write()) {
            2
        } else if !self.ws.can_write() {
            1
        } else {
            0
        }
    }
}
enum Handle {
    Listener(TcpListener, Option<Arc<ServerConfig>>),
    Stream(Box<Stream>),
}

#[derive(Default)]
pub(crate) struct WsState {
    handles: BTreeMap<i64, Handle>,
    next: i64,
}
impl WsState {
    pub(crate) fn contains(&self, handle: i64) -> bool {
        self.handles.contains_key(&handle)
    }
}
fn server_config(chain: &[u8], private: &[u8]) -> Result<Arc<ServerConfig>, i64> {
    if private.is_empty() || private.len() > MAX_CERT {
        return Err(INVALID);
    }
    let key = PrivateKeyDer::try_from(private.to_vec()).map_err(|_| TLS)?;
    let mut certs = Vec::new();
    let mut rest = chain;
    while !rest.is_empty() {
        if rest.len() < 4 || certs.len() >= 16 {
            return Err(INVALID);
        }
        let len = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
        rest = &rest[4..];
        if len == 0 || len > MAX_CERT || len > rest.len() {
            return Err(INVALID);
        }
        certs.push(CertificateDer::from(rest[..len].to_vec()));
        rest = &rest[len..];
    }
    if certs.is_empty() {
        return Err(INVALID);
    }
    ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| TLS)?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map(Arc::new)
        .map_err(|_| TLS)
}
/// `Name: value` lines become request headers; the handshake keys stay tungstenite's.
fn add_headers(
    request: &mut tungstenite::handshake::client::Request,
    lines: &str,
) -> Result<(), i64> {
    for line in lines.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, value) = line.split_once(':').ok_or(INVALID)?;
        let name = HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| INVALID)?;
        if name.as_str().starts_with("sec-websocket-")
            || name == "host"
            || name == "upgrade"
            || name == "connection"
        {
            return Err(INVALID);
        }
        let value = HeaderValue::from_str(value.trim()).map_err(|_| INVALID)?;
        request.headers_mut().insert(name, value);
    }
    Ok(())
}
fn client_transport(
    url: &url::Url,
    custom: Option<&[u8]>,
    deadline: Option<Instant>,
) -> Result<Transport, i64> {
    let host = match url.host() {
        Some(url::Host::Domain(s)) => s.to_owned(),
        Some(url::Host::Ipv4(s)) => s.to_string(),
        Some(url::Host::Ipv6(s)) => s.to_string(),
        None => return Err(INVALID),
    };
    let port = url
        .port_or_known_default()
        .filter(|&p| p != 0)
        .ok_or(INVALID)?;
    let tls = url.scheme() == "wss";
    if !tls && custom.is_some() {
        return Err(INVALID);
    }
    let client = if tls {
        let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        if let Some(der) = custom {
            if der.is_empty() || der.len() > MAX_CERT {
                return Err(INVALID);
            }
            roots
                .add(CertificateDer::from(der.to_vec()))
                .map_err(|_| TLS)?;
        }
        let config =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|_| TLS)?
                .with_root_certificates(roots)
                .with_no_client_auth();
        let name = ServerName::try_from(host.clone()).map_err(|_| INVALID)?;
        Some(ClientConnection::new(Arc::new(config), name).map_err(|_| TLS)?)
    } else {
        None
    };
    let tcp = tcp_connect(&host, port, deadline).map_err(|e| io_code(&e))?;
    let socket = Socket {
        tcp,
        deadline,
        handshake_read_budget: Some(1 << 20),
    };
    Ok(match client {
        Some(conn) => Transport::Client(Box::new(StreamOwned::new(conn, socket))),
        None => Transport::Plain(socket),
    })
}
impl WsState {
    fn can_insert(&self) -> bool {
        self.handles.len() < MAX_HANDLES && self.next < i64::MAX
    }
    fn insert(&mut self, handle: Handle) -> i64 {
        if !self.can_insert() {
            return LIMIT;
        }
        self.next += 1;
        self.handles.insert(self.next, handle);
        self.next
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        let [a, b, c, d] = args;
        macro_rules! v {
            ($e:expr) => {
                match $e {
                    Ok(x) => x,
                    Err(code) => return Ok(code),
                }
            };
        }
        let result = match op {
            760 | 779 => {
                let r = range(bank, a, b)?;
                let url = v!(text(bank, r, MAX_URL));
                let url = v!(url::Url::parse(url).map_err(|_| INVALID));
                if !matches!(url.scheme(), "ws" | "wss")
                    || url.host().is_none()
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.fragment().is_some()
                {
                    return Ok(INVALID);
                }
                let custom = if op == 779 || d == -1 {
                    None
                } else {
                    Some(&bank[descriptor(bank, d)?])
                };
                let mut request = v!(url.as_str().into_client_request().map_err(|_| INVALID));
                if op == 779 {
                    let r = descriptor(bank, d)?;
                    if r.len() > MAX_HEADERS {
                        return Ok(INVALID);
                    }
                    let lines = v!(std::str::from_utf8(&bank[r]).map_err(|_| INVALID));
                    v!(add_headers(&mut request, lines));
                }
                let deadline = end(v!(time(c)));
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let transport = v!(client_transport(&url, custom, deadline));
                match tungstenite::client::client_with_config(request, transport, Some(config())) {
                    Ok((ws, _)) => self.insert(Handle::Stream(Box::new(Stream::new(
                        ws,
                        if let Some(query) = url.query() {
                            format!("{}?{query}", url.path())
                        } else {
                            url.path().to_owned()
                        },
                    )))),
                    Err(e) => handshake_code(e),
                }
            }
            761 | 762 => {
                let addr = range(bank, a, b)?;
                let addr = v!(text(bank, addr, 1024));
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let tls = if op == 762 {
                    Some(v!(server_config(
                        &bank[descriptor(bank, c)?],
                        &bank[descriptor(bank, d)?]
                    )))
                } else {
                    None
                };
                match TcpListener::bind(addr).and_then(|s| {
                    s.set_nonblocking(true)?;
                    Ok(s)
                }) {
                    Ok(l) => self.insert(Handle::Listener(l, tls)),
                    Err(e) => io_code(&e),
                }
            }
            763 => {
                let deadline = end(v!(time(b)));
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let (socket, tls) = match self.handles.get(&a) {
                    Some(Handle::Listener(l, tls)) => (
                        v!(tcp_accept(l, deadline).map_err(|e| io_code(&e))),
                        tls.clone(),
                    ),
                    _ => return Ok(HANDLE),
                };
                let socket = Socket {
                    tcp: socket,
                    deadline,
                    handshake_read_budget: Some(1 << 20),
                };
                let transport = match tls {
                    Some(config) => Transport::Server(Box::new(StreamOwned::new(
                        v!(ServerConnection::new(config).map_err(|_| TLS)),
                        socket,
                    ))),
                    None => Transport::Plain(socket),
                };
                let mut path = String::new();
                // Tungstenite fixes the callback error type to its HTTP response.
                #[allow(clippy::result_large_err)]
                let callback = |req: &Request, resp: Response| {
                    path = req
                        .uri()
                        .path_and_query()
                        .map(|v| v.as_str())
                        .unwrap_or("/")
                        .to_owned();
                    Ok(resp)
                };
                match tungstenite::accept_hdr_with_config(transport, callback, Some(config())) {
                    Ok(ws) => self.insert(Handle::Stream(Box::new(Stream::new(ws, path)))),
                    Err(e) => handshake_code(e),
                }
            }
            764..=767 => {
                let r = range(bank, b, c)?;
                if r.len() > MAX_MESSAGE || ((op == 766 || op == 767) && r.len() > 125) {
                    return Ok(INVALID);
                }
                let message = match op {
                    764 => Message::Text(
                        v!(std::str::from_utf8(&bank[r]).map_err(|_| INVALID))
                            .to_owned()
                            .into(),
                    ),
                    765 => Message::Binary(bank[r].to_vec().into()),
                    766 => Message::Ping(bank[r].to_vec().into()),
                    _ => Message::Pong(bank[r].to_vec().into()),
                };
                match self.handles.get_mut(&a) {
                    Some(Handle::Stream(s)) => s.send(message),
                    _ => HANDLE,
                }
            }
            768 => {
                let out = range(bank, b, c)?;
                let meta = range(bank, d, 16)?;
                if overlap(&out, &meta) {
                    return Ok(INVALID);
                }
                match self.handles.get_mut(&a) {
                    Some(Handle::Stream(s)) => s.receive(bank, out, meta),
                    _ => HANDLE,
                }
            }
            // [handle, 0, 0, 0] returns the bytes still pending. With a capacity,
            // [handle, out, capacity, 0] moves the next part of a pending message
            // (one that did not fit op 768) into `out` and returns its length.
            769 => {
                let out = if c > 0 {
                    Some(range(bank, b, c)?)
                } else {
                    None
                };
                match self.handles.get_mut(&a) {
                    Some(Handle::Stream(s)) => match (out, s.pending.as_mut()) {
                        (None, p) => p.map(|p| p.rest().len() as i64).unwrap_or(0),
                        (Some(_), None) => 0,
                        (Some(out), Some(p)) => {
                            let n = p.rest().len().min(out.len());
                            bank[out.start..out.start + n]
                                .copy_from_slice(&p.data[p.taken..p.taken + n]);
                            p.taken += n;
                            if p.taken == p.data.len() {
                                s.pending = None;
                            }
                            n as i64
                        }
                    },
                    _ => HANDLE,
                }
            }
            770 => {
                let r = range(bank, c, d)?;
                if r.len() > 123 {
                    return Ok(INVALID);
                }
                let reason = v!(std::str::from_utf8(&bank[r]).map_err(|_| INVALID));
                match self.handles.get_mut(&a) {
                    Some(Handle::Stream(s)) => s.close(b, reason),
                    _ => HANDLE,
                }
            }
            771 => {
                if self.handles.remove(&a).is_some() {
                    0
                } else {
                    HANDLE
                }
            }
            772 | 773 => {
                let out = range(bank, b, c)?;
                let addr: io::Result<SocketAddr> = match (op, self.handles.get(&a)) {
                    (772, Some(Handle::Listener(l, _))) => l.local_addr(),
                    (772, Some(Handle::Stream(s))) => s.ws.get_ref().socket().tcp.local_addr(),
                    (773, Some(Handle::Stream(s))) => s.ws.get_ref().socket().tcp.peer_addr(),
                    _ => return Ok(HANDLE),
                };
                match addr {
                    Ok(addr) => put(bank, out, addr.to_string().as_bytes()),
                    Err(e) => io_code(&e),
                }
            }
            774 | 775 => {
                let time = v!(time(b));
                match self.handles.get_mut(&a) {
                    Some(Handle::Stream(s)) => {
                        if op == 774 {
                            s.read_timeout = time
                        } else {
                            s.write_timeout = time
                        };
                        0
                    }
                    _ => HANDLE,
                }
            }
            776 => match self.handles.get_mut(&a) {
                Some(Handle::Stream(s)) => s.flush(),
                _ => HANDLE,
            },
            777 => match self.handles.get(&a) {
                Some(Handle::Stream(s)) => s.status(),
                _ => HANDLE,
            },
            778 => {
                let out = range(bank, b, c)?;
                match self.handles.get(&a) {
                    Some(Handle::Stream(s)) => put(bank, out, s.path.as_bytes()),
                    _ => HANDLE,
                }
            }
            _ => return Err(format!("unknown WebSocket operation {op}")),
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CA: &[u8] = include_bytes!("test_tls/ca.der");
    const CERT: &[u8] = include_bytes!("test_tls/server.der");
    const KEY: &[u8] = include_bytes!("test_tls/test-only-key.der");
    struct H {
        state: WsState,
        bank: Vec<u8>,
    }
    impl H {
        fn new() -> Self {
            Self {
                state: WsState::default(),
                bank: vec![0; 1 << 20],
            }
        }
        fn op(&mut self, op: i64, args: [i64; 4]) -> i64 {
            self.state.invoke(op, args, &mut self.bank).unwrap()
        }
        fn data(&mut self, off: usize, b: &[u8]) -> i64 {
            self.bank[off..off + b.len()].copy_from_slice(b);
            b.len() as i64
        }
        fn descriptor(&mut self, p: usize, o: i64, n: i64) {
            self.bank[p..p + 8].copy_from_slice(&o.to_le_bytes());
            self.bank[p + 8..p + 16].copy_from_slice(&n.to_le_bytes());
        }
        fn meta(&self) -> (i64, i64) {
            (
                i64::from_le_bytes(self.bank[10000..10008].try_into().unwrap()),
                i64::from_le_bytes(self.bank[10008..10016].try_into().unwrap()),
            )
        }
        fn receive(&mut self, h: i64, cap: i64) -> i64 {
            self.op(768, [h, 9000, cap, 10000])
        }
        fn listen(&mut self, tls: bool) -> (i64, String) {
            let n = self.data(0, b"127.0.0.1:0");
            let listener = if tls {
                self.data(100, &(CERT.len() as u32).to_le_bytes());
                self.data(104, CERT);
                let k = self.data(4096, KEY);
                self.descriptor(8192, 100, 4 + CERT.len() as i64);
                self.descriptor(8208, 4096, k);
                self.op(762, [0, n, 8192, 8208])
            } else {
                self.op(761, [0, n, 0, 0])
            };
            assert!(listener > 0, "listener {listener}");
            let n = self.op(772, [listener, 0, 128, 0]);
            assert!(n > 0);
            (
                listener,
                String::from_utf8(self.bank[..n as usize].to_vec()).unwrap(),
            )
        }
        fn connect(&mut self, url: &str, ca: bool, ms: i64) -> i64 {
            let n = self.data(0, url.as_bytes());
            let desc = if ca {
                let n = self.data(5000, CA);
                self.descriptor(8192, 5000, n);
                8192
            } else {
                -1
            };
            self.op(760, [0, n, ms, desc])
        }
    }
    fn exchange(tls: bool) {
        let mut server = H::new();
        let (listener, address) = server.listen(tls);
        assert_eq!(server.op(763, [listener, 20, 0, 0]), TIMEOUT);
        let worker = thread::spawn(move || {
            let h = server.op(763, [listener, 5000, 0, 0]);
            assert!(h > 0, "accept {h}");
            assert_eq!(server.op(778, [h, 0, 128, 0]), 9);
            assert_eq!(&server.bank[..9], b"/room?q=1");
            assert_eq!(server.receive(h, 2), CAPACITY);
            assert_eq!(server.op(769, [h, 0, 0, 0]), 4);
            assert_eq!(server.op(769, [h, 9000, 3, 0]), 3);
            assert_eq!(server.op(769, [h, 0, 0, 0]), 1);
            assert_eq!(server.op(769, [h, 9003, 3, 0]), 1);
            assert_eq!(server.op(769, [h, 0, 0, 0]), 0);
            assert_eq!(&server.bank[9000..9004], "olá".as_bytes());
            let n = server.data(0, &[0, 255, 128, 1]);
            assert_eq!(server.op(765, [h, 0, n, 0]), 4);
            assert_eq!(server.receive(h, 32), 4);
            assert_eq!(server.meta(), (3, 0));
            assert_eq!(&server.bank[9000..9004], b"ping");
            assert_eq!(server.op(776, [h, 0, 0, 0]), 0);
            let n = server.data(0, b"extra");
            assert_eq!(server.op(767, [h, 0, n, 0]), 5);
            assert_eq!(server.receive(h, 32), 3);
            assert_eq!(server.meta(), (5, 1000));
            assert_eq!(&server.bank[9000..9003], b"bye");
            assert!(matches!(server.op(776, [h, 0, 0, 0]), 0 | CLOSED));
            assert_eq!(server.op(771, [h, 0, 0, 0]), 0);
            assert_eq!(server.op(771, [listener, 0, 0, 0]), 0);
        });
        let mut client = H::new();
        let url = format!("{}://{address}/room?q=1", if tls { "wss" } else { "ws" });
        let h = client.connect(&url, tls, 5000);
        assert!(h > 0, "connect {h}");
        assert_eq!(client.op(774, [h, 30, 0, 0]), 0);
        assert_eq!(client.receive(h, 32), TIMEOUT);
        assert_eq!(client.op(774, [h, 3000, 0, 0]), 0);
        let n = client.data(0, "olá".as_bytes());
        assert_eq!(client.op(764, [h, 0, n, 0]), 4);
        assert_eq!(client.receive(h, 32), 4);
        assert_eq!(client.meta(), (2, 0));
        assert_eq!(&client.bank[9000..9004], &[0, 255, 128, 1]);
        let n = client.data(0, b"ping");
        assert_eq!(client.op(766, [h, 0, n, 0]), 4);
        assert_eq!(client.receive(h, 32), 4);
        assert_eq!(client.meta(), (4, 0));
        assert_eq!(&client.bank[9000..9004], b"ping");
        assert_eq!(client.receive(h, 32), 5);
        assert_eq!(client.meta(), (4, 0));
        let n = client.data(0, b"bye");
        assert_eq!(client.op(770, [h, 1005, 0, n]), INVALID);
        assert_eq!(client.op(770, [h, 1000, 0, n]), 0);
        assert_eq!(client.op(777, [h, 0, 0, 0]), 1);
        assert_eq!(client.receive(h, 32), 3);
        assert_eq!(client.meta(), (5, 1000));
        assert_eq!(client.op(771, [h, 0, 0, 0]), 0);
        assert_eq!(client.op(777, [h, 0, 0, 0]), HANDLE);
        worker.join().unwrap();
    }
    #[test]
    fn actual_plain_ws_frames_and_timeout() {
        exchange(false);
    }
    #[test]
    fn actual_verified_wss_frames_and_timeout() {
        exchange(true);
    }
    #[test]
    fn a_message_larger_than_the_bank_comes_in_parts() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let sent: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let copy = sent.clone();
        let worker = thread::spawn(move || {
            let mut ws = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            ws.send(Message::Binary(copy.into())).unwrap();
            ws.send(Message::Text("after".into())).unwrap();
            let _ = ws.read();
        });
        let mut client = H::new();
        let h = client.connect(&format!("ws://{address}/"), false, 5000);
        assert!(h > 0, "connect {h}");
        assert_eq!(client.receive(h, 32), CAPACITY);
        assert_eq!(client.op(769, [h, 0, 0, 0]), sent.len() as i64);
        let mut got = Vec::new();
        loop {
            let n = client.op(769, [h, 20000, 500_000, 0]) as usize;
            if n == 0 {
                break;
            }
            got.extend_from_slice(&client.bank[20000..20000 + n]);
        }
        assert!(got == sent);
        assert_eq!(client.receive(h, 32), 5, "the connection goes on");
        assert_eq!(&client.bank[9000..9005], b"after");
        client.op(771, [h, 0, 0, 0]);
        worker.join().unwrap();
    }
    #[test]
    fn connect_with_headers() {
        let mut server = H::new();
        let (listener, address) = server.listen(false);
        let worker = thread::spawn(move || {
            let h = server.op(763, [listener, 5000, 0, 0]);
            assert!(h > 0, "accept {h}");
            assert_eq!(server.op(778, [h, 0, 128, 0]), 5);
            assert_eq!(&server.bank[..5], b"/chat");
        });
        let mut client = H::new();
        let n = client.data(0, format!("ws://{address}/chat").as_bytes());
        let hn = client.data(4000, b"Origin: https://example.test\nUser-Agent: mikasa\n");
        client.descriptor(8192, 4000, hn);
        let h = client.op(779, [0, n, 5000, 8192]);
        assert!(h > 0, "connect {h}");
        worker.join().unwrap();
        for bad in [&b"no colon"[..], b"Sec-WebSocket-Key: x", b"Host: other"] {
            let hn = client.data(4000, bad);
            client.descriptor(8192, 4000, hn);
            assert_eq!(client.op(779, [0, n, 200, 8192]), INVALID);
        }
    }
    #[test]
    fn rejects_untrusted_tls_and_invalid_ranges() {
        let mut server = H::new();
        let (l, addr) = server.listen(true);
        let worker = thread::spawn(move || {
            assert!(server.op(763, [l, 5000, 0, 0]) < 0);
        });
        let mut client = H::new();
        let result = client.connect(&format!("wss://{addr}/"), false, 5000);
        assert_eq!(result, TLS);
        worker.join().unwrap();
        assert_eq!(
            client.connect("ws://user:pwd@localhost:1", false, 10),
            INVALID
        );
        assert_eq!(client.connect("ws://localhost:1", true, 10), INVALID);
        assert!(client
            .state
            .invoke(768, [1, 0, 5, -1], &mut client.bank)
            .is_err());
        assert_eq!(client.op(768, [1, 0, 5, 0]), INVALID);
    }
}
