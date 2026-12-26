use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

fn transpile(src: &str) -> String {
    mikasa_parser::parser::parse(Tokenizer::new(src.to_owned()).tokenize())
}

#[test]
fn contextual_contracts_do_not_change_identifier_uses() {
    let rust = transpile("func int requires(x: int) { return x }\nfunc int ensures(x: int) { return requires(x) }\nfunc int ghost(x: int) { return ensures(x) }\n");
    for name in ["requires", "ensures", "ghost"] {
        assert!(rust.contains(&format!("fn {name}(")), "{rust}");
    }
    assert!(!rust.contains("__mikasa_contract_"), "{rust}");
}

#[test]
fn contracts_lower_around_the_original_return_path() {
    let rust = transpile(
        r#"
func int absolute(x: int)
    requires { x != -9 }
    ghost { before = x }
    ensures(result >= old(x))
    ensures { result >= before }
{
    if x < 0 {
        return -x
    }
    return x
}
"#,
    );
    assert!(!rust.contains("compile_error!"), "{rust}");
    let req = rust
        .find("contract requires failed in absolute")
        .unwrap_or_else(|| panic!("{rust}"));
    let body = rust.find("return -x").unwrap_or_else(|| panic!("{rust}"));
    let ens = rust
        .find("contract ensures failed in absolute")
        .unwrap_or_else(|| panic!("{rust}"));
    assert!(req < body && body < ens, "{rust}");
    assert_eq!(
        rust.matches("contract ensures failed in absolute").count(),
        2,
        "{rust}"
    );
}

#[test]
fn invalid_contracts_fail_at_transpile_boundary() {
    for (head, body, expected) in [
        ("requires { result > 0 }", "return x", "out-of-scope"),
        ("ensures { hidden(x) }", "return x", "calls are not allowed"),
        ("requires { x = 0 }", "return x", "single scalar expression"),
        (
            "ghost { x = 1 } ensures { result > 0 }",
            "return x",
            "cannot shadow",
        ),
        (
            "ghost { remembered = x } ensures { result > 0 }",
            "return remembered",
            "cannot be used",
        ),
        (
            "ghost { remembered = x } ensures { result > 0 }",
            "println!(\"$remembered\"); return x",
            "cannot be used",
        ),
        (
            "ensures { old(ghost) > 0 }",
            "return x",
            "calls are not allowed",
        ),
        ("requires { }", "return x", "empty contract"),
        ("ghost { a = x }", "return x", "only allowed"),
    ] {
        let rust = transpile(&format!("func int foo(x: int) {head} {{ {body} }}\n"));
        assert!(
            rust.contains("compile_error!") && rust.contains(expected),
            "{head}: expected {expected:?}, got {rust}"
        );
    }
}

#[test]
fn contracted_arrow_return_type() {
    let rust = transpile("func increment(x: int) -> int requires (x >= 0) ensures { result > old(x) } { return x + 1 }\n");
    assert!(
        rust.contains("fn increment(x: i64) -> i64")
            && rust.contains("contract ensures failed in increment"),
        "{rust}"
    );
}

#[test]
fn multiple_functions_keep_their_exact_own_body_and_branch() {
    let rust = transpile(
        r#"
func int plain(x: int) { return x }
func int first(x: int) ensures { result == x } {
    if x > 0 { return x }
    return x
}
func int second(x: int) requires { x > 3 } ensures { result == old(x) } { return x }
"#,
    );
    let a = rust.find("fn plain(").unwrap();
    let b = rust.find("fn first(").unwrap();
    let c = rust.find("fn second(").unwrap();
    assert!(!rust[a..b].contains("__mikasa_contract"), "{rust}");
    assert!(
        rust[b..c].contains("contract ensures failed in first"),
        "{rust}"
    );
    assert!(
        rust[c..].contains("contract requires failed in second"),
        "{rust}"
    );
    assert!(
        rust[c..].contains("contract ensures failed in second"),
        "{rust}"
    );
    assert!(
        !rust.contains("could not apply all Mikasa function contracts"),
        "{rust}"
    );
}

#[test]
fn invalid_integer_literal_is_not_silently_changed_to_zero() {
    let rust = transpile("func int f(x: int) requires { 9223372036854775808 == 0 } { return x }");
    assert!(
        rust.contains("numeric literal outside contract scalar range"),
        "{rust}"
    );
}

#[test]
fn release_contract_uses_checked_integer_arithmetic() {
    // Run the generated Rust as an optimized binary with overflow checks off
    // so the regression detects accidentally falling back to a raw + operator.
    use std::process::Command;
    let tmp = std::env::temp_dir().join(format!("mikasa-contract-release-{}", std::process::id()));
    std::fs::create_dir(&tmp).unwrap();
    let src = tmp.join("contract_release.rs");
    let exe = tmp.join(format!("contract_release{}", std::env::consts::EXE_SUFFIX));
    let rust = transpile(
        r#"
func int f(x: int) requires { x + 1 < 0 } { return x }
func main() { f(9223372036854775807); }
"#,
    );
    std::fs::write(&src, &rust).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition", "2021", "-O", "-C", "overflow-checks=off", "-o"])
        .arg(&exe)
        .arg(&src)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}\n---\n{rust}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&exe).output().unwrap();
    // Do not use a recursive delete; these are the only test-owned files.
    std::fs::remove_file(src).unwrap();
    std::fs::remove_file(&exe).unwrap();
    // MSVC may place this named debug companion beside the executable.
    let pdb = exe.with_extension("pdb");
    if pdb.is_file() {
        std::fs::remove_file(pdb).unwrap();
    }
    std::fs::remove_dir(tmp).unwrap();
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("contract integer arithmetic overflow"));
}

#[test]
fn unsupported_generic_contract_is_rejected_even_if_never_called() {
    let source = "func<T> int check(x: T) requires { true } { return 1 }";
    let rust = transpile(source);
    assert!(
        rust.contains("not supported on generic functions"),
        "{rust}"
    );
    let vm = mikasa_syntax::program::parse_program(source);
    assert!(
        vm.errors
            .iter()
            .any(|error| error.message.contains("not supported on generic functions")),
        "{:?}",
        vm.errors
    );
}

#[test]
fn lengths_go_through_a_sealed_trait() {
    let rust = transpile(
        "func Vec<int> same(v: Vec<int>)\n    requires { v.len() > 0 }\n    ensures { result.len() == v.len() }\n{ return v }\n",
    );
    assert!(!rust.contains("compile_error!"), "{rust}");
    assert_eq!(rust.matches("::contract_length(&v)").count(), 1, "{rust}");
    let rust = transpile("func int f(x: int)\n    requires { x.size() > 0 }\n{ return x }\n");
    assert!(rust.contains("calls are not allowed"), "{rust}");
}
