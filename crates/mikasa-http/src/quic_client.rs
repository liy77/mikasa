//! HTTP/3 with an authenticated, multiplexed QUIC connection per reusable request.
use super::*;
use bytes::Buf;
use http_body_util::BodyExt;
use quinn::crypto::rustls::QuicClientConfig;
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(super) type Cache = Arc<Mutex<Option<Arc<Session>>>>;
pub(super) struct Session {
    origin: String,
    setup: Setup,
    sender: h3::client::SendRequest<h3_quinn::OpenStreams, Bytes>,
    connection: quinn::Connection,
    _endpoint: quinn::Endpoint,
    driver: Task,
    _relay: Option<Task>,
}
struct Task(tokio::task::JoinHandle<()>);
impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn open(url: &Url, setup: &Setup, origin: String) -> Result<Session, i64> {
    let host = url.host_str().ok_or(INVALID)?.trim_matches(['[', ']']);
    let port = url.port_or_known_default().ok_or(INVALID)?;
    let mut config = tls_config(setup)?;
    config.alpn_protocols = vec![b"h3".to_vec()];
    let crypto = QuicClientConfig::try_from(config).map_err(|_| TLS_ERROR)?;
    let proxy = setup.proxy.as_deref();
    // Resolve only direct destinations here. A SOCKS relay resolves the
    // original name, so selecting a proxy never triggers a local DNS lookup.
    let direct = if proxy.is_none() {
        let mut addresses = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| ADDRESS)?;
        let first = addresses.next().ok_or(ADDRESS)?;
        Some(if first.is_ipv6() {
            addresses.find(SocketAddr::is_ipv4).unwrap_or(first)
        } else {
            first
        })
    } else {
        None
    };
    let mut endpoint = quinn::Endpoint::client(
        if direct.is_none_or(|addr| addr.is_ipv4()) {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        }
        .parse()
        .unwrap(),
    )
    .map_err(|e| io_status(&e))?;
    endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(crypto)));
    let (addr, relay) = if let Some(proxy) = proxy {
        let (addr, relay) = socks(
            proxy,
            host,
            port,
            endpoint.local_addr().map_err(|e| io_status(&e))?.port(),
        )
        .await?;
        (addr, Some(relay))
    } else {
        (direct.ok_or(ADDRESS)?, None)
    };
    let connection = endpoint
        .connect(addr, host)
        .map_err(|_| ADDRESS)?
        .await
        .map_err(|_| TLS_ERROR)?;
    let (mut driver, sender) = h3::client::new(h3_quinn::Connection::new(connection.clone()))
        .await
        .map_err(|_| HTTP_ERROR)?;
    let driver = Task(tokio::spawn(async move {
        let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
    }));
    Ok(Session {
        origin,
        setup: setup.clone(),
        sender,
        connection,
        _endpoint: endpoint,
        driver,
        _relay: relay,
    })
}

impl HttpRequest {
    pub(super) async fn session(&self, url: &Url) -> Result<Arc<Session>, i64> {
        if url.scheme() != "https" {
            return Err(INVALID);
        }
        let origin = url.origin().ascii_serialization();
        if let Some(cached) = self.quic.lock().map_err(|_| FAIL)?.as_ref() {
            if cached.origin == origin
                && cached.setup == self.setup
                && cached.connection.close_reason().is_none()
                && !cached.driver.0.is_finished()
            {
                return Ok(cached.clone());
            }
        }
        let session = Arc::new(
            tokio::time::timeout(CONNECT, open(url, &self.setup, origin))
                .await
                .map_err(|_| TIMEOUT)??,
        );
        *self.quic.lock().map_err(|_| FAIL)? = Some(session.clone());
        Ok(session)
    }

    pub(super) fn start_h3(
        &self,
        stream: &mut HttpStream,
        tx: std::sync::mpsc::Sender<Part>,
        stall: Option<Duration>,
    ) -> Result<(), i64> {
        let request = self.clone();
        let ahead = stream.waiting.clone();
        let task = runtime().ok_or(FAIL)?.spawn(async move {
            let status = request.run_h3(Some((&tx, &ahead)), stall).await;
            let _ = tx.send(Part::End(status.err().unwrap_or(0)));
        });
        stream.task = Some(task.abort_handle());
        Ok(())
    }

    pub(super) async fn run_h3(
        &self,
        output: Option<(&std::sync::mpsc::Sender<Part>, &AtomicUsize)>,
        stall: Option<Duration>,
    ) -> Result<HttpResponse, i64> {
        let exchange = self.exchange_h3(output, stall);
        match self.timeout {
            Some(t) => tokio::time::timeout(t, exchange)
                .await
                .map_err(|_| TIMEOUT)?,
            None => exchange.await,
        }
    }

    async fn exchange_h3(
        &self,
        output: Option<(&std::sync::mpsc::Sender<Part>, &AtomicUsize)>,
        stall: Option<Duration>,
    ) -> Result<HttpResponse, i64> {
        let mut url = self
            .url
            .clone()
            .filter(|u| self.state == 0 && u.scheme() == "https")
            .ok_or(INVALID)?;
        if self.method == Method::CONNECT {
            return Err(INVALID);
        }
        let mut headers = self.headers.clone();
        if self.setup.gzip && !headers.contains_key("range") {
            headers
                .entry("accept-encoding")
                .or_insert(HeaderValue::from_static("gzip"));
        }
        let mut method = self.method.clone();
        let mut with_body = true;
        for hop in 0..=self.setup.redirects {
            let mut request = hyper::Request::builder()
                .uri(url.as_str())
                .method(method.clone())
                .version(hyper::Version::HTTP_3)
                .body(())
                .map_err(|_| INVALID)?;
            request.headers_mut().clone_from(&headers);
            let session = self.session(&url).await?;
            let mut transfer = session
                .sender
                .clone()
                .send_request(request)
                .await
                .map_err(|_| HTTP_ERROR)?;
            if with_body {
                let mut body = self.payload()?;
                while let Some(frame) = body.frame().await {
                    if let Ok(data) = frame.map_err(reqwest_error)?.into_data() {
                        if !data.is_empty() {
                            transfer.send_data(data).await.map_err(|_| HTTP_ERROR)?;
                        }
                    }
                }
            }
            transfer.finish().await.map_err(|_| HTTP_ERROR)?;
            let response = transfer.recv_response().await.map_err(|_| HTTP_ERROR)?;
            let status = response.status().as_u16();
            if self.setup.redirects > 0 && matches!(status, 301 | 302 | 303 | 307 | 308) {
                if let Some(location) = response.headers().get("location") {
                    if hop == self.setup.redirects {
                        return Err(REDIRECT_ERROR);
                    }
                    let mut next = url
                        .join(location.to_str().map_err(|_| REDIRECT_ERROR)?)
                        .map_err(|_| REDIRECT_ERROR)?;
                    next.set_fragment(None);
                    if !valid_url(&next) || next.scheme() != "https" {
                        return Err(REDIRECT_ERROR);
                    }
                    if next.origin() != url.origin() {
                        if !self.setup.cross {
                            return Err(REDIRECT_ERROR);
                        }
                        for name in [
                            "authorization",
                            "cookie",
                            "cookie2",
                            "proxy-authorization",
                            "referer",
                        ] {
                            headers.remove(name);
                        }
                    }
                    if (status == 303 && method != Method::HEAD)
                        || (matches!(status, 301 | 302) && method == Method::POST)
                    {
                        method = Method::GET;
                        with_body = false;
                        for name in [
                            "content-type",
                            "content-encoding",
                            "content-language",
                            "content-location",
                        ] {
                            headers.remove(name);
                        }
                    }
                    url = next;
                    continue;
                }
            }
            let mut fields = response.into_parts().0.headers;
            let no_body = matches!(status, 204 | 304) || method == Method::HEAD;
            let length = if no_body {
                Some(0)
            } else {
                fields
                    .get("content-length")
                    .map(|v| {
                        v.to_str()
                            .ok()
                            .and_then(|s| s.parse::<u64>().ok())
                            .ok_or(HTTP_ERROR)
                    })
                    .transpose()?
            };
            let gzip = !no_body
                && self.setup.gzip
                && fields
                    .get("content-encoding")
                    .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"gzip"));
            let decoded = if gzip {
                fields.remove("content-encoding");
                fields.remove("content-length");
                None
            } else {
                length
            };
            if decoded.is_some_and(|n| n > self.limit as u64) {
                return Err(TOO_LARGE);
            }
            let head = Head {
                protocol: 3,
                status: i64::from(status),
                url: url.to_string(),
                headers: fields,
                length: decoded,
            };
            let mut reply = HttpResponse::default();
            if let Some((tx, _)) = output {
                tx.send(Part::Head(Box::new(head))).map_err(|_| CANCELLED)?;
            } else {
                reply.head = head;
            }
            let mut assembled = Vec::new();
            let mut seen = 0usize;
            let mut emit = |chunk: Bytes| -> Result<(), i64> {
                let n = chunk.len();
                if n > self.limit.saturating_sub(seen) {
                    return Err(TOO_LARGE);
                }
                seen += n;
                if let Some((tx, ahead)) = output {
                    ahead.fetch_add(n, Ordering::SeqCst);
                    tx.send(Part::Chunk(chunk)).map_err(|_| CANCELLED)?;
                } else {
                    assembled.extend_from_slice(&chunk);
                }
                Ok(())
            };
            let frames = futures_util::stream::try_unfold(
                (transfer, 0u64),
                move |(mut transfer, received)| async move {
                    let next = match stall {
                        Some(most) => tokio::time::timeout(most, transfer.recv_data())
                            .await
                            .map_err(|_| TIMEOUT)?,
                        None => transfer.recv_data().await,
                    };
                    let Some(mut chunk) = next.map_err(|_| HTTP_ERROR)? else {
                        return if length.is_some_and(|n| n != received) {
                            Err(HTTP_ERROR)
                        } else {
                            Ok(None)
                        };
                    };
                    let n = chunk.remaining();
                    let total = received.checked_add(n as u64).ok_or(HTTP_ERROR)?;
                    if length.is_some_and(|len| total > len) {
                        return Err(HTTP_ERROR);
                    }
                    Ok(Some((chunk.copy_to_bytes(n), (transfer, total))))
                },
            );
            use futures_util::TryStreamExt;
            let mut frames = std::pin::pin!(frames);
            if gzip {
                let reader = tokio_util::io::StreamReader::new(
                    frames.map_err(|e| std::io::Error::other(BodyError(e))),
                );
                let mut decoder = async_compression::tokio::bufread::GzipDecoder::new(reader);
                decoder.multiple_members(true);
                let mut buf = vec![0; 16384];
                loop {
                    let n = decoder.read(&mut buf).await.map_err(|e| {
                        e.get_ref()
                            .and_then(|e| e.downcast_ref::<BodyError>())
                            .map_or(HTTP_ERROR, |e| e.0)
                    })?;
                    if n == 0 {
                        break;
                    }
                    emit(Bytes::copy_from_slice(&buf[..n]))?;
                    throttle(output).await;
                }
            } else {
                while let Some(chunk) = frames.try_next().await? {
                    emit(chunk)?;
                    throttle(output).await;
                }
            }
            reply.body = assembled.into();
            return Ok(reply);
        }
        Err(REDIRECT_ERROR)
    }
}

async fn throttle(output: Option<(&std::sync::mpsc::Sender<Part>, &AtomicUsize)>) {
    if let Some((_, ahead)) = output {
        while ahead.load(Ordering::SeqCst) > AHEAD {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }
}
#[derive(Debug)]
struct BodyError(i64);
impl std::fmt::Display for BodyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP/3 body error {}", self.0)
    }
}
impl std::error::Error for BodyError {}

pub(super) fn proxy_url(proxy: &str) -> Result<Url, i64> {
    let proxy = Url::parse(proxy).map_err(|_| INVALID)?;
    if !matches!(proxy.scheme(), "socks5" | "socks5h")
        || proxy.host_str().is_none()
        || proxy.port() == Some(0)
        || !proxy.username().is_empty()
        || proxy.password().is_some()
        || !matches!(proxy.path(), "" | "/")
        || proxy.query().is_some()
        || proxy.fragment().is_some()
    {
        return Err(INVALID);
    }
    Ok(proxy)
}

// SOCKS5 UDP ASSOCIATE. The QUIC peer is a connected loopback relay. The
// control connection and both UDP sockets live only as long as the session.
async fn socks(
    proxy: &str,
    host: &str,
    port: u16,
    client_port: u16,
) -> Result<(SocketAddr, Task), i64> {
    use tokio::net::{TcpStream, UdpSocket};
    let proxy = proxy_url(proxy)?;
    let mut ctl = TcpStream::connect((
        proxy.host_str().ok_or(INVALID)?.trim_matches(['[', ']']),
        proxy.port().unwrap_or(1080),
    ))
    .await
    .map_err(|e| io_status(&e))?;
    let peer = ctl.peer_addr().map_err(|_| ADDRESS)?;
    let remote = UdpSocket::bind(if peer.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })
    .await
    .map_err(|_| ADDRESS)?;
    let mut reply = [0; 4];
    ctl.write_all(&[5, 1, 0]).await.map_err(|_| DISCONNECTED)?;
    ctl.read_exact(&mut reply[..2])
        .await
        .map_err(|_| DISCONNECTED)?;
    if reply[..2] != [5, 0] {
        return Err(DENIED);
    }
    ctl.write_all(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0])
        .await
        .map_err(|_| DISCONNECTED)?;
    ctl.read_exact(&mut reply).await.map_err(|_| DISCONNECTED)?;
    if reply[..3] != [5, 0, 0] {
        return Err(DENIED);
    }
    let mut addr = [0; 16];
    let ip: std::net::IpAddr = match reply[3] {
        1 => {
            ctl.read_exact(&mut addr[..4])
                .await
                .map_err(|_| DISCONNECTED)?;
            [addr[0], addr[1], addr[2], addr[3]].into()
        }
        4 => {
            ctl.read_exact(&mut addr).await.map_err(|_| DISCONNECTED)?;
            addr.into()
        }
        _ => return Err(ADDRESS),
    };
    let relay_port = ctl.read_u16().await.map_err(|_| DISCONNECTED)?;
    remote
        .connect(SocketAddr::new(
            if ip.is_unspecified() { peer.ip() } else { ip },
            relay_port,
        ))
        .await
        .map_err(|_| ADDRESS)?;
    let local = UdpSocket::bind("127.0.0.1:0").await.map_err(|_| ADDRESS)?;
    local
        .connect(SocketAddr::from(([127, 0, 0, 1], client_port)))
        .await
        .map_err(|_| ADDRESS)?;
    let local_addr = local.local_addr().map_err(|_| ADDRESS)?;
    let mut header = vec![0, 0, 0];
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            header.push(1);
            header.extend(ip.octets());
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            header.push(4);
            header.extend(ip.octets());
        }
        Err(_) => {
            header.push(3);
            header.push(u8::try_from(host.len()).map_err(|_| ADDRESS)?);
            header.extend(host.as_bytes());
        }
    }
    header.extend(port.to_be_bytes());
    let task = tokio::spawn(async move {
        let offset = header.len();
        header.resize(65536, 0);
        let mut buf = vec![0; 65536];
        let mut closed = [0; 1];
        loop {
            tokio::select! {
                _=ctl.read(&mut closed)=>break,
                incoming=local.recv(&mut header[offset..])=>{
                    let Ok(n)=incoming else{break};
                    if remote.send(&header[..offset+n]).await.is_err(){break;}
                }
                incoming=remote.recv(&mut buf)=>{
                    let Ok(n)=incoming else{break};
                    if n<7 || buf[..3]!=[0,0,0]{continue;}
                    let head=match buf[3]{1=>10,4=>22,3=>7+buf[4] as usize,_=>continue};
                    if n<=head || buf[head-2..head]!=port.to_be_bytes(){continue;}
                    if local.send(&buf[head..n]).await.is_err(){break;}
                }
            }
        }
    });
    Ok((local_addr, Task(task)))
}
