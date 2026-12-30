#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# kernelwall-check — GATE-KERNELWALL (LEDGER SR10264; R142: "only kernel stuff goes in the kernel" / "build should go
# red if anything even remotely similar happens with the kernel"). Design of record:
# docs/dev/evidence/wave36-local/kernelwall/DESIGN.md (Round 4 as amended by Rounds 5 and 6). How to merge through it:
# README.md beside it.
#
# WHY. From 4af3f1dca (NLE6, 2026-10-27) a timeline editor was built inside the kernel's Player (video/vplay.rs,
# timeline_core linked into ring 0) beside the ring-3 Stria, and no gate saw it. This gate holds the kernel crate's
# dependencies, its resolution, its files, its build commands and its build environment to ONE registry
# (scripts/kernelwall.registry) and the debt inventory of 2026-12-14 (scripts/kernelwall.seed, frozen: its sha256 is
# SEED_SHA256 below). Every entry is KERNEL (with its reason) or APP-DEBT (with its ring-3 owner and a ruling).
#
# UNIT. Every size is the bytes of a file's text with comments and all whitespace removed (string contents kept). A
# newline count is passed by folding code onto an existing line; this unit is not.
#
# WALLS (each finding prints `RED [tag] …`; every tag has a self-test plant asserting on it):
#   DEPS      the kernel's own resolution (`cargo tree -p unaos-kernel --all-features --target all -e normal,build
#             --offline`): every direct dependency is a `dep` row (crates.io or an in-repo path; a git source or a
#             rename has no row form); a dependency not in the seed cites a ruling whose row names it, or, for a KERNEL
#             one alone, the seat's classification `seat:SR<n>` (below).
#   CLOSURE   every crate of that resolution is a `dep` or `via` row carrying its resolved features; a `via` row not in
#             the seed (as a dependency or in its closure) whose class is APP-DEBT cites a ruling naming it; a KERNEL crate depending on an APP-DEBT crate
#             needs an `edge` row with a ruling naming it; a build script needs build=yes, an in-repo one its sha256.
#             KERNEL path crates carry size= (headroom as KERNEL files; above the seed needs a ledger row naming the
#             crate). APP-DEBT path crates carry size= as a ratchet, grown only by `raise crate:<name>` naming a ledger
#             row that names the crate — except the Stria crates (STRIA_CRATES), which ring-3 Stria grows freely: for
#             those the kernel's resolved features and the set of their items named from kernel files are seeded and
#             may not grow, with no row form.
#             SEAT FORM (SR10309, narrowed by SR10696): that a NEW crate is KERNEL may be the seat's call. A `dep` row of a
#             crate not in the seed may carry `seat:SR<n>` in place of `ruled:R<n>`: a ledger row that is not frozen at the
#             seed and says, for this crate, `<crate>: KERNEL because <reason>`. NEW APP DEBT HAS NO SUCH FORM, crate or
#             file: whoever adds app code to ring 0 cannot admit it by a ledger row of their own; it is red until it is
#             moved out or a ruling of the owner names it. Each KERNEL one prints in MERGE REVIEW.
#   FILES     every file under crates/kernel/src is a `file` row. KERNEL: size= and mods= (module declarations, inline
#             or not). Rowless growth is allowed only while size= is the seed size, up to seed + headroom(seed) with
#             headroom max(1024, min(seed/4, 8192)); a shrink is RED until size= is lowered (no row needed; the lowered
#             size= is the exact limit); a size= above min(seed, the merge-base registry's size=), a mods= above the
#             seed, or a file not in the seed needs ledger=<id>: a ledger row that names the file as a whole path, was
#             not a ledger row at the seed (the frozen id list and its sha256 are seed rows) and is cited by no other
#             registry row. APP-DEBT: ceiling=, a ratchet (a shrink is red until the ceiling is lowered); a MIXED file
#             grows with no row up to headroom(seed) while its ceiling is the seed ceiling; STRIA is hard (no raise
#             row); otherwise growth is a `raise` row naming such a ledger row.
#             WITNESS (SR10433): a self-test that drives app code and is compiled into test images only: `file <f> WITNESS
#             ledger=<id naming it>`. Its one `mod` line must carry a cfg that needs feature "witness" (bare, or a member of
#             a top-level all(..)), no #[path] may reach it, and no file outside such modules may name it; else RED. It has
#             no size and no call counts, for it is in no kernel that ships. No file of the seed can be made one.
#             A new APP-DEBT file cites a ruling naming it. A name of the seed whose code
#             left ring 0 (RETIRED) is a new file when it comes back. A file with no row is app code to every call wall
#             below. DEBT_BASE: the app bytes in the tree, files with no row counted, may not pass what fc731f9a2 had. `group` rows and `total` are the sums, never above the seed.
#   CALLS     in each KERNEL file and each MIXED file (APP-DEBT, split owed): mentions of pure-app kernel modules
#             (`video::vplay`, `video::{vplay}`, `vplay::` once imported, a child named by its parent), of APP-DEBT
#             crates and of aliases an APP-DEBT file re-exports are seeded (mentions=) and only go down, with no row
#             form, raise row or not; the leaf names of pure-app modules where a word can name a module (path position
#             `leaf::` / `::leaf` / `r#leaf`, a `use` tree, an argument of any invocation, in any file, of a crate
#             macro whose body puts a fragment of any type in path position) likewise (tokens=); the set of app names each file names is seeded (mname)
#             and a new name is RED. A `use` glob or alias (`{self as v}` included) of an APP-DEBT module or of a module
#             holding one, an alias or glob of an APP-DEBT crate, a `pub use` of one (brace entries too) and `extern
#             crate X as Y` of one are RED unless seeded as they stand. A #[path] or cfg_attr(path) whose target is an
#             APP-DEBT file is RED unless seeded (module paths take the DECLARED name). Items of MIXED files named from KERNEL files carry an
#             `mitem` row, kernel (with its reason) or app (with its owner): naming an app item from a file not seeded
#             for it, or an item with no row, is RED with no row form but classifying the item. In every non-Stria
#             file, mentions of a Stria crate only go down. One row form admits more mentions or tokens: `repair
#             <MIXED file> mentions=+N tokens=+N ledger=<fresh id>`, for names the file named at the seed; seed plus the
#             repairs must equal the registered counts (an allowance is never stockpiled). Raise,
#             repair, KERNEL registrations above the seed and new kernel items print in a MERGE REVIEW block when they
#             differ from the registry at the merge base (`git merge-base HEAD $UNAOS_KERNELWALL_BASE`, default main; a
#             missing ref or no merge base is NO VERDICT; the seed only when the merge base predates the gate): the gate
#             admits them on a ledger row and cannot judge them. A ledger id a merge-base row cites is refused on a
#             changed row.
#             RE-EXPORTS: a name one app file re-exports from another (`pub use super::x::*` in y, then `y::f`) is a mention of
#             the file that holds it. HOOKS: a function pointer handed to a kernel file (`on_*` / `*_hook` with a `fn(..)`
#             parameter, and the rows of callout.rs) is the app's code in the kernel: every pair (registrar, app file) not in
#             BASE_HOOKS is RED [hook], and a KERNEL or MIXED file that fires a callout names each app file registered on it.
#   INCLUDES  include!/include_str!/include_bytes!/#[path]/#[cfg_attr(.., path)] in code, resolved with realpath:
#             code from outside its crate only as seeded (two on 2026-12-14), size-ratcheted; data from outside, or a
#             non-literal data include, an `include` row; the one non-literal include! allowed is an OUT_DIR file of a
#             build=yes crate. A symlink under kernel/src or in a linked path crate: RED, no row form.
#   MANIFEST  no build.rs / `build =` / [lib]/[[bin]] path in the kernel; no [patch]/[replace]; `.cargo/config` and
#             `.cargo/config.toml` pinned by sha256 in every directory from crates/kernel up to the repo root, present
#             or absent; every unaos/*.json target spec's link keys pinned.
#   BUILD     the kernel cargo commands (arroyo's `cd "$WORKSPACE_DIR/crates/kernel"` blocks, `_cfg_slot_worker`, any
#             cargo command naming crates/kernel or unaos-kernel in arroyo or scripts/*.sh, the builder's kernel Command
#             and every later call on it) are counted and split into words (env prefixes, flags joined with their value,
#             everything after `--` one word); every word is a `buildflag` row, and link-arg/link-args, --extern, -L, -l,
#             wrappers, RUSTC=, linkers and builder arguments that are not literals (but the features list) have no row
#             form (the Pi linker script excepted); a `$VAR` not in the seed has no row form; NIGHTLY_FLAGS and
#             KERNEL_FP_RUSTFLAGS are `buildvar` rows; exports of cargo/rustc variables are `buildenv` rows.
# NAMED OPEN (not seen by this gate): a function pointer stored by a registrar of another shape or name; self-contained app logic in a KERNEL file that names no app code, inside the
# headroom (no row: seen by nothing) or under a ledger row (printed in MERGE REVIEW only); code swapped inside a
# pure-app file at an equal size; method calls on an already-named Stria type, and growth inside any Stria item the
# kernel already names (the item set is held, not the bodies); items of crate roots (lib.rs, main.rs) are not item
# rows; items named only from MIXED files are held by their seeded (file, item) pairs, not classified; the values of
# the seeded `$VAR`s (KERNEL_FEATURES and the rest) are built elsewhere in arroyo; a second version of a registered
# crates.io crate (rows key on name and source); ~/.cargo and the shell environment; crates/bootloader, builder and
# dev-dependencies (ring 0 is the kernel crate).
#
# STRICT: UNAOS_KERNELWALL_STRICT=1 turns every APP-DEBT row present and every raise row RED.
# CONTROLS (exit 2, NO VERDICT, never green): cargo tree / metadata fail offline or take > 60 s; the resolution lacks
# unaos-kernel or holds < 40 crates or < 40 edges; < 200 kernel files, no main.rs or < 20 directories walked; < 3
# manifest tables parsed; < 6 build sites; < 10 edges out of KERNEL crates or < 10 files in KERNEL path crates (the two
# walls that expect zero findings, `edge` and `crate.names`); RULINGS.md, the registry or the seed do not parse; the self-test fails.
# Their counts print on the `controls:` line, so a zero finding is told from a pattern that saw nothing.
#
#   unaos/scripts/kernelwall-check.py [<repo root>]     exit 0 green (debt printed) · 1 RED · 2 NO VERDICT
#   unaos/scripts/kernelwall-check.py --selftest       the fixture alone
import hashlib, json, os, re, shlex, shutil, subprocess, sys, tempfile

SEED_SHA256 = '5fd8f94aa412b6f237fe5f3286f21aefd4f3dbe15b362d90e0146c6d3890c8df'
HARD_OWNERS = {'STRIA'}                     # the media player and editor may only shrink (coordinator ruling 2026-12-14)
STRIA_CRATES = {'audio_core', 'demux_core', 'vp8_core', 'av1_core', 'yuv_core', 'timeline_core', 'h264enc_core', 'h264_core'}
SEED_RULING = 'R142'
# names of the seed whose code had left ring 0 at fc731f9a2: a file there today is new code under an old name
RETIRED = {'video/bezel.rs', 'video/notify.rs', 'video/toast.rs', 'soundopeners.rs', 'video/export.rs', 'video/player.rs', 'video/vplay.rs'}
# the app bytes fc731f9a2 allowed: its ceilings (8485564) and its raise rows (665211). Lower it when debt is paid; never raise it.
DEBT_BASE = 8485564 + 665211
# function pointers of app code already handed to kernel files at fc731f9a2: (registrar, app file). Only shrinks.
BASE_HOOKS = {
    ('fs/fat/replace.rs::on_volume', 'arch/aarch64/syscall.rs'),
    ('fs/fat/replace.rs::on_volume', 'fs/geodew.rs'),
    ('fs/fat/replace.rs::on_volume', 'fs/removable.rs'),
    ('fs/fat/replace.rs::on_volume', 'fs/trash.rs'),
    ('fs/fat/replace.rs::on_volume', 'fs/unafs.rs'),
    ('fs/fat/replace.rs::on_volume', 'fs/vfs.rs'),
    ('fs/fat/replace.rs::on_volume', 'prefs.rs'),
    ('fs/mod.rs::on_task_death', 'fs/trash.rs'),
    ('fs/pathauth.rs::on_faces', 'video/text.rs'),
    ('fs/removable.rs::on_first_mount', 'tests.rs'),
    ('procslot.rs::on_tenant_gone', 'video/dialog.rs'),
    ('video/wm.rs::winid_register_close_hook', 'rast_demo.rs'),
    ('video/wm.rs::winid_register_close_hook', 'tests.rs'),
    ('video/wm.rs::winid_register_close_hook', 'video/activity.rs'),
    ('video/wm.rs::winid_register_close_hook', 'video/facet.rs'),
    ('video/wm.rs::winid_register_close_hook', 'video/fileview.rs'),
    ('video/wm.rs::winid_register_close_hook', 'video/quarry/live.rs'),
    ('video/wm.rs::winid_register_close_hook', 'video/quarry/quicklook.rs'),
    ('video/wm.rs::winid_register_close_hook', 'video/settings.rs'),
    ('video/wm.rs::winid_register_close_hook', 'video/textedit.rs')}
SEED_SUBJECT = 'SR10264'                    # R142's row names it; a SEEDED row's ruling may name it for its subject
CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index'
PI_LINK = 'RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/kernel/pi-baremetal.ld"'
ENVNAMES = r'(?:RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_\w+|CARGO_TARGET_\w+|RUSTC|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|RUSTDOCFLAGS|RUSTUP_TOOLCHAIN)'
LINK_KEYS = ('linker', 'linker-flavor', 'pre-link-args', 'post-link-args', 'late-link-args', 'late-link-args-dynamic',
             'late-link-args-static', 'pre-link-objects', 'post-link-objects', 'pre-link-objects-fallback',
             'post-link-objects-fallback', 'link-script', 'link-self-contained')
CARGO_DIRS = ('unaos/crates/kernel', 'unaos/crates', 'unaos', '')
CARGO_CONFIGS = tuple(os.path.join(d, '.cargo', n) for d in CARGO_DIRS for n in ('config', 'config.toml'))
KSRC = 'unaos/crates/kernel/src'
PAIRFLAGS = ('-C', '-Z', '--target', '--config', '--manifest-path', '--extern', '-L', '-l', '--features', '--target-dir',
             '-p', '--package')

# every RED tag; the self-test fails if one has no plant that caught it
TAGS = ('seed', 'reason', 'rename', 'source', 'dep.new', 'dep.class', 'dep.owner', 'dep.cite', 'dep.stale', 'ruling',
        'via.new', 'via.parent', 'via.stale', 'edge', 'features', 'stria.features', 'stria.item', 'build', 'buildrs',
        'crate.ktrip', 'crate.kreg', 'crate.grew', 'crate.shrank', 'crate.names', 'file.new', 'file.class',
        'kfile.trip', 'kfile.shrank', 'kfile.mods', 'kfile.reg', 'ledger.frozen', 'ledger.subject', 'token.grew',
        'token.shrank', 'wide', 'stria.mention', 'mention.new', 'ledger.reused', 'repair.kernel', 'repair.new',
        'repair.ledger', 'repair.unused', 'pathmod', 'item.app', 'item.unclassified', 'item.class', 'item.stale', 'mention.grew', 'mention.shrank', 'mention.reg', 'appfile.grew',
        'appfile.shrank', 'appfile.ceiling', 'appfile.owner', 'file.stale', 'raise.hard', 'raise.target', 'raise.ledger',
        'raise.low', 'group', 'total', 'strict', 'include.code', 'include.codesize', 'include.data', 'include.nonlit',
        'include.stale', 'symlink', 'manifest', 'config', 'targetspec', 'buildsites', 'flag.hard', 'flag.new',
        'flag.stale', 'flag.var', 'buildvar', 'buildenv', 'buildenv.stale', 'seat', 'witness', 'retired', 'hook', 'debt.grew')


class NoVerdict(Exception):
    pass


# ── lexer: comments blanked (newlines kept); a second view with string bodies blanked too ────────────────────────
TOK = re.compile(r'//[^\n]*|/\*|(?<![\w])b?r(#*)"|(?<![\w])b?"|\'(?:\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[^\\\'\n])\'')
BLK = re.compile(r'/\*|\*/')
STREND = re.compile(r'\\.|"', re.S)


def _blank(s):
    return re.sub(r'[^\n]', ' ', s)


def lex2(text):
    """(code with strings, code only): comments blanked in both, string bodies also blanked in the second; same length."""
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
            a.append(t); b.append(' ' * len(t)); pos = m.end(); continue
        if m.group(1) is not None:
            end = '"' + m.group(1)
            j = text.find(end, m.end())
            j = n if j < 0 else j + len(end)
        else:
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


def size_of(withstr):
    return len(re.sub(r'\s+', '', withstr).encode('utf-8'))


def read_text(path):
    with open(path, encoding='utf-8', errors='replace') as f:
        return f.read()


def sha256_file(path):
    if not os.path.isfile(path):
        return 'absent'
    with open(path, 'rb') as f:
        return hashlib.sha256(f.read()).hexdigest()


def headroom(n):
    return max(1024, min(n // 4, 8192))


def silent_ceiling(reg, seed):
    """The most a KERNEL file or crate may hold with no new row. The silent headroom, headroom(seed size), exists only
    while size= is the seed size: a size= lowered after a shrink or raised on a ledger row is the exact limit (deleted
    bytes are not refilled, the headroom never re-arms), and a file not in the seed has none. Over a file's life its
    rowless growth is at most seed + headroom(seed)."""
    if seed is None or reg != seed:
        return reg
    return seed + headroom(seed)


def names_token(text, subject):
    """True when text names subject as a whole path token: not inside a longer path or word."""
    return re.search(r'(?<![\w/.])' + re.escape(subject) + r'(?![\w])', text) is not None


# ── registry and seed ──────────────────────────────────────────────────────────────────────────────────────────
KINDS = {'dep', 'via', 'edge', 'file', 'mitem', 'repair', 'include', 'raise', 'group', 'total', 'buildsites', 'buildflag', 'buildvar',
         'buildenv', 'cargoconfig', 'targetspec'}
SEEDKINDS = {'direct', 'closure', 'appdep', 'appvia', 'pkgfeat', 'pkgsize', 'appfile', 'kfile', 'item', 'codeinc',
             'ledgerid', 'ledgerset', 'mcount', 'mname', 'pathapp', 'stria', 'wideuse', 'mitemclass', 'mitemuse',
             'group', 'total', 'buildref'}


def parse_rows(text, what, kinds):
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
        kw, pos, ruled, seat = {}, [], None, None
        for t in toks[1:]:
            if t.startswith('ruled:'):
                ruled = t[6:]
            elif t.startswith('seat:'):
                seat = t[5:]
            elif '=' in t and re.match(r'^[a-z][a-z0-9-]*=', t):
                k, v = t.split('=', 1); kw[k] = v
            else:
                pos.append(t)
        if toks[0] not in kinds:
            raise NoVerdict('%s line %d: unknown row kind %r' % (what, no, toks[0]))
        for k in ('size', 'ceiling', 'mods', 'mentions', 'tokens', 'app-debt-size', 'count'):
            if k in kw and not re.match(r'^\+\d+$' if toks[0] == 'repair' else r'^\d+$', kw[k]):
                raise NoVerdict('%s line %d: %s=%r is not a number' % (what, no, k, kw[k]))
        rows.append({'kind': toks[0], 'pos': pos, 'kw': kw, 'ruled': ruled, 'seat': seat, 'reason': reason, 'arg': arg,
                     'line': no, 'raw': raw.strip()})
    return rows


def ruling_rows(repo):
    p = os.path.join(repo, 'docs/dev/RULINGS.md')
    if not os.path.isfile(p):
        raise NoVerdict('docs/dev/RULINGS.md is missing')
    out = {}
    for line in read_text(p).split('\n'):
        m = re.match(r'^\| (R\d+)(?: \([^)]*\))? \|', line)
        if m:
            dead = re.search(r'\|\s*(retracted|superseded)\s*\|', line) is not None
            live, text = out.get(m.group(1), (False, ''))
            out[m.group(1)] = (live or not dead, text + '\n' + line)
    if len(out) < 10:
        raise NoVerdict('RULINGS.md yields %d ruling rows' % len(out))
    return out


def ledger_rows(repo):
    rows = {}
    paths = [os.path.join(repo, 'docs/dev/LEDGER.md')]
    osd = os.path.join(repo, 'docs/dev/OS')
    if os.path.isdir(osd):
        paths += [os.path.join(osd, f) for f in sorted(os.listdir(osd)) if f.endswith('-ledger.md')]
    for p in paths:
        if os.path.isfile(p):
            for line in read_text(p).split('\n'):
                m = re.match(r'^\| ([A-Z]+\d+) \|', line)
                if m:
                    rows[m.group(1)] = rows.get(m.group(1), '') + '\n' + line
    return rows


# ── the resolution ─────────────────────────────────────────────────────────────────────────────────────────────
def run_cmd(argv, cwd, what):
    try:
        p = subprocess.run(argv, cwd=cwd, capture_output=True, text=True, timeout=60)
    except FileNotFoundError:
        raise NoVerdict('cargo is not on PATH')
    except subprocess.TimeoutExpired:
        raise NoVerdict('%s took more than 60 s' % what)
    if p.returncode != 0:
        raise NoVerdict('%s failed rc=%d: %s' % (what, p.returncode, p.stderr.strip()[-300:]))
    return p.stdout


def run_metadata(repo):
    return json.loads(run_cmd(['cargo', 'metadata', '--format-version', '1', '--offline', '--all-features'],
                              os.path.join(repo, 'unaos'), 'cargo metadata --offline'))


def run_tree_cmd(repo):
    return run_cmd(['cargo', 'tree', '-p', 'unaos-kernel', '--all-features', '--offline', '-e', 'normal,build',
                    '--target', 'all', '--prefix', 'depth', '-f', '{p}|{f}'], os.path.join(repo, 'unaos'),
                   'cargo tree -p unaos-kernel --offline')


TREELINE = re.compile(r'^(\d+)(\S+) v(\S+)((?: \([^)]*\))*)\|(.*?)(?: \(\*\))?$')


def meta_to_tree(meta):
    """cargo-tree `--prefix depth -f '{p}|{f}'` text rendered from a metadata resolve (the self-test's fixtures)."""
    pk = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in meta['resolve']['nodes']}
    kid = [i for i, p in pk.items() if p['name'] == 'unaos-kernel'][0]
    out, seen = [], set()

    def show(i, d):
        p = pk[i]
        s = p.get('source')
        where = ' (%s)' % os.path.dirname(p['manifest_path']) if s is None else ('' if s == CRATES_IO else ' (%s)' % s)
        dup = i in seen
        out.append('%d%s v%s%s|%s%s' % (d, p['name'], p.get('version', '0.1.0'), where,
                                        ','.join(sorted(nodes[i].get('features', []))), ' (*)' if dup else ''))
        if dup:
            return
        seen.add(i)
        for dd in sorted(nodes[i]['deps'], key=lambda x: pk[x['pkg']]['name']):
            if not all(k.get('kind') == 'dev' for k in dd.get('dep_kinds', [{}])):
                show(dd['pkg'], d + 1)
    show(kid, 0)
    return '\n'.join(out) + '\n'


def closure(tree, meta, repo, min_pkgs, min_edges):
    pkgs, edges, direct, stack, root = {}, set(), set(), [], None
    rrepo = os.path.realpath(repo)
    for line in tree.split('\n'):
        if not line.strip():
            continue
        m = TREELINE.match(line)
        if not m:
            raise NoVerdict('cargo tree line not understood: %r' % line[:120])
        d, name, ver, parens, feats = int(m.group(1)), m.group(2), m.group(3), m.group(4), m.group(5)
        src = 'crates.io'
        for pv in re.findall(r' \(([^)]*)\)', parens):
            if pv != 'proc-macro':
                src = ('path:' + os.path.relpath(os.path.realpath(pv), rrepo)) if pv.startswith('/') else 'other:' + pv
        key = (name, src)
        stack = stack[:d]
        if d == 0:
            root = key
        else:
            e = pkgs.setdefault(key, {'name': name, 'source': src, 'features': set(), 'build': False,
                                      'versions': set(), 'dir': None})
            e['versions'].add(ver)
            e['features'] |= set(f for f in feats.split(',') if f)
            if stack[-1] == root:
                direct.add(key)
            else:
                edges.add((stack[-1], key))
        stack.append(key)
    if not root or root[0] != 'unaos-kernel':
        raise NoVerdict('cargo tree printed no unaos-kernel root')
    if len(pkgs) < min_pkgs or len(edges) < min_edges:
        raise NoVerdict('the resolution holds %d crates and %d edges (control: >= %d and >= %d)' % (
            len(pkgs), len(edges), min_pkgs, min_edges))
    byname = {}
    for p in meta['packages']:
        byname.setdefault((p['name'], p.get('version')), []).append(p)
    kpk = [p for p in meta['packages'] if p['name'] == 'unaos-kernel']
    if len(kpk) != 1:
        raise NoVerdict('the metadata holds no unaos-kernel package')
    for k, e in pkgs.items():
        for v in e['versions']:
            ps = byname.get((k[0], v)) or []
            if not ps:
                raise NoVerdict('cargo tree names %s v%s, which cargo metadata does not hold' % (k[0], v))
            for p in ps:
                e['build'] |= any('custom-build' in t.get('kind', []) for t in p.get('targets', []))
                if e['source'].startswith('path:'):
                    e['dir'] = os.path.dirname(p['manifest_path'])
    renames = sorted('%s (package %s)' % (d['rename'], d['name']) for d in kpk[0]['dependencies']
                     if d.get('rename') and d.get('kind') != 'dev')
    return {'pkgs': pkgs, 'edges': edges, 'direct': direct, 'renames': renames}


# ── the tree walk and the source scans ─────────────────────────────────────────────────────────────────────────
def walk(root, skip_root_target):
    files, links, dirs = [], [], 0
    for d, ds, fs in os.walk(root, followlinks=False):
        dirs += 1
        keep = []
        for x in sorted(ds):
            p = os.path.join(d, x)
            if os.path.islink(p):
                links.append(os.path.relpath(p, root)); continue
            if skip_root_target and d == root and x in ('target', '.git'):
                continue
            keep.append(x)
        ds[:] = keep
        for f in sorted(fs):
            p = os.path.join(d, f)
            if os.path.islink(p):
                links.append(os.path.relpath(p, root)); continue
            files.append(os.path.relpath(p, root))
    return files, links, dirs


INC = re.compile(r'\b(include|include_str|include_bytes)\s*!\s*\(')
PATHATTR = re.compile(r'#\s*\[\s*path\s*=\s*"([^"]*)"\s*\]')
CFGPATH = re.compile(r'#\s*\[\s*cfg_attr\s*\(((?:[^\[\]]|\[[^\]]*\])*?)\bpath\s*=\s*"([^"]*)"')
PATHMOD = re.compile(r'#\s*\[\s*path\s*=\s*"([^"]*)"\s*\]\s*(?:#\s*\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)')
LIT = re.compile(r'^\s*"((?:\\.|[^"\\])*)"\s*,?\s*$')
PUBUSE_AS = re.compile(r'\bpub(?:\([^)]*\))?\s+use\s+(?:::\s*)?(\w+)(?:\s*::\s*[\w:]+)?\s+as\s+(\w+)')


def paren_arg(text, start, open_='(', close=')'):
    d, i = 1, start
    while i < len(text) and d:
        c = text[i]
        if c == open_:
            d += 1
        elif c == close:
            d -= 1
        elif c == '"':
            k = text.find('"', i + 1)
            while k > 0 and text[k - 1] == '\\':
                k = text.find('"', k + 1)
            i = k if k > 0 else len(text)
        i += 1
    return text[start:i - 1]


MODAFTER = re.compile(r'\s*\]?\s*(?:#\s*\[(?:[^\[\]]|\[[^\]]*\])*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)')


def path_decls(withstr, codeonly):
    """[(path literal, declared module name or None)] for every #[path] and #[cfg_attr(.., path = ..)] in code."""
    out = []
    for rx, g in ((PATHATTR, 1), (CFGPATH, 2)):
        for m in rx.finditer(withstr):
            if codeonly[m.start()] != withstr[m.start()]:
                continue
            k = withstr.find(']', m.end() - 1) if rx is CFGPATH else m.end() - 1
            nm = MODAFTER.match(withstr, k + 1 if k >= 0 else m.end())
            out.append((m.group(g), nm.group(1) if nm else None))
    return out


def scan_includes(withstr, codeonly):
    out = []
    incode = lambda i: codeonly[i] == withstr[i]
    for m in INC.finditer(withstr):
        if incode(m.start()):
            arg = ' '.join(paren_arg(withstr, m.end()).split())
            lm = LIT.match(arg)
            out.append((m.group(1), arg, lm.group(1) if lm else None))
    for rx, g in ((PATHATTR, 1), (CFGPATH, 2)):
        for m in rx.finditer(withstr):
            if incode(m.start()):
                out.append(('path', '"%s"' % m.group(g), m.group(g)))
    return out


def count_mods(codeonly):
    return len(re.findall(r'(?<![\w])mod\s+\w+\s*[;{]', codeonly))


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


def crate_items(codeonly, crate):
    """The set of `crate::path::Item` strings named in code (use-tree braces expanded, nested ones flattened)."""
    items = set()
    if crate not in codeonly:
        return items
    names = [crate] + [a for a in re.findall(r'\b(?:use\s+(?:::\s*)?|extern\s+crate\s+)' + crate + r'\s+as\s+(\w+)',
                                             codeonly) if a != '_']
    for nm in names:
        for m in re.finditer(r'(?<![\w:])(?:::\s*)?' + nm + r'\s*::\s*((?:\w+\s*::\s*)*)(\w+|\{)', codeonly):
            pre = re.sub(r'\s+', '', m.group(1))
            if m.group(2) == '{':
                for x in re.findall(r'\w+', paren_arg(codeonly, m.end(), '{', '}')):
                    if x not in ('self', 'super', 'as', 'crate'):
                        items.add('%s::%s%s' % (crate, pre, x))
            else:
                items.add('%s::%s%s' % (crate, pre, m.group(2)))
    return items


def modsegs(f):
    s = f[:-3].split('/')
    if s and s[-1] in ('mod', 'lib', 'main'):
        s = s[:-1]
    return s


def module_patterns(appfiles, pathdecl):
    out = {}
    for f in appfiles:
        if f.endswith('.rs') and modsegs(f):
            d = pathdecl.get(f)
            out[f] = list(d) if d is not None else modsegs(f)
    return out


def module_mentions(code, me, modpats):
    mine = modsegs(me)
    hit = {}
    for f, segs in modpats.items():
        last = segs[-1]
        if last not in code:
            continue
        parents = {segs[-2] if len(segs) > 1 else 'crate'}
        if mine[:-1] == segs[:-1]:
            parents.add('super')
        if mine == segs[:-1]:
            parents.add('self')
        par = '|'.join(re.escape(p) for p in sorted(parents))
        full = len(re.findall(r'(?<![\w])(?:' + par + r')\s*::\s*' + last + r'(?![\w])', code))
        bn = sum(len(re.findall(r'(?<![\w:])' + last + r'(?![\w])', b))
                 for b in re.findall(r'(?<![\w])(?:' + par + r')\s*::\s*\{([^{}]*)\}', code))
        bare = 0
        if mine == segs[:-1] or ((full or bn) and re.search(r'\buse\s[^;]*(?<![\w])' + last + r'\s*(?:;|,|\}|\s+as\b)', code)):
            bare = len(re.findall(r'(?<![\w:])' + last + r'\s*::', code))
        if full + bn + bare:
            hit[f] = full + bn + bare
    return hit


def kernel_mentions(code, f, modpats, appnames, aliases, mixed):
    """(app total, module hits, crate hits, alias hits, hand-off total) for one KERNEL file's code. Mentions of a
    MIXED file (seeded mixed, split owed) are hand-offs; every other APP-DEBT mention is app code."""
    if not code:
        return 0, {}, {}, 0, 0
    allhit = module_mentions(code, f, modpats)
    hit = {k: v for k, v in allhit.items() if k not in mixed}
    hand = sum(v for k, v in allhit.items() if k in mixed)
    cr = symbol_counts(code, appnames)
    al = 0
    for a in aliases:
        if a in code and re.search(r'\buse\s[^;]*(?<![\w])' + a + r'\b', code):
            al += len(re.findall(r'(?<![\w:])' + a + r'\s*::', code))
    return sum(hit.values()) + sum(cr.values()) + al, hit, cr, al, hand


def reexport_aliases(M, appfiles, appnames):
    out = {}
    for f in appfiles:
        for c, a in PUBUSE_AS.findall(M['files'].get(f, {}).get('code', '')):
            if c in appnames:
                out[a] = c
    return out


def brace_entries(body):
    """Top-level comma-separated entries of a use-tree brace body."""
    out, d, cur = [], 0, ''
    for ch in body:
        if ch == '{':
            d += 1
        elif ch == '}':
            d -= 1
        if ch == ',' and d == 0:
            out.append(cur.strip()); cur = ''
        else:
            cur += ch
    if cur.strip():
        out.append(cur.strip())
    return out


CONT = re.compile(r'\s*::\s*(\w+|\{)')


def _continuation(code, pos):
    """Item names that follow `::` at code[pos:] (one name, or the first segment of each entry of a brace)."""
    m = CONT.match(code, pos)
    if not m:
        return []
    if m.group(1) != '{':
        return [m.group(1)]
    body = paren_arg(code, m.end(), '{', '}')
    out = []
    for e in brace_entries(body):
        k = re.match(r'(\w+|\*)', e)
        if k:
            out.append(k.group(1))
    return out


def mixed_items(code, me, mixedpats, childmods):
    """{(mixed file, item)}: the items of MIXED files this file's code names (child modules and `self` excluded;
    a glob `::*` is the item `*`)."""
    return set(item_hits(code, me, mixedpats, childmods))


def item_hits(code, me, mixedpats, childmods):
    """The same, one entry for each mention."""
    mine = modsegs(me)
    out = []
    for f, segs in mixedpats.items():
        last = segs[-1]
        if last not in code:
            continue
        parents = {segs[-2] if len(segs) > 1 else 'crate'}
        if mine[:-1] == segs[:-1]:
            parents.add('super')
        if mine == segs[:-1]:
            parents.add('self')
        par = '|'.join(re.escape(p) for p in sorted(parents))
        ends = [m.end() for m in re.finditer(r'(?<![\w])(?:' + par + r')\s*::\s*' + last + r'(?![\w])', code)]
        for b in re.finditer(r'(?<![\w])(?:' + par + r')\s*::\s*\{', code):
            body = paren_arg(code, b.end(), '{', '}')
            ends += [b.end() + m.end() for m in re.finditer(r'(?<![\w:])' + last + r'(?![\w])', body)]
        full = bool(ends)
        if mine == segs[:-1] or (full and re.search(r'\buse\s[^;]*(?<![\w])' + last + r'\s*(?:;|,|\}|\s+as\b)', code)):
            ends += [m.end() for m in re.finditer(r'(?<![\w:])' + last + r'(?=\s*::)', code)]
        for e in ends:
            for it in _continuation(code, e):
                if it != 'self' and tuple(segs + [it]) not in childmods:
                    out.append((f, it))
    return out


PUBITEM = re.compile(r'\bpub(?:\s*\([^)]*\))?\s+(?:(?:async|unsafe|extern|const)\s+)*(?:fn|struct|enum|union|const|static(?:\s+mut)?|type|trait|mod)\s+(\w+)')
PUBUSE = re.compile(r'\bpub(?:\s*\([^)]*\))?\s*use\s+([^;]+);')


def reexports(M, pats):
    """{app file g: {name: app file t}}: what `g::name` is when g re-exports it from another app file t."""
    bymod = {tuple(p): f for f, p in pats.items()}
    out = {}
    for g in pats:
        code = M['files'].get(g, {}).get('code', '')
        if 'use' not in code:
            continue
        for m in PUBUSE.finditer(code):
            for segs, kind, alias in use_paths(m.group(1).strip().lstrip(':')):
                s, b = list(segs), []
                if s and s[0] in ('super', 'self'):
                    b = list(pats[g])
                while s and s[0] in ('super', 'self', 'crate'):
                    b = b[:-1] if s[0] == 'super' else b if s[0] == 'self' else []
                    s = s[1:]
                full = tuple(b + s)
                if kind == 'glob':
                    t = bymod.get(full)
                    if t and t != g:
                        own = set(PUBITEM.findall(code))
                        for n in set(PUBITEM.findall(M['files'][t].get('code', ''))) - own:
                            out.setdefault(g, {})[n] = t
                else:
                    t = bymod.get(full) or bymod.get(full[:-1])
                    if t and t != g and full:
                        out.setdefault(g, {})[alias or full[-1]] = t
    return out


REGISTRAR = re.compile(r'\bpub(?:\s*\([^)]*\))?\s+fn\s+(on_\w+|\w+_hook)\s*\(')
CALLROW = re.compile(r'\b(on_\w+)\s*,\s*(\w+)\s*,\s*[A-Z][A-Z0-9_]*\s*:\s*fn\s*\(')


def hooks(M, pats, unapp):
    """({(registrar, app file)}, {callout: {app file}}): the function pointers of app code handed to files that are not
    pure app code. `unapp`: the files whose registrars count (KERNEL and MIXED)."""
    regs, fire = {}, {}
    for f in unapp:
        code = M['files'].get(f, {}).get('code', '')
        for m in CALLROW.finditer(code):
            regs.setdefault(m.group(1), f); fire[m.group(1)] = m.group(2)
        for m in REGISTRAR.finditer(code):
            if re.search(r':\s*(?:Option\s*<\s*)?fn\s*\(', paren_arg(code, m.end())):
                regs.setdefault(m.group(1), f)
    pairs, fires = set(), {}
    for g, ent in M['files'].items():
        code = ent.get('code', '')
        for n, f in regs.items():
            if n not in code or f == g:
                continue
            for m in re.finditer(r'(?<!\w)' + n + r'\s*\(', code):
                if re.search(r'\bfn\s+$', code[max(0, m.start() - 8):m.start()]):
                    continue
                arg = paren_arg(code, m.end())
                hit = set(module_mentions(arg, g, pats))
                hit = {t for t in hit if not any(o != t and pats[o][:len(pats[t])] == pats[t] for o in hit)}  # the file, not the modules above it
                if not hit and g in pats and re.search(r'(?<![\w:])(?!Some\b)[a-z_]\w*\s*(?:[,)]|$)|\|', arg):
                    hit = {g}      # its own function, or a closure
                for t in hit:
                    pairs.add(('%s::%s' % (f, n), t))
                    if n in fire:
                        fires.setdefault(fire[n], set()).add(t)
    return pairs, fires


DECL_KW = re.compile(r'(?:\bfn|\blet|\bmut|\bstruct|\benum|\bconst|\bstatic|\btype|\btrait|\bref|\bunion)\s+$')


USE_SPAN = re.compile(r'(?<![\w])use\s+[^;]+;')
MACRO_DEF = re.compile(r'(?<![\w])macro_rules!\s*(\w+)\s*([\{\(\[])')
CLOSER = {'{': '}', '(': ')', '[': ']'}


FRAG_PATH = re.compile(r'\$(?!crate\b)\w+\s*(?:\)\s*[*+?]?\s*)?::|::\s*(?:\$\(\s*)?\$(?!crate\b)\w+')


def path_macros(codes):
    """Names of every `macro_rules!` in the crate whose body puts a fragment in path position (`$x ::`, `:: $x`,
    `$($p)* ::`; any fragment type, tt included): a word passed to such a macro can name a module."""
    out = set()
    for code in codes:
        if 'macro_rules' not in code:
            continue
        for m in MACRO_DEF.finditer(code):
            body = paren_arg(code, m.end(), m.group(2), CLOSER[m.group(2)])
            if FRAG_PATH.search(body):
                out.add(m.group(1))
    return out


def token_spans(code, macros=()):
    """Spans where a bare word can name a module: `use` trees, and the arguments of every invocation of a macro of
    the crate that puts a fragment in path position (`macros`, from path_macros over every crate file)."""
    spans = [(m.start(), m.end()) for m in USE_SPAN.finditer(code)]
    for name in macros:
        if name not in code:
            continue
        for inv in re.finditer(r'(?<![\w$])' + re.escape(name) + r'\s*!\s*([\{\(\[])', code):
            arg = paren_arg(code, inv.end(), inv.group(1), CLOSER[inv.group(1)])
            spans.append((inv.end(), inv.end() + len(arg)))
    return spans


# the language's own crates at the start of a path (`core::ops::Deref`): never this crate's modules. `crate::core::ops` and
# `x::core::ops` still count. An alias of those names over app code is `wide`'s.
LANGPATH = re.compile(r'(?<![\w:$#])(?:::\s*)?(?:core|alloc|std)\s*::\s*$')


def leaf_tokens(code, leaves, kernel_pairs, macros=()):
    """Count code tokens equal to the leaf name of a pure-app module (`vplay`) where a token can name a module: in path
    position (`vplay ::` or `:: vplay`, `r#vplay` too), inside a `use` tree, or as an argument of any invocation of a
    crate macro that puts a fragment in path position. A local binding, field or format argument never counts;
    `P::leaf` where P::leaf is a module that is not app code does not count, nor does `core::leaf` (LANGPATH)."""
    n, by, spans = 0, {}, None
    for leaf, parents in leaves.items():
        if leaf not in code:
            continue
        for m in re.finditer(r"(?<![\w'$#])(?:r#)?" + re.escape(leaf) + r'(?![\w])', code):
            pre, post = code[max(0, m.start() - 40):m.start()], code[m.end():m.end() + 3]
            p = re.search(r'(\w+)\s*::\s*$', pre)
            if p and p.group(1) not in parents and p.group(1) not in ('crate', 'super', 'self') and (p.group(1), leaf) in kernel_pairs:
                continue
            if LANGPATH.search(pre):
                continue
            ok = bool(p) or re.search(r'::\s*$', pre) or re.match(r'\s*::', post)
            if not ok:
                if spans is None:
                    spans = token_spans(code, macros)
                ok = any(a <= m.start() < b for a, b in spans)
            if ok:
                n += 1
                by[leaf] = by.get(leaf, 0) + 1
    return n, by


def use_paths(tree, prefix=()):
    """Expand a use tree into (segments, kind, alias): kind 'glob', 'alias' or 'plain'."""
    tree = tree.strip()
    m = re.match(r'^((?:\w+\s*::\s*)*)\{(.*)\}$', tree, re.S)
    if m:
        pre = tuple(x for x in re.split(r'\s*::\s*', m.group(1).strip()) if x)
        out = []
        for e in brace_entries(m.group(2)):
            out += use_paths(e, prefix + pre)
        return out
    m = re.match(r'^((?:\w+\s*::\s*)*)\*$', tree)
    if m:
        return [(prefix + tuple(x for x in re.split(r'\s*::\s*', m.group(1).strip()) if x), 'glob', None)]
    m = re.match(r'^([\w\s:]+?)(?:\s+as\s+(\w+))?$', tree)
    if not m:
        return []
    segs = prefix + tuple(x for x in re.split(r'\s*::\s*', m.group(1).strip()) if x)
    if len(segs) > 1 and segs[-1] == 'self':
        segs = segs[:-1]            # `a::b::{self as v}` is `a::b as v`
    return [(segs, 'alias' if m.group(2) else 'plain', m.group(2))]


def wide_uses(code, me, appmods, topmods, appcrates=()):
    """The `use` globs and aliases in this file whose target is an APP-DEBT module or an ancestor of one: each reaches
    app code by a name no path wall sees (`use crate::video as vv; vv::vplay::f()`, `use crate::video::*`)."""
    mine = modsegs(me)
    out = []
    for m in re.finditer(r'\bextern\s+crate\s+(\w+)\s+as\s+(\w+)', code):
        if m.group(1) in appcrates:
            out.append('extern crate %s as %s' % (m.group(1), m.group(2)))
    for m in re.finditer(r'(?<![\w])use\s+([^;]+);', code):
        pub = re.search(r'\bpub(?:\s*\([^)]*\))?\s*$', code[max(0, m.start() - 30):m.start()]) is not None
        for segs, kind, alias in use_paths(m.group(1).replace('::{', '::{').strip().lstrip(':')):
            if segs and segs[0] in appcrates and (kind != 'plain' or pub) and alias != '_':
                # an APP-DEBT crate re-exported or renamed: reachable through this file by a name no wall sees
                out.append('%s%s %s%s' % ('pub ' if pub else '', kind, '::'.join(segs) + ('::*' if kind == 'glob' else ''),
                                          ' as ' + alias if alias else ''))
                continue
            if kind == 'plain' or not segs and kind != 'glob':
                continue
            s, base = list(segs), None
            if s and s[0] == 'crate':
                base, s = [], s[1:]
            elif s and s[0] in ('super', 'self'):
                base = list(mine)
                while s and s[0] in ('super', 'self'):
                    if s[0] == 'super':
                        base = base[:-1]
                    s = s[1:]
            elif s and s[0] in topmods:
                base = []
            if base is None:
                continue
            tgt = tuple(base + s)
            if any(a[:len(tgt)] == tgt and (kind == 'alias' or len(a) >= len(tgt)) for a in appmods):
                out.append('%s %s%s' % (kind, '::'.join(segs) + ('::*' if kind == 'glob' else ''),
                                        ' as ' + alias if alias else ''))
    return out


def call_context(M, appowner, mixed, appnames, notpure=()):
    """What the call walls need about the tree: module patterns of pure-app and MIXED files, pure-app leaf names,
    module paths, and the aliases APP-DEBT files re-export."""
    pats = module_patterns(sorted(appowner), M['pathdecl'])
    hookpairs, fires = hooks(M, pats, notpure)
    pure = {f for f in appowner if f not in mixed}
    leaves = {}
    for f, segs in pats.items():
        if f in pure:
            leaves.setdefault(segs[-1], set()).add(segs[-2] if len(segs) > 1 else 'crate')
    rsfiles = [f for f in M['files'] if f.endswith('.rs') and modsegs(f)]
    kernel_pairs = {(modsegs(f)[-2] if len(modsegs(f)) > 1 else 'crate', modsegs(f)[-1]) for f in rsfiles if f not in pure}
    return {'pure': {f: p for f, p in pats.items() if f in pure}, 'mixed': {f: p for f, p in pats.items() if f in mixed},
            'leaves': leaves, 'kernel_pairs': kernel_pairs, 'appmods': [tuple(p) for p in pats.values()],
            'topmods': {modsegs(f)[0] for f in rsfiles}, 'childmods': {tuple(modsegs(f)) for f in rsfiles},
            'reexp': reexports(M, pats), 'pats': pats, 'hooks': hookpairs, 'fires': fires,
            'appnames': appnames, 'aliases': reexport_aliases(M, appowner, appnames),
            'macros': path_macros(e.get('code', '') for e in M['files'].values()),
            'strianames': sorted(c for c in STRIA_CRATES if c in appnames)}


def file_calls(code, f, ctx):
    """One file's call-wall measures: app mentions (pure-app modules, APP-DEBT crates, re-exported aliases), leaf
    tokens, wide uses, items of MIXED files named, Stria crate mentions."""
    from collections import Counter
    if not code:
        return {'mentions': 0, 'detail': '', 'tokens': 0, 'tokby': {}, 'wide': {}, 'items': set(), 'stria': 0,
                'names': set()}
    pure = {k: v for k, v in ctx['pure'].items() if k != f}
    hit = module_mentions(code, f, pure)
    for g, it in item_hits(code, f, {g: ctx['pats'][g] for g in ctx['reexp'] if g != f}, ctx['childmods']):
        t = ctx['reexp'][g].get(it)
        if t and t in pure:
            hit[t] = hit.get(t, 0) + 1
    if 'callout' in code:
        for n, ts in ctx['fires'].items():
            k = len(re.findall(r'(?<!\w)callout\s*::\s*' + n + r'(?!\w)', code))
            for t in ts if k else ():
                if t in pure:
                    hit[t] = hit.get(t, 0) + k
    cr = symbol_counts(code, ctx['appnames'])
    al = 0
    for a in ctx['aliases']:
        if a in code and re.search(r'\buse\s[^;]*(?<![\w])' + a + r'\b', code):
            al += len(re.findall(r'(?<![\w:])' + a + r'\s*::', code))
    tok, tokby = leaf_tokens(code, ctx['leaves'], ctx['kernel_pairs'], ctx['macros'])
    detail = ', '.join(['%s %d' % kv for kv in sorted(hit.items())] + ['%s %d' % kv for kv in sorted(cr.items())]
                       + (['re-exported aliases %d' % al] if al else []))
    names = set(hit) | set(cr) | set(tokby) | ({'<re-exported alias>'} if al else set())
    return {'mentions': sum(hit.values()) + sum(cr.values()) + al, 'detail': detail, 'tokens': tok, 'tokby': tokby,
            'names': names,
            'wide': dict(Counter(wide_uses(code, f, ctx['appmods'], ctx['topmods'], ctx['appnames']))),
            'items': mixed_items(code, f, {k: v for k, v in ctx['mixed'].items() if k != f}, ctx['childmods']),
            'stria': sum(symbol_counts(code, ctx['strianames']).values())}


# ── the build commands ─────────────────────────────────────────────────────────────────────────────────────────
def shell_code_lines(text):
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


def logical_lines(lines):
    out, i = [], 0
    while i < len(lines):
        no, buf = lines[i]
        while buf.rstrip().endswith('\\') and i + 1 < len(lines) and lines[i + 1][0] == lines[i][0] + 1:
            i += 1
            buf = buf.rstrip()[:-1] + ' ' + lines[i][1]
        out.append((no, buf))
        i += 1
    return out


def join_words(w):
    """Flags joined with their value; everything after a bare `--` one word."""
    out, j = [], 0
    while j < len(w):
        t = w[j]
        if t == '--':
            out.append(' '.join(w[j:])); break
        if t in PAIRFLAGS and j + 1 < len(w):
            out.append(t + ' ' + w[j + 1]); j += 2; continue
        out.append(t); j += 1
    return out


def cargo_words(cmd):
    w = re.findall(r'(?:[^\s"\';&|<>]+|"(?:\\.|[^"\\])*"?|\'[^\']*\'?)+|[;&|<>]+', cmd)
    i = 0
    while i < len(w) and w[i] != 'cargo':
        i += 1
    start = i
    while start > 0 and re.match(r'^[A-Z_][A-Z0-9_]*=', w[start - 1]):
        start -= 1
    body = []
    for j, t in enumerate(w[start:], start):
        if t in ('then', 'do') or t[0] in ';&|<>' or (t.isdigit() and j + 1 < len(w) and w[j + 1][0] in '<>'):
            break
        if t != '\\':
            body.append(t)
    return join_words(body)


def builder_words(btext):
    """The words of the builder's kernel Command: its current_dir chain and every later call on the same variable."""
    code = lex2(btext)[0]
    words, n, spans = set(), 0, []
    for m in re.finditer(r'let\s+mut\s+(\w+)\s*=\s*Command::new\(\s*"cargo"\s*\)\s*;', code):
        var = m.group(1)
        stmts = [s.end() for s in re.finditer(r'(?<![\w.])' + var + r'\s*(?=\.)', code)]
        calls = []
        kernel = False
        for st in stmts:
            e = code.find(';', st)
            stmt = code[st:e]
            for c in re.finditer(r'\.(current_dir|arg|args|env|envs)\s*\(', stmt):
                a = paren_arg(stmt, c.end()).strip()
                calls.append((c.group(1), a))
                if c.group(1) == 'current_dir' and re.search(r'"crates/kernel"', a):
                    kernel = True
            spans.append((code[:st].count('\n') + 1, code[:e].count('\n') + 1))
        if not kernel:
            continue
        n += 1
        argv = []
        for kind, a in calls:
            if kind == 'arg':
                lm = LIT.match(a)
                argv.append(lm.group(1) if lm else '<expr:%s>' % ' '.join(a.split()))
            elif kind == 'args':
                lits = re.findall(r'"((?:\\.|[^"\\])*)"', a)
                if re.match(r'^&?\[\s*(?:"(?:\\.|[^"\\])*"\s*,?\s*)*\]$', a):
                    argv += lits
                else:
                    argv.append('<expr:%s>' % ' '.join(a.split()))
            elif kind == 'env':
                mm = re.match(r'^"([A-Z_0-9]+)"\s*,\s*"((?:\\.|[^"\\])*)"$', a)
                words.add('%s="%s"' % mm.groups() if mm else 'builder-nonliteral(.env(%s))' % ' '.join(a.split()))
            elif kind == 'envs':
                words.add('builder-nonliteral(.envs(%s))' % ' '.join(a.split()))
        for wd in join_words(argv):
            if '<expr:' in wd and not wd.startswith('--features <expr:'):
                words.add('builder-nonliteral(%s)' % wd)
            else:
                words.add(wd)
    return n, words, spans


def build_sites(repo):
    ar = os.path.join(repo, 'unaos/arroyo')
    counts, words, refs = {'arroyo': 0, 'builder': 0, 'scripts': 0}, set(), set()
    text = read_text(ar) if os.path.isfile(ar) else ''
    lines = text.split('\n')
    code = shell_code_lines(text)
    inblock = set()
    for i, line in enumerate(lines, 1):
        if re.match(r'^\s*cd\s+"\$WORKSPACE_DIR/crates/kernel"\s*$', line):
            counts['arroyo'] += 1
            j = i + 1
            while j <= len(lines) and j < i + 40:
                if re.match(r'^\s*cd\s+"\$WORKSPACE_DIR"\s*$', lines[j - 1]) or re.match(r'^\s*}\s*$', lines[j - 1]):
                    break
                j += 1
            inblock |= set(range(i, j))
    m = re.search(r'^_cfg_slot_worker\(\)\s*\{', text, re.M)
    if m:
        counts['arroyo'] += 1
        k = text[:m.start()].count('\n') + 1
        while k <= len(lines) and not re.match(r'^}\s*$', lines[k - 1]):
            inblock.add(k); k += 1
    cmds = []
    sitelines = {'unaos/arroyo': set(inblock)}
    for no, c in logical_lines(code):
        if not re.search(r'(?<![\w-])cargo\s', c):
            continue
        if no in inblock:
            cmds.append(c)
        elif re.search(r'crates/kernel\b|unaos-kernel', c):
            counts['arroyo'] += 1; sitelines['unaos/arroyo'].add(no); cmds.append(c)
    sd = os.path.join(repo, 'unaos/scripts')
    scripts = sorted(f for f in os.listdir(sd) if f.endswith('.sh')) if os.path.isdir(sd) else []
    for f in scripts:
        rel = 'unaos/scripts/' + f
        sitelines[rel] = set()
        for no, c in logical_lines(shell_code_lines(read_text(os.path.join(sd, f)))):
            if re.search(r'(?<![\w-])cargo\s', c) and re.search(r'crates/kernel\b|unaos-kernel', c):
                counts['scripts'] += 1; sitelines[rel].add(no); cmds.append(c)
    for c in cmds:
        words |= set(cargo_words(c))
        for v in re.findall(r'\$\{?(\w+)|\$\((\w+)', c):
            refs.add(v[0] or '$(' + v[1] + ')')
    bp = os.path.join(repo, 'unaos/builder/src/main.rs')
    btext = read_text(bp) if os.path.isfile(bp) else ''
    counts['builder'], bw, spans = builder_words(btext)
    words |= bw
    bsite = set()
    for a, b in spans:
        bsite |= set(range(a, b + 1))
    bvars = {}
    for no, c in code:
        mm = re.match(r'^(NIGHTLY_FLAGS|KERNEL_FP_RUSTFLAGS)=(.*)$', c.strip())
        if mm:
            bvars.setdefault(mm.group(1), set()).add(' '.join(mm.group(2).split()))
    env = set()
    envre = [re.compile(r'\b(?:export|declare\s+-x)\s+(?:-\w+\s+)*' + ENVNAMES + r'\b'),
             re.compile(r'^\s*' + ENVNAMES + r'=("[^"]*"|\'[^\']*\'|[^\s;]*)\s*$')]
    for rel, t in [('unaos/arroyo', text)] + [('unaos/scripts/' + f, read_text(os.path.join(sd, f))) for f in scripts]:
        for no, c in shell_code_lines(t):
            if no not in sitelines.get(rel, ()) and any(r.search(c) for r in envre):
                env.add((rel, ' '.join(c.split())))
    blines = (lex2(btext)[0] if btext else '').split('\n')
    for no, line in enumerate(blines, 1):
        if no not in bsite and re.search(r'set_var\(\s*"' + ENVNAMES + '"', line):
            env.add(('unaos/builder/src/main.rs', ' '.join(line.split())))
    return counts, words, refs, bvars, env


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
    finds, tables = [], 0
    if os.path.lexists(os.path.join(repo, 'unaos/crates/kernel/build.rs')):
        finds.append(('manifest', 'kernel build script unaos/crates/kernel/build.rs (no row form: code generated into ring 0)'))
    for rel in ('unaos/crates/kernel/Cargo.toml', 'unaos/Cargo.toml'):
        p = os.path.join(repo, rel)
        if not os.path.isfile(p):
            raise NoVerdict('%s is missing' % rel)
        table = ''
        for line in read_text(p).split('\n'):
            s = line.split('#', 1)[0].strip()
            h = re.match(r'^\[\[?\s*([^\]]+?)\s*\]\]?$', s)
            if h:
                table = h.group(1); tables += 1
                if table.startswith('patch') or table == 'replace':
                    finds.append(('manifest', '[%s] table in %s (no row form)' % (table, rel)))
                continue
            if rel.endswith('kernel/Cargo.toml'):
                if table == 'package' and re.match(r'^build\s*=', s):
                    finds.append(('manifest', '`build =` in the kernel [package] (no row form)'))
                if table in ('lib', 'bin') and re.match(r'^path\s*=', s):
                    finds.append(('manifest', '[%s] path in the kernel manifest (no row form)' % table))
    return finds, tables


def measure(repo, meta=None, tree=None, min_files=200, min_pkgs=40, min_edges=40, min_dirs=20, min_sites=6):
    if meta is None:
        meta = run_metadata(repo)
    if tree is None:
        tree = run_tree_cmd(repo)
    cl = closure(tree, meta, repo, min_pkgs, min_edges)
    ksrc = os.path.join(repo, KSRC)
    rk = os.path.realpath(ksrc)
    files, links, dirs = walk(ksrc, False) if os.path.isdir(ksrc) else ([], [], 0)
    if len(files) < min_files or 'main.rs' not in files or dirs < min_dirs:
        raise NoVerdict('the kernel scan found %d files in %d directories under %s (control: >= %d files, main.rs, >= %d '
                        'directories)' % (len(files), dirs, KSRC, min_files, min_dirs))
    fl, pathdecl, pathattrs, modattrs = {}, {}, [], {}
    for f in files:
        t = read_text(os.path.join(ksrc, f))
        if f.endswith('.rs'):
            ws, co = lex2(t)
            fl[f] = {'size': size_of(ws), 'inc': scan_includes(ws, co), 'code': co, 'mods': count_mods(co)}
            modattrs[f] = [(m.group(2), m.group(1)) for m in MODDECL.finditer(ws)]
            for lit, name in path_decls(ws, co):
                tgt = os.path.relpath(os.path.realpath(os.path.join(ksrc, os.path.dirname(f), lit)), rk)
                pathattrs.append((f, tgt))
                if name:
                    # the module path is the DECLARING file's module plus the DECLARED name
                    pathdecl[tgt] = list(modsegs(f)) + [name]
        else:
            fl[f] = {'size': size_of(t)}
    pc, plinks = {}, []
    for k, e in cl['pkgs'].items():
        if not e['source'].startswith('path:') or not e['dir']:
            continue
        rs, lk, _ = walk(e['dir'], True)
        plinks += [os.path.join(os.path.relpath(e['dir'], repo), x) for x in lk]
        ent = {'size': 0, 'files': {}}
        for f in rs:
            if f.endswith('.rs'):
                ws, co = lex2(read_text(os.path.join(e['dir'], f)))
                ent['size'] += size_of(ws)
                ent['files'][f] = {'inc': scan_includes(ws, co), 'code': co}
        pc[k] = ent
    sites, words, refs, bvars, env = build_sites(repo)
    if sum(sites.values()) < min_sites:
        raise NoVerdict('found %d kernel build sites (control: >= %d)' % (sum(sites.values()), min_sites))
    shape, tables = manifest_shape(repo)
    if tables < 3:
        raise NoVerdict('parsed %d manifest tables (control: >= 3)' % tables)
    return {'cl': cl, 'files': fl, 'links': links, 'plinks': plinks, 'dirs': dirs, 'pathdecl': pathdecl, 'pathattrs': pathattrs, 'modattrs': modattrs,
            'pathcrates': pc, 'sites': sites, 'words': words, 'refs': refs, 'bvars': bvars, 'env': env,
            'configs': {c: sha256_file(os.path.join(repo, c)) for c in CARGO_CONFIGS},
            'specs': target_specs(repo), 'shape': shape, 'tables': tables}


MODDECL = re.compile(r'((?:#\[(?:[^\[\]]|\[[^\]]*\])*\]\s*)*)(?:pub\s*(?:\([^)]*\)\s*)?)?mod\s+(\w+)\s*;')


def split_top(s):
    out, d, cur = [], 0, ''
    for ch in s:
        d += (ch == '(') - (ch == ')')
        if ch == ',' and d == 0:
            out.append(cur); cur = ''
        else:
            cur += ch
    return [x.strip() for x in out + [cur] if x.strip()]


def needs_witness(attrs):
    """Do a mod line's attributes keep it out of every build without feature "witness"?"""
    for a in re.findall(r'#\[\s*cfg\s*\((.*?)\)\s*\]', attrs, re.S):
        a = a.strip()
        m = re.fullmatch(r'all\s*\((.*)\)', a, re.S)
        if any(re.fullmatch(r'feature\s*=\s*"witness"', p) for p in (split_top(m.group(1)) if m else [a])):
            return True
    return False


def mod_lines(f, modattrs):
    """The attributes of every `mod` line that declares kernel source file f."""
    d, b = os.path.split(f)
    if b == 'mod.rs':
        d, b = os.path.split(d)
    name = b[:-3] if b.endswith('.rs') else b
    parents = [os.path.join(d, 'mod.rs'), d + '.rs'] if d else ['main.rs', 'lib.rs']
    return [a for p in parents for (n, a) in modattrs.get(p, []) if n == name]


def classes_of(cl, direct_class):
    cls = dict(direct_class)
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
    return cls


# ── the verdict ────────────────────────────────────────────────────────────────────────────────────────────────
def judge(repo, M, reg_text, seed_text, seed_sha, strict, base=None, debt_base=DEBT_BASE):
    """base: (description, registry text at the merge base or None). With None the base is the seed."""
    red, notes, review = [], [], []
    base_desc, base_text = base or ('the seed (no base registry given)', None)
    base_rows = parse_rows(base_text, 'the merge-base registry', KINDS) if base_text else None
    base_raw = {r['raw'] for r in base_rows} if base_rows is not None else set()
    base_ksize = {r['pos'][0]: int(r['kw']['size']) for r in base_rows or [] if r['kind'] == 'file'
                  and r['pos'][1:2] == ['KERNEL'] and 'size' in r['kw']}
    base_psize = {r['pos'][0]: int(r['kw']['size']) for r in base_rows or [] if r['kind'] == 'dep' and 'size' in r['kw']}

    def rv(row, text):
        """A growth the gate admits on a ledger row: printed in MERGE REVIEW unless the base registry has the row."""
        if row['raw'] not in base_raw:
            review.append(text)

    def R(tag, msg):
        assert tag in TAGS, tag
        red.append((tag, 'RED [%s] %s' % (tag, msg)))
    if hashlib.sha256(seed_text.encode()).hexdigest() != seed_sha:
        R('seed', 'kernelwall.seed sha256 %s is not the pinned SEED_SHA256 (the debt inventory of 2026-12-14 is frozen;'
          ' paying debt never edits it)' % hashlib.sha256(seed_text.encode()).hexdigest()[:16])
    rows = parse_rows(reg_text, 'kernelwall.registry', KINDS)
    seed = parse_rows(seed_text, 'kernelwall.seed', SEEDKINDS)
    rulings = ruling_rows(repo)
    ledger = ledger_rows(repo)
    qp = os.path.join(repo, 'docs/dev/QUEUE.md')
    queue = read_text(qp) if os.path.isfile(qp) else ''
    S = lambda k: [r for r in seed if r['kind'] == k]
    s_direct = {tuple(r['pos'][:2]) for r in S('direct')}
    s_closure = {tuple(r['pos'][:2]) for r in S('closure')}
    s_appdep = {tuple(r['pos'][:2]) for r in S('appdep')}
    s_feat = {tuple(r['pos'][:2]): set(x for x in r['pos'][2].split(',') if x and x != '-') for r in S('pkgfeat')}
    s_psize = {tuple(r['pos'][:2]): int(r['pos'][2]) for r in S('pkgsize')}
    s_appfile = {r['pos'][0]: (int(r['pos'][1]), r['pos'][2]) for r in S('appfile')}
    s_mixed = {r['pos'][0] for r in S('appfile') if r['pos'][3:4] == ['mixed']}
    s_kfile = {r['pos'][0]: tuple(int(x) for x in r['pos'][1:5]) for r in S('kfile')}
    s_items = {}
    for r in S('item'):
        s_items.setdefault(r['pos'][0], set()).add(r['pos'][1])
    s_code = {(r['pos'][0], r['arg']) for r in S('codeinc')}
    s_group = {r['pos'][0]: int(r['pos'][1]) for r in S('group')}
    s_total = [int(r['pos'][0]) for r in S('total')]
    s_refs = {r['pos'][0] for r in S('buildref')}
    s_frozen = {r['pos'][0] for r in S('ledgerid')}
    fz = [r['pos'][0] for r in S('ledgerset')]
    if fz != [hashlib.sha256('\n'.join(sorted(s_frozen)).encode()).hexdigest()]:
        R('seed', 'the seed\'s frozen ledger id list does not match its ledgerset sha256')
    s_mcount = {r['pos'][0]: (int(r['pos'][1]), int(r['pos'][2])) for r in S('mcount')}
    s_pathapp = {(r['pos'][0], r['arg']) for r in S('pathapp')}
    s_mname = {}
    for r in S('mname'):
        s_mname.setdefault(r['pos'][0], set()).add(r['arg'])
    s_stria = {r['pos'][0]: int(r['pos'][1]) for r in S('stria')}
    s_wide = {}
    for r in S('wideuse'):
        s_wide[(r['pos'][0], r['arg'])] = s_wide.get((r['pos'][0], r['arg']), 0) + 1
    s_mclass = {r['pos'][0]: r['pos'][1] for r in S('mitemclass')}
    s_muse = {(r['pos'][0], r['pos'][1]) for r in S('mitemuse')}

    def ruling_ok(r, what, subjects, seeded):
        rid = r['ruled']
        if not rid:
            R('ruling', '%s carries no ruled:R<n>' % what); return
        if rid not in rulings:
            R('ruling', '%s cites %s, which is no row of docs/dev/RULINGS.md' % (what, rid)); return
        live, text = rulings[rid]
        if not live:
            R('ruling', '%s cites %s, which is retracted or superseded' % (what, rid)); return
        if not seeded and rid == SEED_RULING:
            R('ruling', '%s is not in the seed: %s registers only the debt seeded on 2026-12-14; cite a later ruling '
              'that names it' % (what, SEED_RULING)); return
        names = list(subjects) + ([SEED_SUBJECT] if seeded else [])
        if not any(names_token(text, n) for n in names):
            R('ruling', '%s cites %s, whose row names none of: %s (a ruling names what it rules on)' % (
                what, rid, ', '.join(names)))

    def class_ok(r, what, crate, cls_, seeded):
        """The class of a crate not in the seed: a ruling naming it, or, for a KERNEL one, the seat's classification in a
        ledger row. New app debt has no seat form (R142, SR10696)."""
        sid = r['seat']
        if not sid:
            ruling_ok(r, what, [crate], False); return
        if r['ruled']:
            R('seat', '%s carries both ruled: and seat: (one of them)' % what); return
        if cls_ != 'KERNEL' or seeded or crate in STRIA_CRATES:
            R('seat', '%s: seat:%s is for a KERNEL crate not in the seed; app code enters ring 0 only by a ruling that names it '
              '(R142)' % (what, sid)); return
        if sid not in ledger:
            R('seat', '%s cites seat:%s, which is no ledger row' % (what, sid)); return
        if sid in s_frozen:
            R('seat', '%s cites seat:%s, a ledger row of the seed era' % (what, sid)); return
        if len(re.findall(r'(?<![\w/.-])' + re.escape(crate) + r': KERNEL because [^|\s][^|]{9,}', ledger[sid])) != 1:
            R('seat', '%s: ledger row %s does not say once `%s: KERNEL because <reason>`' % (what, sid, crate)); return
        rv(r, 'seat class %s for %s on %s' % (cls_, crate, sid))

    def ledger_ok(lid, subject, tag, what):
        """A ledger id cited for growth: a ledger row, not frozen at the seed, whose text names the subject as a whole
        path token (the kernel-relative path, the full repo path, or a crate's name)."""
        if not lid or lid not in ledger:
            R(tag, '%s: ledger=%s, which is no ledger row' % (what, lid or '<none>')); return False
        if lid in s_frozen:
            R('ledger.frozen', '%s: ledger=%s was a ledger row at the seed (a growth cites a row written for it)' % (
                what, lid)); return False
        if not (names_token(ledger[lid], subject) or names_token(ledger[lid], KSRC + '/' + subject)):
            R('ledger.subject', '%s: ledger=%s, whose row does not name %s as a whole path' % (what, lid, subject))
            return False
        return True

    for r in rows:
        if r['kind'] not in ('group', 'total', 'buildsites') and not r['reason']:
            R('reason', 'registry line %d (%s) has no ` -- reason`' % (r['line'], r['raw'][:60]))
        if r['seat'] and (r['kind'] not in ('dep', 'via') or tuple(r['pos'][:2]) in s_direct | s_closure):
            R('seat', 'registry line %d (%s) carries seat: — only a dep or via row of a crate not in the seed may' % (
                r['line'], r['raw'][:60]))
    by = lambda k: [r for r in rows if r['kind'] == k]
    cl = M['cl']
    # ── DEPS / CLOSURE
    deprow = {(r['pos'][0], r['pos'][1]): r for r in by('dep')}
    viarow = {(r['pos'][0], r['pos'][1]): r for r in by('via')}
    for nm in cl['renames']:
        R('rename', 'renamed dependency %s (no row form: the walls key on the package name)' % nm)
    for k, e in sorted(cl['pkgs'].items()):
        if e['source'].startswith('other:'):
            R('source', '%s from %s: only crates.io and in-repo paths reach the kernel (no row form)' % (k[0], e['source'][6:]))
    dcls = {}
    for k in sorted(cl['direct']):
        r = deprow.get(k)
        if not r:
            R('dep.new', 'unregistered dependency %s (%s): every direct dependency of unaos-kernel is a `dep` row' % k)
            continue
        c = r['pos'][2] if len(r['pos']) > 2 else '?'
        if c not in ('KERNEL', 'APP-DEBT'):
            R('dep.class', 'dep row %s has class %r (KERNEL or APP-DEBT)' % (k[0], c)); continue
        dcls[k] = c
        if k not in s_direct:
            class_ok(r, 'new direct dependency %s' % k[0], k[0], c, k in s_closure)
        if c == 'APP-DEBT':
            o = r['kw'].get('owner')
            if not o or 'KWOUT-' + o not in queue:
                R('dep.owner', 'APP-DEBT dependency %s: owner %s has no KWOUT-%s row in docs/dev/QUEUE.md' % (k[0], o, o))
            if k in s_direct:
                ruling_ok(r, 'APP-DEBT dependency %s' % k[0], [k[0]], k in s_appdep)
            if strict:
                R('strict', 'APP-DEBT dependency %s (owner %s)' % (k[0], o))
        elif k in s_appdep:
            ruling_ok(r, 'seeded APP-DEBT dependency %s reclassified KERNEL' % k[0], [k[0]], False)
        cite = r['kw'].get('cite', '')
        cf = cite.split(':')[0]
        if not cite:
            R('dep.cite', 'dep row %s carries no cite=' % k[0])
        elif cf != 'unaos/crates/kernel/Cargo.toml':
            ent = M['files'].get(cf)
            if not ent or not symbol_counts(ent.get('code', ''), [k[0].replace('-', '_')]):
                R('dep.cite', 'dep row %s cites %s, whose code does not name the crate' % (k[0], cite))
    for k in sorted(set(deprow) - cl['direct']):
        R('dep.stale', 'stale dep row %s (%s): not a direct dependency of unaos-kernel any more' % k)
    cls = classes_of(cl, dcls)
    for k in sorted(set(cl['pkgs']) - cl['direct']):
        r = viarow.get(k)
        if not r:
            R('via.new', 'unregistered crate %s (%s) reaches the kernel through %s' % (
                k[0], k[1], ', '.join(sorted(a[0] for a, b in cl['edges'] if b == k)) or '?'))
            continue
        par = r['kw'].get('parent', '')
        if not any(a[0] == par and b == k for a, b in cl['edges']):
            R('via.parent', 'via row %s names parent=%s, which does not depend on it' % (k[0], par))
        if k in s_direct and k not in s_closure and cls[k] == 'APP-DEBT':  # the seed's direct dependency, now only transitive
            ruling_ok(r, 'crate %s, direct at the seed and now in the closure' % k[0], [k[0]], True)
        elif k not in s_closure and cls[k] == 'APP-DEBT':
            class_ok(r, 'new APP-DEBT crate %s in the closure' % k[0], k[0], 'APP-DEBT', False)
    for k in sorted(set(viarow) - (set(cl['pkgs']) - cl['direct'])):
        R('via.stale', 'stale via row %s (%s)' % k)
    kedges = sum(1 for a, b in cl['edges'] if cls.get(a) == 'KERNEL')
    for (a, b) in sorted(cl['edges']):
        if cls.get(a) == 'KERNEL' and cls.get(b) == 'APP-DEBT':
            er = [r for r in by('edge') if r['pos'][:2] == [a[0], b[0]]]
            if not er:
                R('edge', 'KERNEL crate %s depends on APP-DEBT %s (an `edge` row with a ruling naming %s, or move it)'
                  % (a[0], b[0], b[0]))
            else:
                ruling_ok(er[0], 'edge %s -> %s' % (a[0], b[0]), [b[0]], False)
    for k, e in sorted(cl['pkgs'].items()):
        r = deprow.get(k) or viarow.get(k)
        if not r:
            continue
        want = r['kw'].get('features', None)
        have = sorted(e['features'])
        got = sorted(x for x in (want or '').split(',') if x and x != '-')
        if want is None or got != have:
            R('features', 'features changed: %s resolves [%s] for the kernel, its row says [%s] (write features=%s)' % (
                k[0], ','.join(have), ','.join(got) if want is not None else '<none>', ','.join(have) or '-'))
        added = set(have) - s_feat.get(k, set(have))
        if k[0] in STRIA_CRATES and added:
            R('stria.features', 'Stria crate %s compiled into the kernel with new feature(s) %s (hard: no row form)' % (
                k[0], ','.join(sorted(added))))
        elif cls.get(k) == 'APP-DEBT' and added:
            ruling_ok(r, 'APP-DEBT %s feature(s) %s added since the seed' % (k[0], ','.join(sorted(added))), [k[0]], False)
        if e['build'] and r['kw'].get('build') != 'yes':
            R('build', '%s has a build script: its row needs build=yes (code generated into ring 0)' % k[0])
        if not e['build'] and r['kw'].get('build') == 'yes':
            R('build', 'stale build=yes on %s (no build script)' % k[0])
        if e['build'] and e['source'].startswith('path:') and e['dir']:
            h = sha256_file(os.path.join(e['dir'], 'build.rs'))
            if r['kw'].get('buildrs') != h:
                R('buildrs', 'build script of %s changed: build.rs sha256=%s, registered %s (it generates code compiled '
                  'into ring 0)' % (k[0], h, r['kw'].get('buildrs')))
    appnames = sorted({k[0].replace('-', '_') for k, c in cls.items() if c == 'APP-DEBT'})
    raises = {}
    for r in by('raise'):
        raises.setdefault(r['pos'][0], []).append(r)
    kpfiles = 0
    for k, ent in sorted(M['pathcrates'].items()):
        r = deprow.get(k) or viarow.get(k)
        if not r:
            continue
        n = ent['size']
        if cls.get(k) == 'KERNEL':
            kpfiles += sum(1 for f, fe in ent['files'].items() if fe['code'].strip())
        if cls.get(k) == 'KERNEL':
            if 'size' not in r['kw']:
                R('crate.ktrip', 'KERNEL path crate %s carries no size= (write size=%d)' % (k[0], n))
            else:
                reg = int(r['kw']['size'])
                sd = s_psize.get(k)
                top = silent_ceiling(reg, sd)
                if n > top:
                    R('crate.ktrip', 'KERNEL path crate %s grew past its registration: size %d, registered %d, silent '
                      'ceiling %d (headroom of the seed size only)' % (k[0], n, reg, top))
                elif n < reg:
                    R('crate.ktrip', 'KERNEL path crate %s shrank: size %d, registered %d — write size=%d' % (k[0], n, reg, n))
                ref = min([x for x in (sd, base_psize.get(k[0]) if base_rows is not None else sd) if x is not None] or [-1])
                if ref < 0 or reg > ref:
                    if ledger_ok(r['kw'].get('ledger'), k[0], 'crate.kreg', 'KERNEL path crate %s registered size=%d '
                                 'above min(seed, base) %s' % (k[0], reg, ref if ref >= 0 else 'none')):
                        rv(r, 'KERNEL crate %s size=%d (seed %s) ledger=%s' % (k[0], reg, sd, r['kw'].get('ledger')))
            root = os.path.realpath(cl['pkgs'][k]['dir'])
            for f, fe in sorted(ent['files'].items()):
                rel = os.path.relpath(os.path.join(root, f), os.path.realpath(repo))
                for c in symbol_counts(fe['code'], appnames):
                    R('crate.names', 'KERNEL path crate %s names APP-DEBT crate %s in %s (no row form)' % (k[0], c, rel))
                check_includes(repo, rel, root, fe['inc'], cl['pkgs'][k]['build'], by('include'), s_code, R)
        elif k[0] not in STRIA_CRATES:
            key = 'crate:' + k[0]
            reg = int(r['kw'].get('size', '-1'))
            rz = raises.get(key, [])
            eff = max([reg] + [int(x['kw'].get('ceiling', '0')) for x in rz])
            if reg < 0:
                R('crate.grew', 'APP-DEBT path crate %s carries no size= (write size=%d)' % (k[0], n))
            elif k in s_psize and reg > s_psize[k]:
                R('crate.grew', 'APP-DEBT path crate %s size=%d is above its seed %d (growth is a raise row)' % (k[0], reg, s_psize[k]))
            elif n > eff:
                R('crate.grew', 'APP-DEBT path crate %s the kernel links grew: size %d, ceiling %d (a `raise %s ceiling=N '
                  'ledger=<id whose row names %s>` row, or move the use to ring 3)' % (k[0], n, eff, key, k[0]))
            elif n < eff:
                R('crate.shrank', 'APP-DEBT path crate %s shrank: size %d, registered %d — write %s=%d (the ratchet)' % (
                    k[0], n, eff, 'the raise ceiling' if rz else 'size', n))
    # ── FILES and CALLS
    filerow = {r['pos'][0]: r for r in by('file')}
    approws = {f: r for f, r in filerow.items() if r['pos'][1:2] == ['APP-DEBT']}
    mixed = {f for f in approws if f in s_mixed}
    norow = {f for f in M['files'] if f not in filerow}      # app code to the call walls until a row says otherwise
    ctx = call_context(M, dict({f: r['kw'].get('owner', '') for f, r in approws.items()}, **{f: '' for f in norow}), mixed, appnames,
                       [f for f in M['files'] if f not in norow and (f not in approws or f in mixed) and f.endswith('.rs')])
    for h, t in sorted(ctx['hooks'] - BASE_HOOKS):
        R('hook', '%s is handed a function of app file %s: that code runs in ring 0 and the kernel calls it by a name the call '
          'walls cannot see (move it to ring 3; no row form)' % (h, t))
    kroot = os.path.realpath(os.path.join(repo, KSRC))
    appfiles, appsize = {}, {}
    stria_items = {c: set() for c in STRIA_CRATES}
    kmention_files = 0
    mrow = {}
    for r in by('mitem'):
        mrow[r['pos'][0]] = r
    repairs = {}
    for r in by('repair'):
        f = r['pos'][0] if r['pos'] else ''
        fr = filerow.get(f)
        if not fr or fr['pos'][1:2] != ['APP-DEBT'] or f not in mixed:
            R('repair.kernel', 'repair row for %s: %s (a repair row is for app code already in a MIXED file only)' % (
                f, 'a KERNEL file' if fr and fr['pos'][1:2] == ['KERNEL'] else 'not a MIXED file'))
            continue
        if not ('mentions' in r['kw'] or 'tokens' in r['kw']):
            R('repair.kernel', 'repair row for %s carries neither mentions=+N nor tokens=+N' % f); continue
        repairs.setdefault(f, []).append(r)
        if ledger_ok(r['kw'].get('ledger'), f, 'repair.ledger', 'repair row for %s' % f):
            rv(r, 'repair %s mentions=%s tokens=%s ledger=%s -- %s' % (f, r['kw'].get('mentions', '+0'),
                                                                     r['kw'].get('tokens', '+0'), r['kw']['ledger'], r['reason']))
    named = {}
    for f, ent in sorted(M['files'].items()):
        code = ent.get('code', '')
        r = filerow.get(f)
        for c in STRIA_CRATES if not r or r['pos'][1:2] != ['WITNESS'] else ():
            stria_items[c] |= crate_items(code, c)
        if not r:
            R('file.new', 'unregistered file %s/%s: every kernel source file is a `file` row (KERNEL with its reason '
              'and a ledger id naming it, or APP-DEBT with its owner and a ruling naming it)' % (KSRC, f))
            continue
        c = r['pos'][1] if len(r['pos']) > 1 else '?'
        n = ent['size']
        owner = r['kw'].get('owner', '') if c == 'APP-DEBT' else None
        fc = file_calls(code, f, ctx) if f.endswith('.rs') else None
        if fc and owner != 'STRIA' and c != 'WITNESS' and fc['stria'] > s_stria.get(f, 0):
            R('stria.mention', '%s names a Stria crate %d times, seeded %d (no row form: a non-Stria file never names '
              'more of the editor and player crates)' % (f, fc['stria'], s_stria.get(f, 0)))
        if fc and (c == 'KERNEL' or f in mixed):
            kind = 'KERNEL' if c == 'KERNEL' else 'MIXED'
            for u, k in sorted(fc['wide'].items()):
                if k > s_wide.get((f, u), 0):
                    R('wide', '%s file %s has `use` %s (%d, seeded %d): a glob or alias of app code or of a module '
                      'holding it reaches it by a name no path wall sees (no row form)' % (kind, f, u, k, s_wide.get((f, u), 0)))
            for (mf, it) in sorted(fc['items']):
                key = '%s::%s' % (mf, it)
                named.setdefault(key, set()).add(f)
                if (f, key) in s_muse:
                    continue
                ir = mrow.get(key)
                if ir is None:
                    R('item.unclassified', '%s file %s names %s, an item of MIXED file %s with no `mitem` row (classify '
                      'it: `mitem %s kernel -- why` or app, which is refused)' % (kind, f, key, mf, key))
                elif ir['pos'][1:2] == ['app']:
                    R('item.app', '%s file %s names %s, an app item of MIXED file %s, not named from %s at the seed (no '
                      'row form)' % (kind, f, key, mf, f))
            mn_seed, tk_seed = (s_kfile[f][2], s_kfile[f][3]) if c == 'KERNEL' and f in s_kfile else \
                s_mcount.get(f, (0, 0))
            rp = repairs.get(f, []) if f in mixed else []
            mn_seed += sum(int(x['kw'].get('mentions', '+0')) for x in rp)
            tk_seed += sum(int(x['kw'].get('tokens', '+0')) for x in rp)
            new = sorted(fc['names'] - s_mname.get(f, set()))
            if new:
                R('repair.new' if rp else 'mention.new', '%s file %s names app code it did not name at the seed: %s (no '
                  'row form; a repair row admits only names the file already mentioned)' % (kind, f, ', '.join(new)))
            got = fc['mentions']
            kmention_files += 1 if got and c == 'KERNEL' else 0
            if not all(x in r['kw'] for x in ('mentions', 'tokens')):
                R('kfile.reg', '%s file %s needs mentions= tokens= (now %d %d)' % (kind, f, got, fc['tokens']))
            else:
                mn, tk = int(r['kw']['mentions']), int(r['kw']['tokens'])
                if got > mn_seed:
                    R('mention.grew', '%s file %s names app code %d times, seeded %d (no row form: %s)' % (
                        kind, f, got, mn_seed, fc['detail']))
                elif got < mn:
                    R('mention.shrank', '%s file %s names app code %d times, registered %d — write mentions=%d (the '
                      'ratchet)' % (kind, f, got, mn, got))
                if fc['tokens'] > tk_seed:
                    R('token.grew', '%s file %s holds %d app-module tokens, seeded %d (no row form: %s)' % (
                        kind, f, fc['tokens'], tk_seed, ', '.join('%s %d' % kv for kv in sorted(fc['tokby'].items()))))
                elif fc['tokens'] < tk:
                    R('token.shrank', '%s file %s holds %d app-module tokens, registered %d — write tokens=%d' % (
                        kind, f, fc['tokens'], tk, fc['tokens']))
                if rp and (mn_seed > mn or tk_seed > tk):
                    R('repair.unused', '%s file %s: seed plus repair rows allow mentions=%d tokens=%d, registered %d %d — a '
                      'repair grants exactly the growth it ships (lower the repair rows to the registered counts)' % (
                          kind, f, mn_seed, tk_seed, mn, tk))
                if mn > mn_seed or tk > tk_seed:
                    R('mention.reg', '%s file %s mentions=%d tokens=%d is above its seed%s %d %d' % (
                        kind, f, mn, tk, ' and repair rows' if rp else '', mn_seed, tk_seed))
        if c == 'KERNEL':
            if f in s_appfile:
                ruling_ok(r, 'seeded APP-DEBT file %s reclassified KERNEL' % f, [f], False)
            if not all(x in r['kw'] for x in ('size', 'mods')):
                R('kfile.reg', 'KERNEL file %s needs size= mods= (now size %d, mods %d)' % (f, n, ent.get('mods', 0)))
                continue
            sz, md = int(r['kw']['size']), int(r['kw']['mods'])
            seedv = s_kfile.get(f)
            seedS = seedv[0] if seedv else None
            bS = base_ksize.get(f) if base_rows is not None else seedS
            ref = min([x for x in (seedS, bS) if x is not None] or [-1])
            if seedv is None or ref < 0 or sz > ref or md > seedv[1]:
                what = 'KERNEL file %s %s' % (f, 'is not in the seed' if seedv is None else
                                              'size=%d mods=%d is above min(seed, base) %d / seed mods %d' % (
                                                  sz, md, ref, seedv[1]))
                ledger_ok(r['kw'].get('ledger'), f, 'kfile.reg', what)
                rv(r, 'KERNEL %s size=%d (seed %s, base %s) mods=%d ledger=%s' % (
                    f, sz, seedS if seedS is not None else 'none', bS if bS is not None else 'none', md,
                    r['kw'].get('ledger', '<none>')))
            top = silent_ceiling(sz, seedv[0] if seedv else None)
            if n > top:
                R('kfile.trip', 'KERNEL file %s grew past its silent ceiling: size %d, registered %d, ceiling %d (headroom '
                  'of the seed size only, never re-armed; register size=%d with ledger=<id whose row names %s>)' % (
                      f, n, sz, top, n, f))
            elif n < sz:
                R('kfile.shrank', 'KERNEL file %s shrank: size %d, registered %d — write size=%d (no row needed; the '
                  'lowered size is the exact limit, so deleted bytes are not refilled)' % (f, n, sz, n))
            if ent.get('mods', 0) > md:
                R('kfile.mods', 'KERNEL file %s declares %d modules, registered %d (a new module in a KERNEL file: '
                  'register mods= with ledger=<id whose row names %s>)' % (f, ent.get('mods', 0), md, f))
        elif c == 'APP-DEBT':
            o = r['kw'].get('owner', '')
            appfiles[f] = o; appsize[f] = n
            if not o or 'KWOUT-' + o not in queue:
                R('appfile.owner', 'APP-DEBT file %s: owner %s has no KWOUT-%s row in docs/dev/QUEUE.md' % (f, o, o))
            if f in RETIRED and f in s_appfile and r['ruled'] == SEED_RULING:
                R('retired', 'APP-DEBT file %s cites %s, but the code the seed had under that name left ring 0; this is new code '
                  'under an old name (move it out, or a later ruling names it)' % (f, SEED_RULING))
            else:
                ruling_ok(r, 'APP-DEBT file %s' % f, [f], f in s_appfile and f not in RETIRED)
            if strict:
                R('strict', 'APP-DEBT file %s (size %d, owner %s)' % (f, n, o))
            if 'ceiling' not in r['kw']:
                R('appfile.ceiling', 'APP-DEBT file %s carries no ceiling= (write ceiling=%d)' % (f, n)); continue
            ceil = int(r['kw']['ceiling'])
            if f in s_appfile and ceil > s_appfile[f][0]:
                R('appfile.ceiling', 'APP-DEBT file %s ceiling=%d is above its seed ceiling %d (a ceiling only goes '
                  'down; growth is a raise row)' % (f, ceil, s_appfile[f][0]))
            rz = raises.get(f, [])
            if o in HARD_OWNERS and rz:
                R('raise.hard', 'raise row for %s: owner %s is hard (the media player and editor only shrink)' % (f, o))
                rz = []
            eff = max([ceil] + [int(x['kw'].get('ceiling', '0')) for x in rz])
            top = eff
            sc = s_appfile.get(f, (None,))[0]
            if f in mixed and o not in HARD_OWNERS and not rz and sc is not None and ceil == sc:
                top = sc + headroom(sc)      # a MIXED file takes the KERNEL rule: silent headroom of the seed ceiling
            if n > top:
                R('appfile.grew', 'APP-DEBT file %s grew: size %d, ceiling %d%s (owner %s%s)' % (
                    f, n, eff, ' + headroom to %d' % top if top != eff else '', o, '; hard, no raise row possible' if o in HARD_OWNERS else
                    '; a `raise` row names the new ceiling and a ledger row naming the file'))
            elif n < eff:
                R('appfile.shrank', 'APP-DEBT file %s shrank: size %d, ceiling %d — write %s=%d (the ratchet)' % (
                    f, n, eff, 'the raise ceiling' if rz else 'ceiling', n))
        elif c == 'WITNESS':
            if f in s_appfile or f in s_kfile:
                R('witness', 'WITNESS file %s was a file of the seed (a new self-test only)' % f)
            ledger_ok(r['kw'].get('ledger'), f, 'witness', 'WITNESS file %s' % f)
            rv(r, 'WITNESS %s size=%d ledger=%s' % (f, n, r['kw'].get('ledger', '<none>')))
            decl = mod_lines(f, M['modattrs'])
            if len(decl) != 1 or not needs_witness(decl[0]) or any(t == f for _, t in M['pathattrs']):
                R('witness', 'WITNESS file %s is compiled in a build without the witness (its one mod line needs '
                  '#[cfg(all(.., feature = "witness", ..))], and no #[path] may name it)' % f)
            real = os.path.realpath(os.path.join(repo, KSRC, f))
            for g, ge in sorted(M['files'].items()):  # F23: `include!` names the file in a string, which `code` blanks
                gdir = os.path.dirname(os.path.join(repo, KSRC, g))
                if any(mac in ('include', 'path') and lit is not None and os.path.realpath(os.path.join(gdir, lit)) == real
                       for mac, _, lit in ge.get('inc', ())):
                    R('witness', 'WITNESS file %s is included by %s (no include! and no #[path] may name it)' % (f, g))
            leaf = modsegs(f)[-1]
            for g, ge in sorted(M['files'].items()):
                if g == f or not re.search(r'(?<!\w)%s(?!\w)' % re.escape(leaf), re.sub(r'\bmod\s+%s\s*;' % re.escape(leaf), '', ge.get('code', ''))):
                    continue
                gd = mod_lines(g, M['modattrs'])
                if not gd or not all(needs_witness(a) for a in gd):
                    R('witness', 'WITNESS file %s is named in %s, which is compiled without the witness' % (f, g))
        else:
            R('file.class', 'file row %s has class %r' % (f, c))
    for f in sorted(set(filerow) - set(M['files'])):
        R('file.stale', 'stale file row %s: no such file (debt paid: delete the row and lower group/total)' % f)
    for key, ir in sorted(mrow.items()):
        cl_ = ir['pos'][1] if len(ir['pos']) > 1 else '?'
        if cl_ not in ('kernel', 'app'):
            R('item.class', 'mitem row %s has class %r (kernel or app)' % (key, cl_)); continue
        if key not in named:
            R('item.stale', 'stale mitem row %s: nothing names it any more (delete the row)' % key)
        if cl_ == 'kernel' and s_mclass.get(key) == 'app':
            ruling_ok(ir, 'seeded app item %s reclassified kernel' % key, [key.split('::')[0]], False)
        if cl_ == 'kernel' and key not in s_mclass:
            rv(ir, 'new kernel item %s -- %s' % (key, ir['reason']))
    for c in sorted(stria_items):
        for it in sorted(stria_items[c] - s_items.get(c, set())):
            R('stria.item', 'the kernel names Stria crate item %s, not named at the seed (hard: no row form)' % it)
    raised_total, raised_by = 0, {}
    for f, rz in sorted(raises.items()):
        for x in rz:
            lid = x['kw'].get('ledger', '')
            rc = int(x['kw'].get('ceiling', '0'))
            if f.startswith('crate:'):
                ck = [k for k in M['pathcrates'] if k[0] == f[6:] and cls.get(k) == 'APP-DEBT' and k[0] not in STRIA_CRATES]
                if not ck:
                    R('raise.target', 'raise row names %s, which is no APP-DEBT path crate the kernel links (no raise for '
                      'the Stria crates)' % f); continue
                rr = deprow.get(ck[0]) or viarow.get(ck[0])
                base, subject, owner = int(rr['kw'].get('size', '0')), f[6:], f
            else:
                fr = filerow.get(f)
                if not fr or fr['pos'][1:2] != ['APP-DEBT']:
                    R('raise.target', 'raise row names %s, which is no APP-DEBT file row (a raise never adds a file or a '
                      'dependency)' % f); continue
                if fr['kw'].get('owner') in HARD_OWNERS:
                    continue
                base, subject, owner = int(fr['kw'].get('ceiling', '0')), f, fr['kw'].get('owner')
            ledger_ok(lid, subject, 'raise.ledger', 'raise row for %s' % f)
            rv(x, 'raise %s ceiling %d -> %d (+%d bytes) ledger=%s' % (f, base, rc, rc - base, lid))
            if rc <= base:
                R('raise.low', 'raise row for %s ceiling=%d is not above the registered %d' % (f, rc, base))
            raised_total += max(0, rc - base)
            raised_by[owner] = raised_by.get(owner, 0) + max(0, rc - base)
            notes.append('  raise %s ceiling %d -> %d (+%d) ledger=%s: %s' % (f, base, rc, rc - base, lid, x['reason']))
            if strict:
                R('strict', 'raise row for %s (+%d, %s)' % (f, rc - base, lid))
    gsum = {}
    for f, r in approws.items():
        o = r['kw'].get('owner', '')
        gsum[o] = gsum.get(o, 0) + int(r['kw'].get('ceiling', '0'))
    grow = {r['pos'][0]: int(r['kw'].get('ceiling', '-1')) for r in by('group')}
    for g in sorted(set(gsum) | set(grow)):
        want = gsum.get(g, 0)
        if grow.get(g) != want:
            R('group', 'group %s ceiling=%s, but its files\' ceilings sum to %d (write `group %s ceiling=%d`)' % (
                g, grow.get(g), want, g, want))
        if g in s_group and want > s_group[g]:
            R('group', 'group %s ceilings sum to %d, above its seed %d' % (g, want, s_group[g]))
        if g not in s_group and want:
            R('group', 'group %s is not in the seed (a new owner group is a ruled reclassification)' % g)
    trow = [int(r['kw'].get('app-debt-size', '-1')) for r in by('total')]
    tsum = sum(gsum.values())
    if trow != [tsum]:
        R('total', 'total app-debt-size=%s, but the APP-DEBT ceilings sum to %d (write `total app-debt-size=%d`)' % (
            trow, tsum, tsum))
    have = sum(appsize.values()) + sum(M['files'][f]['size'] for f in norow)
    if have > debt_base:
        R('debt.grew', 'app code in ring 0 is %d bytes (%d in files with no row), above the %d of fc731f9a2 by %d (no row form: move '
          'code out)' % (have, sum(M['files'][f]['size'] for f in norow), debt_base, have - debt_base))
    if s_total and tsum > s_total[0]:
        R('total', 'APP-DEBT ceilings sum to %d, above the seed total %d' % (tsum, s_total[0]))
    # ── INCLUDES, SYMLINKS
    for f, ent in sorted(M['files'].items()):
        if 'inc' in ent:
            check_includes(repo, os.path.join(KSRC, f), kroot, ent['inc'], False, by('include'), s_code, R)
    for r in by('include'):
        if (r['pos'][0], r['arg']) not in INC_SEEN:
            R('include.stale', 'stale include row %s :: %s' % (r['pos'][0], r['arg']))
    for l in M['links']:
        R('symlink', 'symlink %s/%s (no row form: what compiles into ring 0 is a plain file the walls see)' % (KSRC, l))
    for l in M['plinks']:
        R('symlink', 'symlink %s in a crate the kernel links (no row form)' % l)
    # ── MANIFEST, configs, specs
    for tag, msg in M['shape']:
        R(tag, msg)
    cfgrow = {r['pos'][0]: r['kw'].get('sha256') for r in by('cargoconfig')}
    for c, h in sorted(M['configs'].items()):
        if cfgrow.get(c) != h:
            R('config', 'cargo config %s sha256=%s, registered %s (a kernel build input, pinned present or absent)' % (
                c, h, cfgrow.get(c)))
    specrow = {r['pos'][0]: r['kw'].get('sha256') for r in by('targetspec')}
    for s, h in sorted(M['specs'].items()):
        if specrow.get(s) != h:
            R('targetspec', 'target spec %s link keys sha256=%s, registered %s' % (s, h, specrow.get(s)))
    for s in sorted(set(specrow) - set(M['specs'])):
        R('targetspec', 'stale targetspec row %s' % s)
    # ── BUILD
    bs = by('buildsites')
    want = {k: int(v) for k, v in (bs[0]['kw'].items() if bs else [])}
    if want != M['sites']:
        R('buildsites', 'kernel build sites changed: %s, registered %s' % (
            ' '.join('%s=%d' % kv for kv in sorted(M['sites'].items())), ' '.join('%s=%d' % kv for kv in sorted(want.items()))))
    flagrow = {r['arg'] for r in by('buildflag')}
    for t in sorted(M['words']):
        hard = re.search(r'--extern|^-[Ll]|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|(?<![\w])RUSTC=|LINKER|link-args?|'
                         r'-Clink|builder-nonliteral', t)
        if hard and t != PI_LINK:
            R('flag.hard', 'kernel build word %s (no row form: it links or runs something the walls do not see)' % t)
        elif t not in flagrow:
            R('flag.new', 'unregistered kernel build word %s' % t)
    for t in sorted(flagrow - M['words']):
        R('flag.stale', 'stale buildflag row %s' % t)
    for v in sorted(M['refs'] - s_refs):
        R('flag.var', 'a kernel cargo command uses $%s, not in the seed (no row form: a variable carries words the '
          'walls do not see)' % v)
    varrow = {r['pos'][0]: r['arg'] for r in by('buildvar')}
    for v in ('NIGHTLY_FLAGS', 'KERNEL_FP_RUSTFLAGS'):
        got = M['bvars'].get(v, set())
        if got != ({varrow[v]} if v in varrow else set()):
            R('buildvar', '%s is %s, registered %s' % (v, sorted(got), varrow.get(v)))
    envrow = {(r['pos'][0], r['arg']) for r in by('buildenv')}
    for (f, line) in sorted(M['env'] - envrow):
        R('buildenv', 'unregistered build environment in %s: %s (it reaches every kernel cargo line below it)' % (f, line))
    for (f, line) in sorted(envrow - M['env']):
        R('buildenv.stale', 'stale buildenv row %s :: %s' % (f, line))
    census = {'deps': len(cl['direct']), 'kernel': sum(1 for k in cl['direct'] if cls.get(k) == 'KERNEL'),
              'app-debt': sum(1 for k in cl['direct'] if cls.get(k) == 'APP-DEBT'), 'files': len(M['files']),
              'app-debt-files': len(appfiles), 'app-debt-size': sum(appsize.values()),
              'kernel-size': sum(e['size'] for f, e in M['files'].items() if f not in appfiles and f not in norow),
              'norow': (len(norow), sum(M['files'][f]['size'] for f in norow)),
              'closure': len(cl['pkgs']), 'via': len(cl['pkgs']) - len(cl['direct']), 'edges': len(cl['edges']),
              'kmention-files': kmention_files, 'items-named': len(named), 'item-rows': len(mrow), 'includes': len(by('include')), 'raised': raised_total,
              'mixed': len(mixed), 'dirs': M['dirs'], 'tables': M['tables'], 'sites': sum(M['sites'].values()),
              'appdeps': sorted(k[0] for k in cl['direct'] if cls.get(k) == 'APP-DEBT'),
              'appvia': sorted(k[0] for k in cl['pkgs'] if k not in cl['direct'] and cls.get(k) == 'APP-DEBT'),
              'groups': {g: (sum(1 for f, o in appfiles.items() if o == g),
                             sum(appsize[f] for f, o in appfiles.items() if o == g)) for g in set(appfiles.values())},
              'raised_by': raised_by, 'kedges': kedges, 'kpfiles': kpfiles,
              'headroom': sum(headroom(s_kfile[f][0]) for f, r in filerow.items() if r['pos'][1:2] == ['KERNEL'] and f in s_kfile)}
    for f, tgt in M.get('pathattrs', []):
        tr = filerow.get(tgt)
        if tr and tr['pos'][1:2] == ['APP-DEBT'] and (f, tgt) not in s_pathapp:
            R('pathmod', '%s compiles APP-DEBT file %s under another module path (#[path] or cfg_attr path; no row form: '
              'app code is reached by its own module path, which the call walls see)' % (f, tgt))
    base_cited = {}
    for r in base_rows or []:
        if r['kw'].get('ledger'):
            base_cited.setdefault(r['kw']['ledger'], []).append(r)
    for r in rows:
        lid = r['kw'].get('ledger')
        if lid and lid in base_cited and r['raw'] not in base_raw:
            R('ledger.reused', 'ledger=%s on registry line %d is already cited by a row of the merge-base registry (%s): '
              'a changed growth row cites a fresh ledger id' % (lid, r['line'], base_cited[lid][0]['raw'][:60]))
    cited = {}
    for r in rows:
        if r['kw'].get('ledger'):
            cited.setdefault(r['kw']['ledger'], []).append(r)
    for lid, rs in sorted(cited.items()):
        if len(rs) > 1:
            R('ledger.reused', 'ledger=%s is cited by %d registry rows (lines %s): one fresh ledger id per growth row' % (
                lid, len(rs), ', '.join(str(x['line']) for x in rs)))
    census['base'] = base_desc
    notes += ['  REVIEW ' + x for x in review]
    return red, notes, census


INC_SEEN = set()


def check_includes(repo, rel, root, incs, build_ok, increw, seedcode, R):
    rows = {(r['pos'][0], r['arg']): r for r in increw}
    base = os.path.dirname(os.path.join(repo, rel))
    for mac, arg, lit in incs:
        name = '#[path]' if mac == 'path' else mac + '!'
        if lit is not None:
            p = os.path.realpath(os.path.join(base, lit))
            if p == root or p.startswith(root + os.sep):
                continue
            key = (rel, arg)
            INC_SEEN.add(key)
            r = rows.get(key)
            shown = os.path.relpath(p, os.path.realpath(repo))
            if mac in ('include', 'path'):
                if key not in seedcode or not r or r['kw'].get('code') != 'yes':
                    R('include.code', '%s of code from outside the crate: %s -> %s (no row form past the seed: code that '
                      'compiles into ring 0 lives where the file wall sees it)' % (name, rel, shown))
                    continue
                n = size_of(lex2(read_text(p))[0]) if os.path.isfile(p) else -1
                want = int(r['kw'].get('size', '-1'))
                if n != want:
                    R('include.codesize', 'code included from outside %s: %s (%s) size %d, registered %d%s' % (
                        'grew' if n > want else 'shrank', shown, name, n, want, '' if n > want else ' — write size=%d' % n))
                continue
            if not r:
                R('include.data', 'unregistered out-of-tree %s(%s) in %s' % (name, arg, rel))
            continue
        if mac == 'include':
            if not (build_ok and re.match(r'^concat!\(env!\("OUT_DIR"\), "[\w./-]+"\)$', arg)):
                R('include.nonlit', 'non-literal include!(%s) in %s (no row form)' % (arg, rel))
            continue
        INC_SEEN.add((rel, arg))
        if (rel, arg) not in rows:
            R('include.data', 'unregistered non-literal %s(%s) in %s' % (name, arg, rel))


def report(red, notes, census, strict, out):
    w = out.write
    for tag, msg in red:
        w(msg + '\n')
    w('DEBT: %d APP-DEBT dependencies (%s); through them: %s\n' % (len(census['appdeps']), ' '.join(census['appdeps']),
                                                                 ' '.join(census['appvia']) or '-'))
    w('DEBT: %d APP-DEBT files, size %d (%d mixed, split owed), by owner (files/size): %s\n' % (
        census['app-debt-files'], census['app-debt-size'], census['mixed'], ' · '.join(
            '%s %d/%d' % (g, n, l) for g, (n, l) in sorted(census['groups'].items(), key=lambda t: -t[1][1]))))
    w('DEBT: %d file(s) with no row, size %d\n' % census['norow'])
    raised = [n for n in notes if n.startswith('  raise ')]
    if raised:
        w('DEBT GREW — %d raised since the seed%s:\n' % (census['raised'], ' (' + ', '.join(
            '%s +%d' % kv for kv in sorted(census['raised_by'].items())) + ')' if census['raised_by'] else ''))
        for n in raised:
            w(n + '\n')
    else:
        w('DEBT GREW — 0 raised since the seed\n')
    rv = [n for n in notes if n.startswith('  REVIEW ')]
    w('MERGE REVIEW — %d growth(s) the gate admits on a ledger row and cannot judge, against base %s; the independent '
      'reviewer reads each (file, bytes, ledger id):\n' % (len(rv), census.get('base', 'the seed')))
    for n in rv:
        w(n + '\n')
    w('GATE-KERNELWALL controls: edges=%d kernel-crate-edges-checked=%d kernel-crate-files-scanned=%d dirs=%d '
      'manifest-tables=%d build-sites=%d kernel-files-naming-app-code=%d mixed-items-named=%d kernel-size=%d '
      'kernel-headroom=%d\n' % (
          census['edges'], census['kedges'], census['kpfiles'], census['dirs'], census['tables'], census['sites'],
          census['kmention-files'], census['items-named'], census['kernel-size'], census['headroom']))
    w('GATE-KERNELWALL closure: crates=%d via=%d includes=%d raised=%d strict=%s (unit: bytes, comments and whitespace '
      'removed)\n' % (census['closure'], census['via'], census['includes'], census['raised'], 'on' if strict else 'off'))
    w('KERNELWALL: %s\n' % ('PASS (debt printed above)' if not red else 'RED (%d finding(s))' % len(red)))
    w('GATE-KERNELWALL: deps=%d kernel=%d app-debt=%d files=%d app-debt-files=%d app-debt-bytes=%d red=%d\n' % (
        census['deps'], census['kernel'], census['app-debt'], census['files'], census['app-debt-files'],
        census['app-debt-size'], len(red)))


def merge_base_registry(repo):
    """(description, registry text) at `git merge-base HEAD <ref>`, ref = $UNAOS_KERNELWALL_BASE or main. A missing ref
    or no merge base is NO VERDICT. The seed is the base only when the merge base exists and has no registry (it
    predates the gate), or when repo is not a git work tree's top (a fixture or a harness copy), and the header says so."""
    ref = os.environ.get('UNAOS_KERNELWALL_BASE') or 'main'
    def git(*a):
        p = subprocess.run(['git', '-C', repo] + list(a), capture_output=True, text=True)
        return p.stdout if p.returncode == 0 else None
    top = git('rev-parse', '--show-toplevel')
    if not top or os.path.realpath(top.strip()) != os.path.realpath(repo):
        return ('the seed (not a git work tree: a fixture or a harness copy)', None)
    if git('rev-parse', '--verify', '--quiet', ref + '^{commit}') is None:
        raise NoVerdict('the merge-review base ref %r does not exist (set UNAOS_KERNELWALL_BASE to the trunk this branch '
                        'merges onto, or unset it for main)' % ref)
    mb = git('merge-base', 'HEAD', ref)
    if not mb:
        raise NoVerdict('HEAD and %s have no merge base, so there is no registry to review against' % ref)
    mb = mb.strip()
    t = git('show', '%s:unaos/scripts/kernelwall.registry' % mb)
    if t is None:
        return ('the seed (merge base %s of HEAD and %s predates the gate: no registry there)' % (mb[:9], ref), None)
    return ('merge base %s of HEAD and %s' % (mb[:9], ref), t)


def run_tree(repo, meta=None, seed_sha=None, strict=None, min_files=200, min_pkgs=40, tree=None, small=False, base=None, debt_base=DEBT_BASE):
    INC_SEEN.clear()
    strict = os.environ.get('UNAOS_KERNELWALL_STRICT') == '1' if strict is None else strict
    reg = os.path.join(repo, 'unaos/scripts/kernelwall.registry')
    sp = os.path.join(repo, 'unaos/scripts/kernelwall.seed')
    if not os.path.isfile(reg) or not os.path.isfile(sp):
        raise NoVerdict('unaos/scripts/kernelwall.registry or kernelwall.seed is missing')
    small = small or min_files < 200
    if small and meta is not None and tree is None:
        tree = meta_to_tree(meta)
    M = measure(repo, meta, tree, min_files, min_pkgs, *((1, 1, 1) if small else (40, 20, 6)))
    red, notes, census = judge(repo, M, read_text(reg), read_text(sp), seed_sha or SEED_SHA256, strict,
                               base if base is not None else merge_base_registry(repo), debt_base)
    if not small and (census['kedges'] < 10 or census['kpfiles'] < 10):
        # the two walls that expect zero findings on the tree (edge, crate.names) must have looked at something
        raise NoVerdict('the KERNEL-crate edge wall checked %d edges and the crate-names wall scanned %d files (control: '
                        '>= 10 each)' % (census['kedges'], census['kpfiles']))
    return red, notes, census, strict


# ── seeding: the registry and the seed written from a measured tree and a classification ──────────────────────
def generate(repo, M, C):
    """C: deps {name: (class, owner, why)}, files {path: (class, owner, why)}, via_why {name: why}, inc_why {basename or
    '<nonliteral>': (why, class, owner)}, flag_why, env_why, cfg_why, var_why {key: why}, cites {crate: 'file:line'}."""
    cl = M['cl']
    reg, seed = [], []
    W = reg.append
    W('# ── direct dependencies of unaos-kernel (its own resolution: all tables, both arches, every kernel knob) ──')
    dcls = {}
    for k in sorted(cl['direct']):
        c, owner, why = C['deps'][k[0]]
        dcls[k] = c
    cls = classes_of(cl, dcls)

    def extras(k, e):
        x = ''
        if k[1].startswith('path:') and k[0] not in STRIA_CRATES:
            x += ' size=%d' % M['pathcrates'][k]['size']
            seed.append('pkgsize %s %s %d' % (k[0], k[1], M['pathcrates'][k]['size']))
        if e['build']:
            x += ' build=yes' + (' buildrs=' + sha256_file(os.path.join(e['dir'], 'build.rs')) if k[1].startswith('path:') else '')
        return x
    for k in sorted(cl['direct']):
        c, owner, why = C['deps'][k[0]]
        e = cl['pkgs'][k]
        extra = extras(k, e)
        cite = C['cites'].get(k[0].replace('-', '_')) or 'unaos/crates/kernel/Cargo.toml'
        feats = ','.join(sorted(e['features'])) or '-'
        if c == 'KERNEL':
            W('dep %s %s KERNEL%s cite=%s features=%s -- %s' % (k[0], k[1], extra, cite, feats, why))
        else:
            W('dep %s %s APP-DEBT owner=%s queue=KWOUT-%s ruled:%s%s cite=%s features=%s -- %s' % (
                k[0], k[1], owner, owner, SEED_RULING, extra, cite, feats, why))
            seed.append('appdep %s %s' % k)
        seed.append('direct %s %s' % k)
    W('')
    W('# ── the rest of the resolution (class computed: KERNEL if a KERNEL crate depends on it, else APP-DEBT) ──')
    for k in sorted(set(cl['pkgs']) - cl['direct']):
        e = cl['pkgs'][k]
        par = sorted(a[0] for a, b in cl['edges'] if b == k)[0]
        W('via %s %s parent=%s%s features=%s -- %s (%s)' % (k[0], k[1], par, extras(k, e),
                                                           ','.join(sorted(e['features'])) or '-', C['via_why'][k[0]], cls[k]))
        seed.append('closure %s %s' % k)
        if cls[k] == 'APP-DEBT':
            seed.append('appvia %s %s' % k)
    for k, e in sorted(cl['pkgs'].items()):
        seed.append('pkgfeat %s %s %s' % (k[0], k[1], ','.join(sorted(e['features'])) or '-'))
    appn = sorted({k[0].replace('-', '_') for k, c in cls.items() if c == 'APP-DEBT'})
    apps = [f for f in M['files'] if C['files'][f][0] == 'APP-DEBT']
    mixed = {f for f in apps if 'split owed' in C['files'][f][2]}
    ctx = call_context(M, {f: C['files'][f][1] for f in apps}, mixed, appn)
    calls = {f: file_calls(ent.get('code', ''), f, ctx) for f, ent in M['files'].items() if f.endswith('.rs')}
    W('')
    W('# ── kernel source files: KERNEL. Rowless growth up to headroom(seed size) = max(1024, min(seed/4, 8192)) over')
    W('#    min(size=, seed), never re-armed; a shrink is written down; size=/mods= above the seed carry ledger=<id> whose')
    W('#    row names the file (not an id frozen at the seed). mentions= (app code named) and tokens= (app module leaf')
    W('#    names) only go down, no row form ──')
    for f, ent in sorted(M['files'].items()):
        c, o, why = C['files'][f]
        if c != 'KERNEL':
            continue
        fc = calls.get(f) or {'mentions': 0, 'tokens': 0}
        W('file %s KERNEL size=%d mods=%d mentions=%d tokens=%d -- %s' % (f, ent['size'], ent.get('mods', 0), fc['mentions'],
                                                                         fc['tokens'], why))
        seed.append('kfile %s %d %d %d %d' % (f, ent['size'], ent.get('mods', 0), fc['mentions'], fc['tokens']))
    W('')
    W('# ── kernel source files: APP-DEBT. ceiling= only goes down; STRIA is hard; others grow only by a raise row. A MIXED')
    W('#    file (split owed) also carries mentions= and tokens=, which only go down with no row form ──')
    groups = {}
    for f, ent in sorted(M['files'].items(), key=lambda t: (C['files'][t[0]][1] or '', t[0])):
        c, o, why = C['files'][f]
        if c != 'APP-DEBT':
            continue
        extra = ''
        if f in mixed:
            fc = calls.get(f) or {'mentions': 0, 'tokens': 0}
            extra = ' mentions=%d tokens=%d' % (fc['mentions'], fc['tokens'])
            seed.append('mcount %s %d %d' % (f, fc['mentions'], fc['tokens']))
        W('file %s APP-DEBT ceiling=%d owner=%s queue=KWOUT-%s ruled:%s%s -- %s' % (f, ent['size'], o, o, SEED_RULING, extra, why))
        seed.append('appfile %s %d %s %s' % (f, ent['size'], o, 'mixed' if f in mixed else 'pure'))
        groups[o] = groups.get(o, 0) + ent['size']
    named = {}
    for f, fc in sorted(calls.items()):
        c, o, why = C['files'][f]
        if o != 'STRIA' and fc['stria']:
            seed.append('stria %s %d' % (f, fc['stria']))
        if c == 'KERNEL' or f in mixed:
            seed += ['mname %s :: %s' % (f, nm) for nm in sorted(fc['names'])]
            for u, k in sorted(fc['wide'].items()):
                seed += ['wideuse %s :: %s' % (f, u)] * k
            for mf, it in sorted(fc['items']):
                key = '%s::%s' % (mf, it)
                named.setdefault(key, set()).add(f)
                seed.append('mitemuse %s %s' % (f, key))
    W('')
    W('# ── items of MIXED files named by KERNEL files: kernel (any file may name it) or app (only the seeded namers) ──')
    citems = C.get('items', {})
    for key in sorted(named):
        if not any(C['files'][f][0] == 'KERNEL' for f in named[key]):
            continue
        mf = key.split('::')[0]
        cls_ = citems.get(key) or ('app', C['files'][mf][1], 'unclassified at the seed: app by default')
        if cls_[0] == 'kernel':
            W('mitem %s kernel -- %s' % (key, cls_[1]))
        else:
            W('mitem %s app owner=%s -- %s' % (key, cls_[1], cls_[2]))
        seed.append('mitemclass %s %s' % (key, cls_[0]))
    for f, tgt in sorted(set(M.get('pathattrs', []))):
        if C['files'].get(tgt, ('',))[0] == 'APP-DEBT':
            seed.append('pathapp %s :: %s' % (f, tgt))
    frozen = sorted(C['ledger_frozen']) if 'ledger_frozen' in C else sorted(ledger_rows(repo))
    seed += ['ledgerid %s' % x for x in frozen]
    seed.append('ledgerset %s' % hashlib.sha256('\n'.join(frozen).encode()).hexdigest())
    W('')
    W('# ── owner groups (the sum of their files\' ceilings) and the total ──')
    for o in sorted(groups):
        W('group %s ceiling=%d' % (o, groups[o]))
        seed.append('group %s %d' % (o, groups[o]))
    W('total app-debt-size=%d' % sum(groups.values()))
    seed.append('total %d' % sum(groups.values()))
    for c in sorted(STRIA_CRATES):
        items = set()
        for f, ent in M['files'].items():
            items |= crate_items(ent.get('code', ''), c)
        seed += ['item %s %s' % (c, it) for it in sorted(items)]
    W('')
    W('# ── includes reaching outside crates/kernel/src (data: a row each; code: only the seeded ones, size-ratcheted) ──')
    root = os.path.realpath(os.path.join(repo, KSRC))
    for f, ent in sorted(M['files'].items()):
        rel = os.path.join(KSRC, f)
        base = os.path.dirname(os.path.join(repo, rel))
        for mac, arg, lit in ent.get('inc', []):
            if lit is not None:
                p = os.path.realpath(os.path.join(base, lit))
                if p == root or p.startswith(root + os.sep):
                    continue
                why, icls, iown = C['inc_why'][os.path.basename(lit)]
                if mac in ('include', 'path'):
                    W('include %s code=yes size=%d class=%s%s :: %s -- %s' % (
                        rel, size_of(lex2(read_text(p))[0]), icls, ' owner=' + iown if iown else '', arg, why))
                    seed.append('codeinc %s :: %s' % (rel, arg))
                else:
                    W('include %s :: %s -- %s' % (rel, arg, why))
            else:
                W('include %s :: %s -- %s' % (rel, arg, C['inc_why']['<nonliteral>'][0]))
    W('')
    W('# ── the kernel build commands: sites, their words, the two flag variables, the environment around them ──')
    W('buildsites ' + ' '.join('%s=%d' % kv for kv in sorted(M['sites'].items())))
    for t in sorted(M['words']):
        W('buildflag :: %s -- %s' % (t, C['flag_why'].get(t, 'a word of a kernel cargo command')))
    seed += ['buildref %s' % v for v in sorted(M['refs'])]
    for v, vals in sorted(M['bvars'].items()):
        W('buildvar %s :: %s -- %s' % (v, sorted(vals)[0], C['var_why'].get(v, 'a kernel flag variable')))
    for f, line in sorted(M['env']):
        n = re.search(ENVNAMES, line).group(0)
        W('buildenv %s :: %s -- %s' % (f, line, C['env_why'].get(n, 'a build variable exported around the kernel builds')))
    for c, h in sorted(M['configs'].items()):
        W('cargoconfig %s sha256=%s -- %s' % (c, h, C['cfg_why'].get(c, 'absent; a new one is a kernel build input')))
    for s, h in sorted(M['specs'].items()):
        W('targetspec %s sha256=%s -- its link keys (linker, flavor, pre/post link args and objects)' % (s, h))
    return '\n'.join(reg) + '\n', '\n'.join(seed) + '\n'


# ── the self-test: an on-disk fixture, controls, one plant per tag ─────────────────────────────────────────────
def fixture():
    F = {}
    F['docs/dev/RULINGS.md'] = ('| id | x |\n' + ''.join('| R%d | 2026 | s | "q" | a | live | — |\n' % i for i in range(130, 142))
                                + '| R142 | 2026 | s | "only kernel stuff" | GATE-KERNELWALL SR10264 | live | — |\n'
                                + '| R143 | 2026 | s | "q" | zzruled.rs leftpad zzvia | live | — |\n'
                                + '| R150 | 2026 | s | "q" | zzapp.rs | retracted | — |\n')
    F['docs/dev/QUEUE.md'] = '· KWOUT-STRIA KWOUT-DESKTOP KWOUT-PRINCIPIA\n'
    F['docs/dev/LEDGER.md'] = ('| id | item |\n|---|---|\n| SR7 | a fix in video/wm.rs |\n| SR8 | drv.rs grew for a driver; '
                               'net and prefs_core |\n| SR9 | an unrelated row |\n'
                               '| SR60 | a driver fix in drv.rs |\n| SR61 | a window fix in video/wm.rs |\n'
                               '| SR63 | a fix in builder/src/drv.rs |\n| SR64 | a fence fix in sched.rs |\n'
                               '| SR65 | a repair of the window table in video/wm.rs |\n| SR66 | a second fix in video/wm.rs |\n'
                               '| SR70 | the seat: zzpad: KERNEL because it pads the frames of the driver; zzapp_core: '
                               'APP-DEBT ceiling=100 cure: it moves to ring 3 with the shell |\n'
                               '| SR71 | zzpad and zzapp_core are named here and not classified |\n'
                               '| SR72 | a self-test in sched/zzwit.rs |\n'
                               '| SR73 | the seat: yuv_core: APP-DEBT ceiling=100 cure: the picture reader leaves the kernel |\n'
                               '| SR74 | the seat: zzseat.rs: APP-DEBT ceiling=11 cure: it moves to ring 3 with the shell |\n')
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
                                      '        .env("RUSTFLAGS", "-C panic=abort");\n    k.arg("--features").arg(&list);\n}\n')
    F['unaos/crates/kernel/src/main.rs'] = ('// the entry\nmod drv;\nmod sched;\nfn main() { let _ = spin::Once::<u8>::new(); '
                                            'crate::sched::sched1(); crate::video::wm::w1(); }\n')
    # a driver at a realistic size (~40 KB of code, so its headroom is the 8192-byte cap) and a large MIXED file
    F['unaos/crates/kernel/src/drv.rs'] = ('pub fn d() { let _ = prefs_core::get("a"); }\n#[path = "../../../libs/sbc.rs"]\n'
                                           'mod sbc;\n' + ''.join('pub fn reg%d(base: usize) -> u32 { unsafe { core::ptr::'
                                                                   'read_volatile((base + %d) as *const u32) } }\n' % (i, i * 4)
                                                                   for i in range(500)))
    F['unaos/crates/kernel/src/sched.rs'] = ''.join('pub fn sched%d() {}\n' % i for i in range(3000))
    F['unaos/crates/kernel/src/video/dock.rs'] = ''.join('pub fn dock%d() {}\n' % i for i in range(40))
    F['unaos/libs/sbc.rs'] = 'pub fn e() {}\n' * 4
    F['unaos/crates/kernel/src/video/vplay.rs'] = 'use timeline_core::Timeline;\n' + 'fn f() {}\n' * 9
    F['unaos/crates/kernel/src/video/wm.rs'] = ''.join('fn w%d() {}\n' % i for i in range(6)) + 'fn w9() { crate::video::vplay::f(); }\n'
    F['unaos/crates/kernel/src/data.rs'] = 'static B: &[u8] = include_bytes!("../../../res/blob.bin");\n'
    F['unaos/crates/net/Cargo.toml'] = '[package]\nname = "net"\n'
    F['unaos/crates/net/src/lib.rs'] = 'pub fn n() {}\n'
    F['unaos/libs/timeline_core/src/lib.rs'] = 'pub fn x() {}\n'
    F['unaos/libs/prefs_core/src/lib.rs'] = 'pub fn x() {}\n'
    return F


def fixture_meta(root, extra=None):
    def pkg(name, src, dir_, deps=(), build=False):
        return {'id': name + '-id', 'name': name, 'version': '0.1.0', 'source': src,
                'manifest_path': os.path.join(root, dir_, 'Cargo.toml'),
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


FIX_CLASS = {
    'deps': {'spin': ('KERNEL', None, 'the lock'), 'timeline_core': ('APP-DEBT', 'STRIA', 'the editor model'),
             'prefs_core': ('APP-DEBT', 'DESKTOP', 'prefs'), 'net': ('KERNEL', None, 'wire parsers')},
    'files': {'main.rs': ('KERNEL', None, 'the entry'), 'drv.rs': ('KERNEL', None, 'a driver'),
              'data.rs': ('KERNEL', None, 'data'), 'video/vplay.rs': ('APP-DEBT', 'STRIA', 'the player'),
              'video/wm.rs': ('APP-DEBT', 'DESKTOP', 'the window manager (split owed)'),
              'sched.rs': ('APP-DEBT', 'DESKTOP', 'the scheduler with the desktop pump (split owed)'),
              'video/dock.rs': ('APP-DEBT', 'DESKTOP', 'the dock')},
    'items': {'sched.rs::sched1': ('kernel', 'the scheduler tick'), 'video/wm.rs::w1': ('app', 'DESKTOP', 'the window table')},
    'ledger_frozen': ['SR7', 'SR8', 'SR9'],
    'via_why': {'lock_api': "spin's lock api"},
    'inc_why': {'blob.bin': ('a blob', None, None), 'sbc.rs': ('a codec compiled in by path (seeded)', 'APP-DEBT', 'DESKTOP'),
                '<nonliteral>': ('a generated blob', None, None)},
    'flag_why': {}, 'env_why': {}, 'cfg_why': {}, 'var_why': {},
    'cites': {'spin': 'main.rs', 'timeline_core': 'video/vplay.rs', 'prefs_core': 'drv.rs'},
}


def _write_tree(d, F):
    for p, t in F.items():
        q = os.path.join(d, p)
        os.makedirs(os.path.dirname(q), exist_ok=True)
        with open(q, 'w') as f:
            f.write(t)


def fixture_registry(scratch):
    """(FIX_REG, FIX_SEED): the fixture's registry and seed, written by generate() from the measured fixture."""
    base = tempfile.mkdtemp(prefix='kernelwall-fixreg.', dir=scratch)
    try:
        _write_tree(base, fixture())
        meta = fixture_meta(base)
        M = measure(base, meta, meta_to_tree(meta), 3, 3, 1, 1, 1)
        return generate(base, M, FIX_CLASS)
    finally:
        shutil.rmtree(base, ignore_errors=True)


def selftest(scratch_parent):
    import io
    FIX_REG, FIX_SEED = fixture_registry(scratch_parent)
    base = tempfile.mkdtemp(prefix='kernelwall-selftest.', dir=scratch_parent)
    retired = set(RETIRED)
    RETIRED.clear()      # the fixture has files of its own under such names
    try:
        def run(F, reg=None, seed=None, extra=None, strict=False, post=None, mbase=None, debt_base=DEBT_BASE):
            d = tempfile.mkdtemp(dir=base)
            _write_tree(d, F)
            for p, t in (('unaos/scripts/kernelwall.registry', FIX_REG if reg is None else reg),
                         ('unaos/scripts/kernelwall.seed', FIX_SEED if seed is None else seed)):
                with open(os.path.join(d, p), 'w') as f:
                    f.write(t)
            if post:
                post(d)
            buf = io.StringIO()
            try:
                red, notes, census, _ = run_tree(d, fixture_meta(d, extra), hashlib.sha256(FIX_SEED.encode()).hexdigest(),
                                                 strict, min_files=3, min_pkgs=3,
                                                 base=mbase or ('the seed (fixture)', None), debt_base=debt_base)
            except NoVerdict as e:
                return 'NOVERDICT', 'NO VERDICT %s' % e, set()
            report(red, notes, census, strict, buf)
            return ('RED' if red else 'GREEN'), buf.getvalue(), {t for t, _ in red}

        K = 'unaos/crates/kernel/src/'

        def mod(**kv):
            F = fixture()
            F.update({k.replace('@', K): v for k, v in kv.items()})
            return F

        def rg(old, new, reg=None):
            r = FIX_REG if reg is None else reg
            assert old in r, old
            return r.replace(old, new)

        def regline(prefix):
            return next(l for l in FIX_REG.split('\n') if l.startswith(prefix))

        def add_dep(name, src, parent='unaos-kernel'):
            def x(m, pkg, node):
                m['packages'].append(pkg(name, src, 'reg/' + name))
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

        def setp(name, key, val):
            def x(m, pkg, node):
                for p in m['packages']:
                    if p['name'] == name:
                        p[key] = val
            return x

        def rename(m, pkg, node):
            m['packages'][0]['dependencies'][0]['rename'] = 'lk'

        def addbuild(m, pkg, node):
            m['packages'][-1]['targets'].append({'kind': ['custom-build']})

        def symlinked(d):
            os.makedirs(os.path.join(d, 'unaos/libs/editor'))
            os.symlink(os.path.join(d, 'unaos/libs/editor'), os.path.join(d, K, 'video/nle'))

        F0 = fixture()
        vp, wm, ar, mn, dv = (F0[K + 'video/vplay.rs'], F0[K + 'video/wm.rs'], F0['unaos/arroyo'], F0[K + 'main.rs'],
                              F0[K + 'drv.rs'])
        wmfile = regline('file video/wm.rs ')
        wmceil = int(re.search(r'ceiling=(\d+)', wmfile).group(1))
        wm2 = wm + 'fn g() {}\n'
        wm2size = size_of(wm2)
        drvsize = int(re.search(r'size=(\d+)', regline('file drv.rs ')).group(1))
        PD = 'APP-DEBT owner=DESKTOP queue=KWOUT-DESKTOP ruled:R142 size='
        raise_wm = 'raise video/wm.rs ceiling=%d ledger=SR61 -- a fix\n' % wm2size
        drvhr = headroom(drvsize)
        drvrow = regline('file drv.rs ')
        def pad(n):
            """A static string of exactly n bytes of code."""
            return 'static ZZPAD: &str = "%s";\n' % ('x' * (n - size_of('static ZZPAD: &str = "";')))
        def drvreg(size, ledger):
            return rg(drvrow, re.sub(r'size=\d+', 'size=%d' % size, drvrow).replace(' -- ', ' ledger=%s -- ' % ledger, 1))
        dvless = dv.replace(''.join('pub fn reg%d(base: usize) -> u32 { unsafe { core::ptr::read_volatile((base + %d) as '
                                    '*const u32) } }\n' % (i, i * 4) for i in range(400, 500)), '')
        sch = F0[K + 'sched.rs']
        schfix = sch + 'pub fn sched_fix() { core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst); }\n'
        raise_sch = lambda t: 'raise sched.rs ceiling=%d ledger=SR64 -- a fence fix\n' % size_of(t)
        def sums(reg):
            """group and total rows rewritten to the sums of the file ceilings in `reg`."""
            g = {}
            for l in reg.split('\n'):
                m = re.match(r'^file \S+ APP-DEBT ceiling=(\d+) owner=(\w+)', l)
                if m:
                    g[m.group(2)] = g.get(m.group(2), 0) + int(m.group(1))
            for o, n in g.items():
                reg = re.sub(r'group %s ceiling=\d+' % o, 'group %s ceiling=%d' % (o, n), reg)
            return re.sub(r'total app-debt-size=\d+', 'total app-debt-size=%d' % sum(g.values()), reg)
        newapp = 'file zzapp.rs APP-DEBT ceiling=7 owner=DESKTOP queue=KWOUT-DESKTOP ruled:%s -- new debt\n'
        zzdep = 'dep zzpad crates.io KERNEL %s cite=unaos/crates/kernel/Cargo.toml features=- -- pads\n'
        zzvia = 'via %s crates.io parent=timeline_core size=%d seat:%s features=- -- app code\n'
        witmod = '#[cfg(all(feature = "login", feature = "witness"))]\npub mod zzwit;\n'
        witf = {'@sched.rs': sch + witmod, '@sched/zzwit.rs': 'pub fn go() { crate::video::wm::w1(); }\n'}
        witrow = 'file sched/zzwit.rs WITNESS ledger=SR72 -- a self-test of the scheduler\n'
        zzsf = lambda n: 'pub fn z() {}\n' + '// c\n' * n
        zzsn = size_of(zzsf(0))
        seatfile = lambda c, sr, cls_='APP-DEBT': sums(FIX_REG + 'file zzseat.rs %s ceiling=%d owner=DESKTOP queue=KWOUT-DESKTOP seat:%s -- new debt\n' % (cls_, c, sr))
        zzco = 'macro_rules! calls { () => {} }\ncalls! { on_zz, zz, ZZ: fn(); }\n'
        fixdebt = sum(int(x) for x in re.findall(r'^file \S+ APP-DEBT ceiling=(\d+)', FIX_REG, re.M))
        cases = [
            ('seat', 'a new Stria crate on a seat row',
             dict(extra=add_dep('yuv_core', CRATES_IO, parent='timeline_core'), reg=FIX_REG + zzvia % ('yuv_core', 100, 'SR73'))),
            ('seat', 'a new APP-DEBT file whose ledger row gives it a class, a ceiling and a cure (J1)',
             dict(F=mod(**{'@zzseat.rs': zzsf(0)}), reg=seatfile(zzsn, 'SR74'))),
            ('ruling', 'the same file: the row written by whoever added it does not admit it',
             dict(F=mod(**{'@zzseat.rs': zzsf(0)}), reg=seatfile(zzsn, 'SR74'))),
            ('ruling', 'a new Stria-owned file whose ledger row gives it a class (J2)',
             dict(F=mod(**{'@video/timeline2.rs': zzsf(0)}), reg=sums(FIX_REG + 'file video/timeline2.rs APP-DEBT ceiling=%d owner=STRIA queue=KWOUT-STRIA seat:SR74 -- new debt\n' % zzsn))),
            ('seat', 'a KERNEL file row on a seat id',
             dict(F=mod(**{'@zzseat.rs': zzsf(0)}), reg=FIX_REG + 'file zzseat.rs KERNEL size=%d mods=0 mentions=0 tokens=0 seat:SR74 -- new\n' % zzsn)),
            ('retired', 'new code under a seeded name whose code had left (J11)',
             dict(reg=FIX_REG, retired=('video/wm.rs',))),
            ('debt.grew', 'an unregistered file takes the app bytes above the base (J4)',
             dict(F=mod(**{'@zzseat.rs': zzsf(0)}), debt_base=fixdebt)),
            ('mention.new', 'a KERNEL file reaches a new app file through an app file\'s glob re-export (J3)',
             dict(F=mod(**{'@video/zzhid.rs': 'pub fn zzgo() {}\n', '@video/vplay.rs': vp + 'pub use super::zzhid::*;\n',
                           '@drv.rs': dv + 'pub fn zz() { crate::video::vplay::zzgo(); }\n'}), want='zzhid.rs')),
            ('mention.new', 'the same by a named re-export with an alias (J3)',
             dict(F=mod(**{'@video/zzhid.rs': 'pub fn zzgo() {}\n', '@video/vplay.rs': vp + 'pub use super::zzhid::zzgo as other;\n',
                           '@drv.rs': dv + 'pub fn zz() { crate::video::vplay::other(); }\n'}), want='zzhid.rs')),
            ('hook', 'a registered function pointer of app code (J4)',
             dict(F=mod(**{'@callout.rs': zzco, '@video/vplay.rs': vp + 'pub fn zzreg() { crate::callout::on_zz(f); }\n'}),
                  reg=FIX_REG + 'file callout.rs KERNEL size=%d mods=0 mentions=0 tokens=0 ledger=SR60 -- calls\n' % size_of(zzco))),
            ('hook', 'the same handed over by a third file, by its path (J4)',
             dict(F=mod(**{'@drv.rs': dv + 'pub fn on_zz(f: fn()) {}\n', '@video/wm.rs': wm + 'fn zzr() { crate::drv::on_zz(crate::video::vplay::f); }\n'}))),
            ('mention.grew', 'a KERNEL file that fires the callout names the app file behind it (J4)',
             dict(F=mod(**{'@callout.rs': zzco, '@video/vplay.rs': vp + 'pub fn zzreg() { crate::callout::on_zz(f); }\n',
                           '@drv.rs': dv + 'pub fn zz() { crate::callout::zz(); }\n'}),
                  reg=FIX_REG + 'file callout.rs KERNEL size=%d mods=0 mentions=0 tokens=0 ledger=SR60 -- calls\n' % size_of(zzco), want='drv.rs')),
            ('seed', 'tampered seed', dict(seed=FIX_SEED + 'total 99\n')),
            ('reason', 'a row with no reason', dict(reg=rg(' -- the lock', ''))),
            ('rename', 'renamed dependency', dict(extra=rename)),
            ('source', 'git source', dict(extra=setp('lock_api', 'source', 'git+https://x.invalid/lock_api#abc'))),
            ('dep.new', 'new direct dependency', dict(extra=add_dep('leftpad', CRATES_IO))),
            ('dep.class', 'dep row with a bad class', dict(reg=rg('dep spin crates.io KERNEL', 'dep spin crates.io KERNAL'))),
            ('dep.owner', 'APP-DEBT owner with no queue row', dict(reg=rg(PD, PD.replace('DESKTOP', 'ZZOWN')))),
            ('dep.cite', 'dep cite naming nothing', dict(reg=rg('cite=main.rs', 'cite=data.rs'))),
            ('dep.stale', 'stale dep row', dict(reg=FIX_REG + 'dep zzgone crates.io KERNEL cite=main.rs features=- -- gone\n')),
            ('ruling', 'new KERNEL dependency citing a ruling that does not name it',
             dict(extra=add_dep('zzpad', CRATES_IO), reg=FIX_REG + 'dep zzpad crates.io KERNEL ruled:R130 cite=unaos/crates/kernel/Cargo.toml features=- -- pads\n')),
            ('seat', 'new KERNEL dependency on a ledger row that does not classify it',
             dict(extra=add_dep('zzpad', CRATES_IO), reg=FIX_REG + zzdep % 'seat:SR71')),
            ('seat', 'new KERNEL dependency on a seat id that is no ledger row',
             dict(extra=add_dep('zzpad', CRATES_IO), reg=FIX_REG + zzdep % 'seat:SR999')),
            ('seat', 'new KERNEL dependency on a seed-era ledger row',
             dict(extra=add_dep('zzpad', CRATES_IO), reg=FIX_REG + zzdep % 'seat:SR8')),
            ('seat', 'an APP-DEBT crate the seat row calls KERNEL',
             dict(extra=add_dep('zzpad', CRATES_IO, parent='timeline_core'), reg=FIX_REG + zzvia % ('zzpad', 1, 'SR70'))),
            ('seat', 'a new APP-DEBT crate whose ledger row gives it a class, a ceiling and a cure',
             dict(extra=add_dep('zzapp_core', CRATES_IO, parent='timeline_core'), reg=FIX_REG + zzvia % ('zzapp_core', 100, 'SR70'))),
            ('seat', 'a seat: on a seeded Stria dependency',
             dict(reg=rg('owner=STRIA queue=KWOUT-STRIA ruled:R142', 'owner=STRIA queue=KWOUT-STRIA ruled:R142 seat:SR70'))),
            ('ruling', 'new KERNEL dependency with neither ruled: nor seat:',
             dict(extra=add_dep('zzpad', CRATES_IO), reg=FIX_REG + zzdep % '')),
            ('dep.new', 'new dependency the seat classified, its registry row removed',
             dict(extra=add_dep('zzpad', CRATES_IO))),
            ('via.new', 'new transitive crate', dict(extra=add_dep('zzvia', CRATES_IO, parent='spin'))),
            ('ruling', 'new crate under an APP-DEBT crate with only a via row (case E)',
             dict(extra=add_dep('zzcodec', CRATES_IO, parent='timeline_core'), reg=FIX_REG + 'via zzcodec crates.io parent=timeline_core features=- -- codec\n')),
            ('via.parent', 'via row naming a wrong parent', dict(reg=rg('parent=spin', 'parent=net'))),
            ('via.stale', 'stale via row', dict(reg=FIX_REG + 'via zzold crates.io parent=spin features=- -- gone\n')),
            ('edge', 'KERNEL crate edge to APP-DEBT', dict(extra=edge('net', 'timeline_core'))),
            ('features', 'a KERNEL crate feature turned on', dict(extra=feat('spin', 'rwlock'))),
            ('stria.features', 'Stria crate feature turned on (timeline_core render), row updated',
             dict(extra=feat('timeline_core', 'render'), reg=rg('features=- -- the editor model', 'features=render -- the editor model'))),
            ('stria.item', 'a new Stria item named from the kernel', dict(F=mod(**{'@video/vplay.rs': vp.replace('fn f() {}', 'fn f() { timeline_core::ripple(); }', 1)}))),
            ('build', 'build script in a path crate', dict(extra=addbuild)),
            ('buildrs', 'build.rs of a build=yes path crate edited', dict(
                F=mod(**{'unaos/crates/net/build.rs': 'fn main() { gen(); }\n'}), extra=addbuild,
                reg=rg('dep net path:unaos/crates/net KERNEL size=', 'dep net path:unaos/crates/net KERNEL build=yes buildrs=%s size=' % hashlib.sha256(b'fn main() {}\n').hexdigest()))),
            ('crate.ktrip', 'KERNEL path crate past its headroom', dict(F=mod(**{'unaos/crates/net/src/lib.rs': 'pub fn n() {}\n' + 'pub fn m() {}\n' * 120}))),
            ('crate.kreg', 'KERNEL path crate registered above its seed without a ledger id',
             dict(reg=re.sub(r'(dep net path:unaos/crates/net KERNEL size=)(\d+)', lambda m: m.group(1) + str(int(m.group(2)) + 5000), FIX_REG))),
            ('crate.grew', 'APP-DEBT path crate the kernel links grew (case M, non-Stria)', dict(F=mod(**{'unaos/libs/prefs_core/src/lib.rs': 'pub fn x() {}\n' * 2000}))),
            ('crate.shrank', 'APP-DEBT path crate shrank, size not lowered', dict(F=mod(**{'unaos/libs/prefs_core/src/lib.rs': 'fn x(){}\n'}))),
            ('crate.names', 'KERNEL path crate names an APP-DEBT crate', dict(F=mod(**{'unaos/crates/net/src/lib.rs': 'pub fn n() { prefs_core::x(); }\n'}))),
            ('file.new', 'new file', dict(F=mod(**{'@zznew.rs': 'fn z() {}\n'}))),
            ('file.new', 'a src/target directory is walked (case O)', dict(F=mod(**{'@target/mod.rs': 'pub fn cut() {}\n' * 50}))),
            ('witness', 'a WITNESS file whose mod line is compiled in every build',
             dict(F=mod(**dict(witf, **{'@sched.rs': sch + 'pub mod zzwit;\n'})), reg=FIX_REG + witrow)),
            ('witness', 'a WITNESS file whose mod line only accepts the witness (any)',
             dict(F=mod(**dict(witf, **{'@sched.rs': sch + witmod.replace('all(', 'any(')})), reg=FIX_REG + witrow)),
            ('witness', 'a WITNESS file that a file of every build takes in with include!',
             dict(F=mod(**dict(witf, **{'@drv.rs': dv + 'mod zzin { include!("sched/zzwit.rs"); }\n'})), reg=FIX_REG + witrow)),
            ('witness', 'a WITNESS file named by a file of every build',
             dict(F=mod(**dict(witf, **{'@drv.rs': dv.replace('pub fn d() {', 'pub fn d() { crate::sched::zzwit::go();')})), reg=FIX_REG + witrow)),
            ('file.class', 'file row with a bad class', dict(reg=rg('file data.rs KERNEL', 'file data.rs KERNAL'))),
            ('kfile.reg', 'new KERNEL file registered with a reason, no ledger id (case B)',
             dict(F=mod(**{'@video/colorgrade.rs': 'pub fn grade(px: &mut [u32]) { for p in px { *p ^= 0x00ff00; } }\n'}),
                  reg=FIX_REG + 'file video/colorgrade.rs KERNEL size=50 mods=0 mentions=0 tokens=0 -- scan-out helper\n')),
            ('kfile.reg', 'KERNEL size= re-registered above the seed, no ledger id (case J)',
             dict(F=mod(**{'@drv.rs': dv + 'fn app() {}\n' * 1000}), reg=rg('file drv.rs KERNEL size=%d' % drvsize, 'file drv.rs KERNEL size=%d' % (drvsize + 9000)))),
            ('ledger.frozen', 'KERNEL size= re-registered on a seed-era ledger id (SR8 names drv.rs)',
             dict(F=mod(**{'@drv.rs': dv + pad(drvhr + 100)}), reg=drvreg(size_of(dv + pad(drvhr + 100)), 'SR8'))),
            ('kfile.trip', 'KERNEL file grown by headroom(seed)+1 bytes, no row (the limit; case C)',
             dict(F=mod(**{'@drv.rs': dv + pad(drvhr + 1)}))),
            ('kfile.shrank', 'KERNEL file shrank, size= not lowered (case C3)', dict(F=mod(**{'@drv.rs': dvless}))),
            ('kfile.trip', 'shrink then refill: size= lowered (no row needed), then +1 byte',
             dict(F=mod(**{'@drv.rs': dvless + pad(64)}), reg=rg(drvrow, re.sub(r'size=\d+', 'size=%d' % (size_of(dvless) + 63), drvrow)))),
            ('kfile.reg', 'size= raised back toward the seed after a lowering in the base registry, no ledger row',
             dict(F=mod(**{'@drv.rs': dvless + pad(600)}), reg=rg(drvrow, re.sub(r'size=\d+', 'size=%d' % size_of(dvless + pad(600)), drvrow)),
                  mbase=('a test base', rg(drvrow, re.sub(r'size=\d+', 'size=%d' % size_of(dvless), drvrow))))),
            ('wide', 'use crate::video::{self as v}; v::wm::w1() from KERNEL drv.rs (case T5)',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'use crate::video::{self as v}; pub fn d() { v::wm::w1();')}))),
            ('token.grew', 'crate::core::vplay is a module of this crate, core::vplay is not (LANGPATH)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'fn main() { crate::core::vplay::f();')}))),
            ('token.grew', 'raw identifier crate::video::r#vplay (case T6)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'fn main() { crate::video::r#vplay::f();')}))),
            ('mention.grew', 'an alias re-exported through vplay (case D)',
             dict(F=mod(**{'@video/vplay.rs': vp.replace('use timeline_core::Timeline;\n', 'pub use timeline_core as tl;\n'),
                           '@main.rs': mn.replace('fn main() {', 'fn main() { crate::video::vplay::tl::Timeline::new();')}))),
            ('appfile.grew', 'MIXED sched.rs grown by headroom(seed)+1 with no row',
             dict(F=mod(**{'@sched.rs': sch + pad(headroom(size_of(sch)) + 1)}))),
            ('appfile.grew', 'MIXED wm.rs: ceiling lowered, then refilled by 1 byte (no headroom off the seed)',
             dict(F=mod(**{'@video/wm.rs': wm.replace('fn w5() {}\n', 'fn w55() {}\n')}),
                  reg=sums(rg(wmfile, wmfile.replace('ceiling=%d' % wmceil, 'ceiling=%d' % (wmceil - size_of('fn w5() {}'))))))),
            ('mention.new', 'MIXED wm.rs swaps its vplay mention for dock at an equal count',
             dict(F=mod(**{'@video/wm.rs': wm.replace('crate::video::vplay::f();', 'crate::video::dock::f();')}))),
            ('ledger.reused', 'two growth rows cite one ledger id',
             dict(F=mod(**{'@video/wm.rs': wm2, '@drv.rs': dv + pad(9000)}),
                  reg=drvreg(size_of(dv + pad(9000)), 'SR61') + raise_wm)),
            ('ledger.reused', 'a repair row whose ledger id a raise row cites',
             dict(F=mod(**{'@video/wm.rs': wm + 'fn w10() { crate::video::vplay::f(); }\n'}),
                  reg=FIX_REG + 'raise video/wm.rs ceiling=%d ledger=SR61 -- a fix\n' % (wmceil + 2000)
                      + 'repair video/wm.rs mentions=+1 tokens=+1 ledger=SR61 -- the window table repair\n')),
            ('repair.unused', 'a repair allowance stockpiled past the registered counts (case G4)',
             dict(F=mod(**{'@video/wm.rs': wm + 'fn w10() {' + ' crate::video::vplay::f();' * 10 + ' }\n'}),
                  reg=rg(wmfile, wmfile.replace('mentions=1 tokens=1', 'mentions=11 tokens=11'))
                      + 'repair video/wm.rs mentions=+999 tokens=+999 ledger=SR65 -- stockpile\n')),
            ('ledger.reused', 'a changed growth row cites the ledger id a merge-base row cites (case G1)',
             dict(F=mod(**{'@drv.rs': dv + pad(9500)}), reg=drvreg(size_of(dv + pad(9500)), 'SR60'),
                  mbase=('a test base', drvreg(size_of(dv + pad(9000)), 'SR60')))),
            ('token.grew', 'a same-file $m:tt macro passes vplay into a path (case L1)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'macro_rules! v { ($m:tt) => { crate::video::$m::f() } } fn main() { v!(vplay);')}))),
            ('token.grew', 'a macro_export $m:tt macro in drv.rs, invoked from main.rs with vplay (case L2)',
             dict(F=mod(**{'@drv.rs': dv + '#[macro_export] macro_rules! kcall { ($m:tt) => { $crate::video::$m::f() } }\n',
                           '@main.rs': mn.replace('fn main() {', 'fn main() { kcall!(vplay);')}))),
            ('token.grew', 'a macro_export $m:ident macro in drv.rs, invoked from main.rs with vplay (case L3)',
             dict(F=mod(**{'@drv.rs': dv + '#[macro_export] macro_rules! kcall { ($m:ident) => { $crate::video::$m::f() } }\n',
                           '@main.rs': mn.replace('fn main() {', 'fn main() { kcall!(vplay);')}))),
            ('wide', 'KERNEL drv.rs re-exports prefs_core as pc; main.rs calls crate::drv::pc (case R2)',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub use prefs_core as pc; pub fn d() {'),
                           '@main.rs': mn.replace('fn main() {', 'fn main() { crate::drv::pc::set_theme(1);')}))),
            ('wide', 'KERNEL drv.rs re-exports prefs_core::*; main.rs calls crate::drv::set_theme (case R3)',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub use prefs_core::*; pub fn d() {'),
                           '@main.rs': mn.replace('fn main() {', 'fn main() { crate::drv::set_theme(1);')}))),
            ('wide', 'KERNEL drv.rs re-exports four prefs_core items in a brace (case R8)',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub use prefs_core::{get, set_theme, wallpaper, account_store}; pub fn d() {'),
                           '@main.rs': mn.replace('fn main() {', 'fn main() { crate::drv::set_theme(1); crate::drv::wallpaper();')}))),
            ('wide', 'extern crate prefs_core as pc in a KERNEL file',
             dict(F=mod(**{'@main.rs': 'extern crate prefs_core as pc;\n' + mn}))),
            ('pathmod', 'a new #[cfg_attr(.., path)] module compiling video/vplay.rs (case L8)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', '#[cfg_attr(all(), path = "video/vplay.rs")] mod pl; fn main() {')}))),
            ('pathmod', 'cfg_attr path swapped onto the existing mod drv (case L8b)',
             dict(F=mod(**{'@main.rs': mn.replace('mod drv;', '#[cfg_attr(all(), path = "video/vplay.rs")]\nmod drv;')}))),
            ('pathmod', 'a plain #[path] onto the existing mod drv (case L8c)',
             dict(F=mod(**{'@main.rs': mn.replace('mod drv;', '#[path = "video/vplay.rs"]\nmod drv;')}))),
            ('pathmod', '#[path] mod pl with mods= raised on a ledger row (case L12b)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', '#[path = "video/vplay.rs"] mod pl; fn main() { crate::pl::f();')}))),
            ('repair.kernel', 'a repair row on a KERNEL file',
             dict(reg=FIX_REG + 'repair drv.rs mentions=+1 ledger=SR60 -- a driver repair\n')),
            ('repair.new', 'a repair row admitting a new app module (dock) in MIXED wm.rs',
             dict(F=mod(**{'@video/wm.rs': wm + 'fn w10() { crate::video::dock::f(); }\n'}),
                  reg=FIX_REG + 'repair video/wm.rs mentions=+1 tokens=+1 ledger=SR65 -- the window table repair\n')),
            ('repair.ledger', 'a repair row with no ledger row',
             dict(F=mod(**{'@video/wm.rs': wm + 'fn w10() { crate::video::vplay::f(); }\n'}),
                  reg=FIX_REG + 'repair video/wm.rs mentions=+1 tokens=+1 ledger=SR99 -- the window table repair\n')),
            ('kfile.trip', 'headroom re-arm: size= raised on a ledger row, then +1 byte (case C4)',
             dict(F=mod(**{'@drv.rs': dv + pad(drvhr + 101)}), reg=drvreg(size_of(dv + pad(drvhr + 100)), 'SR60'))),
            ('kfile.mods', 'inline mod in a KERNEL file (case N)', dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'pub mod nle { pub fn cut() {} pub fn ripple() {} } fn main() {')}))),
            ('mention.grew', 'APP-DEBT crate used from a KERNEL file', dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'fn main() { let _ = timeline_core::Timeline;')}))),
            ('mention.grew', 'an alias of an APP-DEBT crate in a KERNEL file', dict(F=mod(**{'@main.rs': mn + 'use timeline_core as tl;\n'}))),
            ('mention.grew', 'an APP-DEBT module re-export called from a KERNEL file (case D)',
             dict(F=mod(**{'@video/vplay.rs': vp.replace('use timeline_core::Timeline;\n', 'pub use timeline_core as tl;\n'),
                           '@main.rs': mn.replace('fn main() {', 'fn main() { crate::video::vplay::tl::Timeline::new().play();')}))),
            ('mention.grew', 'crossing count +1', dict(F=mod(**{'@drv.rs': dv.replace('get("a");', 'get("a"); prefs_core::b();')}))),
            ('mention.shrank', 'crossing removed, mentions= not lowered', dict(F=mod(**{'@drv.rs': dv.replace('let _ = prefs_core::get("a");', '')}))),
            ('mention.reg', 'mentions= raised above the seed', dict(reg=re.sub(r'(file drv.rs KERNEL size=\d+ mods=\d+ mentions=)(\d+)', lambda m: m.group(1) + '9', FIX_REG))),
            ('appfile.grew', 'APP-DEBT file +1 line', dict(F=mod(**{'@video/vplay.rs': vp + 'fn g() {}\n'}))),
            ('appfile.grew', 'STRIA fold onto an existing line (case A)', dict(F=mod(**{'@video/vplay.rs': vp.replace('fn f() {}\n', 'fn f() {} pub fn ripple_edit(t: &mut Timeline) { t.split(3); }\n', 1)}))),
            ('appfile.grew', 'pure DESKTOP file grown with no raise row', dict(F=mod(**{'@video/dock.rs': F0[K + 'video/dock.rs'] + 'fn g() {}\n'}))),
            ('appfile.shrank', 'APP-DEBT file shrank, ceiling not lowered', dict(F=mod(**{'@video/vplay.rs': vp[:-11]}))),
            ('appfile.ceiling', 'APP-DEBT ceiling raised above the seed', dict(reg=rg('file video/wm.rs APP-DEBT ceiling=%d' % wmceil, 'file video/wm.rs APP-DEBT ceiling=%d' % (wmceil + 1)))),
            ('appfile.owner', 'APP-DEBT file owner with no queue row', dict(reg=rg('ceiling=%d owner=DESKTOP queue=KWOUT-DESKTOP' % wmceil, 'ceiling=%d owner=ZZOWN queue=KWOUT-ZZOWN' % wmceil))),
            ('ruling', 'APP-DEBT row with no ruling', dict(reg=rg(PD, PD.replace(' ruled:R142', '')))),
            ('ruling', 'APP-DEBT row with an unresolved ruling', dict(reg=rg(PD, PD.replace('R142', 'R999')))),
            ('ruling', 'APP-DEBT row with a retracted ruling', dict(reg=rg(PD, PD.replace('R142', 'R150')))),
            ('ruling', 'new APP-DEBT file citing an unrelated live ruling (case G)', dict(F=mod(**{'@zzapp.rs': 'fn a() {}\n'}), reg=FIX_REG + newapp % 'R130')),
            ('ruling', 'paid debt re-spent by a new file with an unrelated ruling (case G2)',
             dict(F=mod(**{'@zzapp.rs': 'fn a() {}\n', '@video/wm.rs': ''.join('fn w%d() {}\n' % i for i in range(5))}),
                  reg=rg('file video/wm.rs APP-DEBT ceiling=%d' % wmceil, 'file video/wm.rs APP-DEBT ceiling=%d' % (wmceil - 7)) + newapp % 'R130')),
            ('ruling', 'non-seed APP-DEBT file citing R142', dict(F=mod(**{'@zzapp.rs': 'fn a() {}\n'}), reg=FIX_REG + newapp % 'R142')),
            ('ruling', 'seeded APP-DEBT file reclassified KERNEL without a ruling',
             dict(reg=rg(wmfile, 'file video/wm.rs KERNEL size=%d mods=0 mentions=0 tokens=0 -- reclassified' % wmceil))),
            ('file.stale', 'stale file row', dict(reg=FIX_REG + 'file zzgone.rs KERNEL size=1 mods=0 mentions=0 tokens=0 -- gone\n')),
            ('raise.hard', 'raise row on a STRIA file', dict(reg=FIX_REG + 'raise video/vplay.rs ceiling=999 ledger=SR7 -- a fix\n')),
            ('raise.target', 'raise row that adds a file', dict(reg=FIX_REG + 'raise zzraise.rs ceiling=9 ledger=SR7 -- x\n')),
            ('raise.target', 'raise row on a Stria crate', dict(reg=FIX_REG + 'raise crate:timeline_core ceiling=99999 ledger=SR8 -- x\n')),
            ('raise.ledger', 'raise row with an unresolved ledger id', dict(F=mod(**{'@video/wm.rs': wm2}), reg=FIX_REG + raise_wm.replace('SR61', 'SR99'))),
            ('ledger.subject', 'raise row whose ledger row does not name the file', dict(F=mod(**{'@video/wm.rs': wm2}), reg=FIX_REG + raise_wm.replace('SR61', 'SR60'))),
            ('ledger.frozen', 'raise row citing a ledger id of the seed era (SR7 names video/wm.rs)', dict(F=mod(**{'@video/wm.rs': wm2}), reg=FIX_REG + raise_wm.replace('SR61', 'SR7'))),
            ('ledger.subject', 'KERNEL size= raised on a ledger row naming builder/src/drv.rs (a superstring, not drv.rs)',
             dict(F=mod(**{'@drv.rs': dv + pad(drvhr + 100)}), reg=drvreg(size_of(dv + pad(drvhr + 100)), 'SR63'))),
            ('mention.grew', 'MIXED sched.rs names a pure-app module, under a raise row (case V)',
             dict(F=mod(**{'@sched.rs': sch + 'pub fn tick_ui() { crate::video::vplay::f(); }\n'}),
                  reg=FIX_REG + raise_sch(sch + 'pub fn tick_ui() { crate::video::vplay::f(); }\n'))),
            ('mention.grew', 'MIXED wm.rs globs a Stria crate, under a raise row (case U)',
             dict(F=mod(**{'@video/wm.rs': wm + 'use timeline_core::*; pub fn e() { ripple_all(); }\n'}),
                  reg=FIX_REG + 'raise video/wm.rs ceiling=%d ledger=SR61 -- a fix\n' % size_of(wm + 'use timeline_core::*; pub fn e() { ripple_all(); }\n'))),
            ('item.unclassified', 'MIXED sched.rs names an unclassified item of MIXED wm.rs, under a raise row (case S3)',
             dict(F=mod(**{'@sched.rs': sch + 'pub fn sched_fix() { crate::video::wm::w2(); }\n'}),
                  reg=FIX_REG + raise_sch(sch + 'pub fn sched_fix() { crate::video::wm::w2(); }\n'))),
            ('item.unclassified', 'KERNEL drv.rs names an item of MIXED wm.rs that has no mitem row',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub fn d() { crate::video::wm::w0();')}))),
            ('item.app', 'KERNEL drv.rs calls an app item (wm::w1) not seeded for it',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub fn d() { crate::video::wm::w1();')}))),
            ('item.class', 'mitem row with a bad class', dict(reg=rg('mitem video/wm.rs::w1 app', 'mitem video/wm.rs::w1 apps'))),
            ('item.stale', 'mitem row nothing names', dict(reg=FIX_REG + 'mitem sched.rs::sched9 kernel -- gone\n')),
            ('ruling', 'seeded app item reclassified kernel without a ruling',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub fn d() { crate::video::wm::w1();')}),
                  reg=rg(regline('mitem video/wm.rs::w1 '), 'mitem video/wm.rs::w1 kernel -- a window table'))),
            ('wide', 'alias of a module holding app code (case T)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'use crate::video as vv; fn main() {')}))),
            ('wide', 'glob import of a module holding app code (case T2)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'use crate::video::*; fn main() {')}))),
            ('token.grew', 'a pure-app leaf passed as a macro argument (case T4)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'macro_rules! v { ($m:ident) => { crate::video::$m::f() } } fn main() { v!(vplay);')}))),
            ('token.shrank', 'a token removed from a MIXED file, tokens= not lowered',
             dict(F=mod(**{'@video/wm.rs': wm.replace('crate::video::vplay::f();', '')}),
                  reg=sums(rg(wmfile, wmfile.replace('ceiling=%d' % wmceil, 'ceiling=%d' % size_of(wm.replace('crate::video::vplay::f();', ''))))))),
            ('stria.mention', 'a non-Stria pure-app file names a Stria crate',
             dict(F=mod(**{'@video/dock.rs': F0[K + 'video/dock.rs'].replace('pub fn dock0() {}', 'pub fn dock0() { timeline_core::x(); }')}),
                  reg=FIX_REG + 'raise video/dock.rs ceiling=%d ledger=SR61 -- x\n' % size_of(F0[K + 'video/dock.rs'].replace('pub fn dock0() {}', 'pub fn dock0() { timeline_core::x(); }')))),
            ('raise.low', 'raise row not above the ceiling', dict(reg=FIX_REG + 'raise video/wm.rs ceiling=%d ledger=SR7 -- x\n' % wmceil)),
            ('group', 'group row not the sum', dict(reg=re.sub(r'group DESKTOP ceiling=\d+', 'group DESKTOP ceiling=1', FIX_REG))),
            ('total', 'total row not the sum', dict(reg=re.sub(r'total app-debt-size=\d+', 'total app-debt-size=1', FIX_REG))),
            ('strict', 'strict with debt present', dict(strict=True)),
            ('include.code', 'include! of code from outside', dict(F=mod(**{'@data.rs': F0[K + 'data.rs'] + 'include!("../../../libs/editor.rs");\n'}))),
            ('include.code', '#[path] to outside', dict(F=mod(**{'@main.rs': mn + '#[path = "../../../libs/tl.rs"] mod tl;\n'}))),
            ('include.code', '#[cfg_attr(.., path)] to outside', dict(F=mod(**{'@main.rs': mn + '#[cfg_attr(x, path = "../../../libs/tl2.rs")] mod tl2;\n'}))),
            ('include.codesize', 'seeded code include grown by a fold', dict(F=mod(**{'unaos/libs/sbc.rs': 'pub fn e() {} pub fn more() {}\n' + 'pub fn e() {}\n' * 3}))),
            ('include.data', 'new out-of-tree include_bytes!', dict(F=mod(**{'@data.rs': F0[K + 'data.rs'] + 'static C: &[u8] = include_bytes!("../../../res/clip.mp4");\n'}))),
            ('include.nonlit', 'non-literal include!', dict(F=mod(**{'@data.rs': F0[K + 'data.rs'] + 'include!(concat!(env!("X"), "/a.rs"));\n'}))),
            ('include.stale', 'stale include row', dict(reg=FIX_REG + 'include unaos/crates/kernel/src/data.rs :: "../../../res/gone.bin" -- gone\n')),
            ('symlink', 'a symlinked directory under kernel/src (case O)', dict(post=symlinked)),
            ('manifest', '[patch] table in the workspace', dict(F=mod(**{'unaos/Cargo.toml': F0['unaos/Cargo.toml'] + '[patch.crates-io]\nspin = { path = "x" }\n'}))),
            ('manifest', 'kernel build.rs', dict(F=mod(**{'unaos/crates/kernel/build.rs': 'fn main() {}\n'}))),
            ('config', 'rustc-wrapper in the kernel cargo config', dict(F=mod(**{'unaos/crates/kernel/.cargo/config.toml': F0['unaos/crates/kernel/.cargo/config.toml'] + 'rustc-wrapper = "/x/w"\n'}))),
            ('config', 'a new unaos/crates/.cargo/config.toml (case F)', dict(F=mod(**{'unaos/crates/.cargo/config.toml': '[build]\nrustflags=["-C","link-arg=/x/editor.o"]\n'}))),
            ('config', 'a new kernel/.cargo/config (case F)', dict(F=mod(**{'unaos/crates/kernel/.cargo/config': '[build]\nrustflags=["-C","link-arg=/x/e.o"]\n'}))),
            ('targetspec', 'post-link-objects in a target spec', dict(F=mod(**{'unaos/x86_64-unaos.json': '{"llvm-target": "x86_64-unknown-none", "linker": "rust-lld", "post-link-objects": {"gnu-lld": ["/x/e.o"]}}\n'}))),
            ('buildsites', 'a new kernel build site', dict(F=mod(**{'unaos/arroyo': ar + 'k2() {\n    cargo build --manifest-path "$WORKSPACE_DIR/crates/kernel/Cargo.toml"\n}\n'}))),
            ('flag.hard', 'a link-arg on a kernel build line', dict(F=mod(**{'unaos/arroyo': ar.replace('RUSTFLAGS="$KERNEL_FP_RUSTFLAGS" cargo', 'RUSTFLAGS="-C link-arg=/x/editor.o" cargo')}))),
            ('flag.hard', '--extern on a kernel build line', dict(F=mod(**{'unaos/arroyo': ar.replace('$NIGHTLY_FLAGS\n    cd', '$NIGHTLY_FLAGS --extern tl=/x/libtl.rlib\n    cd')}))),
            ('flag.hard', 'cargo rustc -- -C link-arg (case H)', dict(F=mod(**{'unaos/arroyo': ar.replace('cargo build --release', 'cargo rustc --release -- -C link-arg=/x/editor.o')}))),
            ('flag.hard', 'a non-literal builder argument', dict(F=mod(**{'unaos/builder/src/main.rs': F0['unaos/builder/src/main.rs'].replace('k.arg("--features")', 'k.arg(extra).arg("--features")')}))),
            ('flag.new', 'a new word on a kernel build line', dict(F=mod(**{'unaos/arroyo': ar.replace('cargo build --release', 'cargo build --release --locked')}))),
            ('flag.stale', 'stale buildflag row', dict(reg=FIX_REG + 'buildflag :: --zzgone -- gone\n')),
            ('flag.var', 'a new $VAR on a kernel build line (case I)', dict(F=mod(**{'unaos/arroyo': 'EXTRA="--config build.rustflags=[\'-Clink-arg=/x/e.o\']"\n' + ar.replace('$NIGHTLY_FLAGS\n    cd', '$NIGHTLY_FLAGS $EXTRA\n    cd')}))),
            ('buildvar', 'NIGHTLY_FLAGS changed', dict(F=mod(**{'unaos/arroyo': ar.replace('"-Z json-target-spec"', '"-Z json-target-spec -Z x"')}))),
            ('buildenv', 'top-level export RUSTFLAGS', dict(F=mod(**{'unaos/arroyo': ar + 'export RUSTFLAGS="-C link-arg=/x/editor.o"\n'}))),
            ('buildenv', 'export CARGO_TARGET_..._LINKER', dict(F=mod(**{'unaos/scripts/x.sh': '#!/bin/sh\nexport CARGO_TARGET_AARCH64_UNAOS_LINKER=/x/wrap.sh\n'}))),
            ('buildenv.stale', 'stale buildenv row', dict(reg=FIX_REG + 'buildenv unaos/arroyo :: export RUSTC_ZZ=1 -- gone\n')),
        ]
        rows, ok = [], True
        controls = [
            ('a WITNESS file that names the window table and the player, its mod line under the witness', dict(F=mod(**witf), reg=FIX_REG + witrow),
             lambda o: 'REVIEW WITNESS sched/zzwit.rs' in o),
            ('unmutated fixture', dict(), lambda o: 'DEBT: 2 APP-DEBT dependencies' in o and 'red=0' in o),
            ('DESKTOP growth under a raise row naming SR61, whose ledger row names video/wm.rs',
             dict(F=mod(**{'@video/wm.rs': wm2}), reg=FIX_REG + raise_wm), lambda o: 'DEBT GREW — %d raised' % (wm2size - wmceil) in o),
            ('KERNEL file re-registered on ledger=SR60, whose row names drv.rs (printed for the merge reviewer)',
             dict(F=mod(**{'@drv.rs': dv + pad(9000)}), reg=drvreg(size_of(dv + pad(9000)), 'SR60')),
             lambda o: 'REVIEW KERNEL drv.rs size=%d' % size_of(dv + pad(9000)) in o),
            ('KERNEL file shrank and size= lowered with no row', dict(F=mod(**{'@drv.rs': dvless}),
             reg=rg(drvrow, re.sub(r'size=\d+', 'size=%d' % size_of(dvless), drvrow))), None),
            ('local bindings and format arguments named like app modules in KERNEL drv.rs (dock, vplay)',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub fn d() { let dock = 3u32; let vplay = dock + 1; '
                                                 'let _ = format_args!("{}", vplay);')})), None),
            ('a new KERNEL dependency the seat classified (seat:SR70)',
             dict(extra=add_dep('zzpad', CRATES_IO), reg=FIX_REG + zzdep % 'seat:SR70'), lambda o: 'REVIEW seat class KERNEL for zzpad' in o),
            ('MIXED sched.rs grows within headroom(seed) with no row', dict(F=mod(**{'@sched.rs': schfix})), None),
            ('a repair row: MIXED wm.rs names vplay once more (a name it named at the seed) on fresh SR65, counts written',
             dict(F=mod(**{'@video/wm.rs': wm + 'fn w10() { crate::video::vplay::f(); }\n'}),
                  reg=rg(wmfile, wmfile.replace('mentions=1 tokens=1', 'mentions=2 tokens=2'))
                      + 'repair video/wm.rs mentions=+1 tokens=+1 ledger=SR65 -- the window table repair\n'),
             lambda o: 'REVIEW repair video/wm.rs' in o),
            ('MERGE REVIEW against a base registry that already holds the raise row prints nothing',
             dict(F=mod(**{'@video/wm.rs': wm2}), reg=FIX_REG + raise_wm, mbase=('a test base', FIX_REG + raise_wm)),
             lambda o: 'MERGE REVIEW — 0 growth' in o),
            ('a path of the language, core::vplay::T, in main.rs (LANGPATH)',
             dict(F=mod(**{'@main.rs': mn.replace('fn main() {', 'impl core::vplay::T for U {} impl ::core::vplay::T for V {} fn main() {')})), None),
            ('KERNEL file names a kernel item of a MIXED file (sched.rs::sched1)',
             dict(F=mod(**{'@drv.rs': dv.replace('pub fn d() {', 'pub fn d() { crate::sched::sched1();')})), None),
            ('MIXED sched.rs fence fix under a raise naming sched.rs (case S2)',
             dict(F=mod(**{'@sched.rs': schfix}), reg=FIX_REG + raise_sch(schfix)), lambda o: 'REVIEW raise sched.rs' in o),
            ('Stria crate grown for ring-3 Stria (+20000 lines; the kernel names the same items)',
             dict(F=mod(**{'unaos/libs/timeline_core/src/lib.rs': 'pub fn x() {}\n' * 20000})), None),
            ('new APP-DEBT file citing R143, whose row names zzruled.rs (group and total lowered elsewhere)',
             dict(F=mod(**{'@zzruled.rs': 'fn a() {}\n', '@video/wm.rs': wm.replace('fn w5() {}\n', '')}),
                  reg=sums(rg('file video/wm.rs APP-DEBT ceiling=%d' % wmceil, 'file video/wm.rs APP-DEBT ceiling=%d' % (wmceil - size_of('fn w5() {}'))) + 'file zzruled.rs APP-DEBT ceiling=%d owner=DESKTOP queue=KWOUT-DESKTOP ruled:R143 -- ruled debt\n' % size_of('fn a() {}'))),
             None),
        ]
        for name, kw, extra_ok in controls:
            F = kw.pop('F', None) or fixture()
            v, out, tags = run(F, **kw)
            good = v == 'GREEN' and (extra_ok is None or extra_ok(out))
            rows.append('control %s -> %s%s' % (name, v, '' if good else ' (EXPECTED GREEN)\n' + out))
            ok &= good
        planted = set()
        for tag, name, kw in cases:
            F = kw.pop('F', None) or fixture()
            want, ret = kw.pop('want', ''), kw.pop('retired', ())
            RETIRED.update(ret)
            try:
                v, out, tags = run(F, **kw)
            finally:
                RETIRED.difference_update(ret)
            hit = v == 'RED' and any(l.startswith('RED [%s]' % tag) and want in l for l in out.split('\n'))
            ok &= hit
            if hit:
                planted.add(tag)
            line = next((l for l in out.split('\n') if l.startswith('RED [%s]' % tag)), out.split('\n')[0])
            rows.append('%-62s -> %s %s' % (name, 'CAUGHT' if hit else 'MISSED', line[:170]))
        missing = sorted(set(TAGS) - planted)
        if missing:
            ok = False
            rows.append('tags with no plant that caught: %s (EXPECTED none)' % ', '.join(missing))
        return ok, rows, len(cases)
    finally:
        RETIRED.clear()
        RETIRED.update(retired)
        shutil.rmtree(base, ignore_errors=True)


def main(argv):
    repo = os.path.abspath(argv[1]) if len(argv) > 1 and argv[1] != '--selftest' else \
        os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    scratch = os.path.join(repo, 'unaos/target/kernelwall-selftest')
    os.makedirs(scratch, exist_ok=True)
    try:
        ok, rows, n = selftest(scratch)
    except Exception as e:  # a broken self-test is no verdict, never a pass
        import traceback
        traceback.print_exc()
        print('KERNELWALL selftest: NO VERDICT — the self-test raised %s: %s' % (type(e).__name__, e))
        return 2
    for r in rows:
        print('  selftest ' + r)
    print('KERNELWALL selftest: plants=%d caught=%d tags=%d -> %s' % (
        n, sum(1 for r in rows if '-> CAUGHT' in r), len(TAGS), 'PASS' if ok else 'FAIL'))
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
