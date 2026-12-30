# the proc-macros and build scripts a kernel feature set compiles, from cargo's own unit graph
import json,subprocess,sys
S='/root/unaos-bench/scratch/cloud/wave36/selfcut'; U='/home/user/exec/selfcut/unaos'
F=open(S+'/feats-image.txt').read().strip()
for n,t,f in [('x86_64 no features','x86_64-unaos',''),('x86_64 image line','x86_64-unaos',F),('aarch64 no features','aarch64-unaos','')]:
    a=['cargo','build','--manifest-path',U+'/crates/kernel/Cargo.toml','--offline','--locked','--release','--target',f'{U}/{t}.json','-Z','build-std=core,compiler_builtins,alloc','-Z','build-std-features=compiler-builtins-mem','-Z','json-target-spec','-Z','unstable-options','--unit-graph']+(['--features',f] if f else [])
    r=subprocess.run(a,capture_output=True,text=True,cwd=U); assert r.returncode==0,r.stderr[-800:]
    us=json.loads(r.stdout)['units']
    nm=lambda u:u['pkg_id'].split('#')[-1] if '@' in u['pkg_id'].split('#')[-1] else u['pkg_id'].split('/')[-1]
    pm=sorted({nm(u) for u in us if 'proc-macro' in u['target']['kind']}); bs=sorted({nm(u) for u in us if u['mode']=='run-custom-build'})
    print(f'{n}: {len(us)} units\n  proc-macros: {pm}\n  build scripts: {bs}')
