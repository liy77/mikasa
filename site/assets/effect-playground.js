/* Effect lab — UI for the exact std/native_effect.rs WebAssembly adapter.
   No network requests, user-code execution, synthetic task or retry runner. */
const initial=Object.freeze({
  outcome:{mode:2,status:7,value:10,nextStatus:0,nextValue:42},
  cleanup:{status:7,value:10,cleanup:-5,cleanupAgain:-6,nextValue:42,mode:3},
  retry:{attempts:5,initial:100,maximum:250,status:7,cleanup:0},
  deadline:{duration:1500},
});
const labels={
  outcome:{description:['Combine already evaluated outcomes, or recover from a failed operation. A zero status is success.','Combine resultados já avaliados ou recupere uma operação que falhou. Status zero representa sucesso.'],note:['andThen and recover consume values here, not delayed computations. The laboratory does not run a callback.','andThen e recover recebem valores, não computações adiadas. O laboratório não executa callbacks.']},
  cleanup:{description:['Record explicit cleanup failures without hiding the operation status. Try changing the first cleanup status to zero.','Registre falhas explícitas na liberação sem esconder o status da operação. Tente definir o primeiro status de liberação como zero.'],note:['withCleanup records the first nonzero cleanup error. A real program must call close/release itself.','withCleanup registra o primeiro erro de liberação não zero. O programa real precisa chamar close/release por conta própria.']},
  retry:{description:['Inspect a bounded exponential backoff policy for an already completed attempt. Every row is evaluated by the WASM engine.','Veja uma política de backoff exponencial limitada para uma tentativa já concluída. Cada linha é avaliada pelo motor WASM.'],note:['A retry decision is not another attempt. Your code must retry only safe operations, and handle sleeping or cancellation separately.','A decisão de repetir não executa outra tentativa. O código deve repetir apenas operações seguras e cuidar da espera ou do cancelamento separadamente.']},
  deadline:{description:['Start a real deadline using the browser monotonic clock. The remaining time is evaluated by the shared Effect deadline logic.','Inicie um prazo real com o relógio monotônico do navegador. O tempo restante é calculado pela lógica compartilhada de Deadline.'],note:['A deadline reports time remaining; it does not cancel work. The browser clock replaces the native monotonic clock only at this boundary.','Um prazo informa o tempo restante; não cancela trabalho. O relógio monotônico do navegador substitui o nativo apenas nessa fronteira.']},
};
const inputs={
  modeOutcome:{label:['Operation','Operação'],choices:[[0,'Effect::fromStatus'],[5,'Effect::fail'],[1,'andThen'],[2,'recover']]},
  modeCleanup:{label:['After cleanup','Após liberar'],choices:[[3,'recover'],[4,'withCleanup']]},
  status:{label:['Operation status (0 = OK)','Status da operação (0 = OK)']},
  value:{label:['Success value','Valor de sucesso']},
  nextStatus:{label:['Next status (0 = OK)','Próximo status (0 = OK)']},
  nextValue:{label:['Next / fallback value','Próximo valor / recuperação']},
  cleanup:{label:['Cleanup status','Status da liberação']},
  cleanupAgain:{label:['Second cleanup status','Status da segunda liberação']},
  attempts:{label:['Maximum attempts','Máximo de tentativas'],min:0,max:65},
  initial:{label:['Initial delay (ms)','Atraso inicial (ms)'],min:-1,max:60001},
  maximum:{label:['Maximum delay (ms)','Atraso máximo (ms)'],min:-1,max:60001},
  duration:{label:['Duration (ms)','Duração (ms)'],min:-1,max:60001},
};
const fields={
  outcome:['modeOutcome','status','value','nextStatus','nextValue'],
  cleanup:['modeCleanup','status','value','cleanup','cleanupAgain','nextValue'],
  retry:['attempts','initial','maximum','status','cleanup'],
  deadline:['duration'],
};
const bi=n=>BigInt(n);
const numeric=n=>Number(n);

export function readOutcome(engine,state,cleanup=false){
  const args=[state.mode,bi(state.status),bi(state.value),bi(cleanup?0:state.nextStatus),
    bi(state.nextValue),bi(cleanup?state.cleanup:0),bi(cleanup?state.cleanupAgain:0)];
  const result=[0,1,2,3].map(field=>numeric(engine.outcome(...args,field)));
  return {status:result[0],value:result[1],cleanupStatus:result[2],ok:result[3]===1};
}
export function readRetry(engine,state){
  const args=[state.attempts,state.initial,state.maximum,state.status,state.cleanup].map(bi);
  const valid=engine.retry(...args,1n,0)===1n;
  const rows=[];
  // Invalid policies still show one evaluated row, never an invented schedule.
  const count=valid?state.attempts:1;
  for(let i=1;i<=count;i++){
    rows.push({attempt:i,retry:engine.retry(...args,bi(i),1)===1n,delay:numeric(engine.retry(...args,bi(i),2))});
  }
  return {valid,rows};
}
export function readDeadline(engine,start,duration,now){
  const input=[start,duration,now].map(bi);
  return {valid:engine.deadline(...input,0)===1n,remaining:numeric(engine.deadline(...input,1)),expired:engine.deadline(...input,2)===1n};
}

export function exampleCode(tab,s){
  let imports="Effect", body=[];
  if(tab==='outcome'){
    if(s.mode===5) body=[`result = Effect::fail(${s.status})`];
    else if(s.mode===0) body=[`result = Effect::fromStatus(${s.status}, ${s.value})`];
    else body=[`first = Effect::fromStatus(${s.status}, ${s.value})`,`next = Effect::fromStatus(${s.nextStatus}, ${s.nextValue})`,`result = first.${s.mode===1?'andThen':'recover'}(next)`];
    body.push("println(result.ok())","println(result.status)","println(result.value)","println(result.cleanupStatus)");
  }else if(tab==='cleanup'){
    body=[`first = Effect::fromStatus(${s.status}, ${s.value})`,`closed = first.withCleanup(${s.cleanup})`,`cleaned = closed.withCleanup(${s.cleanupAgain})`];
    body.push(s.mode===3?`result = cleaned.recover(Effect::succeed(${s.nextValue}))`:"result = cleaned","println(result.status)","println(result.cleanupStatus)","println(result.ok())");
  }else if(tab==='retry'){
    imports="Effect, RetryPolicy";
    body=[`policy = RetryPolicy::exponential(${s.attempts}, ${s.initial}, ${s.maximum})`,`result = Effect::fromStatus(${s.status}, 0)`,`finished = result.withCleanup(${s.cleanup})`,"println(policy.valid())","if policy.valid() {",`    for attempt in 1..${Math.max(1,s.attempts+1)} {`,"        println(policy.shouldRetry(attempt, finished))","        println(policy.delayMs(attempt))","    }","} else {","    println(policy.shouldRetry(1, finished))","    println(policy.delayMs(1))","}"];
  }else{
    imports="Deadline";
    body=[`deadline = Deadline::after(${s.duration})`,"println(deadline.valid())","println(deadline.remainingMs())","println(deadline.expired())"];
  }
  return `import { ${imports} } from @effect\n\nfunc main() {\n${body.map(line=>'    '+line).join('\n')}\n}`;
}

function create(tag,attrs={},text=''){
  const el=document.createElement(tag);
  for(const [name,value] of Object.entries(attrs)){
    if(name==='class')el.className=value;else el.setAttribute(name,value);
  }
  if(text!=='')el.textContent=text;
  return el;
}
function cloneDefaults(){return Object.fromEntries(Object.entries(initial).map(([key,v])=>[key,{...v}]));}
function integer(input,min=-1000000,max=1000000){
  const n=Number(input);
  return Math.max(min,Math.min(max,Number.isFinite(n)?Math.trunc(n):0));
}

function versionedAsset(name){
  const url=new URL(name,import.meta.url);
  url.search=new URL(import.meta.url).search;
  return url;
}

export async function mount(root){
  const pt=root.dataset.language==='pt',t=(en,br)=>pt?br:en;
  const find=sel=>root.querySelector(sel);
  const panel=find('#effect-panel'),options=find('[data-effect-fields]'),description=find('[data-effect-description]'),note=find('[data-effect-note]'),code=find('[data-effect-code]'),output=find('[data-effect-output]'),status=find('[data-effect-status]'),run=find('[data-effect-run]'),reset=find('[data-effect-reset]'),copy=find('[data-effect-copy]'),tabs=[...root.querySelectorAll('[data-effect-tab]')];
  let engine,highlight,tab='outcome',states=cloneDefaults(),timer=null,codeText='',start=0;
  const stop=()=>{if(timer!==null){window.clearInterval(timer);timer=null;}};
  const setStatus=(en,br)=>{status.textContent=t(en,br);};
  function refreshCode(){
    codeText=exampleCode(tab,states[tab]);
    if(highlight)code.innerHTML=highlight(codeText,'mikasa');else code.textContent=codeText;
  }
  function hideUnused(){
    if(tab==='outcome'){
      const mode=states.outcome.mode;
      for(const wrapper of options.querySelectorAll('label')){
        const key=wrapper.dataset.field;
        wrapper.hidden=(mode===0||mode===5)&&['nextStatus','nextValue'].includes(key)||mode===5&&key==='value';
      }
    } else if(tab==='cleanup'){
      const wrapper=options.querySelector('[data-field=nextValue]');
      if(wrapper)wrapper.hidden=states.cleanup.mode!==3;
    }
  }
  function renderFields(){
    options.replaceChildren();
    for(const key of fields[tab]){
      const spec=inputs[key],name=key.startsWith('mode')?'mode':key;
      const label=create('label',{'data-field':key,...(spec.choices?{class:'is-wide'}:{})},spec.label[pt?1:0]);
      let control;
      if(spec.choices){
        control=create('select',{'data-effect-field':name});
        for(const [id,title] of spec.choices)control.append(create('option',{value:String(id)},title));
      }else{
        control=create('input',{type:'number',min:String(spec.min??-1000000),max:String(spec.max??1000000),step:'1','data-effect-field':name});
      }
      control.value=String(states[tab][name]);
      control.addEventListener('change',()=>{
        states[tab][name]=integer(control.value,spec.min,spec.max);control.value=String(states[tab][name]);
        hideUnused();refreshCode();stop();
        if(tab==='deadline') {output.replaceChildren(create('p',{},t('Press Start deadline to begin.','Pressione Iniciar prazo para começar.')));setStatus('Ready','Pronto');}
        else evaluate();
      });
      label.append(control);options.append(label);
    }
    hideUnused();
  }
  function outcomePanel(result){
    const wrapper=create('div',{class:'effect-outcome'});
    const badge=create('strong',{class:'effect-result-badge','data-ok':String(result.ok)},result.ok?t('Success','Sucesso'):t('Failure','Falha'));
    const dl=create('dl',{class:'effect-values'});
    for(const key of ['status','value','cleanupStatus']){
      const entry=create('div');entry.append(create('dt',{},key),create('dd',{},String(result[key])));dl.append(entry);
    }
    wrapper.append(badge,dl);return wrapper;
  }
  function retryPanel(data){
    const section=create('div');
    section.append(create('p',{class:'effect-retry-valid'},data.valid?t('Policy valid','Política válida'):t('Invalid policy','Política inválida')));
    const table=create('table',{class:'effect-retry-table'}),head=create('thead'),hr=create('tr');
    for(const title of [t('Attempt','Tentativa'),t('Retry?','Repetir?'),t('Policy delay','Atraso')])hr.append(create('th',{scope:'col'},title));
    head.append(hr);table.append(head);
    const rows=create('tbody');
    for(const row of data.rows){
      const tr=create('tr');
      tr.append(create('td',{},String(row.attempt)),create('td',row.retry?{class:'effect-yes'}:{},row.retry?t('Yes','Sim'):t('No','Não')),create('td',{},row.delay<0?'—':row.delay+' ms'));
      rows.append(tr);
    }
    table.append(rows);section.append(table);return section;
  }
  function tickDeadline(){
    const duration=states.deadline.duration,now=Math.floor(performance.now());
    const result=readDeadline(engine,start,duration,now);
    const wrapper=create('div',{class:'effect-deadline'});
    const label=result.valid?result.expired?t('Expired','Expirou'):t('Time remaining','Tempo restante'):t('Invalid duration','Duração inválida');
    wrapper.append(create('span',{},label),create('strong',{},result.remaining<0?'—':result.remaining+' ms'));
    if(result.valid){
      const progress=create('progress',{max:String(Math.max(1,duration)),value:String(result.remaining),'aria-label':t('Remaining deadline time','Tempo restante do prazo')});
      wrapper.append(progress);
    }
    wrapper.append(create('span',{},'valid: '+result.valid+'  ·  expired: '+result.expired));
    output.replaceChildren(wrapper);
    if(!result.valid){stop();setStatus('Invalid deadline','Prazo inválido');}
    else if(result.expired){stop();setStatus('Deadline expired','Prazo expirado');}
    else setStatus('Clock running','Relógio ativo');
    return result.valid&&!result.expired;
  }
  function evaluate(){
    if(!engine)return;
    stop();refreshCode();
    try{
      if(tab==='deadline'){
        start=Math.floor(performance.now());
        if(tickDeadline())timer=window.setInterval(tickDeadline,50);
      }else if(tab==='retry'){
        output.replaceChildren(retryPanel(readRetry(engine,states.retry)));setStatus('Executed in WASM','Executado em WASM');
      }else{
        output.replaceChildren(outcomePanel(readOutcome(engine,states[tab],tab==='cleanup')));setStatus('Executed in WASM','Executado em WASM');
      }
    }catch(error){
      stop();output.replaceChildren(create('p',{class:'effect-error'},t('Execution unavailable.','Execução indisponível.')));setStatus('Error','Erro');console.error(error);
    }
  }
  function select(next,focus=false){
    if(!fields[next])return;stop();tab=next;
    for(const button of tabs){
      const active=button.dataset.effectTab===tab;
      button.setAttribute('aria-selected',String(active));button.tabIndex=active?0:-1;
      if(active){panel.setAttribute('aria-labelledby',button.id);if(focus)button.focus();}
    }
    description.textContent=labels[tab].description[pt?1:0];
    note.textContent=labels[tab].note[pt?1:0];
    find('[data-effect-run] span').textContent=tab==='deadline'?t('Start deadline','Iniciar prazo'):t('Run example','Executar exemplo');
    renderFields();refreshCode();
    if(tab==='deadline'){
      output.replaceChildren(create('p',{},t('Press Start deadline to begin.','Pressione Iniciar prazo para começar.')));setStatus('Ready','Pronto');
    }else evaluate();
  }
  for(const button of tabs){
    button.addEventListener('click',()=>select(button.dataset.effectTab));
    button.addEventListener('keydown',event=>{
      const index=tabs.indexOf(button);let next;
      if(event.key==='ArrowRight'||event.key==='ArrowDown')next=(index+1)%tabs.length;
      else if(event.key==='ArrowLeft'||event.key==='ArrowUp')next=(index+tabs.length-1)%tabs.length;
      else if(event.key==='Home')next=0;else if(event.key==='End')next=tabs.length-1;else return;
      event.preventDefault();select(tabs[next].dataset.effectTab,true);
    });
  }
  run.addEventListener('click',()=>{
    // Capture pending edits even if the browser did not dispatch change.
    for(const control of options.querySelectorAll('[data-effect-field]')){
      const min=control.min===''||control.min===undefined?undefined:Number(control.min),max=control.max===''||control.max===undefined?undefined:Number(control.max);
      states[tab][control.dataset.effectField]=integer(control.value,min,max);
      control.value=String(states[tab][control.dataset.effectField]);
    }
    hideUnused();evaluate();
  });
  reset.addEventListener('click',()=>{states[tab]={...initial[tab]};select(tab);});
  copy.addEventListener('click',async()=>{
    try {
      if(!navigator.clipboard)throw Error('clipboard unavailable');
      await navigator.clipboard.writeText(codeText);setStatus('Code copied','Código copiado');
    }catch{
      const selection=window.getSelection(),range=document.createRange();
      range.selectNodeContents(code);selection.removeAllRanges();selection.addRange(range);setStatus('Code selected','Código selecionado');
    }
  });
  window.addEventListener('pagehide',stop,{once:true});
  try{
    const highlighter=await import(versionedAsset('./effect-playground-highlight.js').href);highlight=highlighter.highlight;
    const response=await fetch(versionedAsset('./effect-playground.wasm'));
    if(!response.ok)throw Error('WASM returned '+response.status);
    const wasm=await WebAssembly.instantiate(await response.arrayBuffer());engine=wasm.instance.exports;
    run.disabled=reset.disabled=copy.disabled=false;select('outcome');
  }catch(error){
    stop();description.textContent=t('The WebAssembly engine could not load. The documentation examples below remain available.','Não foi possível carregar o motor WebAssembly. Os exemplos da documentação abaixo continuam disponíveis.');
    setStatus('Engine unavailable','Motor indisponível');
    for(const button of tabs)button.disabled=true;
    console.error(error);
  }
}

if(typeof document!=='undefined')for(const root of document.querySelectorAll('[data-effect-playground]'))mount(root);
