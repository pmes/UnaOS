// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — shared-core
//!
//! NATIVEPIE (LEDGER SR11077): the relocations of a position-independent native program, one reader for both
//! kernel loaders and for the link step (`examples/native_gate.rs`, run by arroyo on every native program), so
//! what a build stages and what a loader takes are one rule.
//!
//! A native program that is not linked at its run address is an `ET_DYN` linked at 0 (a static PIE). The loader
//! picks its base and, for every entry of its `DT_RELA` table, writes `base + r_addend` at `base + r_offset`:
//! `R_X86_64_RELATIVE` and `R_AARCH64_RELATIVE`, the only kinds a program without imports carries. Anything else
//! (another kind, another table, a shared library, an interpreter) is refused by name, and so is an entry that would
//! write outside a writable segment. What the program's own start code does is left to it: the constructor and
//! destructor lists (`DT_INIT_ARRAY` and its kin, whose entries are relocated like any other word) and `PT_TLS`. `PT_GNU_RELRO` is returned as a range the loader maps
//! read-only, from the page it begins in; its end must be a page's end, as every linker makes it.
//!
//! The program's own headers are in its memory: the ELF header is at the base it is put at and the program headers follow
//! it, so its start code finds `PT_TLS` there. Nothing is handed over at entry: the base is `una_abi::USER_XWIN_VA`, and
//! `__ehdr_start`, which the linker defines, is that address wherever the program runs. A program linked without its
//! headers in its first segment is refused.

use crate::{Range, PAGE, PF_W, PT_LOAD};

/// `e_type` — a program linked where it runs, and a position-independent one.
pub const ET_EXEC: u16 = 2;
pub const ET_DYN: u16 = 3;
/// `e_machine`, and the one kind each machine's loader applies.
pub const EM_X86_64: u16 = 62;
pub const EM_AARCH64: u16 = 183;
pub const R_X86_64_RELATIVE: u64 = 8;
pub const R_AARCH64_RELATIVE: u64 = 1027;

const PT_DYNAMIC: u64 = 2;
const PT_INTERP: u64 = 3;
const PT_GNU_RELRO: u64 = 0x6474_E552;

/// Why a program's relocations were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelocErr {
    Type,
    Malformed,
    Machine,
    /// Its ELF header and program headers are not at the start of its memory.
    Headers,
    /// It names an interpreter: a dynamic linker is to load it, and there is none.
    Interp,
    /// A dynamic entry the loader does not serve (its tag).
    Tag(u64),
    /// A relocation the loader does not apply (its `r_info`: the kind, and the symbol above bit 32).
    Kind(u64),
    /// An entry that writes outside every writable segment (its `r_offset`).
    Target(u64),
    Relro,
    /// The loader could not write the word.
    Write,
}

impl RelocErr {
    pub const fn as_str(self) -> &'static str {
        match self {
            RelocErr::Type => "not ET_EXEC or ET_DYN",
            RelocErr::Malformed => "NATIVEPIE: the relocation table is malformed",
            RelocErr::Machine => "NATIVEPIE: not this machine's program",
            RelocErr::Headers => "NATIVEPIE: the program's headers are not in its first segment",
            RelocErr::Interp => "NATIVEPIE: the program asks for an interpreter",
            RelocErr::Tag(_) => "NATIVEPIE: the program asks for dynamic linking the loader does not do",
            RelocErr::Kind(_) => "NATIVEPIE: a relocation kind the loader does not apply",
            RelocErr::Target(_) => "NATIVEPIE: a relocation outside the writable segments",
            RelocErr::Relro => "NATIVEPIE: PT_GNU_RELRO does not end at a page's end",
            RelocErr::Write => "NATIVEPIE: a relocated word is not mapped",
        }
    }
    /// The number that goes with the refusal (the tag, the kind, the address).
    pub const fn value(self) -> u64 {
        match self {
            RelocErr::Tag(v) | RelocErr::Kind(v) | RelocErr::Target(v) => v,
            _ => 0,
        }
    }
}

fn rd(b: &[u8], o: u64, n: usize) -> Result<u64, RelocErr> {
    let o = o as usize;
    let s = o.checked_add(n).and_then(|e| b.get(o..e)).ok_or(RelocErr::Malformed)?;
    Ok(s.iter().rev().fold(0, |v, &c| v << 8 | c as u64))
}

/// The program headers of type `ty`: `(p_flags, p_offset, p_vaddr, p_filesz, p_memsz)`.
fn phdrs(b: &[u8], ty: u64) -> impl Iterator<Item = Result<(u32, [u64; 4]), RelocErr>> + '_ {
    let (off, n) = (rd(b, 32, 8).unwrap_or(u64::MAX), rd(b, 56, 2).unwrap_or(0));
    (0..n).filter_map(move |i| {
        let one = || {
            let p = off.checked_add(i * 56).ok_or(RelocErr::Malformed)?;
            if rd(b, p, 4)? != ty {
                return Ok(None);
            }
            Ok(Some((rd(b, p + 4, 4)? as u32, [rd(b, p + 8, 8)?, rd(b, p + 16, 8)?, rd(b, p + 32, 8)?, rd(b, p + 40, 8)?])))
        };
        one().transpose()
    })
}

/// True when `[va, va + len)` lies in segment memory.
fn within(va: u64, len: u64, lo: u64, size: u64) -> bool {
    va >= lo && len <= size && va - lo <= size - len
}

/// The pages that are read-only once the program is relocated (file addresses; empty when it declares none). The first is
/// the page the range begins in, as the dynamic linkers of other systems round it.
pub fn relro(b: &[u8]) -> Result<Range, RelocErr> {
    let Some(p) = phdrs(b, PT_GNU_RELRO).next() else { return Ok(Range::EMPTY) };
    let (_, [_, va, _, len]) = p?;
    let hi = va.checked_add(len).ok_or(RelocErr::Relro)?;
    if hi % PAGE != 0 {
        return Err(RelocErr::Relro);
    }
    Ok(Range { lo: va & !(PAGE - 1), hi })
}

/// The ELF header and every program header are file bytes of a segment that begins with the file, at address 0.
fn headers(b: &[u8]) -> Result<(), RelocErr> {
    let end = rd(b, 56, 2)?.checked_mul(56).and_then(|n| n.checked_add(rd(b, 32, 8).ok()?)).ok_or(RelocErr::Malformed)?;
    for s in phdrs(b, PT_LOAD as u64) {
        let (_, [off, va, len, _]) = s?;
        if off == 0 && va == 0 && len >= end.max(64) {
            return Ok(());
        }
    }
    Err(RelocErr::Headers)
}

/// Where a program goes: what to add to every address in the file, and its read-only-after pages at their run addresses.
/// A fixed program (`ET_EXEC`) runs where it is linked; a position-independent one is put at `window`, and all of its
/// relocations are checked here, before the loader maps a page.
pub fn place(b: &[u8], window: u64) -> Result<(u64, Range), RelocErr> {
    if phdrs(b, PT_INTERP).next().is_some() {
        return Err(RelocErr::Interp);
    }
    match rd(b, 16, 2)? as u16 {
        ET_EXEC => Ok((0, Range::EMPTY)),
        ET_DYN => {
            headers(b)?;
            relocate(b, window, &mut |_, _| true)?;
            let r = relro(b)?;
            let hi = r.hi.checked_add(window).ok_or(RelocErr::Relro)?;
            Ok((window, if r.is_empty() { r } else { Range { lo: r.lo + window, hi } }))
        }
        _ => Err(RelocErr::Type),
    }
}

/// Walk the relocations of the ELF64 image `b`, giving `put(r_offset, base + r_addend)` for each (addresses as in the
/// file); `put` answers false when the word cannot be written. Returns how many there were. Every rule of the module
/// is checked on the way, so a call whose `put` only answers true is the check a loader makes before it maps a page.
pub fn relocate(b: &[u8], base: u64, put: &mut dyn FnMut(u64, u64) -> bool) -> Result<usize, RelocErr> {
    let relative = match rd(b, 18, 2)? as u16 {
        EM_X86_64 => R_X86_64_RELATIVE,
        EM_AARCH64 => R_AARCH64_RELATIVE,
        _ => return Err(RelocErr::Machine),
    };
    let Some(d) = phdrs(b, PT_DYNAMIC).next() else { return Ok(0) };
    let (_, [off, _, len, _]) = d?;
    let (mut at, mut size, mut ent) = (0, 0, 24);
    for i in 0..len / 16 {
        let e = off.checked_add(i * 16).ok_or(RelocErr::Malformed)?;
        let v = rd(b, e.checked_add(8).ok_or(RelocErr::Malformed)?, 8)?;
        match rd(b, e, 8)? {
            0 => break,
            7 => at = v,
            8 => size = v,
            9 => ent = v,
            // NEEDED, PLTRELSZ, REL, TEXTREL, JMPREL, RELR
            t @ (1 | 2 | 17 | 22 | 23 | 36) => return Err(RelocErr::Tag(t)),
            _ => {}
        }
    }
    if size == 0 {
        return Ok(0);
    }
    if ent != 24 || size % 24 != 0 {
        return Err(RelocErr::Malformed);
    }
    let mut file = Err(RelocErr::Malformed); // the table's place in the file
    for s in phdrs(b, PT_LOAD as u64) {
        let (_, [o, va, fs, _]) = s?;
        if within(at, size, va, fs) {
            file = o.checked_add(at - va).ok_or(RelocErr::Malformed);
        }
    }
    let file = file?;
    for i in 0..size / 24 {
        let e = file + i * 24;
        let (to, info, add) = (rd(b, e, 8)?, rd(b, e + 8, 8)?, rd(b, e + 16, 8)?);
        if info != relative {
            return Err(RelocErr::Kind(info));
        }
        let mut writable = false;
        for s in phdrs(b, PT_LOAD as u64) {
            let (fl, [_, va, _, ms]) = s?;
            writable |= fl & PF_W != 0 && within(to, 8, va, ms);
        }
        if !writable {
            return Err(RelocErr::Target(to));
        }
        if !put(to, base.wrapping_add(add)) {
            return Err(RelocErr::Write);
        }
    }
    Ok((size / 24) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    /// A PIE built in place: text+table (R X) at 0, data (RW, file bytes then bss) at 0x2000, PT_DYNAMIC, PT_GNU_RELRO.
    fn pie(machine: u16, dynamic: &[(u64, u64)], rela: &[[u64; 3]], relro: (u64, u64)) -> Vec<u8> {
        let mut b = std::vec![0u8; 0x1800];
        let w = |b: &mut Vec<u8>, o: usize, n: usize, v: u64| b[o..o + n].copy_from_slice(&v.to_le_bytes()[..n]);
        b[..6].copy_from_slice(&[0x7F, b'E', b'L', b'F', 2, 1]);
        w(&mut b, 16, 2, 3);
        w(&mut b, 18, 2, machine as u64);
        w(&mut b, 32, 8, 64);
        w(&mut b, 54, 2, 56);
        w(&mut b, 56, 2, 4);
        let ph = [[1, 5, 0, 0, 0x1000, 0x1000], [1, 6, 0x1000, 0x2000, 0x800, 0x3000], [2, 4, 0x800, 0x800, 16 * dynamic.len() as u64, 0], [PT_GNU_RELRO, 4, 0x1000, relro.0, 0, relro.1]];
        for (i, p) in ph.iter().enumerate() {
            let o = 64 + i * 56;
            w(&mut b, o, 4, p[0]);
            w(&mut b, o + 4, 4, p[1]);
            w(&mut b, o + 8, 8, p[2]);
            w(&mut b, o + 16, 8, p[3]);
            w(&mut b, o + 32, 8, p[4]);
            w(&mut b, o + 40, 8, p[5]);
        }
        for (i, (t, v)) in dynamic.iter().enumerate() {
            w(&mut b, 0x800 + i * 16, 8, *t);
            w(&mut b, 0x808 + i * 16, 8, *v);
        }
        for (i, r) in rela.iter().enumerate() {
            for (j, v) in r.iter().enumerate() {
                w(&mut b, 0x400 + i * 24 + j * 8, 8, *v);
            }
        }
        b
    }
    fn table(n: u64) -> [(u64, u64); 4] {
        [(7, 0x400), (8, n * 24), (9, 24), (0, 0)]
    }
    fn run(b: &[u8]) -> (Result<usize, RelocErr>, Vec<(u64, u64)>) {
        let mut out = Vec::new();
        let r = relocate(b, 0x1_0000_0000, &mut |a, v| { out.push((a, v)); true });
        (r, out)
    }

    #[test]
    fn relative_entries_get_base_plus_addend_on_both_machines() {
        for (m, k) in [(EM_X86_64, 8), (EM_AARCH64, 1027)] {
            let (r, w) = run(&pie(m, &table(2), &[[0x2000, k, 0x10], [0x4FF8, k, 0x2008]], (0x2000, 0x1000)));
            assert_eq!(r, Ok(2));
            assert_eq!(w, [(0x2000, 0x1_0000_0010), (0x4FF8, 0x1_0000_2008)]);
        }
    }

    #[test]
    fn a_program_is_placed_by_its_type() {
        let mut b = pie(EM_X86_64, &table(1), &[[0x2000, 8, 0]], (0x2000, 0x1000));
        assert_eq!(place(&b, 0x20_0000), Ok((0x20_0000, Range { lo: 0x20_2000, hi: 0x20_3000 })));
        b[16] = 2;
        assert_eq!(place(&b, 0x20_0000), Ok((0, Range::EMPTY)));
        b[16] = 1;
        assert_eq!(place(&b, 0x20_0000), Err(RelocErr::Type));
        assert_eq!(place(&pie(EM_X86_64, &table(1), &[[0x2000, 1, 0]], (0, 0)), 0), Err(RelocErr::Kind(1)));
    }

    #[test]
    fn a_program_carries_its_headers_in_its_memory() {
        let good = pie(EM_X86_64, &table(0), &[], (0, 0));
        assert_eq!(place(&good, 0x20_0000), Ok((0x20_0000, Range::EMPTY)));
        // the first segment's file offset, its address, its length in the file (four headers end at 64 + 4 * 56 = 288)
        for (at, v) in [(64 + 8, 0x1000u64), (64 + 16, 0x1000), (64 + 32, 287)] {
            let mut b = good.clone();
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
            assert_eq!(place(&b, 0x20_0000), Err(RelocErr::Headers));
        }
        let mut b = good.clone();
        b[64 + 32..64 + 40].copy_from_slice(&288u64.to_le_bytes());
        assert!(place(&b, 0x20_0000).is_ok());
        b[32..40].copy_from_slice(&u64::MAX.to_le_bytes()); // headers past the end of everything
        assert!(place(&b, 0x20_0000).is_err());
    }

    #[test]
    fn every_other_kind_is_refused() {
        // R_X86_64_64, GLOB_DAT, JUMP_SLOT, IRELATIVE, a TPOFF64, RELATIVE with a symbol, and the other machine's kind.
        for k in [1, 6, 7, 37, 18, 8 | 1 << 32, 1027] {
            assert_eq!(run(&pie(EM_X86_64, &table(1), &[[0x2000, k, 0]], (0, 0))).0, Err(RelocErr::Kind(k)));
        }
        for k in [257, 1025, 1026, 1032, 8] {
            assert_eq!(run(&pie(EM_AARCH64, &table(1), &[[0x2000, k, 0]], (0, 0))).0, Err(RelocErr::Kind(k)));
        }
        assert_eq!(run(&pie(8, &table(1), &[[0x2000, 8, 0]], (0, 0))).0, Err(RelocErr::Machine));
    }

    #[test]
    fn a_target_outside_the_writable_segment_is_refused() {
        for to in [0, 0x800, 0x1FFC, 0x1FFF, 0x4FF9, 0x5000, u64::MAX - 3] {
            assert_eq!(run(&pie(EM_X86_64, &table(1), &[[to, 8, 0]], (0, 0))).0, Err(RelocErr::Target(to)));
        }
    }

    #[test]
    fn dynamic_linking_and_bad_tables_are_refused() {
        for t in [1, 2, 17, 22, 23, 36] {
            assert_eq!(run(&pie(EM_X86_64, &[(t, 1), (0, 0)], &[], (0, 0))).0, Err(RelocErr::Tag(t)));
        }
        let bad = |d: &[(u64, u64)]| run(&pie(EM_X86_64, d, &[], (0, 0))).0;
        assert_eq!(bad(&[(7, 0x400), (8, 24), (9, 16), (0, 0)]), Err(RelocErr::Malformed));
        assert_eq!(bad(&[(7, 0x400), (8, 25), (0, 0)]), Err(RelocErr::Malformed));
        assert_eq!(bad(&[(7, 0x9000), (8, 24), (0, 0)]), Err(RelocErr::Malformed)); // a table in no segment
        assert_eq!(bad(&[(7, u64::MAX), (8, 24), (0, 0)]), Err(RelocErr::Malformed));
        assert_eq!(bad(&[(0, 0), (1, 1)]), Ok(0)); // DT_NULL ends the list
        let mut cut = pie(EM_X86_64, &table(1), &[[0x2000, 8, 0]], (0, 0));
        cut.truncate(0x410);
        assert_eq!(run(&cut).0, Err(RelocErr::Malformed));
        assert_eq!(run(&[]).0, Err(RelocErr::Malformed));
    }

    #[test]
    fn what_the_start_code_does_is_accepted_and_an_interpreter_is_not() {
        // INIT, FINI, INIT_ARRAY, FINI_ARRAY, their sizes, PREINIT_ARRAY and its size, beside a list whose entry is relocated
        let mut d = std::vec![(12, 0x10), (13, 0x20), (25, 0x2000), (26, 0x2008), (27, 8), (28, 8), (32, 0x2010), (33, 8)];
        d.extend(table(1));
        let mut b = pie(EM_X86_64, &d, &[[0x2000, 8, 0x30]], (0x2000, 0x1000));
        assert_eq!(run(&b), (Ok(1), std::vec![(0x2000, 0x1_0000_0030)]));
        let last = 64 + 3 * 56; // the PT_GNU_RELRO header, made another type
        b[last..last + 4].copy_from_slice(&7u32.to_le_bytes()); // PT_TLS
        assert_eq!(place(&b, 0x20_0000), Ok((0x20_0000, Range::EMPTY)));
        b[last..last + 4].copy_from_slice(&3u32.to_le_bytes()); // PT_INTERP
        assert_eq!(place(&b, 0x20_0000), Err(RelocErr::Interp));
        b[16] = 2;
        assert_eq!(place(&b, 0x20_0000), Err(RelocErr::Interp));
    }

    #[test]
    fn a_word_that_cannot_be_written_stops_the_load() {
        let b = pie(EM_X86_64, &table(1), &[[0x2000, 8, 0]], (0, 0));
        assert_eq!(relocate(&b, 0, &mut |_, _| false), Err(RelocErr::Write));
    }

    #[test]
    fn relro_is_whole_pages_or_is_refused() {
        let r = |lo, len| relro(&pie(EM_X86_64, &table(0), &[], (lo, len)));
        assert_eq!(r(0x2000, 0x1000), Ok(Range { lo: 0x2000, hi: 0x3000 }));
        assert_eq!(r(0x2000, 0x10), Err(RelocErr::Relro));
        assert_eq!(r(0x2010, 0xFF0), Ok(Range { lo: 0x2000, hi: 0x3000 }));
        assert_eq!(r(u64::MAX - 0xFFF, 0x2000), Err(RelocErr::Relro));
        assert!(r(0, 0).unwrap().is_empty());
    }
}
