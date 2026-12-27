import {readFile,writeFile,access,copyFile} from 'node:fs/promises';
import {join} from 'node:path';

export async function renderImagePlayground(stage) {
 for(const pt of [false,true]){
  const path=join(stage,'docs',...(pt?['pt-br']:[]),'native-image','index.html');
  let html;try{html=await readFile(path,'utf8');}catch(error){if(error.code==='ENOENT')continue;throw error;}
  const t=(en,br)=>pt?br:en;
  await access(join(stage,'assets','image-playground.wasm'));
  // Reuse the escaping and syntax lexer from the static examples in the live
  // snippet; the build emits a browser-safe copy, not a second lexer.
  await copyFile(new URL('./highlight.mjs',import.meta.url),join(stage,'assets','image-playground-highlight.js'));
  const markup=`<section class="image-playground" id="image-playground" data-image-playground data-language="${pt?'pt':'en'}" aria-labelledby="image-playground-title">
    <h2 id="image-playground-title">${t('Interactive image playground','Playground de imagem interativo')}</h2>
    <p>${t('The raster effects and codecs available below run through the real @image WebAssembly engine. Your files stay in this browser. Image.open_fit reads a local path in the native SDK. Advanced typed codecs, Bitmap, SVG, metadata inspection, and gamma, levels, channel and equalize_rgb are available in the native SDK examples, not this playground.','Os efeitos e codecs raster disponíveis abaixo usam o motor real de @image em WebAssembly. Seus arquivos ficam no próprio navegador. Image.open_fit lê um caminho local no SDK nativo. Codecs tipados avançados, Bitmap, SVG, inspeção de metadados e gamma, levels, channel e equalize_rgb estão nos exemplos do SDK nativo, não neste playground.')}</p>
    <div class="image-playground-frame">
      <div class="image-playground-toolbar">
        <label class="image-upload-button">${t('Open / decode image','Abrir / decodificar imagem')}<input data-image-upload type="file" accept="image/png,image/jpeg,image/bmp,image/gif,image/webp" aria-label="${t('Open an image','Abrir uma imagem')}"></label>
        <button type="button" data-image-undo disabled title="${t('Undo (Ctrl+Z)','Desfazer (Ctrl+Z)')}"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m9 14-5-5 5-5M4 9h10a6 6 0 0 1 0 12h-2"/></svg>${t('Undo','Desfazer')}</button>
        <button type="button" data-image-redo disabled title="${t('Redo (Ctrl+Shift+Z)','Refazer (Ctrl+Shift+Z)')}"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m15 14 5-5-5-5m5 5H10a6 6 0 0 0 0 12h2"/></svg>${t('Redo','Refazer')}</button>
        <button type="button" data-image-reset disabled><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 11a8 8 0 1 1 2 6M4 4v7h7"/></svg>${t('Restore original','Restaurar original')}</button>
        <button type="button" data-image-download disabled>${t('Download PNG','Baixar PNG')}</button>
      </div>
      <div class="image-playground-preview">
        <figure><figcaption>${t('Original','Original')}</figcaption><div class="image-preview-surface"><canvas data-image-original width="1" height="1" aria-label="${t('Original image','Imagem original')}"></canvas></div></figure>
        <figure><figcaption>${t('Result','Resultado')}</figcaption><div class="image-preview-surface"><canvas data-image-canvas width="1" height="1" aria-label="${t('Edited image','Imagem editada')}"></canvas></div></figure>
      </div>
      <p class="image-playground-details" data-image-details></p>
      <div class="image-playground-controls">
        <div class="image-playground-method"><span id="image-method-label">${t('Image method','Método de Image')}</span><div class="image-method-picker" data-image-picker><select data-image-method aria-labelledby="image-method-label"></select><button type="button" data-image-picker-button class="image-method-trigger" aria-labelledby="image-method-label image-method-value" aria-haspopup="listbox" aria-expanded="false" aria-controls="image-method-list" hidden><span data-image-picker-icon></span><span id="image-method-value" data-image-picker-value></span><svg viewBox="0 0 24 24" class="image-method-chevron" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg></button><div data-image-picker-list id="image-method-list" role="listbox" aria-labelledby="image-method-label" class="image-method-list" hidden></div></div></div>
        <div class="image-playground-options" data-image-options></div>
        <details class="image-extra-inputs"><summary>${t('Optional overlay, mask or raw RGBA input','Entrada opcional de camada, máscara ou RGBA bruto')}</summary>
          <label>${t('Overlay / mask image','Imagem de camada / máscara')}<input data-image-layer type="file" accept="image/png,image/jpeg,image/bmp,image/gif,image/webp"></label>
          <label>${t('Raw RGBA bytes for from_rgba','Bytes RGBA para from_rgba')}<input data-image-raw type="file" accept=".rgba,.raw,application/octet-stream"></label>
        </details>
        <div class="image-playground-actions"><span class="image-live-badge" data-image-live><span aria-hidden="true"></span>${t('Live preview','Prévia em tempo real')}</span><button class="image-playground-run" type="button" data-image-run disabled hidden>${t('Run method','Executar método')}</button><span class="image-history-count" data-image-history></span></div>
        <p class="image-playground-status" role="status" aria-live="polite" data-image-status>${t('Loading native image engine…','Carregando motor nativo de imagem…')}</p>
      </div>
      <div class="image-playground-code"><strong>${t('Corresponding Mikasa code','Código correspondente no Mikasa')}</strong><pre><code data-lang="mikasa" data-image-code>import { Image } from @image</code></pre></div>
    </div>
    <p class="bench-note">${t('Effects update automatically without stacking each slider movement; selecting another method keeps the current edit. Undo, redo and restore are local. File selection and downloads are explicit. JPEG and GIF retain their format limitations.','Os efeitos atualizam automaticamente sem acumular cada movimento do controle; escolher outro método mantém a edição atual. Desfazer, refazer e restaurar são locais. Abrir e baixar arquivos são ações explícitas. JPEG e GIF mantêm as limitações de seus formatos.')}</p>
  </section>`;
  const heading=/<h1\b[^>]*>[\s\S]*?<\/h1>/;
  if(!heading.test(html))throw Error('Image guide heading missing '+path);
  html=html.replace(heading,header=>header+markup);
  html=html.replace('</head>','<script type="module" src="/mikasa/assets/image-playground.js"></script>\n</head>');
  await writeFile(path,html);
 }
}
