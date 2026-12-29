#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-native-decoder-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn image(&self, source: &str) -> Output {
        let path = self.0.join("program.mika");
        let exe = self.0.join("program.exe");
        fs::write(&path, source).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(["native", "program.mika", "-o", "program.exe"])
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        let image = fs::read(&exe).unwrap();
        assert!(image.starts_with(if cfg!(windows) { b"MZ" } else { b"\x7fELF" }));
        fs::remove_file(path).unwrap();
        Command::new(exe)
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("program.mika"));
        let _ = fs::remove_file(self.0.join("program.exe"));
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn an_aot_decoder_keeps_owned_text_after_reusing_vector_storage() {
    let output = Scratch::new().image(
        r#"
import { utf8_from_bytes } from @text_data
func main() {
    first: Vec<int> = [195, 169, 0, 231, 140, 171]
    second: Vec<int> = [65, 66, 67, 68, 69, 70]
    text = utf8_from_bytes(first).unwrap()
    other = utf8_from_bytes(second).unwrap()
    println(text)
    println(other)
    println("{} {}", text == "é\0猫", text.byte_len())
}
"#,
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, "é\0猫\nABCDEF\ntrue 6\n".as_bytes());
}

#[test]
fn an_aot_decoder_cannot_exceed_the_native_text_arena() {
    let output = Scratch::new().image(
        r#"
import { utf8_from_bytes } from @text_data
func main() {
    for i in 0..18 {
        mut bytes: Vec<int> = []
        for j in 0..65536 { bytes.push(65) }
        text = utf8_from_bytes(bytes).unwrap()
        if text.byte_len() != 65536 { println("invalid") }
    }
    println("not reached")
}
"#,
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(output.stderr, b"astra: native UTF-8 arena exceeds 1 MiB\n");
}

/// The Result inside a call that returns text used to hold back every later release of the caller:
/// a service that never ends stopped after 1 MiB.
#[test]
fn text_from_an_unwrapped_result_is_freed_in_the_loop_of_the_caller() {
    let output = Scratch::new().image(
        r#"
import { utf8_from_bytes } from @text_data
func str text_of(size: int) {
    mut bytes: Vec<int> = []
    for j in 0..size { bytes.push(65 + j % 26) }
    return utf8_from_bytes(bytes).unwrap()
}
func void keep(log: &mut Vec<int>, size: int) {
    before = "size " + "of"
    text = text_of(size)
    log.push(text.byte_len() + before.byte_len())
}
func main() {
    mut last = ""
    mut log: Vec<int> = []
    mut total = 0
    for i in 0..60 {
        head = "a" + "b"
        text = text_of(65536)
        if text.byte_len() != 65536 || head != "ab" { println("invalid") }
        keep(&mut log, 65536)
        total += log[i]
    }
    last = text_of(3) + text_of(4)
    println("{} {}", last, total)
}
"#,
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"ABCABCD 3932580\n");
}

#[test]
fn a_broken_contract_names_its_function() {
    let output = Scratch::new().image(
        r#"
func int third(values: &Vec<int>, k: int)
    requires { k >= 0 }
{
    return values[k] / 3
}
func main() {
    mut values: Vec<int> = [3, 6]
    println("{}", third(&values, 1))
    println("{}", third(&values, values.len() - 5))
}
"#,
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(output.stdout, b"2\n");
    assert_eq!(
        output.stderr,
        b"astra: a contract of `third` does not hold\n"
    );
}

/// A literal that starts with a variable had no type of its own, so it could not be returned.
#[test]
fn a_vector_literal_of_variables_can_be_returned() {
    let output = Scratch::new().image(
        r#"
func Vec<int> span(from: int, size: int) {
    mut out = [from, 0]
    out[1] = from + size
    return out
}
func Vec<int> grown(from: int, more: bool) {
    if more {
        mut out = [from, from]
        out.push(from)
        return out
    }
    pair = [from, 1]
    return pair
}
func main() {
    a = span(3, 4)
    b = grown(5, true)
    c = grown(6, false)
    println("{} {} {} {}", a[1], b.len(), c.len(), c[0])
}
"#,
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"7 3 2 6\n");
}

/// Dropped vectors serve the next ones: what they held must never show, whatever their size.
#[test]
fn reused_vector_storage_starts_empty() {
    let output = Scratch::new().image(
        r#"
func Vec<int> made(size: int, value: int) {
    mut out: Vec<int> = []
    for i in 0..size { out.push(value) }
    return out
}
func main() {
    mut bad = 0
    mut kept: Vec<int> = []
    for round in 0..3000 {
        big = made(round * 7 % 5000 + 1, round)
        small = made(3, 0 - round)
        mut grown = made(1, round)
        for i in 0..600 { grown.push(i) }
        if big.len() != round * 7 % 5000 + 1 || big[big.len() - 1] != round { bad += 1 }
        if small.len() != 3 || small[0] + small[2] != 0 - 2 * round { bad += 1 }
        if grown.len() != 601 || grown[0] != round || grown[600] != 599 { bad += 1 }
        if round % 100 == 0 { kept.push(small[1]) }
    }
    println("{} {} {}", bad, kept.len(), kept[29])
}
"#,
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"0 30 -2900\n");
}

#[test]
fn text_made_from_a_lent_vector_is_released_by_the_loop_that_calls_for_it() {
    // Each round makes 1000 bytes twice: 40 MB in all, in an arena of 1 MiB.
    let output = Scratch::new().image(
        r#"
import { utf8_from_bytes } from @text_data
func str as_text(v: &Vec<int>) {
    mut c: Vec<int> = []
    mut i = 0
    while i < v.len() {
        c.push(v[i])
        i = i + 1
    }
    return utf8_from_bytes(c).unwrap()
}
func int width(v: &Vec<int>) {
    mut c: Vec<int> = []
    mut i = 0
    while i < v.len() {
        c.push(v[i])
        i = i + 1
    }
    text = utf8_from_bytes(c).unwrap()
    return text.byte_len()
}
func main() {
    mut v: Vec<int> = []
    mut i = 0
    while i < 1000 {
        v.push(97)
        i = i + 1
    }
    mut n = 0
    mut round = 0
    while round < 20000 {
        text = as_text(&v)
        n = n + text.byte_len() + width(&v)
        round = round + 1
    }
    println("{}", n)
}
"#,
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"40000000\n");
}
