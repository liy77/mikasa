import assert from 'node:assert/strict';
import test from 'node:test';
import { highlight, renderDocumentationCode } from './highlight.mjs';

function textContent(html) {
  const refs = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#39;': "'", '&#13;': '\r' };
  return html.replace(/<span class="tok-[a-z]+">|<\/span>/g, '')
    .replace(/&(?:amp|lt|gt|quot|#39|#13);/g, match => refs[match]);
}

const cases = [
  {
    language: 'mikasa',
    source: `#[needs(io)]
func int resposta(n: int) { return n + 42 } // comentário café
println("Tom & Jerry: \${resposta(6)} // não é comentário")
for i in 1..10 { print(i) }`,
    spans: [
      ['keyword', '#[needs'], ['keyword', 'func'], ['function', 'resposta'],
      ['type', 'int'], ['number', '42'], ['comment', '// comentário café'],
      ['string', '"Tom & Jerry: ${resposta(6)} // não é comentário"'],
      ['number', '1'], ['number', '10'],
    ],
  },
  {
    language: 'rust',
    source: `pub fn run<'a>(name: &'a str) -> i32 {
  /* outer /* inner */ comment */
  println!(r##"Rust & <HTML> // not comment"##);
  let byte = b'x';
  42_i32
}`,
    spans: [
      ['keyword', 'pub'], ['keyword', 'fn'], ['constant', "'a"],
      ['operator', '->'], ['type', 'i32'], ['function', 'println'],
      ['comment', '/* outer /* inner */ comment */'],
      ['string', 'r##"Rust & <HTML> // not comment"##'],
      ['string', "b'x'"], ['number', '42_i32'],
    ],
  },
  {
    language: 'shell',
    source: [
      'git clone https://example.invalid/mikasa.git#branch',
      'cd mikasa',
      'cargo build --offline -p mikasa # cache only',
      'printf "%s" "\$HOME" && astra run hello.ast',
      '.\\hello.exe',
    ].join('\n'),
    spans: [
      ['function', 'git'], ['keyword', 'clone'], ['string', 'https://example.invalid/mikasa.git#branch'],
      ['function', 'cd'], ['function', 'cargo'], ['keyword', 'build'],
      ['property', '--offline'], ['property', '-p'], ['comment', '# cache only'],
      ['string', '"%s"'], ['string', '"$HOME"'], ['operator', '&&'],
      ['function', 'astra'], ['keyword', 'run'], ['string', 'hello.ast'], ['function', '.\\hello.exe'],
    ],
  },
  {
    language: 'toml',
    source: `[lib]
crate-type = ["rlib", "cdylib"] # two targets
ready = true
retries = 3
"section.key" = """multi
# still inside the string
line"""`,
    spans: [
      ['property', 'lib'], ['property', 'crate-type'], ['string', '"rlib"'],
      ['comment', '# two targets'], ['constant', 'true'], ['number', '3'],
      ['property', '"section.key"'], ['string', '"""multi\n# still inside the string\nline"""'],
    ],
  },
  {
    language: 'json',
    source: '{"message": "<tag>&", "count": 42, "flags": [true, false, null]}',
    spans: [
      ['property', '"message"'], ['string', '"<tag>&"'], ['number', '42'],
      ['constant', 'true'], ['constant', 'false'], ['constant', 'null'],
    ],
  },
  { language: 'text', source: '42\n  compilação <script>alert("&")</script>\n', spans: [] },
  {
    language: 'mikasa',
    source: `class Counter {
    value: i32
    static Counter zero() { return Counter { value: 0 } }
}`,
    spans: [
      ['keyword', 'class'], ['type', 'Counter'], ['type', 'i32'],
      ['keyword', 'static'], ['number', '0'],
    ],
  },
  {
    language: 'mikasa',
    source: `func int processar(valor: int) {
    defer { println("primeira limpeza") }
    guard valor > 0 else {
        return -1
    }
    return valor
}`,
    spans: [
      ['keyword', 'defer'], ['keyword', 'guard'], ['keyword', 'else'],
      ['keyword', 'return'], ['function', 'println'], ['string', '"primeira limpeza"'],
    ],
  },
  {
    language: 'mikasa',
    source: `auto n = 7
test "adds" {
    assert n == 7
}`,
    spans: [
      ['keyword', 'auto'], ['keyword', 'test'], ['keyword', 'assert'],
    ],
  },
  {
    language: 'mikasa',
    source: `func int add_points(score: int, earned: int)
    requires { score >= 0 && earned >= 0 }
    ghost { expected = score + earned }
    ensures { result == expected }
{
    return score + earned
}
struct Inventory {
    quantity: int
    invariant { quantity >= 0 }
}`,
    spans: [
      ['keyword', 'requires'], ['keyword', 'ghost'], ['keyword', 'ensures'],
      ['keyword', 'invariant'], ['keyword', 'func'], ['type', 'int'],
      ['function', 'add_points'], ['number', '0'],
    ],
  },
];

for (const { language, source, spans } of cases) {
  test(`${language} selects the expected landmarks and preserves exact copy text`, () => {
    const rendered = highlight(source, language);
    assert.equal(textContent(rendered), source);
    const tokens = [...rendered.matchAll(/<span class="tok-([a-z]+)">([\s\S]*?)<\/span>/g)]
      .map(([, kind, value]) => [kind, textContent(value)]);
    if (language === 'text') assert.deepEqual(tokens, []);
    for (const [kind, value] of spans) {
      assert.ok(tokens.some(token => token[0] === kind && token[1] === value),
        `expected ${kind} token ${JSON.stringify(value)} in ${JSON.stringify(tokens)}`);
    }
    assert.doesNotMatch(rendered, /<(?:script|tag|HTML)\b/);
    assert.equal(highlight(source, language), rendered);
  });
}

test('decodes once, preserves selectors and spacing, and safely re-escapes author text', () => {
  const markup = '<aside>Unchanged &amp; <code>inline()</code></aside>\n'
    + `<pre id="copy" class="console"><code data-lang='shell'>printf '&lt;tag&gt; &#128038; &#xE9; &amp;copy;'`
    + '\r\n  cd docs</code></pre>';
  const rendered = renderDocumentationCode(markup);
  assert.match(rendered, /^<aside>Unchanged &amp; <code>inline\(\)<\/code><\/aside>\n<pre id="copy" class="console"><code data-lang='shell'>/);
  const code = /<code data-lang='shell'>([\s\S]+)<\/code>/.exec(rendered)[1];
  assert.equal(textContent(code), "printf '<tag> 🐦 é &copy;'\n  cd docs");
});

test('rejects malformed fixtures instead of silently publishing uncolored docs', () => {
  assert.throws(() => renderDocumentationCode('<pre><code data-lang="rust">let x'), /Unclosed/);
  assert.throws(() => renderDocumentationCode('<pre>plain text</pre>'), /Expected one/);
  assert.throws(() => renderDocumentationCode('<pre><code data-lang="mikasa"><script></code></pre>'), /Escape </);
  assert.throws(() => renderDocumentationCode('<pre><code data-lang="text">&copy;</code></pre>'), /Unsupported character reference/);
  assert.throws(() => highlight('test', 'unknown'), /Unknown code language/);
});

test('managed import and the UTF-8 example use real syntax colors',()=>{
 const source='import { Buffer } from @buffer\nmut message = utf8_copy_span("Hi:",0,3) // byte count';
 const html=highlight(source,'mikasa');
 assert.equal(textContent(html),source);
 for(const [kind,token] of [['keyword','import'],['property','@buffer'],['keyword','mut'],['string','&quot;Hi:&quot;'],['number','3'],['comment','// byte count']]){
   assert.ok(html.includes('<span class="tok-'+kind+'">'+token+'</span>'),kind+' '+token);
 }
});
