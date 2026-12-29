// One job per worker. Only the output of the bundled assembler is eligible
// for execution. The parent terminates this worker on timeout or a new edit.
const url=new URL('./asm.wasm',import.meta.url);
self.onmessage=async({data:{bits,args,locals,source}})=>{
  let phase='load';
  try{
    const input=new TextEncoder().encode(source);
    if(input.length>8192||!input.length)return postMessage({error:1});
    const res=await fetch(url,{cache:'force-cache',redirect:'error'});
    if(!res.ok)throw Error();
    const {instance:{exports:asm}}=await WebAssembly.instantiate(await res.arrayBuffer(),{});
    phase='assemble';
    for(const b of input)asm.put(b);
    const size=asm.assemble(bits,args.length,locals);
    if(size<0)return postMessage({error:-size});
    const bytes=Uint8Array.from({length:size},(_,i)=>asm.byte_at(i));
    if(!bits)return postMessage({bytes});
    const module=await WebAssembly.compile(bytes);
    if(WebAssembly.Module.imports(module).length)throw Error();
    const values=[];
    for(const raw of args){
      if(!/^-?\d{1,20}$/.test(raw))return postMessage({error:'input'});
      const v=BigInt(raw);
      if(BigInt.asIntN(bits,v)!==v)return postMessage({error:'input'});
      values.push(bits===64?v:Number(v));
    }
    phase='trap';
    const instance=new WebAssembly.Instance(module,{});
    postMessage({running:true});
    const result=instance.exports.run(...values);
    postMessage({bytes,result:String(result)});
  }catch{postMessage({error:phase})}
};
