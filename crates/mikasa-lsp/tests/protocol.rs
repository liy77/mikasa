//! Exercise the shipped language server over framed JSON-RPC.
#![forbid(unsafe_code)]

use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const URI: &str = "file:///mikasa-lsp-test/protocol.mika";
const FEATURE_TIMEOUT: Duration = Duration::from_secs(15);

struct Lsp {
    child: Child,
    input: ChildStdin,
    replies: Receiver<Value>,
    request_id: u32,
}

impl Lsp {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mikasa-lsp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, replies) = mpsc::channel();
        thread::spawn(move || loop {
            let mut len = None;
            loop {
                let mut line = String::new();
                if stdout.read_line(&mut line).unwrap_or_default() == 0 {
                    return;
                }
                if line == "\r\n" {
                    break;
                }
                if let Some((header, n)) = line.split_once(':') {
                    if header.eq_ignore_ascii_case("content-length") {
                        len = n.trim().parse::<usize>().ok();
                    }
                }
            }
            let Some(len) = len else { return };
            let mut body = vec![0; len];
            if stdout.read_exact(&mut body).is_err() {
                return;
            }
            if tx.send(serde_json::from_slice(&body).unwrap()).is_err() {
                return;
            }
        });
        let mut lsp = Self {
            child,
            input,
            replies,
            request_id: 0,
        };
        lsp.request("initialize",json!({"processId":null,"rootUri":null,"capabilities":{"textDocument":{"publishDiagnostics":{"versionSupport":true}}}}));
        lsp.notify("initialized", json!({}));
        lsp
    }

    fn send(&mut self, m: Value) {
        let mut out = Vec::new();
        framed(&mut out, m);
        self.input.write_all(&out).unwrap();
        self.input.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params}));
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.request_id += 1;
        let id = self.request_id;
        self.send(json!({"jsonrpc":"2.0","method":method,"id":id,"params":params}));
        let reply = self.until(|m| m["id"] == id);
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }

    fn until(&self, pred: impl Fn(&Value) -> bool) -> Value {
        let until = Instant::now() + FEATURE_TIMEOUT;
        loop {
            let message = self
                .replies
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .unwrap();
            if pred(&message) {
                return message;
            }
        }
    }

    fn open(&mut self, source: &str, version: i32) {
        self.notify("textDocument/didOpen",json!({"textDocument":{"uri":URI,"version":version,"text":source,"languageId":"mikasa"}}));
    }

    fn diagnostics(&self, version: i32) -> Value {
        self.until(|m| is_diagnostic(m) && m["params"]["version"] == version)["params"]
            ["diagnostics"]
            .clone()
    }
}

fn framed(out: &mut Vec<u8>, m: Value) {
    let b = serde_json::to_vec(&m).unwrap();
    write!(out, "Content-Length: {}\r\n\r\n", b.len()).unwrap();
    out.extend_from_slice(&b);
}

fn is_diagnostic(m: &Value) -> bool {
    m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == URI
}

impl Drop for Lsp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn versions_reject_stale_changes_and_latest_snapshot_reaches_features() {
    let mut lsp = Lsp::start();
    lsp.open("func original() {}\n", 1);
    lsp.diagnostics(1);
    let mut batch = Vec::new();
    for version in 2..=60 {
        let text = if version == 60 {
            "func latest() {}\n"
        } else {
            "import { nope } from stale_import\n"
        };
        framed(
            &mut batch,
            json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":URI,"version":version},"contentChanges":[{"text":text}]}}),
        );
    }
    lsp.input.write_all(&batch).unwrap();
    let mut seen = Vec::new();
    loop {
        let d = lsp.until(is_diagnostic);
        let version = d["params"]["version"].as_i64().unwrap();
        seen.push(version);
        if version == 60 {
            assert_eq!(d["params"]["diagnostics"], json!([]));
            break;
        }
    }
    assert!(seen.windows(2).all(|p| p[0] < p[1]), "{seen:?}");
    assert!(
        seen.len() < 59,
        "no superseded edits were coalesced: {seen:?}"
    );
    lsp.notify("textDocument/didChange",json!({"textDocument":{"uri":URI,"version":59},"contentChanges":[{"text":"func old() {}\n"}]}));
    let symbols = lsp.request(
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":URI}}),
    );
    assert_eq!(symbols[0]["name"], "latest");
}

#[test]
fn close_does_not_publish_an_outdated_job_after_reopen() {
    let mut lsp = Lsp::start();
    lsp.open("func initial() {}\n", 1);
    lsp.diagnostics(1);
    let mut batch = Vec::new();
    let slow = String::from("import { unwanted } from expired_module\n") + &"x = 1\n".repeat(20000);
    framed(
        &mut batch,
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":URI,"version":201},"contentChanges":[{"text":slow}]}}),
    );
    framed(
        &mut batch,
        json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":URI}}}),
    );
    framed(
        &mut batch,
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":2,"text":"func reopened() {}\n","languageId":"mikasa"}}}),
    );
    lsp.input.write_all(&batch).unwrap();
    assert_eq!(lsp.diagnostics(2), json!([]));
    let until = Instant::now() + Duration::from_millis(100);
    while let Ok(m) = lsp
        .replies
        .recv_timeout(until.saturating_duration_since(Instant::now()))
    {
        assert!(
            !is_diagnostic(&m) || m["params"]["version"] != 201,
            "late diagnostic from closed buffer: {m}"
        );
    }
    let symbols = lsp.request(
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":URI}}),
    );
    assert_eq!(symbols[0]["name"], "reopened");
}

#[test]
fn utf16_edit_invalidates_semantic_and_folding_results() {
    let mut lsp = Lsp::start();
    lsp.open("func main() {\r\n    println(\"😀\")\r\n}\r\n", 1);
    lsp.diagnostics(1);
    let params = json!({"textDocument":{"uri":URI}});
    let old = lsp.request("textDocument/semanticTokens/full", params.clone());
    assert_eq!(
        old,
        lsp.request("textDocument/semanticTokens/full", params.clone())
    );
    let old_folds = lsp.request("textDocument/foldingRange", params.clone());
    assert_eq!(old_folds[0]["startLine"], 0);
    assert_eq!(old_folds[0]["endLine"], 2);
    // Four spaces + println( + quote = 13 UTF-16 code units. Emoji = 2.
    lsp.notify("textDocument/didChange",json!({
        "textDocument":{"uri":URI,"version":2},
        "contentChanges":[
            {"range":{"start":{"line":1,"character":13},"end":{"line":1,"character":15}},"text":"x"},
            {"range":{"start":{"line":2,"character":0},"end":{"line":2,"character":0}},"text":"\r\n"},
        ]
    }));
    lsp.diagnostics(2);
    let new = lsp.request("textDocument/semanticTokens/full", params.clone());
    assert_ne!(old, new);
    assert_ne!(old_folds, lsp.request("textDocument/foldingRange", params));
    assert!(new["data"]
        .as_array()
        .unwrap()
        .as_chunks::<5>()
        .0
        .iter()
        .any(|t| t[2] == 3 && t[3] == 5));
}
