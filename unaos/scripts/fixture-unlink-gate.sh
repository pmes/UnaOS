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
#   or is the last path segment of a `register("…", path)` / `defer…("…", path)` in the tree; plus any
#   fn in the SAME FILE that such a fn names bare, called or handed on as a value, at any depth (`tx_clear`, `leg_disk`).
#   SINKS: `.unlink(`, `.remove_dir(`, `.put_file(`, `delete_tree(`, `op_delete(`, `trash::empty(`,
#   `empty_counted(`, `empty_trash_now(`, `snapshot_drop(`, `delete_located(`, `unstage(`.
#   `fs/fixture.rs` itself is the helper and is not scanned.
# THE ALLOW-LIST IS RE-CHECKED EVERY RUN. A row is `file<TAB>function<TAB>sink<TAB>count<TAB>reason`. An empty
# reason is a finding, and so is any count that differs from the calls found: a new call in an allowed
# function is not covered by the old row, and a row whose call is gone does not linger.
#
# WHAT IT DOES NOT SEE. Token level only: a helper in ANOTHER file, a closure handed to `register`, a rename
# over a name, a truncate, a raw `.write(`, and the witness-only ring-3 boot batteries (`*_launcher`, `*_run`,
# `*_cleanup` in both syscall.rs) are outside it, and any mention of `fx` in the call's own
# statement counts as the helper's folder. The census (docs/dev/evidence/wave36-local/fixturesafe/CENSUS.md)
# is the hand reading behind the rows.
#
# THE CONTROLS. A scan that matched nothing would read as a clean tree. Seven controls run over an
# in-memory synthetic file before any verdict: three MUST fire (a bare unlink in a `_selftest`, a
# `delete_tree` in a `_witness`, `trash::empty()` two same-file calls below a fixture) and four MUST
# NOT (the sink in a comment, in a string, through `fx.`, in a fn no fixture reaches). A control that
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
SINKS = [r'\.unlink\(', r'\.remove_dir\(', r'\.put_file\(', r'\bdelete_tree\(', r'\bop_delete\(',
         r'\btrash::empty\(', r'\bempty_counted\(', r'\bempty_trash_now\(', r'\bsnapshot_drop\(', r'\bdelete_located\(', r'\bunstage\(']
SINK_RE = re.compile('|'.join(SINKS))
HELPER = re.compile(r'\bfx\b|\bFx\b|\bfx_prefix\b|\bfixture_file\b|\bfixture_drop\b|\bfx\.|\bfxt\b|\bfxd\b')
NAME_FIX = re.compile(r'(selftest$|_witness$|witness_once$|fixture)')

def strip(src):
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
            out.append('""' + re.sub(r'[^\n]', ' ', src[i+2:end])); i = end
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == '\\' else 1
            out.append('"' + re.sub(r'[^\n]', ' ', src[i+1:j]) + '"'); i = j + 1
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
        while j < len(text) and text[j] not in '{;':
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

def innermost(fns, pos):
    best = None
    for f in fns:
        if f[1] <= pos <= f[2] and (best is None or f[1] > best[1]):
            best = f
    return best

def scan(files, registered):
    """files: {rel: text}. Returns [(rel, fn, sink, line)] for sink calls in fixture functions not via the helper."""
    found = []
    for rel, src in files.items():
        if rel.endswith('fs/fixture.rs'):
            continue
        text = strip(src)
        fns = functions(text)
        names = {f[0] for f in fns}
        fixture = {f[0] for f in fns if NAME_FIX.search(f[0]) or f[0] in registered}
        # every depth: the same-file fns a fixture reaches by a bare call (`name(…)` or `module::name(…)`, not a method)
        while True:
            called = set()
            for f in fns:
                if f[0] in fixture:
                    for c in re.finditer(r'(?:(?<![.:\w])|(?<![\w:])(?:[a-z_][a-z0-9_]*::)+)([a-z_][a-z0-9_]*)\s*[(,)]', text[f[1]:f[2]]):
                        if c.group(1) in names and c.group(1) not in fixture:
                            called.add(c.group(1))
            if not called:
                break
            fixture |= called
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
            if HELPER.search(stmt):
                continue
            sink = m.group(0).lstrip('.').rstrip('(').split('::')[-1]
            found.append((rel, f[0], sink, text.count('\n', 0, m.start()) + 1))
    return found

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
'''
got = {(fn, sink) for (_, fn, sink, _) in scan({'ctrl.rs': CTRL}, set())}
want_fire = {('bare_selftest', 'unlink'), ('tree_witness', 'delete_tree'), ('helper_clear', 'empty')}
bad = []
for w in sorted(want_fire):
    if w not in got: bad.append('MUST FIRE did not: %s %s' % w)
for fn in ('comment_selftest', 'string_selftest', 'helper_selftest', 'product_path'):
    if any(g[0] == fn for g in got): bad.append('MUST NOT fired: %s' % fn)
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
registered = set()
REG = re.compile(r'\b(?:register|defer|defer_fast)\s*\(\s*"[^"]*"\s*,\s*([A-Za-z_][A-Za-z0-9_:]*)')
for src in files.values():
    for m in REG.finditer(src):
        registered.add(m.group(1).split('::')[-1])
found = scan(files, registered)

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
for rel, fn, sink, line in found:
    k = (rel, fn, sink)
    if k in allow:
        allow[k][1] += 1; allow[k][3].append(line)
        continue
    findings.append('%s:%d: fixture fn `%s` calls `%s` on a path not made by fs::fixture::Fx (allow-list it with a reason, or use Fx)' % (rel, line, fn, sink))
for k, (n, hits, want, lines) in allow.items():
    if hits != want:
        findings.append('%s:%d: fixture fn `%s` calls `%s` %d time(s) (lines %s), %s:%d allows %d' % (k[0], lines[-1] if lines else 0, k[1], k[2], hits, ','.join(map(str, lines)) or '-', os.path.basename(allow_path), n, want))
print('fixture-unlink: controls 7/7; %d fixture sink calls, %d allow-listed, %d finding(s)' % (len(found), sum(v[1] for v in allow.values()), len(findings)))
for f in findings:
    print('fixture-unlink: FINDING ' + f)
sys.exit(1 if findings else 0)
PY
