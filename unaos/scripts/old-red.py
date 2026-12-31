#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Judge test-install's partition leg in two counts: the installer, and the boot tests that ran before it.

  old-red.py <capture> <list> <spec>     list: one `NAME  where it is written down` a line, `#` = a comment
  old-red.py --selftest

mbench's verdict counts every `-> FAIL` in the capture against the installer's spec, so a boot test's red reads as the
installer's. Here a forbidden line is the installer's when the spec's own FORBID names it or the installer printed it;
every other one is a boot test's, by name (`:: NAME:`, else `[tag]`, else its line number: nothing is dropped).
One FAIL is a FAIL, whatever the name says later. An old red is still red.
A pass whose own line says that a part of it did not run is NOT WHOLE: named with that part, never counted as green, unless the
same test passed whole elsewhere in the capture. A test that leaves a part out and does not say so is not seen here.
Exit 0 = the installer is whole and no new red; 1 = not so; 2 = it could not read its files.
"""
import re, sys
import mbench

NAME = re.compile(r':: ([A-Z][A-Z0-9_./-]*): (.*)')
ANY = re.compile(r':: ([A-Za-z][\w./-]*): (.*)')   # for passes: `wifiscan`, `U9x`
TAG = re.compile(r'\[([a-z][a-z0-9_-]*)\]')
OURS = re.compile(r':: (?:INSTALL[A-Z0-9]*|INSTGUI)\b|\[wc-x\] instgui')
FAIL = re.compile(r'-> FAIL\b|(?:^|\s)FAIL (?:::|—|-)|^FAIL\b')
IDLE = re.compile(r'-> (?:NOT RUN|SKIP)\b(?!.*-> PASS)')
PASS = re.compile(r'-> PASS\b')
# What a line says of a part that did not run: `x=skip(why)`, `NOT-RUN(why)`, `n/a`; and the absences the tests name in other words.
GAP = re.compile(r'(?:\S+?[=(]|-> )(?:skip|SKIP|NOT[- ]RUN)(?![\w=])(?:\([^)]*\))?|\b\w+=n/a(?![-\w])|\b\w+=(?:unmeasured|unbuilt|not-built)\b'
                 r'|\b(?:radio|usb)=absent\b|\baudio=none\b|\breason=no-cable\b|\bno FAT volume\b')


def judge(raw, old, spec):
    m = mbench.Matcher(spec)
    red, idle, part, whole, bad = {}, {}, {}, set(), []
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
        elif (t := ANY.search(l)) and PASS.search(t[2]):
            g = GAP.findall(t[2])
            part.setdefault(t[1], g[0]) if g else whole.add(t[1])
    need = [d for d in spec if d.kind in ('REQUIRE', 'COUNT')]
    return {'need': len(need), 'short': [d.pattern for d in need if not d.satisfied()], 'bad': bad,
            'new': [n for n in red if n not in old], 'old': [n for n in red if n in old],
            'idle': [n for n in idle if n not in red and n not in whole and n not in part], 'part': {n: k for n, k in part.items() if n not in red and n not in whole},
            'green': [n for n in whole if n not in red]}


def say(j):
    names = lambda w, v: '  %s: %s\n' % (w, ' '.join(v)) if v else ''
    return ('installer: witnesses %d/%d, forbidden %d\n' % (j['need'] - len(j['short']), j['need'], len(j['bad']))
            + ''.join('  no line: %s\n' % s for s in j['short']) + ''.join('  forbidden: %s\n' % s for s in j['bad'])
            + 'boot tests: new red %d, old red %d, not run %d, not whole %d, green %d\n' % tuple(len(j[k]) for k in ('new', 'old', 'idle', 'part', 'green'))
            + names('new red', j['new']) + names('old red', j['old']) + names('not run', j['idle'])
            + names('not whole (a part of the pass did not run)', ['%s[%s]' % x for x in j['part'].items()])).rstrip()


def selftest():
    D = mbench.Directive
    spec = lambda: [D('REQUIRE', 'wrote part=2'), D('COUNT', 'refusal', need=2), D('FORBID', 'wrote part=4')] + \
        [D('FORBID', p, builtin=True) for p in mbench.DEFAULT_FORBIDS]
    t = (b':: A: x=1 -> FAIL :: bound=1\n:: B: FAIL \xe2\x80\x94 n=1 ::\n:: C: -> PASS ::\n:: D: a -> NOT RUN ::\n'
         b'[x] :: E: reason=z -> FAIL ::\n:: C: FAILED=0 -> PASS ::\n:: A: -> PASS ::\n[vugres] done=0 -> FAIL\n'
         b':: F: x=NOT-RUN(no-write) -> PASS not_run=2 ::\n:: G: -> PASS not_run=0 ::\n:: B: -> PASS not_run=1 ::\n'
         b'KERNEL PANIC at x\n:: H: y=skip(no-x) -> PASS ::\n:: H: y=ok skipped=0 budget_skips=0 row=absent -> PASS ::\n'
         b':: L: -> SKIP reason=no-disk ::\n:: C: -> SKIP ::\n:: I: list -> SKIP(no-second-user) -> PASS ::\n:: J: kat=ok radio=absent -> PASS ::\n:: K: content=n/a-source-removed -> PASS ::\n')
    good = b'wrote part=2 -> PASS\nrefusal\nrefusal\n'
    a, b = judge(t + good, {'A', 'C'}, spec()), judge(good, set(), spec())
    c = judge(b':: INSTALLVERB: neighbours 3/4 -> FAIL ::\nwrote part=4\nrefusal\n', set(), spec())
    ok = (a['old'], a['new'], a['idle'], a['part']) == (['A'], ['B', 'E', 'vugres', 'line-12'], ['D', 'L'],
            {'F': 'x=NOT-RUN(no-write)', 'I': '-> SKIP(no-second-user)', 'J': 'radio=absent'}) and sorted(a['green']) == ['C', 'G', 'H', 'K'] \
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
