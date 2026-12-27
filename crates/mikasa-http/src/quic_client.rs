//! HTTP/3 over authenticated QUIC. One endpoint per transfer, owned by the
//! request task. Dropping the task also stops the driver and closes its UDP socket.
use super::*;
use bytes::Buf;
use http_body_util::BodyExt;
use quinn::crypto::rustls::QuicClientConfig;

struct Driver(tokio::task::JoinHandle<()>);
impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl HttpRequest {
    pub(super) fn start_h3(
        &self,
        stream: &mut HttpStream,
        tx: std::sync::mpsc::Sender<Part>,
        stall: Option<Duration>,
    ) -> Result<(), i64> {
        let url = self
            .url
            .as_ref()
            .filter(|u| self.state == 0 && u.scheme() == "https")
            .ok_or(INVALID)?;
        if self.setup.proxy.is_some()
            || self.setup.gzip
            || self.setup.redirects != 0
            || self.method == Method::CONNECT
        {
            return Err(INVALID);
        }
        let mut config = tls_config(&self.setup)?;
        config.alpn_protocols = vec![b"h3".to_vec()];
        let config = QuicClientConfig::try_from(config).map_err(|_| TLS_ERROR)?;
        let mut url = url.clone();
        url.set_fragment(None);
        let host = url
            .host()
            .ok_or(INVALID)?
            .to_string()
            .trim_matches(['[', ']'])
            .to_owned();
        let port = url.port_or_known_default().ok_or(INVALID)?;
        let mut request = hyper::Request::builder()
            .uri(url.as_str())
            .method(self.method.clone())
            .version(hyper::Version::HTTP_3)
            .body(())
            .map_err(|_| INVALID)?;
        request.headers_mut().clone_from(&self.headers);
        let head_only = self.method == Method::HEAD;
        let mut body = self.payload()?;
        let (ahead, limit, timeout) = (stream.waiting.clone(), self.limit, self.timeout);
        let task = runtime().ok_or(FAIL)?.spawn(async move {
            let work = async {
                let (endpoint, connection) = tokio::time::timeout(CONNECT, async {
                    let mut addresses = tokio::net::lookup_host((host.as_str(), port))
                        .await
                        .map_err(|_| ADDRESS)?;
                    let addr = addresses.next().ok_or(ADDRESS)?;
                    let local = if addr.is_ipv4() {
                        "0.0.0.0:0"
                    } else {
                        "[::]:0"
                    };
                    let mut endpoint = quinn::Endpoint::client(local.parse().unwrap())
                        .map_err(|e| io_status(&e))?;
                    endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(config)));
                    let connection = endpoint
                        .connect(addr, &host)
                        .map_err(|_| ADDRESS)?
                        .await
                        .map_err(|_| TLS_ERROR)?;
                    Ok::<_, i64>((endpoint, connection))
                })
                .await
                .map_err(|_| TIMEOUT)??;
                let (mut driver, mut sender) =
                    h3::client::new(h3_quinn::Connection::new(connection))
                        .await
                        .map_err(|_| HTTP_ERROR)?;
                let _driver = Driver(tokio::spawn(async move {
                    let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
                }));
                let mut transfer = sender.send_request(request).await.map_err(|_| HTTP_ERROR)?;
                while let Some(frame) = body.frame().await {
                    if let Ok(data) = frame.map_err(reqwest_error)?.into_data() {
                        transfer.send_data(data).await.map_err(|_| HTTP_ERROR)?;
                    }
                }
                transfer.finish().await.map_err(|_| HTTP_ERROR)?;
                let response = transfer.recv_response().await.map_err(|_| HTTP_ERROR)?;
                let length = response
                    .headers()
                    .get("content-length")
                    .map(|v| {
                        v.to_str()
                            .ok()
                            .and_then(|s| s.parse::<u64>().ok())
                            .ok_or(HTTP_ERROR)
                    })
                    .transpose()?;
                let status = response.status();
                let no_body = matches!(status.as_u16(), 204 | 304) || head_only;
                let length = if no_body { Some(0) } else { length };
                if length.is_some_and(|n| n > limit as u64) {
                    return Err(TOO_LARGE);
                }
                tx.send(Part::Head(Box::new(Head {
                    protocol: 3,
                    status: i64::from(status.as_u16()),
                    url: url.to_string(),
                    headers: response.into_parts().0.headers,
                    length,
                })))
                .map_err(|_| CANCELLED)?;
                let mut seen = 0;
                loop {
                    let next = match stall {
                        Some(most) => tokio::time::timeout(most, transfer.recv_data())
                            .await
                            .map_err(|_| TIMEOUT)?,
                        None => transfer.recv_data().await,
                    };
                    let Some(mut chunk) = next.map_err(|_| HTTP_ERROR)? else {
                        break;
                    };
                    let n = chunk.remaining();
                    if n > limit.saturating_sub(seen) {
                        return Err(TOO_LARGE);
                    }
                    seen += n;
                    if length.is_some_and(|len| seen as u64 > len) {
                        return Err(HTTP_ERROR);
                    }
                    ahead.fetch_add(n, Ordering::SeqCst);
                    tx.send(Part::Chunk(chunk.copy_to_bytes(n)))
                        .map_err(|_| CANCELLED)?;
                    while ahead.load(Ordering::SeqCst) > AHEAD {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                }
                if length.is_some_and(|len| seen as u64 != len) {
                    return Err(HTTP_ERROR);
                }
                endpoint.close(0u32.into(), b"");
                Ok(())
            };
            let status = match timeout {
                Some(t) => tokio::time::timeout(t, work).await.unwrap_or(Err(TIMEOUT)),
                None => work.await,
            };
            let _ = tx.send(Part::End(status.err().unwrap_or(0)));
        });
        stream.task = Some(task.abort_handle());
        Ok(())
    }
}
