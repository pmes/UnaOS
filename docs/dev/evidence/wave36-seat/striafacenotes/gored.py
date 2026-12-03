# gored.py <file> <old> <new> <crate> <filter> <label> <out>: mutate once, run the filtered tests, restore, check sha256.
import hashlib,subprocess,sys,os
f,old,new,crate,flt,label,out=sys.argv[1:8]
s=open(f,'rb').read(); h0=hashlib.sha256(s).hexdigest()
assert s.count(old.encode())==1, "old must occur once"
open(f,'wb').write(s.replace(old.encode(),new.encode()))
try:
    env=dict(os.environ)
    r=subprocess.run(['timeout','3000','cargo','test','-p',crate]+(['--lib'] if crate=='timeline_core' else [])+[flt],capture_output=True,text=True,env=env)
    lines=[l for l in (r.stdout+r.stderr).split('\n') if l.startswith('test ') or 'panicked' in l or 'test result' in l or l.startswith('error')]
finally:
    open(f,'wb').write(s)
h1=hashlib.sha256(open(f,'rb').read()).hexdigest()
with open(out,'a') as o:
    o.write(f"GO-RED {label}\n  mutation in {f}: {old!r} -> {new!r}\n  sha256 before {h0}\n")
    for l in lines: o.write('  '+l+'\n')
    o.write(f"  rc={r.returncode}\n  restored sha256 {h1} equal={'yes' if h0==h1 else 'NO'}\n")
print(open(out).read().split('GO-RED')[-1])
