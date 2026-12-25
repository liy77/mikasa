#!/usr/bin/env python3
"""Render a gallery of actual @image codec outputs. Run the Mikasa fixture first."""
import argparse, hashlib, json
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont
p=argparse.ArgumentParser(description=__doc__)
p.add_argument("directory",type=Path)
p.add_argument("--png",type=Path,default=Path("site/assets/native-image-codec-showcase.png"))
p.add_argument("--receipt",type=Path,default=Path("docs/image-codec-showcase.json"))
a=p.parse_args()
checks=(a.directory/"checks.txt").read_text().splitlines()
if checks != ["true"]*6: raise ValueError("expected six passing codec fixture checks")
files=["showcase.png","showcase.jpg","showcase.webp","showcase.tiff","showcase.qoi"]
font=ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",28)
small=ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",19)
img=Image.new("RGB",(1200,650),"#0d1118")
d=ImageDraw.Draw(img)
d.text((38,26),"MIKASA  /  @image",font=font,fill="#f4f4f5")
d.text((697,40),"SVG → PNG / JPEG / WEBP / TIFF / QOI",font=small,fill="#8ab1c4")
records=[]
for i,name in enumerate(files):
    f=a.directory/name
    raw=f.read_bytes()
    with Image.open(f) as rendered:
        rgba=rendered.convert("RGBA")
        if rgba.size!=(320,180): raise ValueError(f"{name}: unexpected dimensions")
    x=32+(i%3)*390;y=96+(i//3)*276
    d.rounded_rectangle((x,y,x+356,y+251),18,fill="#17212d",outline="#334358")
    for row in range(0,180,12):
        for col in range(0,320,12):
            d.rectangle((x+18+col,y+14+row,x+17+min(col+12,320),y+13+min(row+12,180)),fill="#59616e" if (row//12+col//12)%2 else "#8c98a7")
    img.paste(rgba,(x+18,y+14),rgba.getchannel("A"))
    d.text((x+18,y+201),f.suffix[1:].upper(),font=font,fill="#f0f4f8")
    d.text((x+18,y+230),f"{len(raw)/1024:.2f} KiB",font=small,fill="#9bdcc5")
    records.append({"file":name,"bytes":len(raw),"sha256":hashlib.sha256(raw).hexdigest(),"width":320,"height":180})
pX,pY=32+2*390,96+276
d.rounded_rectangle((pX,pY,pX+356,pY+251),18,fill="#17212d",outline="#334358")
d.text((pX+20,pY+45),"320 × 180",font=font,fill="#f0f4f8")
d.text((pX+20,pY+89),"SVG → RGBA8",font=small,fill="#9bdcc5")
d.text((pX+20,pY+130),"AOT / native-services",font=small,fill="#d2dbe9")
d.text((pX+20,pY+170),"6 / 6 ✓",font=small,fill="#9bdcc5")
img.save(a.png,optimize=True)
a.receipt.write_text(json.dumps({"fixture":"examples/native/image_codec_showcase.mika","route":"Linux x86-64 hosted Native AOT","width":320,"height":180,"checks":checks,"results":records},indent=2)+"\n")
