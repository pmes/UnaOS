# usage: tailfix.py <base> <arc> : moves an arc's named tail block to the file end when autocompose spliced it mid-file
import subprocess,sys
base,arc=sys.argv[1],sys.argv[2]
files=subprocess.run(['git','diff','--name-only',base,arc],capture_output=True,text=True).stdout.split()
for f in files:
    if not f.endswith('.rs') or f.endswith('engine_tests.rs'): continue
    d=subprocess.run(['git','diff',base,arc,'--',f],capture_output=True,text=True).stdout
    hs=d.split('\n@@ ')
    if len(hs)<2: continue
    ls=hs[-1].split('\n')[1:]
    add=[l[1:] for l in ls if l.startswith('+')]
    k=[i for i,l in enumerate(add) if l.startswith('// ---- ')]
    if not k: continue
    blk=add[k[0]:]
    while blk and blk[-1]=='': blk.pop()
    s=open(f).read().split('\n')
    pos=[i for i,l in enumerate(s) if l==blk[0]]
    if len(pos)!=1: print(f,'marker count',len(pos)); continue
    i=pos[0]
    if s[i:i+len(blk)]!=blk: print(f,'block not contiguous'); continue
    rest=[l for l in s[i+len(blk):] if l.strip()]
    if not rest: print(f,'ok at end'); continue
    i0=i-1 if s[i-1]=='' else i
    del s[i0:i+len(blk)]
    while s and s[-1]=='': s.pop()
    s+=['']+blk+['']
    open(f,'w').write('\n'.join(s)); print(f,'MOVED to end (was line',i+1,')')
