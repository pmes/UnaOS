#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# kernelwall-check — GATE-KERNELWALL (LEDGER SR10264; R142: "only kernel stuff goes in the kernel" / "build should go
# red if anything even remotely similar happens with the kernel"). Design of record:
# docs/dev/evidence/wave36-local/kernelwall/DESIGN.md (Round 4). How to merge through it: README.md beside it.
#
# WHY. From 4af3f1dca (NLE6, 2026-10-27) a timeline editor was built inside the kernel's Player (video/vplay.rs,
# timeline_core linked into ring 0) beside the ring-3 Stria, and no gate saw it. This gate holds the kernel crate's
# dependencies, its dependency closure, its files, its build lines and its build environment to ONE registry
# (scripts/kernelwall.registry) and the debt inventory of 2026-12-14 (scripts/kernelwall.seed, frozen: its sha256 is
# SEED_SHA256 below). Every entry is KERNEL (with its reason) or APP-DEBT (with its ring-3 owner and a ruling).
#
# WALLS (each finding prints `RED <what> <name>`):
#   DEPS      every direct dependency of unaos-kernel (all tables, both arches, optional ones included: the closure is
#             `cargo metadata --offline --all-features`, i.e. every kernel knob; the shared cores are outside the
#             workspace, so their own optional features are on only when asked for) has a `dep` row with the same
#             package name and source (crates.io or an in-repo path; any other source, a rename, has no row form);
#             a direct dependency not in the seed needs `ruled:R<n>` (not R142) whatever its class.
#   CLOSURE   every package of the closure has a `dep` or `via` row; its resolved feature list is its row's
#             `features=`; an edge from a KERNEL package to an APP-DEBT package needs an `edge` row with a ruling;
#             a build script in any path package needs `build=yes`; a KERNEL path crate carries `lines=` (tripwire).
#   FILES     every file under crates/kernel/src has a `file` row. KERNEL rows: `lines=`, RED past
#             lines + max(200, min(lines/4, 300)). APP-DEBT rows: `ceiling=` (seed-capped, ratchet: growth RED, a shrink
#             RED until the ceiling is lowered to the printed number). STRIA (the media player and editor) is HARD:
#             no raise row possible. Other owners: growth is RED unless a `raise` row names the file, the new ceiling,
#             a LEDGER id that resolves and what was fixed; raises print under DEBT GREW. `group` and `total` rows.
#   SYMBOLS   a KERNEL file naming an APP-DEBT crate (`c::`, `use c`, `extern crate c`, its `as` aliases) needs a
#             `cross` row with its count (ratchet); a KERNEL path crate naming one is RED with no row form.
#   INCLUDES  `include!`/`include_str!`/`include_bytes!`/`#[path]`/`#[cfg_attr(.., path = ..)]` in code, resolved against
#             the including file: code (`include!`, `#[path]`) from outside the crate is RED unless the seed holds it
#             (two at 2026-12-14: sbc_core's SBC encoder in drivers/bt/avdtp.rs, the bootloader's kelfsha.rs in
#             install/abimage.rs) and its `lines=` ratchet holds; data from outside, or a non-literal data include,
#             needs an `include` row; the one non-literal `include!` allowed is a build=yes crate's OUT_DIR file.
#   MANIFEST  no build.rs / `build =` / `[lib]`/`[[bin]]` path in the kernel; no [patch]/[replace] in unaos/Cargo.toml
#             or the kernel manifest; the three .cargo/config.toml pinned by sha256; every unaos/*.json target spec's
#             link keys pinned.
#   BUILD     the kernel build sites (arroyo's `cd "$WORKSPACE_DIR/crates/kernel"` blocks, `_cfg_slot_worker`, any cargo
#             line naming crates/kernel or unaos-kernel in arroyo or scripts/*.sh, the builder's current_dir chain)
#             are counted (`buildsites`); every flag token on them is a `buildflag` row (--extern, -L, -l, a wrapper,
#             RUSTC, a linker, any link-arg but the Pi linker script: no row form); NIGHTLY_FLAGS and
#             KERNEL_FP_RUSTFLAGS are `buildvar` rows; every export / standalone assignment of a cargo or rustc
#             variable in arroyo, the builder and scripts/*.sh is a `buildenv` row.
# NAMED OPEN (not seen by this gate): code swapped inside an APP-DEBT file at an equal line count; growth of an
# APP-DEBT path crate (shared with ring 3) reached through an existing APP-DEBT file; a new KERNEL file holding app
# code that names no APP-DEBT crate (its row's reason is a visible diff, not judged); calls and re-exports through
# APP-DEBT kernel modules (`crate::video::vplay::…`; a call walk is owed); a second version of a registered crates.io
# crate (rows key on name and source); `#[path]` inside an inline `mod {}` (resolved as file-relative); ~/.cargo and
# the developer's own shell environment; crates/bootloader, builder and dev-dependencies (ring 0 is the kernel crate).
#
# STRICT: UNAOS_KERNELWALL_STRICT=1 turns every APP-DEBT row present and every raise row RED.
# CONTROLS (exit 2, NO VERDICT, never green): cargo metadata fails offline or takes > 60 s; the closure lacks
# unaos-kernel or holds < 40 packages; the kernel scan holds < 200 files or no main.rs; RULINGS.md, the registry or
# the seed do not parse; the self-test (an on-disk fixture tree read by the same functions, one green control and one
# mutation per go-red) fails. The self-test runs first on every run.
#
#   unaos/scripts/kernelwall-check.py [<repo root>]     exit 0 green (debt printed) · 1 RED · 2 NO VERDICT
#   unaos/scripts/kernelwall-check.py --selftest       the fixture alone
#   unaos/scripts/kernelwall-check.py --emit <repo>    print the measured model as JSON
import hashlib, json, os, re, shutil, subprocess, sys, tempfile

SEED_SHA256 = 'ff0dc8cae86b877518d5b381bf5c6c6b9b1560e5495d55f316b237cc15f8f94d'
HARD_OWNERS = {'STRIA'}                     # R142 seat ruling 2026-12-14: the media player and editor may only shrink
SEED_RULING = 'R142'
CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index'
PI_LINK = 'RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/kernel/pi-baremetal.ld"'
ENVNAMES = r'(?:RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_\w+|CARGO_TARGET_\w+|RUSTC|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|RUSTDOCFLAGS|RUSTUP_TOOLCHAIN)'
LINK_KEYS = ('linker', 'linker-flavor', 'pre-link-args', 'post-link-args', 'late-link-args', 'late-link-args-dynamic',
             'late-link-args-static', 'pre-link-objects', 'post-link-objects', 'pre-link-objects-fallback',
             'post-link-objects-fallback', 'link-script', 'link-self-contained')
CARGO_CONFIGS = ('unaos/crates/kernel/.cargo/config.toml', 'unaos/.cargo/config.toml', '.cargo/config.toml')
KSRC = 'unaos/crates/kernel/src'


class NoVerdict(Exception):
    pass


# ── lexer: comments blanked (newlines kept); a second view with string bodies blanked too ────────────────────────
TOK = re.compile(r'//[^\n]*|/\*|(?<![\w])b?r(#*)"|(?<![\w])b?"|\'(?:\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[^\\\'\n])\'')
BLK = re.compile(r'/\*|\*/')
STREND = re.compile(r'\\.|"', re.S)


def _blank(s):
    return re.sub(r'[^\n]', ' ', s)


def lex2(text):
    """(code with strings, code only): comments blanked in both, string bodies also blanked in the second."""
    a, b, pos, n = [], [], 0, len(text)
    while True:
        m = TOK.search(text, pos)
        if not m:
            a.append(text[pos:]); b.append(text[pos:]); break
        a.append(text[pos:m.start()]); b.append(text[pos:m.start()])
        t = m.group(0)
        if t.startswith('//'):
            a.append(_blank(t)); b.append(_blank(t)); pos = m.end(); continue
        if t == '/*':
            d, i = 1, m.end()
            while d and i < n:
                k = BLK.search(text, i)
                if not k:
                    i = n; break
                d += 1 if k.group(0) == '/*' else -1
                i = k.end()
            a.append(_blank(text[m.start():i])); b.append(_blank(text[m.start():i])); pos = i; continue
        if t.startswith("'"):
            a.append(t); b.append("' '"[:len(t)] if len(t) == 3 else ' ' * len(t)); pos = m.end(); continue
        if m.group(1) is not None:                    # raw string r#"…"#
            end = '"' + m.group(1)
            j = text.find(end, m.end())
            j = n if j < 0 else j + len(end)
        else:                                          # "…" / b"…"
            i = m.end()
            while True:
                k = STREND.search(text, i)
                if not k:
                    j = n; break
                if k.group(0) == '"':
                    j = k.end(); break
                i = k.end()
        s = text[m.start():j]
        a.append(s)
        q = s.index('"')
        b.append(s[:q + 1] + _blank(s[q + 1:-1]) + s[-1:] if len(s) > q + 1 else s)
        pos = j
    return ''.join(a), ''.join(b)


def nlines(path):
    with open(path, 'rb') as f:
        return f.read().count(b'\n')


def sha256_file(path):
    if not os.path.isfile(path):
        return 'absent'
    with open(path, 'rb') as f:
        return hashlib.sha256(f.read()).hexdigest()


# ── registry and seed ──────────────────────────────────────────────────────────────────────────────────────────
def parse_rows(text, what):
    rows = []
    for no, raw in enumerate(text.split('\n'), 1):
        line = raw.strip()
        if not line or line.startswith('#'):
            continue
        reason = ''
        if ' -- ' in line:
            line, reason = line.split(' -- ', 1)
            reason = reason.strip()
        arg = None
        if ' :: ' in line:
            line, arg = line.split(' :: ', 1)
            arg = ' '.join(arg.split())
        toks = line.split()
        kw, pos, ruled = {}, [], None
        for t in toks[1:]:
            if t.startswith('ruled:'):
                ruled = t[6:]
            elif '=' in t and re.match(r'^[a-z][a-z0-9-]*=', t):
                k, v = t.split('=', 1); kw[k] = v
            else:
                pos.append(t)
        rows.append({'kind': toks[0], 'pos': pos, 'kw': kw, 'ruled': ruled, 'reason': reason, 'arg': arg,
                     'line': no, 'raw': raw.strip()})
    kinds = {'dep', 'via', 'edge', 'file', 'cross', 'include', 'raise', 'group', 'total', 'buildsites', 'buildflag',
             'buildvar', 'buildenv', 'cargoconfig', 'targetspec', 'direct', 'appdep', 'appfile', 'pkgfeat', 'codeinc'}
    for r in rows:
        if r['kind'] not in kinds:
            raise NoVerdict('%s line %d: unknown row kind %r' % (what, r['line'], r['kind']))
    return rows


def known_rulings(repo):
    p = os.path.join(repo, 'docs/dev/RULINGS.md')
    if not os.path.isfile(p):
        raise NoVerdict('docs/dev/RULINGS.md is missing')
    live = {}
    for line in open(p, encoding='utf-8', errors='replace'):
        m = re.match(r'^\| (R\d+)(?: \([^)]*\))? \|', line)
        if m:
            dead = re.search(r'\|\s*(retracted|superseded)\s*\|', line) is not None
            live[m.group(1)] = live.get(m.group(1), False) or not dead
    if len(live) < 10:
        raise NoVerdict('RULINGS.md yields %d ruling rows' % len(live))
    return live


def known_ledger_ids(repo):
    ids = set()
    paths = [os.path.join(repo, 'docs/dev/LEDGER.md')]
    osd = os.path.join(repo, 'docs/dev/OS')
    if os.path.isdir(osd):
        paths += [os.path.join(osd, f) for f in sorted(os.listdir(osd)) if f.endswith('-ledger.md')]
    for p in paths:
        if os.path.isfile(p):
            ids |= set(re.findall(r'^\| ([A-Z]+\d+) \|', open(p, encoding='utf-8', errors='replace').read(), re.M))
    return ids


# ── measuring the tree ─────────────────────────────────────────────────────────────────────────────────────────
def run_metadata(repo):
    try:
        p = subprocess.run(['cargo', 'metadata', '--format-version', '1', '--offline', '--all-features'],
                           cwd=os.path.join(repo, 'unaos'), capture_output=True, text=True, timeout=60)
    except FileNotFoundError:
        raise NoVerdict('cargo is not on PATH')
    except subprocess.TimeoutExpired:
        raise NoVerdict('cargo metadata --offline took more than 60 s')
    if p.returncode != 0:
        raise NoVerdict('cargo metadata --offline failed rc=%d: %s' % (p.returncode, p.stderr.strip()[-300:]))
    return json.loads(p.stdout)


def src_key(pkg, repo):
    s = pkg.get('source')
    if s is None:
        return 'path:' + os.path.relpath(os.path.dirname(pkg['manifest_path']), repo)
    if s == CRATES_IO:
        return 'crates.io'
    return 'other:' + s


def closure(meta, repo, min_pkgs):
    pk = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in (meta.get('resolve') or {}).get('nodes', [])}
    kid = [i for i, p in pk.items() if p['name'] == 'unaos-kernel']
    if len(kid) != 1 or kid[0] not in nodes:
        raise NoVerdict('the metadata holds no unaos-kernel package')
    kid = kid[0]
    key = lambda i: (pk[i]['name'], src_key(pk[i], repo))
    seen, stack, edges = {kid}, [kid], set()
    pkgs = {}
    while stack:
        i = stack.pop()
        for d in nodes[i]['deps']:
            if all(k.get('kind') == 'dev' for k in d.get('dep_kinds', [{}])):
                continue
            c = d['pkg']
            if i != kid:
                edges.add((key(i), key(c)))
            if c not in seen:
                seen.add(c); stack.append(c)
    for i in seen - {kid}:
        k = key(i)
        e = pkgs.setdefault(k, {'name': k[0], 'source': k[1], 'features': set(), 'build': False,
                                'dir': os.path.dirname(pk[i]['manifest_path']), 'ids': []})
        e['features'] |= set(nodes[i].get('features', []))
        e['build'] |= any('custom-build' in t.get('kind', []) for t in pk[i].get('targets', []))
        e['ids'].append(i)
    if len(seen) - 1 < min_pkgs:
        raise NoVerdict('the closure holds %d packages (< %d)' % (len(seen) - 1, min_pkgs))
    direct = {key(d['pkg']) for d in nodes[kid]['deps']
              if not all(k.get('kind') == 'dev' for k in d.get('dep_kinds', [{}]))}
    renames = sorted('%s (package %s)' % (d['rename'], d['name']) for d in pk[kid]['dependencies']
                     if d.get('rename') and d.get('kind') != 'dev')
    return {'pkgs': pkgs, 'edges': edges, 'direct': direct, 'renames': renames}


def walk_files(root):
    out = []
    for d, ds, fs in os.walk(root):
        ds[:] = sorted(x for x in ds if x not in ('target', '.git'))
        for f in sorted(fs):
            out.append(os.path.relpath(os.path.join(d, f), root))
    return out


INC = re.compile(r'\b(include|include_str|include_bytes)\s*!\s*\(')
PATHATTR = re.compile(r'#\s*\[\s*path\s*=\s*"([^"]*)"\s*\]')
CFGPATH = re.compile(r'#\s*\[\s*cfg_attr\s*\(((?:[^\[\]]|\[[^\]]*\])*?)\bpath\s*=\s*"([^"]*)"')
LIT = re.compile(r'^\s*"((?:\\.|[^"\\])*)"\s*,?\s*$')


def paren_arg(text, start):
    d, i = 1, start
    while i < len(text) and d:
        c = text[i]
        if c == '(':
            d += 1
        elif c == ')':
            d -= 1
        elif c == '"':
            k = text.find('"', i + 1)
            while k > 0 and text[k - 1] == '\\':
                k = text.find('"', k + 1)
            i = k if k > 0 else len(text)
        i += 1
    return text[start:i - 1]


def scan_includes(rel, withstr, codeonly):
    """[(macro, arg as written, literal target or None)] for every include macro and path attribute in CODE (a match
    whose first character is inside a string literal, e.g. code a build script writes, is not one)."""
    out = []
    incode = lambda i: codeonly[i] == withstr[i]
    for m in INC.finditer(withstr):
        if incode(m.start()):
            arg = ' '.join(paren_arg(withstr, m.end()).split())
            lm = LIT.match(arg)
            out.append((m.group(1), arg, lm.group(1) if lm else None))
    for m in PATHATTR.finditer(withstr):
        if incode(m.start()):
            out.append(('path', '"%s"' % m.group(1), m.group(1)))
    for m in CFGPATH.finditer(withstr):
        if incode(m.start()):
            out.append(('path', '"%s"' % m.group(2), m.group(2)))
    return out


def symbol_counts(codeonly, crates):
    out = {}
    for c in crates:
        if c not in codeonly:
            continue
        pat = r'(?<![\w:])(?:::\s*)?' + c + r'\s*::|\buse\s+(?:::\s*)?' + c + r'\b|\bextern\s+crate\s+' + c + r'\b'
        n = len(re.findall(pat, codeonly))
        for a in re.findall(r'\b(?:use\s+(?:::\s*)?|extern\s+crate\s+)' + c + r'\s+as\s+(\w+)', codeonly):
            if a != '_':
                n += len(re.findall(r'(?<![\w:])' + a + r'\s*::', codeonly))
        if n:
            out[c] = n
    return out


def read_text(path):
    with open(path, encoding='utf-8', errors='replace') as f:
        return f.read()


def shell_code_lines(text):
    """(lineno, code) for the non-comment lines of a shell script, trailing ` # …` comments cut outside quotes."""
    out = []
    for no, line in enumerate(text.split('\n'), 1):
        s = line.strip()
        if not s or s.startswith('#'):
            continue
        q, cut = 0, len(line)
        for i, ch in enumerate(line):
            if ch == '"':
                q ^= 1
            elif ch == '#' and not q and i > 0 and line[i - 1] in ' \t':
                cut = i; break
        out.append((no, line[:cut]))
    return out


FLAGRE = [re.compile(r'\b' + ENVNAMES + r'=("[^"]*"|\'[^\']*\'|[^\s;]+)'),
          re.compile(r'(?<!\S)--target(?:\s+|=)("[^"]*"|[^\s;\\]+)'),
          re.compile(r'(?<!\S)--config(?:\s+|=)("[^"]*"|\'[^\']*\'|[^\s;\\]+)'),
          re.compile(r'(?<!\S)-Z\s*([^\s;\\"]+)'),
          re.compile(r'(?<!\S)--manifest-path(?:\s+|=)("[^"]*"|[^\s;\\]+)'),
          re.compile(r'(?<!\S)--extern\b[^\n;\\]*'),
          re.compile(r'(?<!\S)-L\S*'),
          re.compile(r'(?<!\S)-l\S*')]


def flag_tokens(code):
    toks = set()
    for r in FLAGRE:
        for m in r.finditer(code):
            toks.add(' '.join(m.group(0).split()))
    return toks


def build_sites(repo):
    """(counts by file kind, flag tokens, buildvar values, buildenv lines, site line numbers by file)."""
    ar = os.path.join(repo, 'unaos/arroyo')
    counts, toks, sitelines = {'arroyo': 0, 'builder': 0, 'scripts': 0}, set(), {}
    text = read_text(ar) if os.path.isfile(ar) else ''
    lines = text.split('\n')
    code = dict(shell_code_lines(text))
    inblock = set()
    for i, line in enumerate(lines, 1):
        if re.match(r'^\s*cd\s+"\$WORKSPACE_DIR/crates/kernel"\s*$', line):
            counts['arroyo'] += 1
            j = i + 1
            while j <= len(lines) and j < i + 40:
                if re.match(r'^\s*cd\s+"\$WORKSPACE_DIR"\s*$', lines[j - 1]) or re.match(r'^\s*}\s*$', lines[j - 1]):
                    break
                j += 1
            for k in range(i, j):
                inblock.add(k)
    m = re.search(r'^_cfg_slot_worker\(\)\s*\{', text, re.M)
    if m:
        counts['arroyo'] += 1
        s = text[:m.start()].count('\n') + 1
        k = s
        while k <= len(lines) and not re.match(r'^}\s*$', lines[k - 1]):
            inblock.add(k); k += 1
    for no, c in code.items():
        if no not in inblock and re.search(r'\bcargo\b', c) and re.search(r'crates/kernel\b|unaos-kernel', c):
            counts['arroyo'] += 1; inblock.add(no)
    for no in sorted(inblock):
        if no in code:
            toks |= flag_tokens(code[no])
    sitelines['unaos/arroyo'] = inblock
    bvars = {}
    for no, c in code.items():
        mm = re.match(r'^(NIGHTLY_FLAGS|KERNEL_FP_RUSTFLAGS)=(.*)$', c.strip())
        if mm:
            bvars.setdefault(mm.group(1), set()).add(' '.join(mm.group(2).split()))
    sd = os.path.join(repo, 'unaos/scripts')
    scripts = sorted(f for f in os.listdir(sd) if f.endswith('.sh')) if os.path.isdir(sd) else []
    for f in scripts:
        rel = 'unaos/scripts/' + f
        sitelines[rel] = set()
        for no, c in shell_code_lines(read_text(os.path.join(sd, f))):
            if re.search(r'\bcargo\b', c) and re.search(r'crates/kernel\b|unaos-kernel', c):
                counts['scripts'] += 1; sitelines[rel].add(no); toks |= flag_tokens(c)
    bp = os.path.join(repo, 'unaos/builder/src/main.rs')
    btext = read_text(bp) if os.path.isfile(bp) else ''
    bws = lex2(btext)[0] if btext else ''
    blines = bws.split('\n')
    sitelines['unaos/builder/src/main.rs'] = set()
    for i, line in enumerate(blines, 1):
        if '.current_dir(' in line and re.search(r'crates/kernel"', line):
            counts['builder'] += 1
            s = i
            while s > 1 and not re.search(r'[;{]\s*$', blines[s - 2]):
                s -= 1
            e = i
            while e < len(blines) and not re.search(r';\s*$', blines[e - 1]):
                e += 1
            stmt = '\n'.join(blines[s - 1:e])
            sitelines['unaos/builder/src/main.rs'] |= set(range(s, e + 1))
            args = ' '.join(re.findall(r'\.arg\(\s*"((?:\\.|[^"\\])*)"\s*\)', stmt))
            for a in re.findall(r'\.args\(\s*&?\[([^\]]*)\]', stmt):
                args += ' ' + ' '.join(re.findall(r'"((?:\\.|[^"\\])*)"', a))
            toks |= flag_tokens(args)
            for n, v in re.findall(r'\.env\(\s*"([A-Z_0-9]+)"\s*,\s*"((?:\\.|[^"\\])*)"\s*\)', stmt):
                toks.add('%s="%s"' % (n, v))
            for n in re.findall(r'\.envs?\(\s*([^"\s)][^)]*)\)', stmt):
                toks.add('.env(%s)' % ' '.join(n.split()))
    env = set()
    envre = [re.compile(r'\b(?:export|declare\s+-x)\s+(?:-\w+\s+)*' + ENVNAMES + r'\b'),
             re.compile(r'^\s*' + ENVNAMES + r'=("[^"]*"|\'[^\']*\'|[^\s;]*)\s*$')]
    for rel, t in [('unaos/arroyo', text)] + [('unaos/scripts/' + f, read_text(os.path.join(sd, f))) for f in scripts]:
        for no, c in shell_code_lines(t):
            if no in sitelines.get(rel, ()):
                continue
            if any(r.search(c) for r in envre):
                env.add((rel, ' '.join(c.split())))
    for no, line in enumerate(blines, 1):
        if no not in sitelines['unaos/builder/src/main.rs'] and re.search(r'set_var\(\s*"' + ENVNAMES + '"', line):
            env.add(('unaos/builder/src/main.rs', ' '.join(line.split())))
    return counts, toks, bvars, env


def target_specs(repo):
    out = {}
    d = os.path.join(repo, 'unaos')
    for f in sorted(os.listdir(d)) if os.path.isdir(d) else []:
        if not f.endswith('.json'):
            continue
        try:
            j = json.loads(read_text(os.path.join(d, f)))
        except ValueError:
            continue
        if not isinstance(j, dict) or 'llvm-target' not in j:
            continue
        sub = {k: j[k] for k in LINK_KEYS if k in j}
        out['unaos/' + f] = hashlib.sha256(json.dumps(sub, sort_keys=True).encode()).hexdigest()
    return out


def manifest_shape(repo):
    finds = []
    km = os.path.join(repo, 'unaos/crates/kernel/Cargo.toml')
    if os.path.exists(os.path.join(repo, 'unaos/crates/kernel/build.rs')):
        finds.append(('build.rs', 'RED kernel build script unaos/crates/kernel/build.rs (no row form: code generated into ring 0)'))
    for rel in ('unaos/crates/kernel/Cargo.toml', 'unaos/Cargo.toml'):
        p = os.path.join(repo, rel)
        if not os.path.isfile(p):
            raise NoVerdict('%s is missing' % rel)
        table = ''
        for line in read_text(p).split('\n'):
            s = line.split('#', 1)[0].strip()
            h = re.match(r'^\[\[?\s*([^\]]+?)\s*\]\]?$', s)
            if h:
                table = h.group(1)
                if table.startswith('patch') or table == 'replace':
                    finds.append(('patch', 'RED [%s] table in %s (no row form)' % (table, rel)))
                continue
            if rel.endswith('kernel/Cargo.toml'):
                if table == 'package' and re.match(r'^build\s*=', s):
                    finds.append(('build', 'RED `build =` in the kernel [package] (no row form)'))
                if table in ('lib', 'bin') and re.match(r'^path\s*=', s):
                    finds.append(('path', 'RED [%s] path in the kernel manifest (no row form)' % table))
    return finds


def measure(repo, meta=None, min_files=200, min_pkgs=40):
    meta = meta if meta is not None else run_metadata(repo)
    cl = closure(meta, repo, min_pkgs)
    ksrc = os.path.join(repo, KSRC)
    files = walk_files(ksrc) if os.path.isdir(ksrc) else []
    if len(files) < min_files or 'main.rs' not in files:
        raise NoVerdict('the kernel scan found %d files under %s (control: >= %d and main.rs)' % (len(files), KSRC, min_files))
    fl = {}
    for f in files:
        p = os.path.join(ksrc, f)
        t = read_text(p)
        ent = {'lines': t.count('\n')}
        if f.endswith('.rs'):
            ws, co = lex2(t)
            ent['inc'] = scan_includes(f, ws, co)
            ent['code'] = co
        fl[f] = ent
    pc = {}
    for k, e in cl['pkgs'].items():
        if not e['source'].startswith('path:'):
            continue
        rs = [f for f in walk_files(e['dir']) if f.endswith('.rs')]
        ent = {'lines': 0, 'files': {}}
        for f in rs:
            t = read_text(os.path.join(e['dir'], f))
            ent['lines'] += t.count('\n')
            ws, co = lex2(t)
            ent['files'][f] = {'inc': scan_includes(f, ws, co), 'code': co}
        pc[k] = ent
    sites, toks, bvars, env = build_sites(repo)
    return {'cl': cl, 'files': fl, 'pathcrates': pc, 'sites': sites, 'flags': toks, 'bvars': bvars, 'env': env,
            'configs': {c: sha256_file(os.path.join(repo, c)) for c in CARGO_CONFIGS},
            'specs': target_specs(repo), 'shape': manifest_shape(repo)}


# ── the verdict ────────────────────────────────────────────────────────────────────────────────────────────────
def tripwire(n):
    return n + max(200, min(n // 4, 300))


def resolve_inside(base_dir, rel_from, target, root):
    p = os.path.normpath(os.path.join(base_dir, os.path.dirname(rel_from), target))
    return p, (p == root or p.startswith(root + os.sep))


def judge(repo, M, reg_text, seed_text, seed_sha, strict):
    red, notes = [], []
    R = lambda tok, msg: red.append((tok, msg))
    if hashlib.sha256(seed_text.encode()).hexdigest() != seed_sha:
        R('seed', 'RED seed changed: kernelwall.seed sha256 %s is not the pinned SEED_SHA256 (the debt inventory of '
          '2026-12-14 is frozen; paying debt never edits it)' % hashlib.sha256(seed_text.encode()).hexdigest()[:16])
    rows = parse_rows(reg_text, 'kernelwall.registry')
    seed = parse_rows(seed_text, 'kernelwall.seed')
    rulings = known_rulings(repo)
    ledger = known_ledger_ids(repo)
    qp = os.path.join(repo, 'docs/dev/QUEUE.md')
    queue = read_text(qp) if os.path.isfile(qp) else ''
    s_direct = {(r['pos'][0], r['pos'][1]) for r in seed if r['kind'] == 'direct'}
    s_appdep = {(r['pos'][0], r['pos'][1]) for r in seed if r['kind'] == 'appdep'}
    s_appfile = {r['pos'][0]: (int(r['pos'][1]), r['pos'][2]) for r in seed if r['kind'] == 'appfile'}
    s_cross = {(r['pos'][0], r['pos'][1]): int(r['pos'][2]) for r in seed if r['kind'] == 'cross'}
    s_group = {r['pos'][0]: int(r['pos'][1]) for r in seed if r['kind'] == 'group'}
    s_total = [int(r['pos'][0]) for r in seed if r['kind'] == 'total']
    s_code = {(r['pos'][0], r['arg']) for r in seed if r['kind'] == 'codeinc'}
    s_feat = {(r['pos'][0], r['pos'][1]): set(x for x in r['pos'][2].split(',') if x and x != '-') for r in seed
              if r['kind'] == 'pkgfeat'}

    def ruling_ok(r, what, need_new):
        rid = r['ruled']
        if not rid:
            R(what, 'RED %s carries no ruled:R<n>' % what); return
        if rid not in rulings:
            R(what, 'RED %s cites %s, which is no row of docs/dev/RULINGS.md' % (what, rid)); return
        if not rulings[rid]:
            R(what, 'RED %s cites %s, which is retracted or superseded' % (what, rid)); return
        if need_new and rid == SEED_RULING:
            R(what, 'RED %s is not in the seed: %s registers only the debt seeded on 2026-12-14; cite a later ruling'
              % (what, SEED_RULING))

    for r in rows:
        if r['kind'] not in ('group', 'total', 'buildsites') and not r['reason']:
            R('reason', 'RED registry line %d (%s) has no ` -- reason`' % (r['line'], r['raw'][:60]))
    by = lambda k: [r for r in rows if r['kind'] == k]
    cl = M['cl']
    # DEPS and CLOSURE
    deprow = {(r['pos'][0], r['pos'][1]): r for r in by('dep')}
    viarow = {(r['pos'][0], r['pos'][1]): r for r in by('via')}
    for nm in cl['renames']:
        R(nm.split()[0], 'RED renamed dependency %s (no row form: the walls key on the package name)' % nm)
    for k, e in sorted(cl['pkgs'].items()):
        if e['source'].startswith('other:'):
            R(k[0], 'RED %s from %s: only crates.io and in-repo paths reach the kernel (no row form)' % (k[0], e['source'][6:]))
    cls = {}
    for k in sorted(cl['direct']):
        r = deprow.get(k)
        if not r:
            R(k[0], 'RED unregistered dependency %s (%s): every direct dependency of unaos-kernel is a `dep` row' % k)
            continue
        c = r['pos'][2] if len(r['pos']) > 2 else '?'
        if c not in ('KERNEL', 'APP-DEBT'):
            R(k[0], 'RED dep row %s has class %r (KERNEL or APP-DEBT)' % (k[0], c)); continue
        cls[k] = c
        if k not in s_direct:
            ruling_ok(r, 'new direct dependency %s' % k[0], True)
        if c == 'APP-DEBT':
            o = r['kw'].get('owner')
            if not o:
                R(k[0], 'RED APP-DEBT dependency %s names no owner=' % k[0])
            elif 'KWOUT-' + o not in queue:
                R(k[0], 'RED APP-DEBT dependency %s: owner %s has no KWOUT-%s row in docs/dev/QUEUE.md' % (k[0], o, o))
            ruling_ok(r, 'APP-DEBT dependency %s' % k[0], k not in s_appdep)
            if strict:
                R(k[0], 'RED strict: APP-DEBT dependency %s (owner %s)' % (k[0], o))
        elif k in s_appdep:
            ruling_ok(r, 'seeded APP-DEBT dependency %s reclassified KERNEL' % k[0], True)
        cite = r['kw'].get('cite', '')
        cf = cite.split(':')[0]
        if not cite:
            R(k[0], 'RED dep row %s carries no cite=' % k[0])
        elif cf != 'unaos/crates/kernel/Cargo.toml':
            ent = M['files'].get(cf)
            if not ent or k[0].replace('-', '_') not in symbol_counts(ent.get('code', ''), [k[0].replace('-', '_')]):
                R(k[0], 'RED dep row %s cites %s, whose code does not name the crate' % (k[0], cite))
    for k in sorted(set(deprow) - cl['direct']):
        R(k[0], 'RED stale dep row %s (%s): not a direct dependency of unaos-kernel any more' % k)
    # computed classes for the rest of the closure
    kset = {k for k, c in cls.items() if c == 'KERNEL'}
    stack = list(kset)
    while stack:
        p = stack.pop()
        for (a, b) in cl['edges']:
            if a == p and b not in kset and cls.get(b) != 'APP-DEBT':
                kset.add(b); stack.append(b)
    for k in cl['pkgs']:
        if k not in cls:
            cls[k] = 'KERNEL' if k in kset else 'APP-DEBT'
    for k in sorted(set(cl['pkgs']) - cl['direct']):
        r = viarow.get(k)
        if not r:
            R(k[0], 'RED unregistered crate %s (%s) reaches the kernel through %s' % (
                k[0], k[1], ', '.join(sorted(a[0] for a, b in cl['edges'] if b == k)) or '?'))
            continue
        par = r['kw'].get('parent', '')
        if not any(a[0] == par and b == k for a, b in cl['edges']):
            R(k[0], 'RED via row %s names parent=%s, which does not depend on it' % (k[0], par))
    for k in sorted(set(viarow) - (set(cl['pkgs']) - cl['direct'])):
        R(k[0], 'RED stale via row %s (%s)' % k)
    for (a, b) in sorted(cl['edges']):
        if cls.get(a) == 'KERNEL' and cls.get(b) == 'APP-DEBT':
            er = [r for r in by('edge') if r['pos'][:2] == [a[0], b[0]]]
            if not er:
                R(a[0], 'RED KERNEL crate %s depends on APP-DEBT %s (an `edge` row with a ruling, or move it)' % (a[0], b[0]))
            else:
                ruling_ok(er[0], 'edge %s -> %s' % (a[0], b[0]), True)
    for k, e in sorted(cl['pkgs'].items()):
        r = deprow.get(k) or viarow.get(k)
        if not r:
            continue
        want = r['kw'].get('features', None)
        have = sorted(e['features'])
        got = sorted(x for x in (want or '').split(',') if x and x != '-')
        if want is None or got != have:
            R(k[0], 'RED features changed: %s resolves [%s], its row says [%s] (write features=%s)' % (
                k[0], ','.join(have), ','.join(got) if want is not None else '<none>', ','.join(have) or '-'))
        if cls.get(k) == 'APP-DEBT' and k in s_feat and set(have) - s_feat[k]:
            ruling_ok(r, 'APP-DEBT %s feature(s) %s added since the seed' % (k[0], ','.join(sorted(set(have) - s_feat[k]))), True)
        if e['build'] and r['kw'].get('build') != 'yes':
            R(k[0], 'RED %s has a build script: its row needs build=yes (code generated into ring 0)' % k[0])
        if e['build'] and e['source'].startswith('path:'):
            h = sha256_file(os.path.join(e['dir'], 'build.rs'))
            if r['kw'].get('buildrs') != h:
                R(k[0], 'RED build script of %s changed: build.rs sha256=%s, registered %s (it generates code compiled into '
                  'ring 0; re-register with its reason)' % (k[0], h, r['kw'].get('buildrs')))
        if not e['build'] and r['kw'].get('build') == 'yes':
            R(k[0], 'RED stale build=yes on %s (no build script)' % k[0])
    # KERNEL path crates: size tripwire, scans
    appnames = sorted({k[0].replace('-', '_') for k, c in cls.items() if c == 'APP-DEBT'})
    for k, ent in sorted(M['pathcrates'].items()):
        if cls.get(k) != 'KERNEL':
            continue
        r = deprow.get(k) or viarow.get(k)
        if r:
            if 'lines' not in r['kw']:
                R(k[0], 'RED KERNEL path crate %s carries no lines= (write lines=%d)' % (k[0], ent['lines']))
            elif ent['lines'] > tripwire(int(r['kw']['lines'])):
                R(k[0], 'RED KERNEL path crate %s grew past its registration: %d lines, registered %s (re-register lines=%d)'
                  % (k[0], ent['lines'], r['kw']['lines'], ent['lines']))
        root = os.path.normpath(cl['pkgs'][k]['dir'])
        for f, fe in sorted(ent['files'].items()):
            rel = os.path.relpath(os.path.join(root, f), repo)
            for c, n in symbol_counts(fe['code'], appnames).items():
                R(c, 'RED KERNEL path crate %s names APP-DEBT crate %s in %s (no row form)' % (k[0], c, rel))
            check_includes(repo, rel, root, fe['inc'], cl['pkgs'][k]['build'], by('include'), s_code, R)
    # FILES
    filerow = {r['pos'][0]: r for r in by('file')}
    raises = {}
    for r in by('raise'):
        raises.setdefault(r['pos'][0], []).append(r)
    kroot = os.path.normpath(os.path.join(repo, KSRC))
    appfiles, applines, grew = {}, {}, []
    for f, ent in sorted(M['files'].items()):
        r = filerow.get(f)
        if not r:
            R(f, 'RED unregistered file %s/%s: every kernel source file is a `file` row (KERNEL with its reason, or '
              'APP-DEBT with its owner and a ruling)' % (KSRC, f))
            continue
        c = r['pos'][1] if len(r['pos']) > 1 else '?'
        n = ent['lines']
        if c == 'KERNEL':
            if f in s_appfile:
                ruling_ok(r, 'seeded APP-DEBT file %s reclassified KERNEL' % f, True)
            if 'lines' not in r['kw']:
                R(f, 'RED KERNEL file %s carries no lines= (write lines=%d)' % (f, n))
            elif n > tripwire(int(r['kw']['lines'])):
                R(f, 'RED KERNEL file %s grew past its registration: %d lines, registered %s, tripwire %d '
                  '(re-register lines=%d with a reason that is kernel business)' % (f, n, r['kw']['lines'],
                                                                                    tripwire(int(r['kw']['lines'])), n))
        elif c == 'APP-DEBT':
            o = r['kw'].get('owner', '')
            appfiles[f] = o; applines[f] = n
            if not o:
                R(f, 'RED APP-DEBT file %s names no owner=' % f)
            elif 'KWOUT-' + o not in queue:
                R(f, 'RED APP-DEBT file %s: owner %s has no KWOUT-%s row in docs/dev/QUEUE.md' % (f, o, o))
            ruling_ok(r, 'APP-DEBT file %s' % f, f not in s_appfile)
            if strict:
                R(f, 'RED strict: APP-DEBT file %s (%d lines, owner %s)' % (f, n, o))
            ceil = int(r['kw'].get('ceiling', '-1'))
            if ceil < 0:
                R(f, 'RED APP-DEBT file %s carries no ceiling= (write ceiling=%d)' % (f, n)); continue
            if f in s_appfile and ceil > s_appfile[f][0]:
                R(f, 'RED APP-DEBT file %s ceiling=%d is above its seed ceiling %d (a ceiling only goes down; growth '
                  'is a raise row)' % (f, ceil, s_appfile[f][0]))
            rz = raises.get(f, [])
            if o in HARD_OWNERS and rz:
                R(f, 'RED raise row for %s: owner %s is hard (the media player and editor only shrink; no raise row)'
                  % (f, o))
                rz = []
            eff = max([ceil] + [int(x['kw'].get('ceiling', '0')) for x in rz])
            if n > eff:
                R(f, 'RED APP-DEBT file %s grew: %d lines, ceiling %d (owner %s%s)' % (
                    f, n, eff, o, '; hard, no raise row possible' if o in HARD_OWNERS else
                    '; a `raise` row names the new ceiling, a LEDGER id and what was fixed'))
            elif n < eff:
                if rz:
                    R(f, 'RED APP-DEBT file %s shrank to %d under its raise %d: write the raise ceiling=%d%s' % (
                        f, n, eff, n, ' or delete the raise row and write ceiling=%d' % n if n <= ceil else ''))
                else:
                    R(f, 'RED APP-DEBT file %s shrank: %d lines, ceiling %d — write ceiling=%d (the ratchet)' % (f, n, ceil, n))
        else:
            R(f, 'RED file row %s has class %r' % (f, c))
    for f in sorted(set(filerow) - set(M['files'])):
        R(f, 'RED stale file row %s: no such file (debt paid: delete the row and lower group/total)' % f)
    # raises
    raised_total, raised_by = 0, {}
    for f, rz in sorted(raises.items()):
        fr = filerow.get(f)
        for x in rz:
            if not fr or (fr['pos'][1:2] != ['APP-DEBT']):
                R(f, 'RED raise row names %s, which is no APP-DEBT file row (a raise never adds a file or a dependency)' % f)
                continue
            lid = x['kw'].get('ledger', '')
            if lid not in ledger:
                R(f, 'RED raise row for %s cites ledger=%s, which is no ledger row' % (f, lid or '<none>'))
            rc = int(x['kw'].get('ceiling', '0')); fc = int(fr['kw'].get('ceiling', '0'))
            if rc <= fc:
                R(f, 'RED raise row for %s ceiling=%d is not above the file ceiling %d' % (f, rc, fc))
            if fr['kw'].get('owner') in HARD_OWNERS:
                continue
            raised_total += max(0, rc - fc)
            raised_by.setdefault(fr['kw'].get('owner'), 0)
            raised_by[fr['kw'].get('owner')] += max(0, rc - fc)
            notes.append('  raise %s ceiling %d -> %d (+%d) ledger=%s: %s' % (f, fc, rc, rc - fc, lid, x['reason']))
            if strict:
                R(f, 'RED strict: raise row for %s (+%d lines, %s)' % (f, rc - fc, lid))
    # groups and total
    gsum = {}
    for f, r in filerow.items():
        if r['pos'][1:2] == ['APP-DEBT']:
            gsum[r['kw'].get('owner', '')] = gsum.get(r['kw'].get('owner', ''), 0) + int(r['kw'].get('ceiling', '0'))
    grow = {r['pos'][0]: int(r['kw'].get('ceiling', '-1')) for r in by('group')}
    for g in sorted(set(gsum) | set(grow)):
        want = gsum.get(g, 0)
        if grow.get(g) != want:
            R('group', 'RED group %s ceiling=%s, but its files\' ceilings sum to %d (write `group %s ceiling=%d`)' % (
                g, grow.get(g), want, g, want))
        if g in s_group and want > s_group[g]:
            R('group', 'RED group %s ceilings sum to %d, above its seed %d' % (g, want, s_group[g]))
        if g not in s_group and want:
            R('group', 'RED group %s is not in the seed (a new owner group is a ruled reclassification)' % g)
    trow = [int(r['kw'].get('app-debt-lines', '-1')) for r in by('total')]
    tsum = sum(gsum.values())
    if trow != [tsum]:
        R('total', 'RED total app-debt-lines=%s, but the APP-DEBT ceilings sum to %d (write `total app-debt-lines=%d`)'
          % (trow, tsum, tsum))
    if s_total and tsum > s_total[0]:
        R('total', 'RED APP-DEBT ceilings sum to %d, above the seed total %d' % (tsum, s_total[0]))
    # SYMBOLS and INCLUDES over kernel/src
    crossrow = {(r['pos'][0], r['pos'][1]): r for r in by('cross')}
    seencross = set()
    for f, ent in sorted(M['files'].items()):
        if 'code' not in ent:
            continue
        check_includes(repo, os.path.join(KSRC, f), kroot, ent['inc'], False, by('include'), s_code, R)
        if f in appfiles or f not in filerow:
            continue
        for c, n in sorted(symbol_counts(ent['code'], appnames).items()):
            seencross.add((f, c))
            r = crossrow.get((f, c))
            if not r:
                R(c, 'RED APP-DEBT crate %s used from KERNEL file %s (%d mention(s)); a `cross` row needs a ruling, '
                  'or the code moves to ring 3' % (c, f, n))
                continue
            want = int(r['kw'].get('count', '-1'))
            if n > want:
                R(c, 'RED KERNEL file %s names APP-DEBT crate %s %d times, registered %d' % (f, c, n, want))
            elif n < want:
                R(c, 'RED KERNEL file %s names APP-DEBT crate %s %d times, registered %d — write count=%d (the ratchet)'
                  % (f, c, n, want, n))
            if (f, c) in s_cross and want > s_cross[(f, c)]:
                R(c, 'RED cross row %s %s count=%d is above its seed %d' % (f, c, want, s_cross[(f, c)]))
            ruling_ok(r, 'crossing %s -> %s' % (f, c), (f, c) not in s_cross)
    for k in sorted(set(crossrow) - seencross):
        R(k[1], 'RED stale cross row %s %s (no mention left: delete the row)' % k)
    seeninc = INC_SEEN
    for r in by('include'):
        if (r['pos'][0], r['arg']) not in seeninc:
            R('include', 'RED stale include row %s :: %s' % (r['pos'][0], r['arg']))
    # MANIFEST, configs, specs
    for tok, msg in M['shape']:
        R(tok, msg)
    cfgrow = {r['pos'][0]: r['kw'].get('sha256') for r in by('cargoconfig')}
    for c, h in sorted(M['configs'].items()):
        if cfgrow.get(c) != h:
            R('config', 'RED cargo config changed: %s sha256=%s, registered %s (a kernel build input; re-register '
              'with its reason)' % (c, h, cfgrow.get(c)))
    specrow = {r['pos'][0]: r['kw'].get('sha256') for r in by('targetspec')}
    for s, h in sorted(M['specs'].items()):
        if specrow.get(s) != h:
            R(os.path.basename(s), 'RED target spec %s link keys sha256=%s, registered %s' % (s, h, specrow.get(s)))
    for s in sorted(set(specrow) - set(M['specs'])):
        R(os.path.basename(s), 'RED stale targetspec row %s' % s)
    # BUILD
    bs = by('buildsites')
    want = {k: int(v) for k, v in (bs[0]['kw'].items() if bs else [])}
    if want != M['sites']:
        R('buildsites', 'RED kernel build sites changed: %s, registered %s (a kernel build line moved or appeared)' % (
            ' '.join('%s=%d' % kv for kv in sorted(M['sites'].items())), ' '.join('%s=%d' % kv for kv in sorted(want.items()))))
    flagrow = {r['arg'] for r in by('buildflag')}
    for t in sorted(M['flags']):
        hard = re.search(r'--extern|(?<!\S)-[Ll]|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|(?<![\w])RUSTC=|LINKER=|link-arg', t)
        if hard and t != PI_LINK:
            R(t.split('=')[0].split()[0], 'RED kernel build flag %s (no row form: it links or runs something the '
              'closure does not see)' % t)
        elif t not in flagrow:
            R(t.split('=')[0].split()[0], 'RED unregistered kernel build flag %s' % t)
    for t in sorted(flagrow - M['flags']):
        R('buildflag', 'RED stale buildflag row %s' % t)
    varrow = {r['pos'][0]: r['arg'] for r in by('buildvar')}
    for v in ('NIGHTLY_FLAGS', 'KERNEL_FP_RUSTFLAGS'):
        got = M['bvars'].get(v, set())
        if got != ({varrow[v]} if v in varrow else set()):
            R(v, 'RED %s is %s, registered %s' % (v, sorted(got), varrow.get(v)))
    envrow = {(r['pos'][0], r['arg']) for r in by('buildenv')}
    for (f, line) in sorted(M['env']):
        if (f, line) not in envrow:
            name = re.search(ENVNAMES, line).group(0)
            R(name, 'RED unregistered build environment in %s: %s (it reaches every kernel cargo line below it)' % (f, line))
    for (f, line) in sorted(envrow - M['env']):
        R('buildenv', 'RED stale buildenv row %s :: %s' % (f, line))
    census = {'deps': len(cl['direct']), 'kernel': sum(1 for k in cl['direct'] if cls.get(k) == 'KERNEL'),
              'app-debt': sum(1 for k in cl['direct'] if cls.get(k) == 'APP-DEBT'), 'files': len(M['files']),
              'app-debt-files': len(appfiles), 'app-debt-lines': sum(applines.values()),
              'closure': len(cl['pkgs']), 'via': len(cl['pkgs']) - len(cl['direct']),
              'crossings': len(seencross), 'includes': len(by('include')), 'raised': raised_total,
              'appdeps': sorted(k[0] for k in cl['direct'] if cls.get(k) == 'APP-DEBT'),
              'appvia': sorted(k[0] for k in cl['pkgs'] if k not in cl['direct'] and cls.get(k) == 'APP-DEBT'),
              'groups': {g: (sum(1 for f, o in appfiles.items() if o == g),
                             sum(applines[f] for f, o in appfiles.items() if o == g)) for g in set(appfiles.values())},
              'raised_by': raised_by}
    return red, notes, census


INC_SEEN = set()


def check_includes(repo, rel, root, incs, build_ok, increw, seedcode, R):
    rows = {(r['pos'][0], r['arg']): r for r in increw}
    base = os.path.dirname(os.path.join(repo, rel))
    for mac, arg, lit in incs:
        name = '#[path]' if mac == 'path' else mac + '!'
        if lit is not None:
            p = os.path.normpath(os.path.join(base, lit))
            if p == root or p.startswith(root + os.sep):
                continue
            key = (rel, arg)
            INC_SEEN.add(key)
            r = rows.get(key)
            if mac in ('include', 'path'):
                if key not in seedcode or not r or r['kw'].get('code') != 'yes':
                    R(os.path.basename(lit), 'RED %s of code from outside the crate: %s -> %s (no row form past the seed: '
                      'code that compiles into ring 0 lives where the file wall sees it)' % (name, rel, os.path.relpath(p, repo)))
                    continue
                n = nlines(p) if os.path.isfile(p) else -1
                want = int(r['kw'].get('lines', '-1'))
                if n > want:
                    R(os.path.basename(lit), 'RED code included from outside grew: %s (%s) %d lines, registered %d' % (
                        os.path.relpath(p, repo), name, n, want))
                elif n < want:
                    R(os.path.basename(lit), 'RED code included from outside shrank: %s %d lines, registered %d — write '
                      'lines=%d (the ratchet)' % (os.path.relpath(p, repo), n, want, n))
                continue
            if not r:
                R(os.path.basename(lit), 'RED unregistered out-of-tree %s(%s) in %s' % (name, arg, rel))
            continue
        if mac == 'include':
            # the one shape allowed: a build=yes crate's generated file (its build.rs is pinned by sha256)
            if not (build_ok and re.match(r'^concat!\(env!\("OUT_DIR"\), "[\w./-]+"\)$', arg)):
                R('include', 'RED non-literal include!(%s) in %s (no row form)' % (arg, rel))
            continue
        INC_SEEN.add((rel, arg))
        if (rel, arg) not in rows:
            R('include', 'RED unregistered non-literal %s(%s) in %s' % (name, arg, rel))


def report(red, notes, census, strict, out):
    w = out.write
    for tok, msg in red:
        w(msg + '\n')
    w('DEBT: %d APP-DEBT dependencies (%s); through them: %s\n' % (len(census['appdeps']), ' '.join(census['appdeps']),
                                                                 ' '.join(census['appvia']) or '-'))
    w('DEBT: %d APP-DEBT files, %d lines, by owner: %s\n' % (census['app-debt-files'], census['app-debt-lines'], ' · '.join(
        '%s %d/%d' % (g, n, l) for g, (n, l) in sorted(census['groups'].items(), key=lambda t: -t[1][1]))))
    if notes:
        w('DEBT GREW — %d line(s) raised since the seed%s:\n' % (census['raised'], ' (' + ', '.join(
            '%s +%d' % kv for kv in sorted(census['raised_by'].items())) + ')' if census['raised_by'] else ''))
        for n in notes:
            w(n + '\n')
    else:
        w('DEBT GREW — 0 lines raised since the seed\n')
    w('GATE-KERNELWALL closure: crates=%d via=%d crossings=%d includes=%d raised=%d strict=%s\n' % (
        census['closure'], census['via'], census['crossings'], census['includes'], census['raised'], 'on' if strict else 'off'))
    w('KERNELWALL: %s\n' % ('PASS (debt printed above)' if not red else 'RED (%d finding(s))' % len(red)))
    w('GATE-KERNELWALL: deps=%d kernel=%d app-debt=%d files=%d app-debt-files=%d app-debt-lines=%d red=%d\n' % (
        census['deps'], census['kernel'], census['app-debt'], census['files'], census['app-debt-files'],
        census['app-debt-lines'], len(red)))


def run_tree(repo, meta=None, seed_sha=None, strict=None, min_files=200, min_pkgs=40):
    INC_SEEN.clear()
    strict = os.environ.get('UNAOS_KERNELWALL_STRICT') == '1' if strict is None else strict
    reg = os.path.join(repo, 'unaos/scripts/kernelwall.registry')
    sp = os.path.join(repo, 'unaos/scripts/kernelwall.seed')
    if not os.path.isfile(reg) or not os.path.isfile(sp):
        raise NoVerdict('unaos/scripts/kernelwall.registry or kernelwall.seed is missing')
    M = measure(repo, meta, min_files, min_pkgs)
    red, notes, census = judge(repo, M, read_text(reg), read_text(sp), seed_sha or SEED_SHA256, strict)
    return red, notes, census, strict


# ── the self-test: an on-disk fixture, one green control, one mutation per go-red ──────────────────────────────
def fixture():
    F = {}
    F['docs/dev/RULINGS.md'] = '| id | x |\n' + ''.join('| R%d | 2026 | s | "q" | a | live | — |\n' % i for i in range(130, 145)) + \
        '| R150 | 2026 | s | "q" | a | retracted | — |\n'
    F['docs/dev/QUEUE.md'] = '· KWOUT-STRIA KWOUT-DESKTOP KWOUT-PRINCIPIA\n'
    F['docs/dev/LEDGER.md'] = '| id | item |\n|---|---|\n| SR7 | a fix |\n'
    F['unaos/Cargo.toml'] = '[workspace]\nmembers = ["crates/kernel"]\nexclude = ["libs"]\n'
    F['unaos/crates/kernel/Cargo.toml'] = ('[package]\nname = "unaos-kernel"\nversion = "0.1.0"\n\n[features]\nvp = '
                                           '["dep:timeline_core"]\n\n[dependencies]\nspin = "0.12"\n')
    F['unaos/crates/kernel/.cargo/config.toml'] = '[build]\ntarget = "../../x86_64-unaos.json"\n'
    F['unaos/x86_64-unaos.json'] = '{"llvm-target": "x86_64-unknown-none", "linker": "rust-lld"}\n'
    F['unaos/arroyo'] = ('NIGHTLY_FLAGS="-Z json-target-spec"\nKERNEL_FP_RUSTFLAGS="-C panic=abort"\nbuild_k() {\n'
                         '    cd "$WORKSPACE_DIR/crates/kernel"\n    RUSTFLAGS="$KERNEL_FP_RUSTFLAGS" cargo build --release \\\n'
                         '      --target ../../x86_64-unaos.json $NIGHTLY_FLAGS\n    cd "$WORKSPACE_DIR"\n}\n'
                         '_cfg_slot_worker() {\n    cargo check --target "$_ftgt" $NIGHTLY_FLAGS\n}\n'
                         'user() {\n    RUSTFLAGS="-C link-arg=-Tuser.ld" cargo build\n}\nexport RUSTUP_TOOLCHAIN="$_tc"\n')
    F['unaos/scripts/x.sh'] = '#!/bin/sh\necho hi\n'
    F['unaos/builder/src/main.rs'] = ('fn main() {\n    let mut k = Command::new("cargo");\n    k\n        .current_dir(w.join('
                                      '"crates/kernel"))\n        .arg("--target").arg("../../x86_64-unaos.json")\n'
                                      '        .env("RUSTFLAGS", "-C panic=abort");\n}\n')
    F['unaos/crates/kernel/src/main.rs'] = '// the entry\nmod drv;\nfn main() { let _ = spin::Once::<u8>::new(); }\n'
    F['unaos/crates/kernel/src/drv.rs'] = 'pub fn d() { let _ = prefs_core::get("a"); }\n#[path = "../../../libs/sbc.rs"]\nmod sbc;\n'
    F['unaos/libs/sbc.rs'] = 'pub fn e() {}\n' * 4
    F['unaos/crates/kernel/src/video/vplay.rs'] = 'use timeline_core::Timeline;\n' + 'fn f() {}\n' * 9
    F['unaos/crates/kernel/src/video/wm.rs'] = ''.join('fn w%d() {}\n' % i for i in range(6))
    F['unaos/crates/kernel/src/data.rs'] = 'static B: &[u8] = include_bytes!("../../../res/blob.bin");\n'
    F['unaos/crates/net/Cargo.toml'] = '[package]\nname = "net"\n'
    F['unaos/crates/net/src/lib.rs'] = 'pub fn n() {}\n'
    return F


def fixture_meta(root, extra=None):
    def pkg(name, src, dir_, deps=(), build=False):
        return {'id': name + '-id', 'name': name, 'source': src, 'manifest_path': os.path.join(root, dir_, 'Cargo.toml'),
                'dependencies': [{'name': d, 'kind': None, 'rename': None} for d in deps],
                'targets': [{'kind': ['custom-build']}] if build else [{'kind': ['lib']}]}
    P = [pkg('unaos-kernel', None, 'unaos/crates/kernel', ['spin', 'timeline_core', 'prefs_core', 'net']),
         pkg('spin', CRATES_IO, 'reg/spin'), pkg('lock_api', CRATES_IO, 'reg/lock_api'),
         pkg('timeline_core', None, 'unaos/libs/timeline_core'), pkg('prefs_core', None, 'unaos/libs/prefs_core'),
         pkg('net', None, 'unaos/crates/net')]
    node = lambda n, deps, feats=(): {'id': n + '-id', 'deps': [{'pkg': d + '-id', 'name': d, 'dep_kinds': [{'kind': None, 'target': None}]} for d in deps],
                                       'features': list(feats)}
    N = [node('unaos-kernel', ['spin', 'timeline_core', 'prefs_core', 'net']), node('spin', ['lock_api'], ['once']),
         node('lock_api', []), node('timeline_core', []), node('prefs_core', []), node('net', [])]
    m = {'packages': P, 'resolve': {'nodes': N}}
    if extra:
        extra(m, pkg, node)
    return m


FIX_REG = '''\
dep spin crates.io KERNEL cite=main.rs features=once -- the lock
dep timeline_core path:unaos/libs/timeline_core APP-DEBT owner=STRIA ruled:R142 cite=video/vplay.rs features=- -- the editor model
dep prefs_core path:unaos/libs/prefs_core APP-DEBT owner=DESKTOP ruled:R142 cite=drv.rs features=- -- prefs
dep net path:unaos/crates/net KERNEL lines=1 cite=unaos/crates/kernel/Cargo.toml features=- -- wire parsers
via lock_api crates.io parent=spin features=- -- spin's lock api
file main.rs KERNEL lines=3 -- the entry
file drv.rs KERNEL lines=3 -- a driver
file data.rs KERNEL lines=1 -- data
file video/vplay.rs APP-DEBT ceiling=10 owner=STRIA ruled:R142 -- the player
file video/wm.rs APP-DEBT ceiling=6 owner=DESKTOP ruled:R142 -- the window manager
cross drv.rs prefs_core count=1 ruled:R142 -- reads a pref
include unaos/crates/kernel/src/data.rs :: "../../../res/blob.bin" -- a blob
include unaos/crates/kernel/src/drv.rs code=yes lines=4 :: "../../../libs/sbc.rs" -- a codec compiled in by path (seeded)
group STRIA ceiling=10
group DESKTOP ceiling=6
total app-debt-lines=16
buildsites arroyo=2 builder=1 scripts=0
buildflag :: RUSTFLAGS="$KERNEL_FP_RUSTFLAGS" -- frame pointers
buildflag :: --target ../../x86_64-unaos.json -- the x86 spec
buildflag :: --target "$_ftgt" -- the cfg legs
buildflag :: RUSTFLAGS="-C panic=abort" -- the builder
buildvar NIGHTLY_FLAGS :: "-Z json-target-spec" -- nightly
buildvar KERNEL_FP_RUSTFLAGS :: "-C panic=abort" -- fp
buildenv unaos/arroyo :: export RUSTUP_TOOLCHAIN="$_tc" -- the toolchain pin
'''
FIX_SEED = '''\
direct spin crates.io
direct timeline_core path:unaos/libs/timeline_core
direct prefs_core path:unaos/libs/prefs_core
direct net path:unaos/crates/net
appdep timeline_core path:unaos/libs/timeline_core
appdep prefs_core path:unaos/libs/prefs_core
appfile video/vplay.rs 10 STRIA
appfile video/wm.rs 6 DESKTOP
cross drv.rs prefs_core 1
group STRIA 10
group DESKTOP 6
total 16
pkgfeat timeline_core path:unaos/libs/timeline_core -
pkgfeat prefs_core path:unaos/libs/prefs_core -
codeinc unaos/crates/kernel/src/drv.rs :: "../../../libs/sbc.rs"
'''


def selftest(scratch_parent):
    import io
    base = tempfile.mkdtemp(prefix='kernelwall-selftest.', dir=scratch_parent)
    try:
        def build(F, reg, seed, meta_extra=None):
            d = tempfile.mkdtemp(dir=base)
            for p, t in F.items():
                os.makedirs(os.path.dirname(os.path.join(d, p)), exist_ok=True)
                with open(os.path.join(d, p), 'w') as f:
                    f.write(t)
            for p, t in (('unaos/scripts/kernelwall.registry', reg), ('unaos/scripts/kernelwall.seed', seed)):
                with open(os.path.join(d, p), 'w') as f:
                    f.write(t)
            for c in ('unaos/libs/timeline_core', 'unaos/libs/prefs_core'):
                os.makedirs(os.path.join(d, c, 'src'), exist_ok=True)
                with open(os.path.join(d, c, 'src/lib.rs'), 'w') as f:
                    f.write('pub fn x() {}\n')
            return d, fixture_meta(d, meta_extra)

        F0 = fixture()
        pins = ''.join('cargoconfig %s sha256=%s -- a kernel build input\n' % (c, hashlib.sha256(F0[c].encode()).hexdigest()
                                                                             if c in F0 else 'absent') for c in CARGO_CONFIGS)
        jd = json.loads(F0['unaos/x86_64-unaos.json'])
        pins += 'targetspec unaos/x86_64-unaos.json sha256=%s -- the x86 spec\n' % hashlib.sha256(json.dumps(
            {k: jd[k] for k in LINK_KEYS if k in jd}, sort_keys=True).encode()).hexdigest()

        def run(F, reg=FIX_REG, seed=FIX_SEED, extra=None, strict=False, seedsha=None):
            d, meta = build(F, reg + pins, seed, extra)
            buf = io.StringIO()
            try:
                red, notes, census, _ = run_tree(d, meta, seedsha or hashlib.sha256(FIX_SEED.encode()).hexdigest(),
                                                 strict, min_files=3, min_pkgs=3)
            except NoVerdict as e:
                return 'NOVERDICT', 'NO VERDICT %s' % e
            report(red, notes, census, strict, buf)
            return ('RED' if red else 'GREEN'), buf.getvalue()

        def mod(**kv):
            F = fixture()
            for k, v in kv.items():
                F[k.replace('__', '/').replace('_DOT_', '.')] = v
            return F

        def add_dep(name, src, parent='unaos-kernel', dir_=None, build=False):
            def x(m, pkg, node):
                m['packages'].append(pkg(name, src, dir_ or ('reg/' + name), build=build))
                m['resolve']['nodes'].append(node(name, []))
                for n in m['resolve']['nodes']:
                    if n['id'] == parent + '-id':
                        n['deps'].append({'pkg': name + '-id', 'name': name, 'dep_kinds': [{'kind': None, 'target': None}]})
                for p in m['packages']:
                    if p['name'] == parent:
                        p['dependencies'].append({'name': name, 'kind': None, 'rename': None})
            return x

        def feat(name, f):
            def x(m, pkg, node):
                for n in m['resolve']['nodes']:
                    if n['id'] == name + '-id':
                        n['features'].append(f)
            return x

        def edge(a, b):
            def x(m, pkg, node):
                for n in m['resolve']['nodes']:
                    if n['id'] == a + '-id':
                        n['deps'].append({'pkg': b + '-id', 'name': b, 'dep_kinds': [{'kind': None, 'target': None}]})
            return x

        def rename(m, pkg, node):
            m['packages'][0]['dependencies'][0]['rename'] = 'lk'

        def gitsrc(m, pkg, node):
            for p in m['packages']:
                if p['name'] == 'lock_api':
                    p['source'] = 'git+https://x.invalid/lock_api'

        K = 'unaos__crates__kernel__src__'
        vp = F0['unaos/crates/kernel/src/video/vplay.rs']
        wm = F0['unaos/crates/kernel/src/video/wm.rs']
        ar = F0['unaos/arroyo']
        cases = [
            ('new direct dependency', 'leftpad', dict(extra=add_dep('leftpad', CRATES_IO))),
            ('new transitive crate', 'zzvia', dict(extra=add_dep('zzvia', CRATES_IO, parent='spin'))),
            ('new file', 'zznew.rs', dict(F=mod(**{K + 'zznew_DOT_rs': 'fn z() {}\n'}))),
            ('APP-DEBT file +1 line', 'vplay.rs', dict(F=mod(**{K + 'video__vplay_DOT_rs': vp + 'fn g() {}\n'}))),
            ('APP-DEBT file -1 line, ceiling not lowered', 'shrank', dict(F=mod(**{K + 'video__vplay_DOT_rs': vp[:-11]}))),
            ('DESKTOP file grown with no raise row', 'wm.rs', dict(F=mod(**{K + 'video__wm_DOT_rs': wm + 'fn g() {}\n'}))),
            ('raise row on a STRIA file', 'hard', dict(F=mod(**{K + 'video__vplay_DOT_rs': vp + 'fn g() {}\n'}),
                                                     reg=FIX_REG + 'raise video/vplay.rs ceiling=11 ledger=SR7 -- a fix\n')),
            ('raise row with an unresolved ledger id', 'SR99', dict(F=mod(**{K + 'video__wm_DOT_rs': wm + 'fn g() {}\n'}),
                                                                   reg=FIX_REG + 'raise video/wm.rs ceiling=7 ledger=SR99 -- a fix\n')),
            ('raise row that adds a file', 'zzraise.rs', dict(reg=FIX_REG + 'raise zzraise.rs ceiling=9 ledger=SR7 -- x\n')),
            ('strict with a raise row', 'strict: raise row', dict(F=mod(**{K + 'video__wm_DOT_rs': wm + 'fn g() {}\n'}),
                                                     reg=FIX_REG + 'raise video/wm.rs ceiling=7 ledger=SR7 -- a fix\n', strict=True)),
            ('APP-DEBT crate used from a KERNEL file', 'timeline_core',
             dict(F=mod(**{K + 'main_DOT_rs': F0['unaos/crates/kernel/src/main.rs'].replace('fn main() {', 'fn main() { let _ = timeline_core::T;')}))),
            ('an alias of an APP-DEBT crate in a KERNEL file', 'timeline_core',
             dict(F=mod(**{K + 'main_DOT_rs': F0['unaos/crates/kernel/src/main.rs'] + 'use timeline_core as tl;\n'}))),
            ('crossing count +1', 'prefs_core', dict(F=mod(**{K + 'drv_DOT_rs': F0['unaos/crates/kernel/src/drv.rs'].replace('get("a");', 'get("a"); prefs_core::b();')}))),
            ('APP-DEBT row with no ruling', 'no ruled', dict(reg=FIX_REG.replace('owner=DESKTOP ruled:R142 cite', 'owner=DESKTOP cite'))),
            ('APP-DEBT row with an unresolved ruling', 'R999', dict(reg=FIX_REG.replace('owner=DESKTOP ruled:R142 cite', 'owner=DESKTOP ruled:R999 cite'))),
            ('APP-DEBT row with a retracted ruling', 'R150', dict(reg=FIX_REG.replace('owner=DESKTOP ruled:R142 cite', 'owner=DESKTOP ruled:R150 cite'))),
            ('non-seed APP-DEBT file citing R142', 'zzapp.rs', dict(F=mod(**{K + 'zzapp_DOT_rs': 'fn a() {}\n'}),
                                                                   reg=FIX_REG.replace('group DESKTOP ceiling=6', 'group DESKTOP ceiling=7').replace('total app-debt-lines=16', 'total app-debt-lines=17') + 'file zzapp.rs APP-DEBT ceiling=1 owner=DESKTOP ruled:R142 -- new debt\n')),
            ('seeded APP-DEBT file reclassified KERNEL without a ruling', 'reclassified',
             dict(reg=FIX_REG.replace('file video/wm.rs APP-DEBT ceiling=6 owner=DESKTOP ruled:R142', 'file video/wm.rs KERNEL lines=6').replace('group DESKTOP ceiling=6\n', '').replace('total app-debt-lines=16', 'total app-debt-lines=10'))),
            ('deleted row for a present dependency', 'spin', dict(reg=FIX_REG.replace('dep spin crates.io KERNEL cite=main.rs features=once -- the lock\n', ''))),
            ('new direct dependency registered KERNEL without a ruling', 'leftpad',
             dict(extra=add_dep('leftpad', CRATES_IO), reg=FIX_REG + 'dep leftpad crates.io KERNEL cite=unaos/crates/kernel/Cargo.toml features=- -- pads\n')),
            ('renamed dependency', 'lk', dict(extra=rename)),
            ('git source', 'lock_api', dict(extra=gitsrc)),
            ('KERNEL crate edge to APP-DEBT', 'net', dict(extra=edge('net', 'timeline_core'))),
            ('feature turned on (timeline_core render)', 'render', dict(extra=feat('timeline_core', 'render'))),
            ('[patch] table in the workspace', 'patch', dict(F=mod(**{'unaos__Cargo_DOT_toml': F0['unaos/Cargo.toml'] + '[patch.crates-io]\nspin = { path = "x" }\n'}))),
            ('kernel build.rs', 'build.rs', dict(F=mod(**{'unaos__crates__kernel__build_DOT_rs': 'fn main() {}\n'}))),
            ('build script in a path crate', 'net', dict(extra=lambda m, pkg, node: m['packages'][-1]['targets'].append({'kind': ['custom-build']}))),
            ('include! of code from outside', 'editor.rs', dict(F=mod(**{K + 'data_DOT_rs': F0['unaos/crates/kernel/src/data.rs'] + 'include!("../../../libs/editor.rs");\n'}))),
            ('#[path] to outside', 'tl.rs', dict(F=mod(**{K + 'main_DOT_rs': F0['unaos/crates/kernel/src/main.rs'] + '#[path = "../../../libs/tl.rs"] mod tl;\n'}))),
            ('#[cfg_attr(.., path)] to outside', 'tl2.rs', dict(F=mod(**{K + 'main_DOT_rs': F0['unaos/crates/kernel/src/main.rs'] + '#[cfg_attr(x, path = "../../../libs/tl2.rs")] mod tl2;\n'}))),
            ('new out-of-tree include_bytes!', 'clip.mp4', dict(F=mod(**{K + 'data_DOT_rs': F0['unaos/crates/kernel/src/data.rs'] + 'static C: &[u8] = include_bytes!("../../../res/clip.mp4");\n'}))),
            ('seeded code include grown by a line', 'sbc.rs', dict(F=mod(**{'unaos__libs__sbc_DOT_rs': 'pub fn e() {}\n' * 5}))),
            ('build.rs of a build=yes path crate edited', 'build script of net changed',
             dict(F=mod(**{'unaos__crates__net__build_DOT_rs': 'fn main() { gen(); }\n'}),
                  extra=lambda m, pkg, node: m['packages'][-1]['targets'].append({'kind': ['custom-build']}),
                  reg=FIX_REG.replace('dep net path:unaos/crates/net KERNEL lines=1', 'dep net path:unaos/crates/net KERNEL lines=1 build=yes buildrs=' + hashlib.sha256(b'fn main() {}\n').hexdigest()))),
            ('non-literal include!', 'include', dict(F=mod(**{K + 'data_DOT_rs': F0['unaos/crates/kernel/src/data.rs'] + 'include!(concat!(env!("X"), "/a.rs"));\n'}))),
            ('KERNEL file past its tripwire', 'main.rs', dict(F=mod(**{K + 'main_DOT_rs': F0['unaos/crates/kernel/src/main.rs'] + 'fn p() {}\n' * 204}))),
            ('tampered seed', 'seed', dict(seed=FIX_SEED + 'total 99\n')),
            ('strict with debt present', 'strict', dict(strict=True)),
            ('a seventh kernel build site', 'build sites changed', dict(F=mod(**{'unaos__arroyo': ar + 'k2() {\n    cargo build --manifest-path "$WORKSPACE_DIR/crates/kernel/Cargo.toml"\n}\n'}))),
            ('a link-arg on a kernel build line', 'RUSTFLAGS', dict(F=mod(**{'unaos__arroyo': ar.replace('RUSTFLAGS="$KERNEL_FP_RUSTFLAGS" cargo', 'RUSTFLAGS="-C link-arg=/x/editor.o" cargo')}))),
            ('--extern on a kernel build line', '--extern', dict(F=mod(**{'unaos__arroyo': ar.replace('$NIGHTLY_FLAGS\n    cd', '$NIGHTLY_FLAGS --extern tl=/x/libtl.rlib\n    cd')}))),
            ('top-level export RUSTFLAGS', 'RUSTFLAGS', dict(F=mod(**{'unaos__arroyo': ar + 'export RUSTFLAGS="-C link-arg=/x/editor.o"\n'}))),
            ('export CARGO_TARGET_..._LINKER', 'CARGO_TARGET_AARCH64_UNAOS_LINKER', dict(F=mod(**{'unaos__scripts__x_DOT_sh': '#!/bin/sh\nexport CARGO_TARGET_AARCH64_UNAOS_LINKER=/x/wrap.sh\n'}))),
            ('rustc-wrapper in the kernel cargo config', 'unaos/crates/kernel/.cargo/config.toml', dict(F=mod(**{'unaos__crates__kernel___DOT_cargo__config_DOT_toml': F0['unaos/crates/kernel/.cargo/config.toml'] + 'rustc-wrapper = "/x/w"\n'}))),
            ('post-link-objects in a target spec', 'x86_64-unaos.json', dict(F=mod(**{'unaos__x86_64-unaos_DOT_json': '{"llvm-target": "x86_64-unknown-none", "linker": "rust-lld", "post-link-objects": {"gnu-lld": ["/x/e.o"]}}\n'}))),
            ('NIGHTLY_FLAGS changed', 'NIGHTLY_FLAGS', dict(F=mod(**{'unaos__arroyo': ar.replace('"-Z json-target-spec"', '"-Z json-target-spec -Z x"')}))),
        ]
        rows, ok = [], True
        v, out = run(fixture())
        good = v == 'GREEN' and 'DEBT: 2 APP-DEBT dependencies' in out and 'red=0' in out
        rows.append('control unmutated fixture -> %s%s' % (v, '' if good else ' (EXPECTED GREEN)\n' + out))
        ok &= good
        v, out = run(mod(**{K + 'video__wm_DOT_rs': wm + 'fn g() {}\n'}), reg=FIX_REG + 'raise video/wm.rs ceiling=7 ledger=SR7 -- a fix\n')
        good = v == 'GREEN' and 'DEBT GREW — 1 line(s) raised' in out
        rows.append('control DESKTOP growth under a raise row -> %s, DEBT GREW printed=%s' % (v, 'DEBT GREW — 1' in out))
        ok &= good
        for name, tok, kw in cases:
            F = kw.pop('F', None) or fixture()
            v, out = run(F, **kw)
            hit = v == 'RED' and tok in out
            ok &= hit
            line = next((l for l in out.split('\n') if tok in l and l.startswith('RED')), out.split('\n')[0])
            rows.append('%-58s -> %s %s' % (name, 'CAUGHT' if hit else 'MISSED', line[:150]))
        return ok, rows, len(cases)
    finally:
        shutil.rmtree(base, ignore_errors=True)


def main(argv):
    if len(argv) > 1 and argv[1] == '--emit':
        repo = os.path.abspath(argv[2])
        M = measure(repo)
        cl = M['cl']
        out = {'pkgs': {'%s %s' % k: {'features': sorted(e['features']), 'build': e['build'], 'dir': os.path.relpath(e['dir'], repo)}
                        for k, e in cl['pkgs'].items()},
               'direct': sorted('%s %s' % k for k in cl['direct']), 'edges': sorted('%s>%s' % (a[0], b[0]) for a, b in cl['edges']),
               'files': {f: {'lines': e['lines'], 'inc': e.get('inc', [])} for f, e in M['files'].items()},
               'pathlines': {'%s %s' % k: e['lines'] for k, e in M['pathcrates'].items()},
               'sites': M['sites'], 'flags': sorted(M['flags']), 'bvars': {k: sorted(v) for k, v in M['bvars'].items()},
               'env': sorted(M['env']), 'configs': M['configs'], 'specs': M['specs'], 'shape': M['shape']}
        json.dump(out, sys.stdout, indent=1, sort_keys=True)
        return 0
    repo = os.path.abspath(argv[1]) if len(argv) > 1 and argv[1] != '--selftest' else \
        os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    scratch = os.path.join(repo, 'unaos/target/kernelwall-selftest')
    os.makedirs(scratch, exist_ok=True)
    try:
        ok, rows, n = selftest(scratch)
    except Exception as e:  # a broken self-test is no verdict, never a pass
        print('KERNELWALL selftest: NO VERDICT — the self-test raised %s: %s' % (type(e).__name__, e))
        return 2
    for r in rows:
        print('  selftest ' + r)
    print('KERNELWALL selftest: plants=%d caught=%d -> %s' % (n, sum(1 for r in rows if 'CAUGHT' in r), 'PASS' if ok else 'FAIL'))
    if not ok:
        print('KERNELWALL: NO VERDICT — the self-test failed, so no verdict on the tree')
        return 2
    if len(argv) > 1 and argv[1] == '--selftest':
        return 0
    try:
        red, notes, census, strict = run_tree(repo)
    except NoVerdict as e:
        print('KERNELWALL: NO VERDICT — %s' % e)
        print('GATE-KERNELWALL: NO VERDICT (not green)')
        return 2
    report(red, notes, census, strict, sys.stdout)
    return 1 if red else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
