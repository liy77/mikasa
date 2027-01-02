//! Programs the direct native backend used to refuse, run as standalone images.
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
            "astra-coverage-{}-{}",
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

    fn run_with(&self, source: &str, args: &[&str]) -> Output {
        let built = self.build(source);
        assert!(
            built.status.success(),
            "{}\n{source}",
            String::from_utf8_lossy(&built.stderr)
        );
        Command::new(self.0.join("app.exe"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }

    fn run(&self, source: &str) -> String {
        stdout(self.run_with(source, &[]))
    }

    fn vm(&self, source: &str) -> String {
        self.put("main.mika", source);
        stdout(self.astra(&["run", "main.mika"]))
    }

    fn same(&self, source: &str) -> String {
        let native = self.run(source);
        assert_eq!(native, self.vm(source));
        native
    }

    fn refused(&self, source: &str) -> String {
        let built = self.build(source);
        assert!(!built.status.success(), "accepted:\n{source}");
        String::from_utf8_lossy(&built.stderr).into_owned()
    }

    fn traps(&self, source: &str, message: &str) {
        let out = self.run_with(source, &[]);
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

#[test]
fn generic_classes_are_instantiated() {
    let p = Project::new();
    assert_eq!(
        p.run(include_str!("../../../examples/mikasa/generic-class.mika")),
        "after\n"
    );
    let source = r#"class Cell<T> {
    value: T
    Cell(value: T) { self.value = value }
    T get() { return self.value }
}
func main() {
    a = Cell::new(7)
    b = Cell::new("seven")
    c: Cell<bool> = Cell::new(true)
    println(a.get() + 1)
    println(b.get())
    println(c.get())
}
"#;
    assert_eq!(p.run(source), "8\nseven\ntrue\n");
    p.refused(&source.replace("Cell<bool>", "Cell<int>"));
}

#[test]
fn command_line_arguments_reach_the_image() {
    let p = Project::new();
    p.put("in put.txt", "from file");
    let source = r#"#[needs(env, fs, io)]
func main() {
    println(native_argc())
    for i in 0..native_argc() {
        n = native_arg_load(i, 0, 1000)
        native_write(0, n)
        println("")
    }
    if native_argc() > 0 {
        native_open_arg(0)
        n = native_read(0, 100)
        native_write(0, n)
    }
}
"#;
    assert_eq!(p.run(source), "0\n");
    let args = ["in put.txt", "a\"b", "c\\", "", "ação", "x\\\"y"];
    assert_eq!(
        stdout(p.run_with(source, &args)),
        format!("6\n{}\nfrom file", args.join("\n"))
    );
    p.refused(&source.replace("needs(env, fs, io)", "needs(io)"));
    for example in [
        include_str!("../../../examples/native/base64.mika"),
        include_str!("../../../examples/native/grep.mika"),
    ] {
        let built = p.build(example);
        assert!(built.status.success(), "{built:?}");
    }
}

#[test]
fn contracts_combine_with_invariants() {
    let p = Project::new();
    let source = include_str!("../../../examples/mikasa/contracts-combined.mika");
    assert_eq!(p.run(source), "12\nfalse\n3\n4\n");
    assert_eq!(
        p.run(include_str!(
            "../../../examples/mikasa/contracts-old-field.mika"
        )),
        "12\n"
    );
    p.refused(&source.replace("Inventory::new(3, 5)", "Inventory::new(3)"));
    let broken = p.build(&source.replace("Inventory::new(3, 5)", "Inventory::new(9, 5)"));
    if broken.status.success() {
        let out = Command::new(p.0.join("app.exe")).output().unwrap();
        assert!(!out.status.success());
    }
}

#[test]
fn results_pass_as_values() {
    let p = Project::new();
    p.put("fixture/z.txt", "alpha");
    p.put("fixture/a.txt", "beta");
    assert_eq!(
        p.run(include_str!("../../../examples/mikasa/portable-fs.mika")),
        "C:\\assets\\ui\\inventory.mui\nalpha\nbyte_limit_exceeded\na.txt\nz.txt\nentry_limit_exceeded\nreplacement\n"
    );
    let source = r#"func Result<int,str> half(n: int) {
    if n % 2 != 0 { return Err("odd") }
    return Ok(n / 2)
}
func str show(r: Result<int,str>) {
    return match r {
        Ok(n) => n.to_string(),
        Err(e) => e,
    }
}
func main() {
    println(show(half(8)))
    println(show(half(3)))
    println(half(3).is_err())
    println(half(3).is_ok())
    v = match half(6) {
        Ok(n) => n,
        Err(_) => -1,
    }
    println(v)
    println((0 - 9223372036854775807 - 1).to_string())
    println((0).to_string() + true.to_string())
}
"#;
    assert_eq!(
        p.run(source),
        "4\nodd\ntrue\nfalse\n3\n-9223372036854775808\n0true\n"
    );
    p.refused(&source.replace("show(half(8))", "show(8)"));
    assert_eq!(
        p.run(&source.replace("Err(\"odd\")", "Err(\"o\" + \"dd\")")),
        "4\nodd\ntrue\nfalse\n3\n-9223372036854775808\n0true\n"
    );
    assert_eq!(
        p.run(&source.replace(
            "println(half(3).is_err())",
            "println(false && half(3).is_err())",
        )),
        "4\nodd\nfalse\nfalse\n3\n-9223372036854775808\n0true\n"
    );
}

#[test]
fn json_and_csv_values() {
    let p = Project::new();
    let out = p.same(include_str!("../../../examples/mikasa/data_values.mika"));
    assert!(out.ends_with("true\ntrue\n"), "{out}");
    p.same(
        r#"import { get, get_int, get_bool, has, len, minify } from @json
import { parse } from @csv_text
func main() {
    doc = "{\"a\":[{\"b\":-5},true,\"x\"],\"k/~\":2,\"1\":3,\"f\":1.5}"
    println(get_int(doc, "a.0.b"))
    println(get_int(doc, "a.+0.b"))
    println(get_int(doc, "k/~"))
    println(get_int(doc, "1"))
    println(get_int(doc, "f"))
    println(get_int(doc, "missing.deep"))
    println(get_bool(doc, "a.1"))
    println(has(doc, "a.3"))
    println(len(doc, "a"))
    println(get(doc, "a.2"))
    println(get(doc, "a.0"))
    println(minify("{ \"b\": [1, 2], \"a\": null }"))
    rows = parse("a,b\n").unwrap()
    other = parse("a,c\n").unwrap()
    println(rows == other)
    println(rows != other)
    println(parse("a,b\n").unwrap() == parse("a,b\n").unwrap())
    println(parse("a").is_ok())
}
"#,
    );
    p.traps(
        "import { get_int } from @json\nfunc main() { println(get_int(\"[\", \"a\")) }",
        "invalid json",
    );
}

#[test]
fn classic_filesystem() {
    let p = Project::new();
    let source = include_str!("../../../examples/mikasa/fs.mika");
    assert_eq!(
        p.same(source),
        "true\ntrue\ntrue\n11\nhello\nworld\nhello\nworld\ntrue\ntrue\n[a.txt, c.txt]\ntrue\ntrue\ntrue\n"
    );
    p.same(
        r#"import { read, write, exists, mkdir, remove_dir, remove_file, size, list, copy } from @fs
func main() {
    println(mkdir("x/y/z"))
    println(mkdir("x/y/z"))
    println(write("x/y/z/f", ""))
    println(mkdir("x/y/z/f"))
    first = list("x")
    second = list("x/y")
    println(first)
    println(second)
    println(read("none") == "")
    println(size("none"))
    println(copy("none", "x/g"))
    println(remove_file("none"))
    println(list("none"))
    println(remove_dir("x"))
    println(exists("x"))
}
"#,
    );
    p.refused("import { read } from @fs\n#[needs(io)]\nfunc main() { println(read(\"a\")) }");
    p.refused("import { read } from @fs\nfunc str read(p: str) { return p }\nfunc main() { println(read(\"a\")) }");
    p.refused("import { write } from @fs\nfunc Pure<bool> f() { return write(\"a\", \"b\") }\nfunc main() { println(f()) }");
}

#[test]
fn text_and_url_libraries() {
    let p = Project::new();
    assert_eq!(
        p.same(include_str!("../../../examples/mikasa/stdlib-legacy.mika")),
        "alpha / beta\n42\na%20b\na b\nq=a%20b&page=2\naGVsbG8=\nhello\n68656c6c6f\n"
    );
    p.same(
        r#"import { base64_encode, base64_decode, hex_encode, hex_decode } from @crypto
func main() {
    for text in ",a,ab,abc,abcd,ação??>>".split(",") {
        println(base64_encode(text))
        println(base64_decode(base64_encode(text)))
        println(hex_encode(text))
        println(hex_decode(hex_encode(text)))
    }
    for bad in "abc YR== YQ= YQ==YQ== YWJ= YWJj= Y=== YQ=A Y!== /w== 7aCA wIA=".split(" ") {
        println("[" + base64_decode(bad) + "]")
    }
    for hex in "4A4b 4 zz ff c3a9 e282 f09f9880 f4908080".split(" ") {
        println("[" + hex_decode(hex) + "]")
    }
}
"#,
    );
    assert_eq!(
        p.same(
            r#"import { decode, query2, join } from @url
func main() {
    println(decode("a+b%2F%zz%"))
    println(decode("%FF%E2%82x%C3%A9"))
    println(query2("", "1", "k", "v"))
    println(join("http://h//", "//p"))
}
"#
        ),
        "a b/%zz%\n\u{fffd}\u{fffd}xé\nk=v\nhttp://h/p\n"
    );
    let source = r#"import { trim, split, join, to_int } from @std
func int parsed(s: str) {
    mut value = -7
    match to_int(s) {
        Some(n) => { value = n },
        None => { value = -7 },
    }
    return value
}
func main() {
    println(trim("　 a b \t"))
    println(join(split("a,,b,", ","), "|"))
    println(parsed(" -12 "))
    println(parsed("+3"))
    println(parsed("9223372036854775807"))
    println(parsed("-9223372036854775808"))
    println(parsed("1x"))
    println(parsed(""))
    println(split("b,a", ",").sorted())
}
"#;
    p.same(source);
    // The VM reads wider numbers as floats; native integers end at 64 bits.
    let wide = source.replace(
        "parsed(\"1x\")",
        "parsed(\"9223372036854775808\") + parsed(\"-9223372036854775809\")",
    );
    assert!(p.run(&wide).contains("\n-14\n"));
}

#[test]
fn vectors_of_text() {
    let p = Project::new();
    p.same(
        r#"func Vec<str> words(text: str) {
    return text.split(" ")
}
func int total(items: &Vec<str>) {
    mut sum = 0
    for item in items { sum += item.byte_len() }
    return sum
}
func main() {
    mut items = words("pear fig apple")
    items.push("kiwi")
    items[0] = "plum"
    println(items.sorted())
    println(items.reversed().join(","))
    println(items.take(2))
    println(items.skip(3))
    println(total(&items))
    println(words("a b")[1])
    println(words("a b").len())
    println(words("a b") == ["a", "b"])
    println("a\r\nb\n\nc".lines().len())
    println("héllo".chars())
    println(" MiXed ".trim().to_lowercase().to_uppercase())
    println("ÀÉ Straße".to_lowercase())
    println("àé straße".to_uppercase())
    println("abc".contains("bc"))
    println("abc".starts_with("ab"))
    println("abc".ends_with("ab"))
    println("abcabc".replace("bc", "-"))
    println("abc".find("c"))
    println("abcdef".slice(1, 3))
    println("".is_empty())
}
"#,
    );
    p.refused("func main() {\n    v = [\"a\"]\n    n: int = v[0]\n    println(n)\n}");
    p.refused("func main() {\n    mut v = [\"a\"]\n    v.push(3)\n}");
    p.refused("func int f(v: Vec<int>) { return v[0] }\nfunc main() { println(f([\"a\"])) }");
}

#[test]
fn utility_libraries() {
    let p = Project::new();
    p.put("data/a.txt", "abc");
    p.put("data/sub/b.txt", "de");
    p.put("data/.hidden.txt", "f");
    p.put("data/c.md", "gh");
    p.same(
        r#"import { grep, grep_select } from @grep
import { awk, awk_field } from @awk
import { jq, jq_raw } from @jq
import { fd, fd_all } from @fd
import { du } from @du
func main() {
    println(grep("ok:42\nno:0\nOK", "ok"))
    println(grep_select("ok:42\nno:0\nOK", "ok", true, false))
    println(grep_select("ok:42\nno:0\nOK", "ok", true, true))
    println(awk("a  b\tc\n\nd", 2, " "))
    println(awk("a:b\nc:d", 2, ":"))
    println(awk_field("a:b", 0, ":"))
    doc = "{\"t\":[{\"n\":\"A\",\"v\":1},{\"n\":\"B\"}],\"o\":{\"z\":null,\"a\":[true]}}"
    println(jq(doc, ".t[].n"))
    println(jq_raw(doc, ".t[1].n"))
    println(jq(doc, ".t[].v"))
    println(jq(doc, ".o[]"))
    println(jq(doc, ".o.z.deep"))
    println(jq(doc, ".o"))
    println(jq("[1,[2]]", ".[1][0]"))
    println(fd("data", ".txt").join("|"))
    println(fd_all("data/", ".txt").join("|"))
    println(du("data"))
    println(du("data/sub/b.txt"))
}
"#,
    );
    for (call, message) in [
        ("du(\"missing\")", "fs_entry"),
        ("awk(\"x\", -1, \",\").len()", "non-negative"),
        ("awk(\"x\", 1, \"\").len()", "empty separator"),
        ("jq(\"nonsense\", \".\").len()", "invalid json"),
        ("jq(\"[]\", \".[][\").len()", "closing bracket"),
        ("jq(\"0\", \".[]\").len()", "expects an array"),
        ("jq(\"[]\", \".[-1]\").len()", "invalid array index"),
        ("jq(\"[]\", \".a\").len()", "cannot apply selector"),
    ] {
        p.traps(
            &format!("import {{ du }} from @du\nimport {{ awk }} from @awk\nimport {{ jq }} from @jq\nfunc main() {{ println({call}) }}"),
            message,
        );
    }
    p.put("std/a.mika", "abc");
    p.same(include_str!(
        "../../../examples/mikasa/astra-utilities.mika"
    ));
    assert!(p
        .refused("import { nope } from @grep\nfunc main() {}")
        .contains("does not export"));
}

#[test]
fn refreshed_examples_and_documented_refusals() {
    let p = Project::new();
    p.put(
        "math.mika",
        include_str!("../../../examples/mikasa/multifile/math.mika"),
    );
    p.same(include_str!("../../../examples/mikasa/multifile/app.mika"));
    p.put("input.txt", "given");
    let out = p.run(include_str!(
        "../../../examples/mikasa/dev-tools/services.mika"
    ));
    assert!(out.starts_with("given\n"), "{out}");
    assert_eq!(
        fs::read_to_string(p.0.join("result.txt")).unwrap(),
        "gravado s\u{f3} em mem\u{f3}ria"
    );
    for example in [
        include_str!("../../../examples/native/zlib_filter.mika"),
        include_str!("../../../examples/native/uikit_menu.mika"),
    ] {
        let built = p.build(example);
        assert!(built.status.success(), "{built:?}");
    }
    p.put(
        "main.mika",
        include_str!("../../../examples/mikasa/fs.mika"),
    );
    for target in ["linux-x86_64", "windows-x86_64"] {
        stdout(p.astra(&["check", "--native", "--target", target, "main.mika"]));
    }
    assert!(p
        .refused("func main() { await thing() }\n")
        .contains("--backend rust"));
}

#[test]
fn async_and_synchronization_examples_run_natively() {
    let p = Project::new();
    assert_eq!(
        p.run(include_str!("../../../examples/mikasa/async.mika")),
        "-- sleep / spawn --\nspawned task done\n-- join! --\njoined = 5 + 8\n-- timeout --\nfast  = 1\nslow  = timed out\ngreet = hello, mikasa\n"
    );
    assert_eq!(
        p.run(include_str!(
            "../../../examples/mikasa/async_tokio_concurrent.mika"
        )),
        "async Tokio: 42\n"
    );
    assert_eq!(
        p.run(include_str!("../../../examples/mikasa/atomic-sync.mika")),
        "2000\ntrue\n5\n7\ntrue\n12\n21\ntrue\ntrue\n30\n2000\n42\n"
    );
    assert_eq!(
        p.run(include_str!("../../../examples/native/managed.mika")),
        "2\nANA, BIA\n4\n42\nAna\n"
    );
    p.put(
        "main.mika",
        include_str!("../../../examples/mikasa/async_tokio_tasks.mika"),
    );
    assert_eq!(
        stdout(p.astra(&["native-services", "--timeout-seconds", "30", "main.mika"])),
        "Tokio Task and Promise: 42\n"
    );
}

#[test]
fn native_tasks_keep_order_and_stop_losers() {
    let p = Project::new();
    let source = r#"
async func int slow(n: int) {
    sleep(20000)
    println("never")
    return n
}
async func int quick(n: int) {
    sleep(1)
    return n
}
async func bool flip(b: bool) { return !b }
async func str name() { return "n=${-12}" }
func int first() {
    println("first")
    return 1
}
async func main() {
    mut total = 0
    for i in 0..100 {
        (a, b) = join!(quick(i), quick(1))
        total += a + b
    }
    println(total)
    r = timeout(10, async {
        (a, b) = join!(slow(1), slow(2))
        return a + b
    })
    println(r.is_err())
    t = spawn(flip(true))
    println(first() + quick(2).await)
    println((await t).unwrap())
    println(name().await)
}
"#;
    assert_eq!(p.run(source), "5050\ntrue\nfirst\n3\nfalse\nn=-12\n");
    assert!(p
        .refused("async func float f() { return 1.5 }\nasync func main() { x = f().await }\n")
        .contains("native async functions return"));
    assert!(p
        .refused("import { AtomicInt, Ordering } from @atomic\nfunc main() { a = AtomicInt::new(1)\n println(a.load(Ordering::Release)) }\n")
        .contains("Ordering::Acquire"));
    assert!(p
        .refused("import { Mutex } from @sync\nfunc main() { a = Mutex::new(1)\n println(a) }\n")
        .contains("unsupported use"));
    p.traps(
        "import { channel } from @sync\nimport { Sender, spawn_with } from @sync\nfunc int w(tx: Sender<int>) { return 0 }\nfunc main() {\n (tx, rx) = channel()\n h = spawn_with(tx, w)\n h.join().unwrap()\n println(rx.recv().unwrap())\n}\n",
        "",
    );
}

#[test]
fn select_dropping_barrier_waiter_releases_other_parties() {
    let p = Project::new();
    let source = r#"
async func int wait_on(gate: &tokio::sync::Barrier) {
    await gate.wait()
    return 1
}
async func int fast_win() {
    sleep(1)
    return 2
}
async func int late_peer(gate: &tokio::sync::Barrier) {
    sleep(20)
    await gate.wait()
    println("peer")
    return 0
}
async func int pick(gate: &tokio::sync::Barrier) {
    return select!(
        barrier = wait_on(&gate) => barrier,
        fast = fast_win() => fast,
    )
}
async func main() {
    gate = tokio::sync::Barrier::new(2)
    (chosen, _) = join!(pick(&gate), late_peer(&gate))
    println(chosen)
    println("ok")
}
"#;
    let out = p.run(source);
    assert!(out.contains("peer\n"), "{out}");
    assert!(out.contains("2\n"), "{out}");
    assert!(out.ends_with("ok\n"), "{out}");
}

#[test]
fn closures_and_json_literals_run_natively() {
    let p = Project::new();
    assert_eq!(
        p.run("func main() {\n v = [1, 2, 3, 4]\n w = v.filter(|n| n % 2 == 0).map(|n| n * 10)\n println(w[0] + w[1])\n s = [\"a\", \"bb\"].map(|t| t.byte_len())\n println(s[1])\n j = json { \"ok\": true, \"n\": 3 }\n println(j[\"ok\"])\n println(j[\"n\"])\n}\n"),
        "60\n2\ntrue\n3\n"
    );
}
