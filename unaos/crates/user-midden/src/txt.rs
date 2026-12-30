// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// MIDDENTWIN (LEDGER SR75): the shell window's text through `font_core::ui` — LUMEN.ELF's txt.rs (KERNELFONT2,
// rmbp-ledger B363) cut to what a terminal draws: ONE monospace face, DejaVu Sans Mono, read at start over
// SYS_PATH_READ from `/system/fonts/` (FAT card or UnaFS root) or `/boot/system/fonts/` (UnaFS SSD root, the
// card at /boot) into the heap the ELF window holds. No face (no file surface, no file, a parse refusal) = the
// font8x8 grid, and the start line says why (`font=font8x8 font_why=<w>`).
//
// The scrollback is printable ASCII, so every cell is one advance wide and every glyph is drawn unshaped
// (`draw_char_with`): what wraps is exactly what draws.

use alloc::vec::Vec;
use font_core::ui::{Engine, Role, Style};
use font_core::{Font, FrameBudget};
use vein_ring3::files;

const DIRS: [&[u8]; 2] = [b"/system/fonts/", b"/boot/system/fonts/"];
/// The terminal face, then the proportional face as a last resort (drawn on the same fixed cell).
const FACES: [(&[u8], Role); 2] = [(b"DejaVuSansMono.ttf", Role::Mono), (b"DejaVuSans.ttf", Role::Sans)];
const NAMES: [&str; 2] = ["dejavu-mono", "dejavu-sans"];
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
    /// BUSYAPPS (LEDGER SR10236): the read was refused (not `-ENOENT`) — a read error is never "absent".
    Read(i64),
    Size,
    Heap,
    Parse,
}

impl Why {
    pub fn word(&self) -> (&'static [u8], Option<i64>) {
        match self {
            Why::NoSurface(e) => (b"no-file-surface", Some(*e)),
            Why::Absent(e) => (b"absent", Some(*e)),
            Why::Read(e) => (b"read", Some(*e)),
            Why::Size => (b"size", None),
            Why::Heap => (b"heap", None),
            Why::Parse => (b"parse", None),
        }
    }
}

fn read(path: &[u8]) -> Result<Vec<u8>, Why> {
    // BUSYAPPS (LEDGER SR10236): the ONE ring-3 reader — whole or a refusal; the private loop that stood here took a
    // short read for the end of the face and every refusal for "absent".
    let v = files::read_whole(path, FACE_MAX).map_err(|e| match e {
        una_abi::ENOENT => Why::Absent(e),
        una_abi::ENOSYS => Why::NoSurface(e),
        una_abi::E2BIG => Why::Size,
        una_abi::ENOMEM => Why::Heap,
        _ => Why::Read(e),
    })?;
    if v.is_empty() {
        return Err(Why::Absent(0));
    }
    Ok(v)
}

/// Load the face. `Err` = the font8x8 grid.
pub fn load() -> Result<Txt, Why> {
    let mut first_err = Why::Absent(0);
    for (k, &(file, role)) in FACES.iter().enumerate() {
        for d in DIRS.iter() {
            let mut p = [0u8; 64];
            let n = d.len() + file.len();
            p[..d.len()].copy_from_slice(d);
            p[d.len()..n].copy_from_slice(file);
            let v = match read(&p[..n]) {
                Ok(v) => v,
                Err(e) => {
                    if k == 0 && d == &DIRS[0] {
                        first_err = e;
                    }
                    continue;
                }
            };
            let len = v.len();
            let data: &'static [u8] = alloc::boxed::Box::leak(v.into_boxed_slice());
            let Ok(f) = Font::parse(data) else {
                first_err = Why::Parse;
                continue;
            };
            let mut eng = Engine::new(CACHE);
            eng.add_face(NAMES[k], role, false, f);
            let size = eng.fit_size(role, None, LH_TT as f32).unwrap_or(12.0);
            let st = Style::new(role, false, size);
            let base = eng.baseline_in_cell(role, size, LH_TT as f32);
            let cell = eng.measure(b"M", st).max(1.0);
            eng.set_allowance(Some(FrameBudget::standing())); // FONTSIZE (SR10610)
            return Ok(Txt { eng, st, base, cell, name: NAMES[k], bytes: len });
        }
    }
    Err(first_err)
}

impl Txt {
    /// FONTSIZE (LEDGER SR10610): the time, by which the faces' records age and the allowance for new glyphs fills again. `true` when
    /// glyphs were left blank for want of it and there is some now: draw again.
    pub fn turn(&mut self, now_ms: u64) -> bool {
        self.eng.set_now(now_ms);
        self.eng.owed()
    }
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
