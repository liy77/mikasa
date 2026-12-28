import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

const script = await readFile(new URL('./assets/mikasa.js', import.meta.url), 'utf8');

function boot({ reduced = false, supported = true, withFlow = true, withBenchmark = false } = {}) {
  let callback;
  let observed = [];
  let unobserved = [];
  let marked = [];
  const flow = { hasAttribute: (name) => name === "data-contract-flow", setAttribute(...args) { marked.push(args); } };
  const benchmark = { hasAttribute: () => false, setAttribute(...args) { marked.push(args); } };
  const step = { parentElement: flow };
  flow.firstElementChild = step;
  runInNewContext(script, {
    navigator: {},
    document: {
      querySelector(selector) {
        assert.ok(['.guide-disclosure','.docs-sidebar','.source-switch','.prose #compact-grep[data-compact-grep]'].includes(selector));
        return null;
      },
      querySelectorAll(selector) {
        if (selector === '[data-copy]' || selector === '[data-code-comparison]' || selector === '[data-js-runtime-tabs]') return [];
        assert.equal(selector, '[data-contract-flow], [data-benchmark-motion]');
        return [...(withFlow ? [flow] : []), ...(withBenchmark ? [benchmark] : [])];
      },
    },
    window: {
      matchMedia(query) {
        assert.equal(query, '(prefers-reduced-motion: no-preference)');
        return { matches: !reduced };
      },
    },
    IntersectionObserver: !supported ? undefined : class {
      constructor(fn) { callback = (entries) => fn(entries); }
      observe(target) { observed.push(target); }
      unobserve(target) { unobserved.push(target); }
    },
  });
  return { callback, observed, unobserved, marked, step, benchmark };
}

test('the first visible contract step triggers only decorative motion and is unobserved', () => {
  const { callback, observed, unobserved, marked, step } = boot();
  assert.deepEqual(observed, [step]);
  callback([{ target: step, isIntersecting: false }]);
  assert.deepEqual(marked, []);
  assert.deepEqual(unobserved, []);
  callback([{ target: step, isIntersecting: true }]);
  assert.deepEqual(marked, [['data-animated', '']]);
  assert.deepEqual(unobserved, [step]);
});

test('reduced motion, missing observer, and pages without a flow stay static', () => {
  for (const options of [{ reduced: true }, { supported: false }, { withFlow: false }]) {
    const { callback, observed, marked } = boot(options);
    assert.equal(callback, undefined);
    assert.deepEqual(observed, []);
    assert.deepEqual(marked, []);
  }
});


test('benchmark animates at most once even if visibility is reported twice', () => {
  const { callback, observed, unobserved, marked, benchmark } = boot({ withFlow: false, withBenchmark: true });
  assert.deepEqual(observed, [benchmark]);
  callback([{ target: benchmark, isIntersecting: true }, { target: benchmark, isIntersecting: true }]);
  assert.deepEqual(marked, [['data-animated', '']]);
  assert.deepEqual(unobserved, [benchmark]);
});

test('homepage benchmarks show the published 512-function compile medians and source link', async () => {
  const home = await readFile(new URL('./views/Home.mui', import.meta.url), 'utf8');
  const dashboard = await readFile(new URL('./docs/benchmarks/index.html', import.meta.url), 'utf8');
  const row = dashboard.match(/<th scope="row">512 functions<\/th><td>([\d.]+).*?<\/td><td>([\d.]+).*?<\/td><td>([\d.]+).*?<\/td>/);
  assert.ok(row, 'found published medians');
  const [astra, rust, c] = row.slice(1);
  assert.deepEqual([...home.matchAll(/style: "--build-ms: ([\d.]+)"\) \{\s*Span\(\) \{\s*Text\("[^"]+"\)\s*\}\s*Strong\(\) \{\s*Text\("([\d.]+) ms"\)/g)].map(match => match.slice(1)), [[astra, astra], [c, c], [rust, rust]]);
  assert.match(home, /href: "\\x23benchmarks"/);
  assert.match(home, /href: "\.\/docs\/benchmarks\/\\x23checked"/);
  assert.ok(home.indexOf('id: "benchmarks"') < home.indexOf('id: "paths-title"'), 'benchmark comes immediately after the hero, before the toolchain');
  assert.match(home, /512-function program/);
  assert.match(home, /Linux x86-64 with an AMD EPYC 9V45/);
  assert.match(home, /This is compile time, not runtime/);
});
