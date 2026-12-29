# Explicit module visibility

[Português (Brasil)](../pt-br/module-visibility.md)

Top-level named declarations in a project-local Mikasa module are private by
default. Write the intended API explicitly:

```mika
pub func int calculate() { return helper() }
pub(crate) func int internal_api() { return 7 }
private func int helper() { return 42 }
func int another_helper() { return 0 }
```

`pub` allows import from another crate, while `pub(crate)` allows import from
a source file in the same project crate. The closest canonical
`properties.kson` determines the project boundary. Without a project manifest,
only sibling files are treated as the same crate. `private` and an omitted
modifier both prohibit named imports from another module. Use an explicit
named import, including aliases, to consume the public interface.

```mika
import { calculate as result } from calculations
func main() { println(result()) }
```

## Module access

`import name from module` binds the whole module to `name`. Read its exports with a dot: `name.member`. The same form works for bundled libraries and local files.

```mika
import fs from @fs
func main() { println(fs.exists("notes.txt")) }
```

`fs::exists` is rejected for a module alias, and `mikasa-lsp` offers a fix that rewrites it to `fs.exists`. `::` remains the separator for class statics and enum variants, such as `Path::join` and `Event::Sleep`.

Astra validates named local imports against the source file's declarations
before VM/native lowering. Private declarations of an imported module are
renamed internally using the scope-aware AST, so its helpers can still be
used by its public functions, but other source modules cannot call those
helpers by their original name. This is not a complete replacement for
Astra's flat module namespace: qualified paths, same-name private declarations
and transitive text inclusions still have backend-specific restrictions. Public
functions can still be visible transitively in the flat Astra namespace; this
feature restricts private declarations rather than implementing every import
namespace rule. A private function of the entry file may have the name of a
function that some module exports, as long as the entry does not import that
name: each file keeps calling its own.
Bundled standard libraries keep their existing explicit export catalogs.
`import("file.mika")` remains a textual source inclusion, not a separate
module API or a security boundary. Visibility is not an OS sandbox.

The generated Rust module path preserves the source visibility of named
functions, structs/classes, enums, traits and type aliases instead of
promoting them all. Member/field visibility and foreign ABI exports have
their own existing rules.
 Legacy projects that used implicit exports must annotate those
module entry points with `pub` or `pub(crate)`.

Mixing the same source file as a textual include and a named module is
rejected. Textual helpers included by a named module stay local to its
lexical scope; a single include cannot be shared across distinct module
scopes. Frozen owned artifacts and source locks do not yet record crate
boundary metadata, so imported modules declaring `pub(crate)` are rejected
in those profiles rather than replayed with a different visibility. Ordinary
live VM and native builds can use the verified project boundary.

Explicit `private` or `pub(crate)` modifiers on members are rejected in ordinary Mikasa until member-level visibility is implemented; they are not silently treated as public.

Generated Rust does not merge separate Mikasa projects containing crate-private declarations into one Cargo crate. Build them separately; this conservative refusal prevents access through qualified Rust paths as well as named imports.

Module visibility is separate from explicitly requested foreign ABI exports.
A top-level unmarked, private, or crate-visible function can carry
`#[needs(...)]` and an explicit `#[js.export]` annotation or be selected by
`mikasa c-lib --export`. Only the requested checked ABI wrappers are exposed
to Node-API or C; helper functions and other unselected declarations are not
implicitly exported. Conditional `#[config(...)]` selection still occurs
before those attributes are checked.
