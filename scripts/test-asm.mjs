// Run against a freshly built Mikasa CLI. No generated x86-64 code is executed.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

const bin=process.argv[2]||'mikasa';
const dir=mkdtempSync(join(tmpdir(),'mikasa-asm-'));
const file=join(dir,'assembly.mika');
const cases=[
  ['x64','mov eax, 7; add eax, 35; ret',[184,7,0,0,0,5,35,0,0,0,195]],
  ['x64','mov eax,-1; or eax, 0; xor eax,-2147483648; ret',[184,255,255,255,255,13,0,0,0,0,53,0,0,0,128,195]],
  ['x64','MOV R9, -1; RET',[73,185,255,255,255,255,255,255,255,255,195]],
  ['x64','mov [r12 - 8],r9;ret',[77,137,140,36,248,255,255,255,195]],
  ['x64','mov rax, -9223372036854775808;ret',[72,184,0,0,0,0,0,0,0,128,195]],
  ['x64','jmp missing;ret','err5'],
  ['x64','top: dec r10; jnz top; ret',[73,255,202,15,133,247,255,255,255,195]],
  ['wasm','i32.const 12 i32.const 0x2A i32.store i32.const 12 i32.load',42],
  ['wasm','i32.const 7 i32.const 35 i32.add',42],
  ['wasm','i32.const -2147483648',-2147483648],
  ['wasm','i32.const 2147483647 i32.const 1 i32.add',-2147483648],
  ['wasm','i32.const -65 i32.const 3 i32.mul i32.const 7 i32.sub',-202],
  ['wasm','i32.const 10 i32.const 7 i32.and i32.const 8 i32.or i32.const 3 i32.xor',9],
  ['wasm','i32.const 0'+' i32.const 1 i32.add'.repeat(52),52],
  ['wasm','', 'err1'],['wasm','i32.unknown','err2'],['wasm','i32.load','err4'],['wasm','i32.const 2147483648','err3'],
  ['wasm','i32.add','err4'],['wasm','i32.const 1 i32.const 0','err4'],
  ['x64','mov ebx,0;ret',[187,0,0,0,0,195]],['x64','mov bad,0;ret','err2'],['x64','mov eax,1;ret;ret','err4'],
  ['x64','mov eax,-2147483649;ret','err3'],['x64','mov eax,42','err4']
];
const body=cases.map(([arch,src],i)=>`
    match assemble_${arch}(${JSON.stringify(src)}) {
        Ok(bytes${i}) => {
            size${i} = bytes${i}.len()
            for j${i} in 0..(size${i} as i64) { println(bytes${i}[j${i} as usize]) }
        }
        Err(code${i}) => { println(0 - code${i}) }
    }
    println(999)`).join('\n');
try{
  writeFileSync(file,`import { assemble_x64, assemble_wasm } from @asm
import { reverse_bits } from @bits
import { find_text_from } from @str
func main() {
${body}
    println(reverse_bits(1))
    println(reverse_bits(-1))
    println(reverse_bits(reverse_bits(-42)))
    match find_text_from("ababab","aba",1) { Ok(idx) => { println(idx) } Err(e) => { println(-9) } }
    match find_text_from("abc","",3) { Ok(end) => { println(end) } Err(e2) => { println(-9) } }
    match find_text_from("abc","abc",-1) { Ok(bad) => { println(-9) } Err(e3) => { println(e3) } }
}
`);
  const invoke=(args)=>execFileSync(bin,[...args,file],{encoding:'utf8',timeout:120000}).replaceAll('\r','');
  invoke(['check']);
  const web=new WebAssembly.Instance(new WebAssembly.Module(
    readFileSync(new URL('../site/assets/asm.wasm',import.meta.url))
  )).exports;
  for(const args of [['vm','run'],['vm','run','--owned']]){
    const outputs=invoke(args).split('999\n');
    assert.equal(outputs.pop().trim(),'-9223372036854775808\n-1\n-42\n2\n3\n2');
    assert.equal(outputs.length,cases.length);
    for(const [i,[arch,source,expected]] of cases.entries()){
      const bytes=outputs[i].trim().split('\n').map(Number);
      for(const b of Buffer.from(source))web.put(b);
      const n=web.assemble(arch==='x64'?0:32,0,0);
      assert.deepEqual(bytes,n<0?[n]:Array.from({length:n},(_,j)=>web.byte_at(j)),source);
      if(typeof expected==='string')assert.deepEqual(bytes,[-Number(expected.slice(3))],source);
      else if(arch==='x64')assert.deepEqual(bytes,expected,source);
      else{
        const module=new WebAssembly.Module(Uint8Array.from(bytes));
        assert.deepEqual(WebAssembly.Module.imports(module),[]);
        assert.equal(new WebAssembly.Instance(module).exports.run(),expected,source);
      }
    }
    console.log(args.join(' '),cases.length,'assembler cases plus bits and str passed');
  }
}finally{rmSync(dir,{recursive:true,force:true})}
