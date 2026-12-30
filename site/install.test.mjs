import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';

const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const installerUrl = 'https://raw.githubusercontent.com/liy77/mikasa/main/scripts/install-sdk.sh';

test('both installation pages offer copyable curl instructions and an agent prompt', () => {
  const releases = new Set();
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
    const release = html.match(/github\.com\/liy77\/mikasa\/releases\/tag\/(v\d+\.\d+\.\d+)/);
    assert.ok(release, path);
    releases.add(release[1]);
  }
  assert.equal(releases.size, 1, 'both locales name the same official release');
});

test('the SDK agent prompt is in English and stays identical across locales and INSTALL.md', () => {
  const prompts = ['./docs/install/index.html', './docs/pt-br/install/index.html'].map((path) => {
    const match = read(path).match(/<blockquote id="install-agent-prompt" lang="en">([^<]+)<\/blockquote>/);
    assert.ok(match, path);
    assert.match(match[1], /^Install Mikasa using https:\/\/github\.com\/liy77\/mikasa\/blob\/main\/INSTALL\.md\./);
    assert.match(match[1], /Read the official Mikasa skills .* and add them to this project\./);
    assert.doesNotMatch(match[1], /\b(?:sudo|Python|prerequisites)\b/i);
    return match[1];
  });
  assert.equal(prompts[0], prompts[1]);
  const guide = read('../INSTALL.md').match(/^> (Install Mikasa[^\n]+)$/m);
  assert.ok(guide, 'INSTALL.md');
  assert.equal(guide[1].replaceAll('`', ''), prompts[0]);
});
