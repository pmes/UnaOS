#!/usr/bin/env bash
# fixture-unlink-gate.sh — GATE-FIXTUREUNLINK: a fixture may remove only what it made.
#
# WHY THIS EXISTS (LEDGER SR10275, FIXTURESAFE). Every build carries the `tests <name>` shell verb, and
# fixtures reachable from it deleted files by FIXED NAME on the person's real volumes: TRASHRM emptied the
# person's Trash for good and unlinked <home>/QRMFX.TXT; QUARRYOPS deleted <home>/QOPSTMP whole; UNPLUG
# unlinked /volumes/<leaf>/UNPLUG.TMP even when its own create had failed; FATREPLACE unlinked DST.TXT and
# SRC.TXT. The rule since: a fixture works in a fresh folder it makes by exclusive create
# (`fs/fixture.rs`, `Fx`), skips when the folder exists, and removes only the names it made. A grep can
# hold the CALL SHAPE of that rule; no behavioural leg can, because the fixture passes either way.
#
# WHAT IT ASSERTS. Over `crates/kernel/src/**.rs`, with comments and string literals stripped: inside a
# FIXTURE FUNCTION, a call of one of the SINKS is a finding unless its argument text names the helper's
# folder (an `fx`/`Fx` token, `fx_prefix`, `fixture_file`/`fixture_drop`), or the (file, function, sink)
# is in `scripts/fixture-unlink.allow` with a reason.
#   FIXTURE FUNCTION: a fn whose name ends `selftest`/`_witness`/`witness_once`, or contains `fixture`,
#   or is the last path segment of a `register("…", path)`, `register_root`, `defer`, `defer_fast` or `defer_polled` in the tree; plus any
#   fn in the SAME FILE that such a fn names bare, called or handed on as a value, at any depth (`tx_clear`, `leg_disk`).
#   SINKS: `.unlink(`, `.remove_dir(`, `.put_file(` (and `.put_file_said(`), `delete_tree(`, `op_delete(`, `trash::empty(`,
#   `empty_counted(`, `empty_trash_now(`, `snapshot_drop(`, `delete_located(`, `unstage(`, and the three that destroy
#   without unlinking: `.rename(` (over a name), `.truncate(` with a path and a size, `write_whole(`.
#   `fs/fixture.rs` itself is the helper and is not scanned.
# THE ALLOW-LIST IS RE-CHECKED EVERY RUN. A row is `file<TAB>function<TAB>sink<TAB>count<TAB>reason`. An empty
# reason is a finding, and so is any count that differs from the calls found: a new call in an allowed
# function is not covered by the old row, and a row whose call is gone does not linger.
#
# WHAT IT DOES NOT SEE. Token level only: a helper in ANOTHER file, a closure handed to `register`, a helper called
# as a method and a raw `.write(` / `.write_all_at(` are outside it, and any mention of `fx` in the call's own
# statement counts as the helper's folder. The census (docs/dev/evidence/wave36-local/fixturesafe/CENSUS.md)
# is the hand reading behind the rows.
#
# THE GUARDED FILE. `tests player` and `tests nle` write fixed names from video/player.rs, which is not edited here; the
# check that none of them is a person's is `tests::call` over the table WRITES in tests.rs. This gate compares the two:
# every upper-case file name and every NLE*/PLAYERFX stem in player.rs's strings must be in the table (or be one of its
# read-only inputs), and every table name must still be in player.rs. Not seen: a listed stem given a new extension, or a
# name built from pieces.
#
# THE BOOT BATTERY. The ring-3 programs of `u7_launcher` (aarch64) and `u9x_launcher` (x86) use fixed names, in a folder of
# their own (`fs/battery.rs`). What holds that is which volume root their code mounts: a fn either of them reaches in its
# own file (any depth, by a bare call) that calls `fat::mount()` instead of `battery::mount()` is a finding, unless it is in
# the allow file with the sink word `fat::mount`. Not seen: a leg in another file (vfs2, FATGROW, LFNMV), and what the
# ring-3 programs themselves are given (`SYS_OPEN` asks `battery::mount_for`).
#
# THE CONTROLS. A scan that matched nothing would read as a clean tree. Controls run over an in-memory synthetic
# file before any verdict, through the same functions the tree goes through: ten MUST fire (a bare unlink, a
# `delete_tree`, `trash::empty()` two same-file calls below a fixture, a sink in a fn with `;` in its signature's array
# types, each of rename / truncate / write_whole, and a fn known only by `register`, `register_root` and
# `defer_polled`), five MUST NOT (the sink in a comment, in a string, through `fx.`, a Vec's `truncate(n)`, in a fn no fixture reaches), and
# four drive the count path (a right row, a second call, a gone call, no row), four the name table and three the battery's mounts. A control that
# misbehaves exits 2: a gate that gave no verdict is not a pass.
#
# Exit: 0 clean, 1 finding(s), 2 no verdict (a control failed or the tree was not found).
# Env: FIXTURE_UNLINK_ALLOW (default scripts/fixture-unlink.allow), FIXTURE_UNLINK_ROOT (default
# crates/kernel/src). Go-red: plant `let _ = mt.unlink("/X", K);` in any `*_selftest` -> rc=1.
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WS="$(dirname "$HERE")"
ROOT="${FIXTURE_UNLINK_ROOT:-$WS/crates/kernel/src}"
ALLOW="${FIXTURE_UNLINK_ALLOW:-$HERE/fixture-unlink.allow}"
python3 - "$ROOT" "$ALLOW" <<'PY'
import os, re, sys
root, allow_path = sys.argv[1], sys.argv[2]
SINKS = [r'\.unlink\(', r'\.remove_dir\(', r'\.put_file(?:_said)?\(', r'\bdelete_tree\(', r'\bop_delete\(',
         r'\btrash::empty\(', r'\bempty_counted\(', r'\bempty_trash_now\(', r'\bsnapshot_drop\(', r'\bdelete_located\(', r'\bunstage\(',
         r'\.rename\(', r'\.truncate\(', r'\bwrite_whole\(']
SINK_RE = re.compile('|'.join(SINKS))
HELPER = re.compile(r'\bfx\b|\bFx\b|\bfx_prefix\b|\bfixture_file\b|\bfixture_drop\b|\bfx\.|\bfxt\b|\bfxd\b')
NAME_FIX = re.compile(r'(selftest$|_witness$|witness_once$|fixture)')

def strip(src, strings=False):
    """Comments and string literals blanked, newlines kept; `strings=True` keeps the literals."""
    out, i, n = [], 0, len(src)
    while i < n:
        c = src[i]
        if src.startswith('//', i):
            j = src.find('\n', i); j = n if j < 0 else j
            out.append(' ' * (j - i)); i = j
        elif src.startswith('/*', i):
            d, j = 1, i + 2
            while j < n and d:
                if src.startswith('/*', j): d += 1; j += 2
                elif src.startswith('*/', j): d -= 1; j += 2
                else: j += 1
            out.append(re.sub(r'[^\n]', ' ', src[i:j])); i = j
        elif c == 'r' and re.match(r'r#*"', src[i:i+8]) and (i == 0 or not (src[i-1].isalnum() or src[i-1] == '_')):
            m = re.match(r'r(#*)"', src[i:]); h = m.group(1); end = src.find('"' + h, i + len(m.group(0)))
            end = n if end < 0 else end + 1 + len(h)
            out.append(src[i:end] if strings else '""' + re.sub(r'[^\n]', ' ', src[i+2:end])); i = end
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == '\\' else 1
            out.append(src[i:j+1] if strings else '"' + re.sub(r'[^\n]', ' ', src[i+1:j]) + '"'); i = j + 1
        elif c == "'":
            m = re.match(r"'(\\.[^']*|[^'\\])'", src[i:])
            if m: out.append("' '" + ' ' * (len(m.group(0)) - 3)); i += len(m.group(0))
            else: out.append(c); i += 1
        else:
            out.append(c); i += 1
    return ''.join(out)

FN_RE = re.compile(r'\bfn\s+([A-Za-z_][A-Za-z0-9_]*)')
def functions(text):
    """(name, body_start, body_end, line) for each fn with a body."""
    fns = []
    for m in FN_RE.finditer(text):
        j = m.end(); depth = 0
        # find the body's opening brace before a `;` at depth 0 (a trait decl has none)
        # (`;` and `{` inside `(…)` / `[…]` are the signature's: an array type `[u8; 4]`, a const default)
        while j < len(text) and (depth or text[j] not in '{;'):
            if text[j] in '([': depth += 1
            elif text[j] in ')]': depth -= 1
            j += 1
        if j >= len(text) or text[j] == ';':
            continue
        k, d = j, 0
        while k < len(text):
            if text[k] == '{': d += 1
            elif text[k] == '}':
                d -= 1
                if d == 0: break
            k += 1
        fns.append((m.group(1), j, k, text.count('\n', 0, m.start()) + 1))
    return fns

def top_comma(args):
    d = 0
    for c in args:
        if c in '([{': d += 1
        elif c in ')]}': d -= 1
        elif c == ',' and d == 0: return True
    return False

def innermost(fns, pos):
    best = None
    for f in fns:
        if f[1] <= pos <= f[2] and (best is None or f[1] > best[1]):
            best = f
    return best

def reached(text, fns, seed):
    """`seed` and, at every depth, the same-file fns it reaches by a bare call (`name(…)` or `module::name(…)`, not a method)."""
    names, got = {f[0] for f in fns}, set(seed)
    while True:
        called = set()
        for f in fns:
            if f[0] in got:
                for c in re.finditer(r'(?:(?<![.:\w])|(?<![\w:])(?:[a-z_][a-z0-9_]*::)+)([a-z_][a-z0-9_]*)\s*[(,)]', text[f[1]:f[2]]):
                    if c.group(1) in names and c.group(1) not in got:
                        called.add(c.group(1))
        if not called:
            return got
        got |= called

BATTERY = {'u7_launcher', 'u9x_launcher'}  # the two arches' boot batteries, by the fn that opens the folder
ROOT_MOUNT = re.compile(r'\bfat::mount\(\)')
def battery_scan(files):
    """A boot battery's fn (any depth, same file) that mounts the volume's own ROOT instead of `battery::mount()`."""
    found = []
    for rel, src in files.items():
        if not any('fn %s(' % b in src for b in BATTERY):
            continue
        text = strip(src); fns = functions(text)
        got = reached(text, fns, BATTERY & {f[0] for f in fns})
        for m in ROOT_MOUNT.finditer(text):
            f = innermost(fns, m.start())
            if f and f[0] in got:
                found.append((rel, f[0], 'fat::mount', text.count('\n', 0, m.start()) + 1))
    return found

def scan(files, registered):
    """files: {rel: text}. Returns [(rel, fn, sink, line)] for sink calls in fixture functions not via the helper."""
    found = []
    for rel, src in files.items():
        if rel.endswith('fs/fixture.rs'):
            continue
        text = strip(src)
        fns = functions(text)
        fixture = {f[0] for f in fns if NAME_FIX.search(f[0]) or f[0] in registered}
        fixture = reached(text, fns, fixture)
        for m in SINK_RE.finditer(text):
            f = innermost(fns, m.start())
            if f is None or f[0] not in fixture:
                continue
            # the call's own statement: from the sink back to the statement start, forward to `;` or `{`
            s = max(text.rfind(';', 0, m.start()), text.rfind('{', 0, m.start()), text.rfind('}', 0, m.start())) + 1
            e = m.end(); d = 1
            while e < len(text) and d:
                if text[e] == '(': d += 1
                elif text[e] == ')': d -= 1
                e += 1
            stmt = text[s:e]
            # a volume's truncate takes a path and a size; `v.truncate(n)` on a Vec or String has one argument
            if m.group(0) == '.truncate(' and not top_comma(text[m.end():e - 1]):
                continue
            if HELPER.search(stmt):
                continue
            sink = m.group(0).lstrip('.').rstrip('(').split('::')[-1]
            found.append((rel, f[0], sink, text.count('\n', 0, m.start()) + 1))
    return found

REG = re.compile(r'\b(?:register|register_root|defer|defer_fast|defer_polled)\s*\(\s*"[^"]*"\s*,\s*([A-Za-z_][A-Za-z0-9_:]*)')
def registered_in(files):
    return {m.group(1).split('::')[-1] for src in files.values() for m in REG.finditer(src)}

def judge(found, allow):
    """allow: {(rel, fn, sink): [row line, hits, want, [lines]]}. The findings: an unlisted sink, or a row whose count is wrong."""
    out = []
    for rel, fn, sink, line in found:
        k = (rel, fn, sink)
        if k in allow:
            allow[k][1] += 1; allow[k][3].append(line)
            continue
        out.append('%s:%d: fixture fn `%s` calls `%s`, not through fs::fixture::Fx / fs::battery (allow-list it with a reason, or use the helper)' % (rel, line, fn, sink))
    for k, (n, hits, want, lines) in allow.items():
        if hits != want:
            out.append('%s:%d: fixture fn `%s` calls `%s` %d time(s) (lines %s), %s:%d allows %d' % (k[0], lines[-1] if lines else 0, k[1], k[2], hits, ','.join(map(str, lines)) or '-', os.path.basename(allow_path), n, want))
    return out

# tests.rs WRITES against the names in the guarded file those fixtures live in.
READS = {'TEST.WAV', 'TEST.OGG', 'TEST.OPUS', 'TEST.AAC', 'TEST.MP4', 'TEST.WEBM'}  # inputs player.rs only opens
FILE_RE = re.compile(r'(?<![A-Za-z0-9_])([A-Z][A-Z0-9]*\.(?:WAV|MP3|OGG|OPUS|AAC|MP4|MKV|WEBM|EDL|TXT|TMP|PNG))(?![A-Za-z0-9_])')
STEM_RE = re.compile(r'(?<![A-Za-z0-9_])((?:NLE|PLAYERFX)[A-Z0-9]+|PLAYERFX)(?![A-Za-z0-9_])')
def names_check(tests_src, player_src):
    m = re.search(r'const WRITES:[^=]*=\s*\[(.*?)\n\];', strip(tests_src, True), re.S)
    if not m: return ['tests.rs: the WRITES table was not found']
    table = set(FILE_RE.findall(m.group(1)))
    lits = ' '.join(re.findall(r'"((?:[^"\\]|\\.)*)"', strip(player_src, True)))
    files = set(FILE_RE.findall(lits)) - READS
    stems = set(STEM_RE.findall(lits)) | {f.split('.')[0] for f in files}
    out = ['video/player.rs names `%s`, which tests.rs WRITES does not list' % f for f in sorted(files - table)]
    have = {t.split('.')[0] for t in table}
    out += ['video/player.rs names `%s`, and tests.rs WRITES lists no file of that stem' % x for x in sorted(stems - have) if x not in {f.split('.')[0] for f in files - table}]
    out += ['tests.rs WRITES lists `%s`, which video/player.rs does not name' % t for t in sorted(table) if t.split('.')[0] not in stems]
    return out

B = 'fn u7_launcher(c: usize) { leg_a(c); }\nfn leg_a(c: usize) { let fs = crate::fs::fat::mount(); }\nfn leg_b() { let _ = crate::fs::fat::mount(); }\n'
batt = [('a root mount', B, 1), ('the folder', B.replace('fat::mount(); }', 'battery::mount(); }'), 0), ('a leg not reached', B.replace('leg_a(c); }', '}'), 0)]
# ---- controls --------------------------------------------------------------------------------------------
CTRL = '''
fn bare_selftest() { let _ = mt.unlink("/A", K); }
fn tree_witness() { let _ = ops::delete_tree(&p); }
fn helper_clear() { let _ = crate::fs::trash::empty(); }
fn helper_mid() { helper_clear(); }
fn calls_selftest() { helper_mid(); }
fn comment_selftest() { // mt.unlink("/B", K);
}
fn string_selftest() { serial_println!("mt.unlink(x)"); }
fn helper_selftest() { let _ = mt.unlink(&fx.at("C"), K); }
fn product_path() { let _ = mt.unlink("/D", K); }
fn array_leg(b: &[[u8; 4]; 2], n: (u8, [u8; 3])) -> [u8; 2] { let _ = mt.unlink("/E", K); [0; 2] }
fn array_selftest() { array_leg(&x, y); }
fn rename_selftest() { let _ = mt.rename("/F", "/G", K); }
fn truncate_selftest() { let _ = mt.truncate("/H", 0, K); }
fn vec_selftest() { v.truncate(f(a, b)); }
fn whole_selftest() { let _ = trash::write_whole(&mt, "/I", b""); }
fn by_register() { let _ = mt.unlink("/J", K); }
fn by_root() { let _ = mt.unlink("/K", K); }
fn by_polled() { let _ = mt.unlink("/L", K); }
fn wire() { register("j", by_register); register_root("k", m::by_root); defer_polled("l", by_polled); }
'''
CTRL_FILES = {'ctrl.rs': CTRL}
ctrl = scan(CTRL_FILES, registered_in(CTRL_FILES))
got = {(fn, sink) for (_, fn, sink, _) in ctrl}
want_fire = {('bare_selftest', 'unlink'), ('tree_witness', 'delete_tree'), ('helper_clear', 'empty'), ('array_leg', 'unlink'),
             ('rename_selftest', 'rename'), ('truncate_selftest', 'truncate'), ('whole_selftest', 'write_whole'),
             ('by_register', 'unlink'), ('by_root', 'unlink'), ('by_polled', 'unlink')}
bad = []
for w in sorted(want_fire):
    if w not in got: bad.append('MUST FIRE did not: %s %s' % w)
must_not = ('comment_selftest', 'string_selftest', 'helper_selftest', 'vec_selftest', 'product_path')
for fn in must_not:
    if any(g[0] == fn for g in got): bad.append('MUST NOT fired: %s' % fn)
# the count path: the same calls against rows that are all right (clean), one short, and one whose call is gone
one = [f for f in ctrl if f[1] == 'bare_selftest']
counts = [('right', {('ctrl.rs', 'bare_selftest', 'unlink'): 1}, one, 0), ('a second call', {('ctrl.rs', 'bare_selftest', 'unlink'): 1}, one + one, 1),
          ('a gone call', {('ctrl.rs', 'bare_selftest', 'unlink'): 1}, [], 1), ('no row', {}, one, 1)]
for name, rows, calls, want in counts:
    if len(judge(calls, {k: [1, 0, v, []] for k, v in rows.items()})) != want: bad.append('COUNT CONTROL wrong: %s' % name)
T = 'const WRITES: [(&str, &[&str]); 1] = [\n    ("p", &["PLAYERFX.WAV", "NLEFXA.MP4"]),\n];'
P = '// "NLEOLD.MP4"\nput("/home/PLAYERFX.WAV"); r("NLEFXA"); open("TEST.WAV");'
names = [('a match', P, 0), ('a new file name', P + 'put("{}/OTHER.EDL");', 1), ('a new stem', P + 'leg("NLEFXZ");', 1), ('a name gone', P.replace('NLEFXA', 'x'), 1)]
for name, src, want in names:
    if len(names_check(T, src)) != want: bad.append('NAMES CONTROL wrong: %s' % name)
for name, src, want in batt:
    if len(battery_scan({'b.rs': src})) != want: bad.append('BATTERY CONTROL wrong: %s' % name)
n_ctrl = len(want_fire) + len(must_not) + len(counts) + len(names) + len(batt)
if bad:
    for b in bad: print('fixture-unlink: CONTROL FAILED — ' + b)
    print('fixture-unlink: NO VERDICT (rc=2)')
    sys.exit(2)

# ---- the tree --------------------------------------------------------------------------------------------
if not os.path.isdir(root):
    print('fixture-unlink: no tree at %s — NO VERDICT (rc=2)' % root); sys.exit(2)
files = {}
for d, _, fs in os.walk(root):
    for f in fs:
        if f.endswith('.rs'):
            p = os.path.join(d, f)
            files[os.path.relpath(p, root)] = open(p, encoding='utf-8', errors='replace').read()
found = scan(files, registered_in(files)) + battery_scan(files)

allow, findings = {}, []
try:
    for n, line in enumerate(open(allow_path), 1):
        if not line.strip() or line.lstrip().startswith('#'):
            continue
        cols = line.rstrip('\n').split('\t')
        if len(cols) < 5 or not cols[3].isdigit() or not cols[4].strip():
            findings.append('%s:%d: allow-list row has no count or no reason: %s' % (os.path.basename(allow_path), n, line.strip()))
            continue
        allow[(cols[0], cols[1], cols[2])] = [n, 0, int(cols[3]), []]
except FileNotFoundError:
    print('fixture-unlink: allow-list %s missing — NO VERDICT (rc=2)' % allow_path); sys.exit(2)
findings += judge(found, allow)
if 'video/player.rs' in files or 'tests.rs' in files:
    findings += names_check(files.get('tests.rs', ''), files.get('video/player.rs', ''))
print('fixture-unlink: controls %d/%d; %d fixture sink calls, %d allow-listed, %d finding(s)' % (n_ctrl, n_ctrl, len(found), sum(v[1] for v in allow.values()), len(findings)))
for f in findings:
    print('fixture-unlink: FINDING ' + f)
sys.exit(1 if findings else 0)
PY
