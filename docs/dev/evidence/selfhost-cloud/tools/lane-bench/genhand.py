import re,subprocess,sys
S='/root/unaos-bench/scratch/cloud/wave36/lanebench/'; T='/home/user/exec/lanebench/tools/una-lane/'
DIR=S+'bench9/unaos/crates/kernel/src/arch/x86_64/linuxabi'
SAME='same'
# key of hand.tsv -> (kind, func or None, basis, note); SAME = read, and the old line still holds
C={
'0,17':SAME,'1,18':('write',None,'read','at most 1 MiB a call; to the volume in pieces of 256 KiB, each a commit; a program that is ended has written what the answer says'),
'desc-write':('note',None,'read','a pipe takes what fits and returns, also when blocking; the open object is written, whatever its name is now; O_APPEND asks the size anew'),
'19,20':SAME,
'2,257':('open+place',None,'read','existence first, then the volume\'s access list (EACCES); O_CREAT with O_EXCL on what is there EEXIST; O_TRUNC in place; still no O_NOFOLLOW, O_TMPFILE, O_PATH, O_SYNC (dropped)'),
'write-rule':('note',None,'read','the volume\'s access list as the session\'s user: the home, the public scratch /var/tmp; never /dev or a name under it. The lane shows the home alone'),
'home':('note',None,'read','/home/<user>/ of the logged-in user; with no session /var/tmp/linux/'),
'path':('note',None,'read','a path is normalised by its letters, at most 4096 bytes; a folder\'s descriptor may come as a 32-bit number'),
'4,5,6,262':('stat+kept','stat_out','read','one answer for all five numbers: 0755 for a program by its name and first bytes, else 0644; times with nanoseconds as the volume keeps them; link count 1, owner 0; the number is the object\'s'),
'stat-path':('note','meta_at','read','stat, lstat, newfstatat and statx by path; lstat is stat'),
'stat-fd':('note','fd_meta','read','by descriptor: console 0020620, pipe 0010600 with the bytes waiting, a device 0020666, a file as by its path'),
'ino':('note',None,'read','the object\'s identity: it stays with a rename; by the path\'s letters only where a volume has none'),
'332':('stat+kept',None,'read','as stat; mask 0x7ff'),
'statx-fd':None,
'3':('linux',None,'-','close; it gives up the process\'s record locks on the file, as POSIX has it'),
'8':SAME,'9':SAME,'10':SAME,'11':('linux',None,'-','munmap; EIO, and nothing unmapped, when a changed page cannot reach the disk'),'12':SAME,
'26':('msync',None,'read','writes the pages of a shared map to the file, EIO if one did not go; no device flush'),
'74,75':('fsync',None,'read','the changed mapped pages go home, and the directory entry on FAT; no device flush; EIO when one did not go'),
'28':SAME,'page':('note',None,'read','an unread page is an error and no longer zeroes; past the end SIGBUS; the pages of files are kept between programs'),
'25':SAME,'13':SAME,
'14':('linux',None,'-','a mask for each thread; a new thread takes its maker\'s'),
'15':SAME,'130':SAME,'deliver':SAME,
'interrupts':('note',None,'read','a signal sent to a thread is taken by it; one sent to the process by the first thread that does not block it'),
'post':('note',None,'read','a signal is queued once, for the process'),
'16':('ioctl',None,'read','fd_ioctl first: FIONBIO, FIONREAD, FIOCLEX, FIONCLEX on any descriptor; then a terminal\'s TCGETS and TIOCGWINSZ; everything else ENOTTY'),
'16/0x5401':SAME,'16/0x5413':SAME,
'21,269':None,
'202/0,202/1,202/3,202/4,202/9,202/10':('linux',None,'-','WAIT_BITSET with a deadline on the real-time clock is measured on the wall clock'),
'57,58':SAME,'threads':('note',None,'read','EAGAIN at 64 threads of a session that are not the first of their process'),'exit':SAME,
'59':('execve',None,'read','384 KiB for the arguments and the environment together, 9 bytes beside each string; not ELF is ENOEXEC, a script too (though stat calls it a program); no execute bit is asked for'),
'strings':('note',None,'read','E2BIG past the 384 KiB, EFAULT for one string of 32768 bytes or more'),
'image':('note',None,'read','the head of a static program, from the open object'),
'ldso':SAME,'80':SAME,
'82':('rename+over',None,'read','over an existing file on a UnaFS volume, in one step; EBUSY if the file it replaces is open or mapped anywhere; EACCES over a folder, on a FAT volume, and for /dev'),
'rename-exists':('note',None,'read','a folder renamed onto a name that is there is still refused ("exists")'),
'rename-exists-fat':('note',None,'read','so is a file on a FAT volume, which has no rename over a name (vfs.rs:397)'),
'83,258':('mkdir+seen',None,'read','EEXIST for what is there, then EACCES outside the home and for /dev'),
'84,87,263':('unlink+seen',None,'read','ENOENT for what is not there, then EACCES outside the home and for /dev; an open file lives until its last close'),
'89,267':SAME,
'96':('clock+wall',None,'read','the date, cut to ms'),
'228':('clock+wall',None,'read','REALTIME, its COARSE and ALARM kin and TAI tell the date, every other clock the uptime; cut to ms. The date may be behind by less than a second'),
'201':('clock+wall',None,'read','the date in seconds'),
'302':('rlimit+fixed',None,'read','a new limit is EPERM unless it is the one in force'),
'217':('getdents',None,'read','. and .. first, then the volume\'s order; the names of the moment of the open; a listing that meets a busy disk is asked again, never short'),
'318':('linux','getrandom','-','from the kernel\'s generator, up to 32 MiB a call'),
'90,268':('chmod+rw',None,'read','EPERM for a mode without the owner\'s read and write; else 0, and nothing is kept'),
'91,93':None,
'77':SAME,'76':('ftruncate',None,'read','EFBIG over 128 MiB, EACCES where the person may not write'),'size':('note',None,'read','where the 128 MiB is held; a file grows by 1 MiB at a time'),
'285':SAME,'73':('linux',None,'-','flock, by open description and by the file\'s identity'),'40':SAME,
'7504,7505,7506,7507':SAME,'60,231':SAME,'1st-session':SAME,
'mounts':('note',None,'inferred','the mounts are /, /boot, /apps, /lib, the data and hot-plug volumes; none serves /dev, /proc or /sys. A folder of that name on the root volume would show. dev.rs answers three names under /dev'),
'binds':SAME,
'62,200,234':('linux','kill','-','kill: the process'),
}
rows=[]
for l in open(T+'hand.tsv'):
    if l.startswith('#') or not l.strip(): continue
    rows.append(l.rstrip('\n').split('\t'))
out=[]; used=set()
for r in rows:
    k=r[0]
    if k in C:
        used.add(k); c=C[k]
        if c is None: continue
        if c!=SAME:
            r=[k,c[0],r[2],c[1] or r[3],r[4],c[2],c[3]]
        if k=='62,200,234': r[0]='62'
        r.append('READ')
    out.append(r)
N=[
('21,269,439','access','sys.rs','do_access','read','there, and for writing as the access list says; no execute permission is judged; faccessat2 with its flags unread'),
('200,234','linux','proc.rs','tgkill','-','to that thread; a default action takes the process'),
('16/0x5421','linux','sys3.rs','fd_ioctl','-','FIONBIO: the open description\'s O_NONBLOCK'),
('16/0x5450,16/0x5451','linux','sys3.rs','fd_ioctl','-','FIONCLEX, FIOCLEX'),
('16/0x541b','linux','sys3.rs','fd_ioctl','-','FIONREAD'),
('72-if','note','sys.rs','guard','read','F_GETLK, F_SETLK and F_SETLKW go to the record locks before the switch'),
('72/5,72/6,72/7','linux','reclock.rs','fcntl','-','record locks: by range, by process, gone at any close of the file; no EDEADLK; ENOLCK at 1024 ranges of all programs'),
('228-if','note','sys.rs','guard','read','a clock past 11 is EINVAL, so are the clocks of one process or thread by number'),
('91-if,93-if','note','sys2.rs','guard','-','EBADF for a descriptor that is not open'),
('91','chmod+rw','sys2.rs','arm','read','as chmod'),
('93','chown','sys2.rs','arm','read','as chown'),
('92,94,260','chown','sys2.rs','arm','read','0 for user and group 0 or -1, else EPERM; nothing is kept'),
('chmod-mode','note','sys2.rs','chmod','read','what chmod and fchmod answer to a mode'),
('chown-ids','note','sys2.rs','chown','read','what chown and its kin answer to a pair'),
('160','rlimit+fixed','sys2.rs','setrlimit','read','EPERM unless it is the limit in force'),
('86,265','link','meta.rs','linkat','read','no volume keeps two names for one file: ENOENT and EEXIST first, then EPERM'),
('137','statfs','meta.rs','statfs','read','type UNAF, blocks of 4096, no count of files; ENOSYS on a volume that is not UnaFS'),
('138','statfs','meta.rs','fstatfs','read','the same by descriptor; ENOSYS for a pipe'),
('room','note','meta.rs','room','read','the numbers of statfs'),
('235-if','note','meta.rs','guard','-','EFAULT for no path'),
('280,261,235','utimens','meta.rs','utimensat','read','the two times are set, with nanoseconds, on UnaFS; EPERM on FAT and where the person may not write'),
('set-times','note','meta.rs','set_times','read','"now" is the volume\'s next stamp'),
('stat-times','note','meta.rs','times_of','read','three times with nanoseconds on UnaFS; elsewhere one, in whole seconds'),
('stat-mode','note','dev.rs','runs','read','a program: no extension, or .lnx .so .sh, and it begins with an ELF header or #!'),
('path:/dev/null,path:/dev/zero,path:/dev/urandom','linux','dev.rs','at','read','three devices; /dev/urandom only where the processor makes random numbers (the lane shows it)'),
('path:/dev,path:/dev/','note','dev.rs','ours','read','no other name is there, and no program makes, renames or removes one: EACCES'),
('wall-clock','note','dev.rs','now_ms','read','uptime and the difference to the clock file stamps are written by'),
('rename-over','note','^fs/vfs.rs','rename_over#2','read','"in use" when the replaced file has a pin: any open descriptor or map; both must be the person\'s to write'),
('memory','note','^usermem.rs','global_room','read','a frame is given while what programs hold is under half of the free pool: all Linux programs together get half the pool and 96 MiB'),
('names','note','names.rs','of','-','what a name was is kept while the volume\'s root is the same'),
]
for n in N: out.append([n[0],n[1],n[2]+':1',n[3],'0'*16,n[4],n[5],'NEW'])
head=[l for l in open(T+'hand.tsv') if l.startswith('#')]
head[0]="# hand-bench.tsv: hand.tsv for the bench's copy of linuxabi (branch exec-selfhost, read at 4c3af92d6; the same source at 9c41ff594).\n# una-lane table --linuxabi <their linuxabi> --hand tools/una-lane/hand-bench.tsv\n"
extra="#   an arm with a condition (`72 if .. =>`) has the key 72-if and the function `guard`; `path:` before a name under /dev the source has:\n#   linux = served, note = known and not served\n"
def write():
    with open(T+'hand-bench.tsv','w') as f:
        f.write(''.join(head)+extra)
        for r in out: f.write('\t'.join(r[:7])+'\n')
def run():
    p=subprocess.run([S+'tgt/release/una-lane','table','--linuxabi',DIR,'--hand',T+'hand-bench.tsv'],capture_output=True,text=True)
    return p.returncode,p.stdout+p.stderr
write()
rc,o=run()
for l in o.splitlines():
    m=re.match(r"\s*(\S+?):(\d+): .* changed since hand.tsv `(.*?)` was written \((\w+) -> (\w+)\)",l)
    if not m: continue
    f,line,k,a,b=m.groups()
    r=[x for x in out if x[0]==k][0]
    if len(r)<8: sys.exit('NOT READ: '+l)
    r[4]=b
# lines of every row from the table itself
write(); rc,o=run()
print(rc); print(o[:6000] if rc else 'BUILT')
if rc==0:
    import glob
    K=S+'bench9/unaos/crates/kernel/src/'
    for r in out:
        f=r[2].rsplit(':',1)[0]; p=(K+f[1:]) if f[0]=='^' else DIR+'/'+f
        L=open(p).read().split('\n')
        n=re.match(r'\d+',r[0]); num=n.group(0) if n else ''
        if r[3] in('arm','guard'):
            pat=r'^\s*(\d+ (\||\.\.=) )*'+num+r'( \| \d+)*'+(' if ' if r[3]=='guard' else ' =>')
            c=[i+1 for i,x in enumerate(L) if re.match(pat,x)]
        else:
            nm,_,k=r[3].partition('#'); c=[i+1 for i,x in enumerate(L) if re.search(r'\bfn '+nm+r'\b[(<]',x)]
            if k:
                c=[i for i in c if not L[i-1].rstrip().endswith(';')]
                if f.endswith('vfs.rs'): c=[i for i in c if not re.search(r'\(&self, _',L[i-1])]
                c=c[int(k)-1:int(k)]
        if len(c)!=1:
            old=int(r[2].rsplit(':',1)[1]); print('LINE?',r[0],r[3],c)
        else: r[2]=f'{f}:{c[0]}'
    write(); rc,o=run(); print('after lines',rc)
    open(S+'bench-table.txt','w').write(o)
