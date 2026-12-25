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

#[test]
fn file_local_constants_assertions_and_record_introspection() {
    let input = r#"
struct User { count: int, label: string, active: bool }
comptime_const(SIZE, ct_field_count("User"))
comptime_const(TEXT, ct_field_name("User",1))
comptime_const(CAPACITY, ct_max(4,SIZE*3))
comptime_assert(SIZE==3 && ct_field_type("User","count")=="int", "layout contract")
comptime_assert(ct_has_field("User",TEXT) && !ct_has_field("User","missing"))
func main() {
    println(comptime(CAPACITY)==9)
    println(comptime(TEXT)=="label")
    println(comptime(ct_type(SIZE))=="int")
}
"#;
    let lowered = lower_source(input).unwrap();
    assert!(!lowered.contains("comptime_const"));
    assert!(!lowered.contains("comptime_assert"));
    assert!(lowered.contains("9"));
    assert!(parse_program(&lowered).errors.is_empty(), "{lowered}");
    assert_eq!(input.lines().count(), lowered.lines().count());
    assert!(mikasa_syntax::program::parse_diagnostics(input)
        .errors
        .is_empty());
}

#[test]
fn meta_forms_respect_macro_and_config_expansion() {
    let source = r##"
#[config(windows)]
comptime_const(BASE, 1)
#[config(unix)]
comptime_const(BASE, 7)
macro meta_record(name: ident) { struct $name { flag: bool } }
meta_record!(Info)
macro check_layout(name: expr) { comptime_assert(ct_field_count($name)==1) }
check_layout!("Info")
func main() { println(comptime(BASE)==7) }
"##;
    let selected = filter_source(
        source,
        ConfigTarget::new("linux", "x86_64", "unix", "native"),
    )
    .unwrap();
    let expanded = mikasa_syntax::macros::expand_source(&selected).unwrap();
    let lowered = lower_source(&expanded.source).unwrap();
    assert!(!lowered.contains("comptime_assert"));
    assert!(parse_program(&lowered).errors.is_empty(), "{lowered}");
}

#[test]
fn rejects_invalid_meta_forms_with_original_spans() {
    for (source, reason) in [
        ("comptime_const(N,1)\ncomptime_const(N,2)", "duplicate"),
        ("comptime_const(N,N+1)", "unknown compile-time constant"),
        ("comptime_const(lowercase,1)", "pure scalar"),
        (
            "comptime_assert(false, \"layout mismatch\")",
            "layout mismatch",
        ),
        ("comptime_assert(0)", "expected a boolean"),
        ("comptime_assert(true,2)", "message must be a string"),
        ("func main() { comptime_assert(true) }", "standalone"),
        ("mut n = comptime_const(N,2)", "standalone"),
        (
            "comptime(ct_field_count(\"Unknown\"))",
            "unknown, ambiguous",
        ),
        (
            "struct T { x: int }\ncomptime(ct_field_name(\"T\",1))",
            "out of bounds",
        ),
        (
            "struct T { x: int }\ncomptime(ct_field_type(\"T\",\"missing\"))",
            "unknown field",
        ),
        (
            "struct T { x: int }\nstruct T { y: int }\ncomptime(ct_field_count(\"T\"))",
            "unknown, ambiguous",
        ),
    ] {
        let error = lower_source(source).unwrap_err();
        assert!(error.message.contains(reason), "{source}: {error:?}");
        assert!(source
            .get(error.span.start as usize..error.span.end as usize)
            .is_some());
    }
    let typo = lower_source("comptime_const(CAPACITY,16)\ncomptime(CAPCITY)").unwrap_err();
    assert!(typo.message.contains("did you mean CAPACITY?"), "{typo:?}");
    let source = "/// meta contract\ncomptime_assert(false, \"layout mismatch\")\nfunc main() {}";
    let checked = mikasa_syntax::program::parse_diagnostics(source);
    assert_eq!(checked.errors.len(), 1);
    assert!(checked.errors[0].message.contains("layout mismatch"));
    assert_eq!(
        &source[checked.errors[0].span.start as usize..checked.errors[0].span.end as usize],
        "comptime_assert(false, \"layout mismatch\")"
    );
}

#[test]
fn grown_replacements_keep_original_source_mapping() {
    let source="comptime_const(LABEL, \"abcdefghijklmnopqrstuvwxyz\")\nfunc main() { println(comptime(LABEL)); println(99) }";
    let lowered = mikasa_syntax::comptime::lower_source_mapped(source).unwrap();
    let after = lowered.source.find("println(99)").unwrap() as u32;
    let original = source.find("println(99)").unwrap() as u32;
    assert_eq!(
        lowered.original_span(mikasa_syntax::ast::Span::new(after, after + 11)),
        mikasa_syntax::ast::Span::new(original, original + 11)
    );
    assert_eq!(folded(r#"ct_len("é😀")"#), Literal::Int(2));
    assert_eq!(folded(r#"ct_bytes("é😀")"#), Literal::Int(6));
}
