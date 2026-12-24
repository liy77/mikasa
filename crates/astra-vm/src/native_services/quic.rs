//! Native QUIC/TLS 1.3 service. Receives only checked byte-bank descriptors.
//! The shared service dispatcher is responsible for capability authorization.
use bytes::Bytes;
use quinn::{
    crypto::rustls::{QuicClientConfig, QuicServerConfig},
    Connection, Endpoint, RecvStream, SendStream, TransportConfig, VarInt,
};
use rustls::{
    pki_types::{CertificateDer, PrivateKeyDer},
    RootCertStore,
};
use std::{
    collections::BTreeMap, future::Future, net::SocketAddr, ops::Range, sync::Arc, time::Duration,
};
use tokio::runtime::Runtime;

const MAX_HANDLES: usize = 1024;
const MAX_CERTS: usize = 16;
const MAX_CERT_BYTES: usize = 1024 * 1024;
const MAX_REASON_BYTES: usize = 1024;

type ServiceResult<T> = Result<T, String>;

struct ConnectionSlot {
    endpoint: i64,
    connection: Connection,
    pending_datagram: Option<Bytes>,
}
struct StreamSlot {
    connection: i64,
    send: Option<SendStream>,
    recv: Option<RecvStream>,
}

#[derive(Default)]
pub(crate) struct QuicState {
    // A dedicated two-worker Tokio runtime keeps packet processing alive
    // between blocking ABI invocations. No external subprocess or FFI shim.
    runtime: Option<Runtime>,
    next: i64,
    endpoints: BTreeMap<i64, Endpoint>,
    connections: BTreeMap<i64, ConnectionSlot>,
    streams: BTreeMap<i64, StreamSlot>,
}

fn error(context: &str, cause: impl std::fmt::Display) -> String {
    format!("QUIC {context}: {cause}")
}
fn range(bank: &[u8], off: i64, len: i64) -> ServiceResult<Range<usize>> {
    let off = usize::try_from(off).map_err(|_| "QUIC negative or invalid offset")?;
    let len = usize::try_from(len).map_err(|_| "QUIC negative or invalid length")?;
    let end = off
        .checked_add(len)
        .ok_or("QUIC byte-bank range overflow")?;
    if end > bank.len() {
        return Err("QUIC byte-bank range out of bounds".into());
    }
    Ok(off..end)
}
fn data(bank: &[u8], off: i64, len: i64) -> ServiceResult<&[u8]> {
    Ok(&bank[range(bank, off, len)?])
}
fn text(bank: &[u8], off: i64, len: i64) -> ServiceResult<&str> {
    std::str::from_utf8(data(bank, off, len)?).map_err(|e| error("UTF-8", e))
}
fn address(bank: &[u8], off: i64, len: i64) -> ServiceResult<SocketAddr> {
    text(bank, off, len)?
        .parse()
        .map_err(|e| error("numeric socket address", e))
}
fn descriptor<const N: usize>(bank: &[u8], offset: i64) -> ServiceResult<[i64; N]> {
    let bytes = data(bank, offset, (N * 8) as i64)?;
    let mut fields = [0; N];
    for (field, word) in fields.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *field = i64::from_le_bytes(*word);
    }
    Ok(fields)
}
fn copy_out(bank: &mut [u8], off: i64, cap: i64, value: &[u8]) -> ServiceResult<i64> {
    let target = range(bank, off, cap)?;
    if target.len() < value.len() {
        return Err(format!(
            "QUIC response buffer too small: need {} bytes",
            value.len()
        ));
    }
    bank[target.start..target.start + value.len()].copy_from_slice(value);
    Ok(value.len() as i64)
}
fn duration(ms: i64) -> ServiceResult<Duration> {
    if !(1..=60_000).contains(&ms) {
        return Err("QUIC timeout must be 1..60000 milliseconds".into());
    }
    Ok(Duration::from_millis(ms as u64))
}
fn wait<T, E: std::fmt::Display>(
    rt: &Runtime,
    ms: i64,
    context: &str,
    future: impl Future<Output = Result<T, E>>,
) -> ServiceResult<T> {
    let time = duration(ms)?;
    rt.block_on(async { tokio::time::timeout(time, future).await })
        .map_err(|_| format!("QUIC {context}: timeout"))?
        .map_err(|e| error(context, e))
}
fn code(n: i64) -> ServiceResult<VarInt> {
    VarInt::from_u64(u64::try_from(n).map_err(|_| "QUIC invalid error code")?)
        .map_err(|_| "QUIC error code must be 0..2^62-1".into())
}
fn certificates(mut blob: &[u8]) -> ServiceResult<Vec<CertificateDer<'static>>> {
    if blob.len() > MAX_CERT_BYTES {
        return Err("QUIC certificate chain exceeds 1 MiB".into());
    }
    let mut out = Vec::new();
    while !blob.is_empty() {
        if blob.len() < 4 || out.len() == MAX_CERTS {
            return Err("QUIC invalid certificate list (maximum 16 entries)".into());
        }
        let n = u32::from_le_bytes(blob[..4].try_into().unwrap()) as usize;
        blob = &blob[4..];
        if n == 0 || n > blob.len() {
            return Err("QUIC invalid DER certificate length".into());
        }
        out.push(CertificateDer::from(blob[..n].to_vec()));
        blob = &blob[n..];
    }
    Ok(out)
}
fn alpn(bank: &[u8], off: i64, len: i64) -> ServiceResult<Vec<Vec<u8>>> {
    let value = data(bank, off, len)?;
    if value.is_empty() || value.len() > 255 {
        return Err("QUIC ALPN must contain 1..255 bytes".into());
    }
    Ok(vec![value.to_vec()])
}
fn transport() -> Arc<TransportConfig> {
    let mut t = TransportConfig::default();
    t.max_concurrent_bidi_streams(64u8.into());
    t.max_concurrent_uni_streams(64u8.into());
    t.stream_receive_window((256u32 * 1024).into());
    t.receive_window((1024u32 * 1024).into());
    t.send_window(1024 * 1024);
    t.datagram_receive_buffer_size(Some(64 * 1024));
    t.datagram_send_buffer_size(64 * 1024);
    Arc::new(t)
}
fn server_config(bank: &[u8], d: [i64; 8]) -> ServiceResult<quinn::ServerConfig> {
    let certs = certificates(data(bank, d[2], d[3])?)?;
    if certs.is_empty() {
        return Err("QUIC server requires a certificate chain".into());
    }
    let key = data(bank, d[4], d[5])?;
    if key.is_empty() || key.len() > 65536 {
        return Err("QUIC server private key must be 1..65536 DER bytes".into());
    }
    let key = PrivateKeyDer::try_from(key.to_vec()).map_err(|e| error("private key", e))?;
    // Explicit provider and TLS 1.3 only; no insecure verifier or early data.
    let mut tls = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|e| error("TLS version", e))?
    .with_no_client_auth()
    .with_single_cert(certs, key)
    .map_err(|e| error("server certificates", e))?;
    tls.alpn_protocols = alpn(bank, d[6], d[7])?;
    tls.max_early_data_size = 0;
    let tls = QuicServerConfig::try_from(tls).map_err(|e| error("server TLS config", e))?;
    let mut conf = quinn::ServerConfig::with_crypto(Arc::new(tls));
    conf.transport_config(transport());
    conf.max_incoming(64);
    conf.incoming_buffer_size(64 * 1024);
    conf.incoming_buffer_size_total(1024 * 1024);
    Ok(conf)
}
fn client_config(bank: &[u8], d: [i64; 6]) -> ServiceResult<quinn::ClientConfig> {
    let certs = certificates(data(bank, d[2], d[3])?)?;
    let mut roots = RootCertStore::empty();
    if certs.is_empty() {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    } else {
        for cert in certs {
            roots.add(cert).map_err(|e| error("trust root", e))?;
        }
    }
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|e| error("TLS version", e))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    tls.alpn_protocols = alpn(bank, d[4], d[5])?;
    tls.enable_early_data = false;
    let tls = QuicClientConfig::try_from(tls).map_err(|e| error("client TLS config", e))?;
    let mut conf = quinn::ClientConfig::new(Arc::new(tls));
    conf.transport_config(transport());
    Ok(conf)
}
impl QuicState {
    fn runtime(&self) -> &Runtime {
        self.runtime.as_ref().expect("QUIC runtime initialized")
    }
    fn allocate(&mut self) -> ServiceResult<i64> {
        if self.endpoints.len() + self.connections.len() + self.streams.len() >= MAX_HANDLES {
            return Err("QUIC handle limit exceeded".into());
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or("QUIC handle space exhausted")?;
        Ok(self.next)
    }
    fn endpoint(&self, id: i64) -> ServiceResult<&Endpoint> {
        self.endpoints
            .get(&id)
            .ok_or_else(|| "QUIC invalid endpoint handle".into())
    }
    fn connection(&self, id: i64) -> ServiceResult<&Connection> {
        self.connections
            .get(&id)
            .map(|s| &s.connection)
            .ok_or_else(|| "QUIC invalid connection handle".into())
    }
    fn remove_connection(&mut self, id: i64, reason: &[u8], code: VarInt) -> ServiceResult<()> {
        let slot = self
            .connections
            .remove(&id)
            .ok_or("QUIC invalid connection handle")?;
        slot.connection.close(code, reason);
        self.streams.retain(|_, stream| stream.connection != id);
        Ok(())
    }

    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> ServiceResult<i64> {
        let [a, b, c, d] = args;
        // A read-only resource probe must not create a runtime or perform I/O.
        if op == 423 {
            if [b, c, d] != [0; 3] {
                return Err("QUIC reserved operation arguments must be zero".into());
            }
            return Ok(if self.endpoints.contains_key(&a) {
                1
            } else if self.connections.contains_key(&a) {
                2
            } else if self.streams.contains_key(&a) {
                3
            } else {
                -2
            });
        }
        if !matches!(op, 400..=407 | 410..=422) {
            return Err(format!("QUIC unknown operation {op}"));
        }
        let nonzero_reserved = match op {
            400 | 401 | 416 | 419 | 422 => b != 0 || c != 0 || d != 0,
            402 | 403 | 405 => d != 0,
            404 | 410..=413 | 417 | 418 => c != 0 || d != 0,
            _ => false,
        };
        if nonzero_reserved {
            return Err("QUIC reserved operation arguments must be zero".into());
        }
        if matches!(op, 400 | 401) && self.endpoints.len() >= 32 {
            return Err("QUIC endpoint limit exceeded".into());
        }
        if matches!(op, 403 | 404) && self.connections.len() >= 256 {
            return Err("QUIC connection limit exceeded".into());
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err("QUIC synchronous ABI cannot block an existing async runtime".into());
        }
        if self.runtime.is_none() {
            self.runtime = Some(
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .map_err(|e| error("runtime", e))?,
            );
        }
        match op {
            400 => {
                let fields = descriptor::<8>(bank, a)?;
                let bind = address(bank, fields[0], fields[1])?;
                let conf = server_config(bank, fields)?;
                let id = self.allocate()?;
                let endpoint = {
                    let _guard = self.runtime().enter();
                    Endpoint::server(conf, bind).map_err(|e| error("server bind", e))?
                };
                self.endpoints.insert(id, endpoint);
                Ok(id)
            }
            401 => {
                let fields = descriptor::<6>(bank, a)?;
                let bind = address(bank, fields[0], fields[1])?;
                let conf = client_config(bank, fields)?;
                let id = self.allocate()?;
                let mut endpoint = {
                    let _guard = self.runtime().enter();
                    Endpoint::client(bind).map_err(|e| error("client bind", e))?
                };
                endpoint.set_default_client_config(conf);
                self.endpoints.insert(id, endpoint);
                Ok(id)
            }
            402 => {
                let addr = self
                    .endpoint(a)?
                    .local_addr()
                    .map_err(|e| error("local address", e))?;
                copy_out(bank, b, c, addr.to_string().as_bytes())
            }
            403 => {
                duration(c)?;
                let fields = descriptor::<4>(bank, b)?;
                let peer = address(bank, fields[0], fields[1])?;
                let name = text(bank, fields[2], fields[3])?;
                if name.is_empty() || name.len() > 253 {
                    return Err("QUIC TLS server name must be 1..253 UTF-8 bytes".into());
                }
                let id = self.allocate()?;
                let endpoint = self.endpoint(a)?;
                let rt = self.runtime();
                let connection = wait(rt, c, "connect/TLS verification", async {
                    endpoint
                        .connect(peer, name)
                        .map_err(|e| e.to_string())?
                        .await
                        .map_err(|e| e.to_string())
                })?;
                self.connections.insert(
                    id,
                    ConnectionSlot {
                        endpoint: a,
                        connection,
                        pending_datagram: None,
                    },
                );
                Ok(id)
            }
            404 => {
                duration(b)?;
                let id = self.allocate()?;
                let endpoint = self.endpoint(a)?;
                let connection = wait(self.runtime(), b, "accept/TLS handshake", async {
                    endpoint
                        .accept()
                        .await
                        .ok_or("endpoint closed".to_owned())?
                        .await
                        .map_err(|e| e.to_string())
                })?;
                self.connections.insert(
                    id,
                    ConnectionSlot {
                        endpoint: a,
                        connection,
                        pending_datagram: None,
                    },
                );
                Ok(id)
            }
            405 => {
                let addr = self.connection(a)?.remote_address();
                copy_out(bank, b, c, addr.to_string().as_bytes())
            }
            406 | 407 => {
                let code = code(b)?;
                let reason = data(bank, c, d)?;
                if reason.len() > MAX_REASON_BYTES {
                    return Err("QUIC close reason exceeds 1024 bytes".into());
                }
                if op == 407 {
                    self.remove_connection(a, reason, code)?;
                } else {
                    let endpoint = self
                        .endpoints
                        .remove(&a)
                        .ok_or("QUIC invalid endpoint handle")?;
                    endpoint.close(code, reason);
                    let children: Vec<i64> = self
                        .connections
                        .iter()
                        .filter_map(|(&id, slot)| (slot.endpoint == a).then_some(id))
                        .collect();
                    for id in children {
                        self.remove_connection(id, reason, code)?;
                    }
                    // Allow a bounded good-faith effort to transmit the
                    // CONNECTION_CLOSE packets before dropping the socket.
                    // Local invalidation has already succeeded; QUIC cannot
                    // promise remote delivery in the presence of packet loss.
                    let _ = self.runtime().block_on(async {
                        tokio::time::timeout(Duration::from_secs(2), endpoint.wait_idle()).await
                    });
                }
                Ok(0)
            }
            410..=413 => {
                duration(b)?;
                let id = self.allocate()?;
                let connection = self.connection(a)?;
                let rt = self.runtime();
                let (send, recv) = match op {
                    410 => {
                        let (s, r) =
                            wait(rt, b, "open bidirectional stream", connection.open_bi())?;
                        (Some(s), Some(r))
                    }
                    411 => {
                        let (s, r) =
                            wait(rt, b, "accept bidirectional stream", connection.accept_bi())?;
                        (Some(s), Some(r))
                    }
                    412 => (
                        Some(wait(
                            rt,
                            b,
                            "open unidirectional stream",
                            connection.open_uni(),
                        )?),
                        None,
                    ),
                    _ => (
                        None,
                        Some(wait(
                            rt,
                            b,
                            "accept unidirectional stream",
                            connection.accept_uni(),
                        )?),
                    ),
                };
                self.streams.insert(
                    id,
                    StreamSlot {
                        connection: a,
                        send,
                        recv,
                    },
                );
                Ok(id)
            }
            414 | 415 => {
                let target = range(bank, b, c)?;
                if target.is_empty() {
                    return Err("QUIC stream operation requires a nonempty byte range".into());
                }
                let rt = self.runtime.as_ref().unwrap();
                let stream = self
                    .streams
                    .get_mut(&a)
                    .ok_or("QUIC invalid stream handle")?;
                if op == 414 {
                    let send = stream
                        .send
                        .as_mut()
                        .ok_or("QUIC stream has no writable half")?;
                    // write() is cancellation-safe; caller repeats partial writes.
                    Ok(wait(rt, d, "stream write", send.write(&bank[target]))? as i64)
                } else {
                    let recv = stream
                        .recv
                        .as_mut()
                        .ok_or("QUIC stream has no readable half")?;
                    Ok(
                        wait(rt, d, "stream read", recv.read(&mut bank[target]))?.unwrap_or(0)
                            as i64,
                    )
                }
            }
            416..=418 => {
                let stream = self
                    .streams
                    .get_mut(&a)
                    .ok_or("QUIC invalid stream handle")?;
                match op {
                    416 => {
                        stream
                            .send
                            .as_mut()
                            .ok_or("QUIC stream has no writable half")?
                            .finish()
                            .map_err(|e| error("stream finish", e))?;
                        stream.send.take();
                    }
                    417 => {
                        stream
                            .send
                            .as_mut()
                            .ok_or("QUIC stream has no writable half")?
                            .reset(code(b)?)
                            .map_err(|e| error("stream reset", e))?;
                        stream.send.take();
                    }
                    _ => {
                        stream
                            .recv
                            .as_mut()
                            .ok_or("QUIC stream has no readable half")?
                            .stop(code(b)?)
                            .map_err(|e| error("stream stop", e))?;
                        stream.recv.take();
                    }
                }
                Ok(0)
            }
            419 => {
                let mut stream = self
                    .streams
                    .remove(&a)
                    .ok_or("QUIC invalid stream handle")?;
                if let Some(send) = &mut stream.send {
                    let _ = send.reset(0u8.into());
                }
                if let Some(recv) = &mut stream.recv {
                    let _ = recv.stop(0u8.into());
                }
                Ok(0)
            }
            420 => {
                let bytes = data(bank, b, c)?;
                let connection = self.connection(a)?;
                let maximum = connection
                    .max_datagram_size()
                    .ok_or("QUIC peer does not support datagrams")?;
                if bytes.len() > maximum {
                    return Err(format!("QUIC datagram exceeds maximum {maximum} bytes"));
                }
                wait(
                    self.runtime(),
                    d,
                    "send datagram",
                    connection.send_datagram_wait(Bytes::copy_from_slice(bytes)),
                )?;
                Ok(bytes.len() as i64)
            }
            421 => {
                let target = range(bank, b, c)?;
                duration(d)?;
                let rt = self.runtime.as_ref().unwrap();
                let slot = self
                    .connections
                    .get_mut(&a)
                    .ok_or("QUIC invalid connection handle")?;
                if slot.pending_datagram.is_none() {
                    slot.pending_datagram = Some(wait(
                        rt,
                        d,
                        "receive datagram",
                        slot.connection.read_datagram(),
                    )?);
                }
                let bytes = slot.pending_datagram.as_ref().unwrap();
                if bytes.len() > target.len() {
                    return Err(format!(
                        "QUIC datagram buffer too small: need {} bytes (retained)",
                        bytes.len()
                    ));
                }
                let bytes = slot.pending_datagram.take().unwrap();
                bank[target.start..target.start + bytes.len()].copy_from_slice(&bytes);
                Ok(bytes.len() as i64)
            }
            422 => Ok(self.connection(a)?.max_datagram_size().unwrap_or(0) as i64),
            _ => unreachable!(),
        }
    }
}
impl Drop for QuicState {
    fn drop(&mut self) {
        for endpoint in self.endpoints.values() {
            endpoint.close(0u8.into(), b"service shutdown");
        }
        self.streams.clear();
        self.connections.clear();
        self.endpoints.clear();
        // Runtime drop on a Tokio worker can panic. This service may itself
        // be owned by an async host, so shut down without blocking that host.
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }
}
