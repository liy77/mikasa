//! Synchronous, bodyless HTTP/1 and HTTP/2 requests. Drive Hyper on the caller's thread:
//! no stream task, channel, or thread wakeup per response frame. A connection
//! always stays with the runtime that owns its socket.
use super::*;
use http_body::Body;
use http_body_util::{BodyExt, Empty, Limited};
use hyper::http::uri::Authority;
use hyper::{Request, Uri};
use hyper_util::client::legacy::{connect::HttpConnector, Client};
use hyper_util::rt::{TokioExecutor, TokioTimer};
use std::future::{poll_fn, Future};

pub(super) fn eligible(q: &HttpRequest) -> bool {
    q.state == 0
        && matches!(q.method, Method::GET | Method::HEAD)
        && q.url.as_ref().is_some_and(|url| url.scheme() == "http")
        && q.setup == Setup::default()
        && matches!(&q.body, Payload::Bytes(bytes) if bytes.is_empty())
        && matches!(q.fields, Fields::None)
}

const MAX_DRIVERS: usize = 8;
static POOL: Mutex<Vec<Driver>> = Mutex::new(Vec::new());
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

// A stream, upload or preconnect may leave a socket in reqwest's async
// pool. Reuse it for subsequent reads while that origin remains active.
static SHARED: Mutex<Vec<(Authority, Instant)>> = Mutex::new(Vec::new());

static SHARED_H2: Mutex<Vec<(Authority, Instant)>> = Mutex::new(Vec::new());

pub(super) fn prefer_shared(q: &HttpRequest) {
    if q.setup != Setup::default() || !q.url.as_ref().is_some_and(|u| u.scheme() == "http") {
        return;
    }
    remember(&SHARED, q);
}

/// A preconnected HTTP/2 socket lives in the shared pool.
pub(super) fn preconnected(q: &HttpRequest) {
    if q.setup.protocol == 2 && q.url.as_ref().is_some_and(|u| u.scheme() == "https") {
        remember(&SHARED_H2, q);
    } else {
        prefer_shared(q);
    }
}

fn remembered(list: &Mutex<Vec<(Authority, Instant)>>, host: &Authority) -> bool {
    list.lock()
        .is_ok_and(|shared| shared.iter().any(|(a, t)| a == host && t.elapsed() < IDLE))
}

fn remember(list: &Mutex<Vec<(Authority, Instant)>>, q: &HttpRequest) {
    let Some(uri) = uri(q) else { return };
    let Some(host) = uri.authority() else { return };
    if let Ok(mut shared) = list.lock() {
        shared.retain(|(a, t)| a != host && t.elapsed() < IDLE);
        if shared.len() == MAX_CLIENTS {
            shared.remove(0);
        }
        shared.push((host.clone(), Instant::now()));
    }
}

fn uri(q: &HttpRequest) -> Option<&Uri> {
    if let Some(uri) = q.direct_uri.get() {
        return Some(uri);
    }
    let parsed = q.url.as_ref()?.as_str().parse().ok()?;
    Some(q.direct_uri.get_or_init(|| parsed))
}

struct Driver {
    authority: Authority,
    client: Client<HttpConnector, Empty<Bytes>>,
    lane: Option<hyper::client::conn::http1::SendRequest<Empty<Bytes>>>,
    io: tokio::runtime::Runtime,
    last: Instant,
    recent_fast_reply: bool,
}

impl Driver {
    fn acquire(authority: &Authority) -> Option<Self> {
        {
            let mut pool = POOL.lock().ok()?;
            if let Some(i) = pool.iter().position(|d| d.authority == *authority) {
                return Some(pool.swap_remove(i));
            }
        }
        // Current-thread runtimes only poll timers during block_on. Evict
        // drivers even if the application never sends another request.
        static REAPER: OnceLock<()> = OnceLock::new();
        let shared = runtime()?;
        REAPER.get_or_init(|| {
            shared.spawn(async {
                loop {
                    tokio::time::sleep(IDLE).await;
                    let _ = tokio::task::spawn_blocking(|| {
                        if let Ok(mut pool) = POOL.lock() {
                            pool.retain(|d| d.last.elapsed() < IDLE);
                        }
                    })
                    .await;
                }
            });
        });
        let mut tcp = HttpConnector::new();
        tcp.set_nodelay(true);
        tcp.set_connect_timeout(Some(CONNECT));
        let client = Client::builder(TokioExecutor::new())
            .pool_timer(TokioTimer::new())
            .pool_idle_timeout(IDLE)
            .pool_max_idle_per_host(1)
            .http1_read_buf_exact_size(128 * 1024)
            .build(tcp);
        let io = tokio::runtime::Builder::new_current_thread()
            .event_interval(1)
            .enable_all()
            .build()
            .ok()?;
        Some(Self {
            authority: authority.clone(),
            client,
            lane: None,
            io,
            last: Instant::now(),
            recent_fast_reply: false,
        })
    }

    async fn exchange(
        client: &Client<HttpConnector, Empty<Bytes>>,
        lane: Option<&mut Option<hyper::client::conn::http1::SendRequest<Empty<Bytes>>>>,
        q: &HttpRequest,
        uri: Uri,
    ) -> Result<HttpResponse, i64> {
        let mut request = Request::new(Empty::new());
        *request.uri_mut() = uri;
        *request.method_mut() = q.method.clone();
        request.headers_mut().clone_from(&q.headers);
        request
            .headers_mut()
            .entry("accept")
            .or_insert(HeaderValue::from_static("*/*"));
        // A synchronous hosted service owns its driver exclusively until the
        // body is consumed. Keep a ready sender across calls, with Hyper still
        // responsible for all framing, EOF and header validation.
        let response = if let Some(slot) = lane {
            let authority = request.uri().authority().ok_or(INVALID)?.clone();
            if slot.as_ref().is_none_or(|s| s.is_closed()) {
                let host = authority.host().trim_matches(['[', ']']);
                let port = authority.port_u16().unwrap_or(80);
                let tcp =
                    tokio::time::timeout(CONNECT, tokio::net::TcpStream::connect((host, port)))
                        .await
                        .map_err(|_| TIMEOUT)?
                        .map_err(|e| io_status(&e))?;
                tcp.set_nodelay(true).map_err(|e| io_status(&e))?;
                let (sender, connection) = hyper::client::conn::http1::Builder::new()
                    .read_buf_exact_size(Some(128 * 1024))
                    .handshake(hyper_util::rt::TokioIo::new(tcp))
                    .await
                    .map_err(|_| HTTP_ERROR)?;
                tokio::spawn(connection);
                *slot = Some(sender);
            }
            let sender = slot.as_mut().ok_or(FAIL)?;
            sender.ready().await.map_err(|_| HTTP_ERROR)?;
            request.headers_mut().insert(
                "host",
                HeaderValue::from_str(authority.as_str()).map_err(|_| INVALID)?,
            );
            *request.uri_mut() = Uri::builder()
                .path_and_query(
                    request
                        .uri()
                        .path_and_query()
                        .cloned()
                        .unwrap_or_else(|| hyper::http::uri::PathAndQuery::from_static("/")),
                )
                .build()
                .map_err(|_| INVALID)?;
            sender
                .send_request(request)
                .await
                .map_err(|e| nested_error(&e, 16).unwrap_or(HTTP_ERROR))?
        } else {
            client
                .request(request)
                .await
                .map_err(|e| nested_error(&e, 16).unwrap_or(HTTP_ERROR))?
        };
        let (parts, mut incoming) = response.into_parts();
        let length = incoming.size_hint().exact();
        if length.is_some_and(|n| n > q.limit as u64) {
            return Err(TOO_LARGE);
        }
        // A complete first frame needs no collector. For short replies,
        // release Hyper's much larger backing allocation immediately.
        let body = if incoming.is_end_stream() {
            Bytes::new()
        } else if let Some(size) = length {
            // Hyper enforces the declared length; validate even the last
            // frame before returning a partially received response.
            let mut assembled = Vec::new();
            loop {
                let Some(frame) = incoming.frame().await else {
                    // For split bodies Hyper schedules connection return on a
                    // separate task. Let it run before the next checkout can
                    // race it and open a redundant connection.
                    tokio::task::yield_now().await;
                    break Bytes::from(assembled);
                };
                let frame = frame.map_err(|e| nested_error(&e, 16).unwrap_or(HTTP_ERROR))?;
                let Ok(bytes) = frame.into_data() else {
                    continue;
                };
                if assembled.is_empty() && incoming.is_end_stream() {
                    break if bytes.len() < 16 * 1024 {
                        Bytes::copy_from_slice(&bytes)
                    } else {
                        bytes
                    };
                }
                if assembled.is_empty() {
                    assembled.reserve(size.min(1 << 24) as usize);
                }
                assembled.extend_from_slice(&bytes);
            }
        } else {
            // Bound chunked and EOF-framed bodies as they arrive.
            Limited::new(incoming, q.limit)
                .collect()
                .await
                .map_err(|e| {
                    if e.is::<http_body_util::LengthLimitError>() {
                        TOO_LARGE
                    } else {
                        nested_error(&*e, 16).unwrap_or(HTTP_ERROR)
                    }
                })?
                .to_bytes()
        };
        Ok(HttpResponse {
            head: Head {
                protocol: 1,
                status: i64::from(parts.status.as_u16()),
                headers: parts.headers,
                url: q.url.as_ref().unwrap().as_str().to_owned(),
                length,
            },
            body,
            ..HttpResponse::default()
        })
    }
}

// None always means "not started". Never replay an exchange after an error.
pub(super) fn send(q: &HttpRequest, hosted: bool) -> Option<HttpResponse> {
    if !eligible(q) || tokio::runtime::Handle::try_current().is_ok() {
        return None;
    }
    let uri = uri(q)?;
    let host = uri.authority()?;
    if remembered(&SHARED, host) {
        return None;
    }
    struct Permit;
    impl Drop for Permit {
        fn drop(&mut self) {
            ACTIVE.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let previous = ACTIVE.fetch_add(1, Ordering::Relaxed);
    let _permit = Permit;
    if previous >= MAX_DRIVERS {
        return None;
    }
    let mut driver = Driver::acquire(host)?;
    let started = Instant::now();
    let hot = driver.recent_fast_reply && driver.last.elapsed() < Duration::from_millis(1);
    if driver.last.elapsed() >= IDLE {
        driver.lane = None;
    }
    let result = driver.io.block_on(async {
        let exchange = async {
            let mut reply = std::pin::pin!(Driver::exchange(
                &driver.client,
                hosted.then_some(&mut driver.lane),
                q,
                uri.clone()
            ));
            // On a burst of short exchanges, keep the reactor polling briefly
            // instead of parking the caller immediately. Never extend the
            // budget across frames, or poll on a cold/slow connection.
            poll_fn(|cx| {
                let result = reply.as_mut().poll(cx);
                if result.is_pending() && hot && started.elapsed() < Duration::from_micros(96) {
                    cx.waker().wake_by_ref();
                }
                result
            })
            .await
        };
        match q.timeout {
            Some(deadline) => tokio::time::timeout(deadline, exchange)
                .await
                .unwrap_or(Err(TIMEOUT)),
            None => exchange.await,
        }
    });
    if result.is_ok() {
        driver.recent_fast_reply = started.elapsed() < Duration::from_micros(250);
        driver.last = Instant::now();
        if let Ok(mut pool) = POOL.lock() {
            if pool.len() == MAX_DRIVERS {
                pool.remove(0);
            }
            pool.push(driver);
        }
    }
    Some(result.unwrap_or_else(HttpResponse::failed))
}

// One buffered secure exchange on the synchronous service thread. Streamed
// requests keep the background runtime so a stalled caller cannot stall peers.
struct SecureDriver {
    setup: Setup,
    io: tokio::runtime::Runtime,
    h2: Option<H2Driver>,
    quic: super::quic_client::Cache,
    last: Instant,
}
thread_local! {
    static SECURE: std::cell::RefCell<Option<SecureDriver>> = const { std::cell::RefCell::new(None) };
}

type H2Sender = hyper::client::conn::http2::SendRequest<Empty<Bytes>>;
type H2Task = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The tasks of one HTTP/2 connection, polled together with the exchange that uses it.
#[derive(Clone, Default)]
struct H2Tasks(Arc<Mutex<Vec<H2Task>>>);

impl<F: Future<Output = ()> + Send + 'static> hyper::rt::Executor<F> for H2Tasks {
    fn execute(&self, task: F) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Box::pin(task));
    }
}

impl H2Tasks {
    /// Polls every task once and tells whether any of them ended.
    fn drive(&self, cx: &mut Context<'_>) -> bool {
        let take = || std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()));
        let mut tasks = take();
        let before = tasks.len();
        tasks.retain_mut(|task| task.as_mut().poll(cx).is_pending());
        let mut ended = tasks.len() < before;
        // Tasks started during this pass run in it too.
        loop {
            let mut fresh = take();
            if fresh.is_empty() {
                break;
            }
            let before = fresh.len();
            fresh.retain_mut(|task| task.as_mut().poll(cx).is_pending());
            ended |= fresh.len() < before;
            tasks.append(&mut fresh);
        }
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = tasks;
        ended
    }

    /// Hyper keeps this executor inside one of the tasks, so the cycle must
    /// be cut by hand to release the socket.
    fn clear(&self) {
        loop {
            let tasks = std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()));
            if tasks.is_empty() {
                return;
            }
            drop(tasks);
        }
    }
}

struct H2Lane {
    authority: Authority,
    sender: H2Sender,
    tasks: H2Tasks,
}

impl Drop for H2Lane {
    fn drop(&mut self) {
        self.tasks.clear();
    }
}

/// HTTP/2 connections that one synchronous thread drives through Hyper. It belongs to a
/// single `Setup`, so connections never cross trust settings.
struct H2Driver {
    tcp: hyper_util::service::TowerToHyperService<HttpConnector>,
    tls: tokio_rustls::TlsConnector,
    /// The most recently used connection is the last one.
    open: Vec<H2Lane>,
}

fn h2_error(error: hyper::Error) -> i64 {
    nested_error(&error, 16).unwrap_or(HTTP_ERROR)
}

/// Lets the runtime collect what reached the sockets while it was not running.
async fn refresh_io() {
    let mut waited = false;
    poll_fn(|cx| {
        if std::mem::replace(&mut waited, true) {
            Poll::Ready(())
        } else {
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await
}

impl H2Driver {
    fn new(setup: &Setup) -> Result<Self, i64> {
        // The same socket behavior as the shared reqwest client.
        let mut tcp = HttpConnector::new();
        tcp.enforce_http(false);
        tcp.set_nodelay(true);
        // Split across the resolved addresses, so a silent one leaves time for the next.
        tcp.set_connect_timeout(Some(CONNECT));
        tcp.set_keepalive(Some(Duration::from_secs(15)));
        tcp.set_keepalive_interval(Some(Duration::from_secs(15)));
        tcp.set_keepalive_retries(Some(3));
        #[cfg(any(target_os = "android", target_os = "fuchsia", target_os = "linux"))]
        tcp.set_tcp_user_timeout(Some(Duration::from_secs(30)));
        Ok(Self {
            tcp: hyper_util::service::TowerToHyperService::new(tcp),
            tls: tokio_rustls::TlsConnector::from(Arc::new(tls_config(setup)?)),
            open: Vec::new(),
        })
    }

    async fn connect(&self, uri: &Uri, authority: &Authority) -> Result<H2Lane, i64> {
        use hyper::service::Service;
        let host = uri.host().ok_or(INVALID)?.trim_matches(['[', ']']);
        let name = rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| INVALID)?;
        let opening = async {
            let tcp = self
                .tcp
                .call(uri.clone())
                .await
                .map_err(|e| nested_error(&e, 16).unwrap_or(HTTP_ERROR))?
                .into_inner();
            // Only h2 is offered and only h2 is spoken, as with reqwest's prior knowledge.
            let tls = self
                .tls
                .connect(name, tcp)
                .await
                .map_err(|e| nested_error(&e, 16).unwrap_or(TLS_ERROR))?;
            let tasks = H2Tasks::default();
            // Fixed windows: the adaptive one starts at 64 KiB and probes with pings.
            // This path holds the whole body anyway, so a wide window costs no extra memory.
            let (sender, connection) = hyper::client::conn::http2::Builder::new(tasks.clone())
                .initial_stream_window_size(H2_WINDOW)
                .initial_connection_window_size(H2_WINDOW * 2)
                .handshake(hyper_util::rt::TokioIo::new(tls))
                .await
                .map_err(h2_error)?;
            hyper::rt::Executor::execute(&tasks, async move {
                let _ = connection.await;
            });
            Ok(H2Lane {
                authority: authority.clone(),
                sender,
                tasks,
            })
        };
        tokio::time::timeout(CONNECT, opening)
            .await
            .map_err(|_| TIMEOUT)?
    }

    /// Moves a live connection to `uri` to the end and tells whether it was reused.
    async fn reach(&mut self, uri: &Uri) -> Result<bool, i64> {
        let authority = uri.authority().ok_or(INVALID)?;
        if let Some(i) = self.open.iter().position(|l| l.authority == *authority) {
            // A server may have closed the connection since the last reply.
            refresh_io().await;
            let lane = &self.open[i];
            let ended = poll_fn(|cx| Poll::Ready(lane.tasks.drive(cx))).await;
            if ended || lane.sender.is_closed() {
                self.open.remove(i);
            } else {
                self.open[i..].rotate_left(1);
                return Ok(true);
            }
        }
        let lane = self.connect(uri, authority).await?;
        if self.open.len() == MAX_DRIVERS {
            self.open.remove(0);
        }
        self.open.push(lane);
        Ok(false)
    }

    async fn exchange(
        &mut self,
        q: &HttpRequest,
        url: &Url,
        uri: &Uri,
    ) -> Result<HttpResponse, i64> {
        let reused = self.reach(uri).await?;
        let mut request = Request::new(Empty::new());
        *request.uri_mut() = uri.clone();
        *request.method_mut() = q.method.clone();
        *request.version_mut() = hyper::Version::HTTP_2;
        request.headers_mut().clone_from(&q.headers);
        request
            .headers_mut()
            .entry("accept")
            .or_insert(HeaderValue::from_static("*/*"));
        let lane = self.open.last_mut().ok_or(FAIL)?;
        match drive(
            &lane.tasks,
            receive(lane.sender.try_send_request(request), q, url),
        )
        .await
        {
            H2Outcome::Unsent(request) if reused => {
                self.open.pop();
                self.reach(uri).await?;
                let lane = self.open.last_mut().ok_or(FAIL)?;
                match drive(
                    &lane.tasks,
                    receive(lane.sender.try_send_request(request), q, url),
                )
                .await
                {
                    H2Outcome::Done(outcome) => outcome,
                    H2Outcome::Unsent(_) => Err(HTTP_ERROR),
                }
            }
            H2Outcome::Unsent(_) => Err(HTTP_ERROR),
            H2Outcome::Done(outcome) => outcome,
        }
    }
}

/// Runs `work` and the tasks of its connection in the same poll.
async fn drive<T>(tasks: &H2Tasks, work: impl Future<Output = T>) -> T {
    let mut work = std::pin::pin!(work);
    poll_fn(|cx| {
        let value = work.as_mut().poll(cx);
        if value.is_ready() {
            return value;
        }
        tasks.drive(cx);
        work.as_mut().poll(cx)
    })
    .await
}

enum H2Outcome {
    Done(Result<HttpResponse, i64>),
    /// A request that Hyper handed back without writing it.
    Unsent(Request<Empty<Bytes>>),
}

async fn receive(
    sent: impl Future<
        Output = Result<
            hyper::Response<hyper::body::Incoming>,
            hyper::client::conn::TrySendError<Request<Empty<Bytes>>>,
        >,
    >,
    q: &HttpRequest,
    url: &Url,
) -> H2Outcome {
    let response = match sent.await {
        Ok(response) => response,
        // Only an unwritten request may go again. Anything else is final.
        Err(mut error) => match error.take_message() {
            Some(request) => return H2Outcome::Unsent(request),
            None => return H2Outcome::Done(Err(h2_error(error.into_error()))),
        },
    };
    H2Outcome::Done(collect(response, q, url).await)
}

async fn collect(
    response: hyper::Response<hyper::body::Incoming>,
    q: &HttpRequest,
    url: &Url,
) -> Result<HttpResponse, i64> {
    let (parts, mut incoming) = response.into_parts();
    if parts.version != hyper::Version::HTTP_2 {
        return Err(HTTP_ERROR);
    }
    let length = incoming.size_hint().exact();
    if length.is_some_and(|n| n > q.limit as u64) {
        return Err(TOO_LARGE);
    }
    let mut body = Vec::with_capacity(length.unwrap_or(0).min(1 << 20) as usize);
    while let Some(frame) = incoming.frame().await {
        let Ok(chunk) = frame.map_err(h2_error)?.into_data() else {
            continue;
        };
        if chunk.len() > q.limit.saturating_sub(body.len()) {
            return Err(TOO_LARGE);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(HttpResponse {
        head: Head {
            protocol: 2,
            status: i64::from(parts.status.as_u16()),
            length,
            url: url.as_str().to_owned(),
            headers: parts.headers,
        },
        body: body.into(),
        ..Default::default()
    })
}

/// Bytes an HTTP/2 server may send ahead on one buffered exchange.
const H2_WINDOW: u32 = 8 << 20;

/// Whether a direct HTTP/2 connection to `authority` is open on this thread.
#[cfg(test)]
pub(super) fn h2_open(authority: &str) -> bool {
    SECURE.with(|cache| {
        cache
            .borrow()
            .as_ref()
            .and_then(|d| d.h2.as_ref())
            .is_some_and(|h| h.open.iter().any(|l| l.authority.as_str() == authority))
    })
}

pub(super) fn buffered(q: &HttpRequest) -> Option<HttpResponse> {
    // A previous stream or preconnect already owns a live background driver.
    if q.setup.protocol == 3 && q.quic.lock().ok()?.is_some() {
        return None;
    }
    if !matches!(q.setup.protocol, 2 | 3)
        || q.state != 0
        || tokio::runtime::Handle::try_current().is_ok()
        || !matches!(q.method, Method::GET | Method::HEAD)
        || !matches!(&q.body,Payload::Bytes(bytes) if bytes.is_empty())
        || !matches!(&q.fields, Fields::None)
        || q.setup.proxy.is_some()
        || q.setup.gzip
        || q.setup.redirects > 0
    {
        return None;
    }
    let url = q.url.as_ref()?;
    let target = if q.setup.protocol == 2 {
        // Cleartext HTTP/2 keeps the shared client.
        if url.scheme() != "https" {
            return None;
        }
        Some(uri(q)?)
    } else {
        None
    };
    SECURE.with(|cache| {
        let mut slot = cache.try_borrow_mut().ok()?;
        if let Some(host) = target.and_then(Uri::authority) {
            let open = slot.as_ref().is_some_and(|d| {
                d.setup == q.setup
                    && d.last.elapsed() <= Duration::from_secs(15)
                    && d.h2
                        .as_ref()
                        .is_some_and(|h| h.open.iter().any(|l| l.authority == *host))
            });
            if !open && remembered(&SHARED_H2, host) {
                return None;
            }
        }
        if slot
            .as_ref()
            .is_none_or(|d| d.setup != q.setup || d.last.elapsed() > Duration::from_secs(15))
        {
            let io = tokio::runtime::Builder::new_current_thread()
                .event_interval(1)
                .enable_all()
                .build()
                .ok()?;
            let h2 = if target.is_some() {
                Some(H2Driver::new(&q.setup).ok()?)
            } else {
                None
            };
            *slot = Some(SecureDriver {
                setup: q.setup.clone(),
                io,
                h2,
                quic: Default::default(),
                last: Instant::now(),
            });
        }
        let driver = slot.as_mut()?;
        let start = Instant::now();
        let burst = driver.last.elapsed() < Duration::from_millis(1);
        let outcome = driver.io.block_on(async {
            let mut run = std::pin::pin!(async {
                if let (Some(h2), Some(target)) = (driver.h2.as_mut(), target) {
                    match q.timeout {
                        Some(most) => tokio::time::timeout(most, h2.exchange(q, url, target))
                            .await
                            .unwrap_or(Err(TIMEOUT)),
                        None => h2.exchange(q, url, target).await,
                    }
                } else {
                    let mut request = q.clone();
                    request.quic = driver.quic.clone();
                    request.run_h3(None, None).await
                }
            });
            poll_fn(|cx| {
                let value = run.as_mut().poll(cx);
                if burst && value.is_pending() && start.elapsed() < Duration::from_micros(175) {
                    cx.waker().wake_by_ref();
                }
                value
            })
            .await
        });
        driver.last = Instant::now();
        if outcome.is_err() {
            *slot = None;
        }
        Some(outcome.unwrap_or_else(HttpResponse::failed))
    })
}
