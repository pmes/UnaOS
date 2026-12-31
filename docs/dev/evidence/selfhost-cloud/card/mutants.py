# mut.py <file> <package> <filter args...> < list of name|||from|||to : each mutant alone, seen, reverted, bytes checked
import sys,subprocess,hashlib,re
f,pkg,args=sys.argv[1],sys.argv[2],sys.argv[3:]
S='/root/unaos-bench/scratch/cloud/wave36/selfcard'
good=open(f,'rb').read(); h=hashlib.sha256(good).hexdigest()
def run():
    p=subprocess.run([S+'/sealed.sh',S+'/cg.sh','test','--offline','--locked','-p',pkg]+args,capture_output=True,text=True)
    o=p.stdout+p.stderr
    return re.findall(r'^test (\S+) \.\.\. FAILED',o,re.M), 'could not compile' in o, re.findall(r'test result: .*',o)
r0,c0,t0=run(); print('base',t0,flush=True)
if r0 or c0 or not t0: sys.exit('the base is not green: '+str(r0))
try:
    for l in sys.stdin.read().split('\n@@\n'):
        if not l.strip(): continue
        n,a,b=l.strip('\n').split('|||')
        assert good.count(a.encode())==1,(n,good.count(a.encode()))
        open(f,'wb').write(good.replace(a.encode(),b.encode()))
        r,c,_=run(); print(('COMPILE-FAIL ' if c else '')+('RED  ' if r else 'GREEN'),n,[x.split('::')[-1] for x in r],flush=True)
        open(f,'wb').write(good)
finally: open(f,'wb').write(good)
print('restored',hashlib.sha256(open(f,'rb').read()).hexdigest()==h, run()[2])
