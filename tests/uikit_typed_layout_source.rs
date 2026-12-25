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

#[test]
fn typed_anchors_emit_actual_parent_edge_insets() {
    let mut ui = UiState::default();
    let id = ui.create("Anchors", 640, 480);
    assert_eq!(ui.convenience(id, 20, "", [12, 16, 3, -1]), 0);
    assert_eq!(ui.convenience(id, 18, "", [600, 0, 1, 240]), 0);
    assert_eq!(
        ui.convenience(id, 30, "Top left", [16, 0xffffff, 5 * 257 + 8, 0]),
        0
    );
    assert_eq!(
        ui.convenience(id, 31, "", [120, 60, 0x4488f7, 12 * 4096 + 12 * 257 + 8]),
        0
    );
    assert_eq!(ui.convenience(id, 31, "", [120, 60, 0x4488f7, -1]), -3);
    assert_eq!(ui.end(id), 0);
    assert_eq!(ui.convenience(id, 32, "Local", [1, 1, 0, 0]), 0);
    assert_eq!(ui.convenience(id, 32, "Remote", [1, 0, 0, 0]), 0);
    let source = ui.test_source(id);
    let doc = mui_syntax::parse(&source);
    assert!(doc.errors.is_empty(), "{source}\n{:?}", doc.errors);
    for piece in [
        "width: Window.width",
        "height: Window.height",
        "width: 600",
        "height: 240",
        "anchor: topLeft",
        "anchor: bottomRight",
        "margin: 8",
        "radius: 12",
        "group: \"typed_group_1\"",
    ] {
        assert!(source.contains(piece), "missing {piece}: {source}");
    }
}
