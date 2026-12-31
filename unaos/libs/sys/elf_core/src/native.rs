// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — shared-core
//!
//! NATIVEPIE (LEDGER SR11077): where a native program goes, one rule for both kernel loaders and for the link step
//! (`examples/native_gate.rs`, run by arroyo on every native program), so what a build stages and what a loader takes are
//! one rule. The file is read and its relocations are walked by `dynobj_core`, which the loader of shared objects uses too.
//!
//! A native program that is not linked at its run address is an `ET_DYN` linked at 0 (a static PIE). [`place`] checks all
//! of it before a page is mapped; [`relocate`] gives the loader the words to write. Only relative relocations are applied.
//! A shared library, an interpreter, any other relocation and a word outside a writable segment are refused. What the
//! program's own start code does is left to it: the constructor and destructor lists and `PT_TLS`.
//!
//! What the kernel asks beyond the core: `PT_GNU_RELRO` ends at a page's end, as every linker makes it (the core would
//! leave the last part writable), and the program's own headers are in its memory, the ELF header at the base it is put
//! at, so its start code finds `PT_TLS` there. Nothing is handed over at entry: the base is `una_abi::USER_XWIN_VA`, and
//! `__ehdr_start`, which the linker defines, is that address wherever the program runs.

use crate::{Range, PAGE};
use dynobj_core::{relocate_program, Error, Headers, PT_GNU_RELRO, PT_INTERP};

/// `e_type` of a position-independent program.
pub const ET_DYN: u16 = 3;

/// Why a program is not placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The core's answer.
    File(Error),
    /// It is linked at another address than 0, or wants a larger alignment than the window has.
    Linked(u64),
    /// Its ELF header and program headers are not at the start of its memory.
    Headers,
    /// Its read-only-after part ends inside a page (the end).
    Relro(u64),
}

impl From<Error> for Refused {
    fn from(e: Error) -> Self {
        Refused::File(e)
    }
}

impl Refused {
    pub const fn as_str(self) -> &'static str {
        match self {
            Refused::File(e) => e.as_str(),
            Refused::Linked(_) => "position-independent, but not linked at 0 for the window's alignment",
            Refused::Headers => "the program's headers are not in its first segment",
            Refused::Relro(_) => "PT_GNU_RELRO does not end at a page's end",
        }
    }
    /// The number that goes with the refusal (the relocation's type, the address), 0 when there is none.
    pub const fn value(self) -> u64 {
        match self {
            Refused::File(e) => match e.value() {
                Some(v) => v,
                None => 0,
            },
            Refused::Linked(v) | Refused::Relro(v) => v,
            Refused::Headers => 0,
        }
    }
}

/// Where a program goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// What to add to every address in the file. 0 for a program that runs where it is linked, which has no relocations.
    pub bias: u64,
    /// The pages that are read-only once it is relocated, at their run addresses.
    pub relro: Range,
    pub relocations: u64,
}

/// A fixed program (`ET_EXEC`) runs where it is linked; a position-independent one is put at `window`, and all of it is
/// checked here, before the loader maps a page.
pub fn place(b: &[u8], window: u64) -> Result<Placed, Refused> {
    let headers = Headers::parse(b)?;
    if headers.file.fixed {
        // Its segments are the loader's to judge (`crate::plan`).
        return match headers.segments().any(|s| s.kind == PT_INTERP) {
            true => Err(Error::Interpreter.into()),
            false => Ok(Placed { bias: 0, relro: Range::EMPTY, relocations: 0 }),
        };
    }
    let plan = headers.plan(b.len() as u64, PAGE)?;
    let relocations = relocate(b, window, |_, _| true)?;
    if plan.start != 0 || window % plan.align != 0 {
        return Err(Refused::Linked(plan.start));
    }
    if plan.headers_address() != Some(0) {
        return Err(Refused::Headers);
    }
    // From the raw header: the core has rounded the end down already.
    for s in headers.segments().filter(|s| s.kind == PT_GNU_RELRO && s.mem_len != 0) {
        let end = s.address.wrapping_add(s.mem_len);
        if end % PAGE != 0 {
            return Err(Refused::Relro(end));
        }
    }
    let relro = match plan.relro {
        Some(r) => {
            let at = |a: u64| a.checked_add(window).ok_or(Refused::Relro(a));
            Range { lo: at(r.start)?, hi: at(r.end)? }
        }
        None => Range::EMPTY,
    };
    Ok(Placed { bias: window, relro, relocations })
}

/// Gives `put` each address in the file and the word to write there, for a position-independent program at `bias`; `put`
/// answers whether it could. Returns how many there were.
pub fn relocate(b: &[u8], bias: u64, put: impl FnMut(u64, u64) -> bool) -> Result<u64, Error> {
    Ok(relocate_program(b, PAGE, bias, put)?.relative)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    const X86: u16 = 62;
    const ARM: u16 = 183;
    const AT: u64 = 0x20_0000;

    fn w(b: &mut [u8], o: usize, n: usize, v: u64) {
        b[o..o + n].copy_from_slice(&v.to_le_bytes()[..n]);
    }

    /// A PIE built in place: text and tables (R X) at 0, data (RW, file bytes then bss) at 0x2000, PT_DYNAMIC, PT_GNU_RELRO.
    fn pie(machine: u16, dynamic: &[(u64, u64)], rela: &[[u64; 3]], relro: (u64, u64)) -> Vec<u8> {
        let mut b = std::vec![0u8; 0x1800];
        b[..6].copy_from_slice(&[0x7F, b'E', b'L', b'F', 2, 1]);
        w(&mut b, 16, 2, 3);
        w(&mut b, 18, 2, machine as u64);
        w(&mut b, 32, 8, 64);
        w(&mut b, 54, 2, 56);
        w(&mut b, 56, 2, 4);
        let ph = [
            [1, 5, 0, 0, 0x1000, 0x1000],
            [1, 6, 0x1000, 0x2000, 0x800, 0x3000],
            [2, 4, 0x800, 0x800, 16 * dynamic.len() as u64, 0],
            [PT_GNU_RELRO as u64, 4, 0x1000, relro.0, 0, relro.1],
        ];
        for (i, p) in ph.iter().enumerate() {
            let o = 64 + i * 56;
            for (at, n, v) in [(0, 4, p[0]), (4, 4, p[1]), (8, 8, p[2]), (16, 8, p[3]), (32, 8, p[4]), (40, 8, p[5])] {
                w(&mut b, o + at, n, v);
            }
        }
        for (i, (t, v)) in dynamic.iter().enumerate() {
            w(&mut b, 0x800 + i * 16, 8, *t);
            w(&mut b, 0x808 + i * 16, 8, *v);
        }
        for (i, v) in rela.iter().flatten().enumerate() {
            w(&mut b, 0x400 + i * 8, 8, *v);
        }
        b
    }
    fn table(n: u64) -> [(u64, u64); 4] {
        [(7, 0x400), (8, n * 24), (9, 24), (0, 0)]
    }
    fn run(b: &[u8]) -> (Result<u64, Error>, Vec<(u64, u64)>) {
        let mut out = Vec::new();
        let r = relocate(b, 0x1_0000_0000, |a, v| {
            out.push((a, v));
            true
        });
        (r, out)
    }
    fn placed(relro: Range, relocations: u64) -> Result<Placed, Refused> {
        Ok(Placed { bias: AT, relro, relocations })
    }

    #[test]
    fn relative_entries_get_base_plus_addend_on_both_machines() {
        for (m, k) in [(X86, 8), (ARM, 1027)] {
            let (r, w) = run(&pie(m, &table(2), &[[0x2000, k, 0x10], [0x4FF8, k, 0x2008]], (0x2000, 0x1000)));
            assert_eq!(r, Ok(2));
            assert_eq!(w, [(0x2000, 0x1_0000_0010), (0x4FF8, 0x1_0000_2008)]);
        }
    }

    #[test]
    fn the_short_table_and_a_relative_plt_table_are_applied_too() {
        // RELR: the word at 0x2000, then of the ones after it the first and the third; their addends are in the file.
        let mut b = pie(X86, &[(36, 0x400), (35, 16), (37, 8), (0, 0)], &[[0x2000, 0b1011, 0]], (0, 0));
        for (i, v) in [0x10, 0x20, 0x30, 0x40].iter().enumerate() {
            w(&mut b, 0x1000 + i * 8, 8, *v);
        }
        let to = std::vec![(0x2000, 0x1_0000_0010), (0x2008, 0x1_0000_0020), (0x2018, 0x1_0000_0040)];
        assert_eq!(run(&b), (Ok(3), to));
        w(&mut b, 0x400, 8, 0x800); // into the read-only segment
        assert_eq!(place(&b, AT), Err(Error::ReadOnlyTarget(0x800).into()));
        let plt = |k| pie(X86, &[(23, 0x400), (2, 24), (20, 7), (0, 0)], &[[0x2000, k, 0x10]], (0, 0));
        assert_eq!(run(&plt(8)), (Ok(1), std::vec![(0x2000, 0x1_0000_0010)]));
        assert_eq!(place(&plt(7), AT), Err(Error::Relocation(7).into()));
    }

    #[test]
    fn a_program_is_placed_by_its_type() {
        let mut b = pie(X86, &table(1), &[[0x2000, 8, 0]], (0x2000, 0x1000));
        assert_eq!(place(&b, AT), placed(Range { lo: AT + 0x2000, hi: AT + 0x3000 }, 1));
        b[16] = 2;
        assert_eq!(place(&b, AT), Ok(Placed { bias: 0, relro: Range::EMPTY, relocations: 0 }));
        b[16] = 1;
        assert_eq!(place(&b, AT), Err(Error::WrongKind(1).into()));
        assert_eq!(place(&pie(X86, &table(1), &[[0x2000, 1, 0]], (0, 0)), AT), Err(Error::Relocation(1).into()));
    }

    #[test]
    fn a_program_carries_its_headers_in_its_memory() {
        let good = pie(X86, &[(0, 0)], &[], (0, 0));
        assert_eq!(place(&good, AT), placed(Range::EMPTY, 0));
        let with = |at: usize, v: u64| {
            let mut b = good.clone();
            w(&mut b, at, 8, v);
            // the dynamic section out of the way of the first segment
            w(&mut b, 64 + 2 * 56, 4, 0);
            place(&b, AT)
        };
        // the first segment's length in the file (four headers end at 64 + 4 * 56 = 288), its file offset, its address
        assert_eq!(with(64 + 32, 288), placed(Range::EMPTY, 0));
        assert_eq!(with(64 + 32, 287), Err(Refused::Headers));
        assert_eq!(with(64 + 8, 0x800), Err(Refused::Headers));
        assert_eq!(with(64 + 16, 0x1000), Err(Refused::Linked(0x1000)));
        assert!(with(32, u64::MAX).is_err()); // headers past the end of everything
        assert_eq!(with(64 + 48, 0x40_0000), Err(Refused::Linked(0))); // more alignment than the window has
    }

    #[test]
    fn every_other_kind_is_refused() {
        // R_X86_64_64, GLOB_DAT, JUMP_SLOT, IRELATIVE, a TPOFF64, RELATIVE with a symbol, and the other machine's kind.
        for (m, kinds) in [(X86, [1, 6, 7, 37, 18, 8 | 1 << 32, 1027]), (ARM, [257, 1025, 1026, 1032, 1030, 1027 | 1 << 32, 8])] {
            for k in kinds {
                let why = if k >> 32 == 0 { Error::Relocation(k as u32) } else { Error::RelativeSymbol(1) };
                assert_eq!(run(&pie(m, &table(1), &[[0x2000, k, 0]], (0, 0))), (Err(why), Vec::new()));
            }
        }
        assert_eq!(run(&pie(8, &table(1), &[[0x2000, 8, 0]], (0, 0))).0, Err(Error::WrongMachine(8)));
    }

    #[test]
    fn a_target_outside_the_writable_segment_is_refused() {
        let to = |to| run(&pie(X86, &table(1), &[[to, 8, 0]], (0, 0)));
        for at in [0, 0x800] {
            assert_eq!(to(at), (Err(Error::ReadOnlyTarget(at)), Vec::new()));
        }
        for at in [0x1FFC, 0x1FFF, 0x4FF9, 0x5000, u64::MAX - 3] {
            assert_eq!(to(at), (Err(Error::Memory(at)), Vec::new()));
        }
    }

    #[test]
    fn dynamic_linking_and_bad_tables_are_refused() {
        let bad = |d: &[(u64, u64)]| run(&pie(X86, d, &[], (0, 0))).0;
        assert_eq!(bad(&[(1, 1), (0, 0)]), Err(Error::Needed));
        assert_eq!(bad(&[(22, 1), (0, 0)]), Err(Error::RelocatedCode));
        for d in [
            [(17, 1), (0, 0), (0, 0)],
            [(7, 0x400), (8, 24), (9, 16)],
            [(7, 0x400), (8, 25), (0, 0)],
            [(7, 0x9000), (8, 24), (0, 0)], // a table in no segment
            [(7, u64::MAX), (8, 24), (0, 0)],
            [(8, 24), (0, 0), (0, 0)], // a table nowhere
        ] {
            assert!(matches!(bad(&d), Err(Error::Malformed(_))), "{d:?}");
        }
        assert_eq!(bad(&[(0, 0), (1, 1)]), Ok(0)); // DT_NULL ends the list
        let mut cut = pie(X86, &table(1), &[[0x2000, 8, 0]], (0, 0));
        cut.truncate(0x410);
        assert!(matches!(run(&cut).0, Err(Error::Malformed(_))));
        assert_eq!(run(&[]).0, Err(Error::NotElf));
    }

    #[test]
    fn what_the_start_code_does_is_accepted_and_an_interpreter_is_not() {
        // INIT, FINI, INIT_ARRAY, FINI_ARRAY, their sizes, PREINIT_ARRAY and its size, beside a list whose entry is relocated
        let mut d = std::vec![(12, 0x10), (13, 0x20), (25, 0x2000), (26, 0x2008), (27, 8), (28, 8), (32, 0x2010), (33, 8)];
        d.extend(table(1));
        let mut b = pie(X86, &d, &[[0x2000, 8, 0x30]], (0x2000, 0x1000));
        assert_eq!(run(&b), (Ok(1), std::vec![(0x2000, 0x1_0000_0030)]));
        let last = 64 + 3 * 56; // the PT_GNU_RELRO header, made another type
        w(&mut b, last, 4, 7); // PT_TLS
        assert_eq!(place(&b, AT), placed(Range::EMPTY, 1));
        w(&mut b, last, 4, PT_INTERP as u64);
        assert_eq!(place(&b, AT), Err(Error::Interpreter.into()));
        b[16] = 2;
        assert_eq!(place(&b, AT), Err(Error::Interpreter.into()));
    }

    #[test]
    fn a_word_that_cannot_be_written_stops_the_load() {
        let b = pie(X86, &table(1), &[[0x2000, 8, 0]], (0, 0));
        assert_eq!(relocate(&b, 0, |_, _| false), Err(Error::PutRefused(0x2000)));
    }

    #[test]
    fn relro_is_whole_pages_or_is_refused() {
        let r = |lo, len| place(&pie(X86, &[(0, 0)], &[], (lo, len)), AT);
        let page = Range { lo: AT + 0x2000, hi: AT + 0x3000 };
        assert_eq!(r(0x2000, 0x1000), placed(page, 0));
        assert_eq!(r(0x2010, 0xFF0), placed(page, 0));
        assert_eq!(r(0x2000, 0x10), Err(Refused::Relro(0x2010)));
        assert_eq!(r(0x2000, 0x1010), Err(Refused::Relro(0x3010)));
        assert!(r(u64::MAX - 0xFFF, 0x2000).is_err());
        assert!(r(0, 0x1000).is_err()); // not the program's to write in the first place
        assert_eq!(r(0, 0), placed(Range::EMPTY, 0));
    }
}
