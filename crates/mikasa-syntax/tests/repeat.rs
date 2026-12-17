//! Contextual counted loops use the existing checked range AST.
use mikasa_syntax::{
    expr::{parse_stmts, ExprKind, Literal, Pattern, Stmt},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};

#[test]
fn repeat_lowers_to_a_range_with_one_count_expression_and_no_binding() {
    let (body, errors) = parse_stmts("repeat rounds(2) + 1 { tick() }");
    assert!(errors.is_empty(), "{errors:?}");
    let [Stmt::For {
        pattern: Pattern::Wildcard,
        iter,
        body,
        ..
    }] = &body.stmts[..]
    else {
        panic!("expected a counted loop: {body:?}");
    };
    let ExprKind::Range {
        start,
        end,
        inclusive: false,
    } = &iter.kind
    else {
        panic!("expected an exclusive range: {iter:?}");
    };
    assert!(matches!(start.kind, ExprKind::Literal(Literal::Int(0))));
    let ExprKind::Binary { lhs, rhs, .. } = &end.kind else {
        panic!("unexpected count: {end:?}");
    };
    assert!(matches!(lhs.kind, ExprKind::Call { .. }));
    assert!(matches!(rhs.kind, ExprKind::Literal(Literal::Int(1))));
    assert!(body.tail.is_some() || !body.stmts.is_empty());
}

#[test]
fn contextual_repeat_preserves_call_sites_names_literals_and_offsets() {
    let source = concat!(
        "func int repeat(n: int) { return n }\r\n",
        "func main() {\r\n",
        "    repeat(3); repeat (4);\r\n",
        "    repeat (some_fn())\r\n",
        "    { tick() }\r\n",
        "    repeat = 5;\r\n",
        "    if repeat (2) > 1 { println(\"π repeat 2 {\") }\r\n",
        "    foo.repeat(4); // repeat 5 {\r\n",
        "    repeat repeat(2) { repeat 3 { tick() } }\r\n",
        "}\r\n",
    );
    let marked: Vec<_> = Tokenizer::source_tokens(source)
        .filter(|(t, _)| t.kind == TokenKind::For)
        .map(|(t, range)| {
            assert_eq!(&source[range.clone()], "repeat");
            assert_eq!(t.value, "repeat");
            range.start
        })
        .collect();
    assert_eq!(
        marked,
        [
            source.find("repeat repeat").unwrap(),
            source.find("repeat 3 {").unwrap()
        ]
    );
    for src in [
        "repeat(2)",
        "repeat (3)",
        "repeat (some_fn())",
        "n = repeat(2)",
        "repeat = 4",
        "s.repeat(4)",
    ] {
        let (body, errors) = parse_stmts(src);
        assert!(errors.is_empty(), "{src}: {errors:?}");
        assert!(
            !body
                .stmts
                .iter()
                .any(|stmt| matches!(stmt, Stmt::For { .. })),
            "{src}: {body:?}"
        );
    }
}
