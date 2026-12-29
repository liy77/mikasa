import {readFile,writeFile,access} from 'node:fs/promises';
import {join} from 'node:path';

export async function renderUIKitPlayground(stage){
  for(const pt of [false,true]){
    const page=join(stage,'docs',...(pt?['pt-br']:[]),'native-uikit','index.html');
    let html;try{html=await readFile(page,'utf8')}catch(error){if(error.code==='ENOENT')continue;throw error}
    const t=(en,br)=>pt?br:en;
    for(const asset of ['uikit-playground.js','uikit-playground-compiler.js','uikit-playground-client.js','uikit-playground-worker.js','uikit-playground-runtime.js','uikit-playground-highlight.js','uikit-playground.css','mocida/mui_web.wasm'])await access(join(stage,'assets',asset));
    const heading=/<h1\b[^>]*>[\s\S]*?<\/h1>/;
    if(!heading.test(html))throw Error('UIKit reference heading missing '+page);
    const markup=`<section class="uikit-playground" id="uikit-playground" data-uikit-playground data-language="${pt?'pt':'en'}" aria-labelledby="uikit-playground-title">
      <div class="uikit-toolbar">
        <h2 id="uikit-playground-title">${t('Live @uikit playground','Playground @uikit ao vivo')}</h2>
        <select id="uikit-preset" aria-label="${t('Example','Exemplo')}" data-uikit-preset></select>
        <button type="button" data-uikit-reset>${t('Reset','Restaurar')}</button>
      </div>
      <p data-uikit-components></p>
      <div class="uikit-grid">
        <div class="uikit-editor"><label class="uikit-column-title" for="uikit-editor">${t('Mikasa source','Código Mikasa')}<span>${t('Auto preview','Prévia automática')}</span></label><div class="uikit-code"><div data-uikit-highlight aria-hidden="true"></div><textarea id="uikit-editor" data-uikit-editor spellcheck="false" autocapitalize="off" autocomplete="off" maxlength="16384" aria-describedby="uikit-key-help"></textarea></div><p id="uikit-key-help" class="uikit-help">${t('Tab indents. Shift+Tab or Escape leaves the editor.','Tab insere espaços. Shift+Tab ou Esc sai do editor.')}</p></div>
        <figure class="uikit-output"><figcaption class="uikit-column-title">${t('Live preview','Prévia em tempo real')}<span>WebAssembly</span></figcaption><div class="uikit-viewport" data-uikit-viewport><div class="uikit-surface" data-uikit-surface></div></div><p class="uikit-status" data-uikit-status role="status" aria-live="polite">${t('Preparing preview…','Preparando prévia…')}</p><p class="uikit-event" data-uikit-event aria-live="polite">${t('No event received.','Nenhum evento recebido.')}</p></figure>
      </div>
      <details class="uikit-help uikit-desktop"><summary>${t("Desktop components and examples","Componentes e exemplos para desktop")}</summary>
        <p>${t("Choose a snippet to insert before app.show() in a local window. Run it with a compatible Mocida host. Video requires your own local file.","Selecione um trecho para inserir antes de app.show() em uma janela local. Execute com um host Mocida compatível. Video exige um arquivo local seu.")}</p>
        <select data-uikit-desktop aria-label="${t('Desktop component','Componente desktop')}"></select>
        <div data-uikit-snippet tabindex="0"></div>
      </details>
      <details class="uikit-help"><summary>${t('How the preview works and its limits','Como funciona a prévia e quais são os limites')}</summary><p>${t("Edit the source or use a control. Mocida WebAssembly runs one Window with typed components, literal arguments and a vertical stretch root. Menu actions send events only. Selection indices start at zero. Image accepts the bundled mikasa-bird.png only.","Edite o código ou teste um controle. O Mocida WebAssembly executa uma Window com componentes tipados, argumentos literais e raiz vertical stretch. As ações do menu só enviam eventos. Os índices de seleção começam em zero. Image aceita apenas o arquivo mikasa-bird.png incluído no site.")}</p><p>${t("Use the desktop host for Glass, Dialog, Popup, Icon, Link, Video, WebView, DesktopGlass and Scene3D. See the JSON properties and integration sections below.","Use o host desktop para Glass, Dialog, Popup, Icon, Link, Video, WebView, DesktopGlass e Scene3D. Consulte as seções de propriedades JSON e integração nativa abaixo.")}</p><p>${t('Not a browser VM or the full hosted AOT engine. No arbitrary Mikasa logic, individual leaf anchors, native host handles, files, network, media, WebView, Scene3D, callbacks or foreign code. Advanced renderer properties are rejected. The browser preserves a valid preview when an edit is invalid. Event IDs and values shown here come from actual WASM signal changes. Source edits and form values stay in the browser.','Não é uma VM de navegador nem o motor AOT hospedado completo. Não executa lógica Mikasa arbitrária, anchors individuais de folhas, handles nativos, arquivos, rede, mídia, WebView, Scene3D, callbacks ou código estrangeiro. Propriedades avançadas são rejeitadas. Se a edição for inválida, o navegador preserva a última prévia válida. IDs e valores de eventos vêm das mudanças reais de sinais WASM. Código editado e valores do formulário ficam no navegador.')}</p>
      <p>${t('Isolated preview: one dedicated worker, up to 64 MiB of WASM linear memory, 15 seconds for startup, 2 seconds per event, 16 KiB source, bounded controls and event queue. A timed-out worker is terminated; the browser’s JS heap and OS CPU quota are not container limits.','Prévia isolada: um worker dedicado, até 64 MiB de memória linear WASM, 15 segundos para iniciar, 2 segundos por evento, 16 KiB de código, controles e fila limitados. Se exceder o tempo, o worker é encerrado; o heap JavaScript e a cota de CPU do sistema não são limites de contêiner.')}</p></details>
      <noscript><p>${t('Enable JavaScript to run the local WebAssembly preview. The documentation remains available below.','Habilite JavaScript para usar a prévia WebAssembly local. A documentação permanece disponível abaixo.')}</p></noscript>
    </section>`;
    html=html.replace(heading,h=>h+markup).replace('</head>','<link rel="stylesheet" href="/mikasa/assets/uikit-playground.css">\n<script type="module" src="/mikasa/assets/uikit-playground.js"></script>\n</head>');
    await writeFile(page,html);
  }
}
