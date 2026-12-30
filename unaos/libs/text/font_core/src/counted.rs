// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): the crate's own calls with their budgets read back, (steps paid, steps there were), so a test can
//! hold a hostile font to the work it was charged for and not to a clock.

use crate::budget::{GlyphWork, ShapeWork, Work, ITEM, OUTLINE};
use crate::raster::{glyph_steps, rasterize_glyph_on, GlyphBitmap, RenderMode};
use crate::shape::{shape_dir_in, GlyphPos, ShapeOptions};
use crate::Font;
use alloc::vec::Vec;

pub type Count = (u64, u64);

pub fn shape(font: &Font, text: &str) -> (Vec<GlyphPos>, Count) {
    let work = ShapeWork::of(text);
    let out = shape_dir_in(font, text, &ShapeOptions::default(), crate::Direction::Auto, &work);
    (out, work.steps.count())
}

/// The glyphs added by the font.
pub fn growth(font: &Font, text: &str) -> Count {
    let work = ShapeWork::of(text);
    shape_dir_in(font, text, &ShapeOptions::default(), crate::Direction::Auto, &work);
    work.growth.count()
}

/// The outline and the drawing together, the missing glyph's too when that is what was drawn.
pub fn glyph(font: &Font, gid: u16, size: f32) -> (Option<GlyphBitmap>, Count) {
    let d = rasterize_glyph_on(font, gid, size, 0.25, 0.0, RenderMode::SkiaAaa);
    (d.bitmap, (d.steps, OUTLINE + glyph_steps(size)))
}

/// Whether the glyph has an outline, its component records, its steps.
pub fn outline(font: &Font, gid: u16) -> (bool, Count, Count) {
    let work = GlyphWork::new();
    let is = font.glyph_path_in(gid, &work).is_some();
    (is, work.components.count(), work.steps.count())
}

pub fn advance(font: &Font, gid: u16) -> (u16, Count) {
    let work = Work::new(ITEM);
    (font.advance_in(gid, &work), work.count())
}

/// The steps there are for the new glyphs of a line of `chars` characters at `size` px, drawn by [`crate::ui::Engine`].
pub fn line(size: f32, chars: usize) -> u64 {
    crate::ui::Engine::line_work(size, chars).left()
}
