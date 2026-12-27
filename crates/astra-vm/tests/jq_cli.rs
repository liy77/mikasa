use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn jq(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("jq")
        .args(args)
        .env("PATH", "/__astra_no_external_programs__")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn assert_ok(output: Output, expected: &str) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, expected.as_bytes());
}

#[test]
fn streams_documents_and_expands_without_external_tools() {
    assert_ok(jq(&["-r", ".items[] | .[\"display name\"]"],
        "{\"items\":[{\"display name\":\"A\"},{\"display name\":\"ação\"}]}\n{\"items\":[{\"display name\":\"B\"}]}"),
        "A\nação\nB\n");
    assert_ok(jq(&["-c", ".[-1] | length"], "[null,[1,2]]"), "2\n");
    assert_ok(jq(&["-nc", ".missing"], ""), "null\n");
}

#[test]
fn statuses_cover_no_value_false_and_error_classes() {
    for (args, input, code) in [
        (&["-e", "."][..], "true false", 1),
        (&["-e", ".[]"][..], "[]", 4),
        (
            &[".", "--max-value-bytes", "10"][..],
            "\"abcdefghijklmnop\"",
            4,
        ),
        (&[".broken["][..], "", 3),
        (&[".name"][..], "false", 5),
        (&["."][..], "true ]", 4),
    ] {
        let result = jq(args, input);
        assert_eq!(
            result.status.code(),
            Some(code),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    assert_ok(jq(&["-c", "--max-value-bytes", "1", "."], "1"), "1\n");
    assert_ok(
        jq(&["-c", "--max-value-bytes", "2", "."], "1 2 3"),
        "1\n2\n3\n",
    );
}

#[test]
fn accepts_files_and_stdin_in_one_stream() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/jq-input.json");
    assert_ok(
        jq(
            &["-r", ".example", file.to_str().unwrap(), "-"],
            "{\"example\":\"stdin\"}",
        ),
        "file\nstdin\n",
    );
    let missing = jq(&[".", "/__astra_missing_json_fixture__"], "");
    assert_eq!(missing.status.code(), Some(2));
}

#[test]
fn filters_stream_items_by_single_json_paths_without_losing_the_row() {
    assert_ok(
        jq(
            &["-r", ".[] | select(.level == \"warn\") | .message"],
            r#"[{"level":"warn","message":"a"},{"level":"info","message":"b"},{"level":"warn","message":"c"}]"#,
        ),
        "a\nc\n",
    );
    assert_ok(
        jq(
            &["-c", "select(.[\"==)\"][0] != false) | .seq"],
            r#"{"==)":[false],"seq":1} {"==)":[true],"seq":2} {"seq":3}"#,
        ),
        "2\n3\n",
    );
    assert_ok(jq(&["-c", "select(.==null)"], "null false true"), "null\n");
    assert_eq!(
        jq(&["-e", "select(.ok == true)"], "{\"ok\":false}")
            .status
            .code(),
        Some(4)
    );
    // Beyond the direct route: the whole jq language.
    let rows = r#"{"a":[{"n":"x","s":5},{"n":"y","s":1}]}"#;
    for (filter, expected) in [
        (
            r#".a | sort_by(.s) | .[] | "\(.n) \(.s * 2) \(.n | ascii_upcase)""#,
            "y 2 Y\nx 10 X\n",
        ),
        ("[.a[] | select(.s > 1) | .n] | join(\",\")", "x\n"),
        ("{total: (.a | map(.s) | add)}", "{\"total\":6}\n"),
        (".b // \"none\"", "none\n"),
    ] {
        assert_ok(jq(&["-rc", filter], rows), expected);
    }
    assert_eq!(jq(&["error(\"no\")"], "1").status.code(), Some(5));
    for filter in ["select(.ok == true", "nothing_like_it", ".a |"] {
        // A bad filter exits before reading stdin; no input is needed to
        // exercise this diagnostic and writing it would race that exit.
        assert_eq!(jq(&[filter], "").status.code(), Some(3), "{filter}");
    }
}

#[test]
fn regular_file_batches_match_reader_parser_at_boundaries() {
    use std::fs::{self, File};
    use std::sync::atomic::{AtomicUsize, Ordering};
    const BATCH: usize = 256 * 1024;
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    // Compare byte-for-byte against stdin, which deliberately retains the
    // original reader parser. Redirect a file into stdin instead of writing
    // a large payload synchronously to a pipe.
    let compare = |data: &str, filter: &str, limit: u64, expected_code: i32, expected: &str| {
        let path = std::env::temp_dir().join(format!(
            "astra-jq-batches-{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut temp = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        temp.write_all(data.as_bytes()).unwrap();
        drop(temp);
        let command = || {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
            cmd.args(["jq", "-c", "--max-value-bytes", &limit.to_string(), filter]);
            cmd.env("PATH", "/__astra_no_external_programs__");
            cmd
        };
        let reader = command()
            .stdin(File::open(&path).unwrap())
            .output()
            .unwrap();
        let file = command().arg(&path).output().unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(reader.status.code(), Some(expected_code));
        assert_eq!(reader.stdout, expected.as_bytes());
        assert_eq!(file.status.code(), reader.status.code());
        assert_eq!(file.stdout, reader.stdout);
    };

    // A primitive at a read boundary must not be emitted before seeing the
    // following bytes, which may continue the number or invalidate a token.
    compare(
        &format!("{}123\n4", " ".repeat(BATCH - 1)),
        ".",
        1_000_000,
        0,
        "123\n4\n",
    );
    compare(
        &format!("{}trueX", " ".repeat(BATCH - 4)),
        ".",
        1_000_000,
        4,
        "",
    );
    // Cross the boundary in a UTF-8 sequence and nested array; include
    // multiple values without newlines and preserve last duplicate key.
    let data = format!(
        "{}{{\"word\":\"é\",\"word\":\"last\",\"n\":[1,2]}} {{\"word\":\"next\"}}",
        " ".repeat(BATCH - 10)
    );
    compare(&data, ".word", 1_000_000, 0, "\"last\"\n\"next\"\n");
    // Large value fallback retains already-emitted rows and validates the
    // remainder, including leading whitespace in its byte budget.
    compare(
        &format!("\"ok\"\n\"{}\"\n\"end\"", "a".repeat(2 * BATCH)),
        "length",
        1_000_000,
        0,
        &format!("2\n{}\n3\n", 2 * BATCH),
    );
    compare(
        &format!("true\n{}false", " ".repeat(2 * BATCH)),
        ".",
        (2 * BATCH) as u64,
        4,
        "true\n",
    );
    compare(
        &format!("true\n{}]", " ".repeat(BATCH)),
        ".",
        1_000_000,
        4,
        "true\n",
    );
    // Borrowed objects retain the previous canonical order, duplicate-key
    // rules, numbers, Unicode escapes, raw semantics and filter diagnostics.
    let values =
        r#"{"z":"first","a":1,"z":"\u00e9","f":-1.25e+3,"n":18446744073709551615,"t":false}"#;
    compare(
        values,
        ".",
        1_000_000,
        0,
        "{\"a\":1,\"f\":-1250.0,\"n\":18446744073709551615,\"t\":false,\"z\":\"é\"}\n",
    );
    compare(
        values,
        ".[]",
        1_000_000,
        0,
        "1\n-1250.0\n18446744073709551615\nfalse\n\"é\"\n",
    );
    compare(values, "length", 1_000_000, 0, "5\n");
    compare(
        values,
        "select(.z == \"é\") | .n",
        1_000_000,
        0,
        "18446744073709551615\n",
    );
    compare(
        r#"[[null, {"q": 4}], [false, {"q": 5}]]"#,
        ".[] | .[-1].q",
        1_000_000,
        0,
        "4\n5\n",
    );
    compare(r#"{} false"#, ".missing", 1_000_000, 5, "null\n");
    // Projection must validate ignored fields as strictly as the full parser,
    // even when those fields are never returned by a filter.
    compare(
        "{\"key\":\"ok\",\"other\":[1,2]}\n{\"key\":\"bad\",\"ignored\":\"\\uD800\"}\n",
        ".key",
        1_000_000,
        4,
        "\"ok\"\n",
    );
    compare(
        "{\"key\":\"ok\",\"ignored\":1e9999}\n",
        ".key",
        1_000_000,
        4,
        "",
    );
    compare(
        "{\n \"key\":\"pretty\"\n}\n{\"key\":\"after\"}\n",
        ".key",
        1_000_000,
        0,
        "\"pretty\"\n\"after\"\n",
    );
    compare(
        "{\"key\":\"one\"}\n\n{\"key\":\"two\"}\n{\"key\":\"three\"}",
        ".key",
        1_000_000,
        0,
        "\"one\"\n\"two\"\n\"three\"\n",
    );
    compare(
        "{\"key\":1,\"key\":2,\"ok\":false}\n{\"ok\":true,\"key\":3}\n",
        "select(.ok == false) | .key",
        1_000_000,
        0,
        "2\n",
    );
    // A map ending at a batch boundary or an incomplete multi-byte string
    // cannot lose a row or output it twice.
    compare(
        &format!(
            "{}{{\"key\":\"first\"}}\n{{\"key\":\"next\"}}",
            " ".repeat(BATCH - 15)
        ),
        ".key",
        1_000_000,
        0,
        "\"first\"\n\"next\"\n",
    );
}

#[test]
fn large_raw_parallel_projection_matches_reader_and_stops_at_first_error() {
    use std::fs::{self, File, OpenOptions};

    let path = std::env::temp_dir().join(format!("astra-jq-parallel-{}.jsonl", std::process::id()));
    let mut data = Vec::new();
    let mut index = 0;
    // Cross the larger parallel batch boundary, with varied records and a
    // duplicate escaped key so both worker and file-batch ordering matter.
    while data.len() < 4 * 1024 * 1024 + 1024 {
        writeln!(
            data,
            "{{\"key\":\"first\",\"flag\":{},\"ignored\":{{\"name\":\"test\",\"arr\":[1,true,null,-2]}},\"\\u006bey\":\"row-{index:07}\"}}",
            index % 3 == 0
        )
        .unwrap();
        index += 1;
    }
    data.extend_from_slice(
        b"{\"key\":false,\"flag\":true}\n{\"key\":\"filtered\",\"flag\":false}\n",
    );
    let args = ["jq", "-r", "-e", "select(.flag == true) | .key"];
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_astra"));
        command
            .args(args)
            .env("PATH", "/__astra_no_external_programs__");
        command
    };
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .unwrap();
    file.write_all(&data).unwrap();
    drop(file);

    let ordinary = command()
        .stdin(File::open(&path).unwrap())
        .output()
        .unwrap();
    let parallel = command().arg(&path).output().unwrap();
    let unbuffered = command().arg("--unbuffered").arg(&path).output().unwrap();
    assert_eq!(ordinary.status.code(), Some(1));
    assert_eq!(parallel.status.code(), ordinary.status.code());
    assert_eq!(unbuffered.status.code(), ordinary.status.code());
    assert!(parallel.stdout == ordinary.stdout);
    assert!(unbuffered.stdout == ordinary.stdout);

    // The ignored field is invalid UTF-8 even though its predicate is false.
    // Later valid rows must not leak out of workers after this input error.
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"{\"key\":\"bad\",\"flag\":false,\"ignored\":\"\xff\"}\n{\"key\":\"too late\",\"flag\":true}\n").unwrap();
    drop(file);
    let ordinary_error = command()
        .stdin(File::open(&path).unwrap())
        .output()
        .unwrap();
    let parallel_error = command().arg(&path).output().unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(ordinary_error.status.code(), Some(4));
    assert_eq!(parallel_error.status.code(), ordinary_error.status.code());
    assert!(parallel_error.stdout == ordinary_error.stdout);
    assert!(parallel_error.stdout == ordinary.stdout);
}
