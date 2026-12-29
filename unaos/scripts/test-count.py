#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
"""TEST-COUNT-NOT-RUN (LEDGER SR10581): the count of a crate's tests in which a test that did not run is not a passed one.

  test-count.py CRATE [cargo test arguments...]     runs `cargo test --no-fail-fast -p CRATE ...` and counts
  test-count.py --read CRATE LOG                    counts a log that is there (cargo's two streams in one file)

Prints a line for each test that failed or did not run, then, last:

  CRATE: passed=<p> not_run=<n> failed=<f>

libtest calls a test passed that found at run time that it could not run. Such a test says so by a line of one form, printed when its
binary ends (unaos/libs/test_fetch.rs):  NOT RUN <crate>::<test>: <reason>  A crate that has not taken that file yet prints the word
SKIP or SKIPPED into output that libtest hides, so the tests are run with --show-output and such a test is counted here too. A test
that went without only a part of what it reads is `not_run`: it is no whole pass. libtest's own `ignored` tests are `not_run` as well.

Exit status: 0 nothing failed; 1 a test failed; 2 no count can be given (it did not build, a binary ended without its result, or a
NOT RUN line has no test that it can be of), and then no count line is printed. It sets no knob: nothing is fetched by it.
"""
import re
import subprocess
import sys

BINARY = re.compile(r'^\s+(Running|Doc-tests) (.*)')
TEST = re.compile(r'^test (.+?)(?: - should panic)? \.\.\. (ok|FAILED|ignored)\b(.*)')
RESULT = re.compile(r'^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored;')
NOT_RUN = re.compile(r'^NOT RUN ([\w-]+)::(.+?): (.*)')
OUTPUT = re.compile(r'^---- (.+) stdout ----$')
SKIP = re.compile(r'\bSKIP(PED)?\b')


class NoCount(Exception):
    pass


class Binary:
    def __init__(self, name):
        self.name, self.passed, self.failed, self.not_run = name, set(), set(), {}
        self.result, self.output_of, self.listed = None, None, []


def count(crate, lines):
    """(passed, {test: reason}, [failed]) of a whole run."""
    bins = []
    for line in lines:
        line = line.rstrip('\n')
        m = BINARY.match(line)
        if m:
            bins.append(Binary(m.group(2)))
            continue
        if not bins:
            continue
        b = bins[-1]
        m = NOT_RUN.match(line)
        if m:
            b.not_run[m.group(2)] = m.group(3)
            continue
        m = RESULT.match(line)
        if m:
            b.result, b.output_of = tuple(map(int, m.groups())), None
            continue
        if line == 'failures:':  # libtest's own list of names is the last of these before the result
            b.listed = []
        elif re.match(r'    \S', line):
            b.listed.append(line.strip())
        m = OUTPUT.match(line)
        if m:
            b.output_of = m.group(1)
            continue
        m = TEST.match(line)
        if m and b.output_of is None:
            name, said, why = m.groups()
            if said == 'ok':
                b.passed.add(name)
            elif said == 'FAILED':
                b.failed.add(name)
            else:
                b.not_run[name] = 'ignored' + why
            continue
        if b.output_of in b.passed and SKIP.search(line):
            b.not_run.setdefault(b.output_of, line.strip())
    passed, not_run, failed = 0, {}, []
    for b in bins:
        if b.result is None:
            raise NoCount(f'{b.name} ended without its result')
        p, f, i = b.result
        # libtest's result is the count. A name can be missing from the lines: a program that a test starts writes into the middle of one.
        if f:
            b.failed = set(b.listed)
        ignored = {n: why for n, why in b.not_run.items() if n not in b.passed | b.failed and why.startswith('ignored')}
        gone = {n: why for n, why in b.not_run.items() if n not in b.failed and n not in ignored}
        unseen = set(gone) - b.passed
        if len(b.failed) != f or len(ignored) != i or len(unseen) > p - len(b.passed) or unseen & {'?', 'main'}:
            raise NoCount(f'{b.name}: its result says {b.result}, its lines do not (NOT RUN of no test that is seen: {sorted(unseen)})')
        passed += p - len(gone)
        failed += sorted(b.failed)
        not_run.update({(b.name, n): why for n, why in {**ignored, **gone}.items()})
    if not bins:
        raise NoCount('no test binary ran')
    return passed, not_run, failed


def main(argv):
    if len(argv) < 2 or argv[1] in ('-h', '--help') or (argv[1] == '--read' and len(argv) != 4):
        print(__doc__)
        return 2
    if argv[1] == '--read':
        crate, rc = argv[2], 0
        with open(argv[3], errors='replace') as f:
            lines = f.readlines()
    else:
        crate, args = argv[1], argv[2:]
        ours = args.index('--') if '--' in args else len(args)
        cmd = ['cargo', 'test', '--no-fail-fast', '-p', crate, *args[:ours], '--', '--show-output', *args[ours + 1:]]
        run = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors='replace')
        lines = []
        for line in run.stdout:
            lines.append(line)
            sys.stderr.write(line)
        rc = run.wait()
    try:
        passed, not_run, failed = count(crate, lines)
        if rc and not failed:
            raise NoCount(f'cargo test ended with {rc} and names no failed test')
    except NoCount as why:
        print(f'{crate}: NO COUNT: {why}')
        return 2
    for name in failed:
        print(f'FAILED {crate}::{name}')
    for (_, name), why in not_run.items():
        print(f'NOT RUN {crate}::{name}: {why}')
    print(f'{crate}: passed={passed} not_run={len(not_run)} failed={len(failed)}')
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
