# run as: unshare -n python3 -I peak.py <cardmore/hdr-rig> <scratch folder>/     (no network; Chrome headless)
# What Chromium shows of an AVIF whose CODED PICTURE states its brightest light (AV1 METADATA_TYPE_HDR_CLL), beside a `clli` box, without one and
# against one; every file's own headers are read back by ffmpeg before it is shown (a run whose files do not say what they should is void).
import sys,json,subprocess,struct,re
sys.path.insert(0,sys.argv[1]); import rig; D=rig.D=sys.argv[2]; from rig import enc,tag,ask,P
def u32(b,i): return struct.unpack('>I',b[i:i+4])[0]
def find(b,t,s=0): i=b.find(t,s); assert i>=0,t; return i-4
def grow(b,at,n):                                         # the box at `at` is n bytes longer
    return b[:at]+struct.pack('>I',u32(b,at)+n)+b[at+4:]
def shift(b,pos,n):                                       # iloc: what lies behind pos moves n on
    i=find(b,b'iloc'); assert b[i+8]==0; sz=struct.unpack('>H',b[i+12:i+14])[0]; assert sz>>12==4 and sz>>8&15==4 and sz>>4&15 in(0,4)
    base=sz>>4&15; k=i+16; b=bytearray(b)
    for _ in range(struct.unpack('>H',b[i+14:i+16])[0]):
        k+=4+base; ext=struct.unpack('>H',b[k:k+2])[0]; k+=2
        for _ in range(ext):
            o=u32(b,k)
            if o>=pos: b[k:k+4]=struct.pack('>I',o+n)
            k+=8
    return bytes(b)
def box(b,cll):                                           # a `clli` property for item 1
    p=struct.pack('>I4sHH',12,b'clli',cll,cll//4); ipco=find(b,b'ipco'); end=ipco+u32(b,ipco); n=0; k=ipco+8
    while k<end: n+=1; k+=u32(b,k)
    b=b[:end]+p+b[end:]
    for t in(b'ipco',b'iprp',b'meta'): b=grow(b,find(b,t),12)
    m=find(b,b'ipma'); assert b[m+8]==0 and not b[m+11]&1 and u32(b,m+12)==1; at=m+18; c=b[at]
    b=b[:at]+bytes([c+1])+b[at+1:at+1+c]+bytes([n+1])+b[at+1+c:]
    for t in(b'ipma',b'iprp',b'meta'): b=grow(b,find(b,t),1)
    return shift(b,0,13)
def coded(b,cll):                                         # the metadata OBU behind the sequence header, in the picture's own bytes
    i=find(b,b'iloc'); sz=struct.unpack('>H',b[i+12:i+14])[0]; k=i+16+4+(sz>>4&15)+2; off,ln=u32(b,k),u32(b,k+4)
    o=off
    def obu(o):
        h=b[o]; assert h&2; v=s=0; q=o+1+(h>>2&1)
        while 1:
            v|=(b[q]&127)<<s; s+=7; q+=1
            if not b[q-1]&128: return h>>3&15,q+v
    t,e=obu(o)
    while t!=1: o=e; t,e=obu(o)
    m=bytes([0x2a,6,1])+struct.pack('>HH',cll,cll//4)+b'\x80'
    b=b[:e]+m+b[e:]; b=b[:k+4]+struct.pack('>I',ln+8)+b[k+8:]
    return grow(b,find(b,b'mdat'),8)
def says(name,b):                                         # the headers of the file as they are: (transfer, coded cll, box)
    open(D+name,'wb').write(b)
    t=subprocess.run(['ffmpeg','-hide_banner','-i',D+name,'-c','copy','-bsf:v','trace_headers','-f','null','-'],capture_output=True,text=True).stderr
    g=lambda k:(lambda m:m and int(m.group(1)))(re.search(k+r'\s+[01]+ = (\d+)',t))
    c=b.find(b'clli'); return g('max_cll'),struct.unpack('>H',b[c+4:c+6])[0] if c>0 else None
def codes():
    t=subprocess.run(['ffmpeg','-hide_banner','-i',D+'x.avif','-c','copy','-bsf:v','trace_headers','-f','null','-'],capture_output=True,text=True).stderr
    return tuple(int(re.search(k+r'\s+[01]+ = (\d+)',t).group(1)) for k in('color_primaries','transfer_characteristics'))
if __name__=='__main__':
    enc(); f=[]; want={}
    for t in(16,18):
        b=tag(9,t)
        for cll in(None,250,400,1000):
            for bx in(None,250,400,1000):
                n=f'9/{t}:coded={cll},box={bx}'; c=b if cll is None else coded(b,cll); c=c if bx is None else box(c,bx)
                assert says('x.avif',c)==(cll,bx),(n,says('x.avif',c)); f.append((n,c))
        # The colours too said by the picture alone: its sequence header rewritten and read back, no `colr`.
        open(D+'b.avif','wb').write(b); subprocess.check_call(['ffmpeg','-hide_banner','-loglevel','error','-y','-i',D+'b.avif','-c','copy','-bsf:v',f'av1_metadata=color_primaries=9:transfer_characteristics={t}','-frames:v','1',D+'s.avif'])
        q=open(D+'s.avif','rb').read(); assert q.count(b'colrnclx')==1; q=q.replace(b'colrnclx',b'freenclx')
        for cll in(None,400):
            c=q if cll is None else coded(q,cll); assert says('x.avif',c)==(cll,None) and codes()==(9,t),codes(); f.append((f'9/{t}:coded={cll},box=None,no-colr',c))
    r=ask(f); json.dump(r,open(D+'peak.json','w')); bad=[n for n in r if r[n] is None]; print(len(f),'files,',len(P),'patches each; not shown:',bad)
    d=lambda a,b: max(abs(x-y) for u,v in zip(r[a],r[b]) for x,y in zip(u,v))
    for t in(16,18):
        k=lambda c,b:f'9/{t}:coded={c},box={b}'
        for c in(250,400,1000):
            print(f'9/{t} coded {c}, no box: from "nothing said" {d(k(c,None),k(None,None))}, from "box {c}" {d(k(c,None),k(None,c))}')
        for c,b in((250,1000),(1000,250),(400,1000),(1000,400)):
            print(f'9/{t} coded {c} beside box {b}: from "box {b}" {d(k(c,b),k(None,b))}, from "box {c}" {d(k(c,b),k(None,c))}')
        print(f'9/{t} boxes alone, 250 from nothing: {d(k(None,250),k(None,None))}; grey 148:',[r[k(None,b)][148][0] for b in(None,250,400,1000)])
        n=lambda c:k(c,None)+',no-colr'
        print(f'9/{t} said by the picture alone: with 400 from without {d(n(400),n(None))}, without from the `colr` box {d(n(None),k(None,None))}')
