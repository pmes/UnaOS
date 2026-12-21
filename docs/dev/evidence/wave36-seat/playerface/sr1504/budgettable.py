# SR1504: the sound / seek / live rows from budgetall.sh's logs. REFUSES a ratio unless the old run's executables are in
# the old tree's target dir and the new run's are not (the binaries' build paths must differ).
import re,sys
S='/root/unaos-bench/scratch/cloud/wave36/striahostroads/'
def read(f):
    t=open(f).read()
    exe=re.findall(r'Running tests/\S+ \(([^)]*)\)',t)
    out={}
    for m in re.finditer(r'(SOUND|SEEK|LIVE)PROFILE (\w+) (.*?): ([0-9.]+) ms',t):
        out[m.group(1).lower()+' '+m.group(3)]=float(m.group(4))
    return out,exe
for prof in sys.argv[1:] or ['release','dev']:
    o=[read(S+f'logs/ALL-old-{prof}-{r}.log') for r in (1,2)]; n=[read(S+f'logs/ALL-new-{prof}-{r}.log') for r in (1,2)]
    for (_,eo),(_,en) in zip(o,n):
        assert eo and en and all(x.startswith(S+'tgt-old/') for x in eo) and not any(x.startswith(S+'tgt-old/') for x in en), f'REFUSED: build paths do not differ: {eo} {en}'
    print(f'== {prof}: best of 2; old (1e535c03d, tgt-old) / new; ms per second of media (per seek for seeks)')
    for k in o[0][0]:
        bo=min(x[0][k] for x in o); bn=min(x[0][k] for x in n)
        core='' if k.startswith('seek') else f' ({bo/10:.2f}% -> {bn/10:.2f}% of a core)'
        print(f'{k:52s} {bo:9.3f} {bn:9.3f} {bn/bo:5.2f}x{core}')
