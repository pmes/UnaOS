import sys; sys.path.insert(0,'/root/unaos-bench/scratch/cloud/wave36/selfsurf')
from ana import *
S='/root/unaos-bench/scratch/cloud/wave36/selfsurf/tr/'
for n in sys.argv[1:]:
    ev=sorted(events(S+n+'.trace'),key=lambda e:e[1]); first=ev[0][0]; tg={first:first}; pr={}; live=collections.defaultdict(set); live[first]={first}; mx=C(); mxth=C(); mfd=C(); args=(0,0);env=(0,0); dele=C(); maxpath=0; mapped=collections.defaultdict(dict); dead=set(); ren=C(); big=0; sz=C(); err=C(); cum=C(); utim=C(); links=C(); usrpipe=C(); fsf=C()
    for p,t,k,a,ret in ev:
        if k is None: continue
        T=tg.setdefault(p,p); live[T].add(p) if not live[T] and T not in dead else None; e=errno(ret); x=pr.get(T,'?')
        if k=='execve' and not e and ret!='?':
            b=q(a[0]).split('/')[-1]; pr[T]='build-script' if b.startswith('build') else b; mapped[T]={}
            av=re.findall(r'"((?:[^"\\]|\\.)*)"',a[1]); en=re.findall(r'"((?:[^"\\]|\\.)*)"',a[2])
            args=max(args,(sum(len(z)+1 for z in av),len(av))); env=max(env,(sum(len(z)+1 for z in en),len(en)))
        if k in('clone','clone3','vfork') and (num(ret) or 0)>0:
            c=num(ret)
            if 'CLONE_THREAD' in ' '.join(a): tg[c]=T; live[T].add(c); mxth[x]=max(mxth[x],len(live[T]))
            else: tg[c]=c; live[c]={c}; pr[c]=x; 
        if k=='exit': live[T].discard(p)
        if k=='exit_group': live[T]=set(); mapped[T]={}; dead.add(T)
        if T in dead: continue
        if k=='munmap':
            l=int(a[0],16); h=l+(num(a[1]) or 0)
            for b0 in [b0 for b0 in mapped[T] if l<=b0<h]: del mapped[T][b0]
        if k in('openat','open','dup2','pipe2','socketpair') and not e:
            for z in ([num(ret)] if k[0] in 'od' else [int(y) for y in re.findall(r'(\d+)<',' '.join(a))]): mfd[x]=max(mfd[x],z or 0)
        if '(deleted)' in ' '.join(a) : dele[x,k,re.sub(r'.*?<([^>]*)>.*',r'\1',' '.join(a))[-70:]]+=1
        for z in (a[:2] if k in('openat','open','statx','newfstatat','access','mkdir','readlink','unlink','rename') else []):
            if z.startswith('"/') : maxpath=max(maxpath,len(z)-2)
        if k=='mmap' and not e:
            f=fdp(g(a,4))
            if f: mapped[T][int(ret.split()[0].split('<')[0],16)]=f; sz[f]=max(sz[f],num(a[1]) or 0)
        if k in('unlink','rename') and not e:
            f=q(a[0]); o=[pr.get(z) for z,m in mapped.items() if f in m.values()]
            if o: ren[k,x,tuple(o),re.sub(r'[0-9a-f]{16}|rustc\w{6}','H',f.split('/')[-1])]+=1
        if e: err[k,e]+=1
        if k=='utimensat': utim[x,' '.join(a)[:150]]+=1
        if k=='linkat': links[x,e]+=1
        if k in('statfs',): fsf[x,q(a[0])]+=1
    print('==',n,'max live threads/proc',dict(mxth),'max fd',dict(mfd),'argv bytes,n',args,'env',env,'maxpath',maxpath)
    print(' deleted-file use',dele.most_common(12)); print(' unlinked/renamed while mapped',ren.most_common(12)); print(' biggest file maps',[(k.split('/')[-1],v) for k,v in sz.most_common(6)])
    print(' errs',err.most_common(60)); print(' utim',list(utim.items())[:3]); print(' link',links); print(' statfs',fsf.most_common(8))
