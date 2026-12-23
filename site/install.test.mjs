import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const installerUrl = 'https://raw.githubusercontent.com/liy77/mikasa/main/scripts/install-sdk.sh';

test('both installation pages offer copyable curl instructions and an agent prompt', () => {
  for (const path of ['./docs/install/index.html', './docs/pt-br/install/index.html']) {
    const html = read(path);
    assert.match(html, /<h2 id="agent">/);
    assert.match(html, /data-copy="#install-agent-prompt"/);
    assert.match(html, /https:\/\/github\.com\/liy77\/mikasa\/blob\/main\/INSTALL\.md/);
    const block = html.match(/<pre id="install-commands"><code[^>]+>([\s\S]*?)<\/code><\/pre>/);
    assert.ok(block, path);
    assert.ok(block[1].includes(installerUrl), path);
    assert.match(block[1], /&amp;&amp;\s*\\?\s*bash install-mikasa\.sh/);
    assert.doesNotMatch(block[1], /\|\s*bash/);
    assert.match(html, /data-copy="#install-commands"/);
    assert.match(html, /nightly-2026-11-23/);
  }
});
