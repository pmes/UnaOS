# Round 5 mention-rule re-judge, run ONCE in the seat's scratch against classes.py as it stood before MOVED was added
# (the 94 files it printed are classes.py's MOVED table). A record of how MOVED was made, not a tool to re-run on classes.py.
import sys,os,re,importlib.util,json
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))+'/..'); sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import classes
from mentions import *
R='/home/pmes/src/github.com/pmes/exec/kernelwall'
spec=importlib.util.spec_from_file_location('kw',R+'/unaos/scripts/kernelwall-check.py');kw=importlib.util.module_from_spec(spec);spec.loader.exec_module(kw)
K=R+'/unaos/crates/kernel/src'
files=[l.strip() for l in open(os.path.dirname(os.path.abspath(__file__))+'/../files.txt')]
code={};ws={}
for f in files:
    t=open(os.path.join(K,f),encoding='utf-8',errors='replace').read()
    if f.endswith('.rs'): ws[f],code[f]=kw.lex2(t)
pathdecl={}
for f,w in ws.items():
    for m in re.finditer(r'#\s*\[\s*path\s*=\s*"([^"]*)"\s*\]\s*(?:#\s*\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)',w):
        t=os.path.normpath(os.path.join(os.path.dirname(f),m.group(1)))
        pathdecl[t]=modsegs(f)
APP=classes.APP
MIXED={f for f,(o,why) in APP.items() if 'split owed' in why}
pats=mod_patterns(list(APP),pathdecl)
appcr=sorted({n.replace('-','_') for n,v in classes.DEPS.items() if v[0]=='APP-DEBT'}|{'raw_core','svg_core'})
out={}
for f in files:
    if f in APP or f not in code: continue
    hit=count_mentions(code[f],pats,f)
    cr=kw.symbol_counts(code[f],appcr)
    pure={k:v for k,v in hit.items() if k not in MIXED}
    if pure or cr:
        by={}
        for k,v in pure.items(): by[APP[k][0]]=by.get(APP[k][0],0)+v
        for c,v in cr.items():
            o=[d[1] for n,d in classes.DEPS.items() if n.replace('-','_')==c]
            o=o[0] if o else 'FACET'
            by[o]=by.get(o,0)+v
        owner=max(by.items(),key=lambda t:t[1])[0]
        names=', '.join('%s %d'%(k,v) for k,v in sorted(pure.items(),key=lambda t:-t[1]))
        crs=', '.join('%s %d'%(k,v) for k,v in sorted(cr.items(),key=lambda t:-t[1]))
        out[f]={'class':'APP-DEBT','owner':owner,'why':'mixed by the mention rule: names app code (%s) (split owed: the kernel part stays)'%('; '.join(x for x in (names,crs) if x)),'hit':hit,'cr':cr}
    else:
        out[f]={'class':'KERNEL','hit':hit,'cr':cr,'handoff':sorted(hit)}
json.dump({'out':out,'pathdecl':pathdecl},open(os.path.dirname(os.path.abspath(__file__))+'/rejudge.json','w'),indent=1)
mv=[f for f,v in out.items() if v['class']=='APP-DEBT']
print('moved',len(mv))
for f in sorted(mv): print(' ',f,out[f]['owner'],'|',out[f]['why'][37:200])
ho=[f for f,v in out.items() if v['class']=='KERNEL' and v['hit']]
print('kernel with hand-offs',len(ho))
for f in sorted(ho): print(' ',f,out[f]['hit'])
