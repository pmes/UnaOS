# delfns.py <file> <name>... : delete each named fn (or const) and its /// doc lines; each name must match exactly ONE
# non-test declaration; prints what it removed.
import re,sys
path=sys.argv[1]; names=sys.argv[2:]
src=open(path).read().split('\n')
def span(i):
    d=0;j=i;st=False
    while j<len(src):
        line=re.sub(r'"(\\.|[^"\\])*"','""',src[j]); line=re.sub(r"'(\\.|[^'\\])'","''",line); line=line.split('//')[0]
        for ch in line:
            if ch=='{': d+=1; st=True
            elif ch=='}': d-=1
        if st and d<=0: return j
        if not st and line.rstrip().endswith(';'): return j
        j+=1
tr=[(i,span(i+1)) for i,l in enumerate(src) if l.startswith('#[cfg(test)]') and i+1<len(src) and src[i+1].startswith('mod ')]
intest=lambda i: any(a<=i<=b for a,b in tr)
cut=[]
for n in names:
    hits=[i for i,l in enumerate(src) if not intest(i) and re.match(r'\s*(pub(\([^)]*\))? )?(fn '+n+r'\b|const '+n+r'\b)',l)]
    if len(hits)!=1: sys.exit(f"{n}: {len(hits)} declarations {hits}")
    i=hits[0]; j=span(i); s=i
    while s>0 and src[s-1].strip().startswith('///'): s-=1
    cut.append((s,j,n))
cut.sort()
for a,b,n in reversed(cut):
    print(f"removed {n} {a+1}-{b+1} ({b-a+1} lines)")
    del src[a:b+1]
open(path,'w').write('\n'.join(src))
