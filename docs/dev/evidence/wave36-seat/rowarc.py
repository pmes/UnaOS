# rowarc.py <base> <arc> : HEAD's L90 with the arc's own span (arc vs base) replaced in place
import subprocess,sys
g=lambda r:subprocess.run(['git','show',r+':docs/dev/blueprint/handlers.md'],capture_output=True,text=True).stdout.split('\n')[89]
a=g(sys.argv[1]); b=g(sys.argv[2]); h=g('HEAD')
p=0
while a[p]==b[p]: p+=1
s=0
while a[-1-s]==b[-1-s]: s+=1
for pad in (80,40,20,8):
    old=a[max(0,p-pad):len(a)-s+pad]; new=b[max(0,p-pad):len(b)-s+pad]
    if h.count(old)==1: break
print('pad',pad,'hits',h.count(old),'old',len(old),'new',len(new)); print('OLD',repr(old[:300])); print('NEW',repr(new[:300]))
if h.count(old)!=1: sys.exit(1)
L=subprocess.run(['git','show','HEAD:docs/dev/blueprint/handlers.md'],capture_output=True,text=True).stdout.split('\n'); L[89]=h.replace(old,new)
open('docs/dev/blueprint/handlers.md','w').write('\n'.join(L))
print('lines',len(L),'balance',L[89].count('(')-L[89].count(')'),'grew',len(L[89])-len(h))
