#!/usr/bin/env python3
"""Render exact snippets from CLI receipts as compact terminal-style PNGs.
Requires Pillow. These are output visualizations, not simulated UI screenshots.
"""
import json
from pathlib import Path
import textwrap
from PIL import Image, ImageDraw, ImageFont
ROOT=Path(__file__).resolve().parents[1]
r=json.loads((ROOT/"docs/cli-example-results.json").read_text(encoding="utf-8"))
selected=("mikasa init","mikasa install","mikasa build","mikasa test","mikasa rust bind","mikasa prepare","astra native-hosted-json")
font_path="/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
bold_path="/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"
regular=ImageFont.truetype(font_path,24)
bold=ImageFont.truetype(bold_path,24)
small=ImageFont.truetype(font_path,18)
for key in selected:
    receipt=r["results"].get(key)
    if not receipt or receipt["state"] not in ("passed","expected-diagnostic"):
        continue
    lines=[]
    for step in receipt["steps"]:
        lines.extend((part,"#80e1d2",bold) for part in textwrap.wrap("$ "+step["command"],width=77,break_long_words=True))
        for line in step["stdout"].splitlines():
            lines.extend((part,"#d8dee9",regular) for part in textwrap.wrap(line,width=78,break_long_words=True) or [""])
    for file in receipt.get("artifacts",[]):
        if "bytes" in file:
            size=file["bytes"]
            human=f"{size:,} B" if size < 1024 else f"{size/1024:.2f} KiB" if size<1024**2 else f"{size/1024**2:.2f} MiB"
            lines.append((file["path"]+"  "+human,"#a5d6a7",regular))
    if len(lines)>15:lines=lines[:14]+[("…","#9ca3af",small)]
    height=128+len(lines)*34
    img=Image.new("RGB",(1200,height),"#090d14")
    d=ImageDraw.Draw(img)
    d.rounded_rectangle((18,18,1182,height-18),26,fill="#141c26",outline="#3a4b60",width=2)
    for i,color in enumerate(("#f87171","#fbbf24","#34d399")):
        x=44+i*24; d.ellipse((x,40,x+13,53),fill=color)
    d.text((128,33),"MIKASA  /  "+key,fill="#d8dee9",font=bold)
    d.text((890,38),"CLI LOG",fill="#8da9c4",font=small)
    d.line((37,70,1163,70),fill="#3a4b60",width=2)
    y=88
    for line,color,face in lines:
        d.text((44,y),line,fill=color,font=face);y+=34
    img.save(ROOT/"site/assets"/("cli-"+key.replace(" ","-")+".png"),optimize=True)
