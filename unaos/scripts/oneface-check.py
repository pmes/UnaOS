#!/usr/bin/env python3
# oneface-check.py — GATE-ONEFACE: an app's behaviour has ONE home, its no_std face core (GATEONEFACE, LEDGER SR1302).
#
# WHY. docs/dev/evidence/wave36-seat/ONE-STRIA-PLAN.md "Why no gate caught it": Stria's key table, help rows and note
# wording were written a second time in the kernel's video/vplay.rs (gone since STRIACUT SR10301) (EDIT_KEYS, TRANSPORT_KEYS, JUMP_WORDS, the help
# rows, the `edit_*_note` family) beside the host face handlers/stria/src/nle_face.rs, and they drifted (`(` / `)`,
# `A`, `E` mean different things on the two faces). charter-check reads that a CHARTER line exists, never that it is
# true; arch-check, attrkeys, verbs and GATE-FAMILY each look at something else. Nothing refused the second home.
#
# HOW. scripts/oneface.registry names each app: its ONE face core (a crate path, or `owed` when the core is not built
# yet), the CODEX handler its kernel files charter, its territory outside the kernel (`scope`), the face modules the
# kernel may not name (`face`), and its WORDS: the identifiers of its key / help tables and note fns, one row per
# feature (aliases on the row; a `*` is any run of [A-Za-z0-9_]). A `distinct` row is a word the census at the row's
# landing found declared nowhere else in the kernel; a `word` row is a generic name that needs the app tie. A DECLARATION is `const NAME:`, `static NAME:`,
# `fn name` or (SR1414) `struct|enum|union|trait|type Name` in CODE (comments and string literals stripped by tools/neutral-check.py's `lex`, imported, not copied).
#   rule 1 (kernel)  no kernel file declares a `distinct` word; a file under crates/kernel/src that charters the app
#                    or names its core crate declares no `word` either: `oneface|<file>|<NAME>`; and no kernel file names a face module in code (an identifier) or
#                    in a string (a `/` path: `#[path]`, `include!`): `oneface|<file>|face:<face>`
#   rule 2 (rings)   in the app's scope, a word is declared only in its core: core = a crate path -> every declaration
#                    outside the core is `oneface|<file>|<NAME>`; core = owed -> a feature declared in two or more
#                    crates (the nearest Cargo.toml) has every declaration as a finding
#   rule 3 (types)   ONEFACE-STRUCTS (LEDGER SR1414): a built core's own PUBLIC types (`pub struct|enum|union|trait|type` in
#                    its src/, test files out) are its vocabulary too: a type of one of those names declared in the app's
#                    scope outside the core, or in a kernel file tied to the app, is `oneface|<file>|<Name>` (a `type` only
#                    when `pub`: an associated type in an `impl … for` is a binding, not a declaration). A face type that
#                    only SHARES a name is a registry `samename` row (`<file>:<Name>`, with what the face type is); a
#                    samename row whose declaration is gone is STALE (delete the row). No `impl` rule: an inherent impl is
#                    on its own crate's type (rule 3 sees it), a trait impl's behaviour is its fns (DECL sees them).
# Today's findings are the BASELINE (scripts/oneface.baseline, each row with its plan step after `  #`): a baselined key
# passes, a NEW key fails, a baselined key that no longer matches fails as STALE (delete the row): SHRINK-ONLY.
#
# CONTROLS (exit 2, NO verdict): the lexer imports; the registry parses (every app has a core, a charter, a scope and a
# word; every scope path and a non-owed core exist); the kernel scope enumerates >= 200 files and the scanner reads
# >= 1000 declarations in it (a broken declaration pattern reads none); the baseline parses; --selftest (run first)
# drives an in-memory fixture (no temp dir): a planted table red per rule, its controls green.
#
# WHAT IT DOES NOT DO. (1) It does not catch a table copied under a new name outside the registry: the registry is the
# vocabulary, and a renamed copy is a registry row the gate cannot write for itself. (2) It does not catch a capability
# built in ONE face only with no counterpart: absence is not duplication (the day this gate was ordered, 4225 host-only
# browser lines against 0 in the ring-3 app would have produced no finding). Owed ONEFACE-ABSENCE: a mechanical rule
# needs a declared map from each face's entry points to the core and a census of the host face's features with no
# core or ring-3 counterpart, held to a shrink-only baseline like this one.
#
# usage: oneface-check.py [--selftest] [--emit-baseline] [<unaos dir>]   exit 0 clean · 1 new or stale · 2 control
import fnmatch, importlib.util, os, re, sys

KERNEL = os.path.join('unaos', 'crates', 'kernel', 'src')
DECL = re.compile(r'\b(?:(?:const|static)\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*:|fn\s+([A-Za-z_][A-Za-z0-9_]*)|(?:struct|enum|union|trait|type)\s+([A-Za-z_][A-Za-z0-9_]*))')
# ONEFACE-STRUCTS (SR1414): a type declaration, `pub` or not (rule 3); `pub(crate)` is not the public API
TYPE = re.compile(r'(?<![A-Za-z0-9_])(pub\s+)?(struct|enum|union|trait|type)\s+([A-Za-z_][A-Za-z0-9_]*)')
IDENT = re.compile(r'[A-Za-z_][A-Za-z0-9_]*')
CHARTER = re.compile(r'CHARTER:\s*([^—|\n-]+?)\s*(?:—|--|-|\|)')


def lexer(repo):
    p = os.path.join(repo, 'tools', 'neutral-check.py')
    spec = importlib.util.spec_from_file_location('neutral_check', p)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m.lex


class Bad(Exception):
    pass


def parse_registry(text):
    """{app: {'core', 'charter', 'scope': [..], 'face': [..], 'words': [[name, alias..], ..]}} from the registry text."""
    apps = {}
    for n, line in enumerate(text.split('\n'), 1):
        line = line.split('#', 1)[0].strip()
        if not line:
            continue
        c = [x.strip() for x in line.split('|')]
        if len(c) != 3 or not all(c):
            raise Bad(f'registry line {n}: want `app | field | value`, got {line!r}')
        app, field, val = c
        a = apps.setdefault(app, {'core': None, 'charter': None, 'scope': [], 'face': [], 'words': [], 'distinct': [], 'samename': []})
        if field in ('core', 'charter'):
            if a[field] is not None:
                raise Bad(f'registry line {n}: {app} has two `{field}` rows')
            a[field] = val
        elif field in ('scope', 'face'):
            a[field] += val.split()
        elif field == 'samename':  # ONEFACE-STRUCTS (SR1414): `<file>:<Name>`, a face type that only shares a core type's name
            for v in val.split():
                if v.count(':') != 1 or not all(v.split(':')):
                    raise Bad(f'registry line {n}: samename wants `<file>:<Name>`, got {v!r}')
                a['samename'].append(tuple(v.split(':')))
        elif field in ('word', 'distinct'):
            a['words'].append(val.split())
            a.setdefault('distinct', []).append(field == 'distinct')
        else:
            raise Bad(f'registry line {n}: unknown field {field!r}')
    if not apps:
        raise Bad('registry names no app')
    for app, a in apps.items():
        for f in ('core', 'charter'):
            if not a[f]:
                raise Bad(f'registry: {app} has no `{f}` row')
        if not a['scope'] or not a['words']:
            raise Bad(f'registry: {app} needs a `scope` and at least one `word` or `distinct` row')
    return apps


def match_word(a, name):
    """The index of the app's word row that `name` matches, else None."""
    for i, row in enumerate(a['words']):
        if any(fnmatch.fnmatchcase(name, pat) for pat in row):
            return i
    return None


def facts(text, lex):
    """(declared names, code identifiers, string bodies, the CHARTER owner, type declarations) of one file; a type
    declaration is (kind, name, pub)."""
    decls, idents, strs, types = [], set(), [], []
    for _, kind, body in lex(text):
        if kind == 'code':
            for m in DECL.finditer(body):
                decls.append(m.group(1) or m.group(2) or m.group(3))
            for m in TYPE.finditer(body):
                types.append((m.group(2), m.group(3), bool(m.group(1))))
            idents.update(IDENT.findall(body))
        else:
            strs.append(body)
    head = '\n'.join(text.split('\n')[:40])
    m = CHARTER.search(head)
    return decls, idents, strs, (m.group(1).strip() if m else None), types


def core_types(files, core, lex):
    """ONEFACE-STRUCTS (SR1414): the core's public type names, read from its src/ (files named tests.rs out)."""
    pre = core.rstrip('/') + '/src/'
    names = set()
    for rel, text in files.items():
        if rel.startswith(pre) and os.path.basename(rel) != 'tests.rs':
            names.update(n for _, n, pub in facts(text, lex)[4] if pub)
    return names


def face_types(types):
    """The type declarations rule 3 reads: every struct / enum / union / trait, and a `type` only when `pub`."""
    return [n for k, n, pub in types if k != 'type' or pub]


def core_ident(core):
    return os.path.basename(core.rstrip('/')).replace('-', '_')


def scan(files, crate_of, apps, lex, cores=None):
    """All findings as {key: app}. `files`: {repo-relative path: text}; `crate_of`: path -> crate dir; `cores`: {app: the
    core's public type names} (rule 3; default: read from the core's files in `files`). Returns (findings, kernel files,
    kernel declarations)."""
    keys, nk, nd = {}, 0, 0
    owed_seen = {}  # (app, word row) -> {crate: [(file, name)]}
    if cores is None:
        cores = {app: core_types(files, a['core'], lex) for app, a in apps.items() if a['core'] != 'owed'}
    same = {app: set(a['samename']) for app, a in apps.items()}
    for rel in sorted(files):
        text = files[rel]
        in_kernel = rel.startswith(KERNEL + '/')
        if in_kernel:
            nk += 1
        decls, idents, strs, owner, types = facts(text, lex)
        if in_kernel:
            nd += len(decls)
        for app, a in apps.items():
            if in_kernel:
                for face in a['face']:
                    if ('/' in face and any(face in s for s in strs)) or ('/' not in face and face in idents):
                        keys[f'oneface|{rel}|face:{face}'] = app
                on_app = owner == a['charter'] or (a['core'] != 'owed' and core_ident(a['core']) in idents)
                for name in decls:
                    i = match_word(a, name)
                    if i is not None and (on_app or a['distinct'][i]):
                        keys[f'oneface|{rel}|{name}'] = app
                if on_app:  # rule 3 (SR1414): a kernel file tied to the app declares a type the core owns
                    for name in face_types(types):
                        if name in cores.get(app, ()) and (rel, name) not in same[app]:
                            keys[f'oneface|{rel}|{name}'] = app
                continue
            if not any(rel == s or rel.startswith(s.rstrip('/') + '/') for s in a['scope']):
                continue
            if a['core'] != 'owed' and (rel == a['core'] or rel.startswith(a['core'].rstrip('/') + '/')):
                continue
            for name in face_types(types):  # rule 3 (SR1414): a face type of a name the core's public types own
                if name in cores.get(app, ()) and (rel, name) not in same[app]:
                    keys[f'oneface|{rel}|{name}'] = app
            for name in decls:
                i = match_word(a, name)
                if i is None:
                    continue
                if a['core'] != 'owed':
                    keys[f'oneface|{rel}|{name}'] = app
                else:
                    owed_seen.setdefault((app, i), {}).setdefault(crate_of(rel), []).append((rel, name))
    for (app, _), crates in owed_seen.items():
        if len(crates) >= 2:
            for sites in crates.values():
                for rel, name in sites:
                    keys[f'oneface|{rel}|{name}'] = app
    return keys, nk, nd


def load_baseline(path):
    out = set()
    if not os.path.isfile(path):
        return out
    for n, line in enumerate(open(path, encoding='utf-8'), 1):
        line = line.rstrip('\n')
        if not line or line.startswith('#'):
            continue
        k = line.split('  #')[0].strip()
        if not k.startswith('oneface|') or k.count('|') != 2:
            raise Bad(f'baseline line {n}: unparsable row {line!r}')
        out.add(k)
    return out


def tree(repo, apps, kernel=True):
    """{rel: text} for the kernel scope and every app scope (target/ and dot dirs skipped), and the crate map."""
    files = {}
    tops = ([KERNEL] if kernel else []) + [s for a in apps.values() for s in a['scope']]
    for top in tops:
        p = os.path.join(repo, top)
        if os.path.isfile(p):
            walk = [(os.path.dirname(p), [], [os.path.basename(p)])]
        else:
            walk = os.walk(p)
        for d, dirs, fs in walk:
            dirs[:] = [x for x in dirs if x != 'target' and not x.startswith('.')]
            for f in fs:
                if f.endswith('.rs'):
                    q = os.path.join(d, f)
                    files[os.path.relpath(q, repo)] = open(q, encoding='utf-8', errors='replace').read()
    cache = {}

    def crate_of(rel):
        d = os.path.dirname(rel)
        while d and d not in cache:
            if os.path.isfile(os.path.join(repo, d, 'Cargo.toml')):
                cache[d] = d
                break
            d = os.path.dirname(d)
        return cache.get(d, d)
    return files, crate_of


def verdict(repo, reg_path, base_path, lex, quiet=False, min_files=200, min_decls=1000):
    try:
        apps = parse_registry(open(reg_path, encoding='utf-8').read())
        for app, a in apps.items():
            for s in a['scope'] + ([] if a['core'] == 'owed' else [a['core']]):
                if not os.path.exists(os.path.join(repo, s)):
                    raise Bad(f'registry: {app} names {s}, which is not in the tree')
        base = load_baseline(base_path)
    except (Bad, OSError) as e:
        print(f'ONEFACE: NO VERDICT — {e}')
        return 2
    files, crate_of = tree(repo, apps)
    cores = {}
    for app, a in apps.items():
        if a['core'] != 'owed':
            cf, _ = tree(repo, {app: {'scope': [a['core'].rstrip('/') + '/src']}}, kernel=False)
            cores[app] = core_types(cf, a['core'], lex)
    keys, nk, nd = scan(files, crate_of, apps, lex, cores)
    gone = samename_gone(files, apps, lex)
    if nk < min_files or nd < min_decls:
        print(f'ONEFACE: NO VERDICT — the kernel scope read {nk} files (< {min_files}) or {nd} declarations (< {min_decls})')
        return 2
    per = ' '.join(f'{app}={sum(1 for v in keys.values() if v == app)}' for app in apps)
    new, stale = sorted(set(keys) - base), sorted(base - set(keys))
    for k in new:
        print(f'ONEFACE: NEW   {k}  — the word has a home (its core): use it there, never a second table (a NEW key never gets a baseline row)')
    for k in stale:
        print(f'ONEFACE: STALE {k}  — the second home is gone: delete the baseline row (shrink-only)')
    for app, rel, name in gone:
        print(f'ONEFACE: STALE samename {app} {rel}:{name}  — that face type is gone: delete the registry `samename` row')
    print(f'ONEFACE: apps={len(apps)} {per} files={len(files)} kernel_decls={nd} findings={len(keys)} baseline={len(base)} '
          f'new={len(new)} stale={len(stale) + len(gone)} -> {"FAIL" if new or stale or gone else "PASS"}')
    return 1 if (new or stale or gone) else 0


def samename_gone(files, apps, lex):
    """ONEFACE-STRUCTS (SR1414): the samename rows whose face type is no longer declared in its file (STALE)."""
    out = []
    for app, a in apps.items():
        for rel, name in a['samename']:
            if rel not in files or name not in face_types(facts(files[rel], lex)[4]):
                out.append((app, rel, name))
    return out


FIX_REG = '''stria | core | unaos/libs/media/timeline_core
stria | charter | Stria
stria | scope | handlers/stria
stria | face | nle_face handlers/stria
stria | distinct | EDIT_KEYS
stria | word | KEYS
stria | distinct | edit_*_note
stria | word | WordState
stria | samename | handlers/stria/src/bar.rs:Hit
aether | core | owed
aether | charter | Aether
aether | scope | handlers/aether unaos/crates/user-aether
aether | word | paint_broken_icon broken_icon
aether | word | paint_marker marker_text
'''


def selftest(lex):
    K = KERNEL + '/'
    filler = {f'{K}f{i}.rs': '//! CHARTER: Kernel — wm\npub fn f() {}\n' for i in range(3)}
    base_files = dict(filler, **{
        f'{K}video/keys.rs': '//! CHARTER: Kernel — wm\nconst KEYS: [u8; 1] = [0];\n',  # control: no app tie
        f'{K}video/note.rs': '//! CHARTER: Stria — fulfiller\n// const EDIT_KEYS: [(u8, &str); 1] mentioned in a comment\nconst S: &str = "EDIT_KEYS";\n',
        f'{K}video/link.rs': '//! CHARTER: Kernel — wm\n// stria::nle_face in a comment\npub fn f() {}\n',
        'unaos/libs/media/timeline_core/src/editor.rs': 'pub const KEYS: [(u8, &str); 1] = [(b\'x\', "split")];\n',
        'handlers/stria/src/nle_face.rs': 'pub const KEYS: &[(&str, &str)] = &[("x", "split")];\n',
        'handlers/aether/src/render/mod.rs': 'fn paint_broken_icon() {}\nfn paint_marker() {}\n',
        'unaos/crates/user-aether/src/paint.rs': 'fn broken_icon() {}\n',
        # ONEFACE-STRUCTS (SR1414): the core's public types (rule 3's vocabulary); a private one and a test file's are not
        'unaos/libs/media/timeline_core/src/view.rs': 'pub struct Layout {}\npub enum Answer {}\npub union Clip { a: u8 }\npub trait SourceIndex {}\npub type Facts = u8;\npub enum Hit {}\nstruct Private;\n',
        'unaos/libs/media/timeline_core/src/render/tests.rs': 'pub struct Frames;\n',
        'handlers/stria/src/bar.rs': 'pub enum Hit { Play }\n',  # control: a registered samename
        'handlers/stria/src/sink.rs': 'impl S for F { type Facts = u8; }\nstruct Private;\nstruct Frames;\n',  # controls: an associated type, a core-private name, a core test type
        f'{K}video/fnrow.rs': '//! CHARTER: Kernel — wm\nstruct Layout;\n',  # control: an untied kernel file
    })
    crate = lambda rel: '/'.join(rel.split('/')[:2]) if rel.startswith(('handlers/', 'unaos/crates/user-')) else rel.split('/src/')[0]
    try:
        apps = parse_registry(FIX_REG)
    except Bad:
        return 'the fixture registry does not parse'
    want = {'oneface|handlers/stria/src/nle_face.rs|KEYS', 'oneface|handlers/aether/src/render/mod.rs|paint_broken_icon',
            'oneface|unaos/crates/user-aether/src/paint.rs|broken_icon'}
    got = set(scan(base_files, crate, apps, lex)[0])
    if got != want:
        return f'base fixture: want {sorted(want)}, scanned {sorted(got)}'
    plants = {
        f'{K}video/zz.rs': ('//! CHARTER: Stria — fulfiller\nconst EDIT_KEYS: [(u8, &str); 1] = [(b\'x\', "split")];\n', 'oneface|' + K + 'video/zz.rs|EDIT_KEYS'),
        f'{K}video/zv.rs': ('//! CHARTER: Kernel — wm\nconst EDIT_KEYS: [u8; 0] = [];\n', 'oneface|' + K + 'video/zv.rs|EDIT_KEYS'),  # distinct: untied, still red
        f'{K}video/zu.rs': ('//! CHARTER: Stria — fulfiller\nconst KEYS: [u8; 0] = [];\n', 'oneface|' + K + 'video/zu.rs|KEYS'),  # generic word: tied, red (untied keys.rs: green)
        f'{K}video/zy.rs': ('//! CHARTER: Kernel — wm\nfn edit_size_note(st: &timeline_core::editor::EditorState) {}\n', 'oneface|' + K + 'video/zy.rs|edit_size_note'),
        f'{K}video/zx.rs': ('//! CHARTER: Kernel — wm\nuse crate::stria::nle_face;\n', 'oneface|' + K + 'video/zx.rs|face:nle_face'),
        f'{K}video/zw.rs': ('//! CHARTER: Kernel — wm\n#[path = "../../../../handlers/stria/src/x.rs"] mod x;\n', 'oneface|' + K + 'video/zw.rs|face:handlers/stria'),
        'handlers/stria/src/nle.rs': ('pub static KEYS: [u8; 0] = [];\n', 'oneface|handlers/stria/src/nle.rs|KEYS'),
        'unaos/crates/user-aether/src/chrome.rs': ('fn marker_text() {}\n', None),  # one crate pair: user-aether + aether
        # ONEFACE-STRUCTS (SR1414): a registered word declared as a type (rule 2), and rule 3 per kind, in the rings and a tied kernel file
        'handlers/stria/src/zs.rs': ('struct WordState;\n', 'oneface|handlers/stria/src/zs.rs|WordState'),
        'handlers/stria/src/zt.rs': ('pub struct Layout;\n', 'oneface|handlers/stria/src/zt.rs|Layout'),
        'handlers/stria/src/ze.rs': ('enum Answer {}\n', 'oneface|handlers/stria/src/ze.rs|Answer'),
        'handlers/stria/src/zn.rs': ('union Clip { a: u8 }\n', 'oneface|handlers/stria/src/zn.rs|Clip'),
        'handlers/stria/src/zr.rs': ('trait SourceIndex {}\n', 'oneface|handlers/stria/src/zr.rs|SourceIndex'),
        'handlers/stria/src/zp.rs': ('pub type Facts = u8;\n', 'oneface|handlers/stria/src/zp.rs|Facts'),
        f'{K}video/zk.rs': ('//! CHARTER: Stria — fulfiller\nstruct Layout;\n', 'oneface|' + K + 'video/zk.rs|Layout'),
    }
    for rel, (text, key) in plants.items():
        files = dict(base_files, **{rel: text})
        got = set(scan(files, crate, apps, lex)[0])
        add = {key} if key else {'oneface|unaos/crates/user-aether/src/chrome.rs|marker_text', 'oneface|handlers/aether/src/render/mod.rs|paint_marker'}
        if got != want | add:
            return f'plant {rel}: want {sorted(add)} added, scanned {sorted(got - want)} added, {sorted(want - got)} lost'
    # ONEFACE-STRUCTS (SR1414): a private `type` alias is no declaration rule 3 reads; a samename row whose type is gone is STALE
    got = set(scan(dict(base_files, **{'handlers/stria/src/zq.rs': 'type Facts = u8;\n'}), crate, apps, lex)[0])
    if got != want:
        return f'a private type alias: {sorted(got - want)} added'
    if samename_gone(base_files, apps, lex):
        return f'samename: {samename_gone(base_files, apps, lex)} reported gone while declared'
    if samename_gone(dict(base_files, **{'handlers/stria/src/bar.rs': 'pub fn hit() {}\n'}), apps, lex) != [('stria', 'handlers/stria/src/bar.rs', 'Hit')]:
        return 'samename: a row whose type is gone is not reported STALE'
    # a feature in ONE crate under an owed core is no finding; under a built core the core's own copy is none (base)
    got = set(scan(dict(base_files, **{'handlers/aether/src/render/other.rs': 'fn paint_marker() {}\n'}), crate, apps, lex)[0])
    if got != want:
        return f'owed core, one crate: {sorted(got - want)} added'
    for bad in ('stria | core\n', 'stria | colour | red\n', 'x | word | A\n', ''):
        try:
            parse_registry(bad)
            return f'registry {bad!r} parsed'
        except Bad:
            pass
    return None


def main(argv):
    args = [a for a in argv if not a.startswith('--')]
    unaos = os.path.abspath(args[0] if args else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
    repo = os.path.dirname(unaos)
    reg, base = os.path.join(unaos, 'scripts', 'oneface.registry'), os.path.join(unaos, 'scripts', 'oneface.baseline')
    try:
        lex = lexer(repo)
    except Exception as e:  # noqa: BLE001 — any import failure is a missing control
        print(f'ONEFACE: NO VERDICT — tools/neutral-check.py (the lexer) does not import: {e}')
        return 2
    why = selftest(lex)
    if why:
        print(f'ONEFACE: SELFTEST FAILED — {why}')
        return 2
    if '--selftest' in argv:
        print('ONEFACE selftest: rule 1 (a kernel table, a note fn, a face named in code and by #[path]) and rule 2 (a '
              'second table in the scope; an owed core\'s feature in two crates; a registered word as a struct) red; rule 3 '
              '(a core public type re-declared as struct / enum / union / trait / pub type in the scope, and in a tied kernel '
              'file) red; a comment, a string, an untied kernel KEYS and Layout, the core\'s own table, one crate, a samename '
              'type, an associated type, a private alias, a core-private and a core test type green; a gone samename STALE; '
              'four bad registries refused -> PASS')
        return 0
    if '--emit-baseline' in argv:
        try:
            apps = parse_registry(open(reg, encoding='utf-8').read())
        except (Bad, OSError) as e:
            print(f'ONEFACE: NO VERDICT — {e}')
            return 2
        files, crate_of = tree(repo, apps)
        keys, _, _ = scan(files, crate_of, apps, lex)
        sys.stdout.write(''.join(k + '\n' for k in sorted(keys)))
        return 0
    return verdict(repo, reg, base, lex)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
