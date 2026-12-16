use mikasa_syntax::{
    config::{filter_source, ConfigTarget},
    program::{parse_program, ImportKind, Item},
};
use std::borrow::Cow;

const LINUX: ConfigTarget<'_> = ConfigTarget::new("linux", "x86_64", "unix", "native");
const WINDOWS: ConfigTarget<'_> = ConfigTarget::new("windows", "x86_64", "windows", "native");
const WEB: ConfigTarget<'_> = ConfigTarget::new("unknown", "wasm32", "wasm", "rust");

#[test]
fn disabled_imports_do_not_reach_the_existing_parser_or_loader() {
    let source = r#"
#[config(windows)]
import("./missing-file.mika")
#[config(target_family = "unix")]
import { a, b } from local_linux
#[config(all(unix, target_arch = "x86_64", not(backend = "vm")))]
func platform() { println(3) }
#[config(any(windows, target_arch = "wasm32"))]
func platform() { println(4) }
"#;
    let output = filter_source(source, LINUX).unwrap();
    assert!(!output.contains("missing-file"));
    let parsed = parse_program(&output);
    assert!(parsed.errors.is_empty(), "{:#?}", parsed.errors);
    assert_eq!(parsed.items.len(), 2, "{:#?}", parsed.items);
    assert!(
        matches!(&parsed.items[0],Item::Import{kind:ImportKind::Items(names),path,..} if names == &["a","b"] && path == "local_linux")
    );
    assert!(matches!(&parsed.items[1],Item::Function{name,..} if name == "platform"));

    let output = filter_source(source, WINDOWS).unwrap();
    assert!(output.contains("./missing-file.mika"));
    assert!(!output.contains("local_linux"));
    let parsed = parse_program(&output);
    assert!(matches!(
        &parsed.items[0],
        Item::Import {
            kind: ImportKind::File,
            ..
        }
    ));

    let output = filter_source(source, WEB).unwrap();
    assert!(!output.contains("./missing-file.mika"));
    assert!(output.contains("println(4)"));
    assert!(!output.contains("println(3)"));
}

#[test]
fn preserves_crlf_utf8_offsets_doc_comments_and_other_attributes() {
    let source = concat!(
        "\u{feff}// histórico 🚀\r\n",
        "/* cabeçalho 🌙\r\n comentários */\r\n",
        "#[doc = \"preserva\"]\r\n",
        "#[config(unix)]\r\n",
        "struct A { a: int }\r\n",
        "#[derive(Clone)]\r\n",
        "#[config(windows)]\r\n",
        "struct Someā { á: int }\r\n",
        "#[config(unix)] func b() { println(\"🙂\") }\r\n",
        "func c() {}\r\n",
    );
    let output = filter_source(source, LINUX).unwrap();
    assert_eq!(source.len(), output.len());
    assert!(output.starts_with("\u{feff}// histórico 🚀"));
    for (before, after) in source.bytes().zip(output.bytes()) {
        if before == b'\r' || before == b'\n' {
            assert_eq!(before, after);
        }
    }
    for keep in [
        "#[doc = \"preserva\"]",
        "struct A",
        "func b()",
        "🙂",
        "func c()",
    ] {
        assert_eq!(source.find(keep), output.find(keep));
        assert!(output.contains(keep));
    }
    for remove in ["#[derive", "#[config", "Someā"] {
        assert!(!output.contains(remove), "{output:?}");
    }
}

#[test]
fn ignores_string_raw_string_line_comment_and_block_comment_marker_text() {
    let source = r###"// #[config(nope)] broken
/* #[config(nope)] with real-looking blocks { } */
func main() {
    println("#[config(nope)]")
    println("escaped \" #[config(nope)]")
    println(r#"raw " #[config(nope)] /* still raw */"#)
}
"###;
    assert!(matches!(filter_source(source, LINUX).unwrap(), Cow::Borrowed(s) if s == source));
    let source = r###"#[config(windows)]
func masked() { println(r#"raw quote " # [ ] /* { } */ #[config(...)]]"#) }
func main() {}
"###;
    let output = filter_source(source, LINUX).unwrap();
    assert!(!output.contains("masked"));
    assert!(output.contains("func main()"));
}

#[test]
fn stacked_configs_are_anded_including_one_line_and_inactive_other_attrs() {
    let source = r#"#[config(unix)] #[config(backend = "vm")] #[derive(Clone)] struct Inactive { x: int }
#[repr(C)] #[config(unix)] struct Kept { x: int }
#[config(all())] func universal() {}
#[config(any())] func none() {}
#[config(not(any(windows, target_arch = "aarch64",),))] func x86_unix() {}
"#;
    let out = filter_source(source, LINUX).unwrap();
    assert!(!out.contains("Inactive"));
    assert!(!out.contains("derive"));
    assert!(out.contains("#[repr(C)]"));
    assert!(out.contains("struct Kept"));
    assert!(out.contains("func universal()"));
    assert!(!out.contains("func none()"));
    assert!(out.contains("func x86_unix()"));
}

#[test]
fn checks_predicate_errors_with_precise_original_byte_span() {
    for attribute in [
        "#[config]",
        "#[config()]",
        "#[config(nonexistent)]",
        "#[config(target_os = linux)]",
        "#[config(target_os == \"linux\")]",
        "#[config(not())]",
        "#[config(not(unix,windows))]",
        "#[config(all(unix, bogus))]",
        "#[config(all(windows, bogus))]",
        "#[config(unix) surprise]",
        "#[config(backend = \"\")]",
    ] {
        let source = format!("// café\r\n/* ☀ */ {attribute} func main() {{}}");
        let err = filter_source(&source, LINUX).expect_err(&source);
        let span = err.span.start as usize..err.span.end as usize;
        assert_eq!(&source[span], attribute);
    }
    let source = "#[config(windows)]\n#[config(all(unix, certain_typo))]\nfunc main() {}";
    let err = filter_source(source, LINUX).unwrap_err();
    assert!(err.message.contains("certain_typo"));
}

#[test]
fn errors_for_missing_damaged_and_misplaced_items() {
    for source in [
        "#[config(unix)]",
        "#[config(unix)] x = 1",
        "#[config(unix)] func main()",
        "#[config(windows)] func bad()\nfunc main() {}",
        "#[config(windows)] func bad() func main() {}",
        "#[config(windows)] func bad() {",
        "#[config(windows)] func bad() { [ }",
        "func main() { #[config(unix)] func f() {} }",
        "#[config(windows)] func main() { #[config(unix)] func f() {} }",
        "f(#[config(unix)] 1)",
        "x + #[config(unix)] func f() {}",
        "#[config(unix)\nfunc main() {}",
        "#![config(unix)]\nfunc main() {}",
    ] {
        assert!(filter_source(source, LINUX).is_err(), "{source:?}");
    }
}

#[test]
fn multiline_config_and_non_config_attributes_keep_the_exact_active_source() {
    let source = "#[doc = \"literal ] bracket\"]\r\n#[\r\n  config(all(\r\n    unix, // comment with ]\r\n    not(windows), /* another */\r\n  ))\r\n]\r\nfunc main() {}";
    let filtered = filter_source(source, LINUX).unwrap();
    assert!(filtered.contains("#[doc = \"literal ] bracket\"]\r\n"));
    assert_eq!(filtered.find("func main"), source.find("func main"));
    assert!(!filtered.contains("config"));
}

#[test]
fn guards_type_declarations_mui_headers_import_groups_and_arrow_functions() {
    let source = r#"
#[config(windows)]
import {
    from_missing,
    another,
} from some.unavailable.module;
#[config(windows)] type Ignored = Foo<Bar>;
#[config(windows)] const IGNORED: int = 5;
#[config(windows)] unsafe func int n() => 42;
#[config(windows)] struct Ignore<T> {
    data: T,
}
#[config(windows)] impl I<T> {
    func something() {}
}
#[config(windows)] App() { title: "not on this target" }
#[config(windows)] view NotHere() { Text("testing") }
#[config(windows)] app { entry: NotHere }
func main() {}
"#;
    let filtered = filter_source(source, LINUX).unwrap();
    assert!(filtered.contains("func main()"));
    assert_eq!(
        filtered
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>(),
        ["func main() {}"],
        "{filtered:?}"
    );
}
