SELFCUT designs (two cuts). Read at 09a363474.

ALIGN: (a) unafs = Matrix (Files), audio_core = Stria (A/V); both are shared-core seams, neither gains a capability.
(b) BP-shape-2 / R104: the code stays in the one no_std core both faces link. Cut 2 adds one no_std core under unaos/libs/sys;
callers: kernel + host + ring 3, through audio_core and unafs. Nothing lands outside a core.
(c) kept: BP-storage-6, -7 (one UnaFS implementation, format untouched), BP-handlers-4. MATH-ONE (SR362: one f64 math, no private copies) kept,
which is why cut 2 is ONE crate and not a module in audio_core. (d) LAWS 3 (dependencies: built in UnaOS whenever possible), 5.

CUT 1. thiserror out of unafs
Paths (cargo tree -i, all features): kernel x86_64 and aarch64 only through unafs (geode_core -> unafs too). x86 image line: yes; aarch64: always.
In unaos/Cargo.lock nothing else asks for it. In the root lock it STAYS: wgpu-core, wgpu-hal, naga, naga-types, gpu-allocator (2.0), ndk (1.0),
handlers/aether. Host crates only, the kernel never compiles them: I stop there.
Sites: 5 enums, 48 variants, 8 #[from] (btree 10/1, fs 23/4, inode 3/1, storage 5/0, superblock 7/2).
Replaced by: a new src/errors.rs: Display, core::error::Error (source() for the 8), From. Same trait on std and no_std (std re-exports core's).
Why one file: fs.rs (4,674) and btree.rs (1,598) are over the file cap. The enums stay where they are; each #[error] line
becomes a doc line, so nothing in those files moves and the sheets' anchors hold.
Judged: tests/error_messages.rs written and committed FIRST, against the derive: every variant's to_string (a match with no wildcard, so a new
variant does not compile without a row), width/precision formatting ({:>40}: the derive's write_str arms ignore padding, kept),
every From, every source() chain to its end, None where there is none (KeySlot, Query). Green on the derive, green unchanged after the cut.
Then the lock commit: leaves unaos/Cargo.lock: thiserror, thiserror-impl only (syn, quote, proc-macro2, unicode-ident stay for uefi-macros,
the bootloader's). Root lock: only unafs's dependency line changes.

CUT 2. libm out of audio_core
Who brings libm into the kernel: x86 no features: audio_core alone. aarch64: audio_core + unafs. x86 image line: audio_core, unafs (sqrtf x2,
floor, ceil), icc_core, timeline_core. Off the image line: rast, svg_core. So audio_core + unafs frees the two plain kernels; the IMAGE LINE
keeps libm until icc_core and timeline_core go too, and libm leaves unaos/Cargo.lock only when rast and svg_core go as well.
audio_core's use: one file, src/math.rs, 9 functions, all f64: sqrt sincos exp log log2 log10 exp2 pow atan.
core on this toolchain without std: core::{f32,f64}::math under #![feature(core_float_math)] (issue 137578, unstable): floor ceil round
round_ties_even trunc fract mul_add powi sqrt abs_sub cbrt div_euclid rem_euclid. No sin, cos, exp, log, pow, atan. compiler_builtins carries
these but only as C symbols (unsafe extern, and on the host the name is glibc's: other bits). So core serves sqrt and rounding only, by
an unstable path its own doc says will move. I use none of it: one toolchain-stable source for all, no feature gate.
Replacement: a new crate unaos/libs/sys/math_core: no_std, forbid(unsafe_code), no dependency, no build script. It holds libm 0.2.16's own
algorithms (FreeBSD msun / musl, MIT; notices kept), the same operations in the same order, so equality is by construction and then measured.
audio_core/src/math.rs keeps every name and signature and calls it. unafs calls its sqrtf, floor, ceil.
Judged: math_core's dev-dependency is libm (host test only; a path dependency's dev-deps do not enter unaos/Cargo.lock). f32 functions: all 2^32
inputs, NaN bits included (release, #[ignore]d in the daily suite, run once here). f64: random bit patterns over the whole range, dense sweeps over
each range audio_core uses, every exact table argument it has (pow(i,4/3) 0..8207, the window and twiddle angles), special values and
branch edges +-3 ulp; counts stated. Then audio_core's suite and digests unedited. Any difference: I stop and tell you.
Lock: a path entry math_core (no version source, no checksum) appears in the locks that hold audio_core or unafs; libm leaves where nothing else asks.

ASKS
A. The new crate math_core instead of a module in audio_core (a module serves audio_core alone; unafs, icc_core, timeline_core would each need a copy: MATH-ONE).
B. Leave to move icc_core (13 sites) and timeline_core (28) onto it, the same bit-equal bar: without them the image line still runs libm's
   build script, which is the thing this work removes. Adds round, trunc, atan2, and f32 powf cbrtf exp2f roundf ceilf fabsf sinf.
C. Leave for rast (4 functions, 8 sites) and svg_core (one file; + acos, tan, hypot, cosf, floorf), so libm leaves unaos/Cargo.lock whole. Optional.
Without B I do A for audio_core + unafs and report the image line as still carrying libm.
