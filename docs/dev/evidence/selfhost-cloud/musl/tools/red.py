# red.py <set>: each mutation alone, the tests that turn red, the file put back and compared
import subprocess,sys
K='/home/user/exec/selfmusl/docs/dev/evidence/selfhost-cloud/musl/tools/'; T='tools/una-lane/src/'
SETS={'stamps':(['-p','una-lane'],[
('no step past the last stamp',T+'stamps.rs','            self.last += 1;\n',''),
('no room, but nanoseconds kept',T+'stamps.rs','if room || self.last % SEC == 0 {','if room || self.last != 0 {'),
('no cap on the round-ups',T+'stamps.rs','if self.rounded >= 2 {','if self.rounded >= 2_000 {'),
('the cap never lifted',T+'stamps.rs','            *self = Seq { last: now, rounded: 0 };\n        } else if','            self.last = now;\n        } else if'),
('a clock set back is not followed',T+'stamps.rs','sure && self.last - now >= DAY','false && self.last - now >= DAY'),
('followed from 2 s on, as before',T+'stamps.rs','self.last - now >= DAY','self.last - now >= 2 * SEC'),
('said without the round-ups counted',T+'stamps.rs','(2 + self.rounded) * SEC','2 * SEC'),
('not said',T+'stamps.rs','            self.behind = Some(b);\n',''),
('a clock nobody set is followed',T+'stamps.rs','sure && self.last - now >= DAY','self.last - now >= DAY'),
('a given time moves the sequence',T+'stamps.rs','            [s, n] => s * SEC + if room { n } else { 0 },','            [s, n] => { self.clock.seq.last = self.clock.seq.last.max(s * SEC + n); s * SEC + if room { n } else { 0 } }'),
('stamped in the order of the names',T+'stamps.rs','        w.sort();\n','        w.sort_by(|a, b| b.1.cmp(&a.1));\n'),
('stamped one at a time, when asked',T+'stamps.rs','self.settle(file.then_some(path));','self.clock.written.clear(); self.settle(file.then_some(path));'),
('UTIME_OMIT read as now',T+'stamps.rs','[_, OMIT] => mtime(&m),','[_, OMIT] => now(),'),
('by descriptor as before',T+'shape.rs','} else if let Some(set) = self.cfg.stamps {','} else if let Some(set) = self.cfg.stamps.filter(|_| !by_fd) {'),
('joined: a copy that keeps times sets them past the set',T+'shape.rs','if let (Some(set), false) = (self.cfg.stamps, self.cfg.off) {\n                    return self.set_file_times','if let (Some(set), true) = (self.cfg.stamps, self.cfg.off) {\n                    return self.set_file_times'),
('joined: microseconds taken for nanoseconds',T+'stamps.rs','t[1] *= 1000','t[1] *= 1'),
('joined: the set answers before the copy checks',T+'shape.rs','        let Some(e) = t.acts.get(&c.nr) else {\n','        if let (280, Some(set), false) = (c.nr, self.cfg.stamps, self.cfg.off) {\n            return self.utimensat(set, c);\n        }\n        let Some(e) = t.acts.get(&c.nr) else {\n'),
('the tick a run ends in is before it',T+'stamps.rs','} else if real >= self.ended {','} else if real > self.ended {'),
('another volume in the sequence',T+'stamps.rs','if !path.starts_with(&self.cfg.home) {','if false {'),
('a number is remembered for good',T+'sup.rs','.filter(|p| std::fs::metadata(format!("/proc/{p}/task/{tid}")).is_ok())',''),
('FAT with nanoseconds',T+'stamps.rs','div_euclid(2 * SEC) as u64 * 2, 0); // kept','div_euclid(SEC) as u64, real.rem_euclid(SEC) as u32); // kept'),
('FAT says nothing',T+'shape.rs','                eprintln!("una-lane: a Linux program writes','                format!("una-lane: a Linux program writes'),
]),
'musl':(['-p','ldso_core','--test','musl','--test','host'],[ # wants UNAOS_MUSL_TOOLCHAIN
('RELRO left open','unaos/libs/sys/ldso_core/src/start.rs','(end > at).then(|| (at, end - at))','(end < at).then(|| (at, end - at))'),
('DT_RPATH not read','unaos/libs/sys/ldso_core/src/lib.rs','DT_RPATH => o.rpath = str_of(v, o)','DT_RPATH => o.rpath = str_of(0, o)'),
('the unwinder finds no other object','unaos/libs/sys/ldso_core/src/start.rs','let n = self.objs.len() as u64;\n','let n = 1u64;\n'),
('a refused dlopen','unaos/libs/sys/ldso_core/src/dl.rs','        let first = self.objs.len();\n        let root','        if true { return Err(String::from("refused")); }\n        let first = self.objs.len();\n        let root'),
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
