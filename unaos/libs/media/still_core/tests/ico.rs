// SPDX-License-Identifier: LGPL-3.0-or-later
//! AETHER-ICO (LEDGER SR1700): icons and cursors against Chromium 158's picture of the same bytes. Every file is written
//! here; `write_them` (ignored) puts them in a folder and docs/dev/evidence/wave36-seat/aetherimg/ico-chromium.sh asks
//! Chromium. A pixel half transparent is compared by its alpha alone: a canvas gives its colour back rounded.

use pixel_core::png::encode::encode_rgba;
use still_core::{Error, Image, ico};

/// `(width and height the directory says, its depth, the picture's bytes)`, behind a directory of `kind` 1 or 2.
fn file(kind: u16, list: &[(u8, u8, u16, Vec<u8>)]) -> Vec<u8> {
    let (mut dir, mut body) = (Vec::new(), Vec::<u8>::new());
    for v in [0, kind, list.len() as u16] {
        dir.extend(v.to_le_bytes());
    }
    for (w, h, depth, d) in list {
        dir.extend([*w, *h, 0, 0, 1, 0]);
        dir.extend(depth.to_le_bytes());
        dir.extend((d.len() as u32).to_le_bytes());
        dir.extend(((6 + 16 * list.len() + body.len()) as u32).to_le_bytes());
        body.extend(d);
    }
    dir.extend(body);
    dir
}

/// A picture as an icon holds a BMP: 40 bytes of header, colours, rows and, if asked for, the mask.
fn dib(w: usize, h: i32, depth: usize, mask: bool, alpha: u8) -> Vec<u8> {
    let n = h.unsigned_abs() as usize;
    let mut d = Vec::new();
    for v in [40, w as u32, (h * 2) as u32, 1 | (depth as u32) << 16, 0, 0, 0, 0, 0, 0] {
        d.extend(v.to_le_bytes());
    }
    if depth <= 8 {
        d.extend((0..1u32 << depth).flat_map(|i| [(i * 37) as u8, (i * 71) as u8, (i * 11) as u8, 0]));
    }
    let row = (w * depth).div_ceil(32) * 4;
    for y in 0..n {
        d.extend((0..row).map(|x| if depth == 32 && x % 4 == 3 { (alpha as usize * (x / 4) * 15) as u8 } else { (7 * y + 3 * x) as u8 }));
    }
    if mask {
        d.extend((0..n).flat_map(|y| vec![if y % 4 < 2 { 0xF0 } else { 0 }; w.div_ceil(32) * 4]));
    }
    d
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 7) as u8, (i / w * 7) as u8, i as u8, if i % w < w / 2 { 255 } else { 0 }]).collect();
    encode_rgba(w, h, &px).unwrap()
}

/// Name, file, and Chromium's size and digest of it.
fn files() -> Vec<(&'static str, Vec<u8>, (u32, u32), u64)> {
    let one = |d: Vec<u8>, depth| file(1, &[(17, 13, depth, d)]);
    vec![
        ("dib1", one(dib(17, 13, 1, true, 0), 1), (17, 13), 0x773a3b9d28141822),
        ("dib4", one(dib(17, 13, 4, true, 0), 4), (17, 13), 0xc4c9ee0de7ef9371),
        ("dib8", one(dib(17, 13, 8, true, 0), 8), (17, 13), 0x8ac6f46e11b58e98),
        ("dib16", one(dib(17, 13, 16, true, 0), 16), (17, 13), 0x3c79c935d9e32b2e),
        ("dib24", one(dib(17, 13, 24, true, 0), 24), (17, 13), 0x672a48e1b1189176),
        ("dib32-by-its-mask", one(dib(17, 13, 32, true, 0), 32), (17, 13), 0x5f7d4628dd091666),
        ("dib32-by-its-alpha", one(dib(17, 13, 32, true, 1), 32), (17, 13), 0xd97bb7b359813235),
        ("dib24-no-mask", one(dib(17, 13, 24, false, 0), 24), (17, 13), 0x2d6707024e6c3723),
        ("top-down", one(dib(17, -13, 24, true, 0), 24), (17, 13), 0xd4e3ebec4300a0f2),
        ("mask-cut", one({ let mut d = dib(17, 13, 24, true, 0); d.truncate(d.len() - 10); d }, 24), (17, 13), 0xdbc56009ef00c4ac),
        ("two-alike", file(1, &[(17, 13, 24, dib(17, 13, 24, true, 0)), (17, 13, 24, dib(17, -13, 24, true, 0))]), (17, 13), 0x672a48e1b1189176),
        ("depths-exchanged", file(1, &[(17, 13, 24, dib(17, 13, 4, true, 0)), (17, 13, 4, dib(17, 13, 24, true, 0))]), (17, 13), 0xc4c9ee0de7ef9371),
        ("cursor-two", file(2, &[(17, 13, 2, dib(17, 13, 4, true, 0)), (17, 13, 9, dib(17, 13, 24, true, 0))]), (17, 13), 0xc4c9ee0de7ef9371),
        ("cursor", file(2, &[(17, 13, 24, dib(17, 13, 24, true, 0))]), (17, 13), 0x672a48e1b1189176),
        ("png", file(1, &[(16, 16, 32, png(16, 16)), (32, 32, 32, png(32, 32)), (24, 24, 32, png(24, 24))]), (32, 32), 0x8517607f3456c225),
        ("png-256", file(1, &[(48, 48, 32, dib(48, 48, 32, true, 1)), (0, 0, 32, png(256, 256))]), (256, 256), 0x8fad5cc692576b25),
        ("the-deepest", file(1, &[(17, 13, 4, dib(17, 13, 4, true, 0)), (17, 13, 24, dib(17, 13, 24, true, 0)), (17, 13, 8, dib(17, 13, 8, true, 0))]), (17, 13), 0x672a48e1b1189176),
    ]
}

/// FNV-1a 64 over the pixels, the colour of one not opaque left out.
fn digest(i: &Image) -> u64 {
    let px = i.rgba.as_chunks::<4>().0.iter().flat_map(|p| if p[3] == 255 { *p } else { [0, 0, 0, p[3]] });
    px.fold(0xcbf2_9ce4_8422_2325, |h, x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

#[test]
fn ico_is_chromiums_picture() {
    let mut wrong = Vec::new();
    for (name, f, size, want) in files() {
        assert!(ico::is_ico(&f), "{name}");
        let i = ico::decode(&f).unwrap_or_else(|e| panic!("{name}: {e}"));
        let got = ((i.width, i.height), digest(&i));
        if got != (size, want) {
            wrong.push(format!("{name}: {got:x?}, Chromium {:x?}", (size, want)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn ico_every_lie_is_refused_before_memory_is_taken() {
    let good = file(1, &[(17, 13, 24, dib(17, 13, 24, true, 0))]);
    let with = |at: usize, v: &[u8]| {
        let mut f = good.clone();
        f[at..at + v.len()].copy_from_slice(v);
        ico::decode(&f).map(|i| (i.width, i.height))
    };
    let huge = 0x7FFF_FFF0u32.to_le_bytes();
    // The directory: more pictures than the file has room for, a picture longer than the file, one past its end or inside
    // the directory itself.
    assert_eq!(with(4, &[0xFF, 0xFF]), Err(Error::UnknownFormat));
    let mut many = good.clone();
    many[4..6].copy_from_slice(&[0xFF, 0xFF]);
    many[18..22].copy_from_slice(&huge);
    assert_eq!(ico::decode(&many), Err(Error::Truncated));
    assert_eq!(with(14, &huge), Err(Error::Truncated));
    assert_eq!(with(14, &[0xFF; 4]), Err(Error::Truncated));
    assert_eq!(with(18, &huge), Err(Error::Truncated));
    assert_eq!(with(18, &[6, 0, 0, 0]), Err(Error::UnknownFormat));
    // The picture: its header's length, sides far past its bytes or past any picture's, none at all, a depth and a coding
    // there is not, more colours than a depth has.
    assert_eq!(with(22, &huge), Err(Error::Unsupported("icon picture's header")));
    assert_eq!(with(26, &[0, 0x40, 0, 0]), Err(Error::Truncated));
    assert_eq!(with(30, &[0, 0x40, 0, 0]), Err(Error::Truncated));
    assert_eq!(with(26, &[0xFF; 4]), Err(Error::TooLarge));
    assert_eq!(with(30, &[0, 0, 0, 0x80]), Err(Error::TooLarge));
    assert_eq!(with(26, &[0; 4]), Err(Error::Malformed("icon picture's size")));
    assert_eq!(with(36, &[7, 0]), Err(Error::Unsupported("icon picture's coding")));
    assert_eq!(with(38, &[1, 0, 0, 0]), Err(Error::Unsupported("icon picture's coding")));
    let mut pal = file(1, &[(17, 13, 8, dib(17, 13, 8, true, 0))]);
    pal[54..58].copy_from_slice(&[0xFF; 4]);
    assert_eq!(ico::decode(&pal).map(|i| i.width), Ok(17), "256 at most");
    // A PNG by its first bytes and nothing behind them, and a picture of nothing.
    assert!(ico::decode(&file(1, &[(16, 16, 32, png(16, 16)[..8].to_vec())])).is_err());
    assert_eq!(ico::decode(&file(1, &[(16, 16, 32, vec![])])), Err(Error::Truncated));
    // The directory's word on a picture's size is not taken: the picture's own is.
    assert_eq!(ico::decode(&file(1, &[(16, 16, 32, png(32, 32))])).map(|i| i.width), Ok(32));
    // Cut anywhere, it answers.
    for (_, f, _, _) in files() {
        for n in (0..f.len()).step_by(1 + f.len() / 300) {
            let _ = ico::decode(&f[..n]);
        }
    }
    for other in [&b"\0\0\x02\0\x01\0\x20\x20\0\0\0\0\0\0\0\0\0\0\0\0\0\0"[..], b"\0\0\x01\0", b"", b"BM"] {
        assert_eq!(ico::decode(other), Err(Error::UnknownFormat), "a TGA opens with a cursor's four bytes");
    }
}

#[test]
#[ignore = "writes the files into STILL_OUT for ico-chromium.sh"]
fn write_them() {
    let out = std::path::PathBuf::from(std::env::var("STILL_OUT").unwrap());
    for (name, f, _, _) in files() {
        std::fs::write(out.join(format!("{name}.ico")), f).unwrap();
    }
}
