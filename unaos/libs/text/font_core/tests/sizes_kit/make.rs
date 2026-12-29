// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Fonts from bytes, for `sizes_font` and `sizes_fuzz`: the smallest files that reach a reader.

#![allow(dead_code)]

pub type Table = (&'static [u8; 4], Vec<u8>);

pub fn w(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
pub fn l(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
/// A font of `n` glyphs, 16 units to the em, over the tables given.
pub fn sfnt(n: u16, more: &[Table]) -> Vec<u8> {
    sfnt_em(n, 16, more)
}
pub fn sfnt_em(n: u16, em: u16, more: &[Table]) -> Vec<u8> {
    let head = [l(&[0x1_0000, 0, 0, 0x5F0F_3CF5]), w(&[0, em]), vec![0; 30], w(&[1, 0])].concat();
    let hhea = [vec![0; 34], w(&[1])].concat();
    let mut t: Vec<Table> = vec![(b"head", head), (b"maxp", [l(&[0x1_0000]), w(&[n])].concat()), (b"hhea", hhea), (b"hmtx", vec![0; 4 + 2 * n as usize])];
    t.extend(more.iter().cloned());
    let mut dir = [l(&[0x1_0000]), w(&[t.len() as u16, 0, 0, 0])].concat();
    let mut at = 12 + 16 * t.len();
    let mut body = Vec::new();
    for (k, d) in &t {
        dir.extend([&k[..], &l(&[0, at as u32, d.len() as u32])].concat());
        at += d.len();
        body.extend(d);
    }
    [dir, body].concat()
}
/// A cmap of one format 12 subtable over `groups` (from, to, first glyph).
pub fn cmap12(groups: &[[u32; 3]]) -> Table {
    let n = groups.len() as u32;
    let sub = [w(&[12, 0]), l(&[16 + 12 * n, 0, n]), l(&groups.concat())].concat();
    (b"cmap", [w(&[0, 1, 3, 10]), l(&[12]), sub].concat())
}
/// One variation axis, `wght` 100 to 900, 400 by default.
pub fn fvar() -> Table {
    (b"fvar", [w(&[1, 0, 16, 2, 1, 20, 0, 0]), b"wght".to_vec(), l(&[100 << 16, 400 << 16, 900 << 16]), w(&[0, 256])].concat())
}
/// Glyph 1 is `g`; glyph 0 is `zero`.
pub fn glyf(zero: &[u8], g: &[u8]) -> [Table; 2] {
    let ends = [0, zero.len() as u32, (zero.len() + g.len()) as u32];
    [(b"glyf", [zero, g].concat()), (b"loca", l(&ends))]
}
/// A triangle of 14 units.
pub fn triangle() -> Vec<u8> {
    [w(&[1, 0, 0, 14, 14, 2, 0]), vec![0x37, 0x37, 0x37], vec![1, 13, 0], vec![1, 0, 13], vec![0]].concat()
}

/// A CFF INDEX.
fn index(items: &[Vec<u8>]) -> Vec<u8> {
    if items.is_empty() {
        return w(&[0]);
    }
    let mut at = 1u32;
    let mut off = vec![at];
    for i in items {
        at += i.len() as u32;
        off.push(at);
    }
    [w(&[items.len() as u16]), vec![4], l(&off), items.concat()].concat()
}
/// A `CFF ` table (1,000 units to the em) of the charstrings and global subroutines given.
pub fn cff(glyphs: &[Vec<u8>], gsubrs: &[Vec<u8>], private: &[u8]) -> Table {
    let num = |v: usize| [vec![29], l(&[v as u32])].concat();
    let front = [vec![1, 0, 4, 4], index(&[b"F".to_vec()])].concat();
    let back = [w(&[0]), index(gsubrs)].concat();
    let top = |cs: usize, p: usize| index(&[[num(cs), vec![17], num(private.len()), num(p), vec![18]].concat()]);
    let cs = front.len() + top(0, 0).len() + back.len();
    let glyphs = index(glyphs);
    (b"CFF ", [front, top(cs, cs + glyphs.len()), back, glyphs, private.to_vec()].concat())
}
/// 96 horizontal stems, ten units apart: as many as a hint mask holds.
pub fn stems() -> Vec<u8> {
    [[149, 144].repeat(24), vec![18]].concat().repeat(4)
}

fn crypt(d: &[u8], mut r: u16) -> Vec<u8> {
    let plain = [&[b'x'; 4], d].concat();
    plain
        .iter()
        .map(|&p| {
            let c = p ^ (r >> 8) as u8;
            r = (c as u16).wrapping_add(r).wrapping_mul(52845).wrapping_add(22719);
            c
        })
        .collect()
}
/// A Type 1 program; `edit` changes its private part before that is enciphered.
pub fn type1(edit: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let entry = |head: &str, cs: &[u8], tail: &str| {
        let c = crypt(cs, 4330);
        [format!("{head} {} RD ", c.len()).into_bytes(), c, format!(" {tail}\n").into_bytes()].concat()
    };
    // Numbers are 139 + v. hsbw 13, rmoveto 21, rlineto 5, rrcurveto 8, closepath 9, callsubr 10, return 11, endchar 14.
    let mut p = [
        b"dup /Private 8 dict dup begin /lenIV 4 def /Subrs 2 array\n".to_vec(),
        entry("dup 0", &[189, 189, 5, 11], "NP"),
        entry("dup 1", &[139, 10, 100, 139, 5, 11], "NP"),
        b"ND 2 index /CharStrings 3 dict dup begin\n".to_vec(),
        entry("/.notdef", &[139, 239, 13, 14], "ND"),
        entry("/A", &[139, 239, 13, 149, 149, 21, 140, 10, 149, 159, 169, 129, 149, 139, 8, 9, 14], "ND"),
        entry("/Aacute", &[139, 239, 13, 139, 149, 159, 204, 204, 12, 6, 14], "ND"),
        b"end end\n".to_vec(),
    ]
    .concat();
    edit(&mut p);
    let clear = b"%!PS-AdobeFont-1.0: F\n/FontName /F def\n/FontMatrix [0.001 0 0 0.001 0 0] readonly def\n/Encoding 256 array\ndup 65 /A put\nreadonly def\ncurrentfile eexec\n";
    [clear.to_vec(), crypt(&p, 55665)].concat()
}
