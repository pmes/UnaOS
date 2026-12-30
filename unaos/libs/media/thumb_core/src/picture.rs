// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A picture's thumbnail. The head first: pixel_core's ONE header reader (`facts_of`) answers the size from at most
//! [`Caps::head`] bytes, and a picture over [`Caps::max_pixels`] (or a file over [`Caps::max_file`]) is refused BEFORE
//! its body is read (a 60000 x 60000 PNG header costs its head). Then the file whole, through the counted door, pixel_core's
//! first-frame decode (an animation's first picture: the Quarry rule, `decode_first_frame`), and [`crate::scale`].
//! The cancel flag is read between every stage; a decode that has started runs to its end, bounded by the pixel cap.
//! A JPEG (JPEG-DCT-SCALE SR1490) takes its own road: pixel_core's `decode_draft` at the box's fitted size, so a
//! photo far over the pixel cap still gets its picture; its caps are [`Caps::jpeg_file`], [`Caps::coef_bytes`] and
//! [`Caps::jpeg_out_pixels`] (a progressive file that needs its AC coefficients keeps every one: over the cap it is words only).
//! A camera RAW (THUMB-RAW-PREVIEW SR1610) shows the preview the camera wrote into it: its head and that preview's bytes
//! are read, never the raw. It is developed (as before, within the picture caps) only when it has no preview, or one
//! that does not decode, is smaller than the box asks, or has another shape than the picture.
//! A phone's HEIC or an AVIF (THUMB-HEIC SR1680) takes [`crate::heif`]'s road, whatever the file's size.
//! THUMB-ORIENTATION (SR1496): the picture is shown upright: an EXIF orientation (JPEG, a camera RAW's preview) turns
//! the small picture through pixel_core's ONE `orient_rgba`, the fit computed from the turned size.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

use demux_core::ReadAt;
use demux_core::at::read_exact;

use crate::read::Counted;
use crate::{Caps, Glance, Host, Rgba, Thumb, Why, heif, scale};

/// The picture `src` shows, within `caps`.
pub fn make(src: Arc<dyn ReadAt>, caps: &Caps, cancel: &Arc<AtomicBool>, host: &mut dyn Host) -> Thumb {
    let len = src.len();
    let any_file = caps.max_file.max(caps.jpeg_file);
    let src = Counted::new(src, caps.head.saturating_add(any_file), cancel.clone());
    // Over every file cap only a RAW can still show something (its preview is a small part of it), and an HEIF, of which
    // only the pictures wanted are read: the first 8 bytes say, and of an `ftyp` its brands.
    let mut magic = [0u8; 8];
    if len > any_file && !(read_exact(&*src, 0, &mut magic).is_ok() && (pixel_core::raw::is_raw(&magic) || &magic[4..] == b"ftyp")) {
        return Thumb::Nothing(src.stopped().unwrap_or(Why::TooLarge));
    }
    picture(&src, len, caps, host).unwrap_or_else(|w| Thumb::Nothing(src.stopped().unwrap_or(w)))
}

fn read(src: &Arc<Counted>, at: u64, len: u64) -> Result<Vec<u8>, Why> {
    let mut b = vec![0u8; len as usize];
    read_exact(&**src, at, &mut b).map_err(|_| Why::Unreadable)?;
    if src.cancelled() { Err(Why::Cancelled) } else { Ok(b) }
}

/// The `len` bytes at `at`, of which `head`, the first of them, are in hand.
fn rest(src: &Arc<Counted>, at: u64, mut head: Vec<u8>, len: u64) -> Result<Vec<u8>, Why> {
    if src.cancelled() {
        return Err(Why::Cancelled); // before the room is taken: a face may have waited in `Host::hold` until now
    }
    let had = head.len();
    head.reserve_exact(len as usize - had);
    head.resize(len as usize, 0);
    read_exact(&**src, at + had as u64, &mut head[had..]).map_err(|_| Why::Unreadable)?;
    if src.cancelled() { Err(Why::Cancelled) } else { Ok(head) }
}

fn why(e: pixel_core::Error) -> Why {
    if e == pixel_core::Error::TooLarge { Why::TooLarge } else { Why::Unreadable }
}

pub(crate) fn limits(caps: &Caps) -> pixel_core::jpeg::ScaleLimits {
    pixel_core::jpeg::ScaleLimits { max_coef_bytes: caps.coef_bytes, max_out_pixels: caps.jpeg_out_pixels }
}

/// The size a JPEG of `w x h` is decoded to cover: the box's fitted size either way the picture may stand (its
/// orientation is known only once it is decoded), in the stored orientation.
fn cover(w: u32, h: u32, caps: &Caps) -> (u32, u32) {
    let (a, b) = (scale::fitted(w, h, caps.box_w, caps.box_h), scale::fitted(h, w, caps.box_w, caps.box_h));
    (a.0.max(b.1), a.1.max(b.0))
}

/// What any picture's making holds beside its file and its pixels: the decoder's tables and window, the scaler's rows and
/// the small picture itself.
pub(crate) const BESIDE: u64 = 512 << 10;

/// The most a scaled decode of a `len`-byte JPEG of `w x h` holds: the file, its coefficients (every one, as a
/// progressive 4:4:4 file keeps them), the planes and the picture made.
fn jpeg_hold(len: u64, w: u32, h: u32, caps: &Caps) -> u64 {
    let at = cover(w, h, caps);
    let s = pixel_core::jpeg::scale_for(w, h, at);
    BESIDE + len + (w as u64 * h as u64 * 6).min(caps.coef_bytes) + w.div_ceil(s) as u64 * h.div_ceil(s) as u64 * 8
}

fn picture(src: &Arc<Counted>, len: u64, caps: &Caps, host: &mut dyn Host) -> Result<Thumb, Why> {
    let head = read(src, 0, len.min(caps.head).min(heif::FTYP))?;
    if heif::is(&head) {
        return heif::make(src, caps, host);
    }
    let head = rest(src, 0, head, len.min(caps.head))?;
    if heif::is(&head) {
        return heif::make(src, caps, host); // a longer `ftyp`
    }
    if pixel_core::raw::is_raw(&head) {
        return raw(src, head, len, caps, host);
    }
    // JPEG-DCT-SCALE (SR1490): a JPEG has its own road and its own caps.
    let jpeg = pixel_core::sniff(&head) == Some(pixel_core::Format::Jpeg);
    if len > if jpeg { caps.jpeg_file } else { caps.max_file } {
        return Err(Why::TooLarge);
    }
    let f = pixel_core::facts_of(&head).filter(|f| f.width > 0 && f.height > 0).ok_or(Why::Unreadable)?;
    if !jpeg {
        return whole(src, head, len, (f.width, f.height), caps, host);
    }
    host.hold(jpeg_hold(len, f.width, f.height, caps));
    let bytes = rest(src, 0, head, len)?;
    // THUMB-DC-ONLY (SR1646): averaged down again below, so the draft will do.
    let img = pixel_core::jpeg::decode_draft(&bytes, cover(f.width, f.height, caps), limits(caps)).map_err(why)?.image;
    drop(bytes);
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    boxed(&img, (f.width, f.height), caps)
}

/// The file read whole and decoded at its full size (`w x h`), within the picture caps.
fn whole(src: &Arc<Counted>, head: Vec<u8>, len: u64, (w, h): (u32, u32), caps: &Caps, host: &mut dyn Host) -> Result<Thumb, Why> {
    if len > caps.max_file || w as u64 * h as u64 > caps.max_pixels {
        return Err(Why::TooLarge);
    }
    host.hold(len * 2 + w as u64 * h as u64 * 8 + BESIDE);
    let bytes = rest(src, 0, head, len)?;
    let img = pixel_core::decode_first_frame(&bytes).map_err(why)?;
    drop(bytes);
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    boxed(&img, (w, h), caps)
}

/// THUMB-RAW-PREVIEW (SR1610): a camera RAW (or a plain TIFF) by its own preview, else developed.
fn raw(src: &Arc<Counted>, head: Vec<u8>, len: u64, caps: &Caps, host: &mut dyn Host) -> Result<Thumb, Why> {
    let info = pixel_core::raw::raw_core::parse(&head).ok();
    let sensor = info.as_ref().and_then(|i| i.facts.width.zip(i.facts.height)).filter(|s| s.0 > 0 && s.1 > 0);
    let own = match &info {
        Some(i) => preview(src, i, len, sensor, caps, host),
        None => Err(Why::Unreadable),
    };
    if let Ok((t, true)) = own {
        return Ok(t);
    }
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    // STILL-TIFF (SR1702): no camera made it, or its directory lies behind what was read (libtiff writes it last).
    let plain = info.as_ref().is_none_or(|i| i.strip.is_none() && i.fmt == pixel_core::raw::raw_core::Fmt::Tiff);
    let made = match sensor {
        _ if plain => tiff(src, head, len, caps, host),
        Some(s) => whole(src, head, len, s, caps, host),
        None => Err(Why::Unreadable),
    };
    // Developing refused (its caps, a coding not read): a preview of another shape or size is still the camera's picture.
    match (made, own) {
        (Err(w), Ok((t, _))) if w != Why::Cancelled => Ok(t),
        (made, _) => made,
    }
}

/// A plain TIFF, read whole within the picture caps: one that is a scan or an export, or holds no picture that will do.
fn tiff(src: &Arc<Counted>, head: Vec<u8>, len: u64, caps: &Caps, host: &mut dyn Host) -> Result<Thumb, Why> {
    use still_core::tiff;
    if len > caps.max_file {
        return Err(Why::TooLarge);
    }
    host.hold(len + BESIDE);
    let bytes = rest(src, 0, head, len)?;
    if !tiff::is_tiff(&bytes) {
        return Err(Why::Unreadable);
    }
    let ((w, h), more) = (tiff::size(&bytes).map_err(why)?, tiff::holds(&bytes).map_err(why)?);
    if w as u64 * h as u64 > caps.max_pixels || len + more > caps.picture_peak() {
        return Err(Why::TooLarge);
    }
    host.hold(len + more + BESIDE);
    // The room of a thumbnail: its caps, and four times what the file and the picture come to.
    let room = still_core::Budget { max_pixels: caps.max_pixels, max_bytes: caps.picture_peak().saturating_sub(len), max_work: caps.picture_peak().saturating_mul(4) };
    let img = tiff::decode(&bytes, &room).map_err(why)?;
    drop(bytes);
    if src.cancelled() {
        return Err(Why::Cancelled);
    }
    boxed(&img, (w, h), caps)
}

/// The preview a RAW names, made into the box, and whether it will do for the picture: it covers the box's fit of the
/// sensor's and has its shape.
fn preview(src: &Arc<Counted>, info: &pixel_core::raw::raw_core::RawInfo, len: u64, sensor: Option<(u32, u32)>, caps: &Caps, host: &mut dyn Host) -> Result<(Thumb, bool), Why> {
    let (at, n) = info.preview_in(len).filter(|p| p.1 <= caps.jpeg_file).ok_or(Why::NoPicture)?;
    let start = read(src, at, n.min(64 << 10))?;
    let f = pixel_core::facts_of(&start).filter(|f| f.width > 0 && f.height > 0).ok_or(Why::Unreadable)?;
    host.hold(jpeg_hold(n, f.width, f.height, caps));
    let jpeg = rest(src, at, start, n)?;
    let img = pixel_core::raw::preview_scaled(info, &jpeg, cover(f.width, f.height, caps), limits(caps)).map_err(why)?;
    let does = sensor.is_none_or(|(w, h)| {
        let fit = scale::fitted(w, h, caps.box_w, caps.box_h);
        f.width >= fit.0 && f.height >= fit.1 && same_shape((f.width, f.height), (w, h))
    });
    let mut t = boxed(&img, (f.width, f.height), caps)?;
    // CARD-SIZE (SR1785): the photo is the sensor's, whatever its preview holds.
    if let (Thumb::Still { of, .. }, Some((w, h))) = (&mut t, sensor) {
        *of = Some(if (5..=8).contains(&img.orientation) { (h, w) } else { (w, h) });
    }
    Ok((t, does))
}

/// The same shape within 2 %.
pub(crate) fn same_shape(a: (u32, u32), b: (u32, u32)) -> bool {
    let (x, y) = (a.0 as u64 * b.1 as u64, a.1 as u64 * b.0 as u64);
    x.abs_diff(y) * 50 <= x.max(y)
}

/// THUMB-GLANCE (LEDGER SR1831): what a photo's head says at once: its size as shown, and its own small picture. An
/// HEIF never has one to show at once, so its boxes are read only where its size is asked for.
pub fn glance(src: Arc<dyn ReadAt>, caps: &Caps, at_least: (u32, u32), cancel: &Arc<AtomicBool>, sized: bool) -> Glance {
    /// The EXIF block is one segment (64 KiB at most) behind at most a JFIF one; the photo's own size may lie further on.
    const EXIF: u64 = 68 << 10;
    let len = src.len();
    let src = Counted::new(src, caps.head.saturating_mul(2), cancel.clone());
    let Ok(head) = read(&src, 0, len.min(caps.head).min(heif::FTYP)) else { return Glance::default() };
    if heif::is(&head) {
        return Glance { size: if sized { heif::size(&src, caps) } else { None }, first: None }; // its small picture is the final one, and `make`'s (SR1680)
    }
    let Ok(mut head) = rest(&src, 0, head, len.min(caps.head).min(EXIF)) else { return Glance::default() };
    let jpeg = pixel_core::sniff(&head) == Some(pixel_core::Format::Jpeg);
    if jpeg && pixel_core::facts_of(&head).is_none() {
        let Ok(more) = rest(&src, 0, head, len.min(caps.head)) else { return Glance::default() };
        head = more;
    }
    let Some(f) = pixel_core::facts_of(&head).filter(|f| f.width > 0 && f.height > 0) else { return Glance::default() };
    let turn = if jpeg { exif(&head) } else { Some(&head[..]).filter(|h| pixel_core::raw::is_raw(h)) };
    let turn = turn.and_then(|t| pixel_core::raw::raw_core::parse(t).ok()).map_or(1, |i| i.orientation);
    let shown = if (5..=8).contains(&turn) { (f.height, f.width) } else { (f.width, f.height) };
    Glance { size: Some(shown), first: embedded(&head, &f, shown, caps, at_least) }
}

/// THUMB-EXIF-SMALL (SR1609): the embedded picture of the photo `head` begins, upright, when it covers `at_least` (the
/// ask's box) as the photo is `shown` there and has the photo's shape. Decoding it is under a millisecond; anything else
/// about it is None. The size it says is the photo's as shown (CARD-SIZE-QUICK SR1825).
fn embedded(head: &[u8], f: &pixel_core::ImageFacts, shown: (u32, u32), caps: &Caps, at_least: (u32, u32)) -> Option<Thumb> {
    let e = pixel_core::jpeg::embedded(head)?;
    let small = head.get(e.at..e.at + e.len)?;
    let s = pixel_core::facts_of(small)?;
    let turned = (5..=8).contains(&e.orientation);
    let fit = scale::fitted(shown.0, shown.1, at_least.0, at_least.1);
    let has = if turned { (s.height, s.width) } else { (s.width, s.height) };
    if has.0 < fit.0 || has.1 < fit.1 || !same_shape((s.width, s.height), (f.width, f.height)) {
        return None;
    }
    // THUMB-EXIF-COLOUR (LEDGER SR1788): stored in the photo's colours, and the profile that says which is the photo's.
    let mut img = pixel_core::jpeg::decode_scaled(&with_profile(small, head), cover(s.width, s.height, caps), limits(caps)).ok()?.image;
    img.orientation = e.orientation;
    match boxed(&img, (s.width, s.height), caps) {
        Ok(Thumb::Still { pic, .. }) => Some(Thumb::Still { pic, length_ns: None, of: Some(shown) }),
        _ => None,
    }
}

/// `small`, a JPEG, with the ICC segments of the photo `head` begins (all of them lie before its frame header) put in
/// front of its own, unless it has some: pixel_core joins and reads them as any JPEG's.
fn with_profile(small: &[u8], head: &[u8]) -> Vec<u8> {
    fn icc(b: &[u8]) -> Vec<u8> {
        segments(b).filter(|(m, seg)| *m == 0xE2 && seg.get(4..).is_some_and(|s| s.starts_with(b"ICC_PROFILE\0"))).flat_map(|(_, seg)| seg).copied().collect()
    }
    let theirs = if icc(small).is_empty() { icc(head) } else { Vec::new() };
    [&small[..2], &theirs, &small[2..]].concat()
}

/// A JPEG's segments (its marker, and the segment from its `FF`) before its frame header: the tables, the application
/// segments and the comments; anything else, or one cut short, ends the walk.
fn segments(b: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut i = 2;
    core::iter::from_fn(move || {
        let &[0xFF, m, a, l] = b.get(i..i + 4)? else { return None };
        let end = i + 2 + u16::from_be_bytes([a, l]) as usize;
        let seg = b.get(i..end).filter(|_| matches!(m, 0xDB | 0xC4 | 0xDD | 0xE0..=0xEF | 0xFE))?;
        i = end;
        Some((m, seg))
    })
}

/// The TIFF block of a JPEG's EXIF segment.
fn exif(head: &[u8]) -> Option<&[u8]> {
    segments(head).find_map(|(m, seg)| seg.get(4..)?.strip_prefix(b"Exif\0\0").filter(|_| m == 0xE1))
}

/// `img` (a picture stored `w x h`, decoded whole or at 1/s) made into the box: the size the FULL picture fits it at
/// as it is SHOWN (SR1490), made in the stored orientation and then turned by pixel_core's ONE mapping
/// (THUMB-ORIENTATION SR1496): a portrait photo fills the box as portrait.
pub(crate) fn boxed(img: &pixel_core::Image, (w, h): (u32, u32), caps: &Caps) -> Result<Thumb, Why> {
    let o = img.orientation;
    let turned = (5..=8).contains(&o);
    let (sw, sh) = if turned { (h, w) } else { (w, h) };
    let (fw, fh) = scale::fitted(sw, sh, caps.box_w, caps.box_h);
    let (dw, dh) = if turned { (fh, fw) } else { (fw, fh) };
    let (dw, dh) = (dw.min(img.width), dh.min(img.height));
    let pic = scale::into_size(img.width, img.height, &img.rgba, dw, dh).ok_or(Why::Unreadable)?;
    let (w, h, mut rgba) = pixel_core::orient_rgba(pic.w, pic.h, &pic.rgba, o);
    // HEIF-ICC (SR1699): what it holds is in its profile's colours, whatever the format. One that icc_core refuses is
    // shown as it is, as Facet shows it.
    if let Some(p) = &img.icc {
        let _ = icc_core::apply_icc_to_srgb(p, &mut rgba);
    }
    Ok(Thumb::Still { pic: Rgba { w, h, rgba }, length_ns: None, of: Some((sw, sh)) })
}
