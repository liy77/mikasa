#[path = "common/hosted_native.rs"]
mod hosted_native;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
    thread,
    time::Duration,
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn reply(mut stream: TcpStream) -> Value {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with("POST /v1/"), "{line}");
    let endpoint = line.clone();
    let mut size = 0;
    let mut authorized = false;
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            size = v.trim().parse().unwrap();
        }
        if line
            .trim()
            .eq_ignore_ascii_case("authorization: Bearer fixture-key")
        {
            authorized = true;
        }
    }
    assert!(authorized);
    assert!(size > 0 && size < 131072);
    let mut data = vec![0; size];
    reader.read_exact(&mut data).unwrap();
    let input: Value = serde_json::from_slice(&data).unwrap();
    assert_eq!(input["model"], "fixture-model");
    let (content_type, body) = if endpoint.contains("embeddings") {
        assert_eq!(input["input"], "hello");
        (
            "application/json",
            json!({"data":[{"embedding":[0.25,-0.5]}]}).to_string(),
        )
    } else if input["stream"] == true {
        ("text/event-stream",String::from("data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"one\"}}]}\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"two\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n"))
    } else if input.get("tools").is_some() {
        assert_eq!(input["tools"][0]["function"]["name"], "lookup");
        ("application/json",json!({"choices":[{"message":{"content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"lookup","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}).to_string())
    } else {
        assert_eq!(input["messages"][0]["content"], "Be concise.");
        let content = if input.get("response_format").is_some() {
            assert_eq!(input["response_format"]["type"], "json_schema");
            assert_eq!(
                input["response_format"]["json_schema"]["schema"]["properties"]["answer"]["type"],
                "integer"
            );
            "{\"answer\":42}"
        } else {
            "hello world"
        };
        ("application/json",json!({"choices":[{"message":{"content":content},"finish_reason":"stop"}],"usage": if input.get("response_format").is_some() {json!({"prompt_tokens":-2,"completion_tokens":3.5,"total_tokens":"4"})} else {json!({"prompt_tokens":1,"completion_tokens":3,"total_tokens":4})}}).to_string())
    };
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    input
}

#[test]
fn real_loopback_ai_http_and_sse_on_public_backends() {
    let root = Scratch(std::env::temp_dir().join(format!("mikasa-ai-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    let expected="true\ntrue\ntrue\ntrue\nhello world\nstop\ntrue\ntrue\ntrue\ntrue\n{\"answer\":42}\ntrue\ntrue\n[0.25,-0.5]\ntrue\ntrue\ntrue\ntrue\ntrue\none\ntwo\ntrue\ntrue\ntrue\ntrue\n";
    let modes = [
        vec!["run", "--backend", "vm"],
        vec!["run", "--backend", "vm", "--owned"],
        vec!["run", "--services"],
        vec!["build", "--backend", "rust"],
    ];
    for mode in modes {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let source = include_str!("../examples/native/ai.mika")
            .replace("http://127.0.0.1:59999/v1", &endpoint)
            .replace("    _a = answer.close()", "    println(answer.prompt_tokens()==1 && answer.completion_tokens()==3 && answer.total_tokens()==4)\n    _a = answer.close()\n    println(answer.total_tokens()==-1)")
            .replace("    _b = object.close()", "    println(object.prompt_tokens()==-1 && object.completion_tokens()==-1 && object.total_tokens()==-1)\n    _b = object.close()")
            .replace("    _c = embedding.close()", "    println(embedding.prompt_tokens()==-1 && embedding.completion_tokens()==-1 && embedding.total_tokens()==-1)\n    _c = embedding.close()");
        fs::write(root.0.join("main.mika"), source).unwrap();
        fs::write(
            root.0.join("properties.kson"),
            "name = 'mikasa_ai_fixture'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let server = thread::spawn(move || {
            let mut n = 0;
            while n < 5 && !stopped.load(std::sync::atomic::Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        reply(stream);
                        n += 1
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(err) => panic!("{err}"),
                }
            }
            n
        });
        let mut output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&root.0)
            .args(&mode)
            .arg("main.mika")
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .output()
            .unwrap();
        if mode[0] == "build" && output.status.success() {
            output = Command::new("cargo")
                .current_dir(root.0.join("dist/rust"))
                .args(["run", "--offline", "--quiet"])
                .env_remove("CARGO_BUILD_TARGET")
                .env("CARGO_TARGET_DIR", root.0.join("cargo-target"))
                .output()
                .unwrap();
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let count = server.join().unwrap();
        if mode.as_slice() == ["run", "--services"] && !hosted_native::supported() {
            hosted_native::assert_unavailable(&output);
            assert_eq!(count, 0, "unsupported host performed network I/O");
            continue;
        }
        assert!(output.status.success(), "{mode:?}: {output:?}");
        assert_eq!(count, 5, "{mode:?}");
        assert_eq!(
            String::from_utf8(output.stdout)
                .unwrap()
                .replace("\r\n", "\n"),
            expected,
            "{mode:?}"
        );
    }
}
