//! Conservative Rust emission for a two-owner read-only slice projection.
use mikasa_parser::Parser;
use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

fn transpile(source: &str) -> String {
    Parser::new(Tokenizer::new(source.to_owned()).into_tokens()).parse()
}

#[test]
fn binds_both_possible_owners_and_only_those_owners() {
    for (mika, rust) in [("int", "i64"), ("bool", "bool")] {
        let source = format!(
            "func &[{mika}] choose(a: &Vec<{mika}>, b: &Vec<{mika}>, left: bool, lo: usize, hi: usize) {{
    if left {{ return &a[lo..hi] }} else {{ return &b[lo..hi] }}
}}"
        );
        let emitted = transpile(&source);
        assert!(emitted.contains("fn choose<'__mika_slice>"), "{emitted}");
        for owner in ["a", "b"] {
            assert!(
                emitted.contains(&format!("{owner}: &'__mika_slice Vec<{rust}>")),
                "{emitted}"
            );
        }
        assert!(
            emitted.contains(&format!("-> &'__mika_slice [{rust}]")),
            "{emitted}"
        );
    }
}

#[test]
fn never_guesses_for_mutable_mixed_ambiguous_or_foreign_projections() {
    for (b, condition, left, right) in [
        ("&mut Vec<int>", "flag", "a[0..1]", "b[0..1]"),
        ("&Vec<bool>", "flag", "a[0..1]", "b[0..1]"),
        ("&Vec<int>", "!flag", "a[0..1]", "b[0..1]"),
        ("&Vec<int>", "flag", "a[0..1]", "a[0..1]"),
        ("&Vec<int>", "flag", "a[0..1]", "c[0..1]"),
        ("&Vec<int>", "flag", "a[0..=1]", "b[0..1]"),
    ] {
        let source = format!(
            "func &[int] choose(a: &Vec<int>, b: {b}, flag: bool) {{
    if {condition} {{ return &{left} }} else {{ return &{right} }}
}}"
        );
        let emitted = transpile(&source);
        assert!(!emitted.contains("'__mika_slice"), "{emitted}");
    }
}
