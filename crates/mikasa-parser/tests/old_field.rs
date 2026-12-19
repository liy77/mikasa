use mikasa_syntax::tokenizer::tokenizer::Tokenizer;
use std::{fs, process::Command};

fn transpile(source: &str) -> String {
    mikasa_parser::parser::parse(Tokenizer::new(source.into()).tokenize())
}

#[test]
fn optimized_rust_distinguishes_old_field_live_field_and_result() {
    let source = r#"
struct Account { balance: int }
func int credit(account: &mut Account, amount: int)
    ensures { account.balance == old(account.balance) + amount }
    ensures { result == account.balance }
{
    account.balance = account.balance + amount
    return account.balance
}
func void fail(account: &mut Account)
    ensures { account.balance == old(account.balance) }
{
    account.balance = account.balance + 1
}
func main() {
    mut account = Account { balance: 7 }
    value = credit(&mut account, 5)
    println("{}", value)
    println("{}", account.balance)
    fail(&mut account)
    println("unreachable")
}
"#;
    let rust = transpile(source);
    assert!(!rust.contains("compile_error!"), "{rust}");
    let dir = std::env::temp_dir().join(format!("mikasa-old-field-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("case.rs");
    let binary = dir.join(format!("case{}", std::env::consts::EXE_SUFFIX));
    fs::write(&input, &rust).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition", "2021", "-O", "-o"])
        .arg(&binary)
        .arg(&input)
        .output()
        .unwrap();
    let run = compile
        .status
        .success()
        .then(|| Command::new(&binary).output().unwrap());
    let _ = fs::remove_file(&binary);
    let _ = fs::remove_file(&input);
    let _ = fs::remove_dir(&dir);
    assert!(
        compile.status.success(),
        "{}\n{rust}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = run.unwrap();
    assert!(!run.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
        "12\n12\n"
    );
    assert!(String::from_utf8_lossy(&run.stderr).contains("contract ensures failed in fail"));
}

#[test]
fn unsupported_field_shapes_fail_during_transpile() {
    for (ty, clause, body, expected) in [
        (
            "&Account",
            "ensures { old(a.balance) > 0 }",
            "return 0",
            "plain `parameter: &mut Struct`",
        ),
        (
            "&mut Account",
            "requires { old(a.balance) > 0 }",
            "return 0",
            "only allowed in ensures",
        ),
        (
            "&mut Account",
            "ensures { old(a.inner.value) > 0 }",
            "return 0",
            "calls are not allowed",
        ),
        (
            "&mut Account",
            "ensures { old(a.balance[0]) > 0 }",
            "return 0",
            "calls are not allowed",
        ),
        (
            "&mut Account",
            "ensures { a.inner.value > 0 }",
            "return 0",
            "direct named fields",
        ),
        (
            "&mut Account",
            "ensures { old(a.label) > 0 }",
            "return 0",
            "declared int, float or bool",
        ),
        (
            "&mut Account",
            "ensures { old(a.small) > 0 }",
            "return 0",
            "declared int, float or bool",
        ),
        (
            "&mut Account",
            "ensures { old(a.missing) > 0 }",
            "return 0",
            "declared int, float or bool",
        ),
        (
            "&mut Account",
            "ensures { a.balance == old(a.balance) }",
            "a = a; return 0",
            "cannot be rebound",
        ),
    ] {
        let src = format!("struct Account {{ balance: int, label: string, small: i32 }}\nfunc int f(a: {ty}) {clause} {{ {body} }}");
        let rust = transpile(&src);
        assert!(
            rust.contains("compile_error!") && rust.contains(expected),
            "{src}\n{rust}"
        );
    }
}

#[test]
fn field_observations_do_not_bypass_an_invariant_wrapper() {
    let named_field = transpile_invariant_fixture("invariant: int");
    assert!(!named_field.contains("compile_error!"), "{named_field}");
    let checked_struct = transpile_invariant_fixture("invariant { balance >= 0 }");
    assert!(
        checked_struct.contains("compile_error!")
            && checked_struct
                .contains("field contracts on invariant-bearing structures are not supported"),
        "{checked_struct}"
    );
}

fn transpile_invariant_fixture(member: &str) -> String {
    transpile(&format!(
        "struct Account {{ balance: int, {member} }}\nfunc int f(a: &mut Account) ensures {{ a.balance == old(a.balance) }} {{ return a.balance }}"
    ))
}
