import sys
a=open(sys.argv[1]).read().split('\n'); b=open(sys.argv[2]).read().split('\n')
assert len(a)==len(b), (len(a),len(b))
kinds={}; moved=0; pk=0; mx=0.0; where=None; scen=''; per={}
# meter lines per scenario, for the neighbour check
def meters(lines):
    out=[]; cur=None
    for l in lines:
        if l.startswith('== '): cur=[]; out.append(cur)
        elif l.startswith('l ') and cur is not None: cur.append([float(v) for v in l.split(' ')[1:]])
    return out
for i,(x,y) in enumerate(zip(a,b)):
    if x.startswith('== '): scen=x
    k = x.split(' ')[0] if x else ''
    kinds.setdefault(k,[0,0]); kinds[k][0]+=1
    if x!=y:
        kinds[k][1]+=1
        assert k=='l' and y.startswith('l '), ('a NON-METER line moved', i+1, x, y)
        xa, ya = x.split(' '), y.split(' ')
        assert xa[1]==ya[1], ('a meter line moved its time', i+1)
        if xa[2:4]!=ya[2:4]: pk+=1
        for c in (4,5):
            d=abs(float(xa[c])-float(ya[c]))
            if d>mx: mx, where = d, (scen, xa[1])
        moved+=1; per[scen]=per.get(scen,0)+1
# every changed peak is a boundary frame crossing to an adjacent window: bounded by the other side's neighbours
for ma, mb in zip(meters(a), meters(b)):
    assert len(ma)==len(mb)
    for w in range(len(ma)):
        for c in (1,2):
            nb = lambda m: max(m[j][c] for j in range(max(0,w-1), min(len(m),w+2)))
            assert mb[w][c] <= nb(ma) and ma[w][c] <= nb(mb), ('a peak not explained by a neighbour', w)
print(f"lines: {len(a)} before, {len(b)} after, aligned one to one")
for k,(n,m) in sorted(kinds.items()):
    print(f"  kind {k or '(blank)'!r}: {n} lines, {m} changed")
print(f"meter lines changed: {moved}; their times all unchanged; {pk} of them also changed a peak, every one bounded by the adjacent windows' peaks (a boundary frame now counted in the window its time is in)")
for s,n in per.items(): print(f"  {s}: {n}")
print(f"largest RMS change: {mx:.6f} dB at {where}")
print("every frame line, heard-PCM md5 line, open line, count line and tick sequence: byte-identical")
