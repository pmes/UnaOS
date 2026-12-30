// SPDX-License-Identifier: LGPL-3.0-or-later
//! AVIF-SPEED (LEDGER SR1703): ten small streams made here (tests/fixtures/speed: ffmpeg's libaom and SVT-AV1 over its own
//! mandelbrot and test card; docs/dev/evidence/wave36-seat/aetherimg/make-av1.sh), each with the digest the decoder gave
//! before its filters and its transform were made quicker. Between them: 8, 10 and 12 bits, grey to 4:4:4, whole-frame and
//! inter pictures, CDEF, both restorations, super-resolution, quantiser matrices, palettes, lossless blocks, film grain.
//! They need no network, which this crate's public vectors do.

use av1_core::image::StreamDecoder;

fn fnv(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x0000_0100_0000_01b3)
}

#[test]
fn avifspeed_pictures_as_before() {
    for (name, frames, want) in [
        ("grain", 8, 0x1912551840038f32),
        ("lossless", 1, 0x25f445c35c7d5264),
        ("lowq", 1, 0xbbc774a3dcaa4bc3),
        ("mono", 1, 0x124caff9be7c7290),
        ("move10", 16, 0x81a6ddcb2c8cd1ac),
        ("qm", 3, 0xc45fa9d649cf38bf),
        ("screen", 12, 0x655bf3501bf7806f),
        ("still12", 1, 0x8692b6ed2578a098),
        ("superres", 3, 0x5bab0bedc5b0c9b2),
        ("svtmove", 24, 0xb234d0b5f29e6e33),
    ] {
        let b = std::fs::read(format!("{}/tests/fixtures/speed/{name}.ivf", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut d = StreamDecoder::with_budget(&[], av1_core::Budget::for_host_of(16 << 30)).unwrap();
        let (mut at, mut h, mut n) = (32, 0xcbf2_9ce4_8422_2325, 0);
        while at + 12 <= b.len() {
            let len = u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
            for p in d.decode_temporal_unit_all(&b[at + 12..at + 12 + len]).unwrap() {
                n += 1;
                h = p.y.iter().chain(&p.u).chain(&p.v).fold(h, |h, x| fnv(h, *x as u64));
                h = fnv(h, p.width as u64 ^ (p.height as u64) << 20);
            }
            at += 12 + len;
        }
        assert_eq!((n, h), (frames, want), "{name}");
    }
}

/// A still, whose decoder keeps nothing for frames after, is the same picture as the same bytes in a stream.
#[test]
fn avifspeed_a_still_is_the_streams_first_picture() {
    for name in ["still12", "mono", "lowq", "svtmove", "superres"] {
        let b = std::fs::read(format!("{}/tests/fixtures/speed/{name}.ivf", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let first = &b[44..44 + u32::from_le_bytes(b[32..36].try_into().unwrap()) as usize];
        let still = av1_core::image::decode_obus_within(first, &[], Default::default(), av1_core::Budget::for_host_of(16 << 30)).unwrap();
        let all = StreamDecoder::with_budget(&[], av1_core::Budget::for_host_of(16 << 30)).unwrap().decode_temporal_unit_all(first).unwrap();
        assert!((&still.y, &still.u, &still.v) == (&all[0].y, &all[0].u, &all[0].v) && still.width == all[0].width, "{name}");
    }
}
