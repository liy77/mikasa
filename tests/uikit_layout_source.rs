// Verify generated MUI against the actual component parser and shared style
// extractors, not a mock renderer or a substitute GUI.
#[allow(dead_code)]
#[path = "../std/native_uikit.rs"]
mod native_uikit;
use mui_syntax::ast::{Element, Node};
use native_uikit::UiState;

fn find<'a>(element: &'a Element, kind: &str) -> &'a Element {
    if element.name == kind {
        return element;
    }
    for node in &element.children {
        if let Node::Element(child) = node {
            if let Some(e) = try_find(child, kind) {
                return e;
            }
        }
    }
    panic!("missing {kind}")
}
fn try_find<'a>(element: &'a Element, kind: &str) -> Option<&'a Element> {
    if element.name == kind {
        return Some(element);
    }
    element.children.iter().find_map(|node| match node {
        Node::Element(child) => try_find(child, kind),
        _ => None,
    })
}

#[test]
fn aligned_layout_emits_real_mui_properties() {
    let mut ui = UiState::default();
    let id = ui.create("Layout", 640, 480);
    assert_eq!(ui.root_layout(id, "VStack", r#"{"alignment":"stretch","spacing":12,"width":"Window.width","height":"Window.height","padding":16}"#),0);
    assert_eq!(ui.convenience(id, 13, "center", [1, 8, 4, 0]), 0);
    assert_eq!(
        ui.element(
            id,
            "Text",
            "Title",
            r#"{"align":"center","hAlign":"left"}"#,
            false
        ),
        0
    );
    assert_eq!(ui.convenience(id, 11, "", [20, 0, 0, 0]), 0);
    assert_eq!(
        ui.element(id, "Button", "Save", r#"{"width":100,"height":40}"#, false),
        0
    );
    assert_eq!(ui.end(id), 0);
    assert_eq!(ui.convenience(id, 12, "", [2, 0xffffff, 0, 0]), 0);
    assert_eq!(
        ui.element(
            id,
            "ZStack",
            "",
            r#"{"alignment":"center","padding":[4,8,4,8],"width":300,"height":220}"#,
            true
        ),
        0
    );
    assert_eq!(ui.element(id,"Rectangle","",r##"{"anchor":"bottomRight","margin":[1,2,3,4],"minWidth":50,"maxWidth":100,"width":90,"height":50,"gradientFrom":"#ff0000","gradientTo":"#00ff00","background":"#112233"}"##,false),0);
    assert_eq!(
        ui.element(
            id,
            "Rectangle",
            "",
            r##"{"colors":["#ff0000","#00ff00"]}"##,
            false
        ),
        -3
    );
    assert_eq!(
        ui.element(
            id,
            "Button",
            "Multi",
            r##"{"colors":["#ff0000","#00ff00"]}"##,
            false
        ),
        0
    );
    assert_eq!(ui.end(id), 0);
    let source = ui.test_source(id);
    let doc = mui_syntax::parse(&source);
    assert!(doc.errors.is_empty(), "{:?}\n{source}", doc.errors);
    let root = doc.views[0]
        .body
        .iter()
        .find_map(|node| match node {
            Node::Element(e) => Some(e),
            _ => None,
        })
        .unwrap();
    assert_eq!(root.name, "VStack");
    assert_eq!(
        mui_syntax::style::enum_member(root, "alignment").as_deref(),
        Some("stretch")
    );
    assert_eq!(mui_syntax::style::f32_prop(root, "spacing"), Some(12.0));
    let row = find(root, "HStack");
    assert_eq!(
        mui_syntax::style::enum_member(row, "alignment").as_deref(),
        Some("center")
    );
    assert_eq!(
        mui_syntax::style::f32_prop(find(root, "Spacer"), "minLength"),
        Some(20.0)
    );
    assert_eq!(
        mui_syntax::style::f32_prop(find(root, "Divider"), "thickness"),
        Some(2.0)
    );
    let layer = find(root, "ZStack");
    assert_eq!(
        mui_syntax::style::box_spacing(layer, "padding"),
        Some((8.0, 4.0, 8.0, 4.0))
    );
    let rect = find(root, "Rectangle");
    assert_eq!(
        mui_syntax::style::anchor(rect),
        mui_syntax::style::parse_anchor("bottomRight")
    );
    assert_eq!(
        mui_syntax::style::box_spacing(rect, "margin"),
        Some((4.0, 1.0, 2.0, 3.0))
    );
    assert_eq!(mui_syntax::style::f32_prop(rect, "minWidth"), Some(50.0));
    assert_eq!(mui_syntax::style::f32_prop(rect, "maxWidth"), Some(100.0));
}
