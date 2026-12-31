#!/usr/bin/env python3
"""advmem2, third read: the two named faults, by the model. A second asker while the first victims still hold their memory; and who grew."""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import model as m, model3 as n
G = dict(like=1, spare=1, node=1)
show = lambda ks: ', '.join(sorted(ks))
IDE = ['sh = run - 2', 'editor = run sh 100', 'lsp = run editor 127', 'ts = run editor 120', 'lint = run editor 60', 'git = run editor 5']
print('## second asker')
w = m.build(IDE); ks, top = n.pick(w, **G); print('first pick:', show(ks), '| spared:', top)
ks2, _ = n.pick(w, spared=[top], **G); print('second pick, they are still leaving, as tabled:', show(ks2))
def since(w, born, spared):
    """The mark of a spared top counts only against what it has STARTED SINCE: pick; if that would take a spared top, look at its new children."""
    ks, top = n.pick(w, spared=spared, **G)
    hit = [t for t in spared if t in ks]
    if not hit: return ks
    new = [k for k in ks if k in born]
    return ks if sum(m.solo(w, k) for k in new) >= m.F else [k for k in ks if k not in hit]
print('second pick, the mark counts only children started since:', show(since(w, set(), [top])))
sw = ['sh = run - 2', 'cargo = run sh 40', 'swarm0 = run sh 1'] + [f'swarm{i} = run swarm0 34' for i in range(1, 13)]
w = m.build(sw); ks, top = n.pick(w, **G); print('swarm, first pick:', len(ks), 'of 13, spared:', top)
print('it has started twelve again, second pick:', len(since(w, set(ks), [top])), 'of 13 (13 = with the starter)')

print('## growth: the last 128 MB before the pool was full were taken by one program; they count twice in the choice')
def grown(w, who, by=128.0):
    for x in w.g:
        if x[1] == {who}: x[0] += min(by, x[0]); return
def run(cs, rule_growth, who):
    """who: 'guilty' = the largest that may go took it; 'keeper' = each program to keep in turn. Sizes in the case are those at the choice."""
    W = T = 0; out = []
    for name, may, ls in cs:
        w0 = m.build(ls); g = lambda k: m.base(k) in may
        c = [k for k in w0.ps if g(k) and m.solo(w0, k) > 1] if who == 'guilty' else [k for k in w0.ps if not g(k) and m.solo(w0, k) >= 30]
        if who == 'guilty' and c: c = [max(c, key=lambda k: m.solo(w0, k))]
        for k in c:
            w = m.build(ls)
            if rule_growth: grown(w, k)
            ks, _ = n.pick(w, **G); bad = any(not g(x) for x in ks); W += bad; T += 1
            if bad: out.append(name[:3].strip() + ':' + k)
    return W, T, out
sets = [('the 28 (27)', m.parse(['cases-theirs-as-modelled.txt'])), ('my 22', m.parse(['cases-mine.txt']))]
for nm, cs in sets:
    for who in ('guilty', 'keeper'):
        a, t, o0 = run(cs, 0, who); b, t, o = run(cs, 1, who)
        print(f'{nm}: the {who} took it: (g) wrong {a} of {t}, with growth {b} of {t}', '| now right:', sorted(set(o0) - set(o)) if who == 'guilty' else len(set(o0) - set(o)), '| now wrong:', sorted(set(o) - set(o0)))
print('110 that has just grown, an idle editor of 150:')
for r in (0, 1):
    w = m.build(['sh = run - 2', 'editor = run sh 150', 'grower = run sh 110']); r and grown(w, 'grower'); print('  growth' if r else '  (g)', show(n.pick(w, **G)[0]))
print('## (g), and children of different process groups are no swarm: the largest group of them ends alone')
OWN = {'22': 'bash', '14': 'notebook', 'T15': 'bash'}     # an interactive shell and a notebook server give each child a group of its own
for nm, cs in sets:
    W = I = 0
    for name, may, ls in cs:
        w = m.build(ls); ks, top = n.pick(w, **G); k0 = OWN.get(name.split()[0])
        if k0 and ((top == k0) or k0 in ks):
            kids = [k for k in w.ps if w.ps[k]['dad'] == k0]; ks = [max(kids, key=lambda k: m.solo(w, k))]
            print('  ', name[:40], '->', show(ks))
        bad = [k for k in ks if m.base(k) not in may]; W += bool(bad); I += len(bad)
    print(nm, 'wrong / innocents', W, I)
print('## the edge: editor 100, helpers N, 120, 60, 5')
for N in (110, 126, 127, 128, 140):
    row = []
    for nm2, a in (('d', dict(like=0, spare=0, node=0)), ('e', dict(like=0, spare=1, node=1)), ('f', dict(like=1, spare=0, node=0)), ('g', G)):
        w = m.build([l.replace('127', str(N)) for l in IDE]); row.append(nm2 + ': ' + show(n.pick(w, **a)[0]))
    print(N, ' | '.join(row))
