import {highlight} from './image-playground-highlight.js';
// The editor is local to the browser. All pixels are transformed and encoded
// by the same Rust engine used by Mikasa @image, compiled to WebAssembly.
export const methods = [
 ['create','input',[],['width','height','color']],['open','input'],['decode','input'],['fromRgba','input',[],['width','height']],
 ['copy','effect',[0]],['resize','effect',[1],['width','height','filter']],['crop','effect',[2],['x','y','cropWidth','cropHeight']],
 ['contain','effect',[34],['width','height']],['containWith','effect',[34],['width','height','filter','color']],['cover','effect',[35],['width','height']],['coverWith','effect',[35],['width','height','filter']],
 ['flipHorizontal','effect',[10]],['flipVertical','effect',[11]],['rotate90','effect',[12]],['rotate180','effect',[13]],['rotate270','effect',[14]],['rotate','effect',[22],['angle']],['rotateWith','effect',[22],['angle','rotationFilter','color']],
 ['grayscale','effect',[15]],['invert','effect',[16]],['blur','effect',[20],['radius']],['gaussian','effect',[21],['sigma']],['brightness','effect',[26],['signedAmount']],['contrast','effect',[27],['signedAmount']],['opacity','effect',[28],['opacity']],['sepia','effect',[29]],['threshold','effect',[30],['level']],['pixelate','effect',[31],['block']],['sharpen','effect',[32],['sharpness']],['tint','effect',[33],['color','opacity']],
 ['composite','layer',[23],['x','y']],['compositeWith','layer',[23],['x','y','opacity']],['mask','layer',[24]],['maskAt','layer',[24],['x','y']],['maskAlpha','layer',[25]],['maskAlphaAt','layer',[25],['x','y']],
 ['getPixel','inspect',[],['x','y']],['setPixel','mutate',[],['x','y','color']],['fill','mutate',[],['color']],['width','inspect'],['height','inspect'],['byteLength','inspect'],['status','inspect'],['valid','inspect'],['readRgba','binary',[],['offset','length']],['writeRgba','mutate',[],['offset','hex']],['encode','export',[],['format']],['savePng','export'],['saveJpeg','export',[],['quality']],['saveBmp','export'],['saveWebp','export'],['saveGif','export'],['close','inspect']
];

const groups={input:['Input and construction','Entrada e criação'],effect:['Transformations and effects','Transformações e efeitos'],layer:['Layers and masks','Camadas e máscaras'],inspect:['Pixel and handle inspection','Inspeção de pixels e handles'],mutate:['In-place pixel edits','Edição direta de pixels'],binary:['RGBA bytes','Bytes RGBA'],export:['Real encoding and save','Codificação e download']};
const fields={
 width:['Width','Largura','number',1,2048,1,320],height:['Height','Altura','number',1,2048,1,240],cropWidth:['Crop width','Largura do recorte','number',1,2048,1,128],cropHeight:['Crop height','Altura do recorte','number',1,2048,1,128],x:['X','X','number',-4096,4096,1,0],y:['Y','Y','number',-4096,4096,1,0],
 color:['RGBA color (hex)','Cor RGBA (hex)','text',0,0,0,'ff647fff'],filter:['Resize filter','Filtro de escala','select',0,4,1,4,['Nearest','Triangle','Catmull-Rom','Gaussian','Lanczos3']],rotationFilter:['Rotation filter','Filtro de rotação','select',0,1,1,1,['Nearest','Bilinear']],angle:['Degrees','Graus','range',-180,180,1,25],radius:['Radius','Raio','range',0,64,1,5],sigma:['Sigma','Sigma','range',0,32,.1,3],signedAmount:['Amount','Intensidade','range',-1,1,.05,.25],opacity:['Opacity / blend','Opacidade / mistura','range',0,1,.05,.6],level:['Threshold','Limiar','range',0,255,1,128],block:['Pixel size','Tamanho do pixel','range',1,64,1,8],sharpness:['Sharpness','Nitidez','range',0,4,.1,1],offset:['Byte offset','Deslocamento em bytes','number',0,16777216,1,0],length:['Byte length','Quantidade de bytes','number',1,16777216,1,32],hex:['Bytes (hex)','Bytes (hex)','text',0,0,0,'ff 00 00 ff'],quality:['JPEG quality','Qualidade JPEG','range',1,100,1,90],format:['Output format','Formato de saída','select',0,0,1,0,['PNG','JPEG 90','BMP','WebP','GIF'],[0,90,101,102,103]]
};
const wasmUrl=new URL('./image-playground.wasm',import.meta.url);
const sampleUrl=new URL('./dove.webp',import.meta.url);
const types={0:['png','image/png'],101:['bmp','image/bmp'],102:['webp','image/webp'],103:['gif','image/gif']};

export async function mountImagePlayground(root) {
 const pt=root.dataset.language==='pt';
 const t=(en,br)=>pt?br:en;
 const find=name=>root.querySelector(`[data-image-${name}]`);
 const originalCanvas=find('original'), canvas=find('canvas'), select=find('method'), options=find('options'), status=find('status'), code=find('code'), details=find('details'), upload=find('upload'), layerUpload=find('layer'), run=find('run'), reset=find('reset'), download=find('download');
 let exports, original=0n, current=0n, layer=0n, filename='dove.webp', rawInput=null, active=false;
 const setStatus=(en,br,fail=false)=>{status.textContent=t(en,br);status.dataset.error=String(fail);};
 const error=(value)=>{if(value<0n)throw Error(t('Native image status ','Status nativo da imagem ')+String(value));return value;};
 const big=(x)=>BigInt(Math.trunc(x));
 const copyOut=()=>new Uint8Array(exports.memory.buffer,exports.img_output_ptr(),exports.img_output_len()).slice();
 const setInput=bytes=>{const ptr=exports.img_alloc(bytes.length);if(!ptr)throw Error(t('Invalid file size (16 MiB max)','Tamanho de arquivo inválido (máx. 16 MiB)'));new Uint8Array(exports.memory.buffer,ptr,bytes.length).set(bytes);};
 function draw(id,target){const w=Number(error(exports.img_width(id))),h=Number(error(exports.img_height(id)));error(exports.img_read_rgba(id,0,w*h*4));target.width=w;target.height=h;target.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(copyOut()),w,h),0,0);}
 function inspect(){if(current<=0n){details.textContent=t('No open image','Nenhuma imagem aberta');return;}details.textContent=`${exports.img_width(current)} × ${exports.img_height(current)} px · ${Number(exports.img_length(current)).toLocaleString(pt?'pt-BR':'en-US')} ${t('RGBA bytes','bytes RGBA')}`;}
 function replaceCurrent(next){error(next);if(current>0n&&current!==original&&current!==next)exports.img_close(current);current=next;draw(current,canvas);inspect();}
 function freshImage(bytes,name){setInput(bytes);const id=error(exports.img_decode());if(original>0n)exports.img_close(original);if(current>0n&&current!==original)exports.img_close(current);original=id;filename=name;current=error(exports.img_apply(original,0n,0n,0n,0n,0n,0n,0));draw(original,originalCanvas);draw(current,canvas);inspect();refreshParams();setStatus('Image loaded locally','Imagem carregada localmente');}
 function defaultLayer(){if(layer>0n)exports.img_close(layer);const w=128,h=128,raw=new Uint8Array(w*h*4);for(let y=0;y<h;y++)for(let x=0;x<w;x++){const i=(y*w+x)*4,d=Math.min(1,Math.hypot(x-w/2,y-h/2)/(w/2));raw.set([255,100+Math.round(120*x/w),120,Math.round(255*(1-d))],i);}setInput(raw);layer=error(exports.img_import_rgba(BigInt(w),BigInt(h)));}
 function save(bytes,name,type){const href=URL.createObjectURL(new Blob([bytes],{type}));const link=document.createElement('a');link.href=href;link.download=name;link.click();setTimeout(()=>URL.revokeObjectURL(href),1000);}
 function encode(format){error(exports.img_encode(current,big(format)));const [ext,mime]=types[format]??['jpg','image/jpeg'];save(copyOut(),`mikasa-image.${ext}`,mime);}
 const rgba=hex=>{if(!/^[0-9a-f]{8}$/i.test(hex))throw Error(t('RGBA must be eight hex digits','RGBA precisa ter oito dígitos hexadecimais'));return BigInt('0x'+hex);};
 const bytesFromHex=value=>{const clean=value.replace(/\s/g,'');if(!/^(?:[0-9a-f]{2})+$/i.test(clean))throw Error(t('Invalid hex bytes','Bytes hexadecimais inválidos'));return Uint8Array.from(clean.match(/../g),v=>parseInt(v,16));};
 const def=()=>methods.find(m=>m[0]===select.value)??methods[0];
 function params(){return Object.fromEntries([...options.querySelectorAll('input,select')].map(input=>[input.name,input.type==='text'?input.value:Number(input.value)]));}
 function snippet(method,p){const f=(v)=>String(v??0),c=(v)=>'0x'+v, name=JSON.stringify(filename);let args=[];let receiver='img';
  switch(method){case 'create':return `import { Image } from @image\nimg = Image::create(${p.width}, ${p.height}, ${c(p.color)})`;
   case 'open':return `import { Image } from @image\nimg = Image::open(${name})`;
   case 'decode':return `import { Image } from @image\nimg = Image::decode(data) // Buffer`;
   case 'fromRgba':return `import { Image } from @image\nimg = Image::fromRgba(${p.width}, ${p.height}, rgbaBytes) // Buffer`;
   case 'crop':args=[p.x,p.y,p.cropWidth,p.cropHeight];break;
   case 'resize':case 'coverWith':args=[p.width,p.height,p.filter];break;
   case 'contain':case 'cover':args=[p.width,p.height];break;
   case 'containWith':args=[p.width,p.height,p.filter,c(p.color)];break;
   case 'rotateWith':args=[p.angle,p.rotationFilter,c(p.color)];break;
   case 'rotate':args=[p.angle];break;
   case 'blur':args=[p.radius];break;case 'gaussian':args=[p.sigma];break;
   case 'brightness':case 'contrast':args=[p.signedAmount];break;case 'opacity':args=[p.opacity];break;
   case 'threshold':args=[p.level];break;case 'pixelate':args=[p.block];break;case 'sharpen':args=[p.sharpness];break;case 'tint':args=[c(p.color),p.opacity];break;
   case 'composite':case 'maskAt':case 'maskAlphaAt':args=['layer',p.x,p.y];break;case 'compositeWith':args=['layer',p.x,p.y,p.opacity];break;case 'mask':case 'maskAlpha':args=['layer'];break;
   case 'getPixel':args=[p.x,p.y];break;case 'setPixel':args=[p.x,p.y,c(p.color)];break;case 'fill':args=[c(p.color)];break;
   case 'readRgba':args=['output',p.offset];break;case 'writeRgba':args=['input',p.offset];break;case 'encode':args=['output',p.format];break;
   case 'saveJpeg':args=['"result.jpg"',p.quality];break;case 'savePng':args=['"result.png"'];break;case 'saveBmp':args=['"result.bmp"'];break;case 'saveWebp':args=['"result.webp"'];break;case 'saveGif':args=['"result.gif"'];break;
  }
  return `import { Image } from @image\nimg = Image::open(${name})\nresult = ${receiver}.${method}(${args.map(f).join(', ')})`;
 }
 function refreshParams(){options.replaceChildren();const [name,, ,keys=[]]=def();let width=current>0n?Number(exports.img_width(current)):320,height=current>0n?Number(exports.img_height(current)):240;
  for(const key of keys){const [en,br,type,min,max,step,initial,choices,values]=fields[key];const label=document.createElement('label'),caption=document.createElement('span');caption.textContent=t(en,br);label.append(caption);let control;
   if(type==='select'){control=document.createElement('select');choices.forEach((choice,i)=>{const option=document.createElement('option');option.value=values?.[i]??i;option.textContent=choice;control.append(option);});}
   else{control=document.createElement('input');control.type=type;if(type==='range'||type==='number'){control.min=min;control.max=max;control.step=step;}}
   control.name=key;control.value=key==='cropWidth'?Math.min(width,128):key==='cropHeight'?Math.min(height,128):key==='width'&&name!=='create'&&name!=='fromRgba'?Math.max(1,Math.round(width*.75)):key==='height'&&name!=='create'&&name!=='fromRgba'?Math.max(1,Math.round(height*.75)):initial;
   label.append(control);if(type==='range'){const output=document.createElement('output');output.textContent=control.value;control.addEventListener('input',()=>output.textContent=control.value);label.append(output);}control.addEventListener('input',()=>{code.innerHTML=highlight(snippet(name,params()),'mikasa');});options.append(label);
  }code.innerHTML=highlight(snippet(name,params()),'mikasa');
 }
 async function execute(){if(active)return;active=true;run.disabled=true;await new Promise(requestAnimationFrame);try{const [method,group,op]=def(),p=params();let a=0,b=0,c=0,d=0,amount=0,other=0n;
   if(group==='input'){
    if(method==='open'||method==='decode'){upload.click();return;}
    if(method==='create'){replaceCurrent(exports.img_create(big(p.width),big(p.height),rgba(p.color)));}
    else {const count=p.width*p.height*4;if(count>16777216)throw Error(t('RGBA data exceeds limit','RGBA excede limite'));const raw=rawInput??new Uint8Array(count);if(raw.length!==count)throw Error(t('RGBA file length must equal width × height × 4','O tamanho do RGBA deve ser largura × altura × 4'));if(!rawInput){for(let i=0;i<count;i+=4)raw.set([255,(i/4)%256,120,255],i);}setInput(raw);replaceCurrent(exports.img_import_rgba(big(p.width),big(p.height)));}
   }else if(method==='valid'||method==='status'){setStatus(`${method}: ${method==='valid'?exports.img_status(current)===0n:exports.img_status(current)}`,`${method}: ${method==='valid'?exports.img_status(current)===0n:exports.img_status(current)}`);return;}
   else {if(current<=0n)throw Error(t('Open or create an image first','Abra ou crie uma imagem primeiro'));
    if(group==='effect'||group==='layer'){
     if(group==='layer'){if(layer<=0n)defaultLayer();other=layer;a=p.x??0;b=p.y??0;amount=p.opacity??1;}
     switch(method){case 'resize':a=p.width;b=p.height;c=p.filter;break;case 'crop':a=p.x;b=p.y;c=p.cropWidth;d=p.cropHeight;break;case 'contain':case 'containWith':a=p.width;b=p.height;c=p.filter??4;d=p.color?rgba(p.color):0;break;case 'cover':case 'coverWith':a=p.width;b=p.height;c=p.filter??4;break;case 'rotate':case 'rotateWith':amount=p.angle;a=p.rotationFilter??1;b=p.color?rgba(p.color):0;break;case 'blur':a=p.radius;break;case 'gaussian':amount=p.sigma;break;case 'brightness':case 'contrast':amount=p.signedAmount;break;case 'opacity':amount=p.opacity;break;case 'threshold':a=p.level;break;case 'pixelate':a=p.block;break;case 'sharpen':amount=p.sharpness;break;case 'tint':a=rgba(p.color);amount=p.opacity;break;}
     const lane=v=>typeof v==='bigint'?v:big(v);replaceCurrent(exports.img_apply(current,big(op[0]),other,lane(a),lane(b),lane(c),lane(d),amount));
    }else if(group==='inspect'){
     if(method==='getPixel'){const pixel=error(exports.img_pixel(current,big(p.x),big(p.y)));setStatus(`RGBA: ${pixel.toString(16).padStart(8,'0')}`,`RGBA: ${pixel.toString(16).padStart(8,'0')}`);return;}
     if(method==='close'){exports.img_close(current);current=0n;canvas.width=1;canvas.height=1;inspect();}
     else {const value=exports[method==='byteLength'?'img_length':`img_${method}`](current);setStatus(`${method}: ${value}`,`${method}: ${value}`);return;}
    }else if(group==='mutate'){
     if(method==='setPixel')error(exports.img_set_pixel(current,big(p.x),big(p.y),rgba(p.color)));
     else if(method==='fill')error(exports.img_fill(current,rgba(p.color)));
     else{setInput(bytesFromHex(p.hex));error(exports.img_write_rgba(current,p.offset));}draw(current,canvas);inspect();
    }else if(group==='binary'){const read=error(exports.img_read_rgba(current,p.offset,p.length));const data=copyOut();save(data,'mikasa-image.rgba','application/octet-stream');setStatus(`${read} bytes read from RGBA`,`${read} bytes lidos de RGBA`);return;}
    else if(group==='export'){encode(({savePng:0,saveJpeg:p.quality,saveBmp:101,saveWebp:102,saveGif:103})[method]??p.format);}
   }setStatus(`${method} completed in native WebAssembly`,`${method} executado em WebAssembly nativo`);
  }catch(e){setStatus(String(e.message),String(e.message),true);}finally{active=false;run.disabled=false;}}
 try {
  const response=await fetch(wasmUrl);if(!response.ok)throw Error('WASM unavailable');
  const instance=await WebAssembly.instantiate(await response.arrayBuffer());exports=instance.instance.exports;
  for(const [group,names] of Object.entries(groups)){const opt=document.createElement('optgroup');opt.label=t(...names);for(const [name,g] of methods.filter(m=>m[1]===group)){const child=document.createElement('option');child.value=name;child.textContent=name;opt.append(child);}select.append(opt);}
  select.value='grayscale';
  const sample=await fetch(sampleUrl);if(!sample.ok)throw Error('Sample unavailable');freshImage(new Uint8Array(await sample.arrayBuffer()),'dove.webp');
  select.addEventListener('change',refreshParams);run.addEventListener('click',execute);
  upload.addEventListener('change',async()=>{const f=upload.files[0];if(!f)return;try{if(f.size>16777216)throw Error(t('File is too large','Arquivo muito grande'));freshImage(new Uint8Array(await f.arrayBuffer()),f.name);}catch(e){setStatus(e.message,e.message,true);}upload.value='';});
  layerUpload.addEventListener('change',async()=>{const f=layerUpload.files[0];if(!f)return;try{if(f.size>16777216)throw Error(t('File is too large','Arquivo muito grande'));setInput(new Uint8Array(await f.arrayBuffer()));const next=error(exports.img_decode());if(layer>0n)exports.img_close(layer);layer=next;setStatus('Layer loaded','Camada carregada');}catch(e){setStatus(e.message,e.message,true);}layerUpload.value='';});
  find('raw')?.addEventListener('change',async event=>{const f=event.target.files[0];if(!f)return;if(f.size>16777216){setStatus('File is too large','Arquivo muito grande',true);return;}rawInput=new Uint8Array(await f.arrayBuffer());setStatus('Raw RGBA loaded for fromRgba','RGBA bruto carregado para fromRgba');});
  reset.addEventListener('click',()=>{try{replaceCurrent(exports.img_apply(original,0n,0n,0n,0n,0n,0n,0));refreshParams();setStatus('Original restored','Original restaurada');}catch(e){setStatus(e.message,e.message,true);}});
  download.addEventListener('click',()=>{try{encode(0);}catch(e){setStatus(e.message,e.message,true);}});
  root.dataset.ready='true';run.disabled=false;reset.disabled=false;download.disabled=false;
 } catch(e) {setStatus(t('Image engine could not start: ','Não foi possível iniciar o motor de imagem: ')+e.message,t('Image engine could not start: ','Não foi possível iniciar o motor de imagem: ')+e.message,true);}
}

if(typeof document!=='undefined'){for(const root of document.querySelectorAll('[data-image-playground]'))mountImagePlayground(root);}
