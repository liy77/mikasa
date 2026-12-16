#![forbid(unsafe_code)]

use mikasa_syntax::{
    comptime::lower_source,
    config::{filter_source, ConfigTarget},
    expr::{parse_expr, ExprKind, Literal, Stmt, StrPart},
    program::{parse_program, Item},
};
use std::borrow::Cow;

fn folded(inner: &str) -> Literal {
    let original = format!("comptime({inner})");
    let lowered = lower_source(&original).unwrap();
    let (expr, errors) = parse_expr(&lowered);
    assert!(errors.is_empty(), "{lowered:?}: {errors:?}");
    let expr = expr.unwrap();
    match expr.kind {
        ExprKind::Literal(v) => v,
        ExprKind::Unary { expr, .. } => match expr.kind {
            ExprKind::Literal(Literal::Int(v)) => Literal::Int(-v),
            _ => panic!("nonliteral result: {expr:?}"),
        },
        _ => panic!("nonliteral result: {expr:?}"),
    }
}

#[test]
fn arithmetic_and_typed_scalar_values_follow_mikasa_precedence() {
    assert_eq!(folded("2 + 3 * 4"), Literal::Int(14));
    assert_eq!(folded("(3 & 6) | 8 ^ 4"), Literal::Int(14));
    assert_eq!(folded("comptime(7) + comptime(6 * 5)"), Literal::Int(37));
    assert_eq!(folded("-7 / 2"), Literal::Int(-3));
    assert_eq!(folded("!false && (3 > 2)"), Literal::Bool(true));
    assert_eq!(folded("1 + 1 == 2"), Literal::Bool(true));
    assert_eq!(folded("-9223372036854775808"), Literal::Int(i64::MIN));
    assert_eq!(folded("-9223372036854775807 - 1"), Literal::Int(i64::MIN));
    assert_eq!(
        folded(r#""β" + "\u{1f680}\x24foo" + "\n""#),
        Literal::Str(mikasa_syntax::expr::StrTemplate {
            parts: vec![StrPart::Lit("β🚀$foo\n".into())]
        })
    );
}

#[test]
fn boolean_and_conditional_paths_short_circuit_but_are_all_typechecked() {
    assert_eq!(folded("false && (1 / 0 == 0)"), Literal::Bool(false));
    assert_eq!(
        folded("true || (-9223372036854775808 / -1 == 0)"),
        Literal::Bool(true)
    );
    assert_eq!(folded("if false { 1 / 0 } else { 7 }"), Literal::Int(7));
    assert_eq!(folded("if !(false) { 16 } else { 17 }"), Literal::Int(16));
    assert_eq!(
        folded("if true { 8 } else if true { 9 } else { 10 }"),
        Literal::Int(8)
    );
    assert_eq!(folded("true ? 42 : 1 / 0"), Literal::Int(42));
    for invalid in [
        "comptime(false && 1)",
        "comptime(true || read_file(\"secret\"))",
        "comptime(if true { 2 } else { false })",
        "comptime(if true { 2 } else { variable })",
        "comptime(if true { 2 })",
    ] {
        let error = lower_source(invalid).unwrap_err();
        assert!(
            error.message.contains("pure scalar") || error.message.contains("operand types"),
            "{invalid}: {error:?}"
        );
    }
}

#[test]
fn rejects_overflow_zero_division_runtime_code_and_recovery_nodes() {
    for input in [
        "comptime(9223372036854775807 + 1)",
        "comptime(-9223372036854775808 / -1)",
        "comptime(-9223372036854775808 % -1)",
        "comptime(-(-9223372036854775808))",
        "comptime(123456789012345 * 123456789012345)",
    ] {
        let error = lower_source(input).unwrap_err();
        assert!(error.message.contains("overflow"), "{input}: {error}");
    }
    let input = "func f() { println(comptime(42 % 0)) }";
    let error = lower_source(input).unwrap_err();
    assert!(error.message.contains("division by zero"));
    assert_eq!(
        &input[error.span.start as usize..error.span.end as usize],
        "0"
    );
    for invalid in [
        "comptime()",
        "comptime(9223372036854775808)",
        "comptime(foo.bar)",
        "comptime(file::read())",
        "comptime(1 = 2)",
        "comptime(println(\"hello\"))",
        "comptime(1 2)",
        "comptime(1;\n)",
        "comptime(comptime!(7))",
        "comptime(true & &false)",
        "comptime((1])",
        "comptime(1 +",
        "comptime(1, 2)",
        "comptime(1.25)",
        "comptime(\"$\u{7b}call()}\")",
        "comptime(b\"bytes\")",
        "comptime('x')",
        "comptime(\"\\xzz\")",
    ] {
        assert!(lower_source(invalid).is_err(), "silently folded {invalid}");
    }
}

#[test]
fn disabled_cfg_and_non_marker_occurrences_do_not_get_evaluated() {
    let linux = ConfigTarget::new("linux", "x86_64", "unix", "native");
    let input = r##"
#[config(windows)]
func other() { println(comptime(bad(1))) }
#[config(unix)]
func int ok() { return comptime(6 * 7) }
"##;
    let selected = filter_source(input, linux).unwrap();
    let out = lower_source(&selected).unwrap();
    assert!(!out.contains("bad"));
    assert!(out.contains("42"));

    let ordinary = r##"
/// comptime(println("not parsed"))
func comptime() {}
func int comptime() { return 0 }
func<T> comptime() {}
#[doc = "comptime(1)"]
func f() {
    println("comptime(call())")
    println(r#"comptime(won't)\n"#)
    /* comptime(commented()) */
    obj.comptime(bar())
    obj?.comptime(bar())
    pkg::comptime(bar())
}
"##;
    assert!(matches!(lower_source(ordinary), Ok(Cow::Borrowed(_))));
    assert!(matches!(
        lower_source("func main() {}"),
        Ok(Cow::Borrowed(_))
    ));
}

#[test]
fn retains_lines_markers_and_structure_when_lowering_inside_a_statement() {
    let input = "func int f() {\r\n  return comptime(\r\n    2 +\r\n    3\r\n  ) + 1\r\n}\r\n";
    let lowered = lower_source(input).unwrap();
    assert_eq!(input.len(), lowered.len());
    assert_eq!(input.find("+ 1"), lowered.find("+ 1"));
    assert_eq!(
        input.match_indices(['\r', '\n']).collect::<Vec<_>>(),
        lowered.match_indices(['\r', '\n']).collect::<Vec<_>>()
    );
    let parsed = parse_program(&lowered);
    assert!(parsed.errors.is_empty(), "{parsed:?}");
    assert!(matches!(
        &parsed.items[..],
        [Item::Function { body, .. }]
            if matches!(&body.stmts[..], [Stmt::Return { value: Some(e), .. }]
                if matches!(&e.kind, ExprKind::Binary { .. }))
    ));
    let grows = "comptime(\n9999\n*\n9999\n*\n9999\n*\n9999\n)";
    let growth = lower_source(grows).unwrap();
    assert!(growth.contains("9996000599960001"));
    assert_eq!(growth.lines().count(), grows.lines().count());
}

#[test]
fn bounds_input_token_count_and_recursion_before_evaluation() {
    for expression in [
        "(".repeat(35) + "1" + &")".repeat(35),
        "1+".repeat(70) + "1",
        format!("\"{}\"", "x".repeat(4100)),
        "!".repeat(80) + "false",
    ] {
        let error = lower_source(&format!("comptime({expression})")).unwrap_err();
        assert!(
            error.message.contains("limit") || error.message.contains("deep"),
            "{error:?}"
        );
    }
}
