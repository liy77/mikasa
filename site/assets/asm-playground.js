import {enhancePresets} from './sample-picker.js';
import {asmSamples} from './asm-samples.js';
const workerUrl=new URL('./asm-worker.js',import.meta.url);
for(const section of document.querySelectorAll('[data-asm]')){
  const pt=section.dataset.asm==='pt',t=(en,br)=>pt?br:en;
  const samples=asmSamples(pt),find=q=>section.querySelector(q);
  const preset=find('#asm-preset'),editor=find('textarea'),status=find('[data-status]');
  const hex=find('.asm-bytes'),result=find('[data-result]');
  const inputs=find('[data-inputs]'),download=find('[data-download]'),paint=find('[data-uikit-highlight]');
  const targets=new Map([
    [0,'x86-64'],[-7,'x86-64'],[-6,'x86'],[-2,'ARM64 · AArch64'],[-10,'ARM64 · AArch64'],
    [-3,'ARM32 · A32'],[-8,'ARM32 · A32'],[-9,'ARM · Thumb'],[-4,'RISC-V · RV64'],[-12,'RISC-V · RV64'],
    [-11,'RISC-V · RV32'],[32,'WebAssembly'],[-1,'WebAssembly · WAT'],[-5,'Component Model']
  ]);
  const target=s=>targets.get(s.bits===64?32:s.bits);
  const wasm=s=>s.bits>0||s.bits===-1||s.bits===-5;
  for(const label of new Set(targets.values())){
    const group=document.createElement('optgroup');
    group.label=label;
    for(const s of samples.filter(s=>target(s)===label))group.append(new Option(s.name,s.id));
    preset.append(group);
  }
  enhancePresets(preset,pt,Object.fromEntries(samples.map(s=>[s.id,s.icon])));
  const errors={
    1:t('Empty input or assembler resource limit.','Entrada vazia ou limite de recursos do montador.'),
    2:t('Check the mnemonic, registers and punctuation.','Confira a instrução, os registradores e a pontuação.'),
    3:t('Invalid number, index or signature.','Número, índice ou assinatura inválida.'),
    4:t('Check the stack types, control flow and final return.','Confira os tipos da pilha, o fluxo e o retorno final.'),
    5:t('Unknown, duplicate or out-of-range label.','Rótulo ausente, repetido ou fora dos limites.'),
    input:t('Enter a signed decimal integer for each parameter.','Preencha cada parâmetro com um inteiro decimal com sinal.'),
    trap:t('Execution stopped. Check memory addresses, division and overflow.','Execução interrompida. Confira os endereços, a divisão e o estouro de inteiro.'),
    load:t('Could not load the assembler. Reset to retry.','Falha ao carregar o montador. Restaure para tentar de novo.'),
    assemble:t('Invalid output. Check the program.','Saída inválida. Confira o programa.'),
    timeout:t('Time limit reached. Check loop conditions.','Tempo esgotado. Confira a condição do laço.')
  };
  let sample,worker,timer,deadline,bytes;
  function highlight(){
    const pattern=/(?:#(?![0-9+-])|;;).*|"[^"\n]*"|\$[\w.]+|[a-z_][\w.]*(?=:)|\b(?:r(?:[89]|1[0-5])d?|[re](?:[abcd]x|[sd]i|[sb]p))\b|\b(?:0x[\da-f]+|\d+)\b|[a-z_][\w.]*/gi;
    paint.replaceChildren();let last=0;
    if(editor.value.length>100000){paint.textContent=editor.value+'\n';sync();return}
    for(const m of editor.value.matchAll(pattern)){
      const s=m[0],span=document.createElement('span');
      const cls=/^[#;]/.test(s)?'comment':/^["$]/.test(s)?'string':/^\d/.test(s)?'number':editor.value[m.index+s.length]===':'?'string':
        /^([er](([abcd]x|[sd]i|[sb]p)|\d+d?)|[xy]mm\d+|[axwsd]\d+|v\d+\.4s|zero|ra|lr)$/i.test(s)?'module':'keyword';
      span.className='uikit-token-'+cls;span.textContent=s;
      paint.append(editor.value.slice(last,m.index),span);last=m.index+s.length;
    }
    paint.append(editor.value.slice(last)+'\n');sync();
  }
  function sync(){paint.scrollTop=editor.scrollTop;paint.scrollLeft=editor.scrollLeft}
  function stop(){
    worker?.terminate();worker=null;clearTimeout(deadline);clearTimeout(timer);
  }
  function finish(data){
    stop();
    status.dataset.error=String(!!data.error);
    if(data.error){
      status.textContent=(sample.bits===-1||sample.bits===-5)&&data.error===2
        ?t('Check the WAT syntax and module declarations.','Confira a sintaxe WAT e as declarações do módulo.')
        :errors[data.error];
      return;
    }
    bytes=data.bytes;download.disabled=false;
    find('[data-count]').textContent=bytes.length+' bytes';
    hex.dataset.uikitMounted='true';
    const fmt=(v,n)=>v.toString(16).padStart(n,'0').toUpperCase();
    const rows=[];
    for(let i=0;i<Math.min(bytes.length,4096);i+=8){
      const row=document.createElement('div'),offset=document.createElement('span');
      offset.textContent=fmt(i,4);
      row.append(offset,Array.from(bytes.slice(i,i+8),b=>fmt(b,2)).join(' '));rows.push(row);
    }
    if(bytes.length>4096)rows.push(t('… Download for all bytes','… Baixe o arquivo para ver todos os bytes'));
    hex.replaceChildren(...rows);hex.scrollTop=0;
    const label=document.createElement('span'),value=document.createElement('strong');
    const executed=data.result!==undefined;
    label.textContent=executed?t('Return value','Retorno de run'):t('Target','Destino');
    value.textContent=executed?data.result:target(sample);
    if(data.component){
      label.textContent='Component Model';
      value.textContent=t('Imports','Importações')+' '+data.imports+' · '+t('Exports','Exportações')+' '+data.exports;
      value.className='asm-interface';
    }
    result.append(label,value);
    status.textContent=data.component?t('Component validated','Componente validado'):data.preview===false?t('Valid module · download only','Módulo válido · somente download'):executed?t('Executed locally','Executado localmente'):t('Assembled only','Montado sem executar');
  }
  function schedule(delay=220){
    stop();highlight();bytes=null;download.disabled=true;delete hex.dataset.uikitMounted;
    status.dataset.error='false';status.textContent=t('Assembling…','Montando…');
    find('[data-count]').textContent='';hex.replaceChildren();result.replaceChildren();
    timer=setTimeout(()=>{
      const job=new Worker(workerUrl,{type:'module'});
      worker=job;
      const expire=()=>{if(job===worker)finish({error:'timeout'})};
      deadline=setTimeout(expire,12000);
      job.onmessage=({data})=>{
        if(job!==worker)return;
        if(data.running){clearTimeout(deadline);deadline=setTimeout(expire,700);return}
        finish(data);
      };
      job.onerror=()=>{if(job===worker)finish({error:'load'})};
      job.postMessage({source:editor.value,bits:sample.bits,args:Array.from(inputs.querySelectorAll('input'),n=>n.value),locals:sample.locals});
    },delay);
  }
  function load(){
    sample=samples.find(s=>s.id===preset.value);
    find('[data-hint]').textContent=sample.hint;
    find('[data-target]').textContent=target(sample);
    const type='i'+sample.bits;
    find('[data-signature]').textContent=sample.bits===-5?'(component …)':sample.bits===-1?'(module …)':sample.bits>0?'run('+sample.args.map(()=>type).join(', ')+') → '+type+(sample.locals?' · +1 local':''):sample.bits<=-6?'assemble_target · .bin':sample.bits===0?'Intel · .bin':'LE · .bin';
    inputs.replaceChildren();
    sample.args.forEach((v,i)=>{
      const label=document.createElement('label'),field=document.createElement('input');
      field.value=v;field.maxLength=21;field.autocomplete='off';
      label.append('arg '+i,field);inputs.append(label);
    });
    editor.value=sample.source;editor.scrollTop=editor.scrollLeft=0;
    download.textContent=t('Download','Baixar')+(wasm(sample)?' .wasm':' .bin');schedule(0);
  }
  download.onclick=()=>{
    if(!bytes)return;
    const a=document.createElement('a');
    a.href=URL.createObjectURL(new Blob([bytes],{type:wasm(sample)?'application/wasm':'application/octet-stream'}));
    a.download=sample.id+(wasm(sample)?'.wasm':'.bin');a.click();setTimeout(()=>URL.revokeObjectURL(a.href),2000);
  };
  preset.addEventListener('change',load);find('[data-reset]').onclick=load;
  editor.addEventListener('scroll',sync);
  for(const node of [editor,inputs])node.addEventListener('input',()=>schedule());
  window.addEventListener('pagehide',stop);
  window.addEventListener('pageshow',e=>{if(e.persisted)schedule(0)});
  load();
}
