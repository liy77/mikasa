#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs::{self, File},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{
    protocol::{frame::coding::CloseCode, CloseFrame},
    Message,
};
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "astra-ws-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn run(&self, mode: &[&str], source: &str) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        let out = self.0.join("stdout");
        let err = self.0.join("stderr");
        let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(mode)
            .arg("main.mika")
            .stdin(Stdio::null())
            .stdout(File::create(&out).unwrap())
            .stderr(File::create(&err).unwrap())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return Output {
                    status,
                    stdout: fs::read(out).unwrap(),
                    stderr: fs::read(err).unwrap(),
                };
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("WebSocket fixture timed out: {mode:?}")
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn modes() -> Vec<Vec<&'static str>> {
    #[allow(unused_mut)]
    let mut result = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "20"],
    ];
    #[cfg(feature = "jit")]
    result.push(vec!["jit"]);
    result
}
fn socket_options(s: &TcpStream) {
    s.set_nonblocking(false).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
    s.set_write_timeout(Some(Duration::from_secs(6))).unwrap();
}
fn incoming(l: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        match l.accept() {
            Ok((s, _)) => {
                socket_options(&s);
                return s;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("local test listener: {e}"),
        }
    }
}
fn assert_output(mode: &[&str], out: Output, expected: &str) {
    assert!(
        out.status.success(),
        "{mode:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        expected,
        "{mode:?}"
    );
}
const CLIENT: &str = r#"
import { buffer_get } from @buffer
import { ws_connect_url, ws_send_string, ws_recv, ws_message_kind, ws_ping, ws_close, ws_drop } from @ws
func main() {
    handle = ws_connect_url(0,"ws://ADDRESS/native",5000)
    if handle <= 0 { println(handle) return }
    sent = ws_send_string(handle,100,"hello")
    n = ws_recv(handle,200,32,300)
    println(sent == 5 && n == 3 && ws_message_kind(300) == 2 && buffer_get(200) == 0 && buffer_get(201) == 255 && buffer_get(202) == 128)
    ping = ws_ping(handle,0,0)
    pong = ws_recv(handle,200,32,300)
    println(ping == 0 && pong == 0 && ws_message_kind(300) == 4)
    shut = ws_close(handle,1000,0,0)
    closed = ws_recv(handle,200,32,300)
    println(shut == 0 && closed == 0 && ws_message_kind(300) == 5)
    discard = ws_drop(handle)
    println(discard == 0)
}
"#;
const SERVER: &str = r#"
import { buffer_write_text, buffer_get, buffer_set } from @buffer
import { ws_listen, ws_accept, ws_recv, ws_message_kind, ws_send_binary, ws_flush, ws_drop, ws_path } from @ws
func main() {
    len = buffer_write_text(0,"ADDRESS")
    listener = ws_listen(0,len)
    if listener <= 0 { println(listener) return }
    handle = ws_accept(listener,10000)
    if handle <= 0 { println(handle) return }
    path = ws_path(handle,0,64)
    n = ws_recv(handle,200,32,300)
    println(path == 7 && n == 5 && ws_message_kind(300) == 1 && buffer_get(200) == 104)
    buffer_set(100,0)
    buffer_set(101,255)
    buffer_set(102,128)
    println(ws_send_binary(handle,100,3) == 3)
    closed = ws_recv(handle,200,32,300)
    println(closed == 0 && ws_message_kind(300) == 5)
    flushed = ws_flush(handle)
    println(ws_drop(handle) == 0 && ws_drop(listener) == 0)
}
"#;
const EASY_CLIENT: &str = r#"
import { Buffer } from @buffer
import { ws_open, ws_send_text_value, ws_receive_into, ws_ping_buffer, ws_close_with_reason, ws_drop } from @ws
func main() {
    handle = ws_open("ws://ADDRESS/native",5000)
    if handle <= 0 { println(handle) return }
    sent = ws_send_text_value(handle,"hello")
    buffer = Buffer::alloc(32)
    message = ws_receive_into(handle,buffer)
    println(sent == 5 && message.status == 3 && message.kind == 2 && buffer.get(0) == 0 && buffer.get(1) == 255 && buffer.get(2) == 128)
    empty = Buffer::alloc(0)
    ping = ws_ping_buffer(handle,empty)
    pong = ws_receive_into(handle,buffer)
    println(ping == 0 && pong.status == 0 && pong.kind == 4)
    shut = ws_close_with_reason(handle,1000,"")
    closed = ws_receive_into(handle,buffer)
    println(shut == 0 && closed.status == 0 && closed.kind == 5)
    empty.free()
    buffer.free()
    discard = ws_drop(handle)
    println(discard == 0)
}
"#;
#[test]
fn native_ws_client_all_backends() {
    for mode in modes() {
        for client in [CLIENT, EASY_CLIENT] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap().to_string();
            let worker = thread::spawn(move || {
                let tcp = incoming(&listener);
                let mut ws = tungstenite::accept(tcp).unwrap();
                assert_eq!(ws.read().unwrap(), Message::Text("hello".into()));
                ws.send(Message::Binary(vec![0, 255, 128].into())).unwrap();
                assert_eq!(ws.read().unwrap(), Message::Ping(Vec::new().into()));
                ws.flush().unwrap();
                assert!(matches!(
                    ws.read().unwrap(),
                    Message::Close(Some(CloseFrame {
                        code: CloseCode::Normal,
                        ..
                    }))
                ));
                let _ = ws.flush();
            });
            let p = Project::new();
            let out = p.run(&mode, &client.replace("ADDRESS", &address));
            assert_output(&mode, out, "true\ntrue\ntrue\ntrue\n");
            worker.join().unwrap();
        }
    }
}
#[test]
fn native_ws_server_all_backends() {
    for mode in modes() {
        // The child binds a freshly selected loopback port. No public listener.
        let reserve = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = reserve.local_addr().unwrap();
        drop(reserve);
        let worker = thread::spawn(move || {
            let end = Instant::now() + Duration::from_secs(12);
            let tcp = loop {
                match TcpStream::connect(address) {
                    Ok(s) => break s,
                    Err(_) if Instant::now() < end => thread::sleep(Duration::from_millis(15)),
                    Err(e) => panic!("connect to local fixture: {e}"),
                }
            };
            socket_options(&tcp);
            let (mut ws, _) = tungstenite::client(format!("ws://{address}/native"), tcp).unwrap();
            ws.send(Message::Text("hello".into())).unwrap();
            assert_eq!(
                ws.read().unwrap(),
                Message::Binary(vec![0, 255, 128].into())
            );
            ws.close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: "".into(),
            }))
            .unwrap();
            assert!(matches!(ws.read().unwrap(), Message::Close(_)));
        });
        let p = Project::new();
        let out = p.run(&mode, &SERVER.replace("ADDRESS", &address.to_string()));
        assert_output(&mode, out, "true\ntrue\ntrue\ntrue\n");
        worker.join().unwrap();
    }
}

const OOP_CLIENT: &str = r#"
import { Buffer } from @buffer
import { WebSocket, WsMessage } from @ws
func main() {
    socket = WebSocket::connect("ws://ADDRESS/native",5000)
    println(socket.valid() && socket.status() == 0 && socket.path() == "/native")
    println(socket.timeout(5000) == 0 && socket.peer_address().byte_len() > 0 && socket.address().byte_len() > 0)
    incoming_ping = socket.on("ping")
    incoming_pong = socket.on("pong")
    closing = socket.once("close")
    sent = socket.send("hello")
    buffer = Buffer::alloc(32)
    message = socket.receive(buffer)
    println(sent == 5 && message.status == 3 && message.kind == 2 && buffer.get(0) == 0 && buffer.get(1) == 255 && buffer.get(2) == 128)
    ping_frame = socket.receive(buffer)
    signal = Buffer::alloc(8)
    ping_event = incoming_ping.receive_into(signal)
    println(ping_frame.kind == 3 && ping_event.status == 1 && signal.get(0) == 5 && socket.flush() == 0)
    ping = socket.ping_empty()
    pong = socket.receive(buffer)
    println(ping == 0 && pong.status == 0 && pong.kind == 4)
    pong_event = incoming_pong.receive_into(signal)
    println(pong_event.status == 0 && incoming_pong.pending() == 0)
    shut = socket.close(1000,"")
    closed = socket.receive(buffer)
    println(shut == 0 && closed.status == 0 && closed.kind == 5 && closed.close_code == 1000)
    close_event = closing.receive_into(signal)
    println(close_event.status == 0 && close_event.code == 1000 && closing.pending() == 0)
    println(incoming_ping.close() == 0 && incoming_pong.close() == 0 && closing.close() == 0)
    signal.free()
    buffer.free()
    println(socket.dispose() == 0 && !socket.valid() && socket.status() == -2)
}
"#;

#[test]
fn websocket_object_client_all_backends() {
    for mode in modes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let worker = thread::spawn(move || {
            let mut ws = tungstenite::accept(incoming(&listener)).unwrap();
            assert_eq!(ws.read().unwrap(), Message::Text("hello".into()));
            ws.send(Message::Binary(vec![0, 255, 128].into())).unwrap();
            ws.send(Message::Ping(vec![5].into())).unwrap();
            assert_eq!(ws.read().unwrap(), Message::Pong(vec![5].into()));
            assert_eq!(ws.read().unwrap(), Message::Ping(Vec::new().into()));
            ws.flush().unwrap();
            assert!(matches!(
                ws.read().unwrap(),
                Message::Close(Some(CloseFrame {
                    code: CloseCode::Normal,
                    ..
                }))
            ));
            let _ = ws.flush();
        });
        let p = Project::new();
        let out = p.run(&mode, &OOP_CLIENT.replace("ADDRESS", &address));
        assert_output(&mode, out, &"true\n".repeat(10));
        worker.join().unwrap();
    }
}

fn peer(address: std::net::SocketAddr, path: &str) -> tungstenite::WebSocket<TcpStream> {
    assert!(address.ip().is_loopback() && address.port() > 0);
    let tcp = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    socket_options(&tcp);
    tungstenite::client(format!("ws://{address}{path}"), tcp)
        .unwrap()
        .0
}

// A dynamic-port handshake harness. The child creates both listeners itself;
// neither the test nor the language code guesses a free port or reserves one
// temporarily. A third external connection proves the second listener remains
// able to accept after the first listener has been closed.
#[test]
fn websocket_objects_multiple_listeners_and_peers_all_backends() {
    use std::io::{BufRead, BufReader};
    use std::process::Child;
    use std::sync::mpsc;
    struct Live(Child);
    impl Drop for Live {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let source = include_str!("../../../examples/native/ws_multi_server.mika");
    for mode in modes() {
        let project = Project::new();
        fs::write(project.0.join("main.mika"), source).unwrap();
        let err = project.0.join("stderr");
        let mut child = Live(
            Command::new(env!("CARGO_BIN_EXE_astra"))
                .current_dir(&project.0)
                .args(&mode)
                .arg("main.mika")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(File::create(&err).unwrap())
                .spawn()
                .unwrap(),
        );
        let stdout = child.0.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let next = || {
            rx.recv_timeout(Duration::from_secs(15))
                .unwrap_or_else(|e| {
                    panic!(
                        "{mode:?}: {e}; stderr: {}",
                        String::from_utf8_lossy(&fs::read(&err).unwrap())
                    )
                })
        };
        let addr1: std::net::SocketAddr = next().parse().unwrap();
        let addr2: std::net::SocketAddr = next().parse().unwrap();
        assert_ne!(addr1, addr2);
        let mut left = peer(addr1, "/first");
        let mut right = peer(addr2, "/second");
        left.send(Message::Text("alpha".into())).unwrap();
        right
            .send(Message::Binary(vec![0, 255, 128].into()))
            .unwrap();
        assert_eq!(left.read().unwrap(), Message::Text("one".into()));
        assert_eq!(right.read().unwrap(), Message::Binary(vec![1, 2, 3].into()));
        assert!(matches!(
            left.read().unwrap(),
            Message::Close(Some(CloseFrame {
                code: CloseCode::Normal,
                ..
            }))
        ));
        let mut third = peer(addr2, "/third");
        third.send(Message::Text("gamma".into())).unwrap();
        assert_eq!(third.read().unwrap(), Message::Text("three".into()));
        assert_eq!(right.read().unwrap(), Message::Text("still-live".into()));

        for _ in 0..22 {
            assert_eq!(next(), "true", "{mode:?}");
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        let status = loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "multi-listener child did not exit: {mode:?}"
            );
            thread::sleep(Duration::from_millis(5));
        };
        reader.join().unwrap();
        assert!(
            status.success(),
            "{mode:?}: {}",
            String::from_utf8_lossy(&fs::read(&err).unwrap())
        );
        assert!(rx.try_recv().is_err(), "unexpected extra output");
        assert!(TcpStream::connect_timeout(&addr1, Duration::from_millis(100)).is_err());
        assert!(TcpStream::connect_timeout(&addr2, Duration::from_millis(100)).is_err());
    }
}
