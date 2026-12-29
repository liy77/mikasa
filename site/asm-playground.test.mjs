import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import test from 'node:test';
import {asmSamples} from './assets/asm-samples.js';

const bridge=new WebAssembly.Module(await readFile(new URL('./assets/asm.wasm',import.meta.url)));
assert.deepEqual(WebAssembly.Module.imports(bridge),[]);
const asm=new WebAssembly.Instance(bridge).exports;
function assemble(source,bits=0,params=0,locals=0){
  for(const byte of Buffer.from(source))asm.put(byte);
  const n=asm.assemble(bits,params,locals);
  if(n<0)return n;
  return Buffer.from(Uint8Array.from({length:n},(_,i)=>asm.byte_at(i)));
}
function run(bytes,...args){
  const m=new WebAssembly.Module(bytes);
  assert.deepEqual(WebAssembly.Module.imports(m),[]);
  return new WebAssembly.Instance(m).exports.run(...args);
}
test('all browser templates assemble and integer modules execute with exact results',()=>{
  const outputs={module:42,params:42,choose:42,repeat:21,memory:42,long:27021597764222979n,watfloat:Math.PI*6.25,watsimd:42,watfunc:42};
  for(const pt of [true,false])for(const s of asmSamples(pt)){
    const out=assemble(s.source,s.bits,s.args.length,s.locals);
    assert.ok(Buffer.isBuffer(out),s.name);
    if(s.bits>0||s.bits===-1)assert.equal(run(out,...s.args.map(s.bits===64?BigInt:Number)),outputs[s.id]);
    else if(s.bits===-5){
      assert.equal(out.subarray(0,8).toString('hex'),'0061736d0d000100');
      assert.equal(asm.preview_safe(),0);
      assert.equal(asm.component_count(false),Number(s.id==='contract'));
      assert.equal(asm.component_count(true),1);
    }
    else if(s.bits<=-6)assert.ok(out.length>0);
    else if(!s.bits)assert.equal(out.at(-1),195);
    else assert.equal(out.length%4,0);
  }
});
test('REX, SIB, sign extension, branch displacements and immediate limits',()=>{
  for(const [source,hex] of [
    ['MOV R9, -1; RET','49b9ffffffffffffffffc3'],
    ['mov eax, 0x2A; ret','b82a000000c3'],
    ['mov rax, -9223372036854775808; ret','48b80000000000000080c3'],
    ['xor r8d,r9d; shl r8d, 3; ret','4531c841c1e003c3'],
    ['mov [r12 - 8], r9; ret','4d898c24f8ffffffc3'],
    ['lea rax,[rbp+16]; ret','488d8510000000c3'],
    ['call f; ret; f: mov eax,7; ret','e801000000c3b807000000c3'],
    ['top: dec r10; jnz top; ret','49ffca0f85f7ffffffc3'],
    ['cqo; idiv r9; ret','489949f7f9c3']
  ])assert.equal(assemble(source).toString('hex'),hex,source);
  for(const [source,code] of [['mov r8, eax; ret',-2],['mov rax,9223372036854775808;ret',-3],
    ['mov rax,-9223372036854775809;ret',-3],['jmp nowhere; ret',-5],['a: a: ret',-5],
    ['mov eax,1;ret;ret',-4],['mov eax,[eax];ret',-2],['inc 1;ret',-2]])assert.equal(assemble(source),code,source);
});
test('WASM integer types, locals, control flow and memory are validated',()=>{
  assert.equal(run(assemble('i64.const -9223372036854775808',64)),-9223372036854775808n);
  assert.equal(run(assemble('i32.const -1 i64.extend_i32_u',64)),4294967295n);
  assert.equal(run(assemble('i32.const 12 i32.const 0x12ab i32.store8 i32.const 12 i32.load8_u',32)),171);
  const cond=assemble('local.get 0 if i32.const 3 local.set 1 else i32.const 4 local.set 1 end local.get 1',32,1,1);
  assert.equal(run(cond,1),3);assert.equal(run(cond,0),4);
  for(const [s,code] of [['local.get 0',-3],['loop end',-4],['i64.const 1',-4],['i32.const 1 i64.const 2 i32.add',-4],
    ['i32.const 1 if else else end i32.const 0',-4],['block br 1 end i32.const 1',-4],['i32.const 0x',-3]])
    assert.equal(assemble(s,32),code,s);
  assert.equal(assemble('i32.const 1',32,17),-3);
  assert.equal(assemble(' '.repeat(65537)),-1);
  assert.equal(run(assemble('i32.const 42',32)),42);
});

test('SIMD and fixed-width instructions have independently decoded little-endian encodings',()=>{
  const expected={
    sse:'0f28c10f58c20f59c3c3',scalar:'f20f51c0f20f58c1c3',avx:'c4e17458c2c4e17c59c3c3',
    a64:'600480d2001c0091c0035fd6',neon:'20d4224e00dc236ec0035fd6',armfp:'2008621e0028631ec0035fd6',
    arm32:'2800a0e3020080e21eff2fe1',rv:'13056000930570003305b50267800000'
  };
  for(const [id,bytes] of Object.entries(expected)){
    const sample=asmSamples(false).find(s=>s.id===id);
    assert.equal(assemble(sample.source,sample.bits).toString('hex'),bytes,id);
  }
  for(const [bits,source] of [[0,'addps ymm0,ymm1;ret'],[0,'vmulps ymm1,xmm0,ymm3;ret'],
    [-2,'add x0,w1,x2;ret'],[-2,'fmul v0.4s,v1.4s,v32.4s;ret'],[-3,'mov r0,#256;ret'],
    [-4,'addi x1,x2,2048;ret'],[-4,'addi x1,x2,-2049;ret']])assert.ok(assemble(source,bits)<0,source);
});
test('WAT validates without instantiating imports or a start function',()=>{
  for(const source of ['(module (import "m" "f" (func)))','(module (func $s unreachable) (start $s))',
    '(module (table 2 funcref))','(module (memory 1))','(module (memory 1 17))']){
    assert.ok(WebAssembly.validate(assemble(source,-1)));
    assert.equal(asm.preview_safe(),0);
  }
  assert.equal(assemble('(module (func invalid))',-1),-2);
  assert.equal(assemble('(module (func (result i32) f32.const 1))',-1),-4);
  const good=assemble('(module (memory 1 2) (func (export "run") (result f32) f32.const 1.5))',-1);
  assert.equal(asm.preview_safe(),1);
  assert.equal(run(good),1.5);
});

test('WAT and components exceed 64 KiB in both directions and preserve the module kind',()=>{
  const inner='(memory 2 2) (data (i32.const 0) "'+'x'.repeat(70000)+'") (func (export "run") (result i32) i32.const 69999 i32.load8_u)';
  const core=assemble('(module '+inner+')',-1);
  assert.ok(core.length>65536);
  assert.equal(run(core),120);
  const source='(component (core module '+inner+'))';
  const component=assemble(source,-5);
  assert.ok(component.length>65536);
  assert.deepEqual(assemble(source,-1),component);
  assert.equal(asm.preview_safe(),0);
  assert.equal(assemble('(module)',-5),-2);
  assert.equal(assemble('(component (core module (func (result i32) f32.const 1)))',-5),-4);
  assert.ok(assemble('(component)',-5).length===8);
});
test('extended assembly handles seven instruction sets and rejects unsupported operands',()=>{
  const expected={
    x86stack:'5589e58b450883c0075dc3',avx512:'62f1744858c2c3',x64index:'8b44b708c3',
    armstack:'10402de92840a0e3020084e21080bde8',thumb:'232007307047',
    armloop:'600080d2000400d1e0ffffb5c0035fd6',armsve:'e0e398252000a204c0035fd6',
    rv32:'130530001305f5ffe31e05fe67800000',rvfloat:'53f0200067800000',rvvector:'d780210267800000'
  };
  for(const [id,bytes] of Object.entries(expected)){
    const s=asmSamples(false).find(s=>s.id===id);
    assert.equal(assemble(s.source,s.bits).toString('hex'),bytes,id);
    assert.ok(assemble('unknown_op xyz',s.bits)<0);
  }
});
