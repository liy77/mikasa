//! Classic `@std` and the value forms of the VM, run as standalone images.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "astra-values-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        Self(home)
    }

    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    fn build(&self, source: &str) -> Output {
        let _ = fs::remove_file(self.0.join("app.exe"));
        self.put("main.mika", source);
        self.astra(&["native", "main.mika", "-o", "app.exe"])
    }

    fn run(&self, source: &str) -> String {
        let built = self.build(source);
        assert!(
            built.status.success(),
            "{}\n{source}",
            String::from_utf8_lossy(&built.stderr)
        );
        stdout(
            Command::new(self.0.join("app.exe"))
                .current_dir(&self.0)
                .output()
                .unwrap(),
        )
    }

    fn vm(&self, source: &str) -> String {
        self.put("main.mika", source);
        stdout(self.astra(&["run", "main.mika"]))
    }

    /// Standard output and status of the image fed with `input`.
    fn fed(&self, source: &str, input: &str, native: bool) -> (Option<i32>, String) {
        let mut command = if native {
            let built = self.build(source);
            assert!(
                built.status.success(),
                "{}\n{source}",
                String::from_utf8_lossy(&built.stderr)
            );
            Command::new(self.0.join("app.exe"))
        } else {
            self.put("main.mika", source);
            let mut command = Command::new(env!("CARGO_BIN_EXE_astra"));
            command.args(["run", "main.mika"]);
            command
        };
        let mut child = command
            .current_dir(&self.0)
            .env("MIKASA_VALUES_TEST", "present")
            .env_remove("MIKASA_VALUES_ABSENT")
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
        let out = child.wait_with_output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        )
    }

    fn same(&self, source: &str) -> String {
        let native = self.run(source);
        assert_eq!(native, self.vm(source), "{source}");
        native
    }

    /// The same program, sure to take the broader lowering of values.
    fn broad(&self, source: &str) -> String {
        let source = source.replacen(
            "func main() {",
            "func main() {\n println([0].reduce(0, |zz_a, zz_b| zz_a + zz_b))",
            1,
        );
        self.same(&source).strip_prefix("0\n").unwrap().to_owned()
    }

    fn refused(&self, source: &str) -> String {
        let built = self.build(source);
        assert!(!built.status.success(), "accepted:\n{source}");
        String::from_utf8_lossy(&built.stderr).into_owned()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}

#[test]
fn std_files_and_text() {
    let p = Project::new();
    fs::create_dir(p.0.join("box")).unwrap();
    let out = p.same(
        r#"import { write_file, append_file, read_file, exists, is_file, is_dir, list_dir, to_int, to_float, split_once, strip_prefix, strip_suffix, split_words } from @std
func main() {
    write_file("box/a.txt", "hi")
    append_file("box/a.txt", "!")
    println(read_file("box/a.txt"))
    println(exists("box/a.txt"))
    println(is_file("box/a.txt"))
    println(is_dir("box/a.txt"))
    println(is_dir("box"))
    println(exists("box/none"))
    println(list_dir("box"))
    println(to_int("8").unwrap_or(0))
    println(to_int("x").is_none())
    println(to_float("1.5").unwrap())
    println(to_float("x").is_none())
    match split_once("k=v=w", "=") {
        Some((k, v)) => { println(k + "|" + v) },
        None => { println("no") },
    }
    println(split_once("kv", "=").is_none())
    println(strip_prefix("abc", "a").unwrap())
    println(strip_suffix("abc", "x").unwrap_or("none"))
    println(split_words(" a  b "))
}
"#,
    );
    assert!(
        out.starts_with("hi!\ntrue\ntrue\nfalse\ntrue\nfalse\n"),
        "{out}"
    );
    assert!(out.contains("k|v=w\n"), "{out}");
    assert_eq!(
        p.run("import * from @std\nfunc main() { println(is_dir(\"box\"))\n println(env(\"MIKASA_VALUES_ABSENT\") == \"\") }"),
        "true\ntrue\n"
    );
    assert_eq!(
        p.run("import * from @std\nfunc str trim(s: str) { return s + \"!\" }\nfunc main() { println(trim(\"a\")) }"),
        "a!\n"
    );
}

#[test]
fn std_system_and_processes() {
    let p = Project::new();
    let (tool, shell, args) = if cfg!(windows) {
        ("cmd", "cmd", r#"["/C", "echo hello"]"#)
    } else {
        ("sh", "sh", r#"["-c", "echo hello"]"#)
    };
    let source = format!(
        r#"import {{ env, now_ms, sleep_ms, rand_int, which, run, exit, panic_if, proc_spawn, proc_try_stdout, proc_try_stderr, proc_alive, proc_kill }} from @std
func main() {{
    println(env("MIKASA_VALUES_TEST"))
    println(env("MIKASA_VALUES_ABSENT") == "")
    start = now_ms()
    sleep_ms(5)
    println(start > 0 && now_ms() >= start)
    r = rand_int(3, 6)
    println(r >= 3 && r < 6)
    println(which("{tool}").len() > 0)
    println(which("no-such-tool-anywhere") == "")
    println(run("echo hi").trim())
    h = proc_spawn("{shell}", {args}, "")
    mut line = ""
    mut tries = 0
    while line == "" && tries < 500 {{
        line = proc_try_stdout(h)
        sleep_ms(10)
        tries += 1
    }}
    println(line)
    while proc_alive(h) && tries < 1000 {{
        sleep_ms(10)
        tries += 1
    }}
    println(proc_try_stderr(h) == "")
    println(proc_alive(h))
    println(proc_kill(h))
    panic_if(false, "never")
    exit(3)
}}
"#
    );
    let native = p.fed(&source, "", true);
    assert_eq!(native, p.fed(&source, "", false));
    assert_eq!(native.0, Some(3));
    assert!(native.1.contains("hi\nhello\n"), "{}", native.1);

    let (shell, args) = if cfg!(windows) {
        ("findstr", r#"["x"]"#)
    } else {
        ("cat", "[]")
    };
    let echo = format!(
        "import {{ proc_spawn, proc_write_line, proc_kill, proc_alive }} from @std\nfunc main() {{\n h = proc_spawn(\"{shell}\", {args}, \"\")\n println(proc_write_line(h, \"xyz\"))\n println(proc_alive(h))\n proc_kill(h)\n println(proc_alive(h))\n}}"
    );
    assert_eq!(p.run(&echo), "true\ntrue\nfalse\n");

    let built = p.build("import { args } from @std\nfunc main() { println(args()) }");
    assert!(built.status.success(), "{built:?}");
    let out = Command::new(p.0.join("app.exe"))
        .args(["one", "two words"])
        .output()
        .unwrap();
    assert_eq!(stdout(out), "[one, two words]\n");

    for (call, message) in [
        ("die(\"bye\")", "bye"),
        ("panic_if(true, \"stop\")", "stop"),
        ("println(read_file(\"missing.txt\"))", "missing.txt"),
    ] {
        let built = p.build(&format!(
            "import {{ die, panic_if, read_file }} from @std\nfunc main() {{ {call} }}"
        ));
        assert!(built.status.success(), "{built:?}");
        let out = Command::new(p.0.join("app.exe"))
            .current_dir(&p.0)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(message),
            "{out:?}"
        );
    }
}

#[test]
fn std_input() {
    let p = Project::new();
    let source = r#"import { input, readln, read_int, read_float } from @std
func main() {
    println("[" + input("? ") + "]")
    println("[" + readln() + "]")
    println(read_int("> "))
    println(read_float("> "))
}
"#;
    let input = " a b  \r\nc\nx\n42\n4.5\n";
    let native = p.fed(source, input, true);
    assert_eq!(native, p.fed(source, input, false));
    assert!(native.1.contains("42"), "{}", native.1);
    let raw = "func main() {\n mut s = \"\"\n n = std::io::stdin().read_line(&mut s).unwrap()\n println(n)\n println(s.trim())\n}";
    let native = p.fed(raw, "hey\n", true);
    assert_eq!(native, p.fed(raw, "hey\n", false));
    assert_eq!(native.1, "4\nhey\n");
}

#[test]
fn rust_style_std_paths() {
    let p = Project::new();
    let source = r#"func main() {
    std::fs::write("a.txt", "hey").unwrap()
    println(std::fs::read_to_string("a.txt").unwrap())
    println(std::fs::read_to_string("nope").is_err())
    println(std::env::var("MIKASA_VALUES_TEST").unwrap_or("d"))
    println(std::env::var("MIKASA_VALUES_ABSENT").unwrap_or("d"))
    println(std::env::args().len() > 0)
    p = std::path::Path::new(".")
    println(p.is_dir())
    println(p.is_file())
    std::thread::sleep(std::time::Duration::from_millis(2))
    t = std::time::SystemTime::now()
    println(t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() > 1000)
    println(t.elapsed().unwrap().as_millis() >= 0)
    std::io::Write::flush(&mut std::io::stdout()).unwrap()
    std::process::exit(4)
}
"#;
    let native = p.fed(source, "", true);
    assert_eq!(native, p.fed(source, "", false));
    assert_eq!(native.0, Some(4));
}

#[test]
fn vector_methods_and_adapters() {
    let p = Project::new();
    let out = p.same(
        r#"func int inc(n: int) { return n + 1 }
func main() {
    xs = [3, 1, 2]
    println(xs.sum())
    println(xs.sorted())
    println(xs.rev())
    println(xs.skip(1))
    println(xs.take(2))
    println(xs[1..3])
    println(xs.count())
    println(xs.clone().iter().sum())
    println(xs.first().unwrap() + xs.last().unwrap())
    println(xs.join(","))
    println(xs.map(|x| x * 2))
    println(xs.map(|x| inc(x)))
    println(xs.map(|x| { y = x + 1
        y * 2 }))
    println(xs.map(|x| { if x > 1 { return 0 }
        return 1 }))
    println(xs.map(|x| { y = x.to_string()
        if x > 1 { return y }
        return y + "!" }))
    println(xs.filter(|x| x > 1).map(|x| x.to_string()).join("-"))
    xs.for_each(|x| println(x))
    println(xs.any(|x| x > 2))
    println(xs.all(|x| x > 2))
    println(xs.find(|x| x < 3).unwrap())
    println(xs.reduce(0, |a, x| a + x))
    mut ys = [1, 2, 3]
    println(ys.pop())
    println(ys.pop().unwrap_or(0))
    ys.pop()
    println(ys.pop().is_none())
    mut it = [1, 2].into_iter()
    while let Some(v) = it.next() { println(v) }
    mut later = []
    later.push("a")
    println(later)
}
"#,
    );
    assert!(out.starts_with("6\n[1, 2, 3]\n[2, 1, 3]\n"), "{out}");
    assert_eq!(
        p.run("func int inc(n: int) { return n + 1 }\nfunc main() { println([1, 2].map(inc)) }"),
        "[2, 3]\n"
    );
    p.same(
        r#"func main() {
    mut fs = [2.5, 1.5]
    fs.push(3.0)
    println(fs.sum())
    println(fs.sorted().join(","))
    println(fs.pop().unwrap())
    fs[0] = 0.5
    println(fs == [0.5, 1.5])
    mut bs = [true, false]
    println(bs.sorted())
    println(bs.rev())
    println(bs.pop().unwrap())
    println(bs)
    mut ss = ["b", "a"]
    println(ss.sorted())
    println(ss.pop().unwrap())
    ss.push("c")
    ss = ss.rev()
    println(ss)
    println([(2, "b"), (1, "a")].sorted())
    mut mp: Vec<(int, int)> = []
    println(mp.map_put(1, 5))
    println(mp.map_get_or(1, 0))
    println(mp.map_has(2))
}
"#,
    );
}

#[test]
fn scalar_and_text_methods() {
    let p = Project::new();
    p.broad(
        r#"func main() {
    println((-3).abs())
    println(3.to_float())
    println((-2.5).abs())
    println(1.5.to_string())
    println("v=${1.5}")
    println((2.0).sqrt().round())
    println((1.0).is_nan())
    s = "Hello, World"
    println(s.to_uppercase())
    println(s.replace("World", "W"))
    println(s.find("W"))
    println(s.char_at(1))
    println(s.slice(7))
    println(s.chars().len())
    println("é".len())
    println("12".parse().unwrap())
    println("x".parse().is_err())
    println("1.5".parse().unwrap())
    r: Result<float, str> = "2.5".parse()
    println(r.unwrap())
    println("a", 1, [2])
    println("{} and {}", 1, Some(2).unwrap())
}
"#,
    );
}

#[test]
fn options_results_and_patterns() {
    let p = Project::new();
    p.same(
        r#"func Option<int> f(n: int) {
    if n > 0 { return Some(n) }
    return None
}
func Result<int, str> g(n: int) {
    if n > 0 { return Ok(n) }
    return Err("bad " + n.to_string())
}
func Result<int, str> twice(n: int) {
    v = g(n)?
    return Ok(v * 2)
}
func int pick(n: int) {
    match f(n) { Some(v) => { return v }, None => { return 7 } }
}
func main() {
    match f(1) { Some(v) => println(v), None => println(0) }
    println(match f(0) { Some(v) => v, _ => 9 })
    if let Some(v) = f(0) { println(v) } else { println(8) }
    println(pick(0))
    mut i = 2
    while let Some(v) = f(i) { println(v)
        i -= 1 }
    println(f(0) ?? 5)
    println(f(1))
    println(f(1) == Some(1))
    println(f(2).map(|x| x + 1).unwrap())
    println(f(2).and_then(|x| f(x - 1)).unwrap())
    println(f(0).unwrap_or_else(|| 9))
    mut m: Option<int> = None
    m = Some(3)
    println(m.unwrap())
    println(g(1).expect("m"))
    println(g(0))
    println(g(0).unwrap_or(3))
    println(g(1).ok().unwrap())
    println(g(0).unwrap_or_else(|e| e.len()))
    println(twice(2))
    println(twice(4).map(|v| v.to_string()).unwrap().byte_len())
    println(f(3).unwrap().abs())
    println(twice(0).is_err())
    println(Ok(4).unwrap())
    println(match 5 { 1 | 2 => "a", 4..=9 => "b", _ => "c" })
    println(match (1, 2) { (1, b) => b, _ => 0 })
    println(match 5 { k if k > 3 => k, _ => 0 })
    println(match Some(2) { Some(1) | Some(2) => "y", _ => "n" })
    x: Option<Option<int>> = Some(Some(2))
    println(x.unwrap().unwrap())
    println(f(1).is_some() && f(2).unwrap() == 2)
    guard let Some(v) = f(2) else { return }
    println(v)
}
"#,
    );
}

#[test]
fn tuples_enums_and_records() {
    let p = Project::new();
    p.same(
        r#"enum Color { Red, Green(int), Blue(int, str) }
struct P { x: int, y: str }
struct Q { o: Option<int>, t: (int, str) }
struct One { x: int }
func (int, str) pair() { return (1, "z") }
func main() {
    (a, b) = pair()
    println(a)
    println(b)
    t = (1, (2, 3))
    println(t.1.0)
    println(t)
    c = Color::Blue(2, "z")
    match c {
        Color::Red => println(0),
        Color::Green(n) if n > 1 => println(n),
        Color::Green(_) => println(1),
        Color::Blue(n, s) => println(s + n.to_string()),
    }
    println(c)
    println(c == Color::Green(1))
    for c in [Color::Red, Color::Green(3)] {
        match c { Color::Green(n) => println(n), _ => println(0) }
    }
    mut ps = [P { x: 1, y: "a" }, P { x: 2, y: "b" }]
    ps.push(P { x: 3, y: "c" })
    ps[0] = P { x: 9, y: "q" }
    println(ps.first().unwrap().x)
    println(ps.pop().unwrap().y)
    println(ps.rev()[0].x)
    println(ps == ps.clone())
    println(ps.map(|p| p.x).sum())
    println(ps[1].x)
    println([One { x: 5 }][0])
    mut q = Q { o: Some(3), t: (1, "a") }
    println(q.o.unwrap() + q.t.0)
    q.o = None
    println(q.o.is_none())
    println(Some(P { x: 4, y: "a" })?.x ?? 0)
}
"#,
    );
}

#[test]
fn vectors_inside_values() {
    let p = Project::new();
    p.same(
        r#"struct Bag { items: Vec<int>, n: int }
func Result<Vec<int>, str> f(n: int) {
    if n > 0 { return Ok([n, -5, 9223372036854775807, 0 - 9223372036854775807 - 1]) }
    return Err("bad")
}
func main() {
    println(f(2).unwrap())
    println(f(0).unwrap_or([7]))
    println(f(1) == f(1))
    println(f(1).map(|v| v.len()).unwrap())
    println(Some(["a", "b"]))
    println([[true], [false, true]])
    mut g = [[1, 2], [3]]
    g.push([4])
    g[0][0] = 5
    g[2].push(6)
    println(g)
    println(g.map(|r| r.rev()))
    mut b = Bag { items: [1], n: 0 }
    b.items.push(2)
    b.items[0] = 7
    println(b.items.pop().unwrap())
    println(b == Bag { items: [7], n: 0 })
    (xs, s) = ([1, 2], "a")
    println(xs)
}
"#,
    );
}

#[test]
fn methods_traits_and_inference() {
    let p = Project::new();
    assert_eq!(
        p.same(
            r#"trait Hi { func int hi(&self); }
struct A { n: int }
impl Hi for A { func int hi(&self) { return self.n } }
struct C { n: int }
impl C {
    func Option<int> bump(&mut self) { self.n += 1
        return Some(self.n) }
}
class Bag {
    items: Vec<int>
    Bag() { self.items = [] }
    void add(n: int) { self.items.push(n) }
    void twice(n: int) { self.add(n)
        self.add(n) }
    int total() { return self.items.sum() }
}
func guess(n, s) { return s + [n, 1].sum().to_string() }
func fact(n) { if n <= 1 { return 1 }
    return n * fact(n - 1) }
func int total(v: &Vec<int>) { return v.sum() }
func void grow(v: &mut Vec<int>) { more(v)
    println(v.pop().unwrap()) }
func void more(v: &mut Vec<int>) { v.push(9) }
func main() {
    println(A { n: 2 }.hi())
    mut c = C { n: 0 }
    println(c.bump().unwrap())
    println(c.n)
    mut b = Bag::new()
    b.twice(3)
    println(b.total())
    println(guess(2, "a"))
    println(fact(5))
    mut v = [1, 2]
    grow(&mut v)
    println(total(&v))
}
"#
        ),
        "2\n1\n1\n6\na3\n120\n9\n3\n"
    );
    p.broad(include_str!("../../../examples/mikasa/inheritance.mika"));
    p.broad(include_str!("../../../examples/mikasa/data_values.mika"));
}

#[test]
fn refusals_stay_refusals() {
    let p = Project::new();
    let broad = |body: &str| format!("func main() {{\n println([1].sum())\n {body}\n}}");
    p.refused(&broad("n: int = \"a\""));
    p.refused(&broad("mut v = [\"a\"]\n v.push(3)"));
    p.refused(&broad("a = 1\n a = 2"));
    let moved = p.refused("func int take(v: Vec<int>) { return v.len() }\nfunc main() { v = [1]\n println(take(v))\n println(v.len()) }");
    assert!(moved.contains("moved"), "{moved}");
    p.same("func main() {\n xs = [3, 1]\n for x in xs { println(x) }\n println(xs.len())\n}");
    p.refused(&broad("println([1].no_such_method())"));
    p.refused(&broad("println(no_such_function())"));
    p.refused("import { is_dir } from @std\n#[needs(io)]\nfunc main() { println(is_dir(\".\")) }");
    p.refused("import { env } from @std\nfunc Pure<str> f() { return env(\"A\") }\nfunc main() { println(f())\n println([1].sum()) }");
    p.refused("func int __mkv_x() { return [1].sum() }\nfunc main() { println(__mkv_x()) }");
    let built = p.build(&broad("o: Option<int> = None\n println(o.unwrap())"));
    assert!(built.status.success(), "{built:?}");
    let out = Command::new(p.0.join("app.exe")).output().unwrap();
    assert!(!out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("unwrap"));
}
