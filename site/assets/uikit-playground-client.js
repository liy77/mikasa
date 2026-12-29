import {validateFrame} from './uikit-playground-runtime.js';
const WORKER_URL=new URL('./uikit-playground-worker.js',import.meta.url);
export function isolatedPreview(onFailure){
  const worker=new Worker(WORKER_URL,{type:'module',name:'uikit-preview'});
  let serial=0,pending=null,closed=false;
  function close(reason){
    if(closed)return;closed=true;worker.terminate();
    if(pending){clearTimeout(pending.timer);pending.reject(reason||Error('Preview canceled'));pending=null}
  }
  function fail(error){close(error);onFailure?.(error)}
  worker.onmessage=({data})=>{
    if(!pending||data.id!==pending.id)return;
    const p=pending;pending=null;clearTimeout(p.timer);
    if(data.error){p.reject(Object.assign(Error(data.error.message),data.error));return}
    try{
      validateFrame(data.frame);
      if(data.compiled){
        const c=data.compiled;
        if(c.width!==data.frame.width||c.height!==data.frame.height||
           !Array.isArray(c.spinnerColors)||c.spinnerColors.length>64||
           c.spinnerColors.some(value=>typeof value!=='string'||!/^#[a-f0-9]{6}(?:[a-f0-9]{2})?$/i.test(value))||
           !Array.isArray(c.events)||c.events.length>64||
           c.events.some(e=>!Number.isSafeInteger(e.id)||typeof e.signal!=='string'||e.signal.length>128||
             !['button','slider','selection'].includes(e.kind)))throw Error('Invalid worker metadata');
      }
      p.resolve(data);
    }catch(e){p.reject(e);fail(e)}
  };
  worker.onerror=()=>fail(Error('WebAssembly worker failed'));
  worker.onmessageerror=()=>fail(Error('Invalid worker message'));
  function request(op,payload,timeout){
    if(closed||pending)return Promise.reject(Error('Preview unavailable or busy'));
    return new Promise((resolve,reject)=>{
      const id=++serial;
      const timer=setTimeout(()=>fail(Object.assign(Error('Worker time limit exceeded'),{code:'timeout'})),timeout);
      pending={id,timer,resolve,reject};worker.postMessage({id,op,...payload});
    });
  }
  const queue=[];let running=false;
  async function drain(render){
    if(running||closed)return;running=true;
    try{
      while(queue.length&&!closed){
        const event=queue.shift();
        const data=await request('event',event,2000);
        if(!closed)render(data.frame);
      }
    }catch(e){fail(e)}finally{running=false}
  }
  return {mount:source=>request('mount',{source},15000),event(index,value,content,render){
    if(closed)return;
    // Keep a bounded event backlog. Discrete button clicks remain ordered.
    if(queue.length>=16){fail(Error('Preview event queue limit exceeded'));return}
    queue.push({index,value,content});void drain(render);
  },destroy:()=>close()};
}
