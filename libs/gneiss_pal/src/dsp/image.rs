// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Still images — a thin re-export of `pixel_core` (unaos/libs/media/pixel_core, PIXELCORE / SR25):
//! PNG (and APNG, animated), JPEG (baseline + progressive), GIF (animated), BMP, QOI and WebP (lossless,
//! lossy through vp8_core — VP8CORE / SR40 — and animated, ANIMWEBP / SR44), written from the
//! specifications, the same code the kernel's Facet viewer runs. `decode` sniffs the format; anything it
//! refuses is `Error::Unsupported` / `Error::UnknownFormat` and the caller decides what to fall back to.

pub use pixel_core::{
    Error, Format, Frame, Image, MAX_DIM, MAX_PIXELS, blend_nonpremult, decode, decode_bmp, decode_gif, decode_jpeg, decode_png,
    decode_qoi, decode_webp, sniff,
};
/// NLE5 (SR204): pixel_core's PNG writer (APPRES B398 / SHOTZIP), the one Stria's editor export encodes with.
pub use pixel_core::png::encode::{PngError, encode_rgba}; pub use pixel_core::facts_of; // ADOPTPNG (SR405): the ONE header reader, the PNG export's per-frame readback

/// HEVCHEIC (SR220): is this an HEIF still that may hold HEVC images (brand `heic` / `heix`, or `mif1` without AVIF)?
/// demux_core's own answer ([`demux_core::heif::is_heic`]).
#[cfg(feature = "hevc")]
pub use demux_core::heif::is_heic;

/// HEIFONE (SR303): is this an AVIF still (brand `avif`)? demux_core's own answer ([`demux_core::heif::is_avif`]).
#[cfg(feature = "av1")]
pub use demux_core::heif::is_avif;

/// HEVCHEIC (SR220) / HEIFONE (SR303): decode an HEIF still — HEIC or AVIF. demux_core's HEIF reader finds the primary
/// item; each coded image decodes through its codec's core: `hvc1` through hevc_core (one IDR access unit; 8-bit 4:2:0
/// intra, 8- and 10-bit; the `hevc` feature) and the ONE YCbCr->RGB conversion, [`super::video::Frame::to_rgba_colour`]
/// (COLOURONE SR328: the `colr` nclx's matrix and range, else BT.601 with the stream's VUI range; an unspecified matrix
/// is BT.601, the stills convention; a 10-bit picture converts from its 16-bit samples); `av01` through av1_core (`decode_item_planes`, the `av1` feature) and the AV1 face's conversion,
/// `av1_core::image::planes_to_rgba` with bilinear chroma (the one `dsp::video::av1` uses: any matrix,
/// range, depth and subsampling; so an AVIF still's pixels are av1_core's own). A `grid` item's tiles are composited
/// row-major into its canvas and cut to the grid's output size, then the primary item's `clap`, `irot` and
/// `imir` apply as `heif::View` reads them (HEIF-IMIR SR1698). Refused by name: a primary item that is not
/// `hvc1` / `av01` / `grid`, a codec whose feature this build lacks, and whatever the codec core refuses. The returned
/// image has `orientation` 1.
#[cfg(any(feature = "hevc", feature = "av1"))]
pub fn decode_heif(bytes: &[u8]) -> Result<Image, Error> {
    super::room::turns(Error::OutOfMemory, || heif_once(bytes, super::room::host()))
}

/// [`decode_heif`] in the room its caller states (SR10773): never more than `room`, and less where the picture's size allows less.
#[cfg(any(feature = "hevc", feature = "av1"))]
pub fn decode_heif_within(bytes: &[u8], room: budget_core::Budget) -> Result<Image, Error> {
    heif_once(bytes, room)
}

/// CODECSIZE (SR10637): [`decode_heif`] for a caller who may go away: soon after `asker` has it ends with [`GONE`].
#[cfg(any(feature = "hevc", feature = "av1"))]
pub fn decode_heif_until(bytes: &[u8], asker: &std::sync::Arc<super::room::Asker>) -> Result<Image, Error> {
    super::room::until(asker, || decode_heif(bytes))
}

/// The answer to a caller who went away.
pub const GONE: Error = Error::Unsupported("heif: stopped, nobody waits for it");

/// A refusal that is a whole sentence, for a person: Facet shows it as it stands (SR10760).
pub const ODD_PARTS: &str = "This picture is very large, and UnaOS cannot make the parts it is stored in smaller yet.";

/// One go of [`decode_heif`].
#[cfg(any(feature = "hevc", feature = "av1"))]
fn heif_once(bytes: &[u8], host: budget_core::Budget) -> Result<Image, Error> {
    use demux_core::heif::{self, ItemKind};
    let h = heif::parse_heif(bytes).map_err(heic_demux_err)?;
    let primary = h.item(h.primary).ok_or(Error::Malformed("heif: primary item missing"))?;
    let mut room = still_room(host, primary.ispe, 1, (0, 0));
    // by how much the picture is made smaller, and its whole size
    let (mut by, mut full) = (1, None);
    let (mut w, mut ht, mut rgba) = match primary.kind {
        ItemKind::Hvc1 | ItemKind::Av01 => heif_tile(&h, bytes, primary, None, &mut room)?,
        ItemKind::Grid => {
            let g = heif::parse_grid(&h.data(bytes, primary).map_err(heic_demux_err)?).map_err(heic_demux_err)?;
            // READFIX (SR10755): a grid past MAX_PIXELS, up to four times that (a phone's 200 Mpx), is made at half its size, tile by
            // tile: `by` is 2. Its tiles are no larger than ever, and its shown size is what is made.
            by = if g.width as u64 * g.height as u64 > MAX_PIXELS as u64 { 2 } else { 1 };
            full = Some((g.width, g.height));
            if g.width.max(g.height) > MAX_DIM {
                return Err(Error::TooLarge);
            }
            heic_dims(g.width.div_ceil(by), g.height.div_ceil(by))?;
            if primary.dimg.len() != (g.rows * g.columns) as usize {
                return Err(Error::Malformed("heif: grid tile count is not rows x columns"));
            }
            let (gw, gh) = (g.width.div_ceil(by) as usize, g.height.div_ceil(by) as usize);
            // one room for the whole grid: a tile listed again is paid for again
            let one = h.item(primary.dimg.first().copied().unwrap_or(0)).and_then(|t| t.ispe).unwrap_or((512, 512));
            room = still_room(host, Some((g.width, g.height)), primary.dimg.len() as u64, one);
            // HEVCJOIN (SR10778): the canvas is asked of the room before it is made
            if (gw * gh * 4) as u64 > room.max_bytes {
                return Err(Error::TooLarge);
            }
            room = room.less((gw * gh * 4) as u64);
            let mut canvas = Vec::new();
            canvas.try_reserve_exact(gw * gh * 4).map_err(|_| Error::OutOfMemory)?;
            canvas.resize(gw * gh * 4, 0);
            // READFIX (SR10760): the items by their numbers, the first of a number first: there may be 65,536 tiles to find among as many
            let mut by_id = Vec::new();
            by_id.try_reserve_exact(h.items.len()).map_err(|_| Error::OutOfMemory)?;
            by_id.extend(h.items.iter().enumerate().map(|(i, t)| (t.id, i)));
            by_id.sort_unstable();
            let mut size: Option<(u32, u32)> = None;
            for (i, &id) in primary.dimg.iter().enumerate() {
                let (col, row) = (i % g.columns as usize, i / g.columns as usize);
                // READFIX (SR10752): a tile that begins at the picture's edge or past it shows nothing, and is not decoded
                if size.is_some_and(|(tw, th)| col as u64 * tw as u64 >= g.width as u64 || row as u64 * th as u64 >= g.height as u64) {
                    continue;
                }
                let found = by_id.get(by_id.partition_point(|e| e.0 < id)).filter(|e| e.0 == id);
                let tile = found.map(|e| &h.items[e.1]).ok_or(Error::Malformed("heif: grid tile item missing"))?;
                if !matches!(tile.kind, ItemKind::Hvc1 | ItemKind::Av01) {
                    return Err(Error::Unsupported("heif: grid tile is not an hvc1 / av01 item"));
                }
                let (tw, th, px) = heif_tile(&h, bytes, tile, primary.nclx, &mut room)?;
                if *size.get_or_insert((tw, th)) != (tw, th) {
                    return Err(Error::Malformed("heif: grid tiles differ in size"));
                }
                if (tw * g.columns) < g.width || (th * g.rows) < g.height {
                    return Err(Error::Malformed("heif: grid tiles do not cover the output"));
                }
                let (tw, th, px) = if by == 1 { (tw as usize, th as usize, px) } else { halved(tw as usize, th as usize, px)? };
                let (x0, y0) = (col * tw, row * th);
                for row in 0..th.min(gh.saturating_sub(y0)) {
                    let n = tw.min(gw.saturating_sub(x0)) * 4;
                    let d = ((y0 + row) * gw + x0) * 4;
                    canvas[d..d + n].copy_from_slice(&px[row * tw * 4..row * tw * 4 + n]);
                }
            }
            (gw as u32, gh as u32, canvas)
        }
        ItemKind::Exif => return Err(Error::Malformed("heif: the primary item is Exif metadata")),
        ItemKind::Other(k) => {
            return Err(Error::Unsupported(match &k {
                b"jpeg" => "heif: the primary item is jpeg",
                b"iovl" => "heif: the primary item is an iovl overlay",
                b"iden" => "heif: the primary item is an iden derivation",
                _ => "heif: the primary item type has no decoder",
            }));
        }
    };
    // HEIF-IMIR (SR1698) over SR10755's half size (DECJOIN SR2235): the file speaks of the whole picture's pixels, so its rectangle is read there and
    // then halved: from the pixel its corner lies in, and a half pixel at its end is a whole one.
    let (fw, fh) = full.unwrap_or((w, ht));
    let v = heif::View::of(fw, fh, &primary.transforms).ok_or(Error::Malformed("heif: clap outside the image"))?;
    let (x, y) = (v.x / by, v.y / by);
    let (cw, ch) = (v.w.div_ceil(by).min(w - x), v.h.div_ceil(by).min(ht - y));
    if (x, y, cw, ch) != (0, 0, w, ht) {
        let mut out = Vec::new();
        out.try_reserve_exact(cw as usize * ch as usize * 4).map_err(|_| Error::OutOfMemory)?;
        for row in y..y + ch {
            let o = (row as usize * w as usize + x as usize) * 4;
            out.extend_from_slice(&rgba[o..o + cw as usize * 4]);
        }
        (w, ht, rgba) = (cw, ch, out);
    }
    // HEIF-NCLX-WIDE (LEDGER SR1788): colours stated by code points, where no profile states them (a profile is the
    // caller's to run); the photo's own, else its first tile's.
    let tile = primary.dimg.first().and_then(|&t| h.item(t));
    let says = primary.nclx.or_else(|| tile?.nclx).map(|n| (n.colour_primaries, n.transfer_characteristics));
    // HEIF-STREAM-COLOUR (LEDGER SR1834): where no box says anything, what the first coded picture states of itself.
    let coded = || {
        let i = if primary.kind == ItemKind::Grid { tile? } else { primary };
        coded_colours(i, &h.data(bytes, i).ok()?).map(|c| (c.0, c.1))
    };
    if let Some((primaries, transfer)) = if h.icc.is_some() { None } else { says.or_else(coded) } {
        // HEIF-HDR-TONE (LEDGER SR1830): PQ and HLG into the screen's range, by the brightest light the photo states.
        if !icc_core::hdr_to_srgb(primaries, transfer, primary.max_cll.or_else(|| tile?.max_cll), &mut rgba) {
            if let Some(t) = icc_core::code_points_to_srgb(primaries, transfer) {
                t.apply_rgba(&mut rgba);
            }
        }
    }
    let mut img = Image { width: w, height: ht, rgba, frames: None, loop_count: None, orientation: v.orientation(), icc: h.icc, text: Vec::new() };
    img.apply_orientation(); // back to 1
    Ok(img)
}

/// READFIX (SR10755): a tile at half its size, each pixel the mean of four, in the tile's own buffer.
#[cfg(any(feature = "hevc", feature = "av1"))]
fn halved(tw: usize, th: usize, mut px: Vec<u8>) -> Result<(usize, usize, Vec<u8>), Error> {
    if tw % 2 != 0 || th % 2 != 0 {
        return Err(Error::Unsupported(ODD_PARTS)); // its neighbours would share a pixel
    }
    let (w, h) = (tw / 2, th / 2);
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let i = (2 * y * tw + 2 * x) * 4 + c;
                let sum = px[i] as u16 + px[i + 4] as u16 + px[i + tw * 4] as u16 + px[i + tw * 4 + 4] as u16;
                px[(y * w + x) * 4 + c] = ((sum + 2) / 4) as u8; // never past what is still to be read
            }
        }
    }
    px.truncate(w * h * 4);
    Ok((w, h, px))
}

/// The words of a core's refusal that a person reads: without the tag of a ledger row behind them.
#[cfg(any(feature = "hevc", feature = "av1"))]
fn plain(s: &'static str) -> &'static str {
    let tag = |t: &str| t.strip_suffix(')').is_some_and(|t| t.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-'));
    s.rsplit_once(" (").filter(|(_, t)| tag(t)).map_or(s, |(words, _)| words)
}

/// SR10636, SR10637: what an HEIF still may make, hold and do, from the size its container states (`None`: as many pixels as any
/// still here), over `host`'s room. An `ispe` is the size of the picture that is shown, so a stream whose frames are
/// larger is refused before one is made. The work is three times one HEVC picture's with every tool on, with a row and a column of
/// `tile`s past the edge, and one small picture's for each tile; a file that needs more is refused. A caller who may go away has
/// [`decode_heif_until`]. DECJOIN (SR2234): av1_core here has no budget, so AV1's own bytes and work are not asked: of an AVIF only the
/// canvas, the tiles listed and the bytes put together are.
#[cfg(any(feature = "hevc", feature = "av1"))]
fn still_room(host: budget_core::Budget, stated: Option<(u32, u32)>, tiles: u64, tile: (u32, u32)) -> budget_core::Budget {
    const MOST: u64 = MAX_PIXELS as u64;
    let stated = stated.filter(|&(w, h)| w != 0 && h != 0);
    let pixels = stated.map_or(MOST, |(w, h)| w as u64 * h as u64).min(MOST);
    let host = host.with_output(pixels).with_bytes(host.max_bytes.min(48 * pixels + (64 << 20)));
    #[cfg(feature = "hevc")]
    let host = {
        let past = |a: u32, t: u32| a as u64 + t.min(a.max(1024)) as u64;
        let coded = stated.map_or(MOST, |(w, h)| past(w, tile.0).saturating_mul(past(h, tile.1))).min(4 * MOST);
        // a grid made at half its size (SR10755) has one picture's: a third more than the largest whole one, not four times
        let times = if stated.is_some_and(|(w, h)| w as u64 * h as u64 > MOST) { 1 } else { 3 };
        host.with_work(times * hevc_core::picture_work(8192, (coded / 8192) as u32 + 1) + tiles * hevc_core::picture_work(64, 64))
    };
    #[cfg(not(feature = "hevc"))]
    let _ = (tiles, tile);
    host
}

/// `room` for one item: the size its own box says, be it a tile that reaches past a small grid or one of a large grid (SR2114, SR10760); an
/// HEVC picture reaches `past` what it shows by a coding tree block. The bytes are 48 a pixel of it, and `beside`.
#[cfg(feature = "hevc")]
fn item_room(room: &budget_core::Budget, ispe: Option<(u32, u32)>, past: u64, beside: u64) -> budget_core::Budget {
    ispe.filter(|&(w, _)| w != 0).map_or(*room, |(w, h)| {
        // MAX_PIXELS is for what is shown, and `heic_dims` holds the box to it. A picture is coded in whole blocks: past it the stream has room up to
        // the next multiple of 64 a side, the largest smallest-coding-block there is, and none beside that (SR2114, SR10785, SR10789)
        let blocks = |a: u32| (a as u64).next_multiple_of(64);
        let most = blocks(w).saturating_mul(blocks(h)).max(MAX_PIXELS as u64);
        let n = (w as u64 + past).saturating_mul(h as u64 + past).min(most);
        room.with_output(n).with_bytes(room.max_bytes.min(n.saturating_mul(48).saturating_add(beside)))
    })
}

/// READFIX (SR10760): what is done with an item's bytes beside decoding them, each time it is listed: its extents put together, its
/// lengths gone through.
#[cfg(any(feature = "hevc", feature = "av1"))]
fn pay_for_bytes(item: &demux_core::heif::Item, room: &mut budget_core::Budget) -> Result<(), Error> {
    let mut pay = |n: u64| {
        room.max_work = room.max_work.checked_sub(n).ok_or(refused(budget_core::Refused::Work))?;
        Ok(())
    };
    let extents = item.extents.as_deref().unwrap_or(&[]);
    pay(16 * extents.len() as u64)?;
    let record = item.hvcc.as_ref().or(item.av1c.as_ref()).map_or(0, |r| r.len() as u64);
    pay(extents.iter().fold(record, |n, e| n.saturating_add(e.1 as u64)))
}

/// A good picture perhaps, and not for here: said so, never "malformed".
#[cfg(any(feature = "hevc", feature = "av1"))]
fn refused(r: budget_core::Refused) -> Error {
    use budget_core::Refused;
    match r {
        Refused::Output | Refused::Bytes => Error::TooLarge,
        Refused::Memory => Error::OutOfMemory,
        Refused::Work => Error::Unsupported("heif: too much work for its size"),
        Refused::Stopped => GONE,
    }
}

/// HEIFONE (SR303): one coded image item to straight RGBA through its codec's core — what [`decode_heif`]'s compositor
/// calls for a primary item and for every grid tile. `fallback` is the grid's `colr` for a tile that carries none.
#[cfg(any(feature = "hevc", feature = "av1"))]
fn heif_tile(
    h: &demux_core::heif::Heif,
    bytes: &[u8],
    item: &demux_core::heif::Item,
    fallback: Option<demux_core::heif::Nclx>,
    room: &mut budget_core::Budget,
) -> Result<(u32, u32, Vec<u8>), Error> {
    pay_for_bytes(item, room)?;
    item_pixels(item, &h.data(bytes, item).map_err(heic_demux_err)?, fallback, room)
}

/// HEIF-STREAM-COLOUR (LEDGER SR1834): the (primaries, transfer, matrix) of H.273 the coded picture `data` of `item` states in its
/// own headers: AV1's sequence header, HEVC's VUI. A `colr` box of any kind comes before it, as in Chromium (measured:
/// docs/dev/evidence/wave36-seat/matrixgrid/stream-colour.txt). `None`: it states none.
#[cfg(any(feature = "hevc", feature = "av1"))]
pub fn coded_colours(item: &demux_core::heif::Item, data: &[u8]) -> Option<(u16, u16, u16)> {
    use demux_core::heif::ItemKind;
    let (p, t, m) = match item.kind {
        #[cfg(feature = "av1")]
        ItemKind::Av01 => {
            let ((p, t, m, _), ..) = av1_core::image::stream_codes(item.av1c.as_deref().unwrap_or(&[]), data)?;
            (p, t, m)
        }
        #[cfg(feature = "hevc")]
        ItemKind::Hvc1 => vui_colours(item.hvcc.as_deref()?)?,
        _ => return None,
    };
    let _ = data;
    Some((p as u16, t as u16, m as u16))
}

#[cfg(feature = "hevc")]
fn vui_colours(hvcc: &[u8]) -> Option<(u8, u8, u8)> {
    use hevc_core::nal::{SPS_NUT, parse_hvcc, unescape};
    let c = parse_hvcc(hvcc).ok()?;
    let sps = c.units().find(|u| u.first().is_some_and(|b| b >> 1 & 0x3f == SPS_NUT))?;
    let mut rbsp = Vec::new();
    unescape(sps.get(2..)?, &mut rbsp);
    hevc_core::ps::parse_sps(&rbsp).ok()?.vui?.colour
}

/// THUMB-HEIC (SR1680): `item`, an `hvc1` or `av01` one, whose coded bytes are `data`, to straight RGBA: `(width, height,
/// rgba)`. None of its transforms are applied. thumb_core's (`Host::still`), in the host's room and that of the size its box says (SR2235).
#[cfg(any(feature = "hevc", feature = "av1"))]
pub fn decode_heif_item(item: &demux_core::heif::Item, data: &[u8], fallback: Option<demux_core::heif::Nclx>) -> Result<(u32, u32, Vec<u8>), Error> {
    super::room::turns(Error::OutOfMemory, || item_pixels(item, data, fallback, &mut still_room(super::room::host(), item.ispe, 1, (0, 0))))
}

/// [`decode_heif_item`] in `room`, whose work it uses up: a grid's tiles have one.
#[cfg(any(feature = "hevc", feature = "av1"))]
fn item_pixels(item: &demux_core::heif::Item, data: &[u8], fallback: Option<demux_core::heif::Nclx>, room: &mut budget_core::Budget) -> Result<(u32, u32, Vec<u8>), Error> {
    use demux_core::heif::ItemKind;
    let _ = &room; // AV1 alone does not ask it
    match item.kind {
        #[cfg(feature = "hevc")]
        ItemKind::Hvc1 => heic_tile(data, item, fallback, room),
        #[cfg(not(feature = "hevc"))]
        ItemKind::Hvc1 => Err(Error::Unsupported("heif: hvc1 needs gneiss_pal's hevc feature")),
        #[cfg(feature = "av1")]
        ItemKind::Av01 => avif_tile(data, item, fallback),
        #[cfg(not(feature = "av1"))]
        ItemKind::Av01 => Err(Error::Unsupported("heif: av01 needs gneiss_pal's av1 feature")),
        _ => Err(Error::Unsupported("heif: grid tile is not an hvc1 / av01 item")),
    }
}

/// HEIFONE (SR303): one `av01` item to straight RGBA: its fields forwarded to av1_core's `decode_item_planes` (the av1C
/// record's configOBUs, the layered-image pick and the container's nclx are av1_core's; HEIFONE-RETIRE SR318), then
/// `planes_to_rgba` with bilinear chroma — the pixels av1_core's retired `decode_avif` gave, byte for byte.
#[cfg(feature = "av1")]
fn avif_tile(
    data: &[u8],
    item: &demux_core::heif::Item,
    fallback: Option<demux_core::heif::Nclx>,
) -> Result<(u32, u32, Vec<u8>), Error> {
    use av1_core::image::{Filters, Upsampling, decode_item_planes, planes_to_rgba};
    let ispe = item.ispe.filter(|&(w, _)| w != 0);
    if let Some((w, ht)) = ispe {
        heic_dims(w, ht)?;
    }
    let nclx = item.nclx.or(fallback).map(|n| (n.colour_primaries, n.transfer_characteristics, n.matrix_coefficients, n.full_range));
    let p = decode_item_planes(data, item.av1c.as_deref(), ispe, nclx, Filters::default()).map_err(avif_err)?;
    heic_dims(p.width, p.height)?;
    let img = planes_to_rgba(&p, Upsampling::Bilinear);
    Ok((img.w, img.h, img.rgba))
}

#[cfg(feature = "av1")]
fn avif_err(e: av1_core::Error) -> Error {
    match e {
        av1_core::Error::Unsupported(s) => Error::Unsupported(plain(s)),
        av1_core::Error::Truncated => Error::Truncated,
        av1_core::Error::Invalid(s) => Error::Malformed(s),
    }
}

/// One `hvc1` item to straight RGBA: hevc_core decodes the one access unit (above 10 bits it refuses by name), then the
/// one `to_rgba_colour` with the item's `colr` (COLOURONE SR328). `fallback` is the grid's `colr` for a tile that carries none.
#[cfg(feature = "hevc")]
fn heic_tile(
    data: &[u8],
    item: &demux_core::heif::Item,
    fallback: Option<demux_core::heif::Nclx>,
    room: &mut budget_core::Budget,
) -> Result<(u32, u32, Vec<u8>), Error> {
    if let Some((w, ht)) = item.ispe {
        heic_dims(w, ht)?;
    }
    // SR10637: held to `room`, whose work it uses up
    let mut d = hevc_core::Decoder::new(item_room(room, item.ispe, 64, 1 << 20)); // COLOURONE422 (SR359): to_frame carries 4:2:2 / 4:4:4 and both depths; no 4:2:0-only opt-in
    let rec = item.hvcc.as_deref().ok_or(Error::Malformed("heic: hvc1 item has no hvcC"))?;
    let nclx = item.nclx.or(fallback);
    d.configure_hvcc(rec).map_err(heic_hevc_err)?;
    room.max_work = room.max_work.saturating_sub(d.work_done());
    d.decode_sample(data).map_err(heic_hevc_err)?;
    d.flush();
    if let Some(e) = d.take_lost() {
        return Err(heic_hevc_err(e));
    }
    room.max_work = room.max_work.saturating_sub(d.work_done());
    let mut frames = d.take_frames();
    if frames.len() != 1 {
        return Err(Error::Malformed("heic: an image item must decode to exactly one picture"));
    }
    let f = frames.remove(0);
    heic_dims(f.width, f.height)?;
    // COLOURONE (SR328): the colr's code points (H.273 values fit a byte; anything else reads as unspecified), else the
    // VUI's matrix (SR1834) and range; an unspecified matrix is BT.601 for a still (the HEIF / JPEG convention, libheif's), not video's size default.
    let code = |v: u16| u8::try_from(v).unwrap_or(2);
    let colour = demux_core::colour::Colour {
        primaries: nclx.map_or(2, |n| code(n.colour_primaries)),
        transfer: nclx.map_or(2, |n| code(n.transfer_characteristics)),
        matrix: match nclx.map_or_else(|| vui_colours(rec).map_or(2, |c| c.2), |n| code(n.matrix_coefficients)) {
            2 => 6,
            m => m,
        },
        full_range: Some(nclx.map_or(f.full_range, |n| n.full_range)),
        mastering: None,
        light: None,
    };
    let frame = super::video::h264::to_frame(f);
    Ok((frame.width, frame.height, frame.to_rgba_colour(Some(&colour), super::video::Chroma::Nearest)))
}

#[cfg(any(feature = "hevc", feature = "av1"))]
fn heic_dims(w: u32, h: u32) -> Result<(), Error> {
    if w == 0 || h == 0 {
        return Err(Error::Malformed("heic: zero image dimension"));
    }
    if w > MAX_DIM || h > MAX_DIM || w as u64 * h as u64 > MAX_PIXELS as u64 {
        return Err(Error::TooLarge);
    }
    Ok(())
}

#[cfg(any(feature = "hevc", feature = "av1"))]
fn heic_demux_err(e: demux_core::Error) -> Error {
    match e {
        demux_core::Error::Truncated => Error::Truncated,
        demux_core::Error::UnknownFormat => Error::UnknownFormat,
        demux_core::Error::Invalid(s) => Error::Malformed(s),
        demux_core::Error::Unsupported(s) => Error::Unsupported(s),
        demux_core::Error::Read(_) => Error::Truncated, // DEMUX-READ-SPANS (SR1423): a HEIC is opened from bytes in hand; a source fault reads as the input ending
        demux_core::Error::TooBig { .. } => Error::TooLarge,
    }
}

#[cfg(feature = "hevc")]
fn heic_hevc_err(e: hevc_core::Error) -> Error {
    match e {
        hevc_core::Error::Refused(r) => refused(r),
        hevc_core::Error::Truncated => Error::Truncated,
        hevc_core::Error::Invalid(s) => Error::Malformed(s),
        hevc_core::Error::Unsupported(s) => Error::Unsupported(plain(s)),
    }
}

/// HEVCHEIC (SR220) test fixture — the ONE copy, shared by this module's tests and Facet's: two hand-assembled HEVC
/// pictures (the bytes hevc_core's own test kit, `unaos/libs/media/hevc_core/tests/common`, writes for its decode.rs
/// KATs, embedded here) and HEIC files built around them with demux_core's HEIF writer. (a) FLAT: a 64x48 picture of
/// INTRA_DC coding units with no residual, 128 in every plane. (b) PCM: the same size, a 32x32 I_PCM block at (0,0)
/// holding Y = 7x + 3y, Cb = 40 + 3x + y, Cr = 200 - x - 2y (chroma 16x16), the rest predicted from it; deblocking off.
/// (c) MAIN10 (COLOURONE SR328): a 32x32 Main 10 picture, one 32x32 I_PCM coding unit at PcmBitDepth 10 / 10 holding the
/// flat 10-bit samples Y 515, Cb 600, Cr 400 (the bytes hevc_core's kit writes for `SpsCfg { width: 32, height: 32,
/// log2_ctb: 5, bit_depth: 10, pcm: Some((10, 10, 3, 5, true)) }`, `PpsCfg { init_qp: 26, deblocking_disabled: true }` and
/// `pcm_cu_bits(0, 5, 10, 10, ..)`; its VPS and PPS are [`VPS`] and [`PPS_PCM`] byte for byte). BT.601 limited at 10
/// bits is (87, 145, 176); the old 8-bit path (planes >> 2) gave (86, 145, 175).
#[cfg(feature = "hevc")]
#[doc(hidden)]
pub mod heic_kat {
    use demux_core::heif::build::{self, ItemSpec};

    pub const VPS: [u8; 23] = [
        0x40, 0x01, 0x0C, 0x01, 0xFF, 0xFF, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x3C, 0xAC, 0x09, 
    ];
    pub const SPS_FLAT: [u8; 27] = [
        0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x3C, 0xA0, 0x20, 0x83, 0x16, 0x5F, 0x92, 
        0x4C, 0x20, 0x80, 
    ];
    pub const PPS_FLAT: [u8; 6] = [
        0x44, 0x01, 0xC0, 0x71, 0x81, 0x12, 
    ];
    pub const SLICE_FLAT: [u8; 11] = [
        0x26, 0x01, 0xAF, 0x80, 0x26, 0x1D, 0x2D, 0x2C, 0xBD, 0x47, 0x30, 
    ];
    pub const SPS_PCM: [u8; 28] = [
        0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x3C, 0xA0, 0x20, 0x83, 0x16, 0x5F, 0x92, 
        0x4C, 0x5D, 0xEF, 0x04, 
    ];
    pub const PPS_PCM: [u8; 7] = [
        0x44, 0x01, 0xC0, 0x71, 0x81, 0xA4, 0x80, 
    ];
    pub const SLICE_PCM_HEAD: [u8; 5] = [
        0x26, 0x01, 0xAF, 0x86, 0x80, 
    ];
    pub const SLICE_PCM_TAIL: [u8; 6] = [
        0x29, 0x37, 0x0D, 0x3A, 0xE4, 0x98, 
    ];

    pub const SPS_MAIN10: [u8; 28] = [
        0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x3C, 0xA0, 0x42,
        0x08, 0x4D, 0x97, 0xEE, 0x4C, 0x66, 0x6F, 0x04,
    ];
    /// The MAIN10 slice: its head, the PCM samples packed 10 bits each (1024 Y, 256 Cb, 256 Cr), its tail.
    pub const SLICE_MAIN10_HEAD: [u8; 5] = [0x26, 0x01, 0xAF, 0x86, 0x80];
    pub const SLICE_MAIN10_TAIL: [u8; 2] = [0xFE, 0x80];
    pub const MAIN10_YCC: [u16; 3] = [515, 600, 400];

    pub fn pcm_y(x: usize, y: usize) -> u8 {
        (x * 7 + y * 3) as u8
    }
    pub fn pcm_cb(x: usize, y: usize) -> u8 {
        (40 + x * 3 + y) as u8
    }
    pub fn pcm_cr(x: usize, y: usize) -> u8 {
        (200 - x - 2 * y) as u8
    }

    /// The flat picture's hvcC (VPS, SPS, PPS).
    pub fn flat_hvcc() -> Vec<u8> {
        build::hvcc_record(&[&VPS, &SPS_FLAT, &PPS_FLAT])
    }
    pub fn pcm_hvcc() -> Vec<u8> {
        build::hvcc_record(&[&VPS, &SPS_PCM, &PPS_PCM])
    }
    /// The slice NAL of the PCM picture: its head, the 1536 raw PCM samples (Y 32x32, Cb 16x16, Cr 16x16), its tail.
    pub fn pcm_slice() -> Vec<u8> {
        let mut v = SLICE_PCM_HEAD.to_vec();
        v.extend((0..32 * 32).map(|i| pcm_y(i % 32, i / 32)));
        v.extend((0..16 * 16).map(|i| pcm_cb(i % 16, i / 16)));
        v.extend((0..16 * 16).map(|i| pcm_cr(i % 16, i / 16)));
        v.extend_from_slice(&SLICE_PCM_TAIL);
        v
    }
    /// One access unit, 4-byte length prefix (the hvcC writer's lengthSizeMinusOne is 3).
    pub fn access_unit(nal: &[u8]) -> Vec<u8> {
        let mut v = (nal.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(nal);
        v
    }
    /// An `hvc1` item of the flat (`pcm == false`) or PCM picture with `ispe` 64x48 and then `extra` properties.
    pub fn tile(pcm: bool, extra: Vec<Vec<u8>>) -> ItemSpec {
        let (rec, au) = if pcm { (pcm_hvcc(), access_unit(&pcm_slice())) } else { (flat_hvcc(), access_unit(&SLICE_FLAT)) };
        let mut props = vec![build::hvcc(&rec), build::ispe(64, 48)];
        props.extend(extra);
        ItemSpec { kind: *b"hvc1", data: au, props, ..Default::default() }
    }
    pub fn flat_heic() -> Vec<u8> {
        build::still(1, &[tile(false, vec![])])
    }
    pub fn pcm_heic() -> Vec<u8> {
        build::still(1, &[tile(true, vec![])])
    }
    /// The MAIN10 picture's hvcC, its depth bytes saying 10 bits (bitDepthLumaMinus8 = bitDepthChromaMinus8 = 2).
    pub fn main10_hvcc() -> Vec<u8> {
        let mut rec = build::hvcc_record(&[&VPS, &SPS_MAIN10, &PPS_PCM]);
        rec[17] = 0xFA;
        rec[18] = 0xFA;
        rec
    }
    /// The MAIN10 slice NAL (no emulation prevention is needed: no two zero bytes meet in it).
    pub fn main10_slice() -> Vec<u8> {
        let mut v = SLICE_MAIN10_HEAD.to_vec();
        let (mut acc, mut bits) = (0u32, 0u32);
        for (n, s) in [(32 * 32, MAIN10_YCC[0]), (16 * 16, MAIN10_YCC[1]), (16 * 16, MAIN10_YCC[2])] {
            for _ in 0..n {
                acc = (acc << 10) | s as u32;
                bits += 10;
                while bits >= 8 {
                    bits -= 8;
                    v.push((acc >> bits) as u8);
                }
            }
        }
        v.extend_from_slice(&SLICE_MAIN10_TAIL);
        v
    }
    pub fn main10_heic() -> Vec<u8> {
        let props = vec![build::hvcc(&main10_hvcc()), build::ispe(32, 32)];
        build::still(1, &[ItemSpec { kind: *b"hvc1", data: access_unit(&main10_slice()), props, ..Default::default() }])
    }
    /// COLOURONE (SR328): an `hvc1` video track of `n` IDR samples (each `au`, 40 ms apart) configured by `hvcc`, for the
    /// Player's and the editor's KATs over these pictures (the shape of Stria's `hevc_kat_track`).
    pub fn hvc1_track(hvcc: Vec<u8>, au: &[u8], w: u16, h: u16, n: usize) -> demux_core::build::MediaTrack {
        let mut spec = demux_core::build::TrackSpec::test_pattern(1, w, h, 25);
        spec.fourcc = *b"hvc1";
        spec.config_box = Some(*b"hvcC");
        spec.codec_id = "V_MPEGH/ISO/HEVC";
        spec.config = hvcc;
        spec.timescale = 1000;
        let samples = (0..n)
            .map(|i| demux_core::build::SampleSpec { data: au.to_vec(), dts: i as i64 * 40, pts: i as i64 * 40, duration: 40, keyframe: true })
            .collect();
        demux_core::build::MediaTrack { spec, samples }
    }
    /// A 2x2 grid (output 120x90 of the 128x96 canvas, ImageGrid in `idat`) of tiles flat, PCM / PCM, flat.
    pub fn grid_2x2_heic() -> Vec<u8> {
        let grid = ItemSpec {
            kind: *b"grid",
            data: build::grid_data(2, 2, 120, 90),
            props: vec![build::ispe(120, 90)],
            dimg: vec![2, 3, 4, 5],
            construction: 1,
        };
        build::still(1, &[grid, tile(false, vec![]), tile(true, vec![]), tile(true, vec![]), tile(false, vec![])])
    }
}

#[cfg(all(test, feature = "hevc"))]
mod heic_tests {
    use super::heic_kat::*;
    use super::*;
    use demux_core::heif::build::{self, ItemSpec};

    fn px(img: &Image, x: usize, y: usize) -> [u8; 4] {
        let o = (y * img.width as usize + x) * 4;
        img.rgba[o..o + 4].try_into().unwrap()
    }

    /// to_rgba of one (Y, Cb, Cr) sample, through the one conversion.
    fn rgb(y: u8, cb: u8, cr: u8) -> [u8; 4] {
        let f = super::super::video::Frame {
            width: 2,
            height: 2,
            pts_ns: 0,
            pixels: super::super::video::Pixels::I420 { y: vec![y; 4], u: vec![cb], v: vec![cr], y_stride: 2, uv_stride: 1 },
        };
        f.to_rgba()[..4].try_into().unwrap()
    }

    #[test]
    fn flat_heic_is_bt601_limited_grey() {
        assert!(is_heic(&flat_heic()));
        let img = decode_heif(&flat_heic()).unwrap();
        assert_eq!((img.width, img.height, img.orientation, img.frames.is_none()), (64, 48, 1, true));
        // Y = Cb = Cr = 128, limited range: (298 * 112 + 128) >> 8 = 130.
        assert!(img.rgba.chunks_exact(4).all(|p| p == [130, 130, 130, 255]));
        assert_eq!(rgb(128, 128, 128), [130, 130, 130, 255]);
    }

    #[test]
    fn pcm_heic_block_is_its_samples_through_to_rgba() {
        let img = decode_heif(&pcm_heic()).unwrap();
        assert_eq!((img.width, img.height), (64, 48));
        for y in 0..32 {
            for x in 0..32 {
                assert_eq!(px(&img, x, y), rgb(pcm_y(x, y), pcm_cb(x / 2, y / 2), pcm_cr(x / 2, y / 2)), "({x},{y})");
            }
        }
        // Below it the INTRA_ANGULAR26 block copies the PCM block's bottom row (hevc_core's decode.rs KAT).
        for y in 32..48 {
            for x in 0..16 {
                assert_eq!(px(&img, x, y), rgb(pcm_y(x, 31), pcm_cb(x / 2, 15), pcm_cr(x / 2, 15)), "({x},{y})");
            }
        }
    }

    #[test]
    fn grid_2x2_composites_row_major_and_cuts_to_the_output() {
        let flat = decode_heif(&flat_heic()).unwrap();
        let pcm = decode_heif(&pcm_heic()).unwrap();
        let g = decode_heif(&grid_2x2_heic()).unwrap();
        assert_eq!((g.width, g.height), (120, 90));
        for y in 0..90 {
            for x in 0..120 {
                let tile = if (x < 64) == (y < 48) { &flat } else { &pcm };
                assert_eq!(px(&g, x, y), px(tile, x % 64, y % 48), "({x},{y})");
            }
        }
    }

    #[test]
    fn clap_and_irot_apply_in_association_order() {
        let pcm = decode_heif(&pcm_heic()).unwrap();
        let clap = build::clap((56, 1), (40, 1), (0, 1), (0, 1));
        let c = decode_heif(&build::still(1, &[tile(true, vec![clap.clone()])])).unwrap();
        assert_eq!((c.width, c.height), (56, 40));
        assert_eq!(px(&c, 0, 0), px(&pcm, 4, 4));
        assert_eq!(px(&c, 55, 39), px(&pcm, 59, 43));
        // irot 1 = 90 degrees anticlockwise: stored (x, y) shows at (y, 63 - x).
        let r = decode_heif(&build::still(1, &[tile(true, vec![build::irot(1)])])).unwrap();
        assert_eq!((r.width, r.height, r.orientation), (48, 64, 1));
        for (x, y) in [(0, 0), (31, 0), (5, 17), (63, 47)] {
            assert_eq!(px(&r, y, 63 - x), px(&pcm, x, y));
        }
        // clap then irot: crop to 56x40 first, then rotate to 40x56.
        let cr = decode_heif(&build::still(1, &[tile(true, vec![clap, build::irot(1)])])).unwrap();
        assert_eq!((cr.width, cr.height), (40, 56));
        assert_eq!(px(&cr, 0, 55), px(&pcm, 4, 4));
    }

    /// HEIF-IMIR (SR1698): 0 exchanges top and bottom, 1 left and right, as Chromium 158 shows one picture with either.
    #[test]
    fn imir_mirrors() {
        let pcm = decode_heif(&pcm_heic()).unwrap();
        let of = |props: Vec<Vec<u8>>| decode_heif(&build::still(1, &[tile(true, props)])).unwrap();
        let (tb, lr) = (of(vec![build::imir(0)]), of(vec![build::imir(1)]));
        // A mirrored selfie held upright: the turn, then the mirror (associated in that order).
        let both = of(vec![build::irot(1), build::imir(1)]);
        assert_eq!((tb.width, tb.height, lr.width, lr.height, both.width, both.height), (64, 48, 64, 48, 48, 64));
        for (x, y) in [(0, 0), (31, 0), (5, 17), (63, 47)] {
            assert_eq!(px(&tb, x, 47 - y), px(&pcm, x, y));
            assert_eq!(px(&lr, 63 - x, y), px(&pcm, x, y));
            assert_eq!(px(&both, 47 - y, 63 - x), px(&pcm, x, y));
        }
    }

    #[test]
    fn colr_range_and_matrix() {
        // Full range converts directly (COLOURONE SR328, no remap into limited): Y 128 -> (256 * 128 + 128) >> 8 = 128.
        let full = decode_heif(&build::still(1, &[tile(false, vec![build::nclx(1, 13, 6, true)])])).unwrap();
        assert!(full.rgba.chunks_exact(4).all(|p| p == [128, 128, 128, 255]));
        let limited = decode_heif(&build::still(1, &[tile(false, vec![build::nclx(1, 13, 5, false)])])).unwrap();
        assert!(limited.rgba.chunks_exact(4).all(|p| p == [130, 130, 130, 255]));
        // BT.709 decodes now (HEVCHEIC-COLR): the PCM block's samples through to_rgba_colour's BT.709 limited table.
        let c709 = demux_core::colour::Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(false), mastering: None, light: None };
        let pcm = decode_heif(&pcm_heic()).unwrap();
        let bt709 = decode_heif(&build::still(1, &[tile(true, vec![build::nclx(1, 1, 1, false)])])).unwrap();
        for (x, y) in [(0, 0), (10, 10), (20, 6), (31, 31)] {
            assert_eq!(px(&bt709, x, y), rgb_colour(pcm_y(x, y), pcm_cb(x / 2, y / 2), pcm_cr(x / 2, y / 2), &c709), "({x},{y})");
        }
        // (10, 10): Y 100 Cb 60 Cr 185 is (200, 82, 0) in BT.709 and (189, 78, 0) in BT.601.
        assert_eq!((px(&bt709, 10, 10), px(&pcm, 10, 10)), ([200, 82, 0, 255], [189, 78, 0, 255]));
        // An unspecified matrix in a still is BT.601 (not video's size default).
        let unspec = decode_heif(&build::still(1, &[tile(true, vec![build::nclx(2, 2, 2, false)])])).unwrap();
        assert_eq!(unspec.rgba, pcm.rgba);
    }

    /// to_rgba_colour of one (Y, Cb, Cr) sample.
    fn rgb_colour(y: u8, cb: u8, cr: u8, c: &demux_core::colour::Colour) -> [u8; 4] {
        let f = super::super::video::Frame {
            width: 2,
            height: 2,
            pts_ns: 0,
            pixels: super::super::video::Pixels::I420 { y: vec![y; 4], u: vec![cb], v: vec![cr], y_stride: 2, uv_stride: 1 },
        };
        f.to_rgba_colour(Some(c), super::super::video::Chroma::Nearest)[..4].try_into().unwrap()
    }

    #[test]
    fn colourone_main10_heic_converts_its_ten_bit_samples() {
        // HEVCHEIC-MAIN10: no up-front refusal; BT.601 limited from Y 515 Cb 600 Cr 400 at 10 bits, not from the >> 2 planes.
        let img = decode_heif(&main10_heic()).unwrap();
        assert_eq!((img.width, img.height), (32, 32));
        assert!(img.rgba.chunks_exact(4).all(|p| p == [87, 145, 176, 255]), "{:?}", &img.rgba[..4]);
        assert_ne!(rgb(128, 150, 100), [87, 145, 176, 255]);
    }

    /// SR10755: a ledger tag is no word of a sentence; other brackets stay.
    #[test]
    fn a_refusal_has_no_ledger_tag() {
        assert_eq!(heic_hevc_err(hevc_core::Error::Unsupported("bit depth above 16 (HEVCREXT-TOOLS)")), Error::Unsupported("bit depth above 16"));
        assert_eq!(plain("chroma (4:4:4)"), "chroma (4:4:4)");
        assert_eq!(halved(3, 2, vec![0; 24]).err(), Some(Error::Unsupported(ODD_PARTS)));
    }

    #[test]
    fn refusals_are_named() {
        // A primary item no core decodes (HEIFONE SR303: av01 decodes now, through av1_core).
        let jpeg = ItemSpec { kind: *b"jpeg", data: vec![0], ..Default::default() };
        assert_eq!(decode_heif(&build::still(1, &[jpeg])), Err(Error::Unsupported("heif: the primary item is jpeg")));
        // A grid whose dimg count disagrees with rows x columns.
        let grid = ItemSpec { kind: *b"grid", data: build::grid_data(2, 2, 120, 90), dimg: vec![2], construction: 1, ..Default::default() };
        let e = decode_heif(&build::still(1, &[grid, tile(false, vec![])])).unwrap_err();
        assert_eq!(e, Error::Malformed("heif: grid tile count is not rows x columns"));
        // A grid claiming more than MAX_DIM is refused before any allocation.
        let grid = ItemSpec { kind: *b"grid", data: build::grid_data(1, 1, MAX_DIM + 1, 8), dimg: vec![2], construction: 1, ..Default::default() };
        assert_eq!(decode_heif(&build::still(1, &[grid, tile(false, vec![])])), Err(Error::TooLarge));
        // A cut access unit surfaces hevc_core's refusal (never a panic).
        let mut t = tile(false, vec![]);
        t.data = access_unit(&SLICE_FLAT[..4]);
        assert!(decode_heif(&build::still(1, &[t])).is_err());
        // Not a HEIF at all.
        assert!(decode_heif(b"\x89PNG\r\n\x1a\n").is_err());
    }
}

/// HEIFONE (SR303) test fixture — the ONE copy, shared by this module's tests and Facet's: the AV1 payloads (OBU
/// streams) of two public AVIF files from libavif's test data (the vectors av1_core's `tests/vectors.txt` fetches by
/// sha256): `white_1x1.avif` (1x1, profile 1 4:4:4, nclx 1/13/6 full range) and `extended_pixi.avif` (4x4, profile 0
/// 4:2:0, nclx 2/2/2 full range), each wrapped in an AVIF file by demux_core's HEIF writer.
#[cfg(feature = "av1")]
#[doc(hidden)]
pub mod avif_kat {
    use demux_core::heif::build::{self, ItemSpec};

    pub const WHITE_OBUS: [u8; 23] = [
        0x12, 0x00, 0x0A, 0x07, 0x38, 0x00, 0x06, 0x10, 0x10, 0xD0, 0x69, 0x32, 0x0A, 0x1F, 0xF0, 0x3F, 0xFF, 0xFF, 0xC4, 0x00,
        0x00, 0xAF, 0x70,
    ];
    pub const WHITE_AV1C: [u8; 4] = [0x81, 0x20, 0x00, 0x00];
    pub const PIXI_OBUS: [u8; 49] = [
        0x12, 0x00, 0x0A, 0x05, 0x18, 0x04, 0x7D, 0x81, 0x48, 0x32, 0x26, 0x17, 0xC0, 0x09, 0x24, 0x92, 0x44, 0x00, 0x4E, 0x42,
        0x9B, 0x26, 0x5F, 0x06, 0xA5, 0xE1, 0xCD, 0x5E, 0xE3, 0x9D, 0x5A, 0xEF, 0x91, 0x71, 0x5A, 0xD4, 0x17, 0x3A, 0xB2, 0x17,
        0xD1, 0x31, 0x85, 0x5B, 0x26, 0xF2, 0xEE, 0x9B, 0xD6,
    ];
    pub const PIXI_AV1C: [u8; 4] = [0x81, 0x00, 0x0D, 0x00];

    /// An `av01` item of the white 1x1 (`pixi4 == false`) or the 4x4 picture, its properties as the source file
    /// carries them (ispe, pixi, av1C, colr), then `extra`.
    pub fn tile(pixi4: bool, extra: Vec<Vec<u8>>) -> ItemSpec {
        let mut props = if pixi4 {
            vec![build::ispe(4, 4), build::pixi(&[8, 8, 8]), build::av1c(&PIXI_AV1C), build::nclx(2, 2, 2, true)]
        } else {
            vec![build::ispe(1, 1), build::pixi(&[8, 8, 8]), build::av1c(&WHITE_AV1C), build::nclx(1, 13, 6, true)]
        };
        props.extend(extra);
        let data = if pixi4 { PIXI_OBUS.to_vec() } else { WHITE_OBUS.to_vec() };
        ItemSpec { kind: *b"av01", data, props, ..Default::default() }
    }
    pub fn white_avif() -> Vec<u8> {
        build::avif(1, &[tile(false, vec![])])
    }
    pub fn pixi_avif() -> Vec<u8> {
        build::avif(1, &[tile(true, vec![])])
    }
    /// The 4x4 picture with a colour profile beside its `nclx` (HEIF-ICC SR1699).
    pub fn tagged_avif(icc: &[u8]) -> Vec<u8> {
        build::avif(1, &[tile(true, vec![build::prof(icc)])])
    }
    /// A 2x2 grid of the 4x4 tile (output 7x6 of the 8x8 canvas, ImageGrid in `idat`).
    pub fn grid_2x2_avif() -> Vec<u8> {
        let grid = ItemSpec {
            kind: *b"grid",
            data: build::grid_data(2, 2, 7, 6),
            props: vec![build::ispe(7, 6)],
            dimg: vec![2, 3, 4, 5],
            construction: 1,
        };
        build::avif(1, &[grid, tile(true, vec![]), tile(true, vec![]), tile(true, vec![]), tile(true, vec![])])
    }
}

#[cfg(all(test, feature = "av1"))]
mod avif_tests {
    use super::avif_kat::*;
    use super::*;
    use demux_core::heif::build;

    fn fnv(b: &[u8]) -> u64 {
        b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
    }

    fn px(img: &Image, x: usize, y: usize) -> [u8; 4] {
        let o = (y * img.width as usize + x) * 4;
        img.rgba[o..o + 4].try_into().unwrap()
    }

    /// FNV-1a 64 of the RGBA the OLD path (`av1_core::image::decode_avif`, av1_core's own item walk, retired by
    /// HEIFONE-RETIRE SR318) gave for the two KAT files, pinned before decode_heif existed.
    const WHITE_FNV: u64 = 0x2fa3_2458_7145_aacb;
    const PIXI_FNV: u64 = 0x0aca_7e31_0b81_f28e;

    #[test]
    fn avif_stills_are_av1_cores_own_pixels() {
        for (f, w, h, pin) in [(white_avif(), 1, 1, WHITE_FNV), (pixi_avif(), 4, 4, PIXI_FNV)] {
            assert!(is_avif(&f));
            let new = decode_heif(&f).unwrap();
            assert_eq!((new.width, new.height, new.orientation, new.frames.is_none()), (w, h, 1, true));
            assert_eq!(fnv(&new.rgba), pin, "decode_heif is byte-identical to the retired decode_avif");
        }
    }

    #[test]
    fn avif_grid_2x2_composites_a_new_capability() {
        let f = grid_2x2_avif();
        // av1_core's retired walk refused a grid primary; decode_heif composites it.
        let tile = decode_heif(&pixi_avif()).unwrap();
        let g = decode_heif(&f).unwrap();
        assert_eq!((g.width, g.height), (7, 6));
        for y in 0..6 {
            for x in 0..7 {
                assert_eq!(px(&g, x, y), px(&tile, x % 4, y % 4), "({x},{y})");
            }
        }
    }

    #[test]
    fn avif_clap_and_irot_apply() {
        let base = decode_heif(&pixi_avif()).unwrap();
        let c = decode_heif(&build::avif(1, &[tile(true, vec![build::clap((2, 1), (2, 1), (0, 1), (0, 1))])])).unwrap();
        assert_eq!((c.width, c.height), (2, 2));
        assert_eq!(px(&c, 0, 0), px(&base, 1, 1));
        assert_eq!(px(&c, 1, 1), px(&base, 2, 2));
        // irot 1 = 90 degrees anticlockwise: stored (x, y) shows at (y, 3 - x).
        let r = decode_heif(&build::avif(1, &[tile(true, vec![build::irot(1)])])).unwrap();
        for (x, y) in [(0, 0), (3, 0), (1, 2), (3, 3)] {
            assert_eq!(px(&r, y, 3 - x), px(&base, x, y));
        }
        // imir 1: left for right (HEIF-IMIR SR1698; it was refused by name).
        let m = decode_heif(&build::avif(1, &[tile(true, vec![build::imir(1)])])).unwrap();
        for (x, y) in [(0, 0), (3, 0), (1, 2), (3, 3)] {
            assert_eq!(px(&m, 3 - x, y), px(&base, x, y));
        }
    }

    #[test]
    fn avif_refusals_are_named() {
        // A cut OBU stream surfaces av1_core's refusal, never a panic.
        let mut t = tile(true, vec![]);
        t.data.truncate(10);
        assert!(decode_heif(&build::avif(1, &[t])).is_err());
        // A grid mixing tile sizes.
        let grid = build::ItemSpec {
            kind: *b"grid",
            data: build::grid_data(1, 2, 5, 4),
            dimg: vec![2, 3],
            construction: 1,
            ..Default::default()
        };
        let e = decode_heif(&build::avif(1, &[grid, tile(true, vec![]), tile(false, vec![])])).unwrap_err();
        assert_eq!(e, Error::Malformed("heif: grid tiles differ in size"));
        // Every prefix of the grid file is an Err or an image, never a panic.
        let f = grid_2x2_avif();
        for n in 0..f.len() {
            let _ = decode_heif(&f[..n]);
        }
    }
}
