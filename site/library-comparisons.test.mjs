import test from 'node:test';
import assert from 'node:assert/strict';
import { libraryComparisons, renderLibraryComparison } from './library-comparisons.mjs';

test('comparison guides expose identical source in both locales and distinct copy targets', () => {
  assert.ok(libraryComparisons.size >= 9);
  assert.ok(libraryComparisons.has("native-uikit"));
  assert.ok(libraryComparisons.has('native-c-ffi'));
  for (const [key, pair] of libraryComparisons) {
    const html = renderLibraryComparison(key, 'en');
    const pt = renderLibraryComparison(key, 'pt-br');
    for (const lang of ['rust','mikasa']) {
      const code = new RegExp(`<code data-lang="${lang}" id="library-comparison-${lang}">([\\s\\S]*?)</code>`);
      const expected = pair[lang].replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
      assert.equal(html.match(code)?.[1], expected, key);
      assert.equal(pt.match(code)?.[1], expected, key);
      assert.ok(html.includes(`data-copy="#library-comparison-${lang}"`));
    }
    assert.match(html, /type="range" min="0" max="100" value="50" step="1"/);
    assert.match(html, /role="status" data-copy-status/);
    assert.match(html, /data-comparison-controls hidden/);
    assert.equal((html.match(/data-comparison-pane=/g) || []).length, 2);
    assert.ok(pt.includes('Copiar'));
    assert.ok(html.includes('Rust dependencies:'));
    assert.notEqual(html, pt);
  }
  assert.equal(renderLibraryComparison('unrelated-guide','en'), '');
});
