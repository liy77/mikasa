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
            io,
            last: Instant::now(),
            recent_fast_reply: false,
        })
    }

    async fn exchange(&self, q: &HttpRequest, uri: Uri) -> Result<HttpResponse, i64> {
        let mut request = Request::new(Empty::new());
        *request.uri_mut() = uri;
        *request.method_mut() = q.method.clone();
        request.headers_mut().clone_from(&q.headers);
        request
            .headers_mut()
            .entry("accept")
            .or_insert(HeaderValue::from_static("*/*"));
        let response = self
            .client
            .request(request)
            .await
            .map_err(|e| nested_error(&e, 16).unwrap_or(HTTP_ERROR))?;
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
pub(super) fn send(q: &HttpRequest) -> Option<HttpResponse> {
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
    let result = driver.io.block_on(async {
        let exchange = async {
            let mut reply = std::pin::pin!(driver.exchange(q, uri.clone()));
            // On a burst of short exchanges, keep the reactor polling briefly
            // instead of parking the caller immediately. Never extend the
            // budget across frames, or poll on a cold/slow connection.
            poll_fn(|cx| {
                let result = reply.as_mut().poll(cx);
                if result.is_pending() && hot && started.elapsed() < Duration::from_micros(64) {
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
