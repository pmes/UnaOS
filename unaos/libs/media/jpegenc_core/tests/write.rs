// SPDX-License-Identifier: LGPL-3.0-or-later
//! JPEG-WRITE (SR1641): what jpegenc_core writes, read back by two decoders that share no code with it, and its printed
//! tables against a second source. Every picture is made here by integer rules, so the pinned files hold on any machine.

use jpegenc_core::{CHROMINANCE, Chroma, Error, LUMINANCE, Options, ZIGZAG, encode, scaled};

const BOTH: [Chroma; 2] = [Chroma::Half, Chroma::Full];

fn hash(x: u32, y: u32) -> u32 {
    let mut s = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    s ^= s >> 15;
    s = s.wrapping_mul(0x2C1B_3C6D);
    s ^ s >> 12
}
fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| { let [r, g, b] = f(x, y); [r, g, b, 255] }).collect()
}
/// Smooth light, a hard edge and fine grain, mild colour: a photograph's mix.
fn photo(w: u32, h: u32) -> Vec<u8> {
    picture(w, h, |x, y| {
        let light = 60 + x * 90 / w + y * 60 / h;
        let grain = hash(x, y) % 9;
        let v = if x * 3 / w == 1 && y * 2 / h == 1 { light / 2 } else { light } + grain;
        [v as u8, (v * 7 / 8 + 10) as u8, (v * 3 / 4 + 40) as u8]
    })
}
/// Flat panels, one-pixel rules and coloured strokes: a screenshot's.
fn screen(w: u32, h: u32) -> Vec<u8> {
    picture(w, h, |x, y| match (x, y) {
        (_, y) if y % 24 == 0 => [200, 200, 205],
        (x, y) if y % 24 > 8 && y % 24 < 16 && hash(x / 2, y / 24) % 3 == 0 => [30, 60, 160],
        _ => [245, 245, 247],
    })
}
fn noise(w: u32, h: u32) -> Vec<u8> {
    picture(w, h, |x, y| hash(x, y).to_be_bytes()[..3].try_into().unwrap())
}

fn ours(jpeg: &[u8]) -> (u32, u32, Vec<u8>) {
    let i = pixel_core::jpeg::decode(jpeg).expect("pixel_core reads it");
    (i.width, i.height, i.rgba)
}
fn theirs(jpeg: &[u8]) -> (u32, u32, Vec<u8>) {
    let i = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).expect("the image crate reads it").to_rgba8();
    (i.width(), i.height(), i.into_raw())
}
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a.chunks(4).zip(b.chunks(4)).flat_map(|(p, q)| (0..3).map(move |i| (p[i].abs_diff(q[i]) as u64).pow(2))).sum();
    10.0 * (255.0 * 255.0 * (a.len() / 4 * 3) as f64 / sum.max(1) as f64).log10()
}
fn segment(j: &[u8], marker: u8) -> Option<&[u8]> {
    let mut p = 2;
    loop {
        let n = u16::from_be_bytes([j[p + 2], j[p + 3]]) as usize;
        if j[p + 1] == marker {
            return Some(&j[p + 4..p + 2 + n]);
        }
        if j[p + 1] == 0xDA {
            return None;
        }
        p += 2 + n;
    }
}

/// T.81 Tables K.1 and K.2 and Figure A.6 against sources that are not this crate: the tables as another encoder writes
/// them at quality 50 (where the IJG rule is the identity), the zig-zag walked by its rule.
#[test]
fn jpegwrite_the_printed_tables() {
    let (mut x, mut y, mut up) = (0i32, 0i32, true);
    for (i, &n) in ZIGZAG.iter().enumerate() {
        assert_eq!(n as i32, y * 8 + x, "zig-zag place {i}");
        let (nx, ny) = if up { (x + 1, y - 1) } else { (x - 1, y + 1) };
        if up && nx > 7 {
            (y, up) = (y + 1, false);
        } else if !up && ny > 7 {
            (x, up) = (x + 1, true);
        } else if up && ny < 0 {
            (x, up) = (nx, false);
        } else if !up && nx < 0 {
            (y, up) = (ny, true);
        } else {
            (x, y) = (nx, ny);
        }
    }
    let mut other = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut other, 50).encode(&[90; 48], 4, 4, image::ExtendedColorType::Rgb8).unwrap();
    let mut seen = 0;
    let mut p = 2;
    while other[p + 1] != 0xDA {
        let n = u16::from_be_bytes([other[p + 2], other[p + 3]]) as usize;
        if other[p + 1] == 0xDB {
            for t in other[p + 4..p + 2 + n].chunks_exact(65) {
                let ours = [&LUMINANCE, &CHROMINANCE][t[0] as usize];
                for z in 0..64 {
                    assert_eq!(t[1 + z], ours[ZIGZAG[z] as usize], "table {} place {z}", t[0]);
                }
                seen += 1;
            }
        }
        p += 2 + n;
    }
    assert_eq!(seen, 2);
    assert_eq!(scaled(&LUMINANCE, 50), LUMINANCE);
    assert_eq!(scaled(&CHROMINANCE, 100), [1; 64]);
}

/// Every size from 1 x 1 to 33 x 33, both samplings, by both readers: the size, and the picture to the same closeness.
#[test]
fn jpegwrite_every_small_size_reads_back() {
    for c in BOTH {
        for (w, h) in (1..=33).flat_map(|w| (1..=33).map(move |h| (w, h))) {
            let px = picture(w, h, |x, y| [(x * 5 + 40) as u8, (y * 5 + 40) as u8, 120]);
            let j = encode(w, h, &px, &Options::new(95, c)).unwrap();
            for (gw, gh, got) in [ours(&j), theirs(&j)] {
                assert_eq!((gw, gh), (w, h));
                assert!(got.iter().zip(&px).all(|(a, b)| a.abs_diff(*b) <= 12), "{w} x {h} {c:?}: {}", psnr(&got, &px));
            }
        }
    }
}

/// The least closeness (dB of RGB) at each quality, by both readers, and never less at a higher one.
#[test]
fn jpegwrite_closeness_by_quality() {
    let (w, h) = (160, 120);
    let floors = |c: Chroma, k: usize| -> [f64; 5] {
        match (c, k) {
            (Chroma::Half, 0) => [38.0, 39.5, 40.0, 41.0, 42.5],
            (Chroma::Full, 0) => [38.5, 40.0, 40.5, 41.0, 42.5],
            (Chroma::Half, _) => [26.5, 29.0, 29.5, 31.0, 32.0],
            (Chroma::Full, _) => [30.0, 32.5, 33.5, 37.0, 42.0],
        }
    };
    for (k, px) in [photo(w, h), screen(w, h)].iter().enumerate() {
        for c in BOTH {
            let (mut last, mut size) = (0.0, 0);
            for (q, floor) in [50, 75, 80, 90, 95].into_iter().zip(floors(c, k)) {
                let j = encode(w, h, px, &Options::new(q, c)).unwrap();
                let (a, b) = (psnr(&ours(&j).2, px), psnr(&theirs(&j).2, px));
                println!("{} {c:?} q{q}: {} bytes, {a:.1} / {b:.1} dB", ["photo", "screen"][k], j.len());
                assert!(a >= floor && b >= floor, "{c:?} q{q}: {a:.1} / {b:.1} under {floor}");
                assert!(a + 0.05 >= last && j.len() > size, "quality {q} is worse or smaller than the one below");
                (last, size) = (a, j.len());
            }
        }
    }
}

/// The same picture is the same file, on this machine and every other: the files' digests, pinned.
#[test]
fn jpegwrite_same_bytes_everywhere() {
    let fnv = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3));
    let mut got = Vec::new();
    for (px, w, h) in [(photo(161, 119), 161, 119), (screen(160, 120), 160, 120), (noise(64, 64), 64, 64)] {
        for c in BOTH {
            for q in [30, 80, 100] {
                let o = Options { restart: if q == 30 { 5 } else { 0 }, ..Options::new(q, c) };
                let j = encode(w, h, &px, &o).unwrap();
                assert_eq!(j, encode(w, h, &px, &o).unwrap());
                got.push(fnv(&j));
            }
        }
    }
    assert_eq!(got, PINNED, "{got:#x?}");
}
const PINNED: [u64; 18] = [
    0xdd84ac0b07efc98c, 0xdf639643bc90dcf8, 0x8f0db21f43121b87, 0xc5f5ffdfb765afef, 0xb8433c9975266d5b, 0xcfccc4f35d1d6f4e,
    0x4b6febfbe57f71ff, 0xc741dc77522c5790, 0x26aa26009ce3e26, 0x19ed8608714d1b69, 0x8358285451816639, 0x2c900ce335c47c22,
    0x297952d44d28423e, 0x6dc36483792e36b, 0xde7ef16791bb0de5, 0x97cf54a710abe9ad, 0xadfb28f3fc95f02f, 0x6a3bae67376ec1,
];

/// Restart markers: numbered 0..7 round and round, each interval readable, the picture the same as without.
#[test]
fn jpegwrite_restart_intervals() {
    let (w, h) = (200, 90);
    let px = photo(w, h);
    for c in BOTH {
        let plain = encode(w, h, &px, &Options::new(85, c)).unwrap();
        assert!(segment(&plain, 0xDD).is_none());
        for every in [1, 3, 13, 1000] {
            let j = encode(w, h, &px, &Options { restart: every, ..Options::new(85, c) }).unwrap();
            assert_eq!(segment(&j, 0xDD), Some(&every.to_be_bytes()[..]));
            let side = if c == Chroma::Half { 16 } else { 8 };
            let mcus = w.div_ceil(side) * h.div_ceil(side);
            let marks: Vec<u8> = j.windows(2).filter(|p| p[0] == 0xFF && (0xD0..=0xD7).contains(&p[1])).map(|p| p[1] - 0xD0).collect();
            assert_eq!(marks.len() as u32, (mcus - 1) / every as u32);
            assert!(marks.iter().enumerate().all(|(i, &m)| m as usize == i % 8));
            assert_eq!(ours(&j), ours(&plain), "{c:?} every {every}");
            assert_eq!(theirs(&j), theirs(&plain));
        }
    }
}

/// Noise at full quality: every size of value, long runs of 0xFF to stuff, codes at the 16-bit limit; both readers agree
/// with the source to a few steps. And the largest coefficients there are: the cosines' own signs, black and white.
#[test]
fn jpegwrite_the_hard_blocks() {
    let px = noise(256, 256);
    let j = encode(256, 256, &px, &Options::new(100, Chroma::Full)).unwrap();
    let scan = &j[j.windows(2).position(|p| p == [0xFF, 0xDA]).unwrap() + 14..j.len() - 2];
    assert!(scan.windows(2).filter(|p| p[0] == 0xFF).all(|p| p[1] == 0), "an unstuffed 0xFF");
    assert!(scan.contains(&0xFF));
    for got in [ours(&j).2, theirs(&j).2] {
        assert!(got.iter().zip(&px).all(|(a, b)| a.abs_diff(*b) <= 4));
    }
    // cos((2x + 1) u pi / 16) is positive where (2x + 1) u mod 32 lies within 8 of 0.
    let sign = |x: u32, u: u32| { let a = (2 * x + 1) * u % 32; a < 8 || a > 24 };
    let px = picture(64, 64, |x, y| if sign(x % 8, x / 8) == sign(y % 8, y / 8) { [255; 3] } else { [0; 3] });
    let j = encode(64, 64, &px, &Options::new(100, Chroma::Half)).unwrap();
    for got in [ours(&j).2, theirs(&j).2] {
        assert!(got.iter().zip(&px).all(|(a, b)| a.abs_diff(*b) <= 4));
    }
}

/// A picture with alpha is laid over `under`; an opaque one never sees it.
#[test]
fn jpegwrite_alpha_is_laid_over() {
    let px: Vec<u8> = (0..32 * 32).flat_map(|i| [200, 40, 40, if i % 32 < 16 { 0 } else { 255 }]).collect();
    let o = Options { under: [0, 0, 200], ..Options::new(95, Chroma::Full) };
    let got = ours(&encode(32, 32, &px, &o).unwrap()).2;
    let near = |p: &[u8], c: [u8; 3]| (0..3).all(|i| p[i].abs_diff(c[i]) <= 4);
    assert!(near(&got[4 * 4..], [0, 0, 200]) && near(&got[28 * 4..], [200, 40, 40]));
    let solid = photo(40, 40);
    assert_eq!(encode(40, 40, &solid, &o).unwrap(), encode(40, 40, &solid, &Options::new(95, Chroma::Full)).unwrap());
}

/// What cannot be a JPEG is refused by name; a quality out of range is the nearest one.
#[test]
fn jpegwrite_refusals() {
    let o = Options::new(80, Chroma::Half);
    assert_eq!(encode(0, 4, &[], &o), Err(Error::Size));
    assert_eq!(encode(65_536, 1, &vec![0; 65_536 * 4], &o), Err(Error::Size));
    assert_eq!(encode(4, 4, &[0; 63], &o), Err(Error::Pixels));
    let px = photo(16, 16);
    assert_eq!(encode(16, 16, &px, &Options::new(0, Chroma::Half)), encode(16, 16, &px, &Options::new(1, Chroma::Half)));
    assert_eq!(encode(16, 16, &px, &Options::new(255, Chroma::Half)), encode(16, 16, &px, &Options::new(100, Chroma::Half)));
}
