// Compare whole-process native Mikasa and C zlib on identical binary payloads.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { performance } from "node:perf_hooks";
import * as zlib from "node:zlib";

const [native, ref, requested = "21"] = process.argv.slice(2);
const runs = Number(requested);
if (!native || !ref || !Number.isInteger(runs) || runs < 3 || runs > 200) {
  throw new Error("usage: zlib_native.mjs NATIVE ZLIB_REFERENCE [RUNS=21]");
}
const common = { env: { ...process.env, LC_ALL: "C", PATH: "/nonexistent" }, timeout: 8000, maxBuffer: 1024 * 1024 };
function call(exe, op, input) {
  const response = spawnSync(exe, [op], { ...common, input });
  if (response.error) throw response.error;
  assert.equal(response.status, 0, response.stderr.toString());
  return response.stdout;
}

function fixture(bytes, make) {
  const out = Buffer.alloc(bytes);
  for (let i = 0; i < bytes; i++) out[i] = make(i);
  return out;
}
let state = 0xd35decda;
const noise = fixture(320000, () => {
  state ^= state << 13;
  state ^= state >>> 17;
  state ^= state << 5;
  return state & 255;
});
const text = Buffer.from(Array.from({ length: 3200 }, (_, i) =>
  JSON.stringify({ id: i, topic: i % 3 ? "astra" : "mikasa", code: (i * 71) % 513, active: i % 2 === 0 }) + "\n"
).join(""));
const repeats = Buffer.from("Mikasa\0Astra moon stars moon stars!\n".repeat(8000));
const fields = ["compress_mikasa_ms", "compress_c_ms", "decompress_mikasa_ms", "decompress_c_ms"];
function percentile(xs, p) {
  return xs.toSorted((a, b) => a - b)[Math.round((xs.length - 1) * p)].toFixed(3);
}

console.log(["case", "bytes", "mikasa_encoded", "c_encoded", ...fields.flatMap(f => [f + "_p50", f + "_p95"])].join(","));
for (const [name, raw] of [["repetitive", repeats], ["jsonl", text], ["noisy", noise]]) {
  const mk = call(native, "c", raw);
  const c = call(ref, "c", raw);
  assert.deepEqual(call(ref, "d", mk), raw, "C decodes native output");
  assert.deepEqual(zlib.inflateSync(mk), raw, "Node zlib decodes native output");
  assert.deepEqual(call(native, "d", c), raw, "native decodes C output");
  for (const opt of [
    { level: 0 },
    { level: 5, strategy: zlib.constants.Z_FIXED },
    { level: 6 },
    { level: 6, strategy: zlib.constants.Z_HUFFMAN_ONLY },
  ]) {
    assert.deepEqual(call(native, "d", zlib.deflateSync(raw, opt)), raw);
  }
  // Both sides decode identical bytes from the C reference encoder.
  const cases = [[native, "c", raw], [ref, "c", raw], [native, "d", c], [ref, "d", c]];
  const times = cases.map(() => []);
  for (let i = 0; i < runs; i++) {
    for (let j = 0; j < cases.length; j++) {
      const k = (j + i) % cases.length;
      const start = performance.now();
      call(...cases[k]);
      times[k].push(performance.now() - start);
    }
  }
  console.log([name, raw.length, mk.length, c.length,
    ...times.flatMap(xs => [percentile(xs, 0.5), percentile(xs, 0.95)])].join(","));
}
