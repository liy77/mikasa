import {access,copyFile,readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {lessonsFor} from './effect-lessons.mjs';

const icons={
 play:'<path d="m9 5 11 7-11 7V5Z" fill="currentColor"/>',
 copy:'<rect x="8" y="8" width="11" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M15 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" fill="none" stroke="currentColor" stroke-width="1.6"/>',
};
const icon=name=>'<svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">'+icons[name]+'</svg>';

export async function renderEffectPlayground(stage) {
  let prepared=false;
  for (const pt of [false,true]) {
    const path=join(stage,'docs',...(pt?['pt-br']:[]),'native-effect','index.html');
    const t=(en,br)=>pt?br:en;
    let html;
    try{html=await readFile(path,'utf8')}catch(error){if(error.code==='ENOENT')continue;throw error;}
    if(!prepared){
      await access(join(stage,'assets','effect-playground.wasm'));
      await copyFile(new URL('./highlight.mjs',import.meta.url),join(stage,'assets','effect-playground-highlight.js'));
      prepared=true;
    }
    // Inert, localized JSON keeps the explanations available offline and out of search indexing.
    const lessons=JSON.stringify(lessonsFor(pt)).replaceAll('<','\\u003c');
    const markup=`<section class="effect-playground" id="effect-playground" data-effect-playground data-language="${pt?'pt':'en'}" aria-labelledby="effect-playground-title">
  <header class="effect-playground-header">
    <div><h2 id="effect-playground-title">${t('Effect lab','Laboratório Effect')}</h2></div>
    <div class="effect-header-tools"><button type="button" data-effect-sound aria-pressed="true" aria-label="${t('Sound feedback','Feedback sonoro')}"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false"><path d="M3 9h4l5-4v14l-5-4H3zM16 9a4 4 0 0 1 0 6m3-9a8 8 0 0 1 0 12"/></svg><span>${t('Sound on','Som ligado')}</span></button></div>
  </header>
  <div class="effect-frame">
    <div id="effect-panel" class="effect-panel" role="group" aria-labelledby="effect-method">
      <div class="effect-controls">
        <div class="effect-hero">
          <div class="effect-actions"><button type="button" data-effect-run disabled>${icon('play')}<span>${t('Run example','Executar exemplo')}</span></button><button type="button" data-effect-cancel hidden disabled><span>${t('Cancel','Cancelar')}</span></button></div>
          <div><strong class="effect-method" id="effect-method" data-effect-method></strong>
            <p class="effect-description" data-effect-description></p>
          </div>
          <div class="effect-actions"><button type="button" data-effect-reset disabled>${t('Reset','Restaurar')}</button></div>
        </div>
        <div class="effect-fields" data-effect-fields></div>
      </div>
      <div class="effect-results">
        <div class="effect-code-header"><strong>${t('Mikasa example','Exemplo em Mikasa')}</strong><button type="button" data-effect-copy disabled>${icon('copy')}<span>${t('Copy','Copiar')}</span></button></div>
        <pre class="effect-code"><code data-lang="mikasa" data-effect-code>import { Effect } from @effect</code></pre>
        <div class="effect-output-header"><strong>${t('Result','Resultado')}</strong><span class="effect-run-status" role="status" aria-live="polite" data-effect-status>${t('Loading engine…','Carregando motor…')}</span></div>
        <div class="effect-output" data-effect-output aria-live="off"></div>
      </div>
    </div>
  </div>
  <script type="application/json" data-effect-lessons>${lessons}</script>
  <footer class="effect-credit">${t('Inspired by','Inspirado em')} <a href="https://effect.kitlangton.com/">Visual Effect</a> · Kit Langton</footer>
  <details class="effect-notes"><summary>${t('About the runtime','Sobre a execução')}</summary>
  <span class="effect-engine-badge"><span aria-hidden="true"></span> WebAssembly</span>
  <p class="effect-note" data-effect-note></p>
  <p class="bench-note">${t('Every example runs here. WebAssembly handles plans, policies and collections. The browser supplies Promises and timers. EffectRuntime runs the shared native core in WebAssembly. Copy any example as Mikasa source.','Todos os exemplos rodam aqui. O WebAssembly executa planos, políticas e coleções. O navegador fornece Promises e temporizadores. O EffectRuntime executa o núcleo nativo em WebAssembly. Copie qualquer exemplo em Mikasa.')}</p>
  </details>
  <noscript><p>${t('JavaScript is required for the interactive lab. The complete examples below remain readable.','O laboratório interativo exige JavaScript. Os exemplos completos abaixo continuam disponíveis.')}</p></noscript>
</section>`;
    const heading=/<h1\b[^>]*>[\s\S]*?<\/h1>/;
    if(!heading.test(html))throw Error('Effect guide heading missing '+path);
    html=html.replace(heading,header=>header+markup);
    html=html.replace('</head>','<link rel="stylesheet" href="/mikasa/assets/effect-playground.css"><script type="module" src="/mikasa/assets/effect-playground.js"></script>\n</head>');
    await writeFile(path,html);
  }
}
