#!/usr/bin/env python3
# port.py <libm src/math> <math_core/src>: libm 0.2.16's files as math_core's, by these rules and no others.
import re,sys,os
L,O=sys.argv[1:]
FILES='sin cos sincos tan k_sin k_cos k_tan rem_pio2 rem_pio2_large sinf cosf k_sinf k_cosf rem_pio2f exp exp2 expf exp2f log log2 log10 log2f pow powf atan atan2 acos cbrtf hypot'.split()
def balanced(s,i,o,c):
    d=0
    while True:
        if s[i]==o: d+=1
        elif s[i]==c:
            d-=1
            if d==0: return i
        i+=1
def split_args(a):
    out=[];d=0;cur=''
    for ch in a:
        if ch in '([': d+=1
        if ch in ')]': d-=1
        if ch==',' and d==0: out.append(cur.strip()); cur=''
        else: cur+=ch
    if cur.strip(): out.append(cur.strip())
    return out
def macro(s,name,f):
    while True:
        i=s.find(name+'!(')
        if i<0: return s
        j=balanced(s,i+len(name)+1,'(',')')
        s=s[:i]+f(split_args(s[i+len(name)+2:j]))+s[j+1:]
def idx(a):
    if len(a)==2: return f'{a[0]}[{a[1]}]'
    # i!(arr, idx, op, rhs) or the glued form i!(arr,idx, =, rhs)
    assert len(a)==4,a
    if a[2]=='==': return f'{a[0]}[{a[1]}] == {a[3]}'
    return f'{a[0]}[{a[1]}] {a[2]} {a[3]}'
for f in FILES:
    s=open(f'{L}/{f}.rs').read()
    s=re.sub(r'\n#\[cfg\(test\)\]\nmod \w+ \{.*\Z','\n',s,flags=re.S)
    s=re.sub(r'\n#\[test\]\nfn .*\Z','\n',s,flags=re.S)
    s=re.sub(r'#\[cfg_attr\(assert_no_panic, no_panic::no_panic\)\]\n','',s)
    while (i:=s.find('select_implementation! {'))>=0:
        j=balanced(s,i+len('select_implementation! '),'{','}'); s=s[:i].rstrip(' ')+s[j+1:].lstrip('\n')
    s=re.sub(r'(^|(?<=\n))\s*#\[cfg\(all\(target_arch = "x86", not\(target_feature = "sse2"\)\)\)\]\n[^\n]*\n','',s)
    s=re.sub(r'(?<=\n) *force_eval!\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\);\n','',s)   # raises a flag, gives no value
    # what an empty if / else leaves
    p=None
    while p!=s:
        p=s
        s=re.sub(r'(?<=\n) *if [^\n{]* \{\n((?: */\*[^\n]*\*/\n)*) *\} else \{\n *\}\n','',s)
        s=re.sub(r'(?<=\n)(?: */\*[^\n]*raise[^\n]*\*/\n)? *if [^\n{]* \{\n(?: */\*[^\n]*\*/\n)* *\}\n','',s)
    s=macro(s,'i',idx) if 'i!(' in s else s
    s=macro(s,'div',lambda a:' / '.join(x if re.fullmatch(r'[\w.]+(\[[^\]]*\])?',x) else f'({x})' for x in a))
    s=re.sub(r'\bstatic (\w+): \[',r'static \1: [',s)
    s=s.replace('use super::','use crate::')
    s=re.sub(r'(?<=\n)#\[cfg_attr\(x86_no_sse[^\n]*\n','',s)
    s=re.sub(r'(?<=\n) *let _?_?0?x1p_?(120|149|126) = [^\n]*\n','',s) if f in ('sin','cos','sincos','tan','sinf','cosf','exp','expf','exp2') else s
    if f=='exp2': s=s.replace('    let x1p52 = f64::from_bits(0x4330000000000000);\n','')
    if f=='rem_pio2_large': s=s.replace('    #[cfg_attr(x86_no_sse, inline(never))]\n','')
    s=s.replace('#![allow(unused_unsafe)]\n','')
    s=f'// libm 0.2.16, src/math/{f}.rs (see LICENSE-libm.txt).\n'+s.strip('\n')+'\n'
    open(f'{O}/{f}.rs','w').write(s)
