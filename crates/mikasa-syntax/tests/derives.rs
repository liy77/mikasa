use mikasa_syntax::program::{parse_program, Item};

#[test]
fn rust_derives_are_attached_to_structs_classes_and_enums_for_check() {
    let p = parse_program(
        "#[derive(Debug, Clone)]\npub codable struct S { value: int }\n\
        #[derive(Clone)]\nclass C { value: int }\n\
        #[derive(Default)]\nenum E { #[default] Empty }\nfunc main() {}\n",
    );
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert_eq!(p.items.len(), 4, "{:?}", p.items);
    assert!(matches!(p.items[0], Item::Struct { .. }));
    assert!(matches!(p.items[1], Item::Class { .. }));
    assert!(matches!(p.items[2], Item::Enum { .. }));
}

#[test]
fn malformed_or_misplaced_derives_report_a_syntax_error_and_recover() {
    for source in [
        "#[derive(Clone Hash)]\nstruct A { v: int }\nfunc main() {}",
        "#[derive(Clone)]\nfunc main() {}",
        "#[derive(Clone, , Debug)]\nenum A { X }\nfunc main() {}",
    ] {
        let p = parse_program(source);
        assert!(
            p.errors.iter().any(|e| e.message.contains("derive")),
            "{source}: {:?}",
            p.errors
        );
        assert!(p
            .items
            .iter()
            .any(|item| matches!(item, Item::Function { name, .. } if name == "main")));
    }
}
