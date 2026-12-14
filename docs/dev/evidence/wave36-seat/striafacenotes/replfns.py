# replfns.py <file> <spec.py>: spec defines REPL = {name: new_text}; each name's ONE non-test fn (its /// docs kept) is
# replaced by new_text (the text includes the fn signature line through its closing brace, indented as wanted).
import re,sys
path=sys.argv[1]; ns={}; exec(open(sys.argv[2]).read(),ns); REPL=ns['REPL']
src=open(path).read().split('\n')
def span(i):
    d=0;j=i;st=False
    while j<len(src):
        line=re.sub(r'"(\\.|[^"\\])*"','""',src[j]); line=re.sub(r"'(\\.|[^'\\])'","''",line); line=line.split('//')[0]
        for ch in line:
            if ch=='{': d+=1; st=True
            elif ch=='}': d-=1
        if st and d<=0: return j
        j+=1
tr=[(i,span(i+1)) for i,l in enumerate(src) if l.startswith('#[cfg(test)]') and i+1<len(src) and src[i+1].startswith('mod ')]
intest=lambda i: any(a<=i<=b for a,b in tr)
cut=[]
for n,t in REPL.items():
    hits=[i for i,l in enumerate(src) if not intest(i) and re.match(r'\s*(pub(\([^)]*\))? )?fn '+n+r'\b',l)]
    if len(hits)!=1: sys.exit(f"{n}: {len(hits)} {hits}")
    cut.append((hits[0],span(hits[0]),n,t))
for a,b,n,t in sorted(cut,reverse=True):
    print(f"replaced {n} {a+1}-{b+1}"); src[a:b+1]=t.strip('\n').split('\n')
open(path,'w').write('\n'.join(src))
