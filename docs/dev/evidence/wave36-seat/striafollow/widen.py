#!/usr/bin/env python3
"""SR1549: one widening pass from a cargo JSON build log. widen.py <json> <worktree> <log>
Each line it changes gains `pub(super) ` before its first token (a col-0 `use` / item, an indented method / field); every
change is appended to <log> as `file:line: text`. Prints the number changed (0: nothing it can resolve)."""
import json, re, sys, os, glob
js, root, logp = sys.argv[1:4]
D = os.path.join(root, 'handlers/stria/src/nle_face')
files = {f: open(f).read().split('\n') for f in glob.glob(D + '/*.rs')}
parts = [f for f in files if not f.endswith('/mod.rs')]
want = set()  # (file, idx)
fields_mid = []  # (file, idx, column): a field folded onto a line after another

def item_re(x):
    return re.compile(r'^(use .*\b' + re.escape(x) + r'\b|((const |unsafe |async )*fn|const|static|struct|enum|type|trait) ' + re.escape(x) + r'\b)')

for l in open(js):
    try:
        m = json.loads(l)
    except Exception:
        continue
    if m.get('reason') != 'compiler-message':
        continue
    d = m['message']
    if d['level'] != 'error':
        continue
    msg = d['message']
    hit = False
    for c in d['children']:
        if 'exists but is inaccessible' in c['message']:
            for sp in c['spans']:
                f = os.path.join(root, sp['file_name'])
                if f in files and 'nle_face/' in sp['file_name']:
                    want.add((f, sp['line_start'] - 1))
                    hit = True
    if hit:
        continue
    span_files = [s['file_name'] for s in d['spans']]
    mm = re.match(r'cannot find (?:value|type|function|struct|trait|macro|tuple struct or tuple variant|struct, variant or union type|unit struct, unit variant or constant) `(\w+)`', msg) \
        or re.match(r'failed to resolve: use of undeclared type `(\w+)`', msg) \
        or re.match(r'failed to resolve: use of unresolved module or unlinked crate `(\w+)`', msg) \
        or re.match(r'cannot find type `(\w+)`', msg)
    if mm:
        x = mm.group(1)
        r = item_re(x)
        for f in parts:
            if any(f.endswith(sf.split('/')[-1]) and 'nle_face' in sf for sf in span_files) and False:
                continue
            for i, t in enumerate(files[f]):
                if r.match(t):
                    want.add((f, i))
        continue
    mm = re.match(r'(?:method|function|constant|struct|enum|type alias|static|associated function|tuple struct constructor|unit struct) `(\w+)` is private', msg)
    if mm:
        for c in [d] + d['children']:
            for s in c['spans']:
                if 'nle_face/' in s['file_name'] and not s['file_name'].endswith('mod.rs') and (s.get('label') or '').find('defined here') >= 0 or ('nle_face/' in s['file_name'] and c is not d and 'defined here' in c['message']):
                    f = os.path.join(root, s['file_name'])
                    if f in files:
                        want.add((f, s['line_start'] - 1))
        continue
    mm = re.match(r'fields? (.*) of struct `(?:\w+::)*(\w+)` (?:is|are) private', msg)
    for fld in (re.findall(r'`(\w+)`', mm.group(1)) if mm else []):
        st = mm.group(2)
        for f in parts:
            L = files[f]
            for i, t in enumerate(L):
                if re.match(r'^(pub(\([^)]*\))? )?struct ' + st + r'\b', t):
                    for j in range(i + 1, min(i + 200, len(L))):
                        if re.match(r'^\s+(pub(\([^)]*\))? )?' + fld + r':', L[j]):
                            want.add((f, j))
                            break
                        mid = re.search(r', (' + fld + r'): ', L[j])
                        if mid:
                            fields_mid.append((f, j, mid.group(1)))
                            break
                        if L[j].startswith('}'):
                            break
        continue

n = 0
with open(logp, 'a') as log:
    for f, i in sorted(want):
        t = files[f][i]
        ind = len(t) - len(t.lstrip(' '))
        body = t[ind:]
        if body.startswith('pub') or body.startswith('#'):
            continue
        files[f][i] = t[:ind] + 'pub(super) ' + body
        log.write(f'{os.path.relpath(f, root)}:{i + 1}: {t.strip()[:160]}\n')
        n += 1
    for f, i, col in sorted(set(fields_mid), key=lambda x: (x[0], x[1], x[2])):
        t = files[f][i]
        m2 = re.search(r', (' + col + r'): ', t)
        if not m2:
            continue
        files[f][i] = t[:m2.start(1)] + 'pub(super) ' + t[m2.start(1):]
        log.write(f'{os.path.relpath(f, root)}:{i + 1}: (field {col}) {t.strip()[:120]}\n')
        n += 1
for f in files:
    open(f, 'w').write('\n'.join(files[f]))
print(n)
