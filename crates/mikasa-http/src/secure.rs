//! Authenticated HTTPS listeners used by the hosted service API.
use super::*;
#[cfg(feature = "quic")]
use bytes::Buf;
use http_body_util::{BodyExt, Full};
use hyper::{service::service_fn, Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::{
    net::SocketAddr,
    sync::mpsc::{sync_channel, SyncSender},
};
use tokio::sync::{oneshot, Semaphore};

const HEAD: usize = 16384;
const STREAMS: usize = 32;
const DEADLINE: Duration = Duration::from_secs(60);

pub struct SecureServer {
    addr: SocketAddr,
    inbox: Receiver<Exchange>,
    listener: tokio::task::AbortHandle,
}
impl Drop for SecureServer {
    fn drop(&mut self) {
        self.listener.abort();
    }
}
static NEXT_CONNECTION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub struct Exchange {
    /// Unique within this process for the lifetime of the accepted connection.
    pub connection_id: u64,
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, Vec<u8>)>,
    pub body: Vec<u8>,
    pub protocol: i64,
    pub reply: Reply,
}
pub struct Reply(pub(super) oneshot::Sender<Response<Bytes>>);
impl Reply {
    pub fn send(self, status: u16, mime: &str, data: &[u8], head: bool) -> Result<(), i64> {
        self.send_with(status, mime, &[], data, head)
    }
    /// Sends a reply with extra response headers. Callers validate the headers.
    pub fn send_with(
        self,
        status: u16,
        mime: &str,
        extra: &[(String, String)],
        data: &[u8],
        head: bool,
    ) -> Result<(), i64> {
        let mut reply = Response::builder()
            .status(status)
            .header("content-type", mime);
        for (name, value) in extra {
            reply = reply.header(name.as_str(), value.as_str());
        }
        if !matches!(status, 204 | 304) {
            reply = reply.header("content-length", data.len());
        }
        self.0
            .send(
                reply
                    .body(if head {
                        Bytes::new()
                    } else {
                        Bytes::copy_from_slice(data)
                    })
                    .map_err(|_| INVALID)?,
            )
            .map_err(|_| DISCONNECTED)
    }
}
fn valid(req: &hyper::http::request::Parts) -> bool {
    let path = req.uri.path_and_query().map_or("/", |p| p.as_str());
    req.method != Method::CONNECT
        && req.method.as_str().len() <= 32
        && path.len() <= 4096
        && path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('#')
        && req.headers.len() <= 64
        && req
            .headers
            .iter()
            .map(|(n, v)| n.as_str().len() + v.len() + 4)
            .sum::<usize>()
            <= HEAD
        && !req.headers.contains_key("upgrade")
        && !req.headers.contains_key("expect")
        && (req.version != hyper::Version::HTTP_11
            || req.headers.get("host").is_some_and(|v| !v.is_empty()))
}
async fn dispatch(
    tx: SyncSender<Exchange>,
    parts: hyper::http::request::Parts,
    body: Vec<u8>,
    protocol: i64,
    connection_id: u64,
) -> Result<Response<Bytes>, i64> {
    if let Some(n) = parts.headers.get("content-length") {
        if n.to_str().ok().and_then(|s| s.parse::<usize>().ok()) != Some(body.len()) {
            return Err(INVALID);
        }
    }
    let (reply, rx) = oneshot::channel();
    let headers = parts
        .headers
        .iter()
        .map(|(n, v)| (n.to_string(), v.as_bytes().to_vec()))
        .collect();
    let request = Exchange {
        connection_id,
        method: parts.method.to_string(),
        path: parts
            .uri
            .path_and_query()
            .map_or("/", |v| v.as_str())
            .to_owned(),
        headers,
        body,
        protocol,
        reply: Reply(reply),
    };
    tx.try_send(request).map_err(|_| TOO_LARGE)?;
    rx.await.map_err(|_| CLOSED)
}

async fn serve_tcp(
    socket: tokio::net::TcpStream,
    config: Arc<rustls::ServerConfig>,
    tx: SyncSender<Exchange>,
) {
    // Flush the last short TLS record immediately. Waiting for a delayed
    // ACK here can stall an entire HTTP/2 stream at a frame boundary.
    let _ = socket.set_nodelay(true);
    let Ok(tls) = tokio_rustls::TlsAcceptor::from(config).accept(socket).await else {
        return;
    };
    let connection_id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    let h2 = tls.get_ref().1.alpn_protocol() == Some(b"h2");
    let io = TokioIo::new(tls);
    let service = move |req: Request<hyper::body::Incoming>| {
        let tx = tx.clone();
        async move {
            let (parts, body) = req.into_parts();
            if !valid(&parts)
                || !matches!(
                    parts.version,
                    hyper::Version::HTTP_11 | hyper::Version::HTTP_2
                )
            {
                return Err(INVALID);
            }
            let body = body.collect().await.map_err(|_| TOO_LARGE)?.to_bytes();
            dispatch(
                tx,
                parts,
                body.to_vec(),
                if h2 { 2 } else { 1 },
                connection_id,
            )
            .await
            .map(|r| r.map(Full::new))
        }
    };
    // Hyper's error type must implement Error.
    let service = service_fn(move |req| {
        let future = service(req);
        async move {
            future
                .await
                .map_err(|_| std::io::Error::other("HTTPS exchange failed"))
        }
    });
    if h2 {
        let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
            .max_concurrent_streams(32)
            .max_header_list_size(HEAD as u32)
            .serve_connection(io, service)
            .await;
    } else {
        let _ = hyper::server::conn::http1::Builder::new()
            .max_headers(64)
            .max_buf_size(HEAD)
            .serve_connection(io, service)
            .await;
    }
}

#[cfg(feature = "quic")]
async fn serve_udp(incoming: quinn::Incoming, tx: SyncSender<Exchange>) {
    let Ok(connection) = incoming.await else {
        return;
    };
    let connection_id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    let mut builder = h3::server::builder();
    builder.max_field_section_size(HEAD as u64);
    let Ok(mut server) = builder
        .build::<_, Bytes>(h3_quinn::Connection::new(connection))
        .await
    else {
        return;
    };
    let mut streams = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            Some(_)=streams.join_next(), if !streams.is_empty()=>{},
            next=server.accept(), if streams.len()<STREAMS=>{
                let Ok(Some(resolver))=next else{break};
                let tx=tx.clone();
                streams.spawn(async move{
                    let Ok((req,mut stream))=resolver.resolve_request().await else{return};
                    let (parts,_)=req.into_parts();
                    if !valid(&parts){return;}
                    let mut body=Vec::new();
                    loop{
                        match stream.recv_data().await {
                            Ok(Some(mut data))=>{
                                let n=data.remaining();
                                body.extend_from_slice(&data.copy_to_bytes(n));
                            }
                            Ok(None)=>break,
                            Err(_)=>return,
                        }
                    }
                    let head=parts.method==Method::HEAD;
                    let Ok(response)=dispatch(tx,parts,body,3,connection_id).await else{return};
                    let (mut parts,data)=response.into_parts();
                    // An empty HTTP/3 HEAD stream must also work with peers that
                    // compare the advertised length to the received DATA frames.
                    if head {parts.headers.remove("content-length");}
                    if stream.send_response(Response::from_parts(parts,())).await.is_err(){return;}
                    if !data.is_empty() && stream.send_data(data).await.is_err(){return;}
                    let _=stream.finish().await;
                });
            }
        }
    }
}

type Listening = (SocketAddr, tokio::task::JoinHandle<()>);

#[cfg(feature = "quic")]
fn listen_quic(
    runtime: &tokio::runtime::Runtime,
    addr: SocketAddr,
    mut config: rustls::ServerConfig,
    tx: SyncSender<Exchange>,
    slots: Arc<Semaphore>,
) -> Result<Listening, i64> {
    config.alpn_protocols = vec![b"h3".to_vec()];
    let tls = quinn::crypto::rustls::QuicServerConfig::try_from(config).map_err(|_| TLS_ERROR)?;
    let mut server = quinn::ServerConfig::with_crypto(Arc::new(tls));
    let mut transport = quinn::TransportConfig::default();
    transport.max_concurrent_bidi_streams((STREAMS as u32).into());
    server.transport_config(Arc::new(transport));
    let endpoint = quinn::Endpoint::server(server, addr).map_err(|e| io_status(&e))?;
    let address = endpoint.local_addr().map_err(|e| io_status(&e))?;
    let listener = runtime.spawn(async move {
        while let Some(incoming) = endpoint.accept().await {
            let Ok(slot) = slots.clone().try_acquire_owned() else {
                incoming.refuse();
                continue;
            };
            let tx = tx.clone();
            tokio::spawn(async move {
                let _permit = slot;
                let _ = tokio::time::timeout(DEADLINE, serve_udp(incoming, tx)).await;
            });
        }
    });
    Ok((address, listener))
}

#[cfg(not(feature = "quic"))]
fn listen_quic(
    _runtime: &tokio::runtime::Runtime,
    _addr: SocketAddr,
    _config: rustls::ServerConfig,
    _tx: SyncSender<Exchange>,
    _slots: Arc<Semaphore>,
) -> Result<Listening, i64> {
    Err(INVALID)
}

impl SecureServer {
    pub fn bind(
        addr: SocketAddr,
        mut config: rustls::ServerConfig,
        quic: bool,
    ) -> Result<Self, i64> {
        let runtime = runtime().ok_or(FAIL)?;
        let _guard = runtime.enter();
        let (tx, inbox) = sync_channel(STREAMS);
        let slots = Arc::new(Semaphore::new(STREAMS));
        let listener;
        let address;
        if quic {
            (address, listener) = listen_quic(runtime, addr, config, tx, slots)?;
        } else {
            config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
            let config = Arc::new(config);
            let tcp = std::net::TcpListener::bind(addr).map_err(|e| io_status(&e))?;
            tcp.set_nonblocking(true).map_err(|e| io_status(&e))?;
            address = tcp.local_addr().map_err(|e| io_status(&e))?;
            let tcp = tokio::net::TcpListener::from_std(tcp).map_err(|e| io_status(&e))?;
            listener = runtime.spawn(async move {
                while let Ok((stream, _)) = tcp.accept().await {
                    let Ok(slot) = slots.clone().try_acquire_owned() else {
                        continue;
                    };
                    let (tx, config) = (tx.clone(), config.clone());
                    tokio::spawn(async move {
                        let _permit = slot;
                        let _ = tokio::time::timeout(DEADLINE, serve_tcp(stream, config, tx)).await;
                    });
                }
            });
        }
        Ok(Self {
            addr: address,
            inbox,
            listener: listener.abort_handle(),
        })
    }
    pub fn address(&self) -> SocketAddr {
        self.addr
    }
    pub fn accept(&self, deadline: Instant) -> Result<Exchange, i64> {
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or(TIMEOUT)?;
            let exchange = self.inbox.recv_timeout(remaining).map_err(|e| {
                if e == RecvTimeoutError::Timeout {
                    TIMEOUT
                } else {
                    CLOSED
                }
            })?;
            if !exchange.reply.0.is_closed() {
                return Ok(exchange);
            }
        }
    }
}
