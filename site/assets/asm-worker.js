// One job per worker. Only the output of the bundled assembler is eligible
// for execution. The parent terminates this worker on timeout or a new edit.
const url=new URL('./asm.wasm',import.meta.url);
self.onmessage=async({data:{bits,args,locals,source}})=>{
  let phase='load';
  try{
    const input=new TextEncoder().encode(source);
    if(!input.length||(bits!==-1&&bits!==-5&&bits>=-4&&input.length>65536))return postMessage({error:1});
    const res=await fetch(url,{cache:'force-cache',redirect:'error'});
    if(!res.ok)throw Error();
    const {instance:{exports:asm}}=await WebAssembly.instantiate(await res.arrayBuffer(),{});
    phase='assemble';
    for(const b of input)asm.put(b);
    const size=asm.assemble(bits,args.length,locals);
    if(size<0)return postMessage({error:-size});
    const bytes=Uint8Array.from({length:size},(_,i)=>asm.byte_at(i));
    if(bits===0||bits< -1&&bits!==-5)return postMessage({bytes});
    const imports=asm.component_count(false);
    if(imports>=0)return postMessage({bytes,component:true,imports,exports:asm.component_count(true)});
    // WAT modules may be downloaded without granting them host capabilities.
    if(bits===-1&&(!asm.preview_safe()||!WebAssembly.validate(bytes)))return postMessage({bytes,preview:false});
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
    if(bits===-1&&(typeof instance.exports.run!=='function'||instance.exports.run.length))return postMessage({bytes,preview:false});
    postMessage({running:true});
    let result;
    try {
      result=instance.exports.run(...values);
    } catch (error) {
      // A valid core result such as v128 cannot cross the browser's API.
      if(bits===-1&&error instanceof TypeError)return postMessage({bytes,preview:false});
      throw error;
    }
    postMessage({bytes,result:result===undefined?'void':String(result)});
  }catch{postMessage({error:phase})}
};
