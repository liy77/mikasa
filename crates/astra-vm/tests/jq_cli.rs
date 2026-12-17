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
    for filter in [
        "select(.[] == true)",
        "select(.ok == 1)",
        "select(.ok == true",
    ] {
        // A bad filter exits before reading stdin; no input is needed to
        // exercise this diagnostic and writing it would race that exit.
        assert_eq!(jq(&[filter], "").status.code(), Some(3), "{filter}");
    }
}
