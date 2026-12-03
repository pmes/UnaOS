#!/usr/bin/env python3
"""Ledger rows citing the cloud seat's scratch directory: the directory is not in git and does not outlive its
container, so the path is evidence nobody can open. Each such path becomes `cloud-scratch:<wave>/<rest> (not kept)`:
the row keeps what was cited and says plainly that it is gone. Paths of other seats' scratch are left alone."""
import sys,re
pat=re.compile(r'(?:~|/root)/unaos-bench/scratch/cloud/(wave\d+)(/[A-Za-z0-9_./*{},+-]*)?')
n=0
for p in sys.argv[1:]:
    s=open(p).read()
    def f(m):
        global n; n+=1
        rest=(m.group(2) or '')
        tail=''
        while rest and rest[-1] in '.,;': tail=rest[-1]+tail; rest=rest[:-1]
        return f"cloud-scratch:{m.group(1)}{rest} (not kept){tail}"
    s2=pat.sub(f,s)
    if s2!=s: open(p,'w').write(s2)
print(n)
