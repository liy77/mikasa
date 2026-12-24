//! Bounded MQTT 3.1.1 sessions shared by the native-services bridge.
use rumqttc::{
    Client, Connection, ConnectionError, Event, MqttOptions, NetworkOptions, Outgoing, Packet,
    PingReq, Publish, QoS, RecvTimeoutError, Request, SubscribeReasonCode, TlsConfiguration,
    Transport,
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

const INVALID: i64 = -1;
const HANDLE: i64 = -2;
const TIMEOUT: i64 = -3;
const TRANSPORT: i64 = -4;
const REJECTED: i64 = -5;
const CAPACITY: i64 = -6;
const DISCONNECTED: i64 = -7;
const MAX_SESSIONS: usize = 16;
const MAX_PACK: usize = 256 * 1024;
const MAX_MESSAGES: usize = 32;
const MAX_SUBS: usize = 64;

type ResultCode<T> = Result<T, i64>;

#[derive(Default)]
pub(crate) struct MqttState {
    next: i64,
    sessions: BTreeMap<i64, Session>,
}

struct Session {
    options: MqttOptions,
    timeout: Duration,
    link: Option<(Client, Connection)>,
    messages: VecDeque<Publish>,
    subscriptions: BTreeMap<String, QoS>,
}

fn range(bank: &[u8], off: i64, len: i64) -> ResultCode<&[u8]> {
    let start = usize::try_from(off).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    bank.get(start..start.checked_add(len).ok_or(INVALID)?)
        .ok_or(INVALID)
}

fn words<const N: usize>(bank: &[u8], offset: i64) -> ResultCode<[i64; N]> {
    let slice = range(bank, offset, (N * 8) as i64)?;
    let mut fields = [0; N];
    for (word, bytes) in fields.iter_mut().zip(slice.chunks_exact(8)) {
        *word = i64::from_le_bytes(bytes.try_into().map_err(|_| INVALID)?);
    }
    Ok(fields)
}

fn string(bank: &[u8], off: i64, len: i64) -> ResultCode<String> {
    let bytes = range(bank, off, len)?;
    if bytes.len() > u16::MAX as usize {
        return Err(INVALID);
    }
    let value = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
    if value.chars().any(|c| {
        c == '\0'
            || ('\u{1}'..='\u{1f}').contains(&c)
            || ('\u{7f}'..='\u{9f}').contains(&c)
            || (0xfdd0..=0xfdef).contains(&(c as u32))
            || (c as u32 & 0xffff) >= 0xfffe
    }) {
        return Err(INVALID);
    }
    Ok(value.to_owned())
}

fn qos(value: i64) -> ResultCode<QoS> {
    match value {
        0 => Ok(QoS::AtMostOnce),
        1 => Ok(QoS::AtLeastOnce),
        2 => Ok(QoS::ExactlyOnce),
        _ => Err(INVALID),
    }
}

fn timeout(ms: i64) -> ResultCode<Duration> {
    if (1..=60_000).contains(&ms) {
        Ok(Duration::from_millis(ms as u64))
    } else {
        Err(INVALID)
    }
}

fn topic_valid(topic: &str, filter: bool) -> ResultCode<()> {
    if topic.is_empty() {
        return Err(INVALID);
    }
    if filter {
        let mut levels = topic.split('/').peekable();
        while let Some(level) = levels.next() {
            if (level.contains('+') && level != "+")
                || (level.contains('#') && (level != "#" || levels.peek().is_some()))
            {
                return Err(INVALID);
            }
        }
    } else if topic.contains(['+', '#']) {
        return Err(INVALID);
    }
    Ok(())
}

fn connect_options(bank: &[u8], offset: i64) -> ResultCode<Session> {
    let [host_off, host_len, port, id_off, id_len, tls, user_off, user_len, password_off, password_len, timeout_ms, keepalive, ca_off, ca_len] =
        words(bank, offset)?;
    let host = string(bank, host_off, host_len)?;
    let id = string(bank, id_off, id_len)?;
    let username = string(bank, user_off, user_len)?;
    let password = string(bank, password_off, password_len)?;
    let ca = range(bank, ca_off, ca_len)?;
    if host.is_empty()
        || id.is_empty()
        || host.len() > 253
        || (username.is_empty() && !password.is_empty())
        || !(1..=65535).contains(&port)
        || !(1..=65535).contains(&keepalive)
    {
        return Err(INVALID);
    }
    let timeout = timeout(timeout_ms)?;
    let mut options = MqttOptions::new(id, host, port as u16);
    options
        .set_clean_session(true)
        .set_keep_alive(Duration::from_secs(keepalive as u64))
        .set_max_packet_size(MAX_PACK, MAX_PACK)
        .set_inflight(1);
    if !username.is_empty() {
        options.set_credentials(username, password);
    }
    match tls {
        0 if ca.is_empty() => {}
        1 => {
            // Explicit provider avoids process-global provider ambiguity.
            let mut roots = rustls::RootCertStore::empty();
            if ca.is_empty() {
                roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            } else {
                roots
                    .add(rustls::pki_types::CertificateDer::from(ca.to_vec()))
                    .map_err(|_| INVALID)?;
            }
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .map_err(|_| INVALID)?
            .with_root_certificates(roots)
            .with_no_client_auth();
            options.set_transport(Transport::tls_with_config(TlsConfiguration::Rustls(
                Arc::new(config),
            )));
        }
        _ => return Err(INVALID),
    }
    Ok(Session {
        options,
        timeout,
        link: None,
        messages: VecDeque::new(),
        subscriptions: BTreeMap::new(),
    })
}

impl Session {
    fn deadline(&self) -> Instant {
        Instant::now() + self.timeout
    }

    fn reset(&mut self) {
        self.link = None;
    }

    fn event(&mut self, deadline: Instant) -> ResultCode<Event> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(TIMEOUT);
        }
        let (_, conn) = self.link.as_mut().ok_or(DISCONNECTED)?;
        let result = match conn.recv_timeout(left) {
            Ok(Ok(event)) => return Ok(event),
            Ok(Err(ConnectionError::NetworkTimeout | ConnectionError::FlushTimeout)) => TIMEOUT,
            // A deadline expiring during normal polling is not a transport failure.
            Err(RecvTimeoutError::Timeout) => return Err(TIMEOUT),
            Ok(Err(ConnectionError::ConnectionRefused(_))) => REJECTED,
            Err(RecvTimeoutError::Disconnected) => DISCONNECTED,
            Ok(Err(_)) => TRANSPORT,
        };
        // rumqttc has cleaned its wire state after a transport-level error.
        // Do not let it reconnect implicitly because that would lose subscriptions.
        self.reset();
        Err(result)
    }

    fn stash(&mut self, event: &Event) -> ResultCode<()> {
        if let Event::Incoming(Packet::Publish(publish)) = event {
            if self.messages.len() >= MAX_MESSAGES {
                self.reset();
                return Err(CAPACITY);
            }
            self.messages.push_back(publish.clone());
        }
        Ok(())
    }

    fn wait(
        &mut self,
        deadline: Instant,
        mut accept: impl FnMut(&Event) -> Option<ResultCode<i64>>,
    ) -> ResultCode<i64> {
        loop {
            let event = match self.event(deadline) {
                Ok(event) => event,
                Err(code) => {
                    self.reset();
                    return Err(code);
                }
            };
            self.stash(&event)?;
            if let Some(result) = accept(&event) {
                return result;
            }
        }
    }

    fn connect(&mut self, deadline: Instant) -> ResultCode<i64> {
        self.reset();
        let (client, mut conn) = Client::new(self.options.clone(), 4);
        let mut network = NetworkOptions::new();
        network.set_connection_timeout(self.timeout.as_secs().max(1));
        conn.eventloop.set_network_options(network);
        self.link = Some((client, conn));
        self.wait(deadline, |event| match event {
            Event::Incoming(Packet::ConnAck(_)) => Some(Ok(1)),
            _ => None,
        })
    }

    fn client(&self) -> ResultCode<&Client> {
        Ok(&self.link.as_ref().ok_or(DISCONNECTED)?.0)
    }

    fn subscribe(&mut self, topic: String, qos: QoS, deadline: Instant) -> ResultCode<i64> {
        if !self.subscriptions.contains_key(&topic) && self.subscriptions.len() >= MAX_SUBS {
            return Err(CAPACITY);
        }
        self.client()?
            .try_subscribe(topic.clone(), qos)
            .map_err(|_| TRANSPORT)?;
        let mut pkid = None;
        let granted = self.wait(deadline, |event| match event {
            Event::Outgoing(Outgoing::Subscribe(id)) => {
                pkid = Some(*id);
                None
            }
            Event::Incoming(Packet::SubAck(ack)) if Some(ack.pkid) == pkid => {
                Some(match ack.return_codes.as_slice() {
                    [SubscribeReasonCode::Success(q)] if (*q as u8) <= qos as u8 => Ok(*q as i64),
                    _ => Err(REJECTED),
                })
            }
            _ => None,
        })?;
        self.subscriptions.insert(topic, qos);
        Ok(granted)
    }

    fn unsubscribe(&mut self, topic: String) -> ResultCode<i64> {
        self.client()?
            .try_unsubscribe(topic.clone())
            .map_err(|_| TRANSPORT)?;
        let mut pkid = None;
        self.wait(self.deadline(), |event| match event {
            Event::Outgoing(Outgoing::Unsubscribe(id)) => {
                pkid = Some(*id);
                None
            }
            Event::Incoming(Packet::UnsubAck(ack)) if Some(ack.pkid) == pkid => Some(Ok(1)),
            _ => None,
        })?;
        self.subscriptions.remove(&topic);
        Ok(1)
    }

    fn publish(
        &mut self,
        topic: String,
        qos: QoS,
        retain: bool,
        bytes: Vec<u8>,
    ) -> ResultCode<i64> {
        if topic.len().saturating_add(bytes.len()).saturating_add(16) > MAX_PACK {
            return Err(CAPACITY);
        }
        self.client()?
            .try_publish(topic, qos, retain, bytes)
            .map_err(|_| TRANSPORT)?;
        let mut pkid = None;
        self.wait(self.deadline(), |event| match event {
            Event::Outgoing(Outgoing::Publish(id)) => {
                pkid = Some(*id);
                if qos == QoS::AtMostOnce {
                    Some(Ok(1))
                } else {
                    None
                }
            }
            Event::Incoming(Packet::PubAck(ack))
                if qos == QoS::AtLeastOnce && Some(ack.pkid) == pkid =>
            {
                Some(Ok(1))
            }
            Event::Incoming(Packet::PubComp(ack))
                if qos == QoS::ExactlyOnce && Some(ack.pkid) == pkid =>
            {
                Some(Ok(1))
            }
            _ => None,
        })
    }

    fn ping(&mut self) -> ResultCode<i64> {
        let (_, conn) = self.link.as_mut().ok_or(DISCONNECTED)?;
        // If automatic keepalive already sent a ping, wait for its PINGRESP.
        if !conn.eventloop.state.await_pingresp {
            conn.eventloop.pending.push_back(Request::PingReq(PingReq));
        }
        self.wait(self.deadline(), |event| match event {
            Event::Incoming(Packet::PingResp) => Some(Ok(1)),
            _ => None,
        })
    }

    fn disconnect(&mut self) -> ResultCode<i64> {
        self.client()?.try_disconnect().map_err(|_| TRANSPORT)?;
        let result = self.wait(self.deadline(), |event| match event {
            Event::Outgoing(Outgoing::Disconnect) => Some(Ok(1)),
            _ => None,
        });
        self.reset();
        result
    }

    fn reconnect(&mut self) -> ResultCode<i64> {
        let deadline = self.deadline();
        self.connect(deadline)?;
        // MQTT clean session loses subscriptions; restore previously acknowledged ones.
        let subscriptions = self.subscriptions.clone();
        for (topic, qos) in subscriptions {
            if let Err(code) = self.subscribe(topic, qos, deadline) {
                self.reset();
                return Err(code);
            }
        }
        Ok(1)
    }

    fn poll(&mut self, out: &mut [u8], duration: Duration) -> ResultCode<i64> {
        let deadline = Instant::now() + duration;
        while self.messages.is_empty() {
            let event = match self.event(deadline) {
                Ok(event) => event,
                Err(TIMEOUT) if self.link.is_some() => return Ok(0),
                Err(code) => return Err(code),
            };
            self.stash(&event)?;
        }
        let message = self.messages.front().ok_or(TRANSPORT)?;
        let topic = message.topic.as_bytes();
        let payload = &message.payload;
        let len = 32 + topic.len() + payload.len();
        if out.len() < len {
            return Err(CAPACITY);
        }
        for (slot, value) in out[..32].chunks_exact_mut(8).zip([
            topic.len() as i64,
            payload.len() as i64,
            message.qos as i64,
            i64::from(message.retain),
        ]) {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        out[32..32 + topic.len()].copy_from_slice(topic);
        out[32 + topic.len()..len].copy_from_slice(payload);
        self.messages.pop_front();
        Ok(len as i64)
    }
}

impl MqttState {
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if !(300..=309).contains(&op) {
            return Err(format!("unsupported native MQTT operation {op}"));
        }
        Ok(self.run(op, args, bank).unwrap_or_else(|code| code))
    }

    fn run(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> ResultCode<i64> {
        if op == 300 {
            if [b, c, d] != [0; 3] {
                return Err(INVALID);
            }
            if self.sessions.len() >= MAX_SESSIONS {
                return Err(CAPACITY);
            }
            let mut session = connect_options(bank, a)?;
            session.connect(session.deadline())?;
            self.next = self.next.checked_add(1).ok_or(CAPACITY)?;
            self.sessions.insert(self.next, session);
            return Ok(self.next);
        }
        let session = self.sessions.get_mut(&a).ok_or(HANDLE)?;
        match op {
            301 | 306 | 307 | 308 | 309 if [b, c, d] != [0; 3] => Err(INVALID),
            301 => session.disconnect(),
            302 => {
                let topic = string(bank, b, c)?;
                topic_valid(&topic, true)?;
                session.subscribe(topic, qos(d)?, session.deadline())
            }
            303 => {
                if d != 0 {
                    return Err(INVALID);
                }
                let topic = string(bank, b, c)?;
                topic_valid(&topic, true)?;
                session.unsubscribe(topic)
            }
            304 => {
                if [c, d] != [0; 2] {
                    return Err(INVALID);
                }
                let [off, len, p_off, p_len, q, retain] = words(bank, b)?;
                let topic = string(bank, off, len)?;
                topic_valid(&topic, false)?;
                let payload = range(bank, p_off, p_len)?;
                if payload.len() > MAX_PACK {
                    return Err(CAPACITY);
                }
                if !(0..=1).contains(&retain) {
                    return Err(INVALID);
                }
                session.publish(topic, qos(q)?, retain == 1, payload.to_vec())
            }
            305 => {
                let duration = timeout(d)?;
                range(bank, b, c)?;
                let out = &mut bank[b as usize..b as usize + c as usize];
                session.poll(out, duration)
            }
            306 => session.ping(),
            307 => session.reconnect(),
            308 => Ok(i64::from(session.link.is_some())),
            309 => {
                let _ = session.disconnect();
                self.sessions.remove(&a);
                Ok(1)
            }
            _ => Err(INVALID),
        }
    }
}
