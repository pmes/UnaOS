# setwrites.py <file>: every `self.notes.note = <expr>` becomes `self.notes.set(<expr>)`. The expr ends at the first `;` or
# `,` at bracket depth 0, or just before a bracket that closes below depth 0 (a match arm, a block's tail); strings and char
# literals skipped. Prints each rewritten expr's line and the count.
import re,sys
p=sys.argv[1]; src=open(p).read()
pat='self.notes.note = '
out=[];i=0;n=0
while True:
    k=src.find(pat,i)
    if k<0: out.append(src[i:]); break
    j=k+len(pat); d=0; q=None
    while j<len(src):
        c=src[j]
        if q:
            if c=='\\': j+=2; continue
            if c==q: q=None
            j+=1; continue
        if c=='"': q='"'
        elif c=="'" and re.match(r"'(\\.|[^'\\])'", src[j:]): j+=len(re.match(r"'(\\.|[^'\\])'", src[j:]).group(0)); continue
        elif c in '([{': d+=1
        elif c in ')]}':
            if d==0: break
            d-=1
        elif c in ';,' and d==0: break
        j+=1
    expr=src[k+len(pat):j]
    assert '\n\n' not in expr and len(expr)<2000, expr[:200]
    out.append(src[i:k]); out.append(f'self.notes.set({expr.rstrip()})'+expr[len(expr.rstrip()):]); i=j; n+=1
open(p,'w').write(''.join(out)); print('converted',n)
