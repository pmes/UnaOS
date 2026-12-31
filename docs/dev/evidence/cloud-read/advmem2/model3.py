#!/usr/bin/env python3
"""advmem2, third read: (a) to (g) from the TEXT of VICTIM-RULE.md at ba5d93144, written before the reader saw that table's cells for the 22.
usage: model3.py cases.txt [...]    Memory, tree and cases as in model.py, which it uses."""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import model as m
F = m.F
def split(w):
    """A fork that has started a program is a node of its own."""
    for k, p in list(w.ps.items()):
        if p['dad'] and w.ps[p['dad']]['unit'] == p['unit'] and any(q['dad'] == k and q['unit'] != p['unit'] for q in w.ps.values()):
            old = p['unit']; w.n += 1; w.up[w.n] = old; p['unit'] = w.n
            for q in w.ps.values():
                if q['dad'] == k and q['unit'] not in (old, w.n): w.up[q['unit']] = w.n
def pick(w, like, spare, node, spared=()):
    if node: split(w)
    al = lambda u: sum(m.whole(w, x) for x in m.under(w, u))
    f = w.ps[w.first]['unit']; u = f
    solo = lambda k: (m.solo(w, k), w.ps[k]['pid'])
    copies = lambda u: m.members(w, u)[1:]
    kids = lambda u: [x for x in m.units(w) if m.frm(w, x) == u]
    while True:
        c = kids(u); b = max(c, key=lambda x: (al(x), x)) if c else None
        own = m.whole(w, u) - sum(m.solo(w, k) for k in copies(u))
        if u == f and own < F:                                    # the first: the largest of its branches and of its copies goes
            k = max(copies(u), key=solo) if copies(u) else None
            if k and (b is None or m.solo(w, k) > al(b)): return [k], None
            if b is None: break
        elif b is None or al(b) < max(m.whole(w, u), F): break
        u = b
    cs = copies(u)
    if cs:
        k = max(cs, key=solo); s = m.solo(w, k)
        rest = m.whole(w, u) - sum(m.solo(w, x) for x in cs)
        other = max([m.solo(w, x) for x in cs if x != k] or [0])
        if s >= F and (s >= 2 * other if like else s > rest): return [k], None
    below = [x for x in m.under(w, u) if x != u]; hang = sum(m.whole(w, x) for x in below)
    top = m.members(w, u)[0]
    if spare and top not in spared and hang >= max(F, m.whole(w, u)): return [k for x in below for k in m.members(w, x)], top
    return [k for x in m.under(w, u) for k in m.members(w, x)], None
once = lambda fn: (lambda w, s: (fn(w), None))
RULES = [('a', once(m.ra), 1), ('b', once(m.rb), 1), ('c', once(m.rc), 1), ('d', lambda w, s: pick(w, 0, 0, 0, s), 1),
         ('e', lambda w, s: pick(w, 0, 1, 1, s), 0), ('f', lambda w, s: pick(w, 1, 0, 0, s), 1), ('g', lambda w, s: pick(w, 1, 1, 1, s), 0)]
def cell(lines, may, rule, till_f):
    w = m.build(lines); tot = lambda: sum(x[0] for x in w.g if x[1]); t0 = tot(); bad = False; inn = 0; said = []; spared = []; asks = 0
    while w.ps and (t0 - tot() < F if till_f else asks == 0):     # (e), (g): only while a page is lacking: something came back, so once
        ks, top = rule(w, spared); spared += [top] if top else []
        g = lambda k: m.base(k) in may
        any_g = any(g(k) for k in w.ps); names = {}
        for k in ks: bad |= any_g and not g(k); inn += not g(k); names[m.base(k)] = names.get(m.base(k), 0) + 1
        if w.first in ks and len(ks) < len(w.ps): w.first = min((k for k in w.ps if k not in ks), key=lambda k: w.ps[k]['pid'])
        for k in ks: w.gone(k)
        for p in w.ps.values():
            if p['dad'] is not None and p['dad'] not in w.ps: p['dad'] = None
        asks += 1; s = ', '.join(f'{n} {k}' if n > 1 else k for k, n in names.items()); said += [s] if not said or said[-1] != s else []
    return bad, inn, '; then '.join(said), round(t0 - tot()), asks
def table(cs, rules=RULES, show=True):
    W = [0]*len(rules); I = [0]*len(rules)
    if show: print('| case | ' + ' | '.join(f'({r[0]})' for r in rules) + ' |\n|' + '---|'*(len(rules)+1))
    for n, may, ls in cs:
        row = []
        for i, (_, fn, tf) in enumerate(rules):
            b, inn, said, back, asks = cell(ls, may, fn, tf); W[i] += b; I[i] += inn
            row.append(('**WRONG** ' if b else '') + f'{said}: {back}' + (f', {asks}x' if asks > 1 else ''))
        if show: print(f'| {n} ({", ".join(may)}) | ' + ' | '.join(row) + ' |')
    print(f'| wrong / innocents of {len(cs)} | ' + ' | '.join(f'{a}/{b}' for a, b in zip(W, I)) + ' |')
if __name__ == '__main__':
    for f in sys.argv[1:]: table(m.parse([f]))
