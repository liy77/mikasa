import { test } from "node:test"
import assert from "node:assert/strict"
import { Effect } from "effect"
import { runChecked, catalog, run } from "./programs.mjs"
import { execute } from "./bridge.mjs"

test("catalog covers the installed Effect value exports", () => {
  assert.deepEqual(new Set(catalog.flatMap(x => x.names)),new Set(Object.keys(Effect)))
  assert.equal(new Set(catalog.map(x => x.id)).size,catalog.length)
})
test("only registered programs run",async () => {
  await assert.rejects(execute("constructor"),RangeError)
  await assert.rejects(run("unknown"),RangeError)
  await assert.rejects(run("loops",0),RangeError)
  assert.equal(await execute("doubled",21),42)
  assert.equal(await execute("sum",[1,2,3]),6)
})
test("operations return useful results, including cleanup and interruption",async () => {
  assert.deepEqual((await runChecked("release",5)).events,["inner","ensuring","release","scope"])
  assert.deepEqual((await runChecked("resolver",5)).value,[10,12])
  assert.deepEqual((await runChecked("stream",5)).value,[10,12,14])
  assert.deepEqual((await runChecked("state",5)).value,[5,true])
  assert.deepEqual((await runChecked("pubsub",5)).value,[5,5])
  assert.equal((await runChecked("metrics",5)).value,4)
  assert.ok((await runChecked("cancel",5)).events.includes("stop"))
})
for (const sample of catalog) test(sample.id,async () => {
  for (const n of [1,8]) {
    const result = await runChecked(sample.id,n)
    assert.equal(result.ok,true)
    assert.doesNotThrow(() => JSON.stringify(result))
  }
})
