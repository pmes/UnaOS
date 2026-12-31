#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Judge test-install's partition leg in two counts: the installer, and the boot tests that ran before it.

  old-red.py <capture> <list> <spec>     list: one `NAME  where it is written down` a line, `#` = a comment
  old-red.py --selftest

mbench's verdict counts every `-> FAIL` in the capture against the installer's spec, so a boot test's red reads as the
installer's. Here a forbidden line is the installer's when the spec's own FORBID names it or the installer printed it;
every other one is a boot test's, by name (`:: NAME:`, else `[tag]`, else its line number: nothing is dropped).
One FAIL is a FAIL, whatever the name says later. An old red is still red.
Exit 0 = the installer is whole and no new red; 1 = not so; 2 = it could not read its files.
"""
import re, sys
import mbench

NAME = re.compile(r':: ([A-Z][A-Z0-9_./-]*): (.*)')
TAG = re.compile(r'\[([a-z][a-z0-9_-]*)\]')
OURS = re.compile(r':: (?:INSTALL[A-Z0-9]*|INSTGUI)\b|\[wc-x\] instgui')
FAIL = re.compile(r'-> FAIL\b|(?:^|\s)FAIL (?:::|—|-)|^FAIL\b')
IDLE = re.compile(r'-> NOT RUN\b')
PART = re.compile(r'-> PASS not_run=([0-9]+)\b')  # a pass, of which <n> parts had nothing to judge


def judge(raw, old, spec):
    m = mbench.Matcher(spec)
    red, idle, part, bad = {}, {}, {}, []
    for n, r in enumerate(raw.splitlines(), 1):
        hit = [d for d, _ in m.feed_raw(r) if d.kind == 'FORBID']
        l = mbench.clean_line(r)
        t = NAME.search(l)
        if hit or (t and FAIL.search(t[2])):
            if OURS.search(l) or any(not d.builtin for d in hit):
                bad.append(l.strip())
            else:
                g = t or TAG.search(l)
                red.setdefault(g[1] if g else 'line-%d' % n, 0)
        elif t and IDLE.search(t[2]):
            idle.setdefault(t[1], 0)
        elif t and (p := PART.search(t[2])):
            part[t[1]] = int(p[1])
    need = [d for d in spec if d.kind in ('REQUIRE', 'COUNT')]
    return {'need': len(need), 'short': [d.pattern for d in need if not d.satisfied()], 'bad': bad,
            'new': [n for n in red if n not in old], 'old': [n for n in red if n in old],
            'idle': [n for n in idle if n not in red], 'part': {n: k for n, k in part.items() if k and n not in red}}


def say(j):
    names = lambda w, v: '  %s: %s\n' % (w, ' '.join(v)) if v else ''
    return ('installer: witnesses %d/%d, forbidden %d\n' % (j['need'] - len(j['short']), j['need'], len(j['bad']))
            + ''.join('  no line: %s\n' % s for s in j['short']) + ''.join('  forbidden: %s\n' % s for s in j['bad'])
            + 'boot tests: new red %d, old red %d, not run %d\n' % (len(j['new']), len(j['old']), len(j['idle']))
            + names('new red', j['new']) + names('old red', j['old']) + names('not run', j['idle'])
            + names('parts not run in a pass', ['%s=%d' % x for x in j['part'].items()])).rstrip()


def selftest():
    D = mbench.Directive
    spec = lambda: [D('REQUIRE', 'wrote part=2'), D('COUNT', 'refusal', need=2), D('FORBID', 'wrote part=4')] + \
        [D('FORBID', p, builtin=True) for p in mbench.DEFAULT_FORBIDS]
    t = (b':: A: x=1 -> FAIL :: bound=1\n:: B: FAIL \xe2\x80\x94 n=1 ::\n:: C: -> PASS ::\n:: D: a -> NOT RUN ::\n'
         b'[x] :: E: reason=z -> FAIL ::\n:: C: FAILED=0 -> PASS ::\n:: A: -> PASS ::\n[vugres] done=0 -> FAIL\n'
         b':: F: x=NOT-RUN(no-write) -> PASS not_run=2 ::\n:: G: -> PASS not_run=0 ::\n:: B: -> PASS not_run=1 ::\n'
         b'KERNEL PANIC at x\n')
    good = b'wrote part=2 -> PASS\nrefusal\nrefusal\n'
    a, b = judge(t + good, {'A', 'C'}, spec()), judge(good, set(), spec())
    c = judge(b':: INSTALLVERB: neighbours 3/4 -> FAIL ::\nwrote part=4\nrefusal\n', set(), spec())
    ok = (a['old'], a['new'], a['idle'], a['part']) == (['A'], ['B', 'E', 'vugres', 'line-12'], ['D'], {'F': 2}) \
        and not a['short'] and not a['bad'] and not any(b[k] for k in b if k != 'need') \
        and len(c['bad']) == 2 and len(c['short']) == 2 and not c['new']
    print('old-red selftest: ' + ('PASS' if ok else 'FAIL'))
    return 0 if ok else 1


def main(a):
    if a == ['--selftest']:
        return selftest()
    try:
        raw = open(a[0], 'rb').read()
        old = {l.split()[0] for l in open(a[1]) if l.strip() and l[0] != '#'}
        j = judge(raw, old, mbench.parse_spec(a[2]))
    except (OSError, IndexError, mbench.SpecError) as e:
        print('old-red: %s: no count was made' % e)
        return 2
    print(say(j))
    return 1 if j['short'] or j['bad'] or j['new'] else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
