FOR THE BENCH SEAT: SELFCUT. Branch exec-rmbp-selfcut, from
09a363474. thiserror and libm are out of the kernel's closure.

1. WHAT A KERNEL BUILD STILL RUNS ON THE HOST, read from
cargo's own unit graph:
- x86_64, no features: proc-macros const_fn, rustversion. Build
  scripts const_fn, rustversion, compiler_builtins.
- x86_64, image line: the same, and the build scripts of smoltcp
  0.14.0 and heapless 0.9.3.
- aarch64, no features: no proc-macro. Build script
  compiler_builtins alone.

2. TWO THINGS offline.md GOT WRONG, corrected there by a dated
note:
a. smoltcp and heapless are in every image.
builder/src/main.rs:1163 pushes `smolnet` unless UNAOS_NOSMOLNET
is set. offline.md read only the plain is_ok lines of the
builder, so it missed what is on by default. smoltcp's script
writes a file of constants from its features and the
environment. heapless's looks at the target and, on x86_64,
starts rustc a second time as a probe. Neither was touched. They
are yours to cut or keep (SR2198).
b. compiler_builtins has a build script of its own, from
rust-src. build-std runs it in every kernel build. No cut in our
tree removes it (SR2200). It prints settings by target. Its
manifest says links = "compiler-rt", so cargo's build-script
override may stand in for it. I did not try that.
So after you drop the x86_64 crate, a self-build still has to
link and run host programs: one for the plain kernel, three for
the image line.

3. WHAT LEFT EACH LOCK. No registry entry was added, and none
changed in version or checksum.
Commit 95538eb6e (thiserror):
- unaos/Cargo.lock: thiserror 2.0.21 and thiserror-impl 2.0.21
  removed. unafs no longer asks for thiserror.
- Cargo.lock: unafs's own dependency line "thiserror 2.0.21"
  removed. No package left: wgpu-core, wgpu-hal, naga,
  naga-types, gpu-allocator and aether ask for 2.0.21, ndk for
  1.0.69.
- syn, quote, proc-macro2 and unicode-ident stay in
  unaos/Cargo.lock for the bootloader's uefi-macros and
  ptr_meta_derive.
Commit de4d9ee5e (libm):
- unaos/crates/user-stria/Cargo.lock: libm 0.2.16 removed.
- unaos/Cargo.lock, unaos/crates/user-aether/Cargo.lock and
  Cargo.lock: no package removed.
- All four gain the path entry math_core: no source, no
  checksum.

4. LOCKS THAT STILL HOLD libm, AND WHY:
- unaos/Cargo.lock: rast and svg_core.
- user-aether's: gl_core and svg_core.
- Cargo.lock: the cad cores, euclase, gl_core, infer_core and
  others, and the tests that use libm as their oracle.
No normal or build edge reaches libm in the plain x86_64, the
image-line or the plain aarch64 kernel. With every feature on,
rast and svg_core reach it.

5. TO TAKE libm OUT OF unaos/Cargo.lock: two manifest lines, no
source line. Tried and put back: libm then leaves
unaos/Cargo.lock, both crates' tests pass.
unaos/crates/rast/Cargo.toml, line 14 (4 functions on 4 lines of
src/math.rs). Before:
libm = { version = "0.2", default-features = false }
After:
libm = { package = "math_core", path = "../../libs/sys/math_core" }
unaos/libs/media/svg_core/Cargo.toml, line 13 (10 functions on
10 lines of src/fmath.rs). Before, a comment follows it:
libm = { version = "0.2", default-features = false }
After:
libm = { package = "math_core", path = "../../sys/math_core" }
The locks change in the same step: Cargo.lock, unaos/Cargo.lock
and user-aether's. libm stays in user-aether's for gl_core.
svg_core's own bit test (fmath.rs, last test) then compares
math_core with itself; math_core's own test holds the comparison
with libm.

6. math_core: unaos/libs/sys/math_core, BP-shape-14. libm
0.2.16's routines, one file here for each file there, the same
operations in the same order. No unsafe, no dependency, no build
script. The MIT text and the FreeBSD and musl notices are in
LICENSE-libm.txt and in each file; CREDITS.md names them. It has
32 public functions. The root dev profile gives it opt-level 2,
which libm had as a registry crate.

7. THE BITS, against libm, NaN sign and payload included. All
equal, but for point 8:
- sqrtf sinf cosf expf exp2f log2f cbrtf floorf ceilf roundf
  fabsf, and powf at 1/2.4, 2.4 and 2.2: all 4,294,967,296
  inputs each.
- sqrt sin cos sincos tan exp exp2 log log2 log10 atan acos
  floor ceil trunc round fabs, pow(x, 4/3), pow(10, x):
  67,108,864 values each, 16,384 for every exponent of both
  signs.
- pow, atan2, hypot: 50,331,648 pairs each. powf: 134,217,728
  pairs.
- 345,680,082 values over the callers' ranges, found by reading
  each call site of the four crates; audio_core's window,
  twiddle and dequantiser arguments one by one.
- ON THE KERNEL'S OWN CODE: both libraries built for
  x86_64-unaos.json, soft float, libm's generic arm, linked into
  a host program and run: 264,000,000, none unequal. The digests
  equal the SSE2 build's on all 33 rows, a NaN counted as one
  value.
- aarch64-unaos was not run. It is IEEE hardware doing the same
  operations. No fused multiply-add is in the objects of either
  library. libm's own fsqrt arm is off there too, so both take
  the integer root.

8. THE ONE EXCEPTION: atan2 with two NaNs. It ends in x + y, and
the compiler picks which NaN stays. libm 0.2.16's own answer at
opt-level 0 differs from 1, 2 and 3. There either argument's NaN
is accepted. pow, powf and hypot were measured in the same eight
builds and give one answer, so they have no exception.
The one caller is timeline_core's vmix.rs:107. It passes a
pixel's offset from the middle of the frame, made of usize
values: always finite. audio_core, icc_core and unafs do not
call atan2.

9. THE AUDIO DIGESTS. audio_core's tests are unedited and green:
91 passed, 29 not run, 0 failed.
The 29 need fetched streams, staged TEST.* media or a knob; I
fetch nothing. Before the first container's disk was lost the
fetched vectors were on it, and the suite gave 96 passed, 24 not
run, 0 failed with them. That log is gone and the run overlapped
the /dev/null fault, so please run the suite where your vectors
are.
Beyond the suite: audio_core of 09a363474 on libm and the new
one, in one program, every sample compared by its bits: 123
streams, the fetched ones among them, our AAC encoder's bytes,
and the resampler, the stretch, the meters and the gain table.
1,031 cases, 197,869,652 values, none unequal: that run was
before the disk was lost, copied from its output. Repeated on
the committed code with the streams the tree holds: 627 cases,
82,955,736 values, none unequal. A changed constant in pow turns
it red.

10. audio_core IS YOUR FOLDER. The whole diff is src/math.rs and
Cargo.toml: nine calls, `libm::` to `math_core::`; two lines of
the head comment; the dependency line; and libm as a
dev-dependency for your own test mathone_equals_libm. No
signature changed.

11. unafs: every message is pinned as a literal in
tests/error_messages.rs, 48 variants, with the source() chains
and the 8 conversions. It was green on the derive first, and is
green unedited since. Nothing in the tree compares a Debug print
of these errors.

12. SUITES, at the last code commit, sealed:
math_core: passed=6 not_run=15 failed=0
unafs: passed=283 not_run=1 failed=0
icc_core: passed=25 not_run=1 failed=0
audio_core: passed=91 not_run=29 failed=0
export_core: passed=39 not_run=2 failed=0
demux_core: passed=155 not_run=21 failed=0
gneiss_pal: passed=118 not_run=0 failed=0
thumb_core: passed=71 not_run=12 failed=0
type_core: passed=9 not_run=0 failed=0
geode_core: passed=3 not_run=0 failed=0
usage_core: passed=129 not_run=0 failed=0
geode: passed=4 not_run=0 failed=0
pixel_core: passed=64 not_run=19 failed=0
pdf_core: passed=182 not_run=3 failed=0
facet: passed=43 not_run=0 failed=0
unafs-cli: passed=4 not_run=0 failed=0
una-installer: passed=54 not_run=0 failed=0
amber_bytes: passed=17 not_run=1 failed=0
holocron: passed=9 not_run=0 failed=0
sentinel: passed=0 not_run=0 failed=0
mica: passed=4 not_run=0 failed=0
matrix: passed=181 not_run=26 failed=0
vaire: passed=64 not_run=0 failed=0
vein: passed=36 not_run=0 failed=0
lumen: passed=0 not_run=0 failed=0
audio-check: passed=0 not_run=0 failed=0
timeline_core: passed=1907 not_run=1 failed=0
stria: passed=1888 not_run=24 failed=1
FAILED stria::striaentryusage_bare_word_refused_with_usage
aether: passed=3904 not_run=66 failed=0
unafs_bench: passed=0 not_run=0 failed=0
stria-view: passed=391 not_run=0 failed=0
nle: passed=65 not_run=1 failed=0
The stria failure is the font one known before this work. A
crate at 0 has no test. The not_run are fetched files, staged
media, fonts, ignored long runs and knobs; each says its reason
in its own line.

13. THE KERNEL CRATE: compiled once at this code for
x86_64-unaos.json with the 59 features of image-line.env read
through builder/src/main.rs, the ones on by default included;
offline, --locked, sealed: rc 0, 281 s at 2 jobs. The closure
without the kernel crate also builds for plain x86_64 and plain
aarch64. Everything else that depends on these crates: `cargo
check --workspace --tests` of the root, offline, --locked, rc 0.

14. NOT DONE: nothing was booted and nothing ran in QEMU.
docs/dev/DEPS.md is generated with the network and still says
unafs uses thiserror. The size and speed of math_core in the
kernel against libm were not measured.
