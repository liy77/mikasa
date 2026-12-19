import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { runInNewContext } from 'node:vm';
import test from 'node:test';

const script = await readFile(new URL('./assets/mikasa.js', import.meta.url), 'utf8');

function boot({ reduced = false, supported = true, withFlow = true } = {}) {
  let callback;
  let observed = [];
  let unobserved = [];
  let marked = [];
  const flow = { setAttribute(...args) { marked.push(args); } };
  const step = { parentElement: flow };
  flow.firstElementChild = step;
  runInNewContext(script, {
    navigator: {},
    document: {
      querySelectorAll(selector) {
        assert.equal(selector, '[data-contract-flow]');
        return withFlow ? [flow] : [];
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
  return { callback, observed, unobserved, marked, step };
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
