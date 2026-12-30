# maps.py <trace> [out]: per process image of the toolchain (ldrun's own part left out, but for its first maps, before its own thread pointer: 5): mmap by size, munmap, the most maps alive at once, counted as linuxabi
# keeps them (one a call, never joined); with [out], the stream of the process with most maps: "m addr len" "u addr len" "p addr len"
import sys,re,collections
C=collections.Counter; tg={}; pend={}; img={}
class I: 
    def __init__(s,n): s.n=n; s.live={}; s.peak=0; s.sz=C(); s.c=C(); s.ev=[]; s.fs=0
def done(p,r):
    g=tg.setdefault(p,p); o=img.get(g)
    if r.startswith('execve('):
        if r.rstrip().split(') = ')[-1].startswith('0'): img[g]=I(re.search(r'"([^"]*)"',r)[1].split('/')[-1]); ims.append(img[g])
        return
    x=re.match(r'(?:clone3?|fork|vfork)\(.*\) = (\d+)',r)
    if x and int(x[1])>0 and 'CLONE_THREAD' in r: tg[int(x[1])]=g
    if o is None: return
    if r.startswith('arch_prctl(ARCH_SET_FS'): o.fs+=1
    if o.fs==1: return       # ldrun, not yet the program
    x=re.match(r'mmap\((\w+), (\d+), ([^,]+), ([^,]+), .*\) = 0x([0-9a-f]+)',r)
    if x:
        n=int(x[2]); a=int(x[5],16); o.c['mmap']+=1
        if 'ANON' in x[4]: o.sz['<=4K' if n<=4096 else '<=16K' if n<=16384 else '<=128K' if n<=131072 else '<=1M' if n<=1<<20 else '>1M']+=1
        if 'FIXED' not in x[4]: o.live[a]=n; o.peak=max(o.peak,len(o.live)); o.ev.append(('m',a,n))
        return
    x=re.match(r'(munmap|mprotect)\(0x([0-9a-f]+), (\d+)',r)
    if x:
        a,n=int(x[2],16),int(x[3]); o.c[x[1]]+=1; o.ev.append((x[1][1],a,n))
        if x[1]=='munmap':
            if o.live.get(a)==n: del o.live[a]
            elif n>1<<20: [o.live.pop(k) for k in [k for k,v in o.live.items() if k>=a and k+v<=a+n]]
    x=re.match(r'mremap\(0x([0-9a-f]+), (\d+), (\d+),.* = 0x([0-9a-f]+)',r)
    if x: o.c['mremap']+=1; o.live.pop(int(x[1],16),None); o.live[int(x[4],16)]=int(x[3]); o.ev+=[('u',int(x[1],16),int(x[2])),('m',int(x[4],16),int(x[3]))]
ims=[]
for l in open(sys.argv[1],errors='replace'):
    m=re.match(r'(\d+)\s+(?:[\d.]+ )?(.*?)(?: <[\d.]+>)?$',l.rstrip('\n'))
    if not m: continue
    p,r=int(m[1]),m[2]
    if r.endswith('<unfinished ...>'): pend[p]=r[:-16].rstrip(); continue
    x=re.match(r'<\.\.\. \w+ resumed>(.*)$',r)
    if x: r=pend.pop(p,'')+x[1]
    done(p,re.sub(r'\)\s+= ',') = ',r))
ims=[i for i in ims if i.c]
for n in sorted({i.n for i in ims}):
    z=[i for i in ims if i.n==n]; s=sum((i.sz for i in z),C()); c=sum((i.c for i in z),C()); b=max(z,key=lambda i:i.peak)
    print(f"  {n}: {len(z)} runs, {dict(c)}, anonymous by size {dict(s)}, most alive at once {b.peak} (that run: {dict(b.c)})")
if len(sys.argv)>2:
    b=max(ims,key=lambda i:i.peak); open(sys.argv[2],'w').write('\n'.join('%s %x %d'%e for e in b.ev)+'\n')
