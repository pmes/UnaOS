# usage: rowins.py <arc-commit>  -- place the arc's appended L90 clause into HEAD's row
import subprocess,sys
base,arc=sys.argv[1],sys.argv[2]
def row(rev): return subprocess.check_output(['git','show',rev+':docs/dev/blueprint/handlers.md']).decode().split('\n')[89]
b=row(base); a=row(arc); h=row("HEAD")
p=0
while p<min(len(a),len(b)) and a[p]==b[p]: p+=1
s=0
while s<min(len(a),len(b))-p and a[-1-s]==b[-1-s]: s+=1
ins=a[p:len(a)-s]; rem=b[p:len(b)-s]
anc=b[max(0,p-200):p]
print('ins',len(ins),'rem',len(rem),'anchor count',h.count(anc)); print(repr(ins[:90]))
if rem!='' or h.count(anc)!=1: sys.exit('MANUAL')
i=h.index(anc)+len(anc); new=h[:i]+ins+h[i:]
ls=subprocess.check_output(['git','show','HEAD:docs/dev/blueprint/handlers.md']).decode().split('\n'); ls[89]=new
open('docs/dev/blueprint/handlers.md','w').write('\n'.join(ls))
print('balance',new.count('(')-new.count(')'),'lines',len(ls)-1)
