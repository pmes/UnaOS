// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CARDREAD: `tests cardread` reads a prepared card whole through `fs/fat.rs` and prints what it read: the volume
//! serials, every folder and file by the name the reader gives, and the sha256 of every file's bytes. It asks only
//! volumes whose root holds `BIGPAT.BIN` (the prepared card), writes nothing, and judges nothing: the sums are compared on the
//! host with the files that went in.

use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::fat::{self, FatFs};
use crate::hash::Sha256;

fn sum(fs: &FatFs, first: u32, size: u32) -> Result<String, fat::FatError> {
    let (mut h, mut at, mut buf) = (Sha256::new(), 0u32, Vec::new());
    while at < size {
        fs.read_at(first, size, at, &mut buf, 64 * 1024)?;
        if buf.is_empty() {
            return Err(fat::FatError::BadChain);
        }
        h.update(&buf);
        at += buf.len() as u32;
    }
    Ok(h.finalize().iter().map(|b| alloc::format!("{b:02x}")).collect())
}

pub fn run() {
    let mut cards = 0;
    for src in fat::live_sources() {
        let Ok(fs) = fat::mount_source(src) else { continue };
        if fs.find_in_root("BIGPAT.BIN").is_err() {
            continue;
        }
        cards += 1;
        serial_println!("[cardread] source={} serials={:08x?} first_free={:?} {}", src.name(), fat::volume_serials(src), fs.first_free_cluster(), fs.describe());
        let (mut files, mut folders, mut bad) = (0u32, 0u32, 0u32);
        let mut open: Vec<(String, u32)> = alloc::vec![(String::new(), 0)];
        while let Some((path, dir)) = open.pop() {
            let rows = match fs.read_dir(dir) {
                Ok(r) => r,
                Err(e) => {
                    bad += 1;
                    serial_println!("[cardread] source={} folder={} err={:?}", src.name(), path, e);
                    continue;
                }
            };
            for e in rows.iter().filter(|e| !matches!(e.name(), "." | "..")) {
                let p = alloc::format!("{}/{}", path, e.name());
                if e.is_dir {
                    folders += 1;
                    open.push((p, e.first_cluster()));
                    continue;
                }
                files += 1;
                match sum(&fs, e.first_cluster(), e.size) {
                    Ok(s) => serial_println!("[cardread] source={} sha={} size={} path=.{}", src.name(), s, e.size, p),
                    Err(x) => {
                        bad += 1;
                        serial_println!("[cardread] source={} err={:?} size={} path=.{}", src.name(), x, e.size, p);
                    }
                }
            }
        }
        serial_println!("[cardread] source={} done files={} folders={} unread={}", src.name(), files, folders, bad);
    }
    serial_println!("[cardread] end cards={}", cards);
}
