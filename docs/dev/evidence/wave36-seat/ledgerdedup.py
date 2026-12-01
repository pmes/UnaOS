# drop exact-duplicate SR rows (a chained branch merges a row trunk already has); exit 0 always
p='docs/dev/LEDGER.md'; s=open(p).read()
if '<<<<<<<' not in s:
    seen=set(); out=[]; d=0
    for l in s.split('\n'):
        if l.startswith('| SR11') or l.startswith('| SR12'):
            if l in seen: d+=1; continue
            seen.add(l)
        out.append(l)
    if d: open(p,'w').write('\n'.join(out)); print('ledger dedup',d)
