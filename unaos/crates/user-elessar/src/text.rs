// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// Words: the faces the desktop draws with, read from the volume once, through the one text engine (font_core). A volume that
// carries none (a Pi card) gets the bitmap face the kernel falls back to, so a card is never without its words.

use alloc::vec::Vec;
use font_core::ui::{Engine, Role, Style};
use font_core::Font;
use noto_sans_mono_bitmap::{get_raster, get_raster_width, FontWeight, RasterHeight};
use vein_ring3::files;

use crate::draw::{argb, over, Surf};

const DIRS: [&str; 2] = ["/system/fonts/", "/boot/system/fonts/"];
/// (file, name, bold). Inter carries every weight; the DejaVu pair stands in on a volume without it.
const INTER: &[(&str, &str, bool)] = &[("InterVariable.ttf", "inter", false)];
const DEJAVU: &[(&str, &str, bool)] = &[("DejaVuSans.ttf", "dejavu-sans", false), ("DejaVuSans-Bold.ttf", "dejavu-sans-bold", true)];
const FACE_MAX: usize = 4 * 1024 * 1024;
const CACHE: usize = 256 * 1024;
/// The smallest a line is set to make it fit, against the size the person chose.
const SHRINK: f32 = 0.8;

pub struct Text {
    /// `None`: no face on the volume, the bitmap one draws.
    eng: Option<Engine<'static>>,
    /// Text size and line height, device px.
    size: f32,
    line: f32,
    pub name: &'static str,
}

fn read(path: &str) -> Option<Vec<u8>> {
    let mut v: Vec<u8> = Vec::new();
    let mut tries = 0;
    loop {
        let (n, step) = (v.len(), files::next::PATH_IO_MAX);
        if n >= FACE_MAX || v.try_reserve(step).is_err() {
            return None;
        }
        v.resize(n + step, 0);
        let r = files::path_read(path.as_bytes(), n as u64, &mut v[n..]);
        v.truncate(n + r.max(0) as usize);
        if r == 0 {
            return (!v.is_empty()).then_some(v);
        }
        if r < 0 {
            // A stick that is busy at the start of a session answers so once or twice; a file that is not there, at once.
            if r == una_abi::ENOENT || tries == 5 {
                if r != una_abi::ENOENT {
                    vein_ring3::sys::write(alloc::format!("[elessar] face path={} at={} errno={}\n", path, n, r).as_bytes());
                }
                return None;
            }
            tries += 1;
            vein_ring3::sys::sleep_ms(50);
        }
    }
}

impl Text {
    pub fn load() -> Text {
        for set in [INTER, DEJAVU] {
            let mut eng = Engine::new(CACHE);
            for &(file, name, bold) in set {
                let got = DIRS.iter().find_map(|d| read(&alloc::format!("{}{}", d, file)));
                let Some(v) = got else { continue };
                let data: &'static [u8] = Vec::leak(v);
                if let Ok(f) = Font::parse(data) {
                    eng.add_face(name, Role::Sans, bold, f);
                }
            }
            if eng.has(Role::Sans) {
                eng.bold_weight = 600;
                return Text { eng: Some(eng), size: 13.0, line: 16.0, name: set[0].1 };
            }
        }
        Text { eng: None, size: 13.0, line: 16.0, name: "bitmap" }
    }

    /// The bitmap face's raster for this line height.
    fn raster(&self) -> RasterHeight {
        match self.line as usize {
            24.. => RasterHeight::Size24,
            20.. => RasterHeight::Size20,
            _ => RasterHeight::Size16,
        }
    }

    pub fn resize(&mut self, d: &notice_core::wire::Display) {
        self.line = d.ui_line.max(8) as f32;
        let Some(eng) = self.eng.as_mut() else { return };
        // the size the person chose, held to the line the kernel lays its own text on
        let fit = eng.fit_size(Role::Sans, None, self.line).unwrap_or(12.0);
        self.size = (notice_core::lay::text_px_x100(d) as f32 / 100.0).min(fit).max(6.0);
        eng.set_px_per_pt(d.scale_x100 as f32 / 100.0);
    }

    /// The line's height, logical px.
    pub fn line(&self, k: f32) -> f32 {
        self.line / k
    }

    fn style(&self, bold: bool) -> Style {
        Style::new(Role::Sans, bold, self.size)
    }

    pub fn width(&mut self, s: &[u8], bold: bool, k: f32) -> f32 {
        let st = self.style(bold);
        let cell = get_raster_width(weight(bold), self.raster());
        self.eng.as_mut().map_or((s.len() * cell) as f32, |e| e.measure(s, st)) / k
    }

    /// `s` with its line's top at logical `(x, y)`, ending before `to`. Words that do not fit are set smaller, down to
    /// [`SHRINK`], before any of them is left out: a notice should reach the person whole.
    pub fn draw(&mut self, sf: &mut Surf, (x, y): (f32, f32), to: f32, s: &[u8], ink: u32, bold: bool) {
        let (mut st, mut size, r) = (self.style(bold), self.size, self.raster());
        let Some(eng) = self.eng.as_mut() else { return bitmap(sf, (x, y), to, s, argb(ink, 255), weight(bold), r, self.line) };
        let (room, need) = ((to - x) * sf.k, eng.measure(s, st));
        if need > room && room > 0.0 {
            size *= (room / need * 0.995).max(SHRINK); // a hair under: advances are rounded per size
            st = Style::new(Role::Sans, bold, size);
        }
        let base = y * sf.k + eng.baseline_in_line(Role::Sans, size, self.line);
        let (w, ink) = (sf.w, argb(ink, 255));
        let px = &mut *sf.px;
        eng.draw_with(s, st, x * sf.k, base, Some(to * sf.k), None, ink & 0xFF_FFFF, &mut |x, y, a| {
            if x >= 0 && y >= 0 && (x as usize) < w {
                if let Some(d) = px.get_mut(y as usize * w + x as usize) {
                    *d = over(ink, a as u32, *d);
                }
            }
        });
    }
}

fn weight(bold: bool) -> FontWeight {
    if bold { FontWeight::Bold } else { FontWeight::Regular }
}

/// `s` in the bitmap face, one cell a character, centred in its line; the first cell past `to` ends it.
#[allow(clippy::too_many_arguments)]
fn bitmap(sf: &mut Surf, (x, y): (f32, f32), to: f32, s: &[u8], ink: u32, w: FontWeight, r: RasterHeight, line: f32) {
    let cell = get_raster_width(w, r);
    let (mut at, end) = ((x * sf.k) as usize, (to * sf.k) as usize);
    let top = (y * sf.k + (line - r.val() as f32).max(0.0) / 2.0) as usize;
    for &c in s {
        if at + cell > end.min(sf.w) {
            return;
        }
        let Some(g) = get_raster(c as char, w, r).or_else(|| get_raster('?', w, r)) else { return };
        for (dy, row) in g.raster().iter().enumerate() {
            for (dx, &a) in row.iter().enumerate().filter(|(_, &a)| a != 0) {
                if let Some(d) = sf.px.get_mut((top + dy) * sf.w + at + dx) {
                    *d = over(ink, a as u32, *d);
                }
            }
        }
        at += cell;
    }
}
