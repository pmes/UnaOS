import subprocess,base64,re,struct,json
D='/root/unaos-bench/scratch/cloud/wave36/cardmore/hdr/'
G=[(v,v,v) for v in range(256)]
ax=[0,32,64,96,128,160,192,224,255]
P=G+[(r,g,b) for r in ax for g in ax for b in ax]; W=32; H=(len(P)+W-1)//W
def enc(name='base.avif',pix='gbrp',extra=()):
    rows=[]
    for y in range(H*8):
        rows.append(b''.join(bytes(P[(y//8)*W+x//8] if (y//8)*W+x//8<len(P) else (0,0,0)) for x in range(W*8)))
    open(D+'in.ppm','wb').write(b'P6 %d %d 255\n'%(W*8,H*8)+b''.join(rows))
    subprocess.check_call(['ffmpeg','-hide_banner','-loglevel','error','-y','-i',D+'in.ppm','-c:v','libaom-av1','-still-picture','1','-aom-params','lossless=1','-pix_fmt',pix,'-color_range','pc','-colorspace','rgb','-color_primaries','bt709','-color_trc','iec61966-2-1','-frames:v','1',D+name])
def tag(p,t,name='base.avif'):
    b=open(D+name,'rb').read(); i=b.find(b'colrnclx'); assert i>0 and b.count(b'colrnclx')==1
    return b[:i+8]+struct.pack('>HH',p,t)+b[i+12:]
def ask(files):
    js=''.join(f'["{n}","data:image/avif;base64,{base64.b64encode(b).decode()}"],' for n,b in files)
    open(D+'ask.html','w').write(f'''<body><pre id=o></pre><script>(async()=>{{let o="";for(const [n,s] of [{js}]){{const i=new Image();const ok=await new Promise(r=>{{i.onload=()=>r(1);i.onerror=()=>r(0);i.src=s}});if(!ok){{o+=n+" none\\n";continue}}
const c=document.createElement("canvas");c.width=i.naturalWidth;c.height=i.naturalHeight;const x=c.getContext("2d",{{colorSpace:'srgb'}});x.drawImage(i,0,0);const d=x.getImageData(0,0,c.width,c.height).data;let l=n;
for(let k=0;k<{len(P)};k++){{const q=((((k/{W})|0)*8+4)*c.width+(k%{W})*8+4)*4;l+=" "+d[q]+","+d[q+1]+","+d[q+2]}}o+=l+"\\n"}}document.getElementById("o").textContent=o+"END"}})().catch(e=>{{document.getElementById("o").textContent="ERR "+e}})</script>''')
    r=subprocess.run(['google-chrome','--headless','--no-sandbox','--disable-gpu','--disable-background-networking','--no-first-run','--user-data-dir='+D+'prof','--virtual-time-budget=20000','--dump-dom','file://'+D+'ask.html'],capture_output=True,text=True)
    t=re.search(r'<pre id="o">([^<]*)END</pre>',r.stdout,re.S); assert t,r.stdout[:300]+r.stderr[-1500:]
    out={}
    for l in t.group(1).strip().split('\n'):
        f=l.split(' '); out[f[0]]=None if f[1]=='none' else [tuple(map(int,v.split(','))) for v in f[1:]]
    return out
if __name__=='__main__':
    enc()
    r=ask([(f'{p}/{t}',tag(p,t)) for p,t in [(1,13),(1,16),(9,16),(12,16),(1,18),(9,18),(12,18)]]); json.dump(r,open(D+'m.json','w'))
    for k,v in r.items(): print(k, v and [v[i] for i in (0,32,64,96,128,148,160,192,224,255)])
    print('plain', max(abs(a-b) for x,y in zip(r['1/13'],P) for a,b in zip(x,y)))
