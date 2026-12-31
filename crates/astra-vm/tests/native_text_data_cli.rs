#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-native-text-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("main.mika"), source).unwrap();
        Self(path)
    }
    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(args)
            .output()
            .unwrap()
    }
    fn native(&self) -> Output {
        let result = self.astra(&["native", "main.mika", "-o", "native.exe"]);
        assert!(result.status.success(), "{result:?}");
        let image = fs::read(self.0.join("native.exe")).unwrap();
        assert!(image.starts_with(if cfg!(windows) { b"MZ" } else { b"\x7fELF" }));
        Command::new(self.0.join("native.exe"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("main.mika"));
        let _ = fs::remove_file(self.0.join("native.exe"));
        let _ = fs::remove_file(self.0.join("cross.bin"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn stdout(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn standalone_native_matches_vm_for_same_named_imports() {
    let source = r#"
import { scalar_count, utf8_to_bytes, stable_unique_ints } from @text_data
func main() {
    text = "ç🙂é"
    count = scalar_count(text).unwrap()
    bytes = utf8_to_bytes(text).unwrap()
    println("{} {}", count, bytes.len())
    for index in 0..bytes.len() { println(bytes[index]) }
    mut raw: Vec<int> = [7, -2, 9, 7, -2, 1, 9, 7]
    unique = stable_unique_ints(raw).unwrap()
    for index in 0..unique.len() { println(unique[index]) }
    match scalar_count("") {
        Ok(length) => println("empty {}", length),
        Err(error) => println(error),
    }
}
"#;
    let project = Scratch::new(source);
    let expected = "4 9\n195\n167\n240\n159\n153\n130\n101\n204\n129\n7\n-2\n9\n1\nempty 0\n";
    assert_eq!(stdout(project.astra(&["run", "main.mika"])), expected);
    assert_eq!(stdout(project.native()), expected);
    let target = if cfg!(windows) {
        "linux-x86_64"
    } else {
        "windows-x86_64"
    };
    let cross = project.astra(&["native", "main.mika", "--target", target, "-o", "cross.bin"]);
    assert!(cross.status.success(), "{cross:?}");
    let bytes = fs::read(project.0.join("cross.bin")).unwrap();
    assert!(bytes.starts_with(if cfg!(windows) { b"\x7fELF" } else { b"MZ" }));
}

#[test]
fn standalone_native_preserves_errors_at_the_utf8_byte_cap() {
    let input = "é".repeat(32_769);
    let source = format!(
        r#"
import {{ scalar_count, utf8_to_bytes }} from @text_data
func main() {{
    text = "{input}"
    match scalar_count(text) {{
        Ok(_) => println("unexpected"),
        Err(error) => println(error),
    }}
    match utf8_to_bytes(text) {{
        Ok(_) => println("unexpected"),
        Err(error) => println(error),
    }}
}}
"#
    );
    let project = Scratch::new(&source);
    let expected = "text_data: text exceeds 65536 UTF-8 bytes\n".repeat(2);
    assert_eq!(stdout(project.astra(&["run", "main.mika"])), expected);
    assert_eq!(stdout(project.native()), expected);
}

#[test]
fn exact_byte_cap_succeeds_and_unwrap_error_never_runs_the_next_statement() {
    let text = "é".repeat(32_768);
    let source = format!(
        r#"
import {{ scalar_count, utf8_to_bytes }} from @text_data
func main() {{
    text = "{text}"
    n = scalar_count(text).unwrap()
    bytes = utf8_to_bytes(text).unwrap()
    println("{{}} {{}} {{}}", n, bytes.len(), bytes[65535])
}}
"#
    );
    let project = Scratch::new(&source);
    assert_eq!(stdout(project.native()), "32768 65536 169\n");
    let text = format!("{text}!");
    let source = format!(
        r#"
import {{ scalar_count }} from @text_data
func main() {{
    n = scalar_count("{text}").unwrap()
    println(n)
}}
"#
    );
    let out = Scratch::new(&source).native();
    assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("text_data: text exceeds 65536 UTF-8 bytes"),
        "{out:?}"
    );
}

#[test]
fn scalar_slice_materializes_unicode_utf8_and_has_a_real_error_arm() {
    let project = Scratch::new(
        r#"
import { scalar_slice, scalar_count, utf8_to_bytes } from @text_data
func main() {
    source = "Aé🙂éZ"
    picked = scalar_slice(source, 1, 5).unwrap()
    println(picked)
    nested = scalar_slice(&picked, 1, 2).unwrap()
    println(nested)
    bytes = utf8_to_bytes(&nested).unwrap()
    scalars = scalar_count(&nested).unwrap()
    println("{} {} {}", scalars, bytes.len(), bytes[0])
    match scalar_slice(&picked, -1, 1) {
        Ok(_) => println("unexpected"),
        Err(message) => println(message),
    }
    match scalar_slice(&picked, 5, 5) {
        Ok(_) => println("unexpected"),
        Err(message) => println(message),
    }
    end = scalar_slice(&picked, 4, 4).unwrap()
    println("empty {}", end.byte_len())
}
"#,
    );
    let expected = "é🙂é\n🙂\n1 4 240\ntext_data: scalar interval is out of range\ntext_data: scalar interval is out of range\nempty 0\n";
    assert_eq!(stdout(project.astra(&["run", "main.mika"])), expected);
    assert_eq!(stdout(project.native()), expected);
    #[cfg(feature = "jit")]
    assert_eq!(stdout(project.astra(&["jit", "main.mika"])), expected);
}

#[test]
fn unwrap_in_a_final_print_matches_the_vm() {
    let project = Scratch::new(
        r#"
import { scalar_slice } from @text_data
func main() {
    println("{}", scalar_slice("éx", 0, 1).unwrap())
}
"#,
    );
    assert_eq!(stdout(project.astra(&["run", "main.mika"])), "é\n");
    assert_eq!(stdout(project.native()), "é\n");
}

#[test]
fn native_utf8_decode_preserves_bytes_errors_offsets_and_precedence() {
    let project = Scratch::new(
        r#"
import { utf8_from_bytes, utf8_to_bytes, scalar_count } from @text_data
func decode_and_report(bytes: Vec<int>) {
    match utf8_from_bytes(bytes) {
        Ok(decoded) => {
            n = scalar_count(&decoded).unwrap()
            println("{} {}", n, decoded.byte_len())
        },
        Err(message) => println(message),
    }
}
func main() {
    valid: Vec<int> = [65, 0, 195, 169, 240, 159, 153, 130]
    text = utf8_from_bytes(valid).unwrap()
    copied = utf8_to_bytes(&text).unwrap()
    println("{} {} {} {}", copied.len(), copied[1], copied[2], copied[7])
    empty: Vec<int> = []
    decode_and_report(empty)
    truncated: Vec<int> = [65, 226, 130]
    decode_and_report(truncated)
    continuation: Vec<int> = [65, 130]
    decode_and_report(continuation)
    overlong_two: Vec<int> = [192, 175]
    decode_and_report(overlong_two)
    overlong_three: Vec<int> = [224, 128, 128]
    decode_and_report(overlong_three)
    surrogate: Vec<int> = [237, 160, 128]
    decode_and_report(surrogate)
    overlong_four: Vec<int> = [240, 143, 128, 128]
    decode_and_report(overlong_four)
    past_unicode: Vec<int> = [244, 144, 128, 128]
    decode_and_report(past_unicode)
    nonbyte: Vec<int> = [255, 256]
    decode_and_report(nonbyte)
    negative: Vec<int> = [65, -1]
    decode_and_report(negative)
    mut later: Vec<int> = []
    for i in 0..12345 { later.push(65) }
    later.push(240)
    later.push(159)
    decode_and_report(later)
    mut at_cap: Vec<int> = []
    for i in 0..65536 { at_cap.push(65) }
    decode_and_report(at_cap)
    mut too_large: Vec<int> = []
    for i in 0..65537 { too_large.push(-1) }
    decode_and_report(too_large)
}
"#,
    );
    let expected = concat!(
        "8 0 195 130\n0 0\n",
        "text_data: invalid UTF-8 at byte 1\n",
        "text_data: invalid UTF-8 at byte 1\n",
        "text_data: invalid UTF-8 at byte 0\n",
        "text_data: invalid UTF-8 at byte 0\n",
        "text_data: invalid UTF-8 at byte 0\n",
        "text_data: invalid UTF-8 at byte 0\n",
        "text_data: invalid UTF-8 at byte 0\n",
        "text_data: byte must be in 0..=255\n",
        "text_data: byte must be in 0..=255\n",
        "text_data: invalid UTF-8 at byte 12345\n",
        "65536 65536\n",
        "text_data: byte vector exceeds 65536 items\n",
    );
    assert_eq!(stdout(project.astra(&["run", "main.mika"])), expected);
    assert_eq!(stdout(project.native()), expected);
    #[cfg(feature = "jit")]
    assert_eq!(stdout(project.astra(&["jit", "main.mika"])), expected);
}

#[test]
fn native_decoder_consumes_only_integer_vectors_and_never_leaks_partial_text() {
    for (source, expected) in [
        (
            "import { utf8_from_bytes } from @text_data\nfunc main() { mut b: Vec<int> = [65]; t = utf8_from_bytes(b).unwrap(); println(b.len()); println(t) }",
            "moved",
        ),
        (
            "import { utf8_from_bytes } from @text_data\nfunc main() { mut b: Vec<bool> = [true]; t = utf8_from_bytes(b).unwrap(); println(t) }",
            "vector",
        ),
    ] {
        let project = Scratch::new(source);
        let result = project.astra(&["native", "main.mika", "-o", "native.exe"]);
        assert!(!result.status.success() && !project.0.join("native.exe").exists(), "{result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains(expected), "{result:?}");
    }
    let project = Scratch::new(
        r#"
import { utf8_from_bytes } from @text_data
func main() {
    mut bytes: Vec<int> = [65, 226, 130]
    text = utf8_from_bytes(bytes).unwrap()
    println(text)
}
"#,
    );
    let result = project.native();
    assert!(
        !result.status.success() && result.stdout.is_empty(),
        "{result:?}"
    );
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("text_data: invalid UTF-8 at byte 1"),
        "{result:?}"
    );
}

#[test]
fn native_string_results_carry_computed_err_payloads_and_reject_unsupported_imports() {
    let project = Scratch::new(
        "func Result<int,str> custom(text: str) { return Err(text) }\nfunc main() { match custom(\"no\") { Ok(n) => println(n), Err(e) => println(e) } }",
    );
    assert_eq!(stdout(project.native()), "no\n");
    for (source, diagnostic) in [
        (
            "import { not_a_text_data_operation } from @text_data\nfunc main() {}",
            "does not support",
        ),
        (
            "import { scalar_count } from @text_data\nfunc int scalar_count() { return 7 }",
            "cannot shadow",
        ),
        (
            "import { scalar_slice } from @text_data\nfunc main() { println(<native text unpack>(0)) }",
            "sintaxe",
        ),
    ] {
        let project = Scratch::new(source);
        let out = project.astra(&["native", "main.mika", "-o", "native.exe"]);
        assert!(!out.status.success() && !project.0.join("native.exe").exists());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(diagnostic),
            "{out:?}"
        );
    }
}
