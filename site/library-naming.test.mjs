import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { libraryComparisons } from './library-comparisons.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const read = path => readFileSync(join(root, path), 'utf8');

// Check the code that gets copied into Mikasa projects. Ignore string data
// (JSON keys, headers, etc.), comments and type names.
function check(source, label) {
  const code = source.replace(/"(?:\\.|[^"\\])*"|\/\/[^\n]*|\/\*[\s\S]*?\*\//g, '');
  const names = [...code.matchAll(/(?<![\w@])_*[a-z][\w]*[A-Z]\w*\b/g)].map(m => m[0]);
  assert.deepEqual([...new Set(names)], [], label);
}

test('non-UI standard library and examples use snake_case identifiers', () => {
  for (const dir of ['std', 'examples', 'scripts/benchmarks']) {
    for (const file of readdirSync(join(root, dir), { recursive: true })) {
      if (!file.endsWith('.mika') || /(?:^|[\\/])(?:mui|mocida|uikit|native_uikit)/i.test(file)) continue;
      const source = read(join(dir, file));
      if (/@(?:uikit|mocida|mui|propertyWrapper)\b/.test(source)) continue;
      check(source, file);
    }
  }
});

test('copyable Mikasa comparisons use current names in both languages', () => {
  for (const [key, pair] of libraryComparisons) {
    if (key !== 'native-uikit') check(pair.mikasa, key);
  }
  const image = read('site/assets/image-playground.js');
  assert.match(image, /Image::from_rgba\([^\n]*\brgba_bytes\)/);
});

test('result builder examples match the standard method spelling', () => {
  for (const lang of ['', 'pt-br/']) {
    const html = read('site/docs/' + lang + 'advanced/index.html');
    assert.match(html, /build_block\(parts:/);
    assert.doesNotMatch(html, /buildBlock/);
  }
});
