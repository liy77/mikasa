#![forbid(unsafe_code)]
use mikasa_syntax::{
    ast,
    config::{filter_source, ConfigTarget},
    program::parse_program,
    tokenizer::tokenizer::Tokenizer,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    hint::black_box,
    time::Instant,
};
fn sample<R>(name: &str, n: usize, mut f: impl FnMut() -> R) {
    let x = black_box(f());
    drop(x);
    let mut t = Vec::new();
    for _ in 0..9 {
        let at = Instant::now();
        for _ in 0..n {
            black_box(f());
        }
        t.push(at.elapsed().as_secs_f64() * 1000.0 / (n as f64));
    }
    t.sort_by(f64::total_cmp);
    println!("{name} min {:.4} median {:.4} ms", t[0], t[4]);
}
fn main() {
    let mut large = (0..1800)
        .map(|i| {
            format!("func int probe_{i:04}(x: int) {{ return (((x * 13) + {i}) & 65535) ^ -2 }}\n")
        })
        .collect::<String>();
    large.push_str("func main() { println(probe_1799(42)) }\n");
    assert_eq!(large.len(), 128530);
    let cfg=(0..600).map(|i|format!("#[config(all(unix, target_arch = \"x86_64\"))]\r\n#[derive(Clone)]\r\nstruct Foo{i} {{ café: int }}\r\n#[config(windows)] func t{i}() {{ println(\"🌊\") }}\r\n")).collect::<String>();
    let long = "func int f(x: int) {\n".to_owned() + &"x = x / 2.0; ".repeat(3000) + "return x }";
    let small = "func int add(a: int, b: int) { return a + b }\n";
    let utf =
        "func int f(x: int) {\n// λ\n".to_owned() + &"α = x + 2; ".repeat(3500) + "return α }";
    let target = ConfigTarget::new("linux", "x86_64", "unix", "native");
    if std::env::args().len() > 1 {
        let mut sources = vec![large, cfg, long, small.to_string(), utf];
        for path in std::env::args().skip(1) {
            sources.push(std::fs::read_to_string(&path).unwrap());
        }
        for (i, s) in sources.iter().enumerate() {
            let dump = std::panic::catch_unwind(|| {
                let mut tk = Tokenizer::new(s.clone());
                let tokens = tk.tokenize();
                let mut h = DefaultHasher::new();
                format!("{tokens:?} {:?}", tk.errors).hash(&mut h);
                format!("{:?}", Tokenizer::source_tokens(s).collect::<Vec<_>>()).hash(&mut h);
                format!("{:?}", ast::parse(s)).hash(&mut h);
                format!("{:?}", parse_program(s)).hash(&mut h);
                format!("{:?}", filter_source(s, target)).hash(&mut h);
                h.finish()
            });
            println!("{i} {}", dump.unwrap_or(0));
        }
        return;
    }
    let prog = parse_program(&large);
    println!(
        "fixture {} bytes, {} items, {} errors, {} tokens",
        large.len(),
        prog.items.len(),
        prog.errors.len(),
        Tokenizer::new(large.clone()).tokenize().len()
    );
    drop(prog);
    sample("legacy_lex", 2, || Tokenizer::new(large.clone()).tokenize());
    sample("program", 2, || parse_program(&large));
    sample("ast", 2, || ast::parse(&large));
    sample("cfg", 2, || filter_source(&cfg, target).unwrap());
    sample("long", 1, || Tokenizer::new(long.clone()).tokenize());
    sample("utf", 1, || Tokenizer::new(utf.clone()).tokenize());
    sample("small", 2000, || parse_program(small));
}
