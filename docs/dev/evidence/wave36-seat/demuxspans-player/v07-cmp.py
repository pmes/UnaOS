import sys, struct, array, math
def ref(p):
    b=open(p,'rb').read(); ch,fr,rate=struct.unpack('<III',b[:12]); a=array.array('f'); a.frombytes(b[12:12+ch*fr*4]); return [a[c*fr:(c+1)*fr] for c in range(ch)]
def il(p,ch):
    a=array.array('f'); a.frombytes(open(p,'rb').read()); fr=len(a)//ch; return [a[c::ch][:fr] for c in range(ch)]
def snr(x,y):
    n=min(len(x),len(y)); s=sum(v*v for v in x[:n]); d=sum((x[i]-y[i])**2 for i in range(n)); return 10*math.log10(s/max(d,1e-30))
A=ref(sys.argv[1]); 
for name in sys.argv[2:]:
    B=il(name,6); print(name, 'frames',len(B[0]), 'SNR per channel vs chromium:', ' '.join('%.1f'%snr(A[c],B[c]) for c in range(6)))
if len(sys.argv)>3:
    F=il(sys.argv[2],6); L=il(sys.argv[3],6)
    for a in range(6): print('ff%d vs lib:'%a, ' '.join('%6.1f'%snr(L[b],F[a]) for b in range(6)))
