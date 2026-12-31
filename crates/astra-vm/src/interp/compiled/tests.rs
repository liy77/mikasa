use super::*;
use mikasa_syntax::program::parse_program;

fn interpreted(source: &str) -> Result<String, String> {
    let out = Rc::new(RefCell::new(String::new()));
    Interpreter::with_output(Rc::clone(&out))
        .run_program(&parse_program(source))
        .map_err(|e| e.message)?;
    let text = out.borrow().clone();
    Ok(text)
}

fn compiled(source: &str) -> Result<String, String> {
    let program = parse_program(source);
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    capture(compile(&program, Vec::new(), Access::Local).unwrap())
}

fn same(source: &str) -> String {
    let expected = interpreted(source).unwrap();
    assert!(!expected.is_empty(), "{source}");
    assert_eq!(compiled(source).unwrap(), expected, "{source}");
    expected
}

fn fails(source: &str) {
    let expected = interpreted(source).unwrap_err();
    assert_eq!(compiled(source).unwrap_err(), expected, "{source}");
}

#[test]
fn arithmetic_and_control_flow_match() {
    same(
        r#"
func int fib(n: int) {
    if n < 2 { return n }
    return fib(n - 1) + fib(n - 2)
}
func main() {
    println(fib(15))
    mut total = 0
    for i in 0..=10 {
        if i == 3 { continue }
        if i == 8 { break }
        total += i * 3 - 1
    }
    mut k = 0
    while k < 5 { k++ }
    loop {
        k++
        if k > 7 { break }
    }
    println(total, k, 7 / 2, 7 % 3, 6 & 3, 6 | 3, 6 ^ 3, -k, !true)
    println(k > 3 && k < 20, k < 3 || false, k == 8, k != 8, k >= 8, k <= 2)
    println(5000000000 + 1, 1.5 * 2.0, (7 as float) / 2.0, "a" + "b")
    println(k > 3 ? "big" : "small")
    x = if k > 3 { 1 } else { 2 }
    println(x)
}
"#,
    );
}

#[test]
fn values_closures_and_patterns_match() {
    same(
        r#"
enum Shape { Dot, Circle(int), Rect(int, int) }
struct P { x: int, y: str }
impl P {
    func void bump(&mut self) { self.x += 1 }
    func int get(&self) { return self.x }
}
class C {
    n: int
    C(n: int) { self.n = n }
    int get() { return self.n }
}
func int area(s: Shape) {
    return match s {
        Shape::Dot => 0,
        Shape::Circle(r) if r > 10 => 100,
        Shape::Circle(r) => r * r * 3,
        Shape::Rect(w, h) => w * h,
    }
}
func Result<int, str> half(n: int) {
    if n % 2 == 1 { return Err("odd") }
    return Ok(n / 2)
}
func Result<int, str> quarter(n: int) {
    a = half(n)?
    b = half(a)?
    return Ok(b)
}
func main() {
    mixed = [1, "two", 3.5, [true]]
    println(mixed)
    xs = [3, 1, 2]
    println(xs.map(|x| x * 2), xs.filter(|x| x > 1), xs.reduce(0, |a, x| a + x))
    println(xs.map(|x| { y = x + 1
        y * 2 }))
    println(xs[1..3], xs[0..=1])
    mut ys = [1, 2]
    ys[0] = 9
    println(ys)
    mut p = P { x: 1, y: "a" }
    p.bump()
    println(p.get(), p.y, C::new(4).get())
    println(area(Shape::Dot), area(Shape::Circle(2)), area(Shape::Circle(20)), area(Shape::Rect(2, 3)))
    println(quarter(8).unwrap(), quarter(6).is_err())
    t = (1, "b")
    (a, b) = t
    println(a, b, t.1)
    println(Some(3) ?? 0, None ?? 5)
    if let Some(v) = Some(4) { println(v) } else { println(0) }
}
"#,
    );
}

#[test]
fn defers_run_on_every_exit() {
    let out = same(
        r#"
func int f() {
    defer { println("f1") }
    defer { println("f2") }
    for i in 0..4 {
        defer { println("i", i) }
        if i == 0 { continue }
        if i == 1 { break }
    }
    return 7
}
func main() {
    println(f())
}
"#,
    );
    assert!(out.contains("f2"));
}

#[test]
fn top_level_statements_run() {
    same("x = 2\nprintln(x * 3)\n");
    same("println(1)\nreturn\nprintln(2)\n");
}

#[test]
fn errors_match() {
    for body in [
        "println(9223372036854775807 + 1)",
        "println(1 / 0)",
        "println([1][5])",
        "println(missing)",
        "println(nope())",
        "if 3 { println(1) }",
        "println(1 + \"a\")",
        "panic(\"boom\")",
        "defer { println(\"d\") }\npanic(\"late\")",
    ] {
        fails(&format!("func main() {{\n{body}\n}}"));
    }
}

#[test]
fn faults_are_found_before_running() {
    let faults = |s: &str| {
        compile(&parse_program(s), Vec::new(), Access::Local)
            .unwrap()
            .faults()
            .len()
    };
    assert_eq!(faults("func main() { println(1) }"), 0);
    assert_eq!(
        faults("func unused() { nope() }\nfunc main() { println(1) }"),
        0
    );
    assert!(faults("func main() { nope() }") > 0);
    assert!(faults("func main() { println(missing) }") > 0);
    assert!(faults("func int f() { return \"a\" }\nfunc main() { println(f()) }") > 0);
    assert!(faults("func f(a: int) { }\nfunc main() { f() }") > 0);
    assert!(faults("func f(a: int) { }\nfunc main() { f(\"x\") }") > 0);
    assert!(faults("func main() { a: int = \"x\"\n println(a) }") > 0);
    assert!(faults("struct P { x: int }\nfunc main() { p = P { } }") > 0);
    assert!(faults("enum C { Red }\nfunc main() { c = C::Blue(1) }") > 0);
    assert!(faults("func f() { }\nfunc f() { }\nfunc main() { f() }") > 0);
    assert!(faults("func main() { unsafe { println(1) } }") > 0);
    assert!(faults("struct P { x: int }\nfunc main() { p = P { y: 1 }\n println(p.y) }") > 0);
}
