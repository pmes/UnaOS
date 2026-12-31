#!/usr/bin/env python3
"""advmem2, fourth read: the BUILT rule ("g2,grp") from the TEXT of VICTIM-RULE.md at 18a6f065e, before its code and cells were read. Uses model.py."""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import model as m, model3 as n
F = m.F
GIVES = {'sh', 'bash', 'ash', 'bsh', 'csh', 'tmux', 'notebook'}   # programs that give each child a process group of its own (the cases' assumption)
def pick(w, groups=True):
    """-> (first part, rest)."""
    n.split(w)
    mem = lambda u: m.members(w, u)
    al = lambda u: sum(m.whole(w, x) for x in m.under(w, u))
    names = lambda us: [k for x in us for k in mem(x)]
    kids = lambda u: [x for x in m.units(w) if m.frm(w, x) == u]
    solo = lambda k: (m.solo(w, k), w.ps[k]['pid'])
    f = w.ps[w.first]['unit']; u = f
    def swarm(t):      # what hangs under t, when it is of several groups and holds as much as t: the largest group alone
        c = kids(t); hang = sum(al(x) for x in c)
        if groups and len(c) > 1 and hang >= m.whole(w, t) and any(m.base(k) in GIVES for k in mem(t)): return names(m.under(w, max(c, key=lambda x: (al(x), x))))
    while True:
        c = kids(u); b = max(c, key=lambda x: (al(x), x)) if c else None
        cs = mem(u)[1:]; own = m.whole(w, u) - sum(m.solo(w, k) for k in cs)
        if u == f and own < F:
            k = max(cs, key=solo) if cs else None
            if k and (b is None or m.solo(w, k) > al(b)): return [k], []
            if b is None: break
        elif b is None or al(b) < max(m.whole(w, u), F): break
        u = b
    cs = mem(u)[1:]
    if cs:
        k = max(cs, key=solo); other = max([m.solo(w, x) for x in cs if x != k] or [0])
        if m.solo(w, k) >= F and m.solo(w, k) >= 2 * other: return [k], []
    g = swarm(u)
    if g: return g, []
    whole = names(m.under(w, u)); part = m.under(w, u); t = u
    while True:        # the deepest part that gives F: a branch, or all that hangs under its top
        c = kids(t); b = max(c, key=lambda x: (al(x), x)) if c else None
        if b is not None and al(b) >= F: t = b; part = m.under(w, t); continue
        if c and sum(al(x) for x in c) >= F: part = [x for x in m.under(w, t) if x != t]
        break
    part = names(part)
    return part, [k for k in whole if k not in part]
def table(cs):
    W = I = 0
    for name, may, ls in cs:
        w = m.build(ls); p, rest = pick(w); bad = [k for k in p if m.base(k) not in may]
        W += bool(bad); I += len(bad)
        print(f"| {name[:70]} ({', '.join(may)}) | {'**WRONG** ' if bad else ''}{', '.join(p)} | {', '.join(rest)} |")
    print(f'| wrong / innocents of {len(cs)} | {W}/{I} | |')
if __name__ == '__main__':
    for f in sys.argv[1:]:
        print('| case | first part | the rest, when a page is lacking still |\n|---|---|---|'); table(m.parse([f]))
