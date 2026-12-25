use std::{
    env,
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    process::Command,
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn large_single_field_mikasa_awk_matches_sequential_and_stops_at_invalid_utf8() {
    let dir = Scratch(env::temp_dir().join(format!("mikasa-awk-parallel-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let input = dir.0.join("records.txt");
    let tail = dir.0.join("tail.txt");
    let mut data = Vec::new();
    let mut index = 0;
    // Cross the actual 8 MiB read-batch boundary, preserving CRLF, skipped
    // fields, empty fields, Unicode and input ordering.
    while data.len() < 8 * 1024 * 1024 + 1024 {
        if index % 3 == 0 {
            writeln!(
                data,
                "row-{index:07},東京,,more fields,extra text and padding\r"
            )
            .unwrap();
        } else if index % 3 == 1 {
            writeln!(data, "row-{index:07},,other fields,extra text and padding").unwrap();
        } else {
            writeln!(
                data,
                "row-{index:07},São Paulo,tail,extra text and padding\r"
            )
            .unwrap();
        }
        index += 1;
    }
    fs::write(&input, &data).unwrap();
    fs::write(&tail, b"last,tail\n").unwrap();
    let command = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        c.args(["awk", "-F", ",", "{print $2}"]);
        c.env("PATH", "");
        c
    };
    let reader = command()
        .stdin(File::open(&input).unwrap())
        .output()
        .unwrap();
    let file = command().arg(&input).output().unwrap();
    assert!(reader.status.success() && file.status.success());
    assert!(reader.stdout == file.stdout);
    let multiple = command().args([&input, &tail]).output().unwrap();
    let mut combined = reader.stdout.clone();
    combined.extend_from_slice(b"tail\n");
    assert!(multiple.status.success() && multiple.stdout == combined);

    let mut append = OpenOptions::new().append(true).open(&input).unwrap();
    append
        .write_all(b"bad,not emitted,\xff\nlater,too late\n")
        .unwrap();
    drop(append);
    let reader_error = command()
        .stdin(File::open(&input).unwrap())
        .output()
        .unwrap();
    let parallel_error = command().arg(&input).output().unwrap();
    assert_eq!(reader_error.status.code(), Some(2));
    assert_eq!(parallel_error.status.code(), Some(2));
    assert!(parallel_error.stdout == reader_error.stdout);
    assert!(parallel_error.stdout == reader.stdout);
    assert!(String::from_utf8_lossy(&parallel_error.stderr).contains("invalid utf-8"));
}
