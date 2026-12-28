"use strict";

// The text and every route work without JavaScript. Enable copy only when the
// browser offers the clipboard API, without adding a permission prompt on load.
const copyAvailable = navigator.clipboard && typeof navigator.clipboard.writeText === "function";
if (copyAvailable && document.body?.classList.contains('docs-page')) {
  const pt = document.documentElement.lang.startsWith('pt');
  const snippets = document.querySelectorAll('.prose > pre > code[data-lang]');
  snippets.forEach((code, index) => {
    if (!code.id) code.id = 'guide-snippet-' + index;
    const bar = document.createElement('div');
    bar.className = 'guide-code-header';
    const label = document.createElement('span');
    label.textContent = code.dataset.lang === 'mikasa' ? 'Mikasa' : code.dataset.lang;
    const copy = document.createElement('button');
    copy.type = 'button';
    copy.textContent = pt ? 'Copiar' : 'Copy';
    copy.dataset.copy = '#' + code.id;
    copy.dataset.copySuccess = pt ? 'Copiado' : 'Copied';
    copy.dataset.copySelected = pt ? 'Selecionado' : 'Selected';
    bar.append(label, copy);
    code.parentElement.before(bar);
  });
}
for (const button of document.querySelectorAll("[data-copy]")) {
  const comparison = button.closest("[data-code-comparison]");
  if (!copyAvailable && !comparison) continue;
  const source = document.getElementById(button.dataset.copy.slice(1));
  if (!source) continue;
  const status = comparison?.querySelector("[data-copy-status]") || document.getElementById("copy-status");
  const label = button.textContent;
  let timer;
  button.hidden = false;
  button.addEventListener("click", async () => {
    let copied = false;
    try {
      if (copyAvailable) {
        await navigator.clipboard.writeText(source.textContent);
        copied = true;
      }
    } catch {
      // Clipboard permissions can fail: select the entire unchanged source.
    }
    if (!copied) {
      const selection = window.getSelection();
      if (selection) {
        const range = document.createRange();
        range.selectNodeContents(source);
        selection.removeAllRanges();
        selection.addRange(range);
      }
    }
    const portuguese = document.documentElement.lang.toLowerCase().startsWith("pt");
    button.textContent = copied ? (button.dataset.copySuccess || "Copied") : (button.dataset.copySelected || "Selected");
    if (status) {
      status.textContent = copied
        ? (portuguese ? "Código copiado." : "Copied to clipboard.")
        : (portuguese ? "Código selecionado. Copie pelo teclado." : "Text selected. Copy it using your keyboard.");
    }
    window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      button.textContent = label;
    }, 1800);
  });
}

// A native range is the keyboard/screen-reader control. Pointer users can
// also drag the visible divider, with the same value and no text rewriting.
for (const comparison of document.querySelectorAll("[data-code-comparison]")) {
  const range = comparison.querySelector("[data-comparison-range]");
  const stage = comparison.querySelector(".comparison-stage");
  const divider = comparison.querySelector("[data-comparison-divider]");
  const controls = comparison.querySelector("[data-comparison-controls]");
  const hint = comparison.querySelector("[data-comparison-hint]");
  if (!range || !stage || !divider || !controls) continue;
  const panes = [...stage.querySelectorAll("[data-comparison-pane]")];
  const update = () => {
    const value = Math.min(100, Math.max(0, Number(range.value)));
    comparison.style.setProperty("--split", value + "%");
    range.setAttribute("aria-valuetext", "Rust " + value + "%, Mikasa " + (100-value) + "%");
    for (const pane of panes) {
      const hidden = pane.dataset.comparisonPane === "rust" ? value === 0 : value === 100;
      const pre = pane.querySelector("pre");
      if (pre) pre.tabIndex = hidden ? -1 : 0;
    }
  };
  // A phone starts with the entire Mikasa sample visible; both code
  // sources remain available through the slider and independent copy buttons.
  if (window.matchMedia("(max-width: 49rem)").matches) range.value = "0";
  update();
  comparison.dataset.enhanced = "";
  controls.hidden = false;
  divider.hidden = false;
  if (hint) hint.hidden = false;
  range.addEventListener("input", update);
  const drag = event => {
    const rect = stage.getBoundingClientRect();
    if (rect.width <= 0) return;
    range.value = String(Math.round((event.clientX-rect.left) / rect.width * 100));
    update();
  };
  let pointer = null;
  divider.addEventListener("pointerdown", event => {
    if (pointer !== null || (event.pointerType === "mouse" && event.button !== 0)) return;
    pointer = event.pointerId;
    divider.setPointerCapture(pointer);
    event.preventDefault();
    range.focus({ preventScroll: true });
    drag(event);
  });
  divider.addEventListener("pointermove", event => {
    if (event.pointerId === pointer) drag(event);
  });
  const end = event => {
    if (event.pointerId === pointer) pointer = null;
  };
  divider.addEventListener("pointerup", end);
  divider.addEventListener("pointercancel", end);
  divider.addEventListener("lostpointercapture", end);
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

// Single semantic table of contents: inline on small screens and a separate
// reading rail on wide screens. No duplicated anchors, IDs, or navigation.
function setupPageIndex() {
  if(!document.querySelector('.guide-disclosure'))return;
  const layout=document.querySelector('.docs-layout');
  const toc=layout?.querySelector('.prose > .page-toc');
  if(!toc)return;
  const wide=window.matchMedia('(min-width: 88rem)');
  const origin=document.createComment('inline table of contents');
  toc.before(origin);
  const pairs=[...toc.querySelectorAll('a[href^="#"]')].map(link=>{
    let id;
    try{id=decodeURIComponent(link.getAttribute('href').slice(1));}catch{return null;}
    const heading=document.getElementById(id);
    return heading?{link,heading}:null;
  }).filter(Boolean);
  if(!pairs.length)return;
  let pending=false,current=null;
  const sync=()=>{
    pending=false;
    if(!wide.matches)return;
    // The header can resize when a language or browser zoom changes. Use its
    // measured bottom edge and the actual heading positions.
    const edge=(document.querySelector('.site-header')?.getBoundingClientRect().bottom||0)+40;
    let selected=null;
    for(const pair of pairs){
      if(pair.heading.getBoundingClientRect().top<=edge)selected=pair.link;
    }
    if(selected===current)return;
    current?.removeAttribute('aria-current');
    current=selected;
    current?.setAttribute('aria-current','location');
  };
  const schedule=()=>{
    if(wide.matches&&!pending){pending=true;window.requestAnimationFrame(sync);}
  };
  const apply=()=>{
    const active=toc.contains(document.activeElement)?document.activeElement:null;
    if(wide.matches){
      layout.append(toc);layout.dataset.indexRail='';
      toc.open=true;
    }else{
      origin.after(toc);delete layout.dataset.indexRail;
      current?.removeAttribute('aria-current');current=null;
      toc.open=!window.matchMedia('(max-width: 49rem)').matches;
    }
    active?.focus({preventScroll:true});
    schedule();
  };
  apply();
  wide.addEventListener('change',apply);
  window.addEventListener('scroll',schedule,{passive:true});
  window.addEventListener('resize',schedule,{passive:true});
  window.addEventListener('hashchange',schedule);
  window.addEventListener('load',schedule,{once:true});
}
setupPageIndex();

// Preserve navigation-list position independently of article scrolling.
// Session storage is per-tab and scoped to locale and layout; a closed phone
// disclosure must never overwrite a nonzero position with its hidden scrollTop.
function setupGuideScroll(disclosure, guideBody, guideNav, locale) {
  const mobile = window.matchMedia?.('(max-width: 49rem)');
  const state = new Map();
  let pending, timer, filtering = false, restoring = false, generation = 0;
  const key = () => 'mikasa:guide-scroll:v2:' + locale + ':' + (mobile?.matches ? 'mobile' : 'desktop');
  const path = link => link?.pathname || link?.getAttribute?.('href') || '';
  const usable = () => disclosure.open && guideBody.clientHeight > 0;
  const read = (id = key()) => {
    let value;
    try { value = JSON.parse(window.sessionStorage?.getItem(id) || 'null'); } catch {}
    value = value || state.get(id);
    return value && Number.isFinite(value.top) && value.top >= 0 &&
      typeof value.anchor === 'string' && Number.isFinite(value.offset) ? value : null;
  };
  const write = (id, value) => {
    state.set(id, value);
    try { window.sessionStorage?.setItem(id, JSON.stringify(value)); } catch {}
  };
  const capture = () => {
    const top = guideBody.scrollTop;
    const edge = guideBody.getBoundingClientRect().top;
    const link = [...guideNav.querySelectorAll('a')].find(a => !a.hidden && a.getBoundingClientRect().bottom > edge + 1);
    return {top, anchor: path(link), offset: link ? link.getBoundingClientRect().top - edge : 0};
  };
  const flush = () => {
    if (timer !== undefined) { clearTimeout(timer); timer = undefined; }
    if (pending) { write(pending.id,pending.value); pending = undefined; }
  };
  const save = () => {
    if (filtering || !usable()) return;
    const value = capture();
    flush();
    write(key(),value);
  };
  const restore = () => {
    if (filtering || !usable()) return;
    const value = read();
    if (!value) return;
    const token = ++generation;
    restoring = true;
    guideBody.scrollTop = value.top;
    // Anchor the first visible link rather than assuming every translated
    // category or selected link has the same height on the destination page.
    const anchor = value.anchor && [...guideNav.querySelectorAll('a')].find(a => path(a) === value.anchor);
    if (anchor) {
      guideBody.scrollTop += anchor.getBoundingClientRect().top - guideBody.getBoundingClientRect().top - value.offset;
    }
    const done = () => { if (token === generation) restoring = false; };
    if (window.requestAnimationFrame) window.requestAnimationFrame(done);
    else done();
  };
  guideBody.addEventListener?.('scroll',() => {
    if (restoring || filtering || !usable()) return;
    // Save a cheap numeric position immediately in memory, then persist a
    // full anchor after scrolling settles. Click/pagehide flush synchronously.
    pending = {id:key(), value:{top:guideBody.scrollTop,anchor:'',offset:0}};
    if (timer === undefined) timer = setTimeout(() => {
      timer = undefined;
      if (pending?.id === key() && usable() && !filtering) save();
      else flush();
    }, 100);
  }, {passive:true});
  const select = link => {
    if (!link) return;
    if (filtering) {
      // A searched-for destination may be outside the old unfiltered range.
      // Open the full list at that guide instead of restoring filtered pixels.
      const prior = read();
      flush();
      write(key(),{top:prior?.top || 0,anchor:path(link),offset:0});
    } else save();
  };
  guideNav.addEventListener?.('click', event => select(event.target.closest?.('a[href]')), true);
  disclosure.querySelector?.('summary')?.addEventListener?.('click',() => {
    if (disclosure.open) save();
  });
  disclosure.addEventListener?.('toggle',() => {
    if (disclosure.open) restore();
    else flush();
  });
  window.addEventListener?.('pagehide',() => { flush(); save(); });
  window.addEventListener?.('pageshow',event => { if (event.persisted) restore(); });
  mobile?.addEventListener?.('change',() => { flush(); restore(); });
  return {
    restore, select,
    filter(active) {
      if (active && !filtering) save();
      if (!active && filtering) {
        filtering = false;
        restore();
        return;
      }
      filtering = active;
      if (active) guideBody.scrollTop = 0;
    }
  };
}


// Search actual rendered documentation. Token offsets refer to the original
// text, so accent-folded matches can still be highlighted in real excerpts.
function guideWords(text) {
  return [...String(text).matchAll(/[\p{L}\p{N}\p{M}]+/gu)].map(m=>({
    term:m[0].normalize('NFKD').replace(/\p{M}/gu,'').toLowerCase(),
    start:m.index,end:m.index+m[0].length
  })).filter(w=>w.term);
}
function guideQuery(text) {
  return [...new Set(guideWords(String(text).slice(0,160)).map(w=>w.term))].slice(0,8);
}
function guideWordMatch(term, terms) {
  return terms.some(q=>term===q || q.length>=3 && term.startsWith(q));
}
function guideSnippet(text, terms) {
  text=String(text??'');
  if(!text)return '';
  const words=guideWords(text);
  const hit=words.find(w=>terms.includes(w.term))||words.find(w=>guideWordMatch(w.term,terms));
  if(text.length<=165)return text;
  // Align to word boundaries so a snippet never invents a partial identifier.
  let start=hit?Math.max(0,hit.start-52):0;
  let end=Math.min(text.length,start+165);
  if(hit && hit.end>end)end=Math.min(text.length,hit.end+30);
  if(start>0){const next=words.find(w=>w.start>=start);start=next?.start??start;}
  if(end<text.length){let previous;for(const word of words){if(word.end>end)break;previous=word;}end=Math.max(start,previous?.end??end);}
  return (start?'…':'')+text.slice(start,end).trim()+(end<text.length?'…':'');
}
function createGuideSearchIndex(data) {
  if(data?.version!==1 || !Array.isArray(data.pages) || !Array.isArray(data.sections))throw Error('Invalid documentation search index');
  const pages=data.pages,sections=data.sections;
  const postings=new Map(),pageSummaries=new Map();
  const pageFields=pages.map(page=>{
    if(!Array.isArray(page)||typeof page[0]!=='string'||!page[0].startsWith('/mikasa/docs/')||typeof page[1]!=='string'||typeof page[2]!=='string')throw Error('Invalid guide');
    return [guideWords(page[1]),guideWords(page[2])];
  });
  const add=(terms,words,weight,maxCount=1)=>{
    const counts=new Map();
    for(const {term} of words)counts.set(term,Math.min(maxCount,(counts.get(term)||0)+1));
    for(const [term,n] of counts)terms.set(term,(terms.get(term)||0)+weight*n);
  };
  sections.forEach((section,id)=>{
    if(!Array.isArray(section)||!pageFields[section[0]]||section.slice(1).some(x=>typeof x!=='string'))throw Error('Invalid search section');
    if(section[3].length>=40&&!pageSummaries.has(section[0]))pageSummaries.set(section[0],section[3]);
    const fields=pageFields[section[0]],terms=new Map();
    add(terms,fields[0],34);add(terms,fields[1],20);
    add(terms,guideWords(section[2]),45);add(terms,guideWords(section[3]),6,3);
    for(const [term,score] of terms){
      if(!postings.has(term))postings.set(term,[]);
      postings.get(term).push([id,score]);
    }
  });
  const vocabulary=[...postings.keys()].sort();
  // Normalize headings once instead of tokenizing every hit on each keypress.
  const headlines=sections.map(section=>guideQuery(section[2]).join(' '));
  const titles=pages.map(page=>guideQuery(page[1]).join(' '));
  const modules=pages.map(page=>page[1].toLowerCase().match(/@\w+/g)??[]);
  const lowerBound=prefix=>{
    let lo=0,hi=vocabulary.length;
    while(lo<hi){const mid=(lo+hi)>>1;if(vocabulary[mid]<prefix)lo=mid+1;else hi=mid;}
    return lo;
  };
  return {
    search(value,limit=24) {
      const terms=guideQuery(value);
      if(!terms.length)return {items:[],related:false,terms};
      const ranked=new Map();
      for(const term of terms){
        const candidates=new Map();
        for(const [id,score] of postings.get(term)||[])candidates.set(id,{score,exact:true});
        // Prefix matching finds related terminology but never outranks an
        // exact lexical hit (e.g. `auto` before `automatic` or `autofocus`).
        if(term.length>=3){
          let i=lowerBound(term),n=0;
          while(i<vocabulary.length&&vocabulary[i].startsWith(term)&&n++<128){
            const word=vocabulary[i++];if(word===term)continue;
            for(const [id,weight] of postings.get(word)){
              const score=weight*.22;
              if(!candidates.has(id)||!candidates.get(id).exact&&score>candidates.get(id).score)candidates.set(id,{score,exact:false});
            }
          }
        }
        for(const [id,{score,exact}] of candidates){
          const rank=ranked.get(id)||{id,matched:0,exact:0,score:0};
          rank.matched++;rank.exact+=Number(exact);rank.score+=score;ranked.set(id,rank);
        }
      }
      const phrase=terms.join(' ');
      const moduleName=String(value).trim().match(/^@\w+/)?.[0].toLowerCase();
      const ordered=[...ranked.values()];
      for(const rank of ordered){
        const section=sections[rank.id];
        const headline=headlines[rank.id];
        const title=titles[section[0]];
        // A qualified query should land in the module's own manual first.
        if(moduleName && modules[section[0]].includes(moduleName))rank.score+=125;
        if(headline===phrase)rank.score+=100;
        else if(title===phrase)rank.score+=80;
        else if(terms.length>1&&(headline.includes(phrase)||title.includes(phrase)))rank.score+=32;
      }
      ordered.sort((a,b)=>b.matched-a.matched||b.exact-a.exact||b.score-a.score||a.id-b.id);
      const complete=ordered.some(rank=>rank.matched===terms.length);
      const items=[],seen=new Set(),seenSnippets=new Set(),perPage=new Map();
      for(const rank of ordered){
        if(complete&&rank.matched!==terms.length)continue;
        const [pageId,anchor,heading,body]=sections[rank.id];
        const [path,title]=pages[pageId];
        const href=path+(anchor?'#'+encodeURIComponent(anchor):'');
        if(seen.has(href)||(perPage.get(pageId)||0)>=3)continue;
        // A title-only landing section can show the first substantial,
        // real paragraph of that same guide. Never synthesize an excerpt
        // or take text from a different page.
        const excerpt=body||((!heading||heading===title)?pageSummaries.get(pageId):'')||'';
        const snippet=guideSnippet(excerpt,terms),signature=pageId+'\0'+snippet;
        // The page overview can reuse the first real section's text. Show
        // that excerpt once per guide, without suppressing distinct sections.
        if(snippet&&seenSnippets.has(signature))continue;
        seen.add(href);if(snippet)seenSnippets.add(signature);
        perPage.set(pageId,(perPage.get(pageId)||0)+1);
        items.push({href,title,heading,snippet,exact:rank.exact===terms.length});
        if(items.length>=Math.min(Math.max(1,limit),48))break;
      }
      return {items,related:items.length>0&&(!complete||!items.some(item=>item.exact)),terms};
    }
  };
}
function guideHighlight(node,text,terms) {
  let cursor=0;
  for(const word of guideWords(text)){
    if(!guideWordMatch(word.term,terms))continue;
    if(word.start>cursor)node.append(document.createTextNode(text.slice(cursor,word.start)));
    const mark=document.createElement('mark');mark.textContent=text.slice(word.start,word.end);node.append(mark);cursor=word.end;
  }
  if(cursor<text.length)node.append(document.createTextNode(text.slice(cursor)));
}

// Search is a semantic TextField in the compiled Guide.mui document. Its
// behavior must not wait for WebGPU, the optional WASM demo mount or a fetch.
// Identify each section by a guide it contains so icons survive translation and reordering.
const guideSymbols = {
  install: 'M4 5a12 12 0 0 1 8 2 12 12 0 0 1 9-2v14a12 12 0 0 0-9 2 12 12 0 0 0-9-2V5h1m8 2v14',
  language: 'm7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16',
  backends: 'M5 5h14v14H5zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3M9 9h6v6H9z',
  'native-ai': 'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0m0 0h20M12 2c-6 5-6 15 0 20 6-5 6-15 0-20Z',
  'native-js': 'M3 4h18v12H3zM12 16v4m-5 0h10',
  'native-events': 'M6 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5m0 5v8m0 0a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5m0 0c0-5 12 0 12-8m0-5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5',
  'native-math': 'M10 3 6 21m12-18-4 18M4 8h17M3 16h17',
  'native-schema': 'M9 3H7c-4 0 1 9-5 9 6 0 1 9 5 9h2m6-18h2c4 0-1 9 5 9-6 0-1 9-5 9h-2',
  'lib-crypto': 'M12 2 3 6v5c0 5 4 9 9 11 5-2 9-6 9-11V6ZM8 12l3 3 5-6',
  'lib-grep': 'M2 6h8l2 3h10v11H2z',
  'stdlib-guide': 'M4 4v16M9 4v16M14 5l6 14',
  'cli-reference': 'M2 4h20v16H2zm4 5 3 3-3 3m6 0h5'
};
function guideSymbol(links) {
  const key = links.map(link => link.getAttribute('href').split('/').filter(Boolean).pop())
    .find(slug => Object.hasOwn(guideSymbols, slug));
  if (!key) return;
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(ns, 'path');
  path.setAttribute('d', guideSymbols[key]);
  svg.append(path);
  return svg;
}

// Resolve links at each interaction: the optional mount can replace anchors
// after this enhancement has initialized.
function setupGuideSearch() {
  const sidebar=document.querySelector('.docs-sidebar');
  const box=sidebar?.querySelector('.guide-search');
  const field=box?.querySelector('input');
  const guideNav=sidebar?.querySelector('.docs-guide-list');
  const disclosure=sidebar?.querySelector('.guide-disclosure');
  const guideBody=sidebar?.querySelector('.guide-body');
  if(!field || !guideNav || !disclosure || !guideBody) return;
  // Keep the complete link list available without JavaScript. Search can
  // temporarily reveal links without modifying a reader's open sections.
  const groups = [...guideNav.querySelectorAll('.docs-group')];
  for (const [index, heading] of groups.entries()) {
    const links = [];
    for (let el = heading.nextElementSibling; el && !el.matches('.docs-group'); el = el.nextElementSibling) {
      if (el.matches('a')) links.push(el);
    }
    if (!links.length) continue;
    const trigger = document.createElement('button');
    trigger.type = 'button';
    trigger.className = 'guide-section-toggle';
    trigger.textContent = heading.textContent;
    const symbol = guideSymbol(links);
    if (symbol) trigger.prepend(symbol);
    const update = open => {
      trigger.setAttribute('aria-expanded', String(open));
      for (const link of links) link.classList.toggle('group-folded', !open);
    };
    update(index === 0 || links.some(link => link.hasAttribute('aria-current')));
    trigger.addEventListener('click', () => update(trigger.getAttribute('aria-expanded') !== 'true'));
    heading.replaceChildren(trigger);
  }
  const clear=box.querySelector('button');
  const portuguese=document.documentElement.lang.toLowerCase().startsWith('pt');
  if (document.fullscreenEnabled) {
    for (const lab of document.querySelectorAll('.effect-playground, .uikit-playground, .image-playground')) {
      const tools = lab.querySelector('.effect-header-tools, .uikit-toolbar, .image-playground-toolbar');
      if (!tools || !lab.requestFullscreen) continue;
      const expand = document.createElement('button');
      expand.type = 'button';
      expand.className = 'playground-expand';
      const sync = () => {
        const active = document.fullscreenElement === lab;
        expand.textContent = active ? (portuguese ? 'Sair da tela cheia' : 'Exit full screen') : (portuguese ? 'Tela cheia' : 'Full screen');
        expand.title = expand.textContent;
        expand.setAttribute('aria-pressed', String(active));
      };
      expand.addEventListener('click', async () => {
        try {
          if (document.fullscreenElement === lab) await document.exitFullscreen();
          else await lab.requestFullscreen();
        } catch { expand.hidden = true; }
      });
      document.addEventListener('fullscreenchange', sync);
      sync();
      tools.append(expand);
    }
  }
  const indexUrl=document.querySelector('meta[name="mikasa-doc-search"]')?.content;
  const prompt=portuguese?(indexUrl?'Buscar na documentação':'Buscar guias'):(indexUrl?'Search documentation':'Search guides');
  const stickyHeader=document.querySelector('.site-header');
  const headerInner=stickyHeader?.querySelector('.header-inner');
  const headerTools=headerInner?.querySelector('.header-tools');
  if(headerTools) headerTools.before(box);
  // Header height is measured rather than guessed: mobile has a dedicated
  // search row, translated header links can wrap, and browser zoom changes it.
  const summary=disclosure.querySelector?.('summary');
  const syncHeader=()=>{
    const headerHeight=stickyHeader?.getBoundingClientRect().height;
    const summaryHeight=summary?.getBoundingClientRect().height;
    if(headerHeight) document.body.style.setProperty('--docs-header-height',headerHeight+'px');
    if(summaryHeight) document.body.style.setProperty('--guide-summary-height',summaryHeight+'px');
  };
  const scroll=setupGuideScroll(disclosure,guideBody,guideNav,portuguese?'pt-br':'en');
  field.placeholder=indexUrl?(portuguese?'Buscar na doc':'Search docs'):prompt;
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
  let results,engine,loading=false,failed=false;
  if(indexUrl) {
    results=document.createElement('nav');
    results.className='guide-search-results';results.id='guide-search-results';results.hidden=true;
    results.setAttribute('aria-label',portuguese?'Resultados da documentação':'Documentation results');
    field.setAttribute('aria-controls',results.id);
    empty.after(results);
  }
  const clearResults=()=>{if(results){results.hidden=true;results.replaceChildren();}guideNav.hidden=false;};
  const fallback=q=>{
    clearResults();const list=links();
    list.forEach(a=>a.hidden=!normalize(a.textContent).includes(q));
    empty.hidden=list.some(a=>!a.hidden);
    empty.textContent=empty.hidden?'':(portuguese?'Nenhum guia encontrado.':'No matching guides.');
  };
  const drawResults=()=>{
    const q=field.value.trim();if(!q||!engine||!results)return;
    const {items,related,terms}=engine.search(q);
    results.replaceChildren();results.hidden=false;guideNav.hidden=true;
    empty.hidden=false;
    const status=portuguese
      ? (items.length?(related?'Resultados relacionados':'Resultados na documentação'):'Nenhum resultado na documentação.')
      : (items.length?(related?'Related results':'Documentation results'):'No documentation results.');
    empty.textContent=items.length?`${status} (${items.length})`:status;
    for(const item of items) {
      const anchor=document.createElement('a');anchor.href=item.href;anchor.className='guide-result';
      const heading=document.createElement('strong');guideHighlight(heading,item.heading||item.title,terms);anchor.append(heading);
      if(item.heading&&item.heading!==item.title){const page=document.createElement('span');page.className='guide-result-page';guideHighlight(page,item.title,terms);anchor.append(page);}
      if(item.snippet){const snippet=document.createElement('span');snippet.className='guide-result-snippet';guideHighlight(snippet,item.snippet,terms);anchor.append(snippet);}
      results.append(anchor);
    }
  };
  const loadIndex=()=>{
    if(!indexUrl||engine||loading||failed)return;
    loading=true;
    fetch(indexUrl,{credentials:'same-origin'}).then(response=>{
      if(!response.ok)throw Error('Documentation search unavailable');return response.json();
    }).then(data=>{
      if(data.locale!==(portuguese?'pt-br':'en'))throw Error('Invalid documentation locale');
      engine=createGuideSearchIndex(data);loading=false;
      if(field.value.trim())drawResults();
    }).catch(()=>{
      loading=false;failed=true;
      if(field.value.trim())filter();
    });
  };
  const filter=()=>{
    const q=normalize(field.value);
    if(q){if(!disclosure.open){disclosure.open=true;scroll.restore();}scroll.filter(true);}
    guideNav.classList.toggle('guide-filtering', !!q);
    sidebar.querySelectorAll('.docs-group').forEach(label=>label.hidden=!!q);
    // Title-only fallback remains instantaneous and works without network.
    fallback(q);
    if(!q){scroll.filter(false);return;}
    if(engine){drawResults();return;}
    if(indexUrl){
      loadIndex();empty.hidden=false;
      empty.textContent=failed
        ?(portuguese?'Pesquisa de conteúdo indisponível. Mostrando guias por título.':'Content search unavailable. Showing guide titles.')
        :(portuguese?'Carregando pesquisa de conteúdo…':'Loading content search…');
    }
  };
  const reset=()=>{field.value='';filter()};
  clear.addEventListener('click',()=>{reset();field.focus()});
  field.addEventListener('input',filter);
  const resultLinks=()=>results&&!results.hidden?[...results.querySelectorAll('a')]:links().filter(a=>!a.hidden);
  results?.addEventListener('click',event=>{
    const link=event.target.closest('a[href]');if(!link)return;
    scroll.select(link);
    // Same-page section navigation does not reload the guide shell. Close
    // the mobile disclosure and restore the normal list before the hash jump.
    if(link.pathname===window.location.pathname){reset();if(document.body.dataset.docsNav==='mobile')disclosure.open=false;}
  });
  results?.addEventListener('keydown',event=>{
    const list=resultLinks(),index=list.indexOf(event.target.closest('a[href]'));
    if(index<0)return;
    if(event.key==='ArrowDown'||event.key==='ArrowUp'){
      event.preventDefault();const next=index+(event.key==='ArrowDown'?1:-1);
      if(next<0)field.focus();else list[Math.min(next,list.length-1)]?.focus();
    }else if(event.key==='Escape'){event.preventDefault();event.stopPropagation();reset();field.focus();}
  });
  const openGuides=()=>{
    if(!disclosure.open) { disclosure.open=true; scroll.restore(); }
  };
  field.addEventListener('focus',openGuides);
  field.addEventListener('keydown',e=>{
    if(e.isComposing) return;
    if(e.key==='Enter') {e.preventDefault();resultLinks()[0]?.click()}
    if(e.key==='ArrowDown'&&field.value.trim()){e.preventDefault();resultLinks()[0]?.focus()}
    if(e.key==='Escape'){e.preventDefault();reset()}
  });
  document.addEventListener('keydown',e=>{
    if(e.key!=='/' || e.defaultPrevented || e.isComposing || e.metaKey) return;
    // Some international layouts produce / using AltGraph. Do not capture
    // Ctrl-/ or Alt-/ shortcuts unless AltGraph is producing the character.
    if((e.ctrlKey||e.altKey) && !e.getModifierState?.('AltGraph')) return;
    if(e.target?.closest?.('input,textarea,select,[contenteditable]:not([contenteditable="false"])')) return;
    e.preventDefault();
    openGuides();
    field.focus({preventScroll:true});
    field.select();
  });
  box.hidden=false;
  if(stickyHeader) {
    syncHeader();
    if(typeof ResizeObserver==='function') {
      const observer=new ResizeObserver(syncHeader);
      observer.observe(stickyHeader);
      if(summary) observer.observe(summary);
    }
    window.addEventListener?.('resize',syncHeader);
    document.fonts?.ready.then(syncHeader);
  }
  scroll.restore();
}
// Use the same measured rows for the visual comparison and accessible tables.
// Static tables stay available without scripting and retain the complete receipts.
function setupGrepComparison() {
  const section = document.querySelector('.prose #compact-grep[data-compact-grep]');
  if (!section || section.closest('.library-benchmark-section')) return;
  const tables = [...section.querySelectorAll('.grep-verification-table')];
  if (!tables.length || !tables.every(t => t.querySelector('td[data-median]'))) return;
  const pt = document.documentElement.lang.startsWith('pt');
  const t = (en, br) => pt ? br : en;
  const make = (tag, cls, text) => {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    if (text) el.textContent = text;
    return el;
  };
  const chart = make('figure', 'bench-compare');
  const header = make('figcaption');
  header.append(make('strong', '', t('Execution time', 'Tempo de execução')),
    make('span', '', t('Lower is better', 'Quanto menor, melhor')));
  const filters = make('div', 'bench-filters');
  function select(name, choices) {
    const input = make('select');
    input.setAttribute('aria-label', name);
    choices.forEach(label => input.add(new Option(label)));
    input.addEventListener('change', draw);
    filters.append(input);
    return input;
  }
  const round = select(t('Round', 'Rodada'), tables.map((_, i) => t('Round ', 'Rodada ') + (i+1)));
  const workload = select(t('Workload', 'Carga'), [...tables[0].tBodies[0].rows].map(row => row.cells[0].firstChild.textContent));
  const metric = make('div', 'bench-metric');
  metric.role = 'group';
  metric.setAttribute('aria-label', t('Metric', 'Métrica'));
  let field = 'median';
  for (const key of ['median', 'p95']) {
    const button = make('button', '', key === 'median' ? t('Median', 'Mediana') : 'p95');
    button.type = 'button';
    button.dataset.metric = key;
    button.addEventListener('click', () => { field = key; draw(); });
    metric.append(button);
  }
  filters.append(metric);
  const plot = make('div', 'bench-plot');
  plot.setAttribute('aria-live', 'polite');
  plot.setAttribute('aria-atomic', 'true');
  const meta = make('div', 'bench-context');
  function draw() {
    for (const button of metric.children) button.setAttribute('aria-pressed', String(button.dataset.metric === field));
    const table = tables[round.selectedIndex];
    const row = [...table.tBodies[0].rows].find(r => r.cells[0].firstChild.textContent === workload.value);
    const cells = [...row.cells].slice(1);
    const values = cells.map(cell => Number(cell.dataset[field]));
    const best = Math.min(...values), slowest = Math.max(...values);
    const time = new Intl.NumberFormat(pt ? 'pt-BR' : 'en-US', {minimumFractionDigits:2, maximumFractionDigits:2});
    plot.replaceChildren(...cells.map((cell,i) => {
      const line = make('div', 'bench-series');
      if (values[i] === best) line.classList.add('is-best');
      const track = make('div', 'bench-scale');
      const bar = make('i');
      bar.style.width = (slowest ? 100 * values[i] / slowest : 0) + '%';
      track.append(bar);
      line.append(table.tHead.rows[0].cells[i+1].firstElementChild.cloneNode(true),
        track, make('strong', '', time.format(values[i]) + ' ms'));
      return line;
    }));
    meta.replaceChildren(make('span', '', row.querySelector('.grep-workload-meta').textContent),
      make('span', '', field === 'median' ? t('Median time', 'Tempo mediano') : t('95th percentile', 'Percentil 95')));
  }
  chart.append(header, filters, plot, meta);
  draw();
  section.querySelector('h2 + p').after(chart);
}

setupGuideSearch();
setupGrepComparison();

// Runtime examples: show every example if scripts are unavailable, otherwise
// provide a single keyboard-navigable, automatically activated ARIA tablist.
for (const container of document.querySelectorAll("[data-js-runtime-tabs]")) {
  const list = container.querySelector(".runtime-tablist");
  const tabs = [...container.querySelectorAll("[data-runtime-tab]")];
  const panels = tabs.map(tab => document.getElementById(tab.getAttribute("aria-controls")));
  if (tabs.length !== 3 || !list || panels.some(panel => !panel)) continue;
  const activate = (index, focus = false) => {
    tabs.forEach((tab, i) => {
      const selected = index === i;
      tab.setAttribute("aria-selected", String(selected));
      tab.tabIndex = selected ? 0 : -1;
      panels[i].hidden = !selected;
      panels[i].setAttribute("role", "tabpanel");
      panels[i].setAttribute("aria-labelledby", tab.id);
      panels[i].tabIndex = selected ? 0 : -1;
    });
    if (focus) tabs[index].focus();
  };
  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => activate(index));
    tab.addEventListener("keydown", event => {
      const next = ({
        ArrowLeft: (index + tabs.length - 1) % tabs.length,
        ArrowRight: (index + 1) % tabs.length,
        Home: 0,
        End: tabs.length - 1,
      })[event.key];
      if (next === undefined) return;
      event.preventDefault();
      activate(next, true);
    });
  });
  activate(0);
  container.dataset.enhanced = "";
  list.hidden = false;
}

const switcher = document.querySelector('.source-switch');
if (switcher) {
  const panels = [...switcher.parentElement.children].slice(1);
  const buttons = [...switcher.querySelectorAll('button')];
  function showExample(index) {
    buttons.forEach((button, i) => button.setAttribute('aria-pressed', String(i === index)));
    panels.forEach((panel, i) => { panel.hidden = i !== index; });
  }
  buttons.forEach((button, i) => button.addEventListener('click', () => showExample(i)));
  showExample(0);
  switcher.hidden = false;
}
