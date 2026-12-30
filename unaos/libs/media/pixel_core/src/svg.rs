//! SVG as an image format (SVGCORE, ledger SR52): sniffed by its markup (`<svg` or `<?xml … <svg`), parsed
//! and rendered by UnaOS's own `svg_core` (no_std, from the specifications) into the same [`Image`] every
//! other decoder returns — so Aether's `<img src=x.svg>`, Facet and the kernel viewer show SVG through the
//! one `pixel_core::decode` call. Raster `<image>` content inside the SVG decodes through pixel_core itself.
//!
//! Text needs fonts. A `no_std` caller passes them with [`decode_at`]; with the `svg-std` feature the host's
//! /usr/share/fonts are loaded once (lazily) for the plain [`decode`] path.

use crate::{Budget, Error, Image};
use alloc::rc::Rc;
use alloc::vec::Vec;

pub use svg_core::FontSet;
use svg_core::budget::{Live, Meter, Stop};

/// A raster image inside an SVG (svg_core draws a nested SVG itself), within `MIB` mebibytes and the work svg_core
/// has charged for it; at a part of its size when it does not fit whole (svg_core reads that off the size it gets). svg_core's hook carries no
/// state, so what the caller's budget leaves picks one of these ([`hook_for`]) and the budget itself does not get here.
fn raster<const MIB: u64>(b: &[u8]) -> Option<svg_core::DecodedImage> {
    let img = crate::decode_reduced_within(b, (u32::MAX, u32::MAX), &Budget::new(MIB << 17, MIB << 20, svg_core::picture_work(b)?)).ok()?;
    Some(svg_core::DecodedImage { width: img.width as usize, height: img.height as usize, rgba: img.rgba() })
}

/// PIXELSIZE (SR10620): the hook for `left` bytes, a power of two of them at most; none under a mebibyte.
fn hook_for(left: u64) -> Option<svg_core::ImageDecoder> {
    Some(match left >> 20 {
        0 => return None,
        1 => raster::<1>,
        2..=3 => raster::<2>,
        4..=7 => raster::<4>,
        8..=15 => raster::<8>,
        16..=31 => raster::<16>,
        32..=63 => raster::<32>,
        64..=127 => raster::<64>,
        128..=255 => raster::<128>,
        256..=511 => raster::<256>,
        512..=1023 => raster::<512>,
        _ => raster::<1024>,
    })
}

fn map_err(e: svg_core::Error) -> Error {
    match e {
        svg_core::Error::Xml(_) => Error::Malformed("svg: not well-formed XML"),
        svg_core::Error::NotSvg => Error::Malformed("svg: root element is not <svg>"),
        svg_core::Error::BadSize => Error::TooLarge,
    }
}

/// DOCSIZE (SR10650): what `budget` has left, as svg_core counts it (a unit of work is about a nanosecond on both sides), for
/// one picture's parse and all its drawings.
fn meter(b: &Budget) -> Rc<Meter> {
    let live = b.heap().map(|h| Live { free: h.free, keep: h.keep as usize });
    // A heap is a kernel's: its tasks have 64 KiB of stack.
    let stack = if live.is_some() { svg_core::Budget::PICTURE_STACK } else { 256 << 10 };
    Meter::new(svg_core::Budget { pixels: b.room() / 4, mem: b.room() as usize, work: b.left(), stack, live })
}

/// The document, its work charged to `budget`.
fn parse(bytes: &[u8], budget: &Budget) -> Result<(svg_core::Svg, Rc<Meter>), Error> {
    let m = meter(budget);
    let svg = svg_core::Svg::parse_with(bytes, &m);
    budget.spend(m.used().0)?;
    if let Some(s) = m.stopped() {
        return Err(over(s));
    }
    Ok((svg.map_err(map_err)?, m))
}

fn over(s: Stop) -> Error {
    Error::OverBudget(if s == Stop::Work { crate::Limit::Work } else { crate::Limit::Bytes })
}

#[cfg(feature = "svg-std")]
fn system_fonts() -> Option<&'static FontSet> {
    extern crate std;
    static FONTS: std::sync::OnceLock<FontSet> = std::sync::OnceLock::new();
    Some(FONTS.get_or_init(FontSet::system))
}

#[cfg(not(feature = "svg-std"))]
fn system_fonts() -> Option<&'static FontSet> {
    None
}

/// The intrinsic size of an SVG in whole pixels (width/height, else from the viewBox, else 100 × 100).
pub fn intrinsic_size(bytes: &[u8], budget: &Budget) -> Result<(u32, u32), Error> {
    Ok(parse(bytes, budget)?.0.size())
}

/// Render at the intrinsic size, within `budget`: the whole picture or an error, never the part that was drawn when it ended.
pub fn decode_within(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let (svg, m) = parse(bytes, budget)?;
    let (w, h) = svg.size();
    render(&svg, w, h, system_fonts(), budget, &m)
}

/// PIXELSIZE (SR10620): drawn at `1/k` of its size ([`crate::reduce`]).
pub(crate) fn decode_reduced(bytes: &[u8], show: (u32, u32), budget: &Budget) -> Result<crate::Reduced, Error> {
    let (svg, m) = parse(bytes, budget)?;
    let (w, h) = svg.size();
    let made = crate::reduce::each_denom(w, h, show, budget, |k| {
        let img = render(&svg, (w / k as u32).max(1), (h / k as u32).max(1), system_fonts(), budget, &m)?;
        let mut px = budget.empty(img.rgba.len() / 4)?;
        px.extend(img.rgba.chunks_exact(4).map(crate::reduce::word));
        budget.free(img.rgba);
        Ok(Some(crate::reduce::Small { w: img.width as usize, h: img.height as usize, px }))
    })?;
    Ok(crate::Reduced::of(made, (w, h), None, 1))
}

#[cfg(any(test, feature = "host"))]
/// Render at a requested size (`None` = intrinsic) with the given fonts for `<text>`.
pub fn decode_at(bytes: &[u8], size: Option<(u32, u32)>, fonts: Option<&FontSet>) -> Result<Image, Error> {
    let budget = Budget::for_host();
    let (svg, m) = parse(bytes, &budget)?;
    let (w, h) = size.unwrap_or_else(|| svg.size());
    render(&svg, w, h, fonts.or(system_fonts()), &budget, &m)
}

/// One drawing, with half of the work that is left, so that there is some to draw it smaller.
fn render(svg: &svg_core::Svg, w: u32, h: u32, fonts: Option<&FontSet>, budget: &Budget, m: &Rc<Meter>) -> Result<Image, Error> {
    budget.canvas(w, h, 1)?;
    let held = m.held();
    m.renew_with(budget.left() / 2);
    let opts = svg_core::Options { fonts, image_decoder: hook_for(m.spare() as u64), languages: Vec::new() };
    let r = svg.render_with(w, h, &opts, m).map(|p| p.into_straight());
    m.release_to(held);
    budget.spend(m.used().0)?;
    if let Some(s) = m.stopped() {
        return Err(over(s));
    }
    let rgba = r.map_err(map_err)?;
    budget.made(rgba.len() as u64)?;
    Ok(Image::still(w, h, rgba))
}
