// Run with a freshly built Mikasa CLI and the wasm32-unknown-unknown target.
import {execFileSync} from 'node:child_process';
import {mkdtempSync,writeFileSync,readFileSync,copyFileSync,rmSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const cwd=mkdtempSync(join(tmpdir(),'mikasa-assemble-'));
const run=(bin,args)=>execFileSync(bin,args,{cwd,stdio:'inherit',env:{...process.env,CARGO_NET_OFFLINE:'true',CARGO_TARGET_DIR:join(cwd,'target')}});
const target=['--edition=2021','--target=wasm32-unknown-unknown','-Copt-level=z','-Cpanic=abort','-Cstrip=symbols'];
try {
  writeFileSync(join(cwd,'properties.kson'),'name = "asm_lab"\nversion = "1.0.0"\nedition = 2021\n');
  copyFileSync(join(root,'examples/native/assembly.mika'),join(cwd,'assembly.mika'));
  run(process.argv[2]?resolve(process.argv[2]):'mikasa',['build','--backend','rust','assembly.mika']);
  run('rustc',[...target,'--crate-type=rlib','--crate-name=mikasa_asm','dist/rust/__mikasa__/std/asm/src/lib.rs','-o','libmikasa_asm.rlib']);
  run('rustc',[...target,'--crate-type=cdylib','--extern','mikasa_asm=libmikasa_asm.rlib',join(root,'scripts/asm-bridge.rs'),'-o','asm.wasm']);
  const bytes=readFileSync(join(cwd,'asm.wasm'));
  if(WebAssembly.Module.imports(new WebAssembly.Module(bytes)).length)throw Error('Unexpected host import');
  writeFileSync(join(root,'site/assets/asm.wasm'),bytes);
  console.log('Built @asm',bytes.length,'bytes');
}finally{rmSync(cwd,{recursive:true,force:true})}
