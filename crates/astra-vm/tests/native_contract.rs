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
fn overlapping_loans_enforce_exclusivity_and_never_escape_the_block() {
    check("func main() { mut x = 3; { a = &x; b = &x; println(*a + *b) }; { r = &mut x; *r += 2; println(*r) }; x = 6 }").unwrap();
    for bad in [
        "a = &x; b = &mut x",
        "a = &mut x; b = &x",
        "a = &mut x; b = &mut x",
    ] {
        reject(
            &format!("func main() {{ mut x = 3; {bad}; println(*a) }}"),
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
            &format!("func main() {{ mut x = 3; {bad}; println(*a) }}"),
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

#[test]
fn last_use_releases_local_loans_without_an_extra_block() {
    for src in [
        "mut x = 3; r = &mut x; *r += 2; x += 1; println(x)",
        "func main() { mut x = 3; r = &x; x = *r + 2; println(x) }",
        "func main() { mut x = 3; a = &x; b = &mut x; *b = 4; c = &x; println(*c) }",
        "func main() { mut x = 3; r = &mut x; println(*r, x) }",
        "func main() { mut x = 3; r = &mut x; println(*r + x) }",
        "func main() { mut x = 3; r = &mut x; println(\"read: ${*r}\"); x++ }",
        "func main() { mut x = 3; r = &mut x; if *r > 0 { x = 7 } else { x = 1 } }",
    ] {
        check(src).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
    for src in [
        "mut x = 3; a = &mut x; x++; println(*a)",
        "func main() { mut x = 3; a = &mut x; println(x, *a) }",
        "func main() { mut x = 3; a = &mut x; println(x + *a) }",
        "func main() { mut x = 3; a = &x; x = 2; println(\"read: ${*a}\") }",
        "func int f() { mut x = 3; a = &mut x; x = 1; *a }",
    ] {
        reject(src, "while borrowed");
    }
}

#[test]
fn each_branch_tracks_its_own_continuation_and_return_edge() {
    check("func int f(flag: bool) { mut x = 3; r = &mut x; if flag { return *r } else { x = 7 }; return x }").unwrap();
    check("func int f(flag: bool) { mut x = 3; r = &x; if flag { x = 1; return x }; return *r }")
        .unwrap();
    check(
        "func main() { mut x = 3; a = &mut x; if true { println(*a); x++ } else { x = 7 }; x++ }",
    )
    .unwrap();
    check("func main() { mut x = 3; a = &mut x; y = true ? *a : x; x = y }").unwrap();
    reject(
        "func main() { mut x = 3; a = &x; if true { x++ } else { println(*a) }; println(*a) }",
        "while borrowed",
    );
    reject(
        "func main() { mut x = 3; a = &mut x; x++; if true { println(*a) } }",
        "while borrowed",
    );
    reject(
        "func main() { mut x = 3; a = &mut x; x++; y = true ? *a : 0 }",
        "while borrowed",
    );
}

#[test]
fn loop_backedges_keep_outer_loans_but_new_iterations_rebind_inner_ones() {
    for src in [
        "func main() { mut x = 3; a = &x; for i in 0..3 { println(*a); x++ } }",
        "func main() { mut x = 3; a = &x; while *a > 0 { x--; continue } }",
        "func main() { mut x = 3; a = &x; loop { println(*a); x++; continue } }",
        "func main() { mut x = 3; a = &x; loop { x++; break }; println(*a) }",
        "func main() { mut x = 3; a = &x; for i in 0..3 { loop { x++; break }; println(*a) } }",
    ] {
        reject(src, "while borrowed");
    }
    for src in [
        "func main() { mut x = 3; a = &x; for i in 0..3 { println(*a) }; x++ }",
        "func main() { mut x = 3; a = &x; for i in 0..*a { x++ } }",
        "func main() { mut x = 3; a = &x; while *a > 0 { x--; break } }",
        "func main() { mut x = 3; a = &x; loop { println(*a); x++; break } }",
        "func main() { mut x = 3; for i in 0..3 { a = &x; println(*a); x++; continue } }",
        "func main() { mut x = 3; for i in 0..3 { a = &mut x; *a += 1; println(x) } }",
    ] {
        check(src).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
}

#[test]
fn reborrowing_preserves_permissions_and_the_original_refinement() {
    check("func main() { mut x = 1; a = &mut x; b = &mut *a; c = &mut *b; *c += 2; *b += 3; *a += 4; println(x) }").unwrap();
    check("func main() { mut x = 1; a = &mut x; b = &*a; c = &*a; println(*b, *c); *a += 1; println(x) }").unwrap();
    check("func main() { mut x = 1; a = &mut x; b = &*a; println(*a, *b); x++ }").unwrap();
    reject(
        "func main() { mut x = 1; a = &mut x; b = &*a; c = &x; println(*b, *c) }",
        "conflicting loan",
    );
    reject(
        "func main() { mut x = 1; a = &mut x; b = &mut *a; c = &*b; println(x); println(*c) }",
        "while borrowed",
    );
    reject(
        "func main() { mut x = 1; a = &mut x; b = &mut *a; c = &*b; println(*a); println(*c) }",
        "while reborrowed",
    );
    for (src, expected) in [
        ("a = &x; b = &mut *a", "mutably reborrow shared"),
        ("a = &mut x; b = &*a; *b = 3", "shared loan"),
        (
            "a = &mut x; b = &*a; *a = 3; println(*b)",
            "while reborrowed",
        ),
        (
            "a = &mut x; b = &mut *a; println(*a); *b = 3",
            "while reborrowed",
        ),
        (
            "a = &mut x; b = &mut *a; c = &mut *a; println(*b)",
            "conflicting loan",
        ),
        (
            "a = &mut x; b = &mut *a; x++; println(*b)",
            "while borrowed",
        ),
        ("a = &mut x; x++; b = &mut *a; *b += 1", "while borrowed"),
        (
            "a = &mut x; b = &mut *a; c = &mut *b; *a += 1; println(*c)",
            "while reborrowed",
        ),
        ("a = &*x", "not a local loan"),
        ("a = &mut x; b = &mut *a; println(b)", "cannot escape"),
    ] {
        reject(&format!("func main() {{ mut x = 1; {src} }}"), expected);
    }
    reject(
        "func main() { mut x: Positive = 1; a = &mut x; b = &mut *a; *b = 0 }",
        "cannot prove",
    );
}

#[test]
fn reference_parameter_calls_preserve_aliasing_and_effect_constraints() {
    let defs = "        func int read(a: &int, b: &int) { return *a + *b }\n        func bump(a: &mut int, b: &int, step: int) { *a += *b + step }\n";
    for body in [
        "mut x = 1; y = 2; bump(&mut x, &y, 3); println(read(&x, &x))",
        "mut x = 1; y = 2; a = &mut x; bump(&mut *a, &y, 3); *a += 1",
        "mut x = 1; y = 2; a = &x; println(read(&*a, &*a)); x++",
    ] {
        let src = format!("{defs}func main() {{ {body} }}");
        check(&src).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
    for (body, message) in [
        ("mut x = 1; bump(&mut x, &x, 3)", "conflicting loan"),
        ("mut x = 1; y = 2; bump(&mut x, &y, x)", "while borrowed"),
        (
            "mut x = 1; y = 2; bump(&mut x, &y, { y = 4; 3 })",
            "while borrowed",
        ),
        (
            "x = 1; y = 2; bump(&mut x, &y, 3)",
            "mutably borrow immutable",
        ),
        (
            "mut x = 1; y = 2; a = &x; bump(&mut *a, &y, 3)",
            "mutably reborrow shared",
        ),
        (
            "mut x = 1; y = 2; a = &x; bump(&mut x, &y, 3); println(*a)",
            "conflicting loan",
        ),
        ("mut x = 1; y = 2; bump(&x, &y, 3)", "explicit `&mut place`"),
        (
            "mut x = 1; y = 2; bump(x + 0, &y, 3)",
            "explicit `&mut place`",
        ),
        ("x = 1; println(read(&x))", "expects 2 arguments"),
        (
            "mut x: Positive = 1; y = 2; bump(&mut x, &y, 3)",
            "cannot prove",
        ),
    ] {
        reject(&format!("{defs}func main() {{ {body} }}"), message);
    }
    reject("func int bad(ref: &int) { return ref }", "cannot escape");
    reject(
        "func int bad(ref: &int) { *ref = 4; return *ref }",
        "cannot write through shared loan",
    );
    reject(
        "func bad(left: &mut int, right: &mut int) {}",
        "at most one mutable reference",
    );
    reject(
        "func int bad(ref: &mut int) { return *ref }",
        "must return void",
    );
    reject(
        "func bad(ref: &mut string) {}",
        "native reference parameters",
    );
    reject("func main(ref: &str) {}", "main cannot borrow");
    reject("func main(ref: &int) {}", "main cannot borrow");
    reject(
        "func IO<void> loud(r: &int) { println(*r) }\nfunc Pure<void> silent(r: &int) { loud(&*r) }",
        "Pure function `silent` can perform IO",
    );
}

#[test]
fn compound_guard_refines_only_guaranteed_immutable_facts() {
    for guard in [
        "-2 <= n && n < 3",
        "!(n < -2 || 3 <= n)",
        "2 >= n && -3 < n",
    ] {
        check(&format!(
            "func IntRange<-2,2> bound(n: int) {{ if {guard} {{ return n }} else {{ return 0 }} }}"
        ))
        .unwrap();
    }
    check(
        "func IntRange<1,12> month(n: int) { if n < 1 || n > 12 { return 1 } else { return n } }",
    )
    .unwrap();
    check("func IntRange<-9223372036854775808,-9223372036854775808> low(n: int) { if n <= -9223372036854775808 { return n } else { return -9223372036854775808 } }").unwrap();
    check("func IntRange<9223372036854775807,9223372036854775807> high(n: int) { if 9223372036854775807 <= n { return n } else { return 9223372036854775807 } }").unwrap();
    check("func Positive sum(a: int, b: int) { if a > 0 && b == 0 { return a + b } else { return 1 } }").unwrap();
    for src in [
        "func IntRange<1,12> bad(n: int) { if n >= 1 || n <= 12 { return n } else { return 1 } }",
        "func IntRange<1,12> bad(n: int) { if n < 1 && n > 12 { return 1 } else { return n } }",
        "func IntRange<1,12> bad(n: int) { if n >= 1 && n <= 12 { return n }; return n }",
        "func Positive bad(n: int) { mut x = n; if 0 < x && x <= 12 { x = 0; return x } else { return 1 } }",
        "func Positive bad(n: int) { if n > 9223372036854775807 { return n } else { return 1 } }",
    ] { reject(src, "return value"); }
}

#[test]
fn borrow_explanation_uses_the_checkers_conflict_and_cfg_witness() {
    use astra_vm::native_contract::explain_borrow;
    for (src, loan, live) in [
        (
            "func main() { mut x = 1; a = &mut x; x++; println(*a) }",
            "a",
            "a",
        ),
        (
            "func main() { mut x = 1; a = &mut x; b = &*a; println(x); println(*b) }",
            "a",
            "b",
        ),
        (
            "func main() { mut x = 1; a = &x; while *a > 0 { x--; continue } }",
            "a",
            "a",
        ),
    ] {
        let tokens = mikasa_syntax::tokenizer::tokenizer::Tokenizer::source_tokens(src)
            .map(|(mut token, range)| {
                if let Some(location) = &mut token.location_data {
                    location.range = (range.start, range.end);
                }
                token
            })
            .collect();
        let p = mikasa_syntax::program::parse_tokenized(src, tokens);
        let d = explain_borrow(&p).unwrap().unwrap();
        assert_eq!(d.message, prepare(&p).unwrap_err());
        assert_eq!(
            (d.owner.as_str(), d.loan.as_str(), d.live_loan.as_str()),
            ("x", loan, live)
        );
        let w = d.witness.unwrap();
        assert_eq!(&src[w.start as usize..w.end as usize], format!("*{live}"));
        assert!(
            src[d.origin.start as usize..d.origin.end as usize].contains(&format!("{loan} = &"))
        );
        assert_eq!(
            &src[d.conflict.start as usize..d.conflict.end as usize],
            "x"
        );
    }
    let ok = parse_program("func main() { mut x = 1; a = &x; while *a > 0 { x--; break } }");
    assert!(explain_borrow(&ok).unwrap().is_none());
    let unrelated = parse_program("func main() { x = 1; x = 2 }");
    assert_eq!(
        explain_borrow(&unrelated).unwrap_err(),
        prepare(&unrelated).unwrap_err()
    );
}

#[test]
fn lowers_records_options_methods_and_field_contracts() {
    for src in [
        "struct Point { x: int, y: int }\nfunc Point origin() { return Point { x: 3, y: 4 } }\nfunc main() { p = origin(); println(p.x, p.y) }",
        "func Option<int> maybe(x: int) { if x > 0 { return Some(x) } return None }\nfunc main() { match maybe(4) { Some(v) => println(v), None => println(0) } }",
        "struct Account { balance: int }\nfunc int credit(account: &mut Account, amount: int)\n    ensures { account.balance == old(account.balance) + amount }\n{ account.balance = account.balance + amount; return account.balance }\nfunc main() { mut account = Account { balance: 7 }; println(credit(&mut account, 5)) }",
        "struct Item { quantity: int }\nfunc int quantity_or_zero(item: Option<Item>) { quantity = item?.quantity; return quantity ?? 0 }\nfunc main() { println(quantity_or_zero(Some(Item { quantity: 5 }))); println(quantity_or_zero(None)) }",
        "class Counter {\n    value: i32\n    Counter(initial: i32) { self.value = initial }\n    i32 get() { return self.value }\n    void add(mut self, amount: i32) { self.value = self.value + amount }\n}\nfunc main() { mut counter = Counter::new(40); counter.add(2); println(counter.get()) }",
    ] {
        check(src).unwrap_or_else(|err| panic!("{src}: {err}"));
    }
    reject("unsafe func main() { println(1) }", "unsafe");
}

#[test]
fn contracts_read_the_length_of_vectors() {
    check(
        r#"
        func Vec<int> cut(v: &Vec<int>, first: int, end: int)
            requires { first >= 0 && end <= v.len() }
            ghost { size = v.len() }
            ensures { result.len() == end - first && result.len() <= size }
        {
            mut out = [0]
            out.truncate(0)
            mut i = first
            if first == end { return out }
            while i < end {
                out.push(v[i])
                i = i + 1
            }
            return out
        }
        func void main() {
            v = [1, 2, 3]
            part = cut(&v, 1, 3)
            println(part.len())
        }"#,
    )
    .unwrap();
    reject(
        "func int f(x: int) requires { x.len() > 0 } { return x }\nfunc void main() { println(f(1)) }",
        "needs a vector",
    );
}

#[test]
fn only_the_function_result_meets_its_ensures() {
    check(
        r#"
        func Vec<int> marks(v: &Vec<int>)
            ensures { result.len() == v.len() }
        {
            mut out = [0]
            out.truncate(0)
            mut i = 0
            while i < v.len() {
                if v[i] > 1 { out.push(1) } else { out.push(0) }
                i = i + 1
            }
            return out
        }
        func void main() {
            v = [1, 2, 3]
            m = marks(&v)
            println(m.len())
        }"#,
    )
    .unwrap();
}
