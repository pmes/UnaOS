//! Shaping and measuring (AETHERFONT M2): every width Aether lays out with comes from
//! `font_core::shape_fallback` over the run's face stack — bidi (UAX #9) runs in visual order, script runs,
//! per-grapheme-cluster fallback, GSUB (ligatures, contextual forms) and GPOS (kerning, marks), HarfBuzz-
//! identical on FONTBIDI's KATs. Results are cached in em per (selection, text, direction, ligatures).
//!
//! Spacing (css-text-3 §7.1, §8.2) is applied after shaping as Blink does: `letter-spacing` after every
//! grapheme cluster (and common ligatures off when it is non-zero), `word-spacing` on each word-separator
//! character.

use super::{run_faces, Face, FontSel};
use font_core::bidi::Direction;
use font_core::shape::{shape_fallback, ShapeOptions};
use std::collections::HashMap;
use std::rc::Rc;

/// One positioned glyph, in em of its face (multiply by the font size for px).
#[derive(Clone, Copy, Debug)]
pub struct ShapedGlyph {
    pub face: &'static Face,
    pub gid: u16,
    /// Byte offset of the cluster's first character in the shaped text.
    pub cluster: usize,
    pub adv: f32,
    pub dx: f32,
    /// Up is positive (font convention).
    pub dy: f32,
}

/// A shaped text: glyphs in visual order and the total advance (em).
#[derive(Debug, Default)]
pub struct Shaped {
    pub glyphs: Vec<ShapedGlyph>,
    pub width: f32,
}

type Key = (FontSel, String, u8, bool);

thread_local! {
    static CACHE: std::cell::RefCell<(u64, HashMap<Key, Rc<Shaped>>)> = std::cell::RefCell::new((0, HashMap::new()));
}

const CACHE_CAP: usize = 65_536;

fn dir_code(d: Direction) -> u8 {
    match d {
        Direction::Auto => 0,
        Direction::Ltr => 1,
        Direction::Rtl => 2,
    }
}

/// Shapes `text` in `sel` with paragraph direction `dir` (cached).
pub fn shape(sel: &FontSel, text: &str, dir: Direction, ligatures: bool) -> Rc<Shaped> {
    let generation = super::webfont::generation();
    let key: Key = (*sel, text.to_string(), dir_code(dir), ligatures);
    if let Some(s) = CACHE.with(|c| {
        let c = c.borrow();
        (c.0 == generation).then(|| c.1.get(&key).cloned()).flatten()
    }) {
        return s;
    }
    super::webfont::lazy_used(sel, text); let faces = run_faces(sel, text); // AETHERFONTFACELAZYLOAD (SR1253): the cache miss records the used family / style / code points (no allocation when no declared family is listed)
    let fonts: Vec<&font_core::Font> = faces.iter().map(|f| &f.font).collect();
    let opts = ShapeOptions { kerning: true, ligatures };
    let mut out = Shaped::default();
    if !fonts.is_empty() {
        for (fi, g) in if super::webfont::any_ranged(&faces) { super::webfont::shape_ranged(&faces, &fonts, text, &opts, dir) } else { shape_fallback(&fonts, text, &opts, dir) } { // AETHERFONTFACEURANGESHAPING (SR1260): a ranged web face draws only its unicode-range; range-less runs take the existing call
            let face = faces[fi];
            let upem = face.font.units_per_em.max(1) as f32;
            let s = ShapedGlyph {
                face,
                gid: g.glyph,
                cluster: g.cluster,
                adv: g.x_advance as f32 / upem,
                dx: g.x_offset as f32 / upem,
                dy: g.y_offset as f32 / upem,
            };
            out.width += s.adv;
            out.glyphs.push(s);
        }
    }
    let rc = Rc::new(out);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != generation || c.1.len() >= CACHE_CAP {
            *c = (generation, HashMap::new());
        }
        c.1.insert(key, rc.clone());
    });
    rc
}

/// A word-separator character for `word-spacing` (css-text-3 §7.1).
pub fn is_word_separator(c: char) -> bool {
    matches!(c, ' ' | '\u{00A0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039F}' | '\u{1091F}')
}

/// The measurer the line breaker and every painter use: shaped widths at one size with the run's spacing.
#[derive(Clone, Copy, Debug)]
pub struct Advancer {
    pub sel: FontSel,
    pub size: f32,
    pub letter_spacing: f32,
    pub word_spacing: f32,
    pub dir: Direction, pub small_caps: u8, pub ovr: u8,
}

impl Advancer {
    pub fn new(sel: FontSel, size: f32, letter_spacing: f32) -> Self {
        Advancer { sel, size, letter_spacing, word_spacing: 0.0, dir: Direction::Ltr, small_caps: 0, ovr: 0 }
    }
    pub fn with_word_spacing(mut self, ws: f32) -> Self {
        self.word_spacing = ws;
        self
    }
    pub fn with_dir(mut self, rtl: bool) -> Self {
        self.dir = if rtl { Direction::Rtl } else { Direction::Ltr };
        self
    }
    /// Ligatures are on unless letter-spacing is set (Blink's FontDescription rule).
    pub fn ligatures(&self) -> bool {
        self.letter_spacing == 0.0
    }
    pub fn shape(&self, s: &str) -> Rc<Shaped> {
        if self.ovr != 0 { return shape_override(&self.sel, s, self.dir, self.ligatures(), self.ovr); } shape(&self.sel, s, self.dir, self.ligatures())
    }
    /// Advance of one character in px.
    pub fn char(&self, c: char) -> f32 {
        let mut b = [0u8; 4];
        self.str(c.encode_utf8(&mut b))
    }
    /// Advance of `s` in px: the shaped width plus spacing.
    pub fn str(&self, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        if self.small_caps != 0 && self.dir != Direction::Rtl { return self.small_caps_pieces(s).iter().map(|(t, a)| a.str(t)).sum(); } let mut w = self.shape(s).width * self.size;
        if self.letter_spacing != 0.0 {
            w += self.letter_spacing * font_core::grapheme::clusters(s).len() as f32;
        }
        if self.word_spacing != 0.0 {
            w += self.word_spacing * s.chars().filter(|&c| is_word_separator(c)).count() as f32;
        }
        w
    }
    /// The glyphs of `s` placed from pen 0 in px: (glyph, x of its origin, y offset down, advance), spacing
    /// applied after each cluster's last glyph in visual order.
    pub fn place(&self, s: &str) -> Vec<(ShapedGlyph, f32, f32)> {
        let sh = self.shape(s);
        let mut out = Vec::with_capacity(sh.glyphs.len());
        let mut pen = 0.0f32;
        let starts: std::collections::HashSet<usize> = if self.letter_spacing != 0.0 {
            font_core::grapheme::clusters(s).into_iter().map(|(a, _)| a).collect()
        } else {
            Default::default()
        };
        for (i, g) in sh.glyphs.iter().enumerate() {
            out.push((*g, pen + g.dx * self.size, -g.dy * self.size));
            pen += g.adv * self.size;
            let last_of_cluster = sh.glyphs.get(i + 1).is_none_or(|n| n.cluster != g.cluster);
            if last_of_cluster {
                if self.letter_spacing != 0.0 && starts.contains(&g.cluster) {
                    pen += self.letter_spacing;
                }
                if self.word_spacing != 0.0 && s[g.cluster..].chars().next().is_some_and(is_word_separator) {
                    pen += self.word_spacing;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{face, SANS};

    #[test]
    fn kerning_ligatures_and_spacing_kat() {
        let sel = FontSel::new(SANS, 400, false);
        if !crate::loopback::test_fetch::has_font("") {
            return;
        }
        let f = face(&sel).expect("a font is installed: the stack ends at one");
        if !crate::loopback::test_fetch::has_font("Liberation Sans") {
            return;
        }
        if crate::loopback::test_fetch::font_here("Arial") {
            return crate::loopback::test_fetch::skipped("Arial itself is installed here, and is drawn before Liberation Sans");
        }
        assert_eq!(f.family, "Liberation Sans");
        let a = Advancer::new(sel, 16.0, 0.0);
        // GPOS kerning: "AV" is narrower than A + V
        assert!(a.str("AV") < a.char('A') + a.char('V') - 0.5, "{} vs {}", a.str("AV"), a.char('A') + a.char('V'));
        // letter-spacing after every cluster, word-spacing on spaces
        let ls = Advancer::new(sel, 16.0, 2.0);
        let w0 = Advancer::new(sel, 16.0, 0.0);
        assert!((ls.str("abc") - w0.str("abc") - 6.0).abs() < 0.3);
        let ws = Advancer::new(sel, 16.0, 0.0).with_word_spacing(5.0);
        assert!((ws.str("a b c") - w0.str("a b c") - 10.0).abs() < 1e-3);
        // placed glyphs end where the measure ends
        let p = ls.place("abc");
        let last = p.last().unwrap();
        assert!((last.1 + last.0.adv * 16.0 + 2.0 - ls.str("abc")).abs() < 1e-3);
    }

    #[test]
    fn rtl_runs_come_out_in_visual_order() {
        let sel = FontSel::new(SANS, 400, false);
        if !crate::loopback::test_fetch::has_font("") {
            return;
        }
        assert!(face(&sel).is_some(), "a font is installed: the stack ends at one");
        // "ab אב": the Hebrew run is reversed in visual order (alef U+05D0 drawn right of bet U+05D1)
        let s = "ab \u{05D0}\u{05D1}";
        let sh = shape(&sel, s, Direction::Ltr, true);
        let clusters: Vec<usize> = sh.glyphs.iter().map(|g| g.cluster).collect();
        let alef = s.find('\u{05D0}').unwrap();
        let bet = s.find('\u{05D1}').unwrap();
        let pa = clusters.iter().position(|&c| c == alef).unwrap();
        let pb = clusters.iter().position(|&c| c == bet).unwrap();
        assert!(pb < pa, "bet before alef visually: {clusters:?}");
    }
}

// ---- AETHERFONTVARIANTSMALLCAPS (LEDGER SR800): synthesized small capitals, the run split by case (named tail block) ----

impl Advancer {
    /// AETHERFONTVARIANTSMALLCAPS (SR800): synthesize small capitals (`layout_core::paint::small_caps_synth`): [`Advancer::str`]
    /// and the painters (`render::draw_shaped` / `draw_text_shadows`) take the run as [`Advancer::small_caps_pieces`].
    pub fn with_small_caps(mut self, on: u8) -> Self {
        self.small_caps = on;
        self
    }

    /// AETHERFONTVARIANTSMALLCAPS (SR800): `s` as the pieces it is shaped in, left to right: each of
    /// `layout_core::inline::small_caps_segments`, a small one uppercased with this advancer at
    /// `size x SMALL_CAPS_SCALE`, the rest as is at the full size; every piece keeps the selection (the same face stack)
    /// and the spacing in px, with `small_caps` off. LTR only (owed AETHER-FONT-VARIANT-CAPS-BIDI): an RTL advancer
    /// is one piece, itself unsplit.
    pub fn small_caps_pieces(&self, s: &str) -> Vec<(String, Advancer)> {
        let plain = Advancer { small_caps: 0, ..*self };
        if self.dir == Direction::Rtl {
            return vec![(s.to_string(), plain)];
        }
        let small = Advancer { size: self.size * layout_core::inline::SMALL_CAPS_SCALE, ..plain };
        layout_core::inline::small_caps_segments(s, self.small_caps & layout_core::paint::CAPS_ALL != 0)
            .into_iter()
            .map(|(r, lower)| if lower { (s[r].to_uppercase(), small) } else { (s[r].to_string(), plain) })
            .collect()
    }
}

// ---- AETHERCSSOMUNICODEBIDI (LEDGER SR1008): unicode-bidi override through the shaper's own X1-X8 (named tail block) ----

impl Advancer {
    /// AETHERCSSOMUNICODEBIDI (SR1008): the run's bidi override: 0 none, 1 left-to-right (LRO), 2 right-to-left (RLO).
    pub fn with_bidi_override(mut self, ovr: u8) -> Self {
        self.ovr = ovr;
        self
    }
}

/// AETHERCSSOMUNICODEBIDI (SR1008): css-writing-modes-4 §2.4.2: an overridden run is the text between LRO (`ovr` 1) or
/// RLO (`ovr` 2) and PDF, so font_core's own explicit-level resolution (UAX #9 X4 / X5) forces every character to the
/// override direction and the run's reordering is suppressed. The marks are X9-removed default ignorables (zero-width
/// glyphs, no fallback face): their glyphs are dropped and every cluster is shifted back onto `text`.
fn shape_override(sel: &FontSel, text: &str, dir: Direction, ligatures: bool, ovr: u8) -> Rc<Shaped> {
    let open = if ovr == 2 { '\u{202E}' } else { '\u{202D}' };
    let o = open.len_utf8();
    let wrapped = format!("{open}{text}\u{202C}");
    let sh = shape(sel, &wrapped, dir, ligatures);
    let mut out = Shaped::default();
    for g in sh.glyphs.iter().filter(|g| g.cluster >= o && g.cluster < o + text.len()) {
        out.width += g.adv;
        out.glyphs.push(ShapedGlyph { cluster: g.cluster - o, ..*g });
    }
    Rc::new(out)
}
