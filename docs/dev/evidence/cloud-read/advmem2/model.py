#!/usr/bin/env python3
"""advmem2, second read: the victim rules, written from the TEXT of docs/dev/evidence/selfhost/VICTIM-RULE.md, not from victim.rs.
Memory is groups of pages (MB, who holds them); no kernel code is in it. usage: model.py cases.txt [...]
A cell is WRONG (their loosened sense) when someone not in `may` ends in an ask in which one in `may` was still alive.
`inn` counts every program not in `may` that ended in any ask before the memory was back. (e) is the reader's named change of (d)."""
import re, sys
F = 128.0
class W: pass
def parse(files):
    cs = []
    for f in files:
        for l in open(f):
            l = l.strip()
            if not l or l[0] == '#': continue
            if l.startswith('case '):
                n, may = l[5:].rsplit('|', 1); cs.append((n.strip(), may.strip().split(','), []))
            else: cs[-1][2].append(l)
    return cs
def build(lines):
    w = W(); w.ps = {}; w.g = []; w.up = {0: 0}; w.n = 0; w.pid = 0; w.first = None   # ps: name -> dict(pid, dad, unit); g: [mb, holders, cached]
    def add(name, dad, unit, mb):
        w.pid += 1; w.ps[name] = dict(pid=w.pid, dad=dad, unit=unit); w.first = w.first or name
        w.g.append([max(mb, 1) * (1 + 1/512) + 0.04, {name}, False] if mb or True else None)
        if mb == 0: w.g[-1][0] = 0.04
    def gone(name):
        for q in w.ps.values():
            if q['dad'] == name: q['dad'] = w.first      # an orphan hangs under the first program
        for x in w.g: x[1].discard(name)
        del w.ps[name]
    w.gone = gone
    for l in lines:
        t = l.split()
        if len(t) > 2 and t[1] == '=':
            name, how, dad, mb = t[0], t[2], t[3], float(t[4])
            if how == 'run':
                if dad == '-': add(name, None, 0, mb)
                else: w.n += 1; w.up[w.n] = w.ps[dad]['unit']; add(name, dad, w.n, mb)
            else:
                for x in w.g:
                    if dad in x[1]: x[1].add(name)
                add(name, dad, w.ps[dad]['unit'], mb)
                w.g[-1][0] = w.g[-1][0] if mb else 0.04
        elif t[0] == 'exit': gone(t[1])
        elif t[0] == 'file': w.g.append([float(t[2]), {t[1]}, True])
        elif t[0] == 'shared': w.g.append([float(t[2]), {t[1]}, False])
        elif t[0] == 'passes': w.pid += int(t[2]); 
        else: raise SystemExit(l)
    return w
def line(w, k):
    v = [k]
    while w.ps[k]['dad']: k = w.ps[k]['dad']; v.append(k)
    return v
def solo(w, k): return sum(x[0] for x in w.g if x[1] == {k})
def whole(w, u): return sum(x[0] for x in w.g if x[1] and all(w.ps[h]['unit'] == u for h in x[1]))
def members(w, u): return sorted((k for k in w.ps if w.ps[k]['unit'] == u), key=lambda k: w.ps[k]['pid'])
def lca(w, k):
    def top(hs):
        hs = list(hs); c = line(w, hs[0])
        for h in hs[1:]: l = line(w, h); c = [x for x in c if x in l]
        return c[0]
    return sum(x[0] for x in w.g if x[1] and top(x[1]) == k)
def units(w): return sorted({p['unit'] for p in w.ps.values()})
def frm(w, u):
    while u != 0:
        u = w.up[u]
        if members(w, u): return u
    return None
def under(w, t):
    out = []
    for u in units(w):
        x = u
        while x is not None and x != t: x = frm(w, x)
        if x == t: out.append(u)
    return out
def ra(w): return [max(w.ps, key=lambda k: (solo(w, k), w.ps[k]['pid']))]
def rb(w):
    below = lambda t: [k for k in w.ps if t in line(w, k)]
    al = lambda t: sum(lca(w, k) for k in below(t))
    k = w.first
    while True:
        c = [q for q in w.ps if w.ps[q]['dad'] == k]
        if not c: break
        m = max(c, key=lambda q: (al(q), w.ps[q]['pid']))
        if al(m) < max(lca(w, k), F): break
        k = m
    return below(k)
def rc(w): return members(w, max(units(w), key=lambda u: (whole(w, u), u)))
def down(w):
    al = lambda u: sum(whole(w, x) for x in under(w, u))
    f = w.ps[w.first]['unit']; u = f
    while True:
        c = [x for x in units(w) if frm(w, x) == u]
        if not c: break
        m = max(c, key=lambda x: (al(x), x))
        # the first unit is left for a smaller branch too, unless it holds F itself
        ok = al(m) >= max(whole(w, u), F) or (u == f and (whole(w, u) < F and al(m) > whole(w, u) or al(m) >= whole(w, u)))
        if not ok: break
        u = m
    ms = members(w, u); mine = set(ms[1:]); cop = sum(solo(w, k) for k in mine)
    if mine:
        k = max(mine, key=lambda k: (solo(w, k), w.ps[k]['pid']))
        if solo(w, k) > whole(w, u) - cop and (solo(w, k) >= F or u == f): return u, [k]
    return u, None
def rd(w):
    u, one = down(w)
    return one or [k for x in under(w, u) for k in members(w, x)]
def re_(w):
    """(d), but the top of the branch that ends is spared when what hangs under it gives at least F and as much as the top holds."""
    u, one = down(w)
    if one: return one
    kids = [x for x in under(w, u) if x != u]
    if kids and sum(whole(w, x) for x in kids) >= max(F, whole(w, u)): return [k for x in kids for k in members(w, x)]
    return [k for x in under(w, u) for k in members(w, x)]
RULES = [('a', ra), ('b', rb), ('c', rc), ('d', rd), ('e', re_)]
base = lambda n: re.sub(r'\d+$', '', n) if not n.startswith('own') else 'own'
def cell(lines, may, rule):
    w = build(lines); held = lambda: sum(x[0] for x in w.g if x[1] and not (x[2]))
    allm = lambda: sum(x[0] for x in w.g if x[1])
    t0 = allm(); asks = 0; bad = False; inn = 0; said = []
    while t0 - allm() < F and w.ps:
        ks = rule(w); g = lambda k: any(base(k) == m for m in may)
        any_g = any(g(k) for k in w.ps); names = {}
        for k in ks: bad |= any_g and not g(k); inn += not g(k); names[base(k)] = names.get(base(k), 0) + 1
        if w.first in ks and len(ks) < len(w.ps):
            w.first = min((k for k in w.ps if k not in ks), key=lambda k: w.ps[k]['pid'])
        for k in ks: w.gone(k)
        asks += 1; s = ', '.join(f'{n} {k}' if n > 1 else k for k, n in names.items())
        if not said or said[-1] != s: said.append(s)
        for p in w.ps.values():
            if p['dad'] is not None and p['dad'] not in w.ps: p['dad'] = None
    return bad, inn, '; then '.join(said), round(t0 - allm()), asks
if __name__ == '__main__':
    for f in sys.argv[1:]:
        cs = parse([f]); wrong = [0]*5; innocents = [0]*5
        print('| case | ' + ' | '.join(f'({r[0]})' for r in RULES) + ' |\n|' + '---|'*6)
        for n, may, ls in cs:
            row = []
            for i, (r, fn) in enumerate(RULES):
                b, inn, said, back, asks = cell(ls, may, fn); wrong[i] += b; innocents[i] += inn
                row.append(f"{'**WRONG** ' if b else ''}{said}: {back}" + (f', {asks} asks' if asks > 1 else ''))
            print(f'| {n} (may: {", ".join(may)}) | ' + ' | '.join(row) + ' |')
        print(f'| wrong of {len(cs)} | ' + ' | '.join(map(str, wrong)) + ' |'); print('| innocent programs ended | ' + ' | '.join(map(str, innocents)) + ' |')
