use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

#[test]
fn enum_payload_types_lower_without_renaming_labels() {
    let source = "enum Event { Spawn(int), Record { int: string }, Sleep }\n";
    let tokens = Tokenizer::new(source.to_owned()).tokenize();
    let rust = mikasa_parser::parser::parse(tokens);
    let compact: String = rust.chars().filter(|ch| !ch.is_whitespace()).collect();
    assert!(
        compact.contains("enumEvent{Spawn(i64),Record{int:String},Sleep,}"),
        "{rust}"
    );
}

#[test]
fn nested_enum_payload_aliases_and_variant_metadata_survive() {
    let source = "enum Event { #[my_attribute(int)] Spawn(Vec<int>, json), Sleep = 1 }\n";
    let tokens = Tokenizer::new(source.to_owned()).tokenize();
    let rust = mikasa_parser::parser::parse(tokens);
    let compact: String = rust.chars().filter(|ch| !ch.is_whitespace()).collect();
    assert!(
        compact.contains("#[my_attribute(int)]Spawn(Vec<i64>,JsonValue)"),
        "{rust}"
    );
    assert!(compact.contains("Sleep=1"), "{rust}");
}
