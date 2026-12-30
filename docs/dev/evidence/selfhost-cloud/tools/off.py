import json
S='/root/unaos-bench/scratch/cloud/wave36/selfsurf/'; D='/home/user/exec/selfsurf/docs/dev/evidence/selfhost-cloud/'
b=json.load(open(S+'census.json')); L=set(open(S+'root-linux.txt').read().split())-{'-'}
def names(f): 
    o=set()
    for l in open(S+f):
        x=l.split()
        if '(/' not in l: o.add(x[0]+'-'+x[1][1:])
    return o
kd,ki,ka=names('kern-default.txt'),names('kern-image.txt'),names('kern-allfeat.txt')
short=lambda d:{'.':'root','unaos':'unaos'}.get(d,d.replace('unaos/crates/','').replace('tools/','').replace('unaos/libs/media/',''))
dead={'unaos/builder','unaos/crates/kernel'}
rows=[]
for r in b:
    c=r['crate']; w=[short(d) for d in r['where'] if d not in dead]
    k='K' if c in kd else 'I' if c in ki else 'F' if c in ka else ''
    t=r['tools']+['pc:'+x for x in r['pc']]+(['nasm on Windows'] if c.startswith('ring-0') else [])
    rows.append('| %s | %s | %s | %s | %s | %s | %s | %s | %d |'%(c,k,'linux' if c in L else '','yes' if r['pm'] else '','yes' if r['build'] else '',', '.join(t)+((' links='+r['links']) if r['links'] else ''),f"{r['rs']:,}",(f"{r['c']+r['asm']:,}" if r['c']+r['asm'] else ''),(r['size']+1023)//1024)+' '+', '.join(w)+' |')
open(S+'t_crates.md','w').write('| crate | kernel | host | proc-macro | build script | asks for | Rust lines | C and asm lines | KiB | locked by |\n|---|---|---|---|---|---|---|---|---|---|\n'+'\n'.join(rows)+'\n')
print(len(rows)); print(rows[5]); print(sum(1 for r in b if not [d for d in r['where'] if d not in dead]))
