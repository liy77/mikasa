import assert from "node:assert/strict";
import { add, greet, invert } from "./math.mjs";

const result: number | bigint = add(20,22);
assert.equal(result,42);
assert.equal(greet("Mikasa"),"Hello Mikasa");
assert.equal(invert(true),false);
console.log("TypeScript ESM: 3 checks passed");
