use super::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Asked {
    line: String,
    headers: String,
    body: Value,
}

struct Server {
    at: String,
    connections: Arc<AtomicUsize>,
    asked: Arc<Mutex<Vec<Asked>>>,
}

/// Answers every request with what `say` writes, on connections that stay open.
fn serve(say: impl Fn(&Asked, usize, &mut TcpStream) + Send + Sync + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/v1", listener.local_addr().unwrap());
    let (connections, asked) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(vec![])));
    let (count, log, say) = (connections.clone(), asked.clone(), Arc::new(say));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
            let (log, say) = (log.clone(), say.clone());
            std::thread::spawn(move || {
                let mut out = stream.unwrap();
                out.set_nodelay(true).unwrap();
                let mut input = BufReader::new(out.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    if input.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let (mut headers, mut size) = (String::new(), 0);
                    loop {
                        let mut h = String::new();
                        input.read_line(&mut h).unwrap();
                        if h == "\r\n" {
                            break;
                        }
                        let lower = h.to_ascii_lowercase();
                        if let Some(n) = lower.strip_prefix("content-length:") {
                            size = n.trim().parse().unwrap();
                        }
                        headers += &h;
                    }
                    let mut body = vec![0; size];
                    input.read_exact(&mut body).unwrap();
                    let ask = Asked {
                        line: line.trim().into(),
                        headers,
                        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                    };
                    // Recorded before answering: the client may finish, and the
                    // test read the log, before this thread runs again.
                    let n = {
                        let mut log = log.lock().unwrap();
                        log.push(ask.clone());
                        log.len() - 1
                    };
                    say(&ask, n, &mut out);
                }
            });
        }
    });
    Server {
        at,
        connections,
        asked,
    }
}

fn plain(out: &mut TcpStream, status: &str, more: &str, body: &str) {
    let _ = write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{more}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
}

fn chunk(out: &mut TcpStream, text: &str) -> bool {
    write!(out, "{:x}\r\n{text}\r\n", text.len()).is_ok() && out.flush().is_ok()
}

fn open(out: &mut TcpStream) {
    let _ = write!(
        out,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n"
    );
}

fn events(out: &mut TcpStream, all: &[&str]) {
    open(out);
    for e in all {
        chunk(out, &format!("data: {e}\n\n"));
    }
    let _ = write!(out, "0\r\n\r\n");
}

fn piece(text: &str) -> String {
    json!({"choices":[{"delta":{"content":text}}]}).to_string()
}

fn client(server: &Server, wire: &str) -> AiClient {
    let mut ai = AiClient::create(&server.at, "m");
    assert!(ai.valid());
    assert_eq!(ai.wire(wire), 0);
    assert_eq!(ai.api_key("secret-key"), 0);
    ai
}

#[test]
fn request_quota_requires_both_headers_in_the_same_window() {
    let server = serve(|_, _, out| {
        plain(
            out,
            "200 OK",
            "X-RateLimit-Limit-Requests: 120\r\nX-RateLimit-Remaining-Requests: 45\r\n",
            r#"{"choices":[{"message":{"content":"ok"}}]}"#,
        );
    });
    let mut request = client(&server, "chat").request();
    request.user("test");
    assert_eq!(request.start().finish().request_quota(), Some((45, 120)));

    let bad = serve(|_, _, out| {
        plain(out, "200 OK", "Anthropic-RateLimit-Requests-Limit: 8\r\nAnthropic-RateLimit-Requests-Remaining: 9\r\n", "{}");
    });
    let mut request = client(&bad, "chat").request();
    request.user("test");
    assert_eq!(request.start().finish().request_quota(), None);
}

const SCHEMA: &str = r#"{"type":"object","properties":{"city":{"type":"string"}}}"#;

#[test]
fn a_chat_stream_brings_text_thoughts_calls_and_counts() {
    let server = serve(|_, _, out| {
        events(
            out,
            &[
                r#"{"choices":[{"delta":{"role":"assistant","content":""}}]}"#,
                r#"{"choices":[{"delta":{"reasoning_content":"hm"}}]}"#,
                r#"{"choices":[{"delta":{"content":"Olá "}}]}"#,
                r#"{"choices":[{"delta":{"content":"você"}}]}"#,
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"clima","arguments":"{\"ci"}}]}}]}"#,
                r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"ty\":\"Recife\"}"}}]}}]}"#,
                r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"b","function":{"name":"hora","arguments":""}}]}}]}"#,
                r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
                r#"{"choices":[],"usage":{"prompt_tokens":9,"completion_tokens":4,"total_tokens":13,"prompt_tokens_details":{"cached_tokens":5}}}"#,
                "[DONE]",
            ],
        )
    });
    let mut ask = client(&server, "chat").request();
    ask.system("S");
    ask.image("image/jpeg", "QUJD");
    ask.user("oi");
    assert_eq!(ask.tool("clima", "tempo", SCHEMA), 0);
    assert_eq!(ask.tool("clima", "tempo", "[]"), -1);
    let mut seen = Vec::new();
    let answer = ask.each(&AtomicBool::new(false), |e| {
        seen.push(e.clone());
        true
    });
    assert!(answer.ok(), "{}", answer.error());
    assert_eq!(answer.text(), "Olá você");
    assert_eq!(answer.thinking(), "hm");
    assert_eq!(answer.finish_reason(), "tool_calls");
    assert_eq!(
        (answer.tool_name(0), answer.tool_arguments(0)),
        ("clima", r#"{"city":"Recife"}"#)
    );
    assert_eq!((answer.tool_id(1), answer.tool_arguments(1)), ("b", "{}"));
    assert_eq!(
        (
            answer.prompt_tokens(),
            answer.total_tokens(),
            answer.cached_tokens()
        ),
        (9, 13, 5)
    );
    assert!(answer.first_millis() >= 0 && answer.total_millis() >= answer.first_millis());
    let kinds: Vec<i64> = seen.iter().map(AiEvent::kind).collect();
    assert_eq!(kinds, [2, 1, 1, 3, 3, 4, 4]);
    let asked = server.asked.lock().unwrap();
    assert_eq!(asked[0].line, "POST /v1/chat/completions HTTP/1.1");
    assert!(asked[0]
        .headers
        .to_ascii_lowercase()
        .contains("authorization: bearer secret-key"));
    let body = &asked[0].body;
    assert_eq!(body["messages"][0], json!({"role":"system","content":"S"}));
    assert_eq!(
        body["messages"][1]["content"][0]["image_url"]["url"],
        "data:image/jpeg;base64,QUJD"
    );
    assert_eq!(body["messages"][1]["content"][1]["text"], "oi");
    assert_eq!(body["tools"][0]["function"]["name"], "clima");
    assert_eq!(body["stream"], true);
}

/// Streams the same story in the words of each provider, and hands the call back to it.
#[test]
fn every_wire_tells_the_same_story_and_takes_its_own_turn_back() {
    let told: [(&str, &str, &str, Vec<&str>); 3] = [
        (
            "responses",
            "POST /v1/responses HTTP/1.1",
            "authorization: bearer secret-key",
            vec![
                r#"{"type":"response.created"}"#,
                r#"{"type":"response.reasoning_summary_text.delta","delta":"hm"}"#,
                r#"{"type":"response.output_item.done","output_index":0,"item":{"type":"reasoning","id":"rs_1","encrypted_content":"X","summary":[]}}"#,
                r#"{"type":"response.output_text.delta","delta":"Olá"}"#,
                r#"{"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","call_id":"a","name":"clima"}}"#,
                r#"{"type":"response.function_call_arguments.delta","output_index":1,"delta":"{\"city\":\"Recife\"}"}"#,
                r#"{"type":"response.output_item.done","output_index":1,"item":{"type":"function_call","id":"fc_1","call_id":"a","name":"clima","arguments":"{\"city\":\"Recife\"}"}}"#,
                r#"{"type":"response.completed","response":{"usage":{"input_tokens":9,"output_tokens":4,"total_tokens":13,"input_tokens_details":{"cached_tokens":5}}}}"#,
            ],
        ),
        (
            "anthropic",
            "POST /v1/messages HTTP/1.1",
            "x-api-key: secret-key",
            vec![
                r#"{"type":"message_start","message":{"usage":{"input_tokens":9,"cache_read_input_tokens":5,"output_tokens":1}}}"#,
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"X"}}"#,
                r#"{"type":"content_block_stop","index":0}"#,
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
                r#"{"type":"ping"}"#,
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Olá"}}"#,
                r#"{"type":"content_block_stop","index":1}"#,
                r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"a","name":"clima","input":{}}}"#,
                r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"city\":\"Recife\"}"}}"#,
                r#"{"type":"content_block_stop","index":2}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":4}}"#,
                r#"{"type":"message_stop"}"#,
            ],
        ),
        (
            "gemini",
            "POST /v1/models/m:streamGenerateContent?alt=sse HTTP/1.1",
            "x-goog-api-key: secret-key",
            vec![
                r#"{"candidates":[{"content":{"parts":[{"text":"hm","thought":true},{"text":"Olá"}]}}]}"#,
                r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"clima","args":{"city":"Recife"}},"thoughtSignature":"X"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":9,"candidatesTokenCount":4,"totalTokenCount":13,"cachedContentTokenCount":5}}"#,
            ],
        ),
    ];
    for (wire, line, key, story) in told {
        let server = serve(move |_, _, out| events(out, &story));
        let mut ai = client(&server, wire);
        ai.system("S");
        ai.max_tokens(50);
        ai.effort("low");
        ai.cache_system(true);
        let mut ask = ai.request();
        ask.user("oi");
        ask.image("image/jpeg", "QUJD");
        ask.tool("clima", "tempo", SCHEMA);
        let answer = ask.start().finish();
        assert!(answer.ok(), "{wire}: {}", answer.error());
        assert_eq!((answer.text(), answer.thinking()), ("Olá", "hm"), "{wire}");
        assert_eq!(answer.finish_reason(), "tool_calls", "{wire}");
        assert_eq!(answer.tool_arguments(0), r#"{"city":"Recife"}"#, "{wire}");
        let counts = (
            answer.prompt_tokens(),
            answer.completion_tokens(),
            answer.total_tokens(),
        );
        assert_eq!((counts, answer.cached_tokens()), ((9, 4, 13), 5), "{wire}");
        assert_eq!(ask.reply(&answer), 0);
        ask.tool_result(answer.tool_id(0), "sol");
        ask.start().finish();
        let asked = server.asked.lock().unwrap();
        assert_eq!(asked[0].line, line);
        assert!(
            asked[0].headers.to_ascii_lowercase().contains(key),
            "{wire}"
        );
        assert!(asked[0].body.to_string().contains("QUJD"));
        let body = &asked[1].body;
        // What the provider signed goes back unchanged, and the result names its call.
        match wire {
            "responses" => {
                assert_eq!(
                    body["input"][1],
                    json!({"type":"reasoning","encrypted_content":"X","summary":[]})
                );
                assert_eq!(
                    body["input"][3],
                    json!({"type":"function_call_output","call_id":"a","output":"sol"})
                );
                assert_eq!(
                    (&body["instructions"], &body["max_output_tokens"]),
                    (&json!("S"), &json!(50))
                );
            }
            "anthropic" => {
                let turn = &body["messages"][1]["content"];
                assert_eq!(
                    turn[0],
                    json!({"type":"thinking","thinking":"hm","signature":"X"})
                );
                assert_eq!(turn[2]["input"]["city"], "Recife");
                assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "a");
                assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
                assert_eq!(body["output_config"]["effort"], "low");
            }
            _ => {
                assert_eq!(body["contents"][1]["parts"][2]["thoughtSignature"], "X");
                assert_eq!(
                    body["contents"][2]["parts"][0]["functionResponse"]["name"],
                    "clima"
                );
                assert_eq!(
                    body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
                    "low"
                );
            }
        }
    }
}

#[test]
fn an_answer_of_one_provider_is_told_to_another() {
    let server = serve(|_, _, out| {
        events(
            out,
            &[
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"a","name":"clima","input":{}}}"#,
                r#"{"type":"content_block_stop","index":0}"#,
                r#"{"type":"message_stop"}"#,
            ],
        )
    });
    let answer = client(&server, "anthropic").stream_text("oi").finish();
    assert!(answer.ok(), "{}", answer.error());
    let mut ask = client(&server, "chat").request();
    ask.user("oi");
    ask.reply(&answer);
    ask.tool_result("a", "sol");
    let body: Value = serde_json::from_str(&ask.body_json(true)).unwrap();
    assert_eq!(
        body["messages"][1]["tool_calls"][0]["function"]["name"],
        "clima"
    );
    assert_eq!(
        body["messages"][2],
        json!({"role":"tool","tool_call_id":"a","content":"sol"})
    );
}

#[test]
fn whole_answers_objects_embeddings_and_models() {
    let server = serve(|ask, _, out| {
        let body = match ask.line.split(' ').nth(1).unwrap() {
            "/v1/embeddings" if ask.body["input"].is_array() => r#"{"data":[{"embedding":[1,2]},{"embedding":[3,4.5]}],"usage":{"prompt_tokens":2}}"#,
            "/v1/embeddings" => r#"{"data":[{"embedding":[0.5,1]}]}"#,
            "/v1/models" => r#"{"data":[{"id":"z"},{"id":"a"}]}"#,
            "/v1/other/thing" => r#"{"x":1}"#,
            _ if ask.body.get("response_format").is_some() => "{\"choices\":[{\"message\":{\"content\":\"```json\\n{\\\"a\\\":1}\\n```\"},\"finish_reason\":\"stop\"}]}",
            _ => r#"{"choices":[{"message":{"content":"oi"},"finish_reason":"length"}],"usage":{"completion_tokens":0}}"#,
        };
        plain(out, "200 OK", "", body)
    });
    let mut ai = client(&server, "chat");
    let answer = ai.generate_text("oi");
    assert_eq!(
        (
            answer.text(),
            answer.finish_reason(),
            answer.completion_tokens(),
            answer.prompt_tokens()
        ),
        ("oi", "length", 0, -1)
    );
    // A server that does not stream although it was asked to.
    assert_eq!(ai.stream_text("oi").next_text(), "oi");
    assert_eq!(ai.schema(SCHEMA), 0);
    assert_eq!(ai.generate_object("x").output_json(), r#"{"a":1}"#);
    assert_eq!(ai.embed("x").embedding(), [0.5, 1.0]);
    assert_eq!(
        ai.embed_many(r#"["a","b"]"#).embeddings_json(),
        "[[1,2],[3,4.5]]"
    );
    assert_eq!(ai.models().model_names(), ["a", "z"]);
    assert_eq!(ai.call("other/thing", "{}").raw_json(), r#"{"x":1}"#);
    assert!(!ai.call("../x", "{}").ok() && !ai.chat_json(r#"{"messages":[],"model":"x"}"#).ok());
    // The text is not JSON, so the object is refused.
    assert!(ai.generate_object("x").ok());
    assert_eq!(
        server.connections.load(Ordering::SeqCst),
        1,
        "connections are kept"
    );
}

#[test]
fn many_answers_arrive_together() {
    let server = serve(|ask, _, out| {
        let text = ask.body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .to_owned();
        open(out);
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(40));
            chunk(out, &format!("data: {}\n\n", piece(&text)));
        }
        chunk(out, "data: [DONE]\n\n");
        let _ = write!(out, "0\r\n\r\n");
    });
    let ai = client(&server, "chat");
    let begun = Instant::now();
    let mut streams: Vec<AiStream> = (0..24).map(|i| ai.stream_text(&format!("{i},"))).collect();
    assert!(
        begun.elapsed() < Duration::from_millis(150),
        "starting does not wait"
    );
    let (mut open, mut texts) = (streams.len(), vec![String::new(); 24]);
    while open > 0 {
        for (i, s) in streams.iter_mut().enumerate() {
            while !s.done() && s.wait(0) == 1 {
                if s.next() {
                    texts[i] += s.text();
                }
            }
            if s.wait(0) == 2 && texts[i].ends_with(',') {
                assert!(s.ok(), "{}", s.error());
                texts[i].pop();
                open -= 1;
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        begun.elapsed() < Duration::from_millis(900),
        "{:?}",
        begun.elapsed()
    );
    for (i, t) in texts.iter().enumerate() {
        assert_eq!(*t, format!("{i},").repeat(5).trim_end_matches(','));
    }
}

#[test]
fn a_busy_server_is_asked_again_and_a_refusal_is_told() {
    let server = serve(|ask, n, out| match n {
        0 => plain(out, "503 Busy", "", "{}"),
        1 => plain(
            out,
            "429 Slow",
            "Retry-After: 0.05\r\n",
            r#"{"error":{"message":"x"}}"#,
        ),
        2 => events(out, &[&piece("oi"), "[DONE]"]),
        _ if ask.line.contains("chat") => plain(
            out,
            "401 No",
            "",
            r#"{"error":{"message":"Incorrect key: secret-key","type":"invalid_request_error","code":"invalid_api_key"}}"#,
        ),
        _ => plain(
            out,
            "400 No",
            "",
            r#"[{"error":{"status":"INVALID_ARGUMENT","message":"bad"}}]"#,
        ),
    });
    let ai = client(&server, "chat");
    let answer = ai.stream_text("x").finish();
    assert!(answer.ok() && answer.text() == "oi", "{}", answer.error());
    let mut refused = ai.stream_text("x");
    assert!(!refused.ok() && refused.status() == 401);
    let refused = refused.finish();
    assert_eq!(
        refused.error(),
        "AI: provider returned HTTP 401: Incorrect key: ***"
    );
    assert_eq!(
        (refused.error_code(), refused.failure()),
        ("invalid_api_key", 0)
    );
    let refused = client(&server, "gemini").generate_text("x");
    assert_eq!(
        (refused.error(), refused.error_code()),
        ("AI: provider returned HTTP 400: bad", "INVALID_ARGUMENT")
    );
}

#[test]
fn a_backup_answers_when_the_first_is_slow_or_fails() {
    let slow = serve(|_, _, out| {
        std::thread::sleep(Duration::from_millis(1500));
        events(out, &[&piece("slow"), "[DONE]"]);
    });
    let broken = serve(|_, _, out| plain(out, "401 No", "", r#"{"error":{"message":"no"}}"#));
    let quick = serve(|_, _, out| events(out, &[&piece("quick"), "[DONE]"]));
    let ask = |s: &Server| {
        let mut r = client(s, "chat").request();
        r.user("x");
        r
    };
    let mut first = ask(&slow);
    first.backup(&ask(&quick), 100);
    let begun = Instant::now();
    let answer = first.start().finish();
    assert_eq!((answer.text(), answer.winner()), ("quick", 1));
    let took = begun.elapsed();
    assert!(
        took > Duration::from_millis(95) && took < Duration::from_millis(600),
        "{took:?}"
    );
    // A failure does not wait for its turn, and who answers in time is not disturbed.
    let mut first = ask(&broken);
    first.backup(&ask(&quick), 60_000);
    let begun = Instant::now();
    assert_eq!(first.send().text(), "quick");
    assert_eq!(first.start().next_text(), "quick");
    assert!(begun.elapsed() < Duration::from_millis(600));
    let mut first = ask(&quick);
    first.backup(&ask(&slow), 500);
    let before = slow.asked.lock().unwrap().len();
    assert_eq!(first.start().finish().winner(), 0);
    assert_eq!(slow.asked.lock().unwrap().len(), before);
    // When all fail, the first one tells why.
    let mut first = ask(&broken);
    let mut dead = AiClient::create("http://127.0.0.1:9/v1", "m");
    dead.retries(0);
    first.backup(&dead.request(), 0);
    let answer = first.start().finish();
    assert_eq!((answer.status(), answer.winner()), (401, 0));
}

#[test]
fn silence_ends_with_cancel_or_time() {
    let server = serve(|_, _, out| {
        open(out);
        chunk(out, &format!("data: {}\n\n", piece("a")));
        std::thread::sleep(Duration::from_secs(5));
    });
    let mut ai = client(&server, "chat");
    let cancel = Arc::new(AtomicBool::new(false));
    let later = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        later.store(true, Ordering::SeqCst);
    });
    let begun = Instant::now();
    let mut ask = ai.request();
    ask.user("x");
    let answer = ask.each(&cancel, |_| true);
    assert!(begun.elapsed() < Duration::from_millis(400));
    assert_eq!((answer.text(), answer.failure()), ("a", -16));
    // The reader can stop too.
    let answer = ask.each(&AtomicBool::new(false), |_| false);
    assert_eq!((answer.text(), answer.failure()), ("a", -16));
    ai.idle_timeout(200);
    let begun = Instant::now();
    let answer = ai.stream_text("x").finish();
    assert!(begun.elapsed() < Duration::from_millis(900));
    assert_eq!(
        (answer.text(), answer.failure(), answer.error()),
        ("a", -4, "AI: timed out")
    );
    ai.timeout(150);
    ai.idle_timeout(0);
    assert_eq!(ai.stream_text("x").finish().failure(), -4);
}

#[test]
fn cut_and_broken_streams_are_no_success() {
    let bodies = [
        "data: never-json\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n",
        "data: {\"error\":{\"message\":\"full\"}}\n\n",
    ];
    let server = serve(move |_, n, out| {
        open(out);
        chunk(out, bodies[n]);
        let _ = write!(out, "0\r\n\r\n");
    });
    let ai = client(&server, "chat");
    assert_eq!(
        ai.stream_text("x").finish().error(),
        "AI: an event of the stream is not JSON"
    );
    let cut = ai.stream_text("x").finish();
    assert_eq!((cut.text(), cut.failure(), cut.ok()), ("a", -9, false));
    assert_eq!(ai.stream_text("x").finish().error(), "AI: full");
}

#[test]
fn lines_may_be_cut_anywhere_and_end_in_any_way() {
    let server = serve(|_, _, out| {
        open(out);
        let text = format!(
            ": hi\r\nevent: x\r\ndata: {}\r\n\r\ndata:{}\n\ndata: [DONE]",
            piece("é"),
            piece("ç")
        );
        for b in text.as_bytes() {
            let _ = out.write_all(b"1\r\n");
            let _ = out.write_all(&[*b]);
            let _ = out.write_all(b"\r\n");
        }
        let _ = write!(out, "0\r\n\r\n");
    });
    let mut stream = client(&server, "chat").stream_text("x");
    assert_eq!(stream.next_event(), piece("é"));
    assert_eq!(stream.next_text(), "ç");
    assert_eq!(stream.next_text(), "");
    assert!(stream.done() && stream.ok());
}

#[test]
fn keys_stay_where_they_were_given() {
    for bad in [
        "http://example.com/v1",
        "https://user:pass@example.com/v1",
        "https://example.com/v1?key=x",
        "file:///tmp/x",
        "",
        "http://8.8.8.8/v1",
    ] {
        assert!(!AiClient::create(bad, "m").valid(), "{bad}");
    }
    for good in [
        "https://example.com/v1/",
        "http://localhost:11434/v1",
        "http://192.168.0.9:1234/v1",
        "http://[::1]:80/v1",
    ] {
        assert!(AiClient::create(good, "m").valid(), "{good}");
    }
    assert!(!AiClient::create("https://example.com/v1", "").valid());
    let target = serve(|_, _, out| plain(out, "200 OK", "", "{}"));
    let to = target.at.clone();
    let server =
        serve(move |_, _, out| plain(out, "302 Found", &format!("Location: {to}\r\n"), "{}"));
    let mut ai = client(&server, "chat");
    assert_eq!(ai.api_key("bad\nkey"), -1);
    assert_eq!(
        (ai.timeout(-1), ai.schema("[]"), ai.wire("x"), ai.extra("1")),
        (-1, -1, -1, -1)
    );
    let answer = ai.generate_text("x");
    assert_eq!(
        (answer.status(), answer.error()),
        (302, "AI: provider returned HTTP 302")
    );
    assert_eq!(target.connections.load(Ordering::SeqCst), 0);
    assert!(!format!("{ai:?}").contains("secret"));
}

#[test]
fn fields_of_the_provider_are_laid_over() {
    let mut ai = AiClient::create("https://generativelanguage.googleapis.com/v1beta", "m");
    ai.effort("high");
    ai.extra(r#"{"generationConfig":{"topK":3},"safetySettings":[]}"#);
    let mut ask = ai.request();
    ask.user("x");
    ask.extra(r#"{"generationConfig":{"thinkingConfig":null}}"#);
    let body: Value = serde_json::from_str(&ask.body_json(true)).unwrap();
    assert_eq!(body["generationConfig"], json!({"topK":3}));
    assert_eq!(body["safetySettings"], json!([]));
}

#[test]
fn handles_do_not_wait_for_each_other() {
    let server = serve(|_, _, out| {
        std::thread::sleep(Duration::from_millis(200));
        events(out, &[&piece("oi"), "[DONE]"]);
    });
    let all = Arc::new(Handles::default());
    let ai = all.create(&server.at, "m");
    assert!(ai > 0 && all.create("http://example.com", "m") == -1);
    let begun = Instant::now();
    let threads: Vec<_> = (0..12)
        .map(|_| {
            let all = all.clone();
            std::thread::spawn(move || {
                let s = all.request(ai, 2, "x");
                assert_eq!(all.next(s, 1, 0), 1);
                assert_eq!(all.field(s, 0).unwrap(), "oi");
                let r = all.next(s, 4, 0);
                assert_eq!((all.meta(r, 1), all.field(r, 0).unwrap()), (1, "oi".into()));
                assert_eq!(
                    (all.meta(s, 0), all.close(s), all.close(s), all.close(r)),
                    (-1, 0, -1, 0)
                );
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    assert!(
        begun.elapsed() < Duration::from_millis(900),
        "{:?}",
        begun.elapsed()
    );
    let ask = all.request(ai, 8, "");
    all.text(ask, 14, "f\0about\0{\"type\":\"object\"}");
    all.text(ask, 10, "x");
    assert!(all.field(ask, 1).unwrap().contains("\"about\""));
    assert_eq!(
        (all.number(ask, 11, ask, 50), all.number(ask, 10, ask, 0)),
        (0, -1)
    );
}

/// Not a test of right and wrong: `cargo test --release -p mikasa-ai speed -- --ignored --nocapture`.
#[test]
#[ignore]
fn speed() {
    const N: usize = 200_000;
    let server = serve(|_, _, out| {
        open(out);
        let one = format!("data: {}\n\n", piece("word "));
        let block = one.repeat(100);
        for _ in 0..N / 100 {
            chunk(out, &block);
        }
        chunk(out, "data: [DONE]\n\n");
        let _ = write!(out, "0\r\n\r\n");
    });
    let ai = client(&server, "chat");
    let begun = Instant::now();
    let answer = ai.stream_text("x").finish();
    let took = begun.elapsed();
    assert_eq!(answer.text().len(), N * 5);
    println!(
        "{N} events in {took:?}: {:.0} a second",
        N as f64 / took.as_secs_f64()
    );
    let small = serve(|_, _, out| {
        plain(
            out,
            "200 OK",
            "",
            r#"{"choices":[{"message":{"content":"oi"}}]}"#,
        )
    });
    let ai = client(&small, "chat");
    ai.generate_text("x");
    let begun = Instant::now();
    (0..2000).for_each(|_| assert!(ai.generate_text("x").ok()));
    println!(
        "a request on an open connection: {:?}",
        begun.elapsed() / 2000
    );
}
