//! Nominal identity and field order must survive scalar ABI expansion.
use astra_vm::{interp::Interpreter, native_contract};
use mikasa_syntax::program::parse_program;
use std::{cell::RefCell, rc::Rc};

const SCENE: &str = r#"
struct Scene { id: int, visible: bool }
enum Event { Spawn(int), Flag(bool), Sleep }
func int tick(id: int) { println(id); return id }
func int run(scene: Scene, event: Event) {
    if scene.visible { return match event {
        Event::Spawn(count) => count + scene.id,
        Event::Flag(flag) => flag ? 7 : 8,
        Event::Sleep => 0
    } }
    return 1
}
func main() {
    scene = Scene { visible: tick(1) == 1, id: tick(2) }
    println(run(scene, Event::Spawn(9223372036854775804)))
    println(run(scene, Event::Flag(true)))
    println(run(scene, Event::Sleep))
}
"#;

#[test]
fn roundtrip_full_width_and_source_order() {
    let p = parse_program(SCENE);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    for checked in [true, false] {
        let out = Rc::new(RefCell::new(String::new()));
        let mut vm = Interpreter::with_output(Rc::clone(&out));
        if checked {
            vm.run_owned_program(&p)
        } else {
            vm.run_program(&p)
        }
        .unwrap();
        assert_eq!(&*out.borrow(), "1\n2\n9223372036854775806\n7\n0\n");
    }
}

#[test]
fn reject_before_execution() {
    for (from, to, err) in [
        ("Event::Sleep => 0", "", "non-exhaustive"),
        (
            "Event::Flag(flag) =>",
            "Event::Flag(true) =>",
            "fresh binding",
        ),
        ("Event::Sleep => 0", "Event::Flag(_) => 0", "duplicate"),
        ("Event::Flag(flag) =>", "Event::Flag(flag, x) =>", "arity"),
        ("Event::Sleep => 0", "Scene::Sleep => 0", "wrong enum"),
        (
            "Event::Spawn(9223372036854775804)",
            "Event::Spawn(false)",
            "requires Int",
        ),
        ("Event::Flag(true)", "42", "expected named value"),
        ("id: tick(2)", "visible: true", "duplicate record field"),
        ("visible: tick(1) == 1", "visible: 3", "requires Bool"),
        ("scene.visible", "scene.unknown", "unknown record field"),
        (
            "run(scene, Event::Sleep)",
            "run(Event::Sleep, scene)",
            "expected named value",
        ),
    ] {
        let p = parse_program(&SCENE.replace(from, to));
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let message = native_contract::prepare(&p).unwrap_err();
        assert!(message.contains(err), "{from} -> {to}: {message}");
    }
}

#[test]
fn a_scoped_resource_and_named_enum_compose_without_moving_or_shadowing_the_owner() {
    let prefix = "struct Trace { id: int }\nimpl Drop for Trace { func void drop(&mut self) { println(self.id) } }\n";
    let src = prefix.to_string()
        + &SCENE.replace(
            "if scene.visible",
            "guard_resource = Trace { id: 23 }\n    if scene.visible",
        );
    let p = parse_program(&src);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let out = Rc::new(RefCell::new(String::new()));
    Interpreter::with_output(Rc::clone(&out))
        .run_owned_program(&p)
        .unwrap();
    assert_eq!(
        &*out.borrow(),
        "1\n2\n23\n9223372036854775806\n23\n7\n23\n0\n"
    );
    let p = parse_program(&src.replace("Spawn(count)", "Spawn(guard_resource)"));
    assert!(native_contract::prepare(&p)
        .unwrap_err()
        .contains("shadowing"));
}
