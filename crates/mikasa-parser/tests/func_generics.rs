//! Free-function type parameters: `func<T> name(x: T)`.

use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

fn transpile(src: &str) -> String {
    let tokens = Tokenizer::new(src.to_string()).tokenize();
    mikasa_parser::parser::parse(tokens)
}

#[test]
fn func_type_param_before_name() {
    let rust = transpile("func<T> id(x: T) { return x }\n");
    assert!(
        rust.contains("fn id<T>(") || rust.contains("fn id<T> ("),
        "expected fn id<T>(…), got:\n{rust}"
    );
    assert!(
        rust.contains("x: T"),
        "param type dropped:\n{rust}"
    );
    assert!(
        !rust.contains("fn <"),
        "generics leaked before name:\n{rust}"
    );
}

#[test]
fn func_multi_type_params() {
    let rust = transpile("func<T, U> pair(a: T, b: U) { return (a, b) }\n");
    assert!(
        rust.contains("fn pair<T, U>(") || rust.contains("fn pair<T, U> ("),
        "got:\n{rust}"
    );
}

#[test]
fn func_generic_with_return_type() {
    let rust = transpile("func<T> Option<T> wrap(x: T) { return Some(x) }\n");
    assert!(
        rust.contains("fn wrap<T>(") || rust.contains("fn wrap<T> ("),
        "got:\n{rust}"
    );
    assert!(
        rust.contains("-> Option<T>") || rust.contains("-> Option < T >"),
        "return type missing:\n{rust}"
    );
}

#[test]
fn plain_func_still_works() {
    let rust = transpile("func int add(a: int, b: int) { return a + b }\n");
    assert!(rust.contains("fn add("), "got:\n{rust}");
    assert!(
        rust.contains("-> i64") || rust.contains("-> int"),
        "got:\n{rust}"
    );
}

#[test]
fn option_return_without_fn_generics() {
    let rust = transpile("func Option<i64> none() { return None }\n");
    assert!(rust.contains("fn none("), "got:\n{rust}");
    assert!(
        rust.contains("-> Option<i64>") || rust.contains("-> Option < i64 >"),
        "got:\n{rust}"
    );
}
