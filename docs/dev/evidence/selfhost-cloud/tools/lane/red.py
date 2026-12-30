import subprocess,sys,hashlib
S='/root/unaos-bench/scratch/cloud/wave36/selflane/'
T='tools/una-lane/src/'
M=[('clamp','filter.rs','"read" => block(&[Test::Above(2, t.limits.rw_clamp as u32)], ask, yes),','"read" => block(&[], ask, yes),'),
('seal','sup.rs','if other && unsafe','if false && unsafe')]
for n,f,a,b in M:
    p=T+f;o=open(p,'rb').read();s=o.decode();assert s.count(a)==1,(n,s.count(a))
    open(p,'w').write(s.replace(a,b))
    env={}
    r=subprocess.run([S+'cg.sh' if n!='seal' else S+'cgu.sh','test','--offline','-p','una-lane','--no-fail-fast'],capture_output=True,text=True)
    t=r.stdout+r.stderr
    red=[l.split()[1] for l in t.split('\n') if l.startswith('test ') and l.endswith('FAILED')]
    open(p,'wb').write(o)
    print(n,'->',len(red),'red:',', '.join(red) or [l for l in t.split('\n') if l.startswith('error')][:2],flush=True)
