use mikasa_syntax::{
    capabilities::{check_source, prepare_source, prepare_sources, strip_declarations},
    config::{filter_source, ConfigTarget},
};
use std::borrow::Cow;

fn reject(source: &str, text: &str) {
    let err = check_source(source).expect_err(source);
    assert!(
        err.message.contains(text),
        "wanted {text:?}; {err:?}\nsource: {source}"
    );
}

#[test]
fn opt_in_does_not_parse_or_alter_ordinary_sources() {
    for source in [
        "func main() { external_call() }",
        "// #[needs(needs)]\nfunc main() { external_call() }",
        "func main() { println(\"#[needs()]\") }",
    ] {
        assert!(matches!(prepare_source(source).unwrap(),Cow::Borrowed(s) if s==source));
    }
}

#[test]
fn strips_annotated_pure_and_io_functions_preserving_exact_source_positions() {
    let source = "// português 🚀\r\n#[needs()]\r\nfunc int add(a: int, b: int) { return a + b }\r\n#[needs(io,)]\r\nfunc main() { println!(\"{}\", add(2, 3)) }";
    let masked = prepare_source(source).unwrap();
    assert_eq!(source.len(), masked.len());
    assert_eq!(source.find("func main"), masked.find("func main"));
    assert!(!masked.contains("#[needs"));
    assert!(masked.starts_with("// português 🚀\r\n"));
    for (a, b) in source.bytes().zip(masked.bytes()) {
        if matches!(a, b'\n' | b'\r') {
            assert_eq!(a, b)
        }
    }
}

#[test]
fn restrictions_propagate_through_forward_calls_and_recursive_cycles() {
    let source = "#[needs()] func int f(n: int) { return g(n) }\nfunc int g(n: int) { if n > 0 { return f(n-1) } else { return 3 } }";
    check_source(source).unwrap();
    let source = "#[needs()] func int f(n: int) { return g(n) }\nfunc int g(n: int) { if n > 0 { return f(n-1) }; eprintln!(\"effect\"); return 3 }";
    let err = check_source(source).unwrap_err();
    assert!(err.message.contains("capability io"));
    assert!(err.message.contains("via `g`"));
    assert_eq!(err.function.as_deref(), Some("f"));
    assert_eq!(
        &source[err.span.start as usize..err.span.end as usize],
        "#[needs()]"
    );
}

#[test]
fn explicit_standard_capabilities_do_not_imply_unlisted_ones() {
    check_source(
        "import { read } from @fs\n#[needs(fs)] func string get(p: string) { return read(p) }",
    )
    .unwrap();
    reject(
        "import { read } from @fs\n#[needs(io)] func string get(p: string) { return read(p) }",
        "capability fs",
    );
    reject("import { download } from @http_legacy\n#[needs(net)] func bool get() { return download(\"https://example.test\",\"destination\") }","capability fs");
    check_source("import { download } from @http_legacy\n#[needs(net, fs)] func bool get() { return download(\"https://example.test\",\"destination\") }").unwrap();
    reject(
        "import { run } from @std\n#[needs(process)] func string get() { return run(\"ignored\") }",
        "capability io, fs, net, time, env",
    );
}

#[test]
fn opaque_and_ambiguous_calls_are_errors_even_if_capabilities_are_allowed() {
    reject("import { read } from local_external\n#[needs(io,fs,net,process,time,env)] func int f() { return read() }","opaque imported call");
    reject(
        "#[needs(io)] func f() { pretend() }",
        "unknown or opaque call",
    );
    reject(
        "#[needs(io)] func f() { SomeModule::something() }",
        "opaque method",
    );
    reject(
        "#[needs(io)] func f(n: int) { n.method() }",
        "opaque method",
    );
    reject(
        "#[needs(io)] func f() { helper!() }\nfunc helper() {}",
        "opaque",
    );
    reject(
        "#[needs(io)] func f() { helper() }\nfunc helper() {}\nfunc helper() {}",
        "ambiguous",
    );
    reject(
        "import { read } from @fs\n#[needs(fs)] func f() { read(\"x\") }\nfunc read(p: string) {}",
        "ambiguous",
    );
    reject(
        "#[needs()] func f(helper: int) { helper() }\nfunc helper() {}",
        "shadowed",
    );
    reject(
        "#[needs()] func f() { println = |a| a; println(1) }",
        "opaque",
    );
    reject(
        "#[needs()] func f() { helper() }\nunsafe func helper() {}",
        "unsafe function",
    );
    reject(
        "#[needs()] func f() { helper(1) }\nfunc helper(n: int = println(7)) {}",
        "parameter default",
    );
}

#[test]
fn effects_in_interpolation_branches_and_defer_are_not_missed() {
    reject("#[needs()] func string f() { return \"v=${helper()}\" }\nfunc int helper() { print(7); return 1 }", "capability io");
    reject(
        "#[needs()] func f() { if false { println(3) }; }",
        "capability io",
    );
    reject(
        "#[needs()] func f() { defer { println(3) } }",
        "capability io",
    );
    reject(
        "#[needs()] func f() { return \"v=${helper!()}\" }\nfunc int helper() { return 1 }",
        "opaque",
    );
}

#[test]
fn invalid_annotations_fail_before_execution() {
    for invalid in [
        "#[needs] func main() {}",
        "#[needs(missing)] func main() {}",
        "#[needs(io, io)] func main() {}",
        "#[needs(io)\nfunc main() {}",
        "#![needs(io)] func main() {}",
        "#[needs()] import(\"missing.mika\")",
        "#[needs()] ",
        "#[needs()] fn nope() {}",
        "#[needs()] #[needs(io)] func main() {}",
        "func main() { #[needs()] func nested() {} }",
        "#[needs()] func <T> nope(a: T) {}",
    ] {
        assert!(strip_declarations(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn config_prunes_other_platform_contracts_before_analysis() {
    let source = r#"
#[config(windows)] #[needs(bogus)]
func main() {}
#[config(unix)] #[needs(io)]
func main() { println(7) }
"#;
    let linux = ConfigTarget::new("linux", "x86_64", "unix", "native");
    let selected = filter_source(source, linux).unwrap();
    check_source(&selected).unwrap();
}

#[test]
fn accepts_cross_source_mikasa_calls_and_rejects_their_effects() {
    let external = "func int separate(x: int) { return x + 4 }";
    let no_effect = "#[needs()] func int f(x: int) { return separate(x) }";
    prepare_sources([no_effect, external]).unwrap();
    let misbehaves = "func int separate(x: int) { print(x); return x }";
    let err = prepare_sources([no_effect, misbehaves]).unwrap_err();
    assert!(err.message.contains("capability io"));
    assert_eq!(err.function.as_deref(), Some("f"));
}

#[test]
fn reserved_names_with_ascii_or_unicode_prefixes_are_never_fuzzy_matched() {
    assert!(matches!(
        prepare_source("#[needsExtra()] func f() {}").unwrap(),
        Cow::Borrowed(_)
    ));
    assert!(matches!(
        prepare_source("#[needs_extra()] func f() {}").unwrap(),
        Cow::Borrowed(_)
    ));
    assert!(matches!(
        prepare_source("#[needsé()] func f() {}").unwrap(),
        Cow::Borrowed(_)
    ));
}

#[test]
fn debug_output_requires_io_in_both_spellings() {
    for call in ["dbg(1)", "dbg!(1)", "dbg()"] {
        check_source(&format!("#[needs(io)] func main() {{ {call} }}")).unwrap();
        reject(
            &format!("#[needs()] func main() {{ {call} }}"),
            "capability io",
        );
    }
}

#[test]
fn visibility_modifiers_compose_with_checked_and_js_attributes() {
    use mikasa_syntax::{
        capabilities::strip_js_exports,
        config::{filter_source, ConfigTarget},
    };
    for modifier in ["private", "pub(crate)", "pub", ""] {
        let source = format!("#[config(target_os = \"linux\")]\n#[js.export(\"sum\")]\n#[needs()]\n{modifier} func int add(a:int,b:int) {{ return a+b }}\n");
        let linux = ConfigTarget::new("linux", "x86_64", "unix", "rust");
        let windows = ConfigTarget::new("windows", "x86_64", "windows", "rust");
        let selected = filter_source(&source, linux).unwrap();
        assert_eq!(source.len(), selected.len());
        let (stripped, exports) = strip_js_exports(&selected).unwrap();
        assert_eq!(stripped.len(), source.len());
        assert_eq!(exports.len(), 1);
        assert_eq!(exports[0].function, "add");
        assert_eq!(exports[0].name, "sum");
        let (checked, decls) = strip_declarations(&stripped).unwrap();
        assert_eq!(checked.len(), source.len());
        assert_eq!(decls[0].function, "add");
        check_source(&selected).unwrap();
        let disabled = filter_source(&source, windows).unwrap();
        assert!(strip_js_exports(&disabled).unwrap().1.is_empty());
    }
    for invalid in ["pub(other)", "private(crate)", "pub(crate"] {
        let source = format!("#[needs()]\n{invalid} func int add(a:int,b:int) {{ return a+b }}");
        assert!(strip_declarations(&source).is_err(), "{source}");
    }
}
