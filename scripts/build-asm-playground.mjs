// Run with a freshly built Mikasa CLI and the wasm32-unknown-unknown target.
import {execFileSync} from 'node:child_process';
import {mkdtempSync,writeFileSync,readFileSync,copyFileSync,rmSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';
const root=fileURLToPath(new URL('../',import.meta.url));
const cwd=mkdtempSync(join(tmpdir(),'mikasa-assemble-'));
const target=process.env.MIKASA_ASM_TARGET||join(cwd,'target');
const run=(bin,args)=>execFileSync(bin,args,{cwd,stdio:'inherit',env:{...process.env,CARGO_NET_OFFLINE:'true',CARGO_TARGET_DIR:target}});
try {
  writeFileSync(join(cwd,'properties.kson'),'name = "asm_lab"\nversion = "1.0.0"\nedition = 2021\n');
  copyFileSync(join(root,'examples/native/assembly.mika'),join(cwd,'assembly.mika'));
  run(process.argv[2]?resolve(process.argv[2]):'mikasa',['build','--backend','rust','assembly.mika']);
  writeFileSync(join(cwd,'Cargo.toml'),`[package]
name = "asm_lab"
version = "0.1.0"
edition = "2021"
[workspace]
[lib]
crate-type = ["cdylib"]
path = "bridge.rs"
[dependencies]
mikasa_asm = { path = "dist/rust/__mikasa__/std/asm" }
wasmparser = { version = "=0.252.0", default-features = false, features = ["std", "validate", "features", "simd", "component-model"] }
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
`);
  copyFileSync(join(root,'scripts/asm-bridge.rs'),join(cwd,'bridge.rs'));
  run('cargo',['build','--offline','--target','wasm32-unknown-unknown','--release']);
  const bytes=readFileSync(join(target,'wasm32-unknown-unknown/release/asm_lab.wasm'));
  if(WebAssembly.Module.imports(new WebAssembly.Module(bytes)).length)throw Error('Unexpected host import');
  writeFileSync(join(root,'site/assets/asm.wasm'),bytes);
  console.log('Built @asm',bytes.length,'bytes');
}finally{rmSync(cwd,{recursive:true,force:true})}
