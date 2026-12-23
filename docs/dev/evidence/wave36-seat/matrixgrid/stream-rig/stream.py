# run beside cardmore/hdr-rig's rig.py (its D set to a scratch folder, Chrome under `unshare -n`); 24 files, 985 patches each
# what Chromium shows of an AVIF whose CODED PICTURE states its colours, with, without and against the `colr` box
import json,subprocess,struct,re
import rig
from rig import *
def said(name):
    t=subprocess.run(['ffmpeg','-hide_banner','-i',D+name,'-c','copy','-bsf:v','trace_headers','-f','null','-'],capture_output=True,text=True).stderr
    g=lambda k:int(re.search(k+r'\s+[01]+ = (\d+)',t).group(1)); return g('color_primaries'),g('transfer_characteristics')
def enc2(p,t,name):
    subprocess.check_call(['ffmpeg','-hide_banner','-loglevel','error','-y','-i',D+'base.avif','-c','copy','-bsf:v',f'av1_metadata=color_primaries={p}:transfer_characteristics={t}','-frames:v','1',D+name])
    b=open(D+name,'rb').read(); assert b.count(b'colrnclx')==1; i=b.find(b'colrnclx'); b=b[:i+8]+struct.pack('>HH',p,t)+b[i+12:]
    open(D+name,'wb').write(b); assert said(name)==(p,t),(name,said(name)); return b
enc(); f=[]
for p,t in [(1,13),(12,13),(9,13),(9,16),(12,16),(9,18)]:
    b=enc2(p,t,f'{p}_{t}.avif'); i=b.find(b'colrnclx'); no=b.replace(b'colrnclx',b'freenclx'); open(D+f'{p}_{t}_nocolr.avif','wb').write(no); assert said(f'{p}_{t}_nocolr.avif')==(p,t)
    f+=[(f'{p}/{t}:both',b),(f'{p}/{t}:stream-only',no),(f'{p}/{t}:colr-says-1/13',b[:i+8]+struct.pack('>HH',1,13)+b[i+12:]),(f'{p}/{t}:colr-says-2/2',b[:i+8]+struct.pack('>HH',2,2)+b[i+12:])]
r=ask(f); json.dump(r,open(D+'stream.json','w'))
d=lambda a,b: None if a is None or b is None else max(abs(x-y) for u,v in zip(a,b) for x,y in zip(u,v))
for k in r:
    p=k.split(':')[0]; print(k,'| against both:',d(r[k],r[p+':both']),'| as decoded:',d(r[k],r['1/13:both']), r[k] and [r[k][i] for i in (64,128,192,300,700)])
