import test from 'node:test';
import assert from 'node:assert/strict';
import {markdown} from './reference.mjs';
test('examples are escaped, labels are escaped and counterpart links stay on Pages',()=>{
 const text='# Borrow & inspect\n\n[Português](../pt-br/cli-reference.md)\n\n- [`mikasa fix`](#mikasa-fix)\n\n## mikasa fix\n\n```text\n<&> $&\n```';
 const html=markdown(text,'en');
 assert.match(html,/href="\/mikasa\/docs\/pt-br\/cli-reference\/"/);
 assert.match(html,/id="mikasa-fix"/);
 assert.match(html,/<pre><code data-lang="text">&lt;&amp;&gt; \$&amp;/);
 assert.match(html,/<li><a href="#mikasa-fix"><code>mikasa fix<\/code>/);
 assert.throws(()=>markdown('[x](javascript:alert)','en'));
 assert.throws(()=>markdown('```sh\nunclosed','en'));
});
