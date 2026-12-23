use astra_vm::{bytecode, interp::Interpreter};
use mikasa_syntax::program::parse_program;

const EXAMPLE: &str = include_str!("../../../examples/mikasa/type_invariants.mika");

#[test]
fn ordinary_source_and_v5_validate_transitions() {
    let parsed = parse_program(EXAMPLE);
    assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
    let package = bytecode::compile(&parsed.items, &[]);
    assert_eq!(u16::from_le_bytes(package[8..10].try_into().unwrap()), 5);
    let (loaded, _) = bytecode::load(&package).unwrap();
    for program in [parsed, loaded] {
        let out = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        Interpreter::with_output(out.clone())
            .run_program(&program)
            .unwrap();
        assert_eq!(out.borrow().as_str(), "false\n3\n4\n99\n");
    }
    let mut mislabeled = package;
    mislabeled[8..10].copy_from_slice(&4u16.to_le_bytes());
    assert!(bytecode::load(&mislabeled)
        .unwrap_err()
        .contains("format v5"));
}

#[test]
fn refusal_controls() {
    for (source, expected) in [
        (
            EXAMPLE.replace(
                "inventory.quantity = 4",
                "mut escape = &mut inventory.quantity",
            ),
            "mutable field references are not supported",
        ),
        (
            EXAMPLE.replace("quantity: 3", "quantity: -3"),
            "type invariant failed",
        ),
        (
            EXAMPLE.replace("inventory.quantity = 4", "inventory.quantity = 40"),
            "type invariant failed",
        ),
        (
            EXAMPLE.replace("inventory.quantity = 4", "inventory.quantity = true"),
            "must be i64",
        ),
        (EXAMPLE.replace("capacity: 5", "oops: 5"), "capacity"),
        (
            EXAMPLE.replace(
                "Inventory { quantity: 3, capacity: 5 }",
                "Inventory::new(-3, 5)",
            ),
            "type invariant failed",
        ),
    ] {
        let program = parse_program(&source);
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let err = Interpreter::new().run_program(&program).unwrap_err();
        assert!(err.message.contains(expected), "{err:?}");
    }
    let ast = parse_program(EXAMPLE);
    let out = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    Interpreter::with_output(out.clone())
        .run_owned_program(&ast)
        .unwrap();
    assert_eq!(out.borrow().as_str(), "false\n3\n4\n99\n");
}

#[test]
fn nominal_boundary_cannot_forge_checked_struct() {
    let declaration = "struct Inventory { quantity: int, invariant { quantity >= 0 } }\n";
    for (body, expected) in [
        (
            "func Inventory fabricated() { return 4 }\nfabricated()\n",
            "expected invariant value",
        ),
        (
            "func int count(x: Inventory) { return 4 }\ncount(4)\n",
            "expected invariant value",
        ),
        ("Inventory::Bogus(-4)\n", "no associated function"),
    ] {
        let program = parse_program(&format!("{declaration}{body}"));
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let err = Interpreter::new().run_program(&program).unwrap_err();
        assert!(err.message.contains(expected), "{err:?}");
    }
}
