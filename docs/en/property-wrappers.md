# Property wrappers (@propertyWrapper)

[Português (Brasil)](../pt-br/property-wrappers.md)

Mikasa's checked wrappers attach a reusable integer transform to a property or an entire concrete struct/class. Unlike the former Rust-only marker, a wrapper invocation is real: the compiler rewrites initialization and supported writes across Astra VM, checked/owned VM, native AOT and generated Rust. The exposed value remains an `int`, not a manually managed wrapper object.

## Clamped properties

```mika
struct Progress {
    @Clamped(0,100) percentage: int
}

func main() {
    mut progress = Progress { percentage: 180 }
    println(progress.percentage)
    progress.percentage = -20
    println(progress.percentage)
    progress.percentage += 150
    println(progress.percentage)
}
```

Outputs `100`, `0`, `100`. Built-in `@Clamped(minimum,maximum)` accepts only signed integer literals; the compiler rejects inverted bounds. The literal value and assignment right operand are evaluated once; compound arithmetic runs before normalization. Reads do not run the wrapper again. Reads through `self.field` are supported; writes through `self` are rejected because the native class receiver ABI cannot preserve them yet.

## Declare a reusable wrapper and restrict targets

```mika
@propertyWrapper(field)
func int AddOffset(value: int, offset: int) {
    return value + offset
}

@propertyWrapper(class)
func int FloorAt(value: int, minimum: int) {
    if value < minimum { return minimum }
    return value
}

struct Person {
    @Clamped(0,120) @AddOffset(2) age: int
}

@FloorAt(0)
class Account {
    balance: int
    int current() { return self.balance }
}

func main() {
    person = Person { age: 130 }
    println(person.age)
    mut account = Account { balance: -10 }
    println(account.current())
    account.balance = 9
    println(account.current())
}
```

`@propertyWrapper(field, struct, class)` declares one or more allowed targets on a normal free function `func int Name(value: int, ...integer parameters)`. The transform body is a bounded pure subset: integer/boolean arithmetic, local bindings and assignments, if/else, explicit integer returns on every path. Calls, I/O, global state, borrowing and loops are rejected. The first parameter receives the proposed value; up to eight additional signed integer literal arguments configure the use site. A declaration restricted to `class` cannot annotate a struct or individual property, and `field` cannot annotate a type. A type-level wrapper applies to every declared integer storage field of that type; non-integer fields remain unchanged, and a type without any integer fields is rejected. `@propertyWrapper(struct)` works the same way on structs only.

When multiple wrappers are present, type-level rules run first, followed by field rules in lexical top-to-bottom/left-to-right order. Duplicate wrappers are rejected, including a duplicate inherited from a type-level rule. The example's age is `122` (clamp to 120 then offset +2); the ordering is intentional, so apply the clamp last if it must constrain the final result. Unknown name/target/wrong arity/type/inverted clamp bounds produce diagnostics, including suggestions for close wrapper names. The LSP shows wrapper names, parameter names and allowed targets.

## Supported writes and limits

Initialization uses explicit record literals `T { field: value }`. Plain assignments, compound assignments (`+=`, `-=`, etc.) and increment/decrement (`++`, `--`) on a direct mutable local receiver are lowered; a read of the property produces the scalar value, never an alias to the backing storage. Names of wrapped fields must be unique among record fields in the same source file. Use a local binding before accessing a nested/indexed receiver. Borrowing a wrapped scalar by reference, key paths, optional access, struct spread, implicit default/derived/serialized constructors, untransformed raw expressions or private storage identifiers are rejected. Bind a wrapped value before interpolating it into strings.

This first portable subset supports concrete structs/classes with explicit record construction and signed `int` storage only, not generics, inheritance, custom class constructors, arbitrary getter/setter code with state, projected values or a complete Swift wrapper model. Avoid mixing wrappers with raw/unsafe field access, representation attributes, derives, reflection, serialization, or invariants. Wrapper definitions and directly accessed wrapped records should be declared and used in the same source file; expose normal methods for other modules. The generated storage identifier is reserved at source ingress so another ordinary Mikasa source file cannot directly name it. Foreign unsafe memory manipulation is not sandboxed. These restrictions avoid claiming protection that the current cross-backend type/storage ABI cannot provide.

See the executable `examples/native/property_wrappers.mika` for custom field and type policies, composition, mutation and actual backend checks. [Types](types.md) and [Generics](mikasa-generics.md) describe the broader language.

See also: [Deprecation annotations (@deprecated)](deprecation.md).
