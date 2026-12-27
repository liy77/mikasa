//! Local fixture. The client and server clocks never need synchronization.
use mikasa_http::secure::SecureServer;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::time::{Duration, Instant};

fn gate() {
    let mut message = String::new();
    std::io::stdin().read_line(&mut message).unwrap();
    assert_eq!(message.trim(), "ok");
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let protocol: i64 = args[1].parse().unwrap();
    let size: usize = args[2].parse().unwrap();
    let data = vec![b'x'; size];
    let cert = include_bytes!("../../../crates/astra-vm/src/native_services/test_tls/server.der");
    let key =
        include_bytes!("../../../crates/astra-vm/src/native_services/test_tls/test-only-key.der");
    let config = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(cert.to_vec())],
        PrivateKeyDer::try_from(key.to_vec()).unwrap(),
    )
    .unwrap();
    let server = SecureServer::bind("127.0.0.1:0".parse().unwrap(), config, protocol == 3).unwrap();
    println!("{}", server.address().port());
    let mut connection = None;
    let mut start = Instant::now();
    for i in 0..1101 {
        let r = server
            .accept(Instant::now() + Duration::from_secs(20))
            .unwrap();
        let now = Instant::now();
        assert_eq!(r.protocol, protocol);
        assert_eq!(r.method, "GET");
        assert_eq!(r.path, "/data");
        assert!(r.body.is_empty());
        assert_eq!(*connection.get_or_insert(r.connection_id), r.connection_id);
        if i == 0 {
            println!("connected");
            gate();
        }
        if i == 100 {
            start = now;
        }
        if i == 1100 {
            println!("{}", (now - start).as_nanos());
        }
        r.reply
            .send(200, "application/octet-stream", &data, false)
            .unwrap();
    }
    gate();
}
