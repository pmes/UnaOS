# usage: rowmerge3.py <base-rev> <arc-rev>  : applies the arc's L90 clause edits onto the conflicted/HEAD handlers.md row
import subprocess,sys,difflib,re
def row(rev):
    return subprocess.run(['git','show',rev+':docs/dev/blueprint/handlers.md'],capture_output=True,text=True).stdout.split('\n')[89]
def toks(r): return re.split(r'(?=, AETHER-)',r)
base,arc=row(sys.argv[1]),row(sys.argv[2])
p='docs/dev/blueprint/handlers.md'; s=open(p).read().split('\n')
a=[i for i,l in enumerate(s) if l.startswith('<<<<<<<')]
if a:
    a=a[0]; b=[i for i,l in enumerate(s) if l.startswith('>>>>>>>')][0]; head=s[a+1]
else: a=b=89; head=s[89]
tb,ta=toks(base),toks(arc)
sm=difflib.SequenceMatcher(None,tb,ta,autojunk=False); ok=True
for t,i1,i2,j1,j2 in sm.get_opcodes():
    if t=='equal': continue
    old=''.join(tb[i1:i2]); new=''.join(ta[j1:j2])
    if t=='insert':
        anc=tb[i1-1]
        if head.count(anc)==1: head=head.replace(anc,anc+new); print('ins after',anc[:60])
        elif i1==len(tb): head=head+new; print('appended')
        else: print('FAIL insert anchor',head.count(anc),repr(anc[:120])); ok=False
    else:
        if head.count(old)==1: head=head.replace(old,new); print('repl',old[:70].replace('\n',' '))
        else:
            print('FAIL replace count',head.count(old),'\n OLD',repr(old[:400]),'\n NEW',repr(new[:400])); ok=False
if ok:
    s[a:b+1]=[head]; open(p,'w').write('\n'.join(s)); print('lines',len(s)-1,'paren',head.count('(')-head.count(')'))
sys.exit(0 if ok else 1)
