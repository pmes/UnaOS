// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-FIRST-SCREEN (LEDGER SR1616): the JPEG decoder made faster says exactly what it said. Every sampling, restart
//! intervals, odd sizes, baseline and progressive, the full decode and each scale, whole and then with bits flipped and
//! cut short: the picture or the refusal of each, folded to one digest a file. The digests are the decoder's at
//! 49f614e92, recorded by this same file built against that commit's source. Recorded again for JPEG-CUT-PROGRESSIVE (LEDGER SR1745):
//! a copy that ends in an FF byte is refused now, and a progressive one whose data runs out keeps what it had; nothing else moved.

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
    ("420-base", 0xb259b74e38bbadec),
    ("420-odd", 0xd990a08353b466c0),
    ("420-rst", 0x1304ba74e1e9606e),
    ("420-prog", 0xbbcded151ec4d035),
    ("420-fine", 0x90173ab00a230271),
    ("422-base", 0x2a468075e3cb116a),
    ("422-odd", 0xf752068d69c3d088),
    ("422-rst", 0x002f580d8d259961),
    ("422-prog", 0xfb9bce8866dff50b),
    ("422-fine", 0xf7fecad451a4f188),
    ("440-base", 0x985d85a0936d9133),
    ("440-odd", 0x2952a2835805cfba),
    ("440-rst", 0x7717922f78fed85e),
    ("440-prog", 0x61abbc94d106ce1c),
    ("440-fine", 0xee0c40f25dc76865),
    ("444-base", 0x55e8e7ae6f8a5fac),
    ("444-odd", 0x69fba9d90cb59c26),
    ("444-rst", 0x47367f43dab092be),
    ("444-prog", 0x33f4497f690eeb8f),
    ("444-fine", 0xc3bac21e4bd09105),
    ("grey-base", 0xd2843ad3a1ae8851),
    ("grey-odd", 0x0efd1c4e7d4b593f),
    ("grey-rst", 0x56d07304e011eede),
    ("grey-prog", 0x179e7517e02b99a4),
    ("grey-fine", 0x05023128af3c8a3a),
    ("cmyk-base", 0xcef3a8569a1c38dd),
    ("cmyk-odd", 0xa293d0ffaf27558a),
    ("cmyk-rst", 0x277140bb89e3db9f),
    ("cmyk-prog", 0x6a020366dbb246e0),
    ("cmyk-fine", 0x43eef49eb1bd2a2d),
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
