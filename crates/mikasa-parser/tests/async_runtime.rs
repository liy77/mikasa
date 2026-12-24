//! Implicit Tokio runtime: deps, `#[tokio::main]`, and builtins.

use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

fn transpile(src: &str) -> String {
    let tokens = Tokenizer::new(src.to_string()).tokenize();
    mikasa_parser::parser::parse(tokens)
}

#[test]
fn async_main_gets_tokio_main_and_await() {
    let rust = transpile("async func main() {\n  println!(\"hi\")\n}\n");
    assert!(
        rust.contains("async fn __mikasa_main"),
        "async main not renamed: {rust}"
    );
    assert!(
        rust.contains("#[tokio::main]") && rust.contains("__mikasa_main().await"),
        "tokio entry missing: {rust}"
    );
}

#[test]
fn sleep_lowers_without_citing_tokio_in_source() {
    let rust = transpile("async func main() {\n  sleep(10)\n}\n");
    assert!(
        rust.contains("tokio::time::sleep"),
        "sleep not lowered: {rust}"
    );
    assert!(rust.contains(".await"), "sleep should auto-await: {rust}");
}

#[test]
fn spawn_wraps_async_move() {
    let rust = transpile("async func main() {\n  spawn({ println!(\"x\") })\n}\n");
    assert!(
        rust.split_whitespace()
            .collect::<String>()
            .contains("tokio::spawn(asyncmove"),
        "spawn not lowered: {rust}"
    );
}

#[test]
fn top_level_await_uses_tokio_main() {
    let rust = transpile("sleep(1)\nprintln!(\"ok\")\n");
    assert!(
        rust.contains("#[tokio::main]") && rust.contains("async fn main"),
        "top-level sleep should force async main: {rust}"
    );
}

#[test]
fn sync_main_unchanged_without_async() {
    let rust = transpile("func main() {\n  println!(\"hi\")\n}\n");
    assert!(
        !rust.contains("tokio"),
        "sync program must not pull tokio: {rust}"
    );
    assert!(
        rust.contains("fn main()") && rust.contains("__mikasa_main();"),
        "sync wrapper missing: {rust}"
    );
    assert!(
        !rust.contains("#[tokio::main]"),
        "sync main must not use tokio::main: {rust}"
    );
}

#[test]
fn prefix_and_postfix_await_bind_to_future_once() {
    let rust = transpile("async func int work() { return 4 }\nasync func main() {\n x = await work() + 2\n y = work().await\n await sleep(0)\n sleep(0).await\n}\n");
    let compact: String = rust.split_whitespace().collect();
    assert!(compact.contains("work().await+2"), "{rust}");
    assert!(compact.contains("work().await;"), "{rust}");
    assert!(!compact.contains(".await.await"), "{rust}");
    assert_eq!(compact.matches("tokio::time::sleep").count(), 2, "{rust}");
}

#[test]
fn all_calls_lower_even_in_long_functions() {
    let src = format!("async func main() {{\n{}\n}}", "sleep(0)\n".repeat(48));
    let rust = transpile(&src);
    assert_eq!(rust.matches("tokio::time::sleep").count(), 48, "{rust}");
}

#[test]
fn public_async_function_and_tokio_dependencies() {
    let tokens =
        Tokenizer::new("pub async func int value() { return 42 }\n".to_string()).tokenize();
    let mut parser = mikasa_parser::Parser::new(tokens);
    let rust = parser.parse();
    assert!(rust.contains("pub async fn value"), "{rust}");
    let deps = parser.get_required_dependencies();
    let tokio = deps.iter().find(|dep| dep.starts_with("tokio@1+")).unwrap();
    for feature in ["rt-multi-thread", "macros", "time", "sync"] {
        assert!(tokio.split('+').any(|f| f == feature), "{tokio}");
    }
}

#[test]
fn async_keywords_in_literals_are_not_runtime_usage() {
    let rust = transpile("func main() {\n println!(\"example: future.await, tokio::test\")\n}\n");
    assert!(!rust.contains("#[tokio::main]"), "{rust}");
}
