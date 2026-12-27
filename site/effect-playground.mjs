import {access,copyFile,readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const icons={
 outcome:'<path d="M4 12h5l3-7 4 14 3-7h1" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',
 cleanup:'<path d="M12 3 4 7v5c0 5 3 8 8 10 5-2 8-5 8-10V7l-8-4Z M8.5 12l2.5 2.5 5-5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>',
 retry:'<path d="M20 8a8 8 0 1 0 .2 8M20 3v5h-5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',
 deadline:'<circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M12 7v5l3 2" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>',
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
    const tabs=[
      ['outcome',t('Outcomes','Resultados')],
      ['cleanup',t('Cleanup','Liberação')],
      ['retry',t('Retry policy','Retentativas')],
      ['deadline',t('Deadline','Prazo')],
    ];
    const markup=`<section class="effect-playground" id="effect-playground" data-effect-playground data-language="${pt?'pt':'en'}" aria-labelledby="effect-playground-title">
  <header class="effect-playground-header">
    <div><h2 id="effect-playground-title">${t('Effect lab','Laboratório Effect')}</h2></div>
    <div class="effect-header-tools"><button type="button" data-effect-sound aria-pressed="true" aria-label="${t('Sound feedback','Feedback sonoro')}"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false"><path d="M3 9h4l5-4v14l-5-4H3zM16 9a4 4 0 0 1 0 6m3-9a8 8 0 0 1 0 12"/></svg><span>${t('Sound on','Som ligado')}</span></button><span class="effect-engine-badge"><span aria-hidden="true"></span> WebAssembly</span></div>
  </header>
  <div class="effect-frame">
    <div class="effect-tabs" role="tablist" aria-label="${t('Effect examples','Exemplos de Effect')}">
      ${tabs.map(([key,label],i)=>`<button type="button" role="tab" id="effect-tab-${key}" aria-controls="effect-panel" aria-selected="${i===0}" tabindex="${i===0?'0':'-1'}" data-effect-tab="${key}">${icon(key)}<span>${label}</span></button>`).join('')}
    </div>
    <div id="effect-panel" role="tabpanel" aria-labelledby="effect-tab-outcome" class="effect-panel">
      <div class="effect-controls">
        <div class="effect-shortcuts" role="group" aria-label="${t('Quick examples','Exemplos rápidos')}" data-effect-shortcuts></div>
        <div class="effect-hero">
          <div class="effect-actions"><button type="button" data-effect-run disabled>${icon('play')}<span>${t('Run example','Executar exemplo')}</span></button><button type="button" data-effect-cancel hidden disabled><span>${t('Cancel','Cancelar')}</span></button></div>
          <div><strong class="effect-method" data-effect-method></strong>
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
  <footer class="effect-credit">${t('Inspired by','Inspirado em')} <a href="https://effect.kitlangton.com/">Visual Effect</a> · Kit Langton</footer>
  <details class="effect-notes"><summary>${t('About this example and its runtime','Sobre o exemplo e a execução')}</summary>
  <p class="effect-note" data-effect-note></p>
  <p class="bench-note">${t('Pure examples run through the shared WebAssembly Effect implementation. Live browser timers and Promises produce real host events and use the same WASM terminal constructors. Native-only examples are explicitly labeled; OS task workers are not emulated.','Exemplos puros executam com a implementação compartilhada de Effect em WebAssembly. Temporizadores e Promises reais do navegador produzem eventos do host e utilizam os mesmos construtores finais WASM. Exemplos exclusivos do nativo são identificados; workers do SO não são emulados.')}</p>
  <p class="bench-note">${t('The new retry_within, RetryPolicy::fixed and RetryPolicy::immediate examples run locally with native Mikasa; this browser WASM build does not execute these new methods.','Os novos exemplos retry_within, RetryPolicy::fixed e RetryPolicy::immediate são executados localmente com o Mikasa nativo; esta versão WASM do navegador não executa esses métodos novos.')}</p>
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
