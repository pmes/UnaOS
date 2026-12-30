import sys,os,time,subprocess,json
out=sys.argv[1]; p=subprocess.Popen(sys.argv[2:]); mine={p.pid}; rec={}; pk=[0,0,0]; t0=time.time(); rc=None
def st(pid):
    d={}
    for l in open(f'/proc/{pid}/status'):
        k,_,v=l.partition(':')
        if k in('PPid','VmHWM','VmPeak','Threads'): d[k]=int(v.split()[0])
        elif k in('Name','State'): d[k]=v.strip()
    return d
while rc is None:
    cur={}
    for e in os.listdir('/proc'):
        if e.isdigit():
            try: cur[int(e)]=st(e)
            except OSError: pass
    ch=True
    while ch:
        ch=False
        for q,d in cur.items():
            if q not in mine and d.get('PPid') in mine: mine.add(q); ch=True
    live=[q for q in cur if q in mine and cur[q].get('Threads') and not cur[q]['State'].startswith('Z')]
    th=sum(cur[q]['Threads'] for q in live); rss=0
    for q in live:
        try: cmd=open(f'/proc/{q}/cmdline').read().replace('\0',' ')
        except OSError: cmd=''
        r=rec.setdefault((q,cur[q]['Name']),{'hwm':0,'vm':0,'th':0,'cmd':cmd,'dep':0})
        r['hwm']=max(r['hwm'],cur[q].get('VmHWM',0)); r['vm']=max(r['vm'],cur[q].get('VmPeak',0)); r['th']=max(r['th'],cur[q]['Threads'])
        dep=1;x=q
        while x!=p.pid and x in cur: x=cur[x]['PPid'];dep+=1
        r['dep']=dep
        try: rss+=int(open(f'/proc/{q}/statm').read().split()[1])*4
        except OSError: pass
    pk=[max(pk[0],th),max(pk[1],len(live)),max(pk[2],rss)]
    rc=p.poll(); time.sleep(.001)
json.dump({'rc':rc,'wall':time.time()-t0,'peak_threads':pk[0],'peak_procs':pk[1],'peak_sum_rss_kib':pk[2],'procs':[dict(pid=k[0],name=k[1],**v) for k,v in rec.items()]},open(out,'w'),indent=1)
sys.exit(rc)
