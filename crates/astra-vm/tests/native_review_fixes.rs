//! Evaluation order, contracts and library boundaries found wrong in review.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "astra-review-{}-{}",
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

    fn run_with(&self, source: &str) -> Output {
        let built = self.build(source);
        assert!(
            built.status.success(),
            "{}\n{source}",
            String::from_utf8_lossy(&built.stderr)
        );
        Command::new(self.0.join("app.exe"))
            .current_dir(&self.0)
            .output()
            .unwrap()
    }

    fn run(&self, source: &str) -> String {
        stdout(self.run_with(source))
    }

    fn vm(&self, source: &str) -> String {
        self.put("main.mika", source);
        stdout(self.astra(&["run", "main.mika"]))
    }

    fn same(&self, source: &str, expected: &str) {
        assert_eq!(self.run(source), expected, "{source}");
        assert_eq!(self.vm(source), expected, "{source}");
    }

    fn refused(&self, source: &str) -> String {
        let built = self.build(source);
        assert!(!built.status.success(), "accepted:\n{source}");
        String::from_utf8_lossy(&built.stderr).into_owned()
    }

    fn traps(&self, source: &str, message: &str) {
        let out = self.run_with(source);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && stderr.contains(message), "{out:?}");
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

const RECORD: &str = r#"struct C { n: int }
func int bump(c: &mut C) {
    c.n += 1
    return c.n
}
func void inc(c: &mut C) { c.n += 1 }
"#;

fn with_record(rest: &str) -> String {
    format!("{RECORD}{rest}")
}

#[test]
fn written_back_records_keep_deferred_and_returned_effects() {
    let p = Project::new();
    p.same(
        &with_record(
            r#"func void later(c: &mut C) {
    defer { c.n = 50 }
    c.n = 2
}
func int valued(c: &mut C) {
    defer { c.n = 70 }
    c.n = 3
    return c.n + 1
}
func void forward(c: &mut C) { return inc(&mut c) }
func main() {
    mut c = C { n: 1 }
    later(&mut c)
    println(c.n)
    println(valued(&mut c))
    println(c.n)
    forward(&mut c)
    println(c.n)
}
"#,
        ),
        "50\n4\n70\n71\n",
    );
}

#[test]
fn operands_run_before_a_later_mutating_call() {
    let p = Project::new();
    p.same(
        &with_record(
            r#"func int first(a: int, b: int, c: &mut C) { return a }
func int get(a: C, b: int) { return a.n }
func str text() {
    println("receiver")
    return "abc"
}
func main() {
    mut c = C { n: 1 }
    println(first(c.n, bump(&mut c), &mut c))
    println(get(C { n: c.n }, bump(&mut c)))
    c.n += bump(&mut c)
    println(c.n)
    println(text().byte_at(bump(&mut c) - 9))
}
"#,
        ),
        "1\n2\n8\nreceiver\n97\n",
    );
}

#[test]
fn record_calls_keep_their_place() {
    let p = Project::new();
    p.same(
        r#"static mut G: int = 0
struct C { n: int }
func C next() {
    G += 1
    return C { n: G }
}
func main() {
    v = [0, 1, 2, 3, 4, 5]
    mut i = 0
    while v[next().n] < 3 && i < 5 { i += 1 }
    println(i)
    println(false && v[next().n] > 0)
    println(true || v[next().n] > 0)
    println("${G} ${next().n}")
}
"#,
        "2\nfalse\ntrue\n3 4\n",
    );
}

#[test]
fn result_values_keep_arms_order_and_privacy() {
    let p = Project::new();
    p.same(
        r#"static mut G: int = 0
func int bump() {
    G += 1
    return G
}
func int val(r: Result<int, int>) {
    return match r { Ok(v) => v, Err(e) => e }
}
func int pair(r: Result<int, int>, b: int) { return val(r) * 10 + b }
func int pick(r: Result<int, int>) {
    x = match r {
        Ok(v) => { if v > 0 { 10 } else { 20 } },
        Err(e) => 5,
    }
    return x
}
func main() {
    println(pick(Ok(2)))
    println(pick(Ok(0)))
    println(pair(Ok(bump()), val(Ok(bump()))))
}
"#,
        "10\n20\n12\n",
    );
    p.refused(
        "func int peek(r: Result<int, int>) { return r[1] }\nfunc main() { println(peek(Err(7))) }",
    );
    p.refused(
        "func int peek(r: Result<int, int>) { return r.len() }\nfunc main() { println(peek(Err(7))) }",
    );
    let out = p.run(
        r#"func int say(n: int) {
    println(n)
    return n
}
func Result<int, int> fail() { return Err(say(9)) }
func int val(r: Result<int, int>) {
    return match r { Ok(v) => v, Err(e) => e }
}
func Result<int, int> g() {
    x = say(1) + val(Ok(fail()?))
    return Ok(x)
}
func main() { println(val(g())) }
"#,
    );
    assert_eq!(out, "1\n9\n9\n");
}

#[test]
fn ensures_holds_on_every_exit() {
    let p = Project::new();
    for source in [
        "func void g(c: int) ensures { c > 10 } {\n    for i in 0..2 { println(i) }\n}\nfunc main() { g(1) }",
        "func void g(c: int) ensures { c > 10 } {\n    mut x = 1\n    x = 2\n}\nfunc main() { g(1) }",
        "func void g(c: int) ensures { c > 10 } {\n    if c == 1 { return }\n}\nfunc main() { g(2) }",
        "struct C { n: int }\nfunc void g(c: &mut C) ensures { c.n > 10 } {\n    for i in 0..2 { c.n += 1 }\n}\nfunc main() {\n    mut c = C { n: 1 }\n    g(&mut c)\n}",
        "func Result<int, int> mk() { return Ok(1) }\nfunc int g() ensures { result > 10 } {\n    match mk() {\n        Ok(v) => { return v },\n        Err(e) => { return 20 },\n    }\n    return 30\n}\nfunc main() { println(g()) }",
    ] {
        p.traps(source, "does not hold");
    }
    p.same(
        "func void g(c: int) ensures { c > 10 } {\n    if c > 20 { return }\n    println(c)\n}\nfunc main() {\n    g(11)\n    g(30)\n}",
        "11\n",
    );
}

#[test]
fn invariants_hold_everywhere() {
    let p = Project::new();
    let with = |rest: &str| format!("struct I {{ q: int, invariant {{ q >= 0 }} }}\n{rest}\n");
    for rest in [
        "func void f(i: &mut I) { i.q = -5 }\nfunc main() {\n    mut i = I { q: 1 }\n    f(&mut i)\n}",
        "func I f() { return I { q: -5 } }\nfunc main() { println(f().q) }",
        "func I f() { I { q: -5 } }\nfunc main() { println(f().q) }",
        "func I f() { return I::new(-5) }\nfunc main() { println(f().q) }",
        "func main() {\n    i = I { q: 1 }\n    mut j = i\n    j.q = -5\n}",
        "func main() {\n    mut i = I::new(1)\n    ok = i.try_set_q(2) && { i.q = -5\n        true }\n}",
    ] {
        p.traps(&with(rest), "does not hold");
    }
    for rest in [
        "func main() {\n    mut i = I { q: 1 }\n    i.q -= 5\n}",
        "func main() {\n    mut i = I { q: 1 }\n    i.q--\n}",
        "func main() { i = I { q: 1, q: 2 } }",
    ] {
        p.refused(&with(rest));
    }
    let nested = with(
        "func int val(r: Result<I, int>) {\n    return match r { Ok(v) => v.q, Err(e) => e }\n}\nfunc main() { println(val(Ok(I { q: -5 }))) }",
    );
    if p.build(&nested).status.success() {
        p.traps(&nested, "does not hold");
    }
    p.same(
        &with(
            r#"struct Plain { q: int }
func I make(n: int) { return I { q: n } }
func void bump(i: &mut I) { i.q = i.q + 1 }
func main() {
    mut i = make(1)
    bump(&mut i)
    println(i.q)
    mut plain = Plain { q: 0 }
    plain.q -= 3
    println(plain.q)
    while i.try_set_q(i.q - 1) { println(i.q) }
}"#,
        ),
        "2\n-3\n1\n0\n",
    );
}

#[test]
fn text_vectors_and_helpers_stay_sealed() {
    let p = Project::new();
    p.same(
        "import { trim } from @std\nstruct S { n: int }\nimpl S {\nfunc Vec<str> names() { return [\"a\"] }\n}\nfunc main() { println(S::names()[0]) }",
        "a\n",
    );
    let message = p.refused(
        "import { trim } from @std\nstruct S { n: int }\nimpl S {\nfunc str first(v: Vec<str>) { return v[0] }\n}\nfunc main() { println(S::first([4096])) }",
    );
    assert!(message.contains("Vec<str>"), "{message}");
    let hijack = "import { parse } from @csv_text\nfunc str __mk_int_text(v: int) { return \"hijacked\" }\nfunc main() { println((7).to_string()) }";
    if p.build(hijack).status.success() {
        assert_eq!(p.run(hijack), "7\n");
    }
    p.same("v = \"a b\".split(\" \")\nprintln(v[0])", "a\n");
    p.same(
        r#"import { trim } from @std
func main() {
    mut v = ["a", "b"]
    for x in v {
        println(x)
        v = []
    }
    if true { v.push("c") }
    println(v)
}
"#,
        "a\nb\n[c]\n",
    );
    p.put("d/old", "");
    let order = "import { write, list } from @fs\nfunc int setup() {\n    write(\"d/new\", \"x\")\n    return 0\n}\nfunc main() { println(setup() + list(\"d\").len()) }";
    assert_eq!(p.run(order), "2\n");
}

#[test]
fn paths_and_glob_imports_keep_their_limits() {
    let p = Project::new();
    p.put("secret", "TOPSECRET");
    p.put("dir/a", "");
    p.same(
        r#"import { read, list } from @fs
import { decode } from @url
func main() {
    println("[" + read(decode("secret%00.txt")) + "]")
    println(list(decode("dir%00x")).len())
}
"#,
        "[]\n0\n",
    );
    p.put(
        "other.mika",
        "func int du(p: str) { return 0 }\npub func int other() { return 1 }\n",
    );
    let source = "import * from @du\nimport { other } from \"./other.mika\"\n#[needs()]\nfunc int f() { return du(\"secret\") }\nfunc main() { println(f()) }";
    assert!(p.refused(source).contains("du"));
    assert!(!p.astra(&["run", "main.mika"]).status.success());
    p.refused("import { du } from @du\n#[needs(io)]\nfunc main() { println(du(\"secret\")) }");
}

#[test]
fn large_json_documents_fit_the_documented_limit() {
    let p = Project::new();
    let pad = " ".repeat(100_000);
    let long = "k".repeat(70_000);
    p.put(
        "big.json",
        format!("{{\"a\":[1,{pad}2],\"{long}\":3,\"b\":\"{long}\"}}"),
    );
    let mut members: Vec<String> = (0..500)
        .map(|i| format!("\"key{}\": [{}]", (i * 37) % 500, i))
        .collect();
    members.push("\"key7\": \"last\\n\\u00e9\"".into());
    p.put("many.json", format!("{{ {} }}", members.join(", ")));
    p.same(
        r#"import { get, get_int, has, len, minify } from @json
import { read } from @fs
func main() {
    big = read("big.json")
    println(len(big, "a"))
    println(has(big, "b"))
    println(get(big, "b").byte_len())
    println(minify(big).byte_len())
    many = minify(read("many.json"))
    println(many.byte_len())
    println(many.slice(0, 40))
    println(get(many, "key7"))
    println(get_int(many, "key8.0"))
}
"#,
        &{
            let mut expected = std::collections::BTreeMap::new();
            for i in 0..500 {
                expected.insert(format!("key{}", (i * 37) % 500), format!("[{i}]"));
            }
            expected.insert("key7".into(), "\"last\\né\"".into());
            let body: Vec<String> = expected
                .iter()
                .map(|(k, v)| format!("\"{k}\":{v}"))
                .collect();
            let many = format!("{{{}}}", body.join(","));
            let big = format!("{{\"a\":[1,2],\"b\":\"{long}\",\"{long}\":3}}");
            let eight = (0..500).find(|i| (i * 37) % 500 == 8).unwrap();
            format!(
                "2\ntrue\n70000\n{}\n{}\n{}\nlast\né\n{eight}\n",
                big.len(),
                many.len(),
                &many[..40]
            )
        },
    );
    p.same(
        "import { get_int } from @json\nfunc int kind(n: int) { return n + 1 }\nfunc int encode() { return 2 }\nfunc int lookup(a: int, b: int) { return a + b }\nfunc main() { println(kind(get_int(\"{\\\"a\\\":4}\", \"a\")) + encode() + lookup(1, 2)) }",
        "10\n",
    );
}
