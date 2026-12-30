//! Run real localhost QUIC, with no network beyond loopback.
#![cfg(feature = "quic")]
#[path = "../src/native_services/quic.rs"]
mod quic;
use quic::QuicState;
use std::{sync::mpsc, thread};

const CA: &[u8] = include_bytes!("fixtures/quic/ca.der");
const CERT: &[u8] = include_bytes!("fixtures/quic/server.der");
const KEY: &[u8] = include_bytes!("fixtures/quic/server-key.der");
const ALPN: &[u8] = b"mika-quic/1";
const PAYLOAD: &[u8] = &[0, 255, 1, 0, 128, 32, 9, 10, 13, 0, 42];
const TIMEOUT: i64 = 5000;

struct Harness {
    state: QuicState,
    bank: Vec<u8>,
    next: usize,
}
impl Harness {
    fn new() -> Self {
        Self {
            state: QuicState::default(),
            bank: vec![0; 64 * 1024],
            next: 8192,
        }
    }
    fn put(&mut self, bytes: &[u8]) -> (i64, i64) {
        let off = self.next;
        self.bank[off..off + bytes.len()].copy_from_slice(bytes);
        self.next += bytes.len() + 1;
        (off as i64, bytes.len() as i64)
    }
    fn desc(&mut self, fields: &[i64]) -> i64 {
        let bytes: Vec<u8> = fields.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.put(&bytes).0
    }
    fn call(&mut self, op: i64, args: [i64; 4]) -> Result<i64, String> {
        self.state.invoke(op, args, &mut self.bank)
    }
    fn ok(&mut self, op: i64, args: [i64; 4]) -> i64 {
        self.call(op, args)
            .unwrap_or_else(|e| panic!("op {op}: {e}"))
    }
    fn server(&mut self) -> i64 {
        let (a, b) = self.put(b"127.0.0.1:0");
        let (c, d) = self.put(&chain(CERT));
        let (e, f) = self.put(KEY);
        let (g, h) = self.put(ALPN);
        let desc = self.desc(&[a, b, c, d, e, f, g, h]);
        self.ok(400, [desc, 0, 0, 0])
    }
    fn client(&mut self, trust: bool, alpn: &[u8]) -> i64 {
        let (a, b) = self.put(b"127.0.0.1:0");
        let ca = if trust { chain(CA) } else { vec![] };
        let (c, d) = self.put(&ca);
        let (e, f) = self.put(alpn);
        let desc = self.desc(&[a, b, c, d, e, f]);
        self.ok(401, [desc, 0, 0, 0])
    }
    fn address(&mut self, ep: i64) -> Vec<u8> {
        let n = self.ok(402, [ep, 0, 128, 0]) as usize;
        self.bank[..n].to_vec()
    }
    fn connect(&mut self, ep: i64, peer: &[u8], name: &[u8]) -> Result<i64, String> {
        let (a, b) = self.put(peer);
        let (c, d) = self.put(name);
        let desc = self.desc(&[a, b, c, d]);
        self.call(403, [ep, desc, TIMEOUT, 0])
    }
    fn write(&mut self, stream: i64, bytes: &[u8]) {
        let (off, len) = self.put(bytes);
        let mut written = 0;
        while written < len {
            let n = self.ok(414, [stream, off + written, len - written, TIMEOUT]);
            assert!(n > 0);
            written += n;
        }
        self.ok(416, [stream, 0, 0, 0]);
    }
    fn read(&mut self, stream: i64) -> Vec<u8> {
        let mut result = Vec::new();
        loop {
            let n = self.ok(415, [stream, 0, 1024, TIMEOUT]) as usize;
            if n == 0 {
                break;
            }
            result.extend_from_slice(&self.bank[..n]);
            assert!(result.len() < 64 * 1024);
        }
        result
    }
    fn datagram_send(&mut self, conn: i64, bytes: &[u8]) {
        let (off, len) = self.put(bytes);
        assert_eq!(self.ok(420, [conn, off, len, TIMEOUT]), len);
    }
    fn datagram_recv(&mut self, conn: i64) -> Vec<u8> {
        let n = self.ok(421, [conn, 0, 1024, TIMEOUT]) as usize;
        self.bank[..n].to_vec()
    }
}
fn chain(cert: &[u8]) -> Vec<u8> {
    let mut b = (cert.len() as u32).to_le_bytes().to_vec();
    b.extend_from_slice(cert);
    b
}

#[test]
fn real_tls_quic_binary_bidi_uni_datagram_and_cleanup() {
    let (addr_send, addr_recv) = mpsc::channel();
    let (done_send, done_recv) = mpsc::channel();
    let server = thread::spawn(move || {
        let mut h = Harness::new();
        let ep = h.server();
        addr_send.send(h.address(ep)).unwrap();
        let conn = h.ok(404, [ep, TIMEOUT, 0, 0]);
        let bi = h.ok(411, [conn, TIMEOUT, 0, 0]);
        assert_eq!(h.read(bi), PAYLOAD);
        h.write(bi, PAYLOAD);
        h.ok(419, [bi, 0, 0, 0]);
        let uni = h.ok(413, [conn, TIMEOUT, 0, 0]);
        assert!(h
            .call(414, [uni, 0, 1, 100])
            .unwrap_err()
            .contains("writable"));
        assert_eq!(h.read(uni), PAYLOAD);
        h.ok(419, [uni, 0, 0, 0]);
        let uni_back = h.ok(412, [conn, TIMEOUT, 0, 0]);
        h.write(uni_back, PAYLOAD);
        h.ok(419, [uni_back, 0, 0, 0]);
        assert!(h.ok(422, [conn, 0, 0, 0]) >= PAYLOAD.len() as i64);
        let e = h.call(421, [conn, 0, 1, TIMEOUT]).unwrap_err();
        assert!(e.contains("retained"), "{e}");
        assert_eq!(h.datagram_recv(conn), PAYLOAD);
        h.datagram_send(conn, PAYLOAD);
        done_recv
            .recv_timeout(std::time::Duration::from_secs(7))
            .unwrap();
        h.ok(406, [ep, 0, 0, 0]);
        assert!(h.call(405, [conn, 0, 128, 0]).is_err());
        assert!(h.call(402, [ep, 0, 128, 0]).is_err());
    });
    let addr = addr_recv
        .recv_timeout(std::time::Duration::from_secs(7))
        .unwrap();
    let mut h = Harness::new();
    let ep = h.client(true, ALPN);
    assert_eq!(h.ok(423, [ep, 0, 0, 0]), 1);
    let conn = h.connect(ep, &addr, b"localhost").unwrap();
    assert_eq!(h.ok(423, [conn, 0, 0, 0]), 2);
    let n = h.ok(405, [conn, 0, 128, 0]) as usize;
    assert_eq!(&h.bank[..n], addr);
    let bi = h.ok(410, [conn, TIMEOUT, 0, 0]);
    assert_eq!(h.ok(423, [bi, 0, 0, 0]), 3);
    h.write(bi, PAYLOAD);
    assert_eq!(h.read(bi), PAYLOAD);
    h.ok(419, [bi, 0, 0, 0]);
    assert!(h.call(415, [bi, 0, 1, 100]).is_err());
    assert_eq!(h.ok(423, [bi, 0, 0, 0]), -2);
    let uni = h.ok(412, [conn, TIMEOUT, 0, 0]);
    assert!(h
        .call(415, [uni, 0, 1, 100])
        .unwrap_err()
        .contains("readable"));
    h.write(uni, PAYLOAD);
    h.ok(419, [uni, 0, 0, 0]);
    let uni_back = h.ok(413, [conn, TIMEOUT, 0, 0]);
    assert_eq!(h.read(uni_back), PAYLOAD);
    h.ok(419, [uni_back, 0, 0, 0]);
    h.datagram_send(conn, PAYLOAD);
    assert_eq!(h.datagram_recv(conn), PAYLOAD);
    done_send.send(()).unwrap();
    h.ok(407, [conn, 0, 0, 0]);
    assert_eq!(h.ok(423, [conn, 0, 0, 0]), -2);
    h.ok(406, [ep, 0, 0, 0]);
    assert_eq!(h.ok(423, [ep, 0, 0, 0]), -2);
    server.join().unwrap();
}

#[test]
fn untrusted_certificate_wrong_hostname_and_alpn_are_rejected() {
    for (trust, name, alpn) in [
        (false, b"localhost".as_slice(), ALPN),
        (true, b"wrong.example".as_slice(), ALPN),
        (true, b"localhost".as_slice(), b"other-protocol".as_slice()),
    ] {
        let (addr_send, addr_recv) = mpsc::channel();
        let server = thread::spawn(move || {
            let mut h = Harness::new();
            let ep = h.server();
            addr_send.send(h.address(ep)).unwrap();
            assert!(h.call(404, [ep, TIMEOUT, 0, 0]).is_err());
        });
        let addr = addr_recv
            .recv_timeout(std::time::Duration::from_secs(7))
            .unwrap();
        let mut h = Harness::new();
        let ep = h.client(trust, alpn);
        let result = h.connect(ep, &addr, name);
        let error = result.unwrap_err();
        assert!(error.contains("TLS verification"), "{error}");
        assert!(
            !error.contains("timeout"),
            "TLS must reject, not merely time out: {error}"
        );
        server.join().unwrap();
    }
}

#[test]
fn invalid_handles_ranges_and_timeout_are_checked() {
    let mut h = Harness::new();
    assert!(h.call(400, [-1, 0, 0, 0]).unwrap_err().contains("offset"));
    assert!(h
        .call(415, [1, i64::MAX, 64, 100])
        .unwrap_err()
        .contains("range"));
    assert!(h.call(402, [0, 0, 64, 0]).unwrap_err().contains("handle"));
    let ep = h.server();
    assert!(h.call(404, [ep, 0, 0, 0]).unwrap_err().contains("timeout"));
    assert!(h.call(404, [ep, 10, 0, 0]).unwrap_err().contains("timeout"));
    assert!(h.call(402, [ep, 0, 1, 0]).unwrap_err().contains("small"));
    assert!(h.call(406, [ep, -1, 0, 0]).unwrap_err().contains("code"));
    h.ok(406, [ep, 0, 0, 0]);
    let other = h.server();
    assert!(other > ep);
    assert!(h.call(402, [ep, 0, 64, 0]).is_err());
}

/// Launch this ignored test in its own process while a Mikasa client uses the
/// published ephemeral address. The client must open one bidi stream, send
/// PAYLOAD, FIN, read echoed PAYLOAD until EOF, then close its connection.
/// No listener is created unless this test is explicitly selected.
#[test]
#[ignore = "opt-in external Mikasa backend loopback fixture"]
fn mikasa_quic_echo_peer() {
    let address_file = std::env::var_os("MIKASA_QUIC_ADDRESS_FILE")
        .expect("set MIKASA_QUIC_ADDRESS_FILE to a fresh path");
    let mut h = Harness::new();
    let ep = h.server();
    let addr = h.address(ep);
    std::fs::write(address_file, addr).unwrap();
    let conn = h.ok(404, [ep, 60_000, 0, 0]);
    let bi = h.ok(411, [conn, TIMEOUT, 0, 0]);
    let bytes = h.read(bi);
    assert_eq!(bytes, PAYLOAD);
    h.write(bi, &bytes);
    h.ok(419, [bi, 0, 0, 0]);
    // Wait for the client to close, so FIN and echo are not discarded
    // by prematurely closing the server connection.
    let result = h.call(411, [conn, 60_000, 0, 0]);
    let err = result.expect_err("client opened unexpected second stream");
    assert!(!err.contains("timeout"), "client did not close: {err}");
    h.ok(406, [ep, 0, 0, 0]);
}
