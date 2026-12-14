import sys, os, re, subprocess
sys.path.insert(0, '/home/pmes/src/github.com/pmes/exec/scratch/kernelwall/r7/replay')
import kwc_r6, collections
import kwc
from kwc import *
WT = '/home/pmes/src/github.com/pmes/exec/kernelwall'
REPO = '/home/pmes/src/github.com/pmes/UnaOS'
reg = parse_rows(open(WT + '/unaos/scripts/kernelwall.registry').read(), 'reg', KINDS)
seed = parse_rows(open(WT + '/unaos/scripts/kernelwall.seed').read(), 'seed', SEEDKINDS)
files = {r['pos'][0]: r for r in reg if r['kind'] == 'file'}
mixed = {r['pos'][0] for r in seed if r['kind'] == 'appfile' and r['pos'][3:4] == ['mixed']}
appowner = {f: r['kw'].get('owner', '') for f, r in files.items() if r['pos'][1] == 'APP-DEBT'}
kfiles = {f for f, r in files.items() if r['pos'][1] == 'KERNEL'}
appnames = sorted({r['pos'][0].replace('-', '_') for r in reg if r['kind'] in ('dep', 'via') and ' APP-DEBT ' in r['raw']} | {r['pos'][0].replace('-', '_') for r in seed if r['kind'] in ('appdep', 'appvia')})
mitem = {r['pos'][0]: r['pos'][1] for r in reg if r['kind'] == 'mitem'}
ks = os.path.join(WT, KSRC); rk = os.path.realpath(ks)
M = {'files': {}, 'pathdecl': {}}
for d, ds, fs in os.walk(ks):
    for x in fs:
        f = os.path.relpath(os.path.join(d, x), ks)
        if f.endswith('.rs'):
            ws, co = lex2(open(os.path.join(ks, f), errors='replace').read())
            M['files'][f] = {'code': co}
            for lit, name in path_decls(ws, co):   # Round 8: the declared module name, as the gate's measure does
                tgt = os.path.relpath(os.path.realpath(os.path.join(ks, os.path.dirname(f), lit)), rk)
                if name:
                    M['pathdecl'][tgt] = list(modsegs(f)) + [name]
        else:
            M['files'][f] = {}
ctx = call_context(M, appowner, mixed, appnames)
print('leaves', len(ctx['leaves']), sorted(ctx['leaves'])[:200])
def blob(c, f):
    p = subprocess.run(['git', 'show', '%s:%s/%s' % (c, KSRC, f)], cwd=REPO, capture_output=True, text=True, errors='replace')
    return p.stdout if p.returncode == 0 else None
commits = subprocess.run(['git', 'log', '--no-merges', '--format=%h', '-n', '400', '99a98dab6', '--', KSRC], cwd=REPO, capture_output=True, text=True).stdout.split()
picked = []
TALLY = collections.defaultdict(set)
for c in commits:
    ch = subprocess.run(['git', 'diff-tree', '--no-commit-id', '--name-only', '-r', c + '^', c, '--', KSRC], cwd=REPO, capture_output=True, text=True).stdout.split()
    rel = [os.path.relpath(x, KSRC) for x in ch if x.endswith('.rs')]
    tgt = [f for f in rel if f in kfiles or f in mixed]
    if tgt:
        picked.append((c, tgt))
    if len(picked) >= int(sys.argv[1] if len(sys.argv) > 1 else 30):
        break
for c, tgt in picked:
    subj = subprocess.run(['git', 'log', '-1', '--format=%s', c], cwd=REPO, capture_output=True, text=True).stdout.strip()[:90]
    reasons = []
    for f in tgt:
        a, b = blob(c + '^', f), blob(c, f)
        if a is None or b is None:
            reasons.append('%s new/deleted' % f); continue
        wa, ca = lex2(a); wb, cb = lex2(b)
        fa, fb = file_calls(ca, f, ctx), file_calls(cb, f, ctx)
        kind = 'K' if f in kfiles else 'M'
        sa, sb = size_of(wa), size_of(wb)
        r = []
        if fb['mentions'] > fa['mentions']: r.append('mention+%d(%s)' % (fb['mentions'] - fa['mentions'], fb['detail']))
        if fb['tokens'] > fa['tokens']:
            d = {k: v - fa['tokby'].get(k, 0) for k, v in fb['tokby'].items() if v > fa['tokby'].get(k, 0)}
            r.append('token+%s' % d)
        oa = kwc_r6.leaf_tokens(ca, ctx['leaves'], ctx['kernel_pairs'])[0]; ob = kwc_r6.leaf_tokens(cb, ctx['leaves'], ctx['kernel_pairs'])[0]
        if ob > oa and not fb['tokens'] > fa['tokens']:
            r.append('r6-token-only+%d(a bare word: no longer counted)' % (ob - oa))
        for u, k in fb['wide'].items():
            if k > fa['wide'].get(u, 0): r.append('wide %s' % u)
        newit = fb['items'] - fa['items']
        for (mf, it) in sorted(newit):
            key = '%s::%s' % (mf, it)
            cls = mitem.get(key)
            r.append('item %s[%s]' % (key, cls or 'unclassified'))
        if fb['stria'] > fa['stria'] and appowner.get(f) != 'STRIA': r.append('stria+%d' % (fb['stria'] - fa['stria']))
        if kind == 'K':
            if sb < sa: r.append('size-shrank(%d)' % (sb - sa))
            elif sb - sa > headroom(sa): r.append('size+%d>headroom' % (sb - sa))
            elif sb > sa: r.append('size+%d(silent)' % (sb - sa))
        else:
            if sb - sa > headroom(sa): r.append('mixed-grew+%d>headroom(raise row)' % (sb - sa))
            elif sb > sa: r.append('mixed-grew+%d(silent)' % (sb - sa))
            elif sb < sa: r.append('mixed-shrank(ceiling edit)')
        newnames = fb['names'] - fa['names']
        if (fb['mentions'] > fa['mentions'] or fb['tokens'] > fa['tokens']):
            if kind == 'K': TALLY['RED call wall in a KERNEL file (no row form)'].add(c)
            elif newnames: TALLY['RED new app name in a MIXED file (no row form): %s' % ','.join(sorted(newnames))].add(c)
            else: TALLY['repair row (names the file already named)'].add(c)
        if any(x.startswith('wide') for x in r): TALLY['RED wide use'].add(c)
        if any(x.startswith('item ') and 'unclassified' in x for x in r): TALLY['mitem row (unclassified item)'].add(c)
        if any(x.startswith('item ') and '[app]' in x for x in r): TALLY['RED app item'].add(c)
        if any('r6-token-only' in x for x in r): TALLY['red under Round 6 on a bare word, not counted now'].add(c)
        if any('>headroom' in x for x in r): TALLY['ledger/raise row (growth past headroom)'].add(c)
        if any(x.startswith('size-shrank') for x in r): TALLY['size= lowered (no row)'].add(c)
        reasons.append('%s[%s] %s' % (f, kind, ' '.join(r) or '-'))
    print('%s %s\n    %s' % (c, subj, '\n    '.join(reasons)))

print('----- tally (commits per reason, of %d)' % len(picked))
for k in sorted(TALLY): print('%3d  %s' % (len(TALLY[k]), k))
red = set().union(*[v for k, v in TALLY.items() if k.startswith('RED')]) if any(k.startswith('RED') for k in TALLY) else set()
print('commits with a RED reason: %d' % len(red))
