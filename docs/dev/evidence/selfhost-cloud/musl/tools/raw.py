import sys,re,collections
c=collections.Counter()
for f in sys.argv[1:]:
    fs={}
    for l in open(f,errors='replace'):
        m=re.match(r'(\d+)\s+(\w+)\((.*)',l)
        if not m: continue
        p,s,r=m[1],m[2],m[3]; a=re.split(r'[,)]\s*| <unfin',r)
        if s=='execve': fs[p]=0 if '/run/' in r or '/t/' in r else 2; continue
        if s=='arch_prctl':
            if 'SET_FS' in r: fs[p]=fs.get(p,9)+1
            continue
        who='ldrun, a glibc program' if fs.get(p,9)<2 else 'the musl programs'
        v=a[4] if s=='mmap' else a[0]
        c[who,s+(', its fd' if s=='mmap' else ''),{'0xffffffffffffff9c':'-100 in 64 bits','0xffffff9c':'-100 in 32 BITS','0xffffffffffffffff':'-1 in 64 bits','0xffffffff':'-1 in 32 BITS'}.get(v,'a number' if len(v)<8 else v)]+=1
for k,n in sorted(c.items()): print(f'{n:7}',*k,sep='  ')
