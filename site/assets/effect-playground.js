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
// Operation glyphs use the same 24px monochrome stroke language as the Image lab.
const operationIcons={
  0:'<rect x="4" y="5" width="16" height="14" rx="3"/><path d="m8 12 3 3 5-6"/>',
  5:'<circle cx="12" cy="12" r="9"/><path d="m8 8 8 8m0-8-8 8"/>',
  1:'<rect x="3" y="7" width="6" height="10" rx="2"/><path d="M9 12h11m-4-4 4 4-4 4"/>',
  2:'<path d="M20 8a8 8 0 1 0 0 8M20 3v5h-5"/><path d="m9 12 2 2 4-4"/>',
  3:'<path d="M20 8a8 8 0 1 0 0 8M20 3v5h-5"/><path d="m9 12 2 2 4-4"/>',
  4:'<path d="m12 3-8 4v5c0 5 3 8 8 10 5-2 8-5 8-10V7zM8 12l3 3 5-6"/>',
};
const glyph=path=>'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">'+path+'</svg>';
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

function mountOperationPicker(wrapper,native,caption,choices,onChange){
  // Keep the native select as the single value source (also used by Run).
  const picker=create('div',{class:'effect-picker'});
  const button=create('button',{type:'button',role:'combobox','aria-haspopup':'listbox','aria-expanded':'false','aria-labelledby':caption.id+' '+caption.id+'-value','aria-controls':caption.id+'-list',class:'effect-picker-button'});
  const displayed=create('span',{id:caption.id+'-value',class:'effect-picker-value'});
  const chevron=create('span',{class:'effect-picker-chevron','aria-hidden':'true'});
  chevron.innerHTML=glyph('<path d="m6 9 6 6 6-6"/>');button.append(displayed,chevron);
  const list=create('div',{role:'listbox',id:caption.id+'-list','aria-labelledby':caption.id,class:'effect-picker-list',hidden:''});
  const items=choices.map(([id,title])=>{
    const item=create('div',{role:'option',id:caption.id+'-option-'+id,'aria-selected':'false',class:'effect-picker-option','data-operation':String(id)});
    const name=create('span',{},title),tick=create('span',{class:'effect-picker-check','aria-hidden':'true'});
    tick.innerHTML=glyph('<path d="m5 12 4 4 10-10"/>');
    item.innerHTML=glyph(operationIcons[id]);item.append(name,tick);list.append(item);return item;
  });
  picker.append(button,list);wrapper.append(picker);native.hidden=true;native.tabIndex=-1;
  let active=0,open=false,typing='',typedAt=0;
  const index=()=>Math.max(0,choices.findIndex(([id])=>String(id)===native.value));
  const sync=()=>{
    const selected=index();displayed.innerHTML=glyph(operationIcons[choices[selected][0]]);
    displayed.append(create('span',{},choices[selected][1]));
    items.forEach((item,i)=>item.setAttribute('aria-selected',String(i===selected)));
  };
  function close(){
    open=false;list.hidden=true;button.setAttribute('aria-expanded','false');button.removeAttribute('aria-activedescendant');typing='';
    items.forEach(item=>item.removeAttribute('data-active'));
  }
  function highlight(next){
    active=Math.max(0,Math.min(items.length-1,next));
    items.forEach((item,i)=>item.toggleAttribute('data-active',i===active));
    button.setAttribute('aria-activedescendant',items[active].id);
    // Scroll only the menu, never the article beneath it.
    const option=items[active],top=option.offsetTop;
    if(top<list.scrollTop)list.scrollTop=top;
    else if(top+option.offsetHeight>list.scrollTop+list.clientHeight)list.scrollTop=top+option.offsetHeight-list.clientHeight;
  }
  function show(next=index()){
    open=true;list.hidden=false;button.setAttribute('aria-expanded','true');highlight(next);
  }
  function choose(next,event){
    const value=String(choices[next][0]);close();
    if(native.value===value)return;
    native.value=value;sync();onChange(event);
  }
  button.addEventListener('click',()=>open?close():show());
  button.addEventListener('blur',close);
  button.addEventListener('keydown',event=>{
    if(event.key==='Tab'){close();return;}
    if(event.key==='Escape'){if(open){event.preventDefault();close();}return;}
    if(event.key==='Enter'||event.key===' '){event.preventDefault();open?choose(active,event):show();return;}
    let next;
    if(event.key==='ArrowDown')next=open?active+1:index();
    else if(event.key==='ArrowUp')next=open?active-1:index();
    else if(event.key==='Home')next=0;
    else if(event.key==='End')next=items.length-1;
    else if(event.key.length===1&&!event.ctrlKey&&!event.altKey&&!event.metaKey){
      const now=Date.now();typing=(now-typedAt>650?'':typing)+event.key.toLowerCase();typedAt=now;
      next=choices.findIndex(([,title])=>title.toLowerCase().startsWith(typing));
      if(next<0)return;
    }else return;
    event.preventDefault();open?highlight(next):show(next);
  });
  items.forEach((item,i)=>{
    item.addEventListener('pointerdown',event=>event.preventDefault());
    item.addEventListener('pointermove',()=>{if(open)highlight(i);});
    item.addEventListener('click',event=>choose(i,event));
  });
  native.addEventListener('change',sync);sync();
}

export async function mount(root){
  const pt=root.dataset.language==='pt',t=(en,br)=>pt?br:en;
  const find=sel=>root.querySelector(sel);
  const panel=find('#effect-panel'),options=find('[data-effect-fields]'),description=find('[data-effect-description]'),note=find('[data-effect-note]'),code=find('[data-effect-code]'),output=find('[data-effect-output]'),status=find('[data-effect-status]'),run=find('[data-effect-run]'),reset=find('[data-effect-reset]'),copy=find('[data-effect-copy]'),tabs=[...root.querySelectorAll('[data-effect-tab]')];
  let engine,highlight,tab='outcome',states=cloneDefaults(),timer=null,codeText='',start=0,deadlineView=null;
  const sound=find('[data-effect-sound]');
  let muted=false,playing=null,deadlineGesture=null;
  try{muted=localStorage.getItem('mikasa-effect-muted')==='1';}catch{}
  function soundLabel(){
    sound.setAttribute('aria-pressed',String(!muted));
    sound.querySelector('span').textContent=muted?t('Sound off','Som desligado'):t('Sound on','Som ligado');
    sound.querySelector('svg').innerHTML=muted?'<path d="M3 9h4l5-4v14l-5-4H3zM16 9l5 6m0-6-5 6"/>':'<path d="M3 9h4l5-4v14l-5-4H3zM16 9a4 4 0 0 1 0 6m3-9a8 8 0 0 1 0 12"/>';
  }
  // Existing UI SFX CC0 minimal interface samples, not synthesized notes. Keep
  // peaks safely below full-scale and play only one cue at a time.
  const volumes={click:.72,run:.74,success:.78,failure:.78};
  function cancelAudio(){
    if(playing){const clip=playing;playing=null;clip.pause();}
  }
  function playCue(kind,after=null){
    if(muted)return;
    cancelAudio();
    const clip=new Audio(versionedAsset('./effect-'+kind+'.wav').href);
    clip.volume=volumes[kind];playing=clip;
    const finish=()=>{
      if(playing!==clip)return; // An intervening action or mute cancels queued cues.
      playing=null;
      if(after&&!muted)playCue(after);
    };
    clip.addEventListener('ended',finish,{once:true});
    clip.addEventListener('error',finish,{once:true});
    clip.play().catch(finish); // Browser media policy never blocks the actual effect.
  }
  function feedback(kind,event,after=null){
    if(!event?.isTrusted||muted)return; // No mount or synthetic event autoplay.
    playCue(kind,after);
  }
  function resultCue(kind,event,explicitRun){
    // The actual WASM result is displayed immediately. Only the short
    // start cue is sequenced before the distinct terminal cue.
    if(explicitRun)feedback('run',event,kind);else feedback(kind,event);
  }
  soundLabel();
  sound.addEventListener('click',event=>{
    muted=!muted;soundLabel();try{localStorage.setItem('mikasa-effect-muted',muted?'1':'0');}catch{}
    if(muted){cancelAudio();deadlineGesture=null;}else feedback('click',event);
  });
  const stop=()=>{if(timer!==null){window.clearInterval(timer);timer=null;}deadlineGesture=null;};
  const setStatus=(en,br,state='idle')=>{
    // Don't continuously replace a polite live region on every clock tick.
    const text=t(en,br);if(status.textContent!==text)status.textContent=text;
    if(status.dataset.state!==state)status.dataset.state=state;
  };
  function present(node,kind){
    // Real results remain in the DOM immediately; this is visual presentation only.
    node.classList.add('effect-result-enter');
    node.dataset.resultKind=kind;
    output.replaceChildren(node);
    output.dataset.resultKind=kind;
  }
  function stagger(node,index){
    // A 64-row policy must not create an unreasonably long animation queue.
    node.classList.add('effect-result-step');
    node.style.setProperty('--effect-step',String(Math.min(index,7)));
    return node;
  }
  function refreshCode(){
    codeText=exampleCode(tab,states[tab]);
    if(highlight)code.innerHTML=highlight(codeText,'mikasa');else code.textContent=codeText;
  }
  function hideUnused(){
    if(tab==='outcome'){
      const mode=states.outcome.mode;
      for(const wrapper of options.querySelectorAll('[data-field]')){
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
      const label=create(spec.choices?'div':'label',{'data-field':key,...(spec.choices?{class:'is-wide effect-operation-field'}:{})},spec.choices?'':spec.label[pt?1:0]);
      let caption;
      if(spec.choices){caption=create('span',{id:'effect-label-'+key},spec.label[pt?1:0]);label.append(caption);}
      let control;
      if(spec.choices){
        control=create('select',{'data-effect-field':name});
        for(const [id,title] of spec.choices)control.append(create('option',{value:String(id)},title));
      }else{
        control=create('input',{type:'number',min:String(spec.min??-1000000),max:String(spec.max??1000000),step:'1','data-effect-field':name});
      }
      control.value=String(states[tab][name]);
      const commit=event=>{
        states[tab][name]=integer(control.value,spec.min,spec.max);control.value=String(states[tab][name]);
        hideUnused();refreshCode();stop();
        if(tab==='deadline') {present(create('p',{},t('Press Start deadline to begin.','Pressione Iniciar prazo para começar.')),'idle');setStatus('Ready','Pronto');}
        else evaluate(event);
      };
      control.addEventListener('change',commit);
      label.append(control);options.append(label);
      if(spec.choices)mountOperationPicker(label,control,caption,spec.choices,commit);
    }
    hideUnused();
  }
  function outcomePanel(result){
    const wrapper=create('div',{class:'effect-outcome'});
    const badge=create('strong',{class:'effect-result-badge','data-ok':String(result.ok)},result.ok?t('Success','Sucesso'):t('Failure','Falha'));
    const dl=create('dl',{class:'effect-values'});
    for(const key of ['status','value','cleanupStatus']){
      const entry=create('div');entry.append(create('dt',{},key),create('dd',{},String(result[key])));dl.append(stagger(entry,dl.children.length+1));
    }
    wrapper.append(stagger(badge,0),dl);return wrapper;
  }
  function retryPanel(data){
    const section=create('div',{class:'effect-retry-result'});
    section.append(stagger(create('p',{class:'effect-retry-valid'},data.valid?t('Policy valid','Política válida'):t('Invalid policy','Política inválida')),0));
    const table=create('table',{class:'effect-retry-table'}),head=create('thead'),hr=create('tr');
    for(const title of [t('Attempt','Tentativa'),t('Retry?','Repetir?'),t('Policy delay','Atraso')])hr.append(create('th',{scope:'col'},title));
    head.append(stagger(hr,1));table.append(head);
    const rows=create('tbody');
    for(const row of data.rows){
      const tr=create('tr');
      tr.append(create('td',{},String(row.attempt)),create('td',row.retry?{class:'effect-yes'}:{},row.retry?t('Yes','Sim'):t('No','Não')),create('td',{},row.delay<0?'—':row.delay+' ms'));
      rows.append(stagger(tr,row.attempt+1));
    }
    table.append(rows);section.append(table);return section;
  }
  function tickDeadline(){
    const duration=states.deadline.duration,now=Math.floor(performance.now());
    const result=readDeadline(engine,start,duration,now);
    const phase=result.valid?result.expired?'expired':'running':'invalid';
    const label=result.valid?result.expired?t('Expired','Expirou'):t('Time remaining','Tempo restante'):t('Invalid duration','Duração inválida');
    // Create the real countdown view once for this run. Updating text/progress
    // in place preserves both animation progress and assistive-tech focus.
    const firstFrame=!deadlineView;
    if(firstFrame){
      const wrapper=create('div',{class:'effect-deadline','data-phase':phase});
      const title=stagger(create('span',{class:'effect-deadline-title'}),0);
      const remaining=stagger(create('strong'),1);
      const flags=stagger(create('span',{class:'effect-deadline-flags'}),3);
      let progress=null;
      wrapper.append(title,remaining);
      if(result.valid){
        progress=stagger(create('progress',{max:String(Math.max(1,duration)),'aria-label':t('Remaining deadline time','Tempo restante do prazo')}),2);
        wrapper.append(progress);
      }
      wrapper.append(flags);deadlineView={wrapper,title,remaining,progress,flags};
      present(wrapper,result.valid?'deadline':'failure');
    }
    const {wrapper,title,remaining,progress,flags}=deadlineView;
    const phaseChanged=wrapper.dataset.phase!==phase;
    if(phaseChanged)wrapper.dataset.phase=phase;
    if(title.textContent!==label)title.textContent=label;
    const time=result.remaining<0?'-':result.remaining+' ms';
    if(remaining.textContent!==time)remaining.textContent=time;
    if(progress)progress.value=result.remaining;
    const validity='valid: '+result.valid+'  ·  expired: '+result.expired;
    if(flags.textContent!==validity)flags.textContent=validity;
    // A trusted Start authorizes exactly one completion cue. Intermediate
    // 50ms clock ticks are silent, and selecting another tab cancels it.
    if(!result.valid){
      resultCue('failure',deadlineGesture,firstFrame);stop();setStatus('Invalid deadline','Prazo inválido','failure');
    }else if(result.expired){
      resultCue('success',deadlineGesture,firstFrame);stop();setStatus('Deadline expired','Prazo expirado','success');
    }else{
      if(firstFrame)feedback('run',deadlineGesture);
      setStatus('Clock running','Relógio ativo','running');
    }
    return result.valid&&!result.expired;
  }
  function evaluate(event=null,explicitRun=false){
    if(!engine)return;
    stop();refreshCode();
    try{
      if(tab==='deadline'){
        start=Math.floor(performance.now());deadlineView=null;
        deadlineGesture=event?.isTrusted&&!muted?event:null;
        if(tickDeadline())timer=window.setInterval(tickDeadline,50);
      }else if(tab==='retry'){
        const data=readRetry(engine,states.retry);
        present(retryPanel(data),data.valid?'success':'failure');
        setStatus(data.valid?'WASM · Policy valid':'WASM · Invalid policy',data.valid?'WASM · Política válida':'WASM · Política inválida',data.valid?'success':'failure');
        resultCue(data.valid?'success':'failure',event,explicitRun);
      }else{
        const result=readOutcome(engine,states[tab],tab==='cleanup');
        present(outcomePanel(result),result.ok?'success':'failure');
        setStatus(result.ok?'WASM · Success':'WASM · Failure',result.ok?'WASM · Sucesso':'WASM · Falha',result.ok?'success':'failure');
        resultCue(result.ok?'success':'failure',event,explicitRun);
      }
    }catch(error){
      stop();present(create('p',{class:'effect-error'},t('Execution unavailable.','Execução indisponível.')),'failure');setStatus('Error','Erro','failure');resultCue('failure',event,explicitRun);console.error(error);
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
      present(create('p',{},t('Press Start deadline to begin.','Pressione Iniciar prazo para começar.')),'idle');setStatus('Ready','Pronto');
    }else evaluate();
  }
  for(const button of tabs){
    button.addEventListener('click',event=>{if(tab!==button.dataset.effectTab)feedback('click',event);select(button.dataset.effectTab);});
    button.addEventListener('keydown',event=>{
      const index=tabs.indexOf(button);let next;
      if(event.key==='ArrowRight'||event.key==='ArrowDown')next=(index+1)%tabs.length;
      else if(event.key==='ArrowLeft'||event.key==='ArrowUp')next=(index+tabs.length-1)%tabs.length;
      else if(event.key==='Home')next=0;else if(event.key==='End')next=tabs.length-1;else return;
      event.preventDefault();feedback('click',event);select(tabs[next].dataset.effectTab,true);
    });
  }
  run.addEventListener('click',event=>{
    // Capture pending edits even if the browser did not dispatch change.
    for(const control of options.querySelectorAll('[data-effect-field]')){
      const min=control.min===''||control.min===undefined?undefined:Number(control.min),max=control.max===''||control.max===undefined?undefined:Number(control.max);
      states[tab][control.dataset.effectField]=integer(control.value,min,max);
      control.value=String(states[tab][control.dataset.effectField]);
    }
    hideUnused();evaluate(event,true);
  });
  reset.addEventListener('click',event=>{feedback('click',event);states[tab]={...initial[tab]};select(tab);});
  copy.addEventListener('click',async event=>{
    feedback('click',event);
    try {
      if(!navigator.clipboard)throw Error('clipboard unavailable');
      await navigator.clipboard.writeText(codeText);setStatus('Code copied','Código copiado');
    }catch{
      const selection=window.getSelection(),range=document.createRange();
      range.selectNodeContents(code);selection.removeAllRanges();selection.addRange(range);setStatus('Code selected','Código selecionado');
    }
  });
  window.addEventListener('pagehide',()=>{stop();cancelAudio();},{once:true});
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
