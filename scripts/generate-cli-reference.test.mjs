import test from 'node:test';
import assert from 'node:assert/strict';
import {children,collect} from './generate-cli-reference.mjs';

test('discover subcommands, not aliases, help or unrelated sections', () => {
  assert.deepEqual(children('Commands:\n  root   About [aliases: r]\n         continued line\n  other  About\n  help   Help\n\nOptions:\n  -x    Option'), ['root','other']);
});
test('walk nested commands without invoking a mutating entry point', () => {
  const f = new Map([['','Usage: tool <COMMAND>\n\nCommands:\n  init  Create\n  cfg   Configure'],['init','Usage: tool init'],['cfg','Usage: tool cfg\n\nCommands:\n  set  Write'],['cfg set','Usage: tool cfg set <VALUE>']]);
  assert.deepEqual(collect('tool', path=>f.get(path.join(' '))).map(x=>x.cmd),['tool','tool init','tool cfg','tool cfg set']);
  assert.throws(()=>collect('tool',()=> 'not a help message'),/Unexpected help/);
});
