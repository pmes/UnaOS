// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERMETAL (SR66): the page's text through `font_core::ui` — the ONE engine the kernel's `video::text` fulfils
// and LUMEN.ELF draws with (KERNELFONT2, B363) — linked as a library. The faces are DATA on the volume, read at
// start from `/system/fonts/` (or `/boot/system/fonts/`, the card under a UnaFS root), Lumen's two directories:
// DejaVu Sans (required), Sans Bold, Sans Mono, Sans Mono Bold. Unlike Lumen (printable ASCII, a per-byte advance
// table) the page is UTF-8, so every run is SHAPED (`Engine::measure` / `Engine::draw_with`): what the line breaker
// measured is exactly what paints. Italic is a shear of the regular face (no oblique face is staged).
//
// No face (no file surface, no file, a parse refusal) = the font8x8 grid: every glyph 8 px wide on a 10 px line,
// sizes ignored, non-ASCII drawn as '?', and the start line says why (`font=font8x8 font_why=<w>`).
//
// LAYOUTCORE (SR76, AETHERMETAL M2): [`Fonts`] is this crate's side of `layout_core::Fonts` — the engine's
// measure and browser line metrics for a `FontSel` (family list 2 = the mono face, any other the sans face;
// weight >= 600 the bold face), the core's own line breaker (`layout_core::lines`, the host's algorithm) on top.

use alloc::vec::Vec;
use core::cell::{RefCell, RefMut};
use font_core::ui::{Engine, Role, Style as FStyle};
use font_core::{Allowance, Font, FrameBudget};
use layout_core::{Adv, FontSel};

/// Where the builder stages the faces (KERNELFONT's `video::text::DIR` / `DIR_CARD`, Lumen's `txt::DIRS`).
const DIRS: [&[u8]; 2] = [b"/system/fonts/", b"/boot/system/fonts/"];
/// (file, role, bold). The first is REQUIRED.
const FACES: [(&[u8], Role, bool); 4] = [
    (b"DejaVuSans.ttf", Role::Sans, false),
    (b"DejaVuSans-Bold.ttf", Role::Sans, true),
    (b"DejaVuSansMono.ttf", Role::Mono, false),
    (b"DejaVuSansMono-Bold.ttf", Role::Mono, true),
];
const NAMES: [&str; 4] = ["dejavu-sans", "dejavu-sans-bold", "dejavu-mono", "dejavu-mono-bold"];
/// A face larger than this is refused (DejaVu Sans is 760 KB).
const FACE_MAX: usize = 4 * 1024 * 1024;
/// The glyph cache bound (bytes): a page uses a handful of sizes x four faces.
const CACHE: usize = 1024 * 1024;
/// The browser's own text has a cache of its own: three sizes of the regular face.
const BAR_CACHE: usize = 256 * 1024;

pub struct Txt {
    eng: Option<Engine<'static>>,
    mono: bool,
    pub bytes: usize,
    pub faces: usize,
    /// PDF4KERNEL (rmbp-ledger B999): the regular Sans and Mono faces' bytes (leaked with the engine's), the `Fallback`
    /// pdf.rs draws a PDF's unembedded fonts with; None when the face is not on the volume.
    pub sans_face: Option<&'static [u8]>,
    pub mono_face: Option<&'static [u8]>,
    /// AETHERFONT (LEDGER SR10231): each face after the first that did NOT load, and why — said on the start line
    /// (`missing=<name>:<why>:<code>`), so a face the engine's fallback stands in for is never silent.
    pub missing: [Option<Why>; 4],
}

/// Why no face is drawing (the start line's `font_why=`).
#[derive(Clone, Copy)]
pub enum Why {
    Absent(i64),
    Parse,
    /// AETHERFONT (SR10231): the file is there and the read was refused part-way or before the first byte (an errno
    /// other than -ENOENT, e.g. -EIO, or -EAGAIN past the retry budget).
    Read(i64),
}

impl Why {
    pub fn name(&self) -> &'static [u8] {
        match self {
            Why::Absent(_) => b"absent",
            Why::Parse => b"parse",
            Why::Read(_) => b"read",
        }
    }
    pub fn code(&self) -> i64 {
        match self {
            Why::Absent(e) | Why::Read(e) => *e,
            Why::Parse => 0,
        }
    }
}

/// Load the faces. `Err` = the font8x8 grid (the `Txt` it carries draws with it).
pub fn load() -> (Txt, Option<Why>) {
    load_by(&|path| vein_ring3::files::read_whole(path, FACE_MAX))
}

/// [`load`], the files read by `read`.
pub fn load_by(read: &dyn Fn(&[u8]) -> Result<Vec<u8>, i64>) -> (Txt, Option<Why>) {
    let mut eng = Engine::new(CACHE);
    let mut bytes = 0usize;
    let mut faces = 0usize;
    let mut dir: Option<&[u8]> = None;
    let mut first_err = Why::Absent(0);
    let mut missing: [Option<Why>; 4] = [None; 4];
    let (mut sans, mut mono_bytes): (Option<&'static [u8]>, Option<&'static [u8]>) = (None, None); // PDF4KERNEL (B999)
    for (k, &(file, role, bold)) in FACES.iter().enumerate() {
        let mut got: Option<Vec<u8>> = None;
        for d in DIRS.iter().filter(|d| dir.map_or(true, |x| x == **d)) {
            let mut p = [0u8; 64];
            let n = d.len() + file.len();
            p[..d.len()].copy_from_slice(d);
            p[d.len()..n].copy_from_slice(file);
            match read(&p[..n]) {
                Ok(v) if !v.is_empty() => {
                    got = Some(v);
                    dir = Some(d);
                    break;
                }
                Ok(_) => {
                    if k == 0 {
                        first_err = Why::Absent(0);
                    }
                    missing[k] = Some(Why::Absent(0));
                }
                Err(e) => {
                    let w = if e == una_abi::ENOENT { Why::Absent(e) } else { Why::Read(e) }; // AETHERFONT (SR10231)
                    if k == 0 {
                        first_err = w;
                    }
                    missing[k] = Some(w);
                }
            }
        }
        let Some(v) = got else {
            if k == 0 {
                return (Txt { eng: None, mono: false, bytes: 0, faces: 0, sans_face: None, mono_face: None, missing }, Some(first_err));
            }
            continue; // bold / mono absent: the engine's fallback stack draws them with what is there
        };
        let len = v.len();
        let data: &'static [u8] = alloc::boxed::Box::leak(v.into_boxed_slice());
        match Font::parse(data) {
            Ok(f) => {
                match k {
                    0 => sans = Some(data), // PDF4KERNEL (B999): the regular faces, pdf.rs's Fallback
                    2 => mono_bytes = Some(data),
                    _ => {}
                }
                eng.add_face(NAMES[k], role, bold, f);
                bytes += len;
                faces += 1;
                missing[k] = None; // read from a later directory after a miss in an earlier one
            }
            Err(_) if k == 0 => return (Txt { eng: None, mono: false, bytes: 0, faces: 0, sans_face: None, mono_face: None, missing }, Some(Why::Parse)),
            Err(_) => missing[k] = Some(Why::Parse),
        }
    }
    let mono = eng.has(Role::Mono);
    (Txt { eng: Some(eng), mono, bytes, faces, sans_face: sans, mono_face: mono_bytes, missing }, None)
}

impl Txt {
    /// The same faces under an engine of its own: its own cache of `cap` bytes, records and allowance.
    fn apart(&self, cap: usize) -> Txt {
        let eng = self.eng.as_ref().map(|e| {
            let mut own = Engine::new(cap);
            for s in e.slots() {
                own.add_face(s.name, s.role, s.bold, s.font);
            }
            own
        });
        Txt { eng, ..*self }
    }

    fn fstyle(&self, sel: FontSel, size: f32) -> FStyle {
        let role = if sel.family == layout_core::MONO && self.mono { Role::Mono } else { Role::Sans };
        FStyle::new(role, sel.weight >= 600, size)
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
    /// AETHER-CAPTIONFACE (SR457): read from the face and instance the run DRAWS with — `Engine::style_metrics` of
    /// `sel`'s style (the weight's face, bold at weight >= 600, at its draw `wght` / `opsz`), not the role's regular
    /// slot: the host's `text_extents` reads the weight's face it draws, as Chrome reads the used font's metrics.
    pub fn extents(&self, sel: FontSel, size: f32) -> (f32, f32) {
        let fs = self.fstyle(sel, size);
        self.eng.as_ref().and_then(|e| e.style_metrics(&fs)).map_or((8.0, 2.0), |(a, d, _)| (a, d))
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
        #[cfg(test)]
        DRAWN.with_borrow_mut(|d| d.push(alloc::string::String::from(s)));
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

    /// AETHERFONT (SR10231): the wire name of face `k` (the start line's `missing=`).
    pub fn face_name(k: usize) -> &'static [u8] {
        NAMES.get(k).map_or(b"?", |n| n.as_bytes())
    }

    pub fn name(&self) -> &'static [u8] {
        if self.eng.is_some() { b"dejavu-sans" } else { b"font8x8" }
    }
}

#[cfg(test)]
std::thread_local! {
    /// Every text this thread has drawn.
    pub static DRAWN: RefCell<Vec<alloc::string::String>> = const { RefCell::new(Vec::new()) };
}

/// `layout_core::Fonts` over [`Txt`]. The engine's run and glyph caches mutate on every measure, and the core
/// shares one provider across its formatter (`&self`), so the engine sits in a `RefCell`.
///
/// FONTSIZE (LEDGER SR10610): the page's text is the first; the browser's own ([`Fonts::ui`]: the address bar, the tabs, the menu, the
/// status line) is drawn by an engine apart, with its own cache and allowance, so nothing a page does can leave the address blank.
///
/// The last is what the browser shows of its addresses, kept from paint to paint.
pub struct Fonts(pub RefCell<Txt>, RefCell<Txt>, RefCell<[Allowance; 5]>, pub crate::elide::Addresses);

/// Who draws: each has an allowance for the new font work of one frame, and what is put off comes in a later turn of the main loop,
/// so the keys and the pointer are read in between. The browser's own parts do not grow, and what they put off has the window painted
/// again every two seconds at most.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    /// The page's layout, and its paint.
    Layout,
    Paint,
    /// The browser's text that a page has a say in: the status line's link, the tabs' titles.
    Status,
    Names,
    /// The address and the browser's own words.
    Bar,
}

impl Fonts {
    pub fn new(t: Txt) -> Self {
        let ui = t.apart(BAR_CACHE);
        Fonts(RefCell::new(t), RefCell::new(ui), RefCell::new([FrameBudget::frame, FrameBudget::frame, FrameBudget::steady, FrameBudget::steady, FrameBudget::steady].map(|f| Allowance::new(f()))), Default::default())
    }
    /// A new page starts with a frame's budget again.
    pub fn new_page(&self) {
        let mut a = self.2.borrow_mut();
        for p in [Part::Layout, Part::Paint] {
            a[p as usize] = Allowance::new(FrameBudget::frame());
        }
    }
    /// The browser's own text, never the page's.
    pub fn ui(&self) -> RefMut<'_, Txt> {
        self.1.borrow_mut()
    }
    fn of(&self, p: Part) -> &RefCell<Txt> {
        if matches!(p, Part::Layout | Part::Paint) { &self.0 } else { &self.1 }
    }
    /// `draw` on the allowance of `p`. Parts of one engine do not nest.
    pub fn part<R>(&self, p: Part, draw: impl FnOnce() -> R) -> R {
        self.begin(p);
        let r = draw();
        self.end(p);
        r
    }
    pub fn begin(&self, p: Part) {
        if let Some(e) = self.of(p).borrow_mut().eng.as_mut() {
            e.set_now(crate::now_ms());
            e.begin_frame(self.2.borrow()[p as usize].frame());
        }
    }
    pub fn end(&self, p: Part) {
        if let Some(f) = self.of(p).borrow_mut().eng.as_mut().and_then(Engine::end_frame) {
            self.2.borrow_mut()[p as usize].done(&f, crate::now_ms());
        }
    }
    /// Whether to lay out again now, and whether to paint again, for what was put off: said one time.
    pub fn owed_layout(&self) -> bool {
        self.2.borrow_mut()[Part::Layout as usize].owed(crate::now_ms())
    }
    pub fn owed_paint(&self) -> bool {
        let now = crate::now_ms();
        self.2.borrow_mut()[Part::Paint as usize..].iter_mut().fold(false, |o, a| a.owed(now) || o)
    }
}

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
