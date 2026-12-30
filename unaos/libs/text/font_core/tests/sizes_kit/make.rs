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

// ---- FONTSIZE (LEDGER SR10610): the fonts that cost the most a step. `sizes_work` counts them; the soft-float build times them.

/// A `GSUB` or `GPOS` of one script and one feature that names `lookups` lookups, every one the same table: `kind`, `flag`, and
/// `subs` times the one subtable.
pub fn layout(table: &'static [u8; 4], script: &[u8; 4], feature: &[u8; 4], lookups: u16, kind: u16, flag: u16, subs: u16, st: &[u8]) -> Table {
    let ids: Vec<u16> = (0..lookups).collect();
    layout_ids(table, script, feature, &ids, lookups, kind, flag, subs, st)
}
/// The same for any list of lookup numbers, over `count` lookups that are there.
#[allow(clippy::too_many_arguments)]
pub fn layout_ids(table: &'static [u8; 4], script: &[u8; 4], feature: &[u8; 4], ids: &[u16], count: u16, kind: u16, flag: u16, subs: u16, st: &[u8]) -> Table {
    let scripts = [w(&[1]), script.to_vec(), w(&[8, 4, 0, 0, 0xFFFF, 1, 0])].concat();
    let list = [w(&[count]), w(&vec![2 + 2 * count; count as usize]), w(&[kind, flag, subs]), w(&vec![6 + 2 * subs; subs as usize]), st.to_vec()].concat();
    // The feature list last: only its own offsets are 16 bits from it.
    let at = 10 + scripts.len() as u16;
    let features = [w(&[1]), feature.to_vec(), w(&[8, 0, ids.len() as u16]), w(ids)].concat();
    if list.len() + (at as usize) < 65_536 {
        return (table, [w(&[1, 0, 10, at + list.len() as u16, at]), scripts, list, features].concat());
    }
    (table, [w(&[1, 0, 10, at, at + features.len() as u16]), scripts, features, list].concat())
}
/// A coverage of the glyphs `from..=to`, format 1: the deeper search.
pub fn cover(from: u16, to: u16) -> Vec<u8> {
    [w(&[1, to - from + 1]), w(&(from..=to).collect::<Vec<_>>())].concat()
}
/// Letters to glyphs 1, 2, 3 …: the basic Latin ones and Devanagari's.
pub fn letters() -> Table {
    cmap12(&[[65, 122, 1], [0x900, 0x97F, 60]])
}
/// `(name, font)`: glyph 1 is what costs.
pub fn costly_glyphs() -> Vec<(&'static str, Vec<u8>)> {
    let simple = |pts: &[(i16, i16, bool)]| {
        let n = pts.len();
        let mut out = w(&[1, 0, 0, 1, 1, n as u16 - 1, 0]);
        out.extend(pts.iter().map(|p| p.2 as u8));
        let mut last = 0i16;
        for p in pts {
            out.extend(p.0.wrapping_sub(last).to_be_bytes());
            last = p.0;
        }
        last = 0;
        for p in pts {
            out.extend(p.1.wrapping_sub(last).to_be_bytes());
            last = p.1;
        }
        out.resize(out.len().next_multiple_of(4), 0);
        out
    };
    let face = |em: u16, g: Vec<u8>, more: &[Table]| {
        let [a, b] = glyf(&triangle(), &g);
        sfnt_em(2, em, &[&[letters(), a, b], more].concat())
    };
    let line = |n: usize, f: &dyn Fn(usize) -> (i16, i16, bool)| simple(&(0..n).map(f).collect::<Vec<_>>());
    let gvar = |n: u16, tuples: u16, shared: bool| {
        // Every tuple reads its own size of bytes: all points, zero deltas in runs of 64.
        let run = vec![0x80 | 63u8; 2 * (n as usize + 4).div_ceil(64)];
        let (count, size) = (tuples | if shared { 0x8000 } else { 0 }, run.len() as u16);
        let numbers = if shared { [vec![0xFF, 0xFF], [vec![0x7Fu8], vec![0; 128]].concat().repeat(256)].concat() } else { Vec::new() };
        let heads = w(&[size, 0xA000, 0x4000]).repeat(tuples as usize);
        // 0xA000: an embedded peak, private numbers (0 = every point).
        let body = [vec![0], run[..run.len() - 1].to_vec()].concat();
        let mut v = [w(&[count, 4 + heads.len() as u16]), heads, numbers, body.repeat(tuples as usize)].concat();
        v.resize(v.len().next_multiple_of(4), 0);
        (b"gvar", [w(&[1, 0, 1, 0]), l(&[32]), w(&[2, 1]), l(&[32, 0, 0, v.len() as u32]), v].concat()) as Table
    };
    let composite = |n: usize| (0..n).flat_map(|k| w(&[if k + 1 < n { 0x22 } else { 2 }, 0, 0])).collect::<Vec<u8>>();
    let parts = |n: usize| [w(&[0xFFFF, 0, 0, 0, 0]), composite(n)].concat();
    let ops = |b: &[u8], n: usize| [vec![149, 149, 21], b.repeat(n), vec![14]].concat();
    let em1000 = |g: Vec<u8>| sfnt_em(2, 1000, &[letters(), cff(&[vec![14], g], &[], &[])]);
    vec![
        // The review's F2: tall edges in a box the font made 2,048 px high.
        ("tall-edges", face(16, line(33_000, &|k| ((k % 200) as i16, if k % 2 == 0 { -1023 } else { 1023 }, true)), &[])),
        ("everything", {
            let zigzag = |n| line(n, &|k| ((k % 200) as i16, if k % 2 == 0 { -1023 } else { 1023 }, true));
            let [a, b] = glyf(&zigzag(930), &zigzag(3740));
            sfnt_em(2, 16, &[letters(), a, b])
        }),
        ("tall-edges-few", face(16, line(700, &|k| ((k % 200) as i16, if k % 2 == 0 { -1023 } else { 1023 }, true)), &[])),
        ("wide-edges", face(16, line(2000, &|k| (if k % 2 == 0 { -1000 } else { 1000 }, (k % 70) as i16, true)), &[])),
        ("far-points", face(16, line(4500, &|k| (3000 + (k % 7) as i16, 3000 + (k % 5) as i16, true)), &[])),
        ("many-points", face(16, line(65_000, &|k| (3000 + (k % 7) as i16, 3000 + (k % 5) as i16, true)), &[])),
        ("flat-curves", face(16, line(3600, &|k| (if k % 4 < 2 { -160 } else { 160 }, 3, k % 2 == 0)), &[])),
        ("round-curves", face(16, line(3600, &|k| ([-160, -160, 160, 160][k % 4], [-80, 80, 80, -80][k % 4], k % 2 == 0)), &[])),
        ("large-box", face(16, line(4, &|k| ([-1000, -1000, 1000, 1000][k], [-1000, 1000, 1000, -1000][k], true)), &[])),
        ("deep-points", {
            let base = line(1000, &|k| ((k % 200) as i16, (k % 90) as i16, true));
            let one = |g: u16| [w(&[0xFFFF, 0, 0, 0, 0]), w(&[2, g, 0])].concat();
            let (mut g, mut ends) = (Vec::new(), vec![0u32, 0]);
            for k in 1..9u16 {
                g.extend(if k < 8 { one(k + 1) } else { base.clone() });
                ends.push(g.len() as u32);
            }
            sfnt_em(9, 16, &[letters(), (b"glyf", g), (b"loca", l(&ends))])
        }),
        ("components", face(16, parts(770), &[])),
        ("component-list", face(16, parts(700_000), &[])),
        ("tuples", face(16, line(700, &|k| ((k % 200) as i16, (k % 90) as i16, true)), &[fvar(), gvar(700, 200, false)])),
        // Advances out of `gvar`, past the budget of one (its many tuples, as no more than the phantom points are unpacked) and inside it.
        ("slow-advance", face(16, line(3000, &|k| ((k % 16) as i16, (k % 14) as i16, true)), &[fvar(), gvar(3000, 2300, false)])),
        ("advance", face(16, line(700, &|k| ((k % 16) as i16, (k % 14) as i16, true)), &[fvar(), gvar(700, 2, false)])),
        ("shared-numbers", face(16, line(4, &|k| ([0, 0, 9, 9][k], [0, 9, 9, 0][k], true)), &[fvar(), gvar(4, 0, true)])),
        ("charstring-numbers", em1000(ops(&[&[28u8, 1, 1].repeat(40)[..], &[18]].concat(), 1500))),
        ("charstring-curves", em1000(ops(&[[149u8; 48].to_vec(), vec![8]].concat(), 1500))),
    ]
}
/// Letters whose glyphs each cost near the most and leave a bitmap as large as there can be, so few stay in a cache: 95 glyphs at the
/// one place in `glyf`, each letter its own, in a box of `2 * x` by `2 * y` sixteenths of an em.
pub fn boxed(edges: usize, x: i16, y: i16) -> Vec<u8> {
    let (mut g, mut last) = (w(&[1, 0, 0, 1, 1, edges as u16 - 1, 0]), 0i16);
    g.extend(vec![1; edges]);
    let ys = (0..edges).map(|k| if k % 2 == 0 { -y } else { y });
    let xs = (0..edges).map(|k| if k % 4 < 2 { -x } else { x });
    for v in xs.chain([i16::MIN]).chain(ys) {
        if v == i16::MIN {
            last = 0;
            continue;
        }
        g.extend((v - last).to_be_bytes());
        last = v;
    }
    g.resize(g.len().next_multiple_of(4), 0);
    let len = g.len() as u32;
    // Every other glyph of the list has the bytes; the ones between end before they begin, and have none.
    let loca: Vec<u8> = (0..=190).flat_map(|k| l(&[if k % 2 == 1 { 0 } else { len }])).collect();
    let map: Vec<[u32; 3]> = (0..95).map(|k| [32 + k, 32 + k, 1 + 2 * (k % 94)]).collect();
    sfnt_em(190, 16, &[cmap12(&map), (b"glyf", g), (b"loca", loca)])
}
/// Ninety-four glyphs as dense as CJK's densest: thirty strokes that cross the em box, 22 points round each, half of them on curves, and
/// three `gvar` tuples that move every point. Without `HVAR` each advance is read from `gvar` too.
pub fn dense(with_hvar: bool) -> Vec<u8> {
    let (strokes, round) = (30i16, 22i16);
    let glyph = |nudge: i16| {
        let mut pts = Vec::new();
        for s in 0..strokes {
            let at = 30 + (s / 2) * 62 + nudge;
            for k in 0..round {
                let half = round / 2;
                let along = 20 + (if k < half { k } else { round - 1 - k }) * 96;
                let across = at + if k < half { 0 } else { 34 } + (k % 3) * 2;
                pts.push(if s % 2 == 0 { (along, across) } else { (across, along) });
            }
        }
        let mut g = [w(&[strokes as u16, 0, 0, 1000, 1000]), w(&(1..=strokes).map(|s| (s * round - 1) as u16).collect::<Vec<_>>()), w(&[0])].concat();
        g.extend((0..pts.len()).map(|k| (k % 2 == 0) as u8));
        for axis in [0, 1] {
            let mut last = 0i16;
            for p in &pts {
                let v = if axis == 0 { p.0 } else { p.1 };
                g.extend((v - last).to_be_bytes());
                last = v;
            }
        }
        g.resize(g.len().next_multiple_of(4), 0);
        g
    };
    let n = (strokes * round) as usize + 4;
    // All points, a byte for each move.
    let body = [vec![0], (0..2 * n).collect::<Vec<_>>().chunks(64).flat_map(|c| [vec![c.len() as u8 - 1], c.iter().map(|k| (k % 9) as u8).collect()].concat()).collect()].concat();
    let heads = w(&[body.len() as u16, 0xA000, 0x4000]).repeat(3);
    let mut var = [w(&[3, 4 + heads.len() as u16]), heads, body.repeat(3)].concat();
    var.resize(var.len().next_multiple_of(4), 0);
    let count = 95usize;
    let (mut glyf, mut loca) = (Vec::new(), vec![0u32, 0]);
    for k in 1..count as i16 {
        glyf.extend(glyph(k % 20));
        loca.push(glyf.len() as u32);
    }
    let at = 20 + 4 * (count as u32 + 1);
    let offs: Vec<u32> = (0..=count as u32).map(|k| k.saturating_sub(1) * var.len() as u32).collect();
    let gvar = [w(&[1, 0, 1, 0]), l(&[at]), w(&[count as u16, 1]), l(&[at]), l(&offs), var.repeat(count - 1)].concat();
    // Advances from `HVAR`, as the shipped CJK variable faces have it: one region, no change.
    let store = [w(&[1]), l(&[12]), w(&[1]), l(&[22]), w(&[1, 1, 0, 0x4000, 0x4000]), w(&[count as u16, 0, 1, 0]), vec![0; count]].concat();
    let hvar = [w(&[1, 0]), l(&[20, 0, 0, 0]), store].concat();
    let mut b = sfnt_em(count as u16, 1000, &[cmap12(&[[33, 126, 1]]), (b"glyf", glyf), (b"loca", l(&loca)), fvar(), (b"gvar", gvar), (if with_hvar { b"HVAR" } else { b"none" }, hvar)]);
    // One em wide, every one of them.
    let at = b.windows(4).position(|t| t == b"hmtx").unwrap();
    let hmtx = u32::from_be_bytes([b[at + 8], b[at + 9], b[at + 10], b[at + 11]]) as usize;
    b[hmtx..hmtx + 2].copy_from_slice(&w(&[1000]));
    b
}
/// `(name, font, text)`: what one shaping call costs the most.
pub fn costly_shaping() -> Vec<(&'static str, Vec<u8>, &'static str)> {
    let (latin, deva) = ("abcdefgh", "\u{915}\u{94D}\u{937}\u{924}");
    let face = |more: &[Table]| sfnt(200, &[&[letters()], more].concat());
    let gsub = |kind: u16, flag: u16, lookups: u16, subs: u16, st: Vec<u8>| face(&[layout(b"GSUB", b"DFLT", b"ccmp", lookups, kind, flag, subs, &st)]);
    let gpos = |kind: u16, subs: u16, st: Vec<u8>, more: &[Table]| face(&[&[layout(b"GPOS", b"DFLT", b"mark", 60, kind, 0, subs, &st)], more].concat());
    let other = cover(120, 199);
    let all = cover(1, 199);
    let gdef = |classes: &[u16], more: &[u16]| -> Table { (b"GDEF", [w(&[1, 2, 14, 0, 0, 0, if more.is_empty() { 0 } else { 14 + 2 * classes.len() as u16 }]), w(classes), w(more)].concat()) };
    let marks = [2, 1, 1, 199, 3];
    // Reverse chaining that never covers the letter; and that does, and looks for a glyph that is not there.
    let reverse = [w(&[1, 10, 0, 0, 0]), other.clone()].concat();
    let reverse_seek = [w(&[1, 14, 0, 1, 14 + all.len() as u16, 1, 5]), all.clone(), other.clone()].concat();
    let single = [w(&[1, 6, 1]), other.clone()].concat();
    let single_hit = [w(&[1, 6, 0]), all.clone()].concat();
    let multiple = [w(&[2, 0, 1, 8]), w(&[1, 8, 199]), w(&[8 + 398; 199]), w(&[1, 1]), all.clone()].concat();
    let multiple = { let mut m = multiple; let at = m.len() as u16 - 8 - all.len() as u16; m.drain(..8); m[2..4].copy_from_slice(&(at).to_be_bytes()); m };
    let ligatures = {
        let sets = 199usize;
        let set = 6 + 2 * sets as u16;
        let n = 2000u16;
        let body = [w(&[n]), w(&vec![2 + 2 * n; n as usize]), w(&[7, 2, 199])].concat();
        [w(&[1, set + body.len() as u16, sets as u16]), w(&vec![set; sets]), body, all.clone()].concat()
    };
    let nested = {
        let r = 200u16;
        [w(&[3, 1, r, 8 + 4 * r]), w(&[0, 0]).repeat(r as usize), all.clone()].concat()
    };
    let chain3 = [w(&[3, 1, 18, 1, 18, 1, 18 + all.len() as u16, 0, 0]), all.clone(), other.clone()].concat();
    let classes = {
        let cd = [w(&[2, 199]), (1..200u16).flat_map(|g| w(&[g, g, 1])).collect()].concat();
        let n = 2000u16;
        let set = [w(&[n]), w(&vec![2 + 2 * n; n as usize]), w(&[1, 1, 2, 7, 0, 0])].concat();
        let at = 16u16;
        let (c1, s1) = (at + all.len() as u16, at + all.len() as u16 + cd.len() as u16);
        [w(&[2, at, c1, c1, c1, 2, 0, s1]), all.clone(), cd, set].concat()
    };
    let store = {
        const R: u16 = 60;
        const AXES: u16 = 64;
        let regions = [w(&[AXES, R]), w(&[0xC000, 0x3000, 0x4000]).repeat(1), vec![0; 6 * (AXES as usize * R as usize - 1)]].concat();
        let data = [w(&[1, 0, R]), w(&(0..R).collect::<Vec<_>>()), vec![1; R as usize]].concat();
        [w(&[1]), l(&[12]), w(&[1]), l(&[12 + regions.len() as u32]), regions, data].concat()
    };
    let gdef_store: Table = (b"GDEF", [w(&[1, 3, 0, 0, 0, 0, 0]), l(&[18]), store].concat());
    let device = [w(&[1, 16, 0xF0, 14 + 8, 22, 22, 22, 0]), w(&[0, 0, 0])].concat();
    let device = { let mut d = device; d.clear(); d.extend([w(&[1, 20, 0xF0, 14, 14, 14, 14, 0, 0, 0x8000]), all.clone()].concat()); d };
    let pair = [w(&[1, 10, 4, 0, 0]), other.clone()].concat();
    let mark_base = [w(&[1, 12, 12, 1, 12, 12]), all.clone()].concat();
    let cursive = {
        let at = 6 + 4 * 199u16;
        [w(&[1, at + 6, 199]), w(&[at, at]).repeat(199), w(&[1, 5, 5]), all.clone()].concat()
    };
    let kern: Table = {
        let pairs: Vec<u8> = (1..200u16).flat_map(|g| w(&[g, 0, 1])).collect();
        let one = |n: u16| [w(&[0, 14 + 6 * 199, 1, n, 0, 0, 0]), pairs.clone()].concat();
        (b"kern", [w(&[0, 64]), one(199).repeat(64)].concat())
    };
    let gone: Vec<u16> = (1000..=u16::MAX).collect();
    vec![
        ("reverse-subtables", gsub(8, 0, 200, 30_000, reverse), latin),
        ("reverse-seeks", gsub(8, 0, 200, 10_000, reverse_seek), latin),
        ("single-misses", gsub(1, 0, 200, 30_000, single), latin),
        ("single-hits", gsub(1, 0, 30_000, 1, single_hit.clone()), latin),
        ("single-hits-filtered", face(&[layout(b"GSUB", b"DFLT", b"ccmp", 30_000, 1, 0x10, 1, &single_hit), gdef(&marks, &[1, 1, 0, 8, 1, 2, 1, 2])]), latin),
        ("multiple-by-one", gsub(2, 0, 30_000, 1, multiple), latin),
        ("ligatures", gsub(4, 0, 200, 2000, ligatures), latin),
        ("nested", gsub(5, 0, 200, 100, nested), latin),
        ("chained", gsub(6, 0, 200, 10_000, chain3), latin),
        ("class-rules", gsub(6, 0, 200, 2000, classes), latin),
        ("pairs", gpos(2, 30_000, pair, &[]), latin),
        ("devices", gpos(1, 1, device, &[fvar(), gdef_store]), latin),
        ("marks-and-marks", gpos(4, 1000, mark_base, &[gdef(&marks, &[])]), latin),
        ("cursive", gpos(3, 1, cursive, &[]), latin),
        ("kern-tables", face(&[kern]), latin),
        ("absent-lookups", face(&[layout_ids(b"GSUB", b"dev2", b"blwf", &gone, 1, 1, 0, 1, &single_hit)]), deva),
        ("consonant-rules", face(&[layout(b"GSUB", b"dev2", b"blwf", 200, 1, 0, 30_000, &[w(&[1, 6, 1]), other].concat())]), deva),
    ]
}
/// Faces that cost the most to open and to ask for their names and characters.
pub fn costly_faces() -> Vec<(&'static str, Vec<u8>)> {
    let many_tables = {
        let good = sfnt(2, &[letters()]);
        let n = 60_000u16;
        // The good directory, its offsets moved past fifty thousand records of no table.
        let real = u16::from_be_bytes([good[4], good[5]]) as usize;
        let by = 16 * (n as usize - real);
        let mut dir = [good[..4].to_vec(), w(&[n, 0, 0, 0])].concat();
        for k in 0..real {
            let r = &good[12 + 16 * k..28 + 16 * k];
            let off = u32::from_be_bytes([r[8], r[9], r[10], r[11]]) + by as u32;
            dir.extend([&r[..8], &l(&[off]), &r[12..16]].concat());
        }
        dir.extend(vec![0; by]);
        [dir, good[12 + 16 * real..].to_vec()].concat()
    };
    let many_cmaps = sfnt(2, &[(b"cmap", [w(&[0, 60_000]), [w(&[9, 9]), l(&[4])].concat().repeat(60_000)].concat())]);
    let many_axes = sfnt(2, &[letters(), (b"fvar", [w(&[1, 0, 16, 2, 3000, 20, 0, 0]), [b"none".to_vec(), l(&[0, 0, 0]), w(&[0, 0])].concat().repeat(3000)].concat())]);
    let long_map = sfnt(2, &[letters(), fvar(), (b"avar", [w(&[1, 0, 0, 1, 60_000]), w(&[0xC000, 0xC000]).repeat(60_000)].concat())]);
    let long_dict = sfnt_em(2, 1000, &[letters(), cff(&[vec![14], vec![14]], &[], &[30, 0x1E, 0x99, 0xFF].repeat(100_000))]);
    let all_codes = sfnt(2, &[cmap12(&vec![[0, 0x10_FFFF, 1]; 5000])]);
    vec![("many-tables", many_tables), ("many-cmaps", many_cmaps), ("many-axes", many_axes), ("long-axis-map", long_map), ("long-dict", long_dict), ("all-characters", all_codes)]
}
