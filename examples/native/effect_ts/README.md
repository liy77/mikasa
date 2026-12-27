# Using the Effect package from Mikasa

With Node.js 22 and a Mikasa build containing the native Effect operators, run these commands in this directory.

```sh
npm ci
npm test
mikasa run main.mika
```

The client uses @js to call a named program. The example doubles 21 in JavaScript, checks the integer response and uses native Effect::map to add one. The output is 43. Close both the reply and the JS module when finished.

## Run a program from the lab

Copy a **Mikasa · @js** example beside programs.mjs and run it with Mikasa. The call to runChecked takes an example ID and an integer from 1 to 50. It returns a JSON object with ok, value and events on success and raises a JS error for a failed exit. To inspect failed exits as data, call run instead. In a browser, run also accepts an AbortSignal. The browser uses the bundled package and requires no installation.

## Add a program

The expose function in bridge.mjs supplies the whole installed package to each registered function. Use a trusted local ES module. Keep live services, scopes and callbacks in the JS process. Send JSON data over the bridge and choose call_int only for a safe integer response.

```js
import { expose } from "./bridge.mjs"

export const execute = expose({
  total: ({ Stream, Effect }, values) =>
    Stream.fromIterable(values).pipe(
      Stream.runCollect,
      Effect.map(items => items.reduce((sum, item) => sum + item, 0))
    )
})
```

Save this as totals.mjs. In main.mika, require totals.mjs and pass the JSON argument list `["total",[1,2,3]]` to execute. The native addition then gives 7. Only registered names are accepted. The default Effect timeout is 3000 ms. Keep the outer module call timeout longer. A timeout is cooperative and cannot preempt synchronous JavaScript.

## Maintain the lab

The programs in programs.mjs cover the runtime keys of the Effect namespace in effect 4.2.2. The coverage test checks the installed exports against the catalog. Multiple operations share a scenario. The catalog does not count erased TypeScript types or claim a native equivalent for every module in the ecosystem.

In the Mikasa source checkout, run npm test and npm run build here after changing the programs. Commit the generated site/assets/effect-interop.js with the source. Build output includes the upstream license. The site loads this module when the Effect TS tab opens.
