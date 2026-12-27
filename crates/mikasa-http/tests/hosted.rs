use mikasa_http::{HttpRequest, TOO_LARGE};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

// The VM and native service share this entry point. Exercise it directly
// because the normal send() deliberately uses a different connection pool.
#[test]
fn hosted_sender_reuses_the_socket_without_reusing_request_or_response_fields() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(socket);
        for (i, target) in ["GET /one?q=a%20b", "HEAD /two", "GET /three"]
            .iter()
            .enumerate()
        {
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            assert_eq!(first, format!("{target} HTTP/1.1\r\n"));
            let mut headers = Vec::new();
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                headers.push(line.trim_end().to_ascii_lowercase());
            }
            assert!(headers.contains(&format!("host: {addr}")));
            assert_eq!(headers.iter().any(|h| h == "x-one: first"), i == 0);
            let reply = match i {
                0 => "HTTP/1.1 200 OK\r\nX-First: yes\r\nContent-Length: 2\r\n\r\nok",
                1 => "HTTP/1.1 200 OK\r\nContent-Length: 27\r\n\r\n",
                _ => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n2\r\ncd\r\n0\r\n\r\n",
            };
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });
    let mut first = HttpRequest::get(&format!("http://{addr}/one?q=a%20b"));
    assert_eq!(first.header("X-One", "first"), 0);
    let answer = first.send_hosted();
    assert_eq!(answer.status(), 200);
    assert_eq!(answer.text(), "ok");
    let head = HttpRequest::head(&format!("http://{addr}/two")).send_hosted();
    assert_eq!(head.status(), 200);
    assert_eq!(head.body_length(), 0);
    assert_eq!(head.header("x-first"), None);
    let mut last = HttpRequest::get(&format!("http://{addr}/three"));
    last.limit(3);
    assert_eq!(last.send_hosted().status(), TOO_LARGE);
    assert_eq!(answer.header("x-first"), Some("yes"));
    server.join().unwrap();
}
