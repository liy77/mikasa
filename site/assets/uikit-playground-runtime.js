// Fixed-capability simple-form runtime. Runs inside a dedicated worker.
import createModule from './mocida/mui-web.js';
import {compileUIKit} from './uikit-playground-compiler.js';
export const MAX_WASM_PAGES=1024, MAX_FRAME_BYTES=512*1024, MAX_INPUT_BYTES=4096;
const encoder=new TextEncoder();
const allowed=new Set([1,2,3,4,5,6,7,8,9,10,11,32,70,90,92]);
// Restrict the *defined* memory in the pinned renderer's module. Fail closed
// on an unexpected binary shape (imported memories, multiple memories, memory64).
export function capWasm(bytes){
  let pos=8, found=false; const out=[bytes.slice(0,8)];
  if(bytes.length<8||String.fromCharCode(...bytes.slice(0,4))!=='\0asm')throw Error('Invalid WebAssembly');
  function leb(){let n=0,mul=1;for(let j=0;j<5;j++){if(pos>=bytes.length)throw Error('Truncated WASM');let b=bytes[pos++];n+=(b&127)*mul;if(!(b&128))return n;mul*=128}throw Error('Invalid WASM LEB')}
  function enc(n){let a=[];do{let b=n%128;n=Math.floor(n/128);a.push(b|(n?128:0))}while(n);return Uint8Array.from(a)}
  while(pos<bytes.length){
    const start=pos, kind=bytes[pos++],len=leb(),end=pos+len;
    if(end>bytes.length)throw Error('Invalid WASM section');
    if(kind===5){
      if(found||leb()!==1||leb()!==1)throw Error('Unsupported WASM memory');
      const min=leb(),max=leb();
      if(pos!==end||min>MAX_WASM_PAGES)throw Error('Unsupported WASM memory limits');
      const body=Uint8Array.from([1,1,...enc(min),...enc(Math.min(max,MAX_WASM_PAGES))]);
      out.push(Uint8Array.from([5,...enc(body.length)]),body);found=true;
    }else out.push(bytes.slice(start,end));
    pos=end;
  }
  if(!found)throw Error('Cannot restrict WASM memory');
  const capped=new Uint8Array(out.reduce((n,b)=>n+b.length,0));let at=0;
  for(const b of out){capped.set(b,at);at+=b.length}
  return capped;
}
export function validateFrame(model){
  if(!model||typeof model!=='object')throw Error('Invalid WASM frame');
  if(model.error)throw Error(String(model.error).slice(0,300));
  if(!model.signals||typeof model.signals!=='object'||Object.keys(model.signals).length>256||!Number.isFinite(model.width)||model.width<320||model.width>900||!Number.isFinite(model.height)||model.height<200||model.height>720||
     !Array.isArray(model.nodes)||model.nodes.length>256||(model.fonts!==undefined&&(!Array.isArray(model.fonts)||model.fonts.length))||model.material||!Array.isArray(model.layers)||model.layers.length||
     model.nodes.some((n,i)=>!allowed.has(n.kind)||n.scene||n.canvas||
       (n.kind===6&&n.asset!=='mikasa-bird.png')||
       ([10,11].includes(n.kind)&&(!Array.isArray(n.items)||n.items.length>16||n.items.some(v=>typeof v!=='string'||v.length>256)))||
       (n.parent>=0 && (!Number.isInteger(n.parent)||n.parent>=i||model.nodes[n.parent].kind!==9||![1,2,5,8,32].includes(n.kind)))||
       (n.kind===9&&(n.parent>=0||!Number.isFinite(n.content)||n.content<0||n.content>65536))||typeof n.text!=='string'||n.text.length>4096||
       ![n.x,n.y,n.w,n.h].every(x=>Number.isFinite(x)&&Math.abs(x)<=4096)))throw Error('Invalid or oversized simple frame');
  return model;
}
export async function createRuntime(program,bytes){
  const compiled=compileUIKit(program);
  const wasm=await WebAssembly.compile(capWasm(bytes));
  if(WebAssembly.Module.imports(wasm).some(i=>i.kind==='memory'))throw Error('Imported WASM memory forbidden');
  // The supplied renderer gets only its local runtime imports, not browser
  // network or host file capabilities. No guest resources are loaded.
  let instantiation;
  const module=await createModule({noInitialRun:true,instantiateWasm(imports,receive){
    instantiation=WebAssembly.instantiate(wasm,imports).then(instance=>receive(instance,wasm));
    return {};
  }});
  await instantiation;
  const call=(name,args)=>{const invoke=module.cwrap('mui_'+name,'string',args);return(...values)=>{
    const raw=invoke(...values);
    if(encoder.encode(raw).length>MAX_FRAME_BYTES)throw Error('Oversized WASM response');
    return JSON.parse(raw);
  }};
  if(call('resources',['string'])(compiled.source).length)throw Error('Resources forbidden');
  let frame=validateFrame(call('mount',['string'])(compiled.source));
  const dispatch=call('event',['number','number','string']);
  return {compiled,frame,event(index,value,content){
    if(!Number.isInteger(index)||index<0||index>=frame.nodes.length||!Number.isFinite(value)||Math.abs(value)>1000000||typeof content!=='string'||encoder.encode(content).length>MAX_INPUT_BYTES)throw Error('Invalid or oversized event');
    const type=frame.nodes[index].kind;
    if(![2,3,4,5,8,10,11,32,90].includes(type)||([5,32].includes(type)?value!==0:content!=='')||
       ([10,11].includes(type)&&(!Number.isInteger(value)||value<0||value>=frame.nodes[index].items.length))||
       ([2,3,8,90].includes(type)&&![0,1].includes(value)))throw Error('Invalid event type');
    const next=validateFrame(dispatch(index,value,content));
    if(next.nodes.length!==frame.nodes.length||next.nodes.some((n,i)=>n.kind!==frame.nodes[i].kind||n.parent!==frame.nodes[i].parent))throw Error('Unexpected dynamic widgets');
    return frame=next;
  }};
}
