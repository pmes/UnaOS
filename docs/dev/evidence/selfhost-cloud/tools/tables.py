#!/usr/bin/env python3
"""tables.py: the counted tables of tools.md, printed from the same reading as tools.tsv."""
import collections, os, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import inventory as I  # noqa: E402

VERBS = list(I.VERBS)
stat = {v: I.walk(v) for v in VERBS}
a = I.src(I.ARROYO)
KIND = [('every run', lambda w: w.startswith('every run') and 'test sample' not in w), ('git tree', lambda w: 'dirty' in w or 'NOSRC' in w),
        ('card', lambda w: 'card image' in w), ('knob', lambda w: re.search(r'UNAOS_\w+ set|_FW_PATH|AUTOLOCK|feature|app feature', w)),
        ('fetch', lambda w: 'Noto' in w or 'sample' in w or 'firmware is not cached' in w), ('fixture', lambda w: 'fixture:' in w), ('other host', lambda w: True)]


def kind(w):
    return next(k for k, f in KIND if f(w))


def verb_table(v):
    rows = stat[v][0]
    per = collections.defaultdict(collections.Counter)
    mk = collections.defaultdict(collections.Counter)
    where = collections.defaultdict(list)
    for p, f, n, x, w in rows:
        per[p][kind(w)] += 1
        mk[p][I.mark(v, p, w, f)] += 1
        where[p].append((f, n))
    ks = [k for k, _ in KIND if any(per[p][k] for p in per)]
    print('\n### ' + v + '\n\n| program | sites | ' + ' | '.join(ks) + ' | mark | first site |\n|---|---:|' + '---:|' * len(ks) + '---|---|')
    for p in sorted(per, key=lambda p: (-sum(per[p].values()), p)):
        m = ' '.join('%s:%d' % (k, n) if len(mk[p]) > 1 else k for k, n in sorted(mk[p].items()))
        print('| %s | %d | %s | %s | `%s:%d` |' % (p, sum(per[p].values()), ' | '.join(str(per[p][k] or '') for k in ks), m, *where[p][0]))


def merged():
    tot, sites = collections.defaultdict(set), collections.defaultdict(collections.Counter)
    for v in VERBS:
        for p, f, n, x, w in stat[v][0]:
            tot[p].add((f, n, x))
            sites[p][v] += 1
    print('\n| program | sites in the source | ' + ' | '.join(VERBS) + ' |\n|---|---:|' + '---:|' * len(VERBS))
    for p in sorted(tot, key=lambda p: (-len(tot[p]), p)):
        print('| %s | %d | %s |' % (p, len(tot[p]), ' | '.join(str(sites[p][v] or '') for v in VERBS)))


def features():
    fs = stat['esp-x86'][1]
    core = {f for f in fs if not I.FIX.match(f)}
    rng = lambda s: [r for f in s for r in a.funcs.get(f, [])]
    entry = next(n for n, t in enumerate(a.text, 1) if t.startswith('# --- Entry Point'))
    infn = [r for v in a.funcs.values() for r in v]
    top = lambda n: n < entry and not any(x <= n <= y for x, y in infn)
    cnt = lambda ls, rs, t: sum(any(x <= n <= y for x, y in rs) or (t and top(n)) for n in ls)
    others = collections.Counter()
    pats = {'pipefail': r'set -\w*o? ?pipefail', 'trap .. RETURN': r'trap .*RETURN', 'BASH_SOURCE': r'BASH_SOURCE', 'compgen': r'\$\(compgen', 'read -d or IFS=.. read': r'IFS=.{0,5} read|read -r?d',
            'exec {fd}>': r'exec \{\w+\}', '(posix-ish) local': r'^\s*local |; local ', '(posix) trap': r'\btrap ', 'echo -e': r'echo -e'}
    F = dict(a.feats)
    for k, p in pats.items():
        F[k] = [n for n, t in enumerate(a.text, 1) if not t.lstrip().startswith('#') and re.search(p, t)]
    print('\n| feature | arroyo whole | esp-x86, fixtures left out | esp-x86 fixtures |\n|---|---:|---:|---:|')
    for k in sorted(F, key=lambda k: -len(F[k])):
        print('| `%s` | %d | %d | %d |' % (k.replace('|', '\\|'), len(F[k]), cnt(F[k], rng(core), True), cnt(F[k], rng(fs - core), False)))
    print('functions: core %d (%d lines), fixtures %d (%d lines); top-level lines before the entry point: %d' % (
        len(core), sum(y - x + 1 for x, y in rng(core)), len(fs - core), sum(y - x + 1 for x, y in rng(fs - core)), sum(top(n) for n in range(1, entry))))


def programs(name):
    """How much of awk or sed is used: every distinct program text, by verb group."""
    seen = {}
    for p, f, n, x, w in [r for v in VERBS for r in stat[v][0]]:
        if p == name:
            seen.setdefault((f, n, x), 0)
    c = collections.Counter()
    for f, n, x in seen:
        for k, r in {'awk': {'print one field': r'\{ ?print \$\w+', 'index()': r'index\(', 'gsub/sub': r'g?sub\(', 'printf': r'printf', 'split()': r'split\(', 'arrays': r'\w\[[^\]:^]+\]', 'match()/RSTART': r'match\(',
                             '-v': r' -v ', '-F': r' -F', 'BEGIN': r'BEGIN', 'END': r'END', 'getline/system': r'getline|system\(', 'toupper/tolower': r'tolower|toupper', 'user function': r'function \w'},
                     'sed': {'s///': r"s[/|]", '-i': r' -i', '-n': r' -n', '-E': r' -E', 'address range': r"/,"}}[name].items():
            c[k] += bool(re.search(r, x))
    print('\n%s: %d sites in the source; ' % (name, len(seen)) + ', '.join('%s %d' % kv for kv in c.most_common()))


def python():
    use = collections.defaultdict(set)
    for v in VERBS:
        for p, f, n, x, w in stat[v][0]:
            if p == 'python3' and '/tests/' not in f and not f.endswith('.rs') or (p == 'python3' and 'builder' in f):
                if x.startswith('"${q[@]'):
                    x = 'qmp_type.py'
                m = re.search(r'([\w-]+\.py)', x)
                use[m.group(1) if m else 'here-document or -c at `%s:%d`' % (f, n)].add(v)
        for s in stat[v][2]:
            if s.endswith('.py'):
                use[os.path.basename(s)].add(v)
    print('\n| program | lines | verbs |\n|---|---:|---|')
    use.pop(next((k for k in use if 'builder/src' in k), None), None)  # qemu_await.py, which has its own row
    for k in sorted(use):
        p = next((d + '/' + k for d in ('unaos/scripts', 'tools', 'tools/deps-audit') if os.path.isfile(os.path.join(I.ROOT, d, k))), None)
        if p:
            n = sum(1 for _ in open(os.path.join(I.ROOT, p), encoding='utf-8'))
        else:
            f, l = re.search(r'`(.*):(\d+)`', k).groups()
            c = next(c for c in I.src(f).cmds if c.line == int(l) and any(I.bare(w) == 'python3' for w in c.words[:4]))
            n = c.heredoc[1].count('\n') if c.heredoc else 1
        print('| %s | %d | %s |' % ('`%s`' % p if p else k, n, ', '.join(v for v in VERBS if v in use[k])))


if __name__ == '__main__':
    for v in VERBS:
        verb_table(v)
    merged()
    features()
    programs('awk')
    programs('sed')
    python()
