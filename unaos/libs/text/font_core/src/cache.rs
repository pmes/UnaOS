//! The glyph cache: rendered coverage bitmaps keyed by (font id, glyph, size, subpixel x, subpixel y, hinting).
//! Sizes are keyed in 1/64 px; origins are quantized to [`SUBPIXEL_STEPS`] positions per pixel on each axis
//! (Skia's horizontal-text choice is 4 x positions, 1 y position; both axes are kept so vertical subpixel
//! placement costs nothing extra). When the cache reaches its entry cap it is cleared wholesale.

use crate::fmath::{floor, round};
use crate::hint::autofit::AutoHinter;
use crate::hint::Hinting;
use crate::raster::{rasterize_glyph_hinted_on, rasterize_glyph_on, GlyphBitmap, Refused, RenderMode};
use crate::trust::{self, Trust};
use crate::Font;
use alloc::collections::BTreeMap;

pub const SUBPIXEL_STEPS: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CacheKey {
    pub font: u32,
    pub glyph: u16,
    pub size_64: u32,
    pub sub_x: u8,
    pub sub_y: u8,
    pub hinting: Hinting,
}

/// Split a pixel coordinate into (integer pixel, subpixel step in 0..SUBPIXEL_STEPS).
pub fn split_position(x: f32) -> (i32, u8) {
    let q = round(x * SUBPIXEL_STEPS as f32) as i64;
    let s = SUBPIXEL_STEPS as i64;
    (q.div_euclid(s) as i32, q.rem_euclid(s) as u8)
}

pub struct GlyphCache {
    map: BTreeMap<CacheKey, Option<GlyphBitmap>>,
    cap: usize,
    /// Coverage mode for every glyph this cache renders (change it only on an empty cache).
    pub mode: RenderMode,
    /// Hinting for glyphs fetched with [`GlyphCache::get`] (part of every key, so it may change at any time).
    pub hinting: Hinting,
    hinters: BTreeMap<u32, AutoHinter>,
    /// What is remembered of each font that went over a budget; it outlives a cache that is full.
    trust: BTreeMap<u32, Trust>,
    clock: trust::Clock,
    /// Glyphs the heap had no room for: neither kept nor held against the font, so each is tried again when it is asked for again.
    pub no_room: u64,
    pub hits: u64,
    pub misses: u64,
}

impl GlyphCache {
    /// A cache rendering in `mode`.
    pub fn with_mode(cap: usize, mode: RenderMode) -> Self {
        let mut c = Self::new(cap);
        c.mode = mode;
        c
    }

    pub fn new(cap: usize) -> Self {
        GlyphCache {
            map: BTreeMap::new(),
            cap: cap.max(1),
            mode: RenderMode::Exact,
            hinting: Hinting::None,
            hinters: BTreeMap::new(),
            trust: BTreeMap::new(),
            clock: trust::Clock::default(),
            no_room: 0,
            hits: 0,
            misses: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.hinters.clear();
        self.trust.clear();
    }

    /// The time in ms, for the faces' records to age by ([`trust::Trust::forgive`]). Without it the questions asked are the clock.
    pub fn set_now(&mut self, ms: u64) {
        if self.clock.set(ms) {
            self.forgive();
        }
    }

    fn forgive(&mut self) {
        let now = self.clock.now();
        for (&id, _) in self.trust.iter().filter(|(_, t)| t.forgive(now)) {
            self.map.retain(|k, _| k.font != id);
        }
    }

    /// The bitmap for `glyph` of font `font_id` at `size` px with subpixel steps (`sub_x`, `sub_y`).
    /// `None` for glyphs without an outline, and for every glyph of a font that went over its budgets [`trust::STRIKES`] times.
    pub fn get(&mut self, font_id: u32, font: &Font, glyph: u16, size: f32, sub_x: u8, sub_y: u8) -> Option<&GlyphBitmap> {
        let key = CacheKey {
            font: font_id,
            glyph,
            size_64: floor(size * 64.0 + 0.5) as u32,
            sub_x: sub_x % SUBPIXEL_STEPS as u8,
            sub_y: sub_y % SUBPIXEL_STEPS as u8,
            hinting: self.hinting,
        };
        if self.clock.tick() {
            self.forgive();
        }
        if self.map.contains_key(&key) {
            self.hits += 1;
        } else {
            self.misses += 1;
            if self.map.len() >= self.cap {
                self.map.clear();
            }
            let name = trust::key(&[glyph as u64, key.size_64 as u64], b"");
            match self.trust.get(&font_id) {
                Some(t) if !t.trusted() || glyph == 0 && t.knows(name) => return None,
                Some(t) if t.knows(name) => return self.get(font_id, font, 0, size, sub_x, sub_y),
                _ => {}
            }
            let step = 1.0 / SUBPIXEL_STEPS as f32;
            let size_q = key.size_64 as f32 / 64.0;
            let (sx, sy) = (key.sub_x as f32 * step, key.sub_y as f32 * step);
            let d = match self.hinting {
                Hinting::None => rasterize_glyph_on(font, glyph, size_q, sx, sy, self.mode),
                h => {
                    let hinter = self.hinters.entry(font_id).or_insert_with(|| AutoHinter::new(font));
                    rasterize_glyph_hinted_on(font, hinter, glyph, size_q, sx, sy, self.mode, h)
                }
            };
            match d.refused {
                Some(Refused::Over) => self.trust.entry(font_id).or_default().strike(name, self.clock.now()),
                Some(Refused::NoRoom) => {
                    self.no_room += 1;
                    return None;
                }
                None => {}
            }
            self.map.insert(key, d.bitmap);
        }
        self.map.get(&key).and_then(|b| b.as_ref())
    }
}
