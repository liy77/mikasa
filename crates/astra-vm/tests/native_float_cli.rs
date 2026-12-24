#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

// Exercise the real CLI with PATH emptied, and run the emitted executable
// directly. A conventional VM, Rust subprocess, or JIT cannot pass this test.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-native-float-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn build(&self, source: &str, image: &str, target: Option<&str>) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
        cmd.current_dir(&self.0)
            .env("PATH", self.0.join("empty"))
            .args(["native", "main.mika", "-o", image]);
        if let Some(target) = target {
            cmd.args(["--target", target]);
        }
        cmd.output().unwrap()
    }
    fn run(&self, source: &str) -> Output {
        let output = self.build(source, "example.exe", None);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut child = Command::new(self.0.join("example.exe"))
            .env("PATH", "")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if child.try_wait().unwrap().is_some() {
                return child.wait_with_output().unwrap();
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                let out = child.wait_with_output().unwrap();
                panic!("native float timed out: {:?}", out);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SOURCE: &str = r#"
func f64 arithmetic(a:f64, b:f64, c:f64) { return a + b * c }
func f32 plus(a:f32,b:f32) { return a + b }
func f32 literal() { 0.5 }
func main() {
    println(arithmetic(1.25,2.5,3.0))
    x:f32 = 16777216.0
    println(plus(x,1.0))
    println(16777216.0 + 1.0)
    mut f:f32 = literal()
    f += 0.25
    println(f)
    println((f as f64) * 8.0)
    println(2 as f32)
    println((-2.75) as int)
    println(3.5 % 2.0)
    println((-3.5) % 2.0)
    println(4.0.sqrt())
    println((-4.0).abs())
    println(2.0.recip())
    println((-1.2).floor())
    println((-1.2).ceil())
    println((-1.5).round())
    println((1.5).round())
    println((-1.9).trunc())
    println((-0.2).ceil())
    println(0.0 / 0.0)
    println(1.0 / 0.0)
    println(-1.0 / 0.0)
    println(-0.0)
    nan = 0.0 / 0.0
    println(nan == nan, nan != nan, nan < 1.0, nan <= 1.0, nan > 1.0, nan >= 1.0)
    println(nan.is_nan(), nan.is_finite(), nan.is_infinite())
    if nan < 1.0 { println("BAD") } else { println("unordered") }
    if nan != nan { println("not equal") }
    inf = 1.0 / 0.0
    println(inf.is_infinite(), inf.is_finite())
    println(nan as int, inf as int, (-inf) as int)
    println(-0.0 == 0.0)
    println((1.0 % 0.0).is_nan(), (inf % 2.0).is_nan())
    println(2.0 % inf)
}
"#;
const EXPECTED:&str="8.75\n16777216\n16777217\n0.75\n6\n2\n-2\n1.5\n-1.5\n2\n4\n0.5\n-2\n-1\n-2\n2\n-1\n-0\nNaN\ninf\n-inf\n-0\nfalse true false false false false\ntrue false false\nunordered\nnot equal\ntrue false\n0 9223372036854775807 -9223372036854775808\ntrue\ntrue true\n2\n";

#[test]
fn native_binary32_and_binary64_arithmetic_rounding_casts_and_nan() {
    let p = Project::new();
    let result = p.run(SOURCE);
    assert!(
        result.status.success(),
        "stdout={:?} stderr={:?}",
        result.stdout,
        result.stderr
    );
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).replace("\r\n", "\n"),
        EXPECTED
    );
    assert!(result.stderr.is_empty());
}

#[test]
fn exact_decimal_output_covers_full_exponent_range() {
    let p = Project::new();
    let result = p.run(
        r#"
func main() {
    println(0.1)
    println(0.1 as f32)
    println(5e-324)
    println(1.7976931348623157e308)
    println(dbg(-1.25))
}
"#,
    );
    assert!(result.status.success(), "{:?}", result.stderr);
    let text = String::from_utf8_lossy(&result.stdout);
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 5);
    for (line, expected) in
        lines
            .iter()
            .zip([0.1f64, 0.1f32 as f64, f64::from_bits(1), f64::MAX, -1.25])
    {
        assert_eq!(
            line.parse::<f64>().unwrap().to_bits(),
            expected.to_bits(),
            "{line}"
        );
    }
    assert_eq!(lines[0], format!("{:.55}", 0.1f64));
    assert!(lines[2].len() > 1000);
    assert_eq!(lines[3].len(), 309);
    assert!(String::from_utf8_lossy(&result.stderr).contains("float = -1.25"));
}

#[test]
fn both_image_formats_and_no_implicit_precision_conversion() {
    let p = Project::new();
    for (name, target) in [("f.elf", "linux-x86_64"), ("f.exe", "windows-x86_64")] {
        let result = p.build(SOURCE, name, Some(target));
        assert!(result.status.success(), "{:?}", result.stderr);
        let image = fs::read(p.0.join(name)).unwrap();
        let marker = if target.starts_with("linux") {
            b"\x7fELF".as_slice()
        } else {
            b"MZ".as_slice()
        };
        assert!(image.starts_with(marker));
        assert!(image.windows(4).any(|w| w == [0xf3, 0x0f, 0x58, 0xc1]));
        assert!(image.windows(4).any(|w| w == [0xf2, 0x0f, 0x58, 0xc1]));
    }
    for (index, source) in [
        "func main() { x:f32=3.0; y:f64=x; println(y) }",
        "func main() { x:f64=3.0; println(x & x) }",
        "func main() { x:f64=3.0; println(x as bool) }",
        "func main() { x:f32=1e100; println(x) }",
    ]
    .iter()
    .enumerate()
    {
        let result = p.build(source, &format!("bad{index}.exe"), None);
        assert!(!result.status.success(), "unexpected acceptance: {source}");
    }
}
