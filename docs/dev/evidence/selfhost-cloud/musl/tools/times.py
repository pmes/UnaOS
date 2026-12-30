import re,sys,collections
c=collections.Counter(); who={}; sets=[]; pend={}
for l in open(sys.argv[1],errors='replace'):
    m=re.match(r'(\d+)\s+(.*)',l); p,r=m[1],m[2]
    x=re.match(r'(\w+)\((.*)',r)
    if not x: continue
    s,a=x.groups()
    if s=='execve': who[p]=re.search(r'"([^"]*)"',a)[1].split('/')[-1]; continue
    q=re.search(r'"([^"]*)"',a); path=q[1] if q else ''
    by='path' if path else 'descriptor'
    if s=='utimensat' or s.startswith('ut') or s.startswith('fut'): sets.append((s,by,re.sub(r'.*/(tproj|proj)/','',path) or a[:80],re.sub(r'<[^>]*>','',a).split(', ',2)[2][:230])); continue
    if s=='fstat' or (s in('statx','newfstatat') and not path): f=re.search(r'<([^>]*)>',a); path=f[1] if f else ''; by='descriptor'
    kind='source' if re.search(r'proj/(src/.*|build)\.rs$',path) else 'dep-info' if '/dep-' in path or path.startswith('dep-') or path.endswith('.d') else 'invoked.timestamp' if 'invoked' in path else 'rlib, rmeta' if re.search(r'proj.*\.(rlib|rmeta)$',path) else None
    if kind: c[kind,s,by,'cargo' if who.get(p)=='cargo' or p not in who else who[p]]+=1
for k,n in sorted(c.items()): print(f'  {k[0]}: {n} by {k[2]}, {k[1]}, in {k[3]} (or a thread)')
for s in sets: print('  SET',*s)
