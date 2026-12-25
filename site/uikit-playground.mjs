import {readFile,writeFile,access} from 'node:fs/promises';
import {join} from 'node:path';

export async function renderUIKitPlayground(stage){
  for(const pt of [false,true]){
    const page=join(stage,'docs',...(pt?['pt-br']:[]),'native-uikit','index.html');
    let html;try{html=await readFile(page,'utf8')}catch(error){if(error.code==='ENOENT')continue;throw error}
    const t=(en,br)=>pt?br:en;
    for(const asset of ['uikit-playground.js','uikit-playground-compiler.js','uikit-playground.css','mocida/mui_web.wasm'])await access(join(stage,'assets',asset));
    const heading=/<h1\b[^>]*>[\s\S]*?<\/h1>/;
    if(!heading.test(html))throw Error('UIKit reference heading missing '+page);
    const markup=`<section class="uikit-playground" id="uikit-playground" data-uikit-playground data-language="${pt?'pt':'en'}" aria-labelledby="uikit-playground-title">
      <h2 id="uikit-playground-title">${t('Live @uikit playground','Playground @uikit ao vivo')}</h2>
      <p>${t('Edit the Mikasa builder source and see a simple screen update automatically. The safe, literal-only subset is translated into MUI; the existing Mocida WebAssembly runtime computes the layout and handles interactive controls.','Edite o código do construtor Mikasa e veja a tela simples atualizar automaticamente. O subconjunto seguro de literais vira MUI; o runtime Mocida WebAssembly existente calcula o layout e executa os controles interativos.')}</p>
      <div class="uikit-toolbar"><label for="uikit-preset">${t('Example','Exemplo')}<select id="uikit-preset" data-uikit-preset></select></label><button type="button" data-uikit-reset>${t('Reset example','Restaurar exemplo')}</button></div>
      <div class="uikit-grid">
        <div class="uikit-editor"><label class="uikit-column-title" for="uikit-editor">${t('Mikasa source','Código Mikasa')}<span>${t('Auto preview','Prévia automática')}</span></label><textarea id="uikit-editor" data-uikit-editor spellcheck="false" autocapitalize="off" autocomplete="off" maxlength="16384" aria-describedby="uikit-key-help"></textarea><p id="uikit-key-help" class="uikit-help">${t('Tab inserts spaces; Shift+Tab or Escape leaves the editor.','Tab insere espaços; Shift+Tab ou Escape sai do editor.')}</p></div>
        <figure class="uikit-output"><figcaption class="uikit-column-title">${t('Live preview','Prévia em tempo real')}<span>WebAssembly</span></figcaption><div class="uikit-viewport" data-uikit-viewport><div class="uikit-surface" data-uikit-surface></div></div><p class="uikit-status" data-uikit-status role="status" aria-live="polite">${t('Preparing preview…','Preparando prévia…')}</p><p class="uikit-event" data-uikit-event aria-live="polite">${t('No event received.','Nenhum evento recebido.')}</p></figure>
      </div>
      <details class="uikit-help"><summary>${t('Supported simple web subset','Subconjunto web simples suportado')}</summary><p>${t('One Window and straight-line calls with literal strings, numbers and booleans. Supported: text, button/buttonEvent, input/textArea, checkbox, toggle, counter, slider/sliderEvent, progress, rectangle, spacer/divider, flexible spacers, stretch dividers, vertical/horizontal stacks, ZStack layer alignment and simple widget JSON. Use explicit widths for leaves inside horizontal rows and layers. The browser uses a vertical stretch root.','Uma Window e chamadas diretas com strings, números e booleanos literais. Suporte: text, button/buttonEvent, input/textArea, checkbox, toggle, counter, slider/sliderEvent, progress, rectangle, spacer/divider, espaçadores flexíveis, divisores adaptáveis, stacks verticais/horizontais, alinhamento de camadas ZStack e widget JSON simples. Use width explícito nas folhas dentro de linhas horizontais e camadas. O navegador usa uma raiz vertical stretch.')}</p><p>${t('Not a browser VM or the full hosted AOT engine. No arbitrary Mikasa logic, individual leaf anchors, native host handles, files, network, media, WebView, Scene3D, callbacks or foreign code. Advanced renderer properties are rejected. The browser preserves a valid preview when an edit is invalid. Event IDs and values shown here come from actual WASM signal changes. Source edits and form values stay in the browser.','Não é uma VM de navegador nem o motor AOT hospedado completo. Não executa lógica Mikasa arbitrária, anchors individuais de folhas, handles nativos, arquivos, rede, mídia, WebView, Scene3D, callbacks ou código estrangeiro. Propriedades avançadas são rejeitadas. Se a edição for inválida, o navegador preserva a última prévia válida. IDs e valores de eventos vêm das mudanças reais de sinais WASM. Código editado e valores do formulário ficam no navegador.')}</p></details>
      <noscript><p>${t('Enable JavaScript to run the local WebAssembly preview. The documentation remains available below.','Habilite JavaScript para usar a prévia WebAssembly local. A documentação permanece disponível abaixo.')}</p></noscript>
    </section>`;
    html=html.replace(heading,h=>h+markup).replace('</head>','<link rel="stylesheet" href="/mikasa/assets/uikit-playground.css">\n<script type="module" src="/mikasa/assets/uikit-playground.js"></script>\n</head>');
    await writeFile(page,html);
  }
}
