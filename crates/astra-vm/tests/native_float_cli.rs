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

// The x87 transcendental instructions are approximate, so compare to host
// references with explicit absolute/relative tolerances rather than claiming
// bit-for-bit libm equivalence. Include every trig quadrant and negative zero.
const TRANSCENDENTALS: &str = r#"
func angles(x:f64) { println(x.sin(),x.cos(),x.atan()) }
func logs(x:f64) { println(x.log2(),x.ln(),x.log10()) }
func powers(x:f64) { println(x.exp2(),x.exp()) }
func angles32(x:f32) { println(x.sin(),x.cos(),x.atan()) }
func math32(x:f32) { println(x.log2(),x.ln(),x.log10(),x.exp2(),x.exp()) }
func main() {
    angles(0.0)
    angles(-0.0)
    angles(0.7)
    angles(1.7)
    angles(3.2)
    angles(4.9)
    angles(6.2)
    angles(-100.0)
    angles(65536.0)
    angles(-65536.0)
    logs(0.001)
    logs(1.0)
    logs(2.0)
    logs(100000.0)
    powers(-20.0)
    powers(-1.5)
    powers(0.0)
    powers(1.5)
    powers(20.0)
    angles32(0.7)
    angles32(-3.2)
    math32(1.5)
    nan = 0.0 / 0.0
    inf = 1.0 / 0.0
    println(nan.sin().is_nan(), inf.cos().is_nan())
    println((-1.0).ln().is_nan(), 0.0.log2(), inf.log10())
    println(inf.exp2(), (-inf).exp(), (1024.0).exp2().is_infinite())
    println((-1075.0).exp2(), (2049.0).exp().is_infinite(), (-2049.0).exp())
    println(inf.atan(), (-inf).atan())
    println((-0.0).sin(), (-0.0).atan(), (-0.0).cos())
    z:f32 = 0.0
    println(z.exp(), z.log2())
    println((90.0 as f32).exp().is_infinite(), ((-200.0) as f32).exp2())
}
"#;

#[test]
fn native_transcendentals_match_reference_and_special_cases() {
    let project = Project::new();
    let result = project.run(TRANSCENDENTALS);
    assert!(result.status.success(), "{:?}", result.stderr);
    let output = String::from_utf8_lossy(&result.stdout);
    let mut rows = output.lines();
    let mut check = |values: &[f64], abs: f64, rel: f64| {
        let line = rows.next().unwrap();
        let actual: Vec<f64> = line
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        assert_eq!(actual.len(), values.len(), "{line}");
        for (&got, &want) in actual.iter().zip(values) {
            assert!(
                (got - want).abs() <= abs.max(want.abs() * rel),
                "{got} != {want}"
            );
        }
    };
    for x in [
        0.0f64, -0.0, 0.7, 1.7, 3.2, 4.9, 6.2, -100.0, 65536.0, -65536.0,
    ] {
        check(&[x.sin(), x.cos(), x.atan()], 2e-14, 2e-15);
    }
    for x in [0.001f64, 1.0, 2.0, 100000.0] {
        check(&[x.log2(), x.ln(), x.log10()], 2e-15, 2e-15);
    }
    for x in [-20.0f64, -1.5, 0.0, 1.5, 20.0] {
        check(&[x.exp2(), x.exp()], 0.0, 3e-15);
    }
    for expected in [
        vec![0.7f32.sin(), 0.7f32.cos(), 0.7f32.atan()],
        vec![(-3.2f32).sin(), (-3.2f32).cos(), (-3.2f32).atan()],
        vec![
            1.5f32.log2(),
            1.5f32.ln(),
            1.5f32.log10(),
            1.5f32.exp2(),
            1.5f32.exp(),
        ],
    ] {
        let row = rows.next().unwrap();
        let actual = row
            .split_whitespace()
            .map(|n| n.parse::<f64>().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(actual.len(), expected.len());
        for (got, want) in actual.into_iter().zip(expected) {
            assert_eq!(
                got,
                (got as f32) as f64,
                "transcendental did not round to binary32"
            );
            assert!((got - want as f64).abs() <= 2e-7f64.max((want as f64).abs() * 2e-7));
        }
    }
    assert_eq!(rows.next(), Some("true true"));
    assert_eq!(rows.next(), Some("true -inf inf"));
    assert_eq!(rows.next(), Some("inf 0 true"));
    assert_eq!(rows.next(), Some("0 true 0"));
    let row = rows
        .next()
        .unwrap()
        .split_whitespace()
        .map(|n| n.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    assert!((row[0] - std::f64::consts::FRAC_PI_2).abs() <= 1e-15);
    assert!((row[1] + std::f64::consts::FRAC_PI_2).abs() <= 1e-15);
    assert_eq!(rows.next(), Some("-0 -0 1"));
    assert_eq!(rows.next(), Some("1 -inf"));
    assert_eq!(rows.next(), Some("true 0"));
    assert_eq!(rows.next(), None);
}

#[test]
fn native_trig_rejects_values_outside_supported_phase_range() {
    for x in ["65537.0.cos()", "(-1e308).sin()"] {
        let project = Project::new();
        let result = project.run(&format!("func main() {{ println({x}) }}"));
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr)
            .contains("supports finite angles up to 65536 radians"));
    }
}
