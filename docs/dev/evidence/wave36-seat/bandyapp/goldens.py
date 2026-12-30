import re,sys,hashlib
s=sys.stdin.read()
g=re.findall(r'r#"(.*?)"#',s,re.S)
new=[x for x in g if 'SurfaceState' in x or 'SurfaceNotch' in x]
old=[x for x in g if x not in new]
if len(sys.argv)>1: [print(hashlib.sha256(x.encode()).hexdigest()[:16],x) for x in old]
else: print(len(old),'goldens',hashlib.sha256('\n'.join(old).encode()).hexdigest(),'new',len(new))
