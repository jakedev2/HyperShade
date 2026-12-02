import math, os
from PIL import Image, ImageDraw, ImageFilter
import numpy as np

OUT = "./ui/img"
S = 4          # supersample
N = 64         # final icon px (drawn 64, tinted at 16-24 logical px, plenty for 2x)

def canvas():
    return Image.new("L", (N*S, N*S), 0)

def finish(im, name):
    im = im.resize((N, N), Image.LANCZOS)
    rgba = Image.new("RGBA", (N, N), (255, 255, 255, 0))
    rgba.putalpha(im)
    rgba.save(f"{OUT}/{name}.png")

def P(v): return v*S
def rr(d, box, r, fill=255, outline=None, width=0):
    d.rounded_rectangle([P(box[0]),P(box[1]),P(box[2]),P(box[3])], radius=P(r), fill=fill, outline=outline, width=P(width) if width else 0)

def line(d, pts, w, fill=255):
    d.line([(P(x),P(y)) for x,y in pts], fill=fill, width=P(w), joint="curve")
    for x,y in (pts[0], pts[-1]):
        d.ellipse([P(x-w/2),P(y-w/2),P(x+w/2),P(y+w/2)], fill=fill)

# grid
c=canvas(); d=ImageDraw.Draw(c)
for (x,y) in [(10,10),(36,10),(10,36),(36,36)]:
    rr(d,(x,y,x+18,y+18),5)
finish(c,"grid")

# sun / shader
c=canvas(); d=ImageDraw.Draw(c)
d.ellipse([P(20),P(20),P(44),P(44)], fill=255)
for i in range(8):
    a=i*math.pi/4
    x1,y1=32+math.cos(a)*18,32+math.sin(a)*18
    x2,y2=32+math.cos(a)*26,32+math.sin(a)*26
    line(d,[(x1,y1),(x2,y2)],4)
finish(c,"shader")

# gear
c=canvas(); d=ImageDraw.Draw(c)
for i in range(8):
    a=i*math.pi/4
    cx,cy=32+math.cos(a)*20,32+math.sin(a)*20
    pts=[]
    w,h=5.5,6.5
    for sx,sy in [(-w,-h),(w,-h),(w,h),(-w,h)]:
        rx=sx*math.cos(a)-sy*math.sin(a); ry=sx*math.sin(a)+sy*math.cos(a)
        pts.append((P(cx+ry*0+ (sx*math.cos(a+math.pi/2)-sy*math.sin(a+math.pi/2))*0 + (sx*math.sin(a)*-1+ sy*math.cos(a)*0)*0 + (rx*0)),0))
    # simpler: draw tooth as rotated rounded rect via polygon
    ca,sa=math.cos(a),math.sin(a)
    poly=[]
    for lx,ly in [(-4.5,-6),(4.5,-6),(4.5,6),(-4.5,6)]:
        # local x along tangent, y along radial
        px=cx+(-sa)*lx+ca*ly; py=cy+(ca)*lx+sa*ly
        poly.append((P(px),P(py)))
    d.polygon(poly, fill=255)
d.ellipse([P(13),P(13),P(51),P(51)], fill=255)
d.ellipse([P(24),P(24),P(40),P(40)], fill=0)
finish(c,"gear")

# play
c=canvas(); d=ImageDraw.Draw(c)
pts=[(22,14),(22,50),(52,32)]
d.polygon([(P(x),P(y)) for x,y in pts], fill=255)
for x,y in pts: d.ellipse([P(x-3),P(y-3),P(x+3),P(y+3)], fill=255)
# shrink the sharp tips by drawing slightly inset polygon with rounded joint
finish(c,"play")

# arrow up-right
c=canvas(); d=ImageDraw.Draw(c)
line(d,[(18,46),(46,18)],6)
line(d,[(22,18),(46,18),(46,42)],6)
finish(c,"arrow_ur")

# moon
c=canvas(); d=ImageDraw.Draw(c)
d.ellipse([P(10),P(10),P(54),P(54)], fill=255)
d.ellipse([P(24),P(4),P(68),P(48)], fill=0)
finish(c,"moon")

# check
c=canvas(); d=ImageDraw.Draw(c)
line(d,[(15,34),(27,46),(49,19)],7)
finish(c,"check")

# plus
c=canvas(); d=ImageDraw.Draw(c)
line(d,[(32,14),(32,50)],7); line(d,[(14,32),(50,32)],7)
finish(c,"plus")

# minus
c=canvas(); d=ImageDraw.Draw(c)
line(d,[(16,32),(48,32)],7)
finish(c,"minus")

# close
c=canvas(); d=ImageDraw.Draw(c)
line(d,[(16,16),(48,48)],6); line(d,[(48,16),(16,48)],6)
finish(c,"close")

# download
c=canvas(); d=ImageDraw.Draw(c)
line(d,[(32,12),(32,40)],6); line(d,[(19,29),(32,42),(45,29)],6); line(d,[(14,52),(50,52)],6)
finish(c,"download")

# list
c=canvas(); d=ImageDraw.Draw(c)
for y in (18,32,46): line(d,[(14,y),(50,y)],6)
finish(c,"list")

# cpu
c=canvas(); d=ImageDraw.Draw(c)
rr(d,(16,16,48,48),7, fill=255)
rr(d,(25,25,39,39),3, fill=0)
for t in (22,32,42):
    line(d,[(t,6),(t,14)],4); line(d,[(t,50),(t,58)],4)
    line(d,[(6,t),(14,t)],4); line(d,[(50,t),(58,t)],4)
finish(c,"cpu")

# roblox-ish tilted square with hole
c=Image.new("L",(N*S*2,N*S*2),0); d=ImageDraw.Draw(c)
cx=cy=N*S
half=P(19)
d.rounded_rectangle([cx-half,cy-half,cx+half,cy+half], radius=P(5), fill=255)
q=P(7)
d.rectangle([cx-q,cy-q,cx+q,cy+q], fill=0)
c=c.rotate(-14, resample=Image.BICUBIC).crop((N*S//2,N*S//2,N*S//2+N*S,N*S//2+N*S))
finish(c,"cube")

# folder
c=canvas(); d=ImageDraw.Draw(c)
rr(d,(8,16,56,52),7); rr(d,(8,10,28,26),5)
finish(c,"folder")

# ---------- app icon (.png + .ico) ----------
sz=256
ic=Image.new("RGBA",(sz,sz),(0,0,0,0))
g=np.zeros((sz,sz,4),dtype=np.uint8)
yy,xx=np.mgrid[0:sz,0:sz]
t=(xx+yy)/(2*sz)
g[...,0]=(236*(1-t)+185*t); g[...,1]=(122*(1-t)+59*t); g[...,2]=(98*(1-t)+48*t); g[...,3]=255
gi=Image.fromarray(g,"RGBA")
mask=Image.new("L",(sz*4,sz*4),0); md=ImageDraw.Draw(mask)
md.rounded_rectangle([0,0,sz*4-1,sz*4-1], radius=sz*4*0.24, fill=255)
mask=mask.resize((sz,sz),Image.LANCZOS)
ic.paste(gi,(0,0),mask)
moon=Image.open(f"{OUT}/moon.png").resize((150,150),Image.LANCZOS)
ic.alpha_composite(moon,(53,53))
ic.save("./ui/img/app.png")
ic.save("./app.ico", sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])

# ---------- background ----------
W,H=480,300
yy,xx=np.mgrid[0:H,0:W].astype(np.float32)
def blob(cx,cy,rx,ry,col,a):
    d=((xx-cx)/rx)**2+((yy-cy)/ry)**2
    m=np.exp(-d*1.6)*a
    return m[...,None]*np.array(col,dtype=np.float32)[None,None,:]
img=np.zeros((H,W,3),dtype=np.float32)+np.array([34,19,14],dtype=np.float32)
img+=blob(250,235,260,110,(232,150,90),0.85)   # warm table glow
img+=blob(70,60,170,120,(120,60,35),0.55)
img+=blob(430,70,160,130,(200,90,70),0.55)
img+=blob(380,260,170,90,(240,170,110),0.45)
img+=blob(200,30,200,60,(90,45,30),0.4)
# soft vertical light bands (window frames hint)
for cx,a in [(60,.10),(150,.07),(330,.08),(440,.10)]:
    img+=blob(cx,150,22,200,(255,214,170),a)
v=1-0.35*(((xx-W/2)/(W/1.2))**2+((yy-H/2)/(H/1.1))**2)
img*=v[...,None]
img=np.clip(img,0,255).astype(np.uint8)
bg=Image.fromarray(img,"RGB").filter(ImageFilter.GaussianBlur(6))
bg.save(f"{OUT}/bg.png")
print("ok")
