// Smoke test for the toolbar layout contract using a checked-in fixture.
// Runs the same reactive style evaluation as the frame renderer.

use mui_syntax::style::{box_spacing_reactive, ReactiveEnv};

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
    let doc = mui_syntax::parse(include_str!("fixtures/toolbar.mui"));
    assert!(doc.errors.is_empty(), "{:?}", doc.errors);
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
fn toolbar_padding_left_is_80_on_macos() {
    let l = padding_left_for(true);
    assert_eq!(
        l, 80.0,
        "macOS: paddingLeft must be 80.0 to clear traffic-lights"
    );
}

#[test]
fn toolbar_padding_left_is_14_on_non_macos() {
    let l = padding_left_for(false);
    assert_eq!(
        l, 14.0,
        "non-macOS: paddingLeft must remain 14.0 (regression guard)"
    );
}
