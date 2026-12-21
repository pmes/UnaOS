#!/usr/bin/env python3
"""SR1549 proof: proof.py <orig nle_face.rs> <nle_face dir>. The new files' lines, less each part's 8-line header and
mod.rs's SR1549 tail block, against the original's, as multisets: equal once the visibility tokens are taken out of both
sides; the tokens added counted; `pub` items (not pub(...)) counted on both sides (the crate's API)."""
import sys, glob, re, collections, os
orig, d = sys.argv[1:3]
O = open(orig).read().split('\n')
new = []
per = {}
for f in sorted(glob.glob(d + '/*.rs')):
    L = open(f).read().split('\n')
    if f.endswith('/mod.rs'):
        k = L.index("// ---- STRIA-FACE-FILE-CAP (LEDGER SR1549): the face's parts (named tail block) ----")
        body = L[:k - 1] if L[k - 1] == '' else L[:k]
        tail = L[k:]
    else:
        assert L[6] == 'use super::*;' and L[7] == '', f
        body = L[8:]
    per[os.path.basename(f)] = body
    new += body
TOK = re.compile(r'pub\(super\) |pub\(in crate::nle_face\) ')
norm = lambda xs: collections.Counter(TOK.sub('', x) for x in xs if x != '')
no, nn = norm(O), norm(new)
print('non-blank lines: original', sum(no.values()), 'new', sum(nn.values()))
print('multiset equal after taking the visibility tokens out:', no == nn)
if no != nn:
    print('only in original:', list((no - nn).items())[:5]); print('only in new:', list((nn - no).items())[:5])
cnt = lambda xs: sum(len(TOK.findall(x)) for x in xs)
print('visibility tokens: original', cnt(O), 'new', cnt(new), '-> added', cnt(new) - cnt(O))
for name, body in per.items():
    print(f'  {name}: {len(body)} lines, tokens {cnt(body)}')
changed = sum(((collections.Counter(x for x in new if x) - collections.Counter(x for x in O if x)).values()))
print('lines that differ from the original (the widened lines):', changed)
pubs = lambda xs: collections.Counter(m for x in xs for m in re.findall(r'^\s*pub (?:const fn|fn|const|static|struct|enum|type|trait|mod|use) [^(<:{ ;=]*', x))
po, pn = pubs(O), pubs(new)
print('`pub` items: original', sum(po.values()), 'new', sum(pn.values()), 'equal:', po == pn)
