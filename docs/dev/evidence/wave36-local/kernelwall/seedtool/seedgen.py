# scratch: writes unaos/scripts/kernelwall.registry and kernelwall.seed from the gate's own measurement + classes.py.
import importlib.util, json, os, sys, hashlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from classes import OWNERS, DEPS, APP, KERNEL_FILE, KERNEL_RULES
repo = os.path.abspath(sys.argv[1])
spec = importlib.util.spec_from_file_location('kw', os.path.join(repo, 'unaos/scripts/kernelwall-check.py'))
kw = importlib.util.module_from_spec(spec); spec.loader.exec_module(kw)
M = kw.measure(repo)
cl = M['cl']
cites = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'cites.json')))['first']

VIA_WHY = {
    'bit_field': 'bit fields of the x86_64 crate', 'bitflags': 'flag sets of x86_64 and smoltcp',
    'byteorder': 'byte order of smoltcp', 'const_fn': 'a build-time helper of x86_64', 'hash32': "heapless's hasher",
    'heapless': "smoltcp's fixed-capacity collections", 'libm': "unafs's float maths", 'lock_api': "spin's lock traits",
    'managed': "smoltcp's buffers", 'proc-macro2': "thiserror's derive (build time)", 'quote': "thiserror's derive (build time)",
    'raw_core': "pixel_core's camera-raw decoder (APP-DEBT through pixel_core)", 'rustversion': 'a build-time helper of x86_64',
    'scopeguard': "lock_api's guard", 'spinning_top': "the heap allocator's lock", 'stable_deref_trait': "heapless's pointer trait",
    'svg_core': "pixel_core's SVG renderer (APP-DEBT through pixel_core)", 'syn': "thiserror's derive (build time)",
    'thiserror': "unafs's error derive", 'thiserror-impl': "unafs's error derive (build time)", 'unicode-ident': "syn's identifiers",
}
cls = {}
reg, seed = [], []
W = reg.append
W('# GATE-KERNELWALL registry (SR10264, R142). One row per kernel dependency, closure crate, kernel source file and build')
W('# input; the gate (unaos/scripts/kernelwall-check.py) reads ONLY this file, kernelwall.seed, RULINGS.md, QUEUE.md and the')
W('# ledgers. Seeded 2026-12-14 at base 99a98dab6. How to merge through it: docs/dev/evidence/wave36-local/kernelwall/README.md.')
W('# Row forms: dep / via / edge / file / cross / include / raise / group / total / buildsites / buildflag / buildvar /')
W('#            buildenv / cargoconfig / targetspec.  `-- ` starts the reason; ` :: ` starts a verbatim argument.')
W('')
W('# ── direct dependencies of unaos-kernel (all tables, both arches, every kernel knob) ──')
for k in sorted(cl['direct']):
    name, src = k
    c, owner, why = DEPS[name]
    e = cl['pkgs'][k]
    feats = ','.join(sorted(e['features'])) or '-'
    cite = cites.get(name.replace('-', '_'))
    cite = cite if cite else 'unaos/crates/kernel/Cargo.toml'
    extra = ''
    if c == 'KERNEL' and src.startswith('path:'):
        extra += ' lines=%d' % M['pathcrates'][k]['lines']
    if e['build']:
        extra += ' build=yes'
        if src.startswith('path:'):
            extra += ' buildrs=' + kw.sha256_file(os.path.join(e['dir'], 'build.rs'))
    if c == 'KERNEL':
        W('dep %s %s KERNEL%s cite=%s features=%s -- %s' % (name, src, extra, cite, feats, why))
    else:
        W('dep %s %s APP-DEBT owner=%s queue=KWOUT-%s ruled:R142%s cite=%s features=%s -- %s' % (
            name, src, owner, owner, extra, cite, feats, why))
        seed.append('appdep %s %s' % k)
    seed.append('direct %s %s' % k)
    cls[k] = c
# computed classes
kset = {k for k, c in cls.items() if c == 'KERNEL'}
st = list(kset)
while st:
    p = st.pop()
    for a, b in cl['edges']:
        if a == p and b not in kset and cls.get(b) != 'APP-DEBT':
            kset.add(b); st.append(b)
W('')
W('# ── the rest of the closure (class computed: KERNEL if a KERNEL crate depends on it, else APP-DEBT) ──')
for k in sorted(set(cl['pkgs']) - cl['direct']):
    e = cl['pkgs'][k]
    cls[k] = 'KERNEL' if k in kset else 'APP-DEBT'
    par = sorted(a[0] for a, b in cl['edges'] if b == k)[0]
    extra = ''
    if cls[k] == 'KERNEL' and k[1].startswith('path:'):
        extra += ' lines=%d' % M['pathcrates'][k]['lines']
    if e['build']:
        extra += ' build=yes'
    W('via %s %s parent=%s%s features=%s -- %s (%s)' % (k[0], k[1], par, extra, ','.join(sorted(e['features'])) or '-',
                                                       VIA_WHY[k[0]], cls[k]))
for k, e in sorted(cl['pkgs'].items()):
    if cls[k] == 'APP-DEBT':
        seed.append('pkgfeat %s %s %s' % (k[0], k[1], ','.join(sorted(e['features'])) or '-'))
bad = [(a, b) for a, b in cl['edges'] if cls[a] == 'KERNEL' and cls[b] == 'APP-DEBT']
assert not bad, bad
# files
def kreason(f):
    if f in KERNEL_FILE:
        return KERNEL_FILE[f]
    for pre, why in KERNEL_RULES:
        if f.startswith(pre):
            return why
W('')
W('# ── kernel source files: KERNEL (lines= is the registration; RED past lines + max(200, min(lines/4, 300))) ──')
groups, applines = {}, {}
for f, ent in sorted(M['files'].items()):
    if f not in APP:
        W('file %s KERNEL lines=%d -- %s' % (f, ent['lines'], kreason(f)))
W('')
W('# ── kernel source files: APP-DEBT (ceiling= only goes down; STRIA is hard; others grow only by a raise row) ──')
for f, ent in sorted(M['files'].items(), key=lambda t: (APP.get(t[0], ('',))[0], t[0])):
    if f in APP:
        o, why = APP[f]
        W('file %s APP-DEBT ceiling=%d owner=%s queue=KWOUT-%s ruled:R142 -- %s' % (f, ent['lines'], o, o, why))
        seed.append('appfile %s %d %s' % (f, ent['lines'], o))
        groups[o] = groups.get(o, 0) + ent['lines']
W('')
W('# ── owner groups (sum of their files\' ceilings) and the total ──')
for o in sorted(groups):
    W('group %s ceiling=%d' % (o, groups[o]))
    seed.append('group %s %d' % (o, groups[o]))
W('total app-debt-lines=%d' % sum(groups.values()))
seed.append('total %d' % sum(groups.values()))
# crossings
appn = sorted({k[0].replace('-', '_') for k, c in cls.items() if c == 'APP-DEBT'})
W('')
W('# ── KERNEL files naming an APP-DEBT crate (count= only goes down) ──')
for f, ent in sorted(M['files'].items()):
    if f in APP or 'code' not in ent:
        continue
    for c, n in sorted(kw.symbol_counts(ent['code'], appn).items()):
        W('cross %s %s count=%d ruled:R142 -- seeded 2026-12-14; the use moves to ring 3 with its owner' % (f, c, n))
        seed.append('cross %s %s %d' % (f, c, n))
# includes
INC_WHY = {
    'user_blob.bin': 'the ring-3 test blob the aarch64 kernel carries (data, built by arroyo before the kernel)',
    'generic.unares': "the generic program icon bundle (data)", 'mt7925.pins': 'the MT7925 firmware pins (data)',
    'kepler.pins': 'the Kepler microcode pins (data)', 'b43.pins': 'the b43 firmware pins (data)',
    'arroyo': 'the build script read by a `tests` fixture (data)', 'k8-reach.registry': 'a gate registry read by a `tests` fixture (data)',
    'main.rs': "the builder's source read by a `tests` fixture (data)",
    'sbc.rs': 'CODE: the SBC audio encoder of libs/media/sbc_core compiled in by #[path] for A2DP (media encoding, APP-DEBT, owner COMSCAN; lines= only goes down)',
    'kelfsha.rs': "CODE: the bootloader's kernel-hash record (crates/bootloader) compiled in by #[path]: the boot path's own format (KERNEL; lines= only goes down)",
}
W('')
W('# ── includes reaching outside crates/kernel/src (data: a row each; code: only these two, seeded, no new row possible) ──')
codeinc = []
for f, ent in sorted(M['files'].items()):
    rel = os.path.join(kw.KSRC, f)
    base = os.path.dirname(os.path.join(repo, rel))
    root = os.path.normpath(os.path.join(repo, kw.KSRC))
    for mac, arg, lit in ent.get('inc', []):
        if lit is not None:
            p = os.path.normpath(os.path.join(base, lit))
            if p == root or p.startswith(root + os.sep):
                continue
            b = os.path.basename(lit)
            if mac in ('include', 'path'):
                W('include %s code=yes lines=%d :: %s -- %s' % (rel, kw.nlines(p), arg, INC_WHY[b]))
                seed.append('codeinc %s :: %s' % (rel, arg)); codeinc.append((rel, os.path.relpath(p, repo), kw.nlines(p)))
            else:
                W('include %s :: %s -- %s' % (rel, arg, INC_WHY[b]))
        else:
            W('include %s :: %s -- %s' % (rel, arg, INC_WHY['user_blob.bin']))
# build
W('')
W('# ── the kernel build lines: sites, their flag tokens, the two flag variables, the environment exported around them ──')
W('buildsites ' + ' '.join('%s=%d' % kv for kv in sorted(M['sites'].items())))
FLAG_WHY = {
    '--target "$_ftgt"': "the cfg-leg workers' target", '--target ../../aarch64-base.json': 'the aarch64 base spec',
    '--target ../../aarch64-unaos.json': 'the aarch64 spec', '--target ../../x86_64-unaos.json': 'the x86 spec',
    '-Z build-std-features=compiler-builtins-mem': 'the builder: memcpy and friends from compiler_builtins',
    '-Z build-std=core,compiler_builtins,alloc': 'the builder: core and alloc built for the spec',
    '-Z json-target-spec': 'the builder: a JSON target spec',
    'RUSTFLAGS="$KERNEL_FP_RUSTFLAGS"': 'frame pointers for the profiler (PROFILE2)',
    'RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/kernel/pi-baremetal.ld"': "the Pi 4 kernel8 linker script (the one link-arg allowed)",
    'RUSTFLAGS="-C panic=abort -C force-frame-pointers=yes"': "the builder's copy of KERNEL_FP_RUSTFLAGS",
}
for t in sorted(M['flags']):
    W('buildflag :: %s -- %s' % (t, FLAG_WHY[t]))
for v, vals in sorted(M['bvars'].items()):
    assert len(vals) == 1
    W('buildvar %s :: %s -- %s' % (v, list(vals)[0], 'the nightly flags every kernel cargo line carries' if v == 'NIGHTLY_FLAGS'
                                   else 'the frame-pointer flags of the kernel builds'))
ENV_WHY = {'RUSTUP_TOOLCHAIN': "the toolchain pin from rust-toolchain.toml (TOOLCHAINONE)",
           'CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER': "the darwin host's musl linker for the Linux-ABI ring-3 builds"}
for f, line in sorted(M['env']):
    n = [x for x in ENV_WHY if x in line][0]
    W('buildenv %s :: %s -- %s' % (f, line, ENV_WHY[n]))
CFG_WHY = {'unaos/crates/kernel/.cargo/config.toml': 'the kernel crate config: x86 target, build-std, panic=abort',
           'unaos/.cargo/config.toml': 'the workspace config (one empty line)',
           '.cargo/config.toml': 'the repo-root config (a bootimage runner for target_os none)'}
for c, h in sorted(M['configs'].items()):
    W('cargoconfig %s sha256=%s -- %s' % (c, h, CFG_WHY[c]))
for s, h in sorted(M['specs'].items()):
    W('targetspec %s sha256=%s -- its link keys (linker, flavor, pre/post link args and objects)' % (s, h))
assert not M['shape'], M['shape']
open(os.path.join(repo, 'unaos/scripts/kernelwall.registry'), 'w').write('\n'.join(reg) + '\n')
st = '# GATE-KERNELWALL seed: the debt inventory of 2026-12-14 at base 99a98dab6 (R142). Frozen: its sha256 is pinned in the gate.\n' + '\n'.join(seed) + '\n'
open(os.path.join(repo, 'unaos/scripts/kernelwall.seed'), 'w').write(st)
print('seed sha256', hashlib.sha256(st.encode()).hexdigest())
print('groups', json.dumps(groups))
print('codeinc', codeinc)
