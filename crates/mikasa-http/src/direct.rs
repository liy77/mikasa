//! Synchronous, bodyless HTTP/1 requests. Drive Hyper on the caller's thread:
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

pub(super) fn prefer_shared(q: &HttpRequest) {
    if q.setup != Setup::default() || !q.url.as_ref().is_some_and(|u| u.scheme() == "http") {
        return;
    }
    let Some(uri) = uri(q) else { return };
    let Some(host) = uri.authority() else { return };
    if let Ok(mut shared) = SHARED.lock() {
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
    if SHARED
        .lock()
        .ok()?
        .iter()
        .any(|(a, t)| a == host && t.elapsed() < IDLE)
    {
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
    client: Option<reqwest::Client>,
    quic: super::quic_client::Cache,
    last: Instant,
}
thread_local! {
    static SECURE: std::cell::RefCell<Option<SecureDriver>> = const { std::cell::RefCell::new(None) };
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
    SECURE.with(|cache| {
        let mut slot = cache.try_borrow_mut().ok()?;
        if slot
            .as_ref()
            .is_none_or(|d| d.setup != q.setup || d.last.elapsed() > Duration::from_secs(15))
        {
            let io = tokio::runtime::Builder::new_current_thread()
                .event_interval(1)
                .enable_all()
                .build()
                .ok()?;
            let client = if q.setup.protocol == 2 {
                Some(build_client(&q.setup).ok()?)
            } else {
                None
            };
            *slot = Some(SecureDriver {
                setup: q.setup.clone(),
                io,
                client,
                quic: Default::default(),
                last: Instant::now(),
            });
        }
        let driver = slot.as_mut()?;
        let start = Instant::now();
        let burst = driver.last.elapsed() < Duration::from_millis(1);
        let outcome = driver.io.block_on(async {
            let mut run = std::pin::pin!(async {
                if let Some(client) = &driver.client {
                    let mut request = client
                        .request(q.method.clone(), url.clone())
                        .headers(q.headers.clone());
                    if let Some(most) = q.timeout {
                        request = request.timeout(most);
                    }
                    let mut response = request.send().await.map_err(reqwest_error)?;
                    if response.version() != hyper::Version::HTTP_2 {
                        return Err(HTTP_ERROR);
                    }
                    let length = response.content_length();
                    if length.is_some_and(|n| n > q.limit as u64) {
                        return Err(TOO_LARGE);
                    }
                    let head = Head {
                        protocol: 2,
                        status: i64::from(response.status().as_u16()),
                        length,
                        url: response.url().as_str().to_owned(),
                        headers: std::mem::take(response.headers_mut()),
                    };
                    let mut body = Vec::with_capacity(length.unwrap_or(0).min(1 << 20) as usize);
                    while let Some(chunk) = response.chunk().await.map_err(reqwest_error)? {
                        if chunk.len() > q.limit.saturating_sub(body.len()) {
                            return Err(TOO_LARGE);
                        }
                        body.extend_from_slice(&chunk);
                    }
                    Ok(HttpResponse {
                        head,
                        body: body.into(),
                        ..Default::default()
                    })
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
