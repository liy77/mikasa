# mui-syntax

> Parser + component AST for **MUI** (`.mui` / `.crm`) — the
> [mocida](../../README.md) UI markup language.

Turns `.mui` / `.crm` source into a component AST: `view` declarations, their
params, and the nested element/children tree (`let` / `if` / `for` / `match` /
`effect` nodes), with element args and prop expressions lowered into
[`mikasa-syntax`](../mikasa-syntax) `Expr` trees.

Lexing **reuses Mikasa's own tokenizer**, so MUI and Mikasa stay in lockstep:
embedded Mikasa expressions (`${...}`, handlers, signal initializers) parse with
exactly the same rules as a `.crs` file.

## Style evaluation

A renderer that reads the same properties on every frame can look each one up
once with `style::prop` and pass it to `f32_value`, `dim_value`, `color_value`,
`string_value` or `enum_value`. `string_ref`, `enum_ref` and `keyword` return a
`Cow<str>` that borrows plain text, and `eval_dim_value` evaluates a reactive
dimension without collecting its dependencies. The named readers
(`f32_prop_reactive`, `string_prop`, `box_spacing`, …) give the same results.

`eval_dim_mixed` evaluates an expression that combines window metrics, signals
and conditions, such as
`Window.height - 60 - (pending > 0 && page != 5 ? 60 : 0)`. It supports
arithmetic, comparisons, `&&`, `||`, `!`, ternaries, `??` and the `min`, `max`,
`clamp` and `floor` calls. Unknown names yield `None`.

## Formatting

`format::format(source)` returns the document with normalized indentation and
spacing, or a `FormatError` with a line and a message. It moves only
whitespace, keeps comments and literals, and compares the parsed documents
before returning. Unbalanced or unterminated source is refused. This is the
engine behind `mikasa format` for `.mui` files.

## Consumers

| Crate | Uses mui-syntax for |
| --- | --- |
| [`mui-codegen`](../mui-codegen) | the AST → Rust source (release codegen, M5) |
| [`mui-lsp`](../mui-lsp) | the AST + import loader → editor features |
| `mui-dev` / `cforge` | the dev render path (M1) |

## Layout

```
src/
├── lib.rs              `parse(source) -> Document` (never panics; errors in Document::errors)
├── ast.rs              Document, View, Element, Node, Prop, Handler, MuiValue, …
├── format.rs           whitespace-only source formatter
├── loader.rs           cross-file component imports (Registry)
└── style.rs            color / anchor / shadow parsing (Rgba, Anchor, ShadowSpec)
```

## Notes

- **Recoverable** like `mikasa-syntax`: malformed input yields a partial
  `Document` with errors collected in `Document::errors`.
- Pure parser — no dependency on `mocida` or the runtime, so it builds anywhere.
- See `mocida/mui/ARCHITECTURE.md` for where this sits in the MUI pipeline.
