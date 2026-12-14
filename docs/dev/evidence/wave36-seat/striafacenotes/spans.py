import re,sys
src=open('/home/user/exec/striafacenotes/handlers/stria/src/nle_face.rs').read().split('\n')
# test region start
def span(i):
    d=0;j=i;started=False
    while j<len(src):
        for ch in src[j]:
            if ch=='{': d+=1; started=True
            elif ch=='}': d-=1
        if started and d<=0: return j
        j+=1
    return j
tr=[]
for i,l in enumerate(src):
    if l.startswith('#[cfg(test)]') and i+1<len(src) and src[i+1].startswith('mod '):
        tr.append((i,span(i+1)))
intest=lambda i: any(a<=i<=b for a,b in tr)
tstart=0
lst=open(sys.argv[1]).read().split('\n')
sec=None; out=[]; tot={}
for l in lst:
    if l.startswith('## '): sec=l[3:].strip(); out.append(l); tot[sec]=[0,0]; continue
    m=re.match(r'\s*\d+-\s*\d+\s+\d+\s+(\w+)$',l)
    if not m: continue
    name=m.group(1)
    hits=[i for i,s in enumerate(src) if re.search(r'\bfn '+name+r'\b\s*[<(]',s)]
    for i in hits:
        d=0;j=i;started=False
        while j<len(src):
            for ch in src[j]:
                if ch=='{': d+=1; started=True
                elif ch=='}': d-=1
            if started and d<=0: break
            if not started and src[j].rstrip().endswith(';'): break
            j+=1
        t=' test' if intest(i) else ''
        out.append(f"{i+1:6d}-{j+1:6d} {j-i+1:4d} {name}{t}")
        if not t: tot[sec][0]+=1; tot[sec][1]+=j-i+1
for k,v in tot.items(): out.append(f"{k}: units {v[0]} lines {v[1]}")
print('\n'.join(out)); print('test modules',len(tr),'test lines',sum(b-a+1 for a,b in tr),'file lines',len(src))
