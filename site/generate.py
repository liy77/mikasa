#!/usr/bin/env python3
"""Generate the Mikasa documentation site.

Sources: README, docs/*.md, std/*.mika, examples/mikasa.

Usage:
  python site/generate.py
  python site/generate.py --serve
"""

from __future__ import annotations

import argparse
import html
import http.server
import re
import shutil
import socketserver
import sys
import webbrowser
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = Path(__file__).resolve().parent
OUT = SITE / "out"
STATIC = SITE / "static"
ASSETS_SRC = ROOT / "assets"
STD = ROOT / "std"
DOCS = ROOT / "docs"
EXAMPLES = ROOT / "examples" / "mikasa"

BRAND_RED = "#e11d2e"

MODULE_TITLES = {
    "cstd": "mika (cstd)",
    "fs": "fs",
    "http": "http",
    "json": "json",
    "net": "net",
    "ws": "ws",
    "url": "url",
    "time": "time",
    "crypto": "crypto",
    "reflect": "reflect",
    "import": "import",
}


@dataclass
class StdFn:
    name: str
    ret: str
    args: str
    doc: str
    signature: str


@dataclass
class StdModule:
    slug: str
    path: Path
    title: str
    blurb: str
    functions: list[StdFn] = field(default_factory=list)


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace")


def md_inline(text: str) -> str:
    text = html.escape(text)
    text = re.sub(r"`([^`]+)`", r"<code>\1</code>", text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<!\*)\*([^*]+)\*(?!\*)", r"<em>\1</em>", text)
    text = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r'<a href="\2">\1</a>', text)
    return text


def preprocess_md(md: str) -> str:
    md = re.sub(r"\s*\{#[^}]+\}", "", md)
    md = re.sub(r"\]\(docs/INSTALL\.md\)", "](install.html)", md)
    md = re.sub(r"\]\(\./docs/INSTALL\.md\)", "](install.html)", md)
    md = re.sub(r"\]\(docs/mui\.md\)", "](mui.html)", md)
    md = re.sub(r"\]\(\./docs/mui\.md\)", "](mui.html)", md)
    md = re.sub(r"\]\(\./installer-gui\)", "](install.html)", md)
    md = re.sub(r"\]\(\./examples/mikasa/?\)", "](examples.html)", md)
    md = re.sub(r"\]\(\./std/cstd\.mika\)", "](std-cstd.html)", md)
    md = re.sub(r"!\[([^\]]*)\]\(\./assets/([^)]+)\)", r'<img alt="\1" src="../assets/\2">', md)
    md = re.sub(r'<img src="\./assets/([^"]+)"([^>]*)>', r'<img src="../assets/\1"\2>', md)
    md = re.sub(r'<p align="center">\s*', '<p class="center">', md)
    return md


def markdown_to_html(md: str) -> str:
    md = preprocess_md(md)
    lines = md.replace("\r\n", "\n").split("\n")
    out: list[str] = []
    i = 0
    in_code = False
    code_lang = ""
    code_buf: list[str] = []
    in_ul = False
    in_ol = False
    in_table = False
    table_rows: list[list[str]] = []

    def close_lists():
        nonlocal in_ul, in_ol
        if in_ul:
            out.append("</ul>")
            in_ul = False
        if in_ol:
            out.append("</ol>")
            in_ol = False

    def flush_table():
        nonlocal in_table, table_rows
        if not table_rows:
            in_table = False
            return
        out.append("<table>")
        for ri, row in enumerate(table_rows):
            tag = "th" if ri == 0 else "td"
            if ri == 1 and all(re.fullmatch(r":?-+:?", c.strip()) for c in row):
                continue
            out.append("<tr>" + "".join(f"<{tag}>{md_inline(c.strip())}</{tag}>" for c in row) + "</tr>")
        out.append("</table>")
        table_rows = []
        in_table = False

    while i < len(lines):
        line = lines[i]
        if line.startswith("```"):
            if in_code:
                out.append(
                    f'<pre><code class="lang-{html.escape(code_lang)}">'
                    f"{html.escape(chr(10).join(code_buf))}</code></pre>"
                )
                code_buf = []
                in_code = False
                code_lang = ""
            else:
                close_lists()
                flush_table()
                in_code = True
                code_lang = line[3:].strip()
            i += 1
            continue
        if in_code:
            code_buf.append(line)
            i += 1
            continue

        if "|" in line and line.strip().startswith("|"):
            close_lists()
            cells = [c for c in line.strip().strip("|").split("|")]
            if not in_table:
                in_table = True
                table_rows = []
            table_rows.append(cells)
            i += 1
            continue
        if in_table:
            flush_table()

        if not line.strip():
            close_lists()
            i += 1
            continue

        if line.strip().startswith("<img ") or line.strip().startswith("<p"):
            close_lists()
            out.append(line)
            i += 1
            continue

        if line.startswith("#"):
            close_lists()
            level = len(line) - len(line.lstrip("#"))
            level = min(level, 4)
            title = line[level:].strip()
            anchor = re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")
            out.append(f'<h{level} id="{anchor}">{md_inline(title)}</h{level}>')
            i += 1
            continue

        if re.match(r"^[-*]\s+", line):
            if not in_ul:
                close_lists()
                out.append("<ul>")
                in_ul = True
            out.append(f"<li>{md_inline(re.sub(r'^[-*]\\s+', '', line))}</li>")
            i += 1
            continue

        if re.match(r"^\d+\.\s+", line):
            if not in_ol:
                close_lists()
                out.append("<ol>")
                in_ol = True
            out.append(f"<li>{md_inline(re.sub(r'^\\d+\\.\\s+', '', line))}</li>")
            i += 1
            continue

        if line.startswith(">"):
            close_lists()
            out.append(f"<blockquote><p>{md_inline(line.lstrip('> ').strip())}</p></blockquote>")
            i += 1
            continue

        if re.fullmatch(r"-{3,}|_{3,}|\*{3,}", line.strip()):
            close_lists()
            out.append("<hr>")
            i += 1
            continue

        close_lists()
        out.append(f"<p>{md_inline(line)}</p>")
        i += 1

    close_lists()
    flush_table()
    if in_code:
        out.append(f"<pre><code>{html.escape(chr(10).join(code_buf))}</code></pre>")
    return "\n".join(out)


def extract_module_blurb(src: str) -> str:
    lines = []
    for line in src.splitlines():
        if line.startswith("//"):
            text = line[2:].strip()
            if text.startswith("─") or text.startswith("---"):
                break
            lines.append(text)
        elif line.startswith("///"):
            continue
        elif line.strip() == "":
            if lines:
                break
        else:
            break
    text = " ".join(x for x in lines if x).strip()
    text = re.sub(r"\s+", " ", text)
    if len(text) > 220:
        text = text[:217].rstrip() + "…"
    return text or "Standard library module."


def parse_std_module(path: Path) -> StdModule:
    src = read_text(path)
    slug = path.stem
    title = MODULE_TITLES.get(slug, slug)
    blurb = extract_module_blurb(src)
    functions: list[StdFn] = []
    seen: set[str] = set()

    # Match optional /// or // doc block immediately above func
    pat = re.compile(
        r"(?P<doc>(?:^[ \t]*(?:///|//(?!/)).*\n)+)?"
        r"^[ \t]*func\s+"
        r"(?:(?P<ret>(?:\([^)]*\)|[\w:]+(?:<[^>\n]+>)?)(?:\s*\*)?)\s+)?"
        r"(?P<name>[A-Za-z_]\w*)\s*"
        r"\((?P<args>[^)]*)\)",
        re.M,
    )
    for m in pat.finditer(src):
        name = m.group("name")
        if name.startswith("_") or name in seen:
            continue
        seen.add(name)
        ret = (m.group("ret") or "void").strip()
        args = (m.group("args") or "").strip()
        raw_doc = m.group("doc") or ""
        doc_lines = []
        for line in raw_doc.splitlines():
            s = line.strip()
            if s.startswith("///"):
                doc_lines.append(s[3:].lstrip())
            elif s.startswith("//"):
                text = s[2:].lstrip()
                # skip file banners / section rules attached by accident
                if text.startswith("─") or text.startswith("---") or text.startswith("=="):
                    doc_lines = []
                    continue
                if text.startswith("Mikasa ") or text.startswith("Mikasa `"):
                    doc_lines = []
                    continue
                doc_lines.append(text)
        doc = "\n".join(doc_lines).strip()
        doc = re.sub(r"(?m)^ASCII:.*$", "", doc).strip()
        doc = re.sub(r"\n{3,}", "\n\n", doc)
        # If doc looks like module header dump (too long + mentions import), drop
        if len(doc) > 400 and "import {" in doc:
            doc = ""
        sig = f"func {ret} {name}({args})"
        functions.append(StdFn(name=name, ret=ret, args=args, doc=doc, signature=sig))

    functions.sort(key=lambda f: f.name.lower())
    return StdModule(slug=slug, path=path, title=title, blurb=blurb, functions=functions)


def discover_std() -> list[StdModule]:
    mods = []
    for path in sorted(STD.glob("*.mika")):
        mods.append(parse_std_module(path))
    # put cstd first
    mods.sort(key=lambda m: (0 if m.slug == "cstd" else 1, m.slug))
    return mods


from i18n import ASTRA_MD, HTML_LANG, LANG_LABELS, LANGS, LANGUAGE_MD, t


def lang_switcher(lang: str, page: str) -> str:
    links = []
    for code in LANGS:
        label = LANG_LABELS[code]
        cur = ' aria-current="page"' if code == lang else ""
        links.append(f'<a href="../{code}/{page}"{cur} hreflang="{code}">{label}</a>')
    return '<div class="lang-switch" role="navigation" aria-label="Language">' + "".join(links) + "</div>"


def page_shell(
    title: str,
    body: str,
    *,
    lang: str,
    page: str,
    active: str = "",
    description: str = "Mikasa language docs",
) -> str:
    ui = lambda k: t(lang, k)

    def nav(slug: str, label: str, href: str) -> str:
        cur = ' aria-current="page"' if active == slug else ""
        return f'<a href="{href}"{cur}>{label}</a>'

    return f"""<!DOCTYPE html>
<html lang="{HTML_LANG[lang]}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)} · Mikasa</title>
<meta name="description" content="{html.escape(description)}">
<link rel="icon" href="../assets/mikasa-bird.png" type="image/png">
<link rel="alternate" hreflang="en" href="../en/{page}">
<link rel="alternate" hreflang="pt" href="../pt/{page}">
<link rel="alternate" hreflang="ja" href="../ja/{page}">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?family=DM+Sans:ital,opsz,wght@0,9..40,400;0,9..40,500;0,9..40,600;0,9..40,700;1,9..40,400&family=Fraunces:ital,opsz,wght@0,9..144,500;0,9..144,600;0,9..144,650;1,9..144,500&family=IBM+Plex+Mono:wght@400;600&display=swap" rel="stylesheet">
<link rel="stylesheet" href="../site.css">
<script>
(() => {{
  try {{
    const here = location.pathname.split('/').filter(Boolean);
    const lang = here.find(p => ['en','pt','ja'].includes(p));
    if (lang) localStorage.setItem('mikasa-docs-lang', lang);
  }} catch (_) {{}}
}})();
</script>
</head>
<body>
<header class="nav">
  <div class="wrap nav-inner">
    <a class="brand" href="index.html">
      <img src="../assets/mikasa-bird.png" alt="" width="36" height="36">
      Mikasa
    </a>
    <nav class="nav-links" aria-label="Primary">
      {nav("home", ui("nav_home"), "index.html")}
      {nav("install", ui("nav_install"), "install.html")}
      {nav("language", ui("nav_language"), "language.html")}
      {nav("astra", ui("nav_astra"), "astra.html")}
      {nav("stdlib", ui("nav_stdlib"), "stdlib.html")}
      {nav("mui", ui("nav_mui"), "mui.html")}
      {nav("examples", ui("nav_examples"), "examples.html")}
    </nav>
    {lang_switcher(lang, page)}
  </div>
</header>
{body}
<footer class="footer">
  <div class="wrap footer-inner">
    <div class="mark">
      <img src="../assets/mikasa-bird.png" alt="">
      <span>{html.escape(ui("footer"))}</span>
    </div>
    <span>scarf {BRAND_RED}</span>
  </div>
</footer>
</body>
</html>
"""


def side_nav(modules: list[StdModule], active: str, lang: str) -> str:
    ui = lambda k: t(lang, k)

    def link(href: str, label: str, slug: str) -> str:
        cur = ' aria-current="page"' if active == slug else ""
        return f'<a href="{href}"{cur}>{html.escape(label)}</a>'

    links = [
        f"<h4>{html.escape(ui('guides'))}</h4>",
        link("install.html", ui("nav_install"), "install"),
        link("language.html", ui("nav_language"), "language"),
        link("astra.html", ui("nav_astra"), "astra"),
        link("mui.html", "MocidaUI", "mui"),
        link("examples.html", ui("nav_examples"), "examples"),
        f"<h4>{html.escape(ui('stdlib'))}</h4>",
        link("stdlib.html", ui("overview"), "stdlib"),
    ]
    for m in modules:
        links.append(link(f"std-{m.slug}.html", m.title, m.slug))
    return '<aside class="side">' + "\n".join(links) + "</aside>"


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    print(f"  wrote {path.relative_to(OUT)}")


def build_home(modules: list[StdModule], n_examples: int, lang: str) -> str:
    ui = lambda k: t(lang, k)
    n_fn = sum(len(m.functions) for m in modules)
    body = f"""
<main>
  <section class="wrap hero">
    <div class="reveal">
      <div class="eyebrow">{html.escape(ui("hero_eyebrow"))}</div>
      <div class="ribbon"></div>
      <h1>{html.escape(ui("hero_title"))}<br><span class="accent">Mikasa</span></h1>
      <p class="hero-lead">{html.escape(ui("hero_lead"))}</p>
      <div class="hero-actions">
        <a class="btn btn-primary" href="install.html">{html.escape(ui("hero_install"))}</a>
        <a class="btn btn-ghost" href="stdlib.html">{html.escape(ui("hero_stdlib").format(n=n_fn))}</a>
      </div>
    </div>
    <div class="hero-mark reveal" aria-hidden="true">
      <object class="bird-logo" type="image/svg+xml" data="../assets/mikasa-bird.svg" aria-label="Mikasa"></object>
    </div>
  </section>

  <section class="wrap section">
    <div class="section-head">
      <div>
        <div class="eyebrow">{html.escape(ui("map_eyebrow"))}</div>
        <h2>{html.escape(ui("map_title"))}</h2>
      </div>
    </div>
    <div class="split-2">
      <div class="panel reveal">
        <img src="../assets/mikasa-bird.png" alt="">
        <h3>mikasa</h3>
        <p>{md_inline(ui("mikasa_blurb"))}</p>
        <a class="chip" href="language.html">{html.escape(ui("lang_link"))}</a>
      </div>
      <div class="panel reveal">
        <img src="../assets/astra-logo.png" alt="">
        <h3>astra</h3>
        <p>{md_inline(ui("astra_blurb"))}</p>
        <a class="chip" href="astra.html">{html.escape(ui("astra_link"))}</a>
      </div>
    </div>
  </section>

  <section class="wrap section">
    <div class="section-head">
      <div>
        <div class="eyebrow">{html.escape(ui("explore_eyebrow"))}</div>
        <h2>{html.escape(ui("explore_title"))}</h2>
      </div>
    </div>
    <div class="cards">
      <a class="card reveal" href="stdlib.html">
        <h3>{html.escape(ui("card_stdlib"))}</h3>
        <p>{md_inline(ui("card_stdlib_p").format(n=len(modules)))}</p>
        <span class="chip">{html.escape(ui("chip_ref"))}</span>
      </a>
      <a class="card reveal" href="mui.html">
        <h3>{html.escape(ui("card_mui"))}</h3>
        <p>{md_inline(ui("card_mui_p"))}</p>
        <span class="chip">{html.escape(ui("chip_guide"))}</span>
      </a>
      <a class="card reveal" href="examples.html">
        <h3>{html.escape(ui("card_examples"))}</h3>
        <p>{md_inline(ui("card_examples_p").format(n=n_examples))}</p>
        <span class="chip">{html.escape(ui("chip_code"))}</span>
      </a>
    </div>
  </section>
</main>
"""
    return page_shell(ui("docs_title"), body, lang=lang, page="index.html", active="home")


def build_md_page(
    title: str, md: str, active: str, modules: list[StdModule], lang: str, page: str, *, note: bool = False
) -> str:
    note_html = f'<p class="tech-note">{html.escape(t(lang, "tech_en_note"))}</p>' if note else ""
    body = f"""
<main class="wrap docs-layout">
  {side_nav(modules, active, lang)}
  <article class="content">
    {note_html}
    {markdown_to_html(md)}
  </article>
</main>
"""
    return page_shell(title, body, lang=lang, page=page, active=active)


def build_stdlib_index(modules: list[StdModule], lang: str) -> str:
    ui = lambda k: t(lang, k)
    cards = []
    for m in modules:
        cards.append(
            f'<a class="module-card" href="std-{html.escape(m.slug)}.html">'
            f"<strong>{html.escape(m.title)}</strong>"
            f"<span>{len(m.functions)} {html.escape(ui('functions'))} · {html.escape(m.path.name)}</span></a>"
        )
    body = f"""
<main class="wrap docs-layout">
  {side_nav(modules, "stdlib", lang)}
  <article class="content">
    <div class="eyebrow">{html.escape(ui("chip_ref"))}</div>
    <div class="ribbon"></div>
    <h1>{html.escape(ui("stdlib_title"))}</h1>
    <p>{md_inline(ui("stdlib_lead"))}</p>
    <div class="module-grid">{"".join(cards)}</div>
  </article>
</main>
"""
    return page_shell(ui("stdlib_title"), body, lang=lang, page="stdlib.html", active="stdlib")


def doc_paras(doc: str) -> str:
    if not doc:
        return ""
    parts = []
    for chunk in re.split(r"\n\s*\n", doc):
        text = re.sub(r"\s*\n\s*", " ", chunk).strip()
        if text:
            parts.append(f'<p class="doc">{md_inline(text)}</p>')
    return "\n".join(parts)


def build_std_module(mod: StdModule, modules: list[StdModule], lang: str) -> str:
    ui = lambda k: t(lang, k)
    items = []
    for fn in mod.functions:
        ret_html = f'<span class="ret">{html.escape(fn.ret)}</span> ' if fn.ret else ""
        sig = (
            f'func {ret_html}<span class="fn">{html.escape(fn.name)}</span>'
            f"({html.escape(fn.args)})"
        )
        blob = f"{fn.name.lower()} {fn.doc.lower()}"
        items.append(
            f'<div class="api-item" data-name="{html.escape(blob)}">'
            f'<div class="sig">{sig}</div>{doc_paras(fn.doc)}</div>'
        )
    ph = html.escape(ui("filter_fns"))
    search = f"""
<input class="search" type="search" placeholder="{ph}" id="api-filter" autocomplete="off">
<script>
(() => {{
  const q = document.getElementById('api-filter');
  const items = [...document.querySelectorAll('.api-item')];
  q.addEventListener('input', () => {{
    const v = q.value.trim().toLowerCase();
    items.forEach(el => {{
      el.style.display = !v || el.dataset.name.includes(v) ? '' : 'none';
    }});
  }});
}})();
</script>
"""
    body = f"""
<main class="wrap docs-layout">
  {side_nav(modules, mod.slug, lang)}
  <article class="content">
    <div class="eyebrow">{html.escape(ui("module"))}</div>
    <div class="ribbon"></div>
    <h1>{html.escape(mod.title)}</h1>
    <p>{md_inline(mod.blurb)}</p>
    <p><code>{html.escape(str(mod.path.relative_to(ROOT)).replace(chr(92), '/'))}</code>
    · {len(mod.functions)} {html.escape(ui("functions"))}</p>
    {search}
    <div class="api-list">
      {"".join(items) if items else "<p>—</p>"}
    </div>
  </article>
</main>
"""
    return page_shell(
        f"{ui('stdlib_title')} · {mod.title}",
        body,
        lang=lang,
        page=f"std-{mod.slug}.html",
        active="stdlib",
    )


def build_examples(modules: list[StdModule], lang: str) -> str:
    ui = lambda k: t(lang, k)
    files = sorted(EXAMPLES.rglob("*.mika")) if EXAMPLES.is_dir() else []
    cards = []
    for f in files:
        rel = f.relative_to(EXAMPLES).as_posix()
        cards.append(
            f'<div class="example-card" title="examples/mikasa/{html.escape(rel)}">'
            f"{html.escape(rel)}</div>"
        )
    listing = "".join(cards) if cards else "<p>—</p>"
    body = f"""
<main class="wrap docs-layout">
  {side_nav(modules, "examples", lang)}
  <article class="content">
    <div class="eyebrow">{html.escape(ui("chip_code"))}</div>
    <div class="ribbon"></div>
    <h1>{html.escape(ui("examples_title"))}</h1>
    <p>{md_inline(ui("examples_lead"))}</p>
    <pre><code>astra run examples/mikasa/loops.mika
mikasa run examples/mikasa/loops.mika</code></pre>
    <div class="example-grid">{listing}</div>
  </article>
</main>
"""
    return page_shell(ui("examples_title"), body, lang=lang, page="examples.html", active="examples")


ROOT_REDIRECT = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Mikasa Docs</title>
<link rel="icon" href="assets/mikasa-bird.png" type="image/png">
<script>
(function () {
  var supported = ['en', 'pt', 'ja'];
  var saved = null;
  try { saved = localStorage.getItem('mikasa-docs-lang'); } catch (e) {}
  var nav = (navigator.language || navigator.userLanguage || 'en').toLowerCase();
  var lang = 'en';
  if (saved && supported.indexOf(saved) >= 0) lang = saved;
  else if (nav.indexOf('ja') === 0) lang = 'ja';
  else if (nav.indexOf('pt') === 0) lang = 'pt';
  var page = (location.hash || '').replace(/^#/, '') || 'index.html';
  if (page.indexOf('.html') < 0) page = 'index.html';
  location.replace(lang + '/' + page);
})();
</script>
<meta http-equiv="refresh" content="0; url=en/index.html">
</head>
<body>
<p><a href="en/index.html">English</a> · <a href="pt/index.html">Português</a> · <a href="ja/index.html">日本語</a></p>
</body>
</html>
"""


def generate() -> None:
    print("Mikasa docs generator")
    print(f"  root: {ROOT}")
    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir(parents=True)
    (OUT / "assets").mkdir()

    site_assets = SITE / "assets"
    for name in (
        "mikasa-icon.png",
        "mikasa-logo.png",
        "mikasa.png",
        "mikasa-bird.png",
        "mikasa-bird.svg",
        "astra-logo.png",
    ):
        for folder in (site_assets, ASSETS_SRC):
            src = folder / name
            if src.is_file():
                shutil.copy2(src, OUT / "assets" / name)
                break

    shutil.copy2(STATIC / "site.css", OUT / "site.css")

    modules = discover_std()
    n_fn = sum(len(m.functions) for m in modules)
    examples = list(EXAMPLES.rglob("*.mika")) if EXAMPLES.is_dir() else []
    print(f"  std modules: {len(modules)} · funcs: {n_fn} · examples: {len(examples)}")

    install_md = read_text(DOCS / "INSTALL.md") if (DOCS / "INSTALL.md").is_file() else "# Install\n"
    # fix asset paths for locale subfolders
    install_md = re.sub(r'src="assets/', 'src="../assets/', install_md)
    mui_md = read_text(DOCS / "mui.md") if (DOCS / "mui.md").is_file() else "# MUI\n"

    write(OUT / "index.html", ROOT_REDIRECT)

    for lang in LANGS:
        base = OUT / lang
        write(base / "index.html", build_home(modules, len(examples), lang))
        write(
            base / "install.html",
            build_md_page("Install", install_md, "install", modules, lang, "install.html", note=True),
        )
        write(
            base / "language.html",
            build_md_page(t(lang, "nav_language"), LANGUAGE_MD[lang], "language", modules, lang, "language.html"),
        )
        astra = ASTRA_MD[lang]
        write(
            base / "astra.html",
            build_md_page("Astra", astra, "astra", modules, lang, "astra.html"),
        )
        write(
            base / "mui.html",
            build_md_page("MocidaUI", mui_md, "mui", modules, lang, "mui.html", note=True),
        )
        write(base / "stdlib.html", build_stdlib_index(modules, lang))
        for m in modules:
            write(base / f"std-{m.slug}.html", build_std_module(m, modules, lang))
        write(base / "examples.html", build_examples(modules, lang))

    write(
        OUT / "meta.json",
        "{\n"
        f'  "modules": {len(modules)},\n'
        f'  "functions": {n_fn},\n'
        f'  "examples": {len(examples)},\n'
        f'  "langs": {list(LANGS)!r},\n'
        f'  "brand": {{"red": "{BRAND_RED}"}}\n'
        "}\n",
    )
    print(f"Done → {OUT}")


def serve(port: int = 8766) -> None:
    class Handler(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *a, **k):
            super().__init__(*a, directory=str(OUT), **k)

        def log_message(self, fmt, *args):
            sys.stderr.write("%s - %s\n" % (self.address_string(), fmt % args))

    url = f"http://127.0.0.1:{port}/"
    print(f"Serving {OUT} at {url}")
    webbrowser.open(url)
    with socketserver.TCPServer(("127.0.0.1", port), Handler) as httpd:
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            print("\nstopped")


def main() -> None:
    ap = argparse.ArgumentParser(description="Generate Mikasa docs site")
    ap.add_argument("--serve", action="store_true")
    ap.add_argument("--port", type=int, default=8766)
    args = ap.parse_args()
    generate()
    if args.serve:
        serve(args.port)


if __name__ == "__main__":
    main()
