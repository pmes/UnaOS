// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// MIDDENTWIN (LEDGER SR75): the shell window's text through `font_core::ui` — LUMEN.ELF's txt.rs (KERNELFONT2,
// rmbp-ledger B363) cut to what a terminal draws: ONE monospace face — AETHERFACES (LEDGER SR10252): the Mono row of font_core's ONE role table
// (`font_core::ui::FACES`: JetBrains Mono), else its Sans row as a last resort, read at start through
// `font_core::ui::load_first` over
// SYS_PATH_READ from `/system/fonts/` (FAT card or UnaFS root) or `/boot/system/fonts/` (UnaFS SSD root, the
// card at /boot) into the heap the ELF window holds. No face (no file surface, no file, a parse refusal) = the
// font8x8 grid, and the start line says why (`font=font8x8 font_why=<w>`).
//
// The scrollback is printable ASCII, so every cell is one advance wide and every glyph is drawn unshaped
// (`draw_char_with`): what wraps is exactly what draws.

use alloc::vec::Vec;
use font_core::ui::{Engine, LoadErr, Role, Style};
use vein_ring3::files;

/// AETHERFACES (SR10252): the terminal face, then the proportional face as a last resort (drawn on the same fixed cell).
const ROLES: [Role; 2] = [Role::Mono, Role::Sans];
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
    // AETHERFACES (SR10252): read WHOLE through font_core's one face reader (a short chunk is not the end).
    match font_core::ui::read_whole(path, FACE_MAX, files::next::PATH_IO_MAX, &mut |p, off, b| files::path_read(p, off, b)) {
        Ok(v) if v.is_empty() => Err(Why::Absent(0)),
        Ok(v) => Ok(v),
        Err(-34) => Err(Why::Size),
        Err(-12) => Err(Why::Heap),
        Err(r) if r == una_abi::ENOSYS => Err(Why::NoSurface(r)),
        Err(r) => Err(Why::Absent(r)),
    }
}

/// Load the face. `Err` = the font8x8 grid.
pub fn load() -> Result<Txt, Why> {
    let mut eng = Engine::new(CACHE);
    let l = match font_core::ui::load_first(&mut eng, &ROLES, &mut |p: &[u8]| read(p)) {
        Ok(l) => l,
        Err(LoadErr::Read(w)) => return Err(w),
        Err(LoadErr::Parse) => return Err(Why::Parse),
    };
    let role = if eng.has(Role::Mono) { Role::Mono } else { Role::Sans };
    let size = eng.fit_size(role, None, LH_TT as f32).unwrap_or(12.0);
    let st = Style::new(role, false, size);
    let base = eng.baseline_in_cell(role, size, LH_TT as f32);
    let cell = eng.measure(b"M", st).max(1.0);
    Ok(Txt { eng, st, base, cell, name: l.names.first().copied().unwrap_or("font8x8"), bytes: l.bytes })
}

impl Txt {
    /// Draw `s` (printable ASCII) on the fixed cell with its line box's top at `y`, pen at `x`; each covered
    /// pixel goes to `put(x, y, coverage)`.
    pub fn draw(&mut self, x: f32, y: i32, s: &[u8], ink: u32, put: &mut dyn FnMut(i32, i32, u8)) {
        let bl = y as f32 + self.base;
        let mut pen = x;
        for &c in s {
            let ch = if (0x21..=0x7e).contains(&c) { c as char } else { ' ' };
            if ch != ' ' {
                self.eng.draw_char_with(ch, self.st, pen, bl, ink & 0x00FF_FFFF, put);
            }
            pen += self.cell;
        }
    }
}
