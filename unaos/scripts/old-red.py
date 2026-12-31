#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Sort a capture's failed boot tests into old and new.

  old-red.py <capture> <list>     list: one `NAME  where it is written down` a line, `#` = a comment
  old-red.py --selftest

Prints four lines and always exits 0 (2 = it could not read its files): it names, the lane judges. An old red is
still red. A name is what stands between `:: ` and the next `:`; the last verdict a name has is not enough, one FAIL
is a FAIL.
"""
import re, sys

LINE = re.compile(r':: ([A-Z][A-Z0-9_./-]*): (.*)')
FAIL = re.compile(r'-> FAIL\b|(?:^|\s)FAIL (?:::|—|-)|^FAIL\b')
IDLE = re.compile(r'-> NOT RUN\b')
PART = re.compile(r'-> PASS not_run=([0-9]+)\b')  # a pass, of which <n> parts had nothing to judge


def sort(text, old):
    red, idle, part = {}, {}, {}
    for l in text.splitlines():
        m = LINE.search(l)
        if m and FAIL.search(m[2]):
            red.setdefault(m[1], 0)
        elif m and IDLE.search(m[2]):
            idle.setdefault(m[1], 0)
        elif m and (p := PART.search(m[2])):
            part[m[1]] = int(p[1])
    return [n for n in red if n in old], [n for n in red if n not in old], [n for n in idle if n not in red], \
        {n: k for n, k in part.items() if k and n not in red}


def main(a):
    if a == ['--selftest']:
        t = (':: A: x=1 -> FAIL :: bound=1\n:: B: FAIL — n=1 ::\n:: C: -> PASS ::\n:: D: a -> NOT RUN ::\n'
             '[x] :: E: reason=z -> FAIL ::\n:: C: FAILED=0 -> PASS ::\n:: A: -> PASS ::\n'
             ':: F: x=NOT-RUN(no-write) -> PASS not_run=2 ::\n:: G: -> PASS not_run=0 ::\n:: B: -> PASS not_run=1 ::\n')
        ok = sort(t, {'A', 'C'}) == (['A'], ['B', 'E'], ['D'], {'F': 2}) and sort('', {'A'}) == ([], [], [], {})
        print('old-red selftest: ' + ('PASS' if ok else 'FAIL'))
        return 0 if ok else 1
    try:
        text = open(a[0], errors='replace').read().replace('\0', '')
        old = {l.split()[0] for l in open(a[1]) if l.strip() and l[0] != '#'}
    except (OSError, IndexError) as e:
        print('old-red: %s' % e)
        return 2
    o, n, i, p = sort(text, old)
    for word, names in (('old red', o), ('NEW red', n), ('not run', i)):
        print('%s: %d%s' % (word, len(names), ' ' + ' '.join(names) if names else ''))
    print('parts not run in a pass: %d%s' % (sum(p.values()), ''.join(' %s=%d' % x for x in p.items())))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
