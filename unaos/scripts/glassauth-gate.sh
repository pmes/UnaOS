#!/usr/bin/env bash
# CHARTER: Kernel — a host gate of `unaos/arroyo` (GATES_SET row `glassauth`); no kernel line.
# GLASSAUTH gate — QUARRYPRINCIPAL C8 (LEDGER SR10298). What a person does on the desktop or types in a shell reaches files
# through `fs::pathauth::Actor`, as that person. This gate reads every line of the desktop (`video/**`), the shell, the
# sound player, the Trash (`fs/trash.rs`) and the default apps (`fs/assoc.rs`; both since review R7) for a road that carries the KERNEL's authority instead, and holds each one to a row, with a reason, of
# `scripts/glassauth-allow.txt`:   <path>|<fn>|<token>|<count>|<reason>
# Red (exit 1): a hit with no row; a row whose count differs, whose reason is empty, or that matches nothing; nothing read.
#   glassauth-gate.sh            the gate          glassauth-gate.sh --seed    the current hits as rows (reasons kept)
# `use` lines count (charged to `<module>`), so an alias is seen where it is made. NOT seen: a function under `fs/` that
# takes a path and reads inside; a macro defined outside the scope; a principal spelled at run time. Review is the guard.
exec python3 -I - "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)" "$@" <<'PY'
import os, re, sys
root, args = sys.argv[1], sys.argv[2:]
src = os.path.join(root, 'crates/kernel/src')
allow = os.path.join(root, 'scripts/glassauth-allow.txt')
TOKENS = [
    ('table', r'\b(?:vfs_mount_table|MountTable)\b'),
    ('principal', r'\b(?:SHELL_PRINCIPAL|KERNEL_PRINCIPAL|KERNEL_RECORDER)\b|"kernel"'),
    ('Actor::kernel', r'\bActor\s*::\s*kernel\b'),
    ('fat-mount', r'\b(?:mount_source|mount_program_source|mount_bound_handle|nsgen_mock_table)\b|\bfat::mount\w*'),
    ('attr-door', r'\bdo_(?:stat|get|set|list|query)\b'),
    ('unafs', r'\bwith_unafs\w*|\bunafs::(?:versions|read_version|restore_version|snapshot_read)\b'),
    ('type-of', r'(?<![.\w])(?:type_of|opener_for)\s*\('),
    ('read_all', r'(?<![.\w])read_all\s*\('),
    ('export::start', r'\bexport::start\s*\('),
    ('fixture-mark', r'\bFixtureMark\b'),
    ('glob', r'^\s*(?:pub(?:\([a-z]+\))?\s+)?use\s+crate::(?:fs|shell)\S*::\*'),
]
TOKENS = [(n, re.compile(p)) for n, p in TOKENS]
# Under `fs/` every function takes the mount table by its type: there the tokens are the principal, the kernel's handle and a
# table made in place, and a `let`/`const` that renames the principal counts where it is made.
FS_FILES = ['fs/trash.rs', 'fs/assoc.rs']
FS_TOKENS = [(n, re.compile(p)) for n, p in [
    ('table', r'\bvfs_mount_table\b'),
    ('principal', r'\b(?:SHELL_PRINCIPAL|KERNEL_PRINCIPAL|KERNEL_RECORDER)\b|"kernel"'),
    ('Actor::kernel', r'\bActor\s*::\s*kernel\b'),
    ('Actor::upkeep', r'\bActor\s*::\s*upkeep\b'),
]]
BARE_START = re.compile(r'(?<![.\w:])start\(')
FN = re.compile(r'\bfn\s+(\w+)')

def code(line):
    """The line without its trailing `//` comment (one that is not inside a string)."""
    line = line.replace("'\"'", "' '").replace("'\\\"'", "' '").replace('\\\\', '  ').replace('\\"', '  ')
    inside = False
    for i, c in enumerate(line):
        if c == '"':
            inside = not inside
        elif c == '/' and not inside and line[i:i + 2] == '//':
            return line[:i]
    return line

files = [os.path.join(src, f) for f in ['shell.rs', 'drivers/hda_play.rs'] + FS_FILES]
for d, _, names in os.walk(os.path.join(src, 'video')):
    files += [os.path.join(d, n) for n in names if n.endswith('.rs')]
hits, where, lines = {}, {}, 0
for f in sorted(files):
    if not os.path.exists(f):
        continue
    rel, cur = os.path.relpath(f, src), '<module>'
    toks = FS_TOKENS if rel in FS_FILES else TOKENS + ([('bare-start', BARE_START)] if rel == 'video/export.rs' else [])
    for n, raw in enumerate(open(f, encoding='utf-8', errors='replace'), 1):
        lines += 1
        if raw.startswith('}'):
            cur = '<module>'
        t = code(raw)
        fns = [(m.start(), m.group(1)) for m in FN.finditer(t)]
        for name, rx in toks:
            for m in rx.finditer(t):
                at = ([x for p, x in fns if p < m.start()] or [cur])[-1]
                k = (rel, at, name)
                hits[k] = hits.get(k, 0) + 1
                where.setdefault(k, []).append(n)
        if fns:
            cur = fns[-1][1]
rows, bad = {}, []
if os.path.exists(allow):
    for n, l in enumerate(open(allow, encoding='utf-8'), 1):
        l = l.rstrip('\n')
        if not l or l.startswith('#'):
            continue
        p = l.split('|', 4)
        if len(p) != 5 or not p[3].isdigit():
            bad.append(f'glassauth-allow.txt:{n}: not <path>|<fn>|<token>|<count>|<reason>: {l}')
            continue
        rows[tuple(p[:3])] = (int(p[3]), p[4].strip(), n)
if '--seed' in args:
    for k in sorted(hits):
        print('|'.join(k) + f'|{hits[k]}|' + (rows[k][1] if k in rows else ''))
    sys.exit(0)
for k in sorted(hits):
    at = ','.join(map(str, where[k]))
    if k not in rows:
        bad.append(f'{k[0]}:{at}: `{k[1]}` reaches files with the kernel\'s authority ({k[2]} x{hits[k]}) and has no row')
    elif rows[k][0] != hits[k]:
        bad.append(f'{k[0]}:{at}: `{k[1]}` {k[2]} x{hits[k]}, its row says {rows[k][0]}')
for k, (_, why, n) in rows.items():
    if not why:
        bad.append(f'glassauth-allow.txt:{n}: {"|".join(k)} has no reason')
    if k not in hits:
        bad.append(f'glassauth-allow.txt:{n}: {"|".join(k)} matches nothing: delete the row')
if lines == 0:
    bad.append(f'nothing read under {src} (control)')
if bad:
    print(f'❌ glassauth gate: {len(bad)} finding(s). Use fs::pathauth::Actor::person() (or for_line() in a shell verb).')
    print('\n'.join('  ' + b for b in bad))
    sys.exit(1)
print(f'✅ glassauth gate: files={len(files)} lines={lines} kernel-authority roads={len(hits)}, each with its reason')
PY
