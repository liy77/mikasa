// Validate the hand-maintained bilingual standard-library reference and the
// source-backed individual library catalogue. Do not regenerate manual prose:
// backend constraints and verified examples are editorial, not derivable from
// scanning a function declaration.
import {readFileSync, existsSync} from 'node:fs';
import {dirname, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';
import {
  allLibraries, legacyLibraryGuides, nativeLibraryGuides, moduleSections,
  rawServiceGuides, rawServiceSymbols, documentsSymbol
} from '../site/library-guides.mjs';

const root=resolve(dirname(fileURLToPath(import.meta.url)),'..');
const read=path=>readFileSync(resolve(root,path),'utf8');
const exists=path=>existsSync(resolve(root,path));
const opts=process.argv.slice(2);
assert(opts.length===0||opts.join(' ')==='--check','Usage: node scripts/stdlib-reference.mjs [--check]');
const locales=['en','pt-br'];
const legacy=new Set(legacyLibraryGuides.map(g=>g.section));
assert.equal(new Set(allLibraries.map(g=>g.key)).size,allLibraries.length,'Duplicate library route');
assert.equal(new Set(allLibraries.map(g=>g.file)).size,allLibraries.length,'Duplicate library guide');
const catalogueModules=new Set(allLibraries.map(g=>g.module));
for(const g of legacyLibraryGuides){
  if(g.example)assert.ok(exists(g.example),'Missing repository example: '+g.example);
  if(g.manual)for(const locale of locales)assert.ok(exists('docs/'+locale+'/'+g.manual),'Missing manual '+locale+'/'+g.manual);
  for(const related of g.related||[])assert.ok(allLibraries.some(lib=>lib.key===related),'Missing related library: '+related);
}

// The Rust registry is the canonical source of library identities. No second
// list in this script has to be kept in sync when a built-in is registered.
const registry=read('crates/mikasa-syntax/src/builtin_imports.rs');
const table=registry.match(/pub const RESERVED:\s*&\[\(&str,\s*&str\)\]\s*=\s*&\[([\s\S]*?)\];/);
assert.ok(table,'Missing canonical reserved import table');
const registered=[...table[1].matchAll(/\("(\w+)",\s*"(\w+)"\)/g)].map(m=>[m[1],m[2]]);
assert.ok(registered.length>30,'Reserved import registry unexpectedly incomplete');
for(const [alias,module] of registered)assert.ok(catalogueModules.has(module),'Missing guide for @'+alias+' ('+module+')');
const portable=read('crates/mikasa-syntax/src/portable_std.rs');
for(const [,name] of portable.matchAll(/name:\s*"(\w+)"/g))assert.ok(catalogueModules.has(name),'Missing portable library guide: '+name);

for(const locale of locales){
  const path='docs/'+locale+'/stdlib-reference.md';
  const md=read(path);
  const sections=moduleSections(md);
  // The first three sections contain execution guidance and the index; the
  // final section describes scope. Everything between them is a module entry.
  const entries=[...sections.keys()].slice(3,-1);
  assert.deepEqual(new Set(entries),legacy,'Canonical legacy sections do not match catalogue: '+path);
  for(const section of legacy){
    assert.ok(sections.get(section)?.trim(),'Empty module section: '+locale+'/'+section);
    assert.ok(md.includes('- ['+section+']('),'Missing module index link: '+locale+'/'+section);
  }
  for(const guide of nativeLibraryGuides){
    const file='docs/'+locale+'/'+guide.file;
    const contents=read(file);
    assert.ok(contents.trim().length>700,'Empty or incomplete guide: '+file);
    assert.ok(exists('docs/'+guide.file),'Missing root guide: '+guide.file);
    const other=locale==='en'?'pt-br':'en';
    assert.ok(contents.includes('(../'+other+'/'+guide.file+')'),'Missing localized counterpart: '+file);
    if(guide.sharedApi){
      assert.ok(contents.includes('('+guide.sharedApi+')'),'Missing shared API link: '+file);
      assert.ok(allLibraries.some(g=>g.file===guide.sharedApi),'Unknown shared API: '+guide.sharedApi);
    }
  }
}

const loader=read('crates/astra-vm/src/loader.rs');
let count=0;
for(const guide of rawServiceGuides()){
  const names=rawServiceSymbols(guide,loader,read('std/'+guide.module+'.mika'));
  count+=names.length;
  for(const locale of locales){
    const md=read('docs/'+locale+'/'+guide.file);
    for(const name of names)assert.ok(documentsSymbol(guide,md,name),locale+' '+guide.module+': missing '+name);
  }
}
assert.ok(count>=166,'Native raw-service catalogue unexpectedly incomplete');
console.log(allLibraries.length+' library routes / '+count+' public raw service signatures; checked PT-BR and EN without rewriting descriptions.');
