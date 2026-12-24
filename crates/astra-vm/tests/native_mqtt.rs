//! Real MQTT clients with a local broker (no internet).
#[path = "../src/native_services/mqtt.rs"]
mod mqtt;

use mqtt::MqttState;
use std::{
    env, fs,
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

fn put(bank: &mut [u8], at: usize, bytes: &[u8]) -> (i64, i64) {
    bank[at..at + bytes.len()].copy_from_slice(bytes);
    (at as i64, bytes.len() as i64)
}
fn descriptor(bank: &mut [u8], offset: usize, words: &[i64]) {
    for (slot, word) in bank[offset..offset + words.len() * 8]
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(words)
    {
        slot.copy_from_slice(&word.to_le_bytes());
    }
}
fn connect(bank: &mut [u8], host: &str, port: u16, tls: bool, ca: &[u8], ms: i64, id: &str) {
    let (h, hl) = put(bank, 512, host.as_bytes());
    let (i, il) = put(bank, 800, id.as_bytes());
    let (ca_off, ca_len) = put(bank, 1024, ca);
    descriptor(
        bank,
        0,
        &[
            h,
            hl,
            port.into(),
            i,
            il,
            i64::from(tls),
            0,
            0,
            0,
            0,
            ms,
            5,
            ca_off,
            ca_len,
        ],
    );
}
fn call(s: &mut MqttState, bank: &mut [u8], op: i64, args: [i64; 4]) -> i64 {
    s.invoke(op, args, bank).unwrap()
}

#[test]
fn invalid_offsets_handles_and_tls_configuration() {
    let mut s = MqttState::default();
    let mut bank = vec![0; 4096];
    assert_eq!(call(&mut s, &mut bank, 300, [-1, 0, 0, 0]), -1);
    assert_eq!(call(&mut s, &mut bank, 300, [i64::MAX, 0, 0, 0]), -1);
    assert_eq!(call(&mut s, &mut bank, 304, [11, 0, 0, 0]), -2);
    assert!(s.invoke(399, [0; 4], &mut bank).is_err());
    connect(
        &mut bank,
        "127.0.0.1",
        1883,
        true,
        b"not a certificate",
        100,
        "invalid",
    );
    assert_eq!(call(&mut s, &mut bank, 300, [0; 4]), -1);
}
#[test]
fn stalled_tcp_connack_has_a_bounded_wait() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let fake = thread::spawn(move || {
        let (_socket, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_millis(800));
    });
    let mut s = MqttState::default();
    let mut bank = vec![0; 4096];
    connect(&mut bank, "127.0.0.1", port, false, b"", 150, "stalled");
    let then = Instant::now();
    assert_eq!(call(&mut s, &mut bank, 300, [0; 4]), -3);
    assert!(then.elapsed() < Duration::from_millis(700));
    fake.join().unwrap();
}

#[test]
fn broker_refusal_is_reported_as_rejected_without_a_handle() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut header = [0u8; 2];
        socket.read_exact(&mut header).unwrap();
        assert_eq!(header[0], 0x10); // CONNECT
        assert_eq!(header[1] & 0x80, 0); // short fixture
        let mut body = vec![0u8; header[1] as usize];
        socket.read_exact(&mut body).unwrap();
        assert_eq!(&body[..7], b"\0\x04MQTT\x04");
        socket.write_all(&[0x20, 0x02, 0, 5]).unwrap(); // not authorized
    });
    let mut s = MqttState::default();
    let mut bank = vec![0; 4096];
    connect(&mut bank, "127.0.0.1", port, false, b"", 1500, "denied");
    assert_eq!(call(&mut s, &mut bank, 300, [0; 4]), -5);
    assert_eq!(call(&mut s, &mut bank, 308, [1, 0, 0, 0]), -2);
    peer.join().unwrap();
}

fn roundtrip(host: &str, port: u16, tls: bool, root: &[u8]) {
    let mut s = MqttState::default();
    let mut bank = vec![0; 256 * 1024];
    connect(
        &mut bank,
        host,
        port,
        tls,
        root,
        3000,
        "mikasa-test-client-sub",
    );
    let sub = call(&mut s, &mut bank, 300, [0; 4]);
    assert!(sub > 0, "connect subscriber returned {sub}");
    connect(
        &mut bank,
        host,
        port,
        tls,
        root,
        3000,
        "mikasa-test-client-pub",
    );
    let publisher = call(&mut s, &mut bank, 300, [0; 4]);
    assert!(publisher > 0, "connect publisher returned {publisher}");
    assert_ne!(sub, publisher);
    let (to, tl) = put(&mut bank, 8192, b"mikasa/testing/binary");
    assert_eq!(call(&mut s, &mut bank, 302, [sub, to, tl, 2]), 2);
    assert_eq!(call(&mut s, &mut bank, 306, [sub, 0, 0, 0]), 1);
    let bytes = [0, 0xff, 0xfe, 13, 10, 0, 7, 0x81, 42];
    let (po, pl) = put(&mut bank, 8300, &bytes);
    for q in 0..=2 {
        descriptor(&mut bank, 128, &[to, tl, po, pl, q, 0]);
        assert_eq!(call(&mut s, &mut bank, 304, [publisher, 128, 0, 0]), 1);
        // Too-small buffer preserves entire queued publication.
        assert_eq!(call(&mut s, &mut bank, 305, [sub, 9000, 1, 1000]), -6);
        let expected = 32 + tl + pl;
        assert_eq!(
            call(&mut s, &mut bank, 305, [sub, 9000, 256, 1000]),
            expected
        );
        let out = &bank[9000..9000 + expected as usize];
        let values: Vec<i64> = out[..32]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| i64::from_le_bytes(*b))
            .collect();
        assert_eq!(values, vec![tl, pl, q, 0]);
        assert_eq!(&out[32..32 + tl as usize], b"mikasa/testing/binary");
        assert_eq!(&out[32 + tl as usize..], &bytes);
    }
    assert_eq!(call(&mut s, &mut bank, 301, [sub, 0, 0, 0]), 1);
    assert_eq!(call(&mut s, &mut bank, 308, [sub, 0, 0, 0]), 0);
    assert_eq!(call(&mut s, &mut bank, 306, [sub, 0, 0, 0]), -7);
    assert_eq!(call(&mut s, &mut bank, 307, [sub, 0, 0, 0]), 1);
    descriptor(&mut bank, 128, &[to, tl, po, pl, 1, 0]);
    assert_eq!(call(&mut s, &mut bank, 304, [publisher, 128, 0, 0]), 1);
    assert_eq!(
        call(&mut s, &mut bank, 305, [sub, 9000, 256, 1500]),
        32 + tl + pl
    );
    assert_eq!(call(&mut s, &mut bank, 303, [sub, to, tl, 0]), 1);
    assert_eq!(call(&mut s, &mut bank, 304, [publisher, 128, 0, 0]), 1);
    assert_eq!(call(&mut s, &mut bank, 305, [sub, 9000, 256, 300]), 0);
    assert_eq!(call(&mut s, &mut bank, 302, [sub, to, tl, 3]), -1);
    assert_eq!(call(&mut s, &mut bank, 309, [sub, 0, 0, 0]), 1);
    assert_eq!(call(&mut s, &mut bank, 308, [sub, 0, 0, 0]), -2);
    assert_eq!(call(&mut s, &mut bank, 309, [publisher, 0, 0, 0]), 1);
}

// Run with a local Mosquitto allowing anonymous clients:
// MIKASA_MQTT_PORT=18883 cargo test --test native_mqtt local_broker -- --ignored
#[test]
#[ignore = "requires an explicitly configured local MQTT broker"]
fn local_broker() {
    let port = env::var("MIKASA_MQTT_PORT")
        .expect("local port")
        .parse()
        .unwrap();
    roundtrip("127.0.0.1", port, false, &[]);
}

// Local broker with server certificate for localhost, signed by the supplied CA.
// No remote broker and no skip-verification path.
#[test]
#[ignore = "requires local TLS MQTT broker and DER CA path"]
fn local_tls_broker() {
    let port = env::var("MIKASA_MQTT_TLS_PORT")
        .expect("local TLS port")
        .parse()
        .unwrap();
    let ca = fs::read(env::var("MIKASA_MQTT_CA_DER").expect("DER CA path")).unwrap();
    roundtrip("localhost", port, true, &ca);
    let mut s = MqttState::default();
    let mut bank = vec![0; 256 * 1024];
    // Correct trust root but wrong DNS/IP identity.
    connect(&mut bank, "127.0.0.1", port, true, &ca, 3000, "bad-name");
    assert_eq!(call(&mut s, &mut bank, 300, [0; 4]), -4);
    // Public roots cannot trust the local CA.
    connect(&mut bank, "localhost", port, true, &[], 3000, "bad-root");
    assert_eq!(call(&mut s, &mut bank, 300, [0; 4]), -4);
}
