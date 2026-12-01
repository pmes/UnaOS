# rowclause.py <base> <arc> <SRid>: for every `WORD BUILT by <SRid> (...)` clause the arc wrote, replace HEAD's owed `WORD (...)` / bare WORD (as the base had it) in place. Exit 1 if any cannot be placed once.
import subprocess,sys,re
g=lambda r:subprocess.run(['git','show',r+':docs/dev/blueprint/handlers.md'],capture_output=True,text=True).stdout
H=g('HEAD').split('\n'); h=H[89]; b=g(sys.argv[1]).split('\n')[89]; t=g(sys.argv[2]).split('\n')[89]; sr=sys.argv[3]
def clause(s,i):  # s[i] == '(' -> index after its matching ')'
    d=0
    for k in range(i,len(s)):
        if s[k]=='(': d+=1
        elif s[k]==')':
            d-=1
            if d==0: return k+1
    return -1
n=0
for m in re.finditer(r'(AETHER-[A-Z0-9-]+) BUILT by '+re.escape(sr)+r' \(',t):
    w=m.group(1); e=clause(t,m.end()-1); new=t[m.start():e]
    if new in h: continue
    cands=[]
    for mb in re.finditer(re.escape(w)+r'(?![A-Z0-9-])',b):
        j=mb.end()
        if b[j:j+2]==' (' : cands.append(b[mb.start():clause(b,j+1)])
        if not b[j:].startswith(' BUILT'): cands.append(w)
    done=False
    for old in sorted(set(cands),key=len,reverse=True):
        pat=re.escape(old)+r'(?![A-Z0-9-])(?! BUILT)(?! \()' if old==w else re.escape(old)
        hits=list(re.finditer(pat,h))
        if len(hits)==1: h=h[:hits[0].start()]+new+h[hits[0].end():]; done=True; n+=1; break
    if not done: print('rowclause: cannot place',w); sys.exit(1)
if n==0: print('rowclause: nothing to place'); sys.exit(1)
H[89]=h; open('docs/dev/blueprint/handlers.md','w').write('\n'.join(H))
print('rowclause ok placed',n,'lines',len(H),'balance',h.count('(')-h.count(')'))
