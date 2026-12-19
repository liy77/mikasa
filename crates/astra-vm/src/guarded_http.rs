//! Host-granted HTTP for the restricted tree-walk VM route only.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use mikasa_syntax::ast::Span;
use url::{Host, Origin, Url};

use crate::{error::RuntimeError, value::Value};

const MAX_TIMEOUT_MS: i64 = 30_000;
const MAX_BODY_BYTES: i64 = 1_048_576;
const MAX_URL_BYTES: usize = 4096;
const MAX_REQUESTS: u8 = 16;

#[cfg(feature = "jit")]
#[path = "guarded_http_jit.rs"]
pub mod jit;

#[path = "guarded_http_aot.rs"]
pub mod aot;

/// Checked print fragments shared by the compiled guarded frontends.
#[derive(Debug)]
pub enum PrintPart {
    Literal(String),
    Status,
    Success,
    Body,
    Error,
}

/// HTTP data returned to an explicitly granted host caller.
pub struct HttpTextResponse {
    pub status: u16,
    pub body: String,
}

/// One origin and one destination address minted by the embedding host, not by a script.
pub struct HttpGrant {
    origin: Origin,
    address: SocketAddr,
    client: reqwest::Client,
    requests: Cell<u8>,
    cancelled: Arc<AtomicBool>,
}

impl HttpGrant {
    /// The host may pin an HTTPS hostname to a supplied IP; no DNS occurs in the VM.
    /// Plain HTTP is accepted only for numeric loopback, for local development.
    pub fn new(origin: &str, connect_ip: Option<IpAddr>) -> Result<Self, &'static str> {
        let origin = parse_url(origin)?;
        if origin.path() != "/" || origin.query().is_some() {
            return Err("http_grant_requires_origin");
        }
        let host = origin.host().ok_or("http_invalid_url")?;
        let port = origin.port_or_known_default().ok_or("http_invalid_url")?;
        if port == 0 {
            return Err("http_invalid_url");
        }
        let ip: IpAddr = match host {
            Host::Domain(_) if origin.scheme() == "https" => {
                connect_ip.ok_or("http_hostname_requires_pinned_ip")?
            }
            Host::Domain(_) => return Err("http_plaintext_requires_loopback"),
            Host::Ipv4(ip) => ip.into(),
            Host::Ipv6(ip) => ip.into(),
        };
        if connect_ip.is_some_and(|pinned| pinned != ip) {
            return Err("http_ip_pin_mismatch");
        }
        if origin.scheme() == "http" && !ip.is_loopback() {
            return Err("http_plaintext_requires_loopback");
        }
        if ip.is_unspecified() || ip.is_multicast() {
            return Err("http_invalid_destination");
        }
        let address = SocketAddr::new(ip, port);
        // Use the established offline verifier and bundled public roots, not
        // a platform chain engine that may fetch certificate intermediates.
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| "http_client_setup")?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .http1_only()
            .retry(reqwest::retry::never())
            .pool_max_idle_per_host(0)
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .dns_resolver(Arc::new(PinnedResolver {
                host: host.to_string(),
                address,
            }))
            .build()
            .map_err(|_| "http_client_setup")?;
        Ok(Self {
            origin: origin.origin(),
            address,
            client,
            requests: Cell::new(0),
            cancelled: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// A trusted host can set this flag to cancel the outstanding HTTP future.
    /// The synchronous VM polls this flag every 10 ms while driving network I/O.
    pub fn cancellation_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    fn check_cancelled(&self) -> Result<(), &'static str> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err("http_cancelled");
        }
        Ok(())
    }

    /// Execute one bounded request on behalf of a trusted host.
    pub fn get_text(
        &self,
        url: &str,
        timeout_ms: i64,
        max_bytes: i64,
    ) -> Result<HttpTextResponse, &'static str> {
        self.check_cancelled()?;
        if !(1..=MAX_TIMEOUT_MS).contains(&timeout_ms) || !(1..=MAX_BODY_BYTES).contains(&max_bytes)
        {
            return Err("http_invalid_limits");
        }
        let url = parse_url(url)?;
        if url.origin() != self.origin {
            return Err("http_denied");
        }
        if self.requests.get() >= MAX_REQUESTS {
            return Err("http_request_budget");
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err("http_nested_runtime");
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "http_client_setup")?;
        self.requests.set(self.requests.get() + 1);
        let timeout = Duration::from_millis(timeout_ms as u64);
        let (status, body) = runtime.block_on(async {
            tokio::select! {
                biased;
                _ = self.wait_cancelled() => Err("http_cancelled"),
                result = tokio::time::timeout(timeout, self.read_response(url, max_bytes as usize)) => {
                    result.map_err(|_| "http_deadline")?
                }
            }
        })?;
        self.check_cancelled()?;
        Ok(HttpTextResponse { status, body })
    }

    fn get(&self, url: &str, timeout_ms: i64, max_bytes: i64) -> Result<Value, &'static str> {
        let HttpTextResponse { status, body } = self.get_text(url, timeout_ms, max_bytes)?;
        Ok(Value::Struct {
            name: "Response".into(),
            fields: Rc::new(RefCell::new(HashMap::from([
                ("status".into(), Value::Int(i64::from(status))),
                ("ok".into(), Value::Bool((200..300).contains(&status))),
                ("body".into(), Value::Str(body)),
            ]))),
        })
    }

    async fn wait_cancelled(&self) {
        while !self.cancelled.load(Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn read_response(&self, url: Url, maximum: usize) -> Result<(u16, String), &'static str> {
        let mut response = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(|_| "http_transport")?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            return Err("http_redirect");
        }
        if response
            .content_length()
            .is_some_and(|n| n > maximum as u64)
        {
            return Err("http_body_limit");
        }
        if response
            .headers()
            .get(reqwest::header::CONTENT_ENCODING)
            .is_some_and(|value| value.as_bytes() != b"identity")
        {
            return Err("http_unsupported_encoding");
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "http_transport")? {
            if chunk.len() > maximum - body.len() {
                return Err("http_body_limit");
            }
            body.extend_from_slice(&chunk);
            tokio::task::yield_now().await;
        }
        let body = String::from_utf8(body).map_err(|_| "http_invalid_utf8")?;
        Ok((status, body))
    }
}

struct PinnedResolver {
    host: String,
    address: SocketAddr,
}

impl reqwest::dns::Resolve for PinnedResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allowed = name.as_str() == self.host;
        let address = self.address;
        Box::pin(async move {
            if allowed {
                Ok(Box::new(std::iter::once(address)) as reqwest::dns::Addrs)
            } else {
                Err(Box::new(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "ungranted host",
                ))
                .into())
            }
        })
    }
}

fn parse_url(text: &str) -> Result<Url, &'static str> {
    if text.len() > MAX_URL_BYTES
        || text.contains('\\')
        || text.bytes().any(|b| b.is_ascii_control() || b == b' ')
    {
        return Err("http_invalid_url");
    }
    let (scheme, rest) = text.split_once("://").ok_or("http_invalid_url")?;
    if !matches!(scheme, "http" | "https") {
        return Err("http_invalid_url");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("http_invalid_url");
    }
    let url = Url::parse(text).map_err(|_| "http_invalid_url")?;
    if url.host().is_none() || url.fragment().is_some() {
        return Err("http_invalid_url");
    }
    Ok(url)
}

pub(crate) fn call(
    grant: Option<&HttpGrant>,
    function: &str,
    args: &[Value],
    span: Span,
) -> Result<Value, RuntimeError> {
    match (function, args) {
        ("get_text", [Value::Str(url), Value::Int(timeout_ms), Value::Int(max_bytes)]) => {
            let result = match grant {
                Some(grant) => grant.get(url, *timeout_ms, *max_bytes),
                None => Err("http_denied"),
            };
            Ok(match result {
                Ok(data) => Value::ok(data),
                Err(code) => Value::err(Value::Str(code.into())),
            })
        }
        ("get_text", _) => Err(RuntimeError::new(
            "http_guarded::get_text expects a URL, timeout in milliseconds and maximum bytes",
            span,
        )),
        _ => Err(RuntimeError::new("unknown http_guarded function", span)),
    }
}

/// Deny unknown native leaves rather than trying to enumerate effectful future APIs.
pub(crate) fn builtin_allowed(module: &str, name: &str) -> bool {
    match module {
        "json" => matches!(
            name,
            "decode"
                | "lookup"
                | "kind"
                | "as_int"
                | "as_float"
                | "as_bool"
                | "as_string"
                | "encode"
                | "object_keys"
                | "array_len"
        ),
        "csv_text" => matches!(name, "parse" | "stringify"),
        "text_data" => matches!(
            name,
            "scalar_count"
                | "scalar_slice"
                | "utf8_to_bytes"
                | "utf8_from_bytes"
                | "stable_unique_ints"
        ),
        "zlib_bytes" => matches!(name, "zlib_compress_bytes" | "zlib_decompress_bytes"),
        "reflect" => name == "of",
        "url" => matches!(
            name,
            "encode" | "encode_component" | "decode" | "join" | "query2"
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_embedding_host_can_cancel_before_any_network_io() {
        let grant = HttpGrant::new("http://127.0.0.1:18000", None).unwrap();
        grant.cancellation_flag().store(true, Ordering::Release);
        assert_eq!(
            grant.get("http://127.0.0.1:18000/", 20, 100),
            Err("http_cancelled")
        );
    }

    #[test]
    fn host_flag_cancels_a_stalled_local_response() {
        use std::{net::TcpListener, thread, time::Instant};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let grant = HttpGrant::new(&origin, None).unwrap();
        let cancellation = grant.cancellation_flag();
        let server = thread::spawn(move || {
            let start = Instant::now();
            loop {
                match listener.accept() {
                    Ok((_socket, _)) => {
                        cancellation.store(true, Ordering::Release);
                        thread::sleep(Duration::from_millis(200));
                        break;
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        assert!(start.elapsed() < Duration::from_secs(2));
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("test loopback listener: {error}"),
                }
            }
        });
        assert_eq!(grant.get(&origin, 1_000, 8), Err("http_cancelled"));
        server.join().unwrap();
    }

    #[test]
    fn explicit_grants_reject_plaintext_nonlocal_and_unpinned_domains() {
        assert_eq!(
            HttpGrant::new("http://192.0.2.10", None).err(),
            Some("http_plaintext_requires_loopback")
        );
        assert_eq!(
            HttpGrant::new("https://example.invalid", None).err(),
            Some("http_hostname_requires_pinned_ip")
        );
        let pinned = HttpGrant::new(
            "https://example.invalid:8443",
            Some("192.0.2.10".parse().unwrap()),
        )
        .unwrap();
        assert_eq!(pinned.address(), "192.0.2.10:8443".parse().unwrap());
        assert_eq!(
            pinned.get("https://example.invalid/", 20, 100),
            Err("http_denied")
        );
        assert!(HttpGrant::new("http://127.0.0.1/path", None).is_err());
    }
}
