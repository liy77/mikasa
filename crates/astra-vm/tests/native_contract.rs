//! These tests parse real Mikasa, not a hand-constructed mock AST.
use astra_vm::native_contract::prepare;
use mikasa_syntax::{
    expr::{ExprKind, Stmt, Type},
    program::{parse_program, Item, Program},
};

fn check(src: &str) -> Result<Program, String> {
    let program = parse_program(src);
    assert!(program.errors.is_empty(), "{src}: {:?}", program.errors);
    prepare(&program)
}

fn reject(src: &str, expected: &str) {
    let err = check(src).expect_err(src);
    assert!(
        err.contains(expected),
        "{src}: {err}, expected {expected:?}"
    );
}

#[test]
fn lowers_the_native_readme_example_without_changing_the_source_ast() {
    let source = r#"
        func Pure<IntRange<1,11>> next(x: IntRange<0,10>) {
            return x + 1
        }
        func IO<void> main() {
            mut result = next(4)
            {
                alias = &mut result;
                *alias = *alias + 1
            }
            println(result)
        }"#;
    let original = parse_program(source);
    let checked = prepare(&original).unwrap();
    let Item::Function {
        return_type,
        params,
        ..
    } = &checked.items[0]
    else {
        panic!()
    };
    assert_eq!(return_type, &Some(Type::Int));
    assert_eq!(params[0].ty, Some(Type::Int));
    let Item::Function {
        return_type, body, ..
    } = &checked.items[1]
    else {
        panic!()
    };
    assert_eq!(return_type, &Some(Type::Unit));
    let Stmt::BlockStmt(block) = &body.stmts[1] else {
        panic!()
    };
    let ExprKind::Assign { target, value, .. } = &block.tail.as_ref().unwrap().kind else {
        panic!()
    };
    assert_eq!(target.kind, ExprKind::Ident("result".into()));
    let ExprKind::Binary { lhs, .. } = &value.kind else {
        panic!()
    };
    assert_eq!(lhs.kind, ExprKind::Ident("result".into()));
    let Item::Function { return_type, .. } = &original.items[0] else {
        panic!()
    };
    assert!(matches!(return_type, Some(Type::Named(_, _))));
}

#[test]
fn refinement_checks_all_arguments_results_and_writes() {
    check("func IntRange<-10,10> scale(n: IntRange<-5,5>) { return n * -2 }\nfunc main() { a: IntRange<-10,10> = scale(5) }").unwrap();
    reject(
        "func int f(x: Positive) { return x }\nfunc main() { f(0) }",
        "argument",
    );
    reject("func Positive wrong() { return 0 }", "return value");
    reject("func Positive wrong() { 0 }", "function result");
    reject(
        "func Positive wrong(x: int) { if x > 0 { return x } }",
        "function result",
    );
    reject("func main() { x: IntRange<4,2> = 3 }", "ordered");
    reject(
        "func main() { mut x: IntRange<0,5> = 1; x = 6 }",
        "cannot prove",
    );
    reject(
        "func main() { mut x: IntRange<0,5> = 1; x += 1 }",
        "cannot prove",
    );
    reject(
        "func main() { mut x: Positive = 1; { r = &mut x; *r = 0 } }",
        "cannot prove",
    );
}

#[test]
fn refinement_does_not_trust_overflow_or_unproved_mutable_facts() {
    reject(
        "func main() { x: NonNegative = 9223372036854775807 + 1 }",
        "cannot prove",
    );
    reject(
        "func main() { x: Positive = -(-9223372036854775808) }",
        "cannot prove",
    );
    reject(
        "func main() { mut x = 3; if true { x = 0 }; y: Positive = x }",
        "cannot prove",
    );
    reject(
        "func main() { mut x = 3; if x > 0 { x = 0; y: Positive = x } }",
        "cannot prove",
    );
    let literal = parse_program("func main() { x: IntRange<0,0> = 18446744073709551616 }");
    assert!(prepare(&literal).unwrap_err().contains("out-of-range"));
}

#[test]
fn comparison_facts_are_local_to_the_branch() {
    check("func Positive positive(n: int) { if n > 0 { return n } else { return 1 } }").unwrap();
    check("func NonNegative clamp(n: int) { if n < 0 { return 0 } else { return n } }").unwrap();
    reject(
        "func Positive wrong(n: int) { if n > 0 { return n }; return n }",
        "cannot prove",
    );
    reject(
        "func Positive wrong(n: int) { if n > 0 { return 1 } else { return n } }",
        "cannot prove",
    );
}

#[test]
fn pure_blocks_transitive_io_including_cycles_and_string_interpolation() {
    reject("func Pure<int> first() { return second() }\nfunc int second() { println(0); return first() }","Pure function `first`");
    reject(
        "func Pure<int> add() { return later() }\nfunc IO<int> later() { return 3 }",
        "perform IO",
    );
    reject("func Pure<string> text() { return \"value: ${loud()}\" }\nfunc int loud() { eprintln(2); return 2 }","perform IO");
    check("func Pure<int> a() { return b() }\nfunc int b() { return a() }\nfunc IO<void> main() { println(1) }").unwrap();
}

#[test]
fn lexical_loans_enforce_exclusivity_and_expire_at_the_end_of_the_block() {
    check("func main() { mut x = 3; { a = &x; b = &x; println(*a + *b) }; { r = &mut x; *r += 2; println(*r) }; x = 6 }").unwrap();
    for bad in [
        "a = &x; b = &mut x",
        "a = &mut x; b = &x",
        "a = &mut x; b = &mut x",
    ] {
        reject(
            &format!("func main() {{ mut x = 3; {bad} }}"),
            "conflicting loan",
        );
    }
    for bad in [
        "a = &x; x = 9",
        "a = &x; x += 9",
        "a = &x; x++",
        "a = &mut x; println(x)",
    ] {
        reject(
            &format!("func main() {{ mut x = 3; {bad} }}"),
            "while borrowed",
        );
    }
    reject("func main() { x = 3; a = &mut x }", "immutable");
    reject("func main() { mut x = 3; a = &x; *a = 5 }", "shared loan");
    reject("func int f() { x = 3; a = &x; return a }", "cannot escape");
    reject(
        "func main() { x = 3; { a = &x }; println(*a) }",
        "not a local loan",
    );
    reject(
        "func main() { x = 3; a = &x; for x in 0..3 { println(*a) } }",
        "cannot shadow",
    );
}

#[test]
fn unsafe_indirect_calls_and_raw_dereferences_are_not_a_back_door() {
    reject("unsafe func int danger() { return 3 }", "unsafe functions");
    reject("func main() { unsafe { println(1) } }", "unsafe blocks");
    reject("func main() { n = 7; println(*n) }", "not a local loan");
    reject(
        "func main() { x = 3; println(&x) }",
        "initialize a local loan",
    );
    reject("func main() { x = 3; x.read() }", "indirect calls");
}
