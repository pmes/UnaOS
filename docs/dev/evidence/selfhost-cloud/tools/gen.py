import sys,re,json,collections; sys.path.insert(0,'/root/unaos-bench/scratch/cloud/wave36/selfsurf')
import ana
C=collections.Counter; S='/root/unaos-bench/scratch/cloud/wave36/selfsurf/'; D='/home/user/exec/selfsurf/docs/dev/evidence/selfhost-cloud/'
SZ=[('hello','hello'),('elf','elf_core'),('vertex','vertex'),('abiprobe','abiprobe')]
NR={m[1]:int(m[2]) for m in re.finditer(r'#define __NR_(\w+) (\d+)',open('/usr/include/x86_64-linux-gnu/asm/unistd_64.h').read())}
table=set(map(int,open(S+'table.txt').read().split()))
A={k:ana.analyse(S+'tr/'+k+'.trace') for k,_ in SZ}
norm=lambda s:re.sub(r'/proc/\d+','/proc/self',re.sub(r'/fd/\d+','/fd/N',s))
pg=lambda x:{'build_script_build':'build-script','ld.lld':'lld-wrapper'}.get(x,x)
tsv=['size\tprogram\tnr\tsyscall\tshape\tcount']; sh={}; cnt={}; er={}; prog=collections.defaultdict(set)
for k,l in SZ:
    r=A[k]; z=C()
    for (x,s,f),c in r['shape'].items():
        if x=='env': continue
        z[pg(x),s,norm(f)]+=c; sh.setdefault(s,{}).setdefault(norm(f),C())[l]+=c; cnt.setdefault(s,C())[l]+=c; prog[s].add(pg(x))
    for (x,s,e),c in r['err'].items():
        if x!='env': er.setdefault(s,C())[e]+=c; z[pg(x),s,'-> '+e]+=c
    for (x,p,e),c in r['special'].items():
        if x!='env': z[pg(x),'(path)',norm(p)+' '+e]+=c
    for (x,s,f),c in sorted(z.items()): tsv.append('\t'.join([l,x,str(NR.get(s,'')),s,f,str(c)]))
open(D+'syscalls.tsv','w').write('\n'.join(tsv)+'\n')
L=[l for _,l in SZ]; out=[]
out.append('| syscall | nr | '+' | '.join(L)+' | made by | errors met (all four) | trunk copy |\n|---|---|'+'---|'*len(L)+'---|---|---|')
for s in sorted(cnt,key=lambda s:-sum(cnt[s].values())):
    out.append('| `%s` | %s | %s | %s | %s | %s |'%(s,NR.get(s,''),' | '.join(str(cnt[s][l]) for l in L),', '.join(sorted(prog[s])),', '.join(f'{e} {c}' for e,c in er.get(s,C()).most_common(4)),'yes' if NR.get(s) in table else '**no**'))
out.append('| total | | '+' | '.join(str(sum(cnt[s][l] for s in cnt)) for l in L)+' | | | |')
open(S+'t_calls.md','w').write('\n'.join(out)+'\n')
o=[]
for s in sorted(sh):
    fs=sh[s]
    if set(fs)=={''}: continue
    o.append(f'- `{s}`')
    for f,c in sorted(fs.items(),key=lambda z:-sum(z[1].values()))[:40]: o.append('  - %s : %s'%(' / '.join(str(c[l]) for l in L),f or '(plain)'))
open(S+'t_shapes.md','w').write('\n'.join(o)+'\n')
print(len(cnt),'distinct', len(tsv)); print('\n'.join(out)); 
for k,l in SZ: r=A[k]; print(l,r['peakT'],r['peakP'],r['depth'],r['nproc'],sum(r['rb'].values()),sum(r['wb'].values()),len(r['opened']),sum(r['files'].values()))
