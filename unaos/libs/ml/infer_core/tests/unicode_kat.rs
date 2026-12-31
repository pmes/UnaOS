// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Our character classes and NFD against HF `tokenizers` 1.0.1 for EVERY code point: the counts and the digest are what
//! kat/record.py printed after asking the library (its categories come from three Unicode versions, see
//! tools/gen_unicode.py; one string in 2000 showed the change from 0.23.2, this shows all of it).

mod common;

use infer_core::unicode::{is_mark_nonspacing, is_other, is_punctuation, nfd};

/// One mark of every combining class but 0, in class order (record.py's MARKS).
const MARKS: [u32; 55] = [
    0x0334, 0x16FF0, 0x093C, 0x3099, 0x094D, 0x05B0, 0x05B1, 0x05B2, 0x05B3, 0x05B4, 0x05B5, 0x05B6, 0x05B7, 0x05B8, 0x05B9, 0x05BB, 0x05BC, 0x05BD,
    0x05BF, 0x05C1, 0x05C2, 0xFB1E, 0x064B, 0x064C, 0x064D, 0x0618, 0x0619, 0x061A, 0x0651, 0x0652, 0x0670, 0x0711, 0x0C55, 0x0C56, 0x0E38, 0x0E48,
    0x0EB8, 0x0EC8, 0x0F71, 0x0F72, 0x0F74, 0x0321, 0x1DCE, 0x031B, 0x302A, 0x0316, 0x059A, 0x302E, 0x1D16D, 0x05AE, 0x0300, 0x0315, 0x035C, 0x035D,
    0x0345,
];

#[test]
fn every_code_point_as_hf_tokenizers() {
    let punct = |c: char| c.is_ascii_punctuation() || is_punctuation(c);
    let gone = |c: char| !matches!(c, '\t' | '\n' | '\r') && (c == '\0' || c == '\u{fffd}' || is_other(c));
    let mut bytes: Vec<u8> = ('\0'..=char::MAX).map(|c| punct(c) as u8 + 2 * gone(c) as u8 + 4 * is_mark_nonspacing(c) as u8).collect();
    let n = |bit: u8| bytes.iter().filter(|b| **b & bit != 0).count();
    let counts = (n(1), n(2), n(4));
    let whole: Vec<String> = ('\0'..=char::MAX).map(|c| (c, nfd([c]))).filter(|(c, d)| d[..] != [*c]).map(|(_, d)| d.into_iter().collect()).collect();
    let mut pairs: Vec<String> = Vec::new();
    let marks = MARKS.map(|m| char::from_u32(m).unwrap());
    let (low, high) = (marks[0], marks[marks.len() - 1]);
    let moves: Vec<char> = ('\0'..=char::MAX).filter(|&c| nfd(['a', high, c, low]) == ['a', low, c, high]).collect();
    for m in marks {
        for &c in &moves {
            pairs.push(nfd(['a', c, m]).into_iter().collect());
            pairs.push(nfd(['a', m, c]).into_iter().collect());
        }
    }
    bytes.extend(whole.join("\n").bytes());
    bytes.extend(pairs.join("\n").bytes());
    assert_eq!((counts, whole.len(), pairs.len(), common::sha256_hex(&bytes).as_str()), ((864, 137681, 1567), 13253, 102630, "84e6c989a2076a3fa827aeabbd06f746f11a13e7703f13204ffe0126c6bd01c8"));
}
