import re,sys
path=sys.argv[1] if len(sys.argv)>1 else 'handlers/stria/src/nle_face.rs'
src=open(path).read().split('\n')
def span(i):
    d=0;j=i;st=False
    while j<len(src):
        line=re.sub(r'"(\\.|[^"\\])*"','""',src[j]); line=re.sub(r"'(\\.|[^'\\])'","''",line); line=line.split('//')[0] if '//' in line else line
        for ch in line:
            if ch=='{': d+=1; st=True
            elif ch=='}': d-=1
        if st and d<=0: return j
        if not st and line.rstrip().endswith(';'): return j
        j+=1
    return j
tr=[(i,span(i+1)) for i,l in enumerate(src) if l.startswith('#[cfg(test)]') and i+1<len(src) and src[i+1].startswith('mod ')]
intest=lambda i: any(a<=i<=b for a,b in tr)
tok=re.compile(r'format!|String::from|\.to_string\(\)|push_str')
res=[]
for i,l in enumerate(src):
    m=re.match(r'\s*(pub(\([^)]*\))? )?(const )?fn (\w+)',l)
    if not m or intest(i): continue
    j=span(i)
    body='\n'.join(src[i:j+1])
    n=len(tok.findall(body))
    if n: res.append((i+1,j+1,j-i+1,m.group(4),n))
for r in res: print("%6d-%6d %4d %s tok=%d"%r)
print("fns",len(res),"lines",sum(r[2] for r in res))
