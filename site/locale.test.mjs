import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync,readdirSync} from 'node:fs';

const docs=new URL('./docs/',import.meta.url);
const read=url=>readFileSync(url,'utf8');
const arrowDeclaration = /\bfunc(?:<[^>\n]+>)?\s+[A-Za-z_]\w*(?:<[^>\n]+>)?\s*\([^\n{}]*\)\s*->/;

test('each English guide links to its Portuguese counterpart and back',()=>{
  const routes=['',...readdirSync(docs,{withFileTypes:true}).filter(d=>d.isDirectory()&&d.name!=='pt-br').map(d=>d.name+'/')];
  for(const route of routes){
    const en=new URL(route+'index.html',docs), pt=new URL('pt-br/'+route+'index.html',docs);
    for(const [source,target,lang] of [[en,pt,'pt-BR'],[pt,en,'en']]){
      const html=read(source);
      const links=[...html.matchAll(/<a\s[^>]*>/g)].map(m=>m[0]);
      assert.ok(links.some(a=>a.includes('hreflang="'+lang+'"')&&new URL(a.match(/href="([^"]+)"/)[1]+'index.html',source).href===target.href),'Missing counterpart on '+source.pathname);
    }
  }
});

test('repository references have two languages and keep runnable examples unchanged', () => {
  const root = new URL('../docs/', import.meta.url);
  const references = readdirSync(root).filter(name =>
    name.endsWith('.md') && name !== 'README.md' && !name.startsWith('TODO'));
  const examples = text => [...text.matchAll(/^```[^\n]*\n[\s\S]*?^```[^\n]*/gm)]
    .map(match => match[0].replaceAll('\r\n', '\n'));

  for (const name of [...references, 'classes.md']) {
    const en = read(new URL('en/' + name, root));
    const pt = read(new URL('pt-br/' + name, root));
    const reference = name === 'classes.md' ? en : read(new URL(name, root));
    assert.ok(en.includes('(../pt-br/' + name + ')'), 'Missing Portuguese link: ' + name);
    assert.ok(pt.includes('(../en/' + name + ')'), 'Missing English link: ' + name);
    assert.deepEqual(examples(en), examples(reference), 'Changed English example: ' + name);
    assert.deepEqual(examples(pt), examples(reference), 'Changed Portuguese example: ' + name);
  }
});

test('both contracts guides embed the exact runnable source examples', () => {
  const originals = [
    'examples/mikasa/contracts-score.mika',
    'examples/mikasa/contracts-score-bug.mika',
    'examples/mikasa/contracts-old-field.mika',
    'examples/mikasa/type_invariants.mika',
    'examples/mikasa/verify_damage.mika',
    'examples/mui/inventory/inventory.mui',
  ].map(path => read(new URL('../' + path, import.meta.url)).replaceAll('\r\n', '\n').trimEnd());
  for (const locale of ['', 'pt-br/']) {
    const page = read(new URL(locale + 'contracts/index.html', docs));
    const flow = page.match(/<ol class="contract-flow" data-contract-flow>([\s\S]*?)<\/ol>/);
    assert.ok(flow, locale + ' static contract flow');
    assert.equal((flow[1].match(/<li>/g) || []).length, 3, locale + ' contract flow has three stages');
    assert.doesNotMatch(flow[1], /\bhidden\b/, locale + ' content must work without animation');
    const examples = [...page.matchAll(/<code data-lang="mikasa">([\s\S]*?)<\/code>/g)]
      .map(m => m[1].replaceAll('\r\n', '\n').replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&'));
    assert.deepEqual(examples, originals, locale + ' code examples');
  }
});

test('both standard library matrices keep direct AOT and JIT separate', () => {
  for (const locale of ['', 'pt-br/']) {
    const page = read(new URL(locale + 'libraries/index.html', docs));
    const matrix = page.match(/<table data-backend-matrix>([\s\S]*?)<\/table>/)?.[1];
    assert.ok(matrix, locale + ' stdlib matrix');
    const headings = [...matrix.matchAll(/<th scope="col">([^<]+)<\/th>/g)].map(m => m[1]);
    assert.equal(headings.length, 5);
    assert.deepEqual(headings.slice(1,4), ['Mikasa Native (AOT)', 'Astra VM', 'JIT']);
    assert.match(headings[4], /Rust/);
    const rows = [...matrix.matchAll(/<tr><th scope="row">[\s\S]*?<\/tr>/g)].map(m => m[0]);
    assert.ok(rows.length >= 7);
    for (const row of rows) assert.equal([...row.matchAll(/<td>/g)].length, 4);
  }
});

test('both standard library guides embed the exact runnable examples', () => {
  const sources = [
    'stdlib-typed-json.mika',
    'stdlib-csv.mika',
    'stdlib-paths.mika',
    'stdlib-http-guarded.mika',
  ].map(name => read(new URL('../examples/mikasa/' + name, import.meta.url)).replaceAll('\r\n', '\n').trimEnd());
  for (const locale of ['', 'pt-br/']) {
    const page = read(new URL(locale + 'libraries/index.html', docs));
    const examples = [...page.matchAll(/<code data-lang="mikasa">([\s\S]*?)<\/code>/g)]
      .map(m => m[1].replaceAll('\r\n', '\n').replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&'));
    assert.deepEqual(examples.slice(-sources.length), sources, locale + ' std library examples');
  }
});

test('both library guides use the same local ML-KEM example without key output', () => {
  const sample = read(new URL('../examples/mikasa/ml-kem-768.mika', import.meta.url))
    .replaceAll('\r\n', '\n').trimEnd();
  assert.deepEqual([...sample.matchAll(/^\s*(println\(.*\))$/gm)].map(m => m[1]), [
    'println("ML-KEM-768 exchange complete")',
  ]);
  for (const locale of ['', 'pt-br/']) {
    const page = read(new URL(locale + 'libraries/index.html', docs));
    const text = [...page.matchAll(/<code data-lang="mikasa">([\s\S]*?)<\/code>/g)]
      .map(m => m[1].replaceAll('\r\n', '\n').replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&'));
    assert.ok(text.includes(sample), locale + ' ML-KEM example');
  }
});

test('Mikasa examples document the canonical return type before the name', () => {
  const scan = root => {
    for (const entry of readdirSync(root, {withFileTypes: true})) {
      const file = new URL(entry.name + (entry.isDirectory() ? '/' : ''), root);
      if (entry.isDirectory()) {
        if (entry.name !== 'superpowers') scan(file);
      } else if (/\.(mika|md|html)$/.test(entry.name)) {
        const text = read(file);
        const samples = entry.name.endsWith('.mika') ? [text] : [
          ...[...text.matchAll(/^```(?:mika|mikasa)\b[^\n]*\n([\s\S]*?)^```/gm)].map(m => m[1]),
          ...[...text.matchAll(/<code data-lang="mikasa">([\s\S]*?)<\/code>/g)]
            .map(m => m[1].replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&')),
        ];
        for (const sample of samples) {
          assert.doesNotMatch(sample, arrowDeclaration, file.pathname);
        }
      }
    }
  };
  for (const root of [docs, new URL('../docs/', import.meta.url), new URL('../examples/', import.meta.url)]) scan(root);
});


test('both advanced guides teach guards and embed the same runnable examples', () => {
  const files = [
    ['guard-demo-source', 'guard-and-defer.mika'],
    ['optional-demo-source', 'optional-default.mika'],
  ];
  for (const locale of ['', 'pt-br/']) {
    const page = read(new URL(locale + 'advanced/index.html', docs));
    assert.ok(page.indexOf('id="guard"') < page.indexOf('id="defer"'), locale + ' guard comes first');
    assert.match(page, /href="\.\.\/contracts\/#functions"/);
    assert.match(page, /href="\.\.\/libraries\/#guarded-http"/);
    for (const [id, name] of files) {
      const block = page.match(new RegExp('<code data-lang="mikasa" id="' + id + '">([\\s\\S]*?)<\\/code>'));
      assert.ok(block, locale + ' missing ' + id);
      const actual = block[1].replaceAll('\r\n', '\n').replaceAll('&lt;', '<').replaceAll('&gt;', '>').replaceAll('&amp;', '&');
      const expected = read(new URL('../examples/mikasa/' + name, import.meta.url)).replaceAll('\r\n', '\n').trimEnd();
      assert.equal(actual, expected, locale + ' ' + name);
    }
  }
});
