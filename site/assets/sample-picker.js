// The native select remains the source of truth, including when popovers
// aren't available. The enhanced version uses the top layer in full screen.
const drawings={
  form:'M5 3h14v18H5z M8 8h8M8 12h5M8 16h7',
  counter:'M4 8h8M8 4v8M12 17h8',
  notes:'M5 3h14v13l-5 5H5z M14 21v-5h5M8 8h8M8 12h5',
  radio:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
  audio:'M4 10v4M8 6v12M12 3v18M16 7v10M20 9v6',
  progress:'M21 12a9 9 0 1 1-9-9M12 7v5l4 2',
  menu:'M4 6h2M10 6h10M4 12h2M10 12h10M4 18h2M10 18h10',
  tabs:'M3 19V5h7l2 3h9v11z M3 10h18',
  segments:'M3 6h18v12H3z M9 6v12M15 6v12',
  nav:'M3 11 12 3l9 8M6 9v11h4v-6h4v6h4V9',
  grid:'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z',
  list:'M3 4h18v6H3zM3 14h18v6H3z',
  scroll:'M6 5h8M6 10h8M6 15h8M6 20h8M19 4v16M17 8h3v6h-3z',
  tiles:'M3 4h6v6H3zM12 4h6v6h-6zM3 14h6v6H3zM12 14h6v6h-6zM21 7v10',
  anchor:'M2 8l10-5 10 5-10 5zM2 12l10 5 10-5M2 16l10 5 10-5',
  image:'M3 4h18v16H3zM3 17l6-6 5 5 3-3 4 4M15 8h1',
  cpu:'M5 5h14v14H5zM9 9h6v6H9zM9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3',
  branch:'M6 3v18M6 16c0-8 12-2 12-12M14 8l4-4 4 4',
  code:'M7 6l-5 6 5 6M17 6l5 6-5 6M14 3l-4 18',
  calc:'M5 3h14v18H5zM8 7h8M9 12h1M14 12h1M9 16h1M14 16h1',
  loop:'M3 11a9 9 0 0 1 16-5l2 3M21 4v5h-5M21 13a9 9 0 0 1-16 5l-2-3M3 20v-5h5',
  search:'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6',
  check:'M4 12l5 5L20 6',arrow:'M6 9l6 6 6-6'
};
function icon(key){
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  const path=document.createElementNS(svg.namespaceURI,'path');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');
  path.setAttribute('d',drawings[key]||drawings.code);svg.append(path);return svg;
}
const el=(name,cls,text='')=>{const n=document.createElement(name);n.className=cls;n.textContent=text;return n};
const fold=s=>s.normalize('NFD').replace(/\p{M}/gu,'').toLowerCase().trim();
export function enhancePresets(select,pt,icons={}){
  if(!HTMLElement.prototype.showPopover)return;
  const trigger=el('button','sample-trigger'),panel=el('div','sample-picker');
  const field=el('label','sample-search'),search=el('input',''),list=el('div','sample-list');
  const empty=el('div','sample-empty',pt?'Nenhum exemplo encontrado':'No examples found');
  trigger.type='button';panel.popover='auto';panel.id=select.id+'-panel';list.id=select.id+'-list';
  trigger.setAttribute('aria-controls',panel.id);trigger.setAttribute('aria-expanded','false');
  search.type='search';search.placeholder=pt?'Buscar exemplo…':'Search examples…';
  search.setAttribute('role','combobox');search.setAttribute('aria-expanded','true');
  search.setAttribute('aria-label',search.placeholder);search.setAttribute('aria-controls',list.id);
  list.setAttribute('role','listbox');list.setAttribute('aria-label',select.getAttribute('aria-label'));
  empty.setAttribute('role','status');
  field.append(icon('search'),search);panel.append(field,list,empty);
  const rows=[];
  for(const group of select.children){
    const box=el('div','sample-group');
    box.setAttribute('role','group');box.setAttribute('aria-label',group.label);
    box.append(el('div','sample-label',group.label));list.append(box);
    for(const option of group.children){
      const item=el('div','sample-row'),key=icons[option.value]||option.value;
      item.id=list.id+'-'+option.value;item.setAttribute('role','option');
      item.append(icon(key),el('span','',option.text),icon('check'));
      box.append(item);rows.push({item,option,key,terms:fold(group.label+' '+option.text+' '+option.value)});
      item.addEventListener('click',()=>{
        if(select.value!==option.value){select.value=option.value;select.dispatchEvent(new Event('change',{bubbles:true}))}
        panel.hidePopover();trigger.focus({preventScroll:true});
      });
    }
  }
  let active,visible=rows;
  function sync(){
    for(const r of rows)r.item.setAttribute('aria-selected',String(r.option.selected));
    const r=rows.find(r=>r.option.selected);
    trigger.replaceChildren(icon(r.key),el('span','',r.option.text),icon('arrow'));
    trigger.setAttribute('aria-label',select.getAttribute('aria-label')+' · '+r.option.text);
  }
  function focusRow(r){
    active?.item.classList.remove('is-current');active=r;
    if(!r){search.removeAttribute('aria-activedescendant');return}
    r.item.classList.add('is-current');search.setAttribute('aria-activedescendant',r.item.id);
    const a=r.item.getBoundingClientRect(),b=list.getBoundingClientRect();
    if(a.bottom>b.bottom)list.scrollTop+=a.bottom-b.bottom+4;
    if(a.top<b.top)list.scrollTop-=b.top-a.top+4;
  }
  function filter(){
    const query=fold(search.value);
    visible=rows.filter(r=>{r.item.hidden=!r.terms.includes(query);return !r.item.hidden});
    for(const box of list.children)box.hidden=!box.querySelector('[role=option]:not([hidden])');
    empty.hidden=!!visible.length;list.scrollTop=0;
    const exact=visible.find(r=>fold(r.option.text)===query);
    const direct=query&&visible.find(r=>fold(r.option.text).includes(query));
    focusRow(exact||direct||visible.find(r=>r.option.selected)||visible[0]);
  }
  function position(){
    if(!panel.matches(':popover-open'))return;
    const r=trigger.getBoundingClientRect(),v=window.visualViewport;
    const h=v?.height||innerHeight,w=v?.width||innerWidth;
    const width=Math.min(w-24,Math.max(r.width,335));
    const above=r.top>h-r.bottom && h-r.bottom<290;
    Object.assign(panel.style,{width:width+'px',left:Math.max(12,Math.min(w-width-12,r.right-width))+'px',
      top:above?'auto':r.bottom+6+'px',bottom:above?innerHeight-r.top+6+'px':'auto',
      maxHeight:Math.max(120,Math.min(405,(above?r.top:h-r.bottom)-20))+'px'});
  }
  function open(){
    if(!panel.matches(':popover-open'))panel.showPopover();
    trigger.setAttribute('aria-expanded','true');position();search.value='';filter();search.focus({preventScroll:true});
  }
  trigger.popoverTargetElement=panel;
  trigger.addEventListener('click',e=>{e.preventDefault();if(panel.matches(':popover-open'))panel.hidePopover();else open()});
  trigger.addEventListener('keydown',e=>{if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();open()}});
  panel.addEventListener('toggle',()=>trigger.setAttribute('aria-expanded',String(panel.matches(':popover-open'))));
  search.addEventListener('input',filter);
  search.addEventListener('keydown',e=>{
    if(e.isComposing)return;
    if(e.key==='Tab'){panel.hidePopover();trigger.focus({preventScroll:true});return}
    if(e.key==='Escape'){e.preventDefault();panel.hidePopover();trigger.focus({preventScroll:true});return}
    if(!visible.length)return;
    if(e.key==='Enter'){e.preventDefault();active.item.click();return}
    if(!['ArrowDown','ArrowUp'].includes(e.key))return;
    e.preventDefault();
    focusRow(visible[(visible.indexOf(active)+(e.key==='ArrowDown'?1:-1)+visible.length)%visible.length]);
  });
  window.addEventListener('resize',position);
  window.visualViewport?.addEventListener('resize',position);
  window.addEventListener('scroll',position,true);
  select.addEventListener('change',sync);sync();select.after(trigger,panel);select.hidden=true;
}
