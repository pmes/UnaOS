// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! JPEG-CUT-PROGRESSIVE (LEDGER SR1745): a progressive JPEG whose data ends inside a scan keeps what the scans before made of the
//! blocks that are left. The decoder is pixel_core's; its tests stand here because the kernel's wall counts every byte there.

use pixel_core::{Error, decode_jpeg};

const EOI: [u8; 2] = [0xFF, 0xD9];
const FILES: [(&str, &[u8]); 2] = [("progressive", include_bytes!("fixtures/jpegcut/progressive.jpg")), ("restart", include_bytes!("fixtures/jpegcut/restart.jpg"))];

/// One scan: where its SOS marker, its data and what follows begin; its components, their first coefficient, and whether it
/// gives the last bit.
struct Scan {
    sos: usize,
    data: usize,
    end: usize,
    of: Vec<u8>,
    from: u8,
    last: bool,
}

fn scans(b: &[u8]) -> Vec<Scan> {
    let (mut i, mut out) = (2, Vec::new());
    while b[i + 1] != 0xD9 {
        let next = i + 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if b[i + 1] == 0xDA {
            let n = b[i + 4] as usize;
            let end = (next..).find(|&k| b[k] == 0xFF && b[k + 1] != 0 && !(0xD0..=0xD7).contains(&b[k + 1])).unwrap();
            out.push(Scan { sos: i, data: next, end, of: (0..n).map(|k| b[i + 5 + 2 * k]).collect(), from: b[i + 5 + 2 * n], last: b[next - 1] & 15 == 0 });
            i = end;
        } else {
            i = next;
        }
    }
    out
}

fn rgba(b: &[u8]) -> Vec<u8> {
    decode_jpeg(b).unwrap().rgba
}

/// The 8 x 8 blocks in which two 160 x 120 pictures differ.
fn blocks(a: &[u8], b: &[u8]) -> Vec<(usize, usize)> {
    let mut out: Vec<_> = a.chunks(4).zip(b.chunks(4)).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| (i / 160 / 8, i % 160 / 8)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The data ends early and the file goes on: a scan with nothing in it is a scan that is not there. (Its first block reads the
/// zeros the reader makes up, as libjpeg's does; a scan that a later one refines is left out, for that block would upset it.)
#[test]
fn an_empty_scan_changes_nothing() {
    for (name, b) in FILES {
        for s in scans(b).iter().filter(|s| s.from > 0 && s.last) {
            let emptied = rgba(&[&b[..s.data], &b[s.end..]].concat());
            let without = rgba(&[&b[..s.sos], &b[s.end..]].concat());
            let bad = blocks(&emptied, &without);
            assert!(bad.iter().all(|&(y, x)| y < 3 && x < 3), "{name}, the scan at {}: {bad:?}", s.sos);
        }
    }
}

/// One stretch between two restart markers is lost: its blocks keep what they had and every other is as in the whole file.
#[test]
fn data_that_comes_back_is_read() {
    let b = FILES[1].1;
    let whole = rgba(b);
    let last = scans(b).pop().unwrap();
    assert_eq!((last.of.as_slice(), last.from), (&[1u8][..], 1), "the last scan is of the luminance, 5 blocks a stretch, 20 a row");
    let without = rgba(&[&b[..last.sos], &b[last.end..]].concat());
    let marks: Vec<usize> = (last.data..last.end).filter(|&k| b[k] == 0xFF && (0xD0..=0xD7).contains(&b[k + 1])).collect();
    assert_eq!(marks.len(), 300 / 5 - 1);
    let mut seen = 0;
    for (k, w) in marks.windows(2).enumerate() {
        let got = rgba(&[&b[..w[0] + 2], &b[w[1]..]].concat());
        let lost = |y: usize, x: usize| (y * 20 + x) / 5 == k + 1;
        assert!(blocks(&got, &whole).iter().all(|&(y, x)| lost(y, x)), "stretch {k}: more is lost than was taken");
        let wrong = blocks(&got, &without).into_iter().filter(|&(y, x)| lost(y, x) && (y * 20 + x) % 5 > 0).count();
        assert_eq!(wrong, 0, "stretch {k}: something was made up");
        seen += (got != whole) as u32;
    }
    assert!(seen > 30, "{seen}");
}

/// A file cut anywhere in its last scan: every block is the whole file's or the one the scans before made, but the one being read.
#[test]
fn a_cut_scan_leaves_the_rest() {
    for (name, b) in FILES {
        let whole = rgba(b);
        let last = scans(b).pop().unwrap();
        let without = rgba(&[&b[..last.sos], &b[last.end..]].concat());
        for n in (last.data..last.end).step_by(7) {
            let got = rgba(&[&b[..n], &EOI].concat());
            let (new, old) = (blocks(&got, &whole), blocks(&got, &without));
            let made_up = new.iter().filter(|b| old.contains(b)).count();
            assert!(made_up <= 1, "{name} cut at {n}: {made_up} blocks are neither");
        }
    }
}

/// The road the kernel and Facet take: a file cut at any byte and without its end marker. It is refused inside every scan; the few
/// cuts that are answered lie where one marker's segment has ended and the next has not begun, as they always were.
#[test]
fn a_cut_file_is_still_refused() {
    let baseline: &[u8] = include_bytes!("fixtures/jpegcut/baseline.jpg");
    for (name, b, answered) in [
        ("baseline", baseline, &[177, 178, 207, 208, 262, 263, 291, 292, 343, 344][..]),
        ("progressive", FILES[0].1, &[177, 178, 206, 207, 234, 235, 641, 642, 1155, 1156, 1500, 1501, 1814, 1815, 2168, 2169, 2891, 2892, 3281, 3282, 3641, 3642]),
        ("restart", FILES[1].1, &[177, 178, 205, 206, 233, 234, 239, 240, 640, 641, 1193, 1194, 1492, 1493, 1764, 1765, 2151, 2152, 2967, 2968, 3290, 3291, 3599, 3600]),
    ] {
        let got: Vec<usize> = (0..b.len()).filter(|&n| decode_jpeg(&b[..n]).is_ok()).collect();
        assert_eq!(got, answered, "{name}");
        let last = scans(b).pop().unwrap();
        assert!((last.data + 1..last.end + 1).all(|n| decode_jpeg(&b[..n]).err() == Some(Error::Truncated)), "{name}: in its last scan");
    }
}

/// Whole files are what they were before SR1745.
#[test]
fn a_whole_file_is_its_picture() {
    let fnv = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0100_0000_01b3));
    assert_eq!(FILES.map(|(_, b)| fnv(&rgba(b))), [5305472069922004473, 7043006974069142835]);
}

/// The zeros made up in the block where the data ends can be nonsense (here a run past the last coefficient). They end that
/// block, not the picture: 116 of 472,867 cuts of 84 small files lost it.
#[test]
fn nonsense_at_the_end_is_not_the_files() {
    let b = include_bytes!("fixtures/jpegcut/run-past.jpg");
    let got = rgba(&[&b[..703], &EOI].concat());
    assert!(got.chunks(4).zip(rgba(b).chunks(4)).filter(|(a, b)| a == b).count() * 4 > got.len() / 10);
}
