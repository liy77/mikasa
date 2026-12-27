// Shared real Chromium CDP host for Astra and Rust-transpiled @browser.
// The WebSocket is loopback-only and belongs to a browser we launched with
// an exclusive temporary profile. Browser state is never taken from a user profile.
mod __mikasa_browser_host {
    use super::__mikasa_host_process::resolve_executable;
    use base64::Engine;
    use serde_json::{json, Value};
    use std::{
        collections::{BTreeMap, VecDeque},
        fs,
        io::{self, Read, Write},
        net::{Ipv4Addr, SocketAddr, TcpStream},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::{
            atomic::{AtomicU64, Ordering},
            Arc, Mutex,
        },
        thread,
        time::{Duration, Instant},
    };
    use tungstenite::{client::client_with_config, protocol::WebSocketConfig, Message, WebSocket};
    pub const INVALID: i64 = -1;
    pub const NOT_FOUND: i64 = -2;
    pub const IO: i64 = -5;
    pub const BAD_HANDLE: i64 = -7;
    pub const TIMEOUT: i64 = -8;
    pub const LIMIT: i64 = -9;
    pub const PROTOCOL: i64 = -12;
    const MAX_MSG: usize = 16 * 1024 * 1024;
    const MAX_TEXT: usize = 65536;
    static NEXT_PROFILE: AtomicU64 = AtomicU64::new(0);
    type Error = (i64, String);
    type Result<T> = std::result::Result<T, Error>;
    fn err(code: i64, msg: impl Into<String>) -> Error {
        let mut message = msg.into();
        if message.len() > 8192 {
            let mut end = 8192;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
        }
        (code, message)
    }
    fn timeout(ms: i64) -> Result<Instant> {
        if !(1..=60000).contains(&ms) {
            return Err(err(INVALID, "Browser timeout must be 1..60000 ms"));
        }
        Ok(Instant::now() + Duration::from_millis(ms as u64))
    }
    fn remaining(deadline: Instant) -> Result<Duration> {
        let duration = deadline.saturating_duration_since(Instant::now());
        if duration.is_zero() {
            Err(err(TIMEOUT, "Browser operation timed out"))
        } else {
            Ok(duration.max(Duration::from_millis(1)))
        }
    }
    fn browser_executable(spec: &str) -> Result<String> {
        if spec.is_empty() || spec.len() > 4096 || spec.contains('\0') {
            return Err(err(INVALID, "Invalid browser executable"));
        }
        let path = Path::new(spec);
        if path.is_absolute() {
            return resolve_executable(spec, std::env::var_os("PATH").as_deref())
                .map_err(|c| err(c, "Browser executable not available"));
        }
        if path.file_name() != Some(path.as_os_str()) {
            return Err(err(
                INVALID,
                "Use a browser command name or an absolute executable path",
            ));
        }
        let name = spec.to_ascii_lowercase();
        let alias = name.trim_end_matches(".exe");
        let chrome = matches!(
            alias,
            "chrome" | "google-chrome" | "google-chrome-stable" | "chromium" | "chromium-browser"
        );
        let edge = matches!(
            alias,
            "edge" | "msedge" | "microsoft-edge" | "microsoft-edge-stable"
        );
        let mut candidates = Vec::new();
        if cfg!(windows) {
            if edge {
                candidates.push("msedge.exe".to_owned())
            } else if chrome {
                candidates.push("chrome.exe".to_owned());
                candidates.push("chromium.exe".to_owned())
            } else if name.ends_with(".exe") {
                candidates.push(spec.to_owned())
            } else {
                candidates.push(format!("{spec}.exe"))
            }
        } else {
            candidates.push(spec.to_owned());
            if chrome {
                candidates.extend(
                    ["google-chrome", "chromium", "chromium-browser"]
                        .into_iter()
                        .map(str::to_owned),
                );
            }
            if edge {
                candidates.extend(
                    ["microsoft-edge", "microsoft-edge-stable", "msedge"]
                        .into_iter()
                        .map(str::to_owned),
                );
            }
        }
        let path = std::env::var_os("PATH");
        for candidate in candidates {
            if let Ok(exe) = resolve_executable(&candidate, path.as_deref()) {
                return Ok(exe);
            }
        }
        // Known installation locations are checked literally; never fetch or install.
        #[cfg(windows)]
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
            {
                let relative = if edge {
                    "Microsoft/Edge/Application/msedge.exe"
                } else if chrome {
                    "Google/Chrome/Application/chrome.exe"
                } else {
                    continue;
                };
                if let Some(p) = root.join(relative).to_str() {
                    if let Ok(exe) = resolve_executable(p, None) {
                        return Ok(exe);
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            let p = if edge {
                "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"
            } else if chrome {
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
            } else {
                ""
            };
            if let Ok(exe) = resolve_executable(p, None) {
                return Ok(exe);
            }
        }
        Err(err(
            NOT_FOUND,
            "Installed Chromium/Edge executable not found; supply its absolute path",
        ))
    }
    struct Profile(PathBuf);
    impl Profile {
        fn new() -> Result<Self> {
            for _ in 0..32 {
                let path = std::env::temp_dir().join(format!(
                    "mikasa-browser-{}-{}",
                    std::process::id(),
                    NEXT_PROFILE.fetch_add(1, Ordering::Relaxed)
                ));
                #[cfg_attr(not(unix), allow(unused_mut))]
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                match builder.create(&path) {
                    Ok(()) => return Ok(Self(path)),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => {
                        return Err(err(
                            IO,
                            format!("Cannot create isolated browser profile: {e}"),
                        ))
                    }
                }
            }
            Err(err(LIMIT, "Cannot allocate isolated browser profile"))
        }
    }
    impl Drop for Profile {
        fn drop(&mut self) {
            // This exact directory was exclusively created by this instance.
            // No existing user's profile is opened, deleted or reused.
            // Chromium renderer processes may release temporary profile files shortly after the parent exits.
            for _ in 0..40 {
                if fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
    struct OwnedChild(Child);
    impl Drop for OwnedChild {
        fn drop(&mut self) {
            let _ = self.terminate(Instant::now() + Duration::from_secs(1));
        }
    }
    impl OwnedChild {
        fn terminate(&mut self, deadline: Instant) -> bool {
            if self.0.try_wait().ok().flatten().is_some() {
                return true;
            }
            let _ = self.0.kill();
            loop {
                if self.0.try_wait().ok().flatten().is_some() {
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    // Drain stderr continuously so Chromium can never block on a full pipe.
    // Retain only the last 6 KiB, and expose it only on startup failure.
    // The reader owns the process pipe, not a browser/profile or host resource.
    struct StartupDiagnostics {
        tail: Arc<Mutex<VecDeque<u8>>>,
        reader: thread::JoinHandle<()>,
    }
    impl StartupDiagnostics {
        fn attach(child: &mut Child) -> Result<Self> {
            let mut stderr = child
                .stderr
                .take()
                .ok_or(err(IO, "Browser startup stderr pipe unavailable"))?;
            let tail = Arc::new(Mutex::new(VecDeque::with_capacity(6144)));
            let output = Arc::clone(&tail);
            let reader = thread::Builder::new()
                .name("mikasa-browser-stderr".to_owned())
                .spawn(move || {
                    let mut chunk = [0u8; 1024];
                    loop {
                        let n = match stderr.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => n,
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        };
                        let Ok(mut tail) = output.lock() else {
                            break;
                        };
                        for byte in &chunk[..n] {
                            if tail.len() == 6144 {
                                tail.pop_front();
                            }
                            tail.push_back(*byte);
                        }
                    }
                })
                .map_err(|e| err(IO, format!("Cannot read browser startup stderr: {e}")))?;
            Ok(Self { tail, reader })
        }
        fn failure(&self, code: i64, stage: &str, detail: &str, exited: bool) -> Error {
            // Give an already-exited process's reader a short chance to finish;
            // never join (Chromium subprocesses may still hold the pipe).
            if exited {
                for _ in 0..10 {
                    if self.reader.is_finished() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            }
            let bytes = self
                .tail
                .lock()
                .ok()
                .map(|q| q.iter().copied().collect::<Vec<_>>())
                .unwrap_or_default();
            let diagnostic = String::from_utf8_lossy(&bytes);
            let diagnostic = diagnostic.trim();
            if diagnostic.is_empty() {
                err(code, format!("Browser startup ({stage}): {detail}"))
            } else {
                err(code,format!("Browser startup ({stage}): {detail}\nBrowser stderr (bounded tail):\n{diagnostic}"))
            }
        }
    }
    struct Cdp {
        socket: WebSocket<TcpStream>,
        child: OwnedChild,
        _profile: Profile,
        next: u64,
        closed: bool,
    }
    impl Cdp {
        fn launch(spec: &str, headless: bool, ms: i64) -> Result<Self> {
            let deadline = timeout(ms)?;
            let path = browser_executable(spec)?;
            let profile = Profile::new()?;
            let port_file = profile.0.join("DevToolsActivePort");
            let mut command = Command::new(path);
            let mut user_data = std::ffi::OsString::from("--user-data-dir=");
            user_data.push(&profile.0);
            command
                .args([
                    "--remote-debugging-port=0",
                    "--remote-debugging-address=127.0.0.1",
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--disable-background-networking",
                    "--disable-component-update",
                    "--disable-sync",
                    "--disable-extensions",
                    "--disable-default-apps",
                    "--window-size=1280,720",
                ])
                .arg(user_data);
            if headless {
                command.arg("--headless=new");
            }
            // No --no-sandbox, no existing debugging endpoint, no user profile.
            command
                .arg("about:blank")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            let mut child = OwnedChild(
                command
                    .spawn()
                    .map_err(|e| err(IO, format!("Cannot start browser: {e}")))?,
            );
            let diagnostic = StartupDiagnostics::attach(&mut child.0)?;
            let (port, endpoint) = loop {
                if let Ok(meta) = fs::metadata(&port_file) {
                    if meta.is_file() && meta.len() <= 4096 {
                        if let Ok(text) = fs::read_to_string(&port_file) {
                            let mut lines = text.lines();
                            if let (Some(port), Some(endpoint)) = (
                                lines
                                    .next()
                                    .and_then(|s| s.trim().parse::<u16>().ok())
                                    .filter(|p| *p != 0),
                                lines.next(),
                            ) {
                                let endpoint = endpoint.trim();
                                if endpoint.starts_with("/devtools/browser/")
                                    && endpoint.len() < 512
                                    && endpoint.bytes().all(|b| {
                                        b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_')
                                    })
                                {
                                    break (port, endpoint.to_owned());
                                }
                            }
                        }
                    }
                }
                if let Some(status) = child.0.try_wait().map_err(|e| err(IO, e.to_string()))? {
                    return Err(diagnostic.failure(
                        IO,
                        "DevTools endpoint",
                        &format!(
                            "browser exited ({status}) before publishing its private endpoint"
                        ),
                        true,
                    ));
                }
                let wait = remaining(deadline).map_err(|(code, detail)| {
                    diagnostic.failure(code, "DevTools endpoint", &detail, false)
                })?;
                thread::sleep(Duration::from_millis(20).min(wait));
            };
            let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
            let connect_deadline = remaining(deadline).map_err(|(code, detail)| {
                diagnostic.failure(code, "CDP connect", &detail, false)
            })?;
            let stream = TcpStream::connect_timeout(&address, connect_deadline)
                .map_err(|e| diagnostic.failure(IO, "CDP connect", &e.to_string(), false))?;
            stream
                .set_nodelay(true)
                .map_err(|e| err(IO, e.to_string()))?;
            stream
                .set_read_timeout(Some(remaining(deadline)?))
                .map_err(|e| err(IO, e.to_string()))?;
            stream
                .set_write_timeout(Some(remaining(deadline)?))
                .map_err(|e| err(IO, e.to_string()))?;
            let config = WebSocketConfig::default()
                .max_message_size(Some(MAX_MSG))
                .max_frame_size(Some(MAX_MSG))
                .write_buffer_size(0)
                .max_write_buffer_size(MAX_MSG);
            let (socket, _) = client_with_config(
                format!("ws://127.0.0.1:{port}{endpoint}"),
                stream,
                Some(config),
            )
            .map_err(|e| diagnostic.failure(PROTOCOL, "CDP handshake", &e.to_string(), false))?;
            let mut cdp = Self {
                socket,
                child,
                _profile: profile,
                next: 0,
                closed: false,
            };
            cdp.call(None, "Browser.getVersion", json!({}), deadline)
                .map_err(|(code, detail)| {
                    diagnostic.failure(code, "Browser.getVersion", &detail, false)
                })?;
            Ok(cdp)
        }
        fn socket_error(e: tungstenite::Error) -> Error {
            match e {
                tungstenite::Error::Io(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    err(TIMEOUT, "Browser operation timed out")
                }
                _ => err(PROTOCOL, format!("CDP connection: {e}")),
            }
        }
        fn call(
            &mut self,
            session: Option<&str>,
            method: &str,
            params: Value,
            deadline: Instant,
        ) -> Result<Value> {
            self.next = self
                .next
                .checked_add(1)
                .ok_or(err(LIMIT, "CDP request limit reached"))?;
            let id = self.next;
            let mut request = json!({"id":id,"method":method,"params":params});
            if let Some(id) = session {
                request["sessionId"] = json!(id);
            }
            let text = serde_json::to_string(&request).map_err(|e| err(INVALID, e.to_string()))?;
            if text.len() > MAX_TEXT {
                return Err(err(LIMIT, "CDP request too large"));
            }
            self.socket
                .get_mut()
                .set_write_timeout(Some(remaining(deadline)?))
                .map_err(|e| err(IO, e.to_string()))?;
            self.socket
                .send(Message::Text(text.into()))
                .map_err(Self::socket_error)?;
            loop {
                self.socket
                    .get_mut()
                    .set_read_timeout(Some(remaining(deadline)?))
                    .map_err(|e| err(IO, e.to_string()))?;
                match self.socket.read().map_err(Self::socket_error)? {
                    Message::Text(text) => {
                        let v: Value = serde_json::from_str(&text)
                            .map_err(|_| err(PROTOCOL, "Malformed CDP response"))?;
                        if v["id"].as_u64() != Some(id) {
                            continue;
                        }
                        if let Some(e) = v.get("error") {
                            return Err(err(
                                PROTOCOL,
                                e["message"].as_str().unwrap_or("CDP command failed"),
                            ));
                        }
                        return v
                            .get("result")
                            .cloned()
                            .ok_or(err(PROTOCOL, "Missing CDP result"));
                    }
                    Message::Close(_) => {
                        return Err(err(PROTOCOL, "Browser closed its private CDP connection"))
                    }
                    Message::Ping(_) => {
                        self.socket.flush().map_err(Self::socket_error)?;
                    }
                    _ => {}
                }
            }
        }
        fn shutdown(&mut self, deadline: Instant) -> bool {
            if self.closed {
                return self.child.0.try_wait().ok().flatten().is_some();
            }
            self.closed = true;
            // Graceful shutdown of the browser associated with this profile,
            // falling back only to the exact child process we started.
            let grace = deadline.min(Instant::now() + Duration::from_millis(500));
            let _ = self.call(None, "Browser.close", json!({}), grace);
            while Instant::now() < grace {
                if self.child.0.try_wait().ok().flatten().is_some() {
                    return true;
                }
                thread::sleep(Duration::from_millis(10));
            }
            self.child.terminate(deadline)
        }
        fn page(&mut self, deadline: Instant) -> Result<(String, String)> {
            let target = self.call(
                None,
                "Target.createTarget",
                json!({"url":"about:blank"}),
                deadline,
            )?["targetId"]
                .as_str()
                .ok_or(err(PROTOCOL, "Missing target ID"))?
                .to_owned();
            let session = match self.call(
                None,
                "Target.attachToTarget",
                json!({"targetId":target,"flatten":true}),
                deadline,
            ) {
                Ok(value) => value["sessionId"].as_str().map(str::to_owned),
                Err(e) => {
                    let _ = self.call(
                        None,
                        "Target.closeTarget",
                        json!({"targetId":target}),
                        deadline,
                    );
                    return Err(e);
                }
            }
            .ok_or(err(PROTOCOL, "Missing page session ID"))?;
            self.call(Some(&session), "Page.enable", json!({}), deadline)?;
            self.call(Some(&session), "DOM.enable", json!({}), deadline)?;
            Ok((target, session))
        }
        fn evaluate(&mut self, session: &str, expr: &str, deadline: Instant) -> Result<Value> {
            let duration = remaining(deadline)?.as_millis().min(60000) as u64;
            let r=self.call(Some(session),"Runtime.evaluate",json!({"expression":expr,"returnByValue":true,"awaitPromise":true,"timeout":duration}),deadline)?;
            if let Some(e) = r.get("exceptionDetails") {
                return Err(err(
                    PROTOCOL,
                    e["exception"]["description"]
                        .as_str()
                        .or_else(|| e["text"].as_str())
                        .unwrap_or("JavaScript evaluation threw"),
                ));
            }
            if r["result"].get("unserializableValue").is_some() {
                return Err(err(PROTOCOL, "JavaScript value is not JSON-transferable"));
            }
            Ok(r["result"].get("value").cloned().unwrap_or(Value::Null))
        }
        fn query(&mut self, session: &str, selector: &str, deadline: Instant) -> Result<i64> {
            loop {
                let attempt: Result<i64> = (|| {
                    let doc = self.call(
                        Some(session),
                        "DOM.getDocument",
                        json!({"depth":0}),
                        deadline,
                    )?;
                    let root = doc["root"]["nodeId"]
                        .as_i64()
                        .ok_or(err(PROTOCOL, "Missing DOM root"))?;
                    self.call(
                        Some(session),
                        "DOM.querySelector",
                        json!({"nodeId":root,"selector":selector}),
                        deadline,
                    )?["nodeId"]
                        .as_i64()
                        .ok_or(err(PROTOCOL, "Missing DOM node ID"))
                })();
                match attempt {
                    Ok(node) if node != 0 => return Ok(node),
                    Ok(_) => {}
                    Err((PROTOCOL, message))
                        if message.contains("Could not find node with given id")
                            || message.contains("No node with given id") =>
                    {
                        // A navigation may replace the root between the two CDP
                        // calls; reacquire it within the original deadline.
                    }
                    Err(error) => return Err(error),
                }
                thread::sleep(Duration::from_millis(20).min(remaining(deadline)?));
            }
        }
        fn navigate(&mut self, session: &str, url: &str, deadline: Instant) -> Result<()> {
            let parsed = url::Url::parse(url)
                .map_err(|_| err(INVALID, "Use an absolute http/https URL or about:blank"))?;
            if !(matches!(parsed.scheme(), "http" | "https") || (url == "about:blank")) {
                return Err(err(
                    INVALID,
                    "Only http/https and about:blank navigation are supported",
                ));
            }
            let started = Instant::now();
            let context = |stage: &str, error: Error| {
                err(
                    error.0,
                    format!(
                        "Browser navigation ({stage}, {} ms): {}",
                        started.elapsed().as_millis(),
                        error.1
                    ),
                )
            };
            let mut response = self
                .call(Some(session), "Page.navigate", json!({"url":url}), deadline)
                .map_err(|e| context("Page.navigate", e))?;
            // Chromium can report this preconnection transport error while
            // starting a fresh profile. Retry only a disconnected socket,
            // sharing the original deadline. Never replay DOM actions.
            for delay in [40, 120, 320] {
                if response["errorText"].as_str() != Some("net::ERR_SOCKET_NOT_CONNECTED") {
                    break;
                }
                thread::sleep(
                    Duration::from_millis(delay)
                        .min(remaining(deadline).map_err(|e| context("retry", e))?),
                );
                response = self
                    .call(Some(session), "Page.navigate", json!({"url":url}), deadline)
                    .map_err(|e| context("Page.navigate retry", e))?;
            }
            if let Some(text) = response["errorText"].as_str() {
                return Err(context("Page.navigate response", err(PROTOCOL, text)));
            }
            let loader = response["loaderId"].as_str();
            let mut stage = "waiting for top-level frame";
            loop {
                remaining(deadline).map_err(|e| context(stage, e))?;
                // Prevent a still-complete previous document from satisfying
                // the wait: the committed top-level frame must use the loader
                // returned by Page.navigate. Same-document navigation omits it.
                if let Some(expected) = loader {
                    let tree = self
                        .call(Some(session), "Page.getFrameTree", json!({}), deadline)
                        .map_err(|e| context("Page.getFrameTree", e))?;
                    if tree["frameTree"]["frame"]["loaderId"].as_str() != Some(expected) {
                        stage = "waiting for top-level loader";
                        thread::sleep(
                            Duration::from_millis(20)
                                .min(remaining(deadline).map_err(|e| context(stage, e))?),
                        );
                        continue;
                    }
                }
                stage = match self.evaluate(session, "document.readyState", deadline) {
                    Ok(state) if state == "complete" => return Ok(()),
                    Ok(state) if state == "loading" => "document.readyState=loading",
                    Ok(state) if state == "interactive" => "document.readyState=interactive",
                    Ok(_) => "waiting for document.readyState",
                    Err((PROTOCOL, _)) => "waiting for execution context",
                    Err(e) => return Err(context("Runtime.evaluate readyState", e)),
                };
                thread::sleep(
                    Duration::from_millis(20)
                        .min(remaining(deadline).map_err(|e| context(stage, e))?),
                );
            }
        }
        fn element_value(
            &mut self,
            session: &str,
            selector: &str,
            attribute: Option<&str>,
            deadline: Instant,
        ) -> Result<Value> {
            let node = self.query(session, selector, deadline)?;
            let r = self.call(
                Some(session),
                "DOM.resolveNode",
                json!({"nodeId":node}),
                deadline,
            )?;
            let object = r["object"]["objectId"]
                .as_str()
                .ok_or(err(PROTOCOL, "Missing DOM object ID"))?
                .to_owned();
            let fun = if attribute.is_some() {
                "function(name){return this.getAttribute(name)}"
            } else {
                "function(){return this.innerText === undefined ? this.textContent : this.innerText}"
            };
            let args = attribute
                .map(|value| vec![json!({"value":value})])
                .unwrap_or_default();
            let result=self.call(Some(session),"Runtime.callFunctionOn",json!({"objectId":object,"functionDeclaration":fun,"arguments":args,"returnByValue":true}),deadline);
            let _ = self.call(
                Some(session),
                "Runtime.releaseObject",
                json!({"objectId":object}),
                deadline,
            );
            let result = result?;
            if result.get("exceptionDetails").is_some() {
                return Err(err(PROTOCOL, "DOM result threw"));
            }
            Ok(result["result"]
                .get("value")
                .cloned()
                .unwrap_or(Value::Null))
        }
        fn pointer(&mut self, session: &str, selector: &str, hover: bool, deadline: Instant) -> Result<()> {
            let node = self.query(session, selector, deadline)?;
            self.call(
                Some(session),
                "DOM.scrollIntoViewIfNeeded",
                json!({"nodeId":node}),
                deadline,
            )?;
            let model = self.call(
                Some(session),
                "DOM.getBoxModel",
                json!({"nodeId":node}),
                deadline,
            )?;
            let content = model["model"]["content"]
                .as_array()
                .filter(|v| v.len() == 8)
                .ok_or(err(PROTOCOL, "Element has no clickable box"))?;
            let mut numbers = [0.0; 8];
            for (dst, value) in numbers.iter_mut().zip(content) {
                *dst = value.as_f64().ok_or(err(PROTOCOL, "Invalid DOM box"))?;
            }
            let x = (numbers[0] + numbers[2] + numbers[4] + numbers[6]) / 4.0;
            let y = (numbers[1] + numbers[3] + numbers[5] + numbers[7]) / 4.0;
            if !x.is_finite()
                || !y.is_finite()
                || x < 0.0
                || y < 0.0
                || model["model"]["width"].as_f64().unwrap_or(0.0) <= 0.0
                || model["model"]["height"].as_f64().unwrap_or(0.0) <= 0.0
            {
                return Err(err(PROTOCOL, "Element has no visible click point"));
            }
            if hover {
                self.call(Some(session), "Input.dispatchMouseEvent", json!({"type":"mouseMoved","x":x,"y":y}), deadline)?;
                return Ok(());
            }
            self.call(
                Some(session),
                "Input.dispatchMouseEvent",
                json!({"type":"mousePressed","x":x,"y":y,"button":"left","clickCount":1}),
                deadline,
            )?;
            self.call(
                Some(session),
                "Input.dispatchMouseEvent",
                json!({"type":"mouseReleased","x":x,"y":y,"button":"left","clickCount":1}),
                deadline,
            )?;
            Ok(())
        }
        fn enter(
            &mut self,
            session: &str,
            selector: &str,
            text: &str,
            fill: bool,
            deadline: Instant,
        ) -> Result<()> {
            let node = self.query(session, selector, deadline)?;
            self.call(
                Some(session),
                "DOM.scrollIntoViewIfNeeded",
                json!({"nodeId":node}),
                deadline,
            )?;
            // Select the editable control through the DOM rather than synthesizing
            // platform-dependent Ctrl/Command+A. On macOS a CDP raw key event
            // need not execute the system editing shortcut. Never assign a value
            // here: CDP Input.insert_text/Backspace still performs the real edit
            // and dispatches trusted beforeinput/input events to the page.
            let resolved = self.call(
                Some(session),
                "DOM.resolveNode",
                json!({"nodeId":node}),
                deadline,
            )?;
            let object = resolved["object"]["objectId"]
                .as_str()
                .ok_or(err(PROTOCOL, "Missing editable DOM object ID"))?
                .to_owned();
            let prepare = self.call(
                Some(session),
                "Runtime.callFunctionOn",
                json!({
                    "objectId":object,
                    "functionDeclaration":r#"function(fill) {
                        const doc = this.ownerDocument;
                        const win = doc.defaultView;
                        const root = this.getRootNode();
                        const isInput = this instanceof win.HTMLInputElement;
                        const isTextArea = this instanceof win.HTMLTextAreaElement;
                        const isControl = isInput || isTextArea;
                        const isText = isTextArea || isInput && ['text','search','tel','url','password','email','number'].includes(this.type);
                        const content = this.isContentEditable;
                        if ((!isText && !content) || (isControl && (this.matches(':disabled') || this.readOnly))) return 'not editable';
                        // Focusing an already focused element can reset its caret or
                        // selection on some Chromium/OS combinations. Keep it intact.
                        let active = root.activeElement || doc.activeElement;
                        if (active !== this && !(content && this.contains(active))) {
                            win.HTMLElement.prototype.focus.call(this);
                            active = root.activeElement || doc.activeElement;
                        }
                        if (active !== this && !(content && this.contains(active))) return 'focus failed';
                        if (!fill) return 'ok';
                        if (isControl) {
                            // Number/email input types lack selectionStart in the
                            // DOM; select() still invokes Blink's text selection.
                            if (isInput) win.HTMLInputElement.prototype.select.call(this);
                            else win.HTMLTextAreaElement.prototype.select.call(this);
                            if (this.selectionStart !== null && (this.selectionStart !== 0 || this.selectionEnd !== this.value.length)) return 'selection failed';
                        } else {
                            const selection = typeof root.getSelection === 'function' ? root.getSelection() : doc.getSelection();
                            if (!selection) return 'selection failed';
                            const range = doc.createRange();
                            range.selectNodeContents(this);
                            selection.removeAllRanges();
                            selection.addRange(range);
                        }
                        return 'ok';
                    }"#,
                    "arguments":[{"value":fill}],
                    "returnByValue":true
                }),
                deadline,
            );
            let _ = self.call(
                Some(session),
                "Runtime.releaseObject",
                json!({"objectId":object}),
                deadline,
            );
            let prepare = prepare?;
            if prepare.get("exceptionDetails").is_some() || prepare["result"]["value"] != "ok" {
                return Err(err(PROTOCOL, "Cannot focus or select an editable element"));
            }
            if fill && text.is_empty() {
                for kind in ["rawKeyDown", "keyUp"] {
                    self.call(Some(session),"Input.dispatchKeyEvent",json!({"type":kind,"key":"Backspace","code":"Backspace","windowsVirtualKeyCode":8}),deadline)?;
                }
                return Ok(());
            }
            self.call(
                Some(session),
                "Input.insertText",
                json!({"text":text}),
                deadline,
            )?;
            Ok(())
        }
        fn screenshot(&mut self, session: &str, path: &str, deadline: Instant) -> Result<()> {
            let value = self.call(
                Some(session),
                "Page.captureScreenshot",
                json!({"format":"png","fromSurface":true,"captureBeyondViewport":false}),
                deadline,
            )?;
            let data = value["data"]
                .as_str()
                .ok_or(err(PROTOCOL, "Missing screenshot bytes"))?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| err(PROTOCOL, "Invalid screenshot encoding"))?;
            if bytes.len() > MAX_MSG || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err(err(PROTOCOL, "Browser returned invalid PNG data"));
            }
            let path = resolve_output(path)?;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| {
                    err(
                        IO,
                        format!("Cannot create screenshot {}: {e}", path.display()),
                    )
                })?;
            if let Err(e) = file.write_all(&bytes) {
                drop(file);
                let _ = fs::remove_file(&path);
                return Err(err(IO, format!("Screenshot write failed: {e}")));
            }
            Ok(())
        }
    }
    impl Drop for Cdp {
        fn drop(&mut self) {
            let _ = self.shutdown(Instant::now() + Duration::from_millis(800));
        }
    }
    fn resolve_output(path: &str) -> Result<PathBuf> {
        if path.is_empty() || path.len() > 4096 || path.contains('\0') {
            return Err(err(INVALID, "Invalid screenshot path"));
        }
        let path = Path::new(path);
        if path.is_absolute() {
            return Ok(path.to_owned());
        }
        if let Some(root) = std::env::var_os("MIKASA_RUN_ROOT")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
        {
            return Ok(root.join(path));
        }
        std::path::absolute(path).map_err(|e| err(IO, e.to_string()))
    }

    struct Browser {
        cdp: Option<Cdp>,
        status: i64,
        error: String,
    }
    #[derive(Clone)]
    struct Page {
        browser: i64,
        target: String,
        session: String,
        status: i64,
        error: String,
    }
    struct Locator {
        page: i64,
        selector: String,
    }
    struct BrowserValue {
        status: i64,
        error: String,
        value: Value,
    }
    #[derive(Default)]
    pub struct State {
        next: i64,
        browsers: BTreeMap<i64, Browser>,
        pages: BTreeMap<i64, Page>,
        locators: BTreeMap<i64, Locator>,
        values: BTreeMap<i64, BrowserValue>,
        value_bytes: usize,
    }
    impl State {
        fn id(&mut self) -> Result<i64> {
            self.next = self
                .next
                .checked_add(1)
                .ok_or(err(LIMIT, "Browser handle limit"))?;
            Ok(self.next)
        }
        pub fn launch(&mut self, spec: &str, headless: bool, ms: i64) -> i64 {
            if self.browsers.len() >= 8 {
                return LIMIT;
            }
            let result = Cdp::launch(spec, headless, ms);
            let b = match result {
                Ok(cdp) => Browser {
                    cdp: Some(cdp),
                    status: 0,
                    error: String::new(),
                },
                Err((status, error)) => Browser {
                    cdp: None,
                    status,
                    error,
                },
            };
            let Ok(id) = self.id() else { return LIMIT };
            self.browsers.insert(id, b);
            id
        }
        pub fn new_page(&mut self, browser: i64, ms: i64) -> i64 {
            if self.pages.len() >= 64 {
                return LIMIT;
            }
            let deadline = match timeout(ms) {
                Ok(v) => v,
                Err((c, _)) => return c,
            };
            let Some(b) = self.browsers.get_mut(&browser) else {
                return BAD_HANDLE;
            };
            let Some(cdp) = b.cdp.as_mut() else {
                return b.status;
            };
            let result = cdp.page(deadline);
            match result {
                Ok((target, session)) => {
                    b.status = 0;
                    b.error.clear();
                    let Ok(id) = self.id() else { return LIMIT };
                    self.pages.insert(
                        id,
                        Page {
                            browser,
                            target,
                            session,
                            status: 0,
                            error: String::new(),
                        },
                    );
                    id
                }
                Err((code, error)) => {
                    b.status = code;
                    b.error = error;
                    code
                }
            }
        }
        pub fn locator(&mut self, page: i64, selector: &str) -> i64 {
            if !self.pages.contains_key(&page) {
                return BAD_HANDLE;
            }
            if selector.is_empty() || selector.len() > 4096 || selector.contains('\0') {
                return INVALID;
            }
            if self.locators.len() >= 1024 {
                return LIMIT;
            }
            let Ok(id) = self.id() else { return LIMIT };
            self.locators.insert(
                id,
                Locator {
                    page,
                    selector: selector.to_owned(),
                },
            );
            id
        }
        fn selected(&self, id: i64, selector: &str) -> Result<(i64, String)> {
            if let Some(locator) = self.locators.get(&id) {
                return Ok((locator.page, locator.selector.clone()));
            }
            if self.pages.contains_key(&id) {
                return Ok((id, selector.to_owned()));
            }
            Err(err(BAD_HANDLE, "Page or locator is closed"))
        }
        fn page_ref(&self, id: i64) -> Option<&Page> {
            self.pages
                .get(&id)
                .or_else(|| self.locators.get(&id).and_then(|l| self.pages.get(&l.page)))
        }
        pub fn info(&self, id: i64, kind: i64, field: i64) -> i64 {
            if id < 0 {
                return id;
            }
            match kind {
                0 => self.browsers.get(&id).map_or(BAD_HANDLE, |b| match field {
                    0 => b.status,
                    1 => i64::from(b.cdp.is_some()),
                    _ => INVALID,
                }),
                1 | 2 => (if kind == 1 {
                    self.pages.get(&id)
                } else {
                    self.locators.get(&id).and_then(|l| self.pages.get(&l.page))
                })
                .map_or(BAD_HANDLE, |p| match field {
                    0 => p.status,
                    1 => i64::from(
                        self.browsers
                            .get(&p.browser)
                            .is_some_and(|b| b.cdp.is_some()),
                    ),
                    _ => INVALID,
                }),
                3 => self.values.get(&id).map_or(BAD_HANDLE, |v| match field {
                    0 => v.status,
                    1 => i64::from(v.status == 0),
                    _ => INVALID,
                }),
                _ => INVALID,
            }
        }
        pub fn text(&self, id: i64, field: i64) -> Result<String> {
            match field {
                0 => self.browsers.get(&id).map(|b| b.error.clone()),
                1 => self.page_ref(id).map(|p| p.error.clone()),
                2 => self.values.get(&id).map(|v| v.error.clone()),
                3 => self.values.get(&id).map(|v| {
                    v.value
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.value.to_string())
                }),
                4 => self.values.get(&id).map(|v| v.value.to_string()),
                _ => None,
            }
            .ok_or(err(BAD_HANDLE, "Browser value is closed"))
        }
        fn operation(&mut self, id: i64, op: i64, a: &str, b: &str, ms: i64) -> Result<Value> {
            let deadline = timeout(ms)?;
            if a.len() > MAX_TEXT || b.len() > MAX_TEXT || a.contains('\0') || b.contains('\0') {
                return Err(err(INVALID, "Invalid browser argument"));
            }
            let (page, selector) = self.selected(id, a)?;
            let p = self
                .pages
                .get(&page)
                .cloned()
                .ok_or(err(BAD_HANDLE, "Page closed"))?;
            if matches!(op, 1..=4 | 6..=8 | 10 | 11 | 15..=18) && (selector.is_empty() || selector.len() > 4096) {
                return Err(err(INVALID, "Invalid CSS selector"));
            }
            let Some(browser) = self.browsers.get_mut(&p.browser) else {
                return Err(err(BAD_HANDLE, "Browser closed"));
            };
            let Some(cdp) = browser.cdp.as_mut() else {
                return Err(err(browser.status, "Browser not available"));
            };
            let session = &p.session;
            let result: Result<Value> = (|| match op {
                0 => {
                    cdp.navigate(session, a, deadline)?;
                    Ok(Value::Null)
                }
                1 => {
                    cdp.query(session, &selector, deadline)?;
                    Ok(Value::Null)
                }
                2 | 6 => {
                    cdp.pointer(session, &selector, op == 6, deadline)?;
                    Ok(Value::Null)
                }
                3 | 4 => {
                    cdp.enter(session, &selector, b, op == 4, deadline)?;
                    Ok(Value::Null)
                }
                5 => {
                    cdp.screenshot(session, a, deadline)?;
                    Ok(Value::Null)
                }
                7 | 8 => {
                    let node = cdp.query(session, &selector, deadline)?;
                    let method = if op == 7 { "DOM.focus" } else { "DOM.scrollIntoViewIfNeeded" };
                    cdp.call(Some(session), method, json!({"nodeId":node}), deadline)?;
                    Ok(Value::Null)
                }
                10 => cdp.element_value(session, &selector, None, deadline),
                11 => cdp.element_value(session, &selector, Some(b), deadline),
                12 => cdp.evaluate(session, "document.title", deadline),
                13 => cdp.evaluate(session, a, deadline),
                14 => cdp.evaluate(session, "location.href", deadline),
                15..=18 => {
                    // A single round trip, with CSS encoded as data. No retained DOM handles.
                    let css = json!(selector);
                    let expr = match op {
                        15 => format!("document.querySelectorAll({css}).length"),
                        16 => format!("Array.from(document.querySelectorAll({css}), e => e.textContent)"),
                        17 => format!("document.querySelector({css})?.value ?? null"),
                        _ => format!("(e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible' && e.getBoundingClientRect().width > 0 && e.getBoundingClientRect().height > 0)(document.querySelector({css}))"),
                    };
                    cdp.evaluate(session, &expr, deadline)
                }
                _ => Err(err(INVALID, "Unknown page operation")),
            })();
            if let Some(p) = self.pages.get_mut(&page) {
                match &result {
                    Ok(_) => {
                        p.status = 0;
                        p.error.clear()
                    }
                    Err((code, error)) => {
                        p.status = *code;
                        p.error = error.clone()
                    }
                }
            }
            result
        }
        pub fn action(&mut self, id: i64, op: i64, a: &str, b: &str, ms: i64) -> i64 {
            if !(0..=8).contains(&op) {
                return INVALID;
            }
            self.operation(id, op, a, b, ms)
                .map_or_else(|(c, _)| c, |_| 0)
        }
        pub fn value(&mut self, id: i64, op: i64, a: &str, b: &str, ms: i64) -> i64 {
            if !(10..=18).contains(&op) {
                return INVALID;
            }
            if self.values.len() >= 1024 {
                return LIMIT;
            }
            let result = self.operation(id, op, a, b, ms);
            let v = match result {
                Ok(value) => {
                    let size = value.to_string().len();
                    if size > MAX_TEXT || self.value_bytes.saturating_add(size) > 8 * 1024 * 1024 {
                        return LIMIT;
                    }
                    BrowserValue {
                        status: 0,
                        error: String::new(),
                        value,
                    }
                }
                Err((status, error)) => BrowserValue {
                    status,
                    error,
                    value: Value::Null,
                },
            };
            let Ok(id) = self.id() else { return LIMIT };
            self.value_bytes += v.value.to_string().len();
            self.values.insert(id, v);
            id
        }
        pub fn close(&mut self, id: i64, kind: i64, ms: i64) -> i64 {
            let deadline = match timeout(ms) {
                Ok(v) => v,
                Err((c, _)) => return c,
            };
            match kind {
                0 => {
                    let Some(mut b) = self.browsers.remove(&id) else {
                        return BAD_HANDLE;
                    };
                    let stopped = b.cdp.as_mut().is_none_or(|cdp| cdp.shutdown(deadline));
                    self.pages.retain(|_, p| p.browser != id);
                    self.locators
                        .retain(|_, l| self.pages.contains_key(&l.page));
                    if stopped {
                        0
                    } else {
                        TIMEOUT
                    }
                }
                1 => {
                    let Some(p) = self.pages.remove(&id) else {
                        return BAD_HANDLE;
                    };
                    self.locators.retain(|_, l| l.page != id);
                    if let Some(cdp) = self
                        .browsers
                        .get_mut(&p.browser)
                        .and_then(|b| b.cdp.as_mut())
                    {
                        cdp.call(
                            None,
                            "Target.closeTarget",
                            json!({"targetId":p.target}),
                            deadline,
                        )
                        .map_or_else(|(c, _)| c, |_| 0)
                    } else {
                        BAD_HANDLE
                    }
                }
                2 => {
                    if self.locators.remove(&id).is_some() {
                        0
                    } else {
                        BAD_HANDLE
                    }
                }
                3 => {
                    if let Some(v) = self.values.remove(&id) {
                        self.value_bytes -= v.value.to_string().len();
                        0
                    } else {
                        BAD_HANDLE
                    }
                }
                _ => INVALID,
            }
        }
    }
}
