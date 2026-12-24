"""Compile complete MocidaUI document views to semantic, responsive Web pages."""
from html import escape
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
# The document backend retains HTML landmarks, inline semantics and keyboard
# behavior. A view is lowered through mui-syntax before any body is emitted.
TAGS = dict(pair.split(':') for pair in """
Document:body Header:header Footer:footer Main:main Sidebar:aside Navigation:nav
Article:article Section:section Heading:h1 Title:h2 Subtitle:h3 Heading4:h4 Heading5:h5 Heading6:h6
VStack:div HStack:div Grid:div ZStack:div Paragraph:p Link:a Image:img Video:video
Picture:picture Source:source Figure:figure Caption:figcaption CodeBlock:pre Code:code
Span:span Bold:b Strong:strong Emphasis:em Italic:i Small:small Mark:mark
LineBreak:br Divider:hr List:ul NumberedList:ol ListItem:li DefinitionList:dl
Term:dt Definition:dd Table:table TableHeader:thead TableBody:tbody TableFoot:tfoot
Row:tr ColumnHeader:th Cell:td TableCaption:caption Columns:colgroup Column:col
Button:button TextField:input Label:label Form:form Output:output Quote:blockquote
Details:details Summary:summary Keyboard:kbd Time:time Subscript:sub Superscript:sup
Variable:var Sample:samp Strike:s Del:del Insert:ins WordBreak:wbr Abbreviation:abbr
Vector:svg Path:path Circle:circle Rectangle:rect Group:g Line:line Use:use
Map:map Area:area Frame:iframe Object:object Param:param Canvas:canvas
Address:address Select:select Option:option TextArea:textarea Template:template
NoScript:noscript Underline:u Center:center Size:font Marquee:marquee
""".split())
NAMES = {v:k for k,v in TAGS.items()}
VOID = set('br hr img source input wbr area param col'.split())
# Keep code examples (including literal interpolation) inert in the .mui source.
def literal(s):
    return json.dumps(s, ensure_ascii=False).replace('$',r'\x24').replace('#',r'\x23')

def prop(name):
    if name == "for": return "htmlFor"
    return name.replace('_','__').replace('-','_h').replace(':','_c').replace('.','_d')

def attribute(name):
    if name == "htmlFor": return "for"
    return re.sub(r'_([_hcd])',lambda m:{'_':'_','h':'-','c':':','d':'.'}[m[1]],name)

class Importer(HTMLParser):
    """Import authored articles, code samples, API symbols and link metadata."""
    def __init__(self):
        super().__init__()
        self.nodes = []
        self.parents = []
        self.scripts = []
        self.stack = self.nodes

    def handle_starttag(self, tag, attrs):
        attrs = {k:v or '' for k,v in attrs}
        if tag in ('script','style'):
            self.scripts.append([self.get_starttag_text(), '', '</'+tag+'>'])
            self.stack.append(['Behavior', {}, str(len(self.scripts)-1), []])
            return
        name = NAMES[tag]
        classes = set(attrs.get('class','').split())
        if tag == 'div':
            if classes & {'links','row','actions','nav-inner','header-inner','hero-actions','footer-inner','live','counter'}:
                name = 'HStack'
            elif classes & {'sky','art','hero-mark','trail'}:
                name = 'ZStack'
            elif classes & {'materials','cards','docs-layout','benchmark-rows','grid'}:
                name = 'Grid'
            else:
                name = 'VStack'
        child = [name, {prop(k):v for k,v in attrs.items()}, None, []]
        self.stack.append(child)
        if tag not in VOID:
            self.parents.append((tag,self.stack))
            self.stack = child[3]

    def handle_endtag(self, tag):
        if tag in VOID or tag in ('script','style'):
            return
        if not any(name == tag for name,_ in self.parents):
            return
        while self.parents:
            name, self.stack = self.parents.pop()
            if name==tag:
                break

    def handle_data(self, data):
        if self.cdata_elem:
            self.scripts[-1][1] += data
        elif data:
            self.stack.append(['Text',{},data,[]])

def source(node, level=1):
    name, props, label, children = node
    args = [] if label is None else [literal(label)]
    args += [k+': '+literal(v) for k,v in props.items()]
    line = '  '*level + name+'('+', '.join(args)+')'
    if not children:
        return line
    return line+' {\n'+'\n'.join(source(c,level+1) for c in children)+'\n'+'  '*level+'}'

def render(node, behaviors):
    name, props, label, children = node
    if name=='Behavior':
        return ''.join(behaviors[int(label)])
    if name=='Text':
        return escape(label,quote=False)
    tag = TAGS[name]
    if name in ('VStack','HStack','Grid','ZStack'):
        props['data_hmui_hlayout'] = name
    attrs = ''.join(' '+attribute(k)+'="'+escape(v)+'"' for k,v in props.items())
    if tag=='svg':
        attrs = attrs.replace(' viewbox=', ' viewBox=')
    start = '<'+tag+attrs+'>'
    if tag in VOID:
        return start
    return start+''.join(render(c,behaviors) for c in children)+'</'+tag+'>'

def parse(page, parser):
    parser.stdin.write(json.dumps(page,ensure_ascii=False)+'\n')
    parser.stdin.flush()
    parsed = json.loads(parser.stdout.readline())
    if isinstance(parsed,dict):
        raise ValueError(parsed)
    return parsed

def guide_layout(tree, parser):
    # One responsive shell for authored and generated guides. Native details
    # makes the mobile navigation and table of contents usable without JS.
    def find(node, name):
        if node[0] == name: return node
        for child in node[3]:
            result = find(child,name)
            if result is not None: return result
    def by_class(node, name):
        if name in node[1].get('class','').split(): return node
        for child in node[3]:
            result = by_class(child,name)
            if result is not None: return result
    def text_content(node):
        return (node[2] or '') + ''.join(text_content(c) for c in node[3])
    def set_text(node, value):
        node[3][:] = [['Text',{},value,[]]]
    main = find(tree,'Main')
    if not main or 'docs-layout' not in main[1].get('class','').split():
        return
    layout = parse((HERE.parent/'views/Guide.mui').read_text(encoding='utf8'),parser)
    original_sidebar, sidebar = find(main,'Sidebar'), find(layout,'Sidebar')
    article, destination = find(main,'Article'), find(layout,'Article')
    if any(node is None for node in (original_sidebar,sidebar,article,destination)):
        raise ValueError('Missing guide landmarks')
    sidebar[1].update(original_sidebar[1])
    guide_body = by_class(sidebar,'guide-body')
    guide_body[3].extend(original_sidebar[3])
    guide_nav = find(guide_body,'Navigation')
    current = next((c for c in guide_nav[3] if c[0]=='Link' and c[1].get('aria_hcurrent')=='page'),None)
    guide_nav[1]['class']='docs-guide-list'
    label = by_class(guide_body,'docs-nav-label')
    heading = find(article,'Heading')
    set_text(by_class(sidebar,'guide-summary-label'), text_content(label).strip() if label else 'Documentation')
    set_text(by_class(sidebar,'guide-summary-current'), text_content(current or heading).strip() if (current or heading) else '')
    destination[1].update(article[1])
    destination[3].extend(article[3])
    def enhance(node):
        for index, child in enumerate(node[3]):
            classes=child[1].get('class','').split()
            if child[0]=='Navigation' and 'docs-toc' in classes:
                title=child[1].get('aria_hlabel','On this page')
                node[3][index]=['Details',{'class':'page-toc'},None,[
                    ['Summary',{'class':'page-toc-summary'},None,[
                        ['Text',{},title,[]],['Span',{'class':'docs-chevron','aria_hhidden':'true'},None,[]]]],
                    child]]
            elif child[0]=='Table' and 'table-scroll' not in node[1].get('class','').split():
                node[3][index]=['VStack',{'class':'table-scroll','tabindex':'0'},None,[child]]
            else:
                enhance(child)
    enhance(destination)
    tree[1]['class']=('docs-page '+tree[1].get('class','')).strip()
    main[:] = layout

def home(root, parser):
    path = root/'index.html'
    page = (HERE.parent/'views/Home.mui').read_text(encoding='utf8')
    layout = parse(page,parser)
    content = render(layout,[])
    shell = path.read_text(encoding='utf8')
    marker = '<!-- Compiled from views/Home.mui -->'
    if marker not in shell:
        raise ValueError('Missing home mount')
    path.write_text(shell.replace(marker,content),encoding='utf8')

def compile_page(file, parser):
    original = file.read_text(encoding='utf8')
    start = re.search(r'<body\b[^>]*>',original,re.I)
    if not start:
        start = re.search(r'<(?:header|main)\b',original,re.I)
        if not start:
            raise ValueError('Missing document body')
        original = original[:start.start()]+'</head><body>'+original[start.start():]
        start = re.search(r'<body>',original)
    head = original[:start.start()]
    body = re.split(r'</(?:body|html)>',original[start.start():],maxsplit=1,flags=re.I)[0]
    ui = Importer()
    ui.feed(body+'</body>')
    ui.close()
    tree = ui.nodes[0]
    if len(ui.nodes)!=1 or tree[0]!='Document':
        raise ValueError('Expected one Document root')
    guide_layout(tree,parser)
    page = 'view Page() {\n'+source(tree)+'\n}\n'
    parsed = parse(page,parser)
    if parsed!=tree:
        def check(a,b):
            if a[:3]!=b[:3] or len(a[3])!=len(b[3]):
                raise ValueError(f'Changed component: {a[:3]!r} vs {b[:3]!r}')
            for left,right in zip(a[3],b[3]):
                check(left,right)
        check(tree,parsed)
    target = file.with_suffix('.page.mui')
    target.write_text(page,encoding='utf8')
    parsed[1]['data_hmui_hview']='Page'
    route = '<link rel="alternate" type="text/x-mocida" href="'+target.name+'">'
    head = head.replace('</head>',route+'\n</head>')
    file.write_text(head+render(parsed,ui.scripts)+'</html>\n',encoding='utf8')

def build(root, home_only=False):
    count=0
    with subprocess.Popen(['node',str(HERE/'compile.mjs')],stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE,text=True,encoding='utf8') as parser:
        try:
            if home_only:
                home(root,parser)
                return
            for file in sorted(root.rglob('*.html')):
                if file.with_suffix('.page.mui').exists():
                    continue
                try:
                    compile_page(file,parser)
                except Exception as exc:
                    raise ValueError(str(file)+': '+str(exc)[:400]) from exc
                count+=1
        finally:
            parser.stdin.close()
    print(f'MocidaUI compiled {count} pages in {root}')

if __name__=='__main__':
    build(Path(sys.argv[1]), '--home' in sys.argv)
