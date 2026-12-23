import struct
def kids(b,at,end):
    while at<end:
        n=struct.unpack('>I',b[at:at+4])[0]; yield b[at+4:at+8].decode('latin1'),at,n; at+=n
def add(b,props):
    """b with property boxes (type, payload) added to item 1"""
    top={k:(a,n) for k,a,n in kids(b,0,len(b))}; ma,mn=top['meta']; k={t:(a,n) for t,a,n in kids(b,ma+12,ma+mn)}
    ia,iN=k['iprp']; s={t:(a,n) for t,a,n in kids(b,ia+8,ia+iN)}; ca,cn=s['ipco']; pa,pn=s['ipma']
    have=sum(1 for _ in kids(b,ca+8,ca+cn)); new=b''.join(struct.pack('>I',8+len(p))+t+p for t,p in props)
    ipco=struct.pack('>I',cn+len(new))+b'ipco'+b[ca+8:ca+cn]+new
    e=bytearray(b[pa:pa+pn]); assert e[8:12]==bytes(4) and struct.unpack('>I',e[12:16])[0]==1; e[18]+=len(props)
    e+=bytes(have+1+i for i in range(len(props))); e[:4]=struct.pack('>I',len(e)); iprp=b'iprp'+ipco+bytes(e); iprp=struct.pack('>I',4+len(iprp))+iprp
    d=len(iprp)-iN; meta=bytearray(b[ma:ia]+iprp+b[ia+iN:ma+mn]); meta[:4]=struct.pack('>I',mn+d)
    la,ln=k['iloc']; la-=ma; v=meta[la+8]; sz=meta[la+12]; assert v==0 and sz==0x44,(v,hex(sz),meta[la:la+ln].hex())
    o=la+16+2+2+2; assert meta[la+13]>>4==0
    off=struct.unpack('>I',meta[o:o+4])[0]; meta[o:o+4]=struct.pack('>I',off+d)
    return b[:ma]+bytes(meta)+b[ma+mn:]
def clli(cll,fall): return (b'clli',struct.pack('>HH',cll,fall))
def mdcv(mx): return (b'mdcv',struct.pack('>8HII',13250,34500,7500,3000,34000,16000,15635,16450,mx*10000,50))
