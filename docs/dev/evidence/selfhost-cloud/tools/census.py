# per-crate census of the vendored tree; no cargo
import json,os,re,sys,collections
S='/root/unaos-bench/scratch/cloud/wave36/selfsurf/'; V=S+'vend-all/'; R='/home/user/exec/selfsurf/'
import tomllib,subprocess
locks=subprocess.run(['git','-C',R,'ls-files'],capture_output=True,text=True).stdout.split('\n'); locks=[l for l in locks if l.endswith('Cargo.lock')]
where=collections.defaultdict(set)
for l in locks:
    d=os.path.dirname(l) or '.'
    for p in tomllib.load(open(R+l,'rb')).get('package',[]):
        if p.get('source','').startswith('registry'): where[p['name'],p['version']].add(d)
def host_set(meta):
    m=json.load(open(meta)); return {(P['name'],P['version']) for P in m['packages']}
CEXT=('.c','.cc','.cpp','.cxx','.h','.hpp','.S','.s','.asm','.m','.mm')
rows=[]
for c in sorted(os.listdir(V)):
    t=tomllib.load(open(V+c+'/Cargo.toml','rb')); k=t['package']; rs=cc=asm=size=0
    for r,_,fs in os.walk(V+c):
        for f in fs:
            p=os.path.join(r,f); size+=os.path.getsize(p)
            if f.endswith('.rs'): rs+=open(p,'rb').read().count(b'\n')
            elif f.endswith(('.S','.s','.asm')): asm+=open(p,'rb').read().count(b'\n')
            elif f.endswith(CEXT): cc+=open(p,'rb').read().count(b'\n')
    b=k.get('build'); has=b not in(None,False)
    bd=dict(t.get('build-dependencies',{}))
    for x in t.get('target',{}).values(): bd.update(x.get('build-dependencies',{}))
    txt=''
    if has:
        try: txt=open(V+c+'/'+(b if isinstance(b,str) else 'build.rs'),errors='replace').read()
        except OSError: pass
        for r,_,fs in os.walk(V+c+'/build'):
            for f in fs:
                if f.endswith('.rs'): txt+=open(os.path.join(r,f),errors='replace').read()
    tools=[]
    for n in ('cc','cmake','pkg-config','system-deps','bindgen','nasm-rs','autocfg','version_check','rustc_version','cfg_aliases','vcpkg','find-msvc-tools','prost-build','cbindgen'):
        if n in bd: tools.append(n)
    cmd=sorted(set(re.findall(r'Command::new\(\s*"([^"]+)"',txt)))
    if re.search(r'Command::new\(&?\s*(rustc|std::env::var_os\("RUSTC"\)|env::var)',txt) or 'env::var_os("RUSTC")' in txt or 'env::var("RUSTC")' in txt: cmd.append('$RUSTC')
    net=bool(re.search(r'\b(ureq|reqwest|curl|download)\b|https?://[^"\s]+\.(tar|zip|gz)',txt))
    sd=t['package'].get('metadata',{}).get('system-deps',{})
    pc=[v.get('name',a) if isinstance(v,dict) else a for a,v in sd.items()]
    pc+=re.findall(r'(?:probe|probe_library)\(\s*"([^"]+)"',txt)
    lib=t.get('lib',{})
    rows.append(dict(crate=c,name=k['name'],ver=k['version'],pm=bool(lib.get('proc-macro') or lib.get('proc_macro')),build=has,tools=tools,cmd=cmd,net=net,pc=sorted(set(pc)),links=k.get('links',''),rs=rs,c=cc,asm=asm,size=size,where=sorted(where.get((k['name'],k['version']),[])),missing_lock=(k['name'],k['version']) not in where))
json.dump(rows,open(S+'census.json','w'))
T=lambda k:sum(r[k] for r in rows)
print(len(rows),'crates rs',T('rs'),'c',T('c'),'asm',T('asm'),'size',T('size')); print('proc-macros',sum(r['pm'] for r in rows),'build scripts',sum(r['build'] for r in rows),'links',sum(bool(r['links']) for r in rows))
print('not in a lock:',[r['crate'] for r in rows if r['missing_lock']]); print('net:',[r['crate'] for r in rows if r['net']])
for r in rows:
    if r['tools'] or r['cmd'] or r['c']>50 or r['pc'] : print(r['crate'],'PM' if r['pm'] else '','tools',r['tools'],'cmd',r['cmd'],'pc',r['pc'],'links',r['links'],'c',r['c'],'asm',r['asm'],len(r['where']))
