import re,subprocess,sys
S='/root/unaos-bench/scratch/cloud/wave36/lanebench/'; T='/home/user/exec/lanebench/tools/una-lane/'
K=S+'benche/unaos/crates/kernel/src/'; DIR=K+'arch/x86_64/linuxabi'
SAME='same'
C={
'0,17':('read',None,'read','at most 1 MiB a call, in pieces of 256 KiB with the core given up between them; one call at a time moves the place of an open file'),
'desc-write':('note',None,'read','a pipe takes what fits and returns, also when blocking; a file is written in pieces of 16 to 256 KiB, each a commit, by the disk\'s speed; O_APPEND asks the size anew'),
'path':('note',None,'read','a path is normalised by its letters, at most 4096 bytes; a folder\'s descriptor and AT_FDCWD are read as 32-bit numbers, whatever the upper half'),
'stat-fd':SAME,'8':SAME,
'9':('mmap',None,'read','EACCES for writable and executable; the hint is ignored; ENOMEM for more writable memory than Linux programs may have now, but with MAP_NORESERVE, and past 65,530 ranges'),
'10':SAME,'11':SAME,'12':('linux',None,'-','brk, up to 1008 MiB; it does not grow past the memory Linux programs may have'),'27':SAME,'28':SAME,
'page':('note',None,'read','an unread page is an error; past the end SIGBUS; with the memory full the largest Linux program is ended by signal 9, and that is said'),
'25':('linux',None,'-','mremap; ENOMEM before anything has moved'),
'74,75':('fsync+flush',None,'read','the changed mapped pages of the file go home, then the disk\'s own flush, for a folder too; EIO once to each open file; a pipe EINVAL; a disk that cannot be asked (USB) answers 0, said once in the log'),
'16':('ioctl+con',None,'read','fd_ioctl first: FIONBIO, FIONREAD, FIOCLEX, FIONCLEX on any descriptor; then TCGETS and TIOCGWINSZ of the console alone; everything else ENOTTY'),
'16/0x5401':('ioctl+con',None,'read','TCGETS on the console: 36 zero bytes'),
'16/0x5413':('ioctl+con',None,'read','TIOCGWINSZ on the console alone, whatever the descriptor'),
'35,230':('linux',None,'-','the flags are read: until a time of that clock with TIMER_ABSTIME; what is left is told after a signal; in ms, rounded up; the clock of processor time EOPNOTSUPP'),
'59':('execve+mode',None,'read','EACCES without the execute bit that stat shows; a script runs by its first line, four deep; 384 KiB for the arguments and the environment together, 9 bytes beside each string'),
'217':('getdents',None,'read','. and .. first, then the volume\'s order; the names of the moment of the open; each name is asked for by itself, so a busy disk does not begin the listing anew'),
'40':SAME,'1st-session':('note',None,'read','the session ends with its first program: what is left is killed; the card "memory is nearly full" can stop it'),
'21,269,439':('access+mode',None,'read','X_OK by the bit that stat shows, writing as the access list says; EINVAL for other bits; the flags of faccessat2 unread'),
'137':SAME,'138':SAME,'room':('note',None,'read','the numbers of statfs; the terminal is told when a file below the folder was written without room for exact times'),
'stat-mode':('note',None,'read','a program begins with an ELF header or #!; a file named .rs .rlib .rmeta .o .a .d .h .c .toml .lock .json .txt .md is never one'),
'82':('rename+open',None,'read','over an existing file on a UnaFS volume, in one step, open or not; EACCES over a folder, on a FAT volume, and for /dev; EBUSY for an open file that has kept versions'),
'rename-over':('note',None,'read','an open file that is replaced lives on without a name until its last close (SR10883); "in use" only when it has versions, or before the boot has made the place for such files'),
'memory':('note',None,'read','Linux programs may take all of the frame pool but a reserve: 512 MiB or an eighth of it, at most a half; anyone else is asked as if they held nothing'),
'mprotect':SAME,
}
rows=[l.rstrip('\n').split('\t') for l in open(T+'hand-bench.tsv') if l.strip() and not l.startswith('#')]
head=[l for l in open(T+'hand-bench.tsv') if l.startswith('#')]
head[0]="# hand-bench.tsv: hand.tsv for the bench's copy of linuxabi (branch exec-selfhost, read at e565e58a3).\n"
z='0'*16
N=[
['24','linux','mod.rs:1','dispatch',z,'-','sched_yield: 0, and the core is given up once no lock is held'],
['162','linux','sys.rs:1','sync_all',z,'-','sync: every disk\'s flush; 0 always, a failure is said in the log'],
['306','linux','sys.rs:1','sync_fd',z,'-','syncfs: the flush of the descriptor\'s disk'],
['sys-if','note','sys.rs:1','guard',z,'read','ENOMEM for a new map, process, thread, pipe, socketpair, eventfd or epoll while the kernel heap has under 32 MiB'],
['heap-low','note','vm.rs:1','heap_low',z,'read','the 32 MiB'],
['no-room','note','vm.rs:1','no_room',z,'read','more writable memory than there is for Linux programs: the pages of files that are kept count as free'],
['oom','note','oom.rs:1','again',z,'read','who is ended when the memory is full: the one that holds the most, the younger of two alike; never a program of UnaOS'],
['script','note','exec.rs:1','script',z,'read','256 bytes of the first line, one argument, as Linux'],
['no-run','note','sys.rs:1','no_run',z,'read','EACCES for a folder and for a file whose mode shows no execute bit'],
['reserve','note','^usermem.rs:1','reserve',z,'read','512 MiB or an eighth of the pool, and never more than a half of it'],
]
if not any(r[0]=='sys-if' for r in rows): rows+=N
new={r[0] for r in N}
def write():
    open(T+'hand-bench.tsv','w').write(''.join(head)+''.join('\t'.join(r)+'\n' for r in rows))
def run():
    p=subprocess.run([S+'una-lane','table','--linuxabi',DIR,'--hand',T+'hand-bench.tsv'],capture_output=True,text=True); return p.returncode,p.stdout+p.stderr
write(); rc,o=run(); n=0
for l in o.splitlines():
    m=re.match(r"\s*(\S+?):(\d+): .* changed since hand.tsv `(.*?)` was written \((\w+) -> (\w+)\)",l)
    if not m: continue
    k,b=m.group(3),m.group(5); r=[x for x in rows if x[0]==k][0]
    if k not in new:
        if k not in C: sys.exit('NOT READ: '+l)
        c=C[k]; n+=1
        if c!=SAME: r[1],r[3],r[5],r[6]=c[0],c[1] or r[3],c[2],c[3]
    r[4]=b
write(); rc,o=run(); print(rc,'changed rows',n); print(o[:3000] if rc else 'BUILT')
if rc==0:
    for r in rows:
        f=r[2].rsplit(':',1)[0]; p=(K+f[1:]) if f[0]=='^' else DIR+'/'+f; L=open(p).read().split('\n')
        m=re.match(r'\d+',r[0]); num=m.group(0) if m else ''
        if r[0]=='sys-if': c=[i+1 for i,x in enumerate(L) if 'super::vm::heap_low()' in x]
        elif r[3] in('arm','guard'): c=[i+1 for i,x in enumerate(L) if re.match(r'^        (\d+ (\||\.\.=) )*'+num+r'( \| \d+)*'+(' if ' if r[3]=='guard' else ' =>'),x)]
        else:
            nm,_,k=r[3].partition('#'); c=[i+1 for i,x in enumerate(L) if re.search(r'\bfn '+nm+r'\b[(<]',x) and not x.rstrip().endswith(';')]
            if k: c=[i for i in c if not re.search(r'\(&self, _',L[i-1])] if f.endswith('vfs.rs') else c; c=c[int(k)-1:int(k)]
        if len(c)==1: r[2]=f'{f}:{c[0]}'
        else: print('LINE?',r[0],r[2],r[3],c)
    write(); rc,o=run(); print('after lines',rc); open(S+'table-e.txt','w').write(o)
