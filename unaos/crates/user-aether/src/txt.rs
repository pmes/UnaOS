// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERMETAL (SR66): the page's text through `font_core::ui` — the ONE engine the kernel's `video::text` fulfils
// and LUMEN.ELF draws with (KERNELFONT2, B363) — linked as a library. The faces are DATA on the volume, read at
// start from `/system/fonts/` (or `/boot/system/fonts/`, the card under a UnaFS root): AETHERFACES (LEDGER SR10252)
// — the rows of font_core's ONE role table (`font_core::ui::FACES`) for every role a page draws: Inter (Sans,
// required), JetBrains Mono (Mono), the Serif row when one is vendored (none is: serif draws the stand-in), then the ONE
// fallback chain (`font_core::ui::CHAIN`: Noto Sans, the optional Noto script faces) through `font_core::ui::load_chain`,
// eagerly (a page is any script). Every face is variable: a CSS
// weight is the face's `wght` instance. Unlike Lumen (printable ASCII, a per-byte advance table) the page is UTF-8,
// so every run is SHAPED (`Engine::measure` / `Engine::draw_with`): what the line breaker measured is exactly what
// paints. Italic is a shear of the upright face (no italic face is vendored).
//
// No face (no file surface, no file, a parse refusal) = the font8x8 grid: every glyph 8 px wide on a 10 px line,
// sizes ignored, non-ASCII drawn as '?', and the start line says why (`font=font8x8 font_why=<w>`).
//
// LAYOUTCORE (SR76, AETHERMETAL M2): [`Fonts`] is this crate's side of `layout_core::Fonts` — the engine's
// measure and browser line metrics for a `FontSel`; the role a family-list id asks for is font_core's ONE
// generic-family table's (`layout_core::family_role`), drawn with `Engine::draw_role` (the stand-in when no face of
// it is loaded); the core's own line breaker (`layout_core::lines`, the host's algorithm) on top.

use alloc::vec::Vec;
use core::cell::RefCell;
use font_core::ui::{Engine, LoadErr, Role, Style as FStyle};
use layout_core::{Adv, FontSel};

/// A face larger than this is refused (Inter's variable face is 880 KB).
const FACE_MAX: usize = 4 * 1024 * 1024;
/// The glyph cache bound (bytes): a page uses a handful of sizes x the loaded faces.
const CACHE: usize = 1024 * 1024;
/// AETHERFACES-VARSPEED (SR10255): the shaped-run cache a page needs — its layout measures every word and line and its
/// paint draws the same runs again; at the engine's default 64 the paint re-shaped what the layout had just shaped.
const RUNS: usize = 1024;
/// AETHERFACES (SR10252): the primary roles a page draws, in load order (the first, Sans, is required); the chain follows.
const ROLES: [Role; 3] = [Role::Sans, Role::Mono, Role::Serif];

pub struct Txt {
    eng: Option<Engine<'static>>,
    mono: bool,
    pub bytes: usize,
    pub faces: usize,
    /// PDF4KERNEL (rmbp-ledger B999): the regular Sans and Mono faces' bytes (leaked with the engine's), the `Fallback`
    /// pdf.rs draws a PDF's unembedded fonts with; None when the face is not on the volume.
    pub sans_face: Option<&'static [u8]>,
    pub mono_face: Option<&'static [u8]>,
    /// AETHERFACES (SR10252): the wire names of the loaded faces, in load order (the start line's `face_names=`).
    pub names: Vec<&'static str>,
}

/// Why no face is drawing (the start line's `font_why=`).
pub enum Why {
    Absent(i64),
    Parse,
}

impl Why {
    pub fn name(&self) -> &'static [u8] {
        match self {
            Why::Absent(_) => b"absent",
            Why::Parse => b"parse",
        }
    }
    pub fn code(&self) -> i64 {
        match self {
            Why::Absent(e) => *e,
            Why::Parse => 0,
        }
    }
}

/// Load the faces. `Err` = the font8x8 grid (the `Txt` it carries draws with it).
pub fn load() -> (Txt, Option<Why>) {
    let mut eng = Engine::new(CACHE);
    eng.set_run_cap(RUNS);
    let none = |w| (Txt { eng: None, mono: false, bytes: 0, faces: 0, sans_face: None, mono_face: None, names: Vec::new() }, Some(w));
    // A face is read WHOLE (font_core::ui::read_whole: a short chunk is not the end); without SYS_PATH_READ, the classic
    // handle verbs, a file at or over FACE_MAX refused, never truncated (read_file stops at the cap).
    let mut read = |p: &[u8]| -> Result<Vec<u8>, i64> {
        match font_core::ui::read_whole(p, FACE_MAX, una_abi::PATH_IO_MAX, &mut |p, off, b| crate::sys::path_read(p, off, b)) {
            Err(e) if e == una_abi::ENOSYS => match crate::sys::read_file(p, FACE_MAX) {
                Ok((v, _)) if v.len() >= FACE_MAX => Err(una_abi::ERANGE),
                Ok((v, _)) => Ok(v),
                Err(e) => Err(e),
            },
            r => r,
        }
    };
    match font_core::ui::load_chain(&mut eng, &ROLES, &mut read) {
        Ok(l) => {
            let mono = eng.has(Role::Mono);
            (Txt { eng: Some(eng), mono, bytes: l.bytes, faces: l.faces, sans_face: l.sans, mono_face: l.mono, names: l.names }, None)
        }
        Err(LoadErr::Read(e)) => none(Why::Absent(e)),
        Err(LoadErr::Parse) => none(Why::Parse),
    }
}

impl Txt {
    /// AETHERFACES (SR10252): the role `sel`'s family list asks for (font_core's table, through layout_core's fixed ids),
    /// drawn with `Engine::draw_role` (Serif draws the stand-in while no serif face is vendored); the CSS weight is the
    /// variable face's `wght` instance.
    fn fstyle(&self, sel: FontSel, size: f32) -> FStyle {
        let asked = layout_core::family_role(sel.family);
        let role = self.eng.as_ref().map_or(Role::Sans, |e| e.draw_role(asked));
        FStyle::new(role, sel.weight >= 600, size).with_weight(sel.weight)
    }

    /// AETHERFACES (SR10252): (asked role, drawn role, the drawn primary face's wire name) for `sel` — the families witness.
    pub fn face_of(&self, sel: FontSel) -> (Role, Role, &'static str) {
        let asked = layout_core::family_role(sel.family);
        match self.eng.as_ref() {
            Some(e) => {
                let drew = e.draw_role(asked);
                (asked, drew, e.primary_name(drew, false).unwrap_or("none"))
            }
            None => (asked, Role::Sans, "font8x8"),
        }
    }

    /// Advance width of `s` in `sel` at `size`, px.
    pub fn measure(&mut self, s: &str, sel: FontSel, size: f32) -> f32 {
        let fs = self.fstyle(sel, size);
        match self.eng.as_mut() {
            Some(e) => e.measure(s.as_bytes(), fs),
            None => 8.0 * s.chars().count() as f32,
        }
    }

    /// (ascent, descent, line gap) in px — the primary face's browser line metrics, each rounded as Chromium
    /// rounds them (the host's `text_host::line_metrics`); the font8x8 grid is (8, 2, 0).
    pub fn line_metrics(&self, sel: FontSel, size: f32) -> (f32, f32, f32) {
        let fs = self.fstyle(sel, size);
        match self.eng.as_ref().and_then(|e| e.line_metrics(fs.role, fs.size)) {
            Some((a, d, lh)) => {
                let r = layout_core::fmath::round;
                (r(a), r(d), r(lh - a - d).max(0.0))
            }
            None => (8.0, 2.0, 0.0),
        }
    }

    /// AETHER-CAPTIONEXTENTS (SR453): (ascent, descent) in px UNROUNDED — the primary face's browser line metrics as
    /// `Engine::line_metrics` scales them, before [`Txt::line_metrics`] rounds them: the host render/mod.rs
    /// `text_extents` on this ring, what a push button's caption centres its line by; the font8x8 grid is (8, 2).
    /// AETHER-CAPTIONFACE (SR457): read from the face and instance the run DRAWS with — `Engine::primary_instance` of
    /// `sel`'s style (the weight's face, bold at weight >= 600, at its draw `wght` / `opsz`), not the role's regular
    /// slot: the host's `text_extents` reads the weight's face it draws, as Chrome reads the used font's metrics.
    pub fn extents(&self, sel: FontSel, size: f32) -> (f32, f32) {
        let fs = self.fstyle(sel, size);
        match self.eng.as_ref().and_then(|e| e.primary_instance(&fs)) {
            Some(f) => {
                let (a, d, _) = f.line_metrics();
                let s = size / f.units_per_em.max(1) as f32;
                (a as f32 * s, -(d as f32) * s)
            }
            None => (8.0, 2.0),
        }
    }

    /// The x-height in px (OS/2 sxHeight of the role's regular face; half the size without one).
    pub fn x_height(&self, sel: FontSel, size: f32) -> f32 {
        let fs = self.fstyle(sel, size);
        let Some(e) = self.eng.as_ref() else { return size * 0.5 };
        let slot = e.slots().iter().find(|s| s.role == fs.role && !s.bold).or_else(|| e.slots().first());
        match slot.and_then(|s| s.font.os2.and_then(|o| o.x_height).map(|x| (x, s.font.units_per_em))) {
            Some((x, upem)) if x > 0 && upem > 0 => x as f32 * size / upem as f32,
            _ => size * 0.5,
        }
    }

    /// Draw `s` with its pen origin at (`x`, `baseline`) in `sel` at `size`; covered pixels go to
    /// `put(x, y, coverage)`. Italic is a shear of the upright face.
    pub fn draw(&mut self, x: f32, baseline: f32, s: &str, sel: FontSel, size: f32, ink: u32, put: &mut dyn FnMut(i32, i32, u8)) {
        let fs = self.fstyle(sel, size);
        let italic = sel.italic;
        let ink = ink & 0x00FF_FFFF;
        match self.eng.as_mut() {
            Some(e) => {
                let bl = baseline as i32;
                e.draw_with(s.as_bytes(), fs, x, baseline, None, None, ink, &mut |gx, gy, cov| {
                    let sh = if italic && gy < bl { ((bl - gy) as f32 * 0.22) as i32 } else { 0 };
                    put(gx + sh, gy, cov)
                });
            }
            None => {
                let mut pen = x as i32;
                let top = baseline as i32 - 8;
                for ch in s.chars() {
                    let c = if (' '..='~').contains(&ch) { ch as usize } else { b'?' as usize };
                    let rows = font8x8::legacy::BASIC_LEGACY[c];
                    for (ry, row) in rows.iter().enumerate() {
                        for cx in 0..8 {
                            if row & (1 << cx) != 0 {
                                let sh = if italic { (7 - ry as i32) / 3 } else { 0 };
                                put(pen + cx + sh, top + ry as i32, 255);
                                if fs.bold {
                                    put(pen + cx + sh + 1, top + ry as i32, 255);
                                }
                            }
                        }
                    }
                    pen += 8;
                }
            }
        }
    }

    /// The face body text draws with: the loaded Sans primary's wire name (`inter`), else the bitmap grid's.
    pub fn name(&self) -> &'static [u8] {
        match self.eng.as_ref().and_then(|e| e.primary_name(Role::Sans, false)) {
            Some(n) => n.as_bytes(),
            None => b"font8x8",
        }
    }
}

/// `layout_core::Fonts` over [`Txt`]. The engine's run and glyph caches mutate on every measure, and the core
/// shares one provider across its formatter (`&self`), so the engine sits in a `RefCell`.
pub struct Fonts(pub RefCell<Txt>);

impl layout_core::Fonts for Fonts {
    fn has_face(&self, _sel: FontSel) -> bool {
        true // the font8x8 grid answers when no face loaded: text is never dropped
    }
    fn measure(&self, run: &str, adv: &Adv) -> f32 {
        if run.is_empty() {
            return 0.0;
        }
        let mut w = self.0.borrow_mut().measure(run, adv.sel, adv.size);
        if adv.letter_spacing != 0.0 {
            w += adv.letter_spacing * font_core::grapheme::clusters(run).len() as f32;
        }
        if adv.word_spacing != 0.0 {
            w += adv.word_spacing * run.chars().filter(|&c| c == ' ' || c == '\u{00A0}').count() as f32;
        }
        w
    }
    fn line_metrics(&self, sel: FontSel, size: f32) -> (f32, f32, f32) {
        self.0.borrow().line_metrics(sel, size)
    }
    fn x_height(&self, sel: FontSel, size: f32) -> f32 {
        self.0.borrow().x_height(sel, size)
    }
}
