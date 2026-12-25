"""Build a compact locale-specific search corpus from the final rendered docs.

The HTML is the source of truth: no invented snippets, guessed anchors, or
manual registry of guides. Keep preformatted code text intact across syntax
highlight spans and exclude navigation/interactive chrome from the corpus.
"""
from hashlib import sha256
from html import escape
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import sys
from urllib.parse import quote

VOID = set('area base br col embed hr img input link meta param source track wbr'.split())
BLOCK = set('address article aside blockquote br caption dd details div dl dt figcaption figure footer form h1 h2 h3 h4 h5 h6 header hr li main ol p pre section summary table tbody td th thead tr ul'.split())
SKIP = set('nav script style template button svg canvas iframe noscript'.split())
SKIP_CLASSES = {'breadcrumbs', 'page-toc', 'docs-toc', 'code-toolbar', 'code-actions', 'copy-button', 'comparison-controls', 'guide-search'}
HEADINGS = set('h1 h2 h3 h4 h5 h6'.split())
LOCALES = ('en', 'pt-br')
MAX_INDEX_BYTES = 5 * 1024 * 1024  # uncompressed, per locale; fail instead of hiding text
MAX_SECTION_CHARS = 200_000


def clean(text):
    return ' '.join(text.split())


class Document(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack = []
        self.article_depth = None
        self.guide_depth = None
        self.skip_depth = None
        self.label_depth = None
        self.label = []
        self.title = []
        self.title_depth = None
        self.heading = None
        self.heading_depth = None
        self.page_title = ''
        self.anchor = ''
        self.section = ''
        self.body = []
        self.sections = []
        self.ids = set()
        self.lang = ''
        self.found = False

    def flush(self):
        text = clean(''.join(self.body))
        if self.section or text:
            if len(text) > MAX_SECTION_CHARS:
                raise ValueError('Search section exceeds corpus size limit: ' + self.section)
            self.sections.append([self.anchor, self.section, text])
        self.body.clear()

    def handle_starttag(self, tag, values):
        attrs = {k: v or '' for k, v in values}
        classes = set(attrs.get('class', '').split())
        if 'id' in attrs:
            self.ids.add(attrs['id'])
        if tag == 'html':
            self.lang = attrs.get('lang', '').lower()
        depth = len(self.stack)
        if tag == 'title':
            self.title_depth = depth
        if tag == 'nav' and 'docs-guide-list' in classes:
            self.guide_depth = depth
        if self.guide_depth is not None and tag == 'a' and attrs.get('aria-current') == 'page':
            self.label_depth = depth
        if tag == 'article' and 'prose' in classes and self.article_depth is None:
            self.article_depth = depth
            self.found = True
        elif self.article_depth is not None:
            if self.skip_depth is None and (tag in SKIP or classes & SKIP_CLASSES or attrs.get('aria-hidden') == 'true' or 'data-search-ignore' in attrs):
                if tag not in VOID:
                    self.skip_depth = depth
            elif self.skip_depth is None:
                if tag in HEADINGS and self.heading is None:
                    self.flush()
                    self.heading = [tag, attrs.get('id', ''), []]
                    self.heading_depth = depth
                elif tag in BLOCK and self.heading is None:
                    self.body.append(' ')
        if tag not in VOID:
            self.stack.append(tag)

    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag, attrs)
        if tag not in VOID:
            self.handle_endtag(tag)

    def handle_data(self, data):
        if self.title_depth is not None:
            self.title.append(data)
        if self.label_depth is not None:
            self.label.append(data)
        if self.article_depth is not None and self.skip_depth is None:
            if self.heading is not None:
                self.heading[2].append(data)
            else:
                self.body.append(data)

    def handle_endtag(self, tag):
        if tag in VOID or tag not in self.stack:
            return
        # HTML produced by the document compiler is balanced; still tolerate
        # harmless implicitly closed tags in hand-authored legacy pages.
        depth = len(self.stack) - 1 - self.stack[::-1].index(tag)
        del self.stack[depth:]
        if self.title_depth is not None and depth <= self.title_depth:
            self.title_depth = None
        if self.label_depth is not None and depth <= self.label_depth:
            self.label_depth = None
        if self.guide_depth is not None and depth <= self.guide_depth:
            self.guide_depth = None
        if self.skip_depth is not None:
            if depth <= self.skip_depth:
                self.skip_depth = None
            else:
                return
        if self.heading_depth is not None and depth <= self.heading_depth:
            tag, anchor, pieces = self.heading
            self.section = clean(''.join(pieces))
            if tag == 'h1' and not self.page_title:
                self.page_title = self.section
            # A missing ID may use the preceding real anchor (or page itself).
            # Never derive an anchor from a title that may not exist in HTML.
            if anchor:
                self.anchor = anchor
            self.heading = None
            self.heading_depth = None
        elif self.article_depth is not None and tag in BLOCK and self.heading is None:
            self.body.append(' ')
        if self.article_depth is not None and depth <= self.article_depth:
            self.flush()
            self.article_depth = None


def route_for(root, file):
    rel = file.relative_to(root).as_posix()
    if rel.endswith('/index.html'):
        rel = rel[:-len('index.html')]
    return '/mikasa/' + quote(rel, safe='/')


def build(root):
    pages = {lang: [] for lang in LOCALES}
    sections = {lang: [] for lang in LOCALES}
    targets = {lang: [] for lang in LOCALES}
    for file in sorted((root / 'docs').rglob('*.html')):
        html = file.read_text(encoding='utf8')
        parsed = Document()
        parsed.feed(html)
        parsed.close()
        if not parsed.found:
            continue
        lang = 'pt-br' if parsed.lang.startswith('pt') else 'en'
        route = route_for(root, file)
        title = parsed.page_title or clean(''.join(parsed.title))
        if not title or not parsed.sections:
            continue
        aliases = clean(' '.join([clean(''.join(parsed.label)), file.parent.name.replace('-', ' '), file.stem if file.stem != 'index' else '']))
        page_id = len(pages[lang])
        pages[lang].append([route, title, aliases])
        for anchor, section, text in parsed.sections:
            if anchor and anchor not in parsed.ids:
                raise ValueError(f'{file}: search anchor does not exist {anchor!r}')
            if not text and not section:
                continue
            sections[lang].append([page_id, anchor, section, text])
        targets[lang].append(file)
    for lang in LOCALES:
        data = json.dumps({'version': 1, 'locale': lang, 'pages': pages[lang], 'sections': sections[lang]}, ensure_ascii=False, separators=(',', ':')).encode('utf8')
        if len(data) > MAX_INDEX_BYTES:
            raise ValueError(f'Search index {lang}: {len(data)} bytes exceed {MAX_INDEX_BYTES}; partition corpus rather than truncating content')
        name = f'guide-search-{lang}-{sha256(data).hexdigest()[:12]}.json'
        (root / 'assets' / name).write_bytes(data)
        meta = f'<meta name="mikasa-doc-search" content="/mikasa/assets/{escape(name)}">\n'
        for file in targets[lang]:
            html = file.read_text(encoding='utf8')
            html = re.sub(r'<meta name="mikasa-doc-search" content="[^"<>]*">\n?', '', html)
            if '</head>' not in html:
                raise ValueError(f'{file}: missing HTML head for search index')
            file.write_text(html.replace('</head>', meta + '</head>', 1), encoding='utf8')
        print(f'Search index {lang}: {len(pages[lang])} guides, {len(sections[lang])} sections, {len(data)} bytes')


if __name__ == '__main__':
    build(Path(sys.argv[1]))
