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
