import rig,struct,subprocess,json,sys
from rig import *; from boxes import *
T='/home/user/exec/thumbmore/unaos/libs/media/icc_core/tests/hdr_chromium.txt'
want=[(p,t,None) for p in (1,9,12) for t in (16,18)]+[(9,t,c) for t in (16,18) for c in (100,250,400,600,4000)]
f=[(f'{p}/{t}/{c or "none"}',add(tag(p,t),[clli(c,min(c,100))]) if c else tag(p,t)) for p,t,c in want]
extra=[(f'{p}/{t}/x',tag(p,t)) for p in (2,5,6,11,22,10,4) for t in (16,18)]
r=ask(f+extra)
with open(T,'w') as o:
    o.write('''# HEIF-HDR-TONE (LEDGER SR1830): what Chromium 158.0.8127.36 (headless, an sRGB canvas) shows for ONE lossless 8-bit AVIF of 985 flat
# patches when only its `colr` nclx says other primaries and transfer (H.273) and a `clli` box is added or not. The patches: every
# grey 0 to 255, then red, green and blue each through 0 32 64 96 128 160 192 224 255, blue fastest.
# primaries/transfer/MaxCLL, then a patch's red, green and blue in hex.
''')
    for k,_ in f: o.write(k+' '+''.join('%02x%02x%02x'%v for v in r[k])+'\n')
json.dump(r,open('gen.json','w'))
import fit,q3
for k,_ in extra:
    v=r[k]; print(k, v and [v[i] for i in (64,128,148,192)], v and ('as 1:',fit.err(fit.model(1,int(k.split('/')[1]),9),v)))
# ten bits: greys 0..1020 by 4 plus 1..3, then the same colour grid in ten bits
G10=[(v,)*3 for v in [min(1023,i*4+i%4) for i in range(256)]]; ax10=[0,130,257,387,513,642,771,898,1023]
P10=G10+[(r,g,b) for r in ax10 for g in ax10 for b in ax10]
raw=b''
for ch in (1,2,0): # gbrp10le
    for y in range(H*8): raw+=b''.join(struct.pack('<H',(P10[(y//8)*W+x//8] if (y//8)*W+x//8<len(P10) else (0,0,0))[ch]) for x in range(W*8))
open('ten.raw','wb').write(raw)
subprocess.check_call(['ffmpeg','-hide_banner','-loglevel','error','-y','-f','rawvideo','-pix_fmt','gbrp10le','-s',f'{W*8}x{H*8}','-i','ten.raw','-c:v','libaom-av1','-still-picture','1','-aom-params','lossless=1','-pix_fmt','gbrp10le','-color_range','pc','-colorspace','rgb','-color_primaries','bt709','-color_trc','iec61966-2-1','-frames:v','1','ten.avif'])
fs=[(f'ten_{p}_{t}',tag(p,t,'ten.avif')) for p,t in [(1,13),(9,16),(9,18)]]
for n,b in fs: open(n+'.avif','wb').write(b)
r=ask(fs)
for n,v in r.items(): open(n+'.txt','w').write(' '.join('%d,%d,%d'%c for c in v)); print(n,[v[i] for i in (64,128,148,192)])
json.dump(P10,open('p10.json','w'))
