import json,math
from rig import P
from an import pq,hlg
XY={1:[(.64,.33),(.30,.60),(.15,.06)],9:[(.708,.292),(.170,.797),(.131,.046)],12:[(.68,.32),(.265,.69),(.15,.06)]}
def inv(m):
    a,b,c,d,e,f,g,h,i=[v for r in m for v in r]; D=a*(e*i-f*h)-b*(d*i-f*g)+c*(d*h-e*g)
    return [[(e*i-f*h)/D,(c*h-b*i)/D,(b*f-c*e)/D],[(f*g-d*i)/D,(a*i-c*g)/D,(c*d-a*f)/D],[(d*h-e*g)/D,(b*g-a*h)/D,(a*e-b*d)/D]]
def mv(m,v): return [sum(m[r][k]*v[k] for k in range(3)) for r in range(3)]
def mm(a,b): return [[sum(a[r][k]*b[k][c] for k in range(3)) for c in range(3)] for r in range(3)]
def mat(p):
    w=(.3127,.3290); c=[[x/y,1,(1-x-y)/y] for x,y in XY[p]]; M=[[c[k][r] for k in range(3)] for r in range(3)]
    s=mv(inv(M),[w[0]/w[1],1,(1-w[0]-w[1])/w[1]]); return [[M[r][k]*s[k] for k in range(3)] for r in range(3)]
M={p:mat(p) for p in XY}
def curve(x,xm):
    k,yk,ym,kap=1.,.5,1.,.65
    if x<=k: return x*yk/k
    if x>=xm: return ym
    x1=(1-kap)*k+kap*k*ym/yk; y1=(1-kap)*yk+kap*ym; a=k-2*x1+xm; b=2*(x1-k)
    t=(-b+math.sqrt(b*b-4*a*(k-x)))/(2*a); return yk+2*(y1-yk)*t+(yk-2*y1+ym)*t*t
def oetf(l):
    l=min(max(l,0),1); return 255*(12.92*l if l<=.0031308 else 1.055*l**(1/2.4)-.055)
def model(p,t,gs,N=1000,crv=curve):
    A=mm(inv(M[gs]),M[p]); B=mm(inv(M[1]),M[gs]); out=[]
    for c in P:
        if t==16: L=[pq(v/255)/203 for v in c]
        else:
            s=[hlg(v/255) for v in c]; Y=sum(M[p][1][k]*s[k] for k in range(3)); L=[v*max(Y,1e-9)**.2*N/203 for v in s]
        g=mv(A,L); mx=max(max(g),1e-9); f=crv(mx,N/203)/mx; out.append([oetf(v) for v in mv(B,[v*f for v in g])])
    return out
def err(a,w): 
    e=[max(abs(x-y) for x,y in zip(p,q)) for p,q in zip(a,w)]; return round(max(e),1),round(sum(e)/len(e),2),sum(v>3.5 for v in e)
if __name__=='__main__':
    m=json.load(open('m.json'))
    for k in ['1/16','9/16','12/16','1/18','9/18','12/18']:
        p,t=map(int,k.split('/')); print(k,'greys',err(model(p,t,9)[:256],m[k][:256]),*[f'gain in {gs}: {err(model(p,t,gs),m[k])}' for gs in (1,9,12)])
