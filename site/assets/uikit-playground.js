import {enhancePresets} from './sample-picker.js';
import {examples} from './uikit-playground-compiler.js';
import {presentSimpleForm} from './mocida/host.js';
import {isolatedPreview} from './uikit-playground-client.js';
import {highlightSource} from './uikit-playground-highlight.js';

const translations={
  en:{timeout:'Preview exceeded its execution time limit.',ready:'Live — WebAssembly layout',pending:'Updating preview…',loading:'Loading Mocida WebAssembly…',kept:'Last valid frame kept; controls resume after a valid edit.',idle:'No event received.',event:'Event',value:'value',error:'Source error',render:'Renderer rejected this simple form:',line:'line',column:'column',webgpu:'WebGPU presentation',css:'CSS presentation',
    sourceLimit:'Source exceeds 16 KiB.',badToken:'Unexpected token',badString:'Invalid string or unsupported interpolation',unterminatedComment:'Unterminated comment',badNumber:'Number outside the allowed range',expected:'Expected',literalOnly:'Arguments must be literals',argumentCount:'Expected argument count',receiverOnly:'Only the declared Window variable is supported',entryLimit:'Screen has too many elements',depthLimit:'Layout is too deeply nested',badValue:'Unsupported value',badJSON:'Expected a small JSON object string',unsupportedProperty:'Unsupported web property',duplicateEvent:'Duplicate event ID',rowWidth:'A row/layer leaf needs an explicit width; use widget JSON',nestedGroup:'This simple web subset requires groups inside vertical columns',unsupportedRoot:'The web root must be a vertical stretch stack',layerHeight:'ZStack needs a numeric height and automatic width',unsupportedWidget:'Unsupported simple web widget',unsupportedMethod:'Unsupported simple web method',rootFirst:'Set root layout before adding widgets',unbalanced:'Unbalanced containers',emptyGroup:'Empty view or container',afterShow:'Only wait/close may follow show',showFirst:'Call show before wait'},
  pt:{timeout:'A prévia excedeu o limite de tempo de execução.',ready:'Ao vivo — layout WebAssembly',pending:'Atualizando prévia…',loading:'Carregando Mocida WebAssembly…',kept:'Último quadro válido mantido; os controles voltam após uma edição válida.',idle:'Nenhum evento recebido.',event:'Evento',value:'valor',error:'Erro no código',render:'O renderer rejeitou esta interface simples:',line:'linha',column:'coluna',webgpu:'Apresentação WebGPU',css:'Apresentação CSS',
    sourceLimit:'Código excede 16 KiB.',badToken:'Token inesperado',badString:'String inválida ou interpolação não suportada',unterminatedComment:'Comentário não fechado',badNumber:'Número fora da faixa permitida',expected:'Esperado',literalOnly:'Os argumentos devem ser literais',argumentCount:'Quantidade de argumentos esperada',receiverOnly:'Use apenas a variável Window declarada',entryLimit:'A tela tem elementos demais',depthLimit:'Layout muito aninhado',badValue:'Valor não suportado',badJSON:'Esperado objeto JSON pequeno em uma string',unsupportedProperty:'Propriedade web não suportada',duplicateEvent:'ID de evento duplicado',rowWidth:'Um elemento de linha/camada exige width explícito; use JSON em widget',nestedGroup:'Neste subconjunto web, grupos ficam dentro de colunas verticais',unsupportedRoot:'A raiz web deve ser um stack vertical stretch',layerHeight:'ZStack exige height numérico e width automático',unsupportedWidget:'Widget web simples não suportado',unsupportedMethod:'Método web simples não suportado',rootFirst:'Defina o layout raiz antes dos controles',unbalanced:'Contêineres desbalanceados',emptyGroup:'View ou contêiner vazio',afterShow:'Apenas wait/close podem seguir show',showFirst:'Chame show antes de wait'}
};

for(const section of document.querySelectorAll('[data-uikit-playground]')){
  if(section.dataset.initialized)continue;
  section.dataset.initialized='true';
  const locale=section.dataset.language==='pt'?'pt':'en',t=translations[locale];
  const systemTheme=matchMedia('(prefers-color-scheme: light)');
  const theme=()=>document.documentElement.dataset.theme || (systemTheme.matches?'light':'dark');
  let samples=examples(locale,theme());
  const find=s=>section.querySelector('[data-uikit-'+s+']');
  const editor=find('editor'),preset=find('preset'),reset=find('reset'),viewport=find('viewport'),surface=find('surface'),status=find('status'),eventStatus=find('event');
  let revision=0,scheduled=false,busy=false,timer=0,active=null,disposed=false,observer,preparing=null;
  const highlight=find('highlight');
  function repaint(){highlight.replaceChildren(...highlightSource(editor.value).map(([cls,value])=>{const span=document.createElement('span');span.className='uikit-token-'+cls;span.textContent=value;return span}),document.createTextNode('\n'));scroll()}
  function scroll(){highlight.scrollTop=editor.scrollTop;highlight.scrollLeft=editor.scrollLeft}
  editor.addEventListener('scroll',scroll);
  const message=(text,error=false)=>{status.textContent=text;status.dataset.error=String(error)};
  const describe=error=>error.code==='timeout'?t.timeout:error.code&&error.line
    ?t.error+': '+(t[error.code]||error.code)+(error.detail?' — '+error.detail:'')+' ('+t.line+' '+error.line+', '+t.column+' '+error.column+')'
    :t.render+' '+String(error?.message||error);
  function fit(){
    if(!active)return;
    const scale=Math.min(1,Math.max(1,viewport.clientWidth-16)/active.width);
    surface.style.width=active.width*scale+'px';
    surface.style.height=active.height*scale+'px';
    active.root.style.transform='scale('+scale+')';
  }
  function schedule(delay=320){
    if(disposed)return;
    revision++;scheduled=false;clearTimeout(timer);repaint();preparing?.destroy();
    message(t.pending);
    timer=setTimeout(()=>{scheduled=true;void render()},delay);
  }
  async function render(){
    if(disposed||busy||!scheduled)return;
    busy=true;scheduled=false;const ticket=revision;
    let staged,handle;
    try{
      // Preserve the last painted frame, but terminate its worker before
      // starting a replacement: even during edits, only one runtime is alive.
      active?.handle.stopWorker();
      const isolated=isolatedPreview(error=>{if(!disposed&&ticket===revision)message(describe(error),true)});
      preparing=isolated;
      if(!active)message(t.loading);
      const {compiled:model,frame}=await isolated.mount(editor.value);
      if(disposed||ticket!==revision){isolated.destroy();return}
      staged=document.createElement('div');
      staged.className='uikit-preview-root';
      const [r,g,b]=frame.background;
      staged.dataset.tone=(r*299+g*587+b*114)>150000?'light':'dark';
      staged.style.visibility='hidden';staged.style.width=model.width+'px';
      staged.style.height=model.height+'px';surface.append(staged);
      const last=new Map(model.events.map(e=>[e.signal,e.initial]));
      const presented=presentSimpleForm(staged,frame,(i,v,c)=>isolated.event(i,v,c,next=>presented.render(next)),signals=>{
        if(disposed||!active||active.root!==staged)return;
        for(const e of model.events){
          const value=signals[e.signal];if(!Number.isFinite(value)||last.get(e.signal)===value)continue;
          last.set(e.signal,value);
          eventStatus.textContent=t.event+' '+e.id+' · '+t.value+' '+(e.kind==='button'?1:value);
        }
      });
      staged.querySelectorAll('.spinner').forEach((node,i)=>{
        node.style.borderTopColor=model.spinnerColors[i];
      });
      handle={stopWorker(){isolated.destroy()},destroy(){isolated.destroy();presented.destroy()}};
      preparing=null;
      if(disposed||ticket!==revision){handle.destroy();staged.remove();return}
      if(active){active.handle.destroy();active.root.remove()}
      active={root:staged,handle,width:model.width,height:model.height};
      staged.style.visibility='visible';surface.dataset.uikitMounted='true';fit();
      eventStatus.textContent=t.idle;
      const renderer=staged.querySelector('.mui')?.dataset.renderer;
      message(t.ready+' · '+(renderer==='webgpu'?t.webgpu:t.css));
    }catch(error){
      preparing?.destroy();preparing=null;handle?.destroy();staged?.remove();
      if(!disposed&&ticket===revision)message(describe(error)+(active?' — '+t.kept:''),true);
    }finally{
      busy=false;
      if(scheduled&&!disposed)void render();
    }
  }
  const groups=[
    ['Forms and controls','Formulários e controles',['form','counter','notes','radio','audio','progress']],
    ['Menus and navigation','Menus e navegação',['menu','tabs','segments','nav']],
    ['Collections','Coleções',['grid','list','scroll','tiles']],
    ['Layout and media','Layout e mídia',['anchor','image']]
  ];
  for(const [en,pt,ids] of groups){
    const group=document.createElement('optgroup');
    group.label=locale==='pt'?pt:en;
    for(const id of ids){
      const sample=samples.find(item=>item.id===id);
      group.append(new Option(sample.name,id));
    }
    preset.append(group);
  }
  enhancePresets(preset,locale==='pt');
  // Display inert, copyable desktop source separately from the worker input.
  const desktop=find('desktop');
  const home='https://liy77.github.io/mikasa/';
  const json=props=>JSON.stringify(JSON.stringify(props));
  const snippets={
    ...Object.fromEntries(['Glass','Dialog','Popup'].map(kind=>[kind,
      'app.begin_container("'+kind+'", '+json({visible:true})+')\n'+
      'app.text("Mikasa", 18, 16777215)\napp.end_container()'])),
    Icon:'app.widget_json("Icon", "★", '+json({size:28})+')',
    Link:'app.widget_json("Link", "Mikasa", '+json({href:home})+')',
    Video:'app.widget_json("Video", "demo.mp4", '+json({width:320,height:180})+')',
    WebView:'app.widget_json("WebView", "", '+json({url:home,width:320,height:240})+')'
  };
  for(const kind of Object.keys(snippets))desktop.append(new Option(kind,kind));
  const showSnippet=()=>{find('snippet').textContent=snippets[desktop.value]};
  desktop.addEventListener('change',showSnippet);
  showSnippet();
  function selectSource(){
    const sample=samples.find(e=>e.id===preset.value)??samples[0];
    editor.value=sample.code;
    const names=sample.code.match(/\{([^}]+)\}/)[1].split(',').map(s=>s.trim());
    find('components').textContent=names.filter(name=>!['Window','VStack','Align','Color'].includes(name)).join(' · ');
  }
  function load(){selectSource();schedule(0)}
  editor.addEventListener('input',()=>schedule());
  editor.addEventListener('keydown',event=>{
    // Allow indentation without using a contenteditable or evaluating input.
    if(event.key==='Tab'&&!event.shiftKey&&!event.altKey&&!event.ctrlKey&&!event.metaKey){event.preventDefault();editor.setRangeText('    ',editor.selectionStart,editor.selectionEnd,'end');schedule()}
    if(event.key==='Escape'){event.preventDefault();editor.blur()}
  });
  preset.addEventListener('change',load);reset.addEventListener('click',load);
  // A theme change can refresh the supplied source, never a reader's edits.
  function refreshTheme(){
    const original=samples.find(sample=>sample.id===preset.value);
    samples=examples(locale,theme());
    const replacement=samples.find(sample=>sample.id===preset.value);
    if(original && editor.value===original.code && original.code!==replacement.code)load();
  }
  const themes=new MutationObserver(refreshTheme);
  themes.observe(document.documentElement,{attributes:true,attributeFilter:['data-theme']});
  systemTheme.addEventListener('change',refreshTheme);
  observer=new ResizeObserver(fit);observer.observe(viewport);
  window.addEventListener('pagehide',()=>{
    themes.disconnect();systemTheme.removeEventListener('change',refreshTheme);
    disposed=true;revision++;clearTimeout(timer);observer.disconnect();
    preparing?.destroy();active?.handle.destroy();active?.root.remove();active=null;
  },{once:true});
  // Mount once the interactive form is near view; controls are not decorative
  // and no animation is required. Editing or resetting also triggers mount.
  selectSource();repaint();
  if('IntersectionObserver' in window){
    const visible=new IntersectionObserver(([entry])=>{if(entry.isIntersecting){visible.disconnect();schedule(0)}},{rootMargin:'200px'});
    visible.observe(section);
  }else schedule(0);
}
