// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGF2 S3: the ONE ring-3 window surface writer — the window landmark, create, the geometry from the RO info page
//! by window id, and the RGBA / XRGB present (VUGF2 DESIGN §R2.6, §R3.5). VUGCAD is its first caller; Aether's and
//! Stria's own copies move onto it in their own rows.
//!
//! * Create asks for the size the program wants; on a refusal it asks ONCE for the legacy edge
//!   (`una_abi::WIN_LEGACY_MAX_EDGE`, the kernel's `FB_WIN_MAX_W/H` since WINEDGE), no walk-down. A larger surface
//!   comes from BIGWIN's verb when it lands; this fallback stays for older kernels.
//! * The granted geometry is read, never assumed: the info page (the landmark + 0x4000, 4096 B) holds one row per
//!   window at `0x40 + r * 0x20` — magic, id, w, h, stride, size, surface offset from the page — and the row taken
//!   is the one whose id is the id `SYS_WIN_CREATE` returned and whose word 0 is non-zero. The magic is not tested:
//!   x86 writes 0x4E49_5755 and aarch64 0xFB01_0000 (queue row INFOROWMAGIC).
//! * The surface is ARGB8888 little-endian (bytes B, G, R, A); [`argb`] packs one pixel, alpha opaque.

use crate::sys::sys;

/// The info page: landmark + 0x4000, one page.
const INFO_OFF: u64 = 0x4000;
const INFO_BYTES: usize = 4096;
/// The per-window rows: `0x40 + r * 0x20`, seven u32 words used of eight.
const ROW0: usize = 0x40;
const ROW_BYTES: usize = 0x20;

/// The window base every landmark hangs off: the fixed slot base on x86 (an ELF-window program, RING3WIN), the args
/// page's `window_base` elsewhere. `None` when the args page names none.
#[cfg(target_arch = "x86_64")]
pub fn landmark_base() -> Option<u64> {
    Some(una_abi::USER_BASE_X86)
}
#[cfg(not(target_arch = "x86_64"))]
pub fn landmark_base() -> Option<u64> {
    una_abi::args().map(|a| a.window_base()).filter(|&b| b != 0)
}

/// One window's row of the info page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub w: u32,
    pub h: u32,
    /// Bytes per surface row.
    pub stride: u32,
    /// Bytes mapped for the surface.
    pub size: u32,
    /// The surface's offset from the info page's base.
    pub off: u32,
}

/// The row of window `id` in an info page read as u32 words: word 1 == id and word 0 != 0, every row that lies
/// inside the page. None when no live row names it.
pub fn find_row(page: &[u32], id: u32) -> Option<Row> {
    let words = page.len().min(INFO_BYTES / 4);
    let mut at = ROW0 / 4;
    while at + ROW_BYTES / 4 <= words {
        let r = &page[at..at + ROW_BYTES / 4];
        if r[0] != 0 && r[1] == id {
            return Some(Row { w: r[2], h: r[3], stride: r[4], size: r[5], off: r[6] });
        }
        at += ROW_BYTES / 4;
    }
    None
}

/// The bytes past the info page's base this process has mapped for window surfaces: the info page, then four surface
/// slots of `0x51000` (288 x 288 x 4 rounded up to pages, the legacy edge). A row reaching past it is refused.
pub const SURF_SPAN: u64 = 0x1000 + 4 * 0x51000;

/// VUGF2 review condition 6: a row this face may write through — at most the legacy edge each way
/// (`una_abi::WIN_LEGACY_MAX_EDGE`), a stride that holds a row, the surface past the info page, and every row
/// (`off + h * stride`) inside [`SURF_SPAN`]. The kernel writes the row; this is ring 3 refusing to trust it blindly.
pub fn row_ok(r: &Row) -> bool {
    let e = una_abi::WIN_LEGACY_MAX_EDGE;
    r.w != 0
        && r.h != 0
        && r.w <= e
        && r.h <= e
        && r.stride as u64 >= r.w as u64 * 4
        && r.off as u64 >= INFO_BYTES as u64
        && r.off as u64 + r.h as u64 * r.stride as u64 <= SURF_SPAN
}

/// One straight RGBA pixel as the surface's ARGB8888 word, alpha opaque.
#[inline]
pub fn argb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// A created window: its id and the geometry its row gave.
pub struct Win {
    pub id: i64,
    pub row: Row,
    base: u64,
}

/// Why [`Win::create`] gave no window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinFail {
    /// No window base (no args page on a non-x86 kernel).
    NoBase,
    /// `SYS_WIN_CREATE` refused the wish and the legacy edge: the second answer.
    Refused(i64),
    /// The window exists but the info page has no row for its id.
    NoRow(i64),
}

impl Win {
    /// `SYS_WIN_CREATE(wish)`; on `-EINVAL` once more at `min(wish, WIN_LEGACY_MAX_EDGE)` per side. The geometry is
    /// the info page's row for the id it returned.
    pub fn create(wish: (u32, u32)) -> Result<Win, WinFail> {
        let base = landmark_base().ok_or(WinFail::NoBase)?;
        let mut id = sys(una_abi::SYS_WIN_CREATE, wish.0 as u64, wish.1 as u64, 0, 0);
        if id == una_abi::EINVAL {
            let e = una_abi::WIN_LEGACY_MAX_EDGE;
            id = sys(una_abi::SYS_WIN_CREATE, wish.0.min(e) as u64, wish.1.min(e) as u64, 0, 0);
        }
        if id < 0 {
            return Err(WinFail::Refused(id));
        }
        let mut w = Win { id, row: Row { w: 0, h: 0, stride: 0, size: 0, off: 0 }, base };
        if !w.geometry() {
            return Err(WinFail::NoRow(id));
        }
        Ok(w)
    }

    /// Re-read this window's row (after a resize the kernel republishes it); false when it is gone.
    pub fn geometry(&mut self) -> bool {
        let p = (self.base + INFO_OFF) as *const u32;
        let mut page = [0u32; INFO_BYTES / 4];
        for (i, w) in page.iter_mut().enumerate() {
            // SAFETY: the info page is mapped read-only for this process once SYS_WIN_CREATE has answered.
            *w = unsafe { p.add(i).read_volatile() };
        }
        match find_row(&page, self.id as u32) {
            Some(r) if row_ok(&r) => {
                self.row = r;
                true
            }
            _ => false,
        }
    }

    /// The process-flags word (info page + 0x20): bit 0 started detached, bit 1 every window hidden.
    pub fn flags(&self) -> u32 {
        // SAFETY: as `geometry`.
        unsafe { ((self.base + INFO_OFF) as *const u32).add(0x20 / 4).read_volatile() }
    }

    fn surface(&self) -> *mut u8 {
        (self.base + INFO_OFF + self.row.off as u64) as *mut u8
    }

    /// The pixel at (x, y) of the surface as written (for a program's own read-back).
    pub fn read_pixel(&self, x: u32, y: u32) -> u32 {
        if x >= self.row.w || y >= self.row.h {
            return 0;
        }
        // SAFETY: inside the granted rows (x < w, y < h, stride >= 4 w, `size` mapped).
        unsafe { (self.surface().add(y as usize * self.row.stride as usize + x as usize * 4) as *const u32).read_volatile() }
    }

    /// A straight-RGBA frame of `w` x `h` into the surface's rows (clipped to the granted size), then present.
    pub fn present_rgba(&self, rgba: &[u8], w: u32, h: u32) -> i64 {
        let (cw, ch) = (w.min(self.row.w), h.min(self.row.h));
        let s = self.surface();
        for y in 0..ch as usize {
            let row = unsafe { s.add(y * self.row.stride as usize) as *mut u32 };
            for x in 0..cw as usize {
                let i = (y * w as usize + x) * 4;
                let Some(p) = rgba.get(i..i + 4) else { break };
                // SAFETY: inside the granted rows.
                unsafe { row.add(x).write_volatile(argb(p[0], p[1], p[2])) };
            }
        }
        sys(una_abi::SYS_WIN_PRESENT, self.id as u64, 0, 0, 0)
    }

    /// An XRGB frame (`0x00RRGGBB` words) of the granted width, alpha made opaque, then present.
    pub fn present_xrgb(&self, px: &[u32]) -> i64 {
        let s = self.surface();
        for y in 0..self.row.h as usize {
            let row = unsafe { s.add(y * self.row.stride as usize) as *mut u32 };
            for x in 0..self.row.w as usize {
                let Some(&c) = px.get(y * self.row.w as usize + x) else { break };
                // SAFETY: inside the granted rows.
                unsafe { row.add(x).write_volatile(0xFF00_0000 | c) };
            }
        }
        sys(una_abi::SYS_WIN_PRESENT, self.id as u64, 0, 0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_with(rows: &[(usize, [u32; 7])]) -> [u32; 1024] {
        let mut p = [0u32; 1024];
        for &(r, w) in rows {
            let at = (ROW0 + r * ROW_BYTES) / 4;
            p[at..at + 7].copy_from_slice(&w);
        }
        p
    }

    #[test]
    fn the_row_is_found_by_id_not_by_slot_or_magic() {
        // two live rows (x86's magic and aarch64's), a stale row with id 3 and magic 0
        let p = page_with(&[(0, [0, 3, 1, 1, 4, 4096, 0x1000]), (1, [0x4E49_5755, 7, 288, 200, 1152, 233_472, 0x1000]), (5, [0xFB01_0000, 3, 100, 50, 400, 20_480, 0x5000])]);
        assert_eq!(find_row(&p, 7), Some(Row { w: 288, h: 200, stride: 1152, size: 233_472, off: 0x1000 }));
        assert_eq!(find_row(&p, 3), Some(Row { w: 100, h: 50, stride: 400, size: 20_480, off: 0x5000 }), "the stale zero-magic row is skipped");
        assert_eq!(find_row(&p, 9), None);
    }

    #[test]
    fn the_last_row_inside_the_page_is_read_and_none_past_it() {
        let last = (INFO_BYTES - ROW0) / ROW_BYTES - 1;
        let p = page_with(&[(last, [1, 42, 8, 8, 32, 4096, 0x1000])]);
        assert_eq!(find_row(&p, 42).map(|r| r.w), Some(8));
        assert_eq!(find_row(&p[..1023], 42), None, "a row cut by the page end is not read");
    }

    #[test]
    fn a_row_past_the_edge_or_the_mapped_span_is_refused() {
        let ok = Row { w: 288, h: 288, stride: 1152, size: 0x51000, off: 0x1000 };
        assert!(row_ok(&ok));
        assert!(row_ok(&Row { off: 0x1000 + 3 * 0x51000, ..ok }), "the fourth slot ends exactly at the span");
        assert!(!row_ok(&Row { off: 0x1000 + 3 * 0x51000 + 4, ..ok }), "four bytes past the span");
        assert!(!row_ok(&Row { w: 289, stride: 1156, ..ok }), "wider than the legacy edge");
        assert!(!row_ok(&Row { h: 289, ..ok }), "taller than the legacy edge");
        assert!(!row_ok(&Row { stride: 1148, ..ok }), "a stride that cannot hold the row");
        assert!(!row_ok(&Row { off: 0x800, ..ok }), "a surface inside the info page");
        assert!(!row_ok(&Row { w: 0, ..ok }), "an empty row");
        assert!(!row_ok(&Row { stride: u32::MAX, ..ok }), "a stride that overflows the span (u64 arithmetic, no wrap)");
    }

    #[test]
    fn argb_swaps_r_and_b_into_the_word() {
        assert_eq!(argb(0x11, 0x22, 0x33), 0xFF11_2233);
        assert_eq!(argb(0x11, 0x22, 0x33).to_le_bytes(), [0x33, 0x22, 0x11, 0xFF], "bytes B, G, R, A");
    }
}
