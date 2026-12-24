use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    ops::Range,
    thread,
    time::{Duration, Instant},
};

const FAIL: i64 = -1;
const BAD_HANDLE: i64 = -2;
const INVALID: i64 = -3;
const TIMEOUT: i64 = -4;
const WOULD_BLOCK: i64 = -5;
const TOO_SMALL: i64 = -6;
const REFUSED: i64 = -7;
const ADDRESS: i64 = -8;
const DISCONNECTED: i64 = -9;
const PERMISSION: i64 = -10;
const LIMIT: i64 = -11;
const MAX_SOCKETS: usize = 1024;
const MAX_ADDRESS: usize = 1024;
const MAX_DATAGRAM: usize = 65535;
const MAX_MS: i64 = 86_400_000;

enum Socket {
    Tcp(TcpStream),
    Listener {
        inner: TcpListener,
        nonblocking: bool,
    },
    Udp(UdpSocket),
}

/// A process-owned socket table; monotonically increasing IDs are not OS descriptors.
#[derive(Default)]
pub(crate) struct NetState {
    sockets: BTreeMap<i64, Socket>,
    next: i64,
    options: BTreeMap<i64, SocketOptions>,
}

#[derive(Default)]
struct SocketOptions {
    read_timeout: bool,
    write_timeout: bool,
    nonblocking: bool,
}

fn err(e: io::Error) -> i64 {
    use io::ErrorKind::*;
    match e.kind() {
        TimedOut => TIMEOUT,
        WouldBlock => WOULD_BLOCK,
        ConnectionRefused => REFUSED,
        AddrInUse | AddrNotAvailable => ADDRESS,
        BrokenPipe | ConnectionAborted | ConnectionReset | NotConnected => DISCONNECTED,
        PermissionDenied => PERMISSION,
        InvalidInput | InvalidData => INVALID,
        _ => FAIL,
    }
}

fn range(bank: &[u8], off: i64, len: i64) -> Result<Range<usize>, String> {
    let start = usize::try_from(off).map_err(|_| "negative or oversized network offset")?;
    let count = usize::try_from(len).map_err(|_| "negative or oversized network length")?;
    let end = start
        .checked_add(count)
        .filter(|&end| end <= bank.len())
        .ok_or("network buffer range out of bounds")?;
    Ok(start..end)
}

fn address(bank: &[u8], r: Range<usize>) -> Result<&str, i64> {
    if r.is_empty() || r.len() > MAX_ADDRESS {
        return Err(INVALID);
    }
    let text = std::str::from_utf8(&bank[r]).map_err(|_| INVALID)?;
    if text
        .bytes()
        .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err(INVALID);
    }
    // Require explicit host:port. The OS resolver handles DNS and IPv6 scope IDs.
    let (host, port) = text.rsplit_once(':').ok_or(INVALID)?;
    if host.is_empty() || port.parse::<u16>().is_err() {
        return Err(INVALID);
    }
    Ok(text)
}

fn duration(ms: i64) -> Result<Option<Duration>, i64> {
    match ms {
        0 => Ok(None),
        1..=MAX_MS => Ok(Some(Duration::from_millis(ms as u64))),
        _ => Err(INVALID),
    }
}

fn put(bank: &mut [u8], r: Range<usize>, bytes: &[u8]) -> i64 {
    if bytes.len() > r.len() {
        return TOO_SMALL;
    }
    bank[r.start..r.start + bytes.len()].copy_from_slice(bytes);
    bytes.len() as i64
}

fn status(r: io::Result<()>) -> i64 {
    r.map(|_| 0).unwrap_or_else(err)
}

fn count(r: io::Result<usize>) -> i64 {
    r.map(|n| n as i64).unwrap_or_else(err)
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    !a.is_empty() && !b.is_empty() && a.start < b.end && b.start < a.end
}

fn descriptor(bank: &[u8], off: i64) -> Result<(Range<usize>, Range<usize>), String> {
    let desc = range(bank, off, 16)?;
    let a = i64::from_le_bytes(bank[desc.start..desc.start + 8].try_into().unwrap());
    let len = i64::from_le_bytes(bank[desc.start + 8..desc.end].try_into().unwrap());
    let text = range(bank, a, len)?;
    Ok((desc, text))
}

fn tcp_connect(text: &str, time: Option<Duration>) -> io::Result<TcpStream> {
    let began = Instant::now();
    let mut last = io::Error::new(io::ErrorKind::AddrNotAvailable, "no address");
    for addr in text.to_socket_addrs()? {
        let result = match time {
            None => TcpStream::connect(addr),
            Some(t) => {
                let left = t
                    .checked_sub(began.elapsed())
                    .filter(|t| !t.is_zero())
                    .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
                TcpStream::connect_timeout(&addr, left)
            }
        };
        match result {
            Ok(stream) => return Ok(stream),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn accept(
    inner: &TcpListener,
    nonblocking: bool,
    timeout: Option<Duration>,
) -> io::Result<TcpStream> {
    let began = Instant::now();
    loop {
        match inner.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                return Ok(stream);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && !nonblocking => {
                let wait = match timeout {
                    Some(t) => t
                        .checked_sub(began.elapsed())
                        .filter(|left| !left.is_zero())
                        .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?
                        .min(Duration::from_millis(2)),
                    None => Duration::from_millis(2),
                };
                thread::sleep(wait);
            }
            Err(e) => return Err(e),
        }
    }
}

fn udp_receive(
    udp: &UdpSocket,
    peek: bool,
    bank: &mut [u8],
    data: Range<usize>,
    source: Option<(Range<usize>, Range<usize>)>,
) -> i64 {
    // Never let the OS silently truncate a datagram to the caller's capacity.
    let mut packet = vec![0; MAX_DATAGRAM];
    let received = if peek {
        udp.peek_from(&mut packet)
    } else {
        udp.recv_from(&mut packet)
    };
    match received {
        Err(e) => err(e),
        Ok((n, addr)) => {
            let addr = addr.to_string();
            if n > data.len() || source.as_ref().is_some_and(|(_, r)| addr.len() > r.len()) {
                return TOO_SMALL;
            }
            bank[data.start..data.start + n].copy_from_slice(&packet[..n]);
            if let Some((desc, text)) = source {
                put(bank, text, addr.as_bytes());
                bank[desc.start + 8..desc.end].copy_from_slice(&(addr.len() as i64).to_le_bytes());
            }
            n as i64
        }
    }
}

impl NetState {
    fn can_insert(&self) -> bool {
        self.sockets.len() < MAX_SOCKETS && self.next < i64::MAX
    }

    fn insert(&mut self, result: io::Result<Socket>) -> i64 {
        match result {
            Err(e) => err(e),
            Ok(socket) => {
                if !self.can_insert() {
                    return LIMIT;
                }
                self.next += 1;
                self.sockets.insert(self.next, socket);
                self.options.insert(self.next, SocketOptions::default());
                self.next
            }
        }
    }

    /// Negative values are stable I/O statuses; invalid bank ranges trap via Err.
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        let [a, b, c, d] = args;
        let value = match op {
            100 | 101 | 112 => {
                let r = range(bank, a, b)?;
                let text = match address(bank, r) {
                    Ok(t) => t,
                    Err(e) => return Ok(e),
                };
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                match op {
                    100 => {
                        let timeout = match duration(c) {
                            Ok(t) => t,
                            Err(e) => return Ok(e),
                        };
                        self.insert(tcp_connect(text, timeout).map(Socket::Tcp))
                    }
                    101 => self.insert(TcpListener::bind(text).and_then(|inner| {
                        inner.set_nonblocking(true)?;
                        Ok(Socket::Listener {
                            inner,
                            nonblocking: false,
                        })
                    })),
                    _ => self.insert(UdpSocket::bind(text).map(Socket::Udp)),
                }
            }
            102 => {
                let timeout = match duration(b) {
                    Ok(t) => t,
                    Err(e) => return Ok(e),
                };
                if !self.can_insert() {
                    return Ok(LIMIT);
                }
                let incoming = match self.sockets.get(&a) {
                    Some(Socket::Listener { inner, nonblocking }) => {
                        accept(inner, *nonblocking, timeout)
                    }
                    _ => return Ok(BAD_HANDLE),
                };
                self.insert(incoming.map(Socket::Tcp))
            }
            103 | 104 | 120 => {
                let r = range(bank, b, c)?;
                match self.sockets.get_mut(&a) {
                    Some(Socket::Tcp(tcp)) => match op {
                        103 => count(tcp.read(&mut bank[r])),
                        104 => count(tcp.write(&bank[r])),
                        _ => count(tcp.peek(&mut bank[r])),
                    },
                    _ => BAD_HANDLE,
                }
            }
            105 => {
                let direction = match b {
                    0 => Shutdown::Read,
                    1 => Shutdown::Write,
                    2 => Shutdown::Both,
                    _ => return Ok(INVALID),
                };
                match self.sockets.get(&a) {
                    Some(Socket::Tcp(tcp)) => status(tcp.shutdown(direction)),
                    _ => BAD_HANDLE,
                }
            }
            106 => {
                if self.sockets.remove(&a).is_some() {
                    self.options.remove(&a);
                    0
                } else {
                    BAD_HANDLE
                }
            }
            107 | 108 => {
                let r = range(bank, b, c)?;
                let addr: io::Result<SocketAddr> = match (op, self.sockets.get(&a)) {
                    (107, Some(Socket::Tcp(s))) => s.local_addr(),
                    (108, Some(Socket::Tcp(s))) => s.peer_addr(),
                    (107, Some(Socket::Listener { inner, .. })) => inner.local_addr(),
                    (107, Some(Socket::Udp(s))) => s.local_addr(),
                    (108, Some(Socket::Udp(s))) => s.peer_addr(),
                    _ => return Ok(BAD_HANDLE),
                };
                match addr {
                    Ok(addr) => put(bank, r, addr.to_string().as_bytes()),
                    Err(e) => err(e),
                }
            }
            109 | 110 => {
                let timeout = match duration(b) {
                    Ok(t) => t,
                    Err(e) => return Ok(e),
                };
                match (op, self.sockets.get(&a)) {
                    (109, Some(Socket::Tcp(s))) => status(s.set_read_timeout(timeout)),
                    (110, Some(Socket::Tcp(s))) => status(s.set_write_timeout(timeout)),
                    (109, Some(Socket::Udp(s))) => status(s.set_read_timeout(timeout)),
                    (110, Some(Socket::Udp(s))) => status(s.set_write_timeout(timeout)),
                    _ => BAD_HANDLE,
                }
            }
            111 | 118 | 122 => {
                let value = match b {
                    0 => false,
                    1 => true,
                    _ => return Ok(INVALID),
                };
                match (op, self.sockets.get_mut(&a)) {
                    (111, Some(Socket::Tcp(s))) => status(s.set_nodelay(value)),
                    (118, Some(Socket::Udp(s))) => status(s.set_broadcast(value)),
                    (122, Some(Socket::Tcp(s))) => status(s.set_nonblocking(value)),
                    (122, Some(Socket::Udp(s))) => status(s.set_nonblocking(value)),
                    (122, Some(Socket::Listener { nonblocking, .. })) => {
                        *nonblocking = value;
                        0
                    }
                    _ => BAD_HANDLE,
                }
            }
            113 => {
                let r = range(bank, b, c)?;
                let text = match address(bank, r) {
                    Ok(t) => t,
                    Err(e) => return Ok(e),
                };
                match self.sockets.get(&a) {
                    Some(Socket::Udp(s)) => status(s.connect(text)),
                    _ => BAD_HANDLE,
                }
            }
            114 | 115 | 121 => {
                let data = range(bank, b, c)?;
                match self.sockets.get(&a) {
                    Some(Socket::Udp(s)) if op == 114 => {
                        if data.len() > MAX_DATAGRAM {
                            INVALID
                        } else {
                            count(s.send(&bank[data]))
                        }
                    }
                    Some(Socket::Udp(s)) => udp_receive(s, op == 121, bank, data, None),
                    _ => BAD_HANDLE,
                }
            }
            116 | 117 => {
                let data = range(bank, b, c)?;
                let (desc, addr) = descriptor(bank, d)?;
                if overlaps(&data, &desc) || overlaps(&data, &addr) || overlaps(&desc, &addr) {
                    return Ok(INVALID);
                }
                match self.sockets.get(&a) {
                    Some(Socket::Udp(s)) if op == 116 => {
                        let text = match address(bank, addr) {
                            Ok(t) => t,
                            Err(e) => return Ok(e),
                        };
                        if data.len() > MAX_DATAGRAM {
                            INVALID
                        } else {
                            count(s.send_to(&bank[data], text))
                        }
                    }
                    Some(Socket::Udp(s)) => udp_receive(s, false, bank, data, Some((desc, addr))),
                    _ => BAD_HANDLE,
                }
            }
            119 => {
                let ttl = match u32::try_from(b) {
                    Ok(ttl) if (1..=255).contains(&ttl) => ttl,
                    _ => return Ok(INVALID),
                };
                match self.sockets.get(&a) {
                    Some(Socket::Tcp(s)) => status(s.set_ttl(ttl)),
                    Some(Socket::Udp(s)) => status(s.set_ttl(ttl)),
                    Some(Socket::Listener { inner, .. }) => status(inner.set_ttl(ttl)),
                    _ => BAD_HANDLE,
                }
            }
            123 => {
                let input = range(bank, a, b)?;
                let output = range(bank, c, d)?;
                let text = match address(bank, input) {
                    Ok(t) => t,
                    Err(e) => return Ok(e),
                };
                // Bound memory independently of the amount of DNS results.
                match text.to_socket_addrs() {
                    Ok(it) => {
                        let mut rendered = String::new();
                        for addr in it {
                            use std::fmt::Write as _;
                            let _ = writeln!(rendered, "{addr}");
                            if rendered.len() > output.len() {
                                return Ok(TOO_SMALL);
                            }
                        }
                        if rendered.is_empty() {
                            ADDRESS
                        } else {
                            put(bank, output, rendered.as_bytes())
                        }
                    }
                    Err(e) => err(e),
                }
            }
            124 => match self.sockets.get(&a) {
                Some(Socket::Tcp(s)) => s.ttl().map(i64::from).unwrap_or_else(err),
                Some(Socket::Udp(s)) => s.ttl().map(i64::from).unwrap_or_else(err),
                Some(Socket::Listener { inner, .. }) => {
                    inner.ttl().map(i64::from).unwrap_or_else(err)
                }
                _ => BAD_HANDLE,
            },
            125 => match self.sockets.get(&a) {
                Some(Socket::Tcp(s)) => s.nodelay().map(i64::from).unwrap_or_else(err),
                _ => BAD_HANDLE,
            },
            126 => match self.sockets.get(&a) {
                Some(Socket::Udp(s)) => s.broadcast().map(i64::from).unwrap_or_else(err),
                _ => BAD_HANDLE,
            },
            _ => return Err(format!("unknown native network operation {op}")),
        };
        // Linux reports EAGAIN when SO_RCVTIMEO/SO_SNDTIMEO expires, whereas
        // Windows reports WSAETIMEDOUT. Keep this ABI stable without hiding
        // would-block in nonblocking mode.
        if let Some(options) = self.options.get_mut(&a) {
            if value == 0 {
                match op {
                    109 => options.read_timeout = b != 0,
                    110 => options.write_timeout = b != 0,
                    122 => options.nonblocking = b != 0,
                    _ => {}
                }
            }
            if value == WOULD_BLOCK && !options.nonblocking {
                let timed = match op {
                    103 | 115 | 117 | 120 | 121 => options.read_timeout,
                    104 | 114 | 116 => options.write_timeout,
                    _ => false,
                };
                if timed {
                    return Ok(TIMEOUT);
                }
            }
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Harness {
        net: NetState,
        bank: Vec<u8>,
    }
    impl Harness {
        fn new() -> Self {
            Self {
                net: NetState::default(),
                bank: vec![0; 8192],
            }
        }
        fn op(&mut self, op: i64, a: i64, b: i64, c: i64, d: i64) -> i64 {
            self.net.invoke(op, [a, b, c, d], &mut self.bank).unwrap()
        }
        fn address(&mut self, op: i64, handle: i64) -> String {
            let n = self.op(op, handle, 100, 128, 0);
            assert!(n > 0, "address returned {n}");
            String::from_utf8(self.bank[100..100 + n as usize].to_vec()).unwrap()
        }
        fn text(&mut self, op: i64, text: &str, other: i64) -> i64 {
            self.bank[..text.len()].copy_from_slice(text.as_bytes());
            self.op(op, 0, text.len() as i64, other, 0)
        }
        fn desc(&mut self, addr: i64, len: i64) {
            self.bank[200..208].copy_from_slice(&addr.to_le_bytes());
            self.bank[208..216].copy_from_slice(&len.to_le_bytes());
        }
    }

    fn tcp_roundtrip(bind: &str) {
        let mut h = Harness::new();
        let listener = h.text(101, bind, 0);
        assert!(listener > 0, "listen: {listener}");
        assert_eq!(h.op(102, listener, 20, 0, 0), TIMEOUT);
        assert_eq!(h.op(122, listener, 1, 0, 0), 0);
        assert_eq!(h.op(102, listener, 0, 0, 0), WOULD_BLOCK);
        assert_eq!(h.op(122, listener, 0, 0, 0), 0);
        let address = h.address(107, listener);
        let client = h.text(100, &address, 1000);
        let client2 = h.text(100, &address, 1000);
        assert!(client2 > client && client > listener);
        let server = h.op(102, listener, 1000, 0, 0);
        let server2 = h.op(102, listener, 1000, 0, 0);
        assert!(server2 > server && server > client2);
        assert_eq!(h.address(107, client), h.address(108, server));
        let peer = h.address(108, client);
        assert_eq!(peer, address);
        assert_eq!(h.op(111, client, 1, 0, 0), 0);
        assert_eq!(h.op(125, client, 0, 0, 0), 1);
        if bind.starts_with("127.") {
            assert_eq!(h.op(119, client, 63, 0, 0), 0);
            assert_eq!(h.op(124, client, 0, 0, 0), 63);
        }
        for handle in [client, client2, server, server2] {
            assert_eq!(h.op(109, handle, 1000, 0, 0), 0);
            assert_eq!(h.op(110, handle, 1000, 0, 0), 0);
        }
        h.bank[500..504].copy_from_slice(&[0, 0xff, 0x80, 1]);
        assert_eq!(h.op(104, client, 500, 4, 0), 4);
        assert!(h.op(120, server, 600, 4, 0) > 0);
        let mut read = 0;
        while read < 4 {
            let n = h.op(103, server, 700 + read, 4 - read, 0);
            assert!(n > 0);
            read += n;
        }
        assert_eq!(&h.bank[700..704], &[0, 0xff, 0x80, 1]);
        assert_eq!(h.op(109, server2, 30, 0, 0), 0);
        assert_eq!(h.op(103, server2, 700, 4, 0), TIMEOUT);
        assert_eq!(h.op(122, server2, 1, 0, 0), 0);
        assert_eq!(h.op(103, server2, 700, 4, 0), WOULD_BLOCK);
        assert_eq!(h.op(105, client, 1, 0, 0), 0);
        assert_eq!(h.op(103, server, 700, 4, 0), 0);
        for handle in [client, client2, server, server2, listener] {
            assert_eq!(h.op(106, handle, 0, 0, 0), 0);
            assert_eq!(h.op(106, handle, 0, 0, 0), BAD_HANDLE);
        }
        assert!(h.text(101, bind, 0) > server2);
    }

    #[test]
    fn tcp_ipv4() {
        tcp_roundtrip("127.0.0.1:0");
    }
    #[test]
    fn tcp_ipv6_if_available() {
        if TcpListener::bind("[::1]:0").is_ok() {
            tcp_roundtrip("[::1]:0");
        } else {
            eprintln!("IPv6 loopback not available");
        }
    }

    fn udp_roundtrip(bind: &str) {
        let mut h = Harness::new();
        let left = h.text(112, bind, 0);
        let right = h.text(112, bind, 0);
        assert!(right > left && left > 0);
        let lhs = h.address(107, left);
        let rhs = h.address(107, right);
        for handle in [left, right] {
            assert_eq!(h.op(109, handle, 1000, 0, 0), 0);
            assert_eq!(h.op(110, handle, 1000, 0, 0), 0);
        }
        assert_eq!(h.op(118, left, 1, 0, 0), 0);
        assert_eq!(h.op(126, left, 0, 0, 0), 1);
        h.bank[500..504].copy_from_slice(&[0, 0xff, 0x80, 1]);
        h.bank[300..300 + rhs.len()].copy_from_slice(rhs.as_bytes());
        h.desc(300, rhs.len() as i64);
        assert_eq!(h.op(116, left, 500, 4, 200), 4);
        h.desc(300, 128);
        assert_eq!(h.op(117, right, 700, 20, 200), 4);
        assert_eq!(&h.bank[700..704], &[0, 0xff, 0x80, 1]);
        let n = i64::from_le_bytes(h.bank[208..216].try_into().unwrap());
        assert_eq!(&h.bank[300..300 + n as usize], lhs.as_bytes());

        h.bank[300..300 + rhs.len()].copy_from_slice(rhs.as_bytes());
        assert_eq!(h.op(113, left, 300, rhs.len() as i64, 0), 0);
        h.bank[300..300 + lhs.len()].copy_from_slice(lhs.as_bytes());
        assert_eq!(h.op(113, right, 300, lhs.len() as i64, 0), 0);
        assert_eq!(h.address(108, left), rhs);
        assert_eq!(h.op(114, left, 500, 4, 0), 4);
        h.bank[700..704].fill(0x55);
        assert_eq!(h.op(121, right, 700, 2, 0), TOO_SMALL);
        assert_eq!(&h.bank[700..704], &[0x55; 4]);
        assert_eq!(h.op(121, right, 700, 4, 0), 4);
        assert_eq!(h.op(115, right, 700, 4, 0), 4);
        assert_eq!(h.op(114, left, 500, 4, 0), 4);
        assert_eq!(h.op(115, right, 700, 2, 0), TOO_SMALL);
        assert_eq!(h.op(109, right, 30, 0, 0), 0);
        assert_eq!(h.op(115, right, 700, 4, 0), TIMEOUT);
        assert_eq!(h.op(122, right, 1, 0, 0), 0);
        assert_eq!(h.op(115, right, 700, 4, 0), WOULD_BLOCK);
        assert_eq!(h.op(106, left, 0, 0, 0), 0);
        assert_eq!(h.op(106, right, 0, 0, 0), 0);
    }
    #[test]
    fn udp_ipv4() {
        udp_roundtrip("127.0.0.1:0");
    }
    #[test]
    fn udp_ipv6_if_available() {
        if UdpSocket::bind("[::1]:0").is_ok() {
            udp_roundtrip("[::1]:0");
        } else {
            eprintln!("IPv6 loopback not available");
        }
    }

    #[test]
    fn bounds_invalid_dns_and_closed_handles() {
        let mut h = Harness::new();
        let text = "localhost:80";
        h.bank[..text.len()].copy_from_slice(text.as_bytes());
        let n = h.op(123, 0, text.len() as i64, 100, 128);
        assert!(n > 0);
        let text = std::str::from_utf8(&h.bank[100..100 + n as usize]).unwrap();
        assert!(text
            .lines()
            .any(|a| a.parse::<SocketAddr>().is_ok_and(|a| a.ip().is_loopback())));
        assert_eq!(h.op(123, 0, 12, 100, 0), TOO_SMALL);
        assert_eq!(h.text(101, "127.0.0.1:65536", 0), INVALID);
        assert_eq!(h.op(100, 0, 0, -1, 0), INVALID);
        assert!(h.net.invoke(103, [1, -1, 2, 0], &mut h.bank).is_err());
        assert!(h.net.invoke(117, [1, 0, 1, 8190], &mut h.bank).is_err());
        assert_eq!(h.op(107, 203, 0, 128, 0), BAD_HANDLE);
        assert_eq!(h.op(111, 203, 2, 0, 0), INVALID);
        let udp = h.text(112, "127.0.0.1:0", 0);
        h.desc(200, 16);
        assert_eq!(h.op(117, udp, 600, 20, 200), INVALID);
        h.net.next = i64::MAX;
        assert_eq!(h.text(112, "127.0.0.1:0", 0), LIMIT);
    }
}
