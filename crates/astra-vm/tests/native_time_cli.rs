#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-native-time-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn build(&self, source: &str, image: &str, target: Option<&str>) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_astra"));
        command
            .current_dir(&self.0)
            .env("PATH", "")
            .args(["native", "main.mika", "-o", image]);
        if let Some(target) = target {
            command.args(["--target", target]);
        }
        command.output().unwrap()
    }
    fn run(&self, source: &str, image: &str) -> Output {
        let build = self.build(source, image, None);
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        run_bounded(&self.0.join(image))
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn run_bounded(path: &Path) -> Output {
    let mut child = Command::new(path)
        .env("PATH", "")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let out = child.wait_with_output().unwrap();
            panic!("native time timed out: {:?}", out);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

const CLOCKS: &str = r#"
import { now_secs, now_ms, now_nanos, mono_ms, mono_nanos, sleep_ms, sleep_nanos, sleep_secs } from @time
func main() {
    println(now_secs())
    println(now_ms())
    println(now_nanos())
    start = mono_nanos()
    ms_start = mono_ms()
    sleep_ms(70)
    sleep_nanos(10000000)
    sleep_secs(0)
    println(mono_nanos() - start)
    println(mono_ms() - ms_start)
}
"#;

#[test]
fn native_clocks_measure_wall_and_real_elapsed_time() {
    let project = Project::new();
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let output = project.run(CLOCKS, "clock.exe");
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!(output.status.success(), "{:?}", output);
    let numbers: Vec<i64> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| line.parse().unwrap())
        .collect();
    assert_eq!(numbers.len(), 5);
    for seconds in [numbers[0], numbers[1] / 1_000, numbers[2] / 1_000_000_000] {
        assert!(
            (before - 1..=after + 1).contains(&seconds),
            "{numbers:?} outside {before}..{after}"
        );
    }
    assert!(numbers[3] >= 79_000_000, "{numbers:?}");
    assert!(numbers[4] >= 79, "{numbers:?}");
}

const TYPED: &str = r#"
import { Duration, Instant, SystemTime, duration_from_nanos, duration_from_millis, duration_from_secs, duration_as_nanos, duration_as_millis, duration_as_secs, duration_add, duration_sub, instant_now, instant_elapsed, instant_duration_since, instant_add, system_time_now, system_time_since_epoch, system_time_duration_since, sleep_duration, iso8601, now_iso } from @time
func main() {
    a: Duration = Duration::from_millis(23)
    b: Duration = duration_from_nanos(7000000)
    sum = duration_add(a,b)
    diff = duration_sub(sum,b)
    println(diff.as_millis())
    secs = duration_from_secs(3)
    println(duration_as_secs(secs))
    println(duration_as_nanos(sum))
    started: Instant = Instant::now()
    later = instant_add(started,b)
    span = later.duration_since(started)
    println(duration_as_millis(span))
    sleep_duration(sum)
    elapsed = started.elapsed()
    println(duration_as_millis(elapsed) >= 29)
    t: SystemTime = SystemTime::now()
    since_epoch = t.since_epoch()
    println(duration_as_secs(since_epoch)>1700000000)
    end = SystemTime { unix_nanoseconds: t.unix_nanoseconds + 11 }
    wall = system_time_duration_since(end,t)
    println(duration_as_nanos(wall)>=0)
    println(iso8601(0))
    println(iso8601(-1))
    println(iso8601(951782400))
    println(iso8601(-62167219200))
    println(iso8601(253402300799))
    println(now_iso().byte_len())
}
"#;

#[test]
fn typed_duration_instant_and_utc_formatting_run_standalone() {
    let project = Project::new();
    let out = project.run(TYPED, "typed.exe");
    assert!(out.status.success(), "{:?}", out);
    let expected="23\n3\n30000000\n7\ntrue\ntrue\ntrue\n1970-01-01T00:00:00Z\n1969-12-31T23:59:59Z\n2000-02-29T00:00:00Z\n0000-01-01T00:00:00Z\n9999-12-31T23:59:59Z\n20\n";
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected
    );
}

#[test]
fn time_rejects_negative_overflow_and_pure_clock_calls() {
    let project = Project::new();
    for (idx,source) in [
        "import { sleep_ms } from @time\nfunc main() { sleep_ms(-1) }",
        "import { sleep_secs } from @time\nfunc main() { sleep_secs(9223372037) }",
        "import { duration_from_millis } from @time\nfunc main() { d = duration_from_millis(-1) }",
        "import { Duration, duration_as_nanos } from @time\nfunc main() { d = Duration { nanoseconds: -1 }; println(duration_as_nanos(d)) }",
        "import { duration_from_nanos, duration_sub } from @time\nfunc main() { a = duration_from_nanos(2); b = duration_from_nanos(3); d = duration_sub(a,b) }",
        "import { iso8601 } from @time\nfunc main() { println(iso8601(253402300800)) }",
    ].into_iter().enumerate() {
        let out=project.run(source,&format!("invalid-{idx}.exe"));
        assert_eq!(out.status.code(),Some(1),"{idx}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("astra: native time"),"{idx}: {out:?}");
    }
    let pure = project.build("import { now_secs } from @time\nfunc Pure<int> bad() { return now_secs() }\nfunc main() { println(bad()) }", "pure.exe", None);
    assert!(!pure.status.success(), "{pure:?}");
    assert!(
        String::from_utf8_lossy(&pure.stderr).contains("Pure"),
        "{pure:?}"
    );
}

#[test]
fn clocks_sleep_on_independent_workers() {
    let project = Project::new();
    let out = project.run(
        r#"
import { spawn_with, join } from @sync
import { mono_ms, sleep_ms } from @time
func int worker(ms: int) {
    start = mono_ms()
    sleep_ms(ms)
    return mono_ms() - start
}
func main() {
    a = spawn_with(45,worker)
    b = spawn_with(85,worker)
    println(join(a) >= 44)
    println(join(b) >= 84)
}
"#,
        "worker.exe",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\ntrue\n"
    );
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}
#[test]
fn only_used_clock_imports_appear_in_pe_and_elf_stays_freestanding() {
    let project = Project::new();
    let source = "import { now_secs } from @time\nfunc main() { println(now_secs()) }";
    let out = project.build(source, "wall.exe", Some("windows-x86_64"));
    assert!(out.status.success(), "{out:?}");
    let pe = fs::read(project.0.join("wall.exe")).unwrap();
    assert!(contains(&pe, b"GetSystemTimePreciseAsFileTime\0"));
    assert!(!contains(&pe, b"QueryPerformanceCounter\0"));
    assert!(!contains(&pe, b"Sleep\0"));
    let source = "import { mono_ms } from @time\nfunc main() { println(mono_ms()) }";
    let out = project.build(source, "mono.exe", Some("windows-x86_64"));
    assert!(out.status.success(), "{out:?}");
    let pe = fs::read(project.0.join("mono.exe")).unwrap();
    assert!(!contains(&pe, b"GetSystemTimePreciseAsFileTime\0"));
    assert!(contains(&pe, b"QueryPerformanceCounter\0"));
    assert!(contains(&pe, b"QueryPerformanceFrequency\0"));
    assert!(!contains(&pe, b"Sleep\0"));
    let out = project.build(CLOCKS, "clock.elf", Some("linux-x86_64"));
    assert!(out.status.success(), "{out:?}");
    let elf = fs::read(project.0.join("clock.elf")).unwrap();
    assert_eq!(&elf[..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes(elf[56..58].try_into().unwrap()), 2);
    assert!(!contains(&elf, b"libc.so"));
}
