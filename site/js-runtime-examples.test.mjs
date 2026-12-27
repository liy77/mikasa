import assert from 'node:assert/strict';
import test from 'node:test';
import {readFile,writeFile,mkdtemp,mkdir,rm} from 'node:fs/promises';
import {spawnSync} from 'node:child_process';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {markdown} from './reference.mjs';
import {renderDocumentationCode} from './highlight.mjs';

const specs=[
  {label:'Node.js',runtime:'node',file:'node-example.cjs',language:'javascript'},
  {label:'Bun',runtime:'bun',file:'bun-example.ts',language:'typescript'},
  {label:'Deno',runtime:'deno',file:'deno-example.ts',language:'typescript'},
];
async function examples(locale){
  const md=await readFile(new URL('../docs/'+locale+'/native-js.md',import.meta.url),'utf8');
  const match=/<!-- js-runtime-tabs:start -->\n([\s\S]*?)<!-- js-runtime-tabs:end -->/.exec(md.replace(/\r\n/g,'\n'));
  assert.ok(match,locale+' canonical runtime examples');
  const blocks=match[1].split(/^### /m).slice(1);
  assert.equal(blocks.length,3);
  const code=blocks.map((section,index)=>{
    const spec=specs[index],lines=section.split('\n');
    assert.equal(lines[0],spec.label);
    const fences=[...section.matchAll(/```(\w+)\n([\s\S]*?)\n```/g)];
    assert.equal(fences.length,2,spec.label);
    assert.equal(fences[0][1],spec.language);
    assert.equal(fences[1][1],'mikasa');
    assert.ok(fences[1][2].includes('JavaScript::with_executable("'+spec.runtime+'")'));
    assert.ok(fences[1][2].includes('js.run_file("'+spec.file+'"'));
    return {...spec,source:fences[0][2],mikasa:fences[1][2]};
  });
  return {md,code};
}

test('both locales publish identical runnable sources, with safe accessible runtime switch markup',async()=>{
  const en=await examples('en'),pt=await examples('pt-br');
  assert.deepEqual(en.code,pt.code);
  for(const [locale,doc] of [['en',en],['pt-br',pt]]){
    const html=renderDocumentationCode(markdown(doc.md,locale));
    assert.equal([...html.matchAll(/role="tab"/g)].length,3);
    assert.equal([...html.matchAll(/aria-selected="true"/g)].length,1);
    assert.equal([...html.matchAll(/data-runtime-panel="/g)].length,3);
    assert.match(html,/class="runtime-tablist" role="tablist" aria-label="[^"]+" hidden/);
    assert.doesNotMatch(html,/data-runtime-panel="[^"]+" hidden/,'all examples readable with JS off');
    assert.match(html,/data-lang="javascript"><span class="tok-keyword">const<\/span>/);
    assert.match(html,/data-lang="typescript"><span class="tok-keyword">const<\/span>/);
    assert.ok(html.includes('<span class="tok-type">number</span>'));
    assert.ok(html.includes('<span class="tok-property">version</span>'));
    assert.doesNotMatch(html,/js-runtime-tabs:(?:start|end)/);
    for(const spec of specs){
      assert.ok(html.includes('id="js-runtime-tab-'+spec.runtime+'"'));
      assert.ok(html.includes('aria-controls="js-runtime-panel-'+spec.runtime+'"'));
      assert.ok(html.includes('id="js-runtime-panel-'+spec.runtime+'"'));
    }
  }
});

test('runtime directive rejects malformed or incomplete examples',()=>{
  assert.throws(()=>markdown('<!-- js-runtime-tabs:start -->\n### Bun\n'+
    '```ts\nlet x=1\n```\n<!-- js-runtime-tabs:end -->','en'),/Expected complete/);
  assert.throws(()=>markdown('<!-- js-runtime-tabs:start -->\n','en'),/Unclosed/);
});

test('real runtime example files and Mikasa bridge produce the same version and total',
  {skip:!process.env.MIKASA_JS_DOC_BINARY?'set MIKASA_JS_DOC_BINARY and put Node/Bun/Deno on PATH for real-runtime QA':false},
  async t=>{
    const root=await mkdtemp(join(tmpdir(),'mikasa-js-docs-'));
    t.after(()=>rm(root,{recursive:true,force:true}));
    const {code}=await examples('en');
    const run=(exe,args,cwd)=>{
      const out=spawnSync(exe,args,{cwd,encoding:'utf8',timeout:20000,windowsHide:true});
      assert.equal(out.error,undefined,exe+' '+args.join(' '));
      assert.equal(out.status,0,exe+' '+args.join(' ')+'\n'+out.stdout+'\n'+out.stderr);
      return out.stdout.replace(/\r\n/g,'\n').trim();
    };
    for(const spec of code){
      const dir=join(root,spec.runtime);await mkdir(dir);
      await writeFile(join(dir,spec.file),spec.source+'\n');
      await writeFile(join(dir,'main.mika'),spec.mikasa+'\n');
      await writeFile(join(dir,'properties.kson'),"name='runtime_example'\nversion='0.1.0'\nedition=2021\n");
      const direct=run(spec.runtime,spec.runtime==='deno'?['run','--quiet',spec.file]:[spec.file],dir);
      const [version,total]=direct.split('\n');
      assert.ok(version.startsWith(spec.label+' '),direct);
      assert.equal(total,'42');
      const mikasa=process.env.MIKASA_JS_DOC_BINARY;
      run(mikasa,['check','main.mika'],dir);
      for(const args of [['run','--backend','vm','main.mika'],['run','--services','main.mika']])
        assert.equal(run(mikasa,args,dir),direct,spec.runtime+' '+args.join(' '));
      t.diagnostic(spec.label+' verified: '+version+' / '+total);
    }
  });
