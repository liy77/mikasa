use mikasa_syntax::expr::ExprKind;
use mui_syntax::ast::{Element, Node, PropValue};
use mui_syntax::style;

fn signal(element: &Element, key: &str) -> String {
    let prop = element.props.iter().find(|p| p.name == key).unwrap();
    if let PropValue::Expr(expr) = &prop.value {
        if let ExprKind::Ident(name) = &expr.kind {
            return name.clone();
        }
    }
    panic!("{key} must retain the signal identifier");
}

#[test]
fn world_bindings_keep_signal_names_and_typed_literals() {
    let doc = mui_syntax::parse(
        r##"view City() {
            Audio(worldSanity: sanity, sanityScale: 100000, worldActive: exploring,
                volStep: master, musicVolume: music, musicDuck: speaking)
            Scene3D(worldSanity: sanity, sanityScale: 100000, cellSize: 1800) {
                Mesh3D("city.obj", worldLayer: "real", streamCell: true, pcgGroup: "flowers")
                Mesh3D("city.obj", worldLayer: "echo", echoColor: #bc6340)
            }
        }"##,
    );
    assert!(doc.errors.is_empty(), "{:?}", doc.errors);
    let [Node::Element(audio), Node::Element(scene)] = doc.views[0].body.as_slice() else {
        panic!("expected Audio and Scene3D");
    };
    for el in [audio, scene] {
        assert_eq!(signal(el, "worldSanity"), "sanity");
        assert_eq!(style::f32_prop(el, "sanityScale"), Some(100000.));
    }
    assert_eq!(signal(audio, "worldActive"), "exploring");
    assert_eq!(signal(audio, "volStep"), "master");
    assert_eq!(signal(audio, "musicVolume"), "music");
    assert_eq!(signal(audio, "musicDuck"), "speaking");
    assert_eq!(style::f32_prop(scene, "cellSize"), Some(1800.));
    let [Node::Element(real), Node::Element(echo)] = scene.children.as_slice() else {
        panic!("expected two meshes");
    };
    assert_eq!(
        style::string_prop(real, "worldLayer").as_deref(),
        Some("real")
    );
    assert_eq!(
        style::string_prop(echo, "worldLayer").as_deref(),
        Some("echo")
    );
    assert_eq!(
        style::string_prop(real, "pcgGroup").as_deref(),
        Some("flowers")
    );
    assert_eq!(style::bool_prop(real, "streamCell"), Some(true));
    let color = style::color_prop(echo, "echoColor").unwrap();
    assert_eq!((color.r, color.g, color.b, color.a), (188, 99, 64, 255));
}
