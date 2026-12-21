# SR1504: CPU (user + sys) per second of media over a WHOLE play (open to the last picture) of one fixture per process,
# old (1e535c03d, its own target dir) vs new, alternated, five runs; refuses unless the binaries differ in tree and dir.
import subprocess,resource,os,re,statistics as st
S='/root/unaos-bench/scratch/cloud/wave36/striahostroads'
secs={'pattern-720p':2.0,'pattern-1080p':2.0,'h264-720p':1.0,'h264-1080p':2.0}
import sys
for prof in (sys.argv[1:] or ['release','dev']):
    bins={}
    for t in ['old','new']:
        log=open(f'{S}/logs/ps-{t}-{prof}.log').read()
        bins[t]=re.search(r'Executable tests/playerface_pic_cost.rs \(([^)]*)',log).group(1)
    assert bins['old'].startswith(S+'/tgt-old/') and not bins['new'].startswith(S+'/tgt-old/'), ('REFUSED', bins)
    for case,sec in secs.items():
        cpu={'old':[],'new':[]}
        for r in range(5):
            for t in ['old','new']:
                b=resource.getrusage(resource.RUSAGE_CHILDREN)
                subprocess.run([bins[t],'--ignored','--exact','playerface_pic_cost_steady'],env=dict(os.environ,PICCOST_CASE=case,PICCOST_DIR=S+'/cg2'),capture_output=True)
                a=resource.getrusage(resource.RUSAGE_CHILDREN)
                cpu[t].append((a.ru_utime-b.ru_utime+a.ru_stime-b.ru_stime)/sec)
        o,n=st.median(cpu['old']),st.median(cpu['new'])
        print(f"{prof:7s} {case:14s} CPU per s of media: old {o*1e3:8.1f} ms ({o*100:6.2f}% core) new {n*1e3:8.1f} ms ({n*100:6.2f}% core) {n/o:.3f}x  [old {bins['old'].split('/')[-1]} from tgt-old]")
