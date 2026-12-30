#!/usr/bin/env python3
"""inventory.py [--tables | --features]: every external program each arroyo verb can start. Writes tools.tsv beside itself.

A call site is one command word in the source, found by shread.py (a lexer, not a grep), in a function the verb can
reach, or in a script or a Rust program it runs. `when` says what makes the site run. Standard library only.
"""
import ast, collections, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import shread  # noqa: E402

ROOT = os.path.abspath(os.path.join(HERE, '../../../../..'))
ARROYO = 'unaos/arroyo'
BUILTIN = set('''. : [ break cd command compgen continue declare echo eval exec exit export false getopts hash kill let local
printf pwd read readonly return set shift source test times trap true type ulimit umask unset wait mapfile shopt'''.split())
VERBS = {  # verb -> (functions its arm calls, the names bash sees as $1)
    'esp-x86': ['esp_x86'], 'check': ['check_both'], 'gates': ['gates'], 'host-tests': [], 'test': ['test_x86_64'],
    'esp-arm': ['esp_arm'], 'esp-jetson': ['esp_jetson'], 'kernel8': ['kernel8']}
WRAP = {'env', 'timeout', 'nohup', 'nice', 'sudo', 'xargs', 'exec', 'command'}
VARS = {'$NM': 'llvm-nm', '$ldrun': 'ldrun', '$_LNX_STRIP': 'strip', '$_LNX_CC': 'gcc', '$sudo': 'apt-get', '$OBJDUMP': 'llvm-objdump',
        '$hl': 'LLD.LNX or rust-lld'}
OURS = {'$bin', '$rec/rust2', './hello', './pm', '$1'}  # a Linux ELF the verb has just built, run on the host as its proof


def bare(w):
    return re.sub(r'["\']', '', w)


def script_of(words):
    """The repo path of a .sh or .py that this command names, or None."""
    for w in words[:3]:
        m = re.search(r'([\w-]+\.(?:sh|py))$', bare(w))
        if m:
            for d in ('unaos/scripts', 'tools', 'tools/deps-audit', 'unaos/libs/sys/ldso_core/fixtures/dyn'):
                if os.path.isfile(os.path.join(ROOT, d, m.group(1))):
                    return d + '/' + m.group(1)
    return None


def program(c, funcs):
    """(name, words from it on) of a simple command; name None when it starts no program."""
    ws = c.words
    while ws:
        w = bare(ws[0])
        if w in funcs:
            return None, ws
        if w in ('command', 'exec', 'env', 'timeout', 'sudo') or (w == 'builtin'):
            rest = ws[1:]
            if w == 'command' and rest and rest[0] in ('-v', '-V'):
                return None, ws
            if w in ('env', 'timeout', 'sudo'):
                return w, ws
            while rest and (rest[0].startswith('-') or re.match(r'\w+=', rest[0]) or re.search(r'>&', rest[0])):
                rest = rest[1:]
            ws = rest
            continue
        break
    if not ws:
        return None, ws
    w = bare(ws[0])
    if w in BUILTIN:
        return None, ws
    if w in VARS:
        return VARS[w], ws
    if w in OURS or re.match(r'\$sb/|\$\{WORKSPACE_DIR\}/target/TCC', w):
        return 'its own fixture', ws
    if w == './configure':
        return 'configure (sh)', ws
    if w.startswith('$@') or w.startswith('${') and w.endswith('[@]}'):
        return ('python3' if '_typist' in (c.func or '') else None), ws
    if w.startswith('build_user_$'):
        return None, ws
    if w == '$0':
        return 'arroyo', ws
    n = re.sub(r'.*/', '', w)
    if n.endswith(('.sh',)):
        return 'bash', ws
    return n, ws


class Src:
    def __init__(s, path):
        s.path = path
        r = shread.read(os.path.join(ROOT, path))
        s.cmds, s.funcs, s.feats = r.cmds, r.funcs, r.feats
        s.by = collections.defaultdict(list)
        for c in s.cmds:
            s.by[c.func].append(c)
        s.text = open(os.path.join(ROOT, path), encoding='utf-8', errors='replace').read().splitlines()

    def reach(s, roots):
        seen, st = set(), list(roots)
        while st:
            f = st.pop()
            if f in seen:
                continue
            seen.add(f)
            for c in s.by[f]:
                for w in c.words:
                    b = bare(w).split(' ')[0]
                    if b in s.funcs:
                        st.append(b)
                    if b.startswith('build_user_$'):
                        st += [g for g in s.funcs if re.match(r'build_user_(midden|una|lumen|aether|stria)_aarch64', g)]
        return seen


SRC = {}


def src(p):
    if p not in SRC:
        SRC[p] = Src(p)
    return SRC[p]


FIX = re.compile(r'^(build_selfbuild\w*|_selfbuild_fetch|_sb_\w+|_sb5_lld_ok|_lnx_\w+)$')
CARD = {'esp_x86_unafs_card', 'trust_card_gate', 'jobs_into_volume', 'autolock_fixture_stage', 'fw_stage_pinned', 'fw_stage_unafs'}


def when(verb, path, c, prog):
    f, g, ch = c.func or '', ' && '.join(c.guards), c.chain or ''
    if path == ARROYO:
        if FIX.match(f):
            return 'Linux-ABI fixture: skipped by name when a tool is missing'
        if f == 'kfont_deb_stage':
            return 'only when a Noto face is not on the host'
        if prog in ('apt-get', 'id') or f == 'sha512_of':
            return 'only when a Noto face is not on the host'
        if f in ('gates_selftest', '_gates_plant'):
            return 'gates --selftest only'
        if verb == 'esp-x86' and f in CARD:
            return 'UNAOS_AUTOLOCK_FIXTURE' if f.startswith('auto') else 'a UNAOS_*_FW_PATH is set' if f.startswith('fw_') \
                else 'UNAOS_UNAFS=1 (the flight line sets it): the card image'
        if f == 'autolock_fixture_stage':
            return 'UNAOS_AUTOLOCK_FIXTURE'
        if f in ('sha256_of', 'sha512_of') or c.line == 116:
            if c.line == 116:
                return 'the tree is dirty' + (', shasum if sha256sum is missing' if prog == 'shasum' else '')
            return 'every run (shasum first, else sha256sum)'
        if f in ('_fsize', 'k8_lock_acquire') and prog == 'stat' and '||' in ch:
            return 'BSD form, if the GNU form fails'
        if f == '_ncpu':
            return 'Linux-ABI fixture: skipped by name when a tool is missing'
        if f == 'pack_source_along':
            return 'unless UNAOS_NOSRC, and only in a git checkout'
        for m in re.finditer(r'\$\{?(UNAOS_\w+)', g):
            k, one = m.group(1), next(x for x in c.guards if m.group(1) in x)
            if ':-1}' in one or '-z "${' + k in one or one.startswith('else of'):
                if 'else of' in one and '-z' not in one and ':-1}' not in one:
                    return 'unless ' + k
                return 'unless %s is %s' % (k, '0' if ':-1}' in one else 'set')
            return k + ' set'
        m = re.search(r'",(\w+),"', g)
        if m:
            return 'feature ' + m.group(1)
        if f.startswith('build_user_') and f.endswith('_aarch64') and verb in ('esp-jetson', 'kernel8') and re.search('holocron|xwin|lumen|midden|una|aether|stria', f):
            return 'an app feature (lumen, midden, una, aether, stria)'
        if f == 'kernel8' and prog == 'curl':
            return 'only when the Pi firmware is not cached'
    if prog in ('hdiutil', 'diskutil', 'ditto', 'dot_clean', 'sysctl') or (re.search(r'= "?Darwin', g + ch) and 'else of' not in g):
        return 'macOS host only'
    return 'every run'


PURPOSE = [  # (program, pattern in the command, what it is used for)
    ('awk', r'/host/\{print', "the host triple out of `rustc -vV`"), ('awk', r'^awk [\'"]?\{print \$1\}', 'first field of a digest or listing line'),
    ('awk', r'AWAIT|SETTLED', 'one key=value out of the waiter\'s line'), ('awk', r'BEGIN\{printf', 'floating-point seconds'),
    ('awk', r'\[features', 'the feature names of a Cargo.toml'), ('awk', r'index\(\$0', 'count or print lines that hold a token'),
    ('awk', r'-F.?=', 'a key out of rust-toolchain.toml'), ('awk', r'\$1==r|\$1==f', 'one row of a pins or registry table'),
    ('awk', r"-F'\|'", 'fields of a |-separated table'),
    ('tr', r'-d', 'drop blanks and newlines from od or wc output'), ('tr', r'\[:upper', 'lower case'), ('tr', r"','", 'commas to lines'),
    ('tr', r'000', 'a file of one repeated byte'), ('tr', r'', 'map characters'),
    ('od', r'-j ?1[68]', 'the ELF e_type or e_machine field'), ('od', r'', 'first bytes as hex, to compare with the ELF magic or an opcode'),
    ('head', r'-c 4', 'first four bytes of an image'), ('head', r'/dev/zero', 'a file of zeros'), ('head', r'', 'first lines or bytes'),
    ('wc', r'-c', 'the size of a file'), ('wc', r'-l', 'count lines or hits'), ('cut', r'', 'one field, or the first characters of a digest'),
    ('grep', r'-o -F|-aoF', 'count a byte string in a built image'), ('grep', r'-q', 'does a line match'), ('grep', r'', 'select lines'),
    ('sed', r'-i', 'edit a file in place'), ('sed', r'-n', 'print the matching part of lines'), ('sed', r'', 's/// on a stream'),
    ('mkdir', r'', 'make a directory'), ('rm', r'', 'remove an old product'), ('cp', r'', 'stage a product'), ('mv', r'', 'publish by rename'),
    ('cat', r'', 'print or pass on a file'), ('sort', r'', 'order lines, drop repeats'), ('date', r'', 'the clock'),
    ('rustc', r'--print sysroot', 'the sysroot path, to find llvm-tools'), ('rustc', r'-vV|-V', 'version or host triple'), ('rustc', r'', 'compile'),
    ('llvm-objcopy', r'-O binary', 'flat binary of .text or the image'), ('llvm-objcopy', r'', 'strip symbols'),
    ('llvm-nm', r'sysv', 'global code symbols that sit in .rodata'), ('llvm-nm', r'', 'the demangled symbol table for the profiler'),
    ('git', r'rev-parse', 'the commit, the branch or the top folder'), ('git', r'archive', 'the source tar that rides the media'),
    ('git', r'describe', 'describe line of SRC.SHA'), ('git', r'diff', 'is the tree dirty, and the digest of the difference'),
    ('git', r'fetch|init|checkout', 'fetch a pinned upstream'), ('git', r'ls-files|grep|status', 'the list of tracked files'), ('git', r'', 'history'),
    ('cargo', r'unafs|UNAFS_CLI|"\$m"', 'run tools/unafs: format or fill the UnaFS image'), ('cargo', r'una-card', 'run tools/una-card: lay the card image'),
    ('cargo', r'mica', 'run mica: the jobs table onto the volume'), ('cargo', r'una-res', 'run una-res: stamp the app resources'),
    ('cargo', r'cargo test', 'host tests'), ('cargo', r'cargo check', 'type-check'), ('cargo', r'ldrun', 'build the host loader runner'),
    ('cargo', r'cargo run', 'build and run a host program'), ('cargo', r'', 'build a crate'),
    ('gzip', r'', 'compress the source tar'), ('stat', r'', 'size or age of a file'), ('du', r'', 'size of a tree'), ('basename', r'', 'file name of a path'),
    ('dirname', r'', 'folder of a path'), ('find', r'', 'find files by name'), ('dd', r'', 'write bytes at an offset'), ('sha256sum', r'', 'digest'),
    ('shasum', r'', 'digest'), ('sha512sum', r'', 'digest'), ('curl', r'', 'fetch a pinned file'), ('mkfs.fat', r'', 'format FAT32'),
    ('mkfs.vfat', r'', 'format FAT32'), ('mcopy', r'', 'copy files into a FAT image'), ('sleep', r'', 'wait'), ('mktemp', r'', 'a scratch folder'),
    ('tar', r'', 'unpack or pack an archive'), ('python3', r'', 'run a Python program'), ('bash', r'-n', 'parse check of a script'),
    ('bash', r'', 'run a script'), ('gcc', r'', 'build a freestanding C fixture'), ('make', r'', 'build an upstream C program'), ('strip', r'', 'strip a Linux ELF'),
    ('readelf', r'', 'is the ELF static'), ('id', r'', 'am I root'), ('uname', r'', 'Linux or macOS'), ('qemu', r'', 'boot the image')]


def use(prog, text):
    for p, pat, u in PURPOSE:
        if p == prog and re.search(pat, text):
            return u
    return 'boot the image' if prog.startswith('qemu') else 'see the line'


MARK = {}


def mark(verb, prog, w, path):
    """a stage | b replace | c not needed on the machine. See tools.md for the reasons."""
    if verb in ('gates', 'host-tests', 'test'):
        return 'c' if verb != 'host-tests' or prog not in ('cargo', 'rustc', 'cc (linker)') else 'a'
    if w.startswith(('Linux-ABI fixture', 'macOS', 'BSD form', 'gates --selftest')) or prog.startswith('qemu') or prog in ('apt-get', 'dpkg-deb', 'ar', 'curl', 'id', 'sudo'):
        return 'c'
    if w.startswith('only when a Noto'):
        return 'c'
    if prog in ('cargo', 'rustc', 'cc (linker)', 'rust-lld', 'llvm-objdump'):
        return 'a'
    if verb == 'check':
        return 'c' if path != ARROYO else ('b' if w == 'every run' else 'c')
    return 'b'


def py_rows(path):
    """Programs a Python file starts through subprocess with a literal first word."""
    t = open(os.path.join(ROOT, path), encoding='utf-8').read()
    return [(m.group(2), t[:m.start()].count('\n') + 1, re.sub(r'\s+', ' ', t[m.start():m.start() + 110]))
            for m in re.finditer(r'subprocess\.(run|Popen|check_output)\(\s*\[\s*[\'"]([\w.-]+)[\'"]', t)]


RUST = {'unaos/builder/src/main.rs': {'curl': ('every run, for a test sample not in target/testf-cache', ('esp-x86', 'test')),
                                      'cargo': ('every run', ('esp-x86', 'test')),
                                      'sudo': ('UNAOS_NET=vmnet set', ('test',)), 'qemu-system-x86_64': ('every run', ('test',)),
                                      'python3': ('every run', ('test',)), 'bash': ('every run', ('test',))},
        'tools/una-card/src/main.rs': {'mkfs.vfat': ('UNAOS_UNAFS=1 (the flight line sets it): the card image', ('esp-x86',)),
                                       'mcopy': ('UNAOS_UNAFS=1 (the flight line sets it): the card image', ('esp-x86',))}}


def rust_rows(verb):
    for p, progs in RUST.items():
        t = open(os.path.join(ROOT, p), encoding='utf-8').read().split('\n')
        for n, ln in enumerate(t, 1):
            for m in re.finditer(r'Command::new\("([^"]+)"\)', ln):
                w, vs = progs[m.group(1)]
                if verb in vs:
                    yield m.group(1), p, n, ln.strip(), w


def test_rows():
    """host-tests: the programs the Rust tests start (literal names, and the consts they are spelled by)."""
    import subprocess
    files = subprocess.run(['git', '-C', ROOT, 'grep', '-lE', r'Command::new', '--', '*.rs', ':!unaos/crates', ':!docs', ':!unaos/builder'],
                           capture_output=True, text=True).stdout.split()
    for p in files:
        t = open(os.path.join(ROOT, p), encoding='utf-8').read()
        const = dict(re.findall(r'const (\w+): &str = "([^"]*)"', t))
        const.update((k, 'tree binary ' + v) for k, v in re.findall(r'const (\w+): &str = env!\("CARGO_BIN_EXE_([\w-]+)"', t))
        for m in re.finditer(r'Command::new\(\s*("([^"]+)"|env!\("CARGO_BIN_EXE_([\w-]+)"\)|(\w[\w:.()?&]*)|&?([\w.]+))', t):
            n = m.group(2) or (m.group(3) and 'tree binary ' + m.group(3)) or const.get(re.sub(r'\W.*', '', m.group(4) or ''), None)
            if m.group(4) and m.group(4)[0].isdigit():
                continue
            if m.group(4) and 'current_exe' in m.group(4):
                n = 'the test binary itself'
            ln = t[:m.start()].count('\n') + 1
            if '//' in t.split('\n')[ln - 1].split('Command::new')[0]:
                continue
            yield 'a program of the tree' if n and n.startswith(('tree binary', 'the test binary')) else os.path.basename(n) if n and '/' in n else (n or '(named by a variable)'), p, ln, t.split('\n')[ln - 1].strip()


def gate_set():
    t = open(os.path.join(ROOT, ARROYO)).read()
    return [x.split(':', 1)[1] for x in re.search(r'^GATES_SET="([^"]*)"', t, re.M).group(1).split()]


FROM_RUST = {'test': ['unaos/scripts/make-fat-img.sh', 'unaos/scripts/qemu_await.py']}  # started by the builder


def walk(verb):
    """Rows (program, file, line, command, when) of a verb, each site once."""
    a, rows, seen, todo = src(ARROYO), [], {}, [(x, 'every run') for x in FROM_RUST.get(verb, [])]

    def take(path, cmds, funcs, inherit='every run'):
        for c in cmds:
            p, ws = program(c, funcs)
            if not p:
                continue
            txt = ' '.join(' '.join(c.assigns + ws).split())
            why = when(verb, path, c, p)
            why = inherit if why == 'every run' else why
            rows.append((p, path, c.line, txt, why))
            s = script_of(ws) if p in ('bash', 'sh', 'python3') else None
            if s:
                todo.append((s, why))
            if p == 'python3' and c.heredoc:
                for q, n, x in [(m.group(1), c.heredoc[1][:m.start()].count('\n'), m.group(0)) for m in
                                re.finditer(r'subprocess\.run\(\["([\w-]+)"[^)]*', c.heredoc[1])]:
                    rows.append((q, path, c.heredoc[0] + n, x, when(verb, path, c, q)))
            if p == 'find' and '-exec' in ws:
                rows.append((ws[ws.index('-exec') + 1], path, c.line, 'find -exec ' + ' '.join(ws[ws.index('-exec') + 1:]), 'every run'))
            if p == 'xargs':
                q = [x for x in ws[1:] if not x.startswith('-')]
                rows.append((q[0], path, c.line, txt, 'every run'))

    last = max(c.line for c in a.cmds if not c.func and 'esac' not in c.words)
    entry = next(n for n, t in enumerate(a.text, 1) if t.startswith('# --- Entry Point'))
    take(ARROYO, [c for c in a.by[''] if c.line < entry], a.funcs)
    fs = a.reach(VERBS[verb])
    take(ARROYO, [c for f in fs for c in a.by[f]], a.funcs)
    if verb == 'host-tests':
        take(ARROYO, [c for c in a.by[''] if c.line > entry and 'test-count.py' in ' '.join(c.words)], a.funcs)
    if 'gates' in fs or '_gates_one' in fs:
        todo += [(g, 'every run') for g in gate_set()]
    rows[:] = [r for r in rows if not (r[0] in ('bash', 'python3') and '$R/$p' in r[3])] + \
        [('python3' if g.endswith('.py') else 'bash', ARROYO, next(c.line for c in a.by['_gates_one'] if c.words[:1] == ['python3' if g.endswith('.py') else 'bash']), 'gate ' + g, 'every run') for g in (gate_set() if '_gates_one' in fs else [])]
    while todo:
        s, why = todo.pop()
        if s in seen and (why != 'every run' or seen[s] == why):
            continue
        if s in seen:
            rows[:] = [x for x in rows if x[1] != s]
        seen[s] = why
        if s.endswith('.py'):
            for q, n, x in py_rows(s):
                rows.append((q, s, n, x, why))
        else:
            r = src(s)
            take(s, r.cmds, r.funcs, why)
    rows += list(rust_rows(verb))
    if verb == 'host-tests':
        rows += [(p, f, n, x, 'the test runs' if '/tests/' in f or 'test' in f else 'program code: runs if a test reaches it') for p, f, n, x in test_rows()]
    imp = {'esp-x86': 1, 'check': 1, 'test': 1, 'esp-arm': 1, 'esp-jetson': 1, 'kernel8': 1, 'host-tests': 1}
    if verb in imp:
        spec = 'unaos/x86_64-unaos.json' if verb in ('esp-x86', 'check', 'test') else 'unaos/aarch64-unaos.json'
        if verb != 'host-tests':
            n = next(i for i, t in enumerate(open(os.path.join(ROOT, spec)), 1) if '"linker"' in t)
            rows.append(('rust-lld', spec, n, 'started by rustc for every no_std link', 'every run'))
        rows.append(('cc (linker)', 'rust-toolchain.toml', 1, 'started by rustc to link build scripts, proc-macros and host programs', 'every run'))
        rows.append(('rustc', 'rust-toolchain.toml', 1, 'started by cargo for every crate, and by the build.rs of proc-macro2, quote, serde and others', 'every run'))
    if verb != 'gates':
        pass
    rows.append(('bash', ARROYO, 1, '#!/bin/bash', 'every run'))
    return sorted(set(rows), key=lambda r: (r[1] != ARROYO, r[1], r[2], r[0])), fs, seen


def main():
    out, stat = [], {}
    for v in VERBS:
        rows, fs, scripts = walk(v)
        stat[v] = (rows, fs, scripts)
        for p, f, n, x, w in rows:
            out.append('\t'.join([v, p, f, str(n), use(p, x) if p != 'bash' or x != '#!/bin/bash' else 'runs arroyo', mark(v, p, w, f), w, ' '.join(x.split())[:140]]))
    with open(os.path.join(HERE, 'tools.tsv'), 'w', encoding='utf-8', errors='replace') as o:
        o.write('verb\tprogram\tfile\tline\tuse\tmark\twhen\tcommand\n' + '\n'.join(out) + '\n')
    a = src(ARROYO)
    for v, (rows, fs, sc) in stat.items():
        lines = sum(b - s + 1 for f in fs for s, b in a.funcs.get(f, []))
        print('%-10s sites=%d programs=%d functions=%d (%d lines) scripts=%d' % (v, len(rows), len({r[0] for r in rows}), len(fs), lines, len(sc)))
    return stat


if __name__ == '__main__':
    main()
