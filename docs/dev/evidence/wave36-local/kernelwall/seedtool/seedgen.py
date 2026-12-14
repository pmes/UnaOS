# Round 5 seeding tool: writes unaos/scripts/kernelwall.registry and kernelwall.seed from the gate's own measurement
# (kernelwall-check.py measure + generate) and the seat's classification (classes.py, kreasons.py). Unit: bytes of code
# with comments and whitespace removed. Run at a tree whose kernel and libs equal base 99a98dab6.
#   python3 seedgen.py <repo root>
import hashlib, importlib.util, json, os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from classes import DEPS, APP, KREASON
repo = os.path.abspath(sys.argv[1])
spec = importlib.util.spec_from_file_location('kw', os.path.join(repo, 'unaos/scripts/kernelwall-check.py'))
kw = importlib.util.module_from_spec(spec); spec.loader.exec_module(kw)
M = kw.measure(repo)
assert not M['shape'], M['shape']
assert not M['links'] and not M['plinks'], (M['links'], M['plinks'])
files = {}
for f in M['files']:
    files[f] = ('APP-DEBT',) + APP[f] if f in APP else ('KERNEL', None, KREASON[f])
assert not set(APP) - set(M['files']), set(APP) - set(M['files'])
assert not set(KREASON) & set(APP), set(KREASON) & set(APP)
assert not set(KREASON) - set(M['files']), set(KREASON) - set(M['files'])
VIA_WHY = {
    'bit_field': 'bit fields of the x86_64 crate', 'bitflags': 'flag sets of x86_64 and smoltcp',
    'byteorder': 'byte order of smoltcp', 'const_fn': 'a build-time helper of x86_64', 'hash32': "heapless's hasher",
    'heapless': "smoltcp's fixed-capacity collections",
    'libm': 'float maths of unafs, the media cores and rast',
    'lock_api': "spin's lock traits", 'managed': "smoltcp's buffers", 'proc-macro2': "thiserror's derive (build time)",
    'quote': "thiserror's derive (build time)", 'raw_core': "pixel_core's camera-raw decoder (APP-DEBT through pixel_core)",
    'rustversion': 'a build-time helper of x86_64', 'scopeguard': "lock_api's guard",
    'spinning_top': "the heap allocator's lock", 'stable_deref_trait': "heapless's pointer trait",
    'svg_core': "pixel_core's SVG renderer (APP-DEBT through pixel_core)", 'syn': "thiserror's derive (build time)",
    'thiserror': "unafs's error derive", 'thiserror-impl': "unafs's error derive (build time)",
    'unicode-ident': "syn's identifiers",
}
INC_WHY = {
    'user_blob.bin': ('the ring-3 test blob the aarch64 kernel carries (data, built by arroyo before the kernel)', None, None),
    'generic.unares': ('the generic program icon bundle (data)', None, None),
    'mt7925.pins': ('the MT7925 firmware pins (data)', None, None),
    'kepler.pins': ('the Kepler microcode pins (data)', None, None), 'b43.pins': ('the b43 firmware pins (data)', None, None),
    'arroyo': ('the build script read by a `tests` fixture (data)', None, None),
    'k8-reach.registry': ('a gate registry read by a `tests` fixture (data)', None, None),
    'main.rs': ("the builder's source read by a `tests` fixture (data)", None, None),
    'sbc.rs': ('CODE: the SBC audio encoder of libs/media/sbc_core compiled in by #[path] for A2DP (media encoding; size= only goes down)', 'APP-DEBT', 'COMSCAN'),
    'kelfsha.rs': ("CODE: the bootloader's kernel-hash record compiled in by #[path] from install/abimage.rs, an INSTALLER file (size= only goes down)", 'APP-DEBT', 'INSTALLER'),
    '<nonliteral>': ('the ring-3 test blob the aarch64 kernel carries (data, built by arroyo before the kernel)', None, None),
}
CFG_WHY = {'unaos/crates/kernel/.cargo/config.toml': 'the kernel crate config: x86 target, build-std, panic=abort',
           'unaos/.cargo/config.toml': 'the workspace config (one empty line)',
           '.cargo/config.toml': 'the repo-root config (a bootimage runner for target_os none)'}
for c, h in M['configs'].items():
    assert (h == 'absent') != (c in CFG_WHY), (c, h)
ENV_WHY = {'RUSTUP_TOOLCHAIN': "the toolchain pin from rust-toolchain.toml (TOOLCHAINONE)",
           'CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER': "the darwin host's musl linker for the Linux-ABI ring-3 builds"}
VAR_WHY = {'NIGHTLY_FLAGS': 'the nightly flags every kernel cargo command carries',
           'KERNEL_FP_RUSTFLAGS': 'the frame-pointer flags of the kernel builds'}
FLAG_WHY = {
    'RUSTFLAGS="-C link-arg=-T${WORKSPACE_DIR}/crates/kernel/pi-baremetal.ld"': 'the Pi 4 kernel8 linker script (the one link-arg allowed)',
    'RUSTFLAGS="$KERNEL_FP_RUSTFLAGS"': 'frame pointers for the profiler (PROFILE2)',
    'RUSTFLAGS="-C panic=abort -C force-frame-pointers=yes"': "the builder's copy of KERNEL_FP_RUSTFLAGS",
}
cites = json.load(open(os.path.join(HERE, 'cites.json')))['first']
import subprocess, kitems
class Items(dict):
    def get(self, k, d=None):
        return kitems.classify(k)
# the ledger ids frozen at the seed: every ledger row at base 99a98dab6
LDIR = os.path.join(HERE, 'r6', 'ledger-99a98dab6')
os.makedirs(os.path.join(LDIR, 'docs/dev/OS'), exist_ok=True)
names = subprocess.run(['git', '-C', repo, 'ls-tree', '--name-only', '99a98dab6', 'docs/dev/OS/'], capture_output=True,
                       text=True, check=True).stdout.split()
for pth in ['docs/dev/LEDGER.md'] + [n for n in names if n.endswith('-ledger.md')]:
    open(os.path.join(LDIR, pth), 'w').write(subprocess.run(['git', '-C', repo, 'show', '99a98dab6:' + pth],
                                                            capture_output=True, text=True, check=True).stdout)
frozen = sorted(set(kw.ledger_rows(LDIR)) | {'SR10264'})   # and the gate's own row, written on this branch
assert len(frozen) > 1000, len(frozen)
print('ledger ids frozen at 99a98dab6', len(frozen))
C = {'deps': DEPS, 'files': files, 'via_why': VIA_WHY, 'inc_why': INC_WHY, 'flag_why': FLAG_WHY, 'env_why': ENV_WHY,
     'cfg_why': CFG_WHY, 'var_why': VAR_WHY, 'cites': cites, 'items': Items(), 'ledger_frozen': frozen}
reg, seed = kw.generate(repo, M, C)
head = ('# GATE-KERNELWALL registry (SR10264, R142). One row per kernel dependency, resolution crate, kernel source file and\n'
        '# build input; the gate (unaos/scripts/kernelwall-check.py) reads this file, kernelwall.seed, RULINGS.md, QUEUE.md\n'
        '# and the ledgers. Seeded 2026-12-14 at base 99a98dab6 in Round 5 units: sizes are BYTES of code with comments and\n'
        '# whitespace removed (Round 6 rows). How to merge through it: docs/dev/evidence/wave36-local/kernelwall/README.md.\n'
        '# Row forms: dep / via / edge / file / mitem / include / raise / group / total / buildsites / buildflag / buildvar /\n'
        '#            buildenv / cargoconfig / targetspec.  `-- ` starts the reason; ` :: ` starts a verbatim argument.\n\n')
st = ('# GATE-KERNELWALL seed: the debt inventory of 2026-12-14 at base 99a98dab6 (R142), in bytes of code. Frozen: its\n'
      '# sha256 is pinned in the gate as SEED_SHA256.\n' + seed)
open(os.path.join(repo, 'unaos/scripts/kernelwall.registry'), 'w').write(head + reg)
open(os.path.join(repo, 'unaos/scripts/kernelwall.seed'), 'w').write(st)
print('seed sha256', hashlib.sha256(st.encode()).hexdigest())
print('words', sorted(M['words']))
print('refs', sorted(M['refs']))
print('sites', M['sites'])
