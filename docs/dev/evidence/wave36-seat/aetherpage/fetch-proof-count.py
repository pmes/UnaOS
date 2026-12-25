import re,sys,glob,os,collections
S=sys.argv[1]; tot=collections.Counter(); 
for f in sorted(glob.glob(S+"/trace/*.trace")):
    c=collections.Counter(); far=collections.Counter(); ex=collections.Counter()
    for l in open(f,errors="replace"):
        m=re.search(r"\b(execve|connect|sendto|sendmsg|sendmmsg)\(",l)
        if not m: continue
        k=m.group(1)
        if k=="execve":
            if l.rstrip().endswith("= 0") or "unfinished" in l:
                ex[os.path.basename(re.search(r'execve\("([^"]*)',l).group(1))]+=1
            continue
        a=re.findall(r'inet_addr\("([^"]+)"\)|inet_pton\(AF_INET6, "([^"]+)"',l)
        for x in a:
            x=x[0] or x[1]
            if x.startswith("127.") or x=="::1": c[k+" loopback"]+=1
            else:
                p=re.search(r"htons\((\d+)\)",l); far[(k,x,p and p.group(1),l.rsplit("=",1)[-1].strip()[:60])]+=1
    print(os.path.basename(f),"| children:",sum(ex.values())-1,dict(ex),"|",dict(c),"| NOT LOOPBACK:",sum(far.values()))
    for k,v in far.items(): print("    ",v,k)
    tot["children"]+=sum(ex.values())-1; tot["far"]+=sum(far.values())
    tot.update(c)
print("TOTAL",dict(tot))
