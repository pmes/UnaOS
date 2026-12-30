import json,sys,math
from PIL import Image
S,name,tag=sys.argv[1:4]
d=json.load(open(f'{S}/chrome/out/{name}.json')); print(name,d.pop('version'))
for k,o in d.items():
    v=o['v']; line=v
    try: rects=json.loads(v); line=' '.join(f"{r[0]}:"+','.join(f'{x:.4g}' for x in r[1:]) for r in rects)
    except Exception: rects=None
    p=o.get('px')
    if p:
        im=Image.open(f'{S}/chrome/out/{tag}-{k}.png').convert('RGB'); W,H=im.size; g=im.load()
        if p=='ink': line+=' red='+str(sum(1 for y in range(min(100,H)) for x in range(200) if g[x,y][0]>200 and g[x,y][1]<80 and g[x,y][2]<80))
        if p=='blue': line+=' blue='+str(sum(1 for y in range(12,42) for x in range(10,70) if g[x,y][2]>200 and g[x,y][0]<100 and g[x,y][1]<100))+f' (5,30)={g[5,30]}'
        if p=='rows':
            for i,l,t,w,h in rects:
                x0,x1=max(0,math.floor(l)),min(W,math.ceil(l+w)); y0,y1=max(0,math.floor(t)-8),min(H,math.ceil(t+h)+8)
                line+=f' | {i} '+str([y-math.floor(t) for y in range(y0,y1) if any(g[x,y][0]>150 and g[x,y][1]<90 and g[x,y][2]<90 for x in range(x0,x1))])
        if p=='scheme':
            for i,l,t,w,h in rects:
                px=[g[x,y] for y in range(max(0,math.floor(t)),min(H,math.ceil(t+h)+1)) for x in range(max(0,math.floor(l)),min(W,math.ceil(l+w)))]
                line+=f" | {i} light={px.count((239,239,239))} dark={px.count((107,107,107))} field={px.count((59,59,59))} black={sum(1 for c in px if max(c)<90)}"
            line+=f' canvas={g[395,595]}'
    print(f'{k:22}',line)
