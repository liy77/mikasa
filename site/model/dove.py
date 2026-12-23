"""Generate the Mikasa dove. Run from the repo root:
blender --background --factory-startup --python site/model/dove.py -- model.blend
"""
import bpy
import math
from math import sin, cos, pi, sqrt, exp
from pathlib import Path
import struct
import sys

bpy.ops.wm.read_factory_settings(use_empty=True)
scene=bpy.context.scene
scene.unit_settings.system='NONE'
root=Path(__file__).resolve().parents[1]
out=root/'assets'/'flight.bin'
records=bytearray()
faces=[]
materials={}
def mat(rgb):
    if rgb not in materials:
        m=bpy.data.materials.new('Dove %02x%02x%02x'%rgb)
        m.diffuse_color=tuple((n/255)**2.2 for n in rgb)+(1,)
        materials[rgb]=m
    return materials[rgb]

def patch(name,n,m,fn,color,part,cyclic=False):
    # Model coordinates are forward, down, toward camera. Convert to Blender Z up.
    pts=[]
    uv=[]
    for i in range(n+1):
        for j in range(m if cyclic else m+1):
            x,y,z=fn(i/n,j/m)
            pts.append(((x-320)/100,-z/100,(240-y)/100))
            uv.append((i/n,j/m))
    quads=[]
    width=m if cyclic else m+1
    for i in range(n):
        for j in range(m):
            a=i*width+j
            b=i*width+(j+1)%width
            quads.append((a,b,b+width,a+width))
    mesh=bpy.data.meshes.new(name)
    mesh.from_pydata(pts,[],quads)
    mesh.update()
    obj=bpy.data.objects.new(name,mesh)
    scene.collection.objects.link(obj)
    obj.data.materials.append(mat(color))
    for f in mesh.polygons:
        f.use_smooth=True
    # Smooth normals are exported once. The WebGPU vertex shader poses these
    # vertices on the wing, cloth and tail curves each animation frame.
    offset=len(records)//24
    for v,(s,t) in zip(mesh.vertices,uv):
        x,y,z=v.co
        a,b,c=v.normal
        records.extend(struct.pack('<3f4b4B2H',320+100*x,240-100*z,-100*y,
                        round(127*a),round(-127*c),round(-127*b),part,
                        *color,255,round(65535*s),round(65535*t)))
    for a,b,c,d in quads:
        faces.extend(offset+x for x in (a,b,c,a,c,d))

def curve(knots,u):
    x=min(len(knots)-1.000001,u*(len(knots)-1))
    i=int(x)
    t=x-i
    a,b,c,d=[knots[max(0,min(len(knots)-1,i+k))] for k in (-1,0,1,2)]
    return [0.5*(2*k+(l-j)*t+(2*j-5*k+4*l-h)*t*t+(3*k-j-3*l+h)*t**3)
            for j,k,l,h in zip(a,b,c,d)]

def profile(name,knots,rgb,part,n=32,m=18):
    def section(u,v):
        x,top,bottom,width=curve(knots,u)
        return x,(top+bottom)/2+(bottom-top)*.5*cos(v*2*pi),width*sin(v*2*pi)
    patch(name,n,m,section,rgb,part,True)

white=(249,248,245)
# A continuous surface from the rump through the keel, neck and forehead.
body_knots=[
    (205,293,294,.3),(227,275,306,14),(259,249,318,31),
    (305,224,330,50),(348,218,333,58),(383,217,327,59),
    (412,207,315,54),(431,180,298,47),(448,155,275,42),
    (468,144,244,39),(490,146,216,33),(506,155,202,23),
    (516,168,193,12),(519,181,182,.4)]
profile('Breast, neck and head',body_knots,white,0,100,60)
profile('Beak • upper',[(499,171,193,10),(516,175,189,12),(536,181,188,6),
                       (554,186,190,.8)],(230,163,128),1,19,16)
profile('Beak • lower',[(503,189,201,9),(520,190,197,9),(537,189,194,5),
                       (552,189,191,.6)],(199,128,107),1,15,12)
def ball(name,center,radii,rgb,part,n=16):
    x,y,z=center
    a,b,c=radii
    def sample(u,v):
        t=(u-.5)*(pi-.004)
        return x+a*sin(t),y+b*cos(t)*cos(2*pi*v),z+c*cos(t)*sin(2*pi*v)
    patch(name,n,2*n,sample,rgb,part,True)
for side in (1,-1):
    sign=lambda z:side*z
    ball('Eye ring',(489,177,sign(32)),(9,8.4,4),(200,166,152),1,10)
    ball('Iris',(489,177,sign(34)),(7.8,7.7,5),(61,36,36),2,12)
    ball('Pupil',(490,176.4,sign(37.2)),(5.8,6,3.5),(16,13,25),2,10)
    ball('Catchlight',(491,174,sign(40.3)),(1.7,1.7,1),white,3,5)
    ball('Cere',(515,178,sign(8)),(10,6,5),(248,220,202),1,8)
    ball('Nostril',(520,179,sign(12.4)),(3,1.1,.8),(114,72,67),1,5)

def plumage(name,start,end,wide,bow,side,part,color,tail=False):
    # The two vanes curl down over the rachis. Bias samples toward the tip.
    def sample(s,t):
        s=1-(1-s)**1.45
        f=t*2-1
        a,b,c=[x+s*(y-x) for x,y in zip(start,end)]
        w=wide*pow(max(.00001,sin(pi*s**1.18)),.49)
        a-=bow*sin(pi*s)
        y=b+(.22*f*f-.08)*w+1.8*sin(pi*s)
        if tail: return a+w*f*.38,y+w*f,c+w*.39*f
        return a+w*f,y,side*(c+w*f*.25)
    patch(name,19 if part==4 else 13,6,sample,color,part)

for i in range(11):
    t=i/10
    plumage('Rectrix %02d'%i,(273,282,-11+23*t),(114+47*t-26*sin(t*pi),304+73*t+12*sin(pi*t),-21+46*t),
            17,6,1,5,(244,242,244),True)
for side in (1,-1):
    # Wing in bind position, spanning outward along the Z axis. Coverts
    # overlap the bases of the flight feathers instead of a single flat fan.
    for i in range(17):
        t=i/16
        tipx=176+151*t+15*sin(t*pi)
        tipz=70+146*t+27*sin(pi*t)
        plumage('Primary %02d'%i,(284+100*t,248-25*t,26+67*t),
                (tipx,241-13*t-27*t*t,tipz),22+8*sin(t*pi),12,
                side,4,(245,243,245))
    for row in range(3):
        for i in range(14):
            t=i/13
            reach=1-row*.19
            plumage('Covert %d.%02d'%(row,i),
                    (312+68*t,238-20*t,21+36*t),
                    (216+135*t+row*13,235-27*t-6*row,(67+86*t)*reach),
                    17,8,side,4,(250,248,246))
    # Rounded leading edge and shoulder.
    def arm(u,v):
        w=pow(max(.0001,sin(pi*u)),.61)
        return 332+30*u+62*w*cos(v*2*pi),244-41*u+21*w*sin(v*2*pi),side*(13+97*u)
    patch('Scapulars',36,32,arm,white,9,True)

# Fit the silk to the breast/neck cross-section perpendicular to the
# neck axis. Ray cast against the same body profile as the render mesh.
def inside_body(x,y,z):
    if x<=body_knots[0][0] or x>=body_knots[-1][0]: return False
    lo,hi=0.,1.
    for _ in range(14):
        u=(lo+hi)/2
        if curve(body_knots,u)[0]<x: lo=u
        else: hi=u
    _,top,bottom,width=curve(body_knots,(lo+hi)/2)
    return ((y-(top+bottom)/2)/max(.01,(bottom-top)/2))**2+(z/max(.01,width))**2 < 1.

def collar(u,v):
    a=v*2*pi
    cx,cy=434.+17.*u,235.-24.*u
    direction=(.816*cos(a),.578*cos(a),sin(a))
    lo,hi=0.,105.
    for _ in range(15):
        r=(lo+hi)/2
        if inside_body(cx+r*direction[0],cy+r*direction[1],r*direction[2]): lo=r
        else: hi=r
    pleats=1.45+1.25*(.5+.5*cos(4*pi*u+.60*sin(2*a)))
    hems=1.9*(exp(-((u-.04)/.06)**2)+exp(-((u-.96)/.06)**2))
    r=hi+pleats+hems
    return cx+r*direction[0],cy+r*direction[1],r*direction[2]

patch('Scarf | fitted band',30,96,collar,(220,16,42),6,True)
kx,ky,kz=collar(.47,.31)
kx-=2.; ky+=1.; kz+=5.
ball('Scarf | fabric knot',(kx,ky,kz),(13,10,8.2),(208,12,39),6,18)
# Both tails start inside the knot. Flutter fades out at the tie.
for j in range(2):
    def scarf(s,t):
        q=t-.5
        width=7.+(24.+3*j)*sin(pi*s*.63)**.68
        cx=kx-6.-(263.-30*j)*s
        cy=ky+2.+j*4.+s*(16.+10*j)
        cz=kz+2.+j*4.+s*7.
        return cx+pow(s,12)*q*25,cy+q*width,cz+2.6*sin(pi*t)*sin(pi*s)
    patch('Scarf | tail %d'%j,96,12,scarf,[(182,7,32),(234,18,48)][j],7+j)

with out.open('wb') as f:
    f.write(struct.pack('<II',len(records)//24,len(faces)))
    f.write(records)
    f.write(struct.pack('<%dI'%len(faces),*faces))

if '--' in sys.argv:
    # Pose the editable preview at the apex of a stroke. Export above uses
    # the neutral pose so the browser can animate across the full span.
    for obj in scene.objects:
        if obj.name.startswith(('Primary','Covert','Scapulars')):
            for v in obj.data.vertices:
                span=abs(v.co.y)-.24
                v.co.z+=span*.84
                v.co.y=math.copysign(.24+span*.49,v.co.y)
                v.co.x-=span*.43
        if obj.name.startswith('Scarf | tail'):
            for v in obj.data.vertices:
                s=(.72-v.co.x)/3
                v.co.z+=s*(.4+.26*sin(s*9+obj.name.endswith('1')*2))
    bpy.ops.wm.save_as_mainfile(filepath=str(Path(sys.argv[-1]).resolve()))
