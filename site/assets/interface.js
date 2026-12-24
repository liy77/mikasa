import {flightLayer} from './dove.js';
import {mount} from './mocida/host.js';

const $=q=>document.querySelector(q);
const landing=!!$('.flight');
const reduced=matchMedia('(prefers-reduced-motion: reduce)');
let canvas2d=false,frames;
let last=0, elapsed=0,visible=true,paused=reduced.matches, clicks=0, invalidate;
function refresh(){
  last=0;
  const toggle=$('.wind [data-flight]');
  if(toggle){
    toggle.dataset.paused=String(paused);
    toggle.setAttribute('aria-label',paused?'Play animation':'Pause animation');
  }
  invalidate?.();
}

// Translucent flowing ribbons converge at the scarf and separate downwind.
// A single MocidaUI Canvas batches the triangles into a multisampled pass.
function wind(p,{speed}){
  const active=visible&&!paused&&!document.hidden&&speed>0;
  const now=performance.now();
  if(last&&active)elapsed+=Math.min(now-last,80)*(.0002+speed*.000017);
  last=active?now:0;
  invalidate=p.invalidate;
  const t=elapsed;
  // A 2D canvas fills individual gradients rather than batching geometry.
  const strands=canvas2d?6:15,steps=canvas2d?26:50;
  for(let strand=0;strand<strands;strand++){
    const s=strand/(strands-1);
    let prev;
    for(let i=0;i<=steps;i++){
      const u=i/steps,x=u*640;
      const phase=6.2*u+s*2+t;
      const y=245+(s-.5)*(80+62*Math.sin(phase*1.4))
        +63*Math.sin(phase)+24*Math.sin(phase*1.7-t*.4)-50*(u-.5);
      const envelope=Math.sin(Math.PI*u);
      const w=.55+envelope*(strand%7===0?2.5:.55);
      const alpha=Math.round(envelope*(32+62*(.5+.5*Math.cos(phase+3*u+t))));
      const col=((strand%7===0?0xff997400:0xff405800)|alpha)>>>0;
      const a=[x,y-w/2],b=[x,y+w/2];
      if(prev){
        p.fillTriangle(prev.a,prev.b,a,prev.col,prev.col,col);
        p.fillTriangle(a,prev.b,b,col,prev.col,col);
      }
      prev={a,b,col};
    }
  }
  for(let i=0;i<26;i++){
    const u=(i*.61803398875+t*.036)%1;
    const y=226+Math.sin(i*89+u*3+t*.5)*(80+120*(i%9)/9);
    p.fillCircle(u*640,y,i%5===0?1.9:1,(0xff788700|Math.round(180*Math.sin(Math.PI*u)))>>>0);
  }

  if(p.drawImage&&frames){
    const index=Math.floor((t*4.4/(2*Math.PI)%1)*36);
    p.drawImage(frames,(index%6)*640,Math.floor(index/6)*480,640,480,0,0,640,480);
  }
  if(active)p.invalidate();
}

wind.createLayer=gpu=>flightLayer(gpu,()=>elapsed);

async function start(){
  const root=document.createElement('div');
  root.className='ui-root';
  document.body.append(root);
  const res=await fetch(new URL('./mikasa.mui',import.meta.url));
  if(!res.ok)throw Error('Missing Mikasa view');
  let source=await res.text();
  const sidebar=$('.docs-sidebar');
  const portuguese=document.documentElement.lang.toLowerCase().startsWith('pt');
  const prompt=portuguese?'Buscar guias':'Search guides';
  if(!landing)source=source.replace(/\/\/ Landing[\s\S]*?\/\/ End landing/,'');
  if(sidebar)source=source.replace('// Guide search','TextField(value: query, onChange: { |v| query = v })');
  const links=[...document.querySelectorAll('.main-nav a,.hero-actions a,.docs-sidebar nav a,.footer-inner nav a')]
    .filter(a=>a.childElementCount===0&&a.protocol.startsWith('http')&&a.textContent.trim());
  source=source.replace('// Navigation',()=>links.map(a=>'Link('+JSON.stringify(a.textContent.trim())+
    ', url: '+JSON.stringify(a.href)+')').join('\n    '));
  await mount(root,source,{
    documentFlow:true,painters:{wind},
    onSignals({stops}){
      if(landing&&clicks!==stops){clicks=stops;paused=!paused;refresh()}
    }
  });
  const view=root.querySelector('.mui'),controls=[...view.querySelectorAll('.control')];
  if(controls.length!==links.length+(landing?6:0)+(sidebar?1:0))throw Error('Unexpected control count');
  if(landing){
    const [canvas,toggle,slider,minus,count,plus]=controls.splice(0,6);
    canvas2d=canvas.dataset.renderer==='2d';
    if(canvas2d){
      const atlas=new Image();
      atlas.onload=()=>{frames=atlas;canvas.dataset.mesh='ready';refresh()};
      atlas.src=new URL('./flight.webp',import.meta.url).href;
    }else canvas.dataset.mesh='ready';
    canvas.setAttribute('aria-hidden','true');
    $('.trail').replaceChildren(canvas);
    toggle.dataset.flight='';
    $('.wind [data-flight]').replaceWith(toggle);
    slider.id='velocity';
    $('[data-slider]').replaceWith(slider);
    $('.wind').hidden=false;
    minus.setAttribute('aria-label','Decrease count');plus.setAttribute('aria-label','Increase count');
    $('.counter').replaceChildren(minus,count,plus);
    $('.counter').hidden=false;
    new IntersectionObserver(([entry])=>{visible=entry.isIntersecting;refresh()}).observe($('.flight'));
    document.addEventListener('visibilitychange',refresh);
    reduced.addEventListener('change',()=>{paused=reduced.matches;refresh()});
    refresh();
  }
  for(const [i,a] of links.entries()){
    const link=controls[sidebar?i+1:i];
    for(const attr of a.attributes) if(attr.name!=='class') link.setAttribute(attr.name,attr.value);
    link.classList.add(...a.classList);
    if(!a.target)link.removeAttribute('target');
    a.replaceWith(link);
  }
  if(sidebar){
    const field=controls[0];
    field.placeholder=prompt;
    field.setAttribute('aria-label',prompt);
    const box=sidebar.querySelector('.guide-search');
    const clear=box.querySelector('button');
    clear.setAttribute('aria-label',portuguese?'Limpar pesquisa':'Clear search');
    clear.onclick=()=>{field.value='';field.dispatchEvent(new Event('input'));field.focus()};
    field.setAttribute('aria-keyshortcuts','/');
    field.autocomplete='off';
    box.prepend(field);
    box.hidden=false;
    const list=[...sidebar.querySelectorAll('.docs-guide-list a')];
    const empty=document.createElement('p');
    empty.setAttribute('role','status');
    empty.className='guide-empty';
    empty.hidden=true;
    sidebar.querySelector('.docs-guide-list').after(empty);
    field.addEventListener('input',()=>{
      const normalize=s=>s.normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase().trim();
      const q=normalize(field.value);
      sidebar.scrollTop=0;
      sidebar.querySelector('.guide-body').scrollTop=0;
      list.forEach(a=>a.hidden=!normalize(a.textContent).includes(q));
      empty.hidden=list.some(a=>!a.hidden);
      empty.textContent=empty.hidden?'':(portuguese?'Nenhum guia encontrado.':'No matching guides.');
      sidebar.querySelectorAll('.docs-group').forEach(label=>label.hidden=!!q);
    });
    field.addEventListener('keydown',e=>{
      if(e.key==='Enter'&&!e.isComposing)list.find(a=>!a.hidden)?.click();
      if(e.key==='Escape'){field.value='';field.dispatchEvent(new Event('input'))}
    });
    document.addEventListener('keydown',e=>{
      if(e.key==='/'&&!e.target.matches('input,textarea,[contenteditable]')&&!e.ctrlKey&&!e.metaKey){
        e.preventDefault();
        const disclosure=sidebar.querySelector('.guide-disclosure');
        if(disclosure)disclosure.open=true;
        field.focus();field.select();
      }
    });
  }
  document.body.dataset.mocida=view.dataset.renderer;
}
start().catch(error=>console.warn('MocidaUI unavailable',error));
