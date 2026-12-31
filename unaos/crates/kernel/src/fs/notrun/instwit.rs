// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — wm
//!
//! `tests instrow` (INSTROW SR11001): a disk's row in the installer window is as wide as the font lets it be, and the disk's
//! name is as long as the disk says. Neither may stop the kernel.

use crate::drivers::block::BlockDeviceInfo;
use crate::video::instgui::disk_row;

/// The row's pixels, and the advances of the tree's fixed faces: the body, the console, the chrome, and the 2x face of before.
const ROW_PX: usize = 456;
const CELLS: [usize; 4] = [7, 8, 9, 16];

/// `:: INSTROW: widths= name= rows= narrow= -> PASS|FAIL ::`: a 60-character name at each width, plain and with the boot mark.
pub fn selftest() {
    let d = BlockDeviceInfo { slot_id: 1, block_size: 512, num_blocks: 500 << 21, vendor: *b"VENDORVV", product: [b'P'; 16] };
    let name = [b'N'; 60];
    let mut rows = 0;
    for cell in CELLS {
        let cols = ROW_PX / cell;
        for mark in [&b""[..], &b" BOOT"[..]] {
            let v = disk_row(cols, &d, 0, (6, &name), mark);
            rows += (v.len() == cols && v.starts_with(b"slot1 NNNN") && v.ends_with(b"500 GiB")) as usize;
        }
    }
    // a row narrower than any of its pieces
    let narrow = (0..8).all(|c| disk_row(c, &d, 9, (0, &name), b" BOOT").len() == c);
    let ok = rows == 2 * CELLS.len() && narrow;
    serial_println!(":: INSTROW: widths={:?} name=60 rows={}/{} narrow={} -> {} ::", CELLS, rows, 2 * CELLS.len(), narrow, if ok { "PASS" } else { "FAIL" });
}
