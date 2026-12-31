// The borrowing and single-pass style readers agree with the owning ones,
// and dimensions may mix window metrics with signals.

use std::borrow::Cow;
use std::collections::HashMap;

use mui_syntax::ast::{Element, Node, PropValue};
use mui_syntax::style::{
    box_spacing, color_prop, color_value, dim_prop, dim_value, enum_member, enum_ref,
    eval_dim_mixed, eval_dim_reactive, eval_dim_value, f32_prop_reactive, f32_value,
    font_style_bits, keyword, parse_css_color, parse_css_shadow, prop, string_prop, string_ref,
    DimEnv, ReactiveEnv, FONT_BOLD,
};

fn element(props: &str) -> Element {
    let doc = mui_syntax::parse(&format!("view V() {{ Stack({props}) {{}} }}"));
    assert!(doc.errors.is_empty(), "{props}: {:?}", doc.errors);
    match doc.views[0]
        .body
        .iter()
        .find(|n| matches!(n, Node::Element(_)))
    {
        Some(Node::Element(el)) => el.clone(),
        _ => panic!("no element in {props}"),
    }
}

fn signals(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

fn dims() -> DimEnv {
    DimEnv {
        window_w: Some(400.0),
        window_h: Some(800.0),
        ..Default::default()
    }
}

fn mixed(expr: &str, table: &HashMap<String, String>) -> Option<f32> {
    let el = element(&format!("height: {expr}"));
    let PropValue::Expr(e) = &prop(&el, "height").expect("height").value else {
        panic!("{expr} is not an expression");
    };
    eval_dim_mixed(e, &dims(), table)
}

#[test]
fn readers_of_a_found_prop_agree_with_named_readers() {
    let el = element(
        r##"width: 120, height: Window.height - 40, gap: side * 2, background: #102030, align: center, font: "Inter""##,
    );
    let env = ReactiveEnv {
        signals: signals(&[("side", "6")]),
    };
    for name in ["width", "height", "gap", "background", "align", "font"] {
        let p = prop(&el, name).expect(name);
        assert_eq!(
            f32_value(p, Some(&env)),
            f32_prop_reactive(&el, name, Some(&env))
        );
        assert_eq!(dim_value(p, &dims()), dim_prop(&el, name, &dims()));
        assert_eq!(color_value(p), color_prop(&el, name));
    }
    assert!(prop(&el, "widt").is_none());
    assert_eq!(f32_prop_reactive(&el, "gap", Some(&env)), Some(12.0));
    assert_eq!(dim_prop(&el, "height", &dims()), Some(760.0));
}

#[test]
fn text_is_borrowed_when_it_needs_no_change() {
    let el = element(r#"font: "Inter", align: center, vAlign: Middle, variant: "Flat", empty: """#);
    assert!(matches!(
        string_ref(&el, "font"),
        Some(Cow::Borrowed("Inter"))
    ));
    assert!(matches!(
        enum_ref(&el, "align"),
        Some(Cow::Borrowed("center"))
    ));
    assert_eq!(enum_member(&el, "vAlign").as_deref(), Some("middle"));
    assert_eq!(keyword(&el, "variant"), "flat");
    assert_eq!(keyword(&el, "missing"), "");
    for name in ["font", "align", "vAlign", "variant", "empty", "missing"] {
        let owned = enum_member(&el, name)
            .or_else(|| string_prop(&el, name))
            .unwrap_or_default()
            .to_ascii_lowercase();
        assert_eq!(keyword(&el, name), owned, "{name}");
    }
    assert_eq!(font_style_bits(&element(r#"fontStyle: "BOLD""#)), FONT_BOLD);
}

#[test]
fn interpolated_text_keeps_its_literal_parts() {
    let el = element(r#"title: "a${x}b""#);
    assert_eq!(string_prop(&el, "title").as_deref(), Some("ab"));
}

#[test]
fn spacing_forms_override_in_order() {
    let el = element(
        "paddingLeft: 1, paddingX: 5, padding: 9, paddingY: 7, paddingBottom: 2, paddingless: 50",
    );
    assert_eq!(box_spacing(&el, "padding"), Some((1.0, 7.0, 5.0, 2.0)));
    assert_eq!(box_spacing(&el, "margin"), None);
    assert_eq!(
        box_spacing(&element("marginTop: -4"), "margin"),
        Some((0.0, -4.0, 0.0, 0.0))
    );
}

#[test]
fn calls_and_shadows_keep_their_results() {
    let at = |e: &str| dim_prop(&element(&format!("width: {e}")), "width", &dims());
    assert_eq!(at("min(Window.width, 300, 500)"), Some(300.0));
    assert_eq!(at("max(100, Window.width)"), Some(400.0));
    assert_eq!(at("clamp(Window.width, 100, 250)"), Some(250.0));
    assert_eq!(at("floor(Window.width / 3)"), Some(133.0));
    assert_eq!(at("clamp(1, 2)"), None);
    assert_eq!(at("unknown(1)"), None);
    let s = parse_css_shadow("1 2px 3 4 5 #ff0000").unwrap();
    assert_eq!(
        (s.dx, s.dy, s.blur, s.spread, s.color.r),
        (1.0, 2.0, 3.0, 4.0, 255)
    );
    assert!(parse_css_color("RGBA(1,2,3,0.5)").is_some());
    assert!(parse_css_color("12px").is_none());
}

#[test]
fn value_only_evaluation_matches_the_tracking_one() {
    let env = ReactiveEnv {
        signals: signals(&[("a", "3"), ("b", "0")]),
    };
    for e in [
        "a * 2 + 1",
        "a == 3 ? 10 : 20",
        "b != 0 ? a : 7",
        "missing + 1",
        "a / b",
    ] {
        let el = element(&format!("width: {e}"));
        let PropValue::Expr(x) = &prop(&el, "width").unwrap().value else {
            panic!()
        };
        assert_eq!(
            eval_dim_value(x, &env.signals),
            eval_dim_reactive(x, &env).0,
            "{e}"
        );
    }
}

#[test]
fn dimensions_mix_metrics_signals_and_conditions() {
    let expr = "Window.height - 60 - (pending > 0 && page != 5 ? 60 : 0)";
    assert_eq!(
        mixed(expr, &signals(&[("pending", "0"), ("page", "1")])),
        Some(740.0)
    );
    assert_eq!(
        mixed(expr, &signals(&[("pending", "2"), ("page", "1")])),
        Some(680.0)
    );
    assert_eq!(
        mixed(expr, &signals(&[("pending", "2"), ("page", "5")])),
        Some(740.0)
    );
    let t = signals(&[("side", "100")]);
    assert_eq!(mixed("max(200, Window.width - side)", &t), Some(300.0));
    assert_eq!(mixed("clamp(side * 10, 0, Window.width)", &t), Some(400.0));
    assert_eq!(mixed("Window.width <= 400 || missing", &t), Some(1.0));
    assert_eq!(mixed("!side", &t), Some(0.0));
    assert_eq!(mixed("side % 30", &t), Some(10.0));
    assert_eq!(mixed("Window.width - missing", &t), None);
}
