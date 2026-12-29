import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';

export async function renderAsmPlayground(stage){
  for(const pt of [false,true]){
    const path=join(stage,'docs',...(pt?['pt-br']:[]),'lib-asm','index.html');
    let html;
    try{html=await readFile(path,'utf8')}catch(e){if(e.code==='ENOENT')continue;throw e}
    const t=(en,br)=>pt?br:en;
    const markup=`<section class="uikit-playground asm-lab" id="asm-playground" data-asm="${pt?'pt':'en'}" aria-labelledby="asm-heading">
      <div class="uikit-toolbar">
        <h2 id="asm-heading">${t('Live @asm playground','Playground @asm ao vivo')}</h2>
        <select id="asm-preset" aria-label="${t('Example','Exemplo')}"></select>
        <button type="button" data-reset>${t('Reset','Restaurar')}</button>
      </div>
      <p data-hint></p>
      <div class="uikit-grid">
        <div class="uikit-editor">
          <label for="asm-source" class="uikit-column-title"><b data-target></b><span data-signature></span></label>
          <div class="uikit-code"><div data-uikit-highlight aria-hidden="true"></div><textarea id="asm-source" spellcheck="false" autocapitalize="off" autocomplete="off"></textarea></div>
          <div data-inputs></div>
        </div>
        <figure class="uikit-output">
          <figcaption class="uikit-column-title">${t('Binary output','Saída binária')}<span data-count></span></figcaption>
          <div class="asm-readout">
            <div data-result></div>
            <div class="asm-bytes" tabindex="0" aria-label="${t('Hexadecimal bytes','Bytes em hexadecimal')}"></div>
          </div>
          <div class="asm-actions"><div class="uikit-status" data-status role="status"></div><button type="button" data-download disabled>${t('Download','Baixar')}</button></div>
        </figure>
      </div>
      <details class="uikit-help"><summary>${t('How does it work?','Como funciona?')}</summary>
        <p>${t('The Mikasa assembler runs locally as WebAssembly. Edit the source to rebuild. x86-64, ARM and RISC-V output is raw machine code for inspection only. A WebAssembly example runs in a dedicated worker with a time limit and no host imports.','O montador escrito em Mikasa roda localmente como WebAssembly. Edite o código para remontar. O navegador só exibe os bytes x86-64, ARM e RISC-V. Os exemplos WebAssembly rodam em um worker com limite de tempo e sem importações do host.')}</p>
        <p>${t('Choose a template for the signature and number of local variables. Download the current .bin or .wasm. Preview shows the first 4 KiB. The download contains the full binary.','Escolha um exemplo para definir a assinatura e a quantidade de variáveis locais. Baixe o arquivo .bin ou .wasm gerado. A prévia mostra os primeiros 4 KiB. O download contém o binário completo.')}</p>
        <p>${t("WAT accepts core modules and components. Components are validated and their public imports and exports counted without instantiation. To preview, export a scalar run() without arguments, imports, a start section or tables. Declare at most one private memory with an explicit maximum of 16 pages. Other valid modules can still be downloaded.","O WAT aceita módulos e componentes. O playground valida componentes e conta as importações e exportações públicas sem instanciá-los. Para ver o resultado, exporte run() com retorno escalar, sem parâmetros, importações, seção start ou tabelas. Declare no máximo uma memória privada com limite explícito de até 16 páginas. Outros módulos válidos continuam disponíveis para download.")}</p>
      </details>
    </section>`;
    if(!/<h1\b/.test(html))throw Error('Missing @asm heading');
    html=html.replace(/<h1\b[^>]*>[\s\S]*?<\/h1>/,h=>h+markup).replace('</head>',
      '<link rel="stylesheet" href="/mikasa/assets/uikit-playground.css"><link rel="stylesheet" href="/mikasa/assets/asm-playground.css"><script type="module" src="/mikasa/assets/asm-playground.js"></script></head>');
    await writeFile(path,html);
  }
}
