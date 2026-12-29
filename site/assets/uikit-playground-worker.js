import {createRuntime} from './uikit-playground-runtime.js';
const wasmURL=new URL('./mocida/mui_web.wasm',import.meta.url);
let runtime,loading=false;
self.onmessage=async ({data})=>{
  const {id,op}=data||{};
  if(!Number.isSafeInteger(id))return;
  try{
    if(op==='mount'&&!runtime&&!loading){
      loading=true;
      const res=await fetch(wasmURL,{cache:'force-cache',redirect:'error'});
      if(!res.ok)throw Error('WASM HTTP '+res.status);
      const bytes=new Uint8Array(await res.arrayBuffer());
      if(bytes.length>4*1024*1024)throw Error('Oversized renderer');
      runtime=await createRuntime(data.source,bytes);
      self.postMessage({id,frame:runtime.frame,compiled:{width:runtime.compiled.width,height:runtime.compiled.height,events:runtime.compiled.events,spinnerColors:runtime.compiled.spinnerColors}});
    }else if(op==='event'&&runtime){
      self.postMessage({id,frame:runtime.event(data.index,data.value,data.content)});
    }else throw Error('Invalid worker operation');
  }catch(e){self.postMessage({id,error:{message:String(e.message||e).slice(0,300),code:e.code,line:e.line,column:e.column,detail:e.detail}})}
};
