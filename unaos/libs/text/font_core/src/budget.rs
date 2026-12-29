//! FONTSIZE (LEDGER SR10610): the budgets. A font file is written by anybody: its counts and offsets can point many readers
//! at the same few bytes, or at each other, so a depth alone bounds nothing. Every walk a font steers pays for its steps out of
//! a [`Work`], and one that is spent ends the walk: the glyph is drawn as the missing glyph, the lookup is skipped, shaping
//! returns what it has. FreeType and HarfBuzz hold hostile fonts the same way, by counts beside depths.
//!
//! Where the values come from: a format's own limit where it has one, else the largest need measured over the four faces of the
//! tree and the 295 system faces of the build host, times a margin (docs/dev/evidence/fontsize/sites.txt has the figures).

use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;

/// Work left. Shared by reference between the walks that spend from it.
pub(crate) struct Work(Cell<u64>);

impl Work {
    pub fn new(n: u64) -> Self {
        Work(Cell::new(n))
    }
    /// Pay for `n` steps. `false` when they are not there; from then on every payment fails.
    #[inline]
    pub fn take(&self, n: usize) -> bool {
        let left = self.0.get();
        self.0.set(left.saturating_sub(n as u64));
        n as u64 <= left && left != 0
    }
    pub fn spent(&self) -> bool {
        self.0.get() == 0
    }
}

/// What one glyph's outline may cost, over all its components at every level.
pub(crate) struct GlyphWork {
    pub components: Work,
    pub points: Work,
    pub deltas: Work,
}

impl GlyphWork {
    pub fn new() -> Self {
        GlyphWork { components: Work::new(COMPONENTS), points: Work::new(POINTS), deltas: Work::new(DELTAS) }
    }
    /// For all the reference glyphs of an auto-hinter style.
    pub fn style() -> Self {
        let g = GlyphWork::new();
        GlyphWork { components: Work::new(16 * COMPONENTS), points: Work::new(16 * POINTS), ..g }
    }
}

/// Component records read for one glyph.
pub(crate) const COMPONENTS: u64 = 4096;
/// Points loaded for one glyph: point numbers are 16 bits (`glyf`, endPtsOfContours), so no outline has more.
pub(crate) const POINTS: u64 = 1 << 16;
/// `gvar` work for one glyph: tuples times the points each moves.
pub(crate) const DELTAS: u64 = 1 << 22;
/// The largest coordinate the auto-hinter takes, in font units: 32 times the 16 bits a coordinate is stored in.
pub(crate) const MAX_UNITS: i64 = 1 << 20;
/// The largest hinted coordinate, in 26.6: 2^22 px, the most pixels a glyph's bitmap may have.
pub(crate) const MAX_26_6: i64 = 1 << 28;

/// Pixels a glyph's bitmap may have.
pub(crate) const PIXELS: u64 = 1 << 22;
/// Rows and columns the edges of one glyph may cross: this many, and `RASTER_PER_PIXEL` more for each pixel of its box.
pub(crate) const RASTER: u64 = 1 << 20;
pub(crate) const RASTER_PER_PIXEL: u64 = 16;

/// Shaping steps (lookups tried at a glyph, subtables, rules, glyphs matched) for one call: a floor, and so many a byte of text.
pub(crate) const SHAPE: u64 = 1 << 22;
pub(crate) const SHAPE_PER_BYTE: u64 = 1 << 14;
/// Glyphs a font may add to the text in one shaping call: a floor, and so many a byte of text.
pub(crate) const GROWTH: u64 = 2048;
pub(crate) const GROWTH_PER_BYTE: u64 = 16;
/// Lookups one run's plan lists, over all features and stages.
pub(crate) const PLAN: u64 = 1 << 14;

/// What one shaping call may cost, over all its runs.
pub(crate) struct ShapeWork {
    pub steps: Work,
    pub growth: Work,
}

impl ShapeWork {
    pub fn of(text: &str) -> Self {
        let n = text.len() as u64;
        ShapeWork { steps: Work::new(SHAPE + SHAPE_PER_BYTE * n), growth: Work::new(GROWTH + GROWTH_PER_BYTE * n) }
    }
}

/// Steps of one question to a layout table (a feature's lookups, a script's lookups) asked outside shaping.
pub(crate) const LAYOUT: u64 = 1 << 22;
/// Steps the auto-hinter spends on assigning a face's glyphs to styles.
pub(crate) const STYLES: u64 = 1 << 24;
/// Steps the auto-hinter spends on one style's features (its outlines are on [`GlyphWork::style`]).
pub(crate) const STYLE: u64 = 1 << 23;
/// Glyphs one blue character may become under a style's feature.
pub(crate) const CLUSTER: usize = 64;

/// Bytes of name strings decoded from one `name` table: its string storage is addressed by 16 bits, and this is 16 times that.
pub(crate) const NAME_BYTES: u64 = 1 << 20;

/// A set of 16-bit ids (glyphs, lookups, features).
pub(crate) struct Ids {
    few: Vec<u16>,
    bits: Vec<u64>,
}

impl Ids {
    pub fn new() -> Self {
        Ids { few: Vec::new(), bits: Vec::new() }
    }
    /// `true` when `id` was not in the set.
    pub fn insert(&mut self, id: u16) -> bool {
        if self.bits.is_empty() {
            if self.few.contains(&id) {
                return false;
            }
            self.few.push(id);
            if self.few.len() > 32 {
                self.bits = vec![0; 1024];
                for &g in &self.few {
                    self.bits[g as usize / 64] |= 1 << (g % 64);
                }
            }
            return true;
        }
        let (w, b) = (&mut self.bits[id as usize / 64], 1u64 << (id % 64));
        let new = *w & b == 0;
        *w |= b;
        new
    }
    pub fn contains(&self, id: u16) -> bool {
        match self.bits.get(id as usize / 64) {
            Some(w) => w >> (id % 64) & 1 != 0,
            None => self.few.contains(&id),
        }
    }
    /// The ids, ascending.
    pub fn sorted(mut self) -> Vec<u16> {
        if self.bits.is_empty() {
            self.few.sort_unstable();
            return self.few;
        }
        (0..=u16::MAX).filter(|&g| self.bits[g as usize / 64] >> (g % 64) & 1 != 0).collect()
    }
}
