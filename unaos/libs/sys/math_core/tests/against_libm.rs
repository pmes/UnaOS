//! MATHCORE (SR2197): every function against the `libm` crate, bit for bit, a NaN's sign and payload included.
//!
//! The daily tests take every exponent, the branch edges, the special values and the ranges the callers use. The
//! `#[ignore]`d ones are the long proof: every f32 there is, and 64 million f64 a function. Run them with
//! `cargo test --release -p math_core -- --ignored --nocapture`.
//!
//! The ranges were found by reading each call site of audio_core, icc_core, timeline_core and unafs; `used_*` names them.

use core::f64::consts::PI;

type One = (&'static str, fn(f64) -> f64, fn(f64) -> f64);
type Two = (&'static str, fn(f64, f64) -> f64, fn(f64, f64) -> f64);
type Onef = (&'static str, fn(f32) -> f32, fn(f32) -> f32);

const F64: [One; 20] = [
    ("sqrt", math_core::sqrt, oracle_sqrt),
    ("sin", math_core::sin, libm::sin),
    ("cos", math_core::cos, libm::cos),
    ("sincos.0", |x| math_core::sincos(x).0, |x| libm::sincos(x).0),
    ("sincos.1", |x| math_core::sincos(x).1, |x| libm::sincos(x).1),
    ("tan", math_core::tan, libm::tan),
    ("exp", math_core::exp, libm::exp),
    ("exp2", math_core::exp2, libm::exp2),
    ("log", math_core::log, libm::log),
    ("log2", math_core::log2, libm::log2),
    ("log10", math_core::log10, libm::log10),
    ("atan", math_core::atan, libm::atan),
    ("acos", math_core::acos, libm::acos),
    ("floor", math_core::floor, libm::floor),
    ("ceil", math_core::ceil, libm::ceil),
    ("trunc", math_core::trunc, libm::trunc),
    ("round", math_core::round, libm::round),
    ("fabs", math_core::fabs, libm::fabs),
    ("pow(x,4/3)", |x| math_core::pow(x, 4.0 / 3.0), |x| libm::pow(x, 4.0 / 3.0)),
    ("pow(10,x)", |x| math_core::pow(10.0, x), |x| libm::pow(10.0, x)),
];
const PAIRS: [Two; 3] = [
    ("pow", math_core::pow, libm::pow),
    ("atan2", math_core::atan2, libm::atan2),
    ("hypot", math_core::hypot, libm::hypot),
];
const F32: [Onef; 14] = [
    ("sqrtf", math_core::sqrtf, oracle_sqrtf),
    ("sinf", math_core::sinf, libm::sinf),
    ("cosf", math_core::cosf, libm::cosf),
    ("expf", math_core::expf, libm::expf),
    ("exp2f", math_core::exp2f, libm::exp2f),
    ("log2f", math_core::log2f, libm::log2f),
    ("cbrtf", math_core::cbrtf, libm::cbrtf),
    ("floorf", math_core::floorf, libm::floorf),
    ("ceilf", math_core::ceilf, libm::ceilf),
    ("roundf", math_core::roundf, libm::roundf),
    ("fabsf", math_core::fabsf, libm::fabsf),
    // icc_core's two fixed curves: sRGB's encode and decode.
    ("powf(x,1/2.4)", |x| math_core::powf(x, 1.0 / 2.4), |x| libm::powf(x, 1.0 / 2.4)),
    ("powf(x,2.4)", |x| math_core::powf(x, 2.4), |x| libm::powf(x, 2.4)),
    ("powf(x,2.2)", |x| math_core::powf(x, 2.2), |x| libm::powf(x, 2.2)),
];

/// libm's square root by its generic arm, the one the kernel has. Another crate of the workspace can switch on libm's
/// `arch` feature, and then `libm::sqrt` is the processor's instruction: the same root of every number that has one, but
/// for the others a NaN with the hardware's sign or the argument's payload. Only then is that NaN put back to the generic one.
fn oracle_sqrt(x: f64) -> f64 {
    let r = libm::sqrt(x);
    if r.is_nan() && libm::sqrt(core::hint::black_box(-1.0)).to_bits() != f64::NAN.to_bits() { f64::NAN } else { r }
}
fn oracle_sqrtf(x: f32) -> f32 {
    let r = libm::sqrtf(x);
    if r.is_nan() && libm::sqrtf(core::hint::black_box(-1.0)).to_bits() != f32::NAN.to_bits() { f32::NAN } else { r }
}

fn one(name: &str) -> One {
    *F64.iter().find(|f| f.0 == name).unwrap()
}
fn same(f: &One, x: f64) {
    let (a, b) = ((f.1)(x), (f.2)(x));
    assert!(a.to_bits() == b.to_bits(), "{}({x:e} = {:#018x}): {:#018x}, libm {:#018x}", f.0, x.to_bits(), a.to_bits(), b.to_bits());
}
/// The one exception is `atan2` of two NaNs. It ends in `x + y`, and the compiler chooses which NaN that keeps: measured
/// 2026-12-30, libm 0.2.16's own atan2(0x7ff8000000000001, 0xfff8000000000002) is the second at opt-level 0 and the first
/// at 1, 2 and 3. So there either argument's NaN, quieted, is right. `pow` and `powf` have the same add and `hypot` keeps
/// NaNs by their bits: libm gave one answer in all eight builds tried, so they get no exception.
fn same2(f: &Two, x: f64, y: f64) {
    let (a, b) = ((f.1)(x, y), (f.2)(x, y));
    if f.0 == "atan2" && x.is_nan() && y.is_nan() {
        let kept = |r: f64| [x, y].iter().any(|n| r.to_bits() == n.to_bits() | 1 << 51);
        assert!(kept(a) && kept(b), "atan2: two NaNs give {:#018x}, libm {:#018x}", a.to_bits(), b.to_bits());
        return;
    }
    assert!(a.to_bits() == b.to_bits(), "{}({:#018x}, {:#018x}): {:#018x}, libm {:#018x}", f.0, x.to_bits(), y.to_bits(), a.to_bits(), b.to_bits());
}
fn samef(f: &Onef, x: f32) {
    let (a, b) = ((f.1)(x), (f.2)(x));
    assert!(a.to_bits() == b.to_bits(), "{}({x:e} = {:#010x}): {:#010x}, libm {:#010x}", f.0, x.to_bits(), a.to_bits(), b.to_bits());
}

/// splitmix64.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }
    /// Uniform in [lo, hi).
    fn within(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }
}

/// Zeros, infinities, NaNs quiet and signalling with payloads, the ends of the subnormals and of the range, and the edges
/// where a branch of any of these routines turns, each with the 3 values on both sides, both signs.
fn edges() -> Vec<f64> {
    let mut v: Vec<u64> = vec![
        0, 1, 2, 0x000f_ffff_ffff_ffff, 0x0010_0000_0000_0000, 0x7fef_ffff_ffff_ffff, 0x7ff0_0000_0000_0000,
        0x7ff0_0000_0000_0001, 0x7ff4_0000_0000_1234, 0x7ff8_0000_0000_0000, 0x7ff8_0000_dead_beef, 0x7fff_ffff_ffff_ffff,
    ];
    // High words the sources compare with.
    for hi in [
        0x0380_0000u32, 0x3c60_0000, 0x3c90_0000, 0x3e30_0000, 0x3e40_0000, 0x3e46_a09e, 0x3e50_0000, 0x3fc3_7d1d, 0x3fd3_3333, 0x3fd6_2e42, 0x3fdc_0000,
        0x3fe0_0000, 0x3fe5_9428, 0x3fe6_0000, 0x3fe6_a09e, 0x3fe9_0000, 0x3fe9_21fb, 0x3fef_ffff, 0x3ff0_0000, 0x3ff0_a2b2,
        0x3ff3_0000, 0x3ff9_21fb, 0x4000_0000, 0x4002_d97c, 0x4003_8000, 0x4009_21fb, 0x400f_6a7a, 0x4012_d97c, 0x4015_fdbc,
        0x4019_21fb, 0x401c_463b, 0x4086_232b, 0x4090_0000, 0x4090_cc00, 0x408f_f000, 0x4139_21fb, 0x41e0_0000, 0x4330_0000,
        0x4340_0000, 0x43f0_0000, 0x4410_0000, 0x5fe0_0000, 0x7e40_0000,
    ] {
        for lo in [0u32, 1, 0x8000_0000, u32::MAX] {
            v.push((hi as u64) << 32 | lo as u64);
        }
    }
    for x in [
        0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 7.0, 10.0, PI, PI / 2.0, PI / 4.0, 709.782712893383973096, 708.39641853226410622, 745.13321910194110842, 1022.0,
        1023.0, 1024.0, 1074.0, 1075.0, 4503599627370495.5, 2.0f64.sqrt(), 0.5f64.sqrt(), 1e300, 1e-300,
    ] {
        v.push(f64::to_bits(x));
    }
    let mut out = Vec::new();
    for b in v {
        for d in -3i64..=3 {
            let b = b.wrapping_add(d as u64);
            out.push(f64::from_bits(b));
            out.push(f64::from_bits(b ^ 1 << 63));
        }
    }
    out
}

/// Every f64 exponent of both signs, `per` significands each: `2 * 2048 * per` values, NaNs and subnormals among them.
fn every_exponent(per: u64, r: &mut Rng, mut f: impl FnMut(f64)) {
    for top in 0..4096u64 {
        for _ in 0..per {
            f(f64::from_bits(top << 52 | r.next() >> 12));
        }
    }
}

#[test]
fn f64_edges_and_every_exponent() {
    let e = edges();
    for f in &F64 {
        e.iter().for_each(|&x| same(f, x));
        every_exponent(8, &mut Rng(1), |x| same(f, x));
    }
    println!("{} functions, {} edges and {} values over every exponent each", F64.len(), e.len(), 4096 * 8);
}

#[test]
fn pairs_edges_and_every_exponent() {
    let e: Vec<f64> = edges().into_iter().step_by(5).collect();
    let mut r = Rng(2);
    for f in &PAIRS {
        for &x in &e {
            e.iter().for_each(|&y| same2(f, x, y));
        }
        for _ in 0..200_000 {
            let nan = |v: u64| f64::from_bits(v | 0x7ff0_0000_0000_0001);
            same2(f, nan(r.next()), nan(r.next()));
            same2(f, f64::from_bits(r.next()), f64::from_bits(r.next()));
            // Exponents near enough to each other that neither argument is lost.
            let (x, y) = (r.within(-40.0, 40.0), r.within(-40.0, 40.0));
            same2(f, x, y);
            same2(f, x.abs(), y);
        }
    }
    println!("{} functions, {} pairs of edges and 800000 pairs each", PAIRS.len(), e.len() * e.len());
}

#[test]
fn f32_every_exponent() {
    let mut n = 0;
    for f in &F32 {
        for b in (0..=u32::MAX).step_by(32749) {
            samef(f, f32::from_bits(b));
            n += 1;
        }
        for top in 0..512u32 {
            for d in -3i32..=3 {
                samef(f, f32::from_bits((top << 23).wrapping_add(d as u32)));
                n += 1;
            }
        }
    }
    let mut r = Rng(3);
    for _ in 0..200_000 {
        let v = r.next();
        let (x, y) = (f32::from_bits(v as u32), f32::from_bits((v >> 32) as u32));
        powf_same(x, y);
        powf_same(f32::from_bits(v as u32 | 0x7f80_0001), f32::from_bits((v >> 32) as u32 | 0x7f80_0001));
        powf_same(r.within(0.0, 1.0) as f32, r.within(0.0, 8.0) as f32);
    }
    println!("{} functions, {n} values; powf 600000 pairs", F32.len());
}
fn powf_same(x: f32, y: f32) {
    let (a, b) = (math_core::powf(x, y), libm::powf(x, y));
    assert!(a.to_bits() == b.to_bits(), "powf({:#010x}, {:#010x}): {:#010x}, libm {:#010x}", x.to_bits(), y.to_bits(), a.to_bits(), b.to_bits());
}

/// audio_core's fixed arguments, each of them: the dequantiser's powers, the scale factors, the window and twiddle angles.
#[test]
fn used_audio_tables() {
    let (sin, cos, exp2) = (one("sin"), one("cos"), one("exp2"));
    let pow = &PAIRS[0];
    let both = |x: f64| {
        same(&sin, x);
        same(&cos, x);
        same(&one("sincos.0"), x);
        same(&one("sincos.1"), x);
    };
    // mp3/mod.rs, aac/decoder.rs: i^(4/3), past the tables' 8207 to the largest escape value.
    (0..16384).for_each(|i| same2(pow, i as f64, 4.0 / 3.0));
    // aac/decoder.rs, enc.rs: the gains 2^(sf/4), 2^(-3 sf/16), over more than a scale factor's range.
    (-1024..=1024).for_each(|i| {
        same(&exp2, i as f64 * 0.25);
        same(&exp2, i as f64 * -0.1875);
    });
    // ramp.rs and timeline_core's three gain curves: 10^(cdb / 2000), every hundredth of a dB from -200 to +200.
    (-20_000..=20_000).for_each(|c| same2(pow, 10.0, c as f64 / 2000.0));
    // mp3/mod.rs.
    for i in 0..64 {
        both(i as f64 * PI / 12.0);
        both(PI / 36.0 * (i as f64 + 0.5));
        both(PI / 12.0 * (i as f64 + 0.5));
        for k in 0..32 {
            both(PI / 72.0 * (2 * i + 19) as f64 * (2 * k + 1) as f64);
            both(PI / 24.0 * (2 * i + 7) as f64 * (2 * k + 1) as f64);
            both((16 + i) as f64 * (2 * k + 1) as f64 * PI / 64.0);
        }
    }
    // The transforms of aac, vorbis and opus: every angle of a turn in n steps, whole, halved and quartered.
    for n in [15, 30, 60, 64, 120, 128, 240, 256, 480, 512, 960, 1024, 1920, 2048, 4096, 8192] {
        for i in 0..n {
            for part in [0.0, 0.125, 0.25, 0.5] {
                both(PI / n as f64 * (i as f64 + part));
                both(-PI * (i as f64 + part) / (n / 2) as f64);
                both(-2.0 * PI * (i as f64 + part) / n as f64);
            }
        }
    }
    // aac/decoder.rs: tns's inverse quantiser, 3 and 4 bits; sbr's parametric stereo quarters.
    for x in -16..16 {
        for q in [3.5, 4.5, 7.5, 8.5] {
            both(x as f64 / (q / (PI / 2.0)));
        }
        both(x as f64 * PI / 4.0);
    }
    // vorbis/mod.rs: lookup1's entries^(1/dims); aac/sbr.rs: (stop/start)^(1/bands).
    for d in 1..=32 {
        (1..2048).for_each(|e| same2(pow, e as f64, 1.0 / d as f64));
        (1..64).for_each(|a| same2(pow, 64.0 / a as f64, 1.0 / d as f64));
    }
}

/// The ranges the callers' arguments run over where the argument is data, densely: `n` steps and `n` random values.
fn used_ranges(n: u64) -> u64 {
    let mut r = Rng(4);
    let mut count = 0;
    let mut sweep = |name: &str, lo: f64, hi: f64| {
        let f = one(name);
        for i in 0..=n {
            same(&f, lo + (hi - lo) * (i as f64 / n as f64));
            same(&f, r.within(lo, hi));
        }
        count += 2 * n + 2;
    };
    for f in ["sin", "cos", "sincos.0", "sincos.1"] {
        sweep(f, -2.0 * PI, 2.0 * PI); // windows, twiddles, stereo angles, vorbis's line spectral pairs
        sweep(f, -400.0, 400.0); // mp3's synthesis matrix, up to 244
        sweep(f, 0.0, 3.0e6); // meter.rs and resample.rs: 2 pi hz i / rate over a long tone; both sides of 2^20 pi/2
    }
    sweep("tan", -2.0, 2.0);
    sweep("exp", -40.0, 40.0); // vorbis's floor 0 (dB to linear), the encoder's flatness mean
    sweep("exp", -746.0, 710.0);
    sweep("exp2", -260.0, 260.0); // scale factors as data, dB to energy
    sweep("exp2", -1080.0, 1026.0);
    for f in ["log", "log2", "log10"] {
        sweep(f, 0.0, 4.0); // ratios, chaos, mean squares of samples
        sweep(f, 1.0, 1.0e6);
        sweep(f, 1.0, 1.1e18); // v * v + 1 of 32-bit spectra
    }
    sweep("atan", -4.0, 4.0); // bark, reflection coefficients
    sweep("atan", -4000.0, 4000.0);
    sweep("sqrt", 0.0, 4.0);
    sweep("sqrt", 0.0, 1.1e18);
    sweep("acos", -1.0, 1.0);
    sweep("pow(10,x)", -20.0, 20.0); // meter.rs: dB / 20 and the decay a sample
    sweep("pow(x,4/3)", 0.0, 16384.0);
    for f in ["round", "trunc", "floor", "ceil"] {
        sweep(f, -70_000.0, 70_000.0); // timeline_core: samples x 32768, pixels, wheel steps; unafs's index keys
        sweep(f, -5.0e15, 5.0e15);
    }
    // round: exact halves and their neighbours, where the way of rounding shows.
    for i in -70_000..70_000i64 {
        for f in ["round", "trunc", "floor", "ceil"] {
            let (f, h) = (one(f), i as f64 + 0.5);
            [h, h.next_up(), h.next_down()].iter().for_each(|&x| same(&f, x));
            count += 3;
        }
    }
    for _ in 0..n {
        // aac/enc.rs: |line|^0.75 of an f32 spectrum; meter.rs: vh^0.4996667741545416.
        same2(&PAIRS[0], r.within(0.0, 4.0e6) as f32 as f64, 0.75);
        same2(&PAIRS[0], r.within(0.0, 8.0), 0.4996667741545416);
        // vmix.rs: the clock wipe's angle at a pixel centre from the middle of a frame up to 16384 wide.
        let c = |r: &mut Rng| (r.next() % 65536) as f64 / 4.0 - 8192.0;
        let (x, y) = (c(&mut r), c(&mut r));
        same2(&PAIRS[1], x, y);
        same2(&PAIRS[2], x, y);
        count += 4;
    }
    count
}

#[test]
fn used_ranges_sampled() {
    println!("{} values over the callers' ranges", used_ranges(4_000));
}

/// icc_core's profile curves: every u8Fixed8 gamma a TRC can carry at 33 points, and every 1/1024 step of the parametric
/// ones' usual gammas.
#[test]
fn used_icc_curves() {
    for g in 0..=65535u32 {
        for i in 0..=32 {
            powf_same(i as f32 / 32.0, g as f32 / 256.0);
        }
    }
    for g in [1.0f32, 1.8, 2.0, 2.19921875, 2.2, 2.4, 2.6, 1.0 / 2.2, 1.0 / 2.4] {
        (0..=65535).for_each(|i| powf_same(i as f32 / 65535.0, g));
    }
}

/// Every f32 there is, through each one-argument f32 function: a test a function, so that one can be run by its name.
mod exhaustive_f32 {
    fn all(name: &str) {
        let f = super::F32.iter().find(|f| f.0 == name).unwrap();
        std::thread::scope(|s| {
            for half in 0..2u32 {
                s.spawn(move || (0..1u32 << 31).for_each(|b| super::samef(f, f32::from_bits(b | half << 31))));
            }
        });
        println!("{name}: all 4294967296 equal");
    }
    macro_rules! every {
        ($($test:ident $name:expr;)*) => {$(
            #[test]
            #[ignore = "the long proof: 4294967296 comparisons, a minute or two in release"]
            fn $test() {
                all($name);
            }
        )*};
    }
    every! {
        sqrtf "sqrtf"; sinf "sinf"; cosf "cosf"; expf "expf"; exp2f "exp2f"; log2f "log2f"; cbrtf "cbrtf"; floorf "floorf";
        ceilf "ceilf"; roundf "roundf"; fabsf "fabsf"; powf_encode "powf(x,1/2.4)"; powf_decode "powf(x,2.4)"; powf_2_2 "powf(x,2.2)";
    }
}

/// 64 Mi f64 a function over every exponent and 16 Mi pairs, and the callers' ranges at 4 million steps each.
#[test]
#[ignore = "the long proof: minutes in release"]
fn dense_f64() {
    for f in &F64 {
        every_exponent(16384, &mut Rng(5), |x| same(f, x));
        println!("{}: {} equal", f.0, 4096 * 16384);
    }
    let mut r = Rng(6);
    for f in &PAIRS {
        for _ in 0..1 << 24 {
            same2(f, f64::from_bits(r.next()), f64::from_bits(r.next()));
            same2(f, r.within(-1000.0, 1000.0), r.within(-1000.0, 1000.0));
            same2(f, r.within(0.0, 1000.0), r.within(-100.0, 100.0));
        }
        println!("{}: {} pairs equal", f.0, 3 << 24);
    }
    for _ in 0..1 << 26 {
        let v = r.next();
        powf_same(f32::from_bits(v as u32), f32::from_bits((v >> 32) as u32));
        powf_same(r.within(0.0, 1.5) as f32, r.within(0.0, 8.0) as f32);
    }
    println!("powf: {} pairs equal", 2u64 << 26);
    println!("the callers' ranges: {} equal", used_ranges(4_000_000));
}
