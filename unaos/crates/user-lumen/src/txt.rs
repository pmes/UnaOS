// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// KERNELFONT2 (rmbp-ledger B363, R85 item 10): the Lumen window's text, through `font_core::ui` — the ONE engine
// the kernel's `video::text` fulfils for the desktop (KERNELFONT, B359), linked here as a library (the R82 shape).
// The faces are DATA on the volume: AETHERFACES (LEDGER SR10252) — the Sans and Mono rows of font_core's ONE role
// table (`font_core::ui::FACES`: Inter, JetBrains Mono), read at start over SYS_PATH_READ through
// `font_core::ui::load_faces` from `/system/fonts/` (FAT card or UnaFS root) or `/boot/system/fonts/` (UnaFS SSD
// root, the card at /boot) — AETHERFACES2 (SR10255): the ONE fallback chain (`font_core::ui::CHAIN`) is read the first
// time a string holds a character those faces lack (`covers` / `extend_chain`; the transcript below is ASCII, so it is
// not read today: LUMEN-UTF8 owed) — into the heap the raised ELF window holds (WINDOW2, B361: 64 MiB). The chat is Inter, code
// JetBrains Mono, bold Inter's `wght` 600 instance (`Engine::bold_weight`). No face (no file surface, no file, a parse refusal) = the font8x8 grid this window had, and the
// start line says why (`font=font8x8 font_why=<w>`).
//
// The transcript is printable ASCII (App::add), so every advance is a per-byte table lookup built once from the
// engine, and every glyph is drawn unshaped (`draw_char_with`) at the summed advances: what wraps is exactly what
// draws, with no shaping on the paint path.

use alloc::vec::Vec;
use font_core::ui::{Engine, LoadErr, Role, Style};
use vein_ring3::files;

/// AETHERFACES (SR10252): the roles the window draws (the first, Sans, is required).
const ROLES: [Role; 2] = [Role::Sans, Role::Mono];
/// A face larger than this is refused (Inter's variable face is 880 KB).
const FACE_MAX: usize = 4 * 1024 * 1024;
/// The glyph cache bound (bytes): two sizes x three faces of the ASCII set fit many times over.
const CACHE: usize = 512 * 1024;
/// The line box with a face (px); the font8x8 grid keeps its 10.
pub const LH_TT: i32 = 15;
pub const LH_BITMAP: i32 = 10;

/// What a byte is drawn with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Sans,
    Bold,
    Mono,
}

pub struct Txt {
    eng: Engine<'static>,
    sans: Style,
    mono: Style,
    /// Baseline row inside the [`LH_TT`] line box.
    base: f32,
    /// Advances of 0x20..=0x7e for [`Kind`] Sans / Bold / Mono, px.
    adv: [[f32; 95]; 3],
    pub bytes: usize,
    /// The loaded Sans face's wire name (the start line's `font=`).
    name: &'static str,
    /// AETHERFACES2 (SR10255): the faces' directory, the chain read once, and that read's (faces, KiB, ms).
    dir: Option<&'static str>,
    chained: bool,
    chain: Option<(usize, usize, u64)>,
}

/// Why no face is drawing (the start line's `font_why=`).
pub enum Why {
    NoSurface(i64),
    Absent(i64),
    Size,
    Heap,
    Parse,
}

impl Why {
    pub fn put(&self, l: &mut dyn FnMut(&[u8], Option<i64>)) {
        match self {
            Why::NoSurface(e) => l(b"no-file-surface", Some(*e)),
            Why::Absent(e) => l(b"absent", Some(*e)),
            Why::Size => l(b"size", None),
            Why::Heap => l(b"heap", None),
            Why::Parse => l(b"parse", None),
        }
    }
}

/// Read one file whole over SYS_PATH_READ.
fn read(path: &[u8]) -> Result<Vec<u8>, Why> {
    // AETHERFACES2 D4 (SR10255): read WHOLE over Vein's `files::path_read` (on to a chunk of 0) into
    // a FACE_MAX buffer, truncated to what was read; a file filling the buffer is refused, never truncated. font_core
    // reads no files.
    let mut v: Vec<u8> = Vec::new();
    if v.try_reserve_exact(FACE_MAX).is_err() {
        return Err(Why::Heap);
    }
    v.resize(FACE_MAX, 0);
    // `files::read` returns a SHORT count when a chunk after the first fails (a truncated face): the loop is written
    // here over `files::path_read` with the policy MIDDEN.ELF / UNA.ELF / AETHER.ELF use — a chunk refused with EIO /
    // EAGAIN, or any chunk after the first, asked again twice, then the error; on to a chunk of 0.
    let (mut got, mut retries) = (0usize, 0u32);
    while got < FACE_MAX {
        let r = files::path_read(path, got as u64, &mut v[got..]);
        if r < 0 && retries < 2 && (got > 0 || r == una_abi::EIO || r == una_abi::EAGAIN) {
            retries += 1;
            continue;
        }
        if r < 0 {
            return Err(if r == -38 { Why::NoSurface(r) } else { Why::Absent(r) });
        }
        retries = 0;
        if r == 0 {
            break;
        }
        got += r as usize;
    }
    match got {
        0 => Err(Why::Absent(0)),
        n if n >= FACE_MAX => Err(Why::Size),
        n => {
            v.truncate(n);
            Ok(v)
        }
    }
}

/// Load the faces. `Err` = the font8x8 grid.
pub fn load() -> Result<Txt, Why> {
    let mut eng = Engine::new(CACHE);
    let l = match font_core::ui::load_faces(&mut eng, &ROLES, &mut |p: &[u8]| read(p)) {
        Ok(l) => l,
        Err(LoadErr::Read(w)) => return Err(w),
        Err(LoadErr::Parse) => return Err(Why::Parse),
    };
    let (bytes, name, dir) = (l.bytes, l.names.first().copied().unwrap_or("font8x8"), l.dir);
    let size = eng.fit_size(Role::Sans, None, LH_TT as f32).unwrap_or(12.0);
    let mrole = eng.draw_role(Role::Mono);
    let msize = eng.fit_size(mrole, None, LH_TT as f32).unwrap_or(12.0);
    let sans = Style::new(Role::Sans, false, size);
    let mono = Style::new(mrole, false, msize);
    let base = eng.baseline_in_cell(Role::Sans, size, LH_TT as f32);
    let mut t = Txt { eng, sans, mono, base, adv: [[0.0; 95]; 3], bytes, name, dir, chained: false, chain: None };
    for (k, st) in [sans, Style { bold: true, ..sans }, mono].into_iter().enumerate() {
        for c in 0x20u8..=0x7e {
            t.adv[k][(c - 0x20) as usize] = t.eng.measure(&[c], st);
        }
    }
    Ok(t)
}

impl Txt {
    pub fn name(&self) -> &'static str {
        self.name
    }
    #[inline]
    pub fn adv(&self, c: u8, k: Kind) -> f32 {
        let i = if (0x20..=0x7e).contains(&c) { (c - 0x20) as usize } else { (b'?' - 0x20) as usize };
        self.adv[k as usize][i]
    }
    /// Draw `s` with its line box's top at `y`, pen at `x`; each covered pixel goes to `put(x, y, coverage)`.
    /// Italic shears the upper half of the glyph one pixel right. Returns the pen after the last byte.
    pub fn draw(&mut self, x: f32, y: i32, s: &[u8], k: Kind, italic: bool, ink: u32, put: &mut dyn FnMut(i32, i32, u8)) -> f32 {
        let st = match k {
            Kind::Sans => self.sans,
            Kind::Bold => Style { bold: true, ..self.sans },
            Kind::Mono => self.mono,
        };
        if !self.chained && !s.is_ascii() {
            if let Ok(text) = core::str::from_utf8(s) {
                if !font_core::ui::covers(&self.eng, text) {
                    self.chained = true;
                    let t0 = vein_ring3::sys::now_ms();
                    let l = font_core::ui::extend_chain(&mut self.eng, self.dir, &mut |p: &[u8]| read(p));
                    self.chain = Some((l.faces, l.bytes / 1024, vein_ring3::sys::now_ms().saturating_sub(t0)));
                }
            }
        }
        let bl = y as f32 + self.base;
        let shear_above = (bl - st.size * 0.35) as i32;
        let mut pen = x;
        for &c in s {
            let ch = if (0x20..=0x7e).contains(&c) { c as char } else { '?' };
            let a = self.adv(c, k);
            if ch != ' ' {
                self.eng.draw_char_with(ch, st, pen, bl, ink & 0x00FF_FFFF, &mut |gx, gy, cov| {
                    let sh = if italic && gy < shear_above { 1 } else { 0 };
                    put(gx + sh, gy, cov)
                });
            }
            pen += a;
        }
        pen
    }
    /// AETHERFACES2 (SR10255): the chain read's (faces, KiB, ms), once, for the `:: LUMEN: chain … ::` line.
    pub fn take_chain(&mut self) -> Option<(usize, usize, u64)> {
        self.chain.take()
    }
}
