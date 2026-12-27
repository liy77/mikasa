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

fn semantic_words(source: &str, data: &[Value]) -> Vec<(String, u64)> {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut line = 0usize;
    let mut col = 0u64;
    let mut words = Vec::new();
    for chunk in data.chunks(5) {
        line += chunk[0].as_u64().unwrap() as usize;
        let delta = chunk[1].as_u64().unwrap();
        col = if chunk[0].as_u64().unwrap() == 0 {
            col + delta
        } else {
            delta
        };
        let len = chunk[2].as_u64().unwrap() as usize;
        let text = lines[line]
            .chars()
            .skip(col as usize)
            .take(len)
            .collect::<String>();
        words.push((text, chunk[3].as_u64().unwrap()));
    }
    words
}

impl Drop for Lsp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn guard_and_defer_are_semantic_keywords() {
    let source = "func int processar(valor: int) {\n    defer { println(\"primeira limpeza\") }\n    guard valor > 0 else {\n        return -1\n    }\n    return valor\n}\n";
    let mut lsp = Lsp::start();
    lsp.open(source, 1);
    lsp.diagnostics(1);
    let tokens = lsp.request(
        "textDocument/semanticTokens/full",
        json!({"textDocument":{"uri":URI}}),
    );
    let words = semantic_words(source, tokens["data"].as_array().unwrap());
    for word in ["defer", "guard", "else", "return"] {
        assert!(
            words.iter().any(|(text, kind)| text == word && *kind == 0),
            "{word} should be a keyword token, got {words:?}"
        );
    }
}

#[test]
fn contract_words_are_keywords_with_hover_and_completion() {
    let source = "func int add_points(score: int, earned: int)\n    requires { score >= 0 && earned >= 0 }\n    ghost { expected = score + earned }\n    ensures { result == old(score) + earned }\n{\n    return score + earned\n}\nstruct Inventory {\n    quantity: int\n    invariant { quantity >= 0 }\n}\nfunc int requires(n: int) { return n }\n";
    let mut lsp = Lsp::start();
    lsp.open(source, 1);
    lsp.diagnostics(1);
    let tokens = lsp.request(
        "textDocument/semanticTokens/full",
        json!({"textDocument":{"uri":URI}}),
    );
    let words = semantic_words(source, tokens["data"].as_array().unwrap());
    for word in ["requires", "ghost", "ensures", "invariant"] {
        assert!(
            words.iter().any(|(text, kind)| text == word && *kind == 0),
            "{word} should be a keyword token, got {words:?}"
        );
    }
    assert!(
        words.iter().any(|(text, kind)| text == "old" && *kind == 1),
        "old(...) should be a function token, got {words:?}"
    );
    assert!(
        words
            .iter()
            .filter(|(text, _)| text == "requires")
            .any(|(_, kind)| *kind != 0),
        "a function named requires should stay a function, got {words:?}"
    );

    let mut hover = |line: u64, character: u64| {
        lsp.request(
            "textDocument/hover",
            json!({"textDocument":{"uri":URI}, "position":{"line":line, "character":character}}),
        )
    };
    assert!(hover(1, 6)["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("precondition"));
    assert!(hover(2, 6)["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("contract helper"));
    assert!(hover(3, 6)["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("postcondition"));
    assert!(hover(3, 25)["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("entry snapshot"));
    assert!(hover(9, 6)["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("Type invariant"));
    let named = hover(11, 10);
    assert!(
        !named["contents"]["value"]
            .as_str()
            .unwrap_or("")
            .contains("precondition"),
        "hover on a function named requires should not use the contract cheatsheet, got {named}"
    );

    let items = lsp.request(
        "textDocument/completion",
        json!({"textDocument":{"uri":URI}, "position":{"line":1, "character":4}}),
    );
    for word in ["requires", "ghost", "ensures", "invariant", "old"] {
        assert!(
            items
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["label"] == word && item["kind"] == 14),
            "{word} should be a keyword completion, got {items}"
        );
    }
}

#[test]
fn repeat_completion_and_hover_respect_contextual_calls() {
    let mut lsp = Lsp::start();
    lsp.open(
        "func int repeat(n: int) { return n }\nfunc main() {\n    repeat 2 { println(repeat(3)) }\n}\n",
        1,
    );
    lsp.diagnostics(1);
    let at = |character: usize| json!({"textDocument":{"uri":URI}, "position":{"line":2, "character":character}});
    let keyword = lsp.request("textDocument/hover", at(5));
    let call = lsp.request("textDocument/hover", at(25));
    assert!(keyword["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("repeat count"));
    assert!(call["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("repeat(n: int)"));
    let items = lsp.request("textDocument/completion", at(4));
    assert!(items
        .as_array()
        .unwrap()
        .iter()
        .any(|item| { item["label"] == "repeat" && item["kind"] == 14 }));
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

#[test]
fn named_requests_use_exact_doc_comment_and_refresh_after_edit() {
    let mut lsp = Lsp::start();
    let original = concat!(
        "/// This belongs to prefix_answer.\r\n",
        "func int prefix_answer(x: int) { return x }\r\n",
        "/// Answer docs: olá 🚀\r\n",
        "/// Second line.\r\n",
        "func int answer(n: int) { return n }\r\n",
        "func main() { println(answer(42)) }\r\n",
    );
    lsp.open(original, 1);
    lsp.diagnostics(1);

    let query = |source: &str, argument: bool| {
        let (line, text) = source
            .lines()
            .enumerate()
            .find(|(_, text)| text.contains("println(answer("))
            .unwrap();
        let name = text.find("answer(").unwrap();
        let column = name + if argument { "answer(".len() } else { 2 };
        json!({"textDocument":{"uri":URI},"position":{"line":line,"character":column}})
    };

    let hover = lsp.request("textDocument/hover", query(original, false));
    let docs = hover["contents"]["value"].as_str().unwrap();
    assert!(docs.contains("Answer docs: olá 🚀\nSecond line."), "{docs}");
    assert!(!docs.contains("prefix_answer"));
    let definition = lsp.request("textDocument/definition", query(original, false));
    assert_eq!(definition["range"]["start"]["line"], 4);
    let signature = lsp.request("textDocument/signatureHelp", query(original, true));
    assert!(signature["signatures"][0]["label"]
        .as_str()
        .unwrap()
        .contains("n: int"));

    let changed = original
        .replace(
            "/// Answer docs: olá 🚀\r\n/// Second line.",
            "/// Updated docs.",
        )
        .replace(
            "answer(n: int) { return n }",
            "answer(value: int) { return value }",
        );
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument":{"uri":URI,"version":2},
            "contentChanges":[{"text":changed}]
        }),
    );
    lsp.diagnostics(2);

    let hover = lsp.request("textDocument/hover", query(&changed, false));
    let docs = hover["contents"]["value"].as_str().unwrap();
    assert!(docs.contains("Updated docs."), "{docs}");
    assert!(!docs.contains("Second line."));
    let definition = lsp.request("textDocument/definition", query(&changed, false));
    assert_eq!(definition["range"]["start"]["line"], 3);
    let signature = lsp.request("textDocument/signatureHelp", query(&changed, true));
    assert!(signature["signatures"][0]["label"]
        .as_str()
        .unwrap()
        .contains("value: int"));
}

#[test]
fn editor_requests_continue_to_read_manifest_changes() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tower_lsp::lsp_types::Url;

    static TEMP_INDEX: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let fixture = Fixture(std::env::temp_dir().join(format!(
        "mikasa-lsp-revision-{}-{}",
        std::process::id(),
        TEMP_INDEX.fetch_add(1, Ordering::Relaxed)
    )));
    std::fs::create_dir(&fixture.0).unwrap();
    let uri = Url::from_file_path(fixture.0.join("main.mika")).unwrap();
    let src = "import { target } from pkg_for_revision;\nfunc int named() { return 42 }\n";
    let mut lsp = Lsp::start();
    lsp.notify(
        "textDocument/didOpen",
        json!({
            "textDocument":{"uri":uri,"version":1,"text":src,"languageId":"mikasa"}
        }),
    );
    let diagnostics_at = |lsp: &Lsp, version: i32| {
        lsp.until(|m| {
            m["method"] == "textDocument/publishDiagnostics"
                && m["params"]["uri"] == uri.as_str()
                && m["params"]["version"] == version
        })["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .clone()
    };
    let has_missing = |diagnostics: Vec<Value>| {
        diagnostics.iter().any(|d| {
            d["message"]
                .as_str()
                .is_some_and(|m| m.contains("pkg_for_revision") && m.contains("not found"))
        })
    };
    assert!(has_missing(diagnostics_at(&lsp, 1)));
    let hover_params = json!({"textDocument":{"uri":uri},"position":{"line":0,"character":27}});
    let definition = lsp.request(
        "textDocument/definition",
        json!({"textDocument":{"uri":uri},"position":{"line":1,"character":11}}),
    );
    assert_eq!(definition["range"]["start"]["line"], 1);
    assert!(
        lsp.request("textDocument/hover", hover_params.clone())["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("not found")
    );

    let manifest = fixture.0.join("properties.kson");
    std::fs::write(&manifest, "$dependencies\n    pkg_for_revision = \"9.0\"\n").unwrap();
    assert!(
        lsp.request("textDocument/hover", hover_params.clone())["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("9.0")
    );
    lsp.notify(
        "textDocument/didChange",
        json!({
            "textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":src}]
        }),
    );
    assert!(!has_missing(diagnostics_at(&lsp, 2)));
    std::fs::remove_file(&manifest).unwrap();
    assert!(
        lsp.request("textDocument/hover", hover_params)["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
}

#[test]
fn reserved_library_diagnostics_completions_hover_and_signature_help() {
    let source = concat!(
        "import { mqtt_publish } from @mqtt\n",
        "import { read_text_bounded } from @fs\n",
        "import { input } from @std\n",
        "import { mni } from @cmp\n",
        "import { quic_client } from @qiuic\n",
        "func main() {\n",
        "    println(mqtt_publish(1, 2))\n",
        "    println(read_text_bounded(\"notes.txt\", 128))\n",
        "    pritnln(1)\n",
        "}\n",
    );
    let mut lsp = Lsp::start();
    lsp.open(source, 1);
    let diagnostics = lsp.diagnostics(1);
    for expected in [
        "did you mean `min`",
        "did you mean `@quic`",
        "did you mean `println`",
    ] {
        assert!(
            diagnostics
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["message"].as_str().unwrap().contains(expected)),
            "{expected}: {diagnostics}"
        );
    }
    assert!(!diagnostics
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["message"].as_str().unwrap().contains("install @")));
    let at = |line: usize, fragment: &str, delta: usize| {
        let text = source.lines().nth(line).unwrap();
        json!({"textDocument":{"uri":URI},"position":{"line":line,"character":text.find(fragment).unwrap()+delta}})
    };
    let module = lsp.request("textDocument/completion", at(0, "@mqtt", 3));
    let mqtt = module
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["label"] == "@mqtt")
        .unwrap();
    assert_eq!(mqtt["textEdit"]["newText"], "@mqtt");
    assert_eq!(
        mqtt["textEdit"]["range"]["start"]["character"],
        source.lines().next().unwrap().find("@mqtt").unwrap()
    );
    let names = lsp.request("textDocument/completion", at(0, "mqtt_publish", 2));
    assert!(names
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["label"] == "mqtt_connect"));
    assert!(!names
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["label"] == "read_text_bounded"));
    let hover = lsp.request("textDocument/hover", at(6, "mqtt_publish", 2));
    let docs = hover["contents"]["value"].as_str().unwrap();
    assert!(
        docs.contains("mqtt_publish") && docs.contains("descriptor") && docs.contains("@mqtt"),
        "{docs}"
    );
    let fs = lsp.request("textDocument/hover", at(7, "read_text_bounded", 5));
    assert!(fs["contents"]["value"]
        .as_str()
        .unwrap()
        .contains("max_bytes"));
    let signature = lsp.request("textDocument/signatureHelp", at(6, "mqtt_publish(", 13));
    assert!(signature["signatures"][0]["label"]
        .as_str()
        .unwrap()
        .contains("mqtt_publish"));
    let items = lsp.request("textDocument/completion", at(6, "println", 3));
    assert!(items
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["label"] == "mqtt_publish"));
}

#[test]
fn managed_native_classes_offer_only_real_static_and_instance_members() {
    let source = concat!(
        "import { Buffer } from @buffer\n",
        "import { Document } from @json\n",
        "func main() {\n",
        "    b = Buffer::from(\"abc\")\n",
        "    doc = Document::parse_json(\"{}\")\n",
        "    typed: Buffer = Buffer::alloc(4)\n",
        "    b.length()\n",
        "    doc.valid()\n",
        "    typed.get(0)\n",
        "    unknown.someMethod()\n",
        "}\n",
    );
    let mut lsp = Lsp::start();
    lsp.open(source, 1);
    let diagnostics = lsp.diagnostics(1);
    assert!(
        !diagnostics.as_array().unwrap().iter().any(|d| d["message"]
            .as_str()
            .unwrap_or("")
            .contains("unknown Mikasa built-in export")),
        "{diagnostics}"
    );
    let at = |line: usize, fragment: &str, extra: usize| {
        let line_text = source.lines().nth(line).unwrap();
        json!({"textDocument":{"uri":URI},"position":{"line":line,"character":line_text.find(fragment).unwrap()+extra}})
    };
    for (line, part, yes, no) in [
        (3, "Buffer::", "from_bytes", "length"),
        (4, "Document::", "parse_xml", "valid"),
        (6, "b.", "read_int64_le", "alloc"),
        (7, "doc.", "serialize", "parse_json"),
        (8, "typed.", "to_string", "from"),
        (9, "unknown.", "", "read_int64_le"),
    ] {
        let items = lsp.request("textDocument/completion", at(line, part, part.len()));
        let labels: Vec<&str> = items
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        if !yes.is_empty() {
            assert!(
                labels.contains(&yes),
                "{part} should offer {yes}: {labels:?}"
            );
        }
        assert!(
            !labels.contains(&no),
            "{part} should not offer {no}: {labels:?}"
        );
        if part == "b." {
            assert!(!labels.contains(&"handle"), "internal handle: {labels:?}");
        }
    }
    let hover = lsp.request("textDocument/hover", at(7, "valid", 2));
    let text = hover["contents"]["value"].as_str().unwrap();
    assert!(
        text.contains("bool valid(") && text.contains("Document"),
        "{text}"
    );
    let hover = lsp.request("textDocument/hover", at(3, "from", 2));
    let text = hover["contents"]["value"].as_str().unwrap();
    assert!(text.contains("static Buffer from("), "{text}");
    let import = lsp.request("textDocument/completion", at(1, "Document", 3));
    let item = import
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["label"] == "Document")
        .unwrap();
    assert_eq!(item["kind"], 7); // LSP CompletionItemKind.Class
}

#[test]
fn managed_service_classes_share_source_backed_completion_metadata() {
    let source = concat!(
        "import { File } from @fs\n",
        "import { Process } from @io\n",
        "import { System } from @system\n",
        "import { Buffer } from @buffer\n",
        "import { Document } from @json\n",
        "func main() {\n",
        "    f = File::open_read(\"notes.txt\")\n",
        "    p = Process::run(\"tool.exe\",1000)\n",
        "    bytes = Buffer::from(\"hello\")\n",
        "    part = bytes.slice(0,2)\n",
        "    doc = Document::parse_json(\"{}\")\n",
        "    node = doc.get(\"/x\")\n",
        "    f.position()\n",
        "    p.stdout_len()\n",
        "    System::platform()\n",
        "    part.to_string()\n",
        "    node.serialize(bytes)\n",
        "    unknown.notAMethod()\n",
        "}\n",
    );
    let mut lsp = Lsp::start();
    lsp.open(source, 1);
    let diagnostics = lsp.diagnostics(1);
    assert!(
        !diagnostics.as_array().unwrap().iter().any(|d| d["message"]
            .as_str()
            .unwrap_or("")
            .contains("unknown Mikasa built-in export")),
        "{diagnostics}"
    );
    let at = |line: usize, fragment: &str, extra: usize| {
        let line_text = source.lines().nth(line).unwrap();
        json!({"textDocument":{"uri":URI},"position":{"line":line,"character":line_text.find(fragment).unwrap()+extra}})
    };
    for (line, fragment, expected, unexpected) in [
        (6, "File::", "open_exclusive", "read_into"),
        (7, "Process::", "run_with_input", "stdout"),
        (12, "f.", "read_into_at", "open_read"),
        (13, "p.", "stderr_len", "run_buffer"),
        (14, "System::", "snapshot_into", "reserved"),
        (15, "part.", "to_string", "alloc"),
        (16, "node.", "serialize", "parse_json"),
        (17, "unknown.", "", "read_into_at"),
    ] {
        let items = lsp.request(
            "textDocument/completion",
            at(line, fragment, fragment.len()),
        );
        let names = items
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect::<Vec<_>>();
        if !expected.is_empty() {
            assert!(names.contains(&expected), "{fragment}: {names:?}");
        }
        assert!(!names.contains(&unexpected), "{fragment}: {names:?}");
    }
    let hover = lsp.request("textDocument/hover", at(12, "position", 2));
    let value = hover["contents"]["value"].as_str().unwrap();
    assert!(
        value.contains("int position(") && value.contains("@fs"),
        "{value}"
    );
}

#[test]
fn event_and_websocket_classes_expose_source_backed_methods() {
    let source = concat!(
        "import { EventEmitter } from @events\n",
        "import { WebSocketServer } from @ws\n",
        "func main() {\n",
        "    bus = EventEmitter::new()\n",
        "    sub = bus.once(\"hello\")\n",
        "    server = WebSocketServer::listen(\"127.0.0.1:0\")\n",
        "    peers = server.on(\"connection\")\n",
        "    bus.emit_text(\"hello\",\"world\")\n",
        "    sub.pending()\n",
        "    peers.receive_into(data)\n",
        "    server.poll(1000)\n",
        "}\n",
    );
    let mut lsp = Lsp::start();
    lsp.open(source, 1);
    let _ = lsp.diagnostics(1);
    for (line, fragment, method) in [
        (3, "EventEmitter::", "new"),
        (7, "bus.", "emit_text"),
        (8, "sub.", "receive_into"),
        (9, "peers.", "pending"),
        (10, "server.", "poll"),
    ] {
        let position = source.lines().nth(line).unwrap().find(fragment).unwrap() + fragment.len();
        let result = lsp.request(
            "textDocument/completion",
            json!({"textDocument":{"uri":URI},"position":{"line":line,"character":position}}),
        );
        let labels: Vec<_> = result
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(labels.contains(&method), "{fragment}: {labels:?}");
    }
}

#[test]
fn inherited_class_members_are_available_in_local_completion_and_hover() {
    let source = concat!(
        "interface Readable { int value(); }\n",
        "class Base {\n",
        "    count: int\n",
        "    Base(n: int) { self.count = n }\n",
        "    int value() { return self.count }\n",
        "    final int inherited() { return self.count + 1 }\n",
        "}\n",
        "class Child extends Base implements Readable {\n",
        "    override int value() { return super.value() * 2 }\n",
        "}\n",
        "func main() {\n",
        "    child = Child::new(2)\n",
        "    println(child.inherited())\n",
        "}\n",
    );
    let mut lsp = Lsp::start();
    lsp.open(source, 1);
    let diagnostics = lsp.diagnostics(1);
    assert!(
        !diagnostics
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["severity"] == 1),
        "{diagnostics}"
    );
    let line = 12;
    let fragment = "child.";
    let at = source.lines().nth(line).unwrap().find(fragment).unwrap() + fragment.len();
    let items = lsp.request(
        "textDocument/completion",
        json!({"textDocument":{"uri":URI},"position":{"line":line,"character":at}}),
    );
    let labels: Vec<_> = items
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(
        labels.contains(&"inherited") && labels.contains(&"value"),
        "{labels:?}"
    );
    assert!(!labels
        .iter()
        .any(|label| label.starts_with("__mika_super_")));
    let hover = lsp.request(
        "textDocument/hover",
        json!({"textDocument":{"uri":URI},"position":{"line":line,"character":at+2}}),
    );
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("inherited"),
        "{hover}"
    );
}

#[test]
fn each_reserved_service_class_is_completed_from_its_source() {
    use mikasa_syntax::{builtin_catalog, builtin_imports};
    let aliases: Vec<_> = builtin_imports::reserved_names().collect();
    let imports = aliases
        .iter()
        .map(|alias| format!("import {{ }} from {alias}\n"))
        .collect::<String>();
    let mut lsp = Lsp::start();
    lsp.open(&imports, 1);
    let _ = lsp.diagnostics(1);
    for (line, alias) in aliases.iter().enumerate() {
        let lib = builtin_catalog::get(alias).unwrap();
        let items = lsp.request(
            "textDocument/completion",
            json!({"textDocument":{"uri":URI},"position":{"line":line,"character":9}}),
        );
        let labels: std::collections::BTreeSet<_> = items
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(
            lib.symbols.keys().all(|key| labels.contains(key.as_str())),
            "{alias}: missing import completion"
        );
        if lib.closed_exports {
            assert_eq!(
                labels,
                lib.symbols.keys().map(String::as_str).collect(),
                "{alias}: unexpected import completion"
            );
        }
    }
    let mut version = 1;
    let mut checked = std::collections::BTreeSet::new();
    for alias in &aliases {
        let identity = builtin_imports::resolve(alias).unwrap();
        if !checked.insert(identity) {
            continue;
        }
        let lib = builtin_catalog::get(alias).unwrap();
        for (name, class) in &lib.classes {
            for mode in [true, false] {
                let Some(method) = class
                    .methods
                    .values()
                    .find(|method| method.is_static == mode)
                else {
                    continue;
                };
                let receiver = if mode {
                    format!("{name}::")
                } else {
                    "value.".to_owned()
                };
                let source = format!("import {{ {name} }} from {alias}\nfunc probe(value: {name}) {{\n    {receiver}{}()\n}}\n", method.name);
                version += 1;
                lsp.notify("textDocument/didChange", json!({"textDocument":{"uri":URI,"version":version},"contentChanges":[{"text":source}]}));
                let diagnostics = lsp.diagnostics(version);
                assert!(
                    !diagnostics.as_array().unwrap().iter().any(|d| d["message"]
                        .as_str()
                        .unwrap_or("")
                        .contains("unknown Mikasa built-in export")),
                    "{alias} {name}: {diagnostics}"
                );
                let at = 4 + receiver.len();
                let items = lsp.request(
                    "textDocument/completion",
                    json!({"textDocument":{"uri":URI},"position":{"line":2,"character":at}}),
                );
                let labels: std::collections::BTreeSet<_> = items
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|item| item["label"].as_str())
                    .collect();
                let expected: std::collections::BTreeSet<_> = class
                    .methods
                    .values()
                    .filter(|method| method.is_static == mode)
                    .map(|method| method.name.as_str())
                    .collect();
                assert_eq!(labels, expected, "{alias} {receiver}");
                let hover = lsp.request(
                    "textDocument/hover",
                    json!({"textDocument":{"uri":URI},"position":{"line":2,"character":at+1}}),
                );
                let value = hover["contents"]["value"].as_str().unwrap_or("");
                assert!(
                    value.contains(&method.name) && value.contains(name),
                    "{alias} {receiver}{}: {hover}",
                    method.name
                );
            }
        }
    }
}
