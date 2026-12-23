import json
m=json.load(open('m.json'))
def pq(v):
    m1,m2,c1,c2,c3=2610/16384,2523/4096*128,3424/4096,2413/4096*32,2392/4096*32
    p=v**(1/m2); return 10000*(max(p-c1,0)/(c2-c3*p))**(1/m1)
def hlg(v):
    import math
    a,b,c=.17883277,.28466892,.55991073
    return v*v/3 if v<=.5 else (math.exp((v-c)/a)+b)/12
def lin(c):
    c/=255; return c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4
