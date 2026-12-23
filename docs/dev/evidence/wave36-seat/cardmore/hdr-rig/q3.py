import json,math,fit
def crv(peak,N=8):
    xm=peak/203; 
    if xm<=1: return lambda x,_:x
    yk=1-.5*min(math.log2(xm)/math.log2(1000/203),1); x1=.35+.65/yk; y1=.35*yk+.65
    pts=[]
    for i in range(N):
        t=i/(N-1); X=(1-t)**2+2*t*(1-t)*x1+t*t*xm; Y=(1-t)**2*yk+2*t*(1-t)*y1+t*t
        dx=2*((1-t)*(x1-1)+t*(xm-x1)); dy=2*((1-t)*(y1-yk)+t*(1-y1)); s=dy/dx if dx else 0
        pts.append((X,math.log2(Y/X),(X*s-Y)/(math.log(2)*X*Y)))
    def f(x,_):
        if x<=1: return x*yk
        if x>=xm: return 1.0
        i=max(k for k in range(N-1) if pts[k][0]<=x); (xa,ga,ma),(xb,gb,mb)=pts[i],pts[i+1]; h=xb-xa; u=(x-xa)/h
        g=(2*u**3-3*u*u+1)*ga+(u**3-2*u*u+u)*h*ma+(-2*u**3+3*u*u)*gb+(u**3-u*u)*h*mb
        return x*2**g
    return f
r=json.load(open('q2.json'))
for k in r:
    p,t,c=map(int,k.split('/'))
    if p==9 or c>=4000: print(k,fit.err(fit.model(p,t,9,1000,crv(c)),r[k]))
