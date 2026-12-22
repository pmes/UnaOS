// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// A layer: the kernel's surface over every window, placed by this program. Its pixels are straight-alpha 0xAARRGGBB; the
// pointer reaches it only inside its input rects and only where a pixel is opaque, so a shadow never takes a press.

use una_abi::{SHELL_BAND_OVERLAY, SHELL_OP_LAYER_INPUT, SHELL_OP_LAYER_OPEN, SHELL_OP_LAYER_SET, SYS_SHELL, SYS_WIN_CLOSE, SYS_WIN_PRESENT};
use vein_ring3::sys::sys;

/// `LAYER_SET`'s band with this bit holds the move for the last one of a set (`wm::layers::MORE`).
const MORE: u64 = 0x100;

pub struct Layer {
    win: u64,
    /// Its info-page row: what pointer events name it by.
    pub row: u16,
    pub w: usize,
    pub h: usize,
    px: *mut u32,
}

fn pair(a: usize, b: usize) -> u64 {
    (a as u64) << 32 | b as u64
}

impl Layer {
    /// A fresh zeroed layer; nothing of it is on the glass before [`present`](Layer::present).
    pub fn open(w: usize, h: usize, x: usize, y: usize) -> Option<Layer> {
        let id = sys(SYS_SHELL, SHELL_OP_LAYER_OPEN, SHELL_BAND_OVERLAY, pair(w, h), pair(x, y));
        if id < 0 {
            return None;
        }
        let info = (una_abi::args()?.window_base() + 0x4000) as *const u32;
        let word = |row: usize, k: usize| unsafe { info.add((una_abi::WIN_INFO_ROW0 + row * una_abi::WIN_INFO_ROW_BYTES) / 4 + k).read_volatile() };
        let found = (0..126).find(|&r| word(r, 0) != 0 && word(r, 1) as i64 == id && word(r, 7) != 0);
        let l = found.and_then(|r| {
            let px = una_abi::win_info_surface_va(info as u64, word(r, 7))? as *mut u32;
            Some(Layer { win: id as u64, row: r as u16, w: word(r, 2) as usize, h: word(r, 3) as usize, px })
        });
        if l.is_none() {
            sys(SYS_WIN_CLOSE, id as u64, 0, 0, 0);
        }
        l
    }

    pub fn px(&mut self) -> &mut [u32] {
        // SAFETY: the kernel mapped `w * h` words at `px` for this window until SYS_WIN_CLOSE (`drop`).
        unsafe { core::slice::from_raw_parts_mut(self.px, self.w * self.h) }
    }

    pub fn present(&self) {
        sys(SYS_WIN_PRESENT, self.win, 0, 0, 0);
    }

    /// Move it; with `more`, together with the next one moved without it.
    pub fn place(&self, x: usize, y: usize, more: bool) {
        sys(SYS_SHELL, SHELL_OP_LAYER_SET, self.win, SHELL_BAND_OVERLAY | if more { MORE } else { 0 }, pair(x, y));
    }

    /// The whole layer takes the pointer (where it is opaque).
    pub fn take_input(&self) {
        let mut b = [0u8; 16];
        b[8..12].copy_from_slice(&(self.w as i32).to_le_bytes());
        b[12..16].copy_from_slice(&(self.h as i32).to_le_bytes());
        sys(SYS_SHELL, SHELL_OP_LAYER_INPUT, self.win, b.as_ptr() as u64, 1);
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        sys(SYS_WIN_CLOSE, self.win, 0, 0, 0);
    }
}
