# usage: hunkcheck.py <base> <arc> : flags arc '+' lines missing from the tree, or sitting away from their context line
import subprocess,sys
base,arc=sys.argv[1],sys.argv[2]
files=subprocess.run(['git','diff','--name-only',base,arc],capture_output=True,text=True).stdout.split()
for f in files:
    if not f.endswith('.rs'): continue
    d=subprocess.run(['git','diff','-U3',base,arc,'--',f],capture_output=True,text=True).stdout
    cur=open(f).read().split('\n'); idx={}
    for i,l in enumerate(cur): idx.setdefault(l,[]).append(i)
    for h in d.split('\n@@ ')[1:]:
        ls=h.split('\n')[1:]; prev=None
        for j,l in enumerate(ls):
            if l.startswith(' ') and l.strip(): prev=l[1:]
            elif l.startswith('+') and len(l.strip())>12:
                t=l[1:]; pos=idx.get(t,[])
                if not pos: print(f,'MISSING:',t.strip()[:110]); continue
                if prev is not None and len(prev.strip())>6:
                    pp=idx.get(prev,[])
                    if pp and not any(0<p-q<=40 for p in pos for q in pp): print(f,'AWAY (line',pos[0]+1,'):',t.strip()[:100])
