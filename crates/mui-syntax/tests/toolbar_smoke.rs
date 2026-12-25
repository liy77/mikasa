// This integration test reads the toolbar from an external Mocidad checkout.
// Set MIKASA_TOOLBAR_MUI to its toolbar.mui and run the following command.
// cargo test -p mui-syntax --test toolbar_smoke -- --ignored
// The checked-in toolbar mirror is exercised by toolbar_macros_reactive.

use mui_syntax::style::{box_spacing_reactive, ReactiveEnv};
use std::path::PathBuf;

fn find_stack<'a>(nodes: &'a [mui_syntax::ast::Node]) -> Option<&'a mui_syntax::ast::Element> {
    for n in nodes {
        if let mui_syntax::ast::Node::Element(el) = n {
            if el.name == "Stack" {
                return Some(el);
            }
            if let Some(found) = find_stack(&el.children) {
                return Some(found);
            }
        }
    }
    None
}

fn padding_left_for(toolbar_macos: bool) -> f32 {
    let path = std::env::var_os("MIKASA_TOOLBAR_MUI")
        .map(PathBuf::from)
        .expect("set MIKASA_TOOLBAR_MUI to the toolbar under test");
    let src = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read toolbar.mui at {:?}: {}", path, e));
    let doc = mui_syntax::parse(&src);
    assert!(!doc.views.is_empty(), "toolbar.mui must contain a view");

    // Walk the parsed document for the first Stack inside the view body.
    // The doc shape (from inspecting the test fixtures in the crate) is
    // doc.views -> Vec<View> -> View.body -> Vec<Node>.
    let mut stack: Option<&mui_syntax::ast::Element> = None;
    for v in &doc.views {
        if let Some(s) = find_stack(&v.body) {
            stack = Some(s);
            break;
        }
    }
    let stack = stack.expect("no Stack found in toolbar.mui");

    // Build the env as the runtime's build_reactive_env would.
    let mut env = ReactiveEnv::default();
    env.signals.insert(
        "is_macos".into(),
        if toolbar_macos {
            "1".into()
        } else {
            "0".into()
        },
    );

    // The exact call the runtime makes for paddingLeft.
    let (l, _t, _r, _b) = box_spacing_reactive(stack, "padding", Some(&env)).expect("padding set");
    l
}

#[test]
#[ignore = "requires the external toolbar fixture selected by MIKASA_TOOLBAR_MUI"]
fn toolbar_padding_left_is_80_on_macos() {
    let l = padding_left_for(true);
    assert_eq!(
        l, 80.0,
        "macOS: paddingLeft must be 80.0 to clear traffic-lights"
    );
}

#[test]
#[ignore = "requires the external toolbar fixture selected by MIKASA_TOOLBAR_MUI"]
fn toolbar_padding_left_is_14_on_non_macos() {
    let l = padding_left_for(false);
    assert_eq!(
        l, 14.0,
        "non-macOS: paddingLeft must remain 14.0 (regression guard)"
    );
}
