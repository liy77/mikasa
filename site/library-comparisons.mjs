// Curated comparisons show equivalent operations, not transpiler output.
// Each code sample is plain source text and is highlighted by the shared build.
const pair = (en, pt, mikasa, rust, contextEn, contextPt, deps, fixture) =>
  ({ en, pt, mikasa: mikasa.trim(), rust: rust.trim(), contextEn, contextPt, deps, fixture });

const quic = pair(
  'Verified QUIC stream echo', 'Eco de stream QUIC com TLS verificado',
  `import { Buffer } from @buffer
import { QuicEndpoint } from @quic

// peer is a numeric address; ca is the trusted DER CA.
func bool echo(peer: &str, ca: Buffer) {
    endpoint = QuicEndpoint::client_with_root(
        "127.0.0.1:0", "mika-quic/1", ca)
    if !endpoint.valid() { return false }
    conn = endpoint.connect(peer,"localhost",10000)
    if !conn.valid() {
        endpoint.close()
        return false
    }
    stream = conn.open_bidi(5000)
    if !stream.valid() {
        endpoint.close()
        return false
    }
    bytes = Buffer::from_bytes([0,255,1,0,128,32,9,10,13,0,42])
    sent = stream.write_all(bytes,5000)
    finished = stream.finish()
    chunk = Buffer::alloc(64)
    mut total = 0
    mut same = sent == bytes.length() && finished == 0
    mut n = stream.read_into(chunk,5000)
    while n > 0 && same {
        if total+n > bytes.length() {
            same = false
        } else {
            for i in 0..n {
                if chunk.get(i) != bytes.get(total+i) { same = false }
            }
            total += n
            n = stream.read_into(chunk,5000)
        }
    }
    same = same && n == 0 && total == bytes.length()
    bytes.free()
    chunk.free()
    conn.close()
    endpoint.close()
    return same
}`,
  `use quinn::{Endpoint, ClientConfig, TransportConfig};
use quinn::crypto::rustls::QuicClientConfig;
use rustls::{ClientConfig as TlsConfig, RootCertStore};
use rustls::pki_types::CertificateDer;
use std::{error::Error, net::SocketAddr, sync::Arc, time::Duration};
use tokio::time::timeout;

async fn echo(peer: SocketAddr, ca: Vec<u8>) -> Result<bool, Box<dyn Error>> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca))?;
    let mut tls = TlsConfig::builder_with_provider(
        Arc::new(rustls::crypto::ring::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"mika-quic/1".to_vec()];
    tls.enable_early_data = false;
    let mut endpoint = Endpoint::client("127.0.0.1:0".parse()?)?;
    let mut transport = TransportConfig::default();
    transport.max_concurrent_bidi_streams(64u8.into());
    transport.max_concurrent_uni_streams(64u8.into());
    transport.stream_receive_window((256u32*1024).into());
    transport.receive_window((1024u32*1024).into());
    transport.send_window(1024*1024);
    transport.datagram_receive_buffer_size(Some(64*1024));
    transport.datagram_send_buffer_size(64*1024);
    let mut config = ClientConfig::new(
        Arc::new(QuicClientConfig::try_from(tls)?));
    config.transport_config(Arc::new(transport));
    endpoint.set_default_client_config(config);
    let conn = timeout(Duration::from_secs(10),
        endpoint.connect(peer, "localhost")?).await??;
    let (mut send, mut recv) = timeout(Duration::from_secs(5),
        conn.open_bi()).await??;
    let bytes = [0u8,255,1,0,128,32,9,10,13,0,42];
    let mut sent = 0;
    while sent < bytes.len() {
        let n = timeout(Duration::from_secs(5),
            send.write(&bytes[sent..])).await??;
        if n == 0 { return Ok(false); }
        sent += n;
    }
    send.finish()?;
    let mut chunk = [0u8; 64];
    let mut total = 0;
    let mut same = true;
    while let Some(n) = timeout(Duration::from_secs(5),
        recv.read(&mut chunk)).await?? {
        if total+n > bytes.len() { same = false; break; }
        if chunk[..n] != bytes[total..total+n] {
            same = false; break;
        }
        total += n;
    }
    conn.close(0u32.into(), b"");
    endpoint.close(0u32.into(), b"");
    let _ = timeout(Duration::from_secs(2), endpoint.wait_idle()).await;
    Ok(same && total == bytes.len())
}`,
  'Both functions receive the same numeric peer and trusted DER CA, negotiate TLS 1.3 with ALPN mika-quic/1, verify localhost, send and finish a binary stream, and compare the bounded echo. Rust runs inside Tokio. The full Mikasa loopback fixture loads ca.der and peer.addr. Neither disables certificate verification. Both use the same configured stream/window limits and apply finite timeouts; Mikasa owns cleanup through its endpoint/connection handles.',
  'Ambas recebem o mesmo endereço numérico e CA DER confiável, negociam TLS 1.3 com ALPN mika-quic/1, validam localhost, enviam e finalizam um stream binário e comparam o eco limitado. Rust executa dentro do Tokio. O teste completo Mikasa carrega ca.der e peer.addr. Nenhum desativa a validação de certificados. Ambos usam os mesmos limites configurados de streams/janelas e timeouts finitos; Mikasa gerencia a liberação pelos handles de endpoint/conexão.',
  'quinn 0.11.11 (runtime-tokio, rustls-ring), rustls 0.23.41 (ring, std), tokio 1.52 (rt, time, net)',
  'examples/native/easy_quic_class_loopback.mika');

export const libraryComparisons = new Map([
  ['native-js',pair(
    'Run trusted JavaScript with separate JSON input','Executar JavaScript confiável com dados JSON separados',
    String.raw`import { JavaScript } from @js
func main() {
    js = JavaScript::with_executable("/usr/bin/node")
    result = js.eval_json("({total: input.price * input.quantity})",
        "{\"price\":15,\"quantity\":3}",5000)
    println(result.stdout_text())
    result.close()
    js.close()
}`,
    `use std::{io::Write, process::{Command, Stdio}};
fn main() -> std::io::Result<()> {
    let mut child = Command::new("/usr/bin/node")
        .args(["-e", "const input=JSON.parse(require('node:fs').readFileSync(0,'utf8')); console.log(JSON.stringify({total:input.price*input.quantity}));"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    child.stdin.take().unwrap().write_all(
        br#"{"price":15,"quantity":3}"#)?;
    let result=child.wait_with_output()?;
    print!("{}",String::from_utf8_lossy(&result.stdout));
    Ok(())
}`,
    'Both execute Node.js with JSON data supplied independently over stdin; the Rust sample omits the Mikasa wrapper’s output bound and timeout.','Ambos executam Node.js com dados JSON separados pela entrada padrão; o exemplo Rust não inclui os limites de saída e tempo do wrapper Mikasa.','Rust std; installed Node.js',null)],

  ['container',pair(
    'Read the installed container-engine client version','Consultar a versão do cliente de containers',
    `import { ContainerEngine } from @container

func main() {
    engine = ContainerEngine::open("docker")
    result = engine.version(5000)
    println(result.status())
    if result.valid() && result.stdout_len() <= 65536 {
        println(result.stdout_text())
    }
    result.close()
    engine.close()
}`,
    `use std::process::Command;
fn main() -> std::io::Result<()> {
    let result = Command::new("docker")
        .arg("--version").output()?;
    println!("{:?}", result.status.code());
    if result.stdout.len() <= 65536 {
        println!("{}", String::from_utf8_lossy(&result.stdout));
    }
    Ok(())
}`,
    'Both read the actual Docker client version; the Mikasa wrapper adds bounded capture and a timeout. The external engine remains required.','Ambos consultam o cliente Docker real; o wrapper Mikasa limita a saída e o tempo. O engine externo continua necessário.','Rust std; Docker/Podman CLI',null)],

  ['native-fs-classes',pair(
    'Write and append a file, then inspect its byte length','Escrever, anexar e conferir tamanho em bytes',
    `import { Fs } from @fs
func main() {
    println(Fs::write_text("hello.txt","hello") == 5)
    println(Fs::append_text("hello.txt","!") == 1)
    info = Fs::stat("hello.txt")
    println(info.is_file() && info.size == 6)
}`,
    `use std::{fs, io::Write};
fn main() -> std::io::Result<()> {
    fs::write("hello.txt", b"hello")?;
    println!("true");
    let mut file = fs::OpenOptions::new()
        .create(true).append(true).open("hello.txt")?;
    file.write_all(b"!")?;
    println!("true");
    let info = fs::symlink_metadata("hello.txt")?;
    println!("{}", info.is_file() && info.len() == 6);
    Ok(())
}`,
    'Both perform actual filesystem writes in a disposable directory; failures are reported differently.','Ambos escrevem arquivos reais em diretório descartável; reportam erros de formas distintas.','Rust std','examples/native/fs_classes.mika')],

  ['quic',quic], ['native-quic-classes',quic],
  ['native-process',pair(
    'Capture a real executable without a shell', 'Capture de executável real sem shell',
    `import { Command } from @process
func main() {
    cmd = Command::new("git").arg("--version")
    child = cmd.output(5000)
    if child.valid() && child.status() == 0 {
        println(child.stdout())
    }
    if child.valid() { child.close() }
    cmd.close()
    return
}`,
    `use std::process::Command;
fn main() -> std::io::Result<()> {
    let output = Command::new("git")
        .arg("--version")
        .output()?;
    if output.status.success() {
        println!("{}", String::from_utf8_lossy(&output.stdout));
    }
    Ok(())
}`,
    'Both invoke Git directly, not a shell. Mikasa requires an explicit deadline and bounded capture; Rust std output() has no deadline by default. The example compares API ergonomics, not equivalent timeout policy or performance.',
    'Ambos executam Git diretamente, sem shell. Mikasa exige prazo explícito e captura limitada; output() da std Rust não tem timeout por padrão. A comparação é de ergonomia, não de política de tempo idêntica nem desempenho.',
    'Rust std (installed git executable)', 'examples/native/process_terminal.mika')],
  ['native-terminal',pair(
    'Safe color for a terminal or redirected stream', 'Cor segura no terminal ou em saída redirecionada',
    `import { Terminal } from @terminal
func main() {
    term = Terminal::stdout()
    term.styled("Ready",46,-1,1)
    term.write_line("")
    return
}`,
    `use std::{env, io::{self, IsTerminal}};
fn main() {
    let stream = io::stdout();
    let color = stream.is_terminal()
        && env::var_os("NO_COLOR").is_none()
        && env::var_os("TERM").as_deref() != Some(std::ffi::OsStr::new("dumb"))
        && env::var_os("CLICOLOR").as_deref() != Some(std::ffi::OsStr::new("0"));
    if color {
        use std::io::Write;
        let mut out = anstream::AutoStream::always(stream.lock());
        let _ = writeln!(out, "\\x1b[1;38;5;46mReady\\x1b[0m");
    } else {
        println!("Ready");
    }
}`,
    'Both honor redirected stdout and the no-color policy; the implementation adapts ANSI on Windows. User text is safely escaped by Mikasa; the Rust example uses a constant trusted label.',
    'Ambos respeitam redirecionamento e política sem cor; o runtime adapta ANSI no Windows. Mikasa escapa texto de usuário; o exemplo Rust usa rótulo constante confiável.',
    'anstream 1.0.0', 'examples/native/process_terminal.mika')],

  ['native-uikit',pair(
    'Native window with a title and button', 'Janela nativa com título e botão',
    `import { Window } from @uikit

func main() {
    app = Window::new("Welcome",480,320)
    app.background(1514276)
    app.text("Welcome",28,16777215)
    app.button("Continue",160,42)
    if app.show() == 0 {
        app.wait(120000)
    }
    app.close()
}`,
    `use mocida::{App, Button, Children, Color, Text};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new("Welcome", 480, 320)?;
    app.set_background_color(Color::rgb(23,27,36));
    mocida::text::search_fonts();
    let mut children = Children::new(2)?;
    children.add(
        Text::new("Welcome", 28.0)?
            .color(Color::WHITE)
            .into_widget()?
            .position(16.0, 16.0)
    )?;
    children.add(
        Button::new("Continue", 14.0)?
            .radius(8.0)
            .colors(Color::rgb(10,132,255), Color::WHITE)
            .into_widget_sized(160.0,42.0)?
            .position(16.0, 60.0)
    )?;
    app.set_children(children);
    app.show().run();
    Ok(())
}`,
    'Both create a native Mocida window with a title and button. Mikasa uses a bounded stack builder and starts the installed native renderer; Rust calls the native Mocida library directly and positions widgets manually. This illustrates API ergonomics, not identical layout or a performance comparison.',
    'Ambos criam uma janela Mocida nativa com título e botão. Mikasa usa um construtor limitado em stacks e inicia o renderer nativo instalado; Rust acessa diretamente a biblioteca Mocida e posiciona os widgets. É uma comparação de ergonomia, não de layout idêntico ou desempenho.',
    'Mocida SDK / mocida-rs workspace (native renderer)', 'examples/native/uikit_window.mika')],

  ['native-c-ffi',pair(
    'Dynamically link a trusted C export', 'Vínculo dinâmico com um símbolo C confiável',
    `#[link(path = "/absolute/path/to/libmikasa_c_fixture.so")]
extern "C" {
    #[link_name = "mika_i32_2"]
    func i32 add(a: i32,b: i32);
}

func main() {
    println(add(20,22))
}`,
    `use libloading::{Library, Symbol};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::fs::canonicalize(
        "/absolute/path/to/libmikasa_c_fixture.so")?;
    // SAFETY: trusted DLL/SO, exact declared C ABI.
    let lib = unsafe { Library::new(path)? };
    let add: Symbol<unsafe extern "C" fn(i32,i32)->i32> =
        unsafe { lib.get(b"mika_i32_2")? };
    println!("{}", unsafe { add(20,22) });
    Ok(())
}`,
    'Both dynamically load the same trusted local C library and call its known signed 32-bit two-argument export. Neither can infer or validate C signatures from symbol names. Mikasa lazily caches its typed binding; Rust exposes the unsafe FFI boundary. The linked fixture also tests persistent C state. This does not compare static link-time directives.',
    'Ambos carregam dinamicamente a mesma biblioteca C local confiável e chamam uma função inteira de 32 bits com dois argumentos, cuja ABI é conhecida. Nenhum infere ou valida assinaturas C por nomes de símbolos. Mikasa mantém o vínculo tipado em cache; Rust expõe a fronteira FFI unsafe. O teste de vínculo também verifica o estado C persistente. Não é uma comparação com vínculo estático em compilação.',
    'libloading 0.8.9', 'examples/native/c_link.mika')],
  ['native-buffer',pair(
    'Signed little-endian bytes', 'Bytes little-endian com sinal',
    `import { Buffer } from @buffer

func main() {
    data = Buffer::alloc(8)
    data.write_int64_le(0,-42)
    copy = data.slice(0,8)
    data.fill(0)
    println(copy.read_int64_le(0))
    copy.free()
    data.free()
}`,
    `fn main() {
    let mut data = [0u8; 8];
    data.copy_from_slice(&(-42i64).to_le_bytes());
    let copy = data;
    data.fill(0);
    println!("{}", i64::from_le_bytes(copy));
}`,
    'Both create eight bytes, encode -42, copy the data independently, zero the original and print -42. Rust fixed arrays are convenient here; managed Mikasa buffers also work at runtime-chosen lengths.',
    'Ambos criam oito bytes, codificam -42, copiam os dados de forma independente, zeram o original e imprimem -42. Arrays fixos do Rust são práticos aqui; os buffers gerenciados do Mikasa também aceitam tamanhos definidos em execução.',
    'std (Rust)', 'examples/native/buffer_objects.mika')],
  ['ws',pair(
    'Local WebSocket request and reply', 'Requisição e resposta WebSocket local',
    `import { WebSocket, WsMessage } from @ws
import { Buffer } from @buffer

func main() {
    socket = WebSocket::connect(
        "ws://127.0.0.1:9876/native",5000)
    if !socket.valid() { return }
    socket.timeout(5000)
    socket.send("hi")
    data = Buffer::alloc(128)
    reply = socket.receive(data)
    if reply.status >= 0 && reply.kind == 1 {
        println(data.to_string())
    }
    closing = Buffer::alloc(128)
    socket.close(1000,"done")
    socket.receive(closing)
    data.free()
    closing.free()
    socket.dispose()
}`,
    `use std::{error::Error, net::TcpStream, time::Duration};
use tungstenite::{client::client_with_config, Message};
use tungstenite::protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode};

fn main() -> Result<(), Box<dyn Error>> {
    let t = Duration::from_secs(5);
    let addr = "127.0.0.1:9876".parse()?;
    let tcp = TcpStream::connect_timeout(&addr, t)?;
    tcp.set_read_timeout(Some(t))?;
    tcp.set_write_timeout(Some(t))?;
    let limit = (1 << 20) - 16;
    let config = WebSocketConfig::default()
        .max_message_size(Some(limit))
        .max_frame_size(Some(limit));
    let (mut socket, _) =
        client_with_config("ws://127.0.0.1:9876/native", tcp, Some(config))?;
    socket.send(Message::Text("hi".into()))?;
    if let Message::Text(reply) = socket.read()? {
        if reply.len() <= 128 { println!("{}", reply); }
    }
    socket.close(Some(CloseFrame {
        code: CloseCode::Normal,
        reason: "done".into(),
    }))?;
    let _ = socket.read()?;
    Ok(())
}`,
    'Start the linked local WebSocket server first; both clients send hi, print the text reply hello and perform a close handshake. This is plaintext ws:// only on loopback, not a secure remote example; use WSS and verified TLS for external traffic. Rust uses the same frame/message size cap, and both check the 128-byte reply before printing.',
    'Inicie primeiro o servidor WebSocket local vinculado; ambos os clientes enviam hi, imprimem a resposta hello e realizam o fechamento. É ws:// sem criptografia apenas no loopback, não um exemplo remoto seguro; use WSS e TLS validado para tráfego externo. Rust usa o mesmo limite de quadro/mensagem, e ambos verificam a resposta de até 128 bytes antes de imprimir.',
    'tungstenite 0.30.0', 'examples/native/ws_oop_server.mika')],
  ['native-events',pair(
    'Named topic, two independent listeners', 'Tópico nomeado, dois ouvintes independentes',
    "import { EventEmitter } from @events\n\nfunc main() {\n    bus = EventEmitter::new()\n    first = bus.on(\"message\")\n    second = bus.on(\"message\")\n    bus.emit_text(\"message\",\"hello\")\n    println(first.next_text())\n    println(second.next_text())\n    first.close()\n    second.close()\n    bus.close();\n}",
    "use std::collections::HashMap;\nuse std::sync::mpsc::{sync_channel, SyncSender, Receiver};\n\n#[derive(Default)]\nstruct EventBus {\n    listeners: HashMap<String, Vec<SyncSender<String>>>,\n}\nimpl EventBus {\n    fn on(&mut self, name: &str) -> Receiver<String> {\n        let (tx, rx) = sync_channel(64);\n        self.listeners.entry(name.to_owned()).or_default().push(tx);\n        rx\n    }\n    fn emit(&self, name: &str, text: &str) {\n        if let Some(listeners) = self.listeners.get(name) {\n            for listener in listeners {\n                listener.try_send(text.to_owned()).unwrap();\n            }\n        }\n    }\n}\n\nfn main() {\n    let mut bus = EventBus::default();\n    let first = bus.on(\"message\");\n    let second = bus.on(\"message\");\n    bus.emit(\"message\", \"hello\");\n    println!(\"{}\", first.try_recv().unwrap());\n    println!(\"{}\", second.try_recv().unwrap());\n}",
    'Both print hello twice from named bounded FIFO subscriptions. The Rust std sample creates a named listener registry; it does not implement wildcard, atomic fan-out on exhaustion or once semantics. Mikasa also offers those features in its actual runtime.',
    'Ambos imprimem hello duas vezes com assinaturas FIFO nomeadas e limitadas. O exemplo Rust std implementa um registro de ouvintes; não implementa wildcard, distribuição atômica em falhas nem once. O runtime real do Mikasa oferece esses recursos.',
    'std (Rust)', 'examples/native/events_text.mika')],
  ['pubsub',pair(
    'TCP publish/subscribe, one acknowledged topic prefix', 'Publicação/assinatura TCP, um prefixo confirmado',
    "import { Publisher, Subscriber } from @pubsub\n\nfunc main() {\n    publisher = Publisher::bind(\"127.0.0.1:0\")\n    subscriber = Subscriber::connect(publisher.address(),2000)\n    if subscriber.subscribe(\"news/\",2000) == 0 && publisher.publish(\"news/local\",\"hello\") == 1 {\n        message = subscriber.next(2000)\n        if message.status == 1 {\n            println(\"${message.topic()}: ${message.payload()}\")\n        }\n        message.close()\n    }\n    subscriber.close()\n    publisher.close();\n}",
    "use std::io::{self, Read, Write};\nuse std::net::{TcpListener, TcpStream};\nuse std::thread;\nuse std::time::Duration;\n\nfn send(s: &mut TcpStream, kind: u8, topic: &[u8], data: &[u8]) -> io::Result<()> {\n    s.write_all(b\"MPS1\")?;\n    s.write_all(&[kind])?;\n    s.write_all(&(topic.len() as u16).to_be_bytes())?;\n    s.write_all(&(data.len() as u32).to_be_bytes())?;\n    s.write_all(topic)?;\n    s.write_all(data)\n}\nfn recv(s: &mut TcpStream) -> io::Result<(u8, Vec<u8>, Vec<u8>)> {\n    let mut header = [0; 11];\n    s.read_exact(&mut header)?;\n    let t = u16::from_be_bytes(header[5..7].try_into().unwrap()) as usize;\n    let p = u32::from_be_bytes(header[7..11].try_into().unwrap()) as usize;\n    if &header[..4] != b\"MPS1\" || t > 256 || p > 65536 {\n        return Err(io::ErrorKind::InvalidData.into());\n    }\n    let mut topic = vec![0; t];\n    let mut data = vec![0; p];\n    s.read_exact(&mut topic)?;\n    s.read_exact(&mut data)?;\n    Ok((header[4], topic, data))\n}\nfn main() -> io::Result<()> {\n    let listener = TcpListener::bind(\"127.0.0.1:0\")?;\n    let addr = listener.local_addr()?;\n    let publisher = thread::spawn(move || -> io::Result<()> {\n        let (mut peer, _) = listener.accept()?;\n        peer.set_read_timeout(Some(Duration::from_secs(2)))?;\n        let (kind, prefix, data) = recv(&mut peer)?;\n        if kind != 1 || !data.is_empty() { return Err(io::ErrorKind::InvalidData.into()); }\n        send(&mut peer, 4, b\"\", &[0])?;\n        if b\"news/local\".starts_with(&prefix) {\n            send(&mut peer, 3, b\"news/local\", b\"hello\")?;\n        }\n        Ok(())\n    });\n    let mut subscriber = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;\n    subscriber.set_read_timeout(Some(Duration::from_secs(2)))?;\n    send(&mut subscriber, 1, b\"news/\", b\"\")?;\n    let (kind, topic, data) = recv(&mut subscriber)?;\n    if kind != 4 || !topic.is_empty() || data != [0] { return Err(io::ErrorKind::InvalidData.into()); }\n    let (kind, topic, data) = recv(&mut subscriber)?;\n    if kind != 3 { return Err(io::ErrorKind::InvalidData.into()); }\n    let topic = std::str::from_utf8(&topic).map_err(io::Error::other)?;\n    let text = std::str::from_utf8(&data).map_err(io::Error::other)?;\n    println!(\"{topic}: {text}\");\n    publisher.join().unwrap()\n}",
    'Both bind an ephemeral loopback TCP port, ACK the news/ subscription and print news/local: hello. Rust std manually implements the single-peer MPS1 success case with bounded frame parsing; this is not the complete multi-peer runtime, queue or unsubscribe API.',
    'Ambos vinculam uma porta TCP loopback livre, confirmam a assinatura news/ e imprimem news/local: hello. Rust std implementa manualmente o caso MPS1 de sucesso com um peer e leitura limitada de quadros; não é a API completa de múltiplos peers, filas ou cancelamento.',
    'std (Rust)', 'examples/native/pubsub_text.mika')],
  ['tcp',pair(
    'Loopback TCP: write and read exactly five bytes', 'TCP loopback: escrever e ler cinco bytes exatos',
    `import { TcpServer, TcpSocket } from @tcp
import { Buffer } from @buffer

func main() {
    server = TcpServer::listen("127.0.0.1:0")
    client = TcpSocket::connect(server.address(),3000)
    peer = server.accept(3000)
    if client.valid() && peer.valid() {
        client.write_timeout(3000)
        peer.read_timeout(3000)
        if client.write_text("hello") == 5 {
            data = Buffer::alloc(5)
            if peer.read_exact_into(data) == 5 {
                println(data.to_string())
            }
            data.free()
        }
        client.close()
        peer.close()
    }
    server.close()
}`,
    `use std::{
    io::{Read, Write}, net::{TcpListener, TcpStream},
    time::Duration,
};
fn main() -> std::io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let t = Duration::from_secs(3);
    let mut client = TcpStream::connect_timeout(
        &listener.local_addr()?, t)?;
    let (mut peer, _) = listener.accept()?;
    client.set_write_timeout(Some(t))?;
    peer.set_read_timeout(Some(t))?;
    client.write_all(b"hello")?;
    let mut data = [0u8; 5];
    peer.read_exact(&mut data)?;
    println!("{}", String::from_utf8_lossy(&data));
    Ok(())
}`,
    'Both bind an ephemeral local port, connect before accepting and print hello after an exact read. Rust releases sockets via RAII; Mikasa closes its handles explicitly. Rust accept is blocking after the already established local connect; this is not a general accept-deadline example.',
    'Ambos vinculam uma porta local efêmera, conectam antes de aceitar e imprimem hello após leitura exata. Rust libera sockets via RAII; Mikasa fecha handles explicitamente. O accept Rust é bloqueante após a conexão local já estabelecida; não é um exemplo geral de prazo para aceitar conexões.',
    'std (Rust)', null)],
  ['zip',pair(
    'In-memory ZIP with one verified text member', 'ZIP em memória com um membro de texto verificado',
    `import { ZipArchive } from @zip
import { Buffer } from @buffer

func main() {
    zip = ZipArchive::create_text(
        "hello.txt","Hello from Mikasa!",1024,9)
    if zip.valid() {
        if zip.verify() == 1 {
            text = Buffer::alloc(zip.size(0))
            if zip.extract(0,text) == text.length() {
                println(text.to_string())
            }
            text.free()
        }
        zip.free()
    }
}`,
    `use std::{error::Error, io::{Cursor, Read, Write}};
use zip::{ZipArchive, ZipWriter, CompressionMethod};
use zip::write::SimpleFileOptions;

fn main() -> Result<(), Box<dyn Error>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(9));
    writer.start_file("hello.txt", options)?;
    writer.write_all(b"Hello from Mikasa!")?;
    let bytes = writer.finish()?;
    let mut archive = ZipArchive::new(bytes)?;
    let mut member = archive.by_index(0)?;
    let mut text = Vec::new();
    member.by_ref().take(1025).read_to_end(&mut text)?;
    if text.len() <= 1024 {
        println!("{}", String::from_utf8(text)?);
    }
    Ok(())
}`,
    'Both create a single known text member in memory, use DEFLATE level 9 and read it to EOF with CRC checked. The Rust read caps this example at 1024 bytes; it does not reproduce Mikasa’s complete archive policy for untrusted files. ZIP encoding and compressed sizes may differ between libraries.',
    'Ambos criam um membro de texto conhecido em memória, usam DEFLATE nível 9 e leem até EOF com CRC verificado. A leitura Rust limita este exemplo a 1024 bytes; não reproduz toda a política de arquivos não confiáveis do Mikasa. A codificação ZIP e os tamanhos comprimidos podem variar.',
    'zip 2.6.1 (deflate)', 'examples/native/compression_archive_classes.mika')],
  ['native-image',pair(
    'Create, mirror and save the same RGBA image','Crie, espelhe e salve a mesma imagem RGBA',
    `import { Image } from @image

func main() {
    image = Image::create(2,1,4278190335)
    println(image.set_pixel(1,0,65535) == 0)
    flipped = image.flip_horizontal()
    println(flipped.save_png("mirrored.png") == 0)
    flipped.close()
    image.close()
}`,
    `use image::{Rgba, RgbaImage, imageops};
use image::ImageFormat;

fn main() {
    let mut image = RgbaImage::from_pixel(2, 1, Rgba([255,0,0,255]));
    image.put_pixel(1, 0, Rgba([0,0,255,255]));
    println!("{}", image.get_pixel(1,0) == &Rgba([0,0,255,255]));
    let flipped = imageops::flip_horizontal(&image);
    println!("{}", flipped.save_with_format("mirrored.png", ImageFormat::Png).is_ok());
}`,
    'Both create two RGBA pixels, mirror them and save valid PNG. The Rust sample uses image-rs directly, the same codec provider as Mikasa. PNG bytes can differ by encoder settings; output pixels agree. This is API ergonomics, not a performance claim.',
    'Ambos criam dois pixels RGBA, espelham e gravam PNG válido. Rust usa image-rs diretamente, o mesmo provedor do Mikasa. Os bytes PNG podem variar com o encoder; os pixels coincidem. É comparação de API, não de velocidade.',
    'image 0.25.10 (png)', 'examples/native/image_manipulation.mika')],

  ['native-data',pair(
    'SHA-256 of the same UTF-8 bytes', 'SHA-256 dos mesmos bytes UTF-8',
    `import { Crypto, Binary } from @data
import { Buffer } from @buffer

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    hex = Binary::hex_encode(digest)
    println(hex.to_string())
    hex.free()
    digest.free()
    input.free()
}`,
    `use sha2::{Digest, Sha256};

fn main() {
    let digest = Sha256::digest(b"abc");
    let hex = digest.iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>().join("");
    println!("{}", hex);
}`,
    'Both hash the UTF-8 bytes abc and print the same lowercase hexadecimal SHA-256 digest. SHA-256 is a hash, not encryption.',
    'Ambos calculam SHA-256 dos bytes UTF-8 abc e imprimem o mesmo digest hexadecimal minúsculo. SHA-256 é um hash, não criptografia.',
    'sha2 0.10.9', 'examples/native/compression_archive_classes.mika')],
]);

const escape = text => text.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');

export function renderLibraryComparison(key, locale) {
  const data = libraryComparisons.get(key);
  if (!data) return '';
  const pt = locale === 'pt-br';
  const id = 'library-comparison';
  const copy = pt ? 'Copiar' : 'Copy';
  const copied = pt ? 'Copiado' : 'Copied';
  const selected = pt ? 'Selecionado' : 'Selected';
  const copyButton = (lang) => '<button class="copy-button comparison-copy" type="button" data-copy="#'+id+'-'+lang.toLowerCase()+'" data-copy-success="'+copied+'" data-copy-selected="'+selected+'" aria-label="'+copy+' '+lang+'" hidden>'+copy+'</button>';
  const panel = (lang, source) => '<figure class="comparison-pane" data-comparison-pane="'+lang.toLowerCase()+'"><figcaption class="sr-only">'+lang+'</figcaption><pre tabindex="0" aria-label="'+(pt?'Código ':'Code ')+lang+'"><code data-lang="'+lang.toLowerCase()+'" id="'+id+'-'+lang.toLowerCase()+'">'+escape(source)+'</code></pre></figure>';
  const fixture = data.fixture ? '<a href="https://github.com/liy77/mikasa/blob/main/'+escape(data.fixture)+'">'+(pt?'Ver exemplo no repositório':'Open repository example')+'</a>' : '';
  return '<section class="library-comparison" aria-labelledby="'+id+'-title">'
    +'<h2 id="'+id+'-title">'+(pt?'Mikasa × Rust':'Mikasa vs. Rust')+'</h2>'
    +'<p class="comparison-task">'+escape(data[pt?'pt':'en'])+'</p>'
    +'<p class="comparison-context">'+escape(data[pt?'contextPt':'contextEn'])+'</p>'
    +'<div class="code-comparison" data-code-comparison>'
    +'<div class="comparison-toolbar"><div class="comparison-label comparison-rust"><span>Rust</span>'+copyButton('Rust')+'</div>'
    +'<div class="comparison-label comparison-mikasa"><span>Mikasa</span>'+copyButton('Mikasa')+'</div></div>'
    +'<div class="comparison-stage">'+panel('Rust',data.rust)+panel('Mikasa',data.mikasa)
    +'<div class="comparison-divider" data-comparison-divider aria-hidden="true" hidden><span>↔</span></div></div>'
    +'<div class="comparison-controls" data-comparison-controls hidden><span aria-hidden="true">Mikasa</span>'
    +'<input type="range" min="0" max="100" value="50" step="1" data-comparison-range aria-label="'
    +(pt?'Proporção de Rust e Mikasa no código comparado':'Reveal Rust or Mikasa code')+'">'
    +'<span aria-hidden="true">Rust</span></div>'
    +'<p class="comparison-hint" data-comparison-hint hidden>'+(pt?'Arraste a divisão ou use as setas do teclado para revelar cada código.':'Drag the divider or use the arrow keys to reveal either code sample.')+'</p>'
    +'<p class="sr-only" role="status" data-copy-status></p></div>'
    +'<p class="comparison-deps">'+(pt?'Dependências Rust: ':'Rust dependencies: ')+escape(data.deps)+(fixture?' · '+fixture:'')+'</p></section>';
}
