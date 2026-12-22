// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-FIRST-SCREEN (LEDGER SR1616): the JPEG decoder made faster says exactly what it said. Every sampling, restart
//! intervals, odd sizes, baseline and progressive, the full decode and each scale, whole and then with bits flipped and
//! cut short: the picture or the refusal of each, folded to one digest a file. The digests are the decoder's at
//! 49f614e92, recorded by this same file built against that commit's source.

#[path = "common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use jpeg_synth::*;
use pixel_core::jpeg::{ScaleLimits, decode, decode_scaled};

fn fold(h: &mut u64, b: &[u8]) {
    for &x in b {
        *h = (*h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// The digest of what every road says of `d`, and how many of them were pictures.
fn says(d: &[u8], h: &mut u64) -> usize {
    let limits = ScaleLimits { max_coef_bytes: 1 << 24, max_out_pixels: 1 << 20 };
    let mut pictures = 0;
    for at_least in [(0, 0), (30, 30), (60, 60), (1, 1)] {
        let r = if at_least == (0, 0) { decode(d) } else { decode_scaled(d, at_least, limits).map(|s| s.image) };
        match r {
            Ok(i) => {
                pictures += 1;
                fold(h, &[i.width.to_le_bytes(), i.height.to_le_bytes()].concat());
                fold(h, &i.rgba);
            }
            Err(e) => fold(h, format!("{e:?}").as_bytes()),
        }
    }
    pictures
}

const PINS: &[(&str, u64)] = &[
    ("420-base", 0xc88f197cd485c40d),
    ("420-odd", 0xbaa2747a5e423603),
    ("420-rst", 0xdac37713cd80c664),
    ("420-prog", 0x4582574d526c7b70),
    ("420-fine", 0x5b34f91407b14cd8),
    ("422-base", 0xd7b601d465b48a82),
    ("422-odd", 0xa5e581e9e5a2885f),
    ("422-rst", 0xc5e517fd00ff372b),
    ("422-prog", 0xefcd8f9f41beabf5),
    ("422-fine", 0xd082e0ae1b59e638),
    ("440-base", 0xd59a4fa4f4984591),
    ("440-odd", 0x6f616a0d42ea0683),
    ("440-rst", 0x733702ca3d8e6539),
    ("440-prog", 0x48a07d4066c9fc52),
    ("440-fine", 0x29b39ab829c2852a),
    ("444-base", 0x4e7a70efa7d2330b),
    ("444-odd", 0xb55d3d95fe634d69),
    ("444-rst", 0xe96842702d68f887),
    ("444-prog", 0x52b464265c0f0b24),
    ("444-fine", 0x4a576ea63ad202dd),
    ("grey-base", 0xc7303730cbff57fc),
    ("grey-odd", 0xe3aab5cb5cd50653),
    ("grey-rst", 0xfca2c8821cfeb8fc),
    ("grey-prog", 0x9d56ed9fd6c037de),
    ("grey-fine", 0x812a15b2ecc4d1b9),
    ("cmyk-base", 0x69663693701cc377),
    ("cmyk-odd", 0xd1f73a3a29188cdb),
    ("cmyk-rst", 0x11c92b7a884cbde9),
    ("cmyk-prog", 0x08061142a03caf27),
    ("cmyk-fine", 0xbf26109ddc8522a2),
];

#[test]
fn jpegsame_every_picture_and_refusal_as_before() {
    let record = std::env::var_os("JPEGSAME_RECORD").is_some();
    let mut s = 0x1616_5EEDu64;
    let mut rnd = |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 20) as usize % n
    };
    let (mut whole, mut bad, mut still) = (0, 0, 0);
    for (name, smp) in [("420", S420), ("422", S422), ("440", S440), ("444", S444), ("grey", GREY), ("cmyk", CMYK)] {
        for (kind, w, h, progressive, restart, quality) in [("base", 192, 128, false, 0, 85), ("odd", 157, 131, false, 0, 97), ("rst", 133, 90, false, 3, 60), ("prog", 141, 99, true, 0, 85), ("fine", 96, 64, false, 5, 100)] {
            let key = format!("{name}-{kind}");
            let adobe = (name == "cmyk").then_some(2);
            let d = write(&Spec { progressive, restart, quality, adobe, orientation: Some(6), ..Spec::new(w, h, smp, photo) });
            let mut dig = 0xcbf2_9ce4_8422_2325u64;
            assert_eq!(says(&d, &mut dig), 4, "{key}: four pictures of the whole file");
            whole += 1;
            for k in 0..60 {
                let mut m = d.clone();
                if k % 3 == 0 {
                    m.truncate(rnd(d.len()));
                } else {
                    for _ in 0..1 + rnd(4) {
                        let i = if k % 3 == 1 { d.len() / 3 + rnd(d.len() * 2 / 3) } else { rnd(d.len()) };
                        m[i] ^= 1 << rnd(8);
                    }
                }
                still += says(&m, &mut dig);
                bad += 1;
            }
            // Ending inside its last scan's last bytes, with no EOI: where the refill decides the verdict.
            for cut in 0..14 {
                still += says(&d[..d.len() - cut], &mut dig);
                bad += 1;
            }
            if record {
                println!("    (\"{key}\", 0x{dig:016x}),");
                continue;
            }
            let pin = PINS.iter().find(|p| p.0 == key).unwrap_or_else(|| panic!("{key} not pinned"));
            assert_eq!(dig, pin.1, "{key}: another picture or refusal than before");
        }
    }
    println!("MEASURE jpegsame: {whole} files, {bad} broken copies, {still} of their {} answers still pictures", bad * 4);
}
