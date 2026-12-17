#!/usr/bin/env python3
"""SR1549 split tool (scratch). split.py <orig nle_face.rs> <stria src dir> <last part to move> [--plan]
Parts are contiguous runs of whole blocks of the ORIGINAL file, cut only at depth-0 col-0 markers (a single-line
`// ---- NAME` or the opening line of a three-line banner), each at most CAP lines; part 0 (mod.rs) is lines 1-412.
Parts 1..last are written as nle_face/<name>.rs; mod.rs holds part 0, the parts not yet moved, and the mod lines."""
import re, sys, os
orig, src, last = sys.argv[1], sys.argv[2], int(sys.argv[3])
first = int(sys.argv[4]) if len(sys.argv) > 4 and sys.argv[4].isdigit() else 1
L = open(orig).read().split('\n')
if L and L[-1] == '':
    L = L[:-1]
N = len(L)
CAP = 1090
HEAD = 412

def strip(l):
    l = re.sub(r'"(\\.|[^"\\])*"', '""', l)
    l = re.sub(r"'(\\.|[^'\\])'", "''", l)
    i = l.find('//')
    return l if i < 0 else l[:i]

depth, cand = 0, []
for i, l in enumerate(L):
    if l.startswith('// ----') and depth == 0 and not (i >= 2 and L[i - 2].startswith('// ----')):
        cand.append(i)
    s = strip(l)
    depth += s.count('{') - s.count('}')
assert depth == 0
assert HEAD in cand, 'mod.rs ends at a marker'
cuts = [c for c in cand if c > HEAD] + [N]
bounds, start, prev = [0, HEAD], HEAD, None
for c in cuts:
    if c - start > CAP:
        assert prev is not None and prev > start, ('a block over the cap', start + 1)
        bounds.append(prev)
        start = prev
    prev = c
bounds.append(N)
parts = [(bounds[i], bounds[i + 1]) for i in range(len(bounds) - 1)]

def title(i):
    l = L[i]
    if re.match(r'^// -{10,}', l):
        l = '// ---- ' + L[i + 1][3:]
    m = re.match(r'^// ---- ([A-Za-z0-9-]+)', l)
    return m.group(1) if m else 'part'

names, seen = ['mod'], set()
for a, b in parts[1:]:
    t = title(a)
    if re.match(r'^// -{10,}', L[a]):
        t = re.sub(r'^THE ', '', L[a + 1][3:]).split(' ')[0]
    n = re.sub(r'^stria', '', re.sub(r'[^a-z0-9]', '', t.lower())) or 'part'
    if n in seen or n in ('mod', 'self', 'super', 'crate', 'tests', 'the'):
        n = n + str(len(names))
    seen.add(n)
    names.append(n)
if '--plan' in sys.argv:
    for k, (a, b) in enumerate(parts):
        print(k, names[k], f'{a + 1}-{b}', b - a)
    sys.exit(0)

d = os.path.join(src, 'nle_face')
os.makedirs(d, exist_ok=True)
for k in range(first, last + 1):
    a, b = parts[k]
    keys = [title(i) for i in range(a, b) if i in cand or i == a]
    hdr = ['// SPDX-License-Identifier: LGPL-3.0-or-later', '// Copyright (C) 2026 The Architect & Una', '//',
           f'//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines {a + 1}-{b},',
           f'//! the blocks {keys[0]} to {keys[-1]}, moved whole.', '', 'use super::*;', '']
    open(os.path.join(d, names[k] + '.rs'), 'w').write('\n'.join(hdr + L[a:b]) + '\n')
keep = L[0:HEAD]
for k in range(last + 1, len(parts)):
    a, b = parts[k]
    keep += L[a:b]
mods = ['', '// ---- STRIA-FACE-FILE-CAP (LEDGER SR1549): the face\'s parts (named tail block) ----',
        '// nle_face.rs split at its own block markers into parts in file order; each opens with `use super::*` and imports no',
        '// sibling by name; its items are re-exported here, so every `stria::nle_face::...` path resolves as before.',
        '// A new block goes into the LAST part until that part reaches the 1,500-line cap; then a new part after it.']
for k in range(1, last + 1):
    mods += [f'mod {names[k]};', '#[allow(unused_imports)]', f'pub use {names[k]}::*;']
open(os.path.join(d, 'mod.rs'), 'w').write('\n'.join(keep + mods) + '\n')
print('moved parts 1 ..', last, 'of', len(parts) - 1, '; mod.rs lines', len(keep + mods))
