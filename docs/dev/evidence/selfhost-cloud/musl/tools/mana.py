# mana.py <out.tsv> <size>=<trace>...: the musl toolchain's calls, laid beside syscalls.tsv (the glibc one). ../../tools/ana.py reads the strace lines.
# Under ldrun a process is first ldrun (a glibc program), then the program: the change is at musl's own ARCH_SET_FS, the second of the process image.
# A gate (dlopen, dlsym) runs ldrun's code on the program's thread: from ARCH_GET_FS to the second ARCH_SET_FS after it. Both are counted as `ldrun`.
import sys,re,collections,os
E=os.path.dirname(os.path.abspath(__file__))+'/../../'
sys.path.insert(0,E+'tools'); import ana
C=collections.Counter
NR={m[1]:int(m[2]) for m in re.finditer(r'#define __NR_(\w+) (\d+)',open('/usr/include/x86_64-linux-gnu/asm/unistd_64.h').read())}
norm=lambda s:re.sub(r'/proc/\d+','/proc/self',re.sub(r'/fd/\d+','/fd/N',s))
pg=lambda x:{'build_script_build':'build-script','ld.lld':'lld-wrapper'}.get(x,x)
def read(fn):
    prog={};tg={};phase={};gate=C();shape=C()
    for p,t,s,a,ret in sorted(ana.events(fn),key=lambda e:e[1]):
        if s is None: continue
        g=tg.setdefault(p,p)
        if s=='execve' and not ana.errno(ret) and ret!='?':
            path=ana.q(a[0]); b=path.split('/')[-1]
            if '/sys/' in path and '/t/' in path: prog[g]=pg(b); phase[g]=-1; shape[pg(b),s,'']+=1; continue   # the launcher
            if '/run/' in path: prog[g]=pg(b); phase[g]=0; shape['ldrun',s,'']+=1; continue
            prog[g]='build-script' if 'build_script' in b or b.startswith('build-script') else pg(b); phase[g]=2; shape[prog[g],s,'']+=1; continue
        ph=phase.get(g,2); who=prog.get(g,'?')
        if s in('clone','clone3','vfork','fork') and (ana.num(ret) or 0)>0:
            c=ana.num(ret)
            if 'CLONE_THREAD' in ' '.join(a): tg[c]=g
            else: tg[c]=c; prog[c]=who; phase[c]=ph
        x=who
        if ph<2 or gate[p]: x='ldrun'
        if s=='arch_prctl':
            if ph==0 and 'SET_FS' in a[0]: phase[g]=1
            elif ph==1 and 'SET_FS' in a[0]: phase[g]=2; x=who
            elif ph==2 and 'GET_FS' in a[0]: gate[p]=2; x='ldrun'
            elif ph==2 and gate[p] and 'SET_FS' in a[0]: gate[p]-=1
        f=norm(ana.shape(s,a,ret)); f=ana.g(a,0) if s=='membarrier' else 'signal '+ana.g(a,-1) if s in('tkill','tgkill') else f
        shape[x,s,f]+=1; e=ana.errno(ret)
        if e: shape[x,s,'-> '+e]+=1
        if s in('openat','open','readlink','readlinkat','statx','newfstatat','access','statfs','stat','lstat','faccessat2'):
            i=0 if s in('open','readlink','access','statfs','stat','lstat') else 1
            pp=norm(ana.q(ana.g(a,i)))
            if re.match(r'^/(proc|sys|dev|etc)(/|$)',pp): shape[x,'(path)',('' if s in('open','openat') else s+' ')+pp+' '+(e or 'ok')]+=1
    return shape
if __name__=='__main__':
    out=open(sys.argv[1],'w'); out.write('size\tprogram\tnr\tsyscall\tshape\tcount\n'); mu={}; who=collections.defaultdict(C)
    sizes=[z.split('=')[0] for z in sys.argv[2:]]
    for z in sys.argv[2:]:
        k,fn=z.split('=')
        for (x,s,f),c in sorted(read(fn).items()):
            if x in('env','strace','unshare'): continue
            out.write(f'{k}\t{x}\t{NR.get(s,"")}\t{s}\t{f}\t{c}\n')
            if x!='ldrun': mu.setdefault((s,f),C())[k]+=c; mu.setdefault((s,'*'),C())[k]+=0 if f.startswith('->') else c; who[s,f][x]+=c
    gl={}
    for l in open(E+'syscalls.tsv').read().split('\n')[1:]:
        if not l: continue
        k,x,_,s,f,c=l.split('\t')
        if x in('cc','collect2'): continue
        f=norm(f); gl.setdefault((s,f),C())[k]+=int(c); gl.setdefault((s,'*'),C())[k]+=0 if f.startswith('->') else int(c); who[s,f][x]+=int(c)
    fm=lambda c:' / '.join(str(c[k]) for k in sizes); ok=lambda s,f:s in('tkill','tgkill','membarrier') and 0
    print('Counts are',' / '.join(sizes)+'. ldrun\'s own calls, and cc and collect2 of the glibc runs, are left out.')
    for t,A,B in(('## Asked by the musl toolchain and not by the glibc one',mu,gl),('## Asked by the glibc toolchain and not by the musl one',gl,mu)):
        print('\n'+t+'\n\n| call | shape | count | by |\n|---|---|---|---|')
        for (s,f),v in sorted(A.items()):
            if (s,f) in B or not sum(v[z] for z in sizes) or f=='*' and any(k[0]==s and k[1] not in('*',) for k in A): continue
            print('|',s,'|',(f or '(plain)').replace('|','\\|'),'|',fm(v),'|',', '.join(sorted(who[s,f])),'|')
    print('\n## Every call\n\n| call | nr | musl | glibc |\n|---|---|---|---|')
    for s in sorted({s for s,f in list(mu)+list(gl) if f=='*' and s!='(path)'},key=lambda s:-sum(mu.get((s,'*'),C()).values())): print('|',s,'|',NR.get(s,''),'|',fm(mu.get((s,'*'),C())),'|',fm(gl.get((s,'*'),C())),'|')
