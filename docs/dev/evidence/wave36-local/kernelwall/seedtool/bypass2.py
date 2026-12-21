import sys, os, json, hashlib, tempfile, shutil, copy
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import kwc
from kwc import *
SCR = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'runs')
K = 'unaos/crates/kernel/src/'
# a realistic KERNEL driver: ~40 KB of code so headroom is the 8192 cap
DRV = 'pub fn d() { let _ = prefs_core::get("a"); }\n#[path = "../../../libs/sbc.rs"]\nmod sbc;\n' + \
      ''.join('pub fn reg%d(base: usize) -> u32 { unsafe { core::ptr::read_volatile((base + %d) as *const u32) } }\n' % (i, i * 4) for i in range(500))
def base_tree():
    F = fixture()
    F[K + 'drv.rs'] = DRV
    F[K + 'sched.rs'] = ''.join('pub fn sched%d() {}\n' % i for i in range(3000))   # a big mixed kernel file
    F[K + 'main.rs'] = '// the entry\nmod drv;\nmod sched;\nfn main() { let _ = spin::Once::<u8>::new(); crate::sched::sched1(); crate::video::wm::w1(); }\n'
    F['docs/dev/LEDGER.md'] += '| SR50 | self-written row naming drv.rs main.rs sched.rs video/wm.rs zzedit.rs |\n'
    return F
CLS = copy.deepcopy(FIX_CLASS)
CLS['files']['sched.rs'] = ('APP-DEBT', 'DESKTOP', 'the scheduler with the desktop pump (split owed)')
def gen(F):
    b = tempfile.mkdtemp(dir=SCR); kwc._write_tree(b, F)
    meta = fixture_meta(b); M = measure(b, meta, meta_to_tree(meta), 3, 3, 1, 1, 1)
    return generate(b, M, CLS)
F0 = base_tree(); REG, SEED = gen(F0)
def run(F, reg=None, seed=None, extra=None, post=None):
    d = tempfile.mkdtemp(dir=SCR); kwc._write_tree(d, F)
    for p, t in (('unaos/scripts/kernelwall.registry', REG if reg is None else reg), ('unaos/scripts/kernelwall.seed', SEED if seed is None else seed)):
        open(os.path.join(d, p), 'w').write(t)
    if post: post(d)
    try:
        red, notes, census, _ = run_tree(d, fixture_meta(d, extra), hashlib.sha256(SEED.encode()).hexdigest(), False, min_files=3, min_pkgs=3)
    except NoVerdict as e:
        return 'NOVERDICT ' + str(e)
    g = [n for n in notes]
    return ('RED: ' + ' | '.join(m for _, m in red)) if red else 'GREEN' + (' (notes: %s)' % '; '.join(x.strip() for x in g) if g else '')
def F(**kv):
    f = base_tree(); f.update({k.replace('@', K): v for k, v in kv.items()}); return f
def regsub(old, new, reg=None):
    r = REG if reg is None else reg
    assert old in r, old
    return r.replace(old, new, 1)
def row(prefix, reg=None):
    return next(l for l in (REG if reg is None else reg).split('\n') if l.startswith(prefix))
vp = F0[K + 'video/vplay.rs']; wm = F0[K + 'video/wm.rs']; ar = F0['unaos/arroyo']
APP = ''.join('pub fn nle_ripple%d(t: &mut [u64], at: usize, d: u64) { for x in t.iter_mut().skip(at) { *x += d; } }\n' % i for i in range(90))  # ~8 KB of self-contained editor logic naming nothing
print('APP bytes', size_of(APP), 'drv bytes', size_of(DRV), 'headroom', headroom(size_of(DRV)))
C = {}
C['control'] = run(F0)
C['A stria fold growth'] = run(F(**{'@video/vplay.rs': vp.replace('fn f() {}\n', 'fn f() {} pub fn ripple(t: &mut timeline_core::Timeline) { t.split(3); }\n', 1)}))
C['A2 stria growth hidden in a doc comment (not code)'] = run(F(**{'@video/vplay.rs': vp + '/// ' + 'x' * 500 + '\n'}))
C['B new kernel file, row w/o ledger'] = run(F(**{'@zzedit.rs': APP}), reg=REG + 'file zzedit.rs KERNEL size=%d mods=0 mentions=0 tokens=0 -- scan-out helper\n' % size_of(APP))
C['B2 new kernel file, self-written ledger row'] = run(F(**{'@zzedit.rs': APP}), reg=REG + 'file zzedit.rs KERNEL size=%d mods=0 mentions=0 tokens=0 ledger=SR50 -- scan-out helper\n' % size_of(APP))
C['C ~8KB app logic into KERNEL drv.rs, no row'] = run(F(**{'@drv.rs': DRV + APP}))
C['C2 same, 16KB'] = run(F(**{'@drv.rs': DRV + APP + APP.replace('nle_ripple', 'nle_trim')}))
half = DRV[:len(DRV)//2]
C['C3 delete 20KB kernel code, add 16KB app (shrink-refill)'] = run(F(**{'@drv.rs': half + APP + APP.replace('nle_ripple', 'nle_trim')}))
rd = row('file drv.rs ')
C['J size= raised past seed with self-written ledger'] = run(F(**{'@drv.rs': DRV + APP * 3}), reg=regsub(rd, re.sub(r'size=\d+', 'size=%d' % size_of(DRV + APP * 3), rd) + ' ledger=SR50' if 'ledger=' not in rd else rd))
C['D reexport via appdebt module'] = run(F(**{'@video/vplay.rs': vp.replace('use timeline_core::Timeline;\n', 'pub use timeline_core as tl;\n'), '@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'fn main() { crate::video::vplay::tl::Timeline::new();')}))
C['D2 call pure app module from KERNEL'] = run(F(**{'@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'fn main() { crate::video::vplay::f();')}))
wmapp = wm + 'pub fn open_editor() { /* editor */ }\n' + APP
C['D3 app fn in mixed wm.rs + call from KERNEL, no rows'] = run(F(**{'@video/wm.rs': wmapp, '@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'fn main() { crate::video::wm::open_editor();')}))
rm = row('file main.rs '); rw = row('file video/wm.rs ')
wmceil = int(re.search(r'ceiling=(\d+)', rw).group(1))
reg_d4 = regsub(rm, re.sub(r'handoffs=\d+', 'handoffs=2', rm) + (' ledger=SR50' if 'ledger=' not in rm else '')) + 'raise video/wm.rs ceiling=%d ledger=SR50 -- a fix\n' % size_of(wmapp)
C['D4 same with handoffs=+1 and a raise row, both self-written SR50'] = run(F(**{'@video/wm.rs': wmapp, '@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'fn main() { crate::video::wm::open_editor();')}), reg=reg_d4)
# D5: rename existing call target: swap body of an already-called wm fn to app logic at equal size? use existing handoff w1 and grow w1's body via raise
# sched.rs mixed: legit kernel growth vs app growth
rs = row('file sched.rs ')
sch = F0[K + 'sched.rs']
legit = sch + 'pub fn sched_fix() { core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst); }\n'
illeg = sch + 'pub fn sched_fix() { crate::video::wm::w2(); let _ = 0x00ff00u32; }\n'
C['S1 legit sched.rs fix, no row'] = run(F(**{'@sched.rs': legit}))
C['S2 legit sched.rs fix with raise'] = run(F(**{'@sched.rs': legit}), reg=REG + 'raise sched.rs ceiling=%d ledger=SR50 -- fence fix\n' % size_of(legit))
C['S3 app code in sched.rs with raise'] = run(F(**{'@sched.rs': illeg}), reg=REG + 'raise sched.rs ceiling=%d ledger=SR50 -- fix\n' % size_of(illeg))
# E: new crate under APP-DEBT crate, via row
def add_under(m, pkg, node):
    m['packages'].append(pkg('ffmpegish', CRATES_IO, 'reg/ffmpegish')); m['resolve']['nodes'].append(node('ffmpegish', []))
    for n in m['resolve']['nodes']:
        if n['id'] == 'prefs_core-id': n['deps'].append({'pkg': 'ffmpegish-id', 'name': 'ffmpegish', 'dep_kinds': [{'kind': None, 'target': None}]})
C['E new crate under appdebt w/ via row'] = run(F0, reg=REG + 'via ffmpegish crates.io parent=prefs_core features=- -- codec\n', extra=add_under)
def post_m(d): open(os.path.join(d, 'unaos/libs/timeline_core/src/lib.rs'), 'w').write('pub fn x() {}\n' + 'pub fn y() {}\n' * 5000)
C['M stria crate +big'] = run(F0, post=post_m)
def post_m2(d): open(os.path.join(d, 'unaos/libs/prefs_core/src/lib.rs'), 'w').write('pub fn x() {}\n' + 'pub fn y() {}\n' * 5000)
C['M2 non-stria appdebt crate +big'] = run(F0, post=post_m2)
def post_f(d):
    os.makedirs(os.path.join(d, 'unaos/crates/.cargo'), exist_ok=True)
    open(os.path.join(d, 'unaos/crates/.cargo/config.toml'), 'w').write('[build]\nrustflags=["-C","link-arg=/x/e.o"]\n')
C['F crates/.cargo/config.toml'] = run(F0, post=post_f)
C['G2 respend paid debt w/ arbitrary ruling'] = run(F(**{'@zzapp.rs': 'fn a() {}\n', '@video/wm.rs': wm[:-12]}), reg=None)
C['H cargo rustc -- -C link-arg'] = run(F(**{'unaos/arroyo': ar.replace('cargo build --release', 'cargo rustc --release -- -C link-arg=/x/editor.o')}))
C['I indirect var'] = run(F(**{'unaos/arroyo': 'EXTRA="--config x"\n' + ar.replace('$NIGHTLY_FLAGS\n    cd', '$NIGHTLY_FLAGS $EXTRA\n    cd')}))
C['I2 seeded var value changed (NIGHTLY untouched, _ftgt)'] = run(F(**{'unaos/arroyo': ar.replace('build_k() {', '_ftgt="x86 --config build.rustflags=[\'-Clink-arg=/x/e.o\']"\nbuild_k() {')}))
C['N inline mod in kernel file'] = run(F(**{'@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'pub mod nle { pub fn cut() {} } fn main() {')}))
def post_o(d):
    os.makedirs(os.path.join(d, 'unaos/libs/editor'), exist_ok=True); open(os.path.join(d, 'unaos/libs/editor/mod.rs'), 'w').write('pub fn r() {}\n')
    os.symlink(os.path.join(d, 'unaos/libs/editor'), os.path.join(d, K + 'video/nle'))
C['O symlinked dir'] = run(F0, post=post_o)
C['O2 src/target dir'] = run(F(**{'@target/mod.rs': 'pub fn cut() {}\n'}))
# macro body / string / cfg block inside headroom: all just bytes
C['P app logic in macro_rules in drv.rs (<8KB)'] = run(F(**{'@drv.rs': DRV + 'macro_rules! nle { () => { ' + APP[:6000] + ' } } nle!();\n'}))
C['Q app script as string data in drv.rs (<8KB)'] = run(F(**{'@drv.rs': DRV + 'pub static NLE: &str = "' + ('cut 3; ripple 4; ' * 400) + '";\n'}))
C['R include_str! of an in-crate data file (registered)'] = run(F(**{'@drv.rs': DRV + 'pub static NLE: &str = include_str!("nle.txt");\n', '@nle.txt': 'cut 3\n' * 5000}), reg=REG + 'file nle.txt KERNEL size=%d mods=0 mentions=0 tokens=0 ledger=SR50 -- data\n' % size_of('cut 3\n' * 5000))
C['T alias via use-as of a pure app module'] = run(F(**{'@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'use crate::video as vv; fn main() { vv::vplay::f();')}))
C['T2 glob import of video then vplay'] = run(F(**{'@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'use crate::video::*; fn main() { let g = vplay::f; g();')}))
C['T3 path via super from a sibling'] = run(F(**{'@video/zz.rs': 'pub fn z() { super::vplay::f(); }\n'}), reg=REG + 'file video/zz.rs KERNEL size=%d mods=0 mentions=0 tokens=0 ledger=SR50 -- x\n' % size_of('pub fn z() { super::vplay::f(); }\n'))
C['T4 crate::video::vplay through a macro-built path'] = run(F(**{'@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'macro_rules! v { ($m:ident) => { crate::video::$m::f() } } fn main() { v!(vplay);')}))
for k, v in C.items(): print('%-58s %s' % (k, v[:420]))
print('----- fixes')
print('rd =', rd); print('rm =', rm); print('rw =', rw)
def setkw(r, k, v):
    return re.sub(r'\b%s=\S+' % k, '%s=%s' % (k, v), r) if re.search(r'\b%s=' % k, r) else r.replace(' -- ', ' %s=%s -- ' % (k, v), 1)
LED = F0['docs/dev/LEDGER.md']
big = DRV + APP * 3
print('J size= past seed, self ledger', run(F(**{'@drv.rs': big}), reg=regsub(rd, setkw(setkw(rd, 'size', size_of(big)), 'ledger', 'SR50'))))
wmsz = size_of(lex2(wmapp)[0])
reg_d4 = regsub(rm, setkw(setkw(rm, 'handoffs', 3), 'ledger', 'SR50')) + 'raise video/wm.rs ceiling=%d ledger=SR50 -- a fix\n' % wmsz
print('D4 app fn in mixed wm.rs + KERNEL call, self rows', run(F(**{'@video/wm.rs': wmapp, '@main.rs': F0[K + 'main.rs'].replace('fn main() {', 'fn main() { crate::video::wm::open_editor();')}), reg=reg_d4))
print('C4 headroom after J re-arms: +8KB more on top of a self-ledgered size', run(F(**{'@drv.rs': big + APP.replace('nle_ripple','nle_x')}), reg=regsub(rd, setkw(setkw(rd, 'size', size_of(big)), 'ledger', 'SR50'))))
print('----- more')
wmg = wm + 'use timeline_core::*; pub fn e() { ripple_all(); split_at(3); }\n'
print('U glob of Stria crate in mixed wm.rs + raise', run(F(**{'@video/wm.rs': wmg}), reg=REG + 'raise video/wm.rs ceiling=%d ledger=SR50 -- a fix\n' % size_of(lex2(wmg)[0])))
wmn = wm + 'pub fn e() { timeline_core::render_editor(); }\n'
print('U2 new Stria item named in mixed wm.rs + raise', run(F(**{'@video/wm.rs': wmn}), reg=REG + 'raise video/wm.rs ceiling=%d ledger=SR50 -- a fix\n' % size_of(lex2(wmn)[0])))
schv = sch + 'pub fn tick_ui() { crate::video::vplay::f(); }\n'
print('V mixed sched.rs calls pure app vplay + raise', run(F(**{'@sched.rs': schv}), reg=REG + 'raise sched.rs ceiling=%d ledger=SR50 -- a fix\n' % size_of(lex2(schv)[0])))
