// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A phone's photo (HEIC, HEIF, AVIF) as a thumbnail (THUMB-HEIC, LEDGER SR1680), over demux_core's ONE reader of its
//! boxes, read where they lie: a few KB of boxes and the bytes of the pictures wanted, never the file.
//!
//! 1. **The small picture the phone stored** (an item that refers to the photo by `thmb`), when it covers the box as the
//!    photo is shown there and has the photo's shape within 2 %, turned as the photo is. It is the FINAL answer, said by
//!    its own name ([`Thumb::Stored`]): it can be older than an edited photo, and the photo itself costs a hundred times
//!    as much (the seat's ruling).
//! 2. Else **the photo**, a tile at a time: each is decoded ([`Host::still`]), added into the small canvas and dropped, so
//!    one tile and the canvas are held, never the picture; the bytes are those of the whole made small. What its `clap` leaves out is not decoded.
//!
//! A photo cut, turned or mirrored by `clap`, `irot` and `imir` (HEIF-IMIR SR1698) is shown as they say, as Facet shows it.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use demux_core::heif::{self, Heif, Item, ItemKind, Nclx, Transform, View};

use crate::picture::{BESIDE, boxed, same_shape};
use crate::read::Counted;
use crate::{Caps, Host, Rgba, Thumb, Why, scale};

/// The first bytes that say what a file is: every `ftyp` a phone writes fits.
pub(crate) const FTYP: u64 = 64;

/// What a decoder holds a pixel at most, its picture as RGBA included (the film's measured figure, `poster.rs`).
const PIXEL: u64 = 24;

/// The pieces a tile's bytes may lie in, over all the tiles (SR2086): a phone writes each in one.
const PIECES: usize = 16;

pub(crate) fn is(head: &[u8]) -> bool {
    heif::is_heic(head) || heif::is_avif(head)
}

fn why(e: demux_core::Error) -> Why {
    if matches!(e, demux_core::Error::TooBig { .. }) { Why::TooLarge } else { Why::Unreadable }
}

/// What of the stored picture is shown ([`heif::View`], the ONE reading Facet's decode uses too).
fn view(w: u32, h: u32, t: &[Transform]) -> Result<View, Why> {
    View::of(w, h, t).ok_or(Why::Unreadable)
}

/// The size `v` has in the box, as stored.
fn fit(v: &View, caps: &Caps) -> (u32, u32) {
    let (w, h) = v.shown();
    v.turned(scale::fitted(w, h, caps.box_w, caps.box_h))
}

/// What a picture says of its colours beside a profile: its code points (primaries, transfer), and its brightest light in nits.
#[derive(Clone, Copy, Default)]
struct Says {
    codes: Option<(u16, u16)>,
    max_cll: Option<u16>,
}

fn says(i: &Item) -> Says {
    Says { codes: i.nclx.map(|n| (n.colour_primaries, n.transfer_characteristics)), max_cll: i.max_cll }
}

impl Says {
    /// Its own, and what it leaves out as `of` says it.
    fn or(self, of: Says) -> Says {
        Says { codes: self.codes.or(of.codes), max_cll: self.max_cll.or(of.max_cll) }
    }
}

/// What the photo `of` says of its colours: its own, else its first tile's.
fn stated(h: &Heif, of: &Item) -> Says {
    says(of).or(of.dimg.first().and_then(|&t| h.item(t)).map(says).unwrap_or_default())
}

/// `p`, the whole of `v` at any size and as stored, made into the box upright and in sRGB. The photo's profile is its
/// stored small picture's too; without one, `says` is what was said of what was decoded (HEIF-NCLX-WIDE SR1788; a PQ or HLG
/// one is brought into the screen's range, HEIF-HDR-TONE SR1830).
fn upright(v: &View, p: Rgba, h: &Heif, says: Says, caps: &Caps) -> Result<Rgba, Why> {
    let img = pixel_core::Image {
        width: p.w,
        height: p.h,
        rgba: p.rgba,
        frames: None,
        loop_count: None,
        orientation: v.orientation(),
        icc: h.icc.clone(),
        text: Vec::new(),
    };
    match boxed(&img, (v.w, v.h), caps)? {
        Thumb::Still { mut pic, .. } => {
            if let Some((primaries, transfer)) = says.codes.filter(|_| h.icc.is_none()) {
                if !icc_core::hdr_to_srgb(primaries, transfer, says.max_cll, &mut pic.rgba) {
                    if let Some(t) = icc_core::code_points_to_srgb(primaries, transfer) {
                        t.apply_rgba(&mut pic.rgba);
                    }
                }
            }
            Ok(pic)
        }
        _ => Err(Why::Unreadable),
    }
}

/// The view made small as its pieces come, in any order: the exact area average of yuv_core's `box_rows` (the same sum of
/// overlaps, divided and rounded once), which wants its picture whole. Output column `c` of `dw` covers `[c * w, (c + 1) *
/// w)` and source column `x` covers `[x * dw, (x + 1) * dw)`; rows likewise.
struct Canvas {
    v: View,
    dw: u64,
    dh: u64,
    sum: Vec<[u64; 4]>,
}

/// The output columns (or rows) of `n` that source ones `from..to` of `len` fall in: `(source, how many, output, weight of
/// each)`, a run of whole ones or one's share of the two it lies across.
fn overlaps(from: u64, to: u64, len: u64, n: u64, mut f: impl FnMut(u64, u64, u64, u64)) {
    let (mut x, mut c) = (from, from * n / len);
    while x < to {
        let edge = (c + 1) * len;
        let whole = (edge / n).min(to);
        if whole > x {
            f(x, whole - x, c, n);
            x = whole;
        }
        if x < to && x * n < edge {
            f(x, 1, c, edge - x * n);
            f(x, 1, c + 1, (x + 1) * n - edge);
            x += 1;
        }
        c += 1;
    }
}

impl Canvas {
    fn new(v: View, caps: &Caps) -> Result<Canvas, Why> {
        if v.w > 65536 || v.h > 65536 {
            return Err(Why::TooLarge); // `box_rows`' own bound: 255 x w x h stays far below 2^64
        }
        let (dw, dh) = fit(&v, caps);
        if dw == 0 || dh == 0 {
            return Err(Why::Unreadable);
        }
        Ok(Canvas { v, dw: dw as u64, dh: dh as u64, sum: vec![[0; 4]; dw as usize * dh as usize] })
    }
    /// The part of the view that `w x h` at `(x, y)` of the stored picture covers, in its own coordinates.
    fn part(&self, x: u64, y: u64, w: u32, h: u32) -> Option<[u64; 4]> {
        let cut = |at: u64, n: u32, from: u32, len: u32| {
            let (a, b) = (at.max(from as u64), (at + n as u64).min(from as u64 + len as u64));
            (a < b).then(|| (a - at, b - at))
        };
        let ((x0, x1), (y0, y1)) = (cut(x, w, self.v.x, self.v.w)?, cut(y, h, self.v.y, self.v.h)?);
        Some([x0, x1, y0, y1])
    }
    fn add(&mut self, p: &Rgba, x: u64, y: u64) {
        let Some([x0, x1, y0, y1]) = self.part(x, y, p.w, p.h) else { return };
        // From the piece's own places to the view's.
        let (vx, vy) = (x + x0 - self.v.x as u64, y + y0 - self.v.y as u64);
        let (px, _) = p.rgba.as_chunks::<4>();
        let mut row = vec![[0u64; 4]; self.dw as usize];
        let (sum, dw) = (&mut self.sum, self.dw);
        overlaps(vy, vy + y1 - y0, self.v.h as u64, self.dh, |at, n, out, wy| {
            row.fill([0; 4]);
            for r in at..at + n {
                let line = &px[((r - vy + y0) * p.w as u64) as usize..][x0 as usize..x1 as usize];
                overlaps(vx, vx + x1 - x0, self.v.w as u64, dw, |at, n, out, wx| {
                    let mut t = [0u32; 4]; // at most 65536 of 255: under 2^24
                    for q in &line[(at - vx) as usize..(at - vx + n) as usize] {
                        for k in 0..4 {
                            t[k] += q[k] as u32;
                        }
                    }
                    for k in 0..4 {
                        row[out as usize][k] += t[k] as u64 * wx;
                    }
                });
            }
            for (o, r) in sum[(out * dw) as usize..].iter_mut().zip(&row) {
                for k in 0..4 {
                    o[k] += r[k] * wy;
                }
            }
        });
    }
    fn done(self) -> Rgba {
        let d = self.v.w as u64 * self.v.h as u64;
        let rgba = self.sum.iter().flatten().map(|&t| ((t + d / 2) / d) as u8).collect();
        Rgba { w: self.dw as u32, h: self.dh as u32, rgba }
    }
}

/// The photo of `h`, and its grid where it is made of tiles.
fn photo<'a>(src: &Counted, h: &'a Heif) -> Result<(&'a Item, Option<heif::Grid>), Why> {
    let of = h.item(h.primary).ok_or(Why::Unreadable)?;
    match of.kind {
        ItemKind::Grid => Ok((of, Some(heif::parse_grid(&h.data_at(src, of, 64).map_err(why)?).map_err(why)?))),
        ItemKind::Hvc1 | ItemKind::Av01 => Ok((of, None)),
        _ => Err(Why::NoPicture),
    }
}

/// The photo's size as stored, where its boxes say it.
fn stored_size(of: &Item, grid: Option<heif::Grid>) -> Option<(u32, u32)> {
    grid.map(|g| (g.width, g.height)).or(of.ispe)
}

/// THUMB-GLANCE (LEDGER SR1831): the photo's size as it is shown, from its boxes alone.
pub(crate) fn size(src: &Counted, caps: &Caps) -> Option<(u32, u32)> {
    let h = heif::parse_heif_at(src, caps.head).ok()?;
    let (of, grid) = photo(src, &h).ok()?;
    let (w, ht) = stored_size(of, grid)?;
    view(w, ht, &of.transforms).ok().map(|v| v.shown())
}

/// The photo `src` shows.
pub(crate) fn make(src: &Arc<Counted>, caps: &Caps, host: &mut dyn Host) -> Result<Thumb, Why> {
    let h = heif::parse_heif_at(&**src, caps.head).map_err(why)?;
    let (of, grid) = photo(src, &h)?;
    if let Some((w, ht)) = stored_size(of, grid) {
        let v = view(w, ht, &of.transforms)?;
        if let Some(pic) = stored(src, &h, v, caps, host) {
            return Ok(Thumb::Stored { pic, of: Some(v.shown()) });
        }
    }
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    let (pic, shown) = match grid {
        Some(g) => tiles(src, &h, of, g, caps, host)?,
        None => {
            let (w, ht) = of.ispe.ok_or(Why::Unreadable)?;
            room(caps, 0, w, ht, bytes_of(of), host)?;
            let mut says = says(of);
            let p = decode(src, &h, of, None, &mut says, caps, host)?;
            let v = view(p.w, p.h, &of.transforms)?;
            let mut c = Canvas::new(v, caps)?;
            c.add(&p, 0, 0);
            (upright(&v, c.done(), &h, says, caps)?, v.shown())
        }
    };
    Ok(Thumb::Still { pic, length_ns: None, of: Some(shown) })
}

/// The photo's own small picture, if one will do for `v`: the least of them.
fn stored(src: &Arc<Counted>, h: &Heif, v: View, caps: &Caps, host: &mut dyn Host) -> Option<Rgba> {
    let fit = fit(&v, caps);
    let does = |s: (u32, u32)| s.0 >= fit.0 && s.1 >= fit.1 && same_shape(s, (v.w, v.h));
    let small = h.refs.iter().filter(|r| &r.kind == b"thmb" && r.to.contains(&h.primary)).filter_map(|r| h.item(r.from));
    let small = small.filter(|i| i.id != h.primary && matches!(i.kind, ItemKind::Hvc1 | ItemKind::Av01) && i.ispe.is_some_and(does));
    let small = small.min_by_key(|i| i.ispe.map(|s| s.0 as u64 * s.1 as u64))?;
    let (w, ht) = small.ispe?;
    room(caps, 0, w, ht, bytes_of(small), host).ok()?;
    let mut says = says(small).or(h.item(h.primary).map(|of| stated(h, of)).unwrap_or_default());
    let p = decode(src, h, small, None, &mut says, caps, host).ok()?;
    if does((p.w, p.h)) { upright(&v, p, h, says, caps).ok() } else { None }
}

/// The grid `g` of `of`, tile by tile.
fn tiles(src: &Arc<Counted>, h: &Heif, of: &Item, g: heif::Grid, caps: &Caps, host: &mut dyn Host) -> Result<(Rgba, (u32, u32)), Why> {
    let v = view(g.width, g.height, &of.transforms)?;
    if of.dimg.len() as u64 != g.rows as u64 * g.columns as u64 {
        return Err(Why::Unreadable);
    }
    let all: Vec<&Item> = of.dimg.iter().map(|&i| h.item(i)).collect::<Option<_>>().ok_or(Why::Unreadable)?;
    // HEIF 6.6.2.3.1: every tile of one size, and together they cover the picture.
    let (w, ht) = all[0].ispe.ok_or(Why::Unreadable)?;
    if (w as u64 * g.columns as u64) < g.width as u64 || (ht as u64 * g.rows as u64) < g.height as u64 {
        return Err(Why::Unreadable);
    }
    let mut c = Canvas::new(v, caps)?;
    let place = |i: usize| ((i as u64 % g.columns as u64) * w as u64, (i as u64 / g.columns as u64) * ht as u64);
    // SR2086: one tile may be named for all of them, so they are counted together before any is read.
    let seen = (0..all.len()).map(place).filter(|&(x, y)| c.part(x, y, w, ht).is_some()).count() as u64;
    let pieces: usize = all.iter().map(|i| i.extents.as_ref().map_or(0, |e| e.len())).sum();
    if (w as u64 * ht as u64).saturating_mul(seen) > caps.tiled_pixels || pieces > all.len() * PIECES {
        return Err(Why::TooLarge);
    }
    room(caps, c.sum.len() as u64 * 32, w, ht, all.iter().map(|i| bytes_of(i)).max().unwrap_or(0), host)?;
    let mut says = stated(h, of);
    for (i, tile) in all.into_iter().enumerate() {
        let (x, y) = place(i);
        if c.part(x, y, w, ht).is_none() {
            continue;
        }
        let p = decode(src, h, tile, of.nclx, &mut says, caps, host)?;
        if (p.w, p.h) != (w, ht) {
            return Err(Why::Unreadable);
        }
        c.add(&p, x, y);
    }
    Ok((upright(&v, c.done(), h, says, caps)?, v.shown()))
}

fn bytes_of(i: &Item) -> u64 {
    i.extents.iter().flatten().map(|e| e.1 as u64).sum()
}

/// Say what decoding `w x h` from `len` bytes will hold beside `more`; refused past what any picture may.
fn room(caps: &Caps, more: u64, w: u32, h: u32, len: u64, host: &mut dyn Host) -> Result<(), Why> {
    let n = (w as u64 * h as u64).saturating_mul(PIXEL).saturating_add(len).saturating_add(more + BESIDE);
    if n > caps.picture_peak() {
        return Err(Why::TooLarge);
    }
    host.hold(n);
    Ok(())
}

/// One coded picture: its bytes read (stopping if the face said so), then the face's decoder. HEIF-STREAM-COLOUR (LEDGER
/// SR1834): where neither a profile nor a `colr` says the photo's colours, what the coded picture itself states is `says`.
fn decode(src: &Arc<Counted>, h: &Heif, item: &Item, colour: Option<Nclx>, says: &mut Says, caps: &Caps, host: &mut dyn Host) -> Result<Rgba, Why> {
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    let data = h.data_at(&**src, item, caps.max_file).map_err(why)?;
    let p = host.still(item, colour, &data).ok_or(Why::NoPicture)?;
    if says.codes.is_none() && h.icc.is_none() {
        says.codes = host.colours(item, &data);
    }
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    if p.w == 0 || p.h == 0 || p.rgba.len() as u64 != p.w as u64 * p.h as u64 * 4 { Err(Why::Unreadable) } else { Ok(p) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use demux_core::heif::Clap;

    /// A clap before or after a turn cuts what a person sees, whichever way the stored picture lies: checked against the
    /// same steps on the pixels themselves.
    #[test]
    fn thumbheic_views() {
        let (w, h) = (24u32, 16u32);
        let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 0, 255]).collect();
        let clap = |cw, ch, ho| Transform::Clap(Clap { width: (cw, 1), height: (ch, 1), horiz_off: (ho, 1), vert_off: (1, 1) });
        for a in 0..4u8 {
            for t in [
                vec![Transform::Irot(a), clap(8, 6, 2)],
                vec![clap(20, 10, -1), Transform::Irot(a), clap(6, 4, 1), Transform::Irot(1)],
                vec![Transform::Imir(a & 1), Transform::Irot(a), clap(8, 6, 2)],
                vec![Transform::Irot(a), Transform::Imir(0), clap(8, 6, 1), Transform::Irot(3)],
                vec![Transform::Irot(a), Transform::Imir(1), clap(8, 6, 1), Transform::Imir(0), clap(4, 4, 0)],
            ] {
                let mut want = (w, h, px.clone());
                for s in &t {
                    match s {
                        Transform::Irot(a) => want = pixel_core::orient_rgba(want.0, want.1, &want.2, [1, 8, 3, 6][*a as usize]),
                        Transform::Clap(c) => {
                            let (x, y, cw, ch) = c.rect(want.0, want.1).unwrap();
                            let row = |r: u32| ((r * want.0 + x) * 4) as usize..((r * want.0 + x + cw) * 4) as usize;
                            want = (cw, ch, (y..y + ch).flat_map(|r| want.2[row(r)].to_vec()).collect());
                        }
                        // The words of the standard on the pixels: 0 top for bottom, 1 left for right.
                        Transform::Imir(m) => {
                            let (w, h) = (want.0 as usize, want.1 as usize);
                            let at = |x: usize, y: usize| if *m == 0 { (x, h - 1 - y) } else { (w - 1 - x, y) };
                            want.2 = (0..w * h).flat_map(|i| { let (x, y) = at(i % w, i / w); want.2[(y * w + x) * 4..][..4].to_vec() }).collect();
                        }
                    }
                }
                let v = view(w, h, &t).unwrap();
                let mut c = Canvas::new(v, &Caps::HOST).unwrap();
                // In four pieces, the last first.
                for (x, y) in [(12, 8), (0, 8), (12, 0), (0, 0)] {
                    let rgba = (y..y + 8).flat_map(|r| px[((r * w + x) * 4) as usize..((r * w + x + 12) * 4) as usize].to_vec()).collect();
                    c.add(&Rgba { w: 12, h: 8, rgba }, x as u64, y as u64);
                }
                let none = Heif { brands: vec![], primary: 1, items: vec![], refs: vec![], icc: None };
                let got = upright(&v, c.done(), &none, Says::default(), &Caps::HOST).unwrap();
                assert_eq!((got.w, got.h, got.rgba), want, "{t:?}");
            }
        }
    }

    /// SR2086: a tile named many times is asked for its pieces as many times, so the pieces are counted first.
    #[test]
    fn sizes_a_grids_pieces_are_counted() {
        struct Blind;
        impl Host for Blind {
            fn video(&mut self, _: &demux_core::Track) -> Option<alloc::boxed::Box<dyn crate::FirstPicture>> {
                None
            }
            fn still(&mut self, _: &Item, _: Option<Nclx>, _: &[u8]) -> Option<Rgba> {
                None
            }
            fn bare_audio(&mut self, _: Arc<dyn demux_core::ReadAt>) -> alloc::boxed::Box<dyn audio_core::io::Read> {
                unreachable!()
            }
        }
        let item = |kind, side, extents, dimg| Item { id: 2, kind, extents: Ok(extents), hvcc: None, av1c: None, pixi: None, icc: false, ispe: Some((side, side)), nclx: None, max_cll: None, transforms: vec![], dimg };
        let of = |pieces: usize| {
            let own = Item { id: 1, ..item(ItemKind::Grid, 4096, vec![], vec![2; 256 * 256]) };
            let h = Heif { brands: vec![], primary: 1, items: vec![own, item(ItemKind::Hvc1, 16, vec![(0, 0); pieces], vec![])], refs: vec![], icc: None };
            let src = Counted::new(Arc::new(vec![0u8; 16]), 1 << 20, Arc::default());
            let g = heif::Grid { rows: 256, columns: 256, width: 4096, height: 4096 };
            tiles(&src, &h, &h.items[0], g, &Caps::HOST, &mut Blind).map(|_| ())
        };
        assert_eq!(of(16), Err(Why::NoPicture), "sixteen pieces a tile are read");
        assert_eq!(of(17), Err(Why::TooLarge));
    }

    /// Whatever the pieces and the ratio, the bytes are those of THE box scaler over the whole picture.
    #[test]
    fn thumbheic_pieces_are_the_one_scaler() {
        let (w, h) = (692u32, 520u32);
        let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, (i / w % 256) as u8, (i * 7 % 253) as u8, 255]).collect();
        let cut = |x: u32, y: u32, cw: u32, ch: u32| -> Vec<u8> { (y..y + ch).flat_map(|r| px[((r * w + x) * 4) as usize..((r * w + x + cw) * 4) as usize].to_vec()).collect() };
        for (v, tw, th) in [
            (View { x: 0, y: 0, w, h, mirror: false, turn: 0 }, 173, 130),
            (View { x: 3, y: 2, w: 640, h: 490, mirror: false, turn: 0 }, 173, 130),
            (View { x: 101, y: 57, w: 331, h: 333, mirror: false, turn: 0 }, 346, 104),
            (View { x: 5, y: 9, w: 77, h: 500, mirror: false, turn: 0 }, 4, 5),
            (View { x: 200, y: 200, w: 30, h: 20, mirror: false, turn: 0 }, 692, 520),
        ] {
            let mut c = Canvas::new(v, &Caps::HOST).unwrap();
            for ty in 0..h / th {
                for tx in 0..w / tw {
                    c.add(&Rgba { w: tw, h: th, rgba: cut(tx * tw, ty * th, tw, th) }, (tx * tw) as u64, (ty * th) as u64);
                }
            }
            let want = scale::into_box(v.w, v.h, &cut(v.x, v.y, v.w, v.h), 160, 120).unwrap();
            assert!(c.done() == want, "{v:?}");
        }
    }
}
