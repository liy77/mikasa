import {highlight} from './image-playground-highlight.js';
// The editor is local to the browser. All pixels are transformed and encoded
// by the same Rust engine used by Mikasa @image, compiled to WebAssembly.
export const methods = [
 ['create','input',[],['width','height','color']],['open','input'],['decode','input'],['from_rgba','input',[],['width','height']],
 ['copy','effect',[0]],['resize','effect',[1],['width','height','filter']],['crop','effect',[2],['x','y','cropWidth','cropHeight']],
 ['contain','effect',[34],['width','height']],['contain_with','effect',[34],['width','height','filter','color']],['cover','effect',[35],['width','height']],['cover_with','effect',[35],['width','height','filter']],
 ['flip_horizontal','effect',[10]],['flip_vertical','effect',[11]],['rotate90','effect',[12]],['rotate180','effect',[13]],['rotate270','effect',[14]],['rotate','effect',[22],['angle']],['rotate_with','effect',[22],['angle','rotationFilter','color']],
 ['grayscale','effect',[15]],['invert','effect',[16]],['blur','effect',[20],['radius']],['gaussian','effect',[21],['sigma']],['brightness','effect',[26],['signedAmount']],['contrast','effect',[27],['signedAmount']],['opacity','effect',[28],['opacity']],['sepia','effect',[29]],['threshold','effect',[30],['level']],['pixelate','effect',[31],['block']],['sharpen','effect',[32],['sharpness']],['tint','effect',[33],['color','opacity']],
 ['composite','layer',[23],['x','y']],['composite_with','layer',[23],['x','y','opacity']],['mask','layer',[24]],['mask_at','layer',[24],['x','y']],['mask_alpha','layer',[25]],['mask_alpha_at','layer',[25],['x','y']],
 ['get_pixel','inspect',[],['x','y']],['set_pixel','mutate',[],['x','y','color']],['fill','mutate',[],['color']],['width','inspect'],['height','inspect'],['byte_length','inspect'],['status','inspect'],['valid','inspect'],['read_rgba','binary',[],['offset','length']],['write_rgba','mutate',[],['offset','hex']],['encode','export',[],['format']],['save_png','export'],['save_jpeg','export',[],['quality']],['save_bmp','export'],['save_webp','export'],['save_gif','export'],['close','inspect']
];

const groups={input:['Input and construction','Entrada e criação'],effect:['Transformations and effects','Transformações e efeitos'],layer:['Layers and masks','Camadas e máscaras'],inspect:['Pixel and handle inspection','Inspeção de pixels e handles'],mutate:['In-place pixel edits','Edição direta de pixels'],binary:['RGBA bytes','Bytes RGBA'],export:['Real encoding and save','Codificação e download']};
const fields={
 width:['Width','Largura','number',1,2048,1,320],height:['Height','Altura','number',1,2048,1,240],cropWidth:['Crop width','Largura do recorte','number',1,2048,1,128],cropHeight:['Crop height','Altura do recorte','number',1,2048,1,128],x:['X','X','number',-4096,4096,1,0],y:['Y','Y','number',-4096,4096,1,0],
 color:['RGBA color (hex)','Cor RGBA (hex)','text',0,0,0,'ff647fff'],filter:['Resize filter','Filtro de escala','select',0,4,1,4,['Nearest','Triangle','Catmull-Rom','Gaussian','Lanczos3']],rotationFilter:['Rotation filter','Filtro de rotação','select',0,1,1,1,['Nearest','Bilinear']],angle:['Degrees','Graus','range',-180,180,1,25],radius:['Radius','Raio','range',0,64,1,5],sigma:['Sigma','Sigma','range',0,32,.1,3],signedAmount:['Amount','Intensidade','range',-1,1,.05,.25],opacity:['Opacity / blend','Opacidade / mistura','range',0,1,.05,.6],level:['Threshold','Limiar','range',0,255,1,128],block:['Pixel size','Tamanho do pixel','range',1,64,1,8],sharpness:['Sharpness','Nitidez','range',0,4,.1,1],offset:['Byte offset','Deslocamento em bytes','number',0,16777216,1,0],length:['Byte length','Quantidade de bytes','number',1,16777216,1,32],hex:['Bytes (hex)','Bytes (hex)','text',0,0,0,'ff 00 00 ff'],quality:['JPEG quality','Qualidade JPEG','range',1,100,1,90],format:['Output format','Formato de saída','select',0,0,1,0,['PNG','JPEG 90','BMP','WebP','GIF'],[0,90,101,102,103]]
};

// Inline vector glyphs remain monochrome and legible in either theme.
const iconPaths={
 create:'<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M12 8v8M8 12h8"/>',open:'<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v2H7l-4 7zM7 11h15l-4 9H3"/>',decode:'<rect x="3" y="4" width="18" height="16" rx="2"/><path d="m7 9-3 3 3 3m10-6 3 3-3 3m-3-7-4 8"/>',rgba:'<rect x="3" y="3" width="8" height="8" rx="1"/><rect x="13" y="3" width="8" height="8" rx="1" fill="currentColor" opacity=".55"/><rect x="3" y="13" width="8" height="8" rx="1" fill="currentColor" opacity=".25"/><rect x="13" y="13" width="8" height="8" rx="1"/>',copy:'<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',resize:'<rect x="3" y="3" width="18" height="18" rx="2"/><path d="m8 16 8-8m-5 0h5v5M8 11v5h5"/>',crop:'<path d="M7 2v15h15M2 7h15v15"/>',contain:'<rect x="3" y="3" width="18" height="18" rx="2"/><rect x="6" y="8" width="12" height="8" rx="1"/><path d="M12 5v1m0 12v1"/>',cover:'<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 8h18M3 16h18m-13-4h8"/>',flipH:'<path d="M12 3v18M10 6 3 12l7 6zm4 0 7 6-7 6z"/>',flipV:'<path d="M3 12h18M6 10l6-7 6 7zm0 4 6 7 6-7z"/>',rotate:'<path d="M4 9a8 8 0 1 1 2 9M4 3v6h6"/><rect x="10" y="10" width="6" height="6" rx="1"/>',rotate180:'<path d="M3 12a9 9 0 0 1 16-6l2 3m0-5v5h-5m5 3a9 9 0 0 1-16 6l-2-3m0 5v-5h5"/>',rotate270:'<path d="M20 9a8 8 0 1 0-2 9m2-15v6h-6"/><rect x="8" y="10" width="6" height="6" rx="1"/>',grayscale:'<circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 0 0 18z" fill="currentColor" stroke="none"/>',invert:'<rect x="3" y="3" width="18" height="18" rx="3"/><path d="m3 18 15-15A3 3 0 0 1 21 6v12a3 3 0 0 1-3 3H6z" fill="currentColor" stroke="none"/>',blur:'<circle cx="12" cy="12" r="3" fill="currentColor" opacity=".9"/><circle cx="12" cy="12" r="6" opacity=".55"/><circle cx="12" cy="12" r="9" stroke-dasharray="1 3" opacity=".8"/>',gaussian:'<circle cx="12" cy="12" r="9" stroke-dasharray="1 3"/><circle cx="12" cy="12" r="6" opacity=".4" stroke-dasharray="2 2"/><circle cx="12" cy="12" r="2" fill="currentColor"/>',brightness:'<circle cx="12" cy="12" r="4"/><path d="M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2M5 19l2-2M17 7l2-2"/>',contrast:'<circle cx="12" cy="12" r="9"/><path d="M12 3v18"/><path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor" stroke="none"/>',opacity:'<path d="M12 3C8 8 5 12 5 15a7 7 0 0 0 14 0c0-3-3-7-7-12Z"/><path d="M6 15h12" stroke-dasharray="2 2"/>',sepia:'<path d="M4 5h16v14H4zM4 15l5-5 4 4 3-3 4 4"/><circle cx="15" cy="8" r="1.5" fill="currentColor"/>',threshold:'<path d="M3 19V5m0 14h18M5 15h6V8h8"/><path d="M11 5v14" stroke-dasharray="2 2"/>',pixelate:'<path d="M3 3h6v6H3zm6 6h6v6H9zm6 6h6v6h-6z" fill="currentColor"/><path d="M15 3h6v6h-6zM3 15h6v6H3z"/>',sharpen:'<path d="m3 20 9-16 9 16zM8 20l4-8 4 8"/>',tint:'<path d="m8 3 9 9M5 15l9-9 4 4-9 9H5zM18 14c2 3 3 4 3 5a3 3 0 0 1-6 0c0-1 1-2 3-5z"/>',layers:'<path d="m12 3 9 6-9 6-9-6zm-9 10 9 6 9-6M3 17l9 5 9-5"/>',mask:'<rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="12" cy="12" r="6" stroke-dasharray="2 2"/><path d="M12 6a6 6 0 0 1 0 12z" fill="currentColor"/>',pixel:'<path d="M12 3v4m0 10v4M3 12h4m10 0h4"/><circle cx="12" cy="12" r="6"/><rect x="10" y="10" width="4" height="4" fill="currentColor"/>',ruler:'<path d="m4 16 12-12 4 4L8 20zm4-4 3 3m1-7 3 3"/>',bytes:'<path d="M3 6h18M3 12h18M3 18h18M7 4v4m8 2v4m-6 2v4"/>',check:'<circle cx="12" cy="12" r="9"/><path d="m8 12 3 3 6-7"/>',info:'<circle cx="12" cy="12" r="9"/><path d="M12 11v6m0-10v1"/>',fill:'<path d="m4 11 7-7 7 7-7 7zM3 11h16M19 14c2 2 3 4 1 5a2 2 0 0 1-3-1z"/>',download:'<path d="M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5"/>',close:'<circle cx="12" cy="12" r="9"/><path d="m8 8 8 8m0-8-8 8"/>'
};
const iconKeys={from_rgba:'rgba',contain_with:'contain',cover_with:'cover',flip_horizontal:'flipH',flip_vertical:'flipV',rotate90:'rotate',rotate_with:'rotate',composite:'layers',composite_with:'layers',mask_at:'mask',mask_alpha:'mask',mask_alpha_at:'mask',get_pixel:'pixel',set_pixel:'pixel',width:'ruler',height:'ruler',byte_length:'bytes',status:'info',valid:'check',read_rgba:'bytes',write_rgba:'bytes',encode:'download',save_png:'download',save_jpeg:'download',save_bmp:'download',save_webp:'download',save_gif:'download'};
function icon(name){return '<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">'+(iconPaths[iconKeys[name]??name]??iconPaths.info)+'</svg>';}
function mountPicker(root,select,t){
 const picker=root.querySelector('[data-image-picker]'),trigger=picker.querySelector('[data-image-picker-button]'),menu=picker.querySelector('[data-image-picker-list]'),value=picker.querySelector('[data-image-picker-value]'),selectedIcon=picker.querySelector('[data-image-picker-icon]');
 const choices=[];
 for(const [group,names] of Object.entries(groups)){const section=document.createElement('div');section.setAttribute('role','group');section.setAttribute('aria-label',t(...names));const heading=document.createElement('div');heading.className='image-method-group';heading.textContent=t(...names);heading.setAttribute('aria-hidden','true');section.append(heading);
  for(const [name] of methods.filter(m=>m[1]===group)){const option=document.createElement('button');option.type='button';option.setAttribute('role','option');option.setAttribute('aria-selected','false');option.tabIndex=-1;option.dataset.method=name;option.className='image-method-option';option.innerHTML=icon(name)+'<span>'+name+'</span><span class="image-method-tick" aria-hidden="true">✓</span>';option.addEventListener('click',()=>choose(name));section.append(option);choices.push(option);}menu.append(section);}
 let open=false,typing='',typedAt=0;
 function sync(){value.textContent=select.value;selectedIcon.innerHTML=icon(select.value);for(const b of choices)b.setAttribute('aria-selected',String(b.dataset.method===select.value));}
 function close(focus=false){open=false;menu.hidden=true;trigger.setAttribute('aria-expanded','false');if(focus)trigger.focus();}
 function show(){open=true;menu.hidden=false;trigger.setAttribute('aria-expanded','true');const active=choices.find(b=>b.dataset.method===select.value)??choices[0];active.focus({preventScroll:true});active.scrollIntoView({block:'nearest'});}
 function choose(name){close(true);if(select.value===name)return;select.value=name;sync();select.dispatchEvent(new Event('change',{bubbles:true}));}
 trigger.addEventListener('click',()=>open?close():show());trigger.addEventListener('keydown',e=>{if(['ArrowDown','ArrowUp','Home','End'].includes(e.key)){e.preventDefault();show();if(e.key==='Home')choices[0].focus();if(e.key==='End')choices.at(-1).focus();}});
 menu.addEventListener('keydown',e=>{const index=choices.indexOf(document.activeElement);let next;if(e.key==='Escape'){e.preventDefault();close(true);return;}if(e.key==='Tab'){close(true);return;}if(e.key==='ArrowDown')next=Math.min(choices.length-1,index+1);else if(e.key==='ArrowUp')next=Math.max(0,index-1);else if(e.key==='Home')next=0;else if(e.key==='End')next=choices.length-1;else if(e.key.length===1&&!e.ctrlKey&&!e.metaKey&&!e.altKey&&e.key!==' '){const now=Date.now();typing=(now-typedAt>650?'':typing)+e.key.toLowerCase();typedAt=now;next=choices.findIndex(b=>b.dataset.method.toLowerCase().startsWith(typing));}else return;if(next>=0){e.preventDefault();choices[next].focus({preventScroll:true});choices[next].scrollIntoView({block:'nearest'});}});
 document.addEventListener('pointerdown',e=>{if(open&&!picker.contains(e.target))close();});select.addEventListener('change',sync);select.hidden=true;trigger.hidden=false;sync();return sync;
}

const wasmUrl=new URL('./image-playground.wasm',import.meta.url);
const sampleUrl=new URL('./dove.webp',import.meta.url);
const types={0:['png','image/png'],101:['bmp','image/bmp'],102:['webp','image/webp'],103:['gif','image/gif']};

export async function mountImagePlayground(root) {
 const pt=root.dataset.language==='pt';
 const t=(en,br)=>pt?br:en;
 const find=name=>root.querySelector(`[data-image-${name}]`);
 const originalCanvas=find('original'), canvas=find('canvas'), select=find('method'), options=find('options'), status=find('status'), code=find('code'), details=find('details'), upload=find('upload'), layerUpload=find('layer'), run=find('run'), reset=find('reset'), download=find('download'), undo=find('undo'), redo=find('redo'), liveBadge=find('live'), historyCount=find('history');
 let exports, original=0n, current=0n, layer=0n, filename='dove.webp', rawInput=null, active=false;
 let history=[], cursor=-1, draft=null, pending=null, frame=0, syncPicker=()=>{};
 const HISTORY_LIMIT=16, HISTORY_BYTES=64*1024*1024, DRAW_BYTES=16*1024*1024;
 const setStatus=(en,br,fail=false)=>{status.textContent=t(en,br);status.dataset.error=String(fail);};
 const error=(value)=>{if(value<0n)throw Error(t('Native image status ','Status nativo da imagem ')+String(value));return value;};
 const big=(x)=>BigInt(Math.trunc(x));
 const copyOut=()=>new Uint8Array(exports.memory.buffer,exports.img_output_ptr(),exports.img_output_len()).slice();
 const setInput=bytes=>{const ptr=exports.img_alloc(bytes.length);if(!ptr)throw Error(t('Invalid file size (16 MiB max)','Tamanho de arquivo inválido (máx. 16 MiB)'));new Uint8Array(exports.memory.buffer,ptr,bytes.length).set(bytes);};
 function draw(id,target){const w=Number(error(exports.img_width(id))),h=Number(error(exports.img_height(id)));error(exports.img_read_rgba(id,0,w*h*4));target.width=w;target.height=h;target.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(copyOut()),w,h),0,0);}
 function inspect(){if(current<=0n){details.textContent=t('No open image','Nenhuma imagem aberta');return;}details.textContent=`${exports.img_width(current)} × ${exports.img_height(current)} px · ${Number(exports.img_length(current)).toLocaleString(pt?'pt-BR':'en-US')} ${t('RGBA bytes','bytes RGBA')}`;}
 function release(id){if(id>0n&&id!==original&&id!==layer&&!history.some(entry=>entry.id===id))exports.img_close(id);}
 function checkDrawable(id){if(id>0n&&Number(error(exports.img_length(id)))>DRAW_BYTES)throw Error(t('The preview is limited to 16 MiB of RGBA pixels','A prévia é limitada a 16 MiB de pixels RGBA'));}
 function refreshHistory(){undo.disabled=cursor<=0;redo.disabled=cursor>=history.length-1;reset.disabled=original<=0n||current===original;download.disabled=current<=0n;historyCount.textContent=t('History','Histórico')+': '+Math.max(0,cursor+1)+' / '+history.length;root.dataset.history=String(history.length);root.dataset.historyCursor=String(cursor);}
 function showCurrent(){current=history[cursor]?.id??0n;if(current>0n)draw(current,canvas);else{canvas.width=1;canvas.height=1;}inspect();refreshHistory();}
 function trimHistory(){const size=()=>[...new Set(history.map(entry=>entry.id))].reduce((sum,id)=>sum+(id>0n&&id!==original?Number(exports.img_length(id)):0),0);while(history.length>2&&(history.length>HISTORY_LIMIT||size()>HISTORY_BYTES)&&cursor>1){const old=history.shift();cursor--;if(draft)draft.index--;release(old.id);}}
 function record(next,method,live,base){error(next);try{checkDrawable(next);}catch(e){release(next);throw e;}
  if(live&&draft?.method===method&&draft.index===cursor&&draft.base===base){const old=history[cursor].id;history[cursor]={id:next,method};release(old);}
  else{const removed=history.splice(cursor+1);for(const entry of removed)release(entry.id);history.push({id:next,method});cursor=history.length-1;draft=live?{method,base,index:cursor}:null;}
  trimHistory();showCurrent();
 }
 function freshImage(bytes,name){setInput(bytes);const id=error(exports.img_decode());try{checkDrawable(id);}catch(e){exports.img_close(id);throw e;}cancelPending();const old=new Set([original,...history.map(entry=>entry.id)]);history=[];original=id;filename=name;cursor=0;history=[{id,method:'original'}];draft=null;for(const h of old)release(h);draw(original,originalCanvas);showCurrent();select.value='copy';syncPicker();refreshParams();setStatus('Image loaded locally','Imagem carregada localmente');}
 function navigateHistory(delta){flushPending();const next=cursor+delta;if(next<0||next>=history.length)return;cursor=next;draft=null;showCurrent();select.value='copy';syncPicker();refreshParams();setStatus(delta<0?'Edit undone':'Edit redone',delta<0?'Edição desfeita':'Edição refeita');}
 function restoreOriginal(){flushPending();if(original<=0n||current===original)return;draft=null;record(original,'reset',false,current);select.value='copy';syncPicker();refreshParams();setStatus('Original restored','Original restaurada');}
 function defaultLayer(){if(layer>0n)exports.img_close(layer);const w=128,h=128,raw=new Uint8Array(w*h*4);for(let y=0;y<h;y++)for(let x=0;x<w;x++){const i=(y*w+x)*4,d=Math.min(1,Math.hypot(x-w/2,y-h/2)/(w/2));raw.set([255,100+Math.round(120*x/w),120,Math.round(255*(1-d))],i);}setInput(raw);layer=error(exports.img_import_rgba(BigInt(w),BigInt(h)));}
 function save(bytes,name,type){const href=URL.createObjectURL(new Blob([bytes],{type}));const link=document.createElement('a');link.href=href;link.download=name;link.click();setTimeout(()=>URL.revokeObjectURL(href),1000);}
 function encode(format){error(exports.img_encode(current,big(format)));const [ext,mime]=types[format]??['jpg','image/jpeg'];save(copyOut(),`mikasa-image.${ext}`,mime);}
 const rgba=hex=>{if(!/^[0-9a-f]{8}$/i.test(hex))throw Error(t('RGBA must be eight hex digits','RGBA precisa ter oito dígitos hexadecimais'));return BigInt('0x'+hex);};
 const bytesFromHex=value=>{const clean=value.replace(/\s/g,'');if(!/^(?:[0-9a-f]{2})+$/i.test(clean))throw Error(t('Invalid hex bytes','Bytes hexadecimais inválidos'));return Uint8Array.from(clean.match(/../g),v=>parseInt(v,16));};
 const def=()=>methods.find(m=>m[0]===select.value)??methods[0];
 const isLive=([name,group])=>!['open','decode','close'].includes(name)&&!['export','binary'].includes(group);
 function refreshAction(){const [method,group]=def(),live=isLive(def());run.hidden=live;liveBadge.hidden=!live;run.disabled=active;run.textContent=group==='export'?t('Download encoded image','Baixar imagem codificada'):group==='binary'?t('Download RGBA','Baixar RGBA'):method==='close'?t('Close image handle','Fechar imagem'):t('Choose file','Escolher arquivo');}
 function cancelPending(){if(frame)cancelAnimationFrame(frame);frame=0;pending=null;}
 function flushPending(){if(frame)cancelAnimationFrame(frame);frame=0;const job=pending;pending=null;if(job)execute(job.method,job.params,true);}
 function scheduleLive(){if(!isLive(def()))return;pending={method:def(),params:params()};if(!frame)frame=requestAnimationFrame(flushPending);}

 function params(){return Object.fromEntries([...options.querySelectorAll('input,select')].map(input=>[input.name,input.type==='text'?input.value:Number(input.value)]));}
 function snippet(method,p){const f=(v)=>String(v??0),c=(v)=>'0x'+v, name=JSON.stringify(filename);let args=[];let receiver='img';
  switch(method){case 'create':return `import { Image } from @image\nimg = Image::create(${p.width}, ${p.height}, ${c(p.color)})`;
   case 'open':return `import { Image } from @image\nimg = Image::open(${name})`;
   case 'decode':return `import { Image } from @image\nimg = Image::decode(data) // Buffer`;
   case 'from_rgba':return `import { Image } from @image\nimg = Image::from_rgba(${p.width}, ${p.height}, rgba_bytes) // Buffer`;
   case 'crop':args=[p.x,p.y,p.cropWidth,p.cropHeight];break;
   case 'resize':case 'cover_with':args=[p.width,p.height,p.filter];break;
   case 'contain':case 'cover':args=[p.width,p.height];break;
   case 'contain_with':args=[p.width,p.height,p.filter,c(p.color)];break;
   case 'rotate_with':args=[p.angle,p.rotationFilter,c(p.color)];break;
   case 'rotate':args=[p.angle];break;
   case 'blur':args=[p.radius];break;case 'gaussian':args=[p.sigma];break;
   case 'brightness':case 'contrast':args=[p.signedAmount];break;case 'opacity':args=[p.opacity];break;
   case 'threshold':args=[p.level];break;case 'pixelate':args=[p.block];break;case 'sharpen':args=[p.sharpness];break;case 'tint':args=[c(p.color),p.opacity];break;
   case 'composite':case 'mask_at':case 'mask_alpha_at':args=['layer',p.x,p.y];break;case 'composite_with':args=['layer',p.x,p.y,p.opacity];break;case 'mask':case 'mask_alpha':args=['layer'];break;
   case 'get_pixel':args=[p.x,p.y];break;case 'set_pixel':args=[p.x,p.y,c(p.color)];break;case 'fill':args=[c(p.color)];break;
   case 'read_rgba':args=['output',p.offset];break;case 'write_rgba':args=['input',p.offset];break;case 'encode':args=['output',p.format];break;
   case 'save_jpeg':args=['"result.jpg"',p.quality];break;case 'save_png':args=['"result.png"'];break;case 'save_bmp':args=['"result.bmp"'];break;case 'save_webp':args=['"result.webp"'];break;case 'save_gif':args=['"result.gif"'];break;
  }
  return `import { Image } from @image\nimg = Image::open(${name})\nresult = ${receiver}.${method}(${args.map(f).join(', ')})`;
 }
 function refreshParams(){options.replaceChildren();const [name,, ,keys=[]]=def();let width=current>0n?Number(exports.img_width(current)):320,height=current>0n?Number(exports.img_height(current)):240;
  for(const key of keys){const [en,br,type,min,max,step,initial,choices,values]=fields[key];const label=document.createElement('label'),caption=document.createElement('span');caption.textContent=t(en,br);label.append(caption);let control;
   if(type==='select'){control=document.createElement('select');choices.forEach((choice,i)=>{const option=document.createElement('option');option.value=values?.[i]??i;option.textContent=choice;control.append(option);});}
   else{control=document.createElement('input');control.type=type;if(type==='range'||type==='number'){control.min=min;control.max=max;control.step=step;}}
   control.name=key;control.value=key==='cropWidth'?Math.min(width,128):key==='cropHeight'?Math.min(height,128):key==='width'&&name!=='create'&&name!=='from_rgba'?Math.max(1,Math.round(width*.75)):key==='height'&&name!=='create'&&name!=='from_rgba'?Math.max(1,Math.round(height*.75)):initial;
   label.append(control);if(type==='range'){const output=document.createElement('output');output.textContent=control.value;control.addEventListener('input',()=>output.textContent=control.value);label.append(output);}control.addEventListener('input',()=>{code.innerHTML=highlight(snippet(name,params()),'mikasa');scheduleLive();});options.append(label);
  }code.innerHTML=highlight(snippet(name,params()),'mikasa');refreshAction();
 }
 function execute(definition=def(),p=params(),live=false){if(active)return;active=true;run.disabled=true;let mutation=0n;try{const [method,group,op]=definition;const modifying=['effect','layer','mutate','input'].includes(group);const base=live&&modifying&&draft?.method===method&&draft.index===cursor?draft.base:current;let a=0,b=0,c=0,d=0,amount=0,other=0n;
   for(const v of Object.values(p))if(typeof v==='number'&&!Number.isFinite(v))return;
   if(group==='input'){
    if(method==='open'||method==='decode'){upload.click();return;}
    if(method==='create'){record(exports.img_create(big(p.width),big(p.height),rgba(p.color)),method,live,base);}
    else {const count=p.width*p.height*4;if(count>16777216)throw Error(t('RGBA data exceeds limit','RGBA excede limite'));const raw=rawInput??new Uint8Array(count);if(raw.length!==count)throw Error(t('RGBA file length must equal width × height × 4','O tamanho do RGBA deve ser largura × altura × 4'));if(!rawInput){for(let i=0;i<count;i+=4)raw.set([255,(i/4)%256,120,255],i);}setInput(raw);record(exports.img_import_rgba(big(p.width),big(p.height)),method,live,base);}
   }else if(method==='valid'||method==='status'){setStatus(`${method}: ${method==='valid'?exports.img_status(current)===0n:exports.img_status(current)}`,`${method}: ${method==='valid'?exports.img_status(current)===0n:exports.img_status(current)}`);return;}
   else {if((modifying?base:current)<=0n)throw Error(t('Open or create an image first','Abra ou crie uma imagem primeiro'));
    if(group==='effect'||group==='layer'){
     if(group==='layer'){if(layer<=0n)defaultLayer();other=layer;a=p.x??0;b=p.y??0;amount=p.opacity??1;}
     switch(method){case 'resize':a=p.width;b=p.height;c=p.filter;break;case 'crop':a=p.x;b=p.y;c=p.cropWidth;d=p.cropHeight;break;case 'contain':case 'contain_with':a=p.width;b=p.height;c=p.filter??4;d=p.color?rgba(p.color):0;break;case 'cover':case 'cover_with':a=p.width;b=p.height;c=p.filter??4;break;case 'rotate':case 'rotate_with':amount=p.angle;a=p.rotationFilter??1;b=p.color?rgba(p.color):0;break;case 'blur':a=p.radius;break;case 'gaussian':amount=p.sigma;break;case 'brightness':case 'contrast':amount=p.signedAmount;break;case 'opacity':amount=p.opacity;break;case 'threshold':a=p.level;break;case 'pixelate':a=p.block;break;case 'sharpen':amount=p.sharpness;break;case 'tint':a=rgba(p.color);amount=p.opacity;break;}
     const lane=v=>typeof v==='bigint'?v:big(v);record(exports.img_apply(base,big(op[0]),other,lane(a),lane(b),lane(c),lane(d),amount),method,live,base);
    }else if(group==='inspect'){
     if(method==='get_pixel'){const pixel=error(exports.img_pixel(current,big(p.x),big(p.y)));setStatus(`RGBA: ${pixel.toString(16).padStart(8,'0')}`,`RGBA: ${pixel.toString(16).padStart(8,'0')}`);return;}
     if(method==='close'){record(0n,method,false,current);}
     else {const value=exports[method==='byte_length'?'img_length':`img_${method}`](current);setStatus(`${method}: ${value}`,`${method}: ${value}`);return;}
    }else if(group==='mutate'){
     mutation=error(exports.img_apply(base,0n,0n,0n,0n,0n,0n,0));
     if(method==='set_pixel')error(exports.img_set_pixel(mutation,big(p.x),big(p.y),rgba(p.color)));
     else if(method==='fill')error(exports.img_fill(mutation,rgba(p.color)));
     else{setInput(bytesFromHex(p.hex));error(exports.img_write_rgba(mutation,p.offset));}record(mutation,method,live,base);mutation=0n;
    }else if(group==='binary'){const read=error(exports.img_read_rgba(current,p.offset,p.length));const data=copyOut();save(data,'mikasa-image.rgba','application/octet-stream');setStatus(`${read} bytes read from RGBA`,`${read} bytes lidos de RGBA`);return;}
    else if(group==='export'){encode(({save_png:0,save_jpeg:p.quality,save_bmp:101,save_webp:102,save_gif:103})[method]??p.format);}
   }setStatus(`${method} completed in native WebAssembly`,`${method} executado em WebAssembly nativo`);
  }catch(e){if(mutation>0n)release(mutation);setStatus(String(e.message),String(e.message),true);}finally{active=false;refreshAction();}}
 try {
  const response=await fetch(wasmUrl);if(!response.ok)throw Error('WASM unavailable');
  const instance=await WebAssembly.instantiate(await response.arrayBuffer());exports=instance.instance.exports;
  for(const [group,names] of Object.entries(groups)){const opt=document.createElement('optgroup');opt.label=t(...names);for(const [name,g] of methods.filter(m=>m[1]===group)){const child=document.createElement('option');child.value=name;child.textContent=name;opt.append(child);}select.append(opt);}
  select.value='copy';syncPicker=mountPicker(root,select,t);
  const sample=await fetch(sampleUrl);if(!sample.ok)throw Error('Sample unavailable');freshImage(new Uint8Array(await sample.arrayBuffer()),'dove.webp');
  select.addEventListener('change',()=>{flushPending();draft=null;refreshParams();scheduleLive();});run.addEventListener('click',()=>{flushPending();execute();});
  undo.addEventListener('click',()=>navigateHistory(-1));redo.addEventListener('click',()=>navigateHistory(1));
  root.addEventListener('keydown',e=>{if(!(e.ctrlKey||e.metaKey)||e.altKey||e.target.matches('input:not([type=range]),textarea,[contenteditable]'))return;const key=e.key.toLowerCase();if(key==='z'||key==='y'){e.preventDefault();navigateHistory(key==='y'||e.shiftKey?1:-1);}});
  upload.addEventListener('change',async()=>{const f=upload.files[0];if(!f)return;try{if(f.size>16777216)throw Error(t('File is too large','Arquivo muito grande'));freshImage(new Uint8Array(await f.arrayBuffer()),f.name);}catch(e){setStatus(e.message,e.message,true);}upload.value='';});
  layerUpload.addEventListener('change',async()=>{const f=layerUpload.files[0];if(!f)return;try{if(f.size>16777216)throw Error(t('File is too large','Arquivo muito grande'));setInput(new Uint8Array(await f.arrayBuffer()));const next=error(exports.img_decode());if(layer>0n)exports.img_close(layer);layer=next;setStatus('Layer loaded','Camada carregada');if(def()[1]==='layer')scheduleLive();}catch(e){setStatus(e.message,e.message,true);}layerUpload.value='';});
  find('raw')?.addEventListener('change',async event=>{const f=event.target.files[0];if(!f)return;if(f.size>16777216){setStatus('File is too large','Arquivo muito grande',true);return;}rawInput=new Uint8Array(await f.arrayBuffer());setStatus('Raw RGBA loaded for from_rgba','RGBA bruto carregado para from_rgba');if(def()[0]==='from_rgba')scheduleLive();});
  reset.addEventListener('click',()=>{try{restoreOriginal();}catch(e){setStatus(e.message,e.message,true);}});
  download.addEventListener('click',()=>{try{flushPending();encode(0);}catch(e){setStatus(e.message,e.message,true);}});
  root.dataset.ready='true';refreshHistory();refreshAction();
 } catch(e) {setStatus(t('Image engine could not start: ','Não foi possível iniciar o motor de imagem: ')+e.message,t('Image engine could not start: ','Não foi possível iniciar o motor de imagem: ')+e.message,true);}
}

if(typeof document!=='undefined'){for(const root of document.querySelectorAll('[data-image-playground]'))mountImagePlayground(root);}
