//! A single, cancellable exchange. Pair by direct LAN address and compare
//! peer IDs before releasing either payload. Afterwards dial the pinned ID.
//! The embedding app is responsible for the OS credential vault and the UI.
use iroh::{endpoint::presets, Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr};
use std::{
    net::{IpAddr, SocketAddr},
    sync::mpsc,
    time::Duration,
};
use tokio::{
    sync::oneshot,
    time::{sleep, timeout},
};

const ALPN: &[u8] = b"mikasa/peer/1";
const LIMIT: usize = 2 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

pub enum PeerEvent {
    Invite(String),
    Confirm(String),
    Waiting,
    Received(String, Vec<u8>),
    Failed(String),
}

pub struct QuicPeer {
    events: mpsc::Receiver<PeerEvent>,
    consent: Option<oneshot::Sender<String>>,
    stop: Option<oneshot::Sender<()>>,
}
impl Drop for QuicPeer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|_| "runtime")
}

async fn bind(key: SecretKey, lan: bool) -> Result<Endpoint> {
    let builder = if lan {
        Endpoint::builder(presets::Minimal).relay_mode(iroh::RelayMode::Disabled)
    } else {
        Endpoint::builder(presets::N0)
    };
    builder
        .secret_key(key)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .map_err(|_| "bind")
}

fn local(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v) if v.is_private() || (cfg!(test) && v.is_loopback()))
}

fn target(text: &str) -> Result<(EndpointAddr, bool)> {
    let (id, addr) = text
        .trim()
        .split_once('@')
        .map_or((text.trim(), None), |(id, addr)| (id, Some(addr)));
    let id: EndpointId = id.parse().map_err(|_| "identity")?;
    if let Some(addr) = addr {
        let addr: SocketAddr = addr.parse().map_err(|_| "address")?;
        if !local(addr.ip()) || addr.port() == 0 {
            return Err("not LAN");
        }
        Ok((
            EndpointAddr::from_parts(id, [TransportAddr::Ip(addr)]),
            true,
        ))
    } else {
        Ok((EndpointAddr::new(id), false))
    }
}

impl QuicPeer {
    pub fn secret() -> String {
        hex::encode(SecretKey::generate().to_bytes())
    }
    pub fn identity(secret: &str) -> Result<String> {
        Ok(secret
            .parse::<SecretKey>()
            .map_err(|_| "secret")?
            .public()
            .to_string())
    }
    pub fn poll(&self) -> Option<PeerEvent> {
        self.events.try_recv().ok()
    }
    pub fn approve(&mut self, id: &str) {
        if let Some(allow) = self.consent.take() {
            let _ = allow.send(id.to_owned());
        }
    }

    pub fn listen(secret: &str, pinned: &str, body: Vec<u8>) -> Result<Self> {
        if body.len() > LIMIT {
            return Err("size");
        }
        let key: SecretKey = secret.parse().map_err(|_| "secret")?;
        let expected: Option<EndpointId> = if pinned.is_empty() {
            None
        } else {
            Some(pinned.parse().map_err(|_| "identity")?)
        };
        let (tx, events) = mpsc::channel();
        let (allow, approved) = oneshot::channel();
        let (stop, cancelled) = oneshot::channel();
        std::thread::Builder::new().name("quic-share".into()).spawn(move || {
            let result = runtime().and_then(|rt|rt.block_on(async {
                tokio::select! {
                    _ = cancelled => Err("cancelled"),
                    r = timeout(Duration::from_secs(180),serve(key,expected,&body,&tx,approved)) => r.unwrap_or(Err("timeout")),
                }
            }));
            let _ = tx.send(match result {
                Ok((id,data))=>PeerEvent::Received(id,data),
                Err(e)=>PeerEvent::Failed(e.into()),
            });
        }).map_err(|_|"thread")?;
        Ok(Self {
            events,
            consent: Some(allow),
            stop: Some(stop),
        })
    }

    /// Blocks the calling worker. First contact MUST include the local address.
    pub fn exchange(secret: &str, destination: &str, data: &[u8]) -> Result<Vec<u8>> {
        if data.len() > LIMIT {
            return Err("size");
        }
        let (peer, lan) = target(destination)?;
        let key: SecretKey = secret.parse().map_err(|_| "secret")?;
        runtime()?.block_on(async {
            timeout(Duration::from_secs(90), async {
                let ep = bind(key, lan).await?;
                let conn = ep.connect(peer, ALPN).await.map_err(|_| "connect")?;
                let (mut send, mut recv) = conn.open_bi().await.map_err(|_| "stream")?;
                send.write_all(&[1]).await.map_err(|_| "hello")?;
                let mut ready = [0];
                recv.read_exact(&mut ready)
                    .await
                    .map_err(|_| "authorization")?;
                if ready != [1] {
                    return Err("authorization");
                }
                send.write_all(data).await.map_err(|_| "send")?;
                send.finish().map_err(|_| "finish")?;
                let reply = recv.read_to_end(LIMIT).await.map_err(|_| "receive")?;
                conn.close(0u32.into(), b"done");
                ep.close().await;
                Ok(reply)
            })
            .await
            .unwrap_or(Err("timeout"))
        })
    }
}

async fn serve(
    key: SecretKey,
    expected: Option<EndpointId>,
    body: &[u8],
    tx: &mpsc::Sender<PeerEvent>,
    approval: oneshot::Receiver<String>,
) -> Result<(String, Vec<u8>)> {
    let ep = bind(key, expected.is_none()).await?;
    if expected.is_none() {
        let mut invite = None;
        for _ in 0..40 {
            let addr = ep.addr();
            if let Some(ip) = addr.ip_addrs().find(|a| local(a.ip())).copied() {
                invite = Some(format!("{}@{}", ep.id(), ip));
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
        tx.send(PeerEvent::Invite(invite.ok_or("LAN")?))
            .map_err(|_| "cancelled")?;
    } else {
        ep.online().await;
        tx.send(PeerEvent::Waiting).map_err(|_| "cancelled")?;
    }
    loop {
        let incoming = ep.accept().await.ok_or("closed")?;
        let Ok(Ok(conn)) = timeout(Duration::from_secs(6), incoming).await else {
            continue;
        };
        let who = conn.remote_id();
        if expected.is_some_and(|id| id != who) {
            conn.close(1u32.into(), b"unknown");
            continue;
        }
        let Ok(Ok((mut send, mut recv))) = timeout(Duration::from_secs(5), conn.accept_bi()).await
        else {
            continue;
        };
        let mut version = [0];
        if !matches!(
            timeout(Duration::from_secs(4), recv.read_exact(&mut version)).await,
            Ok(Ok(_))
        ) || version != [1]
        {
            continue;
        }
        if expected.is_none() {
            tx.send(PeerEvent::Confirm(who.to_string()))
                .map_err(|_| "cancelled")?;
            if approval.await.map_err(|_| "cancelled")? != who.to_string() {
                return Err("rejected");
            }
        }
        send.write_all(&[1]).await.map_err(|_| "authorization")?;
        let data = recv.read_to_end(LIMIT).await.map_err(|_| "receive")?;
        send.write_all(body).await.map_err(|_| "send")?;
        send.finish().map_err(|_| "finish")?;
        let _ = timeout(Duration::from_secs(5), conn.closed()).await;
        ep.close().await;
        return Ok((who.to_string(), data));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verified_local_exchange() {
        let a = QuicPeer::secret();
        let b = QuicPeer::secret();
        let mut host = QuicPeer::listen(&a, "", b"pc".to_vec()).unwrap();
        let PeerEvent::Invite(code) = host.events.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!("missing LAN")
        };
        let id = QuicPeer::identity(&b).unwrap();
        let client = std::thread::spawn(move || QuicPeer::exchange(&b, &code, b"phone"));
        let PeerEvent::Confirm(peer) = host.events.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!("missing peer")
        };
        assert_eq!(id, peer);
        assert!(!client.is_finished());
        host.approve(&id);
        assert_eq!(client.join().unwrap().unwrap(), b"pc");
        let PeerEvent::Received(_, data) =
            host.events.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!("no response")
        };
        assert_eq!(data, b"phone");
    }
    #[test]
    fn rejects_public_pairing_and_invalid_identity() {
        let id = QuicPeer::identity(&QuicPeer::secret()).unwrap();
        assert!(target(&format!("{id}@1.1.1.1:123")).is_err());
        assert!(target("garbage").is_err());
        assert!(QuicPeer::listen(&QuicPeer::secret(), "broken", vec![]).is_err());
    }
}

// iOS hosts call these on a worker queue and keep identity bytes in Keychain.
// No Rust allocation crosses the ABI. Buffers are owned by the caller.
#[cfg(target_os = "ios")]
mod mobile {
    use super::*;
    use std::{
        ffi::{c_char, CStr},
        ptr, slice,
    };

    #[no_mangle]
    pub unsafe extern "C" fn mikasa_peer_key(seed: *const c_char, out: *mut u8) -> bool {
        if out.is_null() {
            return false;
        }
        let key = if seed.is_null() {
            QuicPeer::secret()
        } else {
            let Ok(s) = CStr::from_ptr(seed).to_str() else {
                return false;
            };
            let Ok(id) = QuicPeer::identity(s) else {
                return false;
            };
            id
        };
        if key.len() != 64 {
            return false;
        }
        ptr::copy_nonoverlapping(key.as_ptr(), out, 64);
        *out.add(64) = 0;
        true
    }

    #[no_mangle]
    pub unsafe extern "C" fn mikasa_peer_exchange(
        key: *const c_char,
        peer: *const c_char,
        data: *const u8,
        n: usize,
        out: *mut u8,
        cap: usize,
    ) -> usize {
        if key.is_null() || peer.is_null() || out.is_null() || data.is_null() || n > LIMIT {
            return 0;
        }
        let (Ok(secret), Ok(target)) =
            (CStr::from_ptr(key).to_str(), CStr::from_ptr(peer).to_str())
        else {
            return 0;
        };
        let Ok(reply) = QuicPeer::exchange(secret, target, slice::from_raw_parts(data, n)) else {
            return 0;
        };
        if reply.len() > cap {
            return 0;
        }
        ptr::copy_nonoverlapping(reply.as_ptr(), out, reply.len());
        reply.len()
    }
}

#[cfg(test)]
mod separate_process {
    use super::*;
    use std::process::Command;

    #[test]
    fn device() {
        let Ok(invite) = std::env::var("MIKASA_QUIC_TEST_INVITE") else {
            return;
        };
        let secret = QuicPeer::secret();
        let reply = QuicPeer::exchange(&secret, &invite, b"from mobile").unwrap();
        assert_eq!(reply, b"from desktop");
    }

    #[test]
    fn pair_over_local_network() {
        let mut desktop =
            QuicPeer::listen(&QuicPeer::secret(), "", b"from desktop".to_vec()).unwrap();
        let PeerEvent::Invite(code) = desktop
            .events
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
        else {
            panic!("no LAN")
        };
        let mut device = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "separate_process::device"])
            .env("MIKASA_QUIC_TEST_INVITE", code)
            .spawn()
            .unwrap();
        let PeerEvent::Confirm(id) = desktop
            .events
            .recv_timeout(Duration::from_secs(12))
            .unwrap()
        else {
            panic!("no request")
        };
        assert!(device.try_wait().unwrap().is_none());
        desktop.approve(&id);
        assert!(device.wait().unwrap().success());
        let PeerEvent::Received(actual, data) = desktop
            .events
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
        else {
            panic!("no messages")
        };
        assert_eq!(actual, id);
        assert_eq!(data, b"from mobile");
    }
}
