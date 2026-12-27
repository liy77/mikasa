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

const NESTED: &str = include_str!("../../../examples/mikasa/nested-records.mika");

#[test]
fn nested_records_preserve_scalar_order_and_full_width() {
    let p = parse_program(&NESTED.replace("id: 36", "id: 9223372036854775800"));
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
        assert_eq!(&*out.borrow(), "1\n2\n3\n4\n9223372036854775806\n");
    }
}

fn rejected(source: &str, diagnostic: &str) {
    let p = parse_program(source);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let err = native_contract::prepare(&p).expect_err(source);
    assert!(
        err.contains(diagnostic),
        "expected {diagnostic:?}, got {err}"
    );
}

#[test]
fn nested_records_check_identity_types_and_paths() {
    let fixture = NESTED.replace("\r\n", "\n");
    for (from, to, diagnostic) in [
        (
            "near: Point { x:",
            "near: Other { x:",
            "expected named value of type Point",
        ),
        (
            "far = scene.bounds.far",
            "far: Other = scene.bounds.far",
            "constructed type",
        ),
        (
            "distance(far)",
            "distance(scene.bounds)",
            "expected named value of type Point",
        ),
        (
            "scene.bounds.near.x",
            "scene.bounds.near.z",
            "unknown record field",
        ),
        ("x: trace(3)", "x: true", "requires Int"),
        ("y: trace(1)", "x: trace(1)", "duplicate record field"),
        ("id: int", "id: Vec<int>", "checked record fields must"),
        ("id: int", "id: Event", "checked record fields must"),
        ("id: int", "id: Unknown", "checked record fields must"),
        (
            "bounds: Bounds",
            "bounds: Scene",
            "recursive checked record",
        ),
        ("far: Point\n", "far: Scene\n", "recursive checked record"),
    ] {
        assert!(fixture.contains(from), "missing mutation target: {from:?}");
        let src = format!(
            "struct Other {{ x: int, y: int }}\nenum Event {{ Sleep }}\n{}",
            fixture.replace(from, to)
        );
        rejected(&src, diagnostic);
    }
}

#[test]
fn nested_record_layouts_have_checked_expansion_limits() {
    let mut binary = "struct R0 { bit: bool }\n".to_owned();
    for i in 1..=7 {
        let prev = i - 1;
        binary.push_str(&format!(
            "struct R{i} {{ left: R{prev}, right: R{prev} }}\n"
        ));
    }
    rejected(&binary, "exceeds 65 scalar lanes");
    let mut chain = String::new();
    for i in 1..=32 {
        chain.push_str(&format!("struct L{i} {{ next: L{} }}\n", i + 1));
    }
    chain.push_str("struct L33 { bit: bool }\n");
    rejected(&chain, "exceeds 32 levels");
}

#[test]
fn projected_record_can_initialize_another_aggregate_without_consuming_origin() {
    let src = NESTED.replace(
        "println(summarize(scene))",
        "copy = Scene { bounds: scene.bounds, active: scene.active, id: scene.id }\n    println(summarize(copy) + summarize(scene))",
    );
    let p = parse_program(&src);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let out = Rc::new(RefCell::new(String::new()));
    Interpreter::with_output(Rc::clone(&out))
        .run_owned_program(&p)
        .unwrap();
    assert_eq!(&*out.borrow(), "1\n2\n3\n4\n84\n");

    let direct = "summarize(Scene { active: true, bounds: Bounds { far: Point { x: 2, y: 1 }, near: Point { x: 3, y: 4 } }, id: 36 })";
    rejected(
        &NESTED.replace("summarize(scene)", direct),
        "reordered record",
    );
}

#[test]
fn single_integer_record_results_preserve_nominal_type_and_evaluate_once() {
    let src = r#"
struct Ticket { value: int }
struct Other { value: int }
func Ticket ticket(v: int) {
    println(v)
    return Ticket { value: v }
}
func main() {
    mut current = ticket(9223372036854775806)
    println(current.value)
    current = ticket(-9)
    println(current.value)
}
"#;
    let p = parse_program(src);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let out = Rc::new(RefCell::new(String::new()));
    Interpreter::with_output(Rc::clone(&out))
        .run_owned_program(&p)
        .unwrap();
    assert_eq!(
        &*out.borrow(),
        "9223372036854775806\n9223372036854775806\n-9\n-9\n"
    );
    let wrong = parse_program(&src.replace("return Ticket {", "return Other {"));
    assert!(wrong.errors.is_empty());
    assert!(native_contract::prepare(&wrong).is_err());
}
