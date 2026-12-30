use super::*;
use std::io::{BufRead, BufReader, Read};
use std::net::{TcpListener, TcpStream};

/// Reads one request: its head and its body.
fn read_request(s: &mut BufReader<TcpStream>) -> Option<(String, Vec<u8>)> {
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if s.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        head += &line;
    }
    let long = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; long];
    s.read_exact(&mut body).ok()?;
    Some((head, body))
}

fn answer(head: &str, status: &str, more: &str, body: &[u8]) -> Vec<u8> {
    let mut a = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{more}\r\n",
        body.len()
    )
    .into_bytes();
    if !head.starts_with("HEAD") {
        a.extend_from_slice(body);
    }
    a
}

fn serve(s: TcpStream) {
    let mut out = s.try_clone().unwrap();
    let mut s = BufReader::new(s);
    while let Some((head, body)) = read_request(&mut s) {
        let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
        let said = match path.as_str() {
            "/echo" => {
                let mut said = head.clone().into_bytes();
                said.extend_from_slice(&body);
                answer(&head, "200 OK", "X-Kind: Echo\r\n", &said)
            }
            "/away" => answer(&head, "302 Found", "Location: /echo\r\n", b""),
            "/bad" => answer(&head, "429 Slow", "", b"{\"error\":1}"),
            "/big" => answer(&head, "200 OK", "", &vec![7u8; 900_000]),
            "/cut" => {
                let _ = out.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nhalf");
                return;
            }
            "/silent" => {
                std::thread::sleep(Duration::from_secs(20));
                return;
            }
            "/lines" => {
                let _ = out.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
                for n in 0..3 {
                    let part = format!("data: {n}\r\n\n");
                    let framed = format!("{:x}\r\n{part}\r\n", part.len());
                    if out.write_all(framed.as_bytes()).is_err() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
                b"0\r\n\r\n".to_vec()
            }
            _ => answer(&head, "404 Nothing", "", b""),
        };
        if out.write_all(&said).is_err() {
            return;
        }
    }
}

/// A server that answers by path. Returns its address and how many connections it took.
fn server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let taken = Arc::new(AtomicUsize::new(0));
    let count = taken.clone();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            count.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || serve(s));
        }
    });
    (address, taken)
}

#[test]
fn requests_share_one_connection() {
    let (at, taken) = server();
    for _ in 0..5 {
        let mut q = HttpRequest::post(&format!("{at}/echo"));
        assert_eq!(q.header("X-Two", "a:b"), 0);
        assert_eq!(q.body_text("{}"), 0);
        let r = q.send();
        assert!(r.ok(), "{}", r.status());
        assert_eq!(r.header("x-kind"), Some("Echo"));
        let said = r.text().to_lowercase();
        assert!(said.contains("x-two: a:b") && said.ends_with("{}"));
    }
    assert_eq!(taken.load(Ordering::SeqCst), 1);
}

#[test]
fn split_responses_reuse_the_direct_connection() {
    let (at, taken) = server();
    let q = HttpRequest::get(&format!("{at}/big"));
    for _ in 0..6 {
        let response = q.send();
        assert_eq!(response.status(), 200);
        assert_eq!(response.body_length(), 900_000);
    }
    assert_eq!(taken.load(Ordering::SeqCst), 1);
}

#[test]
fn a_connection_made_ahead_is_used() {
    let (at, taken) = server();
    let ready = HttpRequest::get(&format!("{at}/v1/chat?key=1"))
        .preconnect()
        .unwrap();
    runtime().unwrap().block_on(ready).unwrap();
    assert_eq!(taken.load(Ordering::SeqCst), 1, "HEAD was not sent");
    assert!(HttpRequest::get(&format!("{at}/echo")).send().ok());
    assert_eq!(taken.load(Ordering::SeqCst), 1);
}

#[test]
fn refusals_are_answers_and_redirects_are_opt_in() {
    let (at, _) = server();
    let r = HttpRequest::get(&format!("{at}/bad")).send();
    assert_eq!((r.status(), r.text().as_str()), (429, "{\"error\":1}"));
    let mut away = HttpRequest::get(&format!("{at}/away"));
    assert_eq!(away.send().status(), 302);
    assert_eq!(away.redirects(2), 0);
    let r = away.send();
    assert!(r.ok() && r.final_url().ends_with("/echo"));
    let mut big = HttpRequest::get(&format!("{at}/big"));
    big.limit(1000);
    assert_eq!(big.send().status(), TOO_LARGE);
    assert_eq!(
        HttpRequest::get(&format!("{at}/big")).send().body_length(),
        900_000
    );
}

#[test]
fn lines_arrive_one_by_one() {
    // Require a callback before sending the next chunk. This detects buffering
    // without assuming that the OS will schedule the reader within 100 ms.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let (ack, received) = std::sync::mpsc::channel();
    let peer = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        read_request(&mut BufReader::new(socket.try_clone().unwrap())).unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        for n in 0..3 {
            let part = format!("data: {n}\r\n\n");
            write!(socket, "{:x}\r\n{part}\r\n", part.len()).unwrap();
            received.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        socket.write_all(b"0\r\n\r\n").unwrap();
    });
    let never = AtomicBool::new(false);
    let mut seen = Vec::new();
    let r = HttpRequest::get(&format!("{at}/lines")).send_lines(&never, |l| {
        if !l.is_empty() {
            seen.push(l.to_owned());
            ack.send(()).unwrap();
        }
        true
    });
    peer.join().unwrap();
    assert!(r.ok());
    assert_eq!(seen, ["data: 0", "data: 1", "data: 2"]);
    let (at, _) = server();
    let r = HttpRequest::get(&format!("{at}/bad")).send_lines(&never, |_| true);
    assert_eq!((r.status(), r.text().as_str()), (429, "{\"error\":1}"));
    let r = HttpRequest::get(&format!("{at}/lines")).send_lines(&never, |_| false);
    assert_eq!(r.status(), CANCELLED);
}

#[test]
fn a_silent_server_can_be_cancelled_and_times_out() {
    let (at, _) = server();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        flag.store(true, Ordering::SeqCst);
    });
    let mut q = HttpRequest::get(&format!("{at}/silent"));
    let start = Instant::now();
    assert_eq!(q.send_lines(&cancel, |_| true).status(), CANCELLED);
    assert!(start.elapsed() < Duration::from_millis(400));
    q.timeout(200);
    assert_eq!(q.send().status(), TIMEOUT);
    assert_eq!(
        HttpRequest::get("http://127.0.0.1:1/").send().status(),
        REFUSED
    );
    assert_eq!(HttpRequest::get("no address").send().status(), INVALID);
}

#[test]
fn downloads_are_whole_or_not_there() {
    let (at, _) = server();
    let path = std::env::temp_dir().join(format!("mikasa-http-{}", std::process::id()));
    let mut last = 0;
    let r = HttpRequest::get(&format!("{at}/big")).download(&path, |n, total| {
        assert_eq!(total, Some(900_000));
        last = n;
        true
    });
    assert!(r.ok() && last == 900_000);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 900_000);
    std::fs::remove_file(&path).unwrap();
    let r = HttpRequest::get(&format!("{at}/cut")).download(&path, |_, _| true);
    assert!(r.status() < 0 && !path.exists());
    let r = HttpRequest::get(&format!("{at}/bad")).download(&path, |_, _| true);
    assert!(r.status() == 429 && !path.exists());
}

#[test]
fn many_answers_arrive_side_by_side() {
    // Gate the last two lines on the first line from all 100 requests. A
    // serialized implementation cannot reach the gate even on a fast host.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/lines", listener.local_addr().unwrap());
    let (release, gate) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut sockets = Vec::new();
        for _ in 0..100 {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            read_request(&mut BufReader::new(socket.try_clone().unwrap())).unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\na\r\ndata: 0\r\n\n\r\n",
                )
                .unwrap();
            sockets.push(socket);
        }
        gate.recv_timeout(Duration::from_secs(10)).unwrap();
        for mut socket in sockets {
            socket
                .write_all(b"a\r\ndata: 1\r\n\n\r\na\r\ndata: 2\r\n\n\r\n0\r\n\r\n")
                .unwrap();
        }
    });
    let mut open: Vec<HttpStream> = (0..100).map(|_| HttpRequest::get(&url).start()).collect();
    for stream in &mut open {
        assert_eq!(stream.status(), 200);
        assert_eq!(stream.next_line().as_deref(), Some("data: 0"));
    }
    release.send(()).unwrap();
    for stream in open {
        assert_eq!(stream.finish().text(), "\ndata: 1\r\n\ndata: 2\r\n\n");
    }
    worker.join().unwrap();
    let (at, _) = server();
    let mut silent = HttpRequest::get(&format!("{at}/silent")).start();
    assert_eq!(silent.wait(20), 0);
    let mut stream = HttpRequest::get(&format!("{at}/big")).start();
    while stream.wait(1000) < 2 {}
    let (mut room, mut all) = (vec![0; 70_000], 0);
    loop {
        match stream.read_into(&mut room) {
            0 => break,
            n if n > 0 => all += n,
            n => panic!("{n}"),
        }
    }
    assert_eq!((all, stream.length()), (900_000, Some(900_000)));
}

#[test]
fn appending_keeps_the_unread_suffix_and_existing_bytes() {
    let (at, _) = server();
    let mut stream = HttpRequest::get(&format!("{at}/big")).start();
    let mut bytes = vec![1, 2, 3];
    assert_eq!(stream.append_into(&mut bytes, 0), 0);
    assert_eq!(stream.append_into(&mut bytes, 1), 1);
    let mut next = [0; 2];
    let read = stream.read_into(&mut next);
    assert!(read > 0);
    bytes.extend_from_slice(&next[..read as usize]);
    loop {
        match stream.append_into(&mut bytes, 16 * 1024) {
            0 => break,
            n if (1..=16384).contains(&n) => {}
            n => panic!("unexpected read size {n}"),
        }
    }
    assert_eq!(&bytes[..3], &[1, 2, 3]);
    assert_eq!(bytes.len(), 900_003);
    assert!(bytes[3..].iter().all(|&b| b == 7));
}

#[test]
fn large_bodies_files_forms_and_parts() {
    let (at, _) = server();
    let url = format!("{at}/echo");
    let mut q = HttpRequest::post(&url);
    for _ in 0..30 {
        assert_eq!(q.append_body(&[b'x'; 100_000]), 0);
    }
    let r = q.send();
    assert!(r.body_length() > 3_000_000 && r.text().contains("content-length: 3000000"));

    let path = std::env::temp_dir().join(format!("mikasa-http-up-{}", std::process::id()));
    std::fs::write(&path, vec![b'y'; 700_000]).unwrap();
    assert_eq!(q.body_file(&path), 0);
    for _ in 0..2 {
        let r = q.send();
        assert!(r.text().contains("content-length: 700000") && r.text().ends_with("yyy"));
    }
    std::fs::remove_file(&path).unwrap();
    assert!(q.body_file(&path) < 0);

    let mut q = HttpRequest::post(&url);
    assert_eq!(q.form_field("a b", "1&2"), 0);
    assert_eq!(q.form_field("c", "\u{e9}"), 0);
    let said = q.send().text();
    assert!(said.contains("content-type: application/x-www-form-urlencoded"));
    assert!(said.ends_with("a+b=1%262&c=%C3%A9"));

    let mut q = HttpRequest::post(&url);
    assert_eq!(q.part("note", "", "", b"hello"), 0);
    assert_eq!(q.part("file", "a\"b.png", "image/png", &[1, 2]), 0);
    let said = q.send().text();
    let boundary = said
        .split("boundary=")
        .nth(1)
        .and_then(|s| s.lines().next())
        .unwrap()
        .to_owned();
    assert_eq!(said.matches(&format!("--{boundary}\r\n")).count(), 2);
    assert!(
        said.contains("filename=\"a%22b.png\"\r\nContent-Type: image/png\r\n\r\n\u{1}\u{2}\r\n")
    );
    assert!(said.ends_with(&format!("--{boundary}--\r\n")));

    let mut q = HttpRequest::get(&format!("{at}/none"));
    assert_eq!(q.query("q", "a b&c"), 0);
    assert!(q.send().final_url().ends_with("/none?q=a+b%26c"));
}

#[test]
fn direct_reads_keep_limits_and_updated_queries() {
    let (at, taken) = server();
    let mut q = HttpRequest::get(&format!("{at}/echo"));
    assert!(direct::eligible(&q));
    assert!(q.send().ok());
    assert_eq!(q.query("term", "a b"), 0);
    let reply = q.send();
    assert!(reply.final_url().ends_with("/echo?term=a+b"));
    assert_eq!(reply.status(), 404);
    assert_eq!(q.address("GET", &format!("{at}/echo")), 0);
    let moved = q.send();
    assert_eq!(moved.status(), 200);
    assert!(moved.text().starts_with("GET /echo HTTP/1.1"));
    assert_eq!(taken.load(Ordering::SeqCst), 1);
    let mut q = HttpRequest::get(&format!("{at}/lines"));
    q.limit(9);
    let failed = q.send();
    assert_eq!(failed.status(), TOO_LARGE);
    assert!(failed.bytes().is_empty());
    let short = HttpRequest::get(&format!("{at}/cut")).send();
    assert!(short.status() < 0);
    assert!(short.bytes().is_empty());
}

#[test]
fn direct_driver_excludes_custom_policies_and_nested_runtimes() {
    let (at, _) = server();
    let mut q = HttpRequest::get(&format!("{at}/echo"));
    assert!(!direct::eligible(&HttpRequest::get("https://example.com/")));
    assert!(!direct::eligible(&HttpRequest::post(&at)));
    assert!(!direct::eligible(&HttpRequest::get("file:///tmp/example")));
    runtime().unwrap().block_on(async {
        assert!(q.send().ok());
    });
    q.compressed();
    assert!(!direct::eligible(&q));
    let mut q = HttpRequest::get(&at);
    q.redirects(1);
    assert!(!direct::eligible(&q));
    let mut q = HttpRequest::get(&at);
    q.proxy("");
    assert!(!direct::eligible(&q));
    let mut q = HttpRequest::get(&at);
    q.body_text("payload");
    assert!(!direct::eligible(&q));
}

fn test_server_config() -> rustls::ServerConfig {
    use rustls::pki_types::PrivateKeyDer;
    let cert = include_bytes!("../../astra-vm/src/native_services/test_tls/server.der");
    let key = include_bytes!("../../astra-vm/src/native_services/test_tls/test-only-key.der");
    rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(cert.to_vec())],
            PrivateKeyDer::try_from(key.to_vec()).unwrap(),
        )
        .unwrap()
}

#[cfg(not(feature = "quic"))]
#[test]
fn http3_is_refused_without_the_quic_feature() {
    let mut request = HttpRequest::get("https://127.0.0.1:9/");
    assert_eq!(request.protocol(2), 0);
    assert_eq!(request.protocol(3), INVALID);
    assert_eq!(request.setup.protocol, 2);
    let bound =
        secure::SecureServer::bind("127.0.0.1:0".parse().unwrap(), test_server_config(), true);
    assert_eq!(bound.err(), Some(INVALID));
}

#[test]
fn secure_protocols_check_trust_and_report_the_negotiated_version() {
    let root = include_bytes!("../../astra-vm/src/native_services/test_tls/ca.der");
    let config = test_server_config();
    for protocol in [1, 2, 3] {
        if protocol == 3 && !cfg!(feature = "quic") {
            continue;
        }
        let server = secure::SecureServer::bind(
            "127.0.0.1:0".parse().unwrap(),
            config.clone(),
            protocol == 3,
        )
        .unwrap();
        let url = format!("https://{}/secure", server.address());
        let mut request = HttpRequest::get(&url);
        assert_eq!(request.timeout(5000), 0);
        assert_eq!(request.protocol(protocol), 0);
        assert!(request.send().status() < 0);
        assert_eq!(request.add_root(root), 0);
        let client = std::thread::spawn(move || request.send());
        let incoming = server
            .accept(Instant::now() + Duration::from_secs(5))
            .unwrap();
        assert_eq!(incoming.protocol, protocol);
        assert_eq!(incoming.method, "GET");
        incoming
            .reply
            .send(200, "application/octet-stream", &vec![27; 65536], false)
            .unwrap();
        let response = client.join().unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.protocol(), protocol);
        assert_eq!(response.bytes(), &[27; 65536]);
    }
}

#[test]
fn protocol_validation_does_not_fall_back_to_plaintext() {
    let mut request = HttpRequest::query_request("http://127.0.0.1/");
    assert_eq!(request.protocol(3), INVALID);
    assert_eq!(request.protocol(4), INVALID);
    #[cfg(feature = "quic")]
    {
        let mut request = HttpRequest::get("https://127.0.0.1/");
        assert_eq!(request.protocol(3), 0);
        assert_eq!(request.proxy("http://127.0.0.1:1"), 0);
        assert_eq!(request.send().status(), INVALID);
    }
}

#[cfg(feature = "quic")]
fn h3_fixture() -> (secure::SecureServer, HttpRequest) {
    let cert = include_bytes!("../../astra-vm/src/native_services/test_tls/server.der");
    let key = include_bytes!("../../astra-vm/src/native_services/test_tls/test-only-key.der");
    let root = include_bytes!("../../astra-vm/src/native_services/test_tls/ca.der");
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(cert.to_vec())],
        rustls::pki_types::PrivateKeyDer::try_from(key.to_vec()).unwrap(),
    )
    .unwrap();
    let server = secure::SecureServer::bind("127.0.0.1:0".parse().unwrap(), config, true).unwrap();
    let mut request = HttpRequest::get(&format!("https://{}/start", server.address()));
    assert_eq!(request.timeout(5000), 0);
    assert_eq!(request.add_root(root), 0);
    assert_eq!(request.protocol(3), 0);
    (server, request)
}
#[cfg(feature = "quic")]
#[test]
fn http3_redirect_gzip_and_reuse() {
    let (server, mut request) = h3_fixture();
    request.compressed();
    request.redirects(1);
    let receive = || {
        server
            .accept(Instant::now() + Duration::from_secs(6))
            .unwrap()
    };
    let mut conn = None;
    for limit in [4, 3] {
        request.limit(limit);
        let stream = request.start();
        let first = receive();
        assert_eq!(
            *conn.get_or_insert(first.connection_id),
            first.connection_id
        );
        assert_eq!(first.path, "/start");
        first
            .reply
            .0
            .send(
                hyper::Response::builder()
                    .status(302)
                    .header("location", "/final")
                    .body(Bytes::new())
                    .unwrap(),
            )
            .unwrap();
        let next = receive();
        assert_eq!(Some(next.connection_id), conn);
        assert_eq!(next.path, "/final");
        assert!(next
            .headers
            .iter()
            .any(|(k, v)| k == "accept-encoding" && v == b"gzip"));
        let bytes = Bytes::from_static(&[
            31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 75, 207, 207, 79, 1, 0, 146, 78, 132, 108, 4, 0, 0,
            0,
        ]);
        next.reply
            .0
            .send(
                hyper::Response::builder()
                    .status(200)
                    .header("content-encoding", "gzip")
                    .header("content-length", bytes.len())
                    .body(bytes)
                    .unwrap(),
            )
            .unwrap();
        let response = stream.finish();
        if limit == 4 {
            assert_eq!(response.status(), 200);
            assert_eq!(response.bytes(), b"good");
            assert_eq!(response.header("content-encoding"), None);
            assert!(response.final_url().ends_with("/final"));
        } else {
            assert_eq!(response.status(), TOO_LARGE);
        }
    }
    for target in ["http://example.org/", "https://example.org/"] {
        let stream = request.start();
        receive()
            .reply
            .0
            .send(
                hyper::Response::builder()
                    .status(307)
                    .header("location", target)
                    .body(Bytes::new())
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(stream.finish().status(), REDIRECT_ERROR);
    }
}
#[cfg(feature = "quic")]
#[test]
fn http3_uses_the_socks_udp_association() {
    use std::net::UdpSocket;
    let (server, mut request) = h3_fixture();
    let ctl = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = server.address();
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    udp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let relay = udp.local_addr().unwrap();
    assert_eq!(
        request.proxy(&format!("socks5://{}", ctl.local_addr().unwrap())),
        0
    );
    let peer = std::thread::spawn(move || {
        let (mut tcp, _) = ctl.accept().unwrap();
        let mut data = [0u8; 65536];
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        tcp.read_exact(&mut data[..3]).unwrap();
        assert_eq!(data[..3], [5, 1, 0]);
        tcp.write_all(&[5, 0]).unwrap();
        tcp.read_exact(&mut data[..10]).unwrap();
        assert_eq!(data[..4], [5, 3, 0, 1]);
        let mut reply = vec![5, 0, 0, 1, 127, 0, 0, 1];
        reply.extend(relay.port().to_be_bytes());
        tcp.write_all(&reply).unwrap();
        let mut address = None;
        let mut header = [0; 10];
        while let Ok((n, source)) = udp.recv_from(&mut data[10..]) {
            if source == target {
                data[..10].copy_from_slice(&header);
                udp.send_to(&data[..10 + n], address.unwrap()).unwrap();
            } else {
                if n == 1 {
                    break;
                }
                address = Some(source);
                header.copy_from_slice(&data[10..20]);
                assert_eq!(header[..8], [0, 0, 0, 1, 127, 0, 0, 1]);
                assert_eq!(header[8..], target.port().to_be_bytes());
                udp.send_to(&data[20..10 + n], target).unwrap();
            }
        }
        assert!(address.is_some());
    });
    let stream = request.start();
    let r = server
        .accept(Instant::now() + Duration::from_secs(6))
        .unwrap();
    r.reply.send(200, "text/plain", b"ok", false).unwrap();
    assert_eq!(stream.finish().bytes(), b"ok");
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .send_to(&[0], relay)
        .unwrap();
    peer.join().unwrap();
}

/// Body of the HTTP/2 test server: pieces without a declared length, then an optional failure.
struct Pieces {
    left: usize,
    fail: bool,
    waited: bool,
}

impl http_body::Body for Pieces {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        if self.left > 0 {
            self.left -= 1;
            return Poll::Ready(Some(Ok(Frame::data(Bytes::from_static(b"piece")))));
        }
        if !self.fail {
            return Poll::Ready(None);
        }
        if !self.waited {
            self.waited = true;
            cx.waker().wake_by_ref();
            return Poll::Pending;
        }
        Poll::Ready(Some(Err(std::io::Error::other("cut"))))
    }
}

struct H2Server {
    at: String,
    connections: Arc<AtomicUsize>,
    requests: Arc<AtomicUsize>,
    ended: Arc<AtomicUsize>,
    close: Arc<tokio::sync::Notify>,
}

impl H2Server {
    fn start() -> Self {
        use http_body_util::{BodyExt, Full};
        let mut config = test_server_config();
        config.alpn_protocols = vec![b"h2".to_vec()];
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = Self {
            at: listener.local_addr().unwrap().to_string(),
            connections: Default::default(),
            requests: Default::default(),
            ended: Default::default(),
            close: Default::default(),
        };
        let (connections, requests, close) = (
            server.connections.clone(),
            server.requests.clone(),
            server.close.clone(),
        );
        let ended = server.ended.clone();
        let io = runtime().unwrap();
        let _guard = io.enter();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        io.spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let id = connections.fetch_add(1, Ordering::SeqCst) + 1;
                let (acceptor, requests, close) =
                    (acceptor.clone(), requests.clone(), close.clone());
                let ended = ended.clone();
                tokio::spawn(async move {
                    let Ok(tls) = acceptor.accept(socket).await else {
                        return;
                    };
                    let service = hyper::service::service_fn(
                        move |request: hyper::Request<hyper::body::Incoming>| {
                            requests.fetch_add(1, Ordering::SeqCst);
                            async move {
                                let header = |name: &str| {
                                    request
                                        .headers()
                                        .get(name)
                                        .map_or("-".to_owned(), |v| v.to_str().unwrap().to_owned())
                                };
                                let whole = |data: Vec<u8>| {
                                    Full::new(Bytes::from(data))
                                        .map_err(|never| match never {})
                                        .boxed()
                                };
                                let pieces = |fail| {
                                    Pieces {
                                        left: 4,
                                        fail,
                                        waited: false,
                                    }
                                    .boxed()
                                };
                                let reply = hyper::Response::builder().header("x-connection", id);
                                let reply = match request.uri().path() {
                                    "/echo" if request.method() == Method::HEAD => {
                                        reply.header("content-length", 5).body(whole(Vec::new()))
                                    }
                                    "/echo" => reply.body(whole(
                                        format!(
                                            "{} {} {} {}",
                                            request.method(),
                                            request.uri(),
                                            header("accept"),
                                            header("x-key")
                                        )
                                        .into_bytes(),
                                    )),
                                    "/large" => reply.body(whole(vec![7; 3 << 20])),
                                    "/pieces" => reply.body(pieces(false)),
                                    "/cut" => reply.body(pieces(true)),
                                    "/moved" => reply
                                        .status(302)
                                        .header("location", "/echo")
                                        .body(whole(Vec::new())),
                                    "/silent" => std::future::pending().await,
                                    _ => reply.status(404).body(whole(b"none".to_vec())),
                                };
                                reply
                            }
                        },
                    );
                    let connection = hyper::server::conn::http2::Builder::new(
                        hyper_util::rt::TokioExecutor::new(),
                    )
                    .serve_connection(hyper_util::rt::TokioIo::new(tls), service);
                    let mut connection = std::pin::pin!(connection);
                    tokio::select! {
                        _ = &mut connection => {}
                        _ = close.notified() => {
                            connection.as_mut().graceful_shutdown();
                            let _ = connection.await;
                        }
                    }
                    ended.fetch_add(1, Ordering::SeqCst);
                });
            }
        });
        server
    }

    fn request(&self, method: &str, path: &str) -> HttpRequest {
        let mut request = HttpRequest::create(method, &format!("https://{}{path}", self.at));
        assert_eq!(request.protocol(2), 0);
        assert_eq!(request.timeout(10_000), 0);
        let root = include_bytes!("../../astra-vm/src/native_services/test_tls/ca.der");
        assert_eq!(request.add_root(root), 0);
        request
    }
}

#[test]
fn direct_http2_matches_the_shared_client() {
    let server = H2Server::start();
    for (method, path) in [
        ("GET", "/echo?a=1"),
        ("HEAD", "/echo"),
        ("GET", "/large"),
        ("GET", "/pieces"),
        ("GET", "/moved"),
        ("GET", "/missing"),
    ] {
        let mut q = server.request(method, path);
        assert_eq!(q.header("x-key", "k"), 0);
        let direct = direct::buffered(&q).expect("direct path");
        assert!(direct.status() > 0, "{method} {path}: {}", direct.status());
        assert!(direct::h2_open(&server.at));
        let shared = q.send();
        assert_eq!(direct.status(), shared.status(), "{path}");
        assert_eq!(direct.protocol(), 2);
        assert_eq!(direct.final_url(), shared.final_url());
        assert_eq!(direct.head.length, shared.head.length, "{path}");
        assert_eq!(direct.header("location"), shared.header("location"));
        assert!(direct.bytes() == shared.bytes(), "{path}");
    }
    let mut q = server.request("GET", "/echo");
    assert_eq!(q.header("accept", "text/plain"), 0);
    assert_eq!(
        q.send_hosted().text(),
        format!("GET https://{}/echo text/plain -", server.at)
    );
}

#[test]
fn direct_http2_reuses_and_replaces_connections() {
    let (one, two) = (H2Server::start(), H2Server::start());
    let (a, b) = (one.request("GET", "/echo"), two.request("GET", "/echo"));
    for _ in 0..3 {
        assert_eq!(a.send_hosted().header("x-connection"), Some("1"));
        assert_eq!(b.send_hosted().header("x-connection"), Some("1"));
    }
    assert_eq!(one.connections.load(Ordering::SeqCst), 1);
    // The server says goodbye while the client is idle.
    one.close.notify_one();
    std::thread::sleep(Duration::from_millis(300));
    let again = a.send_hosted();
    assert_eq!(again.status(), 200);
    assert_eq!(again.header("x-connection"), Some("2"));
    assert_eq!(one.requests.load(Ordering::SeqCst), 4);
}

#[test]
fn direct_http2_closes_discarded_connections() {
    let server = H2Server::start();
    let mut q = server.request("GET", "/large");
    q.limit(1000);
    assert_eq!(q.send_hosted().status(), TOO_LARGE);
    let until = Instant::now() + Duration::from_secs(5);
    while server.ended.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < until, "discarded connection stayed open");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn direct_http2_uses_a_connection_made_ahead() {
    let server = H2Server::start();
    let q = server.request("GET", "/echo");
    runtime()
        .unwrap()
        .block_on(q.preconnect().unwrap())
        .unwrap();
    let reply = q.send_hosted();
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.header("x-connection"), Some("1"));
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);
}

#[test]
fn direct_http2_keeps_trust_limits_and_deadlines() {
    let server = H2Server::start();
    assert!(server.request("GET", "/echo").send_hosted().ok());
    // An open connection is not lent to a request that trusts other roots.
    let mut stranger = HttpRequest::get(&format!("https://{}/echo", server.at));
    assert_eq!(stranger.protocol(2), 0);
    assert_eq!(stranger.send_hosted().status(), TLS_ERROR);
    assert_eq!(stranger.send().status(), TLS_ERROR);
    assert_eq!(server.requests.load(Ordering::SeqCst), 1);

    for (path, limit) in [("/large", 1000), ("/pieces", 12)] {
        let mut q = server.request("GET", path);
        q.limit(limit);
        let failed = q.send_hosted();
        assert_eq!(failed.status(), TOO_LARGE);
        assert!(failed.bytes().is_empty());
        assert!(!direct::h2_open(&server.at));
    }
    let mut q = server.request("GET", "/pieces");
    q.limit(20);
    assert_eq!(q.send_hosted().body_length(), 20);

    let before = server.requests.load(Ordering::SeqCst);
    let cut = server.request("GET", "/cut").send_hosted();
    assert!(cut.status() < 0);
    assert!(cut.bytes().is_empty());
    assert_eq!(server.requests.load(Ordering::SeqCst), before + 1);

    let mut q = server.request("GET", "/silent");
    q.timeout(200);
    assert_eq!(q.send_hosted().status(), TIMEOUT);
    assert!(server.request("GET", "/echo").send_hosted().ok());

    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = closed.local_addr().unwrap();
    drop(closed);
    let mut q = server.request("GET", "/");
    assert_eq!(q.address("GET", &format!("https://{at}/")), 0);
    assert_eq!(q.send_hosted().status(), REFUSED);
}

#[test]
fn direct_http2_leaves_other_requests_to_the_shared_client() {
    let server = H2Server::start();
    let q = server.request("GET", "/echo");
    runtime().unwrap().block_on(async {
        assert!(direct::buffered(&q).is_none());
    });
    let changes: [fn(&mut HttpRequest) -> i64; 6] = [
        |q| q.redirects(1),
        |q| q.compressed(),
        |q| q.proxy(""),
        |q| q.body_text("payload"),
        |q| q.address("POST", "https://127.0.0.1:9/"),
        |q| q.address("GET", "http://127.0.0.1:9/"),
    ];
    for change in changes {
        let mut other = q.clone();
        assert_eq!(change(&mut other), 0);
        assert!(direct::buffered(&other).is_none());
    }
    let mut follow = server.request("GET", "/moved");
    assert_eq!(follow.redirects(1), 0);
    assert_eq!(follow.send_hosted().status(), 200);
}
