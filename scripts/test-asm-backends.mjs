// Compare source, diagnostics and exact binary output across installed toolchains.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {asmSamples} from '../site/assets/asm-samples.js';

const [mikasa,astra]=process.argv.slice(2).map(v=>resolve(v));
if(!mikasa||!astra)throw Error('Provide paths to the Mikasa and Astra CLIs with JIT');
const dir=mkdtempSync(join(tmpdir(),'mikasa-backends-'));
const asm=new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../site/assets/asm.wasm',import.meta.url)))).exports;
const targets=['x86','x64','arm32','thumb','arm64','rv32','rv64'];
const cases=asmSamples(false).filter(s=>s.bits<=-6);
const expected=[];
const checks=cases.map(({bits,source},i)=>{
  for(const b of Buffer.from(source))asm.put(b);
  const size=asm.assemble(bits,0,0);
  assert.ok(size>0);
  for(let j=0;j<size;j++)expected.push(asm.byte_at(j));
  return `    match assemble_target("${targets[-bits-6]}",${JSON.stringify(source.replaceAll('\n','; '))}) {
        Ok(b${i}) => {
            len${i} = b${i}.len()
            for j${i} in 0..(len${i} as i64) { println(b${i}[j${i} as usize]) }
        }
        Err(e${i}) => { println(0-e${i}) }
    }`;
});
const data='(memory 2 2) (data (i32.const 0) "'+'x'.repeat(70000)+'")';
for(const [i,src] of ['(module '+data+')','(component (core module '+data+'))'].entries()){
  for(const b of Buffer.from(src))asm.put(b);
  const n=asm.assemble(i?-5:-1,0,0);
  assert.ok(n>65536);
  expected.push(n);
  checks.push(`    match assemble_${i?'component':'wat'}(${JSON.stringify(src)}) {
        Ok(bytes${i}) => { println(bytes${i}.len()) }
        Err(code${i}) => { println(0-code${i}) }
    }`);
}
try{
  writeFileSync(join(dir,'properties.kson'),'name = "asm_parity"\nversion = "1.0.0"\nedition = 2021\n');
  writeFileSync(join(dir,'main.mika'),`import { assemble_target, assemble_component, assemble_wat } from @asm
func main() {
${checks.join('\n')}
}
`);
  function run(bin,args){
    return execFileSync(bin,[...args,'main.mika'],{cwd:dir,encoding:'utf8',timeout:240000,maxBuffer:4*1024*1024}).replaceAll('\r','').trim();
  }
  run(mikasa,['check']);
  for(const [label,bin,args] of [
    ['Mikasa Native',mikasa,['run']],['Astra VM',astra,['run']],
    ['Mikasa JIT',mikasa,['jit']],['Astra JIT',astra,['jit']],
    ['Mikasa generated Rust',mikasa,['run','--backend','rust']]
  ]){
    const text=run(bin,args);
    assert.ok(text.endsWith(expected.join('\n')),label+' output mismatch: '+text.slice(-550));
    console.log(label+' passed');
  }
}finally{rmSync(dir,{recursive:true,force:true})}
