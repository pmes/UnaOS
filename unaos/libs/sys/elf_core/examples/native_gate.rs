// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — the build's gate on the native programs it stages (NATIVEPIE, LEDGER SR11077)
//!
//! `cargo run -p elf_core --example native_gate -- --at <window> <program>...` programs the loader maps by their
//!                                                                      segments; `window` = the machine's ELF window
//!                                                                      (arroyo's USER_XWIN_VA_X86 / USER_XWIN_VA_ARM)
//! `cargo run -p elf_core --example native_gate -- --flat <linked>...` the linked ELF (`--emit-relocs`) a flat blob
//!                                                                      is cut from
//!
//! The rule is the loaders' own (`elf_core::reloc`), so a build cannot stage what a launch would refuse:
//!   * a position-independent program (`ET_DYN`): every relocation is the machine's RELATIVE kind, inside a writable
//!     segment, and the read-only-after part ends at a page's end;
//!   * a fixed program (`ET_EXEC`): it is linked where it runs, in the ELF window. One linked anywhere else would be
//!     moved by the loader with its absolute addresses still pointing at the old place, and is refused;
//!   * a flat blob has no table a loader could read, so no relocation of an absolute address may be in it.
//! One line per file; exit 1 if any is refused.

use elf_core::reloc::{self, RelocErr};

fn rd(b: &[u8], o: u64, n: usize) -> u64 {
    let o = o as usize;
    b.get(o..o + n).map_or(0, |s| s.iter().rev().fold(0, |v, &c| v << 8 | c as u64))
}

fn why(e: RelocErr) -> String {
    match e {
        RelocErr::Kind(k) => format!("{} (kind {} symbol {})", e.as_str(), k & 0xFFFF_FFFF, k >> 32),
        RelocErr::Tag(t) => format!("{} (dynamic tag {t})", e.as_str()),
        RelocErr::Target(a) => format!("{} (at {a:#x})", e.as_str()),
        _ => e.as_str().into(),
    }
}

fn program(b: &[u8], window: u64) -> Result<String, String> {
    let mut segs = [elf_core::Seg::default(); elf_core::MAX_SEGS];
    let (n, stack) = elf_core::read_phdrs(b, &mut segs).ok_or("not an ELF64 program with at most 8 segments")?;
    let lo = segs[..n].iter().map(|s| s.vaddr).min().ok_or("no PT_LOAD segments")?;
    reloc::place(b, window).map_err(why)?; // all that the loaders ask
    let count = reloc::relocate(b, 0, &mut |_, _| true).map_err(why)?;
    let ro = reloc::relro(b).map_err(why)?;
    match rd(b, 16, 2) {
        3 if lo == 0 => Ok(format!("model=pie relocations={count} relro={} stack={stack}", ro.hi - ro.lo)),
        3 => Err(format!("position-independent but linked at {lo:#x}, not at 0")),
        2 if lo == window && count == 0 => Ok(format!("model=fixed at={lo:#x} stack={stack}")),
        2 if count != 0 => Err(format!("a fixed program with {count} load-time relocations")),
        2 => Err(format!("fixed at {lo:#x}, not at the ELF window: the loader would move it and its absolute addresses would not follow (link it with -pie)")),
        t => Err(format!("e_type {t}")),
    }
}

/// The kinds that hold wherever the blob is put, as long as it is moved by whole pages: differences of two addresses in
/// it, and the low twelve bits of one.
fn moves(machine: u64, kind: u64) -> bool {
    match machine as u16 {
        reloc::EM_X86_64 => matches!(kind, 0 | 2 | 4 | 13 | 15 | 24), // NONE PC32 PLT32 PC16 PC8 PC64
        reloc::EM_AARCH64 => matches!(kind, 0 | 256 | 260..=262 | 273..=280 | 282..=286 | 299),
        _ => false,
    }
}

fn flat(b: &[u8]) -> Result<String, String> {
    if b.get(..4) != Some(b"\x7fELF") {
        return Err("not an ELF file".into());
    }
    let (machine, sh, ent, num) = (rd(b, 18, 2), rd(b, 40, 8), rd(b, 58, 2), rd(b, 60, 2));
    let (mut seen, mut tables) = (0, 0);
    for i in 0..num {
        let s = sh + i * ent;
        if !matches!(rd(b, s + 4, 4), 4 | 9) {
            continue; // SHT_RELA, SHT_REL
        }
        tables += 1;
        let target = sh + rd(b, s + 44, 4) * ent;
        if rd(b, target + 8, 8) & 2 == 0 {
            continue; // not SHF_ALLOC: debug information, never in the blob
        }
        let (off, size, one) = (rd(b, s + 24, 8), rd(b, s + 32, 8), rd(b, s + 56, 8).max(1));
        for r in 0..size / one {
            let (at, kind) = (rd(b, off + r * one, 8), rd(b, off + r * one + 8, 8) & 0xFFFF_FFFF);
            if !moves(machine, kind) {
                return Err(format!("a flat blob holds an absolute address at {at:#x} (relocation kind {kind}): nothing relocates it"));
            }
            seen += 1;
        }
    }
    // A blob of one assembly stream has no relocation section at all: the assembler resolved every reference. A blob linked
    // without the flag looks the same, so the flag and this call stand in one recipe (arroyo).
    Ok(format!("model=flat relocation_sections={tables} references={seen} absolute=0"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (window, files) = match args.split_first() {
        Some((a, rest)) if a == "--flat" && !rest.is_empty() => (None, rest),
        Some((a, rest)) if a == "--at" && rest.len() > 1 => match rest[0].parse::<u64>() {
            Ok(w) => (Some(w), &rest[1..]),
            Err(_) => usage(),
        },
        _ => usage(),
    };
    let mut bad = false;
    for f in files {
        let r = std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| match window {
            Some(w) => program(&b, w),
            None => flat(&b),
        });
        let name = f.rsplit('/').next().unwrap_or(f);
        match r {
            Ok(s) => println!(":: NATIVEGATE: {name} {s} -> PASS ::"),
            Err(e) => {
                println!(":: NATIVEGATE: {name} refused: {e} -> FAIL ::");
                bad = true;
            }
        }
    }
    std::process::exit(bad as i32);
}

fn usage() -> ! {
    eprintln!("usage: native_gate --at <window, decimal> <program>... | --flat <linked with --emit-relocs>...");
    std::process::exit(2);
}
