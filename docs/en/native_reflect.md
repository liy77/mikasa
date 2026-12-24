# @reflect — Checked record reflection

[Português (Brasil)](../pt-br/native_reflect.md)

`@reflect` inspects actual values and their nominal type. The ordinary Astra VM and Rust backend retain the existing reflection library (`of`, `reflect`, dynamic `Value`, `keys`, `values`, `fields`, `get`, `show`). The checked compiler additionally supports a concrete scalar-record snapshot directly in native code: it copies the value's supported field lanes into immutable locals, emits field names/types from the actual checked declaration, and compares runtime keys to those names. No host broker, arbitrary pointers, guessed layouts, source translation or interpreter fallback is involved.

## Import and execution

Use `import { of } from @reflect` (canonical module `reflect`). `r = of(record)`, `r = of(&record)` and `r = record.reflect()` create a local snapshot. In checked modes, the receiver must be an already evaluated concrete record local or parameter, or a nested record projection; bind the record first instead of reflecting a temporary constructor. Use a fresh immutable binding. Changes to the original scalar fields after snapshot creation do not change the snapshot. No heap reflection object or cross-function transfer is available in the checked profile; use its methods in the lexical scope.

```sh
astra run examples/native/reflect_records.mika
astra run --owned examples/native/reflect_records.mika
astra jit examples/native/reflect_records.mika
astra native examples/native/reflect_records.mika
```

The example works in ordinary Astra VM, checked owned source, Cranelift JIT with the `jit` feature and direct x86-64 PE/ELF AOT. Unlike host service libraries, it compiles using `astra native` and produces a standalone executable. Execute the resulting `.exe` on Windows or native image on Linux. The optional JIT must be enabled when building Astra. Checked reflection does not remove existing restrictions on bundling host imports in portable owned artifacts.

## Checked API

Field names are sorted alphabetically in the checked profile and the ordinary VM; `field_name(index)` uses alphabetical order across the shared API. Indexing starts at zero. Method arguments are evaluated once; the explicitly supplied fallback is evaluated even when a matching field exists.

| Method | Return | Meaning |
| --- | --- | --- |
| `type_name()` | `string` | Concrete nominal record/class name |
| `len()` | `int` | Number of direct fields |
| `is_empty()` | `bool` | Whether the field count is zero |
| `has(name: string)` | `bool` | True for an existing direct field |
| `field_name(index: int)` | `string` | Alphabetically ordered field name, empty string if outside range |
| `field_type(name: string)` | `string` | `int`, `bool`, `str`, `float` (f64), or the concrete nested record name; empty string if missing |
| `get_int(name: string, fallback: int)` | `int` | Actual snapshotted integer or fallback on missing/wrong type |
| `get_bool(name: string, fallback: bool)` | `bool` | Actual snapshotted boolean or fallback |
| `get_str(name: string, fallback: string)` | `string` | Actual snapshotted text or fallback |
| `get_float(name: string, fallback: f64)` | `f64` | Actual snapshotted f64 or fallback |
| `get("literal-field").unwrap()` | typed scalar | Legacy idiom with a statically known existing int/bool/str/f64 field; missing field or dynamic heterogeneous lookup is rejected in checked mode |

Typed getters do not coerce values. For example, `get_int("name", -1)` returns -1 if `name` is a string, even when `has("name")` is true. Use `field_type` to distinguish absence, wrong type and a real value equal to the fallback. Nested record fields can be enumerated by name and type; reflect the nested record independently to inspect its scalar fields. Existing heterogeneous `get(name): Option<Value>`, `keys`, `values`, `fields`, `show` and `to_value` remain available in the ordinary VM/Rust APIs; dynamic heterogeneous objects and `Vec<string>` are not supported by this checked reflection profile.

## Example: snapshot and typed lookup

The [runnable example](../../examples/native/reflect_records.mika) demonstrates actual string/integer/boolean/f64 fields, field metadata, runtime keys, wrong-type fallback, legacy constant-key unwrap and snapshot independence after mutation. It prints 17 lines of `true`.

```mika
// Checked scalar reflection, using the legacy of() entry and typed accessors.
import { of } from @reflect

struct Profile { visible: bool, name: string, age: int, rating: f64 }

func int age_by_key(person: Profile, key: string) {
    snapshot = of(person)
    return snapshot.get_int(key,-1)
}

func f64 rating_by_key(person: Profile, key: string) {
    snapshot = of(person)
    return snapshot.get_float(key,0.0)
}

func main() {
    mut person = Profile { visible: true, name: "Ana", age: 37, rating: 2.5 }
    snapshot = of(person)
    println(snapshot.type_name() == "Profile")
    println(snapshot.len() == 4 && !snapshot.is_empty())
    println(snapshot.field_name(0) == "age" && snapshot.field_name(1) == "name" && snapshot.field_name(2) == "rating" && snapshot.field_name(3) == "visible")
    println(snapshot.field_name(4) == "" && snapshot.field_name(-1) == "")
    println(snapshot.field_type("age") == "int" && snapshot.field_type("name") == "str" && snapshot.field_type("visible") == "bool" && snapshot.field_type("rating") == "float")
    key = "age"
    println(snapshot.has(key) && !snapshot.has("absent"))
    println(snapshot.get_int(key,-1) == 37)
    println(snapshot.get_int("name",99) == 99 && snapshot.get_int("missing",88) == 88)
    println(snapshot.get_str("name","") == "Ana")
    println(snapshot.get_str("age","fallback") == "fallback")
    println(snapshot.get_bool("visible",false))
    println(!snapshot.get_bool("age",false))
    println(snapshot.get_float("rating",0.0) == 2.5 && snapshot.get_float("age",2.5) == 2.5 && rating_by_key(person,"rating") == 2.5)
    println(snapshot.get("age").unwrap() == 37)
    person.age = 42
    person.rating = 4.25
    println(snapshot.get_int("age",0) == 37 && snapshot.get_float("rating",0.0) == 2.5)
    println(age_by_key(person,"age") == 42)
    another = person.reflect()
    println(another.get_int("age",0) == 42)
}
```

## Classes, method resolution and limits

Concrete classes that lower to supported scalar records can also be reflected after construction. Inherent methods are resolved against the concrete receiver type; a class's `get`, `set`, `len` or `byte_len` does not override another class or native vector/text operations with the same method name. Checked class representation and field type restrictions still apply: this is not full trait, generic runtime, arbitrary heap or class parity.

The native record ABI supports concrete records with int, bool, string, compatible nested records, and f64 lanes in local records and by-value parameters. Packed record returns (including class constructors and exclusive record writeback) and packed enums with f64 lanes explicitly reject that layout; f32 record fields are not supported. Arbitrary vectors as fields, dynamic `Value`, checked reflection of enums or generic records, type mutation, snapshot assignment, escaping snapshots and introspection of functions/closures are outside this profile. Primitive/heterogeneous reflection remains available in VM/Rust. Unsupported checked forms are diagnosed rather than simulated. See the [native backend guarantees](astra-safety.md), [reflection runtime](../../crates/astra-vm/src/reflect.rs), [checked reflection lowering](../../crates/astra-vm/src/native_contract/named_adt/reflect.rs) and [native CLI tests](../../crates/astra-vm/tests/native_reflect_cli.rs).
