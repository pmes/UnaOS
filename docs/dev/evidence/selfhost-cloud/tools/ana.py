import re,sys,json,collections
C=collections.Counter
HEAD=re.compile(r'^(\d+)\s+(\d+\.\d+) (.*)$')
def split(a):
    out=[];d=0;q=False;b='';i=0
    while i<len(a):
        c=a[i]
        if q:
            b+=c
            if c=='\\': i+=1; b+=a[i] if i<len(a) else ''
            elif c=='"': q=False
        elif c=='"': q=True;b+=c
        elif c in '([{': d+=1;b+=c
        elif c in ')]}': d-=1;b+=c
        elif c==','and d==0: out.append(b.strip());b=''
        else: b+=c
        i+=1
    if b.strip(): out.append(b.strip())
    return out
def events(fn):
    pend={}
    for l in open(fn,errors='replace'):
        m=HEAD.match(l.rstrip('\n'))
        if not m: continue
        p,t,r=int(m[1]),float(m[2]),m[3]
        if r.startswith('+++') or r.startswith('---'): yield p,t,None,r,None; continue
        if r.endswith('<unfinished ...>'): pend[p]=(t,r[:-16].rstrip()); continue
        x=re.match(r'<\.\.\. (\w+) resumed>(.*)$',r)
        if x:
            if p not in pend: continue
            t,h=pend.pop(p); r=h+' '+x[2].lstrip()
        x=re.match(r'^(\w+)\((.*)\)\s+= (.*)$',r)
        if x: yield p,t,x[1],split(x[2]),x[3]
        else:
            x=re.match(r'^(\w+)\((.*)$',r)
            if x: yield p,t,x[1],split(x[2]),'?'
    for p,(t,h) in pend.items():
        x=re.match(r'^(\w+)\((.*)$',h)
        if x: yield p,t,x[1],split(x[2]),'?'
EMP='""'
fdp=lambda s:(re.match(r'^-?\w+<(.*)>$',s) or [None,None])[1]
q=lambda s:s.strip('"')
def num(s):
    m=re.match(r'^(-?\d+)',s); return int(m[1]) if m else None
def errno(ret):
    m=re.match(r'^-1 (\w+)',ret); return m[1] if m else ''
def kind(p):
    if p is None: return 'none'
    if p.startswith('pipe:'): return 'pipe'
    if p.startswith('socket:') or p.startswith('UNIX') or p.startswith('TCP'): return 'socket'
    if p.startswith('anon_inode'): return p.split('>')[0]
    if p.startswith('/dev/') or p.startswith('/proc') or p.startswith('/sys/'): return p
    return 'file'
def g(a,i,d=''): return a[i] if i<len(a) else d
def lenclass(n):
    if n is None: return '?'
    return '<=4K' if n<=4096 else '<=64K' if n<=65536 else '<=1M' if n<=1<<20 else '<=64M' if n<=1<<26 else '>64M'
def sigact(a):
    s=g(a,1)
    if s=='NULL': return g(a,0)+' query'
    h=re.search(r'sa_handler=(\w+)',s); h=h[1] if h else '?'
    f=re.search(r'sa_flags=([\w|]+)',s); f=f[1] if f else ''
    return f"{g(a,0)} {'handler' if h.startswith('0x') else h} {f}"
def shape(n,a,ret):
    if n in('openat','open'):
        i=1 if n=='openat' else 0; return ('AT_FDCWD ' if g(a,0).startswith('AT_FDCWD') else 'dirfd ' if n=='openat' else '')+g(a,i+1)+(' mode='+g(a,i+2) if len(a)>i+2 else '')
    if n=='mmap': return f"{g(a,2)} {g(a,3)} {'anon' if g(a,4)=='-1' else 'file' if kind(fdp(g(a,4)))=='file' else kind(fdp(g(a,4)))} addr={'NULL' if g(a,0)=='NULL' else 'given'}"
    if n=='mprotect': return g(a,2)
    if n=='madvise': return g(a,2)
    if n=='mremap': return g(a,3)
    if n in('clone','clone3'):
        s=' '.join(a); m=re.search(r'flags=([\w|]+)',s); return (m[1] if m else s[:80])+(' set_tid' if 'set_tid=' in s else '')
    if n=='futex': return g(a,1)+(' timeout' if 'WAIT' in g(a,1) and g(a,3)!='NULL' else '')
    if n=='ioctl': return g(a,1)+' on '+kind(fdp(g(a,0)))
    if n=='fcntl': return ' '.join(x if not x.startswith('{') else re.sub(r'l_len=[\d]+','l_len=N',x) for x in a[1:3])
    if n=='prctl':
        s=g(a,0)
        return s+('' if s in('PR_SET_NAME','PR_SET_VMA','PR_GET_NAME') else ' '+g(a,1)[:30])
    if n in('socket','socketpair'): return ' '.join(a[:3])
    if n in('connect','bind'): return g(a,1)[:80]
    if n=='prlimit64': return g(a,1)+(' set' if g(a,2)!='NULL' else ' get')
    if n in('getrlimit','setrlimit'): return g(a,0)
    if n=='rt_sigaction': return sigact(a)
    if n=='rt_sigprocmask': return g(a,0)+' '+(g(a,1) if len(g(a,1))<60 else g(a,1)[:57]+'...')
    if n=='statx': return f"{'path' if g(a,1)!=EMP else 'fd'} {g(a,2)} {g(a,3)}"
    if n=='newfstatat': return f"{'path' if g(a,1)!=EMP else 'fd'} {g(a,3)}"
    if n=='fstat': return kind(fdp(g(a,0)))
    if n in('access','faccessat','faccessat2'): return ' '.join(a[1 if n=='access' else 2:])
    if n in('poll','ppoll'): return 'fds=%s timeout=%s'%(g(a,1),'NULL' if g(a,2)=='NULL' else g(a,2) if n=='poll' else 'ts')
    if n=='wait4': return g(a,2)+(' rusage' if g(a,3)!='NULL' else '')
    if n=='waitid': return g(a,0)+' '+g(a,3)
    if n in('pipe2','epoll_create1','dup3'): return g(a,-1) if n!='dup3' else g(a,2)
    if n=='eventfd2': return ' '.join(a)
    if n=='lseek': return g(a,2)
    if n=='getrandom': return f"len={g(a,1)} {g(a,2)}"
    if n=='flock': return g(a,1)
    if n in('read','write','readv','writev','pread64','pwrite64'): return kind(fdp(g(a,0)))
    if n=='sigaltstack': return 'disable' if 'SS_DISABLE' in g(a,0) else 'query' if g(a,0)=='NULL' else 'set '+(re.search(r'ss_size=\d+',g(a,0)) or [''])[0]
    if n in('unlinkat','mkdirat','linkat','renameat2','fallocate','close_range','membarrier','copy_file_range','sendfile','memfd_create','landlock_create_ruleset','utimensat'): 
        s=g(a,-1) if n!='fallocate' else g(a,1)
        return s if len(s)<50 and '"' not in s else ''
    if n in('mkdir','chmod','fchmod','umask'): return 'mode='+g(a,-1)
    if n=='set_robust_list': return g(a,1)
    if n=='rseq': return ' '.join(a[1:])
    if n=='arch_prctl': return g(a,0)
    if n in('sched_getaffinity','sched_setaffinity'): return 'size='+g(a,1)
    if n=='clock_nanosleep' or n=='clock_gettime': return g(a,0)
    if n=='munmap': return lenclass(num(g(a,1)))
    if n=='brk': return 'query' if g(a,0)=='NULL' else 'grow'
    return ''
def analyse(fn,ig=()):
    ev=sorted(events(fn),key=lambda e:e[1])
    tg={};prog={};par={};dep={};first=ev[0][0]
    def P(p): return prog.get(tg.get(p,p),'?')
    R=dict(sys=C(),shape=C(),err=C(),files=C(),dirs=C(),rb=C(),wb=C(),rk=C(),wk=C(),special=C(),execs=[],pipes={},maxmap=(0,'',''),mapb=C(),env=collections.defaultdict(set),conn=[],sigs=C(),opened=set(),thr=C(),exit=C(),prlim=set(),mapmax=C(),wfiles=set())
    tg[first]=first;dep[first]=1;live={first};pl={first};pkT=pkP=1;pdep=1
    for p,t,n,a,ret in ev:
        if n is None:
            if a.startswith('+++'): live.discard(p); pl.discard(p); R['exit'][a.strip('+ ')]+=1
            else: R['sigs'][P(p)+' '+(re.search(r'--- (\w+)',a) or ['',''])[1]]+=1
            continue
        if p not in tg: tg[p]=p; dep.setdefault(p,1)
        if n=='execve':
            if errno(ret)=='' and ret!='?':
                b=q(a[0]).split('/')[-1]
                if b.startswith('build-script'): b='build-script'
                prog[p]=b; e=dict(x.split('=',1) for x in re.findall(r'"((?:[^"\\]|\\.)*)"',a[2]) if '=' in x)
                R['execs'].append((t,p,b,q(a[0]),a[1],dep.get(p,1),e))
                for k in e: R['env'][b].add(k)
                for k,v in e.items():
                    if 'jobserver' in v: R.setdefault('js',set()).add(v)
        x=P(p); R['sys'][x,n]+=1; R['shape'][x,n,shape(n,a,ret)]+=1
        e=errno(ret)
        if e: R['err'][x,n,e]+=1
        if n in('clone','clone3','vfork','fork') and (num(ret) or 0)>0:
            c=num(ret); s=' '.join(a)
            if 'CLONE_THREAD' in s: tg[c]=tg.get(p,p); R['thr'][tg[c]]+=1
            else: tg[c]=c; prog[c]=x; par[c]=tg[p]; dep[c]=dep.get(tg[p],1)+1; pl.add(c); pdep=max(pdep,dep[c])
            live.add(c); pkT=max(pkT,len(live)); pkP=max(pkP,len(pl))
        if n=='exit': live.discard(p)
        if n=='exit_group':
            for z in [z for z in live if tg.get(z,z)==tg.get(p,p)]: live.discard(z)
            pl.discard(tg.get(p,p))
        if n in('openat','open'):
            i=1 if n=='openat' else 0; path=q(a[i])
            if e=='' :
                path=fdp(ret.split(' ')[0]) or path
                R['files'][path]+=1; R['opened'].add(path)
                if 'O_WRONLY' in a[i+1] or 'O_RDWR' in a[i+1]: R['wfiles'].add(path)
            if re.match(r'^/(proc|sys|dev)(/|$)',q(a[i])): R['special'][x,q(a[i]) ,e or 'ok']+=1
        elif n in('readlink','readlinkat','statx','newfstatat','access','statfs'):
            i=0 if n in('readlink','access','statfs') else 1
            pp=q(g(a,i))
            if re.match(r'^/(proc|sys|dev)(/|$)',pp): R['special'][x,n+' '+pp,e or 'ok']+=1
        if n in('read','pread64','readv','write','pwrite64','writev') and e=='' and ret!='?':
            b=num(ret) or 0; f=fdp(g(a,0)); w='w' if 'write' in n else 'r'
            R[w+'b'][f or '?']+=b; R[w+'k'][x,kind(f)]+=b
            if f and f.startswith('pipe:'): d=R['pipes'].setdefault(f,{}); d.setdefault((x,w),[0,0]); d[x,w][0]+=1; d[x,w][1]+=b
        if n=='mmap' and e=='':
            l=num(g(a,1)) or 0
            if l>R['maxmap'][0]: R['maxmap']=(l,x,' '.join(a[:6]))
            R['mapmax'][x]=max(R['mapmax'][x],l)
            f=fdp(g(a,4))
            if f: R['mapb'][x]+=l
        if n in('connect','bind','sendto'): R['conn'].append((x,n,' '.join(a)[:200],ret))
    R.update(peakT=pkT,peakP=pkP,depth=pdep,nproc=len({v for v in tg.values()}),nexec=len(R['execs']),wall=ev[-1][1]-ev[0][1],maxthr=max(R['thr'].values() or [0])+1,progof=prog,nthreads=sum(R['thr'].values()))
    return R
if __name__=='__main__':
    S='/root/unaos-bench/scratch/cloud/wave36/selfsurf/tr/'
    for n in sys.argv[1:]:
        r=analyse(S+n+'.trace')
        print('=====',n,{k:r[k] for k in('peakT','peakP','depth','nproc','nexec','wall','maxthr','nthreads','maxmap')}, 'syscalls',sum(r['sys'].values()))
        print('jobserver',r.get('js')); print('sigs',dict(r['sigs'])); print('exit',dict(r['exit'])); print('conn',r['conn'][:9])
        print('execs',C(e[2] for e in r['execs'])); print('distinct files',len(r['opened']),'opens',sum(r['files'].values()),'read',sum(r['rb'].values()),'written',sum(r['wb'].values()),'rk',r['rk'].most_common(9),'wk',r['wk'].most_common(9))
        print('mapmax',dict(r['mapmax']),'filemapped',dict(r['mapb']))
        tot=C()
        for (x,s),c in r['sys'].items(): tot[s]+=c
        print(tot.most_common())
