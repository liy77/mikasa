"""Render the social preview art from SVG, using Mikasa's existing bird.
Run with Inkscape and Pillow installed; neither is required at site build time.
"""
from pathlib import Path
from tempfile import TemporaryDirectory
from xml.sax.saxutils import escape
from PIL import Image
import base64
import re
import subprocess

ASSETS = Path(__file__).resolve().parent / "assets"
BIRD = base64.b64encode((ASSETS / "mikasa-bird.png").read_bytes()).decode("ascii")
SILHOUETTE = re.search(r'\sd="([MLZ0-9 .-]+)"', (ASSETS / "mikasa-bird-mask.svg").read_text()).group(1)
# Each card is restrained, with a single logo and no synthetic benchmark numbers.
CARDS = {
    "home": ("NATIVE-FIRST PROGRAMMING LANGUAGE", ["Small syntax.", "Native code."],
             ["Compile with Astra AOT.", "Standalone Linux ELF and Windows PE."], "ASTRA  /  NATIVE AOT", "MIKASA"),
    "docs-en": ("MIKASA DOCUMENTATION", ["Learn Mikasa.", "Build native."],
                ["Language, libraries and Astra AOT.", "Guides and API reference, in one place."], "GUIDES  /  REFERENCE", "EN"),
    "docs-pt-br": ("DOCUMENTAÇÃO MIKASA", ["Aprenda Mikasa.", "Crie nativamente."],
                   ["Linguagem, bibliotecas e Astra AOT.", "Guias e referência de APIs."], "GUIAS  /  REFERÊNCIA", "PT-BR"),
    "benchmarks-en": ("MIKASA  /  PERFORMANCE", ["Benchmarks.", "Reproducible."],
                      ["Compile time, runtime and binary size.", "Methods, measurements and source code."], "MEASURE  /  VERIFY", "EN"),
    "benchmarks-pt-br": ("MIKASA  /  DESEMPENHO", ["Medições de", "desempenho."],
                         ["Compilação, execução e tamanho dos binários.", "Metodologia, resultados e código-fonte."], "MEDIR  /  VERIFICAR", "PT-BR"),
}

def text(x, y, value, size, fill, weight=400, extra=""):
    return f'<text x="{x}" y="{y}" fill="{fill}" font-family="DejaVu Sans, sans-serif" font-size="{size}" font-weight="{weight}" {extra}>{escape(value)}</text>'

def render(key, card):
    kicker, title, lines, footer, language = card
    size = 66 if key == "docs-pt-br" else 73
    # Actual exterior path, with a small inset removing the paper fringe.
    return f'''<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1200" height="630" viewBox="0 0 1200 630">
<defs>
  <linearGradient id="bg" x2="1" y2="1"><stop stop-color="#101117"/><stop offset="1" stop-color="#08090d"/></linearGradient>
  <radialGradient id="glow"><stop stop-color="#8d162d" stop-opacity=".29"/><stop offset="1" stop-color="#8d162d" stop-opacity="0"/></radialGradient>
  <pattern id="grid" width="36" height="36" patternUnits="userSpaceOnUse"><path d="M36 0H0V36" fill="none" stroke="#d6d5e7" stroke-opacity=".055"/></pattern>
  <path id="silhouette" d="{SILHOUETTE}"/>
  <clipPath id="bird"><use xlink:href="#silhouette"/></clipPath>
  <mask id="matte" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024">
    <use xlink:href="#silhouette" fill="#fff" stroke="#000" stroke-width="2.5" stroke-linejoin="round"/>
  </mask>
</defs>
<rect width="1200" height="630" fill="url(#bg)"/>
<rect x="710" y="30" width="456" height="570" fill="url(#grid)" opacity=".8"/>
<ellipse cx="970" cy="310" rx="345" ry="320" fill="url(#glow)"/>
<rect x="24" y="24" width="1152" height="582" rx="18" stroke="#383947" stroke-width="1.5" fill="none"/>
<path d="M73 122H1127M73 514H1127" stroke="#363641"/>
<path d="M74 122H153" stroke="#ff5269" stroke-width="3"/>
<circle cx="960" cy="307" r="170" stroke="#878699" stroke-opacity=".19" fill="none"/>
<circle cx="960" cy="307" r="207" stroke="#878699" stroke-opacity=".12" fill="none"/>
<path d="M960 81v38M960 495v19M729 307h23M1168 307h-19" stroke="#8e8b9c" stroke-opacity=".29"/>
<g transform="translate(680 48) scale(.54)" clip-path="url(#bird)" mask="url(#matte)">
  <image width="1024" height="1024" xlink:href="data:image/png;base64,{BIRD}"/>
</g>
<rect x="74" y="67" width="11" height="35" rx="3" fill="#ff536d"/>
{text(101,94,"Mikasa",31,"#f8f8fb",700)}
{text(1125,93,language,17,"#a8a8b7",700,'text-anchor="end" letter-spacing="2"')}
{text(74,168,kicker,18,"#ff7388",700,'letter-spacing="2"')}
{text(70,259,title[0],size,"#f7f7fa",700)}
{text(70,340,title[1],size,"#f7f7fa",700)}
{text(74,399,lines[0],23,"#c2c2cf",400)}
{text(74,433,lines[1],23,"#c2c2cf",400)}
<rect x="73" y="544" width="10" height="10" rx="5" fill="#ff536d"/>
{text(97,555,footer,17,"#b3b3c2",700,'letter-spacing="1.5"')}
{text(1126,555,"liy77.github.io/mikasa",17,"#9696a6",400,'text-anchor="end"')}
</svg>'''

if __name__ == "__main__":
    with TemporaryDirectory() as temp:
        for key, card in CARDS.items():
            svg = Path(temp) / f"social-{key}.svg"
            svg.write_text(render(key, card), encoding="utf8")
            target = ASSETS / ("social-" + key + ".png")
            subprocess.run(["inkscape", str(svg), "--export-type=png",
                            f"--export-filename={target}"], check=True)
            with Image.open(target) as image:
                palette = image.convert("RGB").quantize(colors=256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
            palette.save(target, optimize=True)
