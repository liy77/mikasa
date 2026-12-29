use rustls::{
    pki_types::{CertificateDer, PrivateKeyDer, ServerName},
    ClientConfig, ClientConnection, Connection, RootCertStore, ServerConfig, ServerConnection,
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

#[path = "http_client.rs"]
mod http_client;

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
const TLS_ERROR: i64 = -12;
const MAX_HANDLES: usize = 1024;
const MAX_CERT: usize = 65536;
const MAX_CHAIN: usize = 16;
const MAX_ROOTS: usize = 512;
const MAX_MS: i64 = 86_400_000;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const TLS_CHUNK: usize = 16384;

#[derive(Clone)]
struct ClientOptions {
    roots: RootCertStore,
    alpn: Vec<Vec<u8>>,
}
struct TlsStream {
    conn: Connection,
    socket: TcpStream,
    read_timeout: Option<Duration>,
    write_timeout: Option<Duration>,
    closed_write: bool,
    poisoned: bool,
}

enum Handle {
    Client(ClientOptions),
    Server(Arc<ServerConfig>),
    Listener(TcpListener, Arc<ServerConfig>),
    Stream(Box<TlsStream>),
}

#[derive(Default)]
pub(crate) struct TlsState {
    table: BTreeMap<i64, Handle>,
    next: i64,
    http: http_client::HttpState,
}

fn range(bank: &[u8], off: i64, len: i64) -> Result<Range<usize>, String> {
    let a = usize::try_from(off).map_err(|_| "invalid TLS buffer offset")?;
    let n = usize::try_from(len).map_err(|_| "invalid TLS buffer length")?;
    let b = a
        .checked_add(n)
        .filter(|&b| b <= bank.len())
        .ok_or("TLS buffer range out of bounds")?;
    Ok(a..b)
}
fn put(bank: &mut [u8], r: Range<usize>, bytes: &[u8]) -> i64 {
    if bytes.len() > r.len() {
        return TOO_SMALL;
    }
    bank[r.start..r.start + bytes.len()].copy_from_slice(bytes);
    bytes.len() as i64
}
fn text(bank: &[u8], r: Range<usize>) -> Result<&str, i64> {
    if r.is_empty() || r.len() > 1024 {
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
fn duration(ms: i64) -> Result<Option<Duration>, i64> {
    match ms {
        0 => Ok(None),
        1..=MAX_MS => Ok(Some(Duration::from_millis(ms as u64))),
        _ => Err(INVALID),
    }
}
fn deadline(time: Option<Duration>) -> Option<Instant> {
    time.map(|d| Instant::now() + d)
}
fn remaining(end: Option<Instant>) -> io::Result<Option<Duration>> {
    match end {
        Some(end) => end
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .map(Some)
            .ok_or_else(|| io::ErrorKind::TimedOut.into()),
        None => Ok(None),
    }
}
fn err(e: &io::Error) -> i64 {
    use io::ErrorKind::*;
    match e.kind() {
        TimedOut | WouldBlock => TIMEOUT,
        ConnectionRefused => REFUSED,
        AddrInUse | AddrNotAvailable => ADDRESS,
        ConnectionAborted | ConnectionReset | NotConnected | BrokenPipe => DISCONNECTED,
        PermissionDenied => PERMISSION,
        InvalidInput => INVALID,
        InvalidData | UnexpectedEof => TLS_ERROR,
        _ => FAIL,
    }
}
fn connect(addr: &str, end: Option<Instant>) -> io::Result<TcpStream> {
    let mut last = io::Error::from(io::ErrorKind::AddrNotAvailable);
    for addr in addr.to_socket_addrs()? {
        let result = match remaining(end)? {
            Some(time) => TcpStream::connect_timeout(&addr, time),
            None => TcpStream::connect(addr),
        };
        match result {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}
fn accept(listener: &TcpListener, end: Option<Instant>) -> io::Result<TcpStream> {
    loop {
        match listener.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false)?;
                return Ok(s);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                let wait = remaining(end)?.unwrap_or(Duration::from_millis(2));
                thread::sleep(wait.min(Duration::from_millis(2)));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}
fn cert(bytes: &[u8]) -> Result<CertificateDer<'static>, i64> {
    if bytes.is_empty() || bytes.len() > MAX_CERT {
        return Err(INVALID);
    }
    Ok(CertificateDer::from(bytes.to_vec()))
}
fn key(bytes: &[u8]) -> Result<PrivateKeyDer<'static>, i64> {
    if bytes.is_empty() || bytes.len() > MAX_CERT {
        return Err(INVALID);
    }
    PrivateKeyDer::try_from(bytes.to_vec()).map_err(|_| TLS_ERROR)
}
fn alpn(bytes: &[u8]) -> Result<Vec<Vec<u8>>, i64> {
    if bytes.len() > 4096 {
        return Err(INVALID);
    }
    let mut protocols = Vec::new();
    let mut input = bytes;
    while let Some((&n, tail)) = input.split_first() {
        if n == 0 || tail.len() < n as usize {
            return Err(INVALID);
        }
        let (proto, rest) = tail.split_at(n as usize);
        if protocols.iter().any(|p: &Vec<u8>| p == proto) {
            return Err(INVALID);
        }
        protocols.push(proto.to_vec());
        input = rest;
    }
    Ok(protocols)
}
fn cert_chain(bytes: &[u8]) -> Result<Vec<CertificateDer<'static>>, i64> {
    let mut chain = Vec::new();
    let mut cursor = bytes;
    while !cursor.is_empty() {
        if cursor.len() < 4 || chain.len() == MAX_CHAIN {
            return Err(INVALID);
        }
        let n = u32::from_le_bytes(cursor[..4].try_into().unwrap()) as usize;
        cursor = &cursor[4..];
        if n > cursor.len() {
            return Err(INVALID);
        }
        chain.push(cert(&cursor[..n])?);
        cursor = &cursor[n..];
    }
    if chain.is_empty() {
        return Err(INVALID);
    }
    Ok(chain)
}
fn server_config(
    certs: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
) -> Result<Arc<ServerConfig>, i64> {
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| TLS_ERROR)?
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .map_err(|_| TLS_ERROR)?;
    Ok(Arc::new(config))
}
fn client_config(opt: ClientOptions) -> Result<Arc<ClientConfig>, i64> {
    if opt.roots.is_empty() {
        return Err(INVALID);
    }
    let mut config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| TLS_ERROR)?
            .with_root_certificates(opt.roots)
            .with_no_client_auth();
    config.alpn_protocols = opt.alpn;
    Ok(Arc::new(config))
}

impl TlsStream {
    fn handshake(
        mut conn: Connection,
        socket: TcpStream,
        end: Option<Instant>,
    ) -> io::Result<Self> {
        conn.set_buffer_limit(Some(65536));
        let mut this = Self {
            conn,
            socket,
            read_timeout: Some(DEFAULT_TIMEOUT),
            write_timeout: Some(DEFAULT_TIMEOUT),
            closed_write: false,
            poisoned: false,
        };
        while this.conn.is_handshaking() {
            this.flush(end)?;
            if this.conn.is_handshaking() && this.receive(end)? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        this.flush(end)?;
        Ok(this)
    }
    fn flush(&mut self, end: Option<Instant>) -> io::Result<()> {
        while self.conn.wants_write() {
            self.socket.set_write_timeout(remaining(end)?)?;
            match self.conn.write_tls(&mut self.socket) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    fn receive(&mut self, end: Option<Instant>) -> io::Result<usize> {
        loop {
            self.socket.set_read_timeout(remaining(end)?)?;
            let n = match self.conn.read_tls(&mut self.socket) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if let Err(e) = self.conn.process_new_packets() {
                // Best-effort fatal alert; never mask verification failure.
                let _ = self.flush(end);
                return Err(io::Error::new(io::ErrorKind::InvalidData, e));
            }
            return Ok(n);
        }
    }
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.poisoned {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if out.is_empty() {
            return Ok(0);
        }
        let read_end = deadline(self.read_timeout);
        loop {
            match self.conn.reader().read(out) {
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => {
                    self.poisoned = true;
                    return Err(e);
                }
            }
            // Flush pending TLS control records using the read deadline too.
            self.flush(read_end)?;
            match self.receive(read_end) {
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    return Err(e)
                }
                Err(e) => {
                    self.poisoned = true;
                    return Err(e);
                }
            }
        }
    }
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.poisoned || self.closed_write {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if data.is_empty() {
            return Ok(0);
        }
        let write_end = deadline(self.write_timeout);
        self.flush(write_end)?;
        let n = self
            .conn
            .writer()
            .write(&data[..data.len().min(TLS_CHUNK)])?;
        // A failed flush after accepting plaintext has ambiguous delivery.
        // Refuse further I/O instead of allowing accidental duplicate writes.
        if let Err(e) = self.flush(write_end) {
            self.poisoned = true;
            return Err(e);
        }
        Ok(n)
    }
    fn shutdown(&mut self) -> io::Result<()> {
        if self.poisoned {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if !self.closed_write {
            self.conn.send_close_notify();
            self.closed_write = true;
        }
        self.flush(deadline(self.write_timeout))
    }
}

impl TlsState {
    pub(super) fn http_request(&self, id: i64) -> Option<mikasa_http::HttpRequest> {
        self.http.request_copy(id)
    }

    pub(super) fn http_keep(&mut self, response: mikasa_http::HttpResponse) -> i64 {
        self.http.keep(response)
    }

    pub(super) fn http_summary(&self, id: i64) -> Option<[i64; 3]> {
        self.http.summary(id)
    }

    pub(super) fn https_config(&self, id: i64) -> Result<ServerConfig, i64> {
        match self.table.get(&id) {
            Some(Handle::Server(config)) => Ok((**config).clone()),
            _ => Err(BAD_HANDLE),
        }
    }

    fn can_insert(&self) -> bool {
        self.table.len() < MAX_HANDLES && self.next < i64::MAX
    }
    fn insert(&mut self, handle: Handle) -> i64 {
        if !self.can_insert() {
            return LIMIT;
        }
        self.next += 1;
        self.table.insert(self.next, handle);
        self.next
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if (650..700).contains(&op) {
            return self.http.invoke(op, args, bank);
        }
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
            600 => {
                let roots = match a {
                    0 => RootCertStore::empty(),
                    1 => RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
                    _ => return Ok(INVALID),
                };
                self.insert(Handle::Client(ClientOptions {
                    roots,
                    alpn: Vec::new(),
                }))
            }
            601 => {
                let r = range(bank, b, c)?;
                let certificate = valid!(cert(&bank[r]));
                match self.table.get_mut(&a) {
                    Some(Handle::Client(opt)) if opt.roots.len() < MAX_ROOTS => {
                        opt.roots.add(certificate).map(|_| 0).unwrap_or(TLS_ERROR)
                    }
                    Some(Handle::Client(_)) => LIMIT,
                    _ => BAD_HANDLE,
                }
            }
            621 => {
                use rustls::pki_types::pem::PemObject;
                let certificates = &bank[range(bank, a, b)?];
                let private = &bank[range(bank, c, d)?];
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                if certificates.len() > MAX_CERT * MAX_CHAIN || private.len() > MAX_CERT {
                    return Ok(LIMIT);
                }
                let mut chain = Vec::new();
                for item in CertificateDer::pem_slice_iter(certificates) {
                    if chain.len() == MAX_CHAIN {
                        return Ok(LIMIT);
                    }
                    let Ok(cert) = item else { return Ok(TLS_ERROR) };
                    if cert.len() > MAX_CERT {
                        return Ok(LIMIT);
                    }
                    chain.push(cert);
                }
                if chain.is_empty() {
                    return Ok(TLS_ERROR);
                }
                let Ok(key) = PrivateKeyDer::from_pem_slice(private) else {
                    return Ok(TLS_ERROR);
                };
                let config = valid!(server_config(chain, key));
                self.insert(Handle::Server(config))
            }
            602 | 619 => {
                let certs = range(bank, a, b)?;
                let private = range(bank, c, d)?;
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let certs = if op == 602 {
                    vec![valid!(cert(&bank[certs]))]
                } else {
                    valid!(cert_chain(&bank[certs]))
                };
                let config = valid!(server_config(certs, valid!(key(&bank[private]))));
                self.insert(Handle::Server(config))
            }
            603 => {
                let r = range(bank, b, c)?;
                let protocols = valid!(alpn(&bank[r]));
                match self.table.get_mut(&a) {
                    Some(Handle::Client(opt)) => {
                        opt.alpn = protocols;
                        0
                    }
                    Some(Handle::Server(conf)) => {
                        Arc::make_mut(conf).alpn_protocols = protocols;
                        0
                    }
                    _ => BAD_HANDLE,
                }
            }
            604 => {
                let r = range(bank, b, c)?;
                let desc = range(bank, d, 24)?;
                let off = i64::from_le_bytes(bank[desc.start..desc.start + 8].try_into().unwrap());
                let len =
                    i64::from_le_bytes(bank[desc.start + 8..desc.start + 16].try_into().unwrap());
                let ms = i64::from_le_bytes(bank[desc.start + 16..desc.end].try_into().unwrap());
                let name_range = range(bank, off, len)?;
                let addr = valid!(text(bank, r));
                let name = valid!(text(bank, name_range));
                let name = valid!(ServerName::try_from(name.to_owned()).map_err(|_| INVALID));
                let end = deadline(valid!(duration(ms)));
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let opt = match self.table.get(&a) {
                    Some(Handle::Client(opt)) => opt.clone(),
                    _ => return Ok(BAD_HANDLE),
                };
                let config = valid!(client_config(opt));
                let conn = valid!(ClientConnection::new(config, name).map_err(|_| TLS_ERROR));
                let socket = match connect(addr, end) {
                    Ok(s) => s,
                    Err(e) => return Ok(err(&e)),
                };
                match TlsStream::handshake(Connection::Client(conn), socket, end) {
                    Ok(stream) => self.insert(Handle::Stream(Box::new(stream))),
                    Err(e) => err(&e),
                }
            }
            605 => {
                let r = range(bank, b, c)?;
                let addr = valid!(text(bank, r));
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let config = match self.table.get(&a) {
                    Some(Handle::Server(c)) => Arc::clone(c),
                    _ => return Ok(BAD_HANDLE),
                };
                match TcpListener::bind(addr).and_then(|s| {
                    s.set_nonblocking(true)?;
                    Ok(s)
                }) {
                    Ok(listener) => self.insert(Handle::Listener(listener, config)),
                    Err(e) => err(&e),
                }
            }
            606 => {
                let end = deadline(valid!(duration(b)));
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let (socket, config) = match self.table.get(&a) {
                    Some(Handle::Listener(s, c)) => (
                        match accept(s, end) {
                            Ok(x) => x,
                            Err(e) => return Ok(err(&e)),
                        },
                        Arc::clone(c),
                    ),
                    _ => return Ok(BAD_HANDLE),
                };
                let conn = valid!(ServerConnection::new(config).map_err(|_| TLS_ERROR));
                match TlsStream::handshake(Connection::Server(conn), socket, end) {
                    Ok(stream) => self.insert(Handle::Stream(Box::new(stream))),
                    Err(e) => err(&e),
                }
            }
            607 | 608 => {
                let r = range(bank, b, c)?;
                match self.table.get_mut(&a) {
                    Some(Handle::Stream(s)) => {
                        let result = if op == 607 {
                            s.read(&mut bank[r])
                        } else {
                            s.write(&bank[r])
                        };
                        result.map(|n| n as i64).unwrap_or_else(|e| err(&e))
                    }
                    _ => BAD_HANDLE,
                }
            }
            609 | 618 => match self.table.get_mut(&a) {
                Some(Handle::Stream(s)) => {
                    let result = if op == 609 {
                        s.shutdown()
                    } else if s.poisoned {
                        Err(io::ErrorKind::NotConnected.into())
                    } else {
                        s.flush(deadline(s.write_timeout))
                    };
                    result.map(|_| 0).unwrap_or_else(|e| err(&e))
                }
                _ => BAD_HANDLE,
            },
            610 => {
                if self.table.remove(&a).is_some() {
                    0
                } else {
                    BAD_HANDLE
                }
            }
            611 | 612 => {
                let r = range(bank, b, c)?;
                let addr: io::Result<SocketAddr> = match (op, self.table.get(&a)) {
                    (611, Some(Handle::Stream(s))) => s.socket.local_addr(),
                    (612, Some(Handle::Stream(s))) => s.socket.peer_addr(),
                    (611, Some(Handle::Listener(s, _))) => s.local_addr(),
                    _ => return Ok(BAD_HANDLE),
                };
                match addr {
                    Ok(addr) => put(bank, r, addr.to_string().as_bytes()),
                    Err(e) => err(&e),
                }
            }
            613 | 614 => {
                let time = valid!(duration(b));
                match self.table.get_mut(&a) {
                    Some(Handle::Stream(s)) => {
                        if op == 613 {
                            s.read_timeout = time;
                        } else {
                            s.write_timeout = time;
                        }
                        0
                    }
                    _ => BAD_HANDLE,
                }
            }
            615 => {
                let r = range(bank, b, c)?;
                match self.table.get(&a) {
                    Some(Handle::Stream(s)) => {
                        put(bank, r, s.conn.alpn_protocol().unwrap_or_default())
                    }
                    _ => BAD_HANDLE,
                }
            }
            616 => match self.table.get(&a) {
                Some(Handle::Stream(s)) => s
                    .conn
                    .protocol_version()
                    .map(|p| i64::from(u16::from(p)))
                    .unwrap_or(TLS_ERROR),
                _ => BAD_HANDLE,
            },
            617 => match self.table.get(&a) {
                Some(Handle::Stream(s)) => s
                    .conn
                    .negotiated_cipher_suite()
                    .map(|p| i64::from(u16::from(p.suite())))
                    .unwrap_or(TLS_ERROR),
                _ => BAD_HANDLE,
            },
            620 => {
                if [b, c, d] != [0; 3] {
                    return Ok(INVALID);
                }
                match self.table.get(&a) {
                    Some(Handle::Client(_)) => 1,
                    Some(Handle::Server(_)) => 2,
                    Some(Handle::Listener(_, _)) => 3,
                    Some(Handle::Stream(_)) => 4,
                    None => BAD_HANDLE,
                }
            }
            _ => return Err(format!("unknown TLS operation {op}")),
        };
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CA: &[u8] = include_bytes!("test_tls/ca.der");
    const CERT: &[u8] = include_bytes!("test_tls/server.der");
    const EXPIRED: &[u8] = include_bytes!("test_tls/expired.der");
    const KEY: &[u8] = include_bytes!("test_tls/test-only-key.der");
    struct Harness {
        state: TlsState,
        bank: Vec<u8>,
    }
    impl Harness {
        fn new() -> Self {
            Self {
                state: TlsState::default(),
                bank: vec![0; 16384],
            }
        }
        fn op(&mut self, op: i64, a: i64, b: i64, c: i64, d: i64) -> i64 {
            self.state.invoke(op, [a, b, c, d], &mut self.bank).unwrap()
        }
        fn server(&mut self, cert: &[u8], chain: bool) -> i64 {
            let len = if chain {
                self.bank[..4].copy_from_slice(&(cert.len() as u32).to_le_bytes());
                self.bank[4..4 + cert.len()].copy_from_slice(cert);
                cert.len() + 4
            } else {
                self.bank[..cert.len()].copy_from_slice(cert);
                cert.len()
            };
            self.bank[4096..4096 + KEY.len()].copy_from_slice(KEY);
            let config = self.op(
                if chain { 619 } else { 602 },
                0,
                len as i64,
                4096,
                KEY.len() as i64,
            );
            assert!(config > 0, "server config {config}");
            config
        }
        fn listen(&mut self, config: i64, addr: &str) -> (i64, String) {
            self.bank[..addr.len()].copy_from_slice(addr.as_bytes());
            let h = self.op(605, config, 0, addr.len() as i64, 0);
            assert!(h > 0, "listen {h}");
            let n = self.op(611, h, 0, 128, 0);
            assert!(n > 0);
            (
                h,
                String::from_utf8(self.bank[..n as usize].to_vec()).unwrap(),
            )
        }
        fn client(&mut self, bundled: bool, ca: bool) -> i64 {
            let h = self.op(600, i64::from(bundled), 0, 0, 0);
            assert!(h > 0);
            if ca {
                self.bank[..CA.len()].copy_from_slice(CA);
                assert_eq!(self.op(601, h, 0, CA.len() as i64, 0), 0);
            }
            h
        }
        fn connect(&mut self, config: i64, addr: &str, name: &str, ms: i64) -> i64 {
            self.bank[..addr.len()].copy_from_slice(addr.as_bytes());
            self.bank[512..512 + name.len()].copy_from_slice(name.as_bytes());
            self.bank[1024..1032].copy_from_slice(&512i64.to_le_bytes());
            self.bank[1032..1040].copy_from_slice(&(name.len() as i64).to_le_bytes());
            self.bank[1040..1048].copy_from_slice(&ms.to_le_bytes());
            self.op(604, config, 0, addr.len() as i64, 1024)
        }
        fn alpn(&mut self, config: i64) {
            self.bank[..5].copy_from_slice(b"\x04mika");
            assert_eq!(self.op(603, config, 0, 5, 0), 0);
        }
        fn inspect(&mut self, h: i64) {
            assert_eq!(self.op(615, h, 0, 128, 0), 4);
            assert_eq!(&self.bank[..4], b"mika");
            assert!(matches!(self.op(616, h, 0, 0, 0), 0x303 | 0x304));
            assert!(self.op(617, h, 0, 0, 0) > 0);
        }
        fn read_exact(&mut self, h: i64, offset: i64, len: i64) {
            let mut count = 0;
            while count < len {
                let n = self.op(607, h, offset + count, len - count, 0);
                assert!(n > 0, "read {n}");
                count += n;
            }
        }
    }
    fn exchange(bind: &str, name: &str, chain: bool) {
        let mut server = Harness::new();
        let config = server.server(CERT, chain);
        assert_eq!(server.op(620, config, 0, 0, 0), 2);
        server.alpn(config);
        let (listener, address) = server.listen(config, bind);
        assert_eq!(server.op(620, listener, 0, 0, 0), 3);
        assert_eq!(server.op(606, listener, 20, 0, 0), TIMEOUT);
        assert_eq!(server.op(610, config, 0, 0, 0), 0);
        assert_eq!(server.op(620, config, 0, 0, 0), BAD_HANDLE);
        assert_eq!(server.op(620, listener, 0, 0, 0), 3);
        let worker = thread::spawn(move || {
            let mut server = server;
            let s = server.op(606, listener, 5000, 0, 0);
            assert!(s > 0, "accept {s}");
            server.inspect(s);
            server.read_exact(s, 2048, 4);
            assert_eq!(&server.bank[2048..2052], &[0, 0xff, 0x80, 1]);
            server.bank[2048..2052].reverse();
            assert_eq!(server.op(608, s, 2048, 4, 0), 4);
            assert_eq!(server.op(618, s, 0, 0, 0), 0);
            assert_eq!(server.op(609, s, 0, 0, 0), 0);
            assert_eq!(server.op(607, s, 2048, 4, 0), 0);
            assert_eq!(server.op(610, s, 0, 0, 0), 0);
        });
        let mut client = Harness::new();
        let config = client.client(false, true);
        assert_eq!(client.op(620, config, 0, 0, 0), 1);
        client.alpn(config);
        let h = client.connect(config, &address, name, 5000);
        assert!(h > 0, "connect {h}");
        assert_eq!(client.op(620, h, 0, 0, 0), 4);
        client.inspect(h);
        assert_eq!(client.op(612, h, 0, 128, 0), address.len() as i64);
        assert_eq!(&client.bank[..address.len()], address.as_bytes());
        assert_eq!(client.op(613, h, 30, 0, 0), 0);
        assert_eq!(client.op(607, h, 2048, 4, 0), TIMEOUT);
        assert_eq!(client.op(613, h, 5000, 0, 0), 0);
        client.bank[2048..2052].copy_from_slice(&[0, 0xff, 0x80, 1]);
        assert_eq!(client.op(608, h, 2048, 4, 0), 4);
        client.read_exact(h, 2048, 4);
        assert_eq!(&client.bank[2048..2052], &[1, 0x80, 0xff, 0]);
        assert_eq!(client.op(607, h, 2048, 4, 0), 0);
        assert_eq!(client.op(609, h, 0, 0, 0), 0);
        assert_eq!(client.op(608, h, 2048, 4, 0), DISCONNECTED);
        assert_eq!(client.op(610, h, 0, 0, 0), 0);
        assert_eq!(client.op(610, h, 0, 0, 0), BAD_HANDLE);
        assert_eq!(client.op(620, h, 0, 0, 0), BAD_HANDLE);
        worker.join().unwrap();
    }
    #[test]
    fn tls_dns_name_and_binary() {
        exchange("127.0.0.1:0", "localhost", false);
    }
    #[test]
    fn tls_ipv4_san_and_chain() {
        exchange("127.0.0.1:0", "127.0.0.1", true);
    }
    #[test]
    fn tls_ipv6_san_if_available() {
        if TcpListener::bind("[::1]:0").is_ok() {
            exchange("[::1]:0", "::1", false);
        } else {
            eprintln!("IPv6 loopback unavailable");
        }
    }
    fn rejected(cert: &[u8], name: &str, bundled: bool, ca: bool) {
        let mut server = Harness::new();
        let config = server.server(cert, false);
        let (listener, address) = server.listen(config, "127.0.0.1:0");
        let worker = thread::spawn(move || {
            let mut server = server;
            assert!(server.op(606, listener, 3000, 0, 0) < 0);
        });
        let mut client = Harness::new();
        let config = client.client(bundled, ca);
        assert_eq!(client.connect(config, &address, name, 3000), TLS_ERROR);
        worker.join().unwrap();
    }
    #[test]
    fn rejects_unknown_ca_expired_certificate_and_wrong_name() {
        rejected(CERT, "localhost", true, false);
        rejected(CERT, "wrong.example", false, true);
        rejected(EXPIRED, "localhost", false, true);
    }
    #[test]
    fn handshake_timeout_and_invalid_buffers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        // A listening socket completes TCP in the backlog but never sends
        // a TLS response. No accept thread can outlive an early timeout.
        let mut h = Harness::new();
        let config = h.client(false, true);
        assert_eq!(h.connect(config, &address, "localhost", 30), TIMEOUT);
        drop(listener);
        assert!(h.state.invoke(607, [1, 0, -1, 0], &mut h.bank).is_err());
        assert!(h.state.invoke(604, [1, 0, 1, 16380], &mut h.bank).is_err());
        assert_eq!(h.op(600, 2, 0, 0, 0), INVALID);
        h.bank[..2].copy_from_slice(&[5, 1]);
        assert_eq!(h.op(603, config, 0, 2, 0), INVALID);
        assert_eq!(h.op(611, 999, 0, 100, 0), BAD_HANDLE);
    }
}
