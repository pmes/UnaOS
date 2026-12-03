// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// MIDDENTWIN (LEDGER SR75): the shell window's text through `font_core::ui` — LUMEN.ELF's txt.rs (KERNELFONT2,
// rmbp-ledger B363) cut to what a terminal draws: ONE monospace face — AETHERFACES (LEDGER SR10252): the Mono row of font_core's ONE role table
// (`font_core::ui::FACES`: JetBrains Mono), read at start through `font_core::ui::load_faces`, and the ONE fallback
// chain (AETHERFACES2, SR10255: `font_core::ui::CHAIN`, Noto Sans + the Noto script faces) read the first time a
// string holds a character the loaded face lacks (`covers` / `extend_chain`), over
// SYS_PATH_READ from `/system/fonts/` (FAT card or UnaFS root) or `/boot/system/fonts/` (UnaFS SSD root, the
// card at /boot) into the heap the ELF window holds. No face (no file surface, no file, a parse refusal) = the
// font8x8 grid, and the start line says why (`font=font8x8 font_why=<w>`).
//
// The scrollback is UTF-8 (control characters folded to '?'); every CHARACTER takes one cell and is drawn unshaped
// (`draw_char_with`, which walks the chain for a character the Mono face lacks): what wraps is exactly what draws.

use alloc::vec::Vec;
use font_core::ui::{Engine, LoadErr, Role, Style};

/// AETHERFACES2 (SR10255): the terminal face loaded at start; the chain (`font_core::ui::CHAIN`) comes later, when needed.
const ROLES: [Role; 1] = [Role::Mono];
const FACE_MAX: usize = 4 * 1024 * 1024;
const CACHE: usize = 256 * 1024;
/// The line box with a face (px); the font8x8 grid's is 10.
pub const LH_TT: i32 = 14;
pub const LH_BITMAP: i32 = 10;

pub struct Txt {
    eng: Engine<'static>,
    st: Style,
    base: f32,
    /// The cell advance (px), the face's `M`.
    pub cell: f32,
    pub name: &'static str,
    pub bytes: usize,
    /// AETHERFACES2 (SR10255): the directory the face came from (where the chain is read), and the chain read once:
    /// `chain` = (faces, KiB, ms) of that read, taken by the caller for its wire line ([`Txt::take_chain`]).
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
    pub fn word(&self) -> (&'static [u8], Option<i64>) {
        match self {
            Why::NoSurface(e) => (b"no-file-surface", Some(*e)),
            Why::Absent(e) => (b"absent", Some(*e)),
            Why::Size => (b"size", None),
            Why::Heap => (b"heap", None),
            Why::Parse => (b"parse", None),
        }
    }
}

fn read(path: &[u8]) -> Result<Vec<u8>, Why> {
    // AETHERFACES2 D4 (SR10255): read WHOLE by this app's own whole-file reader (`fsio::read_from`: on to a chunk of 0);
    // a file reaching FACE_MAX is refused, never truncated. font_core reads no files.
    let Ok(p) = core::str::from_utf8(path) else { return Err(Why::Absent(una_abi::EINVAL)) };
    match crate::fsio::read_from(p, 0, FACE_MAX) {
        Ok(v) if v.is_empty() => Err(Why::Absent(0)),
        Ok(v) if v.len() >= FACE_MAX => Err(Why::Size),
        Ok(v) => Ok(v),
        Err(r) if r == una_abi::ENOMEM => Err(Why::Heap),
        Err(r) if r == una_abi::ENOSYS => Err(Why::NoSurface(r)),
        Err(r) => Err(Why::Absent(r)),
    }
}

/// Load the face. `Err` = the font8x8 grid.
pub fn load() -> Result<Txt, Why> {
    let mut eng = Engine::new(CACHE);
    let l = match font_core::ui::load_faces(&mut eng, &ROLES, &mut |p: &[u8]| read(p)) {
        Ok(l) => l,
        Err(LoadErr::Read(w)) => return Err(w),
        Err(LoadErr::Parse) => return Err(Why::Parse),
    };
    let role = eng.draw_role(Role::Mono);
    let size = eng.fit_size(role, None, LH_TT as f32).unwrap_or(12.0);
    let st = Style::new(role, false, size);
    let base = eng.baseline_in_cell(role, size, LH_TT as f32);
    let cell = eng.measure(b"M", st).max(1.0);
    Ok(Txt { eng, st, base, cell, name: l.names.first().copied().unwrap_or("font8x8"), bytes: l.bytes, dir: l.dir, chained: false, chain: None })
}

impl Txt {
    /// Draw `s` (UTF-8; one character per cell) on the fixed cell with its line box's top at `y`, pen at `x`; each
    /// covered pixel goes to `put(x, y, coverage)`. The first string holding a character no loaded face covers reads the
    /// chain (once, synchronously: that frame is late by the read).
    pub fn draw(&mut self, x: f32, y: i32, s: &[u8], ink: u32, put: &mut dyn FnMut(i32, i32, u8)) {
        let text = core::str::from_utf8(s).unwrap_or("?");
        if !self.chained && !text.is_ascii() && !font_core::ui::covers(&self.eng, text) {
            self.chained = true;
            let t0 = vein_ring3::sys::now_ms();
            let l = font_core::ui::extend_chain(&mut self.eng, self.dir, &mut |p: &[u8]| read(p));
            self.chain = Some((l.faces, l.bytes / 1024, vein_ring3::sys::now_ms().saturating_sub(t0)));
        }
        let bl = y as f32 + self.base;
        let mut pen = x;
        for ch in text.chars() {
            if !ch.is_control() && ch != ' ' {
                self.eng.draw_char_with(ch, self.st, pen, bl, ink & 0x00FF_FFFF, put);
            }
            pen += self.cell;
        }
    }
    /// AETHERFACES2 (SR10255): the chain read's (faces, KiB, ms), once, for the caller's `:: <APP>: chain … ::` line.
    pub fn take_chain(&mut self) -> Option<(usize, usize, u64)> {
        self.chain.take()
    }
}
