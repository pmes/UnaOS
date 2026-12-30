# red.py <set>: each mutation alone, the tests that turn red, the file put back and compared
import subprocess,sys
K='/home/user/exec/selfmusl/docs/dev/evidence/selfhost-cloud/musl/tools/'; T='tools/una-lane/src/'
SETS={'stamps':(['-p','una-lane'],[
('no step past the last stamp',T+'stamps.rs','real.max(self.last + 1)','real'),
('no room, but nanoseconds kept',T+'stamps.rs','(s + SEC - 1).div_euclid(SEC) * SEC','s'),
('stamped in the order of the names',T+'stamps.rs','        w.sort();\n','        w.sort_by(|a, b| b.1.cmp(&a.1));\n'),
('stamped one at a time, when asked',T+'stamps.rs','self.settle(file.then_some(path));','self.clock.written.clear(); self.settle(file.then_some(path));'),
('the last stamp not raised by a no-room file',T+'stamps.rs','        self.last = self.last.max(s);\n','        if room { self.last = self.last.max(s); }\n'),
('UTIME_OMIT read as now',T+'stamps.rs','[_, OMIT] => mtime(&m),','[_, OMIT] => now(),'),
('by descriptor as before',T+'shape.rs','if let Some(set) = self.cfg.stamps {\n                (mtime','if let Some(set) = self.cfg.stamps.filter(|_| !by_fd) {\n                (mtime'),
('another volume in the sequence',T+'stamps.rs','if !path.starts_with(&self.cfg.home) {','if false {'),
('FAT with nanoseconds',T+'stamps.rs','return (real.div_euclid(SEC) as u64, 0);','return (real.div_euclid(SEC) as u64, real.rem_euclid(SEC) as u32);'),
('FAT says nothing',T+'shape.rs','                eprintln!("una-lane: a Linux program writes','                format!("una-lane: a Linux program writes'),
])}
pk,M=SETS[sys.argv[1]]
for n,p,a,b in [m for m in M if len(sys.argv)<3 or sys.argv[2] in m[0]]:
    o=open(p,'rb').read(); s=o.decode(); assert s.count(a)==1,(n,s.count(a))
    try:
        open(p,'w').write(s.replace(a,b)); r=subprocess.run([K+'cg.sh','test','--offline','--locked',*pk,'--no-fail-fast'],capture_output=True,text=True); t=r.stdout+r.stderr
    finally: open(p,'wb').write(o)
    assert open(p,'rb').read()==o
    red=[l.split()[1] for l in t.split('\n') if l.startswith('test ') and l.endswith('FAILED')]
    print(f'{n} ({p.split("/")[-1]}): {len(red)} red: '+(', '.join(red) or str([l for l in t.split('\n') if l.startswith('error')][:2])),flush=True)
