// Typed descriptor bridge must emit actual MUI, not a substitute UI.
#[allow(dead_code)]
#[path = "../std/native_uikit.rs"]
mod native_uikit;
use native_uikit::UiState;

#[test]
fn typed_layout_emits_real_alignment_size_and_color() {
    let mut ui = UiState::default();
    let id = ui.create("Typed", 480, 340);
    assert_eq!(ui.convenience(id, 20, "", [12, 16, 3, 0]), 0);
    assert_eq!(ui.convenience(id, 18, "", [0, 12, 11, 180]), 0);
    assert_eq!(ui.convenience(id, 23, "", [160, 80, 0x2563eb, 16]), 0);
    assert_eq!(ui.convenience(id, 22, "Layer", [18, 0xffffff, 112, 38]), 0);
    assert_eq!(ui.end(id), 0);
    let source = ui.test_source(id);
    let doc = mui_syntax::parse(&source);
    assert!(doc.errors.is_empty(), "{source}\n{:?}", doc.errors);
    for piece in [
        "VStack(",
        "alignment: stretch",
        "ZStack(",
        "alignment: bottomTrailing",
        "height: 180",
        "Rectangle(",
        "radius: 16",
        "#2563eb",
        "Text(\"Layer\"",
        "align: center",
    ] {
        assert!(source.contains(piece), "missing {piece}: {source}");
    }
}
