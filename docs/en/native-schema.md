# JSON validation: @schema / @zod

[Português (Brasil)](../pt-br/native-schema.md)

```mikasa
import { Schema } from @schema

func main() {
    player = Schema::object("{\"name\":{\"type\":\"string\",\"minLength\":2},\"score\":{\"type\":\"integer\",\"min\":0,\"default\":0}}")
    result = player.safe_parse("{\"name\":\"Ana\"}")
    if result.ok() { println(result.data()) }
    else {
        println(result.path())
        println(result.message())
    }
    result.close()
    player.close()
}
```

The output is normalized JSON: `{"name":"Ana","score":0}`. This is a native JSON validation API inspired by [Zod](https://zod.dev/basics), not the npm package or TypeScript type inference. `@zod` is an alias of `@schema`.

## Constructors and results

| Class method | Meaning |
|---|---|
| `Schema::from_spec(spec)` | Compile a JSON schema descriptor using the keywords below |
| `Schema::string()`, `number()`, `integer()`, `boolean()` | Primitive schemas |
| `Schema::object(fields)` | JSON object mapping property names to descriptors |
| `Schema::array(items)` | Array with a JSON item descriptor |
| `valid()` | Schema compiled successfully and is open |
| `safe_parse(input)` | Returns a `SchemaResult`, including the first issue or normalized JSON |
| `parse(input)` | Returns normalized JSON text, or the empty string on failure (not valid JSON); use safe_parse for errors. |
| `close()` | Release a schema/result (status 0, -7 if closed) |

`SchemaResult.ok()` is successful validation; `valid()` is whether its handle is live. `data()`, `path()`, `message()` return strings. On failure, data is empty; on success, path and message are empty. Error paths use RFC 6901 JSON Pointer, where the root is empty and `/a~1b/0` selects index 0 under key `a/b`. Close each result and schema. The native pool holds at most 64 live schemas/results; exhaustion makes the returned object invalid.

## Class builder without hand-written descriptor JSON

Mutations return 0 on success or -3 for incompatible changes and retain the previous schema on failure. -7 indicates a closed schema. Numeric bound setters accept integers; use a descriptor for fractional bounds. `field(name,child)` and `array_of(child)` **consume** the child schema (even on failure); do not reuse it. The parent retains a descriptor snapshot. `unknown(policy)` configures the object policy.

```mikasa
import { Schema } from @schema

func main() {
    name = Schema::string()
    score = Schema::integer()
    player = Schema::record()
    name_status = name.min_length(2)
    score_status = score.min(0)
    default_status = score.default_json("0")
    first = player.field("name",name)
    second = player.field("score",score)
    if name_status == 0 && score_status == 0 && default_status == 0 && first == 0 && second == 0 {
        println(player.parse("{\"name\":\"Ana\"}"))
    }
    player.close()
}
```

## Descriptor keywords

`type` is required: `string`, `number`, `integer`, `boolean`, `null`, `array`, `object`. Strings and arrays accept `minLength`/`maxLength` (Unicode scalar count or element count). Numbers accept inclusive `min`/`max`. Integers require an integer JSON number, not decimal/exponent representation. Integer bounds compare exactly; float bounds use finite binary64 and reject unsafe mixed comparisons. Objects require `fields` and accept `unknown`: `strip` (default), `keep`, `reject`. Arrays require `items`. Properties accept `optional`: true (accept omission, not null) or `default` (insert validated default when missing). Unknown descriptor keywords, invalid defaults and inverted constraints fail compilation.

```mikasa
import { Schema } from @zod

func main() {
    names = Schema::array("{\"type\":\"string\",\"maxLength\":8}")
    failed = names.safe_parse("[\"Ana\",false]")
    println(failed.path()) // /1
    failed.close()
    names.close()
}
```

Strict JSON (duplicate keys rejected, including escaped equivalents in unknown fields). All documents and descriptors are capped at 32 KiB, nesting at 32, node budget at 4096, and output at 64 KiB. No reference resolution, arbitrary callbacks, coercion, regex, unions, or implicit static type generation. The API is available through the Astra checked VM, hosted native broker and Rust backend via the same validator; freestanding AOT cannot invoke host services.