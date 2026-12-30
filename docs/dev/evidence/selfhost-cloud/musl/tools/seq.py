# seq.py <trace>: what musl does, call by call, around a thread's birth and end, a posix_spawn and a fork (one of each, the memory calls of the program left out)
import sys,re
L=[re.match(r'(\d+) (\S+) (.*)',l.rstrip('\n')).groups() for l in open(sys.argv[1],errors='replace')]
cut=lambda r:re.sub(r' <[\d.]+>$','',re.sub(r'/root/unaos-bench/scratch/cloud/wave36/selfmusl','S',re.sub(r', \["CARGO=.*',', ...',r)))[:200]
def show(t,I): print('\n== '+t); [print(f'  {L[i][0]}  {cut(L[i][2])}') for i in I]
noise=re.compile(r'(mmap|munmap|fstat|stat|lstat|open|fcntl\(\d+<[^p]|read|readlink|close|brk|clock_gettime|getdents|lseek|write|flock)\b')
def near(i,b,a,keep=None):
    p=L[i][0]; I=[j for j in range(max(0,i-400),min(len(L),i+400)) if L[j][0]==p and (j==i or not noise.match(L[j][2]) or keep and re.match(keep,L[j][2]))]; k=I.index(i); return I[max(0,k-b):k+a+1]
T=[i for i,l in enumerate(L) if re.match(r'clone\(.*CLONE_THREAD',l[2])]
i=T[0]; show('the first thread of a process: its creator',near(i,6,1))
i=[k for k in T if k>T[3]][0]; show('a later thread: its creator (mmap PROT_NONE and mprotect make the stack)',near(i,4,1,r'mmap\(NULL, \d+, PROT_NONE'))
c=re.search(r'parent_tid=\[(\d+)\]',' '.join(L[k][2] for k in range(i,i+40) if 'parent_tid' in L[k][2]))
E=[k for k,l in enumerate(L) if l[2].startswith('exit(0')]; p=L[E[1]][0]; I=[k for k,l in enumerate(L) if l[0]==p and not noise.match(l[2])]; show('that kind of thread, all but its own work: head and end',I[:3]+[k for k in I if k<=E[1]][-4:]+[k for k in I if k>E[1]])
W=[k for k,l in enumerate(L) if 'FUTEX_WAIT, ' in l[2]]; show('pthread_join: the word all threads share as CLONE_CHILD_CLEARTID (the thread list lock), futex WITHOUT the private flag',W[:2])
i=[k for k,l in enumerate(L) if re.match(r'clone\(.*CLONE_VFORK',l[2])][0]; ch=[k for k in range(i+1,i+60) if L[k][0]!=L[i][0]]; q=L[ch[0]][0]; end=[k for k in range(i,i+200) if L[k][0]==q and L[k][2].startswith('execve(')][0]
back=[k for k in range(end,end+80) if L[k][0]==L[i][0]][:5]; show('posix_spawn (cargo asks rustc -vV)',near(i,0,0)and[k for k in range(i-4,i) if L[k][0]==L[i][0]]+[k for k in range(i,end+1) if L[k][0] in(q,L[i][0])]+back)
i=[k for k,l in enumerate(L) if l[2].startswith('fork(')][0]; q=re.search(r'= (\d+)',next(L[k][2] for k in range(i,i+90) if 'fork' in L[k][2] and '= ' in L[k][2]))[1]; end=[k for k in range(i,i+400) if L[k][0]==q and L[k][2].startswith('execve(')][0]
show('fork and execve (cargo starts rustc for a crate)',[k for k in range(i-3,end+1) if L[k][0] in(q,L[i][0])])
