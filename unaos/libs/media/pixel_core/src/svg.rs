//! SVG as an image format (SVGCORE, ledger SR52): sniffed by its markup (`<svg` or `<?xml … <svg`), parsed
//! and rendered by UnaOS's own `svg_core` (no_std, from the specifications) into the same [`Image`] every
//! other decoder returns — so Aether's `<img src=x.svg>`, Facet and the kernel viewer show SVG through the
//! one `pixel_core::decode` call. Raster `<image>` content inside the SVG decodes through pixel_core itself.
//!
//! Text needs fonts. A `no_std` caller passes them with [`decode_at`]; with the `svg-std` feature the host's
//! /usr/share/fonts are loaded once (lazily) for the plain [`decode`] path.

use crate::{Budget, Error, Image, cost};
use alloc::vec::Vec;

pub use svg_core::FontSet;

/// A raster image inside an SVG (svg_core draws a nested SVG itself), within `MIB` mebibytes and 64 units of work a pixel of
/// those. svg_core's hook carries no
/// state, so what the caller's budget leaves picks one of these ([`hook_for`]) and the budget itself does not get here.
fn raster<const MIB: u64>(b: &[u8]) -> Option<svg_core::DecodedImage> {
    let img = crate::decode_first_frame_within(b, &Budget::new(MIB << 18, MIB << 20, MIB << 24)).ok()?;
    Some(svg_core::DecodedImage { width: img.width as usize, height: img.height as usize, rgba: img.rgba })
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
pub fn intrinsic_size(bytes: &[u8]) -> Result<(u32, u32), Error> {
    Ok(svg_core::Svg::parse(bytes).map_err(map_err)?.size())
}

/// Render at the intrinsic size, PIXELSIZE (SR10620) with its canvas within `budget` (what svg_core itself holds is not counted).
pub fn decode_within(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    let svg = svg_core::Svg::parse(bytes).map_err(map_err)?;
    let (w, h) = svg.size();
    render(&svg, w, h, system_fonts(), budget)
}

/// PIXELSIZE (SR10620): drawn at `1/k` of its size ([`crate::reduce`]).
pub(crate) fn decode_reduced(bytes: &[u8], show: (u32, u32), budget: &Budget) -> Result<crate::Reduced, Error> {
    let svg = svg_core::Svg::parse(bytes).map_err(map_err)?;
    let (w, h) = svg.size();
    let made = crate::reduce::each_denom(w, h, show, budget, |k| {
        let img = render(&svg, (w / k as u32).max(1), (h / k as u32).max(1), system_fonts(), budget)?;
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
    let svg = svg_core::Svg::parse(bytes).map_err(map_err)?;
    let (w, h) = size.unwrap_or_else(|| svg.size());
    render(&svg, w, h, fonts.or(system_fonts()), &Budget::for_host())
}

fn render(svg: &svg_core::Svg, w: u32, h: u32, fonts: Option<&FontSet>, budget: &Budget) -> Result<Image, Error> {
    let len = budget.canvas(w, h, 1)?;
    // svg_core's canvas is the image-sized allocation; check the allocator can give it first (kernel heap).
    drop(budget.empty::<u8>(len)?); // (counted from here on)
    budget.work(&[(len as u64 / 4, cost::PLAIN)])?;
    let opts = svg_core::Options { fonts, image_decoder: hook_for(budget.room()), languages: Vec::new() };
    let rgba = svg.render_rgba(w, h, &opts).map_err(map_err)?;
    Ok(Image::still(w, h, rgba))
}
