import subprocess,re
T='/home/user/exec/lanebench/tools/una-lane/src/'; S='/root/unaos-bench/scratch/cloud/wave36/lanebench/'
M=[('a guard needs no line','read.rs','        if !hand.iter().any(|r| r.func == "guard"','        if false && !hand.iter().any(|r| r.func == "guard"'),
('a guard is the plain number','read.rs','                    Some(g) => {\n','                    Some(_) if n != 9999 => { served.insert(n as u32, (file.clone(), a.line, a.body.clone())); }\n                    Some(g) => {\n'),
('three tables only','read.rs','                next = table_after(&a.body);','                next = table_after(&a.body).filter(|f| f.starts_with("sys"));'),
('a guard\'s requests are dropped','read.rs','                    t.sub.entry((*n, *s)).or_insert_with(|| entry(r));','                    let _ = (s, r);'),
('execve\'s bytes for each list','read.rs','(u64::MAX, v as u64, true)','(u64::MAX, v as u64, false)'),
('a noted path is there','read.rs','is_some_and(|e| e.kind == Kind::Linux);\n            if there','is_some();\n            if there'),
('an open file is replaced','shape.rs','if let Some(how) = self.holder(&to) {','if let Some(how) = self.holder(&to).filter(|_| false) {'),
('the lane moves the access time','shape.rs','.custom_flags(libc::O_NOATIME)','.custom_flags(0)'),
('nanoseconds dropped','shape.rs','s[o + 8..o + 16].copy_from_slice(&(t.1 as u64).to_le_bytes());','let _ = t.1;'),
('statx: change for contents','shape.rs','[64, 112, 96]','[64, 96, 112]'),
('a coarse date is uptime','vdso.rs','0xb8, 0x21, 0x09, 0, 0,','0xb8, 0x01, 0x09, 0, 0,'),
('clocks past 11 in the vDSO','vdso.rs','0x83, 0xff, 0x0b,','0x83, 0xff, 0x7f,'),
]
for name,f,a,b in M:
    o=open(T+f).read(); assert o.count(a)==1,(name,o.count(a))
    open(T+f,'w').write(o.replace(a,b))
    try:
        p=subprocess.run([S+'cg.sh','test','--offline','--locked','-p','una-lane','--no-fail-fast','--','--test-threads=2'],capture_output=True,text=True)
        t=p.stdout+p.stderr
        red=sorted(set(re.findall(r'^test (\S+) \.\.\. FAILED',t,re.M)))
        print(('RED ' if red else ('BUILD-FAIL ' if 'could not compile' in t else 'GREEN! ')),name,red,flush=True)
    finally: open(T+f,'w').write(o)
