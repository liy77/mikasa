"use strict";

// The text and every route work without JavaScript. Enable copy only when the
// browser offers the clipboard API, without adding a permission prompt on load.
if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
  const status = document.getElementById("copy-status");
  for (const button of document.querySelectorAll("[data-copy]")) {
    const source = document.getElementById(button.dataset.copy.slice(1));
    if (!source) continue;

    const label = button.textContent;
    let timer;
    button.hidden = false;
    button.addEventListener("click", async () => {
      let copied = false;
      try {
        await navigator.clipboard.writeText(source.textContent);
        copied = true;
      } catch {
        const selection = window.getSelection();
        if (selection) {
          const range = document.createRange();
          range.selectNodeContents(source);
          selection.removeAllRanges();
          selection.addRange(range);
        }
      }
      button.textContent = copied ? "Copied" : "Selected";
      if (status) {
        status.textContent = copied ? "Copied to clipboard." : "Text selected. Copy it using your keyboard.";
      }
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        button.textContent = label;
      }, 1800);
    });
  }
}

// Highlight the static contract steps or benchmark bars on first view.
// Skip the enhancement when observers are unavailable or motion is reduced.
if (typeof IntersectionObserver === "function" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: no-preference)").matches) {
  const targets = new Map();
  for (const section of document.querySelectorAll("[data-contract-flow], [data-benchmark-motion]")) {
    const target = section.hasAttribute("data-contract-flow") ? section.firstElementChild : section;
    if (target) targets.set(target, section);
  }

  if (targets.size) {
    const observer = new IntersectionObserver((entries) => {
      for (const { target, isIntersecting } of entries) {
        const section = targets.get(target);
        if (!isIntersecting || !section) continue;
        section.setAttribute("data-animated", "");
        targets.delete(target);
        observer.unobserve(target);
      }
    }, { threshold: 0.3 });

    for (const target of targets.keys()) observer.observe(target);
  }
}


// Progressive enhancement for the shared responsive guide shell. Desktop
// keeps the existing navigation; small screens use one native disclosure.
// Move the real links rather than duplicating IDs, translations or handlers.
function setupGuideNavigation() {
  const disclosure = document.querySelector('.guide-disclosure');
  const guideBody = disclosure?.querySelector('.guide-body');
  if (!guideBody) return;
  const globalNav = document.querySelector('.main-nav');
  const github = document.querySelector('.header-tools .github-link');
  const mobile = window.matchMedia('(max-width: 49rem)');
  const toc = document.querySelector('.page-toc');
  const extras = document.createElement('div');
  extras.className = 'guide-site-nav';
  guideBody.append(extras);
  const anchors = [globalNav,github].map(node => {
    if (!node) return null;
    const anchor = document.createComment('mobile navigation origin');
    node.before(anchor);
    return {node,anchor};
  }).filter(Boolean);
  const apply = () => {
    disclosure.open = !mobile.matches;
    disclosure.dataset.enhanced = '';
    if(toc) { toc.open = !mobile.matches; toc.dataset.enhanced = ''; }
    for(const {node,anchor} of anchors) {
      if(mobile.matches) extras.append(node);
      else anchor.after(node);
    }
    document.body.dataset.docsNav = mobile.matches?'mobile':'desktop';
  };
  apply();
  mobile.addEventListener('change',apply);
  disclosure.addEventListener('keydown',event=>{
    if(mobile.matches && event.key==='Escape' && disclosure.open &&
       !event.target.matches('input,textarea')) {
      disclosure.open=false;
      disclosure.querySelector('summary').focus();
    }
  });
  toc?.addEventListener('click',event=>{
    if(mobile.matches && event.target.closest('a[href^="#"]')) toc.open=false;
  });
}
setupGuideNavigation();

// Search is a semantic TextField in the compiled Guide.mui document. Its
// behavior must not wait for WebGPU, the optional WASM demo mount or a fetch.
// Resolve links at each interaction: the optional mount can replace anchors
// after this enhancement has initialized.
function setupGuideSearch() {
  const sidebar=document.querySelector('.docs-sidebar');
  const box=sidebar?.querySelector('.guide-search');
  const field=box?.querySelector('input');
  const guideNav=sidebar?.querySelector('.docs-guide-list');
  const disclosure=sidebar?.querySelector('.guide-disclosure');
  if(!field || !guideNav || !disclosure) return;
  const clear=box.querySelector('button');
  const portuguese=document.documentElement.lang.toLowerCase().startsWith('pt');
  const prompt=portuguese?'Buscar guias':'Search guides';
  field.placeholder=prompt;
  field.setAttribute('aria-label',prompt);
  field.setAttribute('aria-keyshortcuts','/');
  clear.setAttribute('aria-label',portuguese?'Limpar pesquisa':'Clear search');
  const empty=document.createElement('p');
  empty.setAttribute('role','status');
  empty.className='guide-empty';
  empty.hidden=true;
  guideNav.after(empty);
  const links=()=>[...guideNav.querySelectorAll('a')];
  const normalize=s=>s.normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase().trim();
  const filter=()=>{
    const q=normalize(field.value);
    sidebar.scrollTop=0;
    sidebar.querySelector('.guide-body').scrollTop=0;
    const list=links();
    list.forEach(a=>a.hidden=!normalize(a.textContent).includes(q));
    empty.hidden=list.some(a=>!a.hidden);
    empty.textContent=empty.hidden?'':(portuguese?'Nenhum guia encontrado.':'No matching guides.');
    sidebar.querySelectorAll('.docs-group').forEach(label=>label.hidden=!!q);
  };
  const reset=()=>{field.value='';filter()};
  clear.addEventListener('click',()=>{reset();field.focus()});
  field.addEventListener('input',filter);
  field.addEventListener('keydown',e=>{
    if(e.isComposing) return;
    if(e.key==='Enter') {e.preventDefault();links().find(a=>!a.hidden)?.click()}
    if(e.key==='Escape'){e.preventDefault();reset()}
  });
  document.addEventListener('keydown',e=>{
    if(e.key!=='/' || e.defaultPrevented || e.isComposing || e.metaKey) return;
    // Some international layouts produce / using AltGraph. Do not capture
    // Ctrl-/ or Alt-/ shortcuts unless AltGraph is producing the character.
    if((e.ctrlKey||e.altKey) && !e.getModifierState?.('AltGraph')) return;
    if(e.target?.closest?.('input,textarea,select,[contenteditable]:not([contenteditable="false"])')) return;
    e.preventDefault();
    disclosure.open=true;
    field.focus();
    field.select();
  });
  box.hidden=false;
}
setupGuideSearch();
