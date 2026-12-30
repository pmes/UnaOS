#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
"""TEST-COUNT-NOT-RUN (LEDGER SR10581): the count of a crate's tests in which a test that did not run is not a passed one.

  test-count.py CRATE [cargo test arguments...]     runs `cargo test --no-fail-fast -p CRATE ...` and counts
  test-count.py --all LOGDIR [--skip NAME]...       every host crate of the tree, a line each and a total (`./arroyo host-tests`)
  test-count.py --read CRATE LOG STATUS             counts a log that is there (cargo's two streams in one file); STATUS is the exit
                                                    status cargo ended with, for a log cut between two binaries looks whole

Prints a line for each test that failed or did not run, then, last:

  CRATE: passed=<p> not_run=<n> failed=<f>

libtest calls a test passed that found at run time that it could not run. Such a test says so by a line of one form, printed when its
binary ends (unaos/libs/test_fetch.rs):  NOT RUN <crate>::<test>: <reason>  A crate that has not taken that file yet prints the word
SKIP or SKIPPED into output that libtest hides, so the tests are run with --show-output and such a test is counted here too. A test
that went without only a part of what it reads is `not_run`: it is no whole pass. libtest's own `ignored` tests are `not_run` as well,
and so are those a filter of the command left out, counted without their names.

A binary can fail after its result: it says there that all is well, and then it dies, or its last words are a failure, as those of
aether's loopback guard. No count is given then, however many tests failed by name beside it (SR10587).

--all takes the crates of the root workspace and those of HOST below, so a crate that is added is counted without a word here; a folder
with a #[test] in it that is neither among them nor in NOT_HOST is an error, not a silence. It keeps cargo's output of each crate in
LOGDIR, the names of the failed and the not run in LOGDIR/names.txt, and prints, last:

  host tests: passed=<p> not_run=<n> failed=<f> crates=<c>       [no_tests=<k> (names): crates with no test in them]
                                                                 [no_count=<k> (names), when some crate gave none]

It takes `--skip NAME` and no other argument: anything else is an error, so that a slip of the hand is never a smaller run that is
green. What is skipped is counted, as not run. Cargo's colour and quiet settings are set here, not taken from the person's.

Exit status: 0 nothing failed; 1 a test failed; 2 no count can be given (it did not build, a binary ended without its result or failed
after it, or a NOT RUN line has no test that it can be of), and then no count line is printed. It sets no knob: nothing is fetched by it.
"""
import json
import os
import re
import subprocess
import sys

BINARY = re.compile(r'^\s+(Running|Doc-tests) (.*)')
TEST = re.compile(r'^test (.+?)(?: - should panic)? \.\.\. (ok|FAILED|ignored)\b(.*)')
RESULT = re.compile(r'^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out')
NOT_RUN = re.compile(r'^NOT RUN ([\w-]+)::(.+?): (.*)')
OUTPUT = re.compile(r'^---- (.+) stdout ----$')
SKIP = re.compile(r'\bSKIP(PED)?\b|^skipped: ')
FAILED = re.compile(r'^error: (?:doc)?test failed, to rerun pass (.*)')  # cargo's, right after the binary, for any end but 0
ENDED = re.compile(r"^\s+process didn't exit successfully: .*\((.*)\)")  # cargo's, for any end but 0 and libtest's 101
SAID = re.compile(r'^LOOPBACK-GUARD: FAILED')


# The lines read here are cargo's plain ones: its own settings of these, from a config file or the environment, would hide them.
PLAIN = {'CARGO_TERM_COLOR': 'never', 'CARGO_TERM_QUIET': 'false', 'CARGO_TERM_VERBOSE': 'false'}


class NoCount(Exception):
    pass


class Binary:
    def __init__(self, name):
        self.name, self.passed, self.failed, self.not_run = name, set(), set(), {}
        self.result, self.output_of, self.listed, self.died = None, None, [], None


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
        if b.result and (FAILED.match(line) and not b.result[1] or ENDED.match(line) or SAID.match(line)):
            b.died = b.died or line.strip()
            continue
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
        elif b.result is None and re.match(r'    \S', line):  # after it, cargo's own list of targets has the same look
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
    died = [f'{b.name}: {b.died}' for b in bins if b.died]
    if died:
        named = sum(b.result[1] for b in bins if b.result)
        raise NoCount(f'failed after its result ({named} tests failed by name beside it): ' + '; '.join(died))
    for b in bins:
        if b.result is None:
            raise NoCount(f'{b.name} ended without its result')
        p, f, i, out = b.result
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
        not_run.update({(b.name, f'(filtered {k + 1})'): 'left out by the command' for k in range(out)})
    if not bins:
        raise NoCount('no test binary ran')
    return passed, not_run, failed


# Crates whose tests run on the host and that the root workspace does not hold: folder of the workspace -> packages.
HOST = {'unaos': ['unaos-builder', 'net', 'rast'], 'unaos/libs/media/temple_core': ['temple_core']}
# A crate whose tests, or the code under them, are behind a feature that is off by default.
FEATURES = {'gneiss_pal': 'av1,hevc,local-embed', 'http_core': 'host,h2', 'matrix-view': 'gtk', 'quartzite': 'gtk',
            'still_core': 'tiff', 'trackcolour_core': 'av1,h264'}
# Folders with a #[test] that no host run can reach, and why.
NOT_HOST = {'unaos/crates/kernel': 'no_std without exception, so its three tests (sched_spread.rs) have no runner: QUEUE, KERNEL-TESTS-NO-RUNNER'}


def crates(root):
    """[(package, folder of its workspace)] of every host crate, {those with no test target}; NoCount when a test is in none of them."""
    ask = subprocess.run(['cargo', 'metadata', '--no-deps', '--format-version', '1'], cwd=root, capture_output=True, text=True)
    if ask.returncode:
        raise NoCount('cargo metadata: ' + ask.stderr.strip())
    packages = json.loads(ask.stdout)['packages']
    found = sorted((p['name'], '.') for p in packages) + [(p, w) for w, ps in HOST.items() for p in ps]
    homes = {os.path.relpath(os.path.dirname(p['manifest_path']), root) for p in packages} | set(HOST) - {'unaos'} | set(NOT_HOST)
    homes |= {'unaos/' + d for d in ('builder', 'crates/net', 'crates/rast')}
    tests = subprocess.run(['git', 'grep', '-lE', r'^\s*#\[(tokio::)?test\b', '--', '*.rs', ':!docs'], cwd=root, capture_output=True, text=True).stdout.split()
    stray = [t for t in tests if not any(t.startswith(h + '/') for h in homes)]
    if stray:
        raise NoCount('tests in no crate that is run (HOST, NOT_HOST): ' + ', '.join(stray))
    bare = {p['name'] for p in packages if not any(t['test'] or t['doctest'] for t in p['targets'])}
    return found, bare


def run_all(logs, extra):
    if logs.startswith('-') or len(extra) % 2 or any(o != '--skip' or not n or n.startswith('-') for o, n in zip(extra[::2], extra[1::2])):
        print(f'host tests: not run: the arguments are [LOGDIR] [--skip NAME]..., not {" ".join([logs, *extra])}')
        return 2
    root = subprocess.run(['git', 'rev-parse', '--show-toplevel'], cwd=os.path.dirname(os.path.abspath(__file__)), capture_output=True, text=True, check=True).stdout.strip()
    logs = os.path.abspath(logs)
    tmp = os.path.join(logs, 'tmp')
    os.makedirs(tmp, exist_ok=True)
    env = {**os.environ, **PLAIN, 'TMPDIR': os.environ.get('TMPDIR') or tmp}
    env.setdefault('CARGO_PROFILE_DEV_OPT_LEVEL', '2')  # the CAD crates solve in their tests: unoptimised, one of them takes most of an hour; debug_assertions stay on
    env.setdefault('CARGO_PROFILE_DEV_DEBUG', '0')  # with debuginfo the test binaries of the tree are some 115 GB; a panic names its line without
    env.setdefault('CARGO_INCREMENTAL', '0')
    env['GIT_CEILING_DIRECTORIES'] = env['TMPDIR']  # a test's folder that is no repository must not be taken for this one
    try:
        todo, bare = crates(root)
    except NoCount as why:
        print(f'host tests: NO COUNT: {why}')
        return 2
    total, none, empty = [0, 0, 0], [], []
    with open(os.path.join(logs, 'names.txt'), 'w') as names:
        for crate, home in todo:
            cmd = ['cargo', 'test', '--no-fail-fast', '-p', crate, *(['--features', FEATURES[crate]] if crate in FEATURES else []), '--', '--show-output', *extra]
            log = os.path.join(logs, crate + '.log')
            with open(log, 'w') as out:
                rc = subprocess.run(cmd, cwd=os.path.join(root, home), env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT).returncode
            with open(log, errors='replace') as f:
                lines = f.readlines()
            try:
                if crate in bare and not rc:
                    passed, not_run, failed = 0, {}, []
                else:
                    passed, not_run, failed = count(crate, lines)
                if rc and not failed:
                    raise NoCount(f'cargo test ended with {rc} and names no failed test (it did not build, or a program died)')
            except NoCount as why:
                none.append(crate)
                print(f'{crate}: NO COUNT: {why}', flush=True)
                continue
            for name in failed:
                names.write(f'FAILED {crate}::{name}\n')
            for (_, name), why in not_run.items():
                names.write(f'NOT RUN {crate}::{name}: {why}\n')
            names.flush()
            print(f'{crate}: passed={passed} not_run={len(not_run)} failed={len(failed)}', flush=True)
            if not (passed or not_run or failed):
                empty.append(crate)
            for k, n in enumerate((passed, len(not_run), len(failed))):
                total[k] += n
    tail = f' no_tests={len(empty)} ({", ".join(empty)})' if empty else ''
    tail += f' no_count={len(none)} ({", ".join(none)})' if none else ''
    print(f'host tests: passed={total[0]} not_run={total[1]} failed={total[2]} crates={len(todo)}{tail}')
    return 2 if none else 1 if total[2] else 0


def main(argv):
    if len(argv) < 2 or argv[1] in ('-h', '--help') or (argv[1] == '--read' and len(argv) != 5):
        print(__doc__)
        return 2
    if argv[1] == '--all':
        return run_all(argv[2], argv[3:]) if len(argv) > 2 else main([])
    if argv[1] == '--read':
        crate, rc = argv[2], int(argv[4])
        with open(argv[3], errors='replace') as f:
            lines = f.readlines()
    else:
        crate, args = argv[1], argv[2:]
        ours = args.index('--') if '--' in args else len(args)
        if hides := [a for a in args if a in ('-q', '--quiet') or a.startswith('--color')]:
            print(f'{crate}: not run: {" ".join(hides)} hides the lines that are counted')
            return 2
        cmd = ['cargo', 'test', '--no-fail-fast', '-p', crate, *args[:ours], '--', '--show-output', *args[ours + 1:]]
        run = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors='replace', env={**os.environ, **PLAIN})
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
