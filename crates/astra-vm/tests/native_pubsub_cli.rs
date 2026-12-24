#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
const SOURCE: &str = include_str!("../../../examples/native/service_pubsub_loopback.mika");
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "mikasa-pubsub-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        fs::write(p.join("main.mika"), SOURCE).unwrap();
        Self(p)
    }
    fn run(&self, args: &[&str]) -> String {
        let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .arg("main.mika")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= end {
                let _ = child.kill();
                panic!("PUB/SUB route timed out: {args:?}");
            }
            thread::sleep(Duration::from_millis(5));
        }
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn named_pubsub_runs_on_vm_owned_and_real_native_service_image() {
    let p = Temp::new();
    for route in [
        &["run"][..],
        &["run", "--owned"][..],
        &["native-services"][..],
    ] {
        let output = p.run(route);
        assert_eq!(output, "true\n".repeat(26), "{route:?}");
    }
    #[cfg(feature = "jit")]
    assert_eq!(p.run(&["jit"]), "true\n".repeat(26));
}

#[test]
fn real_native_publisher_accepts_independent_tcp_process_peers() {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{SocketAddr, TcpStream},
    };
    let p = Temp::new();
    fs::write(p.0.join("main.mika"), r#"
import { buffer_write_text, buffer_get, buffer_write_i64 } from @buffer
import { pubsub_bind, pubsub_local_addr, pubsub_subscribers, pubsub_publish, pubsub_close } from @pubsub
import { system_sleep_ms } from @system
func main() {
    len = buffer_write_text(0,"127.0.0.1:0")
    publisher = pubsub_bind(0,len)
    size = pubsub_local_addr(publisher,0,128)
    println(size)
    for i in 0..size { println(buffer_get(i)) }
    mut times = 0
    while pubsub_subscribers(publisher) < 2 && times < 500 {
        system_sleep_ms(10)
        times += 1
    }
    topic_len = buffer_write_text(128,"external/news")
    data_len = buffer_write_text(256,"hello independent clients")
    buffer_write_i64(512,256)
    buffer_write_i64(520,data_len)
    println(pubsub_publish(publisher,128,topic_len,512))
    system_sleep_ms(200)
    println(pubsub_close(publisher) == 0)
}
"#).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&p.0)
        .args(["native-services", "main.mika", "--timeout-seconds", "15"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    struct Guard<'a>(&'a mut std::process::Child);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                let _ = self.0.kill();
            }
        }
    }
    let guard = Guard(&mut child);
    let mut stdout = BufReader::new(guard.0.stdout.take().unwrap());
    fn line(r: &mut impl BufRead) -> String {
        let mut s = String::new();
        assert!(r.read_line(&mut s).unwrap() > 0);
        s.trim().to_owned()
    }
    let size: usize = line(&mut stdout).parse().unwrap();
    assert!(size <= 128);
    let addr: String = (0..size)
        .map(|_| line(&mut stdout).parse::<u8>().unwrap() as char)
        .collect();
    let addr: SocketAddr = addr.parse().unwrap();
    let mut clients = Vec::new();
    for prefix in [b"external/".as_slice(), b"external/news".as_slice()] {
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut sub = b"MPS1\x01".to_vec();
        sub.extend_from_slice(&(prefix.len() as u16).to_be_bytes());
        sub.extend_from_slice(&0u32.to_be_bytes());
        sub.extend_from_slice(prefix);
        s.write_all(&sub).unwrap();
        let mut ack = [0; 12];
        s.read_exact(&mut ack).unwrap();
        assert_eq!(&ack, b"MPS1\x04\x00\x00\x00\x00\x00\x01\x00");
        clients.push(s);
    }
    for s in &mut clients {
        let mut h = [0; 11];
        s.read_exact(&mut h).unwrap();
        assert_eq!(&h[..5], b"MPS1\x03");
        let t = u16::from_be_bytes(h[5..7].try_into().unwrap()) as usize;
        let n = u32::from_be_bytes(h[7..11].try_into().unwrap()) as usize;
        let mut bytes = vec![0; t + n];
        s.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes[..t], b"external/news");
        assert_eq!(&bytes[t..], b"hello independent clients");
    }
    assert_eq!(line(&mut stdout), "2");
    assert_eq!(line(&mut stdout), "true");
    let status = guard.0.wait().unwrap();
    assert!(status.success());
}

#[test]
fn managed_pubsub_avoids_manual_bank_offsets() {
    let p = Temp::new();
    fs::write(
        p.0.join("main.mika"),
        include_str!("../../../examples/native/pubsub_managed.mika"),
    )
    .unwrap();
    let expected = "true\ntrue\ntrue\ntrue\nnews/local\nhello\ntrue\n";
    for route in [
        &["run"][..],
        &["run", "--owned"][..],
        &["native-services"][..],
    ] {
        assert_eq!(p.run(route), expected);
    }
    #[cfg(feature = "jit")]
    assert_eq!(p.run(&["jit"]), expected);
}
